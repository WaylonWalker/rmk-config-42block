//! Explicit local read-only firmware review. No transfer module or device writes.
#![cfg_attr(not(target_os="linux"),allow(dead_code))]
#[cfg(target_os="linux")]
#[path="../first_flash.rs"]
mod first_flash;

#[cfg(target_os="linux")]
mod cli {
    use super::first_flash::{self,Firmware,Volume};
    use std::{fs::{self,OpenOptions},io::Write,os::unix::fs::{MetadataExt,OpenOptionsExt},path::{Component,Path,PathBuf}};
    use serde_json::{Value,json};

    const HELP:&str="tmk-firmware-review — local Rynk 0.4 review only\n\n  catalog --json\n  scan --json\n  review --model ID --candidate ID --uf2 ABSOLUTE_FILE [--receipt NEW_ABSOLUTE_FILE] --json\n\nNo transfer or automatic approval. Private controller identity is written only to an explicitly chosen new local receipt; share it yourself only if needed.";
    #[derive(Debug,PartialEq,Eq)]
    enum Args{Catalog,Scan,Review{model:String,candidate:String,file:PathBuf,receipt:Option<PathBuf>}}
    fn absolute(v:&str)->Option<PathBuf>{
        let p=PathBuf::from(v);
        (v.len()<=4096&&p.is_absolute()&&!p.components().any(|c|matches!(c,Component::ParentDir))).then_some(p)
    }
    fn parse(args:&[String])->Result<Args,()>{
        if args==["catalog","--json"]{return Ok(Args::Catalog)}
        if args==["scan","--json"]{return Ok(Args::Scan)}
        if args.first().map(String::as_str)!=Some("review"){return Err(())}
        let(mut model,mut candidate,mut file,mut receipt,mut output)=(None,None,None,None,false);
        let mut i=1;
        while i<args.len(){
            let key=args[i].as_str();i+=1;
            if key=="--json"&&!output{output=true;continue}
            let value=args.get(i).ok_or(())?;i+=1;
            match key{
                "--model" if model.is_none()=>model=Some(value.clone()),
                "--candidate" if candidate.is_none()=>candidate=Some(value.clone()),
                "--uf2" if file.is_none()=>file=Some(absolute(value).ok_or(())?),
                "--receipt" if receipt.is_none()=>receipt=Some(absolute(value).ok_or(())?),
                _=>return Err(())
            }
        }
        let model=model.ok_or(())?;let candidate=candidate.ok_or(())?;let file=file.ok_or(())?;
        if !output||model.len()>80||candidate.len()>96||model.is_empty()||candidate.is_empty(){return Err(())}
        Ok(Args::Review{model,candidate,file,receipt})
    }
    fn model_json(m:Firmware)->Value{
        let scope=if m.id=="ironhorse"{"Standalone central 42 only; no nine-key View peripheral"}else{"Standalone 3x5 Macro15; physical wiring must match"};
        json!({"id":m.id,"product":m.product,"protocol":m.protocol,"source_commit":m.source,"build_run_id":m.run,
            "artifact_id":m.artifact,"filename":m.file,"uf2_sha256":m.sha256,"uf2_bytes":m.blocks*512,
            "rows":m.rows,"cols":m.cols,"populated_positions":m.positions,"scope":scope,
            "physical_qualification":"HOLD","transfer_admitted":false,"download_url":null})
    }
    fn public_volume(v:&Volume)->Value{
        json!({"candidate_id":first_flash::candidate_id(v),"board_id":v.info.board,"bootloader":v.info.bootloader,
            "reported_controller_model":v.info.model,"usb_bus":v.usb.bus,"usb_device":v.usb.device,
            "writable":v.mount.writable,"usb_serial_reported":v.usb.serial.is_some(),
            "physical_keyboard_identity_verified":false})
    }
    fn private_volume(v:&Volume)->Value{
        json!({"candidate_id":first_flash::candidate_id(v),"board_id":v.info.board,"bootloader":v.info.bootloader,
            "reported_controller_model":v.info.model,"softdevice":v.info.softdevice,
            "mount_id":v.mount.id,"major":v.mount.major,"minor":v.mount.minor,"mount_path":v.mount.path,
            "writable":v.mount.writable,"usb_parent":v.usb.parent,"usb_bus":v.usb.bus,"usb_device":v.usb.device,
            "usb_serial":v.usb.serial,"usb_parent_inode":[v.usb.parent_inode.0,v.usb.parent_inode.1]})
    }
    fn save_private_receipt(path:&Path,value:&Value)->Result<(),()>{
        let parent=path.parent().ok_or(())?;
        let meta=fs::symlink_metadata(parent).map_err(|_|())?;
        if !meta.is_dir()||meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o022!=0||
            fs::canonicalize(parent).map_err(|_|())?!=parent{return Err(())}
        let mut out=OpenOptions::new().write(true).create_new(true).mode(0o600)
            .custom_flags(libc::O_NOFOLLOW|libc::O_CLOEXEC).open(path).map_err(|_|())?;
        let meta=out.metadata().map_err(|_|())?;
        if !meta.is_file()||meta.nlink()!=1||meta.mode()&0o077!=0{return Err(())}
        serde_json::to_writer_pretty(&mut out,value).map_err(|_|())?;
        out.write_all(b"\n").map_err(|_|())?;out.sync_all().map_err(|_|())?;
        Ok(())
    }
    fn run(args:Args)->Result<Value,&'static str>{
        match args{
            Args::Catalog=>{
                let models=first_flash::beta_review_firmware().map_err(|_|"Exact Rynk 0.4 catalog unavailable")?;
                Ok(json!({"schema":"tmk.firmware-review.catalog.v1","models":models.iter().copied().map(model_json).collect::<Vec<_>>(),
                    "device_writes":false,"transfer_admitted":false}))
            }
            Args::Scan=>{
                let discovery=first_flash::discover().map_err(|_|"Bootloader discovery unavailable")?;
                Ok(json!({"schema":"tmk.firmware-review.scan.v1","controllers":discovery.volumes.iter().map(public_volume).collect::<Vec<_>>(),
                    "warning_count":discovery.warnings.len(),"device_writes":false,"transfer_admitted":false,
                    "next_step":"Choose only the physical controller you identified; a generic bootloader cannot identify the keyboard."}))
            }
            Args::Review{model,candidate,file,receipt}=>{
                let m=first_flash::select_beta_review_model(&model).map_err(|_|"Choose an exact reviewed Rynk 0.4 model")?;
                let before=first_flash::select_candidate(&candidate).map_err(|_|"Select one exact currently mounted controller")?;
                let read=first_flash::validate_file(&file,m).map_err(|_|"Local UF2 did not match exact model hash or flash range")?;
                let after=first_flash::select_candidate(&candidate).map_err(|_|"Selected controller changed; scan again")?;
                if before!=after{return Err("Selected controller changed; scan again")}
                let public=json!({"schema":"tmk.firmware-review.result.v1","model":model_json(m),"controller":public_volume(&after),
                    "uf2_verified":read.sha256==m.sha256&&read.bytes==m.blocks*512,"physical_qualification":"HOLD",
                    "device_writes":false,"transfer_admitted":false,"reusable_authorization":false,"receipt_saved":receipt.is_some(),
                    "next_step":"Confirm physical wiring, original recovery image and selected controller before any user-performed transfer. First boot may reset bindings and Bluetooth bonds."});
                if let Some(path)=receipt{
                    let private=json!({"schema":"tmk.firmware-review.private-receipt.v1","review":public,
                        "controller_identity":private_volume(&after),"local_only":true,"authorization":false});
                    save_private_receipt(&path,&private).map_err(|_|"Private receipt not saved; choose a new file in your own non-shared directory")?;
                }
                Ok(public)
            }
        }
    }
    pub fn entry()->i32{
        let Ok(args)=std::env::args_os().skip(1).map(|a|a.into_string()).collect::<Result<Vec<_>,_>>()else{eprintln!("{HELP}");return 2};
        if args==["--help"]||args==["-h"]{println!("{HELP}");return 0}
        if args==["--version"]{println!("tmk-firmware-review {}",env!("CARGO_PKG_VERSION"));return 0}
        let Ok(parsed)=parse(&args)else{eprintln!("{HELP}");return 2};
        if unsafe{libc::geteuid()}==0{eprintln!("Run firmware review as your normal desktop user, not root.");return 2}
        match run(parsed){
            Ok(value)=>{println!("{value}");0}
            Err(reason)=>{println!("{}",json!({"schema":"tmk.firmware-review.refusal.v1","status":"not-started","reason":reason,"device_writes":false,"transfer_admitted":false}));1}
        }
    }

    #[cfg(test)]
    mod tests{
        use super::*;
        fn args(s:&[&str])->Vec<String>{s.iter().map(|v|v.to_string()).collect()}
        #[test]fn parse_only_read_only_verbs_and_exact_flags(){
            assert_eq!(parse(&args(&["catalog","--json"])).unwrap(),Args::Catalog);
            assert_eq!(parse(&args(&["scan","--json"])).unwrap(),Args::Scan);
            let valid=["review","--model","wyatt-macro15","--candidate","mount-1-usb-1-2","--uf2","/tmp/test.uf2","--json"];
            assert!(matches!(parse(&args(&valid)),Ok(Args::Review{..})));
            for bad in [vec!["transfer","--yes"],vec!["review","--yes"],vec!["scan","--json","--receipt","/tmp/x"],vec!["review","--model","ironhorse","--candidate","x","--uf2","relative.uf2","--json"]]{
                assert!(parse(&args(&bad)).is_err());
            }
        }
        #[test]fn catalog_has_only_exact_two_models_and_no_transfer(){
            let value=run(Args::Catalog).unwrap();
            let models=value["models"].as_array().unwrap();assert_eq!(models.len(),2);
            assert!(models.iter().all(|m|m["protocol"]=="0.4"&&m["physical_qualification"]=="HOLD"&&m["transfer_admitted"]==false));
        }
        #[test]fn private_receipt_never_overwrites_or_emits_serial_by_default(){
            let v=Volume{mount:first_flash::Mount{id:1,major:8,minor:1,path:PathBuf::from("/fixture"),writable:true},
                usb:first_flash::UsbIdentity{parent:PathBuf::from("/sys/devices/fixture"),bus:1,device:2,serial:Some("private-fixture".into()),parent_inode:(1,2)},
                info:first_flash::BootInfo{board:"fixture".into(),bootloader:"fixture".into(),model:None,softdevice:None}};
            assert!(!public_volume(&v).to_string().contains("private-fixture"));
            assert!(private_volume(&v).to_string().contains("private-fixture"));
            let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let root=std::env::temp_dir().join(format!("tmk-review-receipt-{}-{nonce}",std::process::id()));
            fs::create_dir(&root).unwrap();
            let path=root.join("receipt.json");
            let value=private_volume(&v);save_private_receipt(&path,&value).unwrap();
            assert_eq!(fs::metadata(&path).unwrap().mode()&0o777,0o600);
            let original=fs::read(&path).unwrap();assert!(save_private_receipt(&path,&json!({})).is_err());
            assert_eq!(fs::read(&path).unwrap(),original);
            let link=root.join("link.json");std::os::unix::fs::symlink(&path,&link).unwrap();
            assert!(save_private_receipt(&link,&json!({})).is_err());fs::remove_dir_all(root).unwrap();
        }
    }
}
#[cfg(target_os="linux")]
fn main(){std::process::exit(cli::entry())}
#[cfg(not(target_os="linux"))]
fn main(){eprintln!("Local firmware review is Linux-only");std::process::exit(1)}
