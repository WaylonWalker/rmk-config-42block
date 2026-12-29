//! Read-only post-flash verification for explicitly selected USB identity.
//! The pinned product/matrix/layout digest is model evidence, not proof of
//! bootloader-to-runtime physical identity, wiring or stored keymap content.
use crate::first_flash::{self,Firmware,FIRMWARE};
use serde::Deserialize;
use std::{collections::{HashMap,HashSet},path::PathBuf,sync::{Arc,atomic::{AtomicU64,Ordering},mpsc::{self,Receiver,TryRecvError}},thread,time::Duration};
use eframe::egui::{self,Color32,RichText};

#[derive(Clone,Debug,Deserialize,PartialEq,Eq)]
struct Entry{name:String,transport:String,usb_serial:Option<String>}
#[derive(Deserialize)]
struct Discovery{devices:Vec<Entry>,#[serde(default)] errors:Vec<String>}
fn serial_valid(s:&str)->bool{
    s.len()<=32&&s.bytes().all(|b|b.is_ascii_graphic())&&s.strip_prefix("rynk:").is_some_and(|t|!t.is_empty()&&!t.eq_ignore_ascii_case("RMK"))
}
fn choices(raw:&str,model:Firmware)->Result<Vec<Entry>,String>{
    let d:Discovery=serde_json::from_str(raw).map_err(|e|format!("Invalid USB discovery response: {e}"))?;
    if !d.errors.is_empty(){return Err(d.errors.join("; "))}
    let mut counts=HashMap::new();
    for e in &d.devices{if e.transport=="usb"{if let Some(s)=e.usb_serial.as_deref().filter(|s|serial_valid(s)){*counts.entry(s).or_insert(0usize)+=1;}}}
    let mut found=Vec::new();
    for e in &d.devices{
        if e.transport!="usb"||e.name!=model.product{continue}
        let Some(s)=e.usb_serial.as_deref().filter(|s|serial_valid(s))else{continue};
        if counts.get(s)!=Some(&1){return Err("Ambiguous duplicate USB serial; disconnect other controllers and scan again".into())}
        found.push(e.clone());
    }
    Ok(found)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rect{x:f32,y:f32,w:f32,h:f32}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pivot{deg:f32,px:f32,py:f32}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key{row:u8,col:u8,rect:Rect,r:f32,rect2:Option<Rect>,pivot:Option<Pivot>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Variant{name:String,keys:Vec<Key>,encoders:Vec<serde_json::Value>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout{default_variant:u8,variants:Vec<Variant>}
#[derive(Deserialize)]
struct DeviceInfo{product_name:String,serial_number:String}
#[derive(Deserialize)]
struct Capabilities{num_rows:u8,num_cols:u8,num_layers:u8}
#[derive(Deserialize)]
struct Matrix{rows:u8,cols:u8,layers:u8,actions:Vec<serde_json::Value>,labels:Vec<String>}
#[derive(Deserialize)]
struct Reply{
    connected:bool,device:Option<String>,transport:Option<String>,direct_serial:Option<String>,
    error:Option<String>,device_info:Option<DeviceInfo>,capabilities:Option<Capabilities>,
    keymap:Option<Matrix>,layout:Option<Layout>,
}
// Exact bounded subset of pinned RMK LayoutInfo postcard schema used by
// all six reviewed compiled UF2s: one default variant, <128 keys, no encoders.
// Numeric JSON is decoded to f32 first, then canonical little-endian bits;
// field order is pinned upstream. Refuse all other shape/schema forms.
fn canonical_layout(layout:Layout,model:Firmware)->Result<Vec<u8>,String>{
    if layout.default_variant!=0||layout.variants.len()!=1{return Err("Unexpected physical layout variant".into())}
    let v=&layout.variants[0];
    if v.name!="default"||!v.encoders.is_empty()||v.keys.len()!=model.positions as usize||v.keys.len()>=128{return Err("Unexpected physical layout size/name/encoder".into())}
    let mut out=vec![0,1,7];out.extend_from_slice(b"default");out.push(v.keys.len() as u8);
    let mut occupied=HashSet::new();
    fn scalar(out:&mut Vec<u8>,v:f32)->Result<(),String>{if !v.is_finite(){return Err("Invalid non-finite geometry".into())}out.extend_from_slice(&v.to_le_bytes());Ok(())}
    fn rect(out:&mut Vec<u8>,r:&Rect)->Result<(),String>{
        if r.w<=0.||r.h<=0.{return Err("Invalid key rectangle".into())}
        for v in [r.x,r.y,r.w,r.h]{scalar(out,v)?}Ok(())
    }
    for k in &v.keys{
        if k.row>=model.rows||k.col>=model.cols||!occupied.insert((k.row,k.col)){return Err("Invalid occupied matrix position".into())}
        out.extend([k.row,k.col]);rect(&mut out,&k.rect)?;scalar(&mut out,k.r)?;
        if let Some(r)=&k.rect2{out.push(1);rect(&mut out,r)?}else{out.push(0)}
        if let Some(p)=&k.pivot{out.push(1);for v in [p.deg,p.px,p.py]{scalar(&mut out,v)?}}else{out.push(0)}
    }
    out.push(0);Ok(out)
}
fn verify(raw:&str,model:Firmware,selected:&Entry)->Result<String,String>{
    if !FIRMWARE.contains(&model)||selected.transport!="usb"||selected.name!=model.product{return Err("No exact model-specific USB selection".into())}
    let serial=selected.usb_serial.as_deref().filter(|s|serial_valid(s)).ok_or("Invalid selected USB serial")?;
    if raw.len()>4*1024*1024{return Err("Rynk readback exceeds review limit".into())}
    let r:Reply=serde_json::from_str(raw).map_err(|e|format!("Invalid Rynk readback: {e}"))?;
    if !r.connected{return Err(r.error.unwrap_or("Selected USB unavailable; no automatic fallback".into()))}
    if r.error.is_some()||r.device.as_deref()!=Some(model.product)||r.transport.as_deref()!=Some("usb")||r.direct_serial.as_deref()!=Some(serial){
        return Err("Live status product/transport/serial mismatch".into())
    }
    let info=r.device_info.ok_or("Missing Rynk device identity")?;
    if info.product_name!=model.product||info.serial_number!=serial{return Err("Rynk protocol identity mismatch".into())}
    let caps=r.capabilities.ok_or("Missing matrix capabilities")?;let matrix=r.keymap.ok_or("Missing live keymap dimensions")?;
    let slots=usize::from(model.rows)*usize::from(model.cols)*usize::from(model.layers);
    if (caps.num_rows,caps.num_cols,caps.num_layers)!=(model.rows,model.cols,model.layers)||
        (matrix.rows,matrix.cols,matrix.layers)!=(model.rows,model.cols,model.layers)||
        matrix.actions.len()!=slots||matrix.labels.len()!=slots{return Err("Live matrix/layer dimensions differ from selected firmware".into())}
    let bytes=canonical_layout(r.layout.ok_or("Missing physical layout")?,model)?;
    let digest=first_flash::sha256(&bytes)?;
    if digest!=model.layout_postcard_sha256{return Err("Live physical key geometry differs from the exact compiled model; no storage reset attempted".into())}
    Ok(digest)
}

fn scan_usb(backend:&PathBuf,model:Firmware,epoch:&AtomicU64,generation:u64)->Result<Vec<Entry>,String>{
    crate::capture(backend,&["--list","--transport","usb"],Duration::from_secs(20),epoch,generation).and_then(|s|choices(&s,model))
}
fn inspect_usb(backend:&PathBuf,model:Firmware,selected:&Entry,epoch:&AtomicU64,generation:u64)->Result<String,String>{
    let serial=selected.usb_serial.as_deref().filter(|s|serial_valid(s)).ok_or("No exact USB serial selected")?;
    if selected.transport!="usb"||selected.name!=model.product{return Err("No exact model-specific USB selection".into())}
    let args=["--transport","usb","--exact-device","--device",model.product,"--inspect-usb-serial",serial,"--layout"];
    crate::capture(backend,&args,Duration::from_secs(45),epoch,generation).and_then(|s|verify(&s,model,selected))
}
#[derive(Default)]
pub struct Viewer{
    model:Option<Firmware>,found:Vec<Entry>,selected:Option<usize>,confirmed:bool,
    epoch:Arc<AtomicU64>,pending_scan:Option<Receiver<Result<Vec<Entry>,String>>>,
    pending_verify:Option<Receiver<Result<String,String>>>,error:Option<String>,verified:Option<String>,opened:bool,
}
impl Viewer{
    pub fn cancel(&mut self){
        self.epoch.fetch_add(1,Ordering::AcqRel);self.pending_scan=None;self.pending_verify=None;
        self.selected=None;self.confirmed=false;self.found.clear();self.verified=None;self.error=None;self.opened=false;
    }
    pub fn show(&mut self,ui:&mut egui::Ui,model:Firmware,backend:&PathBuf,available:bool){
        if self.model!=Some(model){self.cancel();self.model=Some(model)}
        if !self.opened{
            if ui.button("Verify an already rebooted USB keyboard").clicked(){self.opened=true;}
            return
        }
        ui.separator();
        ui.label(RichText::new("Verify the rebooted keyboard").strong().size(18.));
        ui.label(format!("Expected: {} · {} · {}×{} matrix, {} layers, {} positions",model.model,model.product,model.rows,model.cols,model.layers,model.positions));
        ui.label("Use a USB data cable. Select the actual physical keyboard after reboot; a bootloader label or matching product is not enough.");
        if !available{
            // A live workbench owner/subscriber is not stopped or bypassed.
            if self.pending_scan.is_some()||self.pending_verify.is_some(){self.cancel();}
            ui.label("Disconnect the current workbench viewer first; no owner will be stopped automatically.");return
        }
        if let Some(rx)=self.pending_scan.take(){match rx.try_recv(){
            Ok(Ok(v))=>self.found=v,
            Ok(Err(e))=>self.error=Some(e),
            Err(TryRecvError::Empty)=>self.pending_scan=Some(rx),
            Err(TryRecvError::Disconnected)=>self.error=Some("USB discovery worker ended".into()),
        }}
        if let Some(rx)=self.pending_verify.take(){match rx.try_recv(){
            Ok(Ok(d))=>self.verified=Some(d),
            Ok(Err(e))=>self.error=Some(e),
            Err(TryRecvError::Empty)=>self.pending_verify=Some(rx),
            Err(TryRecvError::Disconnected)=>self.error=Some("USB inspection worker ended".into()),
        }}
        let busy=self.pending_scan.is_some()||self.pending_verify.is_some();
        if busy{ui.ctx().request_repaint_after(Duration::from_millis(100));}
        if ui.add_enabled(!busy,egui::Button::new("Find rebooted USB keyboard")).clicked(){
            self.found.clear();self.selected=None;self.confirmed=false;self.error=None;self.verified=None;
            let generation=self.epoch.fetch_add(1,Ordering::AcqRel)+1;let epoch=Arc::clone(&self.epoch);
            let backend=backend.clone();let (tx,rx)=mpsc::channel();self.pending_scan=Some(rx);
            thread::spawn(move||{let _=tx.send(scan_usb(&backend,model,&epoch,generation));});
        }
        if self.pending_scan.is_some(){ui.label("Scanning connected USB devices…");}
        else if self.found.is_empty(){ui.label("No exact matching USB identity selected. Plug in the intended keyboard and scan.");}
        for (i,e) in self.found.iter().enumerate(){
            if ui.add_enabled(!busy,egui::Button::new(format!("{} · {}",e.name,e.usb_serial.as_deref().unwrap_or(""))).selected(self.selected==Some(i))).clicked()&&self.selected!=Some(i){
                self.selected=Some(i);self.confirmed=false;self.verified=None;self.error=None;
            }
        }
        ui.add_enabled(!busy&&self.selected.is_some(),egui::Checkbox::new(&mut self.confirmed,"This is the same physical keyboard I intentionally flashed."));
        if ui.add_enabled(!busy&&self.confirmed&&self.selected.is_some(),egui::Button::new("Read exact USB identity and layout")).clicked(){
            let selected=self.found[self.selected.unwrap()].clone();
            let backend=backend.clone();let epoch=Arc::clone(&self.epoch);let generation=self.epoch.fetch_add(1,Ordering::AcqRel)+1;
            let (tx,rx)=mpsc::channel();self.pending_verify=Some(rx);self.error=None;self.verified=None;
            thread::spawn(move||{let _=tx.send(inspect_usb(&backend,model,&selected,&epoch,generation));});
        }
        if self.pending_verify.is_some(){ui.label("Reading only; exact selected USB serial lease required…");}
        if let Some(e)=&self.error{ui.label(RichText::new(format!("Not verified: {e}")).color(Color32::LIGHT_RED));ui.label("No write, reset, owner stop, storage erase, or fallback attempted.");}
        if let Some(d)=&self.verified{
            ui.label(RichText::new("Exact product, selected serial, matrix and linked physical layout verified").color(Color32::LIGHT_GREEN).strong());
            ui.label(RichText::new(d).small().monospace());
            ui.label("This confirms the reported layout, not physical wiring or saved key assignments. Test every key before enrolling Bluetooth.");
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn discovery_exact_serial_duplicates_and_explicit_selection(){
        let model=FIRMWARE[3];
        let raw=r#"{"devices":[{"name":"wyatt-macro15","transport":"usb","usb_serial":"rynk:one"},{"name":"wyatt-macro15","transport":"usb","usb_serial":"rynk:two"},{"name":"tmk-sam","transport":"usb","usb_serial":"rynk:other"},{"name":"wyatt-macro15","transport":"ble","usb_serial":"rynk:wrong"}],"errors":[]}"#;
        let found=choices(raw,model).unwrap();assert_eq!(found.len(),2);
        let mut viewer=Viewer::default();viewer.found=found;assert!(viewer.selected.is_none()&&!viewer.confirmed);
        assert!(choices(&raw.replace("rynk:two","rynk:one"),model).is_err());
        assert_eq!(choices(&raw.replace("rynk:two","rynk:RMK"),model).unwrap().len(),1);
        assert!(choices(&raw.replace("\"errors\":[]","\"errors\":[\"unavailable\"]"),model).is_err());
    }
    #[test]fn wrong_identity_and_unavailable_never_claim_layout(){
        let m=FIRMWARE[3];let e=Entry{name:m.product.into(),transport:"usb".into(),usb_serial:Some("rynk:fixture".into())};
        assert!(verify(r#"{"connected":false,"error":"already in use"}"#,m,&e).unwrap_err().contains("already in use"));
        assert!(verify(r#"{"connected":true,"device":"tmk-sam","transport":"usb","direct_serial":"rynk:fixture"}"#,m,&e).is_err());
        assert!(verify(r#"{"connected":true,"device":"wyatt-macro15","transport":"usb","direct_serial":"rynk:other"}"#,m,&e).is_err());
    }
    #[test]fn fake_backend_lists_two_usb_serials_without_opening(){
        let backend=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/postflash_backend.sh");
        let epoch=AtomicU64::new(1);let found=scan_usb(&backend,FIRMWARE[3],&epoch,1).unwrap();
        assert_eq!(found.len(),2);assert_eq!(found[0].usb_serial.as_deref(),Some("rynk:fixture"));
        assert_eq!(found[1].usb_serial.as_deref(),Some("rynk:second"));
        let mut wrong=found[0].clone();wrong.name="tmk-sam".into();
        assert!(inspect_usb(&backend,FIRMWARE[3],&wrong,&epoch,1).is_err());
        epoch.store(2,Ordering::Release);assert!(scan_usb(&backend,FIRMWARE[3],&epoch,1).is_err());
    }
    #[test]
    #[ignore="requires actual pinned compiled layout JSON fixture; fake selected USB identity"]
    fn actual_all_six_live_layout_geometry_matches_pinned_compiled_bytes(){
        let root=PathBuf::from(std::env::var_os("TMK_POSTFLASH_FIXTURE_DIR").expect("compiled fixture dir"));
        for m in FIRMWARE{
            let fixture:serde_json::Value=serde_json::from_str(&std::fs::read_to_string(root.join(format!("{}.json",m.file))).unwrap()).unwrap();
            assert_eq!(fixture["layout_postcard_sha256"],m.layout_postcard_sha256);
            let slots=usize::from(m.rows)*usize::from(m.cols)*usize::from(m.layers);
            // Identity/keymap dimensions below are synthetic, not evidence of
            // a physical keyboard. Layout is the actual compiled artifact.
            let raw=serde_json::json!({"connected":true,"device":m.product,"transport":"usb","direct_serial":"rynk:fixture",
                "device_info":{"product_name":m.product,"serial_number":"rynk:fixture"},
                "capabilities":{"num_rows":m.rows,"num_cols":m.cols,"num_layers":m.layers},
                "keymap":{"rows":m.rows,"cols":m.cols,"layers":m.layers,"actions":vec![serde_json::Value::Null;slots],"labels":vec!["fixture";slots]},
                "layout":fixture["layout"]}).to_string();
            let e=Entry{name:m.product.into(),transport:"usb".into(),usb_serial:Some("rynk:fixture".into())};
            assert_eq!(verify(&raw,m,&e).unwrap(),m.layout_postcard_sha256,"{}",m.model);
            if m.product=="wyatt-macro15"{
                let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
                let dir=std::env::temp_dir().join(format!("tmk-postflash-fixture-{}-{nonce}",std::process::id()));
                std::fs::create_dir(&dir).unwrap();let backend=dir.join("postflash_backend.sh");
                std::os::unix::fs::symlink(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/postflash_backend.sh"),&backend).unwrap();
                std::fs::write(dir.join("reply.json"),&raw).unwrap();let epoch=AtomicU64::new(1);
                let choices=scan_usb(&backend,m,&epoch,1).unwrap();assert_eq!(choices.len(),2);
                assert_eq!(inspect_usb(&backend,m,&choices[0],&epoch,1).unwrap(),m.layout_postcard_sha256);
                assert!(inspect_usb(&backend,m,&choices[1],&epoch,1).is_err());
                std::fs::remove_dir_all(dir).unwrap();
            }
            let mut data:serde_json::Value=serde_json::from_str(&raw).unwrap();
            // Same RC, matrix, count and product but changed geometry must fail.
            data["layout"]["variants"][0]["keys"][0]["rect"]["x"]=serde_json::json!(123.5);
            assert!(verify(&data.to_string(),m,&e).is_err());
            let mut data:serde_json::Value=serde_json::from_str(&raw).unwrap();
            data["keymap"]["rows"]=serde_json::json!(99);
            assert!(verify(&data.to_string(),m,&e).is_err());
            let mut data:serde_json::Value=serde_json::from_str(&raw).unwrap();
            data["device_info"]["serial_number"]=serde_json::json!("rynk:other");
            assert!(verify(&data.to_string(),m,&e).is_err());
            let mut data:serde_json::Value=serde_json::from_str(&raw).unwrap();
            data["layout"]["variants"][0]["keys"].as_array_mut().unwrap().swap(0,1);
            assert!(verify(&data.to_string(),m,&e).is_err());
        }
    }
}
