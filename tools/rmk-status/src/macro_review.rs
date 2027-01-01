//! Exact pinned Rynk 0.4 macro preview only. No writer or confirmation token.
//! Macro contents may contain credentials: never log, persist, or export them.
//! Selected-slot typed data and prospective frame exist in ordinary private
//! process memory only; other slots are reduced to encoded-length counts.
use crate::behavior_review::{Binding,bounded_payload};
use rynk::{Client,rmk_types::{
    action::Action,keycode::{HidKeyCode,KeyCode},keyboard_macros::{Macro,MacroOp},
    modifier::ModifierCombination,protocol::rynk::{Cmd,DeviceCapabilities,ProtocolVersion,SetMacroRequest,LockStatus},
}};
use serde::Serialize;
use std::time::Duration;

const CAPTURE_TIMEOUT:Duration=Duration::from_secs(30);
const MAX_STEPS:usize=512; // local interactive scope, not firmware protocol allocation
const MAX_DELAY_TOTAL_MS:u32=300_000;
const WRITE_HOLD:&str="Pinned firmware clears the shared active macro queue on SetMacro; no atomic playback-idle and release-state proof is exposed. Preview only.";

fn locked(s:&LockStatus)->bool{s.locked&&!s.unlocking&&!s.key_positions.is_empty()&&usize::from(s.remaining_keys)==s.key_positions.len()}
/// Each firmware buffer slot has a u16 postcard varint length prefix,
/// including empty slots. This is the stored byte length, not the
/// list length prefix in the SetMacro payload.
fn slot_storage_bytes(n:usize)->Result<usize,String>{
    if n>usize::from(u16::MAX){return Err("Macro byte length exceeds u16 storage field".into())}
    Ok(n+if n<128{1}else if n<16384{2}else{3})
}
fn total_storage_bytes(lengths:&[usize])->Result<usize,String>{
    lengths.iter().try_fold(0usize,|sum,&n|sum.checked_add(slot_storage_bytes(n)?).ok_or("Shared macro byte count overflow".into()))
}
fn caps_valid(c:&DeviceCapabilities)->bool{c.storage_enabled&&c.macros_writable&&c.max_macros>0&&c.macro_space_size>0&&c.max_payload_size>0}

/// No Debug or Serialize: private captured selected macro. Other slot
/// contents cannot be retained by this object, only lengths.
pub struct MacroCapture{
    binding:Binding,protocol:ProtocolVersion,capabilities:DeviceCapabilities,lock:LockStatus,
    selected_index:u8,selected:Macro,lengths:Vec<usize>,
}
impl MacroCapture{
    pub fn from_verified_reads(binding:Binding,protocol:ProtocolVersion,capabilities:DeviceCapabilities,lock:LockStatus,
        selected_index:u8,selected:Macro,lengths:Vec<usize>)->Result<Self,String>{
        if !binding.valid()||protocol!=ProtocolVersion::CURRENT||!caps_valid(&capabilities)||!locked(&lock){
            return Err("Exact locked USB Rynk0.4 binding and writable allocated macro storage required".into())
        }
        if lengths.len()!=usize::from(capabilities.max_macros)||lengths.get(usize::from(selected_index)).copied()!=Some(selected.as_bytes().len()){
            return Err("Incomplete or inconsistent exact slot length capture".into())
        }
        if total_storage_bytes(&lengths)?>usize::from(capabilities.macro_space_size){
            return Err("Captured slot lengths exceed advertised shared storage; HOLD".into())
        }
        Ok(Self{binding,protocol,capabilities,lock,selected_index,selected,lengths})
    }
    /// Explicit selected-slot display, never generic status, debug or telemetry.
    pub fn selected_ops(&self)->impl Iterator<Item=MacroOp>+'_ {self.selected.ops()}
}
/// No Debug/Serialize to prevent accidental contents logging.
/// User explicitly chooses each operation; printable ASCII only in Char.
pub struct MacroDraft{pub ops:Vec<MacroOp>}

#[derive(Clone,Debug,Serialize,PartialEq,Eq)]
pub struct MacroReviewSummary{
    pub slot:u8,pub before_steps:usize,pub after_steps:usize,
    pub before_body_bytes:usize,pub after_body_bytes:usize,
    pub allocated_slots:u8,pub shared_used_before:usize,pub shared_used_after:usize,pub shared_capacity:usize,
    pub pending_payload_bytes:usize,pub after_delay_total_ms:u32,pub after_waits_for_key_release:bool,
    pub before_supported:bool,pub write_attempted:bool,pub write_authorized:bool,pub hold:&'static str,
}
/// Deliberately non-Serializable/non-Debug. Full typed selected before/after,
/// and planned in-memory wire frame; neither is part of generic receipt.
pub struct MacroProof{
    summary:MacroReviewSummary,binding:Binding,protocol:ProtocolVersion,caps:DeviceCapabilities,lock:LockStatus,
    slot_lengths:Vec<usize>,before:Macro,after:Macro,planned_frame:Vec<u8>,
}
impl MacroProof{
    pub fn summary(&self)->&MacroReviewSummary{&self.summary}
    /// Explicit local selected-slot review only. Never attach this to a
    /// generic result/status, export, remote agent transcript or log.
    pub fn before_ops(&self)->impl Iterator<Item=MacroOp>+'_ {self.before.ops()}
    pub fn after_ops(&self)->impl Iterator<Item=MacroOp>+'_ {self.after.ops()}
    /// In-memory check that the exact typed after value still encodes to
    /// the captured prospective bytes. Not a setter ticket.
    pub fn verifies_plan(&self)->bool{
        bounded_payload(Cmd::SetMacro,&SetMacroRequest{index:self.summary.slot,macro_ops:self.after.clone()},&self.caps)
            .is_ok_and(|(bytes,n)|bytes==self.planned_frame&&n==self.summary.pending_payload_bytes)
    }
    /// Exact selected contents and peer LENGTH allocation evidence only.
    /// Does not claim peer contents, playback state or write authorization.
    pub fn revalidate(&self,fresh:&MacroCapture)->bool{
        self.binding==fresh.binding&&self.protocol==fresh.protocol&&self.caps==fresh.capabilities&&self.lock==fresh.lock&&
        self.summary.slot==fresh.selected_index&&self.slot_lengths==fresh.lengths&&self.before.as_bytes()==fresh.selected.as_bytes()
    }
}
fn ordinary_hid(v:HidKeyCode)->bool{
    (HidKeyCode::A<=v&&v<=HidKeyCode::F24&&v!=HidKeyCode::KbPower)||v.is_modifier()
}
fn single_hid(a:Action)->Option<HidKeyCode>{match a{Action::Key(KeyCode::Hid(h)) if ordinary_hid(h)=>Some(h),_=>None}}
fn tap_parts(a:Action)->Option<(Option<HidKeyCode>,ModifierCombination)>{
    match a{
        Action::Key(KeyCode::Hid(h)) if ordinary_hid(h)=>Some((Some(h),h.to_hid_modifiers())),
        Action::Modifier(m) if m.into_bits()!=0=>Some((None,m)),
        Action::KeyWithModifier(h,m) if ordinary_hid(h)&&m.into_bits()!=0=>Some((Some(h),m|h.to_hid_modifiers())),
        _=>None,
    }
}
#[derive(Clone,Copy)]
struct OpFacts{delay_total_ms:u32,waits_for_release:bool}
fn check_ops(ops:&[MacroOp])->Result<OpFacts,String>{
    if ops.len()>MAX_STEPS{return Err("Too many macro steps for first interactive preview scope".into())}
    let mut held:Vec<HidKeyCode>=Vec::new();let mut delay=0u32;let mut paused=false;
    for (n,&op) in ops.iter().enumerate(){
        let refuse=|reason:&str|format!("Macro step {}: {reason}",n+1);
        match op{
            MacroOp::Tap(a)=>{
                let (key,mods)=tap_parts(a).ok_or_else(||refuse("unsupported tap action"))?;
                if held.iter().any(|h|Some(*h)==key||(h.to_hid_modifiers()&mods).into_bits()!=0){
                    return Err(refuse("tap overlaps a held key/modifier"))
                }
            }
            MacroOp::Press(a)=>{
                let key=single_hid(a).ok_or_else(||refuse("press requires one ordinary HID key/modifier"))?;
                if held.contains(&key){return Err(refuse("duplicate press without release"))}
                held.push(key);
            }
            MacroOp::Release(a)=>{
                let key=single_hid(a).ok_or_else(||refuse("release requires one ordinary HID key/modifier"))?;
                let i=held.iter().position(|h|*h==key).ok_or_else(||refuse("release without matching press"))?;
                held.swap_remove(i);
            }
            MacroOp::Delay(ms)=>{
                delay=delay.checked_add(u32::from(ms)).ok_or_else(||refuse("delay overflow"))?;
                if delay>MAX_DELAY_TOTAL_MS{return Err(refuse("total explicit delays exceed 300 seconds"))}
            }
            MacroOp::Char(c)=>{
                // Printable ASCII has a defined typed meaning. Controls use
                // explicit key Tap instead; never accidentally type unhandled
                // Unicode bytes or perturb held macro modifiers.
                if !(0x20..=0x7e).contains(&c){return Err(refuse("text must be printable ASCII; use explicit key steps for controls"))}
                if !held.is_empty(){return Err(refuse("text while macro keys are held is unsupported"))}
            }
            MacroOp::PauseForRelease=>{
                if paused{return Err(refuse("only one pause-for-release is supported"))}
                paused=true;
            }
        }
    }
    if !held.is_empty(){return Err("Macro ends with unreleased pressed keys; HOLD".into())}
    Ok(OpFacts{delay_total_ms:delay,waits_for_release:paused})
}
pub fn preview_macro(capture:&MacroCapture,expected:&Macro,draft:&MacroDraft)->Result<MacroProof,String>{
    if capture.selected.as_bytes()!=expected.as_bytes(){return Err("Selected old macro differs from the exact captured value; read again".into())}
    let facts=check_ops(&draft.ops)?;
    let next=Macro::from_slice(&draft.ops).map_err(|_|"Macro exceeds pinned host object capacity")?;
    if next.as_bytes()==capture.selected.as_bytes(){return Err("No exact macro change".into())}
    let old_bytes=capture.selected.as_bytes().len();let new_bytes=next.as_bytes().len();
    let used=total_storage_bytes(&capture.lengths)?;
    let after_used=used.checked_sub(slot_storage_bytes(old_bytes)?).and_then(|v|v.checked_add(slot_storage_bytes(new_bytes).ok()?))
        .ok_or("Macro shared storage arithmetic overflow")?;
    let capacity=usize::from(capture.capabilities.macro_space_size);
    if after_used>capacity{return Err("Proposed macro exceeds advertised shared byte storage".into())}
    let (frame,payload)=bounded_payload(Cmd::SetMacro,&SetMacroRequest{index:capture.selected_index,macro_ops:next.clone()},&capture.capabilities)?;
    let before_ops:Vec<_>=capture.selected.ops().collect();
    let summary=MacroReviewSummary{slot:capture.selected_index,before_steps:before_ops.len(),after_steps:draft.ops.len(),
        before_body_bytes:old_bytes,after_body_bytes:new_bytes,allocated_slots:capture.capabilities.max_macros,
        shared_used_before:used,shared_used_after:after_used,shared_capacity:capacity,pending_payload_bytes:payload,
        after_delay_total_ms:facts.delay_total_ms,after_waits_for_key_release:facts.waits_for_release,
        before_supported:check_ops(&before_ops).is_ok(),write_attempted:false,write_authorized:false,hold:WRITE_HOLD};
    Ok(MacroProof{summary,binding:capture.binding.clone(),protocol:capture.protocol,caps:capture.capabilities,
        lock:capture.lock.clone(),slot_lengths:capture.lengths.clone(),before:capture.selected.clone(),after:next,planned_frame:frame})
}
/// Native read-only adapter; not wired to IPC/GUI. Future owner must
/// authorize explicit selected slot and independent exact USB binding.
/// Current protocol exposes no aggregate usage endpoint, so other slots
/// must be decoded transiently, one at a time, solely to count bytes.
/// No output/debug/log/file/network serialization of private contents.
pub async fn capture_selected(client:&Client,binding:&Binding,slot:u8)->Result<MacroCapture,String>{
    tokio::time::timeout(CAPTURE_TIMEOUT,async{
        let protocol=client.get_version().await.map_err(|_|"Protocol read failed")?;
        let info=client.get_device_info().await.map_err(|_|"Device identity read failed")?;
        let c=client.get_capabilities().await.map_err(|_|"Macro allocation read failed")?;
        let lock=client.get_lock_status().await.map_err(|_|"Lock status read failed")?;
        if !binding.valid()||protocol!=ProtocolVersion::CURRENT||!caps_valid(&c)||!locked(&lock)||slot>=c.max_macros||
            info.vendor_id!=binding.vendor_id||info.product_id!=binding.product_id||
            info.product_name.as_str()!=binding.product||info.serial_number.as_str()!=binding.serial{
            return Err("Exact USB bound macro slot is unavailable".into())
        }
        let mut lengths=Vec::with_capacity(usize::from(c.max_macros));let mut selected=None;
        for i in 0..c.max_macros{
            let value=client.get_macro(i).await.map_err(|_|"Allocated macro length read failed")?;
            lengths.push(value.as_bytes().len());
            if i==slot{selected=Some(value);}
        }
        let selected=selected.ok_or("Selected macro read missing")?;
        // Repeat exact selected read to detect drift while counting; peers
        // are only length evidence. No claim of atomic all-slot contents.
        if client.get_macro(slot).await.map_err(|_|"Selected macro recheck failed")?.as_bytes()!=selected.as_bytes()||
            client.get_device_info().await.map_err(|_|"Identity recheck failed")?!=info||
            client.get_version().await.map_err(|_|"Version recheck failed")?!=protocol||
            client.get_capabilities().await.map_err(|_|"Allocation recheck failed")?!=c||
            client.get_lock_status().await.map_err(|_|"Lock recheck failed")?!=lock{
            return Err("Selected macro or owner evidence changed during capture; HOLD".into());
        }
        MacroCapture::from_verified_reads(binding.clone(),protocol,c,lock,slot,selected,lengths)
    }).await.map_err(|_|"Bounded macro capture timed out".to_string())?
}

#[cfg(test)]
mod tests{
    use super::*;
    fn binding()->Binding{Binding{product:"fixture".into(),serial:"rynk:synthetic".into(),vendor_id:0x4c4b,product_id:0x4643,
        socket:"/tmp/tmk/fixture.sock".into(),instance:"ab".repeat(16),generation:7,capture_id:9,transport:"usb".into()}}
    fn lock()->LockStatus{let mut s=LockStatus{locked:true,unlocking:false,remaining_keys:1,key_positions:Default::default()};s.key_positions.push((0,0)).unwrap();s}
    fn caps()->DeviceCapabilities{DeviceCapabilities{storage_enabled:true,macros_writable:true,max_macros:3,macro_space_size:512,max_payload_size:512,..Default::default()}}
    fn hid(v:HidKeyCode)->Action{Action::Key(KeyCode::Hid(v))}
    fn fixture(selected:Macro)->MacroCapture{MacroCapture::from_verified_reads(binding(),ProtocolVersion::CURRENT,caps(),lock(),1,
        selected.clone(),vec![0,selected.as_bytes().len(),16]).unwrap()}
    fn text(bytes:&[u8])->Vec<MacroOp>{bytes.iter().copied().map(MacroOp::Char).collect()}
    #[test]
    fn exact_selected_typed_review_and_no_generic_content(){
        let old=Macro::from_slice(&text(b"SYNTHETIC-OLD")).unwrap();let c=fixture(old.clone());
        let draft=MacroDraft{ops:text(b"SYNTHETIC-NEW")};
        let p=preview_macro(&c,&old,&draft).unwrap();let r=p.summary();
        assert!(p.verifies_plan());assert!(p.revalidate(&c));assert_eq!(r.slot,1);
        assert_eq!(p.before_ops().collect::<Vec<_>>(),text(b"SYNTHETIC-OLD"));
        assert_eq!(p.after_ops().collect::<Vec<_>>(),draft.ops);
        assert!(!r.write_authorized&&!r.write_attempted);assert!(r.hold.contains("queue"));
        let j=serde_json::to_string(r).unwrap();
        assert!(!j.contains("SYNTHETIC")&&!j.contains("Char")&&!j.contains("rynk:")&&!j.contains("frame")&&!j.contains("ops"));
        assert_eq!(c.selected_ops().count(),r.before_steps);
    }
    #[test]
    fn exact_shared_prefix_boundaries_and_empty_slots(){
        assert_eq!([0,1,127,128,16383,16384,65535].map(|n|slot_storage_bytes(n).unwrap()),
            [1,2,128,130,16385,16387,65538]);
        assert!(slot_storage_bytes(65536).is_err());
        let old=Macro::from_slice(&[MacroOp::Char(b'A');63]).unwrap(); // body 126 prefix 1
        let mut c=fixture(old.clone());let next=MacroDraft{ops:vec![MacroOp::Char(b'B');64]}; // body128 prefix2
        let p=preview_macro(&c,&old,&next).unwrap();assert_eq!(p.summary().before_body_bytes,126);assert_eq!(p.summary().after_body_bytes,128);
        assert_eq!(p.summary().shared_used_before,145);assert_eq!(p.summary().shared_used_after,148); // 1+127+17 and 1+130+17
        c.capabilities.macro_space_size=148;assert!(preview_macro(&c,&old,&next).is_ok());
        c.capabilities.macro_space_size=147;assert!(preview_macro(&c,&old,&next).is_err());
        c.capabilities.macro_space_size=512;c.capabilities.max_payload_size=(p.summary().pending_payload_bytes-1) as u16;
        assert!(preview_macro(&c,&old,&next).is_err());
        c.capabilities.max_payload_size=p.summary().pending_payload_bytes as u16;assert!(preview_macro(&c,&old,&next).is_ok());
    }
    #[test]
    fn balanced_press_release_and_one_pause(){
        let old=Macro::new();let c=fixture(old.clone());
        let draft=MacroDraft{ops:vec![MacroOp::Press(hid(HidKeyCode::LShift)),MacroOp::Tap(hid(HidKeyCode::A)),
            MacroOp::Delay(500),MacroOp::PauseForRelease,MacroOp::Release(hid(HidKeyCode::LShift)),MacroOp::Char(b'!')]};
        let p=preview_macro(&c,&old,&draft).unwrap();assert_eq!(p.summary().after_delay_total_ms,500);
        assert!(p.summary().after_waits_for_key_release);assert_eq!(p.summary().after_steps,6);
        assert!(p.verifies_plan());
    }
    #[test]
    fn reject_unbalanced_duplicate_overlap_special_and_text_while_held(){
        let old=Macro::new();let c=fixture(old.clone());let a=hid(HidKeyCode::A);let m=hid(HidKeyCode::LCtrl);
        let cases=vec![
            vec![MacroOp::Press(a)],vec![MacroOp::Release(a)],vec![MacroOp::Press(a),MacroOp::Press(a),MacroOp::Release(a)],
            vec![MacroOp::Press(a),MacroOp::Tap(a),MacroOp::Release(a)],
            vec![MacroOp::Press(m),MacroOp::Tap(Action::KeyWithModifier(HidKeyCode::C,ModifierCombination::LCTRL)),MacroOp::Release(m)],
            vec![MacroOp::Press(m),MacroOp::Char(b'x'),MacroOp::Release(m)],
            vec![MacroOp::Press(Action::Modifier(ModifierCombination::LCTRL))],
            vec![MacroOp::Tap(Action::TriggerMacro(0))],vec![MacroOp::Tap(Action::LayerToggle(1))],
            vec![MacroOp::Char(0)],vec![MacroOp::Char(0xc3)],vec![MacroOp::Char(b'\n')],
            vec![MacroOp::PauseForRelease,MacroOp::PauseForRelease],vec![MacroOp::Delay(65535);5],
            vec![MacroOp::Char(b'a');MAX_STEPS+1],
        ];
        for ops in cases{assert!(preview_macro(&c,&old,&MacroDraft{ops}).is_err());}
    }
    #[test]
    fn exact_selected_drift_binding_capacity_and_peer_lengths(){
        let old=Macro::from_slice(&[MacroOp::Char(b'A')]).unwrap();let c=fixture(old.clone());let draft=MacroDraft{ops:vec![MacroOp::Char(b'B')]};
        let proof=preview_macro(&c,&old,&draft).unwrap();
        let different=Macro::from_slice(&[MacroOp::Char(b'C')]).unwrap();
        // Same encoded byte length, different selected content.
        let mut fresh=fixture(different.clone());assert!(!proof.revalidate(&fresh));
        assert!(preview_macro(&c,&different,&draft).is_err());
        fresh=fixture(old.clone());fresh.lengths[2]+=1;assert!(!proof.revalidate(&fresh));
        fresh=fixture(old.clone());fresh.binding.generation+=1;assert!(!proof.revalidate(&fresh));
        fresh=fixture(old.clone());fresh.capabilities.macro_space_size-=1;assert!(!proof.revalidate(&fresh));
        assert!(preview_macro(&c,&old,&MacroDraft{ops:vec![MacroOp::Char(b'A')]}).is_err());
    }
    #[test]
    fn capture_rejects_missing_slots_wrong_index_locked_or_disabled(){
        let c=caps();let value=Macro::new();
        for lengths in [vec![0,0],vec![0,1,0],vec![0,0,600]]{
            assert!(MacroCapture::from_verified_reads(binding(),ProtocolVersion::CURRENT,c,lock(),1,value.clone(),lengths).is_err());
        }
        assert!(MacroCapture::from_verified_reads(binding(),ProtocolVersion::CURRENT,c,lock(),3,value.clone(),vec![0,0,0]).is_err());
        let mut b=binding();b.transport="ble".into();
        assert!(MacroCapture::from_verified_reads(b,ProtocolVersion::CURRENT,c,lock(),1,value.clone(),vec![0,0,0]).is_err());
        let mut l=lock();l.locked=false;
        assert!(MacroCapture::from_verified_reads(binding(),ProtocolVersion::CURRENT,c,l,1,value.clone(),vec![0,0,0]).is_err());
        let mut c=c;c.macros_writable=false;
        assert!(MacroCapture::from_verified_reads(binding(),ProtocolVersion::CURRENT,c,lock(),1,value,vec![0,0,0]).is_err());
    }
    #[test]
    fn legacy_unsafe_old_slot_display_no_automatic_repair_writer(){
        let old=Macro::from_slice(&[MacroOp::Press(hid(HidKeyCode::A))]).unwrap();let c=fixture(old.clone());
        let proof=preview_macro(&c,&old,&MacroDraft{ops:vec![]}).unwrap();
        assert!(!proof.summary().before_supported&&!proof.summary().write_authorized);
        assert_eq!(proof.summary().after_steps,0);assert!(proof.verifies_plan());
    }
}
