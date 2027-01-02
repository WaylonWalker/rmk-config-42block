//! Native local theme preference I/O; no owner, network, device or process.
use super::theme::Preference;
use std::{fs,io::{self,Read,Write},path::{Path,PathBuf},time::SystemTime};

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum State{Missing,Valid(Preference),Invalid}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
struct Stamp{len:u64,modified:Option<SystemTime>,inode:u64,dev:u64}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct Observation{pub state:State,stamp:Option<Stamp>}
impl Observation{
    pub fn effective(self)->Preference{match self.state{State::Valid(p)=>p,_=>Preference::FollowSystem}}
}
pub fn default_path()->Option<PathBuf>{
    let absolute=|k|std::env::var_os(k).map(PathBuf::from).filter(|p|p.is_absolute());
    #[cfg(target_os="windows")] let base=absolute("APPDATA");
    #[cfg(target_os="macos")] let base=absolute("HOME").map(|p|p.join("Library/Application Support"));
    #[cfg(not(any(target_os="windows",target_os="macos")))] let base=absolute("XDG_CONFIG_HOME").or_else(||absolute("HOME").map(|p|p.join(".config")));
    base.map(|p|p.join("ticklemykeys/workbench-theme"))
}
fn stamp(m:&fs::Metadata)->Stamp{
    #[cfg(unix)]let(inode,dev)={use std::os::unix::fs::MetadataExt;(m.ino(),m.dev())};
    #[cfg(not(unix))]let(inode,dev)=(0,0);
    Stamp{len:m.len(),modified:m.modified().ok(),inode,dev}
}
pub fn observe(path:&Path)->Observation{
    match platform::read(path){
        Ok((s,m))=>Observation{state:Preference::from_key(s.trim()).map(State::Valid).unwrap_or(State::Invalid),stamp:Some(stamp(&m))},
        Err(e)=>Observation{state:if e.kind()==io::ErrorKind::NotFound{State::Missing}else{State::Invalid},stamp:None}
    }
}
pub fn save(path:&Path,p:Preference)->io::Result<()>{platform::save(path,p)}

#[cfg(target_os="linux")]
mod platform{
    use super::*;
    use std::{ffi::{CString,OsStr},os::{fd::{AsRawFd,FromRawFd},unix::{ffi::OsStrExt,fs::MetadataExt}},path::Component,sync::atomic::{AtomicU64,Ordering}};
    static NEXT:AtomicU64=AtomicU64::new(0);
    fn invalid()->io::Error{io::Error::new(io::ErrorKind::InvalidData,"Unsafe Workbench preference path")}
    fn name(s:&OsStr)->io::Result<CString>{CString::new(s.as_bytes()).map_err(|_|invalid())}
    fn uid()->u32{unsafe{libc::geteuid()}}
    fn dir_safe(m:&fs::Metadata,last:bool)->bool{
        m.is_dir()&&(m.uid()==uid()||(!last&&m.uid()==0))&&
            (m.mode()&0o022==0||(!last&&m.uid()==0&&m.mode()&libc::S_ISVTX!=0))
    }
    fn at(dir:&fs::File,n:&CString,flags:i32,mode:u32)->io::Result<fs::File>{
        let fd=unsafe{libc::openat(dir.as_raw_fd(),n.as_ptr(),flags|libc::O_CLOEXEC|libc::O_NOFOLLOW,mode)};
        if fd<0{Err(io::Error::last_os_error())}else{Ok(unsafe{fs::File::from_raw_fd(fd)})}
    }
    fn parent(path:&Path,create:bool)->io::Result<(fs::File,CString)>{
        let p=path.parent().ok_or_else(invalid)?;let leaf=name(path.file_name().ok_or_else(invalid)?)?;
        if !p.is_absolute(){return Err(invalid())}
        let mut dir=fs::File::open("/")?;
        for part in p.components(){
            let Component::Normal(raw)=part else{if part==Component::RootDir{continue}else{return Err(invalid())}};
            let n=name(raw)?;let flags=libc::O_RDONLY|libc::O_DIRECTORY;
            let next=match at(&dir,&n,flags,0){
                Err(e) if create&&e.kind()==io::ErrorKind::NotFound=>{
                    if !dir_safe(&dir.metadata()?,true){return Err(invalid())}
                    let rc=unsafe{libc::mkdirat(dir.as_raw_fd(),n.as_ptr(),0o700)};
                    if rc!=0{let e=io::Error::last_os_error();if e.kind()!=io::ErrorKind::AlreadyExists{return Err(e)}}
                    at(&dir,&n,flags,0)?
                },other=>other?
            };
            if !dir_safe(&next.metadata()?,false){return Err(invalid())}dir=next;
        }
        if !dir_safe(&dir.metadata()?,true){return Err(invalid())}
        Ok((dir,leaf))
    }
    fn checked(dir:&fs::File,n:&CString)->io::Result<fs::File>{
        let f=at(dir,n,libc::O_RDONLY|libc::O_NONBLOCK,0)?;let m=f.metadata()?;
        if !m.is_file()||m.uid()!=uid()||m.nlink()!=1||m.mode()&0o7022!=0||m.len()>64{return Err(invalid())}
        Ok(f)
    }
    fn existing(dir:&fs::File,n:&CString)->io::Result<Option<Stamp>>{
        match checked(dir,n){Ok(f)=>Ok(Some(stamp(&f.metadata()?))),
            Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(None),Err(e)=>Err(e)}
    }
    pub fn read(path:&Path)->io::Result<(String,fs::Metadata)>{
        let(dir,n)=parent(path,false)?;let mut f=checked(&dir,&n)?;let m=f.metadata()?;
        let mut s=String::new();Read::by_ref(&mut f).take(65).read_to_string(&mut s)?;
        if s.len()>64||stamp(&f.metadata()?)!=stamp(&m){return Err(invalid())}Ok((s,m))
    }
    pub fn save(path:&Path,pref:Preference)->io::Result<()>{
        let(dir,n)=parent(path,true)?;let _=existing(&dir,&n)?;
        // Serialize cooperative GUI/CLI writers, but never block a UI thread.
        let lock=name(OsStr::new(".workbench-theme.lock"))?;
        let lockfile=at(&dir,&lock,libc::O_RDWR|libc::O_CREAT|libc::O_NONBLOCK,0o600)?;
        let lm=lockfile.metadata()?;
        if !lm.is_file()||lm.uid()!=uid()||lm.nlink()!=1||lm.mode()&0o7022!=0{return Err(invalid())}
        if unsafe{libc::flock(lockfile.as_raw_fd(),libc::LOCK_EX|libc::LOCK_NB)}!=0{return Err(io::Error::last_os_error())}
        let before=existing(&dir,&n)?;
        let tmp=name(OsStr::new(&format!(".workbench-theme.tmp-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed))))?;
        let mut f=at(&dir,&tmp,libc::O_WRONLY|libc::O_CREAT|libc::O_EXCL,0o600)?;
        let result=(||{
            writeln!(f,"{}",pref.key())?;f.sync_all()?;let after=stamp(&f.metadata()?);
            if existing(&dir,&n)?!=before{return Err(io::Error::new(io::ErrorKind::WouldBlock,"Preference changed during save"))}
            let(active,_)=parent(path,false)?;let m=dir.metadata()?;let a=active.metadata()?;
            if (m.ino(),m.dev())!=(a.ino(),a.dev()){return Err(invalid())}
            if unsafe{libc::renameat(dir.as_raw_fd(),tmp.as_ptr(),dir.as_raw_fd(),n.as_ptr())}!=0{return Err(io::Error::last_os_error())}
            dir.sync_all()?;
            // Exact readback from the active path, not an assumed saved value.
            let(s,actual)=read(path)?;
            if stamp(&actual)!=after||Preference::from_key(s.trim())!=Some(pref){return Err(invalid())}
            Ok(())
        })();
        if result.is_err(){unsafe{libc::unlinkat(dir.as_raw_fd(),tmp.as_ptr(),0)};}
        result
    }
}
#[cfg(not(target_os="linux"))]
mod platform{
    use super::*;
    pub fn read(path:&Path)->io::Result<(String,fs::Metadata)>{
        let m=fs::symlink_metadata(path)?;
        if !m.is_file()||m.len()>64{return Err(io::ErrorKind::InvalidData.into())}
        let mut f=fs::File::open(path)?;let actual=f.metadata()?;
        if stamp(&m)!=stamp(&actual)||!actual.is_file(){return Err(io::ErrorKind::InvalidData.into())}
        let mut s=String::new();Read::by_ref(&mut f).take(65).read_to_string(&mut s)?;
        if s.len()>64{return Err(io::ErrorKind::InvalidData.into())}Ok((s,actual))
    }
    // Current native GUI behavior on other platforms remains unchanged; the
    // opt-in headless helper is Linux-only until native filesystem proof.
    pub fn save(path:&Path,p:Preference)->io::Result<()>{super::super::theme::save_preference(path,p)}
}
#[cfg(all(target_os="linux",feature="theme-cli-lab"))]
pub fn command(args:&[std::ffi::OsString])->i32{
    use serde_json::json;
    const SCHEMA:&str="tmk.theme.preference.v1";
    // Explicitly serialized capability record; unlike an incidental argument
    // string comparison, this remains present in an optimized feature ELF.
    const CAPABILITY_MARKER:&str="TMK_THEME_FEATURE_V1:8be58140927108b06ebdf901a14f049adebffd4dc6678573f4bf797e56078177";
    let mut result=json!({"schema":SCHEMA,"scope":"workbench-local","device_changes":false,"owner_changes":false,"catalog_sha256":"8be58140927108b06ebdf901a14f049adebffd4dc6678573f4bf797e56078177"});
    let verb=args.first().and_then(|v|v.to_str());let path=default_path();
    let current=||path.as_deref().map(observe);
    let describe=|o:Option<Observation>|{
        let state=match o.map(|v|v.state){Some(State::Missing)=>"default",Some(State::Valid(_))=>"saved",Some(State::Invalid)=>"invalid",None=>"unavailable"};
        let p=o.map(Observation::effective).unwrap_or(Preference::FollowSystem);
        json!({"key":p.key(),"label":p.label(),"state":state})
    };
    let code=match(verb,args.len()){
        (Some("schema"),1)=>{result["operations"]=json!(["list","get","set"]);result["aliases"]=json!({"markata-dark":"default-dark","markata-light":"default-light"});result["capability_marker"]=json!(CAPABILITY_MARKER);0},
        (Some("list"),1)=>{result["themes"]=json!(Preference::all().map(|p|json!({"key":p.key(),"label":p.label()})).collect::<Vec<_>>());result["preference"]=describe(current());0},
        (Some("get"),1)=>{result["preference"]=describe(current());0},
        (Some("set"),2)=>match(path.as_deref(),args[1].to_str().and_then(Preference::from_key)){
            (Some(path),Some(p))=>match save(path,p){
                Ok(())=>{let o=observe(path);if o.state==State::Valid(p){result["status"]=json!("saved");result["preference"]=describe(Some(o));0}else{result["status"]=json!("unverified");result["changed"]=serde_json::Value::Null;result["reason"]=json!("Preference changed before receipt");1}},
                Err(_)=>{result["status"]=json!("unverified");result["changed"]=serde_json::Value::Null;result["reason"]=json!("Preference could not be safely saved or verified");1}
            },
            (_,None)=>{result["status"]=json!("refused");result["reason"]=json!("Unknown exact theme key; use list");2},
            (None,Some(_))=>{result["status"]=json!("refused");result["reason"]=json!("Workbench preference path unavailable");1}
        },
        _=>{result["status"]=json!("refused");result["reason"]=json!("Use schema, list, get, or set KEY");2}
    };
    println!("{}",result);code
}

#[cfg(all(test,target_os="linux"))]
mod tests{
    use super::*;
    use std::os::unix::fs::{MetadataExt,PermissionsExt,symlink};
    fn temp()->PathBuf{
        let p=std::env::temp_dir().join(format!("tmk-pref-{}-{}",std::process::id(),SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&p).unwrap();p
    }
    #[test]fn no_read_creation_and_same_key_atomic_stamp(){
        let root=temp();let p=root.join("tmk/workbench-theme");
        assert_eq!(observe(&p).state,State::Missing);assert!(!p.parent().unwrap().exists());
        let chosen=Preference::from_key("2bit-demichrome").unwrap();save(&p,chosen).unwrap();let a=observe(&p);
        assert_eq!(a.state,State::Valid(chosen));assert_eq!(fs::metadata(&p).unwrap().mode()&0o777,0o600);
        save(&p,chosen).unwrap();assert_ne!(a,observe(&p));
        save(&p,Preference::from_key("markata-light").unwrap()).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(),"default-light\n");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]fn refuses_unsafe_targets(){
        let root=temp();let other=root.join("outside");fs::write(&other,"paper\n").unwrap();
        let p=root.join("workbench-theme");symlink(&other,&p).unwrap();
        assert_eq!(observe(&p).state,State::Invalid);assert!(save(&p,Preference::Graphite).is_err());
        assert_eq!(fs::read_to_string(&other).unwrap(),"paper\n");fs::remove_file(&p).unwrap();
        fs::hard_link(&other,&p).unwrap();assert!(save(&p,Preference::Graphite).is_err());fs::remove_file(&p).unwrap();
        fs::write(&p,"paper\n").unwrap();fs::set_permissions(&p,fs::Permissions::from_mode(0o666)).unwrap();assert!(save(&p,Preference::Graphite).is_err());
        let dir=root.join("real");fs::create_dir(&dir).unwrap();symlink(&dir,root.join("link")).unwrap();assert!(save(&root.join("link/workbench-theme"),Preference::Graphite).is_err());assert!(!dir.join("workbench-theme").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]fn regular_unknown_explicit_repair_but_oversize_refuses(){
        let root=temp();let p=root.join("workbench-theme");fs::write(&p,"unknown\n").unwrap();
        assert_eq!(observe(&p).effective(),Preference::FollowSystem);assert_eq!(observe(&p).state,State::Invalid);
        save(&p,Preference::Paper).unwrap();assert_eq!(observe(&p).state,State::Valid(Preference::Paper));
        fs::write(&p,vec![b'x';65]).unwrap();assert!(save(&p,Preference::Graphite).is_err());assert_eq!(fs::metadata(&p).unwrap().len(),65);
        fs::remove_dir_all(root).unwrap();
    }
}
