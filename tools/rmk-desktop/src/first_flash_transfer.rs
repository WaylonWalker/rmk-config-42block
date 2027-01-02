//! Experimental Linux transfer boundary. The production sink is compiled
//! only by the explicit first-flash-beta feature, never by default release
//! builds. Unit tests use only the in-memory fake sink.
use crate::first_flash::{self,Firmware,Volume};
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

#[cfg(feature="first-flash-beta")]
struct ApprovedSpare{
    model_id:&'static str, product:&'static str, protocol:&'static str, firmware_sha256:&'static str,
    source:&'static str, run:u64, board:&'static str, bootloader:&'static str,
    boot_model:Option<&'static str>, softdevice:Option<&'static str>,
    usb_parent:&'static str, usb_bus:u32, usb_device:u32, usb_serial:Option<&'static str>,
    mount_id:u64, major:u32, minor:u32, usb_parent_inode:(u64,u64), recovery_sha256:&'static str, evidence_sha256:&'static str,
}
// Deliberately empty until the owner provides exact spare bootloader INFO +
// physical USB/mount session, documented flash map and known-good recovery,
// and an independent review approves that one test profile. Friendly label,
// Board-ID or generic clone compatibility is never sufficient.
#[cfg(feature="first-flash-beta")]
const APPROVED_SPARES:&[ApprovedSpare]=&[];
#[cfg(feature="first-flash-beta")]
pub fn approved_spare(model:Firmware,volume:&Volume)->bool{
    let digest=|s:&str|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit());
    APPROVED_SPARES.iter().any(|a|
        first_flash::transfer_model_allowed(model)&&a.model_id==model.id&&a.product==model.product&&
        a.protocol==model.protocol&&a.firmware_sha256==model.sha256&&a.source==model.source&&a.run==model.run&&
        a.board==volume.info.board&&a.bootloader==volume.info.bootloader&&
        a.boot_model==volume.info.model.as_deref()&&a.softdevice==volume.info.softdevice.as_deref()&&
        volume.usb.parent.to_str()==Some(a.usb_parent)&&a.usb_bus==volume.usb.bus&&a.usb_device==volume.usb.device&&
        a.usb_serial==volume.usb.serial.as_deref()&&a.usb_parent_inode==volume.usb.parent_inode&&a.mount_id==volume.mount.id&&a.major==volume.mount.major&&a.minor==volume.mount.minor&&
        digest(a.recovery_sha256)&&digest(a.evidence_sha256))
}
#[cfg(all(feature="first-flash-review-beta",not(feature="first-flash-beta")))]
pub fn approved_spare(_model:Firmware,_volume:&Volume)->bool{false}
/// Frozen exact model/volume and owned, validated bytes. Consuming this value
/// on confirmation prevents repeating the same plan or reopening its path.
pub struct Plan{model:Firmware,volume:Volume,bytes:Vec<u8>,review_digest:String}
impl Plan{
    pub fn prepare(model:Firmware,volume:Volume,path:&Path)->Result<Self,String>{

        if !first_flash::review_model_allowed(model)||!volume.mount.writable{return Err("Exact reviewed model and writable bootloader required; held models are not admitted".into())}
        let bytes=first_flash::load_verified_bytes(path,model)?;
        // Bind exact in-process selection and bytes to a fresh public review
        // digest. Never serialize private identity or use a reusable token.
        let mut nonce=[0u8;32];
        let n=unsafe{libc::getrandom(nonce.as_mut_ptr().cast(),nonce.len(),0)};
        if n!=nonce.len() as isize{return Err("Cannot create fresh local review".into())}
        let mut review=format!("tmk-keyboard-transfer-v1\n{}\n{}\n{}\n{}\n{}",model.id,model.protocol,first_flash::candidate_id(&volume),model.sha256,bytes.len()).into_bytes();
        review.extend_from_slice(&nonce);
        let review_digest=first_flash::sha256(&review)?;
        Ok(Self{model,volume,bytes,review_digest})
    }
    pub fn model(&self)->Firmware{self.model}
    pub fn volume(&self)->&Volume{&self.volume}
    pub fn bytes(&self)->usize{self.bytes.len()}
    pub fn review_digest(&self)->&str{&self.review_digest}
    pub fn phrase(&self)->String{format!("FLASH {} {}",self.model.id,self.review_digest)}
    fn execute(self,phrase:&str,physical_confirmed:bool,recovery_confirmed:bool,sink:&mut impl Sink)->Outcome{
        if !physical_confirmed||!recovery_confirmed||phrase!=self.phrase(){
            return Outcome::NotStarted("Explicit model/controller confirmation was not completed".into())
        }
        if !first_flash::transfer_model_allowed(self.model)||!self.volume.mount.writable{
            return Outcome::NotStarted("Review no longer matches an allowed model/volume".into())
        }
        // Re-hash the exact immutable bytes in memory right before opening
        // the selected mount. Never trust a stale filename or previous check.
        if let Err(e)=first_flash::validate_bytes(&self.bytes,self.model){return Outcome::NotStarted(e)}
        copy_once(&self.volume,self.model.product,&self.bytes,sink)
    }
    #[cfg(all(feature="first-flash-review-beta",not(feature="first-flash-beta")))]
    pub fn execute_mounted(self,_phrase:&str,_physical_confirmed:bool,_recovery_confirmed:bool)->Outcome{
        Outcome::NotStarted("This package supports review only; no transfer sink is compiled".into())
    }
    #[cfg(feature="first-flash-beta")]
    pub fn execute_mounted(self,phrase:&str,physical_confirmed:bool,recovery_confirmed:bool)->Outcome{
        if !approved_spare(self.model,&self.volume){return Outcome::NotStarted("This exact physical spare/test profile has not been independently approved".into())}
        self.execute(phrase,physical_confirmed,recovery_confirmed,&mut MountedSink::default())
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
        let end=(written+64*1024).min(bytes.len());
        match sink.write_next(&bytes[written..end]){
            Ok(n) if n>0&&n<=end-written=>written+=n,
            Ok(_)=>return Outcome::Uncertain{acknowledged:written,reason:"No reliable write progress".into()},
            Err(e)=>return Outcome::Uncertain{acknowledged:written,reason:e},
        }
    }
    if let Err(e)=sink.sync(){return Outcome::Uncertain{acknowledged:written,reason:e}}
    Outcome::CopiedAwaitingVerification{acknowledged:written,product:product.into()}
}

#[cfg(any(test,feature="first-flash-beta"))]
fn create_at(dir:&std::fs::File)->std::io::Result<std::fs::File>{
    use std::os::fd::{AsRawFd,FromRawFd};
    let fd=unsafe{libc::openat(dir.as_raw_fd(),c"TMK-FIRMWARE.UF2".as_ptr(),
        libc::O_WRONLY|libc::O_CREAT|libc::O_EXCL|libc::O_NOFOLLOW|libc::O_CLOEXEC|libc::O_NONBLOCK,0o600)};
    if fd<0{Err(std::io::Error::last_os_error())}else{Ok(unsafe{std::fs::File::from_raw_fd(fd)})}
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
        let before=|reason:String|CreateFailure{before_transfer:true,reason};
        let uncertain=|reason:String|CreateFailure{before_transfer:false,reason};
        let dir=self.dir.as_ref().ok_or_else(||before("No pinned mount".into()))?;
        first_flash::recheck_transfer_volume(dir,expected).map_err(before)?;
        // Fixed literal relative to the pinned directory, not a path from
        // the UI. O_EXCL refuses existing regular files and symlinks.
        let file=match create_at(dir){Ok(f)=>f,Err(e)=>{
            return match e.raw_os_error(){
                Some(libc::EEXIST)|Some(libc::EROFS)|Some(libc::EACCES)|Some(libc::EPERM)=>Err(before(format!("Cannot exclusively create {DESTINATION}: {e}. No file overwritten."))),
                _=>Err(uncertain(format!("Create result uncertain: {e}. Do not retry automatically."))),
            }
        }};
        first_flash::verify_created_file(&file,expected).map_err(uncertain)?;
        self.file=Some(file);Ok(())
    }
    fn write_next(&mut self,bytes:&[u8])->Result<usize,String>{
        use std::io::Write;
        self.file.as_mut().ok_or("No exclusively created output")?.write(bytes).map_err(|e|e.to_string())
    }
    fn sync(&mut self)->Result<(),String>{
        use std::os::fd::IntoRawFd;
        let file=self.file.take().ok_or("No output to sync")?;
        file.sync_all().map_err(|_e|"Output sync uncertain")?;
        // Check close exactly once; a close error never authorizes retry.
        let fd=file.into_raw_fd();
        if unsafe{libc::close(fd)}!=0{return Err("Output close uncertain".into())} Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::first_flash::{Mount,UsbIdentity,BootInfo};
    use std::path::PathBuf;
    fn volume(id:u64)->Volume{
        Volume{mount:Mount{id,major:8,minor:id as u32,path:PathBuf::from(format!("/media/test{id}")),writable:true},
            usb:UsbIdentity{parent:PathBuf::from(format!("/sys/devices/usb{id}")),bus:1,device:id as u32,serial:None,parent_inode:(1,id)},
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

    #[test]fn admission_empty_and_explicit_sam_hold(){
        let volume=volume(1);
        for &model in first_flash::firmware().unwrap(){
            assert!(!approved_spare(model,&volume));
        }
        for &model in first_flash::beta_review_firmware().unwrap(){assert!(!approved_spare(model,&volume));assert!(!first_flash::transfer_model_allowed(model));}
        let sam=first_flash::select_model("tmk-sam").unwrap();
        assert!(Plan::prepare(sam,volume,std::path::Path::new("/does/not/exist")).is_err());
    }
    #[test]fn wrong_digest_recovery_or_modified_bytes_never_reach_sink(){
        let model=first_flash::select_model("shortblock").unwrap();
        let a=volume(1);
        let make=||Plan{model,volume:a.clone(),bytes:vec![0;512],review_digest:"a".repeat(64)};
        let phrase=make().phrase();
        let mut sink=FakeSink{live:Some(a.clone()),..Default::default()};
        for outcome in [make().execute("FLASH shortblock invalid",true,true,&mut sink),
            make().execute(&phrase,true,false,&mut sink),make().execute(&phrase,false,true,&mut sink),
            make().execute(&phrase,true,true,&mut sink)]{
            assert!(matches!(outcome,Outcome::NotStarted(_)));
        }
        assert_eq!((sink.rechecks,sink.creates,sink.writes),(0,0,0));
    }
    #[test]fn os_exclusive_nofollow_pinned_dir_in_temp_fixture_only(){
        use std::{fs,io::Write};
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root=std::env::temp_dir().join(format!("tmk-transfer-openat-{}-{nonce}",std::process::id()));
        fs::create_dir(&root).unwrap();let selected=root.join("selected");fs::create_dir(&selected).unwrap();
        let dir=fs::File::open(&selected).unwrap();
        fs::write(selected.join(DESTINATION),b"existing").unwrap();
        assert!(create_at(&dir).is_err());assert_eq!(fs::read(selected.join(DESTINATION)).unwrap(),b"existing");
        fs::remove_file(selected.join(DESTINATION)).unwrap();
        let target=root.join("target");fs::write(&target,b"unrelated").unwrap();
        std::os::unix::fs::symlink(&target,selected.join(DESTINATION)).unwrap();
        assert!(create_at(&dir).is_err());assert_eq!(fs::read(&target).unwrap(),b"unrelated");
        fs::remove_file(selected.join(DESTINATION)).unwrap();
        let old=root.join("original");fs::rename(&selected,&old).unwrap();fs::create_dir(&selected).unwrap();
        let mut f=create_at(&dir).unwrap();f.write_all(b"fixture-only").unwrap();drop(f);
        assert_eq!(fs::read(old.join(DESTINATION)).unwrap(),b"fixture-only");
        assert!(!selected.join(DESTINATION).exists());
        drop(dir);fs::remove_dir_all(root).unwrap();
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
    #[ignore="requires exact build-only Rynk 0.4 artifacts; mock volume, no device access"]
    fn actual_beta_review_is_never_transfer_authorization(){
        let root=std::path::PathBuf::from(std::env::var_os("TMK_BETA_UF2_FIXTURE_DIR").expect("exact beta fixture dir"));
        for &model in first_flash::beta_review_firmware().unwrap(){
            let v=volume(1);let path=root.join(model.file);
            let plan=Plan::prepare(model,v.clone(),&path).unwrap();
            assert_eq!(plan.bytes(),model.blocks*512);assert!(!approved_spare(model,&v));
            let phrase=plan.phrase();let mut sink=FakeSink{live:Some(v.clone()),..Default::default()};
            assert!(matches!(plan.execute(&phrase,true,true,&mut sink),Outcome::NotStarted(_)));
            assert_eq!((sink.rechecks,sink.creates,sink.writes),(0,0,0));
        }
    }
    #[test]
    #[ignore="requires the exact pinned green CI Wyatt15 artifact; fake sink only"]
    fn actual_manifest_confirmation_and_copy_fake_sink(){
        let root=PathBuf::from(std::env::var_os("TMK_UF2_FIXTURE_DIR").expect("exact fixture dir"));
        let model=first_flash::firmware().unwrap()[3];let a=volume(1);let path=root.join(model.file);
        let mut sink=FakeSink{live:Some(a.clone()),..Default::default()};
        let plan=Plan::prepare(model,a.clone(),&path).unwrap();
        assert!(matches!(plan.execute("FLASH shortblock",true,true,&mut sink),Outcome::NotStarted(_)));assert_eq!(sink.creates,0);
        let plan=Plan::prepare(model,a.clone(),&path).unwrap();
        let phrase=plan.phrase();assert!(matches!(plan.execute(&phrase,false,true,&mut sink),Outcome::NotStarted(_)));assert_eq!(sink.creates,0);
        let mut plan=Plan::prepare(model,a.clone(),&path).unwrap();plan.bytes[100]^=1;
        let phrase=plan.phrase();assert!(matches!(plan.execute(&phrase,true,true,&mut sink),Outcome::NotStarted(_)));assert_eq!(sink.creates,0);
        assert!(Plan::prepare(first_flash::firmware().unwrap()[0],a.clone(),&path).is_err());
        let plan=Plan::prepare(model,a,&path).unwrap();let exact=std::fs::read(&path).unwrap();
        let phrase=plan.phrase();assert!(matches!(plan.execute(&phrase,true,true,&mut sink),Outcome::CopiedAwaitingVerification{acknowledged,..} if acknowledged==exact.len()));
        assert_eq!(sink.creates,1);assert_eq!(sink.data,exact);assert_eq!(sink.syncs,1);
    }
}
