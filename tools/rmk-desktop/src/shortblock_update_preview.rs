//! Private, read-only preparation for an owner-selected Shortblock 0.3 -> 0.4 update.
//! No MountedSink, transfer call, device connect, owner operation, or automatic
//! authorization. A local receipt is evidence for independent review, not a permit.
use crate::first_flash::{self,Firmware,Volume};
use eframe::egui;
use serde_json::{json,Value};
use std::{collections::HashSet,fs::OpenOptions,io::Read,os::unix::fs::{MetadataExt,OpenOptionsExt},path::{Component,Path,PathBuf},sync::mpsc::{self,Receiver,TryRecvError},thread};

// Artifact id 0 is unused by byte validation: this is a verified local build, not a CI-published artifact.
const UPDATE:Firmware=Firmware{id:"shortblock",product:"shortblock",file:"shortblock-rynk04-HARDWARE-HOLD.uf2",artifact:0,sha256:"85e1b64635f706d08098e50c9c82a51830edfa4449660cb1c3b0e305433e3c90",blocks:1660,rows:4,cols:12,positions:42};
const UPDATE_SOURCE:&str="b78c8703c8a0a12567fc77fbc46d458caf312dd7";
const UPDATE_PRIOR_COMPILE_RUN:u64=53049371435;
const UPDATE_TREE:&str="1a00b609e8442e0c54e0087fb1e7944ff54766ae";
const ROLLBACK_SHA:&str="d3ed8d305cfd0865eca3b1ac934ada484911ddfb208d1cd5841805b2837b7a78";
const JSON_LIMIT:usize=4*1024*1024;

#[derive(Clone,Debug,PartialEq,Eq)]
struct Snapshot{serial:String,digest:String,layers:usize,positions:usize}
fn absolute_path(input:&str)->Option<PathBuf>{
    let p=PathBuf::from(input);
    (!input.is_empty()&&input.len()<=4096&&!input.chars().any(char::is_control)&&p.is_absolute()&&!p.components().any(|c|matches!(c,Component::ParentDir))).then_some(p)
}
fn read_snapshot(path:&Path)->Result<Vec<u8>,String>{
    let mut f=OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK|libc::O_CLOEXEC).open(path).map_err(|_|"Cannot open prior layout file")?;
    let before=f.metadata().map_err(|_|"Cannot read prior layout metadata")?;
    if !before.is_file()||before.len()>JSON_LIMIT as u64{return Err("Prior layout must be a bounded regular JSON file".into())}
    let mut bytes=Vec::new();
    (&mut f).take((JSON_LIMIT+1)as u64).read_to_end(&mut bytes).map_err(|_|"Cannot read prior layout file")?;
    let after=f.metadata().map_err(|_|"Cannot confirm prior layout metadata")?;
    let stamp=|m:&std::fs::Metadata|(m.dev(),m.ino(),m.len(),m.mtime(),m.mtime_nsec(),m.ctime(),m.ctime_nsec());
    if bytes.len()>JSON_LIMIT||bytes.len()as u64!=before.len()||stamp(&before)!=stamp(&after){return Err("Prior layout changed during review".into())}
    Ok(bytes)
}
fn snapshot(bytes:&[u8])->Result<Snapshot,String>{
    if bytes.len()>JSON_LIMIT{return Err("Prior layout exceeds review limit".into())}
    let v:Value=serde_json::from_slice(bytes).map_err(|_|"Invalid prior layout JSON")?;
    if v["connected"]!=true||v["device"]!="shortblock"||v["transport"]!="usb"||!v["error"].is_null()||v["device_info"]["product_name"]!="shortblock"{
        return Err("Prior export must be a connected exact USB Shortblock read".into())
    }
    let serial=v["device_info"]["serial_number"].as_str().filter(|s|s.len()<=32&&s.bytes().all(|b|b.is_ascii_graphic())&&s.strip_prefix("rynk:").is_some_and(|x|!x.is_empty()&&!x.eq_ignore_ascii_case("RMK")))
        .ok_or("Prior export lacks an exact Rynk serial")?;
    if v.get("direct_serial").is_some_and(|x|!x.is_null()&&x.as_str()!=Some(serial)){return Err("Prior layout identity mismatch".into())}
    let map=&v["keymap"];
    let layers=map["layers"].as_u64().and_then(|x|usize::try_from(x).ok()).filter(|n|*n>0&&*n<=128).ok_or("Invalid prior layer count")?;
    let total=4*12*layers;
    if map["rows"]!=4||map["cols"]!=12||total>16_384||map["actions"].as_array().is_none_or(|a|a.len()!=total||a.iter().any(|x|!x.is_string()&&!x.is_object()))||
        map["labels"].as_array().is_none_or(|a|a.len()!=total||a.iter().any(|x|!x.is_string()))||
        v["capabilities"]["num_rows"]!=4||v["capabilities"]["num_cols"]!=12||v["capabilities"]["num_layers"]!=layers as u64 {
        return Err("Prior export does not contain a complete 4x12 Shortblock keymap".into())
    }
    let layout:crate::portable::Layout=serde_json::from_value(v["layout"].clone()).map_err(|_|"Invalid prior physical geometry")?;
    let keys=&layout.variants.get(layout.default_variant).ok_or("Missing prior default geometry")?.keys;
    let mut positions=HashSet::new();
    if keys.len()!=42||keys.iter().any(|k|k.row>=4||k.col>=12||!positions.insert((k.row,k.col))||!k.rect.x.is_finite()||!k.rect.y.is_finite()||!k.rect.w.is_finite()||!k.rect.h.is_finite()||k.rect.w<=0.||k.rect.h<=0.){
        return Err("Prior geometry is not a unique 42-position Shortblock layout".into())
    }
    Ok(Snapshot{serial:serial.to_owned(),digest:first_flash::sha256(bytes)?,layers,positions:positions.len()})
}
fn rollback_model()->Result<Firmware,String>{
    let m=first_flash::select_model("shortblock")?;
    if m.sha256!=ROLLBACK_SHA||m.blocks!=1617{return Err("Pinned 0.3 rollback catalog mismatch".into())}
    Ok(m)
}
fn receipt(old:Snapshot,volume:&Volume,new_bytes:usize,rollback_bytes:usize)->Value{
    json!({
        "schema":"tmk.shortblock-update-preflight.v1","status":"review-required","transfer_authorized":false,
        "runtime":{"source":"owner-supplied prior read-only USB layout export","product":"shortblock","serial":old.serial,"layout_sha256":old.digest,"layers":old.layers,"rows":4,"cols":12,"positions":old.positions,"live_identity_verified_by_this_beta":false,"complete_settings_backup":false},
        "physical_confirmation":{"owner_selected_shortblock":true,"owner_confirmed_same_controller":true,"owner_confirmed_reentry_method":true,"owner_acknowledged_settings_reset":true,"runtime_to_bootloader_identity_proven":false},
        "bootloader":{"board_id":volume.info.board,"version":volume.info.bootloader,"model":volume.info.model,"softdevice":volume.info.softdevice,
            "usb_parent":volume.usb.parent,"usb_bus":volume.usb.bus,"usb_device":volume.usb.device,"usb_serial":volume.usb.serial,"usb_parent_inode":volume.usb.parent_inode,
            "mount_path":volume.mount.path,"mount_id":volume.mount.id,"major":volume.mount.major,"minor":volume.mount.minor,"writable":volume.mount.writable},
        "update":{"source":UPDATE_SOURCE,"prior_compile_run":UPDATE_PRIOR_COMPILE_RUN,"source_tree":UPDATE_TREE,"build_kind":"verified local offline build","artifact_id":null,"sha256":UPDATE.sha256,"bytes":new_bytes,"wire_protocol":"0.4","storage_reset_expected":true},
        "rollback":{"source":first_flash::SOURCE,"run":first_flash::RUN,"release_asset_id":961944929u64,"sha256":ROLLBACK_SHA,"bytes":rollback_bytes,"wire_protocol":"0.3","matches_installed_bytes":false},
        "note":"No raw keymap, no claim of physical identity proof, no reusable authorization. Preserve prior layout locally; full macros/settings/BT bonds are not guaranteed recoverable. A fresh independent reviewed live-session admission is required."
    })
}
#[derive(Default,Clone)]struct Confirmation{physical:bool,reentry:bool,reset:bool}
impl Confirmation{fn ready(&self)->bool{self.physical&&self.reentry&&self.reset}}
struct Inputs{snapshot:PathBuf,rollback:PathBuf,update:PathBuf,volume:Volume,confirmation:Confirmation}
fn check(i:Inputs)->Result<Value,String>{
    if !i.confirmation.ready()||!i.volume.mount.writable{return Err("Confirm physical identity, recovery and storage reset; select mounted writable bootloader".into())}
    let id=first_flash::candidate_id(&i.volume);
    if first_flash::select_candidate(&id)?!=i.volume{return Err("Bootloader session changed; scan again".into())}
    let old=snapshot(&read_snapshot(&i.snapshot)?)?;
    let rollback=first_flash::validate_file(&i.rollback,rollback_model()?)?;
    let update=first_flash::validate_file(&i.update,UPDATE)?;
    if first_flash::select_candidate(&id)?!=i.volume{return Err("Bootloader session changed; scan again".into())}
    Ok(receipt(old,&i.volume,update.bytes,rollback.bytes))
}
enum Work{Scan(Result<Vec<Volume>,String>),Review(Result<Value,String>)}
#[derive(Default)]pub(super)struct PanelState{
    pub(super)open:bool,
    prior:String,rollback:String,update:String,confirmation:Confirmation,
    volumes:Vec<Volume>,selected:Option<usize>,pending:Option<Receiver<Work>>,
    review:Option<Value>,status:String,
}
impl PanelState{
    pub(super)fn active_transfer(&self)->bool{false}
    pub(super)fn can_accept_wiring_handoff(&self)->bool{false}
    pub(super)fn from_wiring_guide(&mut self,_:&str)->bool{false}
    pub(super)fn poll(&mut self){
        let Some(rx)=self.pending.as_ref()else{return};
        let reply=rx.try_recv();if matches!(&reply,Err(TryRecvError::Empty)){return}
        self.pending=None;
        match reply{
            Ok(Work::Scan(Ok(v)))=>{self.status=if v.is_empty(){"No supported mounted bootloader found.".into()}else{"Choose the exact mounted controller you entered manually.".into()};self.volumes=v;}
            Ok(Work::Review(Ok(v)))=>{self.review=Some(v);self.status="Files and selected bootloader reviewed. Transfer remains HOLD pending independent session review.".into();}
            Ok(Work::Review(Err(e)))=>self.status=e,
            Ok(Work::Scan(Err(_)))|Err(_)=>self.status="Read-only check failed. No changes made.".into()
        }
    }
    fn invalidate(&mut self){self.review=None;self.status.clear();}
    fn spawn(&mut self,ctx:&egui::Context,job:impl FnOnce()->Work+Send+'static){
        if self.pending.is_some(){return}
        let(tx,rx)=mpsc::sync_channel(1);let ctx=ctx.clone();
        if thread::Builder::new().name("tmk-shortblock-preflight".into()).spawn(move||{let _=tx.send(job());ctx.request_repaint();}).is_ok(){self.pending=Some(rx);}
        else{self.status="Could not start read-only check.".into()}
    }
    fn inputs(&self)->Option<Inputs>{
        let v=self.volumes.get(self.selected?)?.clone();
        if !v.mount.writable||!self.confirmation.ready(){return None}
        Some(Inputs{snapshot:absolute_path(&self.prior)?,rollback:absolute_path(&self.rollback)?,update:absolute_path(&self.update)?,volume:v,confirmation:self.confirmation.clone()})
    }
    pub(super)fn show(&mut self,ctx:&egui::Context,_host_quiescent:bool){
        self.poll();if !self.open{return}
        let mut open=true;
        egui::Window::new("Shortblock update preflight").id(egui::Id::new("shortblock-preflight")).collapsible(false).resizable(true).default_width(560.).open(&mut open).show(ctx,|ui|{
            egui::ScrollArea::vertical().max_height(600.).show(ui,|ui|self.contents(ui,ctx));
        });
        if !open&&self.pending.is_none(){self.open=false;*self=Self::default();}
        if self.pending.is_some(){ctx.request_repaint_after(std::time::Duration::from_millis(100));}
    }
    fn contents(&mut self,ui:&mut egui::Ui,ctx:&egui::Context){
        ui.label("Shortblock only · review before 0.3 → 0.4 · no transfer");
        ui.label("Keep your stable app and current firmware. Save the old layout before manually entering bootloader.");
        let busy=self.pending.is_some();
        ui.add_enabled_ui(!busy,|ui|{
            ui.heading("1. Prior layout and rollback");
            ui.label("Choose a prior connected USB Shortblock layout JSON saved with stable Rynk 0.3. It includes bindings, not complete macros, settings or Bluetooth bonds. Keep it local.");
            ui.collapsing("How to save the prior layout",|ui|{
                ui.label("Use your existing stable 0.3 read-only session. If no other app or owner is claiming this USB device, the pinned 0.3.1 tool can save:");
                ui.monospace("~/.local/bin/rmk-status --transport usb --device shortblock --exact-device --layout > ~/shortblock-before.json");
                ui.label("Check the output identifies your actual connected USB Shortblock and its exact serial. If the device is busy, do not stop another owner from this app.");
            });
            let mut changed=ui.add(egui::TextEdit::singleline(&mut self.prior).hint_text("/absolute/path/shortblock-before.json")).changed();
            ui.label("Pinned published Rynk 0.3 rollback UF2 (release tmk-firmware-2026.12.28.1)");
            ui.hyperlink_to("Download official Shortblock rollback","https://github.com/WaylonWalker/rmk-config-42block/releases/tag/tmk-firmware-2026.12.28.1");
            changed|=ui.add(egui::TextEdit::singleline(&mut self.rollback).hint_text("/absolute/path/shortblock-rmk.uf2")).changed();
            ui.heading("2. Exact update file");
            ui.label(format!("Private 0.4 local build · {} bytes · source {} ",UPDATE.blocks*512,&UPDATE_SOURCE[..12]));
            ui.monospace(UPDATE.sha256);
            changed|=ui.add(egui::TextEdit::singleline(&mut self.update).hint_text("/absolute/path/shortblock-rynk04-HARDWARE-HOLD.uf2")).changed();
            ui.heading("3. Physical bootloader");
            ui.label("Enter bootloader on this physical Shortblock yourself. The generic controller name cannot identify the keyboard.");
            if ui.button("Scan mounted bootloaders").clicked(){
                self.volumes.clear();self.selected=None;self.confirmation=Confirmation::default();self.invalidate();
                self.spawn(ctx,||Work::Scan(first_flash::discover().map(|d|d.volumes)));
            }
            let mut selection=self.selected;
            egui::ComboBox::from_id_salt("shortblock-bootloader").selected_text(selection.and_then(|i|self.volumes.get(i)).map(|v|v.mount.path.display().to_string()).unwrap_or("Choose exact mounted volume".into())).show_ui(ui,|ui|{
                for(i,v)in self.volumes.iter().enumerate(){ui.selectable_value(&mut selection,Some(i),format!("{} · {}",v.mount.path.display(),first_flash::candidate_id(v)));}
            });
            if selection!=self.selected{self.selected=selection;self.confirmation=Confirmation::default();changed=true}
            if let Some(v)=self.selected.and_then(|i|self.volumes.get(i)){
                ui.label(format!("{} · {} · USB {}:{} · {} ",v.info.board,v.info.bootloader,v.usb.bus,v.usb.device,if v.mount.writable{"writable"}else{"read-only"}));
                ui.label(format!("Serial: {}",v.usb.serial.as_deref().unwrap_or("not reported")));
            }
            changed|=ui.checkbox(&mut self.confirmation.physical,"I selected the same physical Shortblock controller.").changed();
            changed|=ui.checkbox(&mut self.confirmation.reentry,"I entered bootloader manually and know how to repeat it for recovery.").changed();
            changed|=ui.checkbox(&mut self.confirmation.reset,"I accept the 0.4 first boot storage reset; old settings, macros and BLE bonds may not restore.").changed();
            if changed{self.invalidate();}
            if ui.add_enabled(self.inputs().is_some(),egui::Button::new("Review files and controller")).clicked(){
                if let Some(i)=self.inputs(){self.invalidate();self.spawn(ctx,move||Work::Review(check(i)));}
            }
        });
        if busy{ui.spinner();}
        if !self.status.is_empty(){ui.label(&self.status);}
        if let Some(review)=&self.review{
            ui.colored_label(crate::ERR,"HOLD · independent review required; no firmware transfer.");
            ui.label("This local receipt includes the controller serial and mount identity, but not keymap contents. Share privately only if you choose.");
            if ui.button("Copy private preflight receipt").clicked(){if let Ok(s)=serde_json::to_string_pretty(review){ctx.copy_text(s);}}
        }
    }
}
#[cfg(test)]mod tests{
    use super::*;
    fn fixture()->Value{
        let keys=(0..42).map(|n|json!({"row":n/12,"col":n%12,"rect":{"x":n%12,"y":n/12,"w":1,"h":1}})).collect::<Vec<_>>();
        json!({"connected":true,"device":"shortblock","transport":"usb","error":null,"device_info":{"product_name":"shortblock","serial_number":"rynk:test"},"capabilities":{"num_rows":4,"num_cols":12,"num_layers":2},"keymap":{"rows":4,"cols":12,"layers":2,"actions":vec![json!("No");96],"labels":vec!["No";96]},"layout":{"default_variant":0,"variants":[{"name":"fixture","keys":keys}]}})
    }
    fn parse(v:Value)->Result<Snapshot,String>{snapshot(&serde_json::to_vec(&v).unwrap())}
    #[test]fn prior_snapshot_is_owner_export_not_a_live_claim(){
        let s=parse(fixture()).unwrap();assert_eq!(s.serial,"rynk:test");assert_eq!(s.positions,42);assert_eq!(s.layers,2);
        let mut v=fixture();v["device_info"]["serial_number"]=json!("rynk:RMK");assert!(parse(v).is_err());
        let mut v=fixture();v["transport"]=json!("ble");assert!(parse(v).is_err());
        let mut v=fixture();v["keymap"]["actions"]=json!(["No"]);assert!(parse(v).is_err());
        let mut v=fixture();let duplicate=v["layout"]["variants"][0]["keys"][0].clone();v["layout"]["variants"][0]["keys"][41]=duplicate;assert!(parse(v).is_err());
        let mut v=fixture();v["direct_serial"]=json!("rynk:other");assert!(parse(v).is_err());
    }
    #[test]fn exact_old_and_new_pins_and_safe_path(){
        assert_eq!(rollback_model().unwrap().sha256,ROLLBACK_SHA);
        assert_ne!(UPDATE.sha256,ROLLBACK_SHA);assert_eq!(UPDATE.sha256.len(),64);assert!(UPDATE.blocks>0);
        for p in ["relative","/tmp/../file","/tmp/file\n",""]{assert!(absolute_path(p).is_none());}assert!(absolute_path("/tmp/file").is_some());
    }
    #[test]fn evidence_never_is_authority(){
        let v=Volume{mount:first_flash::Mount{id:1,major:8,minor:1,path:"/fixture/boot".into(),writable:true},usb:first_flash::UsbIdentity{parent:"/fixture/usb".into(),bus:1,device:2,serial:None,parent_inode:(1,2)},info:first_flash::BootInfo{board:"nRF52840-nicenano".into(),bootloader:"fixture".into(),model:None,softdevice:None}};
        let r=receipt(parse(fixture()).unwrap(),&v,UPDATE.blocks*512,1617*512);
        assert_eq!(r["transfer_authorized"],false);assert_eq!(r["runtime"]["live_identity_verified_by_this_beta"],false);
        assert_eq!(r["physical_confirmation"]["runtime_to_bootloader_identity_proven"],false);
        assert!(r.get("keymap").is_none());assert!(!r.to_string().contains("\"actions\""));
        let mut p=PanelState::default();p.volumes.push(v);p.selected=Some(0);p.prior="/tmp/prior".into();p.rollback="/tmp/old".into();p.update="/tmp/new".into();
        assert!(p.inputs().is_none());p.confirmation=Confirmation{physical:true,reentry:true,reset:true};assert!(p.inputs().is_some());assert!(!p.active_transfer());
        assert!(!p.from_wiring_guide("shortblock"));
    }
    #[test]fn actual_egui_preflight_view_has_no_transfer_path(){
        let mut p=PanelState::default();p.open=true;
        let ctx=egui::Context::default();let result=ctx.run(egui::RawInput::default(),|ctx|p.show(ctx,true));
        assert!(!result.shapes.is_empty());assert!(!p.active_transfer());
    }
    #[test]#[ignore="requires exact owner-authorized local Shortblock0.4 UF2; validates only, never transfers"]
    fn actual_pinned_target_uf2(){
        let path=PathBuf::from(std::env::var_os("TMK_SHORTBLOCK_UPDATE_FIXTURE").expect("exact UF2 path"));
        let v=first_flash::validate_file(&path,UPDATE).expect("exact pinned 0.4 output");
        assert_eq!(v.sha256,UPDATE.sha256);assert_eq!(v.bytes,UPDATE.blocks*512);
    }
}
