#[path="../src/behavior_combo_policy.rs"]
mod behavior_combo_policy;
#[path="../src/behavior_combo_transaction.rs"]
mod behavior_combo_transaction;
#[path="../src/behavior_keep_position_policy.rs"]
mod behavior_keep_position_policy;
#[path="../src/behavior_key_combo_transaction.rs"]
mod behavior_key_combo_transaction;
use behavior_combo_policy::*;
use behavior_combo_transaction::{Capture,Link as ComboLink,Outcome};
use behavior_keep_position_policy::Choice;
use behavior_key_combo_transaction::*;
use rynk::rmk_types::{action::KeyAction,combo::Combo,protocol::rynk::LockStatus};
use serde_json::json;
use std::cell::{Cell,RefCell};
fn hid(n:&str)->KeyAction{serde_json::from_value(json!({"Single":{"Key":{"Hid":n}}})).unwrap()}
fn chord(a:&[&str],out:&str)->Combo{Combo::new(a.iter().map(|n|hid(n)),hid(out),Some(0))}
fn capture()->Capture{
    let mut actions=vec![KeyAction::Transparent;16];
    for (i,n) in ["W","A","S","D","Q","E","R","T"].iter().enumerate(){actions[i]=hid(n)}
    Capture{map:Snapshot{binding:Binding{product:"fixture".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643,
        instance:"12".repeat(16),generation:1,capture_id:1,exact_usb:true},
        limits:Limits{rows:2,cols:4,layers:2,max_combos:4,max_combo_keys:3,storage_enabled:true,ble_enabled:true,num_ble_profiles:5},
        locked:true,unlocking:false,challenge:vec![(1,3)],physical:(0..2).flat_map(|r|(0..4).map(move|c|(r,c))).collect(),actions,
        current_layer:0,default_layer:0,indirect_empty:true,combos:vec![chord(&["W","A"],"Enter"),chord(&["W","S"],"Escape"),chord(&["Q","E"],"W"),Combo::empty()]},
        evidence:json!({"caps":"fixture","behavior":{"combo_timeout":80}})}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Fault{None,Before,During,Challenge,WriteError(usize),WrongReadback(usize),LostReadback(usize),Relock,DropWrite(usize)}
struct Fake{c:RefCell<Capture>,fault:Fault,reads:Cell<usize>,polls:Cell<usize>,locks:Cell<usize>,writes:Cell<usize>,key_writes:Cell<usize>,log:RefCell<Vec<String>>}
impl Fake{
    fn new(fault:Fault)->Self{Self{c:RefCell::new(capture()),fault,reads:Cell::new(0),polls:Cell::new(0),locks:Cell::new(0),writes:Cell::new(0),key_writes:Cell::new(0),log:RefCell::new(vec![])}}
    fn binding(&self)->Binding{self.c.borrow().map.binding.clone()}
    fn status(&self)->LockStatus{let c=self.c.borrow();LockStatus{locked:c.map.locked,unlocking:false,remaining_keys:if c.map.locked{1}else{0},key_positions:c.map.challenge.iter().copied().collect()}}
    async fn after_set(&self)->Result<(),String>{
        let n=self.writes.get();
        if self.fault==Fault::DropWrite(n){std::future::pending::<()>().await;}
        if self.fault==Fault::WriteError(n){return Err("setter failed after RAM mutation".into())}
        if self.fault==Fault::WrongReadback(n){self.c.borrow_mut().map.combos[2]=Combo::empty();}
        Ok(())
    }
}
impl ComboLink for Fake{
    async fn snapshot(&self)->Result<Capture,String>{
        let r=self.reads.get()+1;self.reads.set(r);self.log.borrow_mut().push("read".into());
        if self.fault==Fault::LostReadback(self.writes.get())&&self.writes.get()>0{return Err("read lost".into())}
        let mut c=self.c.borrow().clone();if (r==2&&self.fault==Fault::Before)||(r==3&&self.fault==Fault::During){c.evidence["behavior"]["combo_timeout"]=json!(99);}
        Ok(c)
    }
    async fn unlock_poll(&self)->Result<LockStatus,String>{
        self.polls.set(self.polls.get()+1);self.log.borrow_mut().push("unlock".into());self.c.borrow_mut().map.locked=false;
        let mut v=self.status();if self.fault==Fault::Challenge{v.key_positions=[(0,0)].into_iter().collect()}Ok(v)
    }
    async fn lock(&self)->Result<(),String>{
        self.locks.set(self.locks.get()+1);self.log.borrow_mut().push("lock".into());
        if self.fault==Fault::Relock{return Err("lock lost".into())}self.c.borrow_mut().map.locked=true;Ok(())
    }
    async fn lock_status(&self)->Result<LockStatus,String>{self.log.borrow_mut().push("lock-status".into());Ok(self.status())}
    async fn write_slot_once(&self,slot:u8,new:Combo)->Result<(),String>{
        assert!(!self.c.borrow().map.locked);self.writes.set(self.writes.get()+1);self.log.borrow_mut().push(format!("combo:{slot}"));
        self.c.borrow_mut().map.combos[slot as usize]=new;self.after_set().await
    }
}
impl Link for Fake{
    async fn write_base_key_once(&self,row:u8,col:u8,new:KeyAction)->Result<(),String>{
        assert!(!self.c.borrow().map.locked);self.writes.set(self.writes.get()+1);self.key_writes.set(self.key_writes.get()+1);self.log.borrow_mut().push("key".into());
        let index=usize::from(row)*usize::from(self.c.borrow().map.limits.cols)+usize::from(col);
        self.c.borrow_mut().map.actions[index]=new;self.after_set().await
    }
}
async fn review(f:&Fake,o:&mut Coordinator)->PreviewReceipt{
    o.preview(f,&f.binding(),1,0,0,json!(hid("W")),hid("Up"),||false).await.unwrap()
}
#[tokio::test]
async fn explicit_two_options_recommended_same_physical_then_one_unlock_three_steps(){
    let f=Fake::new(Fault::None);let mut o=Coordinator::default();let p=review(&f,&mut o).await;
    assert_eq!(p.recommended,Some(Choice::PreservePhysical));assert!(p.preserve_physical.is_some()&&p.preserve_values.is_some());
    assert_eq!(p.physical_rewrite_slots,vec![0,1]);assert!(!p.write_attempted);assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);
    let r=o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[0,1],||false).await;
    assert_eq!(r.status,Outcome::Verified);assert_eq!(r.attempted_steps,3);assert_eq!(r.verified_prefix_steps,3);assert_eq!(r.observed_exact_prefix,Some(3));
    assert_eq!(f.polls.get(),1);assert_eq!(f.locks.get(),1);assert_eq!(f.key_writes.get(),1);
    assert_eq!(f.log.borrow().iter().filter(|s|s.starts_with("combo:")||s.as_str()=="key").cloned().collect::<Vec<_>>(),vec!["combo:0","combo:1","key"]);
    assert_eq!(f.c.borrow().map.actions[0],hid("Up"));assert_eq!(f.c.borrow().map.combos[0],chord(&["Up","A"],"Enter"));
    assert_eq!(f.c.borrow().map.combos[1],chord(&["Up","S"],"Escape"));
}
#[tokio::test]
async fn original_value_choice_one_key_no_combo_setter(){
    let f=Fake::new(Fault::None);let mut o=Coordinator::default();let p=review(&f,&mut o).await;
    let before=f.c.borrow().map.combos.clone();
    let r=o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreserveValues,&[],||false).await;
    assert_eq!(r.status,Outcome::Verified);assert_eq!(r.attempted_steps,1);assert_eq!(f.key_writes.get(),1);assert_eq!(f.c.borrow().map.combos,before);
}
#[tokio::test]
async fn wrong_choice_slots_token_or_identity_never_arm_or_set(){
    for mode in 0..4{
        let f=Fake::new(Fault::None);let mut o=Coordinator::default();let p=review(&f,&mut o).await;
        let mut b=f.binding();if mode==3{b.generation+=1}
        let r=o.confirm(&f,&b,2,1,if mode==2{"wrong"}else{&p.token},
            if mode==1{Choice::PreserveValues}else{Choice::PreservePhysical},if mode==0{&[0]}else{&[0,1]},||false).await;
        assert_eq!(r.status,Outcome::NotAttempted);assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);
    }
}
#[tokio::test]
async fn unavailable_physical_never_silently_falls_back_to_values(){
    let f=Fake::new(Fault::None);f.c.borrow_mut().map.actions[6]=hid("Up");
    let mut o=Coordinator::default();let p=review(&f,&mut o).await;
    assert!(p.preserve_physical.is_none()&&p.physical_hold.is_some()&&p.preserve_values.is_some()&&p.recommended.is_none());
    assert_eq!(o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[],||false).await.status,Outcome::NotAttempted);
    assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);
}
#[tokio::test]
async fn any_setter_error_stops_remaining_and_classifies_partial_prefix_without_rollback(){
    for n in 1..=3{
        let f=Fake::new(Fault::WriteError(n));let mut o=Coordinator::default();let p=review(&f,&mut o).await;
        let r=o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[0,1],||false).await;
        assert_eq!(r.status,Outcome::Indeterminate);assert_eq!(r.attempted_steps,n);assert_eq!(r.acknowledged_steps,n-1);
        assert_eq!(r.verified_prefix_steps,n-1);assert_eq!(r.observed_exact_prefix,Some(n));assert!(r.reconnect&&r.lock_verified);
        assert_eq!(f.locks.get(),1);assert_eq!(f.writes.get(),n);assert_eq!(f.key_writes.get(),if n==3{1}else{0});
        f.c.borrow_mut().map.binding.capture_id+=1;
        assert!(o.preview(&f,&f.binding(),3,0,0,json!(hid("W")),hid("Up"),||false).await.is_err());
        assert_eq!(f.writes.get(),n);
    }
}
#[tokio::test]
async fn wrong_or_missing_step_readback_and_relock_failure_never_verify(){
    for fault in [Fault::WrongReadback(1),Fault::LostReadback(1),Fault::Relock]{
        let f=Fake::new(fault);let mut o=Coordinator::default();let p=review(&f,&mut o).await;
        let r=o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[0,1],||false).await;
        assert_eq!(r.status,Outcome::Indeterminate);assert!(r.reconnect);assert!(r.observed_exact_prefix.is_none());
        assert_eq!(f.writes.get(),if fault==Fault::Relock{3}else{1});
    }
}
#[tokio::test]
async fn stale_or_changed_challenge_no_set_and_cancel_after_prefix_relocks(){
    for fault in [Fault::Before,Fault::During,Fault::Challenge]{
        let f=Fake::new(fault);let mut o=Coordinator::default();let p=review(&f,&mut o).await;
        let r=o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[0,1],||false).await;
        assert_eq!(r.status,Outcome::NotAttempted);assert_eq!(f.writes.get(),0);
        assert_eq!(f.locks.get(),if fault==Fault::Before{0}else{1});
    }
    let f=Fake::new(Fault::None);let mut o=Coordinator::default();let p=review(&f,&mut o).await;
    let r=o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[0,1],||f.writes.get()>0).await;
    assert_eq!(r.status,Outcome::Indeterminate);assert_eq!(r.observed_exact_prefix,Some(1));assert_eq!(f.writes.get(),1);assert_eq!(f.locks.get(),1);
}
#[tokio::test]
async fn externally_dropped_paired_future_poisoned_no_fresh_retry(){
    let f=Fake::new(Fault::DropWrite(1));let mut o=Coordinator::default();let p=review(&f,&mut o).await;
    let r=tokio::time::timeout(std::time::Duration::from_millis(20),o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[0,1],||false)).await;
    assert!(r.is_err());assert_eq!(f.writes.get(),1);
    f.c.borrow_mut().map.locked=true;f.c.borrow_mut().map.binding.capture_id+=1;
    assert!(o.preview(&f,&f.binding(),3,0,0,json!(hid("W")),hid("Up"),||false).await.is_err());assert_eq!(f.writes.get(),1);
}

#[tokio::test]
async fn four_wasd_changes_one_final_preview_one_challenge_exact_full_readback(){
    use behavior_keep_position_policy::BatchKey;
    let f=Fake::new(Fault::None);let mut o=Coordinator::default();
    let keys=["W","A","S","D"].iter().zip(["Up","Left","Down","Right"]).enumerate().map(|(col,(old,new))|BatchKey{row:0,col:col as u8,old:json!(hid(old)),new:json!(hid(new))}).collect();
    let BatchPreviewOutcome::Reviewed(p)=o.preview_batch(&f,&f.binding(),1,keys,||false).await.unwrap()else{panic!("Reviewed exact batch expected")};assert!(!p.write_attempted);assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);
    let r=o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[0,1],||false).await;
    assert_eq!(r.status,Outcome::Verified);assert_eq!(r.attempted_steps,6);assert_eq!(r.verified_prefix_steps,6);assert_eq!(f.polls.get(),1);assert_eq!(f.locks.get(),1);assert_eq!(f.key_writes.get(),4);
    assert_eq!(f.c.borrow().map.combos[0],chord(&["Up","Left"],"Enter"));assert_eq!(f.c.borrow().map.combos[1],chord(&["Up","Down"],"Escape"));
}

#[tokio::test]
async fn challenge_contained_existing_combo_refuses_preview_without_unlock_or_set(){
    use behavior_keep_position_policy::BatchKey;
    let f=Fake::new(Fault::None);f.c.borrow_mut().map.challenge=vec![(1,0),(1,1)]; // existing Q+E shortcut
    let mut o=Coordinator::default();let keys=["W","A","S","D"].iter().zip(["Up","Left","Down","Right"]).enumerate().map(|(col,(old,new))|BatchKey{row:0,col:col as u8,old:json!(hid(old)),new:json!(hid(new))}).collect();
    let result=o.preview_batch(&f,&f.binding(),1,keys,||false).await;
    let BatchPreviewOutcome::Blocked(p)=result.unwrap()else{panic!("Blocked exact batch expected")};
    assert!(!p.write_attempted);assert!(p.physical_hold.contains("unlock keys would activate"));assert!(p.values_hold.contains("unlock keys would activate"));
    let refusal=o.confirm(&f,&f.binding(),2,1,"not-a-token",Choice::PreservePhysical,&[],||false).await;assert_eq!(refusal.status,Outcome::NotAttempted);
    assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);assert_eq!(f.locks.get(),0);
}

#[tokio::test]
async fn ordered_collision_chain_exact_prefix_and_interruption_are_not_retryable(){
    use behavior_keep_position_policy::BatchKey;
    let keys=vec![BatchKey{row:0,col:0,old:json!(hid("W")),new:json!(hid("A"))},BatchKey{row:0,col:1,old:json!(hid("A")),new:json!(hid("B"))}];
    let f=Fake::new(Fault::None);let mut o=Coordinator::default();
    let BatchPreviewOutcome::Reviewed(p)=o.preview_batch(&f,&f.binding(),1,keys.clone(),||false).await.unwrap()else{panic!("Reviewed dependent batch expected")};
    assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);
    let r=o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[0,1],||false).await;
    assert_eq!(r.status,Outcome::Verified);assert_eq!(r.planned_steps,4);assert_eq!(r.verified_prefix_steps,4);assert_eq!(f.polls.get(),1);assert_eq!(f.locks.get(),1);
    assert_eq!(f.c.borrow().map.actions[0],hid("A"));assert_eq!(f.c.borrow().map.actions[1],hid("B"));
    let f=Fake::new(Fault::WriteError(2));let mut o=Coordinator::default();
    let BatchPreviewOutcome::Reviewed(p)=o.preview_batch(&f,&f.binding(),1,keys.clone(),||false).await.unwrap()else{panic!("Reviewed dependent batch expected")};
    let r=o.confirm(&f,&f.binding(),2,1,&p.token,Choice::PreservePhysical,&[0,1],||false).await;
    assert_eq!(r.status,Outcome::Indeterminate);assert_eq!(r.attempted_steps,2);assert_eq!(r.verified_prefix_steps,1);assert_eq!(r.observed_exact_prefix,Some(2));assert!(r.lock_verified&&r.reconnect);assert_eq!(f.writes.get(),2);
    f.c.borrow_mut().map.binding.capture_id+=1;assert!(o.preview_batch(&f,&f.binding(),3,keys,||false).await.is_err());assert_eq!(f.writes.get(),2);
}
#[tokio::test]
async fn swap_with_affected_shortcuts_returns_no_token_and_no_writes(){
    use behavior_keep_position_policy::BatchKey;
    let f=Fake::new(Fault::None);let mut o=Coordinator::default();
    let keys=vec![BatchKey{row:0,col:0,old:json!(hid("W")),new:json!(hid("A"))},BatchKey{row:0,col:1,old:json!(hid("A")),new:json!(hid("W"))}];
    let BatchPreviewOutcome::Blocked(p)=o.preview_batch(&f,&f.binding(),1,keys,||false).await.unwrap()else{panic!("Unsafe affected swap should be blocked")};
    assert!(!p.write_attempted);assert_eq!(p.collisions.len(),2);assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);
    let r=o.confirm(&f,&f.binding(),2,1,"not-a-token",Choice::PreservePhysical,&[],||false).await;
    assert_eq!(r.status,Outcome::NotAttempted);assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);
}
