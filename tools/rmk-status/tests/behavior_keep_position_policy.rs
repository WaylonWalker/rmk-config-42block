#[path="../src/behavior_combo_policy.rs"]
mod behavior_combo_policy;
#[path="../src/behavior_keep_position_policy.rs"]
mod behavior_keep_position_policy;
use behavior_combo_policy::*;
use behavior_keep_position_policy::*;
use rynk::rmk_types::{action::KeyAction,combo::Combo};
use serde_json::json;

fn hid(n:&str)->KeyAction{serde_json::from_value(json!({"Single":{"Key":{"Hid":n}}})).unwrap()}
fn chord(a:&[&str],out:&str)->Combo{Combo::new(a.iter().map(|n|hid(n)),hid(out),Some(0))}
fn snapshot()->Snapshot{
    let mut actions=vec![KeyAction::Transparent;16];
    for (i,n) in ["W","A","S","D","Q","E","R","T"].iter().enumerate(){actions[i]=hid(n)}
    Snapshot{binding:Binding{product:"fixture".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643,
        instance:"12".repeat(16),generation:1,capture_id:1,exact_usb:true},
        limits:Limits{rows:2,cols:4,layers:2,max_combos:4,max_combo_keys:3,storage_enabled:true,ble_enabled:true,num_ble_profiles:5},
        locked:true,unlocking:false,challenge:vec![(1,3)],physical:(0..2).flat_map(|r|(0..4).map(move|c|(r,c))).collect(),actions,
        current_layer:0,default_layer:0,indirect_empty:true,
        combos:vec![chord(&["W","A"],"Enter"),chord(&["W","S"],"Escape"),chord(&["Q","E"],"W"),Combo::empty()]}
}
fn req()->Request{Request{row:0,col:0,expected_old:json!(hid("W")),replacement:hid("Up"),selected_slots:vec![0,1]}}
fn execute_model(s:&mut Snapshot,step:&Step){
    match step{
        Step::Combo{slot,old,new}=>{assert_eq!(json!(s.combos[*slot as usize]),json!(old));s.combos[*slot as usize]=new.clone()},
        Step::Key{row,col,old,new}=>{let i=usize::from(*row)*usize::from(s.limits.cols)+usize::from(*col);
            assert_eq!(json!(s.actions[i]),json!(old));s.actions[i]=*new}
    }
}
#[test]
fn preserve_w_shortcuts_as_up_on_same_two_physical_chords_and_explicit_alternate(){
    let s=snapshot();let plan=review_keep_position(&s,&req()).unwrap();
    assert!(plan.precondition_matches(&s));assert_eq!(plan.review.step_count,3);
    assert_eq!(plan.review.key_value_alternative_changes,vec![0,1]);assert_eq!(plan.review.selected.len(),2);
    for c in &plan.review.selected{
        assert!(c.before.reachable&&c.after.reachable);assert!(!c.matching_original_values_after.reachable);
        assert_eq!(c.before.triggers[0].coordinates,vec![(0,0)]);assert_eq!(c.after.triggers[0].coordinates,vec![(0,0)]);
        assert_eq!(c.after.triggers[0].action,json!(hid("Up")));assert_eq!(c.before.output,c.after.output);
    }
    let mut updated=s.clone();
    for (n,step) in plan.steps().iter().enumerate(){
        execute_model(&mut updated,step);
        assert_eq!(plan.classify_locked_readback(&updated),Readback::ExactPrefix(n+1));
        if n<2{assert_eq!(updated.actions[0],hid("W"));assert!(!plan.precondition_matches(&updated));}
    }
    assert_eq!(updated.actions[0],hid("Up"));assert_eq!(updated.combos[0],chord(&["Up","A"],"Enter"));
    assert_eq!(updated.combos[1],chord(&["Up","S"],"Escape"));assert_eq!(updated.combos[2],s.combos[2]);
}
#[test]
fn selected_exact_set_required_and_no_implicit_expansion(){
    let s=snapshot();
    for selected in [vec![],vec![0],vec![0,1,1],vec![0,1,2],vec![0,3]]{
        let mut r=req();r.selected_slots=selected;assert!(review_keep_position(&s,&r).is_err())
    }
}
#[test]
fn missing_duplicate_new_action_or_unselected_new_chord_hold(){
    let mut s=snapshot();s.actions[6]=hid("Up");assert!(review_keep_position(&s,&req()).is_err());
    let mut s=snapshot();s.actions[6]=hid("W");assert!(review_keep_position(&s,&req()).is_err());
    let mut s=snapshot();s.combos[3]=chord(&["Up","D"],"Space");assert!(review_keep_position(&s,&req()).is_err());
    let mut s=snapshot();s.actions[1]=hid("Z");assert!(review_keep_position(&s,&req()).is_err());
    let mut s=snapshot();s.combos[1]=s.combos[0].clone();assert!(review_keep_position(&s,&req()).is_err());
}
#[test]
fn unsupported_layer_indirect_challenge_and_stale_action_hold(){
    let mut s=snapshot();s.actions[8]=hid("F1");assert!(review_keep_position(&s,&req()).is_err());
    let mut s=snapshot();s.indirect_empty=false;assert!(review_keep_position(&s,&req()).is_err());
    let mut s=snapshot();s.challenge=vec![(0,0)];assert!(review_keep_position(&s,&req()).is_err());
    let mut s=snapshot();s.combos[0].layer=Some(1);assert!(review_keep_position(&s,&req()).is_err());
    let mut r=req();r.expected_old=json!(hid("Q"));assert!(review_keep_position(&snapshot(),&r).is_err());
}
#[test]
fn readback_unknown_for_wrong_order_side_effect_identity_or_lock(){
    let s=snapshot();let plan=review_keep_position(&s,&req()).unwrap();
    assert_eq!(plan.classify_locked_readback(&s),Readback::ExactPrefix(0));
    let mut q=s.clone();execute_model(&mut q,&plan.steps()[2]);assert_eq!(plan.classify_locked_readback(&q),Readback::Unknown);
    let mut q=s.clone();execute_model(&mut q,&plan.steps()[1]);assert_eq!(plan.classify_locked_readback(&q),Readback::Unknown);
    let mut q=s.clone();execute_model(&mut q,&plan.steps()[0]);q.combos[2]=Combo::empty();assert_eq!(plan.classify_locked_readback(&q),Readback::Unknown);
    let mut q=s.clone();q.binding.generation+=1;assert_eq!(plan.classify_locked_readback(&q),Readback::Unknown);
    let mut q=s.clone();q.locked=false;assert_eq!(plan.classify_locked_readback(&q),Readback::Unknown);
}

#[test]
fn options_recommend_both_when_provable_and_only_values_when_duplicate_new_action_unused(){
    let s=snapshot();let o=options(&s,0,0,json!(hid("W")),hid("Up"));
    assert!(o.physical.is_some()&&o.values.is_some());
    let v=o.values.unwrap();assert_eq!(v.review.choice,Choice::PreserveValues);assert_eq!(v.steps().len(),1);
    assert_eq!(v.review.selected.len(),3); // two trigger changes plus output-only reference
    let mut after=s.clone();execute_model(&mut after,&v.steps()[0]);assert_eq!(after.combos,s.combos);
    assert_eq!(v.classify_locked_readback(&after),Readback::ExactPrefix(1));
    let mut duplicate=s.clone();duplicate.actions[6]=hid("Up");
    let o=options(&duplicate,0,0,json!(hid("W")),hid("Up"));
    assert!(o.physical.is_none());assert!(o.physical_hold.is_some());assert!(o.values.is_some());
}

fn wasd()->Vec<BatchKey>{["W","A","S","D"].iter().zip(["Up","Left","Down","Right"]).enumerate().map(|(col,(old,new))|BatchKey{row:0,col:col as u8,old:json!(hid(old)),new:json!(hid(new))}).collect()}
#[test]
fn one_wasd_batch_rewrites_overlapping_shortcuts_once_and_exact_prefixes(){
    let s=snapshot();let opts=batch_options(&s,&wasd());let (review,plan)=opts.physical.unwrap();assert_eq!(review.rewritten_slots,vec![0,1]);assert_eq!(review.step_count,6);assert!(opts.values.is_some());
    let mut model=s.clone();
    for (i,step) in plan.steps().iter().enumerate(){execute_model(&mut model,step);assert_eq!(plan.classify_locked_readback(&model),Readback::ExactPrefix(i+1));}
    assert_eq!(json!(model.combos[0].actions),json!([hid("Up"),hid("Left")]));assert_eq!(json!(model.combos[1].actions),json!([hid("Up"),hid("Down")]));
    assert_eq!(json!(model.combos[2]),json!(s.combos[2]));
}
#[test]
fn formerly_unreachable_shortcut_requires_explicit_values_and_reports_activation(){
    let mut s=snapshot();s.combos[0]=chord(&["Up","Q"],"Enter");s.combos[1]=Combo::empty();s.combos[2]=Combo::empty();
    let o=batch_options(&s,&wasd());assert!(o.physical.is_none());
    let (r,_)=o.values.unwrap();assert_eq!(r.selected.len(),1);assert!(!r.selected[0].before.reachable&&r.selected[0].after.reachable);
}
#[test]
fn unrelated_duplicate_new_is_proven_and_ambiguous_or_challenge_edits_refuse(){
    let mut s=snapshot();s.combos=vec![Combo::empty();4];
    let o=batch_options(&s,&wasd());assert!(o.physical.is_some()&&o.values.is_none());
    let mut keys=wasd();keys[1].new=keys[0].new.clone();let o=batch_options(&s,&keys);
    let (review,plan)=o.physical.unwrap();assert!(o.values.is_none());assert_eq!(review.step_count,4);
    let mut updated=s.clone();for (n,step) in plan.steps().iter().enumerate(){execute_model(&mut updated,step);assert_eq!(plan.classify_locked_readback(&updated),Readback::ExactPrefix(n+1));}
    assert_eq!(updated.actions[0],hid("Up"));assert_eq!(updated.actions[1],hid("Up"));assert_eq!(updated.combos,s.combos);
    let used=snapshot();assert!(batch_options(&used,&keys).physical.is_none());
    let protected=[BatchKey{row:1,col:3,old:json!(hid("T")),new:json!(hid("Up"))}];let o=batch_options(&s,&protected);assert!(o.physical.is_none()&&o.values.is_none());
    let mut keys=wasd();keys[1].old=json!(hid("B"));let o=batch_options(&s,&keys);assert!(o.physical.is_none()&&o.values.is_none());
}

#[test]
fn unrelated_protected_bootloader_shortcut_including_unlock_key_is_preserved(){
    let mut s=snapshot();
    let boot:KeyAction=serde_json::from_value(json!({"Single":{"KeyboardControl":"Bootloader"}})).unwrap();
    s.actions[7]=hid("Escape");s.actions[6]=hid("LCtrl");
    s.combos[2]=Combo::new([hid("Escape"),hid("LCtrl"),hid("Q")],boot,Some(0));
    let o=batch_options(&s,&wasd());let (r,plan)=o.physical.unwrap();assert_eq!(r.rewritten_slots,vec![0,1]);
    let mut m=s.clone();for step in plan.steps(){execute_model(&mut m,step)}assert_eq!(json!(m.combos[2]),json!(s.combos[2]));
}

#[test]
fn newly_reachable_overlapping_shortcut_is_explicit_hold(){
    let mut s=snapshot();s.combos[0]=chord(&["Up","Q"],"Enter");s.combos[1]=Combo::empty();
    let o=batch_options(&s,&wasd());assert!(o.physical.is_none()&&o.values.is_none());
}

#[test]
fn unchanged_chord_entirely_contained_in_physical_unlock_is_refused(){
    let mut s=snapshot();s.challenge=vec![(1,0),(1,1)]; // existing Q+E chord
    let o=batch_options(&s,&wasd());assert!(o.physical.is_none()&&o.values.is_none());
    assert!(o.physical_hold.unwrap().contains("unlock keys would activate"));
}
