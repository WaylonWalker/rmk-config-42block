//! Linux-only explicitly feature-gated keyboard transfer host support.
//! Source catalog and local immutable UF2 are checked before any transfer.
//! Discovery is read-only; production admission remains empty.
use std::{fs::{self,File,OpenOptions},io::{Read,Write},os::fd::{AsRawFd,FromRawFd},os::unix::fs::{MetadataExt,OpenOptionsExt},path::{Path,PathBuf},process::{Command,Stdio}};

pub const SOURCE:&str="9ca386e2621d68d08f4c95d253207379e59290c4";
pub const RUN:u64=52408585852;
const FAMILY:u32=0xADA52840;
const START:u32=0x1000;
const END:u32=0xA0000;
const BLOCK:usize=512;
const PAYLOAD:usize=256;
const BOARD_ID:&str="nRF52840-nicenano";
const VID:&str="239a";
const PID:&str="00b3";
const MAX_UF2:usize=((END-START) as usize/PAYLOAD)*BLOCK;

const CATALOG:&str=include_str!("../../firmware-catalog/catalog-source.json");
const CATALOG_SHA:&str="6c200d0d8a101879060fba386b21c6f0c66cad4b8b48048f562d960dd334c733";

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Firmware{
    pub protocol:&'static str,pub source:&'static str,pub run:u64,
    pub id:&'static str,pub product:&'static str,pub file:&'static str,
    pub artifact:u64,pub sha256:&'static str,pub blocks:usize,
    pub rows:u8,pub cols:u8,pub positions:u16,
}
#[derive(serde::Deserialize)]
struct Catalog<'a>{
    schema_version:u32,source_repository:&'a str,source_sha:&'a str,workflow_run_id:u64,
    publication_status:&'a str,release_asset_base:Option<&'a str>,
    #[serde(borrow)] entries:Vec<CatalogEntry<'a>>,
}
#[derive(serde::Deserialize)]
struct CatalogEntry<'a>{
    id:&'a str,product:&'a str,artifact:Artifact,layout:Layout,
    #[serde(borrow)] uf2:Uf2<'a>,
    #[serde(borrow)] test_status:TestStatus<'a>,
    download_url:Option<&'a str>,
}
#[derive(serde::Deserialize)]
struct Artifact{id:u64}
#[derive(serde::Deserialize)]
struct Layout{rows:u8,columns:u8,intended_positions:u16}
#[derive(serde::Deserialize)]
struct Uf2<'a>{
    asset:&'a str,member:&'a str,sha256:&'a str,size_bytes:usize,blocks:usize,
    payload_bytes_per_block:usize,family_id:&'a str,start_address:u32,
    end_exclusive:u32,allowed_end_exclusive:u32,
}
#[derive(serde::Deserialize)]
struct TestStatus<'a>{
    compiled_ci:&'a str,structure_and_checksum:&'a str,physical_compatibility:&'a str,
    qualified_for_production:bool,
}
fn load_catalog()->Result<[Firmware;6],String>{
    // Byte pin is the existing reviewed catalog, not another per-model table.
    if sha256(CATALOG.as_bytes())?!=CATALOG_SHA{return Err("Exact reviewed catalog pin mismatch".into())}
    let c:Catalog<'static>=serde_json::from_str(CATALOG).map_err(|_|"Invalid catalog source")?;
    if c.schema_version!=1||c.source_repository!="WaylonWalker/rmk-config-42block"||
       c.source_sha!=SOURCE||c.workflow_run_id!=RUN||
       c.publication_status!="private-draft-not-published"||c.release_asset_base.is_some()||
       c.entries.len()!=6{return Err("Wrong catalog provenance".into())}
    let mut models=Vec::new();
    let allowed=["shortblock","portajohn","ironhorse","wyatt-macro15","tmk-sam","experimental"];
    for e in c.entries{
        let u=e.uf2;
        let asset=if e.id=="experimental"{"42block".to_owned()}else{e.id.to_owned()}+"-rmk.uf2";
        let digest=u.sha256.len()==64&&u.sha256.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b));
        if !allowed.contains(&e.id)||models.iter().any(|m:&Firmware|m.id==e.id||m.artifact==e.artifact.id)||
           u.asset!=asset||u.member!=format!("dist/{}",u.asset)||!digest||
           u.blocks==0||u.blocks>MAX_UF2/BLOCK||u.size_bytes!=u.blocks*BLOCK||
           u.payload_bytes_per_block!=PAYLOAD||u.family_id!="0xADA52840"||u.start_address!=START||
           u.allowed_end_exclusive!=END||u.end_exclusive!=START+(u.blocks*PAYLOAD) as u32||
           e.download_url.is_some()||e.test_status.compiled_ci!="pass"||e.test_status.structure_and_checksum!="pass"||
           e.test_status.physical_compatibility!="unverified"||e.test_status.qualified_for_production{
            return Err("Invalid exact model evidence".into())
        }
        models.push(Firmware{protocol:"0.3",source:SOURCE,run:RUN,id:e.id,product:e.product,file:u.asset,artifact:e.artifact.id,
            sha256:u.sha256,blocks:u.blocks,rows:e.layout.rows,cols:e.layout.columns,positions:e.layout.intended_positions});
    }
    models.try_into().map_err(|_|"Expected exact six models".into())
}
pub fn firmware()->Result<&'static [Firmware;6],String>{
    static MODELS:std::sync::OnceLock<Result<[Firmware;6],String>>=std::sync::OnceLock::new();
    MODELS.get_or_init(load_catalog).as_ref().map_err(Clone::clone)
}
pub fn select_model(id:&str)->Result<Firmware,String>{
    firmware()?.iter().copied().find(|m|m.id==id).ok_or("Select exact model ID".into())
}
// Exact separate Rynk 0.4 build-only evidence. The physical admission table
// remains independent and empty; never turn a green compiler into a flash grant.
// This file is populated only from actual qualified variant build receipts.
const BETA_CATALOG:&str=include_str!("../../firmware-catalog/rynk04-review-source.json");
const BETA_CATALOG_SHA:&str="31c82a0673fd6f274ee36bdfab162f21a462c7b1ec0fa2fc54467e5826974298";
const BETA_SOURCE:&str="5526b868575ce5e3630d893e89c477aa03045f27";
const BETA_TREE:&str="1080750e3e209470beb1e01ea8e9c736551056e2";
const BETA_RUN:u64=53202122568;
#[derive(serde::Deserialize)]
struct BetaCatalog<'a>{
    schema_version:u32,protocol:&'a str,source_repository:&'a str,source_sha:&'a str,
    source_tree:&'a str,workflow_run_id:u64,workflow_conclusion:&'a str,publication_status:&'a str,
    release_asset_base:Option<&'a str>,
    #[serde(borrow)] entries:Vec<CatalogEntry<'a>>,
}
fn load_beta_catalog()->Result<[Firmware;2],String>{
    if sha256(BETA_CATALOG.as_bytes())?!=BETA_CATALOG_SHA{return Err("Exact Rynk 0.4 catalog pin mismatch".into())}
    let c:BetaCatalog<'static>=serde_json::from_str(BETA_CATALOG).map_err(|_|"Invalid Rynk 0.4 catalog")?;
    if c.schema_version!=1||c.protocol!="0.4"||c.source_repository!="WaylonWalker/rmk-config-42block"||
       c.source_sha!=BETA_SOURCE||c.source_tree!=BETA_TREE||c.workflow_run_id!=BETA_RUN||
       c.workflow_conclusion!="success"||c.publication_status!="build-only-not-published"||
       c.release_asset_base.is_some()||c.entries.len()!=2{return Err("Wrong Rynk 0.4 catalog provenance".into())}
    let mut models=Vec::new();
    for e in c.entries{
        let u=e.uf2;
        let layout=match e.id{
            "wyatt-macro15"=>(3,5,15),
            "ironhorse"=>(4,12,42),
            _=>return Err("Unreviewed Rynk 0.4 model".into())
        };
        let digest=u.sha256.len()==64&&u.sha256.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b));
        if e.product!=e.id||models.iter().any(|m:&Firmware|m.id==e.id||m.artifact==e.artifact.id)||
           e.artifact.id==0||u.asset!=format!("{}-rynk04.uf2",e.id)||u.member!=u.asset||!digest||
           (e.layout.rows,e.layout.columns,e.layout.intended_positions)!=layout||
           u.blocks==0||u.blocks>MAX_UF2/BLOCK||u.size_bytes!=u.blocks*BLOCK||
           u.payload_bytes_per_block!=PAYLOAD||u.family_id!="0xADA52840"||u.start_address!=START||
           u.allowed_end_exclusive!=END||u.end_exclusive!=START+(u.blocks*PAYLOAD) as u32||
           e.download_url.is_some()||e.test_status.compiled_ci!="pass"||e.test_status.structure_and_checksum!="pass"||
           e.test_status.physical_compatibility!="unverified"||e.test_status.qualified_for_production{
            return Err("Invalid exact Rynk 0.4 model evidence".into())
        }
        models.push(Firmware{protocol:"0.4",source:BETA_SOURCE,run:BETA_RUN,id:e.id,product:e.product,
            file:u.asset,artifact:e.artifact.id,sha256:u.sha256,blocks:u.blocks,
            rows:e.layout.rows,cols:e.layout.columns,positions:e.layout.intended_positions});
    }
    models.try_into().map_err(|_|"Expected exact two Rynk 0.4 models".into())
}
pub fn beta_review_firmware()->Result<&'static [Firmware;2],String>{
    static MODELS:std::sync::OnceLock<Result<[Firmware;2],String>>=std::sync::OnceLock::new();
    MODELS.get_or_init(load_beta_catalog).as_ref().map_err(Clone::clone)
}
pub fn review_model_allowed(model:Firmware)->bool{
    transfer_model_allowed(model)||beta_review_firmware().is_ok_and(|models|models.contains(&model))
}
pub fn select_beta_review_model(id:&str)->Result<Firmware,String>{
    beta_review_firmware()?.iter().copied().find(|m|m.id==id).ok_or("Select exact Rynk 0.4 review model".into())
}
pub fn transfer_model_allowed(model:Firmware)->bool{
    model.protocol=="0.3"&&model.id!="tmk-sam"&&firmware().is_ok_and(|models|models.contains(&model))
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Mount{
    pub id:u64,pub major:u32,pub minor:u32,pub path:PathBuf,pub writable:bool,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct BootInfo{
    pub board:String,pub bootloader:String,pub model:Option<String>,pub softdevice:Option<String>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct UsbIdentity{pub parent:PathBuf,pub bus:u32,pub device:u32,pub serial:Option<String>,pub parent_inode:(u64,u64)}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Volume{
    pub mount:Mount,pub usb:UsbIdentity,pub info:BootInfo,
}
#[derive(Default)]
pub struct Discovery{pub volumes:Vec<Volume>,pub warnings:Vec<String>}

fn mount_field(s:&str)->Result<String,String>{
    let b=s.as_bytes();let mut out=Vec::new();let mut i=0;
    while i<b.len(){
        if b[i]==b'\\'{
            let token=b.get(i+1..i+4).ok_or("Invalid mount escape")?;
            let value=match token{b"040"=>b' ',b"011"=>b'\t',b"012"=>b'\n',b"134"=>b'\\',_=>return Err("Unsupported mount escape".into())};
            out.push(value);i+=4;
        }else{out.push(b[i]);i+=1}
    }
    String::from_utf8(out).map_err(|_|"Non-UTF8 mount path; refusing".into())
}
pub fn parse_mounts(text:&str)->Vec<Mount>{
    text.lines().filter_map(|line|{
        let (left,right)=line.split_once(" - ")?;
        let l:Vec<_>=left.split_whitespace().collect();let r:Vec<_>=right.split_whitespace().collect();
        if l.len()<6||r.len()<3||!matches!(r[0],"vfat"|"msdos")||l[3]!="/"{return None}
        let (a,b)=l[2].split_once(':')?;
        let path=PathBuf::from(mount_field(l[4]).ok()?);
        if !path.is_absolute()||path.components().any(|p|matches!(p,std::path::Component::ParentDir)){return None}
        Some(Mount{id:l[0].parse().ok()?,major:a.parse().ok()?,minor:b.parse().ok()?,path,writable:l[5].split(',').any(|x|x=="rw")})
    }).collect()
}
pub fn parse_info(text:&str)->Result<BootInfo,String>{
    let mut boot=None;let mut board=None;let mut model=None;let mut softdevice=None;
    fn set(dst:&mut Option<String>,value:&str)->Result<(),String>{
        let v=value.trim();if v.is_empty()||v.len()>160||v.chars().any(char::is_control)||dst.is_some(){return Err("Invalid/duplicate INFO_UF2 field".into())}
        *dst=Some(v.into());Ok(())
    }
    for line in text.lines(){
        if let Some(v)=line.strip_prefix("UF2 Bootloader "){set(&mut boot,v)?;}
        else if let Some(v)=line.strip_prefix("Board-ID:"){set(&mut board,v)?;}
        else if let Some(v)=line.strip_prefix("Model:"){set(&mut model,v)?;}
        else if let Some(v)=line.strip_prefix("SoftDevice:"){set(&mut softdevice,v)?;}
    }
    let board=board.ok_or("Missing Board-ID")?;
    if board!=BOARD_ID{return Err("Unrecognized bootloader Board-ID; no supported profile".into())}
    let bootloader=boot.ok_or("Missing bootloader version")?;
    Ok(BootInfo{board,bootloader,model,softdevice})
}
fn read_bounded(f:&mut File,max:usize)->Result<Vec<u8>,String>{
    let mut data=Vec::new();
    f.take((max+1) as u64).read_to_end(&mut data).map_err(|e|e.to_string())?;
    if data.len()>max{return Err("File exceeds review limit".into())}Ok(data)
}
fn small_system_text(path:&Path)->Result<String,String>{
    let mut f=OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK|libc::O_CLOEXEC).open(path).map_err(|_|"System metadata unavailable")?;
    if !f.metadata().map_err(|_|"System metadata unavailable")?.is_file(){return Err("Nonregular metadata".into())}
    String::from_utf8(read_bounded(&mut f,4096)?).map_err(|_|"Invalid system metadata".into())
}
fn profile_matches(vid:&str,pid:&str,msc:bool)->bool{msc&&vid.trim().eq_ignore_ascii_case(VID)&&pid.trim().eq_ignore_ascii_case(PID)}
fn usb_profile(major:u32,minor:u32)->Result<UsbIdentity,String>{
    let start=fs::canonicalize(format!("/sys/dev/block/{major}:{minor}")).map_err(|e|e.to_string())?;
    if !start.starts_with("/sys/devices"){return Err("Not a physical sysfs device".into())}
    let mut msc=false;
    for parent in start.ancestors().take_while(|p|p.starts_with("/sys/devices")){
        if small_system_text(&parent.join("bInterfaceClass")).ok().is_some_and(|s|s.trim().eq_ignore_ascii_case("08")){msc=true;}
        let vid_path=parent.join("idVendor");let pid_path=parent.join("idProduct");
        let has_vid=vid_path.try_exists().map_err(|_|"USB metadata unavailable")?;
        let has_pid=pid_path.try_exists().map_err(|_|"USB metadata unavailable")?;
        if !has_vid&&!has_pid{continue}
        let vid=small_system_text(&vid_path)?;let pid=small_system_text(&pid_path)?;
        if !profile_matches(&vid,&pid,msc){return Err("Not the supported USB mass-storage boot profile".into())}
        let number=|name:&str|->Result<u32,String>{small_system_text(&parent.join(name))?.trim().parse().map_err(|_|"Invalid USB bus/device descriptor".into())};
        let (bus,device)=(number("busnum")?,number("devnum")?);
        if bus==0||device==0||bus>65535||device>65535{return Err("Invalid USB session".into())}
        let serial_path=parent.join("serial");
        let serial=if serial_path.try_exists().map_err(|_|"USB metadata unavailable")?{
            let s=small_system_text(&serial_path)?.trim().to_owned();
            if s.is_empty()||s.len()>160||s.chars().any(char::is_control){return Err("Invalid USB serial".into())} Some(s)
        }else{None};
        let meta=parent.metadata().map_err(|_|"USB parent unavailable")?;
        if !meta.is_dir(){return Err("Invalid USB parent".into())}
        return Ok(UsbIdentity{parent:parent.to_owned(),bus,device,serial,parent_inode:(meta.dev(),meta.ino())})
    }
    Err("Cannot identify USB mass-storage parent".into())
}
fn fd_mount_id(file:&File)->Result<u64,String>{
    let text=small_system_text(Path::new(&format!("/proc/self/fdinfo/{}",file.as_raw_fd())))?;
    let ids:Vec<_>=text.lines().filter_map(|s|s.strip_prefix("mnt_id:")).collect();
    if ids.len()!=1{return Err("Cannot prove mount ID for open file".into())}
    ids[0].trim().parse().map_err(|_|"Invalid open-file mount ID".into())
}
fn open_mount(m:&Mount)->Result<File,String>{
    let dir=OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY|libc::O_NOFOLLOW|libc::O_CLOEXEC).open(&m.path).map_err(|e|e.to_string())?;
    verify_dir(&dir,m)?;Ok(dir)
}
fn verify_dir(dir:&File,m:&Mount)->Result<(),String>{
    let meta=dir.metadata().map_err(|e|e.to_string())?;
    let dev=libc::makedev(m.major,m.minor) as u64;
    if !meta.is_dir()||meta.dev()!=dev||fd_mount_id(dir)?!=m.id{return Err("Volume changed during discovery".into())}Ok(())
}
fn read_info(m:&Mount)->Result<BootInfo,String>{let dir=open_mount(m)?;read_info_in(&dir,m)}
fn read_info_in(dir:&File,m:&Mount)->Result<BootInfo,String>{
    // Pin directory FD and open only INFO_UF2.TXT, never a user-provided path.
    verify_dir(dir,m)?;
    let dev=libc::makedev(m.major,m.minor) as u64;
    let fd=unsafe{libc::openat(dir.as_raw_fd(),c"INFO_UF2.TXT".as_ptr(),libc::O_RDONLY|libc::O_NOFOLLOW|libc::O_CLOEXEC|libc::O_NONBLOCK)};
    if fd<0{return Err("Cannot read INFO_UF2.TXT".into())}
    let mut file=unsafe{File::from_raw_fd(fd)};
    let meta=file.metadata().map_err(|e|e.to_string())?;
    if !meta.is_file()||meta.dev()!=dev||fd_mount_id(&file)?!=m.id{return Err("Bootloader metadata is not a regular file on selected mount".into())}
    let data=read_bounded(&mut file,4096)?;
    let after=file.metadata().map_err(|_|"Bootloader metadata unavailable")?;
    verify_dir(dir,m)?;
    if fd_mount_id(&file)?!=m.id||!after.is_file()||
       (meta.dev(),meta.ino(),meta.len(),meta.mtime(),meta.mtime_nsec(),meta.ctime(),meta.ctime_nsec())!=
       (after.dev(),after.ino(),after.len(),after.mtime(),after.mtime_nsec(),after.ctime(),after.ctime_nsec()){
        return Err("Volume changed during bootloader metadata read".into())
    }
    parse_info(std::str::from_utf8(&data).map_err(|_|"Invalid bootloader metadata")?)
}
fn current_mounts()->Result<Vec<Mount>,String>{
    let mut f=File::open("/proc/self/mountinfo").map_err(|e|e.to_string())?;
    let mounts=read_bounded(&mut f,4*1024*1024)?;
    let text=std::str::from_utf8(&mounts).map_err(|_|"Invalid mount information")?;
    let mounts=parse_mounts(text);
    if mounts.len()>64||mounts.iter().any(|m|m.id==0||mounts.iter().filter(|n|n.id==m.id).count()!=1){return Err("Ambiguous or oversized mount snapshot".into())}
    Ok(mounts)
}
fn supported()->Result<Vec<(Mount,UsbIdentity)>,String>{
    Ok(current_mounts()?.into_iter().filter_map(|m|{
        let usb=usb_profile(m.major,m.minor).ok()?;Some((m,usb))
    }).collect())
}
fn exact_unique_live(mount:&Mount,usb:&UsbIdentity)->Result<(),String>{
    if current_mounts()?.iter().filter(|m|m.major==mount.major&&m.minor==mount.minor).count()!=1{
        return Err("Ambiguous duplicate mounted filesystem".into())
    }
    let rows=supported()?;
    let mut matching=rows.iter().filter(|(_,u)|u.bus==usb.bus&&u.device==usb.device);
    if matching.next()!=Some(&(mount.clone(),usb.clone()))||matching.next().is_some(){
        return Err("Selected USB/mount changed or ambiguous".into())
    }Ok(())
}
pub fn candidate_id(v:&Volume)->String{format!("mount-{}-usb-{}-{}",v.mount.id,v.usb.bus,v.usb.device)}
pub fn discover()->Result<Discovery,String>{
    let mut d=Discovery::default();
    for (mount,usb) in supported()?{
        if exact_unique_live(&mount,&usb).is_err(){
            d.warnings.push("Ambiguous supported USB mount".into());continue
        }
        match read_info(&mount){
            Ok(info)=>{
                if exact_unique_live(&mount,&usb).is_err(){
                    d.warnings.push("Boot volume changed during discovery".into());continue
                }
                d.volumes.push(Volume{mount,usb,info});
            },
            Err(_)=>d.warnings.push("Supported USB boot candidate could not be verified".into()),
        }
    }
    // Do not retain earlier observations that changed while other media were read.
    let final_rows=supported()?;
    d.volumes.retain(|v|{
        let mut matches=final_rows.iter().filter(|(_,u)|u.bus==v.usb.bus&&u.device==v.usb.device);
        matches.next()==Some(&(v.mount.clone(),v.usb.clone()))&&matches.next().is_none()
    });
    Ok(d)
}
pub fn select_candidate(id:&str)->Result<Volume,String>{
    let mut selected=discover()?.volumes.into_iter().filter(|v|candidate_id(v)==id);
    let one=selected.next().ok_or("Selected candidate is not currently recognized")?;
    if selected.next().is_some(){return Err("Ambiguous selected bootloader".into())}
    Ok(one)
}
#[cfg(feature="first-flash-beta")]
pub(crate) fn pin_transfer_volume(expected:&Volume)->Result<File,String>{
    if !expected.mount.writable{return Err("Selected UF2 volume is not mounted writable".into())}
    let dir=open_mount(&expected.mount)?;
    recheck_transfer_volume(&dir,expected)?;
    Ok(dir)
}
#[cfg(feature="first-flash-beta")]
pub(crate) fn recheck_transfer_volume(dir:&File,expected:&Volume)->Result<(),String>{
    verify_dir(dir,&expected.mount)?;
    exact_unique_live(&expected.mount,&expected.usb)?;
    if read_info_in(dir,&expected.mount)?!=expected.info{return Err("Bootloader identity changed; scan again".into())}
    // Last check uses the same pinned directory and freshly enumerated USB
    // descriptor. An unplug/remount cannot redirect openat to another mount.
    verify_dir(dir,&expected.mount)?;
    exact_unique_live(&expected.mount,&expected.usb)?;
    Ok(())
}
#[cfg(feature="first-flash-beta")]
pub(crate) fn verify_created_file(file:&File,expected:&Volume)->Result<(),String>{
    let meta=file.metadata().map_err(|e|e.to_string())?;
    if !meta.is_file()||meta.dev()!=libc::makedev(expected.mount.major,expected.mount.minor) as u64||
        fd_mount_id(file)?!=expected.mount.id{return Err("Created file is not on the pinned UF2 mount".into())}
    Ok(())
}
fn structure(bytes:&[u8],model:Firmware)->Result<(),String>{
    if bytes.len()!=model.blocks*BLOCK||bytes.len()>MAX_UF2||bytes.is_empty(){return Err("UF2 size does not match selected model manifest".into())}
    let word=|b:&[u8],i:usize|u32::from_le_bytes(b[i..i+4].try_into().expect("bounded block"));
    for (i,b) in bytes.chunks_exact(BLOCK).enumerate(){
        let addr=START+i as u32*PAYLOAD as u32;
        if word(b,0)!=0x0A324655||word(b,4)!=0x9E5D5157||word(b,508)!=0x0AB16F30||
            word(b,8)!=0x2000||word(b,12)!=addr||word(b,16)!=PAYLOAD as u32||
            word(b,20)!=i as u32||word(b,24)!=model.blocks as u32||word(b,28)!=FAMILY||addr+PAYLOAD as u32>END||b[32+PAYLOAD..508].iter().any(|v|*v!=0){
            return Err(format!("Invalid UF2 block {i}: wrong family, range, ordering or flags"))
        }
    }
    let sp=word(bytes,32);let reset=word(bytes,36);
    let uploaded_end=START+model.blocks as u32*PAYLOAD as u32;
    if !(0x20000000..=0x20040000).contains(&sp)||reset&1==0||!(START..uploaded_end).contains(&(reset&!1)){
        return Err("Unexpected Cortex-M application vector table".into())
    }
    Ok(())
}
pub(crate) fn sha256(bytes:&[u8])->Result<String,String>{
    // Use the platform's installed hashing tool, fixed path, no shell or
    // filename argument. Hash the exact bounded bytes, not a re-opened file.
    let mut child=Command::new("/usr/bin/sha256sum").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_|"System sha256sum unavailable")?;
    let mut input=child.stdin.take().ok_or("Missing hash input")?;
    if let Err(e)=input.write_all(bytes){drop(input);let _=child.kill();let _=child.wait();return Err(e.to_string())}
    drop(input);
    let out=child.wait_with_output().map_err(|e|e.to_string())?;
    if !out.status.success(){return Err("SHA256 check failed".into())}
    let hex=std::str::from_utf8(&out.stdout).map_err(|_|"Invalid SHA256 response")?.split_whitespace().next().ok_or("Missing SHA256")?;
    if hex.len()!=64||!hex.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Invalid SHA256 response".into())}
    Ok(hex.to_ascii_lowercase())
}
#[derive(Clone,Debug)]
pub struct Validated{pub model:Firmware,pub sha256:String,pub bytes:usize}
pub fn validate_bytes(bytes:&[u8],model:Firmware)->Result<Validated,String>{
    structure(bytes,model)?;
    let digest=sha256(bytes)?;
    if digest!=model.sha256{return Err("Hash does not match selected model’s exact reviewed CI artifact".into())}
    Ok(Validated{model,sha256:digest,bytes:bytes.len()})
}
fn local_bytes(path:&Path)->Result<Vec<u8>,String>{
    if !path.is_absolute(){return Err("Choose an absolute path to the extracted UF2 file".into())}
    let mut f=OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK|libc::O_CLOEXEC).open(path).map_err(|e|e.to_string())?;
    let before=f.metadata().map_err(|_|"Local firmware unavailable")?;
    if !before.is_file()||before.len()>MAX_UF2 as u64{return Err("Firmware must be a bounded regular local file".into())}
    let data=read_bounded(&mut f,MAX_UF2)?;
    let after=f.metadata().map_err(|_|"Local firmware unavailable")?;
    if data.len() as u64!=before.len()||
       (before.dev(),before.ino(),before.len(),before.mtime(),before.mtime_nsec(),before.ctime(),before.ctime_nsec())!=
       (after.dev(),after.ino(),after.len(),after.mtime(),after.mtime_nsec(),after.ctime(),after.ctime_nsec()){
        return Err("Local firmware changed during read".into())
    }Ok(data)
}
pub fn validate_file(path:&Path,model:Firmware)->Result<Validated,String>{validate_bytes(&local_bytes(path)?,model)}
#[cfg(any(test,feature="first-flash-review-beta"))]
pub(crate) fn load_verified_bytes(path:&Path,model:Firmware)->Result<Vec<u8>,String>{
    if !review_model_allowed(model){return Err("Not an exact reviewed model manifest".into())}
    let bytes=local_bytes(path)?;validate_bytes(&bytes,model)?;Ok(bytes)
}

/// Compare a future live Rynk readback to the chosen model. This is a
/// model check, NOT a proof that bootloader and runtime physical IDs match.
#[allow(dead_code)]
pub fn check_postflash(model:Firmware,product:&str,serial:&str,rows:u8,cols:u8,positions:u16)->Result<(),String>{
    if product!=model.product||rows!=model.rows||cols!=model.cols||positions!=model.positions||
        !serial.strip_prefix("rynk:").is_some_and(|s|!s.is_empty()&&!s.eq_ignore_ascii_case("RMK"))||
        serial.len()>32||!serial.bytes().all(|b|b.is_ascii_graphic()){
        return Err("Live Rynk identity or layout does not match selected firmware model".into())
    }
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    const INFO:&str="UF2 Bootloader 0.9.2 test\r\nModel: nice!nano\r\nBoard-ID: nRF52840-nicenano\r\nSoftDevice: S140 6.1.1\r\n";
    fn mounted(id:u64)->Volume{
        Volume{mount:Mount{id,major:8,minor:id as u32,path:PathBuf::from(format!("/media/boot{id}")),writable:true},usb:UsbIdentity{parent:PathBuf::from(format!("/sys/devices/usb{id}")),bus:1,device:id as u32,serial:None,parent_inode:(1,id)},info:parse_info(INFO).unwrap()}
    }
    // Fake-only plan and single-use sink. There is deliberately no production
    // writer/API. This exercises a future review boundary, not real flash.
    struct FakePlan { volume:Volume,model:Firmware,bytes:Vec<u8>,consumed:bool }
    impl FakePlan {
        fn copy(&mut self,live:&Volume,model:Firmware,consent:bool,sink:&mut Vec<Vec<u8>>)->Result<(),String>{
            if self.consumed||!consent||&self.volume!=live||self.model!=model{return Err("Review no longer valid".into())}
            self.consumed=true;sink.push(self.bytes.clone());Ok(())
        }
    }
    #[test]fn catalog_single_source_exact_selection_and_sam_hold(){
        let all=firmware().unwrap();
        assert_eq!(all.len(),6);
        assert_eq!(select_model("experimental").unwrap().product,"42block-RMK");
        assert!(select_model("42block-RMK").is_err());assert!(select_model("SAM").is_err());
        assert!(!transfer_model_allowed(select_model("tmk-sam").unwrap()));
        assert!(transfer_model_allowed(select_model("wyatt-macro15").unwrap()));
    }
    #[test]fn mountinfo_and_board_are_exact(){
        let m=parse_mounts("11 2 8:1 / /media/NICE\\040NANO rw - vfat /dev/sda1 rw\n12 2 8:2 / /media/other rw - vfat /dev/sdb1 rw\n13 2 1:1 / /home rw - ext4 /dev/a rw\n14 2 8:1 /sub /tmp/bind rw - vfat /dev/sda1 rw");
        assert_eq!(m.len(),2);assert_eq!(m[0].path,PathBuf::from("/media/NICE NANO"));
        assert!(profile_matches("239a","00B3",true));assert!(!profile_matches("239a","00B3",false));assert!(!profile_matches("239a","ffff",true));assert!(!profile_matches("ffff","00B3",true));
        assert!(parse_info(INFO).is_ok());assert!(parse_info(&INFO.replace(BOARD_ID,"other")).is_err());
        assert!(parse_info(&format!("{INFO}Board-ID: {BOARD_ID}")).is_err());assert!(parse_info("Board-ID: nRF52840-nicenano").is_err());
    }
    #[test]fn fake_sink_only_after_consented_exact_live_review_once(){
        let a=mounted(1);let b=mounted(2);let model=firmware().unwrap()[0];let payload=fake_uf2();let mut p=FakePlan{volume:a.clone(),model,bytes:payload.clone(),consumed:false};let mut sink=vec![];
        assert!(p.copy(&a,model,false,&mut sink).is_err());assert!(p.copy(&b,model,true,&mut sink).is_err());
        assert!(p.copy(&a,firmware().unwrap()[1],true,&mut sink).is_err());assert!(sink.is_empty());
        assert!(p.copy(&a,model,true,&mut sink).is_ok());assert!(p.copy(&a,model,true,&mut sink).is_err());assert_eq!(sink,vec![payload.clone()]);
        let mut remount=a.clone();remount.mount.id=3;let mut p=FakePlan{volume:a,model,bytes:payload,consumed:false};assert!(p.copy(&remount,model,true,&mut sink).is_err());
    }
    #[test]fn metadata_read_is_no_follow_and_pinned_to_device(){
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root=std::env::temp_dir().join(format!("tmk-uf2-preview-{}-{nonce}",std::process::id()));
        fs::create_dir(&root).unwrap();let meta=fs::metadata(&root).unwrap();
        let actual_id=fd_mount_id(&File::open(&root).unwrap()).unwrap();
        let mut mount=Mount{id:actual_id,major:libc::major(meta.dev()),minor:libc::minor(meta.dev()),path:root.clone(),writable:true};
        fs::write(root.join("INFO_UF2.TXT"),INFO).unwrap();assert!(read_info(&mount).is_ok());
        mount.id=actual_id.wrapping_add(1);assert!(read_info(&mount).is_err());mount.id=actual_id;
        mount.minor=mount.minor.wrapping_add(1);assert!(read_info(&mount).is_err());
        mount.minor=libc::minor(meta.dev());fs::remove_file(root.join("INFO_UF2.TXT")).unwrap();
        fs::write(root.join("target"),INFO).unwrap();
        std::os::unix::fs::symlink(root.join("target"),root.join("INFO_UF2.TXT")).unwrap();
        assert!(read_info(&mount).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    fn fake_uf2()->Vec<u8>{
        let mut b=vec![0u8;BLOCK];
        for (i,v) in [0x0A324655u32,0x9E5D5157,0x2000,START,256,0,1,FAMILY,0x20004000,0x1001].iter().enumerate(){b[i*4..i*4+4].copy_from_slice(&v.to_le_bytes())}
        b[508..512].copy_from_slice(&0x0AB16F30u32.to_le_bytes());b
    }
    #[test]fn uf2_refuses_wrong_structure_and_hash(){
        let b=fake_uf2();let m=Firmware{blocks:1,..firmware().unwrap()[0]};assert!(structure(&b,m).is_ok());
        assert!(validate_bytes(&b,m).is_err());
        for offset in [0,4,8,12,16,20,24,28,32,36,288,508]{let mut bad=b.clone();bad[offset+3]^=0x80;assert!(structure(&bad,m).is_err(),"offset {offset}")}
        assert!(structure(&b[..511],m).is_err());
        let mut outside=b.clone();outside[36..40].copy_from_slice(&0x1101u32.to_le_bytes());assert!(structure(&outside,m).is_err());
        assert_eq!(sha256(b"abc").unwrap(),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
    #[test]fn postflash_model_check_never_guesses_identity(){
        assert!(check_postflash(firmware().unwrap()[0],"shortblock","rynk:fixture",4,12,42).is_ok());
        assert!(check_postflash(firmware().unwrap()[0],"portajohn","rynk:fixture",4,12,42).is_err());
        assert!(check_postflash(firmware().unwrap()[0],"shortblock","rynk:RMK",4,12,42).is_err());
        assert!(check_postflash(firmware().unwrap()[0],"shortblock","rynk:fixture",4,12,41).is_err());
        assert!(check_postflash(firmware().unwrap()[4],"tmk-sam","rynk:fixture",4,6,21).is_ok());
    }
    #[test]fn beta_review_catalog_is_distinct_and_never_transfer_admitted(){
        let models=beta_review_firmware().unwrap();
        assert_eq!(models.len(),2);
        for &m in models {
            assert_eq!(m.protocol,"0.4");assert_eq!(m.source,BETA_SOURCE);assert_eq!(m.run,BETA_RUN);
            assert!(review_model_allowed(m));assert!(!transfer_model_allowed(m));
            let old=select_model(m.id).unwrap();assert_eq!(old.protocol,"0.3");
            assert_ne!(m.sha256,old.sha256);assert_ne!(m,old);
            assert!(!review_model_allowed(Firmware{protocol:"0.3",..m}));
        }
        assert!(select_beta_review_model("tmk-sam").is_err());
        assert!(select_beta_review_model("shortblock").is_err());
    }
    #[test]
    #[ignore="requires exact extracted, existing green Rynk 0.4 artifacts; all operations are read-only"]
    fn actual_beta_reviewed_uf2_manifest(){
        let root=PathBuf::from(std::env::var_os("TMK_BETA_UF2_FIXTURE_DIR").expect("exact beta fixture dir"));
        for &model in beta_review_firmware().unwrap(){
            let path=root.join(model.file);let validated=validate_file(&path,model).expect(model.id);
            assert_eq!(validated.sha256,model.sha256);assert_eq!(validated.bytes,model.blocks*BLOCK);
            assert!(validate_file(&path,select_model(model.id).unwrap()).is_err());
            for &other in beta_review_firmware().unwrap(){if other!=model{assert!(validate_file(&path,other).is_err());}}
        }
    }
    #[test]
    #[ignore="requires exact extracted, existing green-run artifacts; no permanent binary fixture in source"]
    fn actual_reviewed_uf2_manifest(){
        let root=PathBuf::from(std::env::var_os("TMK_UF2_FIXTURE_DIR").expect("exact fixture dir"));
        for &model in firmware().unwrap(){let path=root.join(model.file);let validated=validate_file(&path,model).expect(model.id);
            assert_eq!(validated.sha256,model.sha256);assert_eq!(validated.bytes,model.blocks*BLOCK);
            for &other in firmware().unwrap(){if other!=model{assert!(validate_file(&path,other).is_err());}}
        }
    }
}
