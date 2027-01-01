#[path="../src/editor_state.rs"]
mod editor_state;
use editor_state::*;
use serde_json::{json,Value};
fn selection()->Selection {
    Selection{session:Session{socket:"/run/user/1000/tmk-rmk/edit.sock".into(),
        product:"shortblock".into(),serial:"rynk:one".into(),vendor_id:0x4c4b,product_id:0x4643,
        instance:"0123456789abcdef0123456789abcdef".into(),generation:1},
        layout_revision:4,capture_id:3,position:Position{layer:2,row:1,col:1},
        old:hid("A").unwrap(),rows:3,cols:5,layers:4,
        in_default_physical_layout:true,physical_positions:vec![(0,1),(0,2),(0,4),(1,1),(1,2)],locked:true,unlocking:false,
        guarded_single_hid_enabled:true}
}
fn preview()->Value{json!({"ok":true,"stage":"preview","token":"abc-1",
    "expires_in_seconds":60,"position":{"layer":2,"row":1,"col":1},
    "old_action":hid("A").unwrap(),"new_action":hid("B").unwrap(),
    "write_attempted":false,"challenge":[[0,2],[0,4]]})}
fn outcome()->Value{json!({"ok":true,"stage":"apply","position":{"layer":2,"row":1,"col":1},
    "old_action":hid("A").unwrap(),"new_action":hid("B").unwrap(),
    "write_attempted":true,"readback_action":hid("B").unwrap(),
    "persistence":"acknowledged_and_read_back","lock_verified":true,"error":null})}
fn envelope(server:&Session,capture_id:u64,request_id:u64,value:&Value)->BoundReply {
    serde_json::from_value(json!({"session":server,"capture_id":capture_id,"request_id":request_id,"result":value})).unwrap()
}
fn accept_preview(e:&mut Editor,request_id:u64,server:&Session,live:Option<&Selection>,value:&Value,now_ms:u64) {
    let capture_id=live.map_or(3,|s|s.capture_id);
    e.accept_preview(&envelope(server,capture_id,request_id,value),live,now_ms);
}
fn accept_apply(e:&mut Editor,request_id:u64,server:&Session,value:&Value) {
    e.accept_apply(&envelope(server,3,request_id,value));
}
fn ready(s:&Selection)->Editor {
    let mut e=Editor::default();
    let i=e.request_preview(s.clone(),"B",1000).unwrap();
    accept_preview(&mut e,i.request_id,&s.session,Some(s),&preview(),1001);
    assert!(matches!(e.phase(),Phase::Ready(_)));e
}
#[test]
fn default_read_only_and_only_exact_ordinary_hid() {
    let mut s=selection();s.guarded_single_hid_enabled=false;
    assert!(Editor::default().request_preview(s,"B",1).is_err());
    for action in [json!("No"),json!({"Single":{"LayerOn":2}}),
        json!({"TapHold":[{"Key":{"Hid":"A"}},{"LayerOn":1},5]}),
        json!({"Single":{"Key":{"Hid":"A","unknown":0}}}),
        json!({"Single":{"Key":{"Hid":"LCtrl"}}})]{
        let mut s=selection();s.old=action;assert!(Editor::default().request_preview(s,"B",1).is_err());
    }
    for candidate in ["A","a","MediaPlay","LCtrl","Kc12","No","F13","","A\nedit-apply"]{
        assert!(Editor::default().request_preview(selection(),candidate,1).is_err());
    }
    assert!(Editor::default().request_preview(selection(),"Kc0",1).is_ok());
}
#[test]
fn manual_owner_without_verified_serial_or_session_is_not_eligible() {
    for (_,s) in [("serial",{let mut s=selection();s.session.serial="rynk:rmk".into();s}),
                  ("instance",{let mut s=selection();s.session.instance.clear();s}),
                  ("generation",{let mut s=selection();s.session.generation=0;s}),
                  ("socket",{let mut s=selection();s.session.socket="relative".into();s}),
                  ("layout",{let mut s=selection();s.in_default_physical_layout=false;s}),
                  ("locked",{let mut s=selection();s.locked=false;s}),
                  ("unlocking",{let mut s=selection();s.unlocking=true;s})]{
        assert!(Editor::default().request_preview(s,"B",1).is_err());
    }
}
#[test]
fn one_explicit_confirm_requires_exact_preview_and_full_success_receipt() {
    let s=selection();let mut e=ready(&s);
    let a=e.confirm(Some(&s),1002).unwrap();
    assert!(e.confirm(Some(&s),1003).is_err());
    accept_apply(&mut e,a.request_id,&s.session,&outcome());
    assert_eq!(e.phase(),&Phase::Complete);
    assert!(e.request_preview(s,"C",1004).is_err());
}
#[test]
fn stale_or_different_identity_preview_never_enables_confirm() {
    let s=selection();
    for server in [{let mut t=s.session.clone();t.serial="rynk:two".into();t},
                    {let mut t=s.session.clone();t.generation+=1;t},
                    {let mut t=s.session.clone();t.instance="1123456789abcdef0123456789abcdef".into();t},
                    {let mut t=s.session.clone();t.socket="/run/user/1000/tmk-rmk/other.sock".into();t}]{
        let mut e=Editor::default();let i=e.request_preview(s.clone(),"B",1000).unwrap();
        accept_preview(&mut e,i.request_id,&server,Some(&s),&preview(),1001);
        assert!(matches!(e.phase(),Phase::Stale(_)));assert!(e.confirm(Some(&s),1002).is_err());
    }
}
#[test]
fn mismatched_old_new_position_or_challenge_refuses_preview() {
    let s=selection();
    for (key,val) in [("old_action",hid("C").unwrap()),("new_action",hid("D").unwrap()),
                      ("position",json!({"layer":1,"row":1,"col":1})),("challenge",json!([[1,1]])),
                      ("challenge",json!([[0,2],[0,2]])),("challenge",json!([[8,2]])),
                      ("challenge",json!([])),("token",json!("abc\nbad")),
                      ("expires_in_seconds",json!(61)),("write_attempted",json!(true))]{
        let mut e=Editor::default();let i=e.request_preview(s.clone(),"B",1000).unwrap();
        let mut p=preview();p[key]=val;accept_preview(&mut e,i.request_id,&s.session,Some(&s),&p,1001);
        assert!(matches!(e.phase(),Phase::Stale(_)),"{key}");
    }
}
#[test]
fn stale_layout_and_expiration_fail_closed() {
    let s=selection();let mut e=ready(&s);
    assert!(e.confirm(Some(&s),61_000).is_err());
    assert!(matches!(e.phase(),Phase::Stale(_)));
    let mut e=ready(&s);let mut new=s.clone();new.layout_revision+=1;
    e.observe(Some(&new));assert!(matches!(e.phase(),Phase::Stale(_)));
    let mut e=ready(&s);let mut new=s.clone();new.old=hid("D").unwrap();
    assert!(e.confirm(Some(&new),1002).is_err());
}
#[test]
fn obsolete_responses_cannot_reopen_discarded_editor() {
    let s=selection();let mut e=Editor::default();
    let i=e.request_preview(s.clone(),"B",1000).unwrap();
    accept_preview(&mut e,i.request_id+1,&s.session,Some(&s),&preview(),1001);
    assert!(matches!(e.phase(),Phase::Waiting(_)));
    e.abandon();accept_preview(&mut e,i.request_id,&s.session,Some(&s),&preview(),1002);
    assert!(matches!(e.phase(),Phase::Stale(_)));
}
#[test]
fn after_confirm_interruption_is_uncertain_and_never_retries() {
    let s=selection();let mut e=ready(&s);let a=e.confirm(Some(&s),1002).unwrap();
    e.observe(None);assert!(matches!(e.phase(),Phase::Uncertain(_)));
    accept_apply(&mut e,a.request_id,&s.session,&outcome());
    assert!(matches!(e.phase(),Phase::Uncertain(_)));
    assert!(e.confirm(Some(&s),1003).is_err());
    let mut e=ready(&s);let _=e.confirm(Some(&s),1002).unwrap();e.abandon();
    assert!(matches!(e.phase(),Phase::Uncertain(_)));
}
#[test]
fn temporary_unlock_during_apply_does_not_restart_the_transaction() {
    let s=selection();let mut e=ready(&s);let a=e.confirm(Some(&s),1002).unwrap();
    let mut live=s.clone();live.locked=false;live.unlocking=true;
    e.observe(Some(&live));assert!(matches!(e.phase(),Phase::Applying(_)));
    accept_apply(&mut e,a.request_id,&s.session,&outcome());assert_eq!(e.phase(),&Phase::Complete);
}
#[test]
fn malformed_relock_and_readback_results_remain_uncertain() {
    let s=selection();
    for (key,val) in [("readback_action",hid("A").unwrap()),("lock_verified",json!(false)),
                      ("persistence",json!("indeterminate")),("write_attempted",json!(false)),
                      ("position",json!({"layer":1,"row":1,"col":1})),("error",json!("failure"))]{
        let mut e=ready(&s);let a=e.confirm(Some(&s),1002).unwrap();
        let mut v=outcome();v[key]=val;accept_apply(&mut e,a.request_id,&s.session,&v);
        assert!(matches!(e.phase(),Phase::Uncertain(_)),"{key}");
    }
}
#[test]
fn verified_explicit_rejection_can_report_no_write_but_requires_fresh_read() {
    let s=selection();let mut e=ready(&s);let a=e.confirm(Some(&s),1002).unwrap();
    let v=json!({"ok":false,"error":"Preview expired","write_attempted":false});
    accept_apply(&mut e,a.request_id,&s.session,&v);assert!(matches!(e.phase(),Phase::Rejected(_)));
    assert!(e.confirm(Some(&s),1003).is_err());
    let mut e=ready(&s);let a=e.confirm(Some(&s),1002).unwrap();
    let mut v=v;v["lock_verified"]=json!(false);accept_apply(&mut e,a.request_id,&s.session,&v);
    assert!(matches!(e.phase(),Phase::Uncertain(_)));
}

#[test]
fn fresh_capture_reset_preserves_request_ids_and_uncertain_board_identity() {
    let s=selection();let mut e=ready(&s);let a=e.confirm(Some(&s),1002).unwrap();
    e.abandon();assert!(e.reset_after_refresh(&s).is_err());
    let mut different=s.clone();different.session.serial="rynk:two".into();
    assert!(e.reset_after_refresh(&different).is_err());
    let mut fresh=s.clone();fresh.layout_revision+=1;fresh.capture_id+=1;
    e.reset_after_refresh(&fresh).unwrap();
    let i=e.request_preview(fresh,"C",2000).unwrap();
    assert!(i.request_id>a.request_id);
    accept_apply(&mut e,a.request_id,&s.session,&outcome());
    assert!(matches!(e.phase(),Phase::Waiting(_)));
}

#[test]
fn same_serial_reconnect_needs_global_fresh_capture_not_old_revision() {
    let s=selection();let mut e=ready(&s);let _=e.confirm(Some(&s),1002).unwrap();
    e.abandon();
    let mut reconnected=s.clone();reconnected.session.generation+=1;
    assert!(e.reset_after_refresh(&reconnected).is_err());
    reconnected.layout_revision+=4;reconnected.capture_id+=1;e.reset_after_refresh(&reconnected).unwrap();
    let mut obsolete=reconnected.clone();obsolete.layout_revision-=1;
    assert!(e.request_preview(obsolete,"C",2000).is_err());
    assert!(e.request_preview(s,"C",2000).is_err());
    assert!(e.request_preview(reconnected,"C",2000).is_ok());
}

#[test]
fn wire_matches_owner_requests_and_rejects_stray_envelope_fields() {
    let s=selection();let mut e=Editor::default();
    let i=e.request_preview(s.clone(),"B",1000).unwrap();
    let wire=serde_json::to_value(i.wire().unwrap()).unwrap();
    assert_eq!(wire,json!({"session":s.session,"capture_id":3,"request_id":1,
        "position":{"layer":2,"row":1,"col":1},"expected_old":hid("A").unwrap(),"candidate_name":"B"}));
    let mut outer=json!({"session":s.session,"capture_id":3,"request_id":1,"result":preview()});
    outer["peer_uid"]=json!(1000);
    assert!(serde_json::from_value::<BoundReply>(outer).is_err());
    accept_preview(&mut e,i.request_id,&s.session,Some(&s),&preview(),1001);
    let a=e.confirm(Some(&s),1002).unwrap();
    assert_eq!(serde_json::to_value(a.wire()).unwrap(),json!({"session":s.session,"capture_id":3,"request_id":2,
        "preview_request_id":1,"position":{"layer":2,"row":1,"col":1},"expected_old":hid("A").unwrap(),
        "expected_new":hid("B").unwrap(),"token":"abc-1"}));
}
#[test]
fn wrong_owner_capture_or_vid_pid_rejects_without_success() {
    let s=selection();let mut bad=s.clone();bad.session.vendor_id=0;
    assert!(Editor::default().request_preview(bad,"B",1).is_err());
    let mut e=Editor::default();let i=e.request_preview(s.clone(),"B",1000).unwrap();
    e.accept_preview(&envelope(&s.session,4,i.request_id,&preview()),Some(&s),1001);
    assert!(matches!(e.phase(),Phase::Stale(_)));
    let mut e=ready(&s);let a=e.confirm(Some(&s),1002).unwrap();
    e.accept_apply(&envelope(&s.session,4,a.request_id,&outcome()));
    assert!(matches!(e.phase(),Phase::Uncertain(_)));
}
#[test]
fn owner_capture_resets_only_on_new_instance_and_local_revision_still_advances() {
    let s=selection();let mut e=ready(&s);let _=e.confirm(Some(&s),1002).unwrap();e.abandon();
    let mut reconnect=s.clone();reconnect.session.generation+=1;reconnect.layout_revision+=1;
    assert!(e.reset_after_refresh(&reconnect).is_err());
    reconnect.session.instance="1123456789abcdef0123456789abcdef".into();reconnect.capture_id=1;
    e.reset_after_refresh(&reconnect).unwrap();
    assert!(e.request_preview(reconnect,"C",2000).is_ok());
}
#[test]
fn contradictory_prewrite_rejection_is_not_definitive() {
    let s=selection();let mut e=ready(&s);let a=e.confirm(Some(&s),1002).unwrap();
    let mut v=outcome();v["ok"]=json!(false);v["write_attempted"]=json!(false);v["error"]=json!("abort");
    accept_apply(&mut e,a.request_id,&s.session,&v);
    assert!(matches!(e.phase(),Phase::Uncertain(_)));
}

#[test]
fn challenge_must_be_default_physical_member_and_positive_receipt_strict(){
    let s=selection();let mut e=Editor::default();let i=e.request_preview(s.clone(),"B",1000).unwrap();
    let mut v=preview();v["challenge"]=json!([[2,2]]);
    accept_preview(&mut e,i.request_id,&s.session,Some(&s),&v,1001);
    assert!(matches!(e.phase(),Phase::Stale(_)));
    let mut e=ready(&s);let a=e.confirm(Some(&s),1002).unwrap();
    let mut v=outcome();v["unexpected"]=json!(true);accept_apply(&mut e,a.request_id,&s.session,&v);
    assert!(matches!(e.phase(),Phase::Uncertain(_)));
}

#[test]
fn allocated_layer_candidate_tokens_are_exact_and_non_stranding(){
    let mut s=selection();s.old=json!("Transparent");
    let i=Editor::default().request_preview(s.clone(),"B",1).unwrap();
    assert_eq!(i.wire().unwrap().candidate_name,"B");
    assert!(Editor::default().request_preview(s.clone(),"LayerOn:1",1).is_err());
    s.position.layer=0;assert!(Editor::default().request_preview(s.clone(),"B",1).is_err());
    s.old=hid("A").unwrap();
    for name in ["LayerOn:0","LayerOn:4","LayerOn:01","LayerToggle:1","TG(1)","TO(1)","Transparent"]{
        assert!(Editor::default().request_preview(s.clone(),name,1).is_err(),"{name}");
    }
    let i=Editor::default().request_preview(s.clone(),"LayerOn:2",1).unwrap();
    assert_eq!(i.wire().unwrap().candidate_name,"LayerOn:2");
    assert_eq!(i.candidate,json!({"Single":{"LayerOn":2}}));
    s.position.layer=1;
    let i=Editor::default().request_preview(s,"Transparent",1).unwrap();
    assert_eq!(i.wire().unwrap().candidate_name,"Transparent");
}

#[test]
fn existing_base_momentary_route_offers_only_ordinary_replacement_for_owner_review(){
    let mut s=selection();s.position.layer=0;s.old=json!({"Single":{"LayerOn":2}});
    assert!(Editor::default().request_preview(s.clone(),"B",1).is_ok());
    assert!(Editor::default().request_preview(s.clone(),"LayerOn:3",1).is_err());
    assert!(Editor::default().request_preview(s,"Transparent",1).is_err());
}

#[test]
fn advanced_combo_review_requires_explicit_base_selection_and_bound_review_text(){
    let mut s=selection();
    assert!(Editor::default().request_combo_preview(s.clone(),"B",1).is_err());
    s.position.layer=0;
    let mut e=Editor::default();let i=e.request_combo_preview(s.clone(),"B",1000).unwrap();
    assert_eq!(i.wire().unwrap().candidate_name,"ComboPreserve:B");
    let mut p=preview();p["position"]["layer"]=json!(0);
    accept_preview(&mut e,i.request_id,&s.session,Some(&s),&p,1001);
    assert!(matches!(e.phase(),Phase::Stale(_)));
    let mut e=Editor::default();let i=e.request_combo_preview(s.clone(),"B",1000).unwrap();
    p["instruction"]=json!("Review affected live combos. Their definitions will remain unchanged. slot 3 unreachable to reachable");
    accept_preview(&mut e,i.request_id,&s.session,Some(&s),&p,1001);
    let Phase::Ready(c)=e.phase()else{panic!("expected explicit review")};
    assert!(c.combo_review.as_ref().unwrap().contains("unreachable to reachable"));
}

#[test]
fn combo_review_never_accepts_layer_action_or_momentary_removal(){
    let mut s=selection();s.position.layer=0;
    assert!(Editor::default().request_combo_preview(s.clone(),"LayerOn:1",1).is_err());
    s.old=json!({"Single":{"LayerOn":1}});
    assert!(Editor::default().request_combo_preview(s.clone(),"B",1).is_err());
    assert!(Editor::default().request_preview(s,"B",1).is_ok());
}

#[test]
fn automatic_combo_review_requires_actual_owner_evidence_and_separate_confirmation(){
    let mut s=selection();s.position.layer=0;
    let mut e=Editor::default();let i=e.request_auto_combo_preview(s.clone(),"B",1000).unwrap();
    assert_eq!(i.wire().unwrap().candidate_name,"AutoComboReview:B");
    assert!(e.confirm(Some(&s),1001).is_err());
    let mut p=preview();p["position"]["layer"]=json!(0);
    p["instruction"]=json!("Review affected live combos. Definitions unchanged. A unreachable to reachable.");
    accept_preview(&mut e,i.request_id,&s.session,Some(&s),&p,1001);
    let Phase::Ready(c)=e.phase()else{panic!("expected review")};
    assert!(c.combo_review.is_some());
    assert!(e.confirm(Some(&s),1002).is_ok());
    let mut e=Editor::default();let i=e.request_auto_combo_preview(s.clone(),"B",1000).unwrap();
    p["instruction"]=json!("Confirm this token, then hold all reported physical challenge coordinates simultaneously. No change has been made.");
    accept_preview(&mut e,i.request_id,&s.session,Some(&s),&p,1001);
    assert!(matches!(e.phase(),Phase::Ready(c) if c.combo_review.is_none()));
    let mut e=Editor::default();let i=e.request_auto_combo_preview(s.clone(),"B",1000).unwrap();
    p.as_object_mut().unwrap().remove("instruction");
    accept_preview(&mut e,i.request_id,&s.session,Some(&s),&p,1001);
    assert!(matches!(e.phase(),Phase::Stale(_)));
    assert!(e.confirm(Some(&s),1002).is_err());
    assert!(Editor::default().request_auto_combo_preview(s.clone(),"LayerOn:1",1).is_err());
    s.position.layer=1;
    assert!(Editor::default().request_auto_combo_preview(s,"B",1).is_err());
}
