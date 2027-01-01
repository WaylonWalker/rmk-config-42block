//! Single-slot Rynk 0.4 Morse/sticky/fork transaction.
//! Exclusive owner must
//! bind the trusted session/capture, present PreviewReceipt, and serialize
//! all mutation commands through one common owner transaction gate.
use crate::behavior_review::{self as policy,Binding,Snapshot,Proof,Review,Slot,BehaviorValue,MorseDraft,StickyDraft};
use rynk::{Client,RynkHostError,rmk_types::{
    action::Action,fork::Fork,key_group::KeyGroupItem,key_position::KeyPos,morse::Morse,sticky::StickyProfile,
    protocol::rynk::{ProtocolVersion,LockStatus},
}};
use serde::{Serialize,Deserialize};
use serde_json::{Value,json};
use std::{time::{Instant,Duration},sync::atomic::{AtomicU64,Ordering}};

const TTL:Duration=Duration::from_secs(60);
const READ:Duration=Duration::from_secs(30);
const UNLOCK:Duration=Duration::from_secs(20);
const WRITE:Duration=Duration::from_secs(8);
const LOCK:Duration=Duration::from_secs(2);
static NEXT:AtomicU64=AtomicU64::new(1);

/// Caller-provided request is review data, not owner identity/authentication.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub enum Draft{
    Morse{index:u8,expected:Morse,draft:MorseDraft},
    Sticky{index:u8,expected:StickyProfile,draft:StickyDraft},
    Fork{index:u8,expected:Fork,next:Fork},
}
#[derive(Clone)]
pub struct Capture{pub snapshot:Snapshot,pub extra:Value}

pub trait Link{
    async fn capture(&self,binding:&Binding)->Result<Capture,String>;
    async fn unlock_poll(&self)->Result<LockStatus,String>;
    async fn lock(&self)->Result<(),String>;
    async fn lock_status(&self)->Result<LockStatus,String>;
    async fn write_slot_once(&self,slot:Slot,value:&BehaviorValue)->Result<(),String>;
}
#[derive(Clone,Debug,Serialize)]
pub struct PreviewReceipt{
    pub token:Option<String>,pub request_id:String,pub review:Review,pub expires_in_seconds:u64,pub challenge:Vec<(u8,u8)>,
}
#[derive(Clone,Debug,Serialize)]
pub struct ApplyReceipt{
    pub ok:bool,pub request_id:String,pub stage:&'static str,pub write_attempted:bool,
    pub write_acknowledged:bool,pub full_readback_verified:bool,pub lock_verified:bool,
    pub reconnect_required:bool,pub error:Option<String>,
}
struct Pending{
    token:String,request_id:String,deadline:Instant,proof:Proof,before:Capture,
}
#[derive(Default)]
pub struct Coordinator{pending:Option<Pending>,poisoned:bool}
impl Coordinator{
    pub fn invalidate(&mut self){self.pending=None;}
    pub fn requires_reconnect(&self)->bool{self.poisoned}
    pub async fn preview<L:Link>(&mut self,link:&L,binding:&Binding,request_id:&str,draft:&Draft,cancelled:impl Fn()->bool)->Result<PreviewReceipt,String>{
        self.invalidate();
        if self.poisoned||!request_id_valid(request_id)||cancelled(){return Err("Owner must reopen or request is cancelled/invalid".into())}
        let before=capture(link,binding).await?;
        if !locked(&before.snapshot.lock){self.poisoned=true;return Err("Owner is not safely locked; reconnect required".into())}
        let proof=match draft{
            Draft::Morse{index,expected,draft}=>policy::review_morse(&before.snapshot,*index,expected,draft)?,
            Draft::Sticky{index,expected,draft}=>policy::review_sticky(&before.snapshot,*index,expected,draft)?,
            Draft::Fork{index,expected,next}=>policy::review_fork(&before.snapshot,*index,expected,next)?,
        };
        let mut review=proof.review().clone();
        // A macro body is deliberately absent from captures. Layer transitions
        // and macro/other indirect effects cannot be authorized by this first
        // transport integration merely because their indices are allocated.
        if !first_scope(&review.before)||!first_scope(&review.after){
            review.holds.push("Initial single-slot transport supports ordinary HID/modifier actions only; other effects require an independent transaction policy".into());
        }
        // Sticky inputs carry their own source Action, not the action being
        // changed in the profile. Restrict affected inputs to ordinary keys.
        if let Slot::Sticky(index)=review.slot{
            if before.snapshot.keymap.iter().any(|a|match *a{
                rynk::rmk_types::action::KeyAction::Sticky(action,i) if (index==255&&i>=before.snapshot.capabilities.max_sticky_profiles)||i==index=>!simple_action(action),
                _=>false,
            }){review.holds.push("Sticky input action requires independent indirect-effect review".into());}
        }
        if cancelled(){return Err("Review cancelled".into())}
        let challenge=before.snapshot.lock.key_positions.iter().copied().collect();
        if !review.holds.is_empty(){return Ok(PreviewReceipt{token:None,request_id:request_id.into(),review,expires_in_seconds:0,challenge})}
        let seq=NEXT.fetch_add(1,Ordering::Relaxed);
        let token=format!("{}-{}-{}-{}",binding.instance,binding.generation,binding.capture_id,seq);
        self.pending=Some(Pending{token:token.clone(),request_id:request_id.into(),deadline:Instant::now()+TTL,proof,before});
        Ok(PreviewReceipt{token:Some(token),request_id:request_id.into(),review,expires_in_seconds:TTL.as_secs(),challenge})
    }
    /// This method is not user authorization: a trusted owner must call it
    /// only after explicit confirmation of the exact displayed preview.
    /// Consume the token even on refusal. No retry and no bulk setter.
    pub async fn confirm<L:Link>(&mut self,link:&L,binding:&Binding,request_id:&str,preview_request_id:&str,token:&str,confirmed:bool,cancelled:impl Fn()->bool)->ApplyReceipt{
        let mut r=ApplyReceipt{ok:false,request_id:if request_id_valid(request_id){request_id.into()}else{String::new()},stage:"apply",write_attempted:false,
            write_acknowledged:false,full_readback_verified:false,lock_verified:false,reconnect_required:self.poisoned,error:None};
        let Some(p)=self.pending.take() else{r.error=Some("No pending review; capture again".into());return r};
        if self.poisoned||!confirmed||!request_id_valid(request_id)||request_id==preview_request_id||p.request_id!=preview_request_id||
           p.token!=token||Instant::now()>=p.deadline||&p.before.snapshot.binding!=binding||cancelled(){
            r.error=Some("Confirmation/session/capture invalid, expired or cancelled; no write".into());return r;
        }
        // Consume and poison before the first awaited confirmation operation,
        // not just before arming. An abandoned capture can leave a parked
        // host request; only an observed clean locked refusal clears this.
        // The owner must terminate/reopen its exclusive link if this future
        // is dropped. Never infer cleanup from task cancellation.
        self.poisoned=true;r.reconnect_required=true;
        let pre=match capture(link,binding).await{Ok(v)=>v,Err(e)=>{r.error=Some(e);return r}};
        if !locked(&pre.snapshot.lock){r.error=Some("Unexpected lock state; reconnect required".into());return r}
        r.lock_verified=true;
        if let Err(e)=check_before(&p,&pre,false){self.poisoned=false;r.reconnect_required=false;r.error=Some(e);return r}
        if cancelled(){self.poisoned=false;r.reconnect_required=false;r.error=Some("Cancelled before unlock".into());return r}
        r.lock_verified=false;
        let outcome=async{
            physical_unlock(link,&p.before.snapshot.lock,&cancelled).await?;
            if cancelled(){return Err("Cancelled before write".into())}
            let unlocked=capture(link,binding).await?;
            check_before(&p,&unlocked,true)?;
            if cancelled(){return Err("Cancelled before write".into())}
            r.write_attempted=true;
            // In-memory/RAM mutation can precede firmware ACK. Never retry,
            // even after timeout, error, cancellation or readback mismatch.
            let result=tokio::time::timeout(WRITE,link.write_slot_once(p.proof.review().slot,&p.proof.review().after)).await;
            r.write_acknowledged=matches!(result,Ok(Ok(())));
            match result{Ok(Ok(()))=>Ok(()),Ok(Err(e))=>Err(format!("Setter result indeterminate: {e}")),Err(_)=>Err("Setter timed out; outcome indeterminate".into())}
        }.await;
        // No cancellation early return after arming, even after write.
        r.lock_verified=relock(link,&p.before.snapshot.lock).await;
        if r.lock_verified{
            // Post-write full locked independent capture even when the setter
            // failed, giving truthful readback separate from ACK status.
            if let Ok(post)=capture(link,binding).await{
                r.full_readback_verified=if r.write_attempted{
                    post.extra==p.before.extra&&p.proof.compare_readback(&post.snapshot).is_ok()
                }else{check_before(&p,&post,false).is_ok()};
            }
        }
        let confirmed_success=outcome.is_ok()&&r.write_acknowledged&&r.full_readback_verified&&r.lock_verified;
        let clean_cancel=!r.write_attempted&&r.full_readback_verified&&r.lock_verified;
        self.poisoned=!(confirmed_success||clean_cancel);
        r.ok=confirmed_success;
        r.reconnect_required=self.poisoned;
        r.error=outcome.err().or_else(||(!r.ok).then(||"Full postcondition or relock not verified; outcome indeterminate".into()));
        r
    }
}
fn request_id_valid(v:&str)->bool{!v.is_empty()&&v.len()<=128&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"-_".contains(&b))}
fn locked(s:&LockStatus)->bool{s.locked&&!s.unlocking&&!s.key_positions.is_empty()&&usize::from(s.remaining_keys)==s.key_positions.len()}
fn simple_action(a:Action)->bool{
    matches!(a,Action::Key(_)|Action::Modifier(_)|Action::KeyWithModifier(..))
    // policy already validates supported HID-only, excluding system/user etc.
}
fn first_scope(value:&BehaviorValue)->bool{
    match value{
        BehaviorValue::Morse(m)=>m.actions.iter().all(|(_,a)|simple_action(*a)),
        BehaviorValue::Sticky(s)=>s.ignore.keys.iter().all(|k|match *k{KeyGroupItem::Pos(_)=>true,KeyGroupItem::Action(a)=>simple_action(a)}),
        BehaviorValue::Fork(_)=>true, // exact fork scope/HOLD already enforced by review_fork
    }
}
pub(crate) async fn capture<L:Link>(link:&L,binding:&Binding)->Result<Capture,String>{
    let c=tokio::time::timeout(READ,link.capture(binding)).await.map_err(|_|"Full behavior capture timed out")??;
    if &c.snapshot.binding!=binding{return Err("Capture identity changed".into())}
    Ok(c)
}
fn check_before(p:&Pending,fresh:&Capture,unlocked:bool)->Result<(),String>{
    if fresh.extra!=p.before.extra{return Err("Device, global behavior or physical layout changed; capture again".into())}
    let mut candidate=fresh.snapshot.clone();
    if unlocked{
        // Pinned passive GetLockStatus reports full challenge count when
        // no attempt is armed, even on an unlocked session. Only UnlockPoll
        // reports zero on successful physical presence.
        let actual=&candidate.lock;
        if actual.locked||actual.unlocking||actual.key_positions!=p.before.snapshot.lock.key_positions||
            usize::from(actual.remaining_keys)!=actual.key_positions.len(){return Err("Expected same physically unlocked challenge; HOLD".into())}
        candidate.lock=p.before.snapshot.lock.clone(); // normalize ONLY verified lock state for pure comparison
    }
    p.proof.revalidate(&candidate)
}
async fn physical_unlock<L:Link>(link:&L,challenge:&LockStatus,cancelled:&impl Fn()->bool)->Result<(),String>{
    tokio::time::timeout(UNLOCK,async{
        loop{
            if cancelled(){return Err("Cancelled during physical challenge".into())}
            let s=tokio::time::timeout(Duration::from_secs(2),link.unlock_poll()).await.map_err(|_|"Unlock poll timed out")??;
            if s.key_positions!=challenge.key_positions||usize::from(s.remaining_keys)>s.key_positions.len(){return Err("Physical challenge changed".into())}
            if !s.locked{return if s.remaining_keys==0&&!s.unlocking{Ok(())}else{Err("Invalid physical challenge success".into())}}
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }).await.map_err(|_|"Physical challenge timed out".to_string())?
}
async fn relock<L:Link>(link:&L,challenge:&LockStatus)->bool{
    if !matches!(tokio::time::timeout(LOCK,link.lock()).await,Ok(Ok(()))){return false}
    tokio::time::timeout(LOCK,async{
        loop{
            match link.lock_status().await{
                Ok(s) if s.key_positions==challenge.key_positions&&locked(&s)=>return true,
                Ok(s) if s.key_positions==challenge.key_positions&&s.locked&&s.unlocking=>tokio::time::sleep(Duration::from_millis(100)).await,
                _=>return false,
            }
        }
    }).await.unwrap_or(false)
}
/// Actual pinned client adapter. Construct only inside an exclusive,
/// independently USB-verified owner; never accept binding from IPC.
pub struct RynkBehaviorLink<'a>{client:&'a Client}
impl<'a> RynkBehaviorLink<'a>{pub fn new(client:&'a Client)->Self{Self{client}}}
fn err(e:RynkHostError)->String{e.to_string()}
impl Link for RynkBehaviorLink<'_>{
    async fn capture(&self,binding:&Binding)->Result<Capture,String>{
        let c=self.client;
        let protocol=c.get_version().await.map_err(err)?;
        let info=c.get_device_info().await.map_err(err)?;
        let capabilities=c.get_capabilities().await.map_err(err)?;
        let lock=c.get_lock_status().await.map_err(err)?;
        if protocol!=ProtocolVersion::CURRENT||binding.transport!="usb"||info.vendor_id!=binding.vendor_id||info.product_id!=binding.product_id||
           info.product_name.as_str()!=binding.product||info.serial_number.as_str()!=binding.serial{
            return Err("Independent USB/Rynk identity or protocol mismatch".into());
        }
        let count=usize::from(capabilities.num_layers)*usize::from(capabilities.num_rows)*usize::from(capabilities.num_cols);
        if count==0||count>8192||count+usize::from(capabilities.num_layers)*usize::from(capabilities.num_encoders)>8192||
           !capabilities.storage_enabled||!capabilities.bulk_transfer_supported||capabilities.max_bulk_keys==0{
            return Err("Unsupported bounded full behavior capture".into());
        }
        let layout=c.get_layout().await.map_err(err)?;
        let physical=layout.variants.get(layout.default_variant as usize).ok_or("Missing exact default physical layout")?.keys.iter().map(|k|KeyPos{row:k.row,col:k.col}).collect();
        let default_layer=c.get_default_layer().await.map_err(err)?;
        let global=c.get_behavior().await.map_err(err)?;
        let pool_used=c.get_key_group_pool_usage().await.map_err(err)?;
        let keymap=c.read_all_keymap().await.map_err(err)?;
        let mut encoders=Vec::new();
        for layer in 0..capabilities.num_layers{for index in 0..capabilities.num_encoders{encoders.push(c.get_encoder(index,layer).await.map_err(err)?);}}
        let mut combos=Vec::new();for index in 0..capabilities.max_combos{combos.push(c.get_combo(index).await.map_err(err)?);}
        let mut forks=Vec::new();for index in 0..capabilities.max_forks{forks.push(c.get_fork(index).await.map_err(err)?);}
        let mut morses=Vec::new();for index in 0..capabilities.max_morses{morses.push(c.get_morse(index).await.map_err(err)?);}
        let mut sticky_profiles=Vec::new();for index in 0..capabilities.max_sticky_profiles{sticky_profiles.push(c.get_sticky_profile(index).await.map_err(err)?);}
        let default_sticky=c.get_sticky_profile(255).await.map_err(err)?;
        if c.get_device_info().await.map_err(err)?!=info||c.get_version().await.map_err(err)?!=protocol||
           c.get_capabilities().await.map_err(err)?!=capabilities||c.get_lock_status().await.map_err(err)?!=lock||
           c.get_key_group_pool_usage().await.map_err(err)?!=pool_used||c.get_default_layer().await.map_err(err)?!=default_layer||
           {
               let after=c.get_behavior().await.map_err(err)?;
               after!=global||u64::from(after.morse_default_profile)!=u64::from(global.morse_default_profile)
           }||default_layer>=capabilities.num_layers{
            return Err("Behavior capture changed during read".into());
        }
        let extra=json!({"device_info":info,"layout":layout,"default_layer":default_layer,"global":global,"global_raw_profile":u64::from(global.morse_default_profile)});
        Ok(Capture{snapshot:Snapshot{binding:binding.clone(),protocol,capabilities,lock,physical,keymap,encoders,combos,forks,morses,sticky_profiles,default_sticky,pool_used},extra})
    }
    async fn unlock_poll(&self)->Result<LockStatus,String>{self.client.unlock_poll().await.map_err(err)}
    async fn lock(&self)->Result<(),String>{self.client.lock().await.map_err(err)}
    async fn lock_status(&self)->Result<LockStatus,String>{self.client.get_lock_status().await.map_err(err)}
    async fn write_slot_once(&self,slot:Slot,value:&BehaviorValue)->Result<(),String>{
        match(slot,value){
            (Slot::Morse(i),BehaviorValue::Morse(v))=>self.client.set_morse(i,v.clone()).await.map_err(err),
            (Slot::Sticky(i),BehaviorValue::Sticky(v))=>self.client.set_sticky_profile(i,v.clone()).await.map_err(err),
            (Slot::Fork(i),BehaviorValue::Fork(v))=>self.client.set_fork(i,*v).await.map_err(err),
            _=>Err("Typed slot/value mismatch".into()),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests{
    use super::*;
    use policy::{TimingDraft,PatternDraft,Step};
    use rynk::rmk_types::{action::{KeyAction,EncoderAction},combo::Combo,fork::Fork,
        keycode::{HidKeyCode,KeyCode},modifier::ModifierCombination,morse::{TAP,MorseMode},
        sticky::{StickyReleaseConditions,StickyOnKeyReleaseMode},key_group::BuiltinKeyGroup,
        protocol::rynk::DeviceCapabilities};
    use std::cell::{Cell,RefCell};
    use rynk::rmk_types::fork::StateBits;
    fn hid(v:HidKeyCode)->Action{Action::Key(KeyCode::Hid(v))}
    fn fixture()->Snapshot{
        let mut lock=LockStatus{locked:true,unlocking:false,remaining_keys:2,key_positions:Default::default()};
        lock.key_positions.push((0,0)).unwrap();lock.key_positions.push((0,1)).unwrap();
        let mut physical=Vec::new();for row in 0..2{for col in 0..3{physical.push(KeyPos{row,col});}}
        let mut keymap=vec![KeyAction::No;12];
        keymap[4]=KeyAction::Morse(0);
        keymap[5]=KeyAction::Sticky(Action::Modifier(ModifierCombination::LSHIFT),255);
        keymap[9]=KeyAction::Sticky(Action::Modifier(ModifierCombination::LCTRL),1);
        keymap[2]=KeyAction::Sticky(Action::Modifier(ModifierCombination::LALT),0);
        let mut morse=Morse::default();morse.actions.insert(TAP,hid(HidKeyCode::A)).unwrap();
        Snapshot{
            binding:Binding{product:"shortblock".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643,
                socket:"/tmp/tmk-rmk/fixture.sock".into(),instance:"12".repeat(16),generation:7,capture_id:11,transport:"usb".into()},
            protocol:ProtocolVersion::CURRENT,
            capabilities:DeviceCapabilities{num_layers:2,num_rows:2,num_cols:3,num_encoders:1,max_combos:1,max_combo_keys:4,
                max_macros:2,macro_space_size:512,max_morses:2,max_patterns_per_key:4,max_forks:1,
                max_sticky_profiles:1,max_key_group_items:4,key_group_pool_size:4,storage_enabled:true,max_payload_size:512,
                ..Default::default()},
            lock,physical,keymap,encoders:vec![EncoderAction::default();2],combos:vec![Combo::empty()],forks:vec![Fork::empty()],
            morses:vec![morse,Morse::default()],sticky_profiles:vec![StickyProfile::default()],default_sticky:StickyProfile::default(),pool_used:0,
        }
    }
    fn pattern(steps:Vec<Step>,a:Action)->PatternDraft{PatternDraft{steps,action:a}}
    fn draft()->MorseDraft{MorseDraft{timing:TimingDraft{hold_timeout_ms:Some(200),gap_timeout_ms:Some(180),quick_tap_timeout_ms:Some(0),mode:Some(MorseMode::Normal),enable_flow_tap:Some(false),..Default::default()},
        patterns:vec![pattern(vec![Step::Tap],hid(HidKeyCode::B)),pattern(vec![Step::Tap,Step::Tap],hid(HidKeyCode::C)),pattern(vec![Step::Tap,Step::Hold],Action::Modifier(ModifierCombination::LCTRL))]}}
    fn sticky_draft()->StickyDraft{StickyDraft{release_on:StickyReleaseConditions{key:StickyOnKeyReleaseMode::AfterPress,layer_change:true},builtin:BuiltinKeyGroup::MODIFIER,
        custom:vec![KeyGroupItem::Pos(KeyPos{row:1,col:0})],wait_timeout_ms:200,hold_timeout_ms:100}}

    pub(crate) struct Fake{
        pub(crate) state:RefCell<Capture>,calls:RefCell<Vec<&'static str>>,fault:Cell<&'static str>,reads:Cell<usize>,
    }
    impl Fake{
        pub(crate) fn new()->Self{Self{state:RefCell::new(Capture{snapshot:fixture(),extra:json!({"global":"fixture"})}),calls:RefCell::new(vec![]),fault:Cell::new(""),reads:Cell::new(0)}}
        fn binding(&self)->Binding{self.state.borrow().snapshot.binding.clone()}
        pub(crate) fn draft(&self)->Draft{Draft::Morse{index:0,expected:self.state.borrow().snapshot.morses[0].clone(),draft:draft()}}
        pub(crate) fn sticky(&self)->Draft{Draft::Sticky{index:255,expected:self.state.borrow().snapshot.default_sticky.clone(),draft:sticky_draft()}}
        pub(crate) fn writes(&self)->usize{self.calls.borrow().iter().filter(|&&x|x=="write").count()}
        pub(crate) fn locks(&self)->usize{self.calls.borrow().iter().filter(|&&x|x=="lock").count()}
    }
    impl Link for Fake{
        async fn capture(&self,_:&Binding)->Result<Capture,String>{
            self.calls.borrow_mut().push("capture");self.reads.set(self.reads.get()+1);let mut c=self.state.borrow().clone();
            if self.fault.get()=="drop_pre"&&self.reads.get()==2{std::future::pending::<()>().await;}
            match (self.fault.get(),self.reads.get()){
                ("pre_drift",2)|("unlock_drift",3)|("post_drift",4)=>c.extra=json!({"global":"changed"}),
                ("post_map",4)=>c.snapshot.keymap[0]=KeyAction::Single(hid(HidKeyCode::Z)),
                ("post_fork",4)=>c.snapshot.forks[1]=Fork::empty(),
                ("unlock_identity",3)=>c.snapshot.binding.generation+=1,
                ("post_read_error",4)=>return Err("read error".into()),
                ("unlock_relocked",3)=>c.snapshot.lock.locked=true,
                ("unlock_challenge",3)=>c.snapshot.lock.key_positions[0]=(1,0),
                ("post_pool",4)=>c.snapshot.pool_used+=1,
                _=>{},
            }
            Ok(c)
        }
        async fn unlock_poll(&self)->Result<LockStatus,String>{
            self.calls.borrow_mut().push("unlock");
            if self.fault.get()=="drop_unlock"{std::future::pending::<()>().await;}
            if self.fault.get()=="unlock_error"{return Err("poll failed".into())}
            let mut c=self.state.borrow_mut();c.snapshot.lock.locked=false;
            // Real passive status reports full count; only poll reports zero.
            let mut s=c.snapshot.lock.clone();s.remaining_keys=0;
            if self.fault.get()=="wrong_poll"{s.remaining_keys=1}
            Ok(s)
        }
        async fn lock(&self)->Result<(),String>{
            self.calls.borrow_mut().push("lock");
            if self.fault.get()=="relock"{return Err("lock failed".into())}
            self.state.borrow_mut().snapshot.lock.locked=true;Ok(())
        }
        async fn lock_status(&self)->Result<LockStatus,String>{Ok(self.state.borrow().snapshot.lock.clone())}
        async fn write_slot_once(&self,slot:Slot,value:&BehaviorValue)->Result<(),String>{
            self.calls.borrow_mut().push("write");let mut c=self.state.borrow_mut();
            assert!(!c.snapshot.lock.locked);
            if self.fault.get()=="no_mutation"{return Ok(())}
            match (slot,value){
                (Slot::Morse(i),BehaviorValue::Morse(v))=>c.snapshot.morses[i as usize]=v.clone(),
                (Slot::Sticky(255),BehaviorValue::Sticky(v))=>{
                    c.snapshot.pool_used=c.snapshot.pool_used-c.snapshot.default_sticky.ignore.keys.len() as u16+v.ignore.keys.len() as u16;
                    c.snapshot.default_sticky=v.clone();
                },
                (Slot::Fork(i),BehaviorValue::Fork(v))=>c.snapshot.forks[i as usize]=*v,
                _=>panic!("wrong slot"),
            }
            if self.fault.get()=="ack_lost"{return Err("ACK lost after RAM changed".into())}
            Ok(())
        }
    }
    async fn start(c:&mut Coordinator,f:&Fake,draft:&Draft)->String{
        c.preview(f,&f.binding(),"preview-1",draft,||false).await.unwrap().token.unwrap()
    }
    async fn apply(c:&mut Coordinator,f:&Fake,token:&str)->ApplyReceipt{
        c.confirm(f,&f.binding(),"confirm-2","preview-1",token,true,||false).await
    }
    #[tokio::test]
    async fn morse_success_one_write_full_locked_readback(){
        let f=Fake::new();let mut c=Coordinator::default();let t=start(&mut c,&f,&f.draft()).await;
        assert_eq!(f.writes(),0);assert_eq!(&*f.calls.borrow(),&["capture"]);
        let r=apply(&mut c,&f,&t).await;
        assert!(r.ok&&r.full_readback_verified&&r.lock_verified&&!r.reconnect_required);assert_eq!(f.writes(),1);assert_eq!(f.locks(),1);
        assert_eq!(&*f.calls.borrow(),&["capture","capture","unlock","capture","write","lock","capture"]);
        assert!(!apply(&mut c,&f,&t).await.ok);assert_eq!(f.writes(),1);
    }
    #[tokio::test]
    async fn sticky_default_255_real_typed_set_and_pool_proof(){
        let f=Fake::new();let mut c=Coordinator::default();let t=start(&mut c,&f,&f.sticky()).await;
        let r=apply(&mut c,&f,&t).await;
        assert!(r.ok&&r.full_readback_verified&&r.lock_verified);assert_eq!(f.state.borrow().snapshot.pool_used,1);
        assert_eq!(f.writes(),1);
        let f=Fake::new();let mut c=Coordinator::default();let t=start(&mut c,&f,&f.sticky()).await;f.fault.set("post_pool");
        let r=apply(&mut c,&f,&t).await;assert!(!r.ok&&r.reconnect_required&&!r.full_readback_verified);assert_eq!(f.writes(),1);
    }
    #[tokio::test]
    async fn mismatched_confirmation_expiry_or_generation_consumes_ticket(){
        for mode in ["not_confirmed","wrong_token","wrong_id","wrong_binding","expired","cancel"]{
            let f=Fake::new();let mut c=Coordinator::default();let t=start(&mut c,&f,&f.draft()).await;
            let mut b=f.binding();if mode=="wrong_binding"{b.generation+=1;}
            if mode=="expired"{c.pending.as_mut().unwrap().deadline=Instant::now();}
            let r=c.confirm(&f,&b,"confirm-2",if mode=="wrong_id"{"other"}else{"preview-1"},if mode=="wrong_token"{"wrong"}else{&t},mode!="not_confirmed",||mode=="cancel").await;
            assert!(!r.ok&&!r.write_attempted,"{mode}");assert_eq!(f.writes(),0);assert_eq!(f.locks(),0);
            assert!(!apply(&mut c,&f,&t).await.ok);
        }
    }
    #[tokio::test]
    async fn changed_global_or_wrong_unlock_never_writes(){
        for mode in ["pre_drift","unlock_drift","unlock_identity","unlock_relocked","unlock_challenge","unlock_error","wrong_poll"]{
            let f=Fake::new();let mut c=Coordinator::default();let t=start(&mut c,&f,&f.draft()).await;f.fault.set(mode);
            let r=apply(&mut c,&f,&t).await;
            assert!(!r.ok&&!r.write_attempted,"{mode}");assert_eq!(f.writes(),0);
            assert_eq!(f.locks(),if mode=="pre_drift"{0}else{1});
        }
    }
    #[tokio::test]
    async fn fault_after_one_setter_poison_no_retry_even_when_readback_matches(){
        for mode in ["ack_lost","no_mutation","post_drift","post_map","post_read_error","relock"]{
            let f=Fake::new();let mut c=Coordinator::default();let t=start(&mut c,&f,&f.draft()).await;f.fault.set(mode);
            let r=apply(&mut c,&f,&t).await;
            assert!(!r.ok&&r.write_attempted&&r.reconnect_required,"{mode}: {r:?}");
            assert_eq!(f.writes(),1);assert_eq!(f.locks(),1);
            if mode=="ack_lost"{assert!(!r.write_acknowledged&&r.full_readback_verified&&r.lock_verified)}
            assert!(c.preview(&f,&f.binding(),"another",&f.draft(),||false).await.is_err());
            assert!(!apply(&mut c,&f,&t).await.ok);assert_eq!(f.writes(),1);
        }
    }
    #[tokio::test]
    async fn cancellation_after_arm_relocks_and_postproof_no_setter(){
        let f=Fake::new();let mut c=Coordinator::default();let t=start(&mut c,&f,&f.draft()).await;
        let r=c.confirm(&f,&f.binding(),"confirm-2","preview-1",&t,true,||f.calls.borrow().contains(&"unlock")).await;
        assert!(!r.ok&&!r.write_attempted&&r.lock_verified&&r.full_readback_verified);
        assert_eq!(f.writes(),0);assert_eq!(f.locks(),1);
    }
    #[tokio::test]
    async fn no_token_for_indirect_or_macro_hold_and_raw_expected_mismatch(){
        let f=Fake::new();let mut c=Coordinator::default();
        let mut d=f.draft();if let Draft::Morse{draft,..}=&mut d{draft.patterns[0].action=Action::TriggerMacro(1)}
        let r=c.preview(&f,&f.binding(),"preview-macro",&d,||false).await.unwrap();
        assert!(r.token.is_none()&&!r.review.holds.is_empty());assert_eq!(f.writes(),0);
        f.state.borrow_mut().snapshot.keymap[0]=KeyAction::Morse(0);
        let r=c.preview(&f,&f.binding(),"preview-protected",&f.draft(),||false).await.unwrap();
        assert!(r.token.is_none()&&!r.review.holds.is_empty());
        let mut d=f.draft();if let Draft::Morse{expected,..}=&mut d{*expected=Morse::default();}
        assert!(c.preview(&f,&f.binding(),"preview-stale",&d,||false).await.is_err());
    }

    fn fork_value()->Fork{
        Fork{trigger:KeyAction::Single(hid(HidKeyCode::A)),
            negative_output:KeyAction::Transparent,
            positive_output:KeyAction::Single(hid(HidKeyCode::B)),
            match_any:StateBits{modifiers:ModifierCombination::LSHIFT,..Default::default()},
            match_none:StateBits{modifiers:ModifierCombination::LCTRL,..Default::default()},
            kept_modifiers:ModifierCombination::default(),bindable:false,layers:1}
    }
    pub(crate) fn fork_fixture()->Fake{
        let f=Fake::new();f.state.borrow_mut().snapshot.keymap[3]=KeyAction::Single(hid(HidKeyCode::A));f
    }
    pub(crate) fn fork_draft(f:&Fake)->Draft{Draft::Fork{index:0,expected:f.state.borrow().snapshot.forks[0],next:fork_value()}}
    #[tokio::test]
    async fn fork_exact_one_slot_set_and_removal(){
        let f=fork_fixture();let mut c=Coordinator::default();let t=start(&mut c,&f,&fork_draft(&f)).await;
        assert!(apply(&mut c,&f,&t).await.ok);assert_eq!(f.writes(),1);assert_eq!(f.state.borrow().snapshot.forks[0],fork_value());
        let d=Draft::Fork{index:0,expected:fork_value(),next:Fork::empty()};
        let t=start(&mut c,&f,&d).await;assert!(apply(&mut c,&f,&t).await.ok);
        assert_eq!(f.writes(),2);assert_eq!(f.state.borrow().snapshot.forks[0],Fork::empty());
    }
    #[tokio::test]
    async fn fork_refuses_weird_conditions_or_protected_indirect_and_peer_chain(){
        use rynk::rmk_types::{led_indicator::LedIndicator,mouse_button::MouseButtons};
        for mode in ["empty_any","overlap","reserved_led","bad_mask","no_mask","modifier_trigger","bad_output","kept_unrelated","cap","wrong_old"]{
            let f=fork_fixture();let mut c=Coordinator::default();let mut n=fork_value();let mut expected=Fork::empty();
            match mode{
                "empty_any"=>n.match_any=StateBits::default(),
                "overlap"=>n.match_none=n.match_any,
                "reserved_led"=>n.match_any.leds=LedIndicator::from_bits(0x80),
                "bad_mask"=>n.layers=4,
                "no_mask"=>n.layers=0,
                "modifier_trigger"=>n.trigger=KeyAction::Single(hid(HidKeyCode::LShift)),
                "bad_output"=>n.positive_output=KeyAction::Transparent,
                "kept_unrelated"=>n.kept_modifiers=ModifierCombination::LCTRL,
                "cap"=>f.state.borrow_mut().snapshot.capabilities.max_payload_size=1,
                "wrong_old"=>expected=fork_value(),
                _=>unreachable!(),
            }
            let r=c.preview(&f,&f.binding(),"review-invalid",&Draft::Fork{index:0,expected,next:n},||false).await;
            assert!(r.is_err(),"{mode}");assert_eq!(f.writes(),0);
        }
        for mode in ["protected","combo","encoder","mouse","bindable","peer","chain","nonphysical","shared_mods"]{
            let f=fork_fixture();let mut n=fork_value();let mut c=Coordinator::default();
            {
                let mut b=f.state.borrow_mut();let s=&mut b.snapshot;
                match mode{
                    "protected"=>s.keymap[0]=n.trigger,
                    "combo"=>s.combos[0].output=n.trigger,
                    "encoder"=>s.encoders[0].clockwise=n.trigger,
                    "mouse"=>n.match_any.mouse=MouseButtons::BUTTON1,
                    "bindable"=>n.bindable=true,
                    "peer"=>{s.capabilities.max_forks=2;s.forks.push(n);},
                    "chain"=>{s.capabilities.max_forks=2;let mut peer=n;peer.trigger=KeyAction::Single(hid(HidKeyCode::C));peer.positive_output=n.trigger;peer.bindable=true;s.forks.push(peer);},
                    "shared_mods"=>{s.capabilities.max_forks=2;let mut peer=n;peer.layers=2;s.forks.push(peer);},
                    "nonphysical"=>{s.keymap[9]=KeyAction::No;s.physical.retain(|p|*p!=KeyPos{row:1,col:0});},
                    _=>unreachable!(),
                }
            }
            let r=c.preview(&f,&f.binding(),"review-hold",&Draft::Fork{index:0,expected:Fork::empty(),next:n},||false).await.unwrap();
            assert!(r.token.is_none()&&!r.review.holds.is_empty(),"{mode}");assert_eq!(f.writes(),0);
        }
    }
    #[tokio::test]
    async fn fork_layer_scope_disjoint_peer_and_post_table_drift(){
        for mode in ["post_map","post_fork"]{
            let f=fork_fixture();let mut c=Coordinator::default();let n=fork_value();
            {let mut b=f.state.borrow_mut();let s=&mut b.snapshot;s.capabilities.max_forks=2;let mut peer=n;peer.layers=2;peer.match_any.modifiers=ModifierCombination::LALT;s.forks.push(peer);s.keymap[6]=n.trigger;}
            let p=c.preview(&f,&f.binding(),"preview-1",&fork_draft(&f),||false).await.unwrap();
            assert_eq!(p.review.references.len(),1);let token=p.token.unwrap();
            f.fault.set(mode);let r=apply(&mut c,&f,&token).await;
            assert!(!r.ok&&r.reconnect_required&&!r.full_readback_verified);assert_eq!(f.writes(),1);
        }
    }


    #[tokio::test]
    async fn dropped_confirm_future_poisoned_before_capture_and_after_arm(){
        for mode in ["drop_pre","drop_unlock"]{
            let f=fork_fixture();let mut c=Coordinator::default();let t=start(&mut c,&f,&fork_draft(&f)).await;f.fault.set(mode);
            let binding=f.binding();
            let result=tokio::time::timeout(Duration::from_millis(10),c.confirm(&f,&binding,"confirm-2","preview-1",&t,true,||false)).await;
            assert!(result.is_err()&&c.requires_reconnect(),"{mode}");assert_eq!(f.writes(),0);
            assert!(c.preview(&f,&f.binding(),"retry",&fork_draft(&f),||false).await.is_err());
        }
    }

}
