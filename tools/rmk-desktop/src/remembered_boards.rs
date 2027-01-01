//! Linux local remembered-board labels, not device identity authorization.
//! Only an explicitly requested, verified successful open may call
//! remember_verified; polling, scan results and enrollment do not write here.
#![cfg(target_os = "linux")]

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::CString;
use std::fs::{self, File, OpenOptions, DirBuilder};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const FILENAME: &str = "boards-v1.json";
const LOCKFILE: &str = "boards-v1.lock";
const FOLDERS: [&str; 3] = ["ticklemykeys", "rmk", "remembered"];
const MAX_RECORDS: usize = 64;
const MAX_BYTES: usize = 128 * 1024;
const MAX_BLE_BYTES: usize = 1024;
static TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "transport", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Link {
    Usb { serial: String },
    Ble { serial: String, os_id: String },
}
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity {
    pub product: String,
    pub link: Link,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RememberedBoard {
    pub identity: Identity,
    pub label: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    schema_version: u32,
    boards: Vec<RememberedBoard>,
}

fn display_safe(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' |
        '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' |
        '\u{2060}'..='\u{206f}' | '\u{feff}')
}
fn valid_product(product: &str) -> bool {
    !product.trim().is_empty() && product.len() <= 128 && product.chars().all(display_safe)
}
fn valid_serial(serial: &str) -> bool {
    serial.strip_prefix("rynk:").is_some_and(|s| !s.is_empty() && s.len() <= 27
        && !s.eq_ignore_ascii_case("rmk") && s.bytes().all(|c| c.is_ascii_graphic()))
}
pub(crate) fn normalize_label(label: &str) -> Result<String, String> {
    // Bound bytes before decoding/counting and reject hidden formatting;
    // keep ordinary Unicode names and trim surrounding whitespace only.
    if label.len() > 256 || !label.chars().all(display_safe) {
        return Err("Board label must be 1–64 printable characters".into());
    }
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 64 {
        return Err("Board label must be 1–64 printable characters".into());
    }
    Ok(label.to_owned())
}
fn ordered_json(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut pairs: Vec<_> = map.into_iter().collect();
            pairs.sort_by(|a,b| a.0.cmp(&b.0));
            serde_json::Value::Object(pairs.into_iter().map(|(k,v)|(k,ordered_json(v))).collect())
        }
        serde_json::Value::Array(items) => serde_json::Value::Array(items.into_iter().map(ordered_json).collect()),
        other => other,
    }
}
fn canonical_ble(id: &str) -> Result<String, String> {
    if id.is_empty() || id.len() > MAX_BLE_BYTES {
        return Err("Expected exact verified OS Bluetooth identity".into());
    }
    let value: serde_json::Value = serde_json::from_str(id)
        .map_err(|_| "Expected exact verified JSON OS Bluetooth identity")?;
    let nonempty = match &value {
        serde_json::Value::Object(m) => !m.is_empty(),
        serde_json::Value::Array(a) => !a.is_empty(),
        serde_json::Value::String(s) => !s.trim().is_empty() && s.chars().all(display_safe),
        _ => false,
    };
    if !nonempty { return Err("Expected exact verified OS Bluetooth identity".into()); }
    // This is only a local record key. The backend's real typed OS identity
    // check is mandatory before every explicit BLE open; never infer link
    // equality from a firmware string or advertisement suffix.
    let value = serde_json::to_string(&ordered_json(value)).map_err(|e|e.to_string())?;
    if value.len() > MAX_BLE_BYTES { return Err("Bluetooth identity is too long".into()); }
    Ok(value)
}
impl Identity {
    pub(crate) fn usb(product: &str, serial: &str) -> Result<Self, String> {
        if !valid_product(product) || !valid_serial(serial) {
            return Err("Expected exact USB product and non-default Rynk serial".into());
        }
        Ok(Self { product: product.to_owned(), link: Link::Usb { serial: serial.to_owned() } })
    }
    pub(crate) fn ble(product: &str, serial: &str, os_id: &str) -> Result<Self, String> {
        if !valid_product(product) || !valid_serial(serial) { return Err("Expected verified reported product and non-default Rynk serial".into()); }
        Ok(Self { product: product.to_owned(), link: Link::Ble { serial: serial.to_owned(), os_id: canonical_ble(os_id)? } })
    }
    fn validate(&self) -> Result<(), String> {
        let exact = match &self.link {
            Link::Usb{serial} => Self::usb(&self.product,serial)?,
            Link::Ble{serial,os_id} => Self::ble(&self.product,serial,os_id)?,
        };
        if exact != *self { return Err("Noncanonical remembered-board identity".into()); }
        Ok(())
    }
}

fn config_home() -> Result<PathBuf, String> {
    let root = std::env::var_os("XDG_CONFIG_HOME").filter(|s|!s.is_empty()).map(PathBuf::from)
        .or_else(||std::env::var_os("HOME").filter(|s|!s.is_empty()).map(|p|PathBuf::from(p).join(".config")))
        .ok_or("Local configuration directory unavailable")?;
    if !root.is_absolute() { return Err("XDG_CONFIG_HOME must be absolute".into()); }
    Ok(root)
}
fn io_error(e: io::Error) -> String { format!("Remembered-board storage: {e}") }
fn c_name(name: &str) -> io::Result<CString> {
    CString::new(name).map_err(|_|io::Error::new(io::ErrorKind::InvalidInput,"Invalid local file name"))
}
fn open_at(parent: &File, name: &str, flags: i32, mode: libc::mode_t) -> io::Result<File> {
    let name=c_name(name)?;
    let fd=unsafe { libc::openat(parent.as_raw_fd(),name.as_ptr(),flags|libc::O_CLOEXEC|libc::O_NOFOLLOW,mode) };
    if fd<0 { Err(io::Error::last_os_error()) } else { Ok(unsafe{File::from_raw_fd(fd)}) }
}
fn mkdir_at(parent: &File, name: &str) -> io::Result<()> {
    let name=c_name(name)?;
    if unsafe{libc::mkdirat(parent.as_raw_fd(),name.as_ptr(),0o700)}==0 {return Ok(())}
    let e=io::Error::last_os_error();
    if e.kind()==io::ErrorKind::AlreadyExists {Ok(())} else {Err(e)}
}
fn check_directory(file: &File, private: bool) -> Result<(), String> {
    let m=file.metadata().map_err(io_error)?;
    let forbidden=if private {0o077}else{0o022};
    if !m.is_dir() || m.uid()!=unsafe{libc::geteuid()} || m.mode()&forbidden!=0 {
        return Err("Remembered-board directory is not private/user-owned".into());
    }
    Ok(())
}
fn private_directory(root: &Path, create: bool) -> Result<Option<File>, String> {
    if !root.is_absolute() {return Err("Local configuration path must be absolute".into())}
    if create {
        // XDG root itself can be an existing 0755 user-owned directory.
        DirBuilder::new().recursive(true).mode(0o700).create(root).map_err(io_error)?;
    }
    let mut parent=match OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY|libc::O_NOFOLLOW|libc::O_CLOEXEC).open(root) {
        Ok(file)=>file,
        Err(e) if !create&&e.kind()==io::ErrorKind::NotFound=>return Ok(None),
        Err(e)=>return Err(io_error(e)),
    };
    check_directory(&parent,false)?;
    // All paths below the XDG root are traversed using openat and nofollow;
    // subsequent read/rename/lock uses the pinned directory descriptor.
    for (i,name) in FOLDERS.iter().enumerate() {
        if create {mkdir_at(&parent,name).map_err(io_error)?;}
        parent=match open_at(&parent,name,libc::O_RDONLY|libc::O_DIRECTORY,0) {
            Ok(file)=>file,
            Err(e) if !create && e.kind()==io::ErrorKind::NotFound=>return Ok(None),
            Err(e)=>return Err(io_error(e)),
        };
        check_directory(&parent,i==FOLDERS.len()-1)?;
    }
    Ok(Some(parent))
}
fn private_regular(file: &File, size: Option<u64>) -> Result<(), String> {
    let m=file.metadata().map_err(io_error)?;
    if !m.is_file() || m.uid()!=unsafe{libc::geteuid()} || m.mode()&0o077!=0 || m.nlink()!=1 {
        return Err("Remembered-board file is not a private user-owned regular file".into());
    }
    if size.is_some_and(|max|m.len()>max) {return Err("Remembered-board file exceeds size limit".into());}
    Ok(())
}
fn read_document(dir: &File) -> Result<Vec<RememberedBoard>, String> {
    let file=match open_at(dir,FILENAME,libc::O_RDONLY|libc::O_NONBLOCK,0) {
        Ok(file)=>file,
        Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(Vec::new()),
        Err(e)=>return Err(io_error(e)),
    };
    private_regular(&file,Some(MAX_BYTES as u64))?;
    let mut bytes=Vec::new();
    file.take((MAX_BYTES+1) as u64).read_to_end(&mut bytes).map_err(io_error)?;
    if bytes.len()>MAX_BYTES {return Err("Remembered-board file exceeds size limit".into())}
    let doc:Document=serde_json::from_slice(&bytes).map_err(|_|"Invalid remembered-board document; not overwritten")?;
    if doc.schema_version!=1 || doc.boards.len()>MAX_RECORDS {
        return Err("Unsupported remembered-board document version or count".into());
    }
    let mut seen=HashSet::new();
    for board in &doc.boards {
        board.identity.validate()?;
        if !seen.insert(&board.identity) {return Err("Duplicate remembered-board identity".into());}
        if let Some(label)=&board.label && normalize_label(label)?!=*label {
            return Err("Invalid stored board label".into());
        }
    }
    drop(seen);
    Ok(doc.boards)
}
fn lock_directory(dir: &File) -> Result<File,String> {
    let lock=open_at(dir,LOCKFILE,libc::O_CREAT|libc::O_RDWR|libc::O_NONBLOCK,0o600).map_err(io_error)?;
    private_regular(&lock,Some(0))?;
    // A bounded cooperative process lock prevents lost updates on two
    // Workbench instances without blocking the GUI worker indefinitely.
    for _ in 0..20 {
        if unsafe { libc::flock(lock.as_raw_fd(),libc::LOCK_EX|libc::LOCK_NB) }==0 {return Ok(lock)}
        let e=io::Error::last_os_error();
        if !matches!(e.kind(),io::ErrorKind::WouldBlock|io::ErrorKind::Interrupted) {return Err(io_error(e))}
        std::thread::sleep(Duration::from_millis(25));
    }
    Err("Remembered boards are busy; retry your explicit action".into())
}
fn write_document(dir: &File, boards: &[RememberedBoard]) -> Result<(), String> {
    let doc=Document{schema_version:1,boards:boards.to_vec()};
    let mut data=serde_json::to_vec_pretty(&doc).map_err(|e|e.to_string())?;
    data.push(b'\n');
    if data.len()>MAX_BYTES || boards.len()>MAX_RECORDS {return Err("Remembered-board storage limit reached".into());}
    let mut temporary=None;
    for _ in 0..8 {
        let name=format!(".boards-{}-{}",std::process::id(),TEMP.fetch_add(1,Ordering::Relaxed));
        match open_at(dir,&name,libc::O_CREAT|libc::O_EXCL|libc::O_WRONLY,0o600) {
            Ok(file)=>{temporary=Some((name,file));break}
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>{},
            Err(e)=>return Err(io_error(e)),
        }
    }
    let (name,mut file)=temporary.ok_or("Cannot create private atomic update")?;
    let temp=c_name(&name).map_err(io_error)?;
    let destination=c_name(FILENAME).map_err(io_error)?;
    let result=(||{
        private_regular(&file,None)?;
        file.write_all(&data).map_err(io_error)?;
        file.sync_all().map_err(io_error)?;
        if unsafe{libc::renameat(dir.as_raw_fd(),temp.as_ptr(),dir.as_raw_fd(),destination.as_ptr())}!=0 {
            return Err(io_error(io::Error::last_os_error()));
        }
        dir.sync_all().map_err(io_error)?;
        Ok(())
    })();
    if result.is_err() {
        // This is only the exact fresh temporary file created above; no
        // device lease, enrollment or other record is ever removed.
        unsafe{libc::unlinkat(dir.as_raw_fd(),temp.as_ptr(),0)};
    }
    result
}

pub(crate) struct RememberedBoards {
    root: PathBuf,
    rows: Vec<RememberedBoard>,
}
impl RememberedBoards {
    /// Read only. Missing config/record directory returns an empty list
    /// without creating any filesystem entry.
    pub(crate) fn load() -> Result<Self,String> { Self::load_at(config_home()?) }
    fn load_at(root: PathBuf) -> Result<Self,String> {
        let rows=match private_directory(&root,false)? {Some(dir)=>read_document(&dir)?,None=>Vec::new()};
        Ok(Self{root,rows})
    }
    pub(crate) fn records(&self) -> &[RememberedBoard] {&self.rows}

    fn mutate<T>(&mut self, create: bool, action: impl FnOnce(&mut Vec<RememberedBoard>)->Result<(T,bool),String>) -> Result<T,String> {
        let Some(dir)=private_directory(&self.root,create)? else {
            let (result,_)=action(&mut Vec::new())?;
            self.rows.clear();
            return Ok(result);
        };
        let _lock=lock_directory(&dir)?;
        let mut rows=read_document(&dir)?;
        let (result,changed)=action(&mut rows)?;
        if changed {write_document(&dir,&rows)?;}
        self.rows=rows;
        Ok(result)
    }

    /// Call only once for a fresh, deliberate, successful exact USB/BLE
    /// open. Caller consumes the open-intent token before calling; a forget
    /// invalidates stale pending opens. Never call from discovery/status polls.
    pub(crate) fn remember_verified(&mut self,identity: Identity)->Result<(),String>{
        identity.validate()?;
        self.mutate(true,|rows|{
            if rows.iter().any(|b|b.identity==identity){return Ok(((),false))}
            if rows.len()>=MAX_RECORDS {return Err("Remembered-board limit reached".into())}
            rows.push(RememberedBoard{identity,label:None});
            Ok(((),true))
        })
    }

    /// Friendly local label only; no firmware/OS Bluetooth name or trust
    /// changes. Exact case-sensitive identity; never select by label.
    pub(crate) fn rename(&mut self,identity:&Identity,label:&str)->Result<(),String>{
        identity.validate()?;
        let label=normalize_label(label)?;
        self.mutate(false,|rows|{
            let board=rows.iter_mut().find(|b|&b.identity==identity).ok_or("Board is not remembered")?;
            if board.label.as_ref()==Some(&label){return Ok(((),false))}
            board.label=Some(label);
            Ok(((),true))
        })
    }

    /// Remove only this local memory record. Does not touch enrollment,
    /// Bluetooth bonds, firmware, trust, sockets, or the current connection.
    pub(crate) fn forget(&mut self,identity:&Identity)->Result<bool,String>{
        identity.validate()?;
        self.mutate(false,|rows|{
            let before=rows.len();
            rows.retain(|b|&b.identity!=identity);
            let removed=rows.len()!=before;
            Ok((removed,removed))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::sync::atomic::{AtomicU64,Ordering};

    static NEXT:AtomicU64=AtomicU64::new(0);
    struct Fixture(PathBuf);
    impl Fixture{
        fn new()->Self{
            let root=std::env::temp_dir().join(format!("tmk-remember-fixture-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            DirBuilder::new().mode(0o700).create(&root).unwrap();Self(root)
        }
        fn config(&self)->PathBuf{self.0.join("config")}
        fn directory(&self)->PathBuf{self.config().join("ticklemykeys/rmk/remembered")}
        fn load(&self)->RememberedBoards{RememberedBoards::load_at(self.config()).unwrap()}
    }
    impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn usb(serial:&str)->Identity{Identity::usb("shortblock",serial).unwrap()}
    fn ble(serial:&str,id:&str)->Identity{Identity::ble("shortblock",serial,id).unwrap()}

    #[test]
    fn first_read_is_no_create_and_forget_does_not_recreate(){
        let f=Fixture::new();let mut r=f.load();
        assert!(r.records().is_empty());
        assert!(!f.config().exists());
        let u=usb("rynk:fixture");
        assert!(!r.forget(&u).unwrap());
        assert!(!f.config().exists());
        assert!(r.rename(&u,"Not remembered").is_err());
        assert!(!f.config().exists());
        r.remember_verified(u.clone()).unwrap();
        r.rename(&u,"  My Shortblock  ").unwrap();
        assert_eq!(f.load().records()[0].label.as_deref(),Some("My Shortblock"));
        assert!(r.forget(&u).unwrap());
        for _ in 0..3 {assert!(f.load().records().is_empty());}
        // A newly deliberate open (and only this mutating call) can save it again.
        r.remember_verified(u.clone()).unwrap();
        assert_eq!(f.load().records(),&[RememberedBoard{identity:u,label:None}]);
    }

    #[test]
    fn no_usb_ble_merge_and_names_are_not_identity(){
        let f=Fixture::new();let mut r=f.load();
        let a=usb("rynk:a");let b=usb("rynk:b");let c=ble("rynk:a",r#"{"adapter":"hci0","peer":"aa"}"#);
        let d=ble("rynk:a",r#"{"peer":"aa","adapter":"hci0"}"#);
        assert_eq!(c,d);assert_ne!(a,c);
        for id in [&a,&b,&c]{r.remember_verified(id.clone()).unwrap();r.rename(id,"Same label").unwrap();}
        r.remember_verified(d).unwrap();
        assert_eq!(f.load().records().len(),3);
        assert!(r.records().iter().all(|b|b.label.as_deref()==Some("Same label")));
        assert!(r.forget(&a).unwrap());
        assert!(f.load().records().iter().any(|b|b.identity==c));
        assert!(f.load().records().iter().any(|b|b.identity==usb("rynk:b")));
        let same_serial_other_product=Identity::usb("portajohn","rynk:a").unwrap();
        assert_ne!(a,same_serial_other_product);
    }

    #[test]
    fn stale_snapshots_and_parallel_mutations_do_not_lose_records(){
        let f=Fixture::new();let mut a=f.load();let mut b=f.load();
        a.remember_verified(usb("rynk:a")).unwrap();
        b.remember_verified(usb("rynk:b")).unwrap();
        a.rename(&usb("rynk:b"),"Separate").unwrap();
        assert_eq!(f.load().records().len(),2);
        let root=f.config();let root2=root.clone();
        let t1=std::thread::spawn(move||{
            let mut r=RememberedBoards::load_at(root).unwrap();r.remember_verified(usb("rynk:c")).unwrap();
        });
        let t2=std::thread::spawn(move||{
            let mut r=RememberedBoards::load_at(root2).unwrap();r.remember_verified(usb("rynk:d")).unwrap();
        });
        t1.join().unwrap();t2.join().unwrap();
        assert_eq!(f.load().records().len(),4);
        assert_eq!(f.load().records().iter().find(|b|b.identity==usb("rynk:b")).unwrap().label.as_deref(),Some("Separate"));
    }

    #[test]
    fn rejects_unverified_default_identity_and_unsafe_labels(){
        for serial in ["","rynk:","rynk:RMK","rynk:abc\n","serial","rynk:abcdefghijklmnopqrstuvwxyzab"]{
            assert!(Identity::usb("shortblock",serial).is_err());
            assert!(Identity::ble("shortblock",serial,r#"{"id":"test"}"#).is_err());
        }
        for id in ["","null","{}","[]","123","true","not-json",r#""""#]{
            assert!(Identity::ble("shortblock","rynk:fixture",id).is_err());
        }
        assert!(Identity::usb("bad\nproduct","rynk:fixture").is_err());
        let f=Fixture::new();let mut r=f.load();let id=usb("rynk:fixture");
        r.remember_verified(id.clone()).unwrap();
        for label in ["","   ","\nlabel","label\u{202e}","label\u{200b}",&"x".repeat(65)]{
            assert!(r.rename(&id,label).is_err());
        }
        r.rename(&id,"  Clément 你好  ").unwrap();
        assert_eq!(f.load().records()[0].label.as_deref(),Some("Clément 你好"));
    }

    #[test]
    fn invalid_files_are_not_overwritten_and_bounds_are_enforced(){
        let f=Fixture::new();let mut r=f.load();let id=usb("rynk:fixture");
        r.remember_verified(id.clone()).unwrap();
        let path=f.directory().join(FILENAME);let original=fs::read(&path).unwrap();
        let duplicate=serde_json::to_vec(&Document{schema_version:1,boards:vec![r.records()[0].clone();2]}).unwrap();
        for bad in [b"malformed".to_vec(),b"{\"schema_version\":2,\"boards\":[]}".to_vec(),duplicate,vec![b' ';MAX_BYTES+1]]{
            fs::write(&path,&bad).unwrap();
            assert!(RememberedBoards::load_at(f.config()).is_err());
            assert!(r.remember_verified(usb("rynk:new")).is_err());
            assert_eq!(fs::read(&path).unwrap(),bad);
        }
        fs::write(&path,original).unwrap();
        let dir=private_directory(&f.config(),false).unwrap().unwrap();
        let rows=(0..MAX_RECORDS).map(|n|RememberedBoard{identity:usb(&format!("rynk:fixture{n}")),label:None}).collect::<Vec<_>>();
        write_document(&dir,&rows).unwrap();
        assert!(r.remember_verified(usb("rynk:additional")).is_err());
        assert_eq!(f.load().records().len(),MAX_RECORDS);
    }

    #[test]
    fn private_atomic_files_and_symlinks_fail_closed(){
        let f=Fixture::new();let mut r=f.load();let id=usb("rynk:fixture");
        r.remember_verified(id).unwrap();
        let dir=f.directory();
        let file=dir.join(FILENAME);
        assert_eq!(fs::metadata(&file).unwrap().mode()&0o077,0);
        assert_eq!(fs::metadata(&dir).unwrap().mode()&0o077,0);
        fs::set_permissions(&file,fs::Permissions::from_mode(0o644)).unwrap();
        assert!(RememberedBoards::load_at(f.config()).is_err());
        fs::set_permissions(&file,fs::Permissions::from_mode(0o600)).unwrap();
        let outside=f.0.join("outside");fs::write(&outside,b"untouched").unwrap();
        fs::remove_file(&file).unwrap();symlink(&outside,&file).unwrap();
        assert!(r.remember_verified(usb("rynk:new")).is_err());
        assert_eq!(fs::read(&outside).unwrap(),b"untouched");
        fs::remove_file(&file).unwrap();
        fs::remove_file(dir.join(LOCKFILE)).unwrap();
        symlink(&outside,dir.join(LOCKFILE)).unwrap();
        assert!(r.remember_verified(usb("rynk:new")).is_err());
        assert_eq!(fs::read(&outside).unwrap(),b"untouched");
        let other=f.0.join("other-config");symlink(&f.config(),&other).unwrap();
        assert!(RememberedBoards::load_at(other).is_err());
    }

    #[test]
    fn competing_lock_times_out_without_change(){
        let f=Fixture::new();let mut r=f.load();r.remember_verified(usb("rynk:fixture")).unwrap();
        let dir=private_directory(&f.config(),false).unwrap().unwrap();
        let held=lock_directory(&dir).unwrap();
        let before=fs::read(f.directory().join(FILENAME)).unwrap();
        let start=std::time::Instant::now();
        assert!(r.remember_verified(usb("rynk:blocked")).unwrap_err().contains("busy"));
        assert!(start.elapsed()<Duration::from_secs(3));
        assert_eq!(fs::read(f.directory().join(FILENAME)).unwrap(),before);
        drop(held);
        r.remember_verified(usb("rynk:unblocked")).unwrap();
        assert_eq!(f.load().records().len(),2);
    }
}
