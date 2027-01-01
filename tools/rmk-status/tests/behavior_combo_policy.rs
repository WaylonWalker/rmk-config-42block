#[path="../src/behavior_combo_policy.rs"]
mod behavior_combo_policy;
use behavior_combo_policy::*;
use rynk::rmk_types::{action::{Action,KeyAction},combo::Combo};
use serde_json::json;
fn hid(n:&str)->KeyAction{serde_json::from_value(json!({"Single":{"Key":{"Hid":n}}})).unwrap()}
fn chord(a:&[&str],out:KeyAction)->Combo{Combo::new(a.iter().map(|n|hid(n)),out,Some(0))}
fn draft(a:&[&str],out:KeyAction)->Draft{Draft{triggers:a.iter().map(|n|hid(n)).collect(),output:out,layer:Some(0)}}
fn snapshot()->Snapshot{
    let mut actions=vec![KeyAction::Transparent;16];
    for (i,n) in ["A","B","C","D","E","F","G","H"].iter().enumerate(){actions[i]=hid(n)}
    Snapshot{binding:Binding{product:"fixture".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643,
        instance:"12".repeat(16),generation:1,capture_id:5,exact_usb:true},
        limits:Limits{rows:2,cols:4,layers:2,max_combos:3,max_combo_keys:3,storage_enabled:true,ble_enabled:true,num_ble_profiles:5},
        locked:true,unlocking:false,challenge:vec![(1,3)],physical:(0..2).flat_map(|r|(0..4).map(move|c|(r,c))).collect(),actions,
        current_layer:0,default_layer:0,indirect_empty:true,
        combos:vec![chord(&["A","B"],hid("Enter")),Combo::empty(),chord(&["E","F"],hid("Escape"))]}
}
#[test]
fn one_slot_add_review_and_exact_other_slot_readback(){
    let s=snapshot();
    let proof=review_slot(&s,1,&json!(Combo::empty()),&draft(&["C","D"],hid("Space"))).unwrap();
    assert!(proof.review.before.empty);assert!(proof.review.after.reachable);
    assert_eq!(proof.review.after.triggers[0].coordinates,vec![(0,2)]);
    assert_eq!(proof.review.after.output,json!(hid("Space")));
    assert!(proof.review.definitions_are_action_based&&proof.review.preserves_other_slots);
    assert!(proof.precondition_matches(&s));assert!(!proof.postcondition_matches(&s));
    let mut updated=s.clone();updated.combos[1]=chord(&["C","D"],hid("Space"));updated.binding.capture_id+=1;
    assert!(proof.postcondition_matches(&updated));assert!(!proof.precondition_matches(&updated));
    updated.combos[2]=Combo::empty();
    assert!(!proof.postcondition_matches(&updated));
}
#[test]
fn exact_change_or_delete_in_selected_slot(){
    let s=snapshot();
    let proof=review_slot(&s,0,&json!(s.combos[0]),&draft(&["A","C"],hid("Space"))).unwrap();
    assert!(proof.review.before.reachable&&proof.review.after.reachable);
    assert_eq!(proof.review.before.triggers[1].coordinates,vec![(0,1)]);
    assert_eq!(proof.review.after.triggers[1].coordinates,vec![(0,2)]);
    let mut updated=s.clone();updated.combos[0]=chord(&["A","C"],hid("Space"));
    assert!(proof.postcondition_matches(&updated));
    let deletion=review_slot(&s,0,&json!(s.combos[0]),&Draft{triggers:vec![],output:KeyAction::No,layer:None}).unwrap();
    assert!(deletion.review.after.empty);updated.combos[0]=Combo::empty();
    assert!(deletion.postcondition_matches(&updated));
    assert!(review_slot(&s,0,&json!(Combo::empty()),&draft(&["A","C"],hid("Space"))).is_err());
    assert!(review_slot(&s,0,&json!(s.combos[0]),&draft(&["A","B"],hid("Enter"))).is_err());
}
#[test]
fn bounded_capacity_no_truncation_duplicate_or_hidden_claim(){
    let s=snapshot();
    for candidate in [
        draft(&["C"],hid("Space")),draft(&["C","D","E","F"],hid("Space")),draft(&["C","C"],hid("Space")),
        draft(&["C","D"],KeyAction::Single(Action::User(7))),
        Draft{triggers:vec![],output:hid("A"),layer:None},
        Draft{triggers:vec![hid("C"),hid("D")],output:hid("Space"),layer:Some(1)},
    ]{assert!(review_slot(&s,1,&json!(Combo::empty()),&candidate).is_err())}
    assert!(review_slot(&s,3,&json!(Combo::empty()),&draft(&["C","D"],hid("Space"))).is_err());
    let ble=review_slot(&s,1,&json!(Combo::empty()),&draft(&["C","D"],KeyAction::Single(Action::User(3)))).unwrap();
    assert!(ble.review.after.reachable);
    let mut no_ble=s.clone();no_ble.limits.ble_enabled=false;
    assert!(review_slot(&no_ble,1,&json!(Combo::empty()),&draft(&["C","D"],KeyAction::Single(Action::User(3)))).is_err());
}
#[test]
fn overlap_duplicate_missing_and_challenge_are_hold(){
    let s=snapshot();
    for t in [vec!["A","C"],vec!["C","H"],vec!["C","Z"]]{assert!(review_slot(&s,1,&json!(Combo::empty()),&draft(&t,hid("Space"))).is_err())}
    let mut dup=s.clone();dup.actions[6]=hid("C");
    assert!(review_slot(&dup,1,&json!(Combo::empty()),&draft(&["C","D"],hid("Space"))).is_err());
    let mut overlap=s.clone();overlap.combos[2]=chord(&["A","E"],hid("Escape"));
    assert!(review_slot(&overlap,0,&json!(overlap.combos[0]),&Draft{triggers:vec![],output:KeyAction::No,layer:None}).is_err());
}
#[test]
fn readback_rejects_stale_identity_layout_layer_unlocked_or_incomplete_table(){
    let s=snapshot();let proof=review_slot(&s,1,&json!(Combo::empty()),&draft(&["C","D"],hid("Space"))).unwrap();
    for change in 0..10{
        let mut a=s.clone();
        match change{
            0=>a.binding.serial="rynk:other".into(),1=>a.binding.generation+=1,2=>a.binding.capture_id+=1,
            3=>a.locked=false,4=>a.actions[2]=hid("Z"),5=>a.combos.pop().map(drop).unwrap(),
            6=>a.actions[8]=hid("Q"),7=>a.physical.push((2,0)),8=>a.indirect_empty=false,_=>a.limits.storage_enabled=false,
        }
        assert!(!proof.precondition_matches(&a),"stale {change}");
        if a.combos.len()==3{a.combos[1]=chord(&["C","D"],hid("Space"));if change!=2{assert!(!proof.postcondition_matches(&a),"changed {change}")}}
    }
}
#[test]
fn existing_unreachable_slot_can_be_repaired_but_not_fake_new_reachability(){
    let mut s=snapshot();s.actions[1]=hid("Z");
    let proof=review_slot(&s,0,&json!(s.combos[0]),&draft(&["A","Z"],hid("Enter"))).unwrap();
    assert!(!proof.review.before.reachable);assert!(proof.review.after.reachable);
    assert!(review_slot(&s,0,&json!(s.combos[0]),&draft(&["A","B"],hid("Space"))).is_err());
}
