//! Owner-side one-slot combo transaction. No socket route or GUI is connected
//! to this module yet. Only a separately verified exact USB bound owner may
//! construct the adapter; a draft/preview is never permission to write.
use crate::behavior_combo_policy::{self as policy,Binding,Draft,Limits,Proof,Review,Snapshot};
use rynk::{Client,RynkHostError,rmk_types::{combo::Combo,fork::Fork,protocol::rynk::{LockStatus,ProtocolVersion}}};
use serde::Serialize;
use serde_json::{Value,json};
use std::{future::Future,sync::atomic::{AtomicU64,Ordering},time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
const READ:Duration=Duration::from_secs(30);
const CALL:Duration=Duration::from_secs(4);
const WRITE:Duration=Duration::from_secs(8);
const UNLOCK:Duration=Duration::from_secs(20);
const POLL:Duration=Duration::from_millis(150);
const RELOCK:Duration=Duration::from_secs(2);
const TTL:Duration=Duration::from_secs(60);
static NONCE:AtomicU64=AtomicU64::new(1);

#[derive(Clone,Debug)]
pub(crate) struct Capture {
    pub map:Snapshot,
    // Exact additional signed-in-device firmware capabilities, device info,
    // protocol and global timing config. No macro text or keypress capture.
    pub evidence:Value,
}
pub(crate) trait Link {
    async fn snapshot(&self)->Result<Capture,String>;
    async fn unlock_poll(&self)->Result<LockStatus,String>;
    async fn lock(&self)->Result<(),String>;
    async fn lock_status(&self)->Result<LockStatus,String>;
    async fn write_slot_once(&self,slot:u8,candidate:Combo)->Result<(),String>;
}
pub(crate) async fn inspect<L:Link>(link:&L,binding:&Binding)->Result<Capture,String>{
    let capture=bounded(READ,link.snapshot(),"Combo table inspection timed out").await?;
    if &capture.map.binding!=binding||!capture.map.locked||capture.map.unlocking{return Err("Fresh locked exact combo capture required".into())}
    Ok(capture)
}
pub(crate) async fn bounded<T>(timeout:Duration,f:impl Future<Output=Result<T,String>>,message:&str)->Result<T,String>{
    tokio::time::timeout(timeout,f).await.map_err(|_|message.to_owned())?
}
async fn required<T>(f:impl Future<Output=Result<T,RynkHostError>>)->Result<T,String>{
    tokio::time::timeout(CALL,f).await.map_err(|_|"Rynk request timed out".to_string())?.map_err(|_|"Rynk request failed".to_string())
}
/// The caller must already own a live independently checked USB handle,
/// session/socket/lease/capture, and must revoke it on disconnect or loss.
/// This adapter additionally rechecks the device-reported identity on every
/// snapshot. Device-reported identity alone is not physical authorization.
pub(crate) struct RynkComboLink<'a>{client:&'a Client,binding:Binding}
impl<'a> RynkComboLink<'a>{
    pub(crate) fn new(client:&'a Client,binding:Binding)->Self{Self{client,binding}}
    pub(crate) async fn write_reviewed_base_key_once(&self,row:u8,col:u8,new:rynk::rmk_types::action::KeyAction)->Result<(),String>{
        tokio::time::timeout(WRITE,self.client.set_key(0,row,col,new)).await.map_err(|_|"SetKeyAction timed out".to_string())?.map_err(|_|"SetKeyAction failed".to_string())
    }
}
impl Link for RynkComboLink<'_>{
    async fn snapshot(&self)->Result<Capture,String>{
        let c=self.client;
        let version=required(c.get_version()).await?;
        if version!=ProtocolVersion::CURRENT{return Err("Unsupported Rynk revision".into())}
        let info=required(c.get_device_info()).await?;
        if info.product_name.as_str()!=self.binding.product||info.serial_number.as_str()!=self.binding.serial||
           info.vendor_id!=self.binding.vendor_id||info.product_id!=self.binding.product_id||!self.binding.exact_usb{
            return Err("Device identity changed".into())
        }
        let caps=required(c.get_capabilities()).await?;
        let count=usize::from(caps.num_rows)*usize::from(caps.num_cols)*usize::from(caps.num_layers);
        // First qualified scope: small non-split, no encoder, complete bulk
        // snapshot. Avoid huge reads and unknown indirect behavior.
        if caps.is_split||caps.num_encoders!=0||caps.num_layers>8||count==0||count>256||
           caps.max_macros>32||caps.max_morses>32||caps.max_forks>32||!caps.bulk_transfer_supported||
           caps.max_combos==0||caps.max_combos>64{return Err("Device exceeds first qualified combo-edit scope".into())}
        let before=required(c.get_lock_status()).await?;
        let layout=required(c.get_layout()).await?;
        let physical=layout.variants.get(layout.default_variant as usize).ok_or("Default layout unavailable")?.keys.iter().map(|k|(k.row,k.col)).collect();
        let actions=required(c.read_all_keymap()).await?;
        let combos=required(c.read_all_combos()).await?;
        if actions.len()!=count||combos.len()!=usize::from(caps.max_combos){return Err("Incomplete keymap or combo table".into())}
        let morses=required(c.read_all_morses()).await?;
        if morses.len()!=usize::from(caps.max_morses)||morses.iter().any(|m|!m.actions.is_empty()){return Err("Morse behavior exists or is incomplete".into())}
        for index in 0..caps.max_macros{
            if !required(c.get_macro(index)).await?.as_bytes().is_empty(){return Err("Macro behavior exists; no combo edit".into())}
        }
        for index in 0..caps.max_forks{
            if json!(required(c.get_fork(index)).await?)!=json!(Fork::empty()){return Err("Fork behavior exists; no combo edit".into())}
        }
        let current_layer=required(c.get_current_layer()).await?;
        let default_layer=required(c.get_default_layer()).await?;
        let behavior=required(c.get_behavior()).await?;
        let after=required(c.get_lock_status()).await?;
        let final_info=required(c.get_device_info()).await?;
        if before!=after||info!=final_info||caps!=required(c.get_capabilities()).await?||version!=required(c.get_version()).await?{
            return Err("Device capability, identity or lock changed during capture".into())
        }
        let evidence=json!({"protocol":version,"device":info,"capabilities":caps,"behavior":behavior});
        Ok(Capture{map:Snapshot{binding:self.binding.clone(),limits:Limits{rows:caps.num_rows,cols:caps.num_cols,
            layers:caps.num_layers,max_combos:caps.max_combos,max_combo_keys:caps.max_combo_keys,
            storage_enabled:caps.storage_enabled,ble_enabled:caps.ble_enabled,num_ble_profiles:caps.num_ble_profiles},
            locked:after.locked,unlocking:after.unlocking,challenge:after.key_positions.iter().copied().collect(),
            physical,actions,current_layer,default_layer,indirect_empty:true,combos},evidence})
    }
    async fn unlock_poll(&self)->Result<LockStatus,String>{required(self.client.unlock_poll()).await}
    async fn lock(&self)->Result<(),String>{required(self.client.lock()).await}
    async fn lock_status(&self)->Result<LockStatus,String>{required(self.client.get_lock_status()).await}
    async fn write_slot_once(&self,slot:u8,candidate:Combo)->Result<(),String>{
        // Exactly one typed request. No bulk setter, no retries.
        tokio::time::timeout(WRITE,self.client.set_combo(slot,candidate)).await.map_err(|_|"SetCombo timed out".to_string())?.map_err(|_|"SetCombo failed".to_string())
    }
}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct PreviewReceipt{
    pub token:String,pub request_id:u64,pub expires_in_seconds:u64,pub review:Review,
    pub challenge:Vec<(u8,u8)>,pub write_attempted:bool,pub old_definition:Value,pub new_definition:Value,
}
struct Pending{
    binding:Binding,request_id:u64,token:String,deadline:Instant,proof:Proof,evidence:Value,
    challenge:Vec<(u8,u8)>,
}
#[derive(Clone,Debug,Serialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
pub(crate) enum Outcome{NotAttempted,Indeterminate,Verified}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct ApplyReceipt{
    pub status:Outcome,pub write_attempted:bool,pub lock_verified:bool,pub reconnect:bool,pub reason:Option<String>,
}
impl ApplyReceipt{
    fn refused(reason:impl Into<String>,lock_verified:bool)->Self{Self{status:Outcome::NotAttempted,write_attempted:false,
        lock_verified,reconnect:!lock_verified,reason:Some(reason.into())}}
}
/// Single session, one pending preview, consumed on every confirmation attempt.
/// Create a new coordinator only after independently authenticating a new owner
/// session. No refresh/retry of a possibly-written token.
pub(crate) struct Coordinator{pending:Option<Pending>,last_capture:u64,last_request:u64,session:Option<Binding>,poisoned:bool}
impl Default for Coordinator{
    fn default()->Self{Self{pending:None,last_capture:0,last_request:0,session:None,poisoned:false}}
}
impl Coordinator{
    pub(crate) fn invalidate(&mut self){self.pending=None;}
    #[cfg(test)]
    pub(crate) fn expire_pending_for_test(&mut self){if let Some(p)=self.pending.as_mut(){p.deadline=Instant::now()-Duration::from_millis(1);}}
    pub(crate) async fn preview<L:Link>(&mut self,link:&L,binding:&Binding,request_id:u64,slot:u8,expected_old:&Value,draft:&Draft,
        cancelled:impl Fn()->bool)->Result<PreviewReceipt,String>{
        // One preview per fresh owner capture. Never leave an older token usable.
        self.pending=None;
        if self.poisoned||cancelled()||request_id<=self.last_request||binding.capture_id<=self.last_capture||
           self.session.as_ref().is_some_and(|s|!same_session(s,binding)){return Err("Fresh exact owner capture required".into())}
        self.last_capture=binding.capture_id;self.last_request=request_id;self.session=Some(binding.clone());
        let capture=bounded(READ,link.snapshot(),"Combo preview snapshot timed out").await?;
        if cancelled()||&capture.map.binding!=binding{return Err("Owner or capture changed before preview".into())}
        let proof=policy::review_slot(&capture.map,slot,expected_old,draft)?;
        let nonce=NONCE.fetch_update(Ordering::Relaxed,Ordering::Relaxed,|n|n.checked_add(1)).map_err(|_|"Preview counter exhausted")?;
        let now=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock failed")?.as_nanos();
        let token=format!("{now:x}-{nonce:x}");
        let challenge=capture.map.challenge.clone();
        let receipt=PreviewReceipt{token:token.clone(),request_id,expires_in_seconds:TTL.as_secs(),
            review:proof.review.clone(),challenge:challenge.clone(),write_attempted:false,old_definition:expected_old.clone(),new_definition:json!(proof.candidate())};
        self.pending=Some(Pending{binding:binding.clone(),request_id,token,deadline:Instant::now()+TTL,proof,
            evidence:capture.evidence,challenge});
        Ok(receipt)
    }
    /// Called only by a separately authenticated explicit human-confirm action.
    /// Peer/session proof and user intent are not supplied by this token alone.
    pub(crate) async fn confirm<L:Link>(&mut self,link:&L,binding:&Binding,request_id:u64,preview_request_id:u64,token:&str,
        cancelled:impl Fn()->bool)->ApplyReceipt{
        let Some(p)=self.pending.take() else{return ApplyReceipt::refused("No pending combo preview",false)};
        if &p.binding!=binding||p.request_id!=preview_request_id||p.token!=token||request_id<=self.last_request||
           Instant::now()>=p.deadline||cancelled(){self.poisoned=true;return ApplyReceipt::refused("Preview stale, cancelled or confirmation does not match",false)}
        self.last_request=request_id;
        let capture=match bounded(READ,link.snapshot(),"Combo guard timed out").await{
            Ok(c)=>c,Err(e)=>{self.poisoned=true;return ApplyReceipt::refused(e,false)}};
        if capture.evidence!=p.evidence||!p.proof.precondition_matches(&capture.map)||cancelled()||Instant::now()>=p.deadline{
            let locked=capture.map.binding==p.binding&&capture.map.locked&&!capture.map.unlocking;
            self.poisoned=!locked;
            return ApplyReceipt::refused("Combo table, map, device or lock changed before confirmation",locked)
        }
        // Poison before the first await that can arm the challenge. If the
        // caller drops/aborts the whole future, no later preview is permitted
        // on this coordinator. The bound owner must keep the apply future
        // alive through cooperative cancellation/relock and close the session
        // if its own task is lost.
        self.poisoned=true;
        // Any armed challenge must relock, even on cancellation/timeouts.
        let mut written=false;
        let attempt=async{
            bounded(UNLOCK,async{
                loop{
                    if cancelled()||Instant::now()>=p.deadline{return Err("Challenge cancelled or expired".into())}
                    let lock=bounded(CALL,link.unlock_poll(),"Unlock poll timed out").await?;
                    if lock.key_positions.iter().copied().collect::<Vec<_>>()!=p.challenge{return Err("Physical challenge changed".into())}
                    if !lock.locked{
                        if lock.unlocking||lock.remaining_keys!=0{return Err("Incomplete physical challenge".into())}
                        return Ok(())
                    }
                    tokio::time::sleep(POLL).await;
                }
            },"Physical challenge timed out").await?;
            let fresh=bounded(READ,link.snapshot(),"Unlocked combo guard timed out").await?;
            if fresh.evidence!=p.evidence||!p.proof.unlocked_precondition_matches(&fresh.map)||
                cancelled()||Instant::now()>=p.deadline{return Err("Combo table, keymap, identity or challenge changed during unlock".into())}
            // The proof stores the exact typed reviewed candidate, not raw
            // client request bytes. Once attempted, this is never retried.
            written=true;
            bounded(WRITE,link.write_slot_once(p.proof.review.slot,p.proof.candidate()),"SetCombo timed out").await
        }.await;
        let locked=relock(link).await;
        if !written{
            self.poisoned=!locked;
            return ApplyReceipt::refused(attempt.err().unwrap_or_else(||"Write not attempted".into()),locked)
        }
        // Read back every slot and the complete unchanged keymap/context.
        // A setter error can have changed RAM before storage failure; report
        // indeterminate even if the new slot happens to read back.
        let post=if locked{bounded(READ,link.snapshot(),"Post-write combo readback timed out").await.ok()}else{None};
        let lock_verified=locked&&post.as_ref().is_none_or(|c|same_session(&p.binding,&c.map.binding)&&c.map.locked&&!c.map.unlocking);
        let exact=post.as_ref().is_some_and(|c|c.evidence==p.evidence&&p.proof.postcondition_matches(&c.map));
        let ok=attempt.is_ok()&&lock_verified&&exact;
        self.poisoned=!ok;
        ApplyReceipt{status:if ok{Outcome::Verified}else{Outcome::Indeterminate},write_attempted:true,
            lock_verified,reconnect:!ok,reason:if ok{None}else{Some(attempt.err().unwrap_or_else(||"Full readback or relock not verified; do not retry".into()))}}
    }
}
fn same_session(a:&Binding,b:&Binding)->bool{
    a.product==b.product&&a.serial==b.serial&&a.vendor_id==b.vendor_id&&a.product_id==b.product_id&&
    a.instance==b.instance&&a.generation==b.generation&&a.exact_usb&&b.exact_usb
}
pub(crate) async fn relock<L:Link>(link:&L)->bool{
    if bounded(CALL,link.lock(),"Relock command timed out").await.is_err(){return false}
    bounded(RELOCK,async{
        loop{
            match bounded(CALL,link.lock_status(),"Relock status timed out").await?{
                s if s.locked&&!s.unlocking=>return Ok(true),
                s if s.locked&&s.unlocking=>tokio::time::sleep(POLL).await,
                _=>return Ok(false)
            }
        }
    },"Relock could not be verified").await.unwrap_or(false)
}
