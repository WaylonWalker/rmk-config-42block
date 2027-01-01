//! Pure offline action-combo review policy for pinned Rynk 0.4.
//! Not part of the owner socket or a write authorization. The future owner
//! must supply a complete independently captured snapshot, verify the same
//! physical USB device/session, require explicit human/physical confirmation,
//! perform one setter, read the entire table back and verify relock.
use rynk::rmk_types::{action::{Action,KeyAction},combo::Combo,constants::COMBO_SIZE,keycode::KeyCode};
use serde::Serialize;
use serde_json::{Value,json};
use std::collections::BTreeSet;

const MAX_ACTION_SLOTS:usize=16_384;
const MAX_PHYSICAL_KEYS:usize=1_024;
const HID_NAMES:&[&str]=&["Enter","Escape","Backspace","Tab","Space","Minus","Equal","LeftBracket",
    "RightBracket","Backslash","Semicolon","Quote","Grave","Comma","Dot","Slash","Insert","Home","PageUp",
    "Delete","End","PageDown","Right","Left","Down","Up","F1","F2","F3","F4","F5","F6","F7","F8","F9","F10","F11","F12"];

/// Independent owner evidence, NOT a client-provided selection. Same-session
/// pairing is necessary but not sufficient for future physical USB authority.
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
pub struct Binding {
    pub product:String,pub serial:String,pub vendor_id:u16,pub product_id:u16,
    pub instance:String,pub generation:u64,pub capture_id:u64,pub exact_usb:bool,
}
impl Binding {
    fn valid(&self)->bool{
        self.exact_usb&&self.vendor_id==0x4c4b&&self.product_id==0x4643&&
        !self.product.trim().is_empty()&&self.product.len()<=128&&
        self.serial.strip_prefix("rynk:").is_some_and(|s|!s.is_empty()&&s.len()<=27&&!s.eq_ignore_ascii_case("rmk")&&s.bytes().all(|b|b.is_ascii_graphic()))&&
        self.instance.len()==32&&self.instance.bytes().all(|b|b.is_ascii_hexdigit())&&self.generation>0&&self.capture_id>0
    }
    pub(crate) fn same_session(&self,other:&Self)->bool {
        self.valid()&&other.valid()&&self.product==other.product&&self.serial==other.serial&&
        self.vendor_id==other.vendor_id&&self.product_id==other.product_id&&
        self.instance==other.instance&&self.generation==other.generation
    }
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
pub struct Limits {
    pub rows:u8,pub cols:u8,pub layers:u8,pub max_combos:u8,pub max_combo_keys:u8,
    pub storage_enabled:bool,pub ble_enabled:bool,pub num_ble_profiles:u8,
}
/// All active/empty slots in exact firmware order, layer-major key actions,
/// authoritative default layout coordinates, explicit challenge and verified
/// absence of indirect behavior that would require a larger reachability proof.
#[derive(Clone,Debug)]
pub struct Snapshot {
    pub binding:Binding,pub limits:Limits,pub locked:bool,pub unlocking:bool,
    pub challenge:Vec<(u8,u8)>,pub physical:Vec<(u8,u8)>,pub actions:Vec<KeyAction>,
    pub current_layer:u8,pub default_layer:u8,pub indirect_empty:bool,
    pub combos:Vec<Combo>,
}
/// Unbounded host draft is checked before Combo::new, which silently truncates.
/// Empty draft is the explicit delete operation and must be canonical.
#[derive(Clone,Debug)]
pub struct Draft {pub triggers:Vec<KeyAction>,pub output:KeyAction,pub layer:Option<u8>}
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
pub struct Trigger {pub action:Value,pub coordinates:Vec<(u8,u8)>}
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
pub struct Effect {
    pub triggers:Vec<Trigger>,pub reachable:bool,pub empty:bool,pub layer:Option<u8>,pub output:Value,
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize)]
pub struct Review {
    pub slot:u8,pub before:Effect,pub after:Effect,pub preserves_other_slots:bool,
    pub definitions_are_action_based:bool,pub warning:&'static str,
}
#[derive(Clone,Debug)]
pub struct Proof {
    pub review:Review,
    before_binding:Binding,before_context:Value,before_table:Value,after_table:Value,candidate:Combo,
}
pub(crate) fn exact(a:&KeyAction,b:&KeyAction)->bool {json!(a)==json!(b)}
pub(crate) fn ordinary(action:&KeyAction)->bool {
    let KeyAction::Single(Action::Key(KeyCode::Hid(h)))=action else{return false};
    let name=json!(h); let Some(name)=name.as_str() else{return false};
    (name.len()==1&&name.as_bytes()[0].is_ascii_uppercase())||
    name.strip_prefix("Kc").is_some_and(|s|s.len()==1&&s.as_bytes()[0].is_ascii_digit())||HID_NAMES.contains(&name)
}
pub(crate) fn permitted_output(action:&KeyAction,limits:&Limits)->bool{
    ordinary(action)||matches!(action,KeyAction::Single(Action::User(n)) if limits.ble_enabled&&*n<limits.num_ble_profiles)
}
pub(crate) fn empty(combo:&Combo)->bool{combo.actions.is_empty()&&exact(&combo.output,&KeyAction::No)&&combo.layer.is_none()}
pub(crate) fn context(s:&Snapshot)->Value {
    // Serialize complete KeyAction rather than its intentionally approximate PartialEq.
    json!({"limits":s.limits,"challenge":s.challenge,"physical":s.physical,"actions":s.actions,
        "current_layer":s.current_layer,"default_layer":s.default_layer,"indirect_empty":s.indirect_empty})
}
pub(crate) fn validate_snapshot(s:&Snapshot)->Result<(),String>{
    let l=&s.limits;
    if !s.binding.valid()||!s.locked||s.unlocking||!l.storage_enabled{return Err("Fresh exact locked USB owner and persistent storage required".into())}
    let per=usize::from(l.rows)*usize::from(l.cols);
    let count=per*usize::from(l.layers);
    if per==0||l.layers==0||count>MAX_ACTION_SLOTS||s.actions.len()!=count||
       l.max_combos==0||s.combos.len()!=usize::from(l.max_combos)||l.max_combo_keys<2||usize::from(l.max_combo_keys)>COMBO_SIZE{
        return Err("Incomplete or unsupported device capability/table shape".into())
    }
    if s.current_layer!=0||s.default_layer!=0||!s.indirect_empty{return Err("Active layers or indirect behavior need a larger proof".into())}
    let physical:BTreeSet<_>=s.physical.iter().copied().collect();
    let challenge:BTreeSet<_>=s.challenge.iter().copied().collect();
    if physical.is_empty()||physical.len()>MAX_PHYSICAL_KEYS||physical.len()!=s.physical.len()||
       physical.iter().any(|&(r,c)|r>=l.rows||c>=l.cols)||challenge.is_empty()||
       challenge.len()!=s.challenge.len()||challenge.len()>16||!challenge.is_subset(&physical){
        return Err("Missing, duplicate or out-of-bounds physical/challenge coordinates".into())
    }
    for layer in 0..l.layers{for row in 0..l.rows{for col in 0..l.cols{
        let a=&s.actions[usize::from(layer)*per+usize::from(row)*usize::from(l.cols)+usize::from(col)];
        if physical.contains(&(row,col)){
            if layer==0&&!matches!(a,KeyAction::Single(Action::Key(KeyCode::Hid(_))))||layer>0&&!exact(a,&KeyAction::Transparent){
                return Err("Physical layer mapping is not a simple base+transparent layout".into())
            }
        }else if !exact(a,&KeyAction::No)&&!exact(a,&KeyAction::Transparent){
            return Err("Nonphysical coordinate contains an action".into())
        }
    }}}
    // Existing slots must have a representable canonical empty or assigned
    // member set. Do not silently normalize unknown/malformed slots.
    for c in &s.combos {
        if empty(c){continue}
        if c.actions.len()<2||c.actions.len()>usize::from(l.max_combo_keys)||
           c.layer.is_some_and(|n|n>=l.layers)||
           c.actions.iter().any(|a|exact(a,&KeyAction::No))||
           c.actions.iter().enumerate().any(|(i,a)|c.actions[..i].iter().any(|b|exact(a,b))){
            return Err("Malformed existing combo slot".into())
        }
    }
    Ok(())
}
pub(crate) fn effect(s:&Snapshot,combo:&Combo)->Result<Effect,String>{
    if empty(combo){return Ok(Effect{triggers:vec![],reachable:false,empty:true,layer:None,output:json!(KeyAction::No)})}
    if combo.layer.is_some_and(|l|l!=0)||combo.actions.iter().any(|a|!ordinary(a))||!permitted_output(&combo.output,&s.limits){
        return Err("Selected combo has unsupported layer, trigger or output".into())
    }
    let mut triggers=Vec::new();
    for action in &combo.actions{
        let coordinates=s.physical.iter().copied().filter(|&(r,c)|exact(action,&s.actions[usize::from(r)*usize::from(s.limits.cols)+usize::from(c)])).collect::<Vec<_>>();
        if coordinates.len()>1{return Err("Trigger has duplicate assigned physical keys; choose an unambiguous action".into())}
        if coordinates.iter().any(|rc|s.challenge.contains(rc)){return Err("Combo trigger overlaps a physical unlock key".into())}
        triggers.push(Trigger{action:json!(action),coordinates});
    }
    let reachable=triggers.iter().all(|t|t.coordinates.len()==1);
    Ok(Effect{triggers,reachable,empty:false,layer:combo.layer,output:json!(combo.output)})
}
pub(crate) fn checked_draft(s:&Snapshot,d:&Draft)->Result<Combo,String>{
    if d.triggers.is_empty(){
        return if exact(&d.output,&KeyAction::No)&&d.layer.is_none(){Ok(Combo::empty())}
        else{Err("Deletion requires a canonical empty combo".into())}
    }
    if d.triggers.len()<2||d.triggers.len()>usize::from(s.limits.max_combo_keys)||d.triggers.len()>COMBO_SIZE||
       d.layer.is_some_and(|l|l!=0)||!permitted_output(&d.output,&s.limits)||
       d.triggers.iter().any(|a|!ordinary(a))||
       d.triggers.iter().enumerate().any(|(i,a)|d.triggers[..i].iter().any(|b|exact(a,b))){
        return Err("Unsupported combo size, layer, duplicate trigger or output".into())
    }
    let combo=Combo::new(d.triggers.iter().copied(),d.output,d.layer);
    if combo.actions.len()!=d.triggers.len(){return Err("Combo encoding would truncate triggers".into())}
    Ok(combo)
}
/// A read-only exact before/after proof for one slot. Caller-provided old slot
/// and candidate are compared against the independently captured whole table.
pub fn review_slot(s:&Snapshot,slot:u8,expected_old:&Value,draft:&Draft)->Result<Proof,String>{
    validate_snapshot(s)?;
    let old=s.combos.get(usize::from(slot)).ok_or("Combo slot outside allocated capacity")?;
    if json!(old)!=*expected_old{return Err("Selected slot changed since review".into())}
    let new=checked_draft(s,draft)?;
    if json!(old)==json!(new){return Err("No combo change to review".into())}
    let before=effect(s,old)?;
    let after=effect(s,&new)?;
    if !after.empty&&!after.reachable{return Err("Proposed chord has missing physical triggers".into())}
    // A shared trigger can change longest-chord/shadow behavior. Refuse both
    // editing and deleting overlapping slots until explicit multi-chord proof.
    for (i,other) in s.combos.iter().enumerate(){
        if i==usize::from(slot)||empty(other){continue}
        if other.actions.iter().any(|a|old.actions.iter().chain(new.actions.iter()).any(|b|exact(a,b))){
            return Err("Overlapping combo trigger needs a multi-chord review".into())
        }
    }
    let mut table=s.combos.clone();table[usize::from(slot)]=new.clone();
    Ok(Proof{
        review:Review{slot,before,after,preserves_other_slots:true,definitions_are_action_based:true,
            warning:"Action-based chords can activate while typing or gaming. Reachable means each trigger has one physical key, not a timing guarantee. Confirm exact keys and output before any write."},
        before_binding:s.binding.clone(),before_context:context(s),before_table:json!(s.combos),after_table:json!(table),candidate:new
    })
}
impl Proof{
    /// Owner-only candidate from the exact validated draft, never raw client data.
    pub(crate) fn candidate(&self)->Combo{self.candidate.clone()}
    pub(crate) fn unlocked_precondition_matches(&self,s:&Snapshot)->bool{
        if s.locked||s.unlocking{return false}
        let mut locked=s.clone();locked.locked=true;
        self.precondition_matches(&locked)
    }
    pub fn precondition_matches(&self,s:&Snapshot)->bool{
        validate_snapshot(s).is_ok()&&self.before_binding==s.binding&&self.before_context==context(s)&&self.before_table==json!(s.combos)
    }
    /// This does not establish a successful transaction or reboot persistence.
    /// The future owner must separately prove one setter acknowledged and exact
    /// readback before declaring success. Final locked snapshot, same session.
    pub fn postcondition_matches(&self,s:&Snapshot)->bool{
        validate_snapshot(s).is_ok()&&self.before_binding.same_session(&s.binding)&&
        s.binding.capture_id>=self.before_binding.capture_id&&self.before_context==context(s)&&self.after_table==json!(s.combos)
    }
}
