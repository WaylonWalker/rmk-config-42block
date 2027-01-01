//! Source-only, pure Rynk 0.4 Morse/tap-dance and sticky-slot review.
//! Uses the pinned protocol's real types and encoder, no transport or writes.
//! A review is NOT write authorization, physical qualification or persistence.
use rynk::rmk_types::{
    action::{Action,EncoderAction,KeyAction},
    combo::Combo,fork::{Fork,StateBits},
    constants::{MORSE_SIZE,KEY_GROUP_ITEMS,COMBO_SIZE},
    key_group::{BuiltinKeyGroup,KeyGroup,KeyGroupItem,key_group_fits},
    key_position::KeyPos,keycode::{HidKeyCode,KeyCode},
    morse::{Morse,MorseMode,MorsePattern,MorseProfile},
    sticky::{StickyProfile,StickyReleaseConditions,StickyOnKeyReleaseMode,STICKY_PROFILE_DEFAULT},
    protocol::rynk::{Cmd,DeviceCapabilities,LockStatus,ProtocolVersion,RynkHeader,
        SetMorseRequest,SetStickyProfileRequest,SetForkRequest,RYNK_HEADER_SIZE,encode_frame,max_wire_size},
};
use serde::{Serialize,Deserialize};
use std::collections::BTreeSet;

const MAX_KEYS:usize=8192; // local resource/review bound, not a protocol claim
const MAX_TIMING:u16=8191;

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub product:String,pub serial:String,pub vendor_id:u16,pub product_id:u16,
    pub socket:String,pub instance:String,pub generation:u64,pub capture_id:u64,
    pub transport:String,
}
impl Binding {
    pub(crate) fn valid(&self)->bool {
        self.transport=="usb" && self.vendor_id==0x4c4b && self.product_id==0x4643 &&
        !self.product.trim().is_empty() && self.product.len()<=128 && !self.product.chars().any(char::is_control) &&
        self.serial.strip_prefix("rynk:").is_some_and(|s|!s.is_empty()&&s.len()<=27&&!s.eq_ignore_ascii_case("rmk")&&s.bytes().all(|c|c.is_ascii_graphic())) &&
        self.socket.starts_with('/') && self.socket.len()<=4096 && !self.socket.chars().any(char::is_control) &&
        self.instance.len()==32 && self.instance.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase()) &&
        self.instance.bytes().any(|b|b!=b'0') && self.generation>0 && self.capture_id>0
    }
}

/// Independently captured exact typed data. Dense keymap ordering is
/// layer/row/column; encoder ordering is layer/index. All allocated behavior
/// slots and trigger/override tables must have been read (no display-only or
/// partial-page substitution). Macro content is neither needed nor included.
#[derive(Clone)]
pub struct Snapshot {
    pub binding:Binding,pub protocol:ProtocolVersion,pub capabilities:DeviceCapabilities,pub lock:LockStatus,
    pub physical:Vec<KeyPos>,pub keymap:Vec<KeyAction>,pub encoders:Vec<EncoderAction>,
    pub combos:Vec<Combo>,pub forks:Vec<Fork>,pub morses:Vec<Morse>,
    pub sticky_profiles:Vec<StickyProfile>,pub default_sticky:StickyProfile,pub pool_used:u16,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Step{Tap,Hold}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternDraft{pub steps:Vec<Step>,pub action:Action}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimingDraft {
    pub unilateral_tap:Option<bool>,pub enable_flow_tap:Option<bool>,pub mode:Option<MorseMode>,
    pub hold_timeout_ms:Option<u16>,pub gap_timeout_ms:Option<u16>,pub quick_tap_timeout_ms:Option<u16>,
}
impl TimingDraft {
    fn checked(self)->Result<MorseProfile,String>{
        // Upstream typed setters clamp oversize values; do not silently
        // clamp, or conflate inherited hold/gap (None) with explicit zero.
        if self.hold_timeout_ms.is_some_and(|v|v==0||v>MAX_TIMING)||
           self.gap_timeout_ms.is_some_and(|v|v==0||v>MAX_TIMING)||
           self.quick_tap_timeout_ms.is_some_and(|v|v>MAX_TIMING) {
            return Err("Morse timings must be inherited or 1–8191 ms; only quick tap allows explicit zero".into());
        }
        Ok(MorseProfile::new(self.unilateral_tap,self.mode,self.hold_timeout_ms,self.gap_timeout_ms)
            .with_enable_flow_tap(self.enable_flow_tap).with_quick_tap_timeout_ms(self.quick_tap_timeout_ms))
    }
    fn from_profile(p:MorseProfile)->Result<Self,String>{
        let value=Self{unilateral_tap:p.unilateral_tap(),enable_flow_tap:p.enable_flow_tap(),mode:p.mode(),
            hold_timeout_ms:p.hold_timeout_ms(),gap_timeout_ms:p.gap_timeout_ms(),quick_tap_timeout_ms:p.quick_tap_timeout_ms()};
        // Named JSON loses reserved/ambiguous bits. Reject old packed bits
        // that would not round-trip, even though the host can decode them.
        if u64::from(value.checked()?)!=u64::from(p) {
            return Err("Morse profile has reserved or noncanonical packed bits; HOLD".into());
        }
        Ok(value)
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MorseDraft{pub timing:TimingDraft,pub patterns:Vec<PatternDraft>}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StickyDraft{
    pub release_on:StickyReleaseConditions,pub builtin:BuiltinKeyGroup,
    pub custom:Vec<KeyGroupItem>,pub wait_timeout_ms:u16,pub hold_timeout_ms:u16,
}

fn steps_to_pattern(steps:&[Step])->Result<MorsePattern,String>{
    if steps.is_empty()||steps.len()>15{return Err("Morse patterns require 1–15 tap/hold steps".into())}
    let mut p=1u16;
    for step in steps{p=(p<<1)|if *step==Step::Hold{1}else{0};}
    Ok(MorsePattern::from_u16(p))
}
pub fn pattern_steps(p:MorsePattern)->Result<Vec<Step>,String>{
    let raw=p.to_u16();
    if raw<=1{return Err("Empty/invalid Morse pattern mapping; HOLD".into())}
    let n=p.pattern_length();
    Ok((0..n).rev().map(|shift|if (raw>>shift)&1==1{Step::Hold}else{Step::Tap}).collect())
}

fn ordinary_hid(h:HidKeyCode)->bool{
    (HidKeyCode::A<=h&&h<=HidKeyCode::F24&&h!=HidKeyCode::KbPower)||h.is_modifier()
}
fn action_check(action:Action,c:&DeviceCapabilities)->Result<(),String>{
    // A deliberately conservative first action subset, not the entire RMK
    // catalog. In-range references are not proof of routes or macro contents.
    let allowed=match action{
        Action::Key(KeyCode::Hid(h))=>ordinary_hid(h),
        Action::Modifier(m)=>m.into_bits()!=0,
        Action::KeyWithModifier(h,m)=>ordinary_hid(h)&&m.into_bits()!=0,
        Action::LayerOn(i)|Action::LayerOff(i)|Action::LayerToggle(i)|Action::LayerToggleOnly(i)=>i<c.num_layers,
        Action::LayerOnWithModifier(i,m)=>i<c.num_layers&&m.into_bits()!=0,
        Action::TriggerMacro(i)=>i<c.max_macros&&c.macro_space_size>0,
        _=>false, // boot/reset/user/system/persistent layer/light/etc remain HOLD
    };
    if allowed{Ok(())}else{Err("Unsupported/protected action or out-of-range layer/macro reference; HOLD".into())}
}
fn morse_validate(value:&Morse,c:&DeviceCapabilities)->Result<(),String>{
    TimingDraft::from_profile(value.profile)?;
    if value.actions.len()>usize::from(c.max_patterns_per_key)||value.actions.len()>MORSE_SIZE {
        return Err("Morse pattern count exceeds device allocation".into());
    }
    for (p,a) in value.actions.iter(){pattern_steps(*p)?;action_check(*a,c)?;}
    Ok(())
}
fn make_morse(d:&MorseDraft,c:&DeviceCapabilities)->Result<Morse,String>{
    if d.patterns.len()>usize::from(c.max_patterns_per_key)||d.patterns.len()>MORSE_SIZE{
        return Err("Morse pattern count exceeds device allocation".into());
    }
    let mut v=Morse{profile:d.timing.checked()?,..Morse::default()};
    let mut seen=BTreeSet::new();
    for p in &d.patterns{
        let pattern=steps_to_pattern(&p.steps)?;
        if !seen.insert(pattern.to_u16()){return Err("Duplicate Morse pattern; HOLD".into())}
        action_check(p.action,c)?;
        v.actions.insert(pattern,p.action).map_err(|_|"Morse capacity exceeded")?;
    }
    morse_validate(&v,c)?;Ok(v)
}
fn group_validate(group:&KeyGroup,s:&Snapshot)->Result<(),String>{
    if group.builtin.into_bits()&!0x01ff!=0{return Err("Unknown built-in key group bits; HOLD".into())}
    if group.keys.len()>usize::from(s.capabilities.max_key_group_items)||group.keys.len()>KEY_GROUP_ITEMS{
        return Err("Custom ignore group exceeds device allocation".into());
    }
    for (i,key) in group.keys.iter().enumerate(){
        if group.keys[..i].contains(key){return Err("Duplicate custom ignore item; HOLD".into())}
        match *key{
            KeyGroupItem::Action(a)=>action_check(a,&s.capabilities)?,
            KeyGroupItem::Pos(p) if s.physical.contains(&p)=>{},
            KeyGroupItem::Pos(_)=>return Err("Ignore coordinate is not a captured physical key".into()),
        }
    }
    Ok(())
}
fn sticky_validate(v:&StickyProfile,s:&Snapshot)->Result<(),String>{
    group_validate(&v.ignore,s)?;
    if v.release_on.key==StickyOnKeyReleaseMode::None&&!v.release_on.layer_change&&v.wait_timeout_ms==0{
        // Hold timeout is a different check; it cannot guarantee release
        // of a waiting sticky key. A fully latched configuration is HOLD.
        return Err("No automatic sticky waiting release condition; HOLD".into());
    }
    Ok(())
}
fn make_sticky(d:&StickyDraft,s:&Snapshot)->Result<StickyProfile,String>{
    if d.custom.len()>usize::from(s.capabilities.max_key_group_items)||d.custom.len()>KEY_GROUP_ITEMS{
        return Err("Custom ignore group exceeds device allocation".into());
    }
    let mut ignore=KeyGroup::from_builtin(d.builtin);
    for key in &d.custom{ignore.keys.push(*key).map_err(|_|"Custom ignore capacity exceeded")?;}
    let v=StickyProfile{release_on:d.release_on,ignore,wait_timeout_ms:d.wait_timeout_ms,hold_timeout_ms:d.hold_timeout_ms};
    sticky_validate(&v,s)?;Ok(v)
}
fn frame<T:Serialize>(cmd:Cmd,value:&T)->Result<Vec<u8>,String>{
    // Actual pinned postcard/COBS codec used purely in memory. Dummy
    // sequence zero and request header; no transport/client calls.
    // The allocated host driver negotiates a u16 max_payload_size with
    // each device. The firmware-default RYNK_MAX_PAYLOAD_SIZE is not the
    // allocated host ceiling; grow only local scratch up to the u16 limit.
    let max=max_wire_size(RYNK_HEADER_SIZE+usize::from(u16::MAX));
    let mut capacity=64usize.min(max);
    loop {
        let mut buf=vec![0;capacity];
        if let Ok(n)=encode_frame(&mut buf,RynkHeader{cmd,seq:0},value){
            buf.truncate(n);
            if payload_len(&buf)?>usize::from(u16::MAX){return Err("Pinned payload exceeds negotiated field width".into())}
            return Ok(buf)
        }
        if capacity==max{return Err("Pinned encoder rejected bounded value".into())}
        capacity=(capacity*2).min(max);
    }
}
fn payload_len(encoded:&[u8])->Result<usize,String>{
    // Count the logical COBS bytes without exposing any data or relying on
    // framed byte length as if it were the negotiated postcard payload.
    if encoded.last()!=Some(&0)||encoded.len()<2{return Err("Invalid pinned frame delimiter".into())}
    let bytes=&encoded[..encoded.len()-1];let mut i=0;let mut n=0usize;
    while i<bytes.len(){
        let code=usize::from(bytes[i]);
        if code==0||i.checked_add(code).is_none_or(|end|end>bytes.len()){return Err("Invalid pinned COBS frame".into())}
        if bytes[i+1..i+code].contains(&0){return Err("Invalid pinned COBS interior byte".into())}
        n+=code-1;i+=code;
        if code!=255&&i<bytes.len(){n+=1;}
    }
    n.checked_sub(RYNK_HEADER_SIZE).ok_or_else(||"Invalid pinned header length".into())
}
pub(crate) fn bounded_payload<T:Serialize>(cmd:Cmd,value:&T,c:&DeviceCapabilities)->Result<(Vec<u8>,usize),String>{
    let raw=frame(cmd,value)?;let len=payload_len(&raw)?;
    if len>usize::from(c.max_payload_size){return Err("Single-slot request exceeds negotiated payload capacity".into())}
    Ok((raw,len))
}
fn rows<T:Serialize>(values:&[T])->Result<Vec<Vec<u8>>,String>{
    values.iter().map(|v|frame(Cmd::GetVersion,v)).collect()
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
pub enum Slot{Morse(u8),Sticky(u8),Fork(u8)}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
#[serde(tag="site",rename_all="snake_case")]
pub enum Site{
    Key{layer:u8,row:u8,col:u8},
    ComboTrigger{slot:u8,index:u8},ComboOutput{slot:u8},
    ForkTrigger{slot:u8},ForkPositive{slot:u8},ForkNegative{slot:u8},
    EncoderClockwise{layer:u8,index:u8},EncoderCounterClockwise{layer:u8,index:u8},
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
pub struct Reference{pub site:Site,pub configured_index:u8,pub default_fallback:bool}

impl Snapshot{
    fn validate(&self)->Result<(),String>{
        let c=&self.capabilities;
        if !self.binding.valid()||self.protocol!=ProtocolVersion::CURRENT||!c.storage_enabled{
            return Err("Fresh exact USB Rynk0.4 binding and writable storage required for review".into());
        }
        let count=usize::from(c.num_layers)*usize::from(c.num_rows)*usize::from(c.num_cols);
        if count==0||count>MAX_KEYS||count+usize::from(c.num_layers)*usize::from(c.num_encoders)>MAX_KEYS||self.keymap.len()!=count||
           self.encoders.len()!=usize::from(c.num_layers)*usize::from(c.num_encoders)||
           self.combos.len()!=usize::from(c.max_combos)||self.forks.len()!=usize::from(c.max_forks)||
           self.morses.len()!=usize::from(c.max_morses)||self.sticky_profiles.len()!=usize::from(c.max_sticky_profiles)||
           c.max_payload_size==0{
            return Err("Incomplete or unsupported allocated behavior/keymap snapshot; HOLD".into());
        }
        if usize::from(c.max_patterns_per_key)>MORSE_SIZE||usize::from(c.max_key_group_items)>KEY_GROUP_ITEMS||usize::from(c.max_combo_keys)>COMBO_SIZE{
            return Err("Device allocation exceeds pinned host item ceilings; HOLD".into());
        }
        if !self.lock.locked||self.lock.unlocking||self.lock.key_positions.is_empty()||
            usize::from(self.lock.remaining_keys)!=self.lock.key_positions.len(){
            return Err("Fresh locked, non-unlocking physical challenge required".into());
        }
        let matrix:BTreeSet<_>=self.physical.iter().map(|p|(p.row,p.col)).collect();
        let challenge:BTreeSet<_>=self.lock.key_positions.iter().copied().collect();
        if matrix.is_empty()||matrix.len()!=self.physical.len()||
            matrix.iter().any(|(r,col)|*r>=c.num_rows||*col>=c.num_cols)||
            challenge.len()!=self.lock.key_positions.len()||!challenge.is_subset(&matrix){
            return Err("Physical layout/challenge is missing or ambiguous".into());
        }
        if self.combos.iter().any(|combo|combo.actions.len()>usize::from(c.max_combo_keys)||combo.layer.is_some_and(|l|l>=c.num_layers)){
            return Err("Combo snapshot outside its allocation; HOLD".into());
        }
        let sticky_items=self.sticky_profiles.iter().chain(std::iter::once(&self.default_sticky))
            .map(|p|p.ignore.keys.len()).sum::<usize>();
        if self.sticky_profiles.iter().chain(std::iter::once(&self.default_sticky))
            .any(|p|p.ignore.keys.len()>usize::from(c.max_key_group_items))||
            sticky_items>usize::from(self.pool_used)||self.pool_used>c.key_group_pool_size{
            return Err("Inconsistent shared key group pool evidence; HOLD".into());
        }
        for (site,action) in self.actions() {
            if let KeyAction::Morse(i)=action && i>=c.max_morses{
                return Err("Out-of-range Morse reference in captured inputs; HOLD".into());
            }
            if let Site::Key{row,col,..}=site && !matrix.contains(&(row,col)) &&
                matches!(action,KeyAction::Morse(_)|KeyAction::Sticky(..)){
                return Err("Behavior reference in a nonphysical captured matrix cell; HOLD".into());
            }
        }
        Ok(())
    }
    fn actions(&self)->Vec<(Site,KeyAction)>{
        let c=&self.capabilities;let mut out=Vec::new();
        for (n,&a) in self.keymap.iter().enumerate(){
            let cells=usize::from(c.num_rows)*usize::from(c.num_cols);
            out.push((Site::Key{layer:(n/cells) as u8,row:((n%cells)/usize::from(c.num_cols))as u8,col:(n%usize::from(c.num_cols))as u8},a));
        }
        for (n,a) in self.encoders.iter().enumerate(){
            let layer=(n/usize::from(c.num_encoders))as u8;
            let index=(n%usize::from(c.num_encoders))as u8;
            out.push((Site::EncoderClockwise{layer,index},a.clockwise));out.push((Site::EncoderCounterClockwise{layer,index},a.counter_clockwise));
        }
        for (n,combo) in self.combos.iter().enumerate(){
            let slot=n as u8;
            for (i,&a) in combo.actions.iter().enumerate(){out.push((Site::ComboTrigger{slot,index:i as u8},a));}
            out.push((Site::ComboOutput{slot},combo.output));
        }
        for (n,fork) in self.forks.iter().enumerate(){
            let slot=n as u8;
            out.push((Site::ForkTrigger{slot},fork.trigger));out.push((Site::ForkPositive{slot},fork.positive_output));out.push((Site::ForkNegative{slot},fork.negative_output));
        }
        out
    }
    fn references(&self,slot:Slot)->Vec<Reference>{
        self.actions().into_iter().filter_map(|(site,action)|match(slot,action){
            (Slot::Morse(i),KeyAction::Morse(index)) if i==index=>Some(Reference{site,configured_index:index,default_fallback:false}),
            (Slot::Sticky(i),KeyAction::Sticky(_,index)) if i!=STICKY_PROFILE_DEFAULT&&i==index=>Some(Reference{site,configured_index:index,default_fallback:false}),
            (Slot::Sticky(STICKY_PROFILE_DEFAULT),KeyAction::Sticky(_,index)) if index>=self.capabilities.max_sticky_profiles=>
                Some(Reference{site,configured_index:index,default_fallback:true}),
            _=>None,
        }).collect()
    }
    fn sticky(&self,index:u8)->Result<&StickyProfile,String>{
        if index==STICKY_PROFILE_DEFAULT{Ok(&self.default_sticky)}
        else{self.sticky_profiles.get(usize::from(index)).ok_or("Sticky slot is not allocated".into())}
    }
    fn evidence(&self)->Result<Evidence,String>{
        self.validate()?;
        // Typed byte equality rather than KeyAction::PartialEq, which
        // intentionally ignores tap-hold and sticky profile indexes.
        Ok(Evidence{binding:self.binding.clone(),caps:frame(Cmd::GetVersion,&self.capabilities)?,
            lock:frame(Cmd::GetVersion,&self.lock)?,physical:rows(&self.physical)?,
            keymap:rows(&self.keymap)?,encoders:rows(&self.encoders)?,combos:rows(&self.combos)?,
            forks:rows(&self.forks)?,morses:rows(&self.morses)?,sticky:rows(&self.sticky_profiles)?,
            default_sticky:frame(Cmd::GetVersion,&self.default_sticky)?,pool_used:self.pool_used})
    }
}
#[derive(Clone,PartialEq,Eq)]
struct Evidence{
    binding:Binding,caps:Vec<u8>,lock:Vec<u8>,physical:Vec<Vec<u8>>,keymap:Vec<Vec<u8>>,encoders:Vec<Vec<u8>>,
    combos:Vec<Vec<u8>>,forks:Vec<Vec<u8>>,morses:Vec<Vec<u8>>,sticky:Vec<Vec<u8>>,default_sticky:Vec<u8>,pool_used:u16,
}

#[derive(Clone,Debug,Serialize)]
#[serde(tag="kind",content="value",rename_all="snake_case")]
pub enum BehaviorValue { Morse(Morse),Sticky(StickyProfile),Fork(Fork) }
#[derive(Clone,Debug,Serialize)]
pub struct Review{
    pub binding:Binding,pub slot:Slot,pub before:BehaviorValue,pub after:BehaviorValue,pub references:Vec<Reference>,
    pub warnings:Vec<String>,pub holds:Vec<String>,pub request_payload_bytes:usize,
    pub pool_before:Option<u16>,pub pool_after:Option<u16>,
    pub write_attempted:bool,pub write_authorized:bool,
}
pub struct Proof{ review:Review,before:Evidence,after:Evidence }
impl Proof{
    pub fn review(&self)->&Review{&self.review}
    /// Pure comparison, not a setter ticket. Complete future owner-side
    /// generation/capture/physical confirmation and one-write transaction
    /// must independently bind this precondition.
    pub fn revalidate(&self,fresh:&Snapshot)->Result<(),String>{
        if !self.review.holds.is_empty(){return Err("Review has unresolved HOLD conditions".into())}
        if !fresh.evidence().as_ref().is_ok_and(|value|value==&self.before){return Err("Captured behavior/reference evidence changed; HOLD".into())}
        Ok(())
    }
    /// Pure comparison of a supplied observation to the predicted typed
    /// state. This does not establish real transport, write, persistence
    /// or relock; it cannot consume or authorize a user confirmation.
    pub fn compare_readback(&self,fresh:&Snapshot)->Result<(),String>{
        if !self.review.holds.is_empty(){return Err("Review has unresolved HOLD conditions".into())}
        if !fresh.evidence().as_ref().is_ok_and(|value|value==&self.after){return Err("Observed typed behavior or unrelated evidence disagrees with prediction; HOLD".into())}
        Ok(())
    }
}
fn review_notes(s:&Snapshot,slot:Slot)->(Vec<Reference>,Vec<String>,Vec<String>){
    let references=s.references(slot);let mut warnings=vec![];let mut holds=vec![];
    if references.iter().any(|r|match r.site{Site::Key{row,col,..}=>s.lock.key_positions.contains(&(row,col)),_=>false}){
        holds.push("A physical unlock-challenge key references this slot; HOLD".into());
    }
    if references.iter().any(|r|!matches!(r.site,Site::Key{..})){
        holds.push("A combo, fork or encoder references this slot; independent indirect-impact review required".into());
    }
    if let Slot::Sticky(i)=slot {
        if s.actions().iter().any(|(_,action)|match *action{
            KeyAction::Sticky(a,index) if (i==STICKY_PROFILE_DEFAULT&&index>=s.capabilities.max_sticky_profiles)||(i!=STICKY_PROFILE_DEFAULT&&i==index)=>action_check(a,&s.capabilities).is_err(),
            _=>false}){holds.push("Sticky slot controls a protected or unsupported source action; HOLD".into());}
    }
    if references.is_empty(){warnings.push("No direct captured inputs reference this allocated slot".into());}
    if slot==Slot::Sticky(STICKY_PROFILE_DEFAULT){
        warnings.push("Default sticky profile affects every captured reference falling back to slot 255, including other unallocated indices".into());
    }
    (references,warnings,holds)
}
fn morse_notes(v:&Morse,warnings:&mut Vec<String>){
    if v.actions.is_empty(){warnings.push("Empty Morse slot has no configured pattern actions".into());}
    if v.actions.iter().any(|(a,_)|v.actions.iter().any(|(b,_)|a!=b&&b.starts_with(*a))){
        warnings.push("One pattern is a prefix of another; the shorter action can wait for the gap".into());
    }
    if v.actions.iter().any(|(_,a)|matches!(a,Action::TriggerMacro(_))){
        warnings.push("Macro reference is allocated; macro contents are not read or validated".into());
    }
}
pub fn review_morse(s:&Snapshot,index:u8,expected:&Morse,draft:&MorseDraft)->Result<Proof,String>{
    let before=s.evidence()?;
    let old=s.morses.get(usize::from(index)).ok_or("Morse slot is not allocated")?;
    morse_validate(old,&s.capabilities)?;
    let old_request=SetMorseRequest{index,config:old.clone()};
    let expected_request=SetMorseRequest{index,config:expected.clone()};
    if frame(Cmd::SetMorse,&old_request)?!=frame(Cmd::SetMorse,&expected_request)?{
        return Err("Expected old Morse slot does not match exact captured bytes".into());
    }
    let next=make_morse(draft,&s.capabilities)?;
    let (request,size)=bounded_payload(Cmd::SetMorse,&SetMorseRequest{index,config:next.clone()},&s.capabilities)?;
    if request==frame(Cmd::SetMorse,&old_request)?{return Err("No exact Morse change".into())}
    let slot=Slot::Morse(index);
    let (references,mut warnings,mut holds)=review_notes(s,slot);morse_notes(&next,&mut warnings);
    if old.actions.iter().chain(next.actions.iter()).any(|(_,a)|matches!(a,Action::LayerOn(_)|Action::LayerOff(_)|Action::LayerToggle(_)|Action::LayerToggleOnly(_)|Action::LayerOnWithModifier(..))){
        holds.push("Morse layer transitions require independent reachability/recovery review".into());
    }
    let mut after=before.clone();after.morses[usize::from(index)]=frame(Cmd::GetVersion,&next)?;
    Ok(Proof{before,after,review:Review{binding:s.binding.clone(),slot,before:BehaviorValue::Morse(old.clone()),after:BehaviorValue::Morse(next),
        references,warnings,holds,request_payload_bytes:size,pool_before:None,pool_after:None,write_attempted:false,write_authorized:false}})
}
pub fn review_sticky(s:&Snapshot,index:u8,expected:&StickyProfile,draft:&StickyDraft)->Result<Proof,String>{
    let before=s.evidence()?;
    let old=s.sticky(index)?;
    sticky_validate(old,s)?;
    let old_request=SetStickyProfileRequest{index,config:old.clone()};
    let expected_request=SetStickyProfileRequest{index,config:expected.clone()};
    if frame(Cmd::SetStickyProfile,&old_request)?!=frame(Cmd::SetStickyProfile,&expected_request)?{
        return Err("Expected old sticky profile does not match exact captured bytes".into());
    }
    let next=make_sticky(draft,s)?;
    let c=&s.capabilities;
    if usize::from(s.pool_used)<old.ignore.keys.len()||
        !key_group_fits(c.key_group_pool_size,c.max_key_group_items,s.pool_used,&old.ignore,&next.ignore){
        return Err("Sticky ignore group would exceed exact shared key pool allocation".into());
    }
    let next_pool=usize::from(s.pool_used)-old.ignore.keys.len()+next.ignore.keys.len();
    let next_pool=u16::try_from(next_pool).map_err(|_|"Shared key group pool overflow")?;
    let (request,size)=bounded_payload(Cmd::SetStickyProfile,&SetStickyProfileRequest{index,config:next.clone()},c)?;
    if request==frame(Cmd::SetStickyProfile,&old_request)?{return Err("No exact sticky change".into())}
    let slot=Slot::Sticky(index);let (references,mut warnings,holds)=review_notes(s,slot);
    if next.ignore.keys.iter().any(|i|matches!(i,KeyGroupItem::Action(Action::TriggerMacro(_)))){
        warnings.push("Ignore references allocated macro slot only; macro contents are not read".into());
    }
    let mut after=before.clone();let value=frame(Cmd::GetVersion,&next)?;
    if index==STICKY_PROFILE_DEFAULT{after.default_sticky=value;}else{after.sticky[usize::from(index)]=value;}
    after.pool_used=next_pool;
    Ok(Proof{before,after,review:Review{binding:s.binding.clone(),slot,before:BehaviorValue::Sticky(old.clone()),after:BehaviorValue::Sticky(next),
        references,warnings,holds,request_payload_bytes:size,pool_before:Some(s.pool_used),pool_after:Some(next_pool),write_attempted:false,write_authorized:false}})
}


/// Typed fork conditions follow pinned resolve_fork: at least one match_any
/// bit and no match_none bit, in the source layer recorded on press.
fn fork_mask(layers:u32,count:u8)->Result<u32,String>{
    if count==0||count>32{return Err("Fork layer mask cannot prove this allocation".into())}
    let allowed=if count==32{u32::MAX}else{(1u32<<count)-1};
    if layers==u32::MAX{return Ok(allowed)}
    if layers==0||layers&!allowed!=0{return Err("Fork mask contains unallocated layers or no layer".into())}
    Ok(layers)
}
fn ordinary_fork_trigger(v:KeyAction)->bool{
    matches!(v,KeyAction::Single(Action::Key(KeyCode::Hid(h))) if ordinary_hid(h)&&!h.is_modifier())
}
fn ordinary_fork_output(v:KeyAction,c:&DeviceCapabilities)->bool{
    matches!(v,KeyAction::Single(a) if action_check(a,c).is_ok() && matches!(a,Action::Key(_)|Action::KeyWithModifier(..)))
}
fn same_fork(a:&Fork,b:&Fork)->Result<bool,String>{Ok(frame(Cmd::GetVersion,a)?==frame(Cmd::GetVersion,b)?)}
fn fork_empty(f:&Fork)->Result<bool,String>{same_fork(f,&Fork::empty())}
fn fork_value(f:&Fork,c:&DeviceCapabilities)->Result<(),String>{
    if fork_empty(f)?{return Ok(())}
    fork_mask(f.layers,c.num_layers)?;
    if !ordinary_fork_trigger(f.trigger)||!ordinary_fork_output(f.positive_output,c)||
        (f.negative_output!=KeyAction::Transparent&&!ordinary_fork_output(f.negative_output,c)){
        return Err("Initial fork policy requires ordinary HID trigger/output and optional transparent negative branch".into())
    }
    if f.match_any==StateBits::default()||((f.match_any&f.match_none)!=StateBits::default()){
        return Err("Fork requires non-empty match-any and disjoint match-none bits".into())
    }
    if (f.match_any.leds.into_bits()|f.match_none.leds.into_bits())&!0x1f!=0{
        return Err("Reserved LED condition bits; HOLD".into())
    }
    if (f.kept_modifiers&!f.match_any.modifiers).into_bits()!=0{
        return Err("Kept modifiers must be a subset of match-any modifiers".into())
    }
    Ok(())
}
/// Pure preview for one allocated fork slot, existing actual values and
/// proposed replacement. No chain/display inference or geometry implication.
pub fn review_fork(s:&Snapshot,index:u8,expected:&Fork,next:&Fork)->Result<Proof,String>{
    let before=s.evidence()?;
    let c=&s.capabilities;
    let old=s.forks.get(usize::from(index)).ok_or("Fork slot is not allocated")?;
    if !same_fork(old,expected)?{return Err("Expected old fork slot differs from exact captured bytes".into())}
    fork_value(old,c)?;fork_value(next,c)?;
    let old_r=SetForkRequest{index,config:*old};
    let new_r=SetForkRequest{index,config:*next};
    let (request,size)=bounded_payload(Cmd::SetFork,&new_r,c)?;
    if request==frame(Cmd::SetFork,&old_r)?{return Err("No exact fork change".into())}
    let mut references=Vec::new();let mut warnings=Vec::new();let mut holds=Vec::new();
    let physical:BTreeSet<_>=s.physical.iter().map(|p|(p.row,p.col)).collect();
    for candidate in [old,next]{
        if fork_empty(candidate)?{continue}
        let mask=fork_mask(candidate.layers,c.num_layers)?;
        if candidate.bindable{holds.push("Chained fork requires independent order/reachability proof; HOLD".into())}
        if (candidate.match_any.mouse|candidate.match_none.mouse).into_bits()!=0{
            holds.push("Mouse-button conditions require independent runtime activation/release qualification; HOLD".into())
        }
        for (site,action) in s.actions(){
            // Exact ordinary Single HID identity; firmware PartialEq can
            // ignore profile indices on other KeyAction variants, not here.
            if action!=candidate.trigger{continue}
            if matches!(site,Site::ForkTrigger{..}|Site::ForkPositive{..}|Site::ForkNegative{..}){continue}
            let applies=match site{
                Site::Key{layer,..}|Site::EncoderClockwise{layer,..}|Site::EncoderCounterClockwise{layer,..}=>mask&(1u32<<layer)!=0,
                // Indirect source layer may not be known statically.
                _=>true,
            };
            if !applies{continue}
            let reference=Reference{site,configured_index:index,default_fallback:false};
            if !references.contains(&reference){references.push(reference)}
            match site{
                Site::Key{row,col,..}=>{
                    if !physical.contains(&(row,col)){holds.push("Fork trigger appears in nonphysical map cell; HOLD".into())}
                    if s.lock.key_positions.contains(&(row,col)){holds.push("Fork trigger affects physical unlock challenge; HOLD".into())}
                },
                _=>holds.push("Fork trigger has indirect encoder/combo/fork reference; HOLD".into()),
            }
        }
        for (other_i,other) in s.forks.iter().enumerate(){
            if other_i==usize::from(index)||fork_empty(other)?{continue}
            // Refuse uncertain malformed peer masks rather than inventing
            // precedence. Existing chain outputs into changed trigger or
            // a changed output feeding another trigger need complete proof.
            let other_mask=fork_mask(other.layers,c.num_layers)?;
            // The pinned implementation aggregates suppression/keep across
            // active forks from different source keys. Even disjoint layer
            // masks may coexist in held bindings, so overlapping modifier
            // states require independent multi-fork lifetime review.
            if ((candidate.match_any.modifiers|candidate.kept_modifiers)&
                (other.match_any.modifiers|other.kept_modifiers)).into_bits()!=0{
                holds.push("Peer fork shares active modifier suppression/keep state; HOLD".into())
            }
            if mask&other_mask==0{continue}
            if other.trigger==candidate.trigger||
               (other.bindable&&(other.positive_output==candidate.trigger||other.negative_output==candidate.trigger))||
               (candidate.bindable&&(candidate.positive_output==other.trigger||candidate.negative_output==other.trigger)){
                holds.push("Overlapping or chained peer fork changes slot-order semantics; HOLD".into());
                let reference=Reference{site:Site::ForkTrigger{slot:other_i as u8},configured_index:index,default_fallback:false};
                if !references.contains(&reference){references.push(reference)}
            }
        }
    }
    if references.is_empty(){warnings.push("No captured physical or indirect input uses this trigger on the selected source layers".into())}
    warnings.push("Fork conditions match ANY enabled positive bit and NONE of the negative bits; a transparent negative branch leaves the original action unchanged.".into());
    warnings.push("References are source-layer assignments; transparent higher layers may resolve to those same assignments. Existing held bindings finish using their cached press-time replacement.".into());
    holds.sort();holds.dedup();
    let mut after=before.clone();after.forks[usize::from(index)]=frame(Cmd::GetVersion,next)?;
    Ok(Proof{before,after,review:Review{binding:s.binding.clone(),slot:Slot::Fork(index),
        before:BehaviorValue::Fork(*old),after:BehaviorValue::Fork(*next),references,warnings,holds,
        request_payload_bytes:size,pool_before:None,pool_after:None,write_attempted:false,write_authorized:false}})
}

#[cfg(test)]
mod tests{
    use super::*;
    use rynk::rmk_types::{modifier::ModifierCombination,morse::{TAP,HOLD,DOUBLE_TAP},sticky::StickyOnKeyReleaseMode};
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
    #[test]
    fn real_codec_morse_profile_pattern_and_readback(){
        let s=fixture();let p=review_morse(&s,0,&s.morses[0],&draft()).unwrap();
        let r=p.review();assert_eq!(r.slot,Slot::Morse(0));assert!(!r.write_attempted&&!r.write_authorized);
        assert_eq!(r.references,vec![Reference{site:Site::Key{layer:0,row:1,col:1},configured_index:0,default_fallback:false}]);
        assert!(r.holds.is_empty());assert!(r.warnings.iter().any(|w|w.contains("prefix")));
        let BehaviorValue::Morse(after)=&r.after else{panic!()};
        assert_eq!(after.profile.hold_timeout_ms(),Some(200));assert_eq!(after.profile.quick_tap_timeout_ms(),Some(0));
        assert_eq!(after.actions.get(&DOUBLE_TAP),Some(&hid(HidKeyCode::C)));
        assert_eq!(pattern_steps(MorsePattern::from_u16(5)).unwrap(),vec![Step::Tap,Step::Hold]);
        assert_eq!(pattern_steps(steps_to_pattern(&[Step::Hold;15]).unwrap()).unwrap().len(),15);
        p.revalidate(&s).unwrap();
        let mut actual=s.clone();actual.morses[0]=after.clone();
        p.compare_readback(&actual).unwrap();
        assert!(p.revalidate(&actual).is_err());
        actual.morses[1]=after.clone();assert!(p.compare_readback(&actual).is_err());
        let json=serde_json::to_value(&r).unwrap();assert_eq!(json["write_authorized"],false);
    }
    #[test]
    fn strict_morse_timing_patterns_and_payload_capacity(){
        let s=fixture();
        let mut d=draft();d.timing.hold_timeout_ms=Some(0);
        assert!(review_morse(&s,0,&s.morses[0],&d).is_err());
        d=draft();d.timing.gap_timeout_ms=Some(8192);
        assert!(review_morse(&s,0,&s.morses[0],&d).is_err());
        d=draft();d.timing.quick_tap_timeout_ms=Some(8192);
        assert!(review_morse(&s,0,&s.morses[0],&d).is_err());
        d=draft();d.patterns.push(d.patterns[0].clone());
        assert!(review_morse(&s,0,&s.morses[0],&d).is_err());
        d=draft();d.patterns[0].steps.clear();
        assert!(review_morse(&s,0,&s.morses[0],&d).is_err());
        d=draft();d.patterns[0].steps=vec![Step::Tap;16];
        assert!(review_morse(&s,0,&s.morses[0],&d).is_err());
        d=draft();d.patterns[0].action=Action::LayerOn(2);
        assert!(review_morse(&s,0,&s.morses[0],&d).is_err());
        d=draft();d.patterns[0].action=Action::TriggerMacro(2);
        assert!(review_morse(&s,0,&s.morses[0],&d).is_err());
        d=draft();d.patterns[0].action=Action::KeyboardControl(rynk::rmk_types::action::KeyboardAction::Bootloader);
        assert!(review_morse(&s,0,&s.morses[0],&d).is_err());
        let mut small=s.clone();small.capabilities.max_patterns_per_key=2;
        assert!(review_morse(&small,0,&small.morses[0],&draft()).is_err());
        small=s.clone();small.capabilities.max_payload_size=3;
        assert!(review_morse(&small,0,&small.morses[0],&draft()).is_err());
        assert!(review_morse(&s,2,&s.morses[0],&draft()).is_err());
        d=draft();d.patterns[0].action=Action::LayerOn(1);
        assert!(!review_morse(&s,0,&s.morses[0],&d).unwrap().review().holds.is_empty());
        d=draft();d.patterns[0].action=Action::TriggerMacro(1);
        assert!(review_morse(&s,0,&s.morses[0],&d).unwrap().review().warnings.iter().any(|w|w.contains("contents")));
    }
    #[test]
    fn raw_profile_and_order_not_silently_normalized(){
        let mut s=fixture();
        s.morses[0].profile=MorseProfile::from(1u64<<63);
        assert!(review_morse(&s,0,&s.morses[0],&draft()).is_err());
        s=fixture();s.morses[0].profile=MorseProfile::from(1u64<<32); // timeout value without set flag
        assert!(review_morse(&s,0,&s.morses[0],&draft()).is_err());
        s=fixture();s.morses[0].actions.insert(HOLD,hid(HidKeyCode::B)).unwrap();
        let mut expected=Morse::default();
        expected.actions.insert(HOLD,hid(HidKeyCode::B)).unwrap();expected.actions.insert(TAP,hid(HidKeyCode::A)).unwrap();
        assert_eq!(expected,s.morses[0]); // upstream Eq ignores map order
        assert!(review_morse(&s,0,&expected,&draft()).is_err());
    }
    #[test]
    fn sticky_default_255_fallback_pool_and_exact_readback(){
        let s=fixture();
        let p=review_sticky(&s,255,&s.default_sticky,&sticky_draft()).unwrap();
        let r=p.review();assert!(r.holds.is_empty());assert_eq!((r.pool_before,r.pool_after),(Some(0),Some(1)));
        assert_eq!(r.references.len(),2);
        assert!(r.references.iter().all(|r|r.default_fallback));
        assert!(r.references.iter().any(|r|r.configured_index==1));
        let BehaviorValue::Sticky(after)=&r.after else{panic!()};
        let mut next=s.clone();next.default_sticky=after.clone();next.pool_used=1;
        p.revalidate(&s).unwrap();p.compare_readback(&next).unwrap();
        next.pool_used=2;assert!(p.compare_readback(&next).is_err());
        let mut only_default=s.clone();only_default.capabilities.max_sticky_profiles=0;only_default.sticky_profiles.clear();
        assert_eq!(review_sticky(&only_default,255,&only_default.default_sticky,&sticky_draft()).unwrap().review().references.len(),3);
        assert!(review_sticky(&only_default,0,&only_default.default_sticky,&sticky_draft()).is_err());
        assert_eq!(review_sticky(&s,0,&s.sticky_profiles[0],&sticky_draft()).unwrap().review().references.len(),1);
    }
    #[test]
    fn sticky_pool_duplicate_position_and_release_controls(){
        let mut s=fixture();s.pool_used=4;
        assert!(review_sticky(&s,255,&s.default_sticky,&sticky_draft()).is_err());
        s=fixture();let mut d=sticky_draft();d.custom.push(d.custom[0]);
        assert!(review_sticky(&s,255,&s.default_sticky,&d).is_err());
        d=sticky_draft();d.custom[0]=KeyGroupItem::Pos(KeyPos{row:9,col:9});
        assert!(review_sticky(&s,255,&s.default_sticky,&d).is_err());
        d=sticky_draft();d.builtin=BuiltinKeyGroup::from_bits(0x8000);
        assert!(review_sticky(&s,255,&s.default_sticky,&d).is_err());
        d=sticky_draft();d.release_on=StickyReleaseConditions{key:StickyOnKeyReleaseMode::None,layer_change:false};d.wait_timeout_ms=0;
        assert!(review_sticky(&s,255,&s.default_sticky,&d).is_err());
        d=sticky_draft();d.custom.clear();s.capabilities.key_group_pool_size=0;s.capabilities.max_key_group_items=0;
        assert!(review_sticky(&s,255,&s.default_sticky,&d).is_ok());
        s=fixture();s.default_sticky.ignore.keys.push(KeyGroupItem::Pos(KeyPos{row:1,col:0})).unwrap();
        assert!(review_sticky(&s,255,&s.default_sticky,&sticky_draft()).is_err()); // impossible pool_used=0
        s.pool_used=4;d=sticky_draft();d.custom[0]=KeyGroupItem::Pos(KeyPos{row:1,col:1});
        assert_eq!(review_sticky(&s,255,&s.default_sticky,&d).unwrap().review().pool_after,Some(4));
    }
    #[test]
    fn protected_indirect_refs_and_changed_capture_hold(){
        let mut s=fixture();s.keymap[0]=KeyAction::Morse(0);
        let p=review_morse(&s,0,&s.morses[0],&draft()).unwrap();
        assert!(p.review().holds.iter().any(|x|x.contains("unlock")));
        assert!(p.revalidate(&s).is_err());
        s=fixture();s.combos[0].output=KeyAction::Morse(0);s.forks[0].positive_output=KeyAction::Morse(0);s.encoders[0].clockwise=KeyAction::Morse(0);
        let p=review_morse(&s,0,&s.morses[0],&draft()).unwrap();
        assert_eq!(p.review().references.len(),4);
        assert!(!p.review().holds.is_empty());
        s=fixture();s.keymap[5]=KeyAction::Sticky(Action::KeyboardControl(rynk::rmk_types::action::KeyboardAction::Reboot),255);
        assert!(!review_sticky(&s,255,&s.default_sticky,&sticky_draft()).unwrap().review().holds.is_empty());
        s=fixture();s.keymap[3]=KeyAction::TapHold(hid(HidKeyCode::A),hid(HidKeyCode::B),0);
        let p=review_morse(&s,0,&s.morses[0],&draft()).unwrap();
        assert_eq!(p.review().references.len(),1); // TapHold profile index is not Morse slot
        let mut other=s.clone();other.keymap[3]=KeyAction::TapHold(hid(HidKeyCode::A),hid(HidKeyCode::B),1);
        assert_eq!(other.keymap[3],s.keymap[3]);assert!(p.revalidate(&other).is_err()); // exact typed wire
        other=s.clone();other.binding.capture_id+=1;assert!(p.revalidate(&other).is_err());
        other=s.clone();other.lock.locked=false;assert!(p.revalidate(&other).is_err());
    }
    #[test]
    fn incomplete_and_nonphysical_snapshot_never_reviews(){
        let mut s=fixture();s.combos.pop();
        assert!(review_morse(&s,0,&s.morses[0],&draft()).is_err());
        s=fixture();s.capabilities.storage_enabled=false;
        assert!(review_morse(&s,0,&s.morses[0],&draft()).is_err());
        s=fixture();s.binding.transport="ble".into();
        assert!(review_morse(&s,0,&s.morses[0],&draft()).is_err());
        s=fixture();s.physical.retain(|p|*p!=(KeyPos{row:1,col:1}));
        assert!(review_morse(&s,0,&s.morses[0],&draft()).is_err());
        s=fixture();s.lock.key_positions[1]=(0,0);
        assert!(review_morse(&s,0,&s.morses[0],&draft()).is_err());
        s=fixture();s.morses.pop();assert!(review_morse(&s,0,&s.morses[0],&draft()).is_err());
    }
    #[test]
    fn actual_pinned_cobs_payload_not_framed_length(){
        let empty=frame(Cmd::GetVersion,&()).unwrap();assert_eq!(payload_len(&empty).unwrap(),0);
        let mut s=fixture();s.capabilities.max_payload_size=4096;
        assert!(review_morse(&s,0,&s.morses[0],&draft()).is_ok()); // allocated host negotiates, not firmware-default buffer
        let one=frame(Cmd::GetVersion,&0u8).unwrap();assert_eq!(payload_len(&one).unwrap(),1);
        let many=frame(Cmd::GetVersion,&vec![1u8;300]).unwrap();assert_eq!(payload_len(&many).unwrap(),302);
        assert!(payload_len(&[1,2,0]).is_err());
    }
}
