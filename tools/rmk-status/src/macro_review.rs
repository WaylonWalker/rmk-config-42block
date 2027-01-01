//! Nonmutating pinned Rynk 0.4 macro draft validation.
//! No Client, transport, owner command, unlock, setter, playback, or exported macro body.
//! The current pinned firmware cannot prove safe playback cancellation or flash recovery.
use std::collections::BTreeSet;
use rynk::rmk_types::{
    action::Action, keyboard_macros::{Macro,MacroOp},
    keycode::{HidKeyCode,KeyCode,from_ascii},
    protocol::rynk::{command::Cmd,RynkError,RynkHeader,SetMacroRequest,RYNK_HEADER_SIZE,encode_frame,max_wire_size},
};
use serde::Serialize;
use serde_json::Value;

const MAX_SLOTS:u8=64;
const MAX_JSON:usize=262144;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Error{
    InvalidCapabilities,MalformedDefinition,NoncanonicalDefinition,HostCapacity,MissingSlot,
    TableCount,TableCapacity,StaleExpectedSlot,Unchanged,PayloadCapacity,ReadbackMismatch,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
#[serde(rename_all="snake_case")]
pub enum Hold{
    FirmwarePlaybackCancellationUnqualified,
    FirmwareFlashRecoveryUnqualified,
    FirmwareReadOnly,
    UnsupportedAction,
    UnsupportedCharacter,
    DuplicatePause,
    DuplicatePress,
    ReleaseWithoutPress,
    HeldActionAtEnd,
    TapConflictsWithHold,
    TextDuringHold,
    NestedMacroUnsupported,
    NestedMacroUnavailable,
    NestedMacroCycle,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Limits{
    pub max_macros:u8,
    pub macro_space_size:u16,
    pub max_payload_size:u16,
    pub macros_writable:bool,
}
impl Limits{
    fn checked(self)->Result<Self,Error>{
        if self.max_macros==0||self.max_macros>MAX_SLOTS||self.macro_space_size==0||
            self.max_payload_size==0||u16::from(self.max_macros)>self.macro_space_size{return Err(Error::InvalidCapabilities)}
        Ok(self)
    }
}
/// Intentionally not Debug/Serialize. Upstream Macro::Debug includes characters and operations.
#[derive(Clone)]
pub struct Definition(Macro);
impl std::fmt::Debug for Definition{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        f.debug_struct("MacroDefinition").field("encoded_bytes",&self.0.as_bytes().len()).finish_non_exhaustive()
    }
}
impl Definition{
    pub fn from_ops(ops:&[MacroOp])->Result<Self,Error>{
        if ops.len()>usize::from(u16::MAX){return Err(Error::HostCapacity)}
        let m=Macro::from_slice(ops).map_err(|_|Error::HostCapacity)?;
        Ok(Self(m))
    }
    /// Only for an explicit local draft. No public JSON endpoint is added.
    /// Deserialize the actual pinned enum and independently check canonical JSON shape.
    pub fn from_local_json(source:&str)->Result<Self,Error>{
        if source.len()>MAX_JSON{return Err(Error::MalformedDefinition)}
        let ops:Vec<MacroOp>=serde_json::from_str(source).map_err(|_|Error::MalformedDefinition)?;
        if ops.len()>usize::from(u16::MAX){return Err(Error::HostCapacity)}
        let raw:Value=serde_json::from_str(source).map_err(|_|Error::MalformedDefinition)?;
        let canonical=serde_json::to_value(&ops).map_err(|_|Error::MalformedDefinition)?;
        if raw!=canonical{return Err(Error::NoncanonicalDefinition)}
        Self::from_ops(&ops)
    }
    /// Decode stored op bytes with the actual pinned Macro codec. Re-encode to
    /// reject noncanonical encodings rather than silently normalizing them.
    pub fn from_stored_bytes(bytes:&[u8])->Result<Self,Error>{
        if bytes.len()>usize::from(u16::MAX){return Err(Error::HostCapacity)}
        let m=Macro::from_bytes(bytes).ok_or(Error::MalformedDefinition)?;
        let ops:Vec<_>=m.ops().collect();
        let canonical=Macro::from_slice(&ops).map_err(|_|Error::HostCapacity)?;
        if canonical.as_bytes()!=bytes{return Err(Error::NoncanonicalDefinition)}
        Ok(Self(m))
    }
    pub fn from_captured(m:&Macro)->Result<Self,Error>{Self::from_stored_bytes(m.as_bytes())}
    fn exact(&self,other:&Self)->bool{self.0.as_bytes()==other.0.as_bytes()}
    pub fn metadata(&self)->Metadata{
        Metadata{encoded_bytes:self.0.as_bytes().len(),operations:self.0.ops().count(),
            text_steps:self.0.ops().filter(|op|matches!(op,MacroOp::Char(_))).count()}
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
pub struct Metadata{pub encoded_bytes:usize,pub operations:usize,pub text_steps:usize}
/// Firmware slot framing is postcard u16 *byte length*, unlike the wire Vec
/// prefix, which counts operations. Even an empty slot has one prefix byte.
fn u16_prefix(n:usize)->Result<usize,Error>{
    if n>usize::from(u16::MAX){return Err(Error::HostCapacity)}
    Ok(if n<128{1}else if n<16384{2}else{3})
}
pub fn storage_used(table:&[Definition],limits:Limits)->Result<usize,Error>{
    let limits=limits.checked()?;
    if table.len()!=usize::from(limits.max_macros){return Err(Error::TableCount)}
    let mut sum=0usize;
    for d in table{
        let n=d.0.as_bytes().len();
        sum=sum.checked_add(n).and_then(|v|u16_prefix(n).ok().and_then(|p|v.checked_add(p))).ok_or(Error::HostCapacity)?;
    }
    if sum>usize::from(limits.macro_space_size){return Err(Error::TableCapacity)}
    Ok(sum)
}
fn payload_len(encoded:&[u8])->Result<usize,Error>{
    if encoded.last()!=Some(&0)||encoded.len()<2{return Err(Error::PayloadCapacity)}
    let bytes=&encoded[..encoded.len()-1];let mut i=0;let mut n=0usize;
    while i<bytes.len(){
        let code=usize::from(bytes[i]);
        if code==0||i.checked_add(code).is_none_or(|end|end>bytes.len())||bytes[i+1..i+code].contains(&0){return Err(Error::PayloadCapacity)}
        n+=code-1;i+=code;if code!=255&&i<bytes.len(){n+=1;}
    }
    n.checked_sub(RYNK_HEADER_SIZE).ok_or(Error::PayloadCapacity)
}
fn exact_payload<T:Serialize>(cmd:Cmd,value:&T,limits:Limits)->Result<usize,Error>{
    // Actual pinned encoder in local memory only; host negotiated field bounds
    // the logical postcard bytes, not encoded COBS/header bytes.
    let max=max_wire_size(RYNK_HEADER_SIZE+usize::from(limits.max_payload_size));
    let mut cap=64.min(max);
    loop{
        let mut buf=vec![0;cap];
        if let Ok(n)=encode_frame(&mut buf,RynkHeader{cmd,seq:0},value){
            let size=payload_len(&buf[..n])?;
            return if size<=usize::from(limits.max_payload_size){Ok(size)}else{Err(Error::PayloadCapacity)}
        }
        if cap==max{return Err(Error::PayloadCapacity)}
        cap=(cap*2).min(max);
    }
}
fn get_response_size(d:&Definition,limits:Limits)->Result<usize,Error>{
    let response:Result<&Macro,RynkError>=Ok(&d.0);
    exact_payload(Cmd::GetMacro,&response,limits)
}
fn ordinary_hid(h:HidKeyCode)->bool{
    (HidKeyCode::A<=h&&h<=HidKeyCode::F24&&h!=HidKeyCode::KbPower)||h.is_modifier()
}
fn simple(a:Action)->Option<HidKeyCode>{
    match a{Action::Key(KeyCode::Hid(h)) if ordinary_hid(h)=>Some(h),_=>None}
}
fn typed_char(c:u8)->bool{
    // Same conversion the pinned firmware playback actually calls.
    from_ascii(c).0!=HidKeyCode::No
}
fn add_hold(holds:&mut Vec<Hold>,h:Hold){if !holds.contains(&h){holds.push(h)}}
fn validate_ops(d:&Definition,holds:&mut Vec<Hold>){
    let mut pressed=BTreeSet::new();let mut paused=false;
    for op in d.0.ops(){
        match op{
            MacroOp::PauseForRelease=>{
                if paused{add_hold(holds,Hold::DuplicatePause)}paused=true;
            }
            MacroOp::Delay(_)=>{},
            MacroOp::Char(c)=>{
                if !typed_char(c){add_hold(holds,Hold::UnsupportedCharacter)}
                if !pressed.is_empty(){add_hold(holds,Hold::TextDuringHold)}
            }
            MacroOp::Tap(a)=>{
                match a{
                    Action::TriggerMacro(_)=>add_hold(holds,Hold::NestedMacroUnsupported),
                    Action::KeyWithModifier(h,m) if ordinary_hid(h)&&m.into_bits()!=0=>{
                        // A chord Tap is supported for a first standalone draft
                        // only with no held keys. Shared modifier ownership remains HOLD.
                        if !pressed.is_empty(){add_hold(holds,Hold::TapConflictsWithHold)}
                    }
                    _=>if let Some(h)=simple(a){
                        if pressed.contains(&h){add_hold(holds,Hold::TapConflictsWithHold)}
                    }else{add_hold(holds,Hold::UnsupportedAction)}
                }
            }
            MacroOp::Press(a)=>{
                if let Action::TriggerMacro(_)=a{add_hold(holds,Hold::NestedMacroUnsupported)}
                else if let Some(h)=simple(a){
                    if !pressed.insert(h){add_hold(holds,Hold::DuplicatePress)}
                }else{add_hold(holds,Hold::UnsupportedAction)}
            }
            MacroOp::Release(a)=>{
                if let Action::TriggerMacro(_)=a{add_hold(holds,Hold::NestedMacroUnsupported)}
                else if let Some(h)=simple(a){
                    if !pressed.remove(&h){add_hold(holds,Hold::ReleaseWithoutPress)}
                }else{add_hold(holds,Hold::UnsupportedAction)}
            }
        }
    }
    if !pressed.is_empty(){add_hold(holds,Hold::HeldActionAtEnd)}
}
fn nested_targets(d:&Definition)->impl Iterator<Item=u8>+'_{
    d.0.ops().filter_map(|op|match op{
        MacroOp::Tap(Action::TriggerMacro(i))|MacroOp::Press(Action::TriggerMacro(i))|MacroOp::Release(Action::TriggerMacro(i))=>Some(i),_=>None})
}
fn validate_graph(table:&[Definition],holds:&mut Vec<Hold>){
    fn visit(i:usize,table:&[Definition],state:&mut [u8],holds:&mut Vec<Hold>){
        if state[i]==1{add_hold(holds,Hold::NestedMacroCycle);return}
        if state[i]==2{return}
        state[i]=1;
        for target in nested_targets(&table[i]){
            add_hold(holds,Hold::NestedMacroUnsupported);
            if usize::from(target)>=table.len(){add_hold(holds,Hold::NestedMacroUnavailable)}
            else{visit(usize::from(target),table,state,holds);}
        }
        state[i]=2;
    }
    let mut state=vec![0;table.len()];
    for i in 0..table.len(){visit(i,table,&mut state,holds)}
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
pub struct ReviewSummary{
    pub slot:u8,pub before:Metadata,pub after:Metadata,
    pub storage_before:usize,pub storage_after:usize,pub request_payload_bytes:usize,
    pub largest_readback_payload_bytes:usize,pub holds:Vec<Hold>,
    pub write_attempted:bool,pub write_authorized:bool,
}
/// Private in-memory exact prediction. Not serializable; public summary is metadata only.
pub struct Review{
    before:Vec<Definition>,after:Vec<Definition>,summary:ReviewSummary,
}
impl Review{
    pub fn summary(&self)->&ReviewSummary{&self.summary}
    /// This is RAM-table comparison only. Never persistence or write authorization.
    pub fn matches_before(&self,observed:&[Definition])->Result<(),Error>{
        if exact_table(&self.before,observed){Ok(())}else{Err(Error::ReadbackMismatch)}
    }
    pub fn matches_predicted_ram(&self,observed:&[Definition])->Result<(),Error>{
        if exact_table(&self.after,observed){Ok(())}else{Err(Error::ReadbackMismatch)}
    }
}
fn exact_table(a:&[Definition],b:&[Definition])->bool{
    a.len()==b.len()&&a.iter().zip(b).all(|(a,b)|a.exact(b))
}
pub fn review(table:&[Definition],index:u8,expected:&Definition,proposal:&Definition,limits:Limits)->Result<Review,Error>{
    let limits=limits.checked()?;
    let storage_before=storage_used(table,limits)?;
    let old=table.get(usize::from(index)).ok_or(Error::MissingSlot)?;
    if !old.exact(expected){return Err(Error::StaleExpectedSlot)}
    if old.exact(proposal){return Err(Error::Unchanged)}
    let mut after=table.to_vec();after[usize::from(index)]=proposal.clone();
    let storage_after=storage_used(&after,limits)?;
    let request_payload_bytes=exact_payload(Cmd::SetMacro,&SetMacroRequest{index,macro_ops:proposal.0.clone()},limits)?;
    let mut largest_readback_payload_bytes=0;
    for d in table.iter().chain(&after){
        largest_readback_payload_bytes=largest_readback_payload_bytes.max(get_response_size(d,limits)?);
    }
    let mut holds=vec![Hold::FirmwarePlaybackCancellationUnqualified,Hold::FirmwareFlashRecoveryUnqualified];
    if !limits.macros_writable{add_hold(&mut holds,Hold::FirmwareReadOnly)}
    // Existing unsupported contents are not silently rewritten or ignored.
    // Every allocated macro is checked for actions/held-state and nested edges.
    for d in table.iter().chain(&after){validate_ops(d,&mut holds)}
    validate_graph(table,&mut holds);validate_graph(&after,&mut holds);
    Ok(Review{before:table.to_vec(),after,summary:ReviewSummary{slot:index,before:old.metadata(),after:proposal.metadata(),
        storage_before,storage_after,request_payload_bytes,largest_readback_payload_bytes,holds,
        write_attempted:false,write_authorized:false}})
}
