#[path = "../src/macro_review.rs"]
mod macro_review;
use macro_review::{Definition,Error,Hold,Limits,review,storage_used};
use rynk::rmk_types::{action::Action,keyboard_macros::{Macro,MacroOp},keycode::{HidKeyCode,KeyCode},modifier::ModifierCombination};
fn hid(h:HidKeyCode)->Action{Action::Key(KeyCode::Hid(h))}
fn def(ops:&[MacroOp])->Definition{Definition::from_ops(ops).unwrap()}
fn empty()->Definition{def(&[])}
fn limits(slots:u8,space:u16,payload:u16)->Limits{Limits{max_macros:slots,macro_space_size:space,max_payload_size:payload,macros_writable:true}}
fn sam()->Limits{limits(16,512,720)}
fn hold_codes_for(ops:&[MacroOp])->Vec<Hold>{
    let table=vec![empty(),empty()];let next=def(ops);
    review(&table,0,&table[0],&next,limits(2,512,512)).unwrap().summary().holds.clone()
}

#[test]
fn actual_pinned_macro_golden_bytes_roundtrip_and_reject_malformed(){
    let ops=[MacroOp::Tap(hid(HidKeyCode::A)),MacroOp::Delay(300),MacroOp::Char(b'a'),MacroOp::PauseForRelease];
    let m=Macro::from_slice(&ops).unwrap();
    // Upstream golden bytes without the operation-count prefix.
    assert_eq!(m.as_bytes(),&[0,1,0,4,3,172,2,4,97,5]);
    let d=Definition::from_stored_bytes(m.as_bytes()).unwrap();
    assert_eq!(d.metadata().operations,4);assert_eq!(d.metadata().encoded_bytes,10);
    assert_eq!(d.metadata().text_steps,1);
    let expected=Definition::from_captured(&m).unwrap();
    let table=vec![d,empty()];
    let r=review(&table,0,&expected,&def(&[MacroOp::Char(b'x')]),limits(2,512,512)).unwrap();
    assert!(r.matches_before(&table).is_ok());
    assert_eq!(Definition::from_stored_bytes(&[3]).err(),Some(Error::MalformedDefinition));
    assert_eq!(Definition::from_stored_bytes(&[4,97,0xff]).err(),Some(Error::MalformedDefinition));
    // Overlong varint must never be normalized into a different reviewed value.
    assert!(matches!(Definition::from_stored_bytes(&[3,0x80,0]).err(),Some(Error::MalformedDefinition|Error::NoncanonicalDefinition)));
}

#[test]
fn strict_typed_json_preserves_canonical_ops_without_content_in_receipt(){
    let d=Definition::from_local_json(r#"[{"Tap":{"Key":{"Hid":"A"}}},{"Delay":300},{"Char":97},"PauseForRelease"]"#).unwrap();
    assert_eq!(d.metadata().operations,4);
    for bad in [r#"[{"Char":256}]"#,r#"[{"Delay":-1}]"#,r#"[{"Delay":65536}]"#,r#"[{"Char":97,"Delay":1}]"#,r#"[{"Tap":{"Key":{"Hid":"A","extra":true}}}]"#,r#"[{"Char":97}] extra"#,r#"{"Char":97}"#]{
        assert!(Definition::from_local_json(bad).is_err());
    }
    let secret=Definition::from_ops(&b"private-demo".iter().copied().map(MacroOp::Char).collect::<Vec<_>>()).unwrap();
    let t=vec![empty(),empty()];
    let r=review(&t,0,&t[0],&secret,limits(2,512,512)).unwrap();
    let v=serde_json::to_value(r.summary()).unwrap();
    let json=v.to_string();
    assert!(!json.contains("private-demo")&&!json.contains("Char")&&!json.contains("macro_ops"));
    assert!(!format!("{secret:?}").contains("private-demo"));
    assert_eq!(v["write_attempted"],false);assert_eq!(v["write_authorized"],false);
}

#[test]
fn sam_shared_storage_includes_all_empty_slot_prefixes_and_boundary_growth(){
    let table=vec![empty();16];let c=sam();
    assert_eq!(storage_used(&table,c).unwrap(),16);
    let a=def(&vec![MacroOp::Char(b'a');63]);let b=def(&vec![MacroOp::Char(b'a');64]);
    let r1=review(&table,0,&table[0],&a,c).unwrap();
    let r2=review(&table,0,&table[0],&b,c).unwrap();
    assert_eq!(r1.summary().storage_after,142);assert_eq!(r2.summary().storage_after,145);
    // SAM has 16 allocated slots; 247 two-byte characters fit one slot,
    // but another character would exceed the shared 512 bytes.
    let fit=def(&vec![MacroOp::Char(b'a');247]);let over=def(&vec![MacroOp::Char(b'a');248]);
    let p=review(&table,7,&table[7],&fit,c).unwrap();
    assert_eq!(p.summary().storage_after,511);
    assert_eq!(p.summary().request_payload_bytes,497);
    assert_eq!(review(&table,7,&table[7],&over,c).err(),Some(Error::TableCapacity));
    assert_eq!(storage_used(&table[..15],c),Err(Error::TableCount));
    assert_eq!(storage_used(&table,limits(16,15,512)),Err(Error::InvalidCapabilities));
}

#[test]
fn wire_payload_uses_actual_request_and_response_not_physical_frame_bytes(){
    let table=vec![empty(),empty()];
    let a=def(&[MacroOp::Tap(hid(HidKeyCode::A))]);
    let r=review(&table,1,&table[1],&a,limits(2,64,6)).unwrap();
    assert_eq!(r.summary().request_payload_bytes,6);
    assert_eq!(r.summary().largest_readback_payload_bytes,6);
    assert_eq!(review(&table,1,&table[1],&a,limits(2,64,5)).err(),Some(Error::PayloadCapacity));
    let old=vec![def(&vec![MacroOp::Char(b'a');20]),empty()];
    assert_eq!(review(&old,1,&old[1],&a,limits(2,64,20)).err(),Some(Error::PayloadCapacity));
}

#[test]
fn old_slot_exactness_and_full_ram_readback_no_other_slot_drift(){
    let a=def(&[MacroOp::Char(b'a')]);let b=def(&[MacroOp::Char(b'b')]);let c=def(&[MacroOp::Char(b'c')]);
    let table=vec![a.clone(),empty(),c.clone()];
    assert_eq!(review(&table,1,&a,&b,limits(3,64,64)).err(),Some(Error::StaleExpectedSlot));
    assert_eq!(review(&table,3,&a,&b,limits(3,64,64)).err(),Some(Error::MissingSlot));
    assert_eq!(review(&table,0,&a,&a,limits(3,64,64)).err(),Some(Error::Unchanged));
    let r=review(&table,1,&table[1],&b,limits(3,64,64)).unwrap();
    assert_eq!(r.matches_before(&table),Ok(()));
    assert_eq!(r.matches_predicted_ram(&[a.clone(),b.clone(),c.clone()]),Ok(()));
    assert_eq!(r.matches_predicted_ram(&[a.clone(),b.clone(),a.clone()]),Err(Error::ReadbackMismatch));
    assert_eq!(r.matches_predicted_ram(&[a,b]),Err(Error::ReadbackMismatch));
    assert_eq!(r.matches_predicted_ram(&table),Err(Error::ReadbackMismatch));
    // No match confers permission, including exact desired RAM after a failed persist.
    assert!(!r.summary().write_authorized);assert!(r.summary().holds.contains(&Hold::FirmwareFlashRecoveryUnqualified));
}

#[test]
fn balanced_press_release_is_locally_valid_but_firmware_write_stays_hold(){
    let ctrl=hid(HidKeyCode::LCtrl);let a=hid(HidKeyCode::A);
    let h=hold_codes_for(&[MacroOp::Press(ctrl),MacroOp::Tap(a),MacroOp::PauseForRelease,MacroOp::Release(ctrl)]);
    assert_eq!(h,vec![Hold::FirmwarePlaybackCancellationUnqualified,Hold::FirmwareFlashRecoveryUnqualified]);
    assert!(hold_codes_for(&[MacroOp::Press(ctrl),MacroOp::Press(ctrl),MacroOp::Release(ctrl)]).contains(&Hold::DuplicatePress));
    assert!(hold_codes_for(&[MacroOp::Release(ctrl)]).contains(&Hold::ReleaseWithoutPress));
    assert!(hold_codes_for(&[MacroOp::Press(ctrl)]).contains(&Hold::HeldActionAtEnd));
    assert!(hold_codes_for(&[MacroOp::Press(ctrl),MacroOp::Tap(ctrl),MacroOp::Release(ctrl)]).contains(&Hold::TapConflictsWithHold));
    assert!(hold_codes_for(&[MacroOp::Press(ctrl),MacroOp::Char(b'a'),MacroOp::Release(ctrl)]).contains(&Hold::TextDuringHold));
    assert!(hold_codes_for(&[MacroOp::PauseForRelease,MacroOp::PauseForRelease]).contains(&Hold::DuplicatePause));
    assert!(hold_codes_for(&[MacroOp::Char(255)]).contains(&Hold::UnsupportedCharacter));
    let chord=Action::KeyWithModifier(HidKeyCode::A,ModifierCombination::LCTRL);
    assert_eq!(hold_codes_for(&[MacroOp::Tap(chord)]).len(),2);
    assert!(hold_codes_for(&[MacroOp::Press(ctrl),MacroOp::Tap(chord),MacroOp::Release(ctrl)]).contains(&Hold::TapConflictsWithHold));
    assert!(hold_codes_for(&[MacroOp::Tap(Action::LayerToggle(1))]).contains(&Hold::UnsupportedAction));
}

#[test]
fn nested_cycle_unavailable_and_read_only_capability_are_explicit_holds(){
    let table=vec![empty(),def(&[MacroOp::Tap(Action::TriggerMacro(0))])];
    let next=def(&[MacroOp::Tap(Action::TriggerMacro(1))]);
    let mut c=limits(2,64,64);c.macros_writable=false;
    let r=review(&table,0,&table[0],&next,c).unwrap();
    assert!(r.summary().holds.contains(&Hold::NestedMacroCycle));
    assert!(r.summary().holds.contains(&Hold::NestedMacroUnsupported));
    assert!(r.summary().holds.contains(&Hold::FirmwareReadOnly));
    let next=def(&[MacroOp::Tap(Action::TriggerMacro(9))]);
    let r=review(&table,0,&table[0],&next,c).unwrap();
    assert!(r.summary().holds.contains(&Hold::NestedMacroUnavailable));
}
