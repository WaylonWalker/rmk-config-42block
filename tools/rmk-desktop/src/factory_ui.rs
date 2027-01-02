//! Independent source-only TMK factory panel. Not wired to production Workbench.
//! No device claims, enrollment, firmware transfer, passport mutation or installed CLI changes.

use eframe::egui;
use crate::bench;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{fs::{DirBuilderExt, OpenOptionsExt, MetadataExt}, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{mpsc::{self, Receiver, Sender}, Arc, atomic::{AtomicBool, Ordering}},
    thread,
    time::{Duration, Instant},
};

const SOURCE: &str = "b7bfc341536534b39cb3c6bdeaca7bc186243cdc";
const RMK: &str = "c803cdf737f6f0b3395a7a0021434176a7009082";
const SCRIPTS: [(&str,&[u8]);3] = [
    ("tmk_factory.py",include_bytes!("../../tmk-factory/tmk_factory.py")),
    ("tmk_factory_build.py",include_bytes!("../../tmk-factory/tmk_factory_build.py")),
    ("tmk_factory_cli.py",include_bytes!("../../tmk-factory/tmk_factory_cli.py")),
];
const TEMPLATE: [(&str,&[u8]);7]=[
    ("Cargo.toml",include_bytes!("../../tmk-factory/template/Cargo.toml")),
    ("Cargo.lock",include_bytes!("../../tmk-factory/template/Cargo.lock")),
    ("src/main.rs",include_bytes!("../../tmk-factory/template/src/main.rs")),
    ("build.rs",include_bytes!("../../tmk-factory/template/build.rs")),
    ("rust-toolchain.toml",include_bytes!("../../tmk-factory/template/rust-toolchain.toml")),
    (".cargo/config.toml",include_bytes!("../../tmk-factory/template/.cargo/config.toml")),
    ("memory.x",include_bytes!("../../tmk-factory/template/memory.x")),
];
const MAX_JSON: usize=65536;
const MAX_LOG: usize=4096;

fn sha(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn need(ok:bool,msg:&str)->Result<(),String>{if ok{Ok(())}else{Err(msg.into())}}
fn read_bounded(path:&Path,max:usize)->Result<Vec<u8>,String>{
    let meta=fs::symlink_metadata(path).map_err(|_|"Cannot read local result".to_owned())?;
    need(meta.file_type().is_file()&&!meta.file_type().is_symlink()&&meta.len()<=max as u64,"Local result is not a bounded regular file")?;
    let f=File::open(path).map_err(|_|"Cannot read local result".to_owned())?;
    let mut raw=Vec::new();f.take((max+1)as u64).read_to_end(&mut raw).map_err(|_|"Cannot read local result".to_owned())?;
    need(raw.len()<=max,"Local result too large")?;Ok(raw)
}
fn write_new(path:&Path,raw:&[u8])->Result<(),String>{
    let mut f=OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
        .map_err(|_|"Choose a new writable local file; existing files are not replaced".to_owned())?;
    f.write_all(raw).map_err(|_|"Cannot save local file".into())
}
fn fresh_workspace()->Result<PathBuf,String>{
    let base=std::env::temp_dir();
    for _ in 0..8{
        let mut raw=[0u8;16];File::open("/dev/urandom").and_then(|mut f|f.read_exact(&mut raw)).map_err(|_|"Local random source unavailable".to_owned())?;
        let tag=raw.iter().map(|x|format!("{x:02x}")).collect::<String>();
        let p=base.join(format!("tmk-factory-{tag}"));
        if fs::DirBuilder::new().mode(0o700).create(&p).is_ok(){return Ok(p)}
    }
    Err("Cannot create private local build workspace".into())
}
fn materialize_template(work:&Path)->Result<PathBuf,String>{
    let root=work.join("template");
    fs::DirBuilder::new().mode(0o700).create(&root).map_err(|_|"Cannot prepare built-in pinned source".to_owned())?;
    for (name,data) in TEMPLATE{
        let dest=root.join(name);
        fs::create_dir_all(dest.parent().ok_or("Invalid built-in template".to_owned())?).map_err(|_|"Cannot prepare built-in source folder".to_owned())?;
        write_new(&dest,data)?;
    }
    Ok(root)
}
fn new_uuid()->Result<String,String>{
    let mut b=[0u8;16];File::open("/dev/urandom").and_then(|mut f|f.read_exact(&mut b)).map_err(|_|"Local random source unavailable".to_owned())?;
    b[6]=(b[6]&0x0f)|0x40;b[8]=(b[8]&0x3f)|0x80;
    let s=b.iter().map(|x|format!("{x:02x}")).collect::<String>();
    Ok(format!("{}-{}-{}-{}-{}", &s[..8],&s[8..12],&s[12..16],&s[16..20],&s[20..]))
}

#[derive(Debug,Clone,Serialize,Deserialize,PartialEq)]
#[serde(default,deny_unknown_fields)]
pub struct Draft{
    pub model_uuid:String,pub part:String,pub revision:String,pub model_name:String,pub product:String,
    pub row_pins:String,pub col_pins:String,pub row2col:Option<bool>,pub wiring_confirmed:bool,
    pub direct_mode:bool,pub direct_grid:String,pub direct_low_active:Option<bool>,
    pub positions:String,pub unlock:String,pub layers:String,pub ble_profiles:u32,pub layer_capacity:Option<u32>,
    pub catalog_reference:String,pub diy:bool,
    pub geometry_digest:String,pub catalog_digest:String,pub connector_kind:String,pub connector_x:String,pub connector_y:String,pub connector_z:String,pub connector_yaw:String,pub connector_confirmed:bool,
}
impl Default for Draft{
    fn default()->Self{Self{model_uuid:String::new(),part:String::new(),revision:"1".into(),model_name:String::new(),product:String::new(),
        row_pins:String::new(),col_pins:String::new(),row2col:None,wiring_confirmed:false,direct_mode:false,direct_grid:String::new(),direct_low_active:None,positions:String::new(),unlock:String::new(),
        layers:String::new(),ble_profiles:3,layer_capacity:None,catalog_reference:String::new(),diy:true,geometry_digest:String::new(),catalog_digest:String::new(),connector_kind:String::new(),connector_x:String::new(),connector_y:String::new(),connector_z:String::new(),connector_yaw:String::new(),connector_confirmed:false}}
}
fn words(s:&str)->Vec<&str>{s.split(|c:char|c.is_whitespace()||c==',').filter(|x|!x.is_empty()).collect()}
fn coords(s:&str)->Result<Vec<[u32;2]>,String>{
    s.split_whitespace().map(|v|{
        let (a,b)=v.split_once(',').ok_or("Use row,column pairs separated by spaces".to_owned())?;
        Ok([a.parse().map_err(|_|"Invalid row".to_owned())?,b.parse().map_err(|_|"Invalid column".to_owned())?])
    }).collect()
}
fn direct_grid(v:&str)->Result<(Vec<Vec<Option<String>>>,Vec<[u32;2]>),String>{
    // Same reviewed nRF52840 subset as the source generator. The user must
    // confirm their actual controller exposes these GPIOs; no pin guessing.
    const PINS:&str="P0_10 P0_09 P1_04 P1_06 P1_11 P1_13 P1_15 P0_02 P0_29 P0_31 P0_17 P0_20 P0_22 P0_24 P1_00 P0_11";
    let rows:Vec<Vec<&str>>=v.trim().lines().map(words).collect();
    need((1..=8).contains(&rows.len())&&rows.first().is_some_and(|r|(1..=12).contains(&r.len())),"Enter a direct GPIO grid with 1–8 rows and 1–12 columns")?;
    let cols=rows[0].len();need(rows.iter().all(|r|r.len()==cols),"Direct GPIO grid must be rectangular; use - for holes")?;
    let mut seen=std::collections::BTreeSet::new();let mut positions=Vec::new();let mut typed=Vec::new();
    for (r,row) in rows.iter().enumerate(){
        let mut result=Vec::new();
        for (c,&pin) in row.iter().enumerate(){
            if pin=="-"{result.push(None);continue}
            need(PINS.split_whitespace().any(|v|v==pin)&&seen.insert(pin),"Unsupported, reserved or duplicate direct GPIO")?;
            positions.push([r as u32,c as u32]);result.push(Some(pin.to_owned()));
        }
        need(result.iter().any(Option::is_some),"Every direct GPIO row needs a populated switch")?;
        typed.push(result);
    }
    need(positions.len()>=2&&(0..cols).all(|c|typed.iter().any(|r|r[c].is_some())),"Every column needs a populated switch and two unlock keys are required")?;
    Ok((typed,positions))
}
impl Draft{
    fn geometry(&self)->Result<Value,String>{
        let text_opt=|v:&str|if v.is_empty(){Value::Null}else{json!(v)};
        let anchor=if self.connector_kind.is_empty(){need(!self.connector_confirmed&&[&self.connector_x,&self.connector_y,&self.connector_z,&self.connector_yaw].iter().all(|v|v.is_empty()),"Choose a connector type or clear the coordinate fields")?;Value::Null}else{
            need(self.connector_confirmed,"Confirm the measured connector position")?;
            let num=|v:&str|v.parse::<i32>().map_err(|_|"Enter whole micrometres and millidegrees".to_owned());
            json!({"kind":self.connector_kind,"x_um":num(&self.connector_x)?,"y_um":num(&self.connector_y)?,"z_um":if self.connector_z.is_empty(){Value::Null}else{json!(num(&self.connector_z)?)},"yaw_mdeg":num(&self.connector_yaw)?})
        };
        if self.geometry_digest.is_empty()&&self.catalog_digest.is_empty()&&anchor.is_null(){return Ok(Value::Null)}
        Ok(json!({"frame":"board-local-mechanical-mm-v1","catalog_manifest_sha256":text_opt(&self.catalog_digest),"geometry_sha256":text_opt(&self.geometry_digest),"usb_anchor":anchor}))
    }
    fn from_body(b:&Value)->Result<Self,String>{
        let str_at=|p:&str|b.pointer(p).and_then(Value::as_str).map(str::to_owned).ok_or("Recovery recipe field missing".to_owned());
        let opt=|p:&str|b.pointer(p).and_then(Value::as_str).unwrap_or("").to_owned();
        let number=|p:&str|b.pointer(p).and_then(Value::as_i64).map(|n|n.to_string()).unwrap_or_default();
        let list=|p:&str|->Result<String,String>{
            let a=b.pointer(p).and_then(Value::as_array).ok_or("Recovery recipe array missing".to_owned())?;
            a.iter().map(|v|v.as_str().ok_or("Invalid recipe string".to_owned())).collect::<Result<Vec<_>,_>>().map(|a|a.join(" "))
        };
        let coord=|p:&str|->Result<String,String>{
            let a=b.pointer(p).and_then(Value::as_array).ok_or("Recovery positions missing".to_owned())?;
            a.iter().map(|v|{let x=v.get(0).and_then(Value::as_u64).ok_or("Invalid position".to_owned())?;let y=v.get(1).and_then(Value::as_u64).ok_or("Invalid position".to_owned())?;Ok(format!("{x},{y}"))}).collect::<Result<Vec<_>,String>>().map(|a|a.join(" "))
        };
        let layers=b["keymap"].as_array().ok_or("Recovery keymap missing".to_owned())?.iter().enumerate().map(|(i,_)|list(&format!("/keymap/{i}"))).collect::<Result<Vec<_>,_>>()?.join("\n");
        let direct=b.pointer("/matrix/matrix_type").and_then(Value::as_str)==Some("direct_pin");
        let direct_text=if direct{
            let grid=b.pointer("/matrix/direct_pins").and_then(Value::as_array).ok_or("Missing direct GPIO grid".to_owned())?;
            grid.iter().map(|row|{
                row.as_array().ok_or("Invalid direct row".to_owned())?.iter().map(|v|{
                    if v.is_null(){Ok("-")}else{v.as_str().ok_or("Invalid direct GPIO".to_owned())}
                }).collect::<Result<Vec<_>,String>>().map(|cells|cells.join(" "))
            }).collect::<Result<Vec<_>,String>>()?.join("\n")
        }else{String::new()};
        let d=Self{model_uuid:str_at("/model/model_uuid")?,part:str_at("/model/part_number")?,revision:number("/model/revision"),model_name:str_at("/model/name")?,product:str_at("/identity/product_name")?,
            row_pins:if direct{String::new()}else{list("/matrix/row_pins")?},col_pins:if direct{String::new()}else{list("/matrix/col_pins")?},row2col:b.pointer("/matrix/row2col").and_then(Value::as_bool),wiring_confirmed:b.pointer("/controller/wiring_confirmed").and_then(Value::as_bool)==Some(true),
            direct_mode:direct,direct_grid:direct_text,direct_low_active:b.pointer("/matrix/direct_pin_low_active").and_then(Value::as_bool),
            positions:coord("/layout/positions")?,unlock:coord("/layout/unlock_keys")?,layers,ble_profiles:b.pointer("/features/ble_profiles").and_then(Value::as_u64).and_then(|v|u32::try_from(v).ok()).ok_or("Invalid BLE capacity".to_owned())?,layer_capacity:b.pointer("/features/layer_capacity").and_then(Value::as_u64).and_then(|v|u32::try_from(v).ok()),
            geometry_digest:opt("/hardware_geometry/geometry_sha256"),catalog_digest:opt("/hardware_geometry/catalog_manifest_sha256"),connector_kind:opt("/hardware_geometry/usb_anchor/kind"),connector_x:number("/hardware_geometry/usb_anchor/x_um"),connector_y:number("/hardware_geometry/usb_anchor/y_um"),connector_z:number("/hardware_geometry/usb_anchor/z_um"),connector_yaw:number("/hardware_geometry/usb_anchor/yaw_mdeg"),connector_confirmed:b.pointer("/hardware_geometry/usb_anchor/kind").is_some(),..Self::default()};
        need(d.body()?==*b,"Recipe cannot be represented exactly; no import performed")?;Ok(d)
    }
    fn body(&self)->Result<Value,String>{
        need(self.diy,"Catalog identities are not yet registered; create a local DIY recipe or wait for catalog qualification")?;
        let rev:u32=self.revision.parse().map_err(|_|"Enter a numeric revision".to_owned())?;
        need(self.wiring_confirmed,"Confirm the physical pin wiring before generating source")?;
        let positions=coords(&self.positions)?;
        let matrix=if self.direct_mode{
            let polarity=self.direct_low_active.ok_or("Choose the verified direct switch polarity".to_owned())?;
            let (grid,expected)=direct_grid(&self.direct_grid)?;
            need(positions==expected,"Populate exactly the non-hole direct GPIO positions; use Fill from wiring")?;
            json!({"matrix_type":"direct_pin","direct_pins":grid,"direct_pin_low_active":polarity})
        }else{
            let diode=self.row2col.ok_or("Choose the verified diode direction".to_owned())?;
            json!({"row_pins":words(&self.row_pins),"col_pins":words(&self.col_pins),"row2col":diode})
        };
        let keys:Vec<Vec<&str>>=self.layers.lines().filter(|l|!l.trim().is_empty()).map(words).collect();
        let features=if let Some(cap)=self.layer_capacity{
            need(cap>=keys.len() as u32&&(1..=8).contains(&cap),"Reserved capacity must cover all defined layers (1–8)")?;
            json!({"ble_profiles":self.ble_profiles,"layer_capacity":cap})
        }else{json!({"ble_profiles":self.ble_profiles})};
        Ok(json!({"schema":"tmk.factory-project.v1","base_source":SOURCE,"rmk_commit":RMK,
            "model":{"model_uuid":self.model_uuid,"revision":rev,"part_number":self.part,"name":self.model_name},
            "controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":true},
            "identity":{"product_name":self.product},
            "matrix":matrix,
            "layout":{"positions":positions,"unlock_keys":coords(&self.unlock)?},
            "features":features,"keymap":keys,"hardware_geometry":self.geometry()?}))
    }
    pub fn synthetic()->Self{Self{model_uuid:"bf892d96-f23b-4399-bd60-1ad137ee5899".into(),part:"SYNTHETIC-3".into(),revision:"1".into(),
        model_name:"Synthetic three key".into(),product:"factory-test".into(),row_pins:"P1_06".into(),col_pins:"P1_11 P1_13 P1_15".into(),
        row2col:Some(false),wiring_confirmed:true,direct_mode:false,direct_grid:String::new(),direct_low_active:None,positions:"0,0 0,1 0,2".into(),unlock:"0,0 0,2".into(),layers:"A B C".into(),
        ble_profiles:3,layer_capacity:None,catalog_reference:String::new(),diy:true,geometry_digest:String::new(),catalog_digest:String::new(),connector_kind:String::new(),connector_x:String::new(),connector_y:String::new(),connector_z:String::new(),connector_yaw:String::new(),connector_confirmed:false}}
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalDraft {schema:String, draft:Draft}
fn save_draft(path:&Path,draft:&Draft)->Result<(),String>{
    let raw=serde_json::to_vec(&LocalDraft{schema:"tmk.factory-ui-draft.v1".into(),draft:draft.clone()}).map_err(|_|"Cannot encode draft".to_owned())?;
    need(raw.len()<=MAX_JSON,"Draft too large")?;write_new(path,&raw)
}
fn load_draft(path:&Path)->Result<Draft,String>{
    let d:LocalDraft=serde_json::from_slice(&read_bounded(path,MAX_JSON)?).map_err(|_|"Invalid local UI draft".to_owned())?;
    need(d.schema=="tmk.factory-ui-draft.v1","Unsupported local draft version")?;Ok(d.draft)
}

#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Event{
    schema:String,sequence:u32,stage:String,source_sha:String,recipe_sha256:Option<String>,flash_authority:bool,
    root_rebuild_forced:Option<bool>,indeterminate:Option<bool>,network_may_be_required:Option<bool>,
    elapsed_ms:Option<u64>,reason:Option<String>,
}
#[derive(Default)]
struct Progress{last:u32,last_stage:Option<String>,recipe:Option<String>,terminal:Option<String>}
fn payload_receipt_ok(r:&Value)->bool{
    let Some(p)=r.get("loadable_payload") else{return false};
    let Some(bytes)=p["bytes"].as_u64() else{return false};
    let Some(end)=4096u64.checked_add(bytes) else{return false};
    if !(p["schema"]=="tmk.factory-loadable-payload.v1"
        &&p["sha256"].as_str().is_some_and(sha)
        &&bytes>=8&&end<=0xA0000
        &&p["flash_start"].as_u64()==Some(4096)
        &&p["flash_end_exclusive"].as_u64()==Some(end)
        &&p["allowed_flash_end_exclusive"].as_u64()==Some(0xA0000)
        &&r.pointer("/memory_map/flash_high_water").and_then(Value::as_u64)==Some(end)
        &&p["zero_gap_fill"]==true&&p["independent_objcopy_equal"]==true
        &&p["flash_authority"]==false
        &&p.pointer("/verifier/tool").and_then(Value::as_str)==Some("llvm-objcopy")
        &&p.pointer("/verifier/tool_sha256").and_then(Value::as_str).is_some_and(sha)
        &&p.pointer("/verifier/rust_toolchain").and_then(Value::as_str)==Some("1.101.0")
        &&r["payload_verification_ms"].as_u64().is_some()){return false}
    let Some(segments)=p["file_backed_segments"].as_array().filter(|v|!v.is_empty()&&v.len()<=128)else{return false};
    let mut previous=4096;
    for (i,seg) in segments.iter().enumerate(){
        let (Some(a),Some(b))=(seg["start"].as_u64(),seg["end_exclusive"].as_u64())else{return false};
        if a<previous||a>=b||b>end||(i==0&&a!=4096)||!seg["sha256"].as_str().is_some_and(sha){return false}
        previous=b;
    }
    previous==end
}

impl Progress{
    fn accept(&mut self,e:&Event)->Result<(),String>{
        need(e.schema=="tmk.factory-progress.v1"&&e.source_sha==SOURCE&&!e.flash_authority
            &&self.last<64&&e.sequence==self.last+1&&self.terminal.is_none(),"Invalid or stale factory progress")?;
        need(matches!(e.stage.as_str(),"validating_project"|"preparing_source"|"source_prepared"|"validating_source"|"source_validated"|"checking_toolchain"|"toolchain_verified"|"checking_cache"|"cache_locked"|"invalidating_root"|"compiling"|"verifying_output"|"ready_source_only"|"ready_project_only"|"held"|"cancelled"),"Unknown factory progress stage")?;
        let prior=self.last_stage.as_deref();
        let transition=matches!(e.stage.as_str(),"held"|"cancelled")||matches!((prior,e.stage.as_str()),
            (None,"validating_project"|"validating_source")|
            (Some("validating_project"),"preparing_source"|"ready_project_only")|
            (Some("preparing_source"),"source_prepared")|
            (Some("source_prepared"),"validating_source")|
            (Some("validating_source"),"source_validated")|
            (Some("source_validated"),"checking_toolchain")|
            (Some("checking_toolchain"),"toolchain_verified")|
            (Some("toolchain_verified"),"checking_cache")|
            (Some("checking_cache"),"cache_locked")|
            (Some("cache_locked"),"invalidating_root"|"compiling")|
            (Some("invalidating_root"),"compiling")|
            (Some("compiling"),"verifying_output")|
            (Some("verifying_output"),"ready_source_only"));
        need(transition,"Unexpected factory progress transition")?;
        if let Some(d)=&e.recipe_sha256{
            need(sha(d)&&self.recipe.as_ref().is_none_or(|old|old==d),"Recipe changed during build")?;
            self.recipe=Some(d.clone());
        }else{need(self.recipe.is_none(),"Recipe identity disappeared")?}
        need(e.root_rebuild_forced.is_none()||e.stage=="cache_locked","Unexpected cache field")?;
        need(if e.stage=="compiling"{e.indeterminate==Some(true)&&e.network_may_be_required.is_some()}else{e.indeterminate.is_none()&&e.network_may_be_required.is_none()},"Invalid compile progress")?;
        need(e.elapsed_ms.is_none()||e.stage=="ready_source_only","Unexpected timing field")?;
        need(if matches!(e.stage.as_str(),"held"|"cancelled"){e.reason.as_ref().is_some_and(|r|matches!(r.as_str(),"validation_or_build_failed"|"user_interrupt"))}else{e.reason.is_none()},"Invalid progress outcome")?;
        if matches!(e.stage.as_str(),"ready_source_only"|"ready_project_only"|"held"|"cancelled"){self.terminal=Some(e.stage.clone())}
        if matches!(e.stage.as_str(),"ready_project_only"|"ready_source_only"){need(self.recipe.is_some(),"Terminal progress lacks recipe identity")?;}
        self.last=e.sequence;self.last_stage=Some(e.stage.clone());Ok(())
    }
    fn receipt(&self,r:&Value,kind:Kind)->Result<String,String>{
        let digest=match kind{Kind::Validate|Kind::Import=>r.get("project_sha256"),_=>r.pointer("/inputs/project_sha256")}.and_then(Value::as_str).ok_or("Missing build recipe receipt".to_owned())?;
        need(self.recipe.as_deref()==Some(digest)&&sha(digest)&&r["flash_authority"]==false,"Receipt identity or authority mismatch")?;
        match kind{
            Kind::Validate|Kind::Import=>need(self.terminal.as_deref()==Some("ready_project_only")&&r["status"]=="validated"&&r["complete_requested"]==true,"Project validation not proven")?,
            _=>need(self.terminal.as_deref()==Some("ready_source_only")&&r["build_status"]=="compiled-local-unqualified"&&r["prebuilt_reuse"]==false
                &&r.pointer("/inputs/source_commit").and_then(Value::as_str)==Some(SOURCE)
                &&r["elf_sha256"].as_str().is_some_and(sha)&&r["elf_bytes"].as_u64().is_some_and(|n|n>0)&&r["elf_path"].is_string()&&payload_receipt_ok(r),"Local build receipt or independent application payload verification incomplete")?,
        }
        Ok(digest.into())
    }
}

#[derive(Copy,Clone,PartialEq,Eq,Debug)]
enum Kind{Validate,Prepare,Build,Import}
enum Update{Doctor{result:Result<(),String>,details:String,uncertain:bool},Stage(Event),Done{kind:Kind,digest:String,receipt:Value,project:Vec<u8>,scratch_retained:bool},Fail{message:String,details:String,uncertain:bool}}
type FactoryWake=Arc<dyn Fn()+Send+Sync>;
struct Updates{inner:Sender<Update>,wake:Option<FactoryWake>}
fn update_channel(wake:Option<FactoryWake>)->(Updates,Receiver<Update>){
    let (inner,rx)=mpsc::channel();(Updates{inner,wake},rx)
}
fn send(tx:&Updates,u:Update){
    // Publish the typed event before requesting repaint. No wake for a
    // disconnected receiver, and no device/background global event polling.
    if tx.inner.send(u).is_ok(){if let Some(wake)=&tx.wake{wake();}}
}
fn repaint_wake(ctx:&egui::Context)->FactoryWake{
    let ctx=ctx.clone();Arc::new(move||ctx.request_repaint())
}
struct Job{kind:Kind,body:Value,import:Option<Vec<u8>>,expected:Option<String>,source:PathBuf,output:PathBuf,cache:PathBuf,offline:bool}
struct Failure{message:String,details:String,uncertain:bool}
impl From<String> for Failure{fn from(message:String)->Self{Self{message,details:String::new(),uncertain:false}}}
fn group_absent(pid:i32)->bool{unsafe{if libc::kill(-pid,0)==0{false}else{std::io::Error::last_os_error().raw_os_error()==Some(libc::ESRCH)}}}
fn read_log(path:&Path)->String{
    use std::io::{Seek,SeekFrom};
    let Ok(mut f)=File::open(path)else{return String::new()};
    let len=f.metadata().map_or(0,|m|m.len());
    let _=f.seek(SeekFrom::Start(len.saturating_sub(MAX_LOG as u64)));
    let mut raw=Vec::new();let _=f.take(MAX_LOG as u64).read_to_end(&mut raw);
    String::from_utf8_lossy(&raw).chars().map(|c|if c.is_control()&&!matches!(c,'\n'|'\t'){' '}else{c}).collect()
}
fn run_child(work:&Path,label:&str,args:&[String],progress:bool,cancel:&AtomicBool,tx:&Updates)
    ->Result<(Value,Progress),Failure>{
    if cancel.load(Ordering::Acquire){return Err(Failure{message:"Build cancelled. No firmware transfer started.".into(),details:String::new(),uncertain:false})}
    let out=work.join(format!("{label}.out"));let err=work.join(format!("{label}.err"));let ev=work.join(format!("{label}.ndjson"));
    let outfile=OpenOptions::new().create_new(true).write(true).mode(0o600).open(&out).map_err(|_|"Cannot create result stream".to_owned())?;
    let errfile=OpenOptions::new().create_new(true).write(true).mode(0o600).open(&err).map_err(|_|"Cannot create diagnostics stream".to_owned())?;
    let mut cmd=Command::new("python3");
    cmd.args(["-B","-E","-s"]).arg(work.join("tmk_factory_cli.py"));
    if progress{cmd.arg("--progress-file").arg(&ev);}
    cmd.args(args).current_dir(work).stdin(Stdio::null()).stdout(outfile).stderr(errfile).process_group(0);
    let mut child=cmd.spawn().map_err(|_|"Python 3.11+ is not available; install prerequisites explicitly".to_owned())?;
    let started=Instant::now();let pid=child.id() as i32;let mut parser=Progress::default();let mut seen=0;let mut stop=None;let mut error=None;
    let exit=loop{
        let done=child.try_wait().map_err(|_|Failure{message:"Child status unknown; stop and inspect local process".into(),details:String::new(),uncertain:true})?;
        if progress&&ev.exists(){
            match read_bounded(&ev,MAX_JSON){
                Ok(raw)=>{
                    let completed=raw.split_inclusive(|b|*b==b'\n').filter(|line|line.last()==Some(&b'\n')).collect::<Vec<_>>();
                    if completed.len()<seen||completed.len()>64{error=Some("Progress log changed or exceeded bounds".to_owned())}
                    else if error.is_none(){
                        for line in &completed[seen..]{
                            let parsed=serde_json::from_slice::<Event>(line).map_err(|_|"Invalid progress event".to_owned()).and_then(|e|{parser.accept(&e)?;Ok(e)});
                            match parsed{Ok(e)=>{send(tx,Update::Stage(e));seen+=1},Err(e)=>{error=Some(e);break}}
                        }
                    }
                    if done.is_some()&&raw.last()!=Some(&b'\n'){error=Some("Incomplete final progress record".into())}
                },
                Err(e)=>error=Some(e),
            }
        }
        if let Some(status)=done{break status}
        if label=="doctor"&&started.elapsed()>Duration::from_secs(20)&&error.is_none(){error=Some("Build tools check timed out".into());}
        if stop.is_none()&&(cancel.load(Ordering::Acquire)||error.is_some()){
            unsafe{libc::kill(-pid,libc::SIGTERM);}
            stop=Some(Instant::now());
        }
        if let Some(t)=stop{
            if t.elapsed()>Duration::from_secs(2){unsafe{libc::kill(-pid,libc::SIGKILL);}}
            if t.elapsed()>Duration::from_secs(4){return Err(Failure{message:"Compiler stop was not verified; do not start another build".into(),details:read_log(&err),uncertain:true})}
        }
        thread::sleep(Duration::from_millis(35));
    };
    let gone=group_absent(pid);
    if !gone{return Err(Failure{message:"Compiler process group did not close; do not start another build".into(),details:read_log(&err),uncertain:true})}
    if let Some(message)=error{return Err(Failure{message,details:read_log(&err),uncertain:false})}
    if stop.is_some()||cancel.load(Ordering::Acquire){return Err(Failure{message:"Build cancelled. No firmware transfer started.".into(),details:read_log(&err),uncertain:false})}
    if !exit.success(){return Err(Failure{message:"Check the selected recipe and installed build tools, then retry explicitly.".into(),details:read_log(&err),uncertain:false})}
    let v=serde_json::from_slice(&read_bounded(&out,MAX_JSON)?).map_err(|_|"Invalid final source receipt".to_owned())?;
    Ok((v,parser))
}
fn settle_workspace(workspace:Option<&Path>,uncertain:bool)->bool{
    workspace.is_some_and(|p|uncertain||fs::remove_dir_all(p).is_err())
}
fn doctor_receipt_ok(v:&Value)->bool{
    v["status"]=="toolchain-present"&&v["flash_authority"]==false
        &&v.pointer("/actual_tools/rustc_verbose").and_then(Value::as_str).is_some_and(|x|x.lines().any(|l|l=="release: 1.101.0")&&x.lines().any(|l|l=="host: x86_64-unknown-linux-gnu"))
        &&v.pointer("/actual_tools/rustc_sha256").and_then(Value::as_str).is_some_and(sha)
        &&v.pointer("/actual_tools/flip_link").and_then(Value::as_str)==Some("0.1.12")
        &&v.pointer("/actual_tools/flip_link_sha256").and_then(Value::as_str).is_some_and(sha)
        &&v.pointer("/actual_tools/gcc_version").and_then(Value::as_str).is_some_and(|x|!x.is_empty())
        &&v.pointer("/payload_verifier/tool").and_then(Value::as_str)==Some("llvm-objcopy")
        &&v.pointer("/payload_verifier/tool_sha256").and_then(Value::as_str).is_some_and(sha)
        &&v.pointer("/payload_verifier/tool_version").and_then(Value::as_str).is_some_and(|x|!x.is_empty())
        &&v.pointer("/payload_verifier/rust_toolchain").and_then(Value::as_str)==Some("1.101.0")
}
fn doctor_hint(message:&str,details:&str)->String{
    let d=details;
    let hint=if message.contains("cancelled"){ "Check cancelled. Run it again when ready." }
    else if message.contains("timed out"){ "The installed tools did not respond. Check your local toolchain and retry." }
    else if message.contains("Python 3.11")||d.contains("No module named 'tomllib'"){ "Install Python 3.11 or newer using your system package manager." }
    else if d.contains("Missing prerequisite: rustup")||d.contains("Missing prerequisite: rustc")||d.contains("Missing prerequisite: cargo")||d.contains("exact Rust version is not installed")||d.contains("installed compiler identity mismatch"){ "Install Rust through rustup, then run: rustup toolchain install 1.101.0" }
    else if d.contains("missing exact ARM target"){ "Run: rustup target add thumbv7em-none-eabihf --toolchain 1.101.0" }
    else if d.contains("Missing prerequisite: flip-link")||d.contains("flip-link installed package version mismatch")||d.contains("missing bounded Cargo installed package receipt")||d.contains("flip-link PATH does not match Cargo installation"){ "Install or repair flip-link 0.1.12 in your Rust tools: cargo +1.101.0 install flip-link --version 0.1.12 --locked" }
    else if d.contains("Missing prerequisite: arm-none-eabi-gcc"){ "Install ARM embedded GCC and newlib using your system package manager." }
    else if d.contains("installed llvm-tools component"){ "Run: rustup component add llvm-tools --toolchain 1.101.0" }
    else { "Check the installed toolchain in Technical details, then run Check build tools again." };
    hint.into()
}
fn work_doctor(cancel:Arc<AtomicBool>,tx:Updates){
    let mut workspace=None;
    let result=(||->Result<(),Failure>{
        let work=fresh_workspace()?;workspace=Some(work.clone());
        for (name,data) in SCRIPTS{write_new(&work.join(name),data)?}
        // Doctor checks installed tool identities only; no recipe, cache,
        // project, dependency resolution, owner command or compilation.
        let (r,_)=run_child(&work,"doctor",&["doctor".into()],false,&cancel,&tx)?;
        need(doctor_receipt_ok(&r),"Build tools receipt was incomplete")?;Ok(())
    })();
    let uncertain=result.as_ref().err().is_some_and(|e|e.uncertain);
    let retained=settle_workspace(workspace.as_deref(),uncertain);
    let (result,details)=match result{Ok(())=>(Ok(()),String::new()),Err(e)=>(Err(doctor_hint(&e.message,&e.details)),format!("{}\n{}",e.message,e.details))};
    send(&tx,Update::Doctor{result,details:if retained{format!("{details}\nPrivate temporary check retained for inspection.")}else{details},uncertain});
}
fn work(job:Job,cancel:Arc<AtomicBool>,tx:Updates){
    let mut workspace=None;
    let result=(||->Result<(String,Value,Vec<u8>),Failure>{
        let work=fresh_workspace()?;workspace=Some(work.clone());
        for (name,data) in SCRIPTS{write_new(&work.join(name),data)?}
        if job.kind==Kind::Import{
            let raw=job.import.ok_or("No recovery recipe selected".to_owned())?;
            let p=work.join("import.json");write_new(&p,&raw)?;
            let (receipt,parser)=run_child(&work,"inspect",&["inspect".into(),p.to_string_lossy().into_owned()],true,&cancel,&tx)?;
            let got=parser.receipt(&receipt,job.kind)?;return Ok((got,receipt,raw))
        }
        let body=serde_json::to_vec(&job.body).map_err(|_|"Cannot encode project".to_owned())?;
        write_new(&work.join("body.json"),&body)?;
        let body_path=work.join("body.json").to_string_lossy().to_string();
        let project=work.join("project.json").to_string_lossy().to_string();
        let (sealed,_)=run_child(&work,"seal",&["seal".into(),body_path,project.clone()],false,&cancel,&tx)?;
        let digest=sealed["project_sha256"].as_str().filter(|x|sha(x)).ok_or("Invalid sealed project receipt".to_owned())?.to_owned();
        if let Some(expected)=&job.expected{need(expected==&digest,"Recipe changed since validation")?}
        let path=|p:&Path|p.to_string_lossy().to_string();
        let source=if job.kind==Kind::Prepare&&job.source.as_os_str().is_empty(){materialize_template(&work)?}else{job.source.clone()};
        let args=match job.kind{
            Kind::Validate=>vec!["validate".into(),"--complete".into(),project.clone()],
            Kind::Import=>unreachable!(),
            Kind::Prepare=>{let mut a=vec!["prepare".into(),project.clone(),"--source".into(),path(&source),"--output".into(),path(&job.output),"--cache".into(),path(&job.cache)];if job.offline{a.push("--offline".into())}a},
            Kind::Build=>{
                // Verify selected staged project's digest using the same CLI before compiling.
                let (existing,_)=run_child(&work,"existing",&["validate".into(),"--complete".into(),path(&job.output.join("project.json"))],false,&cancel,&tx)?;
                need(existing["project_sha256"].as_str()==Some(digest.as_str()),"Staged source belongs to a different recipe")?;
                let mut a=vec!["build".into(),path(&job.output),"--cache".into(),path(&job.cache)];if job.offline{a.push("--offline".into())}a
            }
        };
        let (receipt,parser)=run_child(&work,"primary",&args,true,&cancel,&tx)?;
        let got=parser.receipt(&receipt,job.kind)?;
        need(got==digest,"Final receipt belongs to another recipe")?;
        if matches!(job.kind,Kind::Prepare|Kind::Build){
            let defined=job.body["keymap"].as_array().ok_or("Missing defined layers".to_owned())?.len() as u64;
            let allocated=job.body.pointer("/features/layer_capacity").and_then(Value::as_u64).unwrap_or(defined);
            need(receipt.pointer("/layer_allocation/defined_layers").and_then(Value::as_u64)==Some(defined)&&receipt.pointer("/layer_allocation/allocated_layers").and_then(Value::as_u64)==Some(allocated)&&receipt.pointer("/layer_allocation/reserved_transparent_layers").and_then(Value::as_u64)==Some(allocated-defined)&&receipt.pointer("/layer_allocation/runtime_reallocation")==Some(&Value::Bool(false)),"Layer allocation receipt mismatch")?;
            need(receipt.pointer("/memory_map/schema").and_then(Value::as_str)==Some("tmk.factory-memory-map.v1"),"Missing independent ELF memory map receipt")?;
            if job.body.pointer("/matrix/matrix_type").and_then(Value::as_str)==Some("direct_pin"){
                let grid=job.body.pointer("/matrix/direct_pins").and_then(Value::as_array).ok_or("Missing direct GPIO grid".to_owned())?;
                let rows=grid.len();let cols=grid.first().and_then(Value::as_array).ok_or("Missing direct columns".to_owned())?.len();
                let count=job.body.pointer("/layout/positions").and_then(Value::as_array).ok_or("Missing populated positions".to_owned())?.len();
                let pol=job.body.pointer("/matrix/direct_pin_low_active").and_then(Value::as_bool).ok_or("Missing direct polarity".to_owned())?;
                let expected=json!({"mode":"direct_pin","rows":rows,"cols":cols,"populated_switches":count,"holes":rows*cols-count,
                    "polarity":if pol{"active_low"}else{"active_high"},"physical_wiring_verified":false,"flash_authority":false});
                need(receipt.get("wiring_summary")==Some(&expected),"Direct GPIO build receipt mismatch")?;
            }else{need(receipt.get("wiring_summary").is_none(),"Unexpected direct GPIO receipt")?;}
        }
        Ok((digest,receipt,read_bounded(Path::new(&project),MAX_JSON)?))
    })();
    // This private temporary job contains a copy of the user's keymap.
    // Remove only after verified termination. Never delete selected staged
    // source, cache or explicitly saved recovery recipe.
    let uncertain=result.as_ref().err().is_some_and(|e|e.uncertain);
    let scratch_retained=settle_workspace(workspace.as_deref(),uncertain);
    match result{
        Ok((digest,receipt,project))=>send(&tx,Update::Done{kind:job.kind,digest,receipt,project,scratch_retained}),
        Err(e)=>send(&tx,Update::Fail{message:e.message,details:if scratch_retained{format!("{}\nPrivate temporary job retained for inspection.",e.details)}else{e.details},uncertain:e.uncertain})
    }
}

#[derive(Clone)]
struct ManagedPaths{
    home:PathBuf,data_base:PathBuf,cache_base:PathBuf,
    draft:PathBuf,recovery:PathBuf,output:PathBuf,cache:PathBuf,
}
#[derive(Copy,Clone)]
enum LocalKind{Draft,Recovery,Source,Cache}
fn safe_owned_dir(path:&Path,private:bool)->Result<(),String>{
    let m=fs::symlink_metadata(path).map_err(|_|"Local folder unavailable".to_owned())?;
    let uid=unsafe{libc::geteuid()};
    need(m.is_dir()&&!m.file_type().is_symlink()&&m.uid()==uid&&m.mode()&0o022==0
        &&path.canonicalize().as_ref().is_ok_and(|p|p==path),"Local folder is not an owned, non-symlink directory")?;
    if private{need(m.mode()&0o077==0,"Factory folder must be private (0700)")?}Ok(())
}
fn make_private_dir(path:&Path)->Result<(),String>{
    match fs::DirBuilder::new().mode(0o700).create(path){
        Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(_)=>return Err("Cannot create private factory folder".into())
    }
    safe_owned_dir(path,true)
}
fn ensure_xdg_base(home:&Path,base:&Path)->Result<(),String>{
    if fs::symlink_metadata(base).is_ok(){return safe_owned_dir(base,false)}
    // Only create missing XDG base components below the verified home.
    // An external custom XDG base must already exist; no arbitrary mkdir.
    safe_owned_dir(home,false)?;
    let relative=base.strip_prefix(home).map_err(|_|"Choose an existing local data/cache base".to_owned())?;
    let mut path=home.to_owned();
    for c in relative.components(){
        let std::path::Component::Normal(name)=c else{return Err("Invalid local data/cache base".into())};
        path.push(name);
        if fs::symlink_metadata(&path).is_ok(){safe_owned_dir(&path,false)?}else{make_private_dir(&path)?;}
    }
    Ok(())
}
impl ManagedPaths{
    fn derive(home:PathBuf,data_base:PathBuf,cache_base:PathBuf,tag:&str)->Result<Self,String>{
        need(!tag.is_empty()&&tag.len()<=64&&tag.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-'),"Invalid local project tag")?;
        for p in [&home,&data_base,&cache_base]{need(p.is_absolute()&&p.to_str().is_some()&&!p.components().any(|c|matches!(c,std::path::Component::ParentDir)),"Invalid managed local path")?;}
        let data=data_base.join("ticklemykeys-factory");
        let cache=cache_base.join("ticklemykeys-factory");
        Ok(Self{home,data_base,cache_base,draft:data.join("drafts").join(format!("{tag}.json")),
            recovery:data.join("recipes").join(format!("{tag}.json")),output:data.join("sources").join(tag),cache})
    }
    fn from_env()->Result<Self,String>{
        let home=PathBuf::from(std::env::var_os("HOME").ok_or("Local home unavailable".to_owned())?);
        let xdg=|name:&str,fallback:PathBuf|std::env::var_os(name).map(PathBuf::from).filter(|p|p.is_absolute()).unwrap_or(fallback);
        let data=xdg("XDG_DATA_HOME",home.join(".local/share"));let cache=xdg("XDG_CACHE_HOME",home.join(".cache"));
        Self::derive(home,data,cache,&new_uuid()?)
    }
    fn path(&self,kind:LocalKind)->&Path{
        match kind{LocalKind::Draft=>&self.draft,LocalKind::Recovery=>&self.recovery,LocalKind::Source=>&self.output,LocalKind::Cache=>&self.cache}
    }
    fn reserve(&mut self,kind:LocalKind,fresh:bool)->Result<PathBuf,String>{
        if matches!(kind,LocalKind::Cache){
            ensure_xdg_base(&self.home,&self.cache_base)?;make_private_dir(&self.cache)?;return Ok(self.cache.clone())
        }
        ensure_xdg_base(&self.home,&self.data_base)?;
        let root=self.data_base.join("ticklemykeys-factory");make_private_dir(&root)?;
        let dir=self.path(kind).parent().ok_or("Invalid factory local path".to_owned())?.to_owned();
        make_private_dir(&dir)?;
        if fresh&&fs::symlink_metadata(self.path(kind)).is_ok(){
            let tag=new_uuid()?;
            let new=if matches!(kind,LocalKind::Source){dir.join(tag)}else{dir.join(format!("{tag}.json"))};
            need(fs::symlink_metadata(&new).is_err(),"New local factory path already exists")?;
            match kind{LocalKind::Draft=>self.draft=new,LocalKind::Recovery=>self.recovery=new,LocalKind::Source=>self.output=new,LocalKind::Cache=>unreachable!()}
        }
        Ok(self.path(kind).to_owned())
    }
}

pub struct FactoryPanel{
    pub draft:Draft,pub draft_path:String,pub recovery_path:String,pub selected_label:String,pub source_path:String,pub output_path:String,pub cache_path:String,pub offline:bool,
    validated:Option<(Value,String,Vec<u8>)>,running:Option<Receiver<Update>>,cancel:Option<Arc<AtomicBool>>,worker:Option<thread::JoinHandle<()>>,
    active_body:Option<Value>,stage:String,notice:String,details:String,receipt:Option<Value>,blocked:bool,managed:Option<ManagedPaths>,doctor_result:Option<Result<(),String>>,checking_doctor:bool,
}
impl Default for FactoryPanel{
    fn default()->Self{let managed=ManagedPaths::from_env().ok();
        let path=|m:&Option<ManagedPaths>,k|m.as_ref().map(|v|v.path(k).to_string_lossy().into_owned()).unwrap_or_default();
        Self{draft:Draft::default(),draft_path:path(&managed,LocalKind::Draft),recovery_path:path(&managed,LocalKind::Recovery),selected_label:String::new(),source_path:String::new(),output_path:path(&managed,LocalKind::Source),cache_path:path(&managed,LocalKind::Cache),offline:false,
        validated:None,running:None,cancel:None,worker:None,active_body:None,stage:String::new(),notice:"Create a DIY project or select a saved draft.".into(),details:String::new(),receipt:None,blocked:false,managed,doctor_result:None,checking_doctor:false}}
}
impl Drop for FactoryPanel{
    fn drop(&mut self){
        if let Some(c)=&self.cancel{c.store(true,Ordering::Release)}
        if let Some(worker)=self.worker.take(){
            // Normal window close lets the scoped process-group cancellation
            // finish. Never block indefinitely if process status is unknown.
            let until=Instant::now()+Duration::from_secs(5);
            while !worker.is_finished()&&Instant::now()<until{thread::sleep(Duration::from_millis(25));}
            if worker.is_finished(){let _=worker.join();}
        }
    }
}
fn absolute(s:&str)->Result<PathBuf,String>{
    let p=PathBuf::from(s);
    need(p.is_absolute()&&!p.components().any(|c|matches!(c,std::path::Component::ParentDir)),"Choose an absolute local path without parent-directory segments")?;Ok(p)
}
fn display(stage:&str)->&str{
    match stage{"validating_project"=>"Checking project","preparing_source"=>"Preparing local source","source_prepared"=>"Source prepared",
        "validating_source"=>"Verifying pinned source","source_validated"=>"Source verified","checking_toolchain"=>"Checking installed tools","toolchain_verified"=>"Tools verified",
        "checking_cache"=>"Checking private build cache","cache_locked"=>"Build cache acquired","invalidating_root"=>"Rebuilding changed application",
        "compiling"=>"Compiling firmware source","verifying_output"=>"Verifying local build receipt","ready_source_only"=>"Checking final receipt",
        "ready_project_only"=>"Checking validation receipt","held"=>"Setup needs attention","cancelled"=>"Cancelling",_=>""}
}
impl FactoryPanel{
    pub fn busy(&self)->bool{self.running.is_some()}
    fn local_target(&mut self,kind:LocalKind,fresh:bool)->Result<PathBuf,String>{
        let field=match kind{LocalKind::Draft=>&mut self.draft_path,LocalKind::Recovery=>&mut self.recovery_path,LocalKind::Source=>&mut self.output_path,LocalKind::Cache=>&mut self.cache_path};
        let path=absolute(field)?;
        let Some(m)=self.managed.as_mut()else{return Ok(path)};
        if m.path(kind)!=path{return Ok(path)}
        let path=m.reserve(kind,fresh)?;*field=path.to_string_lossy().into_owned();Ok(path)
    }
    fn check_tools(&mut self,ctx:&egui::Context){
        if self.busy()||self.blocked{return}
        let (tx,rx)=update_channel(Some(repaint_wake(ctx)));let cancel=Arc::new(AtomicBool::new(false));let handle=cancel.clone();
        self.running=Some(rx);self.cancel=Some(cancel);self.active_body=None;self.stage="checking_toolchain".into();self.notice="Checking installed tools only…".into();self.details.clear();self.doctor_result=None;self.checking_doctor=true;
        self.worker=Some(thread::spawn(move||work_doctor(handle,tx)));ctx.request_repaint();
    }
    fn start(&mut self,kind:Kind,ctx:&egui::Context){
        if self.busy()||self.blocked{return}
        let body=match self.draft.body(){Ok(b)=>b,Err(e)=>{self.notice=e;return}};
        let expected=if kind==Kind::Validate{None}else{
            match &self.validated{Some((old,d,_))if *old==body=>Some(d.clone()),_=>{self.notice="Validate the current project first.".into();return}}
        };
        let paths=(||->Result<_,String>{
            if kind==Kind::Validate{return Ok((PathBuf::new(),PathBuf::new(),PathBuf::new()))}
            let output=self.local_target(LocalKind::Source,kind==Kind::Prepare)?;let cache=self.local_target(LocalKind::Cache,false)?;
            let source=if kind==Kind::Prepare&&!self.source_path.trim().is_empty(){absolute(&self.source_path)?}else{PathBuf::new()};
            Ok((source,output,cache))
        })();
        let (source,output,cache)=match paths{Ok(v)=>v,Err(e)=>{self.notice=e;return}};
        let job=Job{kind,body:body.clone(),import:None,expected,source,output,cache,offline:self.offline};
        let (tx,rx)=update_channel(Some(repaint_wake(ctx)));let cancel=Arc::new(AtomicBool::new(false));let handle=cancel.clone();
        self.running=Some(rx);self.cancel=Some(cancel);self.active_body=Some(body);self.stage="validating_project".into();self.notice="Working locally…".into();self.receipt=None;self.details.clear();
        if kind==Kind::Validate{self.validated=None;}
        self.worker=Some(thread::spawn(move||work(job,handle,tx)));ctx.request_repaint();
    }
    /// Selection is a local display label, not controller identity or automatic wiring.
    pub fn for_selected_board(label:&str)->Self{
        let mut panel=Self::default();
        panel.selected_label=label.chars().filter(|c|!c.is_control()).take(80).collect();
        panel.notice="Complete the physical model and wiring fields. Nothing is read from or written to your keyboard.".into();
        panel
    }
    fn import_recovery(&mut self,ctx:&egui::Context){
        if self.busy()||self.blocked{return}
        let raw=match absolute(&self.recovery_path).and_then(|p|read_bounded(&p,MAX_JSON)){Ok(v)=>v,Err(e)=>{self.notice=e;return}};
        let job=Job{kind:Kind::Import,body:Value::Null,import:Some(raw),expected:None,source:PathBuf::new(),output:PathBuf::new(),cache:PathBuf::new(),offline:true};
        let (tx,rx)=update_channel(Some(repaint_wake(ctx)));let cancel=Arc::new(AtomicBool::new(false));let handle=cancel.clone();
        self.running=Some(rx);self.cancel=Some(cancel);self.active_body=None;self.stage="validating_project".into();self.notice="Checking recovery recipe locally…".into();self.details.clear();
        self.worker=Some(thread::spawn(move||work(job,handle,tx)));ctx.request_repaint();
    }
    fn save_recovery(&mut self){
        let raw=match (&self.validated,self.draft.body()){(Some((old,_,raw)),Ok(body))if old==&body=>raw.clone(),_=>{self.notice="Validate this exact project first.".into();return}};
        self.notice=match self.local_target(LocalKind::Recovery,true).and_then(|p|write_new(&p,&raw)){Ok(())=>"Recovery recipe saved locally. You can open it on another computer.".into(),Err(e)=>e};
    }
    fn poll(&mut self){
        let mut end=false;
        if let Some(rx)=&self.running{loop{
            match rx.try_recv(){
                Ok(Update::Doctor{result,details,uncertain})=>{self.notice=if result.is_ok(){"Installed build tools checked. A build may still need dependencies.".into()}else{"Build tools need attention.".into()};self.doctor_result=Some(result);self.details=details;self.blocked=uncertain;end=true;break},
                Ok(Update::Stage(e))=>self.stage=e.stage,
                Ok(Update::Done{kind,digest,receipt,project,scratch_retained})=>{
                    if kind==Kind::Import{match Draft::from_body(&receipt["body"]){Ok(d)=>{self.draft=d;self.validated=Some((receipt["body"].clone(),digest,project));self.notice="Recovery recipe opened. Recheck the actual board wiring before building.".into();self.draft.wiring_confirmed=false;self.draft.connector_confirmed=false;self.validated=None;self.receipt=None},Err(e)=>self.notice=e}}
                    else{if kind==Kind::Validate{if let Some(body)=self.active_body.take(){self.validated=Some((body,digest,project));}}
                        self.notice=if kind==Kind::Validate{"Project validated. Build source when ready.".into()}else{"Local source compiled. No firmware was flashed.".into()};self.receipt=Some(receipt);}
                    if scratch_retained{self.details="Private temporary job could not be removed.".into();}
                    end=true;break},
                Ok(Update::Fail{message,details,uncertain})=>{self.notice=message;self.details=details;self.blocked=uncertain;end=true;break},
                Err(mpsc::TryRecvError::Empty)=>break,
                Err(mpsc::TryRecvError::Disconnected)=>{self.notice="Worker ended without verified result. Stop and inspect local process.".into();self.blocked=true;end=true;break}
            }
        }}
        if end{self.running=None;self.cancel=None;self.active_body=None;self.checking_doctor=false;
            if let Some(worker)=self.worker.take(){if worker.join().is_err(){self.blocked=true;self.notice="Worker ended unexpectedly. Stop and inspect local process.".into();}}
        }
    }
    fn identity_card(&mut self,ui:&mut egui::Ui){
        card(ui,"01","Keyboard",|ui|{
            ui.horizontal(|ui|{if ui.selectable_label(self.draft.diy,"DIY").clicked(){self.draft.diy=true;}
                if ui.selectable_label(!self.draft.diy,"Catalog model").clicked(){self.draft.diy=false;}});
            if self.draft.diy{
                ui.horizontal(|ui|{if ui.button("New local model ID").clicked(){match new_uuid(){Ok(s)=>self.draft.model_uuid=s,Err(e)=>self.notice=e}}ui.label(egui::RichText::new("Not a controller serial").color(bench::dim()));});
                field(ui,"Model ID",&mut self.draft.model_uuid);
                field(ui,"Name",&mut self.draft.model_name);field(ui,"Part number",&mut self.draft.part);field(ui,"Revision",&mut self.draft.revision);field(ui,"USB / BT name",&mut self.draft.product);
            }else{
                egui::ComboBox::from_id_salt("factory_catalog_ref").selected_text(if self.draft.catalog_reference.is_empty(){"Select reference"}else{&self.draft.catalog_reference})
                    .show_ui(ui,|ui|{for n in ["PortaJohn","Shortblock","SAM Rev 1","Wyatt Macro15"]{ui.selectable_value(&mut self.draft.catalog_reference,n.into(),n);}});
                ui.label(egui::RichText::new("Reference only. Catalog identity not registered for automatic firmware generation.").color(bench::dim()));
            }
        });
    }
    fn geometry_card(&mut self,ui:&mut egui::Ui){
        card(ui,"06","USB connector · optional",|ui|{
            ui.label(egui::RichText::new("Local metadata, not a verified catalog entry. +X right, +Y away, +Z up from the board's mechanical datum.").color(bench::dim()));
            egui::ComboBox::from_id_salt("factory_connector").selected_text(if self.draft.connector_kind.is_empty(){"Not measured"}else{&self.draft.connector_kind}).show_ui(ui,|ui|{
                for (kind,label) in [("","Not measured"),("usb-c","USB-C"),("micro-usb","Micro USB"),("mini-usb","Mini USB"),("usb-a","USB-A")]{ui.selectable_value(&mut self.draft.connector_kind,kind.into(),label);}
            });
            if !self.draft.connector_kind.is_empty(){
                field(ui,"X (µm)",&mut self.draft.connector_x);field(ui,"Y (µm)",&mut self.draft.connector_y);field(ui,"Z (optional µm)",&mut self.draft.connector_z);field(ui,"Yaw (mdeg CCW)",&mut self.draft.connector_yaw);
                ui.checkbox(&mut self.draft.connector_confirmed,"I measured this connector at its mating plane");
            }else if ui.button("Clear connector fields").clicked(){self.draft.connector_x.clear();self.draft.connector_y.clear();self.draft.connector_z.clear();self.draft.connector_yaw.clear();self.draft.connector_confirmed=false;}
            ui.collapsing("Geometry reference (optional)",|ui|{
                path_field(ui,"Local geometry SHA-256",&mut self.draft.geometry_digest);
                if !self.draft.catalog_digest.is_empty(){ui.label("Imported catalog digest, unverified locally.");path_field(ui,"Catalog manifest SHA-256",&mut self.draft.catalog_digest);}
                ui.label("SVG stays off device; a digest is not proof of CAD alignment.");
            });
        });
    }
    fn wiring_card(&mut self,ui:&mut egui::Ui){
        card(ui,"02","Wiring · nRF52840",|ui|{
            ui.horizontal(|ui|{
                if ui.selectable_value(&mut self.draft.direct_mode,false,"Diode matrix").changed(){self.draft.wiring_confirmed=false;}
                if ui.selectable_value(&mut self.draft.direct_mode,true,"Direct GPIO").changed(){self.draft.wiring_confirmed=false;}
            });
            if self.draft.direct_mode{
                ui.label(egui::RichText::new("One GPIO per switch · one line per row · - for a hole").color(bench::dim()));
                if ui.add(egui::TextEdit::multiline(&mut self.draft.direct_grid).desired_width(f32::INFINITY).desired_rows(3).font(bench::mono(13.))).changed(){self.draft.wiring_confirmed=false;}
                ui.label(egui::RichText::new("Verified switch polarity").color(bench::dim()));
                ui.horizontal_wrapped(|ui|{
                    if ui.selectable_value(&mut self.draft.direct_low_active,Some(true),"Active low · GND").changed(){self.draft.wiring_confirmed=false;}
                    if ui.selectable_value(&mut self.draft.direct_low_active,Some(false),"Active high · verified logic rail").changed(){self.draft.wiring_confirmed=false;}
                });
                ui.label(egui::RichText::new("Confirm the actual GPIO pins, switch connections and controller logic rail. No board pinout is inferred.").color(bench::dim()));
                ui.checkbox(&mut self.draft.wiring_confirmed,"I checked the actual GPIO wiring and polarity");
            }else{
                field(ui,"Row GPIO pins",&mut self.draft.row_pins);field(ui,"Column GPIO pins",&mut self.draft.col_pins);
                ui.label(egui::RichText::new("Diode direction").color(bench::dim()));
                ui.horizontal(|ui|{ui.selectable_value(&mut self.draft.row2col,Some(false),"Column to row");ui.selectable_value(&mut self.draft.row2col,Some(true),"Row to column");});
                ui.checkbox(&mut self.draft.wiring_confirmed,"I checked the actual wiring and diode direction");
            }
        });
    }
    fn layout_card(&mut self,ui:&mut egui::Ui){
        card(ui,"03","Positions & keys",|ui|{
            if self.draft.direct_mode{
                if ui.button("Fill from wiring").clicked(){match direct_grid(&self.draft.direct_grid){
                    Ok((_,pos))=>self.draft.positions=pos.iter().map(|[r,c]|format!("{r},{c}")).collect::<Vec<_>>().join(" "),
                    Err(e)=>self.notice=e,
                }}
            }else if ui.button("Fill rectangular matrix").clicked(){let r=words(&self.draft.row_pins).len();let c=words(&self.draft.col_pins).len();
                if r>0&&r<=8&&c>0&&c<=12{self.draft.positions=(0..r).flat_map(|x|(0..c).map(move|y|format!("{x},{y}"))).collect::<Vec<_>>().join(" ")}else{self.notice="Enter supported rows and columns first.".into()}}
            path_field(ui,"Populated row,column pairs",&mut self.draft.positions);
            path_field(ui,"Two unlock key positions",&mut self.draft.unlock);
            ui.label(egui::RichText::new("One layer per line · key names in row/column order").color(bench::dim()));
            ui.add(egui::TextEdit::multiline(&mut self.draft.layers).desired_width(f32::INFINITY).desired_rows(3).font(bench::mono(13.)));
            ui.horizontal(|ui|{ui.label("Bluetooth profiles");ui.add(egui::DragValue::new(&mut self.draft.ble_profiles).range(1..=5));});
            let defined=self.draft.layers.lines().filter(|line|!line.trim().is_empty()).count();
            let mut reserve=self.draft.layer_capacity.is_some();
            if ui.checkbox(&mut reserve,"Reserve extra compiled layers").changed(){self.draft.layer_capacity=if reserve{Some(((defined as u32).saturating_add(1)).clamp(1,8))}else{None};}
            if let Some(cap)=self.draft.layer_capacity.as_mut(){ui.horizontal(|ui|{ui.label("Allocated slots");ui.add(egui::DragValue::new(cap).range((defined as u32).clamp(1,8)..=8));});
                ui.label(egui::RichText::new("Unused slots are transparent defaults. Extra slots consume memory; existing settings may reset if later flashed.").color(bench::dim()));}
            else{ui.label(egui::RichText::new(format!("Default: {defined} defined layer(s), no extra slots.")).color(bench::dim()));}
        });
    }
    fn draft_card(&mut self,ui:&mut egui::Ui){
        card(ui,"04","Draft & validation",|ui|{
            if self.managed.is_some(){ui.label(egui::RichText::new("Private local drafts and recovery recipes").color(bench::dim()));
                ui.collapsing("Choose files / advanced paths",|ui|{path_field(ui,"Local draft file",&mut self.draft_path);path_field(ui,"Portable recovery recipe file",&mut self.recovery_path);});}
            else{path_field(ui,"Local draft file",&mut self.draft_path);path_field(ui,"Portable recovery recipe file",&mut self.recovery_path);}
            ui.horizontal_wrapped(|ui|{
                if ui.button("Save new draft").clicked(){self.notice=match self.local_target(LocalKind::Draft,true).and_then(|p|save_draft(&p,&self.draft)){Ok(())=>"Draft saved locally.".into(),Err(e)=>e};}
                if ui.button("Load draft").clicked(){match absolute(&self.draft_path).and_then(|p|load_draft(&p)){Ok(d)=>{self.draft=d;self.validated=None;self.notice="Draft loaded.".into()},Err(e)=>self.notice=e}}
                if ui.button(egui::RichText::new("Validate project").color(bench::accent())).clicked(){self.start(Kind::Validate,ui.ctx())}
            });
            ui.horizontal_wrapped(|ui|{let valid=self.validated.as_ref().is_some_and(|(old,_,_)|self.draft.body().as_ref().is_ok_and(|b|b==old));
                if ui.add_enabled(valid,egui::Button::new("Save recovery recipe")).clicked(){self.save_recovery();}if ui.button("Open recovery recipe").clicked(){self.import_recovery(ui.ctx());}});
            ui.label(egui::RichText::new("Includes the keymap and local metadata; no Bluetooth bonds, controller ID or flashing permission.").color(bench::dim()));
        });
    }
    fn build_card(&mut self,ui:&mut egui::Ui){
        card(ui,"05","Local build",|ui|{
            ui.label(egui::RichText::new("Built-in pinned firmware source").color(bench::accent()));
            if self.managed.is_some(){ui.label(egui::RichText::new("Local source and private build cache are managed automatically.").color(bench::dim()));
                ui.collapsing("Advanced build paths",|ui|{path_field(ui,"Exact pinned checkout (optional)",&mut self.source_path);path_field(ui,"New source directory",&mut self.output_path);path_field(ui,"Private build cache",&mut self.cache_path);});}
            else{path_field(ui,"Exact pinned checkout (optional)",&mut self.source_path);path_field(ui,"New source directory",&mut self.output_path);path_field(ui,"Private build cache",&mut self.cache_path);}
            ui.checkbox(&mut self.offline,"Offline mode (cached dependencies only)");
            ui.label(egui::RichText::new("First build may download pinned public dependencies. Build tools must already be installed.").color(bench::dim()));
            if ui.button(if self.doctor_result.as_ref().is_some_and(Result::is_err){"Recheck build tools"}else{"Check build tools"}).clicked(){self.check_tools(ui.ctx());}
            
            ui.collapsing("Build prerequisites",|ui|{ui.label("Python 3.11+, Rust 1.101.0, ARM target, flip-link 0.1.12, ARM GCC/newlib, libclang and llvm-tools. Install explicitly, then check again. No tools are installed by Workbench.");});
            let valid=self.validated.as_ref().is_some_and(|(old,_,_)|self.draft.body().as_ref().is_ok_and(|b|b==old));
            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(valid,egui::Button::new(egui::RichText::new("Prepare & build").color(bench::accent()))).clicked(){self.start(Kind::Prepare,ui.ctx())}
                if ui.add_enabled(valid&&absolute(&self.output_path).is_ok_and(|p|p.join("project.json").is_file()&&p.join("source-receipt.json").is_file()),egui::Button::new("Build staged source")).clicked(){self.start(Kind::Build,ui.ctx())}
            });
        });
    }
    pub fn show(&mut self,ctx:&egui::Context,ui:&mut egui::Ui){
        self.poll();
        ui.horizontal_wrapped(|ui|{
            ui.label(egui::RichText::new("Build firmware source").font(bench::display(28.)).color(bench::ink()));
            ui.label(egui::RichText::new("SOURCE ONLY").font(bench::mono_bold(11.)).color(bench::accent()));
        });
        ui.label(egui::RichText::new("Create a portable project and local build. No keyboard connection or flashing.").color(bench::dim()).size(14.));
        if !self.selected_label.is_empty(){ui.label(format!("Selected board: {} · local context only",self.selected_label));}
        ui.add_space(8.);
        egui::Frame::new().fill(bench::raised()).stroke(egui::Stroke::new(1.,bench::etch_soft())).corner_radius(10).inner_margin(12).show(ui,|ui|{
            ui.set_min_width((ui.available_width()-12.).max(1.));
            ui.horizontal_wrapped(|ui|{
                if self.busy(){
                    if std::env::var("TMK_REDUCE_MOTION").ok().as_deref()!=Some("1"){ui.spinner();}
                    ui.label(egui::RichText::new(display(&self.stage)).strong().color(bench::cyan()));
                }
                if self.notice=="Build tools need attention."&&!self.busy(){if let Some(Err(hint))=&self.doctor_result{ui.label("Build tools:");ui.label(hint);}else{ui.label(&self.notice);}}else{ui.label(&self.notice);}
                if self.busy()&&ui.button(if self.checking_doctor{"Cancel check"}else{"Cancel build"}).clicked(){if let Some(c)=&self.cancel{c.store(true,Ordering::Release);self.notice=if self.checking_doctor{"Stopping tools check…".into()}else{"Stopping local build…".into()};}}
            });
        });
        ui.add_space(8.);
        if self.busy()&&std::env::var("TMK_REDUCE_MOTION").ok().as_deref()!=Some("1"){ctx.request_repaint_after(Duration::from_millis(60));}
        let enabled=!self.busy()&&!self.blocked;
        egui::ScrollArea::vertical().show(ui,|ui|{
            ui.add_enabled_ui(enabled,|ui|{
                if ui.available_width()>=880.{
                    ui.columns(2,|cols|{
                        self.identity_card(&mut cols[0]);self.wiring_card(&mut cols[0]);self.draft_card(&mut cols[0]);
                        self.layout_card(&mut cols[1]);self.build_card(&mut cols[1]);self.geometry_card(&mut cols[1]);
                    });
                }else{
                    self.identity_card(ui);self.wiring_card(ui);self.layout_card(ui);self.draft_card(ui);self.build_card(ui);self.geometry_card(ui);
                }
            });
            if let Some(r)=&self.receipt{card(ui,"✓","Result",|ui|{ui.label(egui::RichText::new(if r["build_status"]=="compiled-local-unqualified"{"Verified local build receipt"}else{"Validated project receipt"}).color(bench::accent()));
                if let Some(ms)=r["elapsed_ms"].as_u64(){ui.label(format!("Compile: {:.2}s",ms as f64/1000.0));}
                if let Some(count)=r.pointer("/dependency_lock/package_count").and_then(Value::as_u64){ui.label(format!("{count} pinned lock entries · local dependency cache"));}
                if let (Some(n),Some(extra))=(r.pointer("/layer_allocation/allocated_layers").and_then(Value::as_u64),r.pointer("/layer_allocation/reserved_transparent_layers").and_then(Value::as_u64)){ui.label(format!("Allocated layers: {n} · reserved transparent: {extra}"));}
                if let (Some(count),Some(holes),Some(pol))=(r.pointer("/wiring_summary/populated_switches").and_then(Value::as_u64),r.pointer("/wiring_summary/holes").and_then(Value::as_u64),r.pointer("/wiring_summary/polarity").and_then(Value::as_str)){ui.label(format!("Direct GPIO · {count} switches · {holes} holes · {}",if pol=="active_low"{"active low"}else{"active high"}));}
                if let (Some(bytes),Some(hash))=(r.pointer("/loadable_payload/bytes").and_then(Value::as_u64),r.pointer("/loadable_payload/sha256").and_then(Value::as_str)){ui.label(format!("Application: {bytes} B · verified SHA {}",hash.get(..12).unwrap_or(hash)));}
                if let (Some(bytes),Some(hash))=(r["elf_bytes"].as_u64(),r["elf_sha256"].as_str()){ui.label(format!("Full ELF: {bytes} B · SHA {}",hash.get(..12).unwrap_or(hash)));}
                if let Some(flash)=r.pointer("/memory_map/flash_margin_after_high_water").and_then(Value::as_u64){ui.label(format!("App flash margin: {:.1} KiB · RAM load bounds checked",flash as f64/1024.));ui.label(egui::RichText::new("Runtime RAM/stack use is not measured.").color(bench::dim()));}
                ui.label(egui::RichText::new("Source only · No flash authority").color(bench::dim()));});}
            if !self.details.is_empty(){ui.collapsing("Technical details",|ui|{ui.monospace(&self.details);});}
        });
    }
}
fn card(ui:&mut egui::Ui,number:&str,title:&str,show:impl FnOnce(&mut egui::Ui)){
    let width=(ui.available_width()-24.).max(1.);
    egui::Frame::new().fill(bench::plate_color()).stroke(egui::Stroke::new(1.,bench::etch_soft())).corner_radius(12).inner_margin(12).show(ui,|ui|{
        ui.set_min_width(width);
        ui.horizontal(|ui|{ui.label(egui::RichText::new(number).font(bench::mono_bold(12.)).color(bench::accent()));ui.label(egui::RichText::new(title).font(bench::display(20.)).color(bench::ink()));});
        ui.add_space(6.);
        show(ui)
    });ui.add_space(10.);
}
fn field(ui:&mut egui::Ui,label:&str,v:&mut String){ui.horizontal(|ui|{
    ui.add_sized([125.,22.],egui::Label::new(egui::RichText::new(label).color(bench::dim())));
    ui.add(egui::TextEdit::singleline(v).desired_width((ui.available_width()-4.).max(80.)));
});}
fn path_field(ui:&mut egui::Ui,label:&str,v:&mut String){
    ui.label(egui::RichText::new(label).color(bench::dim()));
    ui.add(egui::TextEdit::singleline(v).desired_width(f32::INFINITY));}

#[cfg(test)]
mod tests{
    use super::*;
    fn event(n:u32,stage:&str)->Event{Event{schema:"tmk.factory-progress.v1".into(),sequence:n,stage:stage.into(),source_sha:SOURCE.into(),recipe_sha256:Some("1".repeat(64)),flash_authority:false,
        root_rebuild_forced:None,indeterminate:None,network_may_be_required:None,elapsed_ms:None,reason:None}}
    #[test]fn doctor_requires_exact_tools_and_no_flash_authority(){
        let mut r=json!({"status":"toolchain-present","flash_authority":false,"actual_tools":{"rustc_verbose":"release: 1.101.0\nhost: x86_64-unknown-linux-gnu","rustc_sha256":"a".repeat(64),"flip_link":"0.1.12","flip_link_sha256":"b".repeat(64),"gcc_version":"GNU ARM GCC"},"payload_verifier":{"tool":"llvm-objcopy","tool_sha256":"c".repeat(64),"tool_version":"LLVM","rust_toolchain":"1.101.0"}});
        assert!(doctor_receipt_ok(&r));
        r["flash_authority"]=json!(true);assert!(!doctor_receipt_ok(&r));
        r["flash_authority"]=json!(false);r["payload_verifier"]["tool_sha256"]=Value::Null;assert!(!doctor_receipt_ok(&r));
        let hints=[("No module named 'tomllib'","Python 3.11"),("missing exact ARM target","rustup target add"),("Missing prerequisite: installed llvm-tools component","rustup component add"),("Missing prerequisite: arm-none-eabi-gcc","ARM embedded GCC"),("flip-link PATH does not match Cargo installation","flip-link 0.1.12")];
        for (detail,want) in hints{assert!(doctor_hint("HOLD",detail).contains(want));}
        assert!(!doctor_hint("HOLD","private token secret").contains("secret"));
    }
    #[test]fn independent_payload_receipt_is_required_and_exact(){
        let r=json!({"memory_map":{"flash_high_water":4104},"payload_verification_ms":2,"loadable_payload":{
            "schema":"tmk.factory-loadable-payload.v1","sha256":"1".repeat(64),"bytes":8,
            "flash_start":4096,"flash_end_exclusive":4104,"allowed_flash_end_exclusive":655360,
            "zero_gap_fill":true,"independent_objcopy_equal":true,"flash_authority":false,
            "file_backed_segments":[{"start":4096,"end_exclusive":4104,"sha256":"2".repeat(64)}],
            "verifier":{"tool":"llvm-objcopy","tool_sha256":"3".repeat(64),"rust_toolchain":"1.101.0"}}});
        assert!(payload_receipt_ok(&r));
        for key in ["independent_objcopy_equal","flash_authority","flash_end_exclusive","sha256"]{
            let mut changed=r.clone();changed["loadable_payload"][key]=Value::Null;assert!(!payload_receipt_ok(&changed));
        }
        let mut changed=r.clone();changed["loadable_payload"]["file_backed_segments"][0]["start"]=json!(4097);assert!(!payload_receipt_ok(&changed));
        let mut changed=r;changed["loadable_payload"]=Value::Null;assert!(!payload_receipt_ok(&changed));
    }
    #[test]fn stale_or_mutated_progress_refused(){let mut p=Progress::default();assert!(p.accept(&event(1,"validating_source")).is_ok());assert!(p.accept(&event(1,"compiling")).is_err());
        let mut skipped=event(2,"compiling");skipped.indeterminate=Some(true);skipped.network_may_be_required=Some(false);assert!(p.accept(&skipped).is_err());
        let mut changed=event(2,"source_validated");changed.recipe_sha256=Some("2".repeat(64));assert!(p.accept(&changed).is_err());}
    #[test]fn terminal_receipt_requires_exact_identity(){let mut p=Progress::default();p.accept(&event(1,"validating_project")).unwrap();p.accept(&event(2,"ready_project_only")).unwrap();assert!(p.receipt(&json!({"project_sha256":"2".repeat(64),"flash_authority":false,"status":"validated","complete_requested":true}),Kind::Validate).is_err());
        assert!(p.receipt(&json!({"project_sha256":"1".repeat(64),"flash_authority":false,"status":"validated","complete_requested":true}),Kind::Validate).is_ok());assert!(p.accept(&event(3,"checking_cache")).is_err());}
    #[test]fn incomplete_draft_roundtrips_and_catalog_stays_hold(){let draft=Draft::default();let dir=fresh_workspace().unwrap();let path=dir.join("draft.json");save_draft(&path,&draft).unwrap();assert_eq!(load_draft(&path).unwrap(),draft);
        assert!(save_draft(&path,&draft).is_err());assert!(draft.body().is_err());let mut d=Draft::synthetic();d.diy=false;assert!(d.body().is_err());fs::remove_dir_all(dir).unwrap();}
    #[test]fn recovery_geometry_roundtrip_and_selection_are_local(){
        let mut d=Draft::synthetic();
        d.connector_kind="usb-c".into();d.connector_x="1000".into();d.connector_y="-2000".into();d.connector_yaw="90000".into();
        assert!(d.body().is_err());
        d.connector_confirmed=true;
        let b=d.body().unwrap();assert_eq!(b["hardware_geometry"]["catalog_manifest_sha256"],Value::Null);
        assert_eq!(b["hardware_geometry"]["usb_anchor"]["x_um"],1000);
        assert_eq!(Draft::from_body(&b).unwrap(),d);
        let panel=FactoryPanel::for_selected_board("tmk-sam");
        assert_eq!(panel.selected_label,"tmk-sam");assert!(panel.draft.model_uuid.is_empty());assert!(panel.draft.body().is_err());
    }
    #[test]fn managed_paths_create_on_action_and_never_overwrite(){
        let root=fresh_workspace().unwrap();let home=root.join("home");make_private_dir(&home).unwrap();
        let data=home.join(".local/share");let cache=home.join(".cache");
        let mut m=ManagedPaths::derive(home.clone(),data.clone(),cache.clone(),"1111").unwrap();
        assert!(!data.exists()&&!cache.exists());
        let first=m.reserve(LocalKind::Draft,true).unwrap();write_new(&first,b"original draft").unwrap();
        assert_eq!(fs::metadata(&first).unwrap().mode()&0o777,0o600);
        let second=m.reserve(LocalKind::Draft,true).unwrap();assert_ne!(first,second);
        assert_eq!(fs::read(&first).unwrap(),b"original draft");
        let rec=m.reserve(LocalKind::Recovery,true).unwrap();write_new(&rec,b"original recipe").unwrap();
        let rec2=m.reserve(LocalKind::Recovery,true).unwrap();assert_ne!(rec,rec2);assert_eq!(fs::read(&rec).unwrap(),b"original recipe");
        let out=m.reserve(LocalKind::Source,true).unwrap();make_private_dir(&out).unwrap();write_new(&out.join("keep"),b"existing source").unwrap();
        let out2=m.reserve(LocalKind::Source,true).unwrap();assert_ne!(out,out2);assert!(!out2.exists());assert_eq!(fs::read(out.join("keep")).unwrap(),b"existing source");
        let c=m.reserve(LocalKind::Cache,false).unwrap();assert_eq!(fs::metadata(&c).unwrap().mode()&0o777,0o700);
        assert_eq!(m.reserve(LocalKind::Cache,false).unwrap(),c);
        assert!(!data.join("ticklemykeys/rmk").exists());assert!(!cache.join("ticklemykeys/rmk").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]fn managed_paths_refuse_symlinked_or_untrusted_base(){
        let root=fresh_workspace().unwrap();let home=root.join("home");make_private_dir(&home).unwrap();
        let external=root.join("external");make_private_dir(&external).unwrap();
        let data=home.join(".local/share");let cache=home.join(".cache");
        ensure_xdg_base(&home,&data).unwrap();
        std::os::unix::fs::symlink(&external,data.join("ticklemykeys-factory")).unwrap();
        let mut m=ManagedPaths::derive(home.clone(),data,cache,"1111").unwrap();
        assert!(m.reserve(LocalKind::Recovery,true).is_err());assert!(fs::read_dir(&external).unwrap().next().is_none());
        let mut outside=ManagedPaths::derive(home,root.join("missing-external-base"),root.join("another-missing-base"),"2222").unwrap();
        assert!(outside.reserve(LocalKind::Source,true).is_err());assert!(!root.join("missing-external-base").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]fn direct_gpio_grid_and_recovery_roundtrip(){
        let mut d=Draft::synthetic();d.direct_mode=true;d.row_pins.clear();d.col_pins.clear();d.row2col=None;
        d.direct_grid="P1_06 - P1_11\nP1_13 P1_15 -\n- P0_02 P0_29".into();d.direct_low_active=Some(true);
        d.positions="0,0 0,2 1,0 1,1 2,1 2,2".into();d.unlock="0,0 2,2".into();d.layers="A B C D E F".into();
        let b=d.body().unwrap();assert_eq!(b["matrix"]["direct_pins"][0][1],Value::Null);
        assert_eq!(b["matrix"]["direct_pin_low_active"],true);assert_eq!(Draft::from_body(&b).unwrap(),d);
        d.positions="0,0 0,1 1,0 1,1 2,1 2,2".into();assert!(d.body().is_err());
        d.positions="0,0 0,2 1,0 1,1 2,1 2,2".into();d.direct_low_active=None;assert!(d.body().is_err());
        assert!(direct_grid("P1_06 P1_06").is_err());assert!(direct_grid("P0_18 P1_06").is_err());assert!(direct_grid("P1_06 -\nP1_11").is_err());assert!(direct_grid("P1_06 P1_11\n\nP1_13 P1_15").is_err());
        let old=Draft::synthetic().body().unwrap();assert!(old["matrix"].get("matrix_type").is_none());
    }
    #[test]fn reserved_capacity_is_explicit_and_default_unchanged(){
        let mut d=Draft::synthetic();let a=d.body().unwrap();assert!(a.pointer("/features/layer_capacity").is_none());
        d.layer_capacity=Some(8);let b=d.body().unwrap();assert_eq!(b["features"]["layer_capacity"],8);assert_eq!(a["keymap"],b["keymap"]);
        assert_eq!(Draft::from_body(&b).unwrap(),d);
        d.layer_capacity=Some(0);assert!(d.body().is_err());
    }
    #[test]fn factory_updates_wake_after_accepted_send_only(){
        use std::sync::atomic::AtomicUsize;
        let count=Arc::new(AtomicUsize::new(0));let hits=count.clone();
        let (tx,rx)=update_channel(Some(Arc::new(move||{hits.fetch_add(1,Ordering::SeqCst);})));
        send(&tx,Update::Stage(event(1,"validating_project")));
        assert!(matches!(rx.try_recv().unwrap(),Update::Stage(_)));
        assert_eq!(count.load(Ordering::SeqCst),1);
        drop(rx);send(&tx,Update::Fail{message:"synthetic".into(),details:String::new(),uncertain:false});
        assert_eq!(count.load(Ordering::SeqCst),1);
    }
    #[test]fn built_in_template_materializes_only_seven_expected_files(){
        let dir=fresh_workspace().unwrap();let root=materialize_template(&dir).unwrap();
        for (name,data) in TEMPLATE{let p=root.join(name);assert_eq!(read_bounded(&p,131072).unwrap(),data);}
        assert!(materialize_template(&dir).is_err());
        assert!(!settle_workspace(Some(&dir),false));assert!(!dir.exists());
    }
    #[test]fn verified_child_exit_removes_private_job_scratch(){
        let dir=fresh_workspace().unwrap();
        write_new(&dir.join("tmk_factory_cli.py"),b"print('{\"ready\":true}')\n").unwrap();
        write_new(&dir.join("private-project.json"),b"private recipe copy").unwrap();
        let (tx,_)=update_channel(None);let cancel=AtomicBool::new(false);
        let (receipt,_)=run_child(&dir,"verified",&[],false,&cancel,&tx).ok().unwrap();
        assert_eq!(receipt["ready"],true);
        assert!(!settle_workspace(Some(&dir),false));assert!(!dir.exists());
    }
    #[test]fn uncertain_child_group_retains_scratch_and_blocks_retry(){
        let dir=fresh_workspace().unwrap();
        // Parent exits, synthetic descendant briefly remains in same group.
        // This is a real observed uncertain group closure, not a fake exit.
        write_new(&dir.join("tmk_factory_cli.py"),b"import os,time\nif os.fork()==0:\n time.sleep(1.5);os._exit(0)\nos._exit(0)\n").unwrap();
        write_new(&dir.join("private-project.json"),b"private recipe copy").unwrap();
        let (tx,_)=update_channel(None);let cancel=AtomicBool::new(false);
        let result=run_child(&dir,"uncertain",&[],false,&cancel,&tx);
        let failure=match result{Err(e)=>e,Ok(_)=>panic!("Live descendant accepted")};
        assert!(failure.uncertain);
        assert!(settle_workspace(Some(&dir),true));assert!(dir.join("private-project.json").is_file());
        let mut panel=FactoryPanel::default();panel.draft=Draft::synthetic();
        let (tx,rx)=mpsc::channel();panel.running=Some(rx);
        tx.send(Update::Fail{message:failure.message,details:failure.details,uncertain:failure.uncertain}).unwrap_or_else(|_|panic!("Cannot send fixture outcome"));
        panel.poll();assert!(panel.blocked);panel.start(Kind::Validate,&egui::Context::default());assert!(!panel.busy());
        // Controlled synthetic descendant has a bounded lifetime; only the
        // test workspace can be removed after this known interval.
        thread::sleep(Duration::from_secs(2));fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn normal_panel_drop_waits_for_scoped_worker_cancellation(){
        let dir=fresh_workspace().unwrap();write_new(&dir.join("tmk_factory_cli.py"),b"import time\ntime.sleep(20)\n").unwrap();
        let flag=Arc::new(AtomicBool::new(false));let handle=flag.clone();
        let (tx,_)=update_channel(None);let (done_tx,done_rx)=mpsc::channel();let p=dir.clone();
        let worker=thread::spawn(move||{
            let result=run_child(&p,"drop",&[],false,&handle,&tx);
            let closed=result.err().is_some_and(|e|!e.uncertain&&e.message.contains("cancelled"));
            let retained=settle_workspace(Some(&p),!closed);
            let _=done_tx.send((closed,retained));
        });
        // Wait for actual child streams so this is a running child, not
        // merely a pre-spawn cancellation.
        let deadline=Instant::now()+Duration::from_secs(2);
        while !dir.join("drop.out").exists()&&Instant::now()<deadline{thread::sleep(Duration::from_millis(20));}
        assert!(dir.join("drop.out").exists());
        let mut panel=FactoryPanel::default();panel.cancel=Some(flag);panel.worker=Some(worker);
        drop(panel);let (closed,retained)=done_rx.try_recv().expect("Normal close waited for actual worker");
        assert!(closed&&!retained&&!dir.exists());
    }
    #[test]fn scoped_child_cancel_reaps(){
        let dir=fresh_workspace().unwrap();
        write_new(&dir.join("tmk_factory_cli.py"),b"import time\ntime.sleep(20)\n").unwrap();
        let flag=Arc::new(AtomicBool::new(false));let setter=flag.clone();
        let t=thread::spawn(move||{thread::sleep(Duration::from_millis(150));setter.store(true,Ordering::Release)});
        let (tx,_)=update_channel(None);let started=Instant::now();
        let result=run_child(&dir,"cancel",&[],false,&flag,&tx);
        t.join().unwrap();
        match result{Err(f)=>{assert!(!f.uncertain);assert!(f.message.contains("cancelled"));},Ok(_)=>panic!("cancelled child reported success")}
        assert!(started.elapsed()<Duration::from_secs(5));
        fs::remove_dir_all(dir).unwrap();
    }

}
