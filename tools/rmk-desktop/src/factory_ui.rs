//! Independent source-only TMK factory panel. Not wired to production Workbench.
//! No device claims, enrollment, firmware transfer, passport mutation or installed CLI changes.

use eframe::egui;
use crate::bench;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{fs::{DirBuilderExt, OpenOptionsExt}, process::CommandExt},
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
    pub positions:String,pub unlock:String,pub layers:String,pub ble_profiles:u32,
    pub catalog_reference:String,pub diy:bool,
}
impl Default for Draft{
    fn default()->Self{Self{model_uuid:String::new(),part:String::new(),revision:"1".into(),model_name:String::new(),product:String::new(),
        row_pins:String::new(),col_pins:String::new(),row2col:None,wiring_confirmed:false,positions:String::new(),unlock:String::new(),
        layers:String::new(),ble_profiles:3,catalog_reference:String::new(),diy:true}}
}
fn words(s:&str)->Vec<&str>{s.split(|c:char|c.is_whitespace()||c==',').filter(|x|!x.is_empty()).collect()}
fn coords(s:&str)->Result<Vec<[u32;2]>,String>{
    s.split_whitespace().map(|v|{
        let (a,b)=v.split_once(',').ok_or("Use row,column pairs separated by spaces".to_owned())?;
        Ok([a.parse().map_err(|_|"Invalid row".to_owned())?,b.parse().map_err(|_|"Invalid column".to_owned())?])
    }).collect()
}
impl Draft{
    fn body(&self)->Result<Value,String>{
        need(self.diy,"Catalog identities are not yet registered; create a local DIY recipe or wait for catalog qualification")?;
        let rev:u32=self.revision.parse().map_err(|_|"Enter a numeric revision".to_owned())?;
        let diode=self.row2col.ok_or("Choose the verified diode direction".to_owned())?;
        need(self.wiring_confirmed,"Confirm the physical pin wiring before generating source")?;
        let keys:Vec<Vec<&str>>=self.layers.lines().filter(|l|!l.trim().is_empty()).map(words).collect();
        Ok(json!({"schema":"tmk.factory-project.v1","base_source":SOURCE,"rmk_commit":RMK,
            "model":{"model_uuid":self.model_uuid,"revision":rev,"part_number":self.part,"name":self.model_name},
            "controller":{"chip":"nrf52840","bootloader":"adafruit-compatible-uf2","wiring_confirmed":true},
            "identity":{"product_name":self.product},
            "matrix":{"row_pins":words(&self.row_pins),"col_pins":words(&self.col_pins),"row2col":diode},
            "layout":{"positions":coords(&self.positions)?,"unlock_keys":coords(&self.unlock)?},
            "features":{"ble_profiles":self.ble_profiles},"keymap":keys,"hardware_geometry":null}))
    }
    pub fn synthetic()->Self{Self{model_uuid:"bf892d96-f23b-4399-bd60-1ad137ee5899".into(),part:"SYNTHETIC-3".into(),revision:"1".into(),
        model_name:"Synthetic three key".into(),product:"factory-test".into(),row_pins:"P1_06".into(),col_pins:"P1_11 P1_13 P1_15".into(),
        row2col:Some(false),wiring_confirmed:true,positions:"0,0 0,1 0,2".into(),unlock:"0,0 0,2".into(),layers:"A B C".into(),
        ble_profiles:3,catalog_reference:String::new(),diy:true}}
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
        let digest=match kind{Kind::Validate=>r.get("project_sha256"),_=>r.pointer("/inputs/project_sha256")}.and_then(Value::as_str).ok_or("Missing build recipe receipt".to_owned())?;
        need(self.recipe.as_deref()==Some(digest)&&sha(digest)&&r["flash_authority"]==false,"Receipt identity or authority mismatch")?;
        match kind{
            Kind::Validate=>need(self.terminal.as_deref()==Some("ready_project_only")&&r["status"]=="validated"&&r["complete_requested"]==true,"Project validation not proven")?,
            _=>need(self.terminal.as_deref()==Some("ready_source_only")&&r["build_status"]=="compiled-local-unqualified"&&r["prebuilt_reuse"]==false
                &&r.pointer("/inputs/source_commit").and_then(Value::as_str)==Some(SOURCE)
                &&r["elf_sha256"].as_str().is_some_and(sha)&&r["elf_bytes"].as_u64().is_some_and(|n|n>0)&&r["elf_path"].is_string(),"Local build receipt incomplete")?,
        }
        Ok(digest.into())
    }
}

#[derive(Copy,Clone,PartialEq,Eq,Debug)]
enum Kind{Validate,Prepare,Build}
enum Update{Stage(Event),Done{kind:Kind,digest:String,receipt:Value},Fail{message:String,details:String,uncertain:bool}}
fn send(tx:&Sender<Update>,u:Update){let _=tx.send(u);}
struct Job{kind:Kind,body:Value,expected:Option<String>,source:PathBuf,output:PathBuf,cache:PathBuf,offline:bool}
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
fn run_child(work:&Path,label:&str,args:&[String],progress:bool,cancel:&AtomicBool,tx:&Sender<Update>)
    ->Result<(Value,Progress),Failure>{
    if cancel.load(Ordering::Acquire){return Err(Failure{message:"Build cancelled. No firmware transfer started.".into(),details:String::new(),uncertain:false})}
    let out=work.join(format!("{label}.out"));let err=work.join(format!("{label}.err"));let ev=work.join(format!("{label}.ndjson"));
    let outfile=OpenOptions::new().create_new(true).write(true).mode(0o600).open(&out).map_err(|_|"Cannot create result stream".to_owned())?;
    let errfile=OpenOptions::new().create_new(true).write(true).mode(0o600).open(&err).map_err(|_|"Cannot create diagnostics stream".to_owned())?;
    let mut cmd=Command::new("python3");
    cmd.args(["-B","-E","-s"]).arg(work.join("tmk_factory_cli.py"));
    if progress{cmd.arg("--progress-file").arg(&ev);}
    cmd.args(args).current_dir(work).stdin(Stdio::null()).stdout(outfile).stderr(errfile).process_group(0);
    let mut child=cmd.spawn().map_err(|_|"Python 3 is not available; install prerequisites explicitly".to_owned())?;
    let pid=child.id() as i32;let mut parser=Progress::default();let mut seen=0;let mut stop=None;let mut error=None;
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
fn work(job:Job,cancel:Arc<AtomicBool>,tx:Sender<Update>){
    let result=(||->Result<(String,Value),Failure>{
        let work=fresh_workspace()?;
        for (name,data) in SCRIPTS{write_new(&work.join(name),data)?}
        let body=serde_json::to_vec(&job.body).map_err(|_|"Cannot encode project".to_owned())?;
        write_new(&work.join("body.json"),&body)?;
        let body_path=work.join("body.json").to_string_lossy().to_string();
        let project=work.join("project.json").to_string_lossy().to_string();
        let (sealed,_)=run_child(&work,"seal",&["seal".into(),body_path,project.clone()],false,&cancel,&tx)?;
        let digest=sealed["project_sha256"].as_str().filter(|x|sha(x)).ok_or("Invalid sealed project receipt".to_owned())?.to_owned();
        if let Some(expected)=&job.expected{need(expected==&digest,"Recipe changed since validation")?}
        let path=|p:&Path|p.to_string_lossy().to_string();
        let args=match job.kind{
            Kind::Validate=>vec!["validate".into(),"--complete".into(),project],
            Kind::Prepare=>{let mut a=vec!["prepare".into(),project,"--source".into(),path(&job.source),"--output".into(),path(&job.output),"--cache".into(),path(&job.cache)];if job.offline{a.push("--offline".into())}a},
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
        Ok((digest,receipt))
    })();
    match result{Ok((digest,receipt))=>send(&tx,Update::Done{kind:job.kind,digest,receipt}),Err(e)=>send(&tx,Update::Fail{message:e.message,details:e.details,uncertain:e.uncertain})}
}

pub struct FactoryPanel{
    pub draft:Draft,pub draft_path:String,pub source_path:String,pub output_path:String,pub cache_path:String,pub offline:bool,
    validated:Option<(Value,String)>,running:Option<Receiver<Update>>,cancel:Option<Arc<AtomicBool>>,
    active_body:Option<Value>,stage:String,notice:String,details:String,receipt:Option<Value>,blocked:bool,
}
impl Default for FactoryPanel{
    fn default()->Self{Self{draft:Draft::default(),draft_path:String::new(),source_path:String::new(),output_path:String::new(),cache_path:String::new(),offline:false,
        validated:None,running:None,cancel:None,active_body:None,stage:String::new(),notice:"Create a DIY project or select a saved draft.".into(),details:String::new(),receipt:None,blocked:false}}
}
impl Drop for FactoryPanel{fn drop(&mut self){if let Some(c)=&self.cancel{c.store(true,Ordering::Release)}}}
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
    fn start(&mut self,kind:Kind){
        if self.busy()||self.blocked{return}
        let body=match self.draft.body(){Ok(b)=>b,Err(e)=>{self.notice=e;return}};
        let expected=if kind==Kind::Validate{None}else{
            match &self.validated{Some((old,d))if *old==body=>Some(d.clone()),_=>{self.notice="Validate the current project first.".into();return}}
        };
        let paths=(||->Result<_,String>{
            if kind==Kind::Validate{return Ok((PathBuf::new(),PathBuf::new(),PathBuf::new()))}
            let output=absolute(&self.output_path)?;let cache=absolute(&self.cache_path)?;
            let source=if kind==Kind::Prepare{absolute(&self.source_path)?}else{PathBuf::new()};
            Ok((source,output,cache))
        })();
        let (source,output,cache)=match paths{Ok(v)=>v,Err(e)=>{self.notice=e;return}};
        let job=Job{kind,body:body.clone(),expected,source,output,cache,offline:self.offline};
        let (tx,rx)=mpsc::channel();let cancel=Arc::new(AtomicBool::new(false));let handle=cancel.clone();
        self.running=Some(rx);self.cancel=Some(cancel);self.active_body=Some(body);self.stage="validating_project".into();self.notice="Working locally…".into();self.receipt=None;self.details.clear();
        if kind==Kind::Validate{self.validated=None;}
        thread::spawn(move||work(job,handle,tx));
    }
    fn poll(&mut self){
        let mut end=false;
        if let Some(rx)=&self.running{loop{
            match rx.try_recv(){
                Ok(Update::Stage(e))=>self.stage=e.stage,
                Ok(Update::Done{kind,digest,receipt})=>{if kind==Kind::Validate{if let Some(body)=self.active_body.take(){self.validated=Some((body,digest));}}
                    self.notice=if kind==Kind::Validate{"Project validated. Build source when ready.".into()}else{"Local source compiled. No firmware was flashed.".into()};self.receipt=Some(receipt);end=true;break},
                Ok(Update::Fail{message,details,uncertain})=>{self.notice=message;self.details=details;self.blocked=uncertain;end=true;break},
                Err(mpsc::TryRecvError::Empty)=>break,
                Err(mpsc::TryRecvError::Disconnected)=>{self.notice="Worker ended without verified result. Stop and inspect local process.".into();self.blocked=true;end=true;break}
            }
        }}
        if end{self.running=None;self.cancel=None;self.active_body=None;}
    }
    fn identity_card(&mut self,ui:&mut egui::Ui){
        card(ui,"01","Keyboard",|ui|{
            ui.horizontal(|ui|{if ui.selectable_label(self.draft.diy,"DIY").clicked(){self.draft.diy=true;}
                if ui.selectable_label(!self.draft.diy,"Catalog model").clicked(){self.draft.diy=false;}});
            if self.draft.diy{
                ui.horizontal(|ui|{if ui.button("New local model ID").clicked(){match new_uuid(){Ok(s)=>self.draft.model_uuid=s,Err(e)=>self.notice=e}}ui.label(egui::RichText::new("Not a controller serial").color(bench::DIM));});
                field(ui,"Model ID",&mut self.draft.model_uuid);
                field(ui,"Name",&mut self.draft.model_name);field(ui,"Part number",&mut self.draft.part);field(ui,"Revision",&mut self.draft.revision);field(ui,"USB / BT name",&mut self.draft.product);
            }else{
                egui::ComboBox::from_id_salt("factory_catalog_ref").selected_text(if self.draft.catalog_reference.is_empty(){"Select reference"}else{&self.draft.catalog_reference})
                    .show_ui(ui,|ui|{for n in ["PortaJohn","Shortblock","SAM Rev 1","Wyatt Macro15"]{ui.selectable_value(&mut self.draft.catalog_reference,n.into(),n);}});
                ui.label(egui::RichText::new("Reference only. Catalog identity not registered for automatic firmware generation.").color(bench::DIM));
            }
        });
    }
    fn wiring_card(&mut self,ui:&mut egui::Ui){
        card(ui,"02","Wiring · nRF52840",|ui|{
            field(ui,"Row GPIO pins",&mut self.draft.row_pins);field(ui,"Column GPIO pins",&mut self.draft.col_pins);
            ui.label(egui::RichText::new("Diode direction").color(bench::DIM));
            ui.horizontal(|ui|{ui.selectable_value(&mut self.draft.row2col,Some(false),"Column to row");ui.selectable_value(&mut self.draft.row2col,Some(true),"Row to column");});
            ui.checkbox(&mut self.draft.wiring_confirmed,"I checked the actual wiring and diode direction");
        });
    }
    fn layout_card(&mut self,ui:&mut egui::Ui){
        card(ui,"03","Positions & keys",|ui|{
            if ui.button("Fill rectangular matrix").clicked(){let r=words(&self.draft.row_pins).len();let c=words(&self.draft.col_pins).len();
                if r>0&&r<=8&&c>0&&c<=12{self.draft.positions=(0..r).flat_map(|x|(0..c).map(move|y|format!("{x},{y}"))).collect::<Vec<_>>().join(" ")}else{self.notice="Enter supported rows and columns first.".into()}}
            path_field(ui,"Populated row,column pairs",&mut self.draft.positions);
            path_field(ui,"Two unlock key positions",&mut self.draft.unlock);
            ui.label(egui::RichText::new("One layer per line · key names in row/column order").color(bench::DIM));
            ui.add(egui::TextEdit::multiline(&mut self.draft.layers).desired_width(f32::INFINITY).desired_rows(3).font(bench::mono(13.)));
            ui.horizontal(|ui|{ui.label("Bluetooth profiles");ui.add(egui::DragValue::new(&mut self.draft.ble_profiles).range(1..=5));});
        });
    }
    fn draft_card(&mut self,ui:&mut egui::Ui){
        card(ui,"04","Draft & validation",|ui|{
            path_field(ui,"Local draft file",&mut self.draft_path);
            ui.horizontal_wrapped(|ui|{
                if ui.button("Save new draft").clicked(){self.notice=match absolute(&self.draft_path).and_then(|p|save_draft(&p,&self.draft)){Ok(())=>"Draft saved locally.".into(),Err(e)=>e};}
                if ui.button("Load draft").clicked(){match absolute(&self.draft_path).and_then(|p|load_draft(&p)){Ok(d)=>{self.draft=d;self.validated=None;self.notice="Draft loaded.".into()},Err(e)=>self.notice=e}}
                if ui.button(egui::RichText::new("Validate project").color(bench::LIME)).clicked(){self.start(Kind::Validate)}
            });
        });
    }
    fn build_card(&mut self,ui:&mut egui::Ui){
        card(ui,"05","Local build",|ui|{
            path_field(ui,"Pinned repository checkout",&mut self.source_path);path_field(ui,"New source directory",&mut self.output_path);path_field(ui,"Private build cache",&mut self.cache_path);
            ui.checkbox(&mut self.offline,"Offline mode (cached dependencies only)");
            ui.label(egui::RichText::new("First build may download pinned public dependencies. Tools must already be installed.").color(bench::DIM));
            let valid=self.validated.as_ref().is_some_and(|(old,_)|self.draft.body().as_ref().is_ok_and(|b|b==old));
            ui.horizontal_wrapped(|ui|{
                if ui.add_enabled(valid,egui::Button::new(egui::RichText::new("Prepare & build").color(bench::LIME))).clicked(){self.start(Kind::Prepare)}
                if ui.add_enabled(valid,egui::Button::new("Build staged source")).clicked(){self.start(Kind::Build)}
            });
        });
    }
    pub fn show(&mut self,ctx:&egui::Context,ui:&mut egui::Ui){
        self.poll();
        ui.horizontal_wrapped(|ui|{
            ui.label(egui::RichText::new("Build firmware source").font(bench::display(28.)).color(bench::INK));
            ui.label(egui::RichText::new("SOURCE ONLY").font(bench::mono_bold(11.)).color(bench::LIME));
        });
        ui.label(egui::RichText::new("Create a portable project and local build. No keyboard connection or flashing.").color(bench::DIM).size(14.));
        ui.add_space(8.);
        egui::Frame::new().fill(bench::PLATE_RAISE).stroke(egui::Stroke::new(1.,bench::ETCH_SOFT)).corner_radius(10).inner_margin(12).show(ui,|ui|{
            ui.set_min_width((ui.available_width()-12.).max(1.));
            ui.horizontal_wrapped(|ui|{
                if self.busy(){
                    if std::env::var("TMK_REDUCE_MOTION").ok().as_deref()!=Some("1"){ui.spinner();}
                    ui.label(egui::RichText::new(display(&self.stage)).strong().color(bench::CYAN));
                }
                ui.label(&self.notice);
                if self.busy()&&ui.button("Cancel build").clicked(){if let Some(c)=&self.cancel{c.store(true,Ordering::Release);self.notice="Stopping local build…".into();}}
            });
        });
        ui.add_space(8.);
        if self.busy(){ctx.request_repaint_after(Duration::from_millis(60));}
        let enabled=!self.busy()&&!self.blocked;
        egui::ScrollArea::vertical().show(ui,|ui|{
            ui.add_enabled_ui(enabled,|ui|{
                if ui.available_width()>=880.{
                    ui.columns(2,|cols|{
                        self.identity_card(&mut cols[0]);self.wiring_card(&mut cols[0]);self.draft_card(&mut cols[0]);
                        self.layout_card(&mut cols[1]);self.build_card(&mut cols[1]);
                    });
                }else{
                    self.identity_card(ui);self.wiring_card(ui);self.layout_card(ui);self.draft_card(ui);self.build_card(ui);
                }
            });
            if let Some(r)=&self.receipt{card(ui,"✓","Result",|ui|{ui.label(egui::RichText::new(if r["build_status"]=="compiled-local-unqualified"{"Verified local build receipt"}else{"Validated project receipt"}).color(bench::LIME));
                if let Some(ms)=r["elapsed_ms"].as_u64(){ui.label(format!("Compile: {:.2}s",ms as f64/1000.0));}
                ui.label(egui::RichText::new("Source only · No flash authority").color(bench::DIM));});}
            if !self.details.is_empty(){ui.collapsing("Technical details",|ui|{ui.monospace(&self.details);});}
        });
    }
}
fn card(ui:&mut egui::Ui,number:&str,title:&str,show:impl FnOnce(&mut egui::Ui)){
    let width=(ui.available_width()-24.).max(1.);
    egui::Frame::new().fill(bench::PLATE).stroke(egui::Stroke::new(1.,bench::ETCH_SOFT)).corner_radius(12).inner_margin(12).show(ui,|ui|{
        ui.set_min_width(width);
        ui.horizontal(|ui|{ui.label(egui::RichText::new(number).font(bench::mono_bold(12.)).color(bench::LIME));ui.label(egui::RichText::new(title).font(bench::display(20.)).color(bench::INK));});
        ui.add_space(6.);
        show(ui)
    });ui.add_space(10.);
}
fn field(ui:&mut egui::Ui,label:&str,v:&mut String){ui.horizontal(|ui|{
    ui.add_sized([125.,22.],egui::Label::new(egui::RichText::new(label).color(bench::DIM)));
    ui.add(egui::TextEdit::singleline(v).desired_width((ui.available_width()-4.).max(80.)));
});}
fn path_field(ui:&mut egui::Ui,label:&str,v:&mut String){
    ui.label(egui::RichText::new(label).color(bench::DIM));
    ui.add(egui::TextEdit::singleline(v).desired_width(f32::INFINITY));}

#[cfg(test)]
mod tests{
    use super::*;
    fn event(n:u32,stage:&str)->Event{Event{schema:"tmk.factory-progress.v1".into(),sequence:n,stage:stage.into(),source_sha:SOURCE.into(),recipe_sha256:Some("1".repeat(64)),flash_authority:false,
        root_rebuild_forced:None,indeterminate:None,network_may_be_required:None,elapsed_ms:None,reason:None}}
    #[test]fn stale_or_mutated_progress_refused(){let mut p=Progress::default();assert!(p.accept(&event(1,"validating_source")).is_ok());assert!(p.accept(&event(1,"compiling")).is_err());
        let mut skipped=event(2,"compiling");skipped.indeterminate=Some(true);skipped.network_may_be_required=Some(false);assert!(p.accept(&skipped).is_err());
        let mut changed=event(2,"source_validated");changed.recipe_sha256=Some("2".repeat(64));assert!(p.accept(&changed).is_err());}
    #[test]fn terminal_receipt_requires_exact_identity(){let mut p=Progress::default();p.accept(&event(1,"validating_project")).unwrap();p.accept(&event(2,"ready_project_only")).unwrap();assert!(p.receipt(&json!({"project_sha256":"2".repeat(64),"flash_authority":false,"status":"validated","complete_requested":true}),Kind::Validate).is_err());
        assert!(p.receipt(&json!({"project_sha256":"1".repeat(64),"flash_authority":false,"status":"validated","complete_requested":true}),Kind::Validate).is_ok());assert!(p.accept(&event(3,"checking_cache")).is_err());}
    #[test]fn incomplete_draft_roundtrips_and_catalog_stays_hold(){let draft=Draft::default();let dir=fresh_workspace().unwrap();let path=dir.join("draft.json");save_draft(&path,&draft).unwrap();assert_eq!(load_draft(&path).unwrap(),draft);
        assert!(save_draft(&path,&draft).is_err());assert!(draft.body().is_err());let mut d=Draft::synthetic();d.diy=false;assert!(d.body().is_err());fs::remove_dir_all(dir).unwrap();}
    #[test]fn scoped_child_cancel_reaps(){
        let dir=fresh_workspace().unwrap();
        write_new(&dir.join("tmk_factory_cli.py"),b"import time\ntime.sleep(20)\n").unwrap();
        let flag=Arc::new(AtomicBool::new(false));let setter=flag.clone();
        let t=thread::spawn(move||{thread::sleep(Duration::from_millis(150));setter.store(true,Ordering::Release)});
        let (tx,_)=mpsc::channel();let started=Instant::now();
        let result=run_child(&dir,"cancel",&[],false,&flag,&tx);
        t.join().unwrap();
        match result{Err(f)=>{assert!(!f.uncertain);assert!(f.message.contains("cancelled"));},Ok(_)=>panic!("cancelled child reported success")}
        assert!(started.elapsed()<Duration::from_secs(5));
        fs::remove_dir_all(dir).unwrap();
    }

}
