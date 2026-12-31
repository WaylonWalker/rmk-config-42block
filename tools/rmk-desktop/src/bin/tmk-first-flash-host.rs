//! Local, explicit Linux keyboard UF2 transfer host. Private source feature.
#![cfg_attr(not(target_os="linux"),allow(dead_code))]

#[cfg(target_os="linux")]
#[path="../first_flash.rs"]
mod first_flash;
#[cfg(target_os="linux")]
#[path="../first_flash_transfer.rs"]
mod first_flash_transfer;

#[cfg(target_os="linux")]
mod host {
    use super::{first_flash,first_flash_transfer::{self,Outcome,Plan}};
    use std::{io::{self,BufRead,IsTerminal,Read,Write},path::PathBuf};

    const USAGE:&str="tmk-first-flash-host review|transfer --model MODEL --candidate ID --uf2 ABSOLUTE_FILE";
    #[derive(Debug,PartialEq,Eq)]
    struct Args{transfer:bool,model:String,candidate:String,file:PathBuf}

    fn parse(args:Vec<String>)->Result<Args,&'static str>{
        if args.len()!=7{return Err(USAGE)}
        let transfer=match args[0].as_str(){"review"=>false,"transfer"=>true,_=>return Err(USAGE)};
        let mut model=None;let mut candidate=None;let mut file=None;
        for pair in args[1..].chunks_exact(2){
            let (key,value)=(pair[0].as_str(),pair[1].clone());
            match key{
                "--model" if model.is_none()=>model=Some(value),
                "--candidate" if candidate.is_none()=>candidate=Some(value),
                "--uf2" if file.is_none()=>file=Some(PathBuf::from(value)),
                _=>return Err(USAGE),
            }
        }
        let model=model.ok_or(USAGE)?;let candidate=candidate.ok_or(USAGE)?;let file=file.ok_or(USAGE)?;
        if !file.is_absolute()||file.components().any(|p|matches!(p,std::path::Component::ParentDir))||
           model.is_empty()||model.len()>80||candidate.is_empty()||candidate.len()>96{
            return Err(USAGE)
        }
        // Model identity is validated against exact catalog before live scan.
        // Candidate ID is compared to actual fresh enumeration, not parsed as path.
        Ok(Args{transfer,model,candidate,file})
    }

    fn emit(status:&str,acknowledged:usize){
        // No raw system error, private path or serial is echoed.
        println!("{}",serde_json::json!({"schema":"tmk.keyboard-transfer-result.v1","status":status,
            "host_bytes_acknowledged":acknowledged,"runtime_firmware_verified":false,
            "physical_wiring_verified":false,"automatic_retry_allowed":false,
            "reusable_authorization":false}));
    }

    fn read_prompt(label:&str,expected:&str)->bool{
        eprint!("{label}");
        if io::stderr().flush().is_err(){return false}
        // Use a bounded read and exact text. No noninteractive approval flag.
        let mut line=String::new();
        let stdin=io::stdin();let mut reader=stdin.lock().take(512);
        if reader.read_line(&mut line).is_err(){return false}
        if !line.ends_with('\n'){return false}
        line.trim_end_matches(&['\r','\n'][..])==expected
    }

    fn review(a:&Args)->Result<Plan,()>{
        let model=first_flash::select_model(&a.model).map_err(|_|())?;
        if !first_flash::transfer_model_allowed(model){return Err(())}
        let before=first_flash::select_candidate(&a.candidate).map_err(|_|())?;
        let plan=Plan::prepare(model,before.clone(),&a.file).map_err(|_|())?;
        // Same exact private identity, not just matching public candidate ID.
        let after=first_flash::select_candidate(&a.candidate).map_err(|_|())?;
        if before!=after{return Err(())}
        Ok(plan)
    }

    fn run(a:Args)->i32{
        if a.model=="tmk-sam"{emit("sam-physical-wiring-hold",0);return 1}
        if a.transfer&&(!io::stdin().is_terminal()||!io::stderr().is_terminal()){
            emit("not-started-local-interactive-confirmation-required",0);return 1
        }
        let Ok(plan)=review(&a)else{emit("not-started-exact-review-refused",0);return 1};
        let model=plan.model();
        let admitted=first_flash_transfer::approved_spare(model,plan.volume());
        println!("{}",serde_json::json!({"schema":"tmk.keyboard-transfer-review.v1",
            "model_id":model.id,"expected_product":model.product,
            "candidate_id":first_flash::candidate_id(plan.volume()),"uf2_sha256":model.sha256,
            "uf2_bytes":plan.bytes(),"review_digest":plan.review_digest(),
            "approved_spare_profile":admitted,"physical_model_selection":"explicit-user-required",
            "flash_authorized":false,"device_writes":false,"reusable_authorization":false}));
        if !a.transfer{return 0}
        if !admitted{emit("not-started-approved-spare-profile-hold",0);return 1}
        // Protocol relies on local human interaction, not a cryptographic human
        // proof. Never expose these inputs as agent RPC or noninteractive flags.
        let physical=read_prompt("Confirm this exact physical keyboard and controller. Type PHYSICAL: ","PHYSICAL");
        if !physical{emit("cancelled",0);return 1}
        let recovery=read_prompt("Confirm known-good firmware and verified recovery route. Type RECOVERY: ","RECOVERY");
        if !recovery{emit("cancelled",0);return 1}
        let phrase=plan.phrase();
        if !read_prompt(&format!("Type exactly {phrase}: "),&phrase){emit("cancelled",0);return 1}
        match plan.execute_mounted(&phrase,physical,recovery){
            Outcome::NotStarted(_)=>{emit("not-started-transfer-refused",0);1},
            Outcome::Uncertain{acknowledged,..}=>{emit("uncertain-transfer-stop-no-retry",acknowledged);2},
            Outcome::CopiedAwaitingVerification{acknowledged,..}=>{
                emit("copied-awaiting-runtime-verification",acknowledged);0
            },
        }
    }

    pub fn entry()->i32{
        let Ok(args)=std::env::args_os().skip(1).map(|a|a.into_string()).collect::<Result<Vec<_>,_>>()else{eprintln!("{USAGE}");return 1};
        if args.len()==1&&args[0]=="--help"{println!("{USAGE}");return 0}
        match parse(args){Ok(a)=>run(a),Err(_)=>{eprintln!("{USAGE}");1}}
    }

    #[cfg(test)]
    mod tests{
        use super::*;
        fn args(values:&[&str])->Vec<String>{values.iter().map(|s|s.to_string()).collect()}
        #[test]fn exact_cli_parse_never_accepts_auto_approval_or_destination(){
            let valid=["transfer","--model","shortblock","--candidate","mount-11-usb-1-7","--uf2","/tmp/exact.uf2"];
            assert!(parse(args(&valid)).unwrap().transfer);
            let mut invalid=valid.to_vec();invalid.push("--yes");assert!(parse(args(&invalid)).is_err());
            let mut invalid=valid;invalid[5]="--destination";assert!(parse(args(&invalid)).is_err());
            let mut invalid=valid;invalid[3]="--model";assert!(parse(args(&invalid)).is_err());
            let mut invalid=valid;invalid[6]="relative.uf2";assert!(parse(args(&invalid)).is_err());
            let mut invalid=valid;invalid[6]="/tmp/../other";assert!(parse(args(&invalid)).is_err());
        }
        #[test]fn sam_refuses_before_discovery(){
            let a=parse(args(&["transfer","--model","tmk-sam","--candidate","anything","--uf2","/nonexistent"])).unwrap();
            assert_eq!(run(a),1);
        }
    }
}
#[cfg(target_os="linux")]
fn main(){std::process::exit(host::entry())}
#[cfg(not(target_os="linux"))]
fn main(){eprintln!("Local keyboard transfer host is Linux-only");std::process::exit(1)}
