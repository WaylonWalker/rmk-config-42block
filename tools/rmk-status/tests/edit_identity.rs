#[path="../src/edit_identity.rs"]
mod edit_identity;
use edit_identity::*;
use serde_json::{Value,json};
use std::collections::BTreeMap;
const POS:Position=Position{layer:1,row:2,col:3};
fn hid(name:&str)->Value {json!({"Single":{"Key":{"Hid":name}}})}
fn identity()->Identity {Identity{product:"shortblock".into(),serial:"rynk:abc".into(),vendor_id:0x4c4b,product_id:0x4643}}
fn socket()->SocketBinding {SocketBinding{path:"/run/user/1000/tmk-rmk/edit.sock".into(),uid:1000,dev:1,ino:2}}
fn gate()->(OwnerGate,Session,u64) {
    let mut g=OwnerGate::new(socket(),[7;16],true,false).unwrap();
    let s=g.start_session(&identity(),&identity()).unwrap();
    let c=g.capture(BTreeMap::from([(POS,hid("A"))]),true,false).unwrap();(g,s,c)
}
fn request(s:&Session,c:u64)->PreviewRequest {
    serde_json::from_value(json!({"session":s,"capture_id":c,"request_id":1,"position":POS,
        "expected_old":hid("A"),"candidate_name":"B"})).unwrap()
}
fn preview()->Value {json!({"ok":true,"stage":"preview","position":POS,
     "old_action":hid("A"),"new_action":hid("B"),"write_attempted":false,
     "token":"abc-1","expires_in_seconds":60,"challenge":[[0,0]]})}
fn apply_request(s:&Session,c:u64)->ApplyRequest {
    serde_json::from_value(json!({"session":s,"capture_id":c,"request_id":2,"preview_request_id":1,
        "position":POS,"expected_old":hid("A"),"expected_new":hid("B"),"token":"abc-1"})).unwrap()
}
fn prepared(g:&mut OwnerGate,s:&Session,c:u64) {
    let t=g.begin_preview(1000,&socket(),&request(s,c),Some(hid("B")),1000).unwrap();
    assert_eq!(t.position(),POS);assert_eq!(t.old(),&hid("A"));assert_eq!(t.new(),&hid("B"));
    let result=g.finish_preview(&t,&preview(),1000).unwrap();
    assert_eq!(result["session"],serde_json::to_value(s).unwrap());assert_eq!(result["request_id"],1);
}
fn success()->Value {json!({"ok":true,"stage":"apply","position":POS,"old_action":hid("A"),
    "new_action":hid("B"),"write_attempted":true,"readback_action":hid("B"),"lock_verified":true,
    "persistence":"acknowledged_and_read_back","error":null})}
#[test]
fn default_and_follow_owners_never_authorize() {
    for follow in [false,true] {
        let mut g=OwnerGate::new(socket(),[1;16],false,follow).unwrap();
        g.start_session(&identity(),&identity()).unwrap();assert!(!g.capability());
        assert!(g.capture(BTreeMap::from([(POS,hid("A"))]),true,false).is_err());
    }
    assert!(OwnerGate::new(socket(),[1;16],true,true).is_err());
    assert!(OwnerGate::new(socket(),[0;16],true,false).is_err());
}
#[test]
fn physical_identity_is_verified_before_capability() {
    let mut g=OwnerGate::new(socket(),[1;16],true,false).unwrap();
    for mismatch in [Identity{serial:"rynk:other".into(),..identity()},
        Identity{product:"shortblock_2".into(),..identity()},Identity{vendor_id:0,..identity()},
        Identity{product_id:0,..identity()}] {
        assert!(g.start_session(&identity(),&mismatch).is_err());assert!(!g.capability());
    }
    let bad=Identity{serial:"rynk:RMK".into(),..identity()};
    assert!(g.start_session(&bad,&bad).is_err());
}
#[test]
fn peer_socket_and_session_mismatch_fail_before_preview() {
    let (mut g,s,c)=gate();
    assert!(g.begin_preview(1001,&socket(),&request(&s,c),Some(hid("B")),1000).is_err());
    let mut replacement=socket();replacement.ino+=1;
    assert!(g.begin_preview(1000,&replacement,&request(&s,c),Some(hid("B")),1000).is_err());
    let mut wrong=s.clone();wrong.generation+=1;
    assert!(g.begin_preview(1000,&socket(),&request(&wrong,c),Some(hid("B")),1000).is_err());
    let mut wrong=s.clone();wrong.instance="ff".repeat(16);
    assert!(g.begin_preview(1000,&socket(),&request(&wrong,c),Some(hid("B")),1000).is_err());
    let mut wrong=s.clone();wrong.serial="rynk:other".into();
    assert!(g.begin_preview(1000,&socket(),&request(&wrong,c),Some(hid("B")),1000).is_err());
}
#[test]
fn capture_exact_position_old_and_existing_allowlist_are_required() {
    let (mut g,s,c)=gate();
    assert!(g.begin_preview(1000,&socket(),&request(&s,c+1),Some(hid("B")),1000).is_err());
    let mut r=request(&s,c);r.position.col+=1;
    assert!(g.begin_preview(1000,&socket(),&r,Some(hid("B")),1000).is_err());
    let mut r=request(&s,c);r.expected_old=hid("C");
    assert!(g.begin_preview(1000,&socket(),&r,Some(hid("B")),1000).is_err());
    assert!(g.begin_preview(1000,&socket(),&request(&s,c),None,1000).is_err());
    assert!(g.begin_preview(1000,&socket(),&request(&s,c),Some(hid("A")),1000).is_err());
    assert!(g.begin_preview(1000,&socket(),&request(&s,c),Some(hid("C")),1000).is_err());
}
#[test]
fn changed_real_guard_or_malformed_preview_cannot_confirm() {
    let (mut g,s,c)=gate();
    let t=g.begin_preview(1000,&socket(),&request(&s,c),Some(hid("B")),1000).unwrap();
    let mut changed=preview();changed["old_action"]=hid("C");
    assert!(g.finish_preview(&t,&changed,1001).is_err());
    assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),101).is_err());
}
#[test]
fn apply_identity_and_token_bound_once() {
    let (mut g,s,c)=gate();prepared(&mut g,&s,c);
    for r in [{let mut r=apply_request(&s,c);r.token="bad".into();r},
        {let mut r=apply_request(&s,c);r.expected_new=hid("C");r},
        {let mut r=apply_request(&s,c);r.expected_old=hid("C");r},
        {let mut r=apply_request(&s,c);r.position.row+=1;r},
        {let mut r=apply_request(&s,c);r.preview_request_id=9;r}] {
        assert!(g.begin_apply(1000,&socket(),&r,1001).is_err());
    }
    let t=g.begin_apply(1000,&socket(),&apply_request(&s,c),1001).unwrap();
    assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),1002).is_err());
    let out=g.finish_apply(&t,&success()).unwrap();
    assert_eq!(out["result"]["ok"],true);assert_eq!(out["request_id"],2);
    assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),1003).is_err());
    assert!(g.begin_preview(1000,&socket(),&request(&s,c),Some(hid("B")),1000).is_err());
}
#[test]
fn expiry_and_interruption_require_new_capture() {
    let (mut g,s,c)=gate();prepared(&mut g,&s,c);
    assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),61_000).is_err());
    let c2=g.capture(BTreeMap::from([(POS,hid("A"))]),true,false).unwrap();
    assert!(c2>c);prepared(&mut g,&s,c2);
    let t=g.begin_apply(1000,&socket(),&apply_request(&s,c2),1001).unwrap();
    g.revoke();assert!(g.finish_apply(&t,&success()).is_err());
    let s2=g.start_session(&identity(),&identity()).unwrap();assert!(s2.generation>s.generation);
    let c3=g.capture(BTreeMap::from([(POS,hid("A"))]),true,false).unwrap();assert!(c3>c2);
    assert!(g.begin_preview(1000,&socket(),&request(&s,c),Some(hid("B")),1000).is_err());
}
#[test]
fn nominal_success_without_exact_readback_and_lock_is_indeterminate() {
    for (field,value) in [("lock_verified",json!(false)),("readback_action",hid("A")),
        ("position",json!({"layer":0,"row":0,"col":0})),("write_attempted",json!(false)),
        ("persistence",json!("indeterminate")),("error",json!("oops"))] {
        let (mut g,s,c)=gate();prepared(&mut g,&s,c);
        let t=g.begin_apply(1000,&socket(),&apply_request(&s,c),1001).unwrap();
        let mut r=success();r[field]=value;
        let out=g.finish_apply(&t,&r).unwrap();
        assert_eq!(out["result"]["ok"],false);
        assert!(out["result"]["write_attempted"].is_null());
    }
}
#[test]
fn capture_cannot_be_replaced_during_active_apply() {
    let (mut g,s,c)=gate();prepared(&mut g,&s,c);
    let t=g.begin_apply(1000,&socket(),&apply_request(&s,c),1001).unwrap();
    assert!(g.capture(BTreeMap::from([(POS,hid("A"))]),true,false).is_err());
    let out=g.finish_apply(&t,&json!({"ok":false,"error":"link lost","write_attempted":null})).unwrap();
    assert!(out["result"]["write_attempted"].is_null());
    assert!(g.capture(BTreeMap::from([(POS,hid("A"))]),false,false).is_err());
}

#[test]
fn real_pinned_hid_serialization_matches_envelope_shape() {
    use rynk::rmk_types::{action::{Action,KeyAction},keycode::{HidKeyCode,KeyCode}};
    let h:HidKeyCode=serde_json::from_value(json!("B")).unwrap();
    let exact=serde_json::to_value(KeyAction::Single(Action::Key(KeyCode::Hid(h)))).unwrap();
    assert_eq!(exact,hid("B"));
}
#[test]
fn failed_fresh_lock_capture_invalidates_pending_preview() {
    let (mut g,s,c)=gate();prepared(&mut g,&s,c);
    assert!(g.capture(BTreeMap::from([(POS,hid("A"))]),false,true).is_err());
    assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),1001).is_err());
}
