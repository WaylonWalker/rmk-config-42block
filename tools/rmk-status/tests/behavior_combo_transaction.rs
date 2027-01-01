#[path="../src/behavior_combo_policy.rs"]
mod behavior_combo_policy;
#[path="../src/behavior_combo_transaction.rs"]
mod behavior_combo_transaction;
use behavior_combo_policy::*;
use behavior_combo_transaction::*;
use rynk::rmk_types::{action::KeyAction,combo::Combo,protocol::rynk::LockStatus};
use serde_json::json;
use std::cell::{Cell,RefCell};

fn hid(n:&str)->KeyAction{serde_json::from_value(json!({"Single":{"Key":{"Hid":n}}})).unwrap()}
fn chord(a:&[&str],out:KeyAction)->Combo{Combo::new(a.iter().map(|n|hid(n)),out,Some(0))}
fn draft()->Draft{Draft{triggers:vec![hid("C"),hid("D")],output:hid("Space"),layer:Some(0)}}
fn capture()->Capture{
    let mut actions=vec![KeyAction::Transparent;16];
    for (i,n) in ["A","B","C","D","E","F","G","H"].iter().enumerate(){actions[i]=hid(n)}
    Capture{map:Snapshot{binding:Binding{product:"fixture".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643,
        instance:"12".repeat(16),generation:1,capture_id:5,exact_usb:true},
        limits:Limits{rows:2,cols:4,layers:2,max_combos:3,max_combo_keys:3,storage_enabled:true,ble_enabled:true,num_ble_profiles:5},
        locked:true,unlocking:false,challenge:vec![(1,3)],physical:(0..2).flat_map(|r|(0..4).map(move|c|(r,c))).collect(),actions,
        current_layer:0,default_layer:0,indirect_empty:true,
        combos:vec![chord(&["A","B"],hid("Enter")),Combo::empty(),chord(&["E","F"],hid("Escape"))]},
        evidence:json!({"protocol":{"major":0,"minor":4},"behavior":{"combo_timeout":80},"caps":"fixture"})}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Fault{None,PreMap,PreIdentity,PreEvidence,DuringTable,DuringIdentity,DuringChallenge,UnlockError,WriteError,ReadbackOther,ReadbackMap,ReadbackEvidence,ReadbackLost,ReadbackIdentity,ReadbackUnlocked,RelockError,DroppedUnlock,DroppedWrite}
struct Fake{
    c:RefCell<Capture>,fault:Fault,reads:Cell<usize>,polls:Cell<usize>,locks:Cell<usize>,writes:Cell<usize>,
    log:RefCell<Vec<&'static str>>,
}
impl Fake{
    fn new(fault:Fault)->Self{Self{c:RefCell::new(capture()),fault,reads:Cell::new(0),polls:Cell::new(0),
        locks:Cell::new(0),writes:Cell::new(0),log:RefCell::new(vec![])}}
    fn binding(&self)->Binding{self.c.borrow().map.binding.clone()}
    fn status(&self)->LockStatus{
        let c=self.c.borrow();LockStatus{locked:c.map.locked,unlocking:c.map.unlocking,
            remaining_keys:if c.map.locked{1}else{0},key_positions:c.map.challenge.iter().copied().collect()}
    }
}
impl Link for Fake{
    async fn snapshot(&self)->Result<Capture,String>{
        self.log.borrow_mut().push("snapshot");let n=self.reads.get()+1;self.reads.set(n);
        if n==4&&self.fault==Fault::ReadbackLost{return Err("readback lost".into())}
        let mut c=self.c.borrow().clone();
        match (n,self.fault){
            (2,Fault::PreMap)|(4,Fault::ReadbackMap)=>c.map.actions[0]=hid("Z"),
            (2,Fault::PreIdentity)|(3,Fault::DuringIdentity)|(4,Fault::ReadbackIdentity)=>c.map.binding.serial="rynk:other".into(),
            (2,Fault::PreEvidence)|(4,Fault::ReadbackEvidence)=>c.evidence["behavior"]["combo_timeout"]=json!(100),
            (3,Fault::DuringTable)|(4,Fault::ReadbackOther)=>c.map.combos[2]=Combo::empty(),
            (4,Fault::ReadbackUnlocked)=>c.map.locked=false,
            _=>{}
        }
        Ok(c)
    }
    async fn unlock_poll(&self)->Result<LockStatus,String>{
        self.log.borrow_mut().push("unlock");self.polls.set(self.polls.get()+1);
        if self.fault==Fault::UnlockError{return Err("unlock error".into())}
        self.c.borrow_mut().map.locked=false;
        if self.fault==Fault::DroppedUnlock{std::future::pending::<()>().await;}
        let mut s=self.status();
        if self.fault==Fault::DuringChallenge{s.key_positions=[(0,0)].into_iter().collect()}
        Ok(s)
    }
    async fn lock(&self)->Result<(),String>{
        self.log.borrow_mut().push("lock");self.locks.set(self.locks.get()+1);
        if self.fault==Fault::RelockError{return Err("relock failed".into())}
        self.c.borrow_mut().map.locked=true;Ok(())
    }
    async fn lock_status(&self)->Result<LockStatus,String>{self.log.borrow_mut().push("lock-status");Ok(self.status())}
    async fn write_slot_once(&self,slot:u8,new:Combo)->Result<(),String>{
        assert!(!self.c.borrow().map.locked);self.log.borrow_mut().push("set");self.writes.set(self.writes.get()+1);
        self.c.borrow_mut().map.combos[slot as usize]=new;
        if self.fault==Fault::DroppedWrite{std::future::pending::<()>().await;}
        if self.fault==Fault::WriteError{Err("storage failed after RAM change".into())}else{Ok(())}
    }
}
async fn preview(f:&Fake,owner:&mut Coordinator)->PreviewReceipt{
    owner.preview(f,&f.binding(),1,1,&json!(Combo::empty()),&draft(),||false).await.unwrap()
}
#[tokio::test]
async fn explicit_preview_one_set_full_readback_relock_and_replay_refused(){
    let f=Fake::new(Fault::None);let mut owner=Coordinator::default();
    let p=preview(&f,&mut owner).await;
    assert!(!p.write_attempted);assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);
    assert!(p.review.after.reachable);
    let out=owner.confirm(&f,&f.binding(),2,1,&p.token,||false).await;
    assert_eq!(out.status,Outcome::Verified);assert!(out.lock_verified&&!out.reconnect);
    assert_eq!(f.writes.get(),1);assert_eq!(f.locks.get(),1);assert_eq!(f.reads.get(),4);
    assert_eq!(&*f.log.borrow(),&["snapshot","snapshot","unlock","snapshot","set","lock","lock-status","snapshot"]);
    assert_eq!(f.c.borrow().map.combos[1],chord(&["C","D"],hid("Space")));
    assert_eq!(owner.confirm(&f,&f.binding(),3,1,&p.token,||false).await.status,Outcome::NotAttempted);
    assert_eq!(f.writes.get(),1);
}
#[tokio::test]
async fn stale_before_challenge_never_arms_or_sets(){
    for fault in [Fault::PreMap,Fault::PreIdentity,Fault::PreEvidence]{
        let f=Fake::new(fault);let mut owner=Coordinator::default();let p=preview(&f,&mut owner).await;
        let o=owner.confirm(&f,&f.binding(),2,1,&p.token,||false).await;
        assert_eq!(o.status,Outcome::NotAttempted,"{fault:?}");assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);
    }
}
#[tokio::test]
async fn during_challenge_faults_always_relock_no_write(){
    for fault in [Fault::DuringTable,Fault::DuringIdentity,Fault::DuringChallenge,Fault::UnlockError]{
        let f=Fake::new(fault);let mut owner=Coordinator::default();let p=preview(&f,&mut owner).await;
        let o=owner.confirm(&f,&f.binding(),2,1,&p.token,||false).await;
        assert_eq!(o.status,Outcome::NotAttempted,"{fault:?}");assert!(o.lock_verified);assert_eq!(f.locks.get(),1);assert_eq!(f.writes.get(),0);
    }
}
#[tokio::test]
async fn every_post_write_fault_is_indeterminate_never_retry_same_or_fresh_capture(){
    for fault in [Fault::WriteError,Fault::ReadbackOther,Fault::ReadbackMap,Fault::ReadbackEvidence,Fault::ReadbackLost,Fault::ReadbackIdentity,Fault::ReadbackUnlocked,Fault::RelockError]{
        let f=Fake::new(fault);let mut owner=Coordinator::default();let p=preview(&f,&mut owner).await;
        let o=owner.confirm(&f,&f.binding(),2,1,&p.token,||false).await;
        assert_eq!(o.status,Outcome::Indeterminate,"{fault:?}");assert!(o.write_attempted&&o.reconnect);
        assert_eq!(f.writes.get(),1);assert_eq!(f.locks.get(),1);
        assert_eq!(o.lock_verified,!matches!(fault,Fault::RelockError|Fault::ReadbackIdentity|Fault::ReadbackUnlocked));
        f.c.borrow_mut().map.binding.capture_id+=1;
        assert!(owner.preview(&f,&f.binding(),3,1,&json!(f.c.borrow().map.combos[1]),&draft(),||false).await.is_err());
        assert_eq!(f.writes.get(),1);
    }
}
#[tokio::test]
async fn cancel_or_wrong_token_before_confirm_consumes_without_write(){
    for cancel in [true,false]{
        let f=Fake::new(Fault::None);let mut owner=Coordinator::default();let p=preview(&f,&mut owner).await;
        let o=owner.confirm(&f,&f.binding(),2,1,if cancel{&p.token}else{"wrong"},||cancel).await;
        assert_eq!(o.status,Outcome::NotAttempted);assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);
        assert_eq!(owner.confirm(&f,&f.binding(),3,1,&p.token,||false).await.status,Outcome::NotAttempted);
    }
}
#[tokio::test]
async fn cancel_after_arm_relocks_before_any_set(){
    let f=Fake::new(Fault::None);let mut owner=Coordinator::default();let p=preview(&f,&mut owner).await;
    let o=owner.confirm(&f,&f.binding(),2,1,&p.token,||f.polls.get()>0).await;
    assert_eq!(o.status,Outcome::NotAttempted);assert!(o.lock_verified);assert_eq!(f.locks.get(),1);assert_eq!(f.writes.get(),0);
}
#[tokio::test]
async fn identity_generation_and_expired_or_replaced_capture_require_new_preview(){
    let f=Fake::new(Fault::None);let mut owner=Coordinator::default();let p=preview(&f,&mut owner).await;
    let mut altered=f.binding();altered.generation+=1;
    assert_eq!(owner.confirm(&f,&altered,2,1,&p.token,||false).await.status,Outcome::NotAttempted);
    assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);
    let mut owner=Coordinator::default();let p=preview(&f,&mut owner).await;
    owner.expire_pending_for_test();
    assert_eq!(owner.confirm(&f,&f.binding(),2,1,&p.token,||false).await.status,Outcome::NotAttempted);
    assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);
    let mut owner=Coordinator::default();let p=preview(&f,&mut owner).await;
    assert!(owner.preview(&f,&f.binding(),2,1,&json!(Combo::empty()),&draft(),||false).await.is_err());
    assert_eq!(owner.confirm(&f,&f.binding(),3,1,&p.token,||false).await.status,Outcome::NotAttempted);
}

#[tokio::test]
async fn dropped_future_after_arm_or_write_poisoned_until_new_owner_session(){
    for fault in [Fault::DroppedUnlock,Fault::DroppedWrite]{
        let f=Fake::new(fault);let mut owner=Coordinator::default();let p=preview(&f,&mut owner).await;
        let result=tokio::time::timeout(std::time::Duration::from_millis(20),
            owner.confirm(&f,&f.binding(),2,1,&p.token,||false)).await;
        assert!(result.is_err());assert!(f.polls.get()>0);
        assert_eq!(f.writes.get(),if fault==Fault::DroppedWrite{1}else{0});
        // Even an apparently locked fresh capture cannot clear uncertain
        // authority; real owner must close/reconnect and establish anew.
        f.c.borrow_mut().map.locked=true;f.c.borrow_mut().map.binding.capture_id+=1;
        assert!(owner.preview(&f,&f.binding(),3,1,&json!(f.c.borrow().map.combos[1]),&draft(),||false).await.is_err());
        assert_eq!(f.writes.get(),if fault==Fault::DroppedWrite{1}else{0});
    }
}
