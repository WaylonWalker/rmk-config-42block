//! Explicit two-choice key+combo review and guarded ordered transaction.
//! Not routed to IPC yet. No raw setter, batch request, auto rollback or
//! implicit choice. Firmware writes are NOT atomic; exact prefix receipts
//! describe observed partial state, never permission to retry.
use crate::{behavior_combo_policy::{Binding},behavior_combo_transaction::{self as tx,Capture,Link as ComboLink,Outcome,RynkComboLink},
    behavior_keep_position_policy::{self as policy,Choice,Plan,Readback,Review,Step}};
use rynk::rmk_types::action::KeyAction;
use serde::Serialize;
use serde_json::Value;
use std::{sync::atomic::{AtomicU64,Ordering},time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
const READ:Duration=Duration::from_secs(30);
const CALL:Duration=Duration::from_secs(4);
const WRITE:Duration=Duration::from_secs(8);
const UNLOCK:Duration=Duration::from_secs(20);
const POLL:Duration=Duration::from_millis(150);
const TTL:Duration=Duration::from_secs(60);
// Bound the entire pre/unlock/ordered apply, reserving independent relock and
// final-readback time. Slow or interrupted multi-step operations stop safely.
const APPLY_BUDGET:Duration=Duration::from_secs(90);
static NONCE:AtomicU64=AtomicU64::new(1);
pub(crate) trait Link:ComboLink{
    async fn write_base_key_once(&self,row:u8,col:u8,new:KeyAction)->Result<(),String>;
}
impl Link for RynkComboLink<'_>{
    async fn write_base_key_once(&self,row:u8,col:u8,new:KeyAction)->Result<(),String>{
        self.write_reviewed_base_key_once(row,col,new).await
    }
}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct PreviewReceipt{
    pub token:String,pub request_id:u64,pub expires_in_seconds:u64,pub row:u8,pub col:u8,
    pub old_key:Value,pub new_key:Value,pub recommended:Option<Choice>,
    pub preserve_physical:Option<Review>,pub preserve_values:Option<Review>,
    pub physical_hold:Option<String>,pub values_hold:Option<String>,pub physical_rewrite_slots:Vec<u8>,
    pub challenge:Vec<(u8,u8)>,pub write_attempted:bool,
}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct BatchReceipt{pub token:String,pub request_id:u64,pub expires_in_seconds:u64,pub keys:Vec<policy::BatchKey>,pub preserve_physical:Option<policy::BatchReview>,pub preserve_values:Option<policy::BatchReview>,pub physical_hold:Option<String>,pub values_hold:Option<String>,pub challenge:Vec<(u8,u8)>,pub write_attempted:bool}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct BlockedBatchReceipt{
    pub request_id:u64,pub keys:Vec<policy::BatchKey>,pub physical_hold:String,pub values_hold:String,
    pub collisions:Vec<policy::Collision>,pub write_attempted:bool,
}
#[derive(Debug)]
pub(crate) enum BatchPreviewOutcome{Reviewed(BatchReceipt),Blocked(BlockedBatchReceipt)}
struct Pending{
    binding:Binding,request_id:u64,token:String,deadline:Instant,evidence:Value,
    challenge:Vec<(u8,u8)>,physical:Option<Plan>,values:Option<Plan>,
}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct PartialReceipt{
    pub status:Outcome,pub write_attempted:bool,pub lock_verified:bool,pub reconnect:bool,
    pub attempted_steps:usize,pub acknowledged_steps:usize,pub verified_prefix_steps:usize,
    pub observed_exact_prefix:Option<usize>,pub planned_steps:usize,pub reason:Option<String>,
}
impl PartialReceipt{
    fn refused(reason:impl Into<String>,locked:bool)->Self{Self{status:Outcome::NotAttempted,write_attempted:false,lock_verified:locked,
        reconnect:!locked,attempted_steps:0,acknowledged_steps:0,verified_prefix_steps:0,observed_exact_prefix:None,planned_steps:0,reason:Some(reason.into())}}
}
pub(crate) struct Coordinator{pending:Option<Pending>,session:Option<Binding>,last_capture:u64,last_request:u64,poisoned:bool}
impl Default for Coordinator{
    fn default()->Self{Self{pending:None,session:None,last_capture:0,last_request:0,poisoned:false}}
}
impl Coordinator{
    pub(crate) fn invalidate(&mut self){self.pending=None;}
    /// Both options are read-only and computed from the same exact snapshot.
    /// Recommended means a verified position-preserving plan exists, not that
    /// any step is authorized. If absent, caller must explicitly choose or stop.
    pub(crate) async fn preview<L:Link>(&mut self,link:&L,binding:&Binding,request_id:u64,row:u8,col:u8,
        old:Value,new:KeyAction,cancelled:impl Fn()->bool)->Result<PreviewReceipt,String>{
        self.pending=None;
        if self.poisoned||cancelled()||request_id<=self.last_request||binding.capture_id<=self.last_capture||
           self.session.as_ref().is_some_and(|s|!s.same_session(binding)){return Err("Fresh exact owner capture required".into())}
        self.last_request=request_id;self.last_capture=binding.capture_id;self.session=Some(binding.clone());
        let capture=tx::inspect(link,binding).await?;
        if cancelled(){return Err("Review cancelled".into())}
        let options=policy::options(&capture.map,row,col,old.clone(),new);
        if options.physical.is_none()&&options.values.is_none(){
            return Err(format!("Neither choice can be safely reviewed. Same physical keys: {}; original values: {}",
                options.physical_hold.as_deref().unwrap_or("unavailable"),options.values_hold.as_deref().unwrap_or("unavailable")))
        }
        let nonce=NONCE.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|n|n.checked_add(1)).map_err(|_|"Review counter exhausted")?;
        let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock failed")?.as_nanos();
        let token=format!("{now:x}-{nonce:x}");
        let challenge=capture.map.challenge.clone();
        let receipt=PreviewReceipt{token:token.clone(),request_id,expires_in_seconds:TTL.as_secs(),row,col,old_key:old,
            new_key:serde_json::json!(new),recommended:options.physical.as_ref().map(|_|Choice::PreservePhysical),
            preserve_physical:options.physical.as_ref().map(|p|p.review.clone()),preserve_values:options.values.as_ref().map(|p|p.review.clone()),
            physical_hold:options.physical_hold,values_hold:options.values_hold,
            physical_rewrite_slots:options.physical.as_ref().map(Plan::rewritten_slots).unwrap_or_default(),
            challenge:challenge.clone(),write_attempted:false};
        self.pending=Some(Pending{binding:binding.clone(),request_id,token,deadline:Instant::now()+TTL,evidence:capture.evidence,
            challenge,physical:options.physical,values:options.values});
        Ok(receipt)
    }
    pub(crate) async fn preview_batch<L:Link>(&mut self,link:&L,binding:&Binding,request_id:u64,keys:Vec<policy::BatchKey>,cancelled:impl Fn()->bool)->Result<BatchPreviewOutcome,String>{
        self.pending=None;
        if self.poisoned||cancelled()||request_id<=self.last_request||binding.capture_id<=self.last_capture||self.session.as_ref().is_some_and(|s|!s.same_session(binding)){return Err("Fresh exact owner capture required".into())}
        self.last_request=request_id;self.last_capture=binding.capture_id;self.session=Some(binding.clone());
        let capture=tx::inspect(link,binding).await?;if cancelled(){return Err("Review cancelled".into())}
        let options=policy::batch_options(&capture.map,&keys);
        if options.physical.is_none()&&options.values.is_none(){
            // An exact read-only diagnosis, deliberately without a token or
            // pending plan. The owner gate will invalidate this capture.
            let collisions=policy::batch_collisions(&capture.map,&keys);
            return Ok(BatchPreviewOutcome::Blocked(BlockedBatchReceipt{request_id,keys,
                physical_hold:options.physical_hold.unwrap_or_else(||"Same-position shortcut plan unavailable".into()),
                values_hold:options.values_hold.unwrap_or_else(||"Original-value shortcut plan unavailable".into()),collisions,write_attempted:false}))
        }
        let nonce=NONCE.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|n|n.checked_add(1)).map_err(|_|"Review counter exhausted")?;
        let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock failed")?.as_nanos();let token=format!("{now:x}-{nonce:x}");
        let challenge=capture.map.challenge.clone();
        let (physical_review,physical)=options.physical.map(|(r,p)|(Some(r),Some(p))).unwrap_or((None,None));
        let (values_review,values)=options.values.map(|(r,p)|(Some(r),Some(p))).unwrap_or((None,None));
        self.pending=Some(Pending{binding:binding.clone(),request_id,token:token.clone(),deadline:Instant::now()+TTL,evidence:capture.evidence,challenge:challenge.clone(),physical,values});
        Ok(BatchPreviewOutcome::Reviewed(BatchReceipt{token,request_id,expires_in_seconds:TTL.as_secs(),keys,preserve_physical:physical_review,preserve_values:values_review,physical_hold:options.physical_hold,values_hold:options.values_hold,challenge,write_attempted:false}))
    }
    /// One authenticated explicit confirmation. Choice and exact rewritten
    /// slot set must match the stored option. No draft bytes at apply.
    pub(crate) async fn confirm<L:Link>(&mut self,link:&L,binding:&Binding,request_id:u64,preview_request_id:u64,
        token:&str,choice:Choice,rewritten_slots:&[u8],cancelled:impl Fn()->bool)->PartialReceipt{
        let Some(p)=self.pending.take()else{return PartialReceipt::refused("No pending paired review",false)};
        if &p.binding!=binding||p.request_id!=preview_request_id||p.token!=token||request_id<=self.last_request||
           Instant::now()>=p.deadline||cancelled(){self.poisoned=true;return PartialReceipt::refused("Stale or cancelled paired confirmation",false)}
        self.last_request=request_id;
        let plan=match choice{Choice::PreservePhysical=>p.physical.as_ref(),Choice::PreserveValues=>p.values.as_ref()};
        let Some(plan)=plan.filter(|plan|plan.rewritten_slots().as_slice()==rewritten_slots)else{
            self.poisoned=true;return PartialReceipt::refused("Choice or exact rewritten slot selection does not match the reviewed plan",false)
        };
        let planned=plan.steps().len();
        if planned==0||planned>12{return PartialReceipt::refused("Invalid bounded step count",false)}
        let deadline=Instant::now()+APPLY_BUDGET;
        let capture=match timed(deadline,READ,link.snapshot(),"Paired precondition read timed out").await{
            Ok(c)=>c,Err(e)=>{self.poisoned=true;return PartialReceipt::refused(e,false)}
        };
        if capture.evidence!=p.evidence||!plan.precondition_matches(&capture.map)||cancelled()||Instant::now()>=p.deadline{
            let locked=capture.map.binding==p.binding&&capture.map.locked&&!capture.map.unlocking;
            self.poisoned=!locked;return PartialReceipt::refused("Paired snapshot, owner or lock changed before challenge",locked)
        }
        // Set poison before the first await that may arm the physical
        // challenge. An externally dropped future cannot enable retry.
        self.poisoned=true;
        let mut attempted=0;let mut ack=0;let mut verified=0;
        let run=async{
            timed(deadline,UNLOCK,async{
                loop{
                    if cancelled()||Instant::now()>=p.deadline{return Err("Challenge cancelled or expired".into())}
                    let lock=timed(deadline,CALL,link.unlock_poll(),"Unlock poll timed out").await?;
                    if lock.key_positions.iter().copied().collect::<Vec<_>>()!=p.challenge{return Err("Physical challenge changed".into())}
                    if !lock.locked{
                        if lock.unlocking||lock.remaining_keys!=0{return Err("Incomplete physical challenge".into())}
                        return Ok(())
                    }
                    tokio::time::sleep(POLL).await;
                }
            },"Physical challenge timed out").await?;
            let mut fresh=timed(deadline,READ,link.snapshot(),"Unlocked paired precondition timed out").await?;
            if fresh.evidence!=p.evidence||plan.classify_unlocked_readback(&fresh.map)!=Readback::ExactPrefix(0)||
                cancelled()||Instant::now()>=p.deadline{return Err("Paired snapshot changed during challenge".into())}
            for (i,step) in plan.steps().iter().enumerate(){
                if cancelled(){return Err("Paired change cancelled; stopping remaining steps".into())}
                if deadline<=Instant::now(){return Err("Paired apply budget exhausted; stopping remaining steps".into())}
                // Each step is exact, reviewed and stored in the plan. Never
                // send an arbitrary object or issue any setter twice.
                attempted+=1;
                match step{
                    Step::Combo{slot,new,..}=>timed(deadline,WRITE,link.write_slot_once(*slot,new.clone()),"SetCombo timed out").await?,
                    Step::Key{row,col,new,..}=>timed(deadline,WRITE,link.write_base_key_once(*row,*col,*new),"SetKeyAction timed out").await?,
                }
                ack+=1;
                fresh=timed(deadline,READ,link.snapshot(),"Paired step readback timed out").await?;
                if fresh.evidence!=p.evidence||plan.classify_unlocked_readback(&fresh.map)!=Readback::ExactPrefix(i+1){
                    return Err("Paired readback differs; stopping remaining steps".into())
                }
                verified=i+1;
            }
            Ok(())
        }.await;
        // Always relock on any arm attempt, irrespective of the shared
        // apply budget. A separate final full readout classifies exact prefix.
        let locked=tx::relock(link).await;
        let post=if locked{tx::bounded(READ,link.snapshot(),"Paired final readback timed out").await.ok()}else{None};
        let lock_verified=locked&&post.as_ref().is_none_or(|c|
            p.binding.same_session(&c.map.binding)&&c.map.locked&&!c.map.unlocking);
        let observed=post.as_ref().filter(|c|c.evidence==p.evidence).and_then(|c|match plan.classify_locked_readback(&c.map){
            Readback::ExactPrefix(n)=>Some(n),Readback::Unknown=>None});
        let ok=run.is_ok()&&attempted==planned&&ack==planned&&verified==planned&&lock_verified&&observed==Some(planned);
        let status=if ok{Outcome::Verified}else if attempted==0{Outcome::NotAttempted}else{Outcome::Indeterminate};
        let reconnect=!lock_verified||(attempted>0&&!ok);
        self.poisoned=reconnect;
        PartialReceipt{status,write_attempted:attempted>0,lock_verified,reconnect,attempted_steps:attempted,acknowledged_steps:ack,
            verified_prefix_steps:verified,observed_exact_prefix:observed,planned_steps:planned,
            reason:if ok{None}else{Some(run.err().unwrap_or_else(||"Paired final readback or relock not verified; no automatic rollback or retry".into()))}}
    }
}
async fn timed<T>(deadline:Instant,cap:Duration,f:impl std::future::Future<Output=Result<T,String>>,reason:&str)->Result<T,String>{
    let remaining=deadline.checked_duration_since(Instant::now()).ok_or("Paired apply budget exhausted")?;
    if remaining.is_zero(){return Err("Paired apply budget exhausted".into())}
    tx::bounded(remaining.min(cap),f,reason).await
}
