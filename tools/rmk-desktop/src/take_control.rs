//! Explicit cooperative handoff. This module never unlocks or writes a key.
//! One exact managed read-only service may yield to this GUI's bound owner.
use super::{ProfileIdentity,Status,capture,editor_state::Session,UiWake,wake_after};
use serde::Deserialize;
use std::{io::{Read,BufRead,BufReader},path::PathBuf,process::{Child,Command,Stdio},sync::{Arc,Mutex,atomic::{AtomicU64,Ordering},mpsc::{self,Receiver}},thread,time::{Duration,Instant}};

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Choice {pub profile:ProfileIdentity,pub generation:u64}
impl Choice {
    fn args(&self,verb:&str)->Option<Vec<String>>{
        if self.generation==0{return None}
        Some(vec![verb.into(),"--profile".into(),self.profile.id.clone(),"--expected-device".into(),self.profile.product.clone(),
            "--expected-serial".into(),self.profile.serial.clone(),"--expected-socket".into(),self.profile.socket.to_str()?.into(),
            "--expected-generation".into(),self.generation.to_string()])
    }
}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    schema:u8,state:String,profile_id:String,product:String,serial:String,socket:String,generation:u64,reason:String,owner_token:Option<String>,
}
impl Review {
    fn matches(&self,c:&Choice)->bool{
        self.schema==1&&self.profile_id==c.profile.id&&self.product==c.profile.product&&self.serial==c.profile.serial&&
            c.profile.socket.to_str()==Some(self.socket.as_str())&&self.generation==c.generation
    }
    fn token(&self,c:&Choice)->Option<String>{
        if !self.matches(c)||self.state!="ready"{return None}
        let t=self.owner_token.as_deref()?;
        (!t.is_empty()&&t.len()<=200&&t.split(':').count()>=4&&t.split(':').all(|v|!v.is_empty()&&v.bytes().all(|b|b.is_ascii_digit()))).then(||t.to_owned())
    }
}
struct Job {choice:Choice,revision:u64,ui_generation:u64,rx:Receiver<Result<Review,String>>}
#[derive(Default)]
pub(super) struct Readiness {
    revision:u64,job:Option<Job>,result:Option<(Choice,u64,Instant,Result<Review,String>)>,wake:Option<UiWake>,
}
impl Readiness {
    const FRESH:Duration=Duration::from_secs(12);
    pub(super) fn with_wake(wake:UiWake)->Self{Self{wake:Some(wake),..Self::default()}}
    fn refresh_deadline(&self,c:&Choice,g:u64)->Option<Instant>{self.result.as_ref().filter(|(p,ui,_,_)|p==c&&*ui==g).map(|(_,_,at,_)|*at+Self::FRESH)}
    pub fn clear(&mut self){self.result=None;self.revision=self.revision.wrapping_add(1);}
    fn fresh(&self,c:&Choice,g:u64,now:Instant)->Option<&Result<Review,String>>{
        self.result.as_ref().filter(|(p,ui,at,_)|p==c&&*ui==g&&now.saturating_duration_since(*at)<Self::FRESH).map(|(_,_,_,r)|r)
    }
    pub fn token(&self,c:&Choice,g:u64,now:Instant)->Option<String>{self.fresh(c,g,now)?.as_ref().ok()?.token(c)}
    pub fn message(&self,c:&Choice,g:u64,now:Instant)->String{
        match self.fresh(c,g,now){
            Some(Ok(r)) if r.token(c).is_some()=>"This keyboard can switch to Edit. Its read-only connection will pause until you close Edit.".into(),
            Some(Ok(r)) if r.matches(c)&&r.state=="blocked"=>format!("Cannot take control of this connection. {} Close an external configurator yourself.",r.reason),
            Some(_)=>"Could not verify this exact connection. Check again; no owner was stopped.".into(),
            None=>"Checking whether this keyboard can safely switch to Edit…".into(),
        }
    }
    pub fn tick(&mut self,choice:Option<Choice>,helper:Option<&PathBuf>,epoch:&Arc<AtomicU64>,ui_generation:u64,now:Instant){
        if let Some(job)=self.job.as_ref(){
            match job.rx.try_recv(){
                Ok(result)=>{if choice.as_ref()==Some(&job.choice)&&job.revision==self.revision&&job.ui_generation==ui_generation{
                    self.result=Some((job.choice.clone(),ui_generation,now,result));}self.job=None;}
                Err(mpsc::TryRecvError::Disconnected)=>{if choice.as_ref()==Some(&job.choice)&&job.revision==self.revision&&job.ui_generation==ui_generation{
                    self.result=Some((job.choice.clone(),ui_generation,now,Err("Inspection ended".into())));}self.job=None;}
                Err(mpsc::TryRecvError::Empty)=>return,
            }
        }
        let (Some(choice),Some(helper))=(choice,helper)else{return};
        if self.fresh(&choice,ui_generation,now).is_some(){
            if let Some(due)=self.refresh_deadline(&choice,ui_generation){wake_after(&self.wake,due.saturating_duration_since(now));}
            return
        }
        let Some(args)=choice.args("inspect-take-control")else{return};
        let (tx,rx)=mpsc::channel();let path=helper.clone();let epoch=Arc::clone(epoch);
        let wake=self.wake.clone();
        self.job=Some(Job{choice,revision:self.revision,ui_generation,rx});
        thread::spawn(move||{
            let refs=args.iter().map(String::as_str).collect::<Vec<_>>();
            let result=capture(&path,&refs,Duration::from_secs(35),&epoch,ui_generation)
                .and_then(|raw|serde_json::from_str::<Review>(&raw).map_err(|_|"Invalid handoff readiness response".into()));
            if tx.send(result).is_ok(){wake_after(&wake,Duration::ZERO);}
        });
    }
}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema:u8,state:String,profile_id:String,product:String,serial:String,edit_socket:String,child_pid:u32,session:Session,
}
impl Receipt {
    fn verify(self,c:&Choice,path:&PathBuf)->Result<Session,String>{
        if self.schema!=1||self.state!="acquired"||self.profile_id!=c.profile.id||self.product!=c.profile.product||self.serial!=c.profile.serial||
           path.to_str()!=Some(self.edit_socket.as_str())||self.child_pid==0||!self.session.valid()||self.session.socket!=self.edit_socket||
           self.session.product!=c.profile.product||self.session.serial!=c.profile.serial{return Err("Take control returned a different identity; no editor opened".into())}
        Ok(self.session)
    }
}
fn status_matches(s:&Status,session:&Session)->bool{
    s.connected&&s.error.is_none()&&s.transport.as_deref()==Some("usb")&&s.device.as_deref()==Some(session.product.as_str())&&s.owner_identity.as_deref()==Some(session.serial.as_str())&&
    s.guarded_single_hid_enabled==Some(true)&&s.session_generation==Some(session.generation)&&s.edit_session.as_ref()==Some(session)
}
// On any failure return the actual helper, if started, to the worker.
// The worker only closes stdin and waits; never kills the helper/owner.
pub(super) fn acquire(backend:&PathBuf,helper:&PathBuf,choice:&Choice,token:&str,path:&PathBuf,epoch:&AtomicU64,generation:u64)
    ->Result<(Child,Session),(String,Option<Child>)>
{
    if epoch.load(Ordering::Acquire)!=generation{return Err(("Take control cancelled".into(),None))}
    let Some(mut args)=choice.args("take-control")else{return Err(("Invalid exact managed owner".into(),None))};
    let Some(edit_socket)=path.to_str()else{return Err(("Invalid edit socket".into(),None))};
    if path.symlink_metadata().is_ok(){return Err(("Edit socket already exists; no takeover attempted".into(),None))}
    args.extend(["--expected-owner-token".into(),token.into(),"--edit-socket".into(),edit_socket.into()]);
    let mut child=Command::new(helper).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
        .map_err(|e|(format!("Cannot start Take control: {e}"),None))?;
    let stdout=child.stdout.take().expect("piped stdout");let stderr=child.stderr.take().expect("piped stderr");
    let (sender,rx)=mpsc::channel();let errors=Arc::new(Mutex::new(Vec::<u8>::new()));let e=errors.clone();
    thread::spawn(move||{
        let mut buf=[0u8;512];let mut stderr=stderr;
        while let Ok(n)=stderr.read(&mut buf){if n==0{break}if let Ok(mut v)=e.lock(){let room=4096usize.saturating_sub(v.len());v.extend_from_slice(&buf[..n.min(room)]);}}
    });
    thread::spawn(move||{
        let mut line=Vec::new();let mut r=BufReader::new(stdout).take(4097);
        let result=r.read_until(b'\n',&mut line).map_err(|_|"Cannot read Take control receipt".to_owned()).and_then(|n|{
            if n==0||n>4096||line.last()!=Some(&b'\n'){return Err("Missing or oversized Take control receipt".into())}
            serde_json::from_slice::<Receipt>(&line).map_err(|_|"Invalid Take control receipt".into())
        });
        let _=sender.send(result);
    });
    let deadline=Instant::now()+Duration::from_secs(65);
    let result=loop{
        if epoch.load(Ordering::Acquire)!=generation{break Err("Take control cancelled".into())}
        if Instant::now()>=deadline{break Err("Take control timed out; reconnect and check this keyboard".into())}
        match rx.recv_timeout(Duration::from_millis(100)){
            Ok(Ok(receipt))=>break receipt.verify(choice,path),
            Ok(Err(e))=>break Err(e),
            Err(mpsc::RecvTimeoutError::Disconnected)=>break Err("Take control receipt unavailable".into()),
            Err(mpsc::RecvTimeoutError::Timeout)=>if !matches!(child.try_wait(),Ok(None)){break Err("Managed owner could not yield".into())},
        }
    };
    let session=match result{Ok(s)=>s,Err(mut error)=>{
        // stderr is bounded diagnostic evidence; no raw multiline dump.
        if let Ok(v)=errors.lock(){let detail=String::from_utf8_lossy(&v).lines().last().unwrap_or("").trim().to_owned();if !detail.is_empty(){error.push_str(": ");error.push_str(&detail.chars().take(300).collect::<String>());}}
        return Err((error,Some(child)))
    }};
    let actual=capture(backend,&["--socket",edit_socket],Duration::from_secs(4),epoch,generation)
        .and_then(|raw|serde_json::from_str::<Status>(&raw).map_err(|_|"Invalid newly acquired status".into()));
    if epoch.load(Ordering::Acquire)!=generation||!matches!(child.try_wait(),Ok(None))||!actual.as_ref().is_ok_and(|s|status_matches(s,&session)){
        return Err(("Acquired connection did not match fresh USB status; no editor opened".into(),Some(child)))
    }
    Ok((child,session))
}
#[cfg(test)]
mod tests{
    use super::*;
    fn choice()->Choice{Choice{profile:ProfileIdentity{id:"board-aaaaaaaaaaaa".into(),product:"tmk-sam".into(),serial:"rynk:sam-fixture".into(),socket:"/tmp/tmk-rmk/board-aaaaaaaaaaaa.sock".into()},generation:4}}
    #[test]fn readiness_schedules_exact_expiry_without_polling_fresh_result(){
        let calls=Arc::new(Mutex::new(Vec::<Duration>::new()));let sink=calls.clone();
        let wake:UiWake=Arc::new(move|d|sink.lock().unwrap().push(d));let mut r=Readiness::with_wake(wake);
        let c=choice();let at=Instant::now();r.result=Some((c.clone(),1,at,Err("fixture".into())));
        assert_eq!(r.refresh_deadline(&c,1),Some(at+Duration::from_secs(12)));assert_eq!(r.refresh_deadline(&c,2),None);
        r.tick(Some(c.clone()),Some(&PathBuf::from("/not-executed")),&Arc::new(AtomicU64::new(1)),1,at+Duration::from_secs(3));
        assert_eq!(*calls.lock().unwrap(),vec![Duration::from_secs(9)]);
        assert!(r.fresh(&c,1,at+Duration::from_secs(12)).is_none());
    }
    #[test]fn exact_review_rejects_wrong_identity_generation_and_unreviewed_token(){
        let c=choice();let mut r=Review{schema:1,state:"ready".into(),profile_id:c.profile.id.clone(),product:c.profile.product.clone(),serial:c.profile.serial.clone(),socket:c.profile.socket.to_str().unwrap().into(),generation:4,reason:"fixture".into(),owner_token:Some("1:2:3:4:5".into())};
        assert!(r.token(&c).is_some());r.generation=3;assert!(r.token(&c).is_none());r.generation=4;r.serial="rynk:other".into();assert!(r.token(&c).is_none());
    }
    #[test]fn receipt_and_fresh_status_must_match_exact_session(){
        let c=choice();let path=PathBuf::from("/tmp/tmk-rmk/gui-edit-1-1.sock");
        let session=Session{socket:path.to_str().unwrap().into(),product:c.profile.product.clone(),serial:c.profile.serial.clone(),vendor_id:0x4c4b,product_id:0x4643,instance:"12".repeat(16),generation:1};
        let r=Receipt{schema:1,state:"acquired".into(),profile_id:c.profile.id.clone(),product:c.profile.product.clone(),serial:c.profile.serial.clone(),edit_socket:session.socket.clone(),child_pid:1,session:session.clone()};
        assert_eq!(r.verify(&c,&path).unwrap(),session);
        let mut status:Status=serde_json::from_value(serde_json::json!({"connected":true,"device":"tmk-sam","transport":"usb","owner_identity":"rynk:sam-fixture","guarded_single_hid_enabled":true,"session_generation":1,"edit_session":session})).unwrap();
        assert!(status_matches(&status,&session));status.session_generation=Some(2);assert!(!status_matches(&status,&session));
    }
}
