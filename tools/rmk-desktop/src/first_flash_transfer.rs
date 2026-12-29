//! Experimental Linux transfer boundary. The production sink is compiled
//! only by the explicit first-flash-beta feature, never by default release
//! builds. Unit tests use only the in-memory fake sink.
use crate::first_flash::{self,Firmware,Volume,FIRMWARE};
use std::path::Path;

pub const DESTINATION:&str="TMK-FIRMWARE.UF2";

#[derive(Debug,PartialEq,Eq)]
pub enum Outcome{
    NotStarted(String),
    Uncertain{acknowledged:usize,reason:String},
    CopiedAwaitingVerification{acknowledged:usize,product:String},
}
struct CreateFailure { before_transfer:bool,reason:String }
trait Sink{
    fn recheck(&mut self,expected:&Volume)->Result<(),String>;
    fn create_exclusive(&mut self,expected:&Volume)->Result<(),CreateFailure>;
    fn write_next(&mut self,bytes:&[u8])->Result<usize,String>;
    fn sync(&mut self)->Result<(),String>;
}

/// Frozen exact model/volume and owned, validated bytes. Consuming this value
/// on confirmation prevents repeating the same plan or reopening its path.
pub struct Plan{model:Firmware,volume:Volume,bytes:Vec<u8>}
impl Plan{
    pub fn prepare(model:Firmware,volume:Volume,path:&Path)->Result<Self,String>{
        if !FIRMWARE.contains(&model)||!volume.mount.writable{return Err("Select an exact reviewed model and writable bootloader volume".into())}
        let bytes=first_flash::load_verified_bytes(path,model)?;
        Ok(Self{model,volume,bytes})
    }
    pub fn model(&self)->Firmware{self.model}
    pub fn volume(&self)->&Volume{&self.volume}
    pub fn bytes(&self)->usize{self.bytes.len()}
    pub fn phrase(&self)->String{format!("FLASH {}",self.model.product)}
    fn execute(self,phrase:&str,physical_confirmed:bool,sink:&mut impl Sink)->Outcome{
        if !physical_confirmed||phrase!=self.phrase(){
            return Outcome::NotStarted("Explicit model/controller confirmation was not completed".into())
        }
        if !FIRMWARE.contains(&self.model)||!self.volume.mount.writable{
            return Outcome::NotStarted("Review no longer matches an allowed model/volume".into())
        }
        // Re-hash the exact immutable bytes in memory right before opening
        // the selected mount. Never trust a stale filename or previous check.
        if let Err(e)=first_flash::validate_bytes(&self.bytes,self.model){return Outcome::NotStarted(e)}
        copy_once(&self.volume,self.model.product,&self.bytes,sink)
    }
    #[cfg(feature="first-flash-beta")]
    pub fn execute_mounted(self,phrase:&str,physical_confirmed:bool)->Outcome{
        self.execute(phrase,physical_confirmed,&mut MountedSink::default())
    }
}
fn copy_once(volume:&Volume,product:&str,bytes:&[u8],sink:&mut impl Sink)->Outcome{
    if let Err(e)=sink.recheck(volume){return Outcome::NotStarted(e)}
    if let Err(e)=sink.create_exclusive(volume){
        return if e.before_transfer{Outcome::NotStarted(e.reason)}else{Outcome::Uncertain{acknowledged:0,reason:e.reason}}
    }
    let mut written=0;
    while written<bytes.len(){
        // Short successful writes advance only the unacknowledged suffix.
        // Any error, interruption or zero progress stops; never retry a
        // failed write, overwrite, unlink, remount, or repeat the transfer.
        match sink.write_next(&bytes[written..]){
            Ok(n) if n>0&&n<=bytes.len()-written=>written+=n,
            Ok(_)=>return Outcome::Uncertain{acknowledged:written,reason:"No reliable write progress".into()},
            Err(e)=>return Outcome::Uncertain{acknowledged:written,reason:e},
        }
    }
    if let Err(e)=sink.sync(){return Outcome::Uncertain{acknowledged:written,reason:e}}
    Outcome::CopiedAwaitingVerification{acknowledged:written,product:product.into()}
}

#[cfg(feature="first-flash-beta")]
#[derive(Default)]
struct MountedSink{dir:Option<std::fs::File>,file:Option<std::fs::File>}
#[cfg(feature="first-flash-beta")]
impl Sink for MountedSink{
    fn recheck(&mut self,expected:&Volume)->Result<(),String>{
        self.dir=Some(first_flash::pin_transfer_volume(expected)?);Ok(())
    }
    fn create_exclusive(&mut self,expected:&Volume)->Result<(),CreateFailure>{
        use std::os::fd::{AsRawFd,FromRawFd};
        let before=|reason:String|CreateFailure{before_transfer:true,reason};
        let uncertain=|reason:String|CreateFailure{before_transfer:false,reason};
        let dir=self.dir.as_ref().ok_or_else(||before("No pinned mount".into()))?;
        first_flash::recheck_transfer_volume(dir,expected).map_err(before)?;
        // Fixed literal relative to the pinned directory, not a path from
        // the UI. O_EXCL refuses existing regular files and symlinks.
        let fd=unsafe{libc::openat(dir.as_raw_fd(),c"TMK-FIRMWARE.UF2".as_ptr(),
            libc::O_WRONLY|libc::O_CREAT|libc::O_EXCL|libc::O_NOFOLLOW|libc::O_CLOEXEC|libc::O_NONBLOCK,0o600)};
        if fd<0{
            let e=std::io::Error::last_os_error();
            return match e.raw_os_error(){
                Some(libc::EEXIST)|Some(libc::EROFS)|Some(libc::EACCES)|Some(libc::EPERM)=>Err(before(format!("Cannot exclusively create {DESTINATION}: {e}. No file overwritten."))),
                _=>Err(uncertain(format!("Create result uncertain: {e}. Do not retry automatically."))),
            }
        }
        let file=unsafe{std::fs::File::from_raw_fd(fd)};
        first_flash::verify_created_file(&file,expected).map_err(uncertain)?;
        self.file=Some(file);Ok(())
    }
    fn write_next(&mut self,bytes:&[u8])->Result<usize,String>{
        use std::io::Write;
        self.file.as_mut().ok_or("No exclusively created output")?.write(bytes).map_err(|e|e.to_string())
    }
    fn sync(&mut self)->Result<(),String>{
        self.file.as_ref().ok_or("No output to sync")?.sync_all().map_err(|e|e.to_string())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::first_flash::{Mount,UsbIdentity,BootInfo};
    use std::path::PathBuf;
    fn volume(id:u64)->Volume{
        Volume{mount:Mount{id,major:8,minor:id as u32,path:PathBuf::from(format!("/media/test{id}")),writable:true},
            usb:UsbIdentity{parent:PathBuf::from(format!("/sys/devices/usb{id}")),bus:1,device:id as u32,serial:None},
            info:BootInfo{board:"nRF52840-nicenano".into(),bootloader:"fixture".into(),model:None,softdevice:None}}
    }
    #[derive(Default)]
    struct FakeSink{live:Option<Volume>,existing:Option<&'static str>,create_uncertain:bool,fail_after:Option<usize>,sync_fails:bool,rechecks:usize,creates:usize,writes:usize,syncs:usize,data:Vec<u8>}
    impl Sink for FakeSink{
        fn recheck(&mut self,expected:&Volume)->Result<(),String>{
            self.rechecks+=1;if self.live.as_ref()!=Some(expected){Err("Selected mount/USB changed".into())}else{Ok(())}
        }
        fn create_exclusive(&mut self,_:&Volume)->Result<(),CreateFailure>{
            self.creates+=1;
            if let Some(kind)=self.existing{return Err(CreateFailure{before_transfer:true,reason:format!("Existing {kind}; no overwrite")})}
            if self.create_uncertain{return Err(CreateFailure{before_transfer:false,reason:"Unplug during create".into()})}Ok(())
        }
        fn write_next(&mut self,bytes:&[u8])->Result<usize,String>{
            self.writes+=1;
            if self.fail_after.is_some_and(|n|self.data.len()>=n){return Err("Unplug".into())}
            let max=self.fail_after.map(|n|n-self.data.len()).unwrap_or(bytes.len());
            let n=bytes.len().min(max).min(3);self.data.extend_from_slice(&bytes[..n]);Ok(n)
        }
        fn sync(&mut self)->Result<(),String>{self.syncs+=1;if self.sync_fails{Err("Reboot before sync".into())}else{Ok(())}}
    }
    #[test]fn wrong_volume_or_changed_identity_refuse_before_create(){
        let a=volume(1);let b=volume(2);let data=b"fixture";
        for live in [None,Some(b),Some({let mut v=a.clone();v.mount.id=2;v}),Some({let mut v=a.clone();v.usb.device=2;v}),Some({let mut v=a.clone();v.info.bootloader="changed".into();v})]{
            let mut sink=FakeSink{live,..Default::default()};
            assert!(matches!(copy_once(&a,"fixture",data,&mut sink),Outcome::NotStarted(_)));
            assert_eq!((sink.rechecks,sink.creates,sink.writes),(1,0,0));assert!(sink.data.is_empty());
        }
    }
    #[test]fn exclusive_create_never_overwrites_regular_or_symlink(){
        let a=volume(1);for existing in ["regular file","symlink"]{
            let mut sink=FakeSink{live:Some(a.clone()),existing:Some(existing),..Default::default()};
            assert!(matches!(copy_once(&a,"fixture",b"fixture",&mut sink),Outcome::NotStarted(_)));
            assert_eq!((sink.creates,sink.writes,sink.syncs),(1,0,0));
        }
    }
    #[test]fn exact_single_copy_and_partial_or_uncertain_failure_never_retry(){
        let a=volume(1);let bytes=b"fixture-uf2";
        let mut sink=FakeSink{live:Some(a.clone()),..Default::default()};
        assert_eq!(copy_once(&a,"fixture",bytes,&mut sink),Outcome::CopiedAwaitingVerification{acknowledged:bytes.len(),product:"fixture".into()});
        assert_eq!((sink.creates,sink.syncs),(1,1));assert_eq!(sink.data,bytes);
        let mut sink=FakeSink{live:Some(a.clone()),fail_after:Some(4),..Default::default()};
        assert!(matches!(copy_once(&a,"fixture",bytes,&mut sink),Outcome::Uncertain{acknowledged:4,..}));
        assert_eq!(sink.data,&bytes[..4]);assert_eq!((sink.creates,sink.writes,sink.syncs),(1,3,0));
        let mut sink=FakeSink{live:Some(a.clone()),create_uncertain:true,..Default::default()};
        assert!(matches!(copy_once(&a,"fixture",bytes,&mut sink),Outcome::Uncertain{acknowledged:0,..}));assert_eq!((sink.creates,sink.writes),(1,0));
        let mut sink=FakeSink{live:Some(a.clone()),sync_fails:true,..Default::default()};
        assert!(matches!(copy_once(&a,"fixture",bytes,&mut sink),Outcome::Uncertain{acknowledged,..} if acknowledged==bytes.len()));assert_eq!((sink.creates,sink.syncs),(1,1));
    }
    #[test]
    #[ignore="requires the exact pinned green CI Wyatt15 artifact; fake sink only"]
    fn actual_manifest_confirmation_and_copy_fake_sink(){
        let root=PathBuf::from(std::env::var_os("TMK_UF2_FIXTURE_DIR").expect("exact fixture dir"));
        let model=FIRMWARE[3];let a=volume(1);let path=root.join(model.file);
        let mut sink=FakeSink{live:Some(a.clone()),..Default::default()};
        let plan=Plan::prepare(model,a.clone(),&path).unwrap();
        assert!(matches!(plan.execute("FLASH shortblock",true,&mut sink),Outcome::NotStarted(_)));assert_eq!(sink.creates,0);
        let plan=Plan::prepare(model,a.clone(),&path).unwrap();
        assert!(matches!(plan.execute("FLASH wyatt-macro15",false,&mut sink),Outcome::NotStarted(_)));assert_eq!(sink.creates,0);
        let mut plan=Plan::prepare(model,a.clone(),&path).unwrap();plan.bytes[100]^=1;
        assert!(matches!(plan.execute("FLASH wyatt-macro15",true,&mut sink),Outcome::NotStarted(_)));assert_eq!(sink.creates,0);
        assert!(Plan::prepare(FIRMWARE[0],a.clone(),&path).is_err());
        let plan=Plan::prepare(model,a,&path).unwrap();let exact=std::fs::read(&path).unwrap();
        assert!(matches!(plan.execute("FLASH wyatt-macro15",true,&mut sink),Outcome::CopiedAwaitingVerification{acknowledged,..} if acknowledged==exact.len()));
        assert_eq!(sink.creates,1);assert_eq!(sink.data,exact);assert_eq!(sink.syncs,1);
    }
}
