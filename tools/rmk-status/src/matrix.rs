//! Human-only, one-shot matrix diagnostic. No keymap writes, event stream,
//! subscriptions, persistent history or unattended unlock.
//! Rynk 0.4 (c803cdf) GetMatrixState is physically unlock gated.
use rynk::Client;
use rynk::rmk_types::protocol::rynk::LockStatus;
use serde_json::{Value,json};
use std::{collections::{BTreeSet,BTreeMap},io::{BufRead,Read,Write},sync::atomic::{AtomicBool,Ordering},time::Duration};
use tokio::time::{Instant,sleep,timeout};
type Pos=(u8,u8);
const SCHEMA:&str="tmk.matrix-check.v1";
const MAX_BITMAP:usize=32;
static CANCELLED:AtomicBool=AtomicBool::new(false);
static COMPLETED:AtomicBool=AtomicBool::new(false);
pub(super) fn completed()->bool{COMPLETED.load(Ordering::Relaxed)}

extern "C" fn cancel_signal(_:libc::c_int){CANCELLED.store(true,Ordering::Relaxed);}
pub(super) struct SignalGuard{old_int:libc::sigaction,old_term:libc::sigaction}
impl SignalGuard {
    pub(super) fn install()->Result<Self,String>{
        CANCELLED.store(false,Ordering::Relaxed);
        COMPLETED.store(false,Ordering::Relaxed);
        // The handler only sets a lock-free atomic. Never block or run IO in it.
        unsafe {
            let mut action:libc::sigaction=std::mem::zeroed();
            action.sa_sigaction=cancel_signal as *const () as libc::sighandler_t;
            libc::sigemptyset(&mut action.sa_mask);
            action.sa_flags=0;
            let mut old_int=std::mem::zeroed();
            let mut old_term=std::mem::zeroed();
            if libc::sigaction(libc::SIGINT,&action,&mut old_int)!=0{return Err("Cannot install diagnostic cancellation guard".into())}
            if libc::sigaction(libc::SIGTERM,&action,&mut old_term)!=0{
                libc::sigaction(libc::SIGINT,&old_int,std::ptr::null_mut());
                return Err("Cannot install diagnostic termination guard".into())
            }
            Ok(Self{old_int,old_term})
        }
    }
}
impl Drop for SignalGuard {
    fn drop(&mut self){unsafe{
        // Physical test keys may also reach this terminal as ordinary HID.
        // Never read or retain them; discard only this TTY pending input
        // before returning to the shell. No terminal mode is changed.
        if libc::tcflush(libc::STDIN_FILENO,libc::TCIFLUSH)!=0{
            let _=writeln!(std::io::stderr().lock(),"Could not clear pending diagnostic terminal input. At the shell, use Ctrl-U; do not press Enter.");
        }
        libc::sigaction(libc::SIGINT,&self.old_int,std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM,&self.old_term,std::ptr::null_mut());
    }}
}
fn cancelled(flag:&AtomicBool)->Result<(),String>{
    if flag.load(Ordering::Relaxed){Err("Cancelled by user".into())}else{Ok(())}
}
fn phase(value:Value)->bool{
    let mut output=std::io::stdout().lock();
    let ok=writeln!(output,"{value}").and_then(|_|output.flush()).is_ok();
    if !ok{CANCELLED.store(true,Ordering::Relaxed)}
    ok
}
fn prompt(value:&str){
    // A closed terminal must trigger cleanup instead of a print panic.
    if writeln!(std::io::stderr().lock(),"{value}").is_err(){CANCELLED.store(true,Ordering::Relaxed)}
}
fn refusal_value(reason:&str,relock_verified:bool,identity_verified:bool)->Value{
    json!({"schema":SCHEMA,"phase":"refused","status":"hold","reason":reason,
        "identity_verified":identity_verified,"relock_verified":relock_verified,
        "configuration_writes":false,"enrollment_changes":false,"capture_saved":false,
        "next_step":if relock_verified{"Review the reported selection or retry explicitly."}else{"Do not continue configuration. If a device was opened, disconnect its USB cable to end the diagnostic session; relock was not verified."}})
}
pub(super) fn refusal(reason:&str,relock_verified:bool,identity_verified:bool){
    phase(refusal_value(reason,relock_verified,identity_verified));
}

/// Exact pinned server returns a fixed 32-byte zero-padded vector. Every
/// row is padded to ceil(cols/8); bit 0 is column 0, not global bit packing.
fn decode_bitmap(rows:u8,cols:u8,bitmap:&[u8])->Result<BTreeSet<Pos>,String>{
    let stride=(cols as usize).div_ceil(8);
    let meaningful=(rows as usize).checked_mul(stride).ok_or("Invalid matrix dimensions")?;
    if rows==0||cols==0||meaningful>MAX_BITMAP||bitmap.len()!=MAX_BITMAP{return Err("Unexpected matrix bitmap dimensions or length".into())}
    if bitmap[meaningful..].iter().any(|v|*v!=0){return Err("Unexpected nonzero matrix tail".into())}
    let mut positions=BTreeSet::new();
    for row in 0..rows{
        for n in 0..stride{
            let byte=bitmap[row as usize*stride+n];
            for bit in 0..8{
                if byte&(1<<bit)==0{continue}
                let col=n*8+bit;
                if col>=cols as usize{return Err("Unexpected set matrix padding bit".into())}
                positions.insert((row,col as u8));
            }
        }
    }
    Ok(positions)
}
#[derive(Default)]
struct Aggregate{previous:BTreeSet<Pos>,observed:BTreeMap<Pos,bool>,samples:u32}
impl Aggregate {
    fn observe(&mut self,now:BTreeSet<Pos>){
        for p in now.difference(&self.previous){self.observed.entry(*p).or_insert(false);}
        for p in self.previous.difference(&now){if let Some(released)=self.observed.get_mut(p){*released=true;}}
        self.previous=now;self.samples+=1;
    }
    fn result(&self,rows:u8,cols:u8,physical:&BTreeSet<Pos>)->Value{
        let status=match self.observed.len(){0=>"no_press",1=>"observed",_=>"ambiguous"};
        let positions:Vec<_>=self.observed.iter().map(|(p,released)|json!({"row":p.0,"col":p.1,"pressed":true,
            "released":released,"held_at_end":self.previous.contains(p),"mapped":physical.contains(p)})).collect();
        json!({"schema":SCHEMA,"phase":"complete","status":status,"rows":rows,"cols":cols,
            "identity_verified":true,"relock_verified":true,"positions":positions,"samples":self.samples,
            "window_ms":5000,"test_capture_performed":true,"configuration_writes":false,"enrollment_changes":false,"capture_saved":false,
            "note":"Firmware-reported processed-event coordinates only, zero-based, not a raw GPIO sample. No_press is not proof of hardware failure; compare a known working key."})
    }
}
// A failed clearance is not a test. Retain only the latest nonempty
// checked processed-event bitmap from the clearance window, not a series.
enum CaptureOutcome{Test(Aggregate),BaselineNotClear(BTreeSet<Pos>)}
fn final_receipt(result:Result<CaptureOutcome,String>,locked:bool,rows:u8,cols:u8,physical:&BTreeSet<Pos>,challenge:&[Pos])->(Value,bool){
    if !locked{return (refusal_value("Diagnostic relock could not be verified; all observations discarded",false,true),false)}
    match result{
        Ok(CaptureOutcome::Test(data))=>(data.result(rows,cols,physical),true),
        Ok(CaptureOutcome::BaselineNotClear(last))=>{
            let positions:Vec<_>=last.iter().map(|p|json!({"row":p.0,"col":p.1,"reported_pressed":true,
                "challenge":challenge.contains(p),"mapped":physical.contains(p)})).collect();
            (json!({"schema":SCHEMA,"phase":"baseline_not_clear","status":"hold",
                "reason":"Firmware still reports pressed positions after release clearance; no five-second test started",
                "rows":rows,"cols":cols,"identity_verified":true,"relock_verified":true,
                "test_capture_performed":false,"positions":positions,"configuration_writes":false,
                "enrollment_changes":false,"capture_saved":false,
                "note":"Final checked firmware processed-event bitmap only; not a raw GPIO sample. Challenge marks a reported challenge coordinate, not proof of a stuck switch. Stop and investigate release behavior, no automatic retry."}),false)
        }
        Err(reason)=>(refusal_value(&reason,true,true),false),
    }
}
trait MatrixIo {
    async fn status(&self)->Result<LockStatus,String>;
    async fn poll(&self)->Result<LockStatus,String>;
    async fn bitmap(&self)->Result<Vec<u8>,String>;
    async fn relock(&self)->Result<(),String>;
    async fn identity(&self)->Result<(),String>;
}
struct ExactClient<'a>{client:&'a Client,product:&'a str,serial:&'a str}
async fn bounded<T>(work:impl std::future::Future<Output=Result<T,rynk::RynkHostError>>,limit:Duration)->Result<T,String>{
    timeout(limit,work).await.map_err(|_|"Diagnostic request timed out".to_string())?.map_err(|e|e.to_string())
}
impl MatrixIo for ExactClient<'_>{
    async fn status(&self)->Result<LockStatus,String>{bounded(self.client.get_lock_status(),Duration::from_secs(2)).await}
    async fn poll(&self)->Result<LockStatus,String>{bounded(self.client.unlock_poll(),Duration::from_millis(450)).await}
    async fn bitmap(&self)->Result<Vec<u8>,String>{
        Ok(bounded(self.client.get_matrix_state(),Duration::from_millis(450)).await?.pressed_bitmap.to_vec())
    }
    async fn relock(&self)->Result<(),String>{bounded(self.client.lock(),Duration::from_secs(2)).await}
    async fn identity(&self)->Result<(),String>{
        let info=bounded(self.client.get_device_info(),Duration::from_secs(2)).await?;
        if info.product_name.as_str()!=self.product||info.serial_number.as_str()!=self.serial{return Err("Live Rynk identity changed; discard all observations".into())}Ok(())
    }
}
#[derive(Clone,Copy)]
struct Timing{unlock:Duration,release:Duration,window:Duration,step:Duration,poll:Duration,relock_wait:Duration}
const TIMING:Timing=Timing{unlock:Duration::from_secs(15),release:Duration::from_secs(10),window:Duration::from_secs(5),
    step:Duration::from_millis(100),poll:Duration::from_millis(150),relock_wait:Duration::from_millis(650)};
fn valid_challenge(lock:&LockStatus,physical:&BTreeSet<Pos>)->Result<Vec<Pos>,String>{
    let keys:Vec<_>=lock.key_positions.iter().copied().collect();
    let unique:BTreeSet<_>=keys.iter().copied().collect();
    if !lock.locked||lock.unlocking||keys.is_empty()||keys.len()>4||lock.remaining_keys as usize!=keys.len()||unique.len()!=keys.len()||!unique.is_subset(physical){
        return Err("Session is not securely locked, has no valid challenge, or challenge is absent from live physical layout".into())
    }
    Ok(keys)
}
async fn capture_armed(io:&impl MatrixIo,rows:u8,cols:u8,challenge:&[Pos],flag:&AtomicBool,t:Timing)->Result<CaptureOutcome,String>{
    let deadline=Instant::now()+t.unlock;
    loop{
        cancelled(flag)?;
        if Instant::now()>=deadline{return Err("Physical challenge timed out".into())}
        let status=io.poll().await?;
        if status.key_positions.as_slice()!=challenge||status.remaining_keys as usize>challenge.len(){return Err("Challenge changed or malformed; discard session".into())}
        if !status.locked{
            if status.unlocking||status.remaining_keys!=0{return Err("Invalid physical unlock response".into())}
            break;
        }
        sleep(t.poll).await;
    }
    phase(json!({"schema":SCHEMA,"phase":"release","clearance_window_ms":10000,"message":"Release all challenge keys now. No test observations yet."}));
    prompt("Release all challenge keys now (up to 10 seconds). Wait for TESTING.");
    // Release samples gate clearance. Keep the last valid snapshot only;
    // never accumulate presses or start the five-second test without two
    // empty samples. A nonempty final baseline can explain a safe HOLD.
    let deadline=Instant::now()+t.release;
    let mut clear=0;
    let mut last=None;
    loop{
        cancelled(flag)?;
        if Instant::now()>=deadline{
            if let Some(state)=last.filter(|s:&BTreeSet<Pos>|!s.is_empty()){
                io.identity().await?;
                return Ok(CaptureOutcome::BaselineNotClear(state))
            }
            return Err("Release all keys before testing; clearance timed out without a final nonempty sample".into())
        }
        let snapshot=decode_bitmap(rows,cols,&io.bitmap().await?)?;
        if Instant::now()>=deadline{continue}
        if snapshot.is_empty(){clear+=1}else{clear=0}
        last=Some(snapshot);
        if clear>=2{break}
        sleep(t.step).await;
    }
    phase(json!({"schema":SCHEMA,"phase":"testing","window_ms":5000,"message":"Press and release only the key under test. Do not type."}));
    prompt("TESTING: press and release the one physical key now (5 seconds).");
    let deadline=Instant::now()+t.window;
    let mut result=Aggregate::default();
    loop{
        cancelled(flag)?;
        if Instant::now()>=deadline{break}
        let state=decode_bitmap(rows,cols,&io.bitmap().await?)?;
        // Do not count a reply beyond the explicit capture window.
        if Instant::now()>=deadline{break}
        result.observe(state);
        sleep(t.step.min(deadline.saturating_duration_since(Instant::now()))).await;
    }
    cancelled(flag)?;
    if result.samples==0{return Err("No complete samples inside diagnostic window".into())}
    io.identity().await?;
    Ok(CaptureOutcome::Test(result))
}
async fn verify_relock(io:&impl MatrixIo,t:Timing)->bool{
    // Lock clears unlocked state; firmware's armed-attempt flag can remain
    // true until the 500ms window expires. Verify both after expiration.
    if io.relock().await.is_err(){return false}
    sleep(t.relock_wait).await;
    if !io.status().await.is_ok_and(|lock|lock.locked&&!lock.unlocking){return false}
    io.identity().await.is_ok()
}
async fn armed_and_cleanup(io:&impl MatrixIo,rows:u8,cols:u8,challenge:&[Pos],flag:&AtomicBool,t:Timing)->(Result<CaptureOutcome,String>,bool){
    let result=capture_armed(io,rows,cols,challenge,flag,t).await;
    let locked=verify_relock(io,t).await;
    let result=if cancelled(flag).is_err(){Err("Cancelled by user; observations discarded".into())}else{result};
    (result,locked)
}
async fn human_arm()->bool{
    let (tx,mut rx)=tokio::sync::oneshot::channel();
    std::thread::spawn(move||{
        // One short confirmation line only, before capture. Never read the
        // user's test typing from terminal stdin, and retain no raw input.
        let mut input=String::new();
        let ok=std::io::stdin().lock().take(16).read_line(&mut input).is_ok()&&input.trim()=="ARM";
        let _=tx.send(ok);
    });
    let deadline=Instant::now()+Duration::from_secs(30);
    loop {
        if cancelled(&CANCELLED).is_err()||Instant::now()>=deadline{return false}
        tokio::select! {r=&mut rx=>return r.unwrap_or(false),_=sleep(Duration::from_millis(100))=>{}}
    }
}
pub(super) async fn run(client:&Client,product:&str,serial:&str)->Result<(),String>{
    let io=ExactClient{client,product,serial};
    cancelled(&CANCELLED)?;
    io.identity().await?;
    let caps=bounded(client.get_capabilities(),Duration::from_secs(3)).await?;
    let rows=caps.num_rows;let cols=caps.num_cols;
    // Validate wire dimensions before any unlock; no raw keymap read.
    decode_bitmap(rows,cols,&[0;MAX_BITMAP])?;
    let layout=bounded(client.get_layout(),Duration::from_secs(12)).await?;
    let variant=layout.variants.get(layout.default_variant as usize).ok_or("No live default physical layout; do not infer challenge positions")?;
    let mut physical=BTreeSet::new();
    for key in &variant.keys{
        if key.row>=rows||key.col>=cols||!physical.insert((key.row,key.col)){return Err("Malformed live physical layout".into())}
    }
    if physical.is_empty(){return Err("No physical positions in live layout".into())}
    let lock=io.status().await?;let challenge=valid_challenge(&lock,&physical)?;
    phase(json!({"schema":SCHEMA,"phase":"challenge","rows":rows,"cols":cols,"identity_verified":true,
        "challenge":challenge.iter().map(|p|json!({"row":p.0,"col":p.1})).collect::<Vec<_>>(),
        "message":"If you consent to a single five-second physical matrix check, type ARM using another keyboard. Then hold only the listed physical coordinates."}));
    prompt(&format!("Verified USB product {product} and the exact serial you selected. Challenge RC (zero-based): {:?}.",challenge));
    prompt("Keep this terminal focused; test only the instructed keys. Do not type commands or passwords. Pending test input is discarded on exit.");
    prompt("Using another keyboard, type ARM and Enter only if you consent. Hold those physical challenge keys when prompted. Ctrl-C cancels.");
    if !human_arm().await{
        refusal("Diagnostic not armed; no matrix capture",true,true);return Ok(())
    }
    // Confirmation can take time. Recheck same identity and passive locked
    // challenge immediately before the only operation that can arm it.
    let fresh=async {io.identity().await?;let status=io.status().await?;valid_challenge(&status,&physical)}.await;
    if !fresh.is_ok_and(|keys|keys==challenge){
        let locked=verify_relock(&io,TIMING).await;
        refusal("Identity, lock state or physical challenge changed before arm; no capture",locked,true);return Ok(())
    }
    prompt("Hold the listed challenge keys now (15 second limit).");
    let (result,locked)=armed_and_cleanup(&io,rows,cols,&challenge,&CANCELLED,TIMING).await;
    let (receipt,complete)=final_receipt(result,locked,rows,cols,&physical,&challenge);
    let written=phase(receipt);
    COMPLETED.store(complete&&written,Ordering::Relaxed);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell,collections::VecDeque};
    #[test]fn row_padded_lsb_bitmap_has_exact_coordinates(){
        let mut b=[0;MAX_BITMAP];b[0]=0b00000101;b[1]=1;b[2]=0b00100000;
        assert_eq!(decode_bitmap(2,9,&b).unwrap(),BTreeSet::from([(0,0),(0,2),(0,8),(1,5)]));
        b[3]=2;assert!(decode_bitmap(2,9,&b).is_err());b[3]=0;b[31]=1;
        assert!(decode_bitmap(2,9,&b).is_err());assert!(decode_bitmap(2,9,&b[..4]).is_err());
        assert!(decode_bitmap(0,9,&b).is_err());assert!(decode_bitmap(32,9,&b).is_err());
    }
    #[test]fn aggregate_never_invents_press_or_release(){
        let mut a=Aggregate::default();a.observe(BTreeSet::from([(3,3)]));a.observe(BTreeSet::new());
        a.observe(BTreeSet::from([(3,4)]));
        let v=a.result(4,6,&BTreeSet::from([(3,3)]));
        assert_eq!(v["status"],"ambiguous");assert_eq!(v["positions"][0]["released"],true);
        assert_eq!(v["positions"][1]["held_at_end"],true);assert_eq!(v["positions"][1]["mapped"],false);
        assert_eq!(Aggregate::default().result(4,6,&BTreeSet::new())["status"],"no_press");
    }
    fn lock(locked:bool,unlocking:bool)->LockStatus{
        let mut v=LockStatus{locked,unlocking,remaining_keys:if locked{1}else{0},key_positions:Default::default()};
        v.key_positions.push((0,0)).unwrap();v
    }
    struct Fake{calls:RefCell<Vec<&'static str>>,bitmaps:RefCell<VecDeque<Result<Vec<u8>,String>>>,relock_ok:bool,status:LockStatus,poll_status:LockStatus,identity_ok:bool,repeat_bitmap:Vec<u8>}
    impl MatrixIo for Fake{
        async fn status(&self)->Result<LockStatus,String>{self.calls.borrow_mut().push("status");Ok(self.status.clone())}
        async fn poll(&self)->Result<LockStatus,String>{self.calls.borrow_mut().push("poll");Ok(self.poll_status.clone())}
        async fn bitmap(&self)->Result<Vec<u8>,String>{self.calls.borrow_mut().push("bitmap");self.bitmaps.borrow_mut().pop_front().unwrap_or_else(||Ok(self.repeat_bitmap.clone()))}
        async fn relock(&self)->Result<(),String>{self.calls.borrow_mut().push("lock");if self.relock_ok{Ok(())}else{Err("link lost".into())}}
        async fn identity(&self)->Result<(),String>{self.calls.borrow_mut().push("identity");if self.identity_ok{Ok(())}else{Err("Identity mismatch".into())}}
    }
    fn fake(bitmaps:Vec<Result<Vec<u8>,String>>,relock_ok:bool,status:LockStatus)->Fake{
        Fake{calls:RefCell::new(Vec::new()),bitmaps:RefCell::new(bitmaps.into()),relock_ok,status,poll_status:lock(false,false),identity_ok:true,repeat_bitmap:vec![0;32]}
    }
    fn quick()->Timing{Timing{unlock:Duration::from_millis(60),release:Duration::from_millis(150),window:Duration::from_millis(100),
        step:Duration::from_millis(3),poll:Duration::from_millis(3),relock_wait:Duration::ZERO}}
    #[tokio::test]async fn malformed_capture_still_relocks_and_never_returns_positions(){
        let f=fake(vec![Ok(vec![0;32]),Ok(vec![0;32]),Ok(vec![1;3])],true,lock(true,false));
        let (r,verified)=armed_and_cleanup(&f,2,2,&[(0,0)],&AtomicBool::new(false),quick()).await;
        assert!(r.is_err()&&verified);
        assert_eq!(&*f.calls.borrow(),&["poll","bitmap","bitmap","bitmap","lock","status","identity"]);
    }
    #[tokio::test]async fn cancelled_before_unlock_never_polls_or_reads_matrix_but_relocks(){
        let f=fake(vec![],true,lock(true,false));
        let (r,verified)=armed_and_cleanup(&f,2,2,&[(0,0)],&AtomicBool::new(true),quick()).await;
        assert!(r.is_err()&&verified);assert_eq!(&*f.calls.borrow(),&["lock","status","identity"]);
    }
    #[tokio::test]async fn capture_success_requires_verified_cleanup(){
        let mut pressed=vec![0;32];pressed[1]=2;
        let f=fake(vec![Ok(vec![0;32]),Ok(vec![0;32]),Ok(pressed),Ok(vec![0;32])],true,lock(true,false));
        let (r,verified)=armed_and_cleanup(&f,2,2,&[(0,0)],&AtomicBool::new(false),quick()).await;
        assert!(verified);let CaptureOutcome::Test(r)=r.unwrap()else{panic!("expected cleared test")};assert_eq!(r.observed.get(&(1,1)),Some(&true));
        assert_eq!(f.calls.borrow().last(),Some(&"identity"));
        let f=fake(vec![Err("disconnect".into())],false,lock(true,false));
        let (r,verified)=armed_and_cleanup(&f,2,2,&[(0,0)],&AtomicBool::new(false),quick()).await;
        assert!(r.is_err()&&!verified);assert_eq!(f.calls.borrow().last(),Some(&"lock"));
    }
    #[tokio::test]async fn nonempty_release_baseline_is_not_a_test_and_exposes_only_after_relock(){
        let mut f=fake(vec![],true,lock(true,false));
        f.repeat_bitmap[0]=1; f.repeat_bitmap[1]=2;
        let t=quick();
        let (result,safe)=armed_and_cleanup(&f,2,2,&[(0,0)],&AtomicBool::new(false),t).await;
        assert!(safe);
        let positions=match &result{Ok(CaptureOutcome::BaselineNotClear(p))=>p.clone(),_=>panic!("expected clearance HOLD")};
        let physical=BTreeSet::from([(0,0),(1,1)]);
        let (receipt,ok)=final_receipt(result,safe,2,2,&physical,&[(0,0)]);
        assert!(!ok);assert_eq!(receipt["phase"],"baseline_not_clear");assert_eq!(receipt["status"],"hold");
        assert_eq!(receipt["test_capture_performed"],false);assert_eq!(receipt["positions"][0]["challenge"],true);
        assert_eq!(receipt["positions"][1]["challenge"],false);assert_eq!(receipt["positions"][0]["reported_pressed"],true);
        assert!(!receipt.to_string().contains("samples"));assert!(!receipt.to_string().contains("timestamp"));
        let (unsafe_receipt,ok)=final_receipt(Ok(CaptureOutcome::BaselineNotClear(positions)),false,2,2,&physical,&[(0,0)]);
        assert!(!ok);assert_eq!(unsafe_receipt["relock_verified"],false);assert!(unsafe_receipt.get("positions").is_none());
        let (error,ok)=final_receipt(Err("malformed".into()),true,2,2,&physical,&[(0,0)]);
        assert!(!ok);assert!(error.get("positions").is_none());
    }
    #[tokio::test]async fn physical_challenge_timeout_reads_no_matrix_and_relocks(){
        let mut f=fake(vec![],true,lock(true,false));f.poll_status=lock(true,true);
        let (r,verified)=armed_and_cleanup(&f,2,2,&[(0,0)],&AtomicBool::new(false),quick()).await;
        assert!(r.is_err()&&verified);let calls=f.calls.borrow();assert!(calls.contains(&"poll"));assert!(!calls.contains(&"bitmap"));assert!(calls.contains(&"lock"));
    }
    #[tokio::test]async fn changed_identity_invalidates_sample_and_relock_receipt(){
        let mut f=fake(vec![Ok(vec![0;32]),Ok(vec![0;32])],true,lock(true,false));f.identity_ok=false;
        let (r,verified)=armed_and_cleanup(&f,2,2,&[(0,0)],&AtomicBool::new(false),quick()).await;
        assert!(r.is_err()&&!verified);assert!(f.calls.borrow().contains(&"lock"));
    }
    #[tokio::test]async fn armed_or_insecure_relock_is_not_verified(){
        assert!(!verify_relock(&fake(vec![],true,lock(true,true)),quick()).await);
        assert!(!verify_relock(&fake(vec![],true,lock(false,false)),quick()).await);
        assert!(valid_challenge(&lock(false,false),&BTreeSet::from([(0,0)])).is_err());
        assert!(valid_challenge(&lock(true,false),&BTreeSet::from([(1,0)])).is_err());
    }
}
