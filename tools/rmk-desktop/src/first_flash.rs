//! Linux-only inert first-flash prototype. No mount/unmount, USB claim, raw
//! disk access, file creation, firmware transfer, reset or storage erase.
//! The only copy sink is compiled under cfg(test) and writes into memory.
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

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Firmware{
    pub model:&'static str,pub product:&'static str,pub file:&'static str,
    pub artifact:u64,pub sha256:&'static str,pub blocks:usize,
    pub rows:u8,pub cols:u8,pub positions:u16,pub layers:u8,pub layout_postcard_sha256:&'static str,
}
pub const FIRMWARE:[Firmware;6]=[
    Firmware{model:"Shortblock",product:"shortblock",file:"shortblock-rmk.uf2",artifact:18098610091,sha256:"d3ed8d305cfd0865eca3b1ac934ada484911ddfb208d1cd5841805b2837b7a78",blocks:1617,rows:4,cols:12,positions:42,layers:12,layout_postcard_sha256:"6815e6bf86b1dee1805ce657eb1de99bd779e9aa02b09521f6b18e7aa49d4957"},
    Firmware{model:"Porta John",product:"portajohn",file:"portajohn-rmk.uf2",artifact:18096634575,sha256:"1cabcd248de559cbbd9076e08debdcfc6aafe0d93638f2d094ddf4dd2172a4d3",blocks:1617,rows:4,cols:12,positions:42,layers:12,layout_postcard_sha256:"6815e6bf86b1dee1805ce657eb1de99bd779e9aa02b09521f6b18e7aa49d4957"},
    Firmware{model:"Ironhorse (standalone, no View)",product:"ironhorse",file:"ironhorse-rmk.uf2",artifact:18097447384,sha256:"0e0d68cc8df52a602ee01ef6cf0feeb221382f7dc2512b4923630e9e9b0433a2",blocks:1615,rows:4,cols:12,positions:42,layers:12,layout_postcard_sha256:"70535726d904199cddecc85a2e1de3dba7fd67537efb608c7dc8ced30206f451"},
    Firmware{model:"Wyatt 3×5 / 15 keys",product:"wyatt-macro15",file:"wyatt-macro15-rmk.uf2",artifact:18096473623,sha256:"bae49a5fc2c7c11c15ff21d8e0104cd36572d2202f7b86ca4c17e4f445541b4a",blocks:1518,rows:3,cols:5,positions:15,layers:5,layout_postcard_sha256:"32934e1ea6936455655d2050ee828365b943978bff9c6bda7c23d00f2bc0d232"},
    Firmware{model:"TMK SAM Rev 1",product:"tmk-sam",file:"tmk-sam-rmk.uf2",artifact:18097197225,sha256:"ef0d350655736d2add74cd1e5346119729d784398bd256ca9f145f479f136068",blocks:1519,rows:4,cols:6,positions:21,layers:1,layout_postcard_sha256:"6dc694416b5d876d626952ef58f4ecf9c032e1b07464288688ef97938710d703"},
    Firmware{model:"Experimental 42block",product:"42block-RMK",file:"42block-rmk.uf2",artifact:18095719082,sha256:"84994dc849de753ef47fd566b0a9c1c80942c6b68b653d80e27d6e9ad191012e",blocks:1617,rows:4,cols:12,positions:42,layers:12,layout_postcard_sha256:"6815e6bf86b1dee1805ce657eb1de99bd779e9aa02b09521f6b18e7aa49d4957"},
];

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Mount{
    pub id:u64,pub major:u32,pub minor:u32,pub path:PathBuf,pub writable:bool,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct BootInfo{
    pub board:String,pub bootloader:String,pub model:Option<String>,pub softdevice:Option<String>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct UsbIdentity{pub parent:PathBuf,pub bus:u32,pub device:u32,pub serial:Option<String>}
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
        if !path.is_absolute(){return None}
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
    let mut f=File::open(path).map_err(|e|e.to_string())?;
    String::from_utf8(read_bounded(&mut f,4096)?).map_err(|_|"Invalid system metadata".into())
}
fn profile_matches(vid:&str,pid:&str,msc:bool)->bool{msc&&vid.trim().eq_ignore_ascii_case(VID)&&pid.trim().eq_ignore_ascii_case(PID)}
fn usb_profile(major:u32,minor:u32)->Result<UsbIdentity,String>{
    let start=fs::canonicalize(format!("/sys/dev/block/{major}:{minor}")).map_err(|e|e.to_string())?;
    if !start.starts_with("/sys/devices"){return Err("Not a physical sysfs device".into())}
    let mut msc=false;
    for parent in start.ancestors().take_while(|p|p.starts_with("/sys/devices")){
        if small_system_text(&parent.join("bInterfaceClass")).ok().is_some_and(|s|s.trim().eq_ignore_ascii_case("08")){msc=true;}
        let (Ok(vid),Ok(pid))=(small_system_text(&parent.join("idVendor")),small_system_text(&parent.join("idProduct")))else{continue};
        if !profile_matches(&vid,&pid,msc){return Err("Not the supported USB mass-storage boot profile".into())}
        let number=|name:&str|->Result<u32,String>{small_system_text(&parent.join(name))?.trim().parse().map_err(|_|"Invalid USB bus/device descriptor".into())};
        let (bus,device)=(number("busnum")?,number("devnum")?);
        let serial=small_system_text(&parent.join("serial")).ok().map(|s|s.trim().to_owned()).filter(|s|!s.is_empty());
        return Ok(UsbIdentity{parent:parent.to_owned(),bus,device,serial})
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
    if fd_mount_id(dir)?!=m.id||fd_mount_id(&file)?!=m.id{return Err("Volume changed during bootloader metadata read".into())}
    parse_info(std::str::from_utf8(&data).map_err(|_|"Invalid bootloader metadata")?)
}
fn current_mounts()->Result<Vec<Mount>,String>{
    let mut f=File::open("/proc/self/mountinfo").map_err(|e|e.to_string())?;
    let mounts=read_bounded(&mut f,4*1024*1024)?;
    let text=std::str::from_utf8(&mounts).map_err(|_|"Invalid mount information")?;
    Ok(parse_mounts(text))
}
pub fn discover()->Result<Discovery,String>{
    let mut d=Discovery::default();
    for mount in current_mounts()?{
        // Never read files on unrelated volumes just because they have a name.
        let Ok(usb)=usb_profile(mount.major,mount.minor)else{continue};
        match read_info(&mount){
            Ok(info)=>{
                if !current_mounts()?.contains(&mount)||usb_profile(mount.major,mount.minor).ok().as_ref()!=Some(&usb){
                    d.warnings.push("Boot volume changed during discovery; scan again".into());continue
                }
                d.volumes.push(Volume{mount,usb,info});
            },
            Err(e)=>d.warnings.push(format!("Supported USB boot candidate: {e}")),
        }
    }
    Ok(d)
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
    if !current_mounts()?.contains(&expected.mount)||
        usb_profile(expected.mount.major,expected.mount.minor).ok().as_ref()!=Some(&expected.usb){
        return Err("Selected mount or physical USB identity changed; no transfer started".into())
    }
    if read_info_in(dir,&expected.mount)?!=expected.info{return Err("Bootloader identity changed; scan again".into())}
    // Last check uses the same pinned directory and freshly enumerated USB
    // descriptor. An unplug/remount cannot redirect openat to another mount.
    verify_dir(dir,&expected.mount)?;
    if !current_mounts()?.contains(&expected.mount)||
        usb_profile(expected.mount.major,expected.mount.minor).ok().as_ref()!=Some(&expected.usb){
        return Err("Selected USB volume changed during review".into())
    }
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
    if !f.metadata().map_err(|e|e.to_string())?.is_file(){return Err("Firmware must be a regular local file".into())}
    read_bounded(&mut f,MAX_UF2)
}
pub fn validate_file(path:&Path,model:Firmware)->Result<Validated,String>{validate_bytes(&local_bytes(path)?,model)}
#[cfg(any(test,feature="first-flash-beta"))]
pub(crate) fn load_verified_bytes(path:&Path,model:Firmware)->Result<Vec<u8>,String>{
    if !FIRMWARE.contains(&model){return Err("Not an exact reviewed model manifest".into())}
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
        Volume{mount:Mount{id,major:8,minor:id as u32,path:PathBuf::from(format!("/media/boot{id}")),writable:true},usb:UsbIdentity{parent:PathBuf::from(format!("/sys/devices/usb{id}")),bus:1,device:id as u32,serial:None},info:parse_info(INFO).unwrap()}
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
    #[test]fn mountinfo_and_board_are_exact(){
        let m=parse_mounts("11 2 8:1 / /media/NICE\\040NANO rw - vfat /dev/sda1 rw\n12 2 8:2 / /media/other rw - vfat /dev/sdb1 rw\n13 2 1:1 / /home rw - ext4 /dev/a rw\n14 2 8:1 /sub /tmp/bind rw - vfat /dev/sda1 rw");
        assert_eq!(m.len(),2);assert_eq!(m[0].path,PathBuf::from("/media/NICE NANO"));
        assert!(profile_matches("239a","00B3",true));assert!(!profile_matches("239a","00B3",false));assert!(!profile_matches("239a","ffff",true));assert!(!profile_matches("ffff","00B3",true));
        assert!(parse_info(INFO).is_ok());assert!(parse_info(&INFO.replace(BOARD_ID,"other")).is_err());
        assert!(parse_info(&format!("{INFO}Board-ID: {BOARD_ID}")).is_err());assert!(parse_info("Board-ID: nRF52840-nicenano").is_err());
    }
    #[test]fn fake_sink_only_after_consented_exact_live_review_once(){
        let a=mounted(1);let b=mounted(2);let model=FIRMWARE[0];let payload=fake_uf2();let mut p=FakePlan{volume:a.clone(),model,bytes:payload.clone(),consumed:false};let mut sink=vec![];
        assert!(p.copy(&a,model,false,&mut sink).is_err());assert!(p.copy(&b,model,true,&mut sink).is_err());
        assert!(p.copy(&a,FIRMWARE[1],true,&mut sink).is_err());assert!(sink.is_empty());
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
        let b=fake_uf2();let m=Firmware{blocks:1,..FIRMWARE[0]};assert!(structure(&b,m).is_ok());
        assert!(validate_bytes(&b,m).is_err());
        for offset in [0,4,8,12,16,20,24,28,32,36,288,508]{let mut bad=b.clone();bad[offset+3]^=0x80;assert!(structure(&bad,m).is_err(),"offset {offset}")}
        assert!(structure(&b[..511],m).is_err());
        let mut outside=b.clone();outside[36..40].copy_from_slice(&0x1101u32.to_le_bytes());assert!(structure(&outside,m).is_err());
        assert_eq!(sha256(b"abc").unwrap(),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
    #[test]fn postflash_model_check_never_guesses_identity(){
        assert!(check_postflash(FIRMWARE[0],"shortblock","rynk:fixture",4,12,42).is_ok());
        assert!(check_postflash(FIRMWARE[0],"portajohn","rynk:fixture",4,12,42).is_err());
        assert!(check_postflash(FIRMWARE[0],"shortblock","rynk:RMK",4,12,42).is_err());
        assert!(check_postflash(FIRMWARE[0],"shortblock","rynk:fixture",4,12,41).is_err());
        assert!(check_postflash(FIRMWARE[4],"tmk-sam","rynk:fixture",4,6,21).is_ok());
    }
    #[test]
    #[ignore="requires exact extracted, existing green-run artifacts; no permanent binary fixture in source"]
    fn actual_reviewed_uf2_manifest(){
        let root=PathBuf::from(std::env::var_os("TMK_UF2_FIXTURE_DIR").expect("exact fixture dir"));
        for model in FIRMWARE{let path=root.join(model.file);let validated=validate_file(&path,model).expect(model.model);
            assert_eq!(validated.sha256,model.sha256);assert_eq!(validated.bytes,model.blocks*BLOCK);
            for other in FIRMWARE{if other!=model{assert!(validate_file(&path,other).is_err());}}
        }
    }
}
