#[path="../src/edit_identity.rs"]
mod edit_identity;
use edit_identity::*;
use serde_json::{Value,json};
use std::collections::BTreeMap;
const POS:Position=Position{layer:1,row:2,col:3};
fn hid(name:&str)->Value {json!({"Single":{"Key":{"Hid":name}}})}
fn physical_capture()->BTreeMap<Position,Value> {
    BTreeMap::from([(POS,hid("A")),(Position{layer:1,row:0,col:0},hid("W"))])
}
fn identity()->Identity {Identity{product:"shortblock".into(),serial:"rynk:abc".into(),vendor_id:0x4c4b,product_id:0x4643}}
fn socket()->SocketBinding {SocketBinding{path:"/run/user/1000/tmk-rmk/edit.sock".into(),uid:1000,dev:1,ino:2}}
fn gate()->(OwnerGate,Session,u64) {
    let mut g=OwnerGate::new(socket(),[7;16],true,false).unwrap();
    let s=g.start_session(&identity(),&identity()).unwrap();
    let c=g.capture(physical_capture(),true,false).unwrap();(g,s,c)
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
fn prepared(g:&mut OwnerGate,s:&Session,c:u64,now:u64) {
    let t=g.begin_preview(1000,&socket(),&request(s,c),Some(hid("B")),now).unwrap();
    assert_eq!(t.position(),POS);assert_eq!(t.old(),&hid("A"));assert_eq!(t.new(),&hid("B"));
    let result=g.finish_preview(&t,&preview(),now).unwrap();
    assert_eq!(&result.session,s);assert_eq!(result.request_id,1);
}
fn success()->Value {json!({"ok":true,"stage":"apply","position":POS,"old_action":hid("A"),
    "new_action":hid("B"),"write_attempted":true,"readback_action":hid("B"),"lock_verified":true,
    "persistence":"acknowledged_and_read_back","error":null})}
#[test]
fn default_and_follow_owners_never_authorize() {
    for follow in [false,true] {
        let mut g=OwnerGate::new(socket(),[1;16],false,follow).unwrap();
        g.start_session(&identity(),&identity()).unwrap();assert!(!g.capability());
        assert!(g.capture(physical_capture(),true,false).is_err());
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
    let (mut g,s,c)=gate();prepared(&mut g,&s,c,1000);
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
    assert_eq!(out.result["ok"],true);assert_eq!(out.request_id,2);
    assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),1003).is_err());
    assert!(g.begin_preview(1000,&socket(),&request(&s,c),Some(hid("B")),1000).is_err());
}
#[test]
fn expiry_and_interruption_require_new_capture() {
    let (mut g,s,c)=gate();prepared(&mut g,&s,c,1000);
    assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),61_000).is_err());
    let c2=g.capture(physical_capture(),true,false).unwrap();
    assert!(c2>c);prepared(&mut g,&s,c2,61_001);
    let t=g.begin_apply(1000,&socket(),&apply_request(&s,c2),61_002).unwrap();
    g.revoke();assert!(g.finish_apply(&t,&success()).is_err());
    let s2=g.start_session(&identity(),&identity()).unwrap();assert!(s2.generation>s.generation);
    let c3=g.capture(physical_capture(),true,false).unwrap();assert!(c3>c2);
    assert!(g.begin_preview(1000,&socket(),&request(&s,c),Some(hid("B")),1000).is_err());
}
#[test]
fn nominal_success_without_exact_readback_and_lock_is_indeterminate() {
    for (field,value) in [("lock_verified",json!(false)),("readback_action",hid("A")),
        ("position",json!({"layer":0,"row":0,"col":0})),("write_attempted",json!(false)),
        ("persistence",json!("indeterminate")),("error",json!("oops"))] {
        let (mut g,s,c)=gate();prepared(&mut g,&s,c,1000);
        let t=g.begin_apply(1000,&socket(),&apply_request(&s,c),1001).unwrap();
        let mut r=success();r[field]=value;
        let out=g.finish_apply(&t,&r).unwrap();
        assert_eq!(out.result["ok"],false);
        assert!(out.result["write_attempted"].is_null());
    }
}
#[test]
fn capture_cannot_be_replaced_during_active_apply() {
    let (mut g,s,c)=gate();prepared(&mut g,&s,c,1000);
    let t=g.begin_apply(1000,&socket(),&apply_request(&s,c),1001).unwrap();
    assert!(g.capture(physical_capture(),true,false).is_err());
    let out=g.finish_apply(&t,&json!({"ok":false,"error":"link lost","write_attempted":null})).unwrap();
    assert!(out.result["write_attempted"].is_null());
    assert!(g.capture(physical_capture(),false,false).is_err());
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
    let (mut g,s,c)=gate();prepared(&mut g,&s,c,1000);
    assert!(g.capture(physical_capture(),false,true).is_err());
    assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),1001).is_err());
}

#[test]
fn positive_preview_requires_distinct_real_challenge_coordinates() {
    for challenge in [json!([]),json!([[0,0],[0,0]]),json!([[2,3]]),json!([[0,4]]),json!([[0]]),json!("W+P")] {
        let (mut g,s,c)=gate();let t=g.begin_preview(1000,&socket(),&request(&s,c),Some(hid("B")),1000).unwrap();
        let mut p=preview();p["challenge"]=challenge;
        assert!(g.finish_preview(&t,&p,1001).is_err());
        assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),1002).is_err());
    }
}
fn submit_result(r:Value)->BoundReply {
    let (mut g,s,c)=gate();prepared(&mut g,&s,c,1000);
    let t=g.begin_apply(1000,&socket(),&apply_request(&s,c),1001).unwrap();
    g.finish_apply(&t,&r).unwrap()
}
#[test]
fn typed_prewrite_and_staged_failure_receipts_remain_distinct() {
    let bare=json!({"ok":false,"error":"Preview expired","write_attempted":false});
    assert_eq!(submit_result(bare.clone()).result,bare);
    let no_write=json!({"ok":false,"stage":"apply","position":POS,"old_action":hid("A"),
        "new_action":hid("B"),"write_attempted":false,"readback_action":null,
        "persistence":"not_attempted","lock_verified":true,"error":"Challenge cancelled"});
    assert_eq!(submit_result(no_write.clone()).result,no_write);
    let mut unconfirmed=no_write.clone();unconfirmed["lock_verified"]=json!(false);
    assert_eq!(submit_result(unconfirmed.clone()).result,unconfirmed);
    let mut failed=success();failed["ok"]=json!(false);failed["error"]=json!("Write error");
    failed["persistence"]=json!("indeterminate");failed["readback_action"]=hid("A");
    assert_eq!(submit_result(failed.clone()).result,failed);
    let mut relock=success();relock["ok"]=json!(false);relock["error"]=json!("Relock failed");
    relock["lock_verified"]=json!(false);
    assert_eq!(submit_result(relock.clone()).result,relock);
    let unknown=json!({"ok":false,"error":"Link lost after confirm","write_attempted":null,
        "persistence":"indeterminate","lock_verified":null});
    assert_eq!(submit_result(unknown.clone()).result,unknown);
}
#[test]
fn contradictory_failure_and_wrong_tuple_are_indeterminate() {
    let mut staged=success();staged["ok"]=json!(false);staged["error"]=json!("backend error");
    staged["persistence"]=json!("indeterminate");
    for (key,value) in [("position",json!({"layer":0,"row":0,"col":0})),("old_action",hid("C")),
        ("new_action",hid("D")),("write_attempted",json!(false)),("lock_verified",json!(null)),
        ("persistence",json!("not_attempted")),("readback_action",json!({"Single":{"bogus":true}})),
        ("stage",json!("preview")),("error",json!(""))] {
        let mut r=staged.clone();r[key]=value;let out=submit_result(r);
        assert!(out.result["write_attempted"].is_null(),"{key}");
        assert_eq!(out.result["persistence"],"indeterminate");
    }
    let mut contradictory=success();contradictory["ok"]=json!(false);contradictory["error"]=json!("claimed failure");
    assert!(submit_result(contradictory).result["write_attempted"].is_null());
    let bare=json!({"ok":false,"error":"claimed no write","write_attempted":false,"lock_verified":true});
    assert!(submit_result(bare).result["write_attempted"].is_null());
}
#[test]
fn strict_versioned_bounded_wire_and_reply() {
    let (_,s,c)=gate();
    let wire=json!({"version":1,"request":{"op":"preview","data":{"session":s,"capture_id":c,
        "request_id":1,"position":POS,"expected_old":hid("A"),"candidate_name":"B"}}});
    let decoded=decode_wire_request(&serde_json::to_vec(&wire).unwrap()).unwrap();
    assert_eq!(decoded.version,1);
    assert!(matches!(decoded.request,Request::Preview(p) if p.capture_id==c));
    for changed in [{let mut v=wire.clone();v["version"]=json!(2);v},
        {let mut v=wire.clone();v["peer_uid"]=json!(1000);v},
        {let mut v=wire.clone();v["request"]["data"]["actual_socket_inode"]=json!(2);v},
        {let mut v=wire.clone();v["request"]["data"]["session"]["extra"]=json!(true);v}] {
        assert!(decode_wire_request(&serde_json::to_vec(&changed).unwrap()).is_err());
    }
    assert!(decode_wire_request(&vec![b' ';MAX_REQUEST_BYTES+1]).is_err());
    assert!(decode_wire_request(b"{}\n{}").is_err());
    let envelope=submit_result(success());let mut value=serde_json::to_value(&envelope).unwrap();
    assert_eq!(serde_json::from_value::<BoundReply>(value.clone()).unwrap(),envelope);
    value["extra"]=json!(true);assert!(serde_json::from_value::<BoundReply>(value).is_err());
}

#[test]
fn typed_layer_candidate_shape_cannot_be_replaced_with_arbitrary_action(){
    let (mut g,s,c)=gate();let mut r=request(&s,c);r.candidate_name="LayerOn:2".into();
    assert!(g.begin_preview(1000,&socket(),&r,Some(json!({"Single":{"LayerOn":3}})),1000).is_err());
    let (mut g,s,c)=gate();let mut r=request(&s,c);r.candidate_name="LayerOn:2".into();
    assert!(g.begin_preview(1000,&socket(),&r,Some(json!({"Single":{"LayerOn":2}})),1000).is_ok());
    let (mut g,s,c)=gate();let mut r=request(&s,c);r.candidate_name="LayerToggle:2".into();
    assert!(g.begin_preview(1000,&socket(),&r,Some(json!({"Single":{"LayerToggle":2}})),1000).is_err());
    let (mut g,s,c)=gate();let mut r=request(&s,c);r.candidate_name="Transparent".into();
    assert!(g.begin_preview(1000,&socket(),&r,Some(json!("Transparent")),1000).is_ok());
}

#[test]
fn explicit_combo_preserve_token_binds_exact_ordinary_hid_not_arbitrary_raw_action(){
    let (mut g,s,c)=gate();let mut r=request(&s,c);r.candidate_name="ComboPreserve:B".into();
    assert!(g.begin_preview(1000,&socket(),&r,Some(hid("C")),1000).is_err());
    let (mut g,s,c)=gate();let mut r=request(&s,c);r.candidate_name="ComboPreserve:B".into();
    assert!(g.begin_preview(1000,&socket(),&r,Some(hid("B")),1000).is_ok());
    let (mut g,s,c)=gate();let mut r=request(&s,c);r.candidate_name="ComboPreserve:B".into();
    assert!(g.begin_preview(1000,&socket(),&r,Some(json!({"Single":{"LayerToggle":2}})),1000).is_err());
}

#[test]
fn behavior_preview_exclusive_with_key_and_exact_identity_capture_token(){
    let (mut g,s,c)=gate();let old=json!({"actions":[],"output":"No","layer":null});let new=json!({"actions":[hid("A"),hid("W")],"output":hid("B"),"layer":0});
    assert!(g.behavior_inspect(1001,&socket(),&s,c,1).is_err());
    assert!(g.behavior_inspect(1000,&socket(),&s,c+1,1).is_err());
    let t=g.begin_behavior_preview(1000,&socket(),&s,c,1,BehaviorKind::Combo,0,old.clone(),1000).unwrap();
    assert!(g.begin_preview(1000,&socket(),&request(&s,c),Some(hid("B")),1001).is_err());
    g.finish_behavior_preview(&t,new.clone(),"abc-1",&[(0,0)],60,1001).unwrap();
    assert!(g.begin_apply(1000,&socket(),&apply_request(&s,c),1002).is_err());
    let a=g.begin_behavior_apply(1000,&socket(),&s,c,2,1,BehaviorKind::Combo,0,&old,&new,"abc-1",1002).unwrap();
    assert!(g.capture(physical_capture(),true,false).is_err());g.finish_behavior_apply(&a).unwrap();
    assert!(g.begin_behavior_apply(1000,&socket(),&s,c,3,1,BehaviorKind::Combo,0,&old,&new,"abc-1",1003).is_err());
    let (mut g,s,c)=gate();prepared(&mut g,&s,c,1000);
    assert!(g.begin_behavior_preview(1000,&socket(),&s,c,2,BehaviorKind::Combo,0,old.clone(),1001).is_err());
}
#[test]
fn behavior_preview_rejects_nonphysical_challenge_and_wrong_confirmation(){
    let (mut g,s,c)=gate();let old=json!("old");let new=json!("new");
    let t=g.begin_behavior_preview(1000,&socket(),&s,c,1,BehaviorKind::Combo,0,old.clone(),1000).unwrap();
    assert!(g.finish_behavior_preview(&t,new.clone(),"abc-1",&[(9,9)],60,1001).is_err());
    let (mut g,s,c)=gate();
    let t=g.begin_behavior_preview(1000,&socket(),&s,c,1,BehaviorKind::Combo,0,old.clone(),1000).unwrap();
    g.finish_behavior_preview(&t,new.clone(),"abc-1",&[(0,0)],60,1001).unwrap();
    assert!(g.begin_behavior_apply(1000,&socket(),&s,c,2,1,BehaviorKind::Combo,1,&old,&new,"abc-1",1002).is_err());
    assert!(g.begin_behavior_apply(1000,&socket(),&s,c,3,1,BehaviorKind::Combo,0,&old,&new,"abc-1",1003).is_err());
}
