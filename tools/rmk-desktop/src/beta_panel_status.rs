//! Optional, local-only export of an already verified Workbench direct reader.
//! No connector/client calls, device writes, commands or configuration changes.
use super::Desktop;
use serde::{Deserialize, Serialize};
use std::{fs::{self, DirBuilder, File, OpenOptions}, io::{self, Read, Write}, os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt}, path::{Path, PathBuf}, time::{Duration, Instant}};
const HEARTBEAT:Duration=Duration::from_secs(2);
const MAX_BYTES:usize=2048;
fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Private Workbench status path or frame unavailable")}
fn bounded_text(s:&str,limit:usize)->bool{!s.is_empty()&&s.len()<=limit&&!s.chars().any(char::is_control)}
fn private_dir(path:&Path)->io::Result<()>{
    if !path.is_absolute()||path.canonicalize()?!=path{return Err(invalid())}
    let m=fs::symlink_metadata(path)?;
    if !m.is_dir()||m.uid()!=unsafe{libc::geteuid()}||m.permissions().mode()&0o7777!=0o700{return Err(invalid())}
    Ok(())
}
fn mkdir_private(path:&Path)->io::Result<()>{
    match DirBuilder::new().mode(0o700).create(path){
        Ok(())=>{},Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e)
    }
    private_dir(path)
}
fn boottime_ms()->io::Result<u64>{
    let mut ts=libc::timespec{tv_sec:0,tv_nsec:0};
    if unsafe{libc::clock_gettime(libc::CLOCK_BOOTTIME,&mut ts)}!=0{return Err(io::Error::last_os_error())}
    u64::try_from(ts.tv_sec).ok().and_then(|n|n.checked_mul(1000)).and_then(|n|n.checked_add((ts.tv_nsec/1_000_000)as u64)).ok_or_else(invalid)
}
#[derive(Clone,PartialEq,Serialize,Deserialize)]
#[cfg_attr(test,derive(Debug))]
#[serde(deny_unknown_fields)]
pub(crate) struct StatusProjection{
    identity_serial:String,
    product:String,
    transport:String,
    generation:u64,
    layer:Option<u8>,
    layer_name:Option<String>,
    wpm:Option<u16>,
    profile:Option<u8>,
    battery_percent:Option<u8>,
}
impl StatusProjection{
    fn valid(&self)->bool{
        super::valid_owner_serial(&self.identity_serial)&&bounded_text(&self.product,128)&&matches!(self.transport.as_str(),"usb"|"ble")
        &&self.generation>0&&self.layer_name.as_ref().is_none_or(|s|bounded_text(s,64))&&self.battery_percent.is_none_or(|p|p<=100)
    }
    pub(crate) fn verified(d:&Desktop)->Option<Self>{
        if !d.monitoring||d.busy||d.socket.is_some()||d.selected_profile.is_some()||d.layout_stale||
            d.ephemeral_usb==d.ephemeral_ble||d.ephemeral_edit.is_some()||d.ephemeral_reader.is_some()||
            d.pending_usb_edit.is_some()||d.direct_edit_pending.is_some()||d.takeover_pending.is_some()||d.usb_reconnecting{return None}
        let sel=d.selected.as_ref()?;let status=d.status.as_ref()?;let layout=d.layout.as_ref()?;
        if !status.connected||!layout.connected||status.direct_serial!=d.ephemeral_serial||layout.direct_serial!=d.ephemeral_serial||
            status.device!=layout.device||status.transport!=layout.transport||!d.accept_direct_identity(status.device.as_deref(),status.transport.as_deref()){return None}
        // Existing proof includes exact enumerated USB serial or explicit paired BLE OS identity.
        super::remembered_ui::verified_identity(sel,status)?;
        let result=Self{identity_serial:status.direct_serial.clone()?,product:status.device.clone()?,transport:status.transport.clone()?,generation:d.generation,
            layer:status.layer.and_then(|v|u8::try_from(v).ok()),layer_name:status.layer_name.clone().filter(|s|bounded_text(s,64)),
            wpm:status.wpm,profile:status.profile,battery_percent:status.battery_percent.filter(|p|*p<=100)};
        result.valid().then_some(result)
    }
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame{schema:u8,source:String,heartbeat_boottime_ms:u64,status:StatusProjection}
struct Session{dir:PathBuf,device:u64,inode:u64}
impl Session{
    fn new(runtime:&Path)->io::Result<Self>{
        private_dir(runtime)?;
        let root=runtime.join("tmk-beta-status");mkdir_private(&root)?;
        let v1=root.join("v1");mkdir_private(&v1)?;
        let mut nonce=[0u8;16];File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let nonce=nonce.iter().map(|b|format!("{b:02x}")).collect::<String>();
        let dir=v1.join(format!("session-{}-{nonce}",std::process::id()));
        DirBuilder::new().mode(0o700).create(&dir)?;private_dir(&dir)?;
        let m=fs::symlink_metadata(&dir)?;
        Ok(Self{dir,device:m.dev(),inode:m.ino()})
    }
    fn own(&self)->io::Result<()>{
        private_dir(&self.dir)?;
        let m=fs::symlink_metadata(&self.dir)?;
        if m.dev()!=self.device||m.ino()!=self.inode{return Err(invalid())}
        Ok(())
    }
    fn publish(&self,status:&StatusProjection)->io::Result<()>{
        self.own()?;
        if !status.valid(){return Err(invalid())}
        let frame=Frame{schema:1,source:"workbench-direct-read-only".into(),heartbeat_boottime_ms:boottime_ms()?,status:status.clone()};
        let raw=serde_json::to_vec(&frame).map_err(|_|invalid())?;
        if raw.len()>MAX_BYTES{return Err(invalid())}
        let tmp=self.dir.join("next.json");let dst=self.dir.join("status.json");
        // Unique directory; refuse unexpected or symlinked existing targets.
        if let Ok(m)=fs::symlink_metadata(&dst){
            if !m.is_file()||m.uid()!=unsafe{libc::geteuid()}||m.nlink()!=1||m.permissions().mode()&0o7777!=0o600{return Err(invalid())}
        }
        let mut f=OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW|libc::O_CLOEXEC).open(&tmp)?;
        let result=(||{f.write_all(&raw)?;drop(f);self.own()?;fs::rename(&tmp,&dst)})();
        if result.is_err(){let _=fs::remove_file(&tmp);}
        result
    }
}
impl Drop for Session{
    fn drop(&mut self){
        // Never recursively remove files or remove a replacement directory.
        if self.own().is_ok(){
            let p=self.dir.join("status.json");
            if fs::symlink_metadata(&p).is_ok_and(|m|m.is_file()&&m.uid()==unsafe{libc::geteuid()}&&m.nlink()==1&&m.permissions().mode()&0o7777==0o600){let _=fs::remove_file(p);}
            let _=fs::remove_dir(&self.dir);
        }
    }
}
#[derive(Default)]
pub(crate) struct Publisher{enabled:bool,session:Option<Session>,last:Option<StatusProjection>,sent:Option<Instant>}
impl Publisher{
    pub(crate) fn from_env()->Self{Self{enabled:std::env::var_os("TMK_WORKBENCH_BETA_STATUS").is_some_and(|v|v=="1"),..Default::default()}}
    pub(crate) fn enabled(&self)->bool{self.enabled}
    pub(crate) fn clear(&mut self){self.session=None;self.last=None;self.sent=None;}
    pub(crate) fn tick(&mut self,ctx:&eframe::egui::Context,projection:Option<StatusProjection>){
        if !self.enabled{return}
        let Some(projection)=projection else{self.clear();return};
        if self.sent.is_some_and(|s|s.elapsed()<HEARTBEAT)&&self.last.as_ref()==Some(&projection){
            ctx.request_repaint_after(self.sent.map(|s|HEARTBEAT.saturating_sub(s.elapsed())).unwrap_or(HEARTBEAT));return
        }
        if self.last.as_ref().is_some_and(|v|v.identity_serial!=projection.identity_serial||v.generation!=projection.generation||v.transport!=projection.transport){self.clear();}
        if self.session.is_none(){
            self.session=std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).and_then(|p|Session::new(&p).ok());
        }
        if self.session.as_ref().is_some_and(|s|s.publish(&projection).is_ok()){
            self.last=Some(projection);self.sent=Some(Instant::now());ctx.request_repaint_after(HEARTBEAT);
        }else{
            // No toast/diagnostic identity or repeated filesystem retries in animation loop.
            self.clear();self.enabled=false;
        }
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn projection()->StatusProjection{StatusProjection{identity_serial:"rynk:fixture".into(),product:"tmk-sam".into(),transport:"usb".into(),generation:2,layer:Some(1),layer_name:Some("Base".into()),wpm:Some(0),profile:Some(0),battery_percent:Some(88)}}
    struct Runtime(PathBuf);
    impl Runtime{fn new()->Self{let p=std::env::temp_dir().join(format!("tmk-status-test-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));DirBuilder::new().mode(0o700).create(&p).unwrap();Self(p)}}
    impl Drop for Runtime{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    #[test]fn local_protocol_exact_frame_and_cleanup(){
        let rt=Runtime::new();let s=Session::new(&rt.0).unwrap();let dir=s.dir.clone();
        s.publish(&projection()).unwrap();
        let raw=fs::read(dir.join("status.json")).unwrap();let f:Frame=serde_json::from_slice(&raw).unwrap();
        assert_eq!(f.schema,1);assert_eq!(f.status,projection());assert_eq!(f.source,"workbench-direct-read-only");assert!(boottime_ms().unwrap()-f.heartbeat_boottime_ms<=1000);
        assert_eq!(fs::metadata(dir.join("status.json")).unwrap().permissions().mode()&0o7777,0o600);
        let mut next=projection();next.profile=Some(1);s.publish(&next).unwrap();assert_eq!(serde_json::from_slice::<Frame>(&fs::read(dir.join("status.json")).unwrap()).unwrap().status,next);
        drop(s);assert!(!dir.exists());
    }
    #[test]fn refuses_unsafe_root_and_existing_symlink(){
        let rt=Runtime::new();let root=rt.0.join("tmk-beta-status");std::os::unix::fs::symlink("/tmp",&root).unwrap();assert!(Session::new(&rt.0).is_err());
        fs::remove_file(root).unwrap();let s=Session::new(&rt.0).unwrap();let dst=s.dir.join("status.json");std::os::unix::fs::symlink("/dev/null",&dst).unwrap();assert!(s.publish(&projection()).is_err());assert!(dst.is_symlink());drop(s);assert!(dst.is_symlink());
    }
    #[test]fn validates_projection_bounds(){
        for p in [StatusProjection{identity_serial:"rynk:RMK".into(),..projection()},StatusProjection{product:"bad\n".into(),..projection()},StatusProjection{transport:"auto".into(),..projection()},StatusProjection{generation:0,..projection()},StatusProjection{battery_percent:Some(101),..projection()}]{assert!(!p.valid());}
    }
}
