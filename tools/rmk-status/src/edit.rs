//! Explicit, bounded single ordinary-HID edit transaction on a shared Rynk
//! session. No bulk writes, resets, bonds, boot commands or raw matrix reads.
use super::*;
use rynk::rmk_types::{
    action::{Action,KeyAction}, combo::Combo, fork::Fork, keycode::{HidKeyCode,KeyCode},
    protocol::rynk::LockStatus,
};
use std::sync::atomic::{AtomicU64,Ordering};
use std::time::{Instant,SystemTime,UNIX_EPOCH};

const PREVIEW_TTL:Duration=Duration::from_secs(60);
const UNLOCK_TIMEOUT:Duration=Duration::from_secs(20);
const UNLOCK_POLL:Duration=Duration::from_millis(150);
const GUARD_TIMEOUT:Duration=Duration::from_secs(30);
const WRITE_TIMEOUT:Duration=Duration::from_secs(8);
const RELOCK_WINDOW:Duration=Duration::from_millis(1000);
const RELOCK_STATUS_POLL:Duration=Duration::from_millis(100);
static NEXT_TOKEN:AtomicU64=AtomicU64::new(1);

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize)]
pub(super) struct Position { pub layer:u8,pub row:u8,pub col:u8 }

#[derive(Clone)]
pub(super) struct Guard {
    old:KeyAction, lock:LockStatus, storage:bool, physical:bool, num_layers:u8, combos:Vec<Combo>, forks:Vec<Fork>,
    ble_enabled:bool,num_ble_profiles:u8,
}
pub(super) struct Preview {
    token:String, deadline:Instant, position:Position, old:KeyAction,new:KeyAction,
    challenge:Vec<(u8,u8)>,
    layer_proof:Option<Value>,
    exact_inverse:bool,
    combo_proof:Option<Value>,
}
pub(super) struct UndoReceipt{position:Position,created:KeyAction,previous:KeyAction,expected_snapshot:Value}
impl UndoReceipt{
    fn matches(&self,p:Position,old:KeyAction,new:KeyAction)->bool{
        self.position==p&&exact(self.created,old)&&exact(self.previous,new)
    }
}
// Backend-private receipt; generated from the exact pre-write checked map,
// not the GUI request. The bound owner keeps it only after verified success.
pub(super) fn new_momentary_undo(p:&Preview)->Option<UndoReceipt>{
    if p.position.layer!=0||!ordinary(p.old)||!matches!(p.new,KeyAction::Single(Action::LayerOn(_))){return None}
    let mut expected_snapshot=p.layer_proof.clone()?;
    let rows=usize::try_from(expected_snapshot["rows"].as_u64()?).ok()?;
    let cols=usize::try_from(expected_snapshot["cols"].as_u64()?).ok()?;
    let index=(usize::from(p.position.layer)*rows+usize::from(p.position.row))*cols+usize::from(p.position.col);
    let at=expected_snapshot["actions"].as_array_mut()?.get_mut(index)?;
    if *at!=json!(p.old){return None}
    *at=json!(p.new);
    Some(UndoReceipt{position:p.position,created:p.new,previous:p.old,expected_snapshot})
}
pub(super) struct ApplyResult { pub reply:Value, pub reconnect:bool }

pub(super) fn rejected(reason:impl Into<String>)->Value {
    json!({"ok":false,"error":reason.into(),"write_attempted":false})
}

// Explicit list, not arbitrary HID values, modifiers, system controls or
// parsed debug strings. Serde decodes the exact pinned HID enum variant.
fn ordinary_hid(name:&str)->Option<HidKeyCode> {
    let letter=name.len()==1 && name.as_bytes()[0].is_ascii_uppercase();
    let digit=name.strip_prefix("Kc").is_some_and(|s|s.len()==1 && s.as_bytes()[0].is_ascii_digit());
    let other=matches!(name,"Enter"|"Escape"|"Backspace"|"Tab"|"Space"|"Minus"|"Equal"|
        "LeftBracket"|"RightBracket"|"Backslash"|"Semicolon"|"Quote"|"Grave"|"Comma"|
        "Dot"|"Slash"|"Insert"|"Home"|"PageUp"|"Delete"|"End"|"PageDown"|
        "Right"|"Left"|"Down"|"Up"|"F1"|"F2"|"F3"|"F4"|"F5"|"F6"|"F7"|
        "F8"|"F9"|"F10"|"F11"|"F12");
    if !(letter||digit||other) {return None}
    serde_json::from_value(Value::String(name.into())).ok()
}
pub(super) fn replacement(name:&str)->Option<KeyAction> {
    Some(KeyAction::Single(Action::Key(KeyCode::Hid(ordinary_hid(name)?))))
}
// Only the versioned bound editor accepts these additional candidate tokens.
pub(super) fn bound_replacement(name:&str)->Option<KeyAction>{
    if name=="Transparent"{return Some(KeyAction::Transparent)}
    if let Some(s)=name.strip_prefix("LayerOn:"){
        let n=s.parse::<u8>().ok()?;
        if n==0||n.to_string()!=s{return None}
        return Some(KeyAction::Single(Action::LayerOn(n)))
    }
    replacement(name)
}
#[derive(Clone)]
pub(super) struct LayerSnapshot {
    rows:u8,cols:u8,layers:u8,default_layer:u8,current_layer:u8,actions:Vec<KeyAction>,
    indirect_empty:bool,physical_positions:Vec<(u8,u8)>,
}
impl LayerSnapshot{
    fn at(&self,p:Position)->Option<KeyAction>{
        if p.layer>=self.layers||p.row>=self.rows||p.col>=self.cols{return None}
        self.actions.get((usize::from(p.layer)*usize::from(self.rows)+usize::from(p.row))*usize::from(self.cols)+usize::from(p.col)).copied()
    }
}
fn layer_proof(p:Position,new:KeyAction,g:&Guard,s:&LayerSnapshot,allow_exact_inverse:bool)->Result<Value,String>{
    let physical:std::collections::BTreeSet<_>=s.physical_positions.iter().copied().collect();
    if physical.len()!=s.physical_positions.len()||!physical.contains(&(p.row,p.col))||physical.iter().any(|&(r,c)|r>=s.rows||c>=s.cols)||
        !s.indirect_empty||s.default_layer!=0||s.current_layer!=0||s.layers!=g.num_layers||
        s.at(p).is_none_or(|old|!exact(old,g.old))||
        s.actions.len()!=usize::from(s.rows)*usize::from(s.cols)*usize::from(s.layers){
        return Err("Layer edits require a complete simple keymap, no macros/Morse and inactive layers".into())
    }
    // Only a momentary hold route from base, or transparent/HID in a
    // nondefault allocated slot. Never remove/replace a layer hold route.
    let (target,remove)=match (p.layer,g.old,new){
        (0,old,KeyAction::Single(Action::LayerOn(n))) if ordinary(old)&&n>0&&n<s.layers=>(Some(n),None),
        (0,KeyAction::Single(Action::LayerOn(n)),new) if ordinary(new)&&n>0&&n<s.layers=>(None,Some(n)),
        (l,KeyAction::Transparent,new) if l>0&&ordinary(new)=>(None,None),
        (l,old,KeyAction::Transparent) if l>0&&ordinary(old)=>(None,None),
        _=>return Err("Only base momentary layer holds and allocated transparent/HID slots are supported".into())
    };
    let mut alternate=0;
    // Require the current board to be a simple HID/transparent/momentary
    // map. Unknown nested, sticky, tap-hold, toggle or default-layer actions
    // are not inferred or modified by this first layer-edit policy.
    for l in 0..s.layers {for r in 0..s.rows {for c in 0..s.cols{
        let q=Position{layer:l,row:r,col:c};
        let a=s.at(q).ok_or("Incomplete keymap")?;
        match a{
            KeyAction::No|KeyAction::Transparent|KeyAction::Single(Action::Key(KeyCode::Hid(_)))=>{},
            KeyAction::Single(Action::LayerOn(n)) if l==0&&n>0&&n<s.layers=>{
                if !physical.contains(&(r,c))||g.lock.key_positions.iter().any(|&(kr,kc)|kr==r&&kc==c){return Err("Momentary route is nonphysical or overlaps protected challenge".into())}
                for higher in 1..s.layers{
                    if s.at(Position{layer:higher,..q})!=Some(KeyAction::Transparent){return Err("Existing momentary hold route is covered; layer edits refused".into())}
                }
                if p.row==r&&p.col==c{
                    if !(p.layer==0&&remove==Some(n)){return Err("Existing momentary hold position is protected on every layer".into())}
                }else if remove==Some(n){alternate+=1;}
            },
            _=>return Err("Complex or ambiguous keymap action; layer edits refused".into())
        }
    }}}
    let base=s.at(Position{layer:0,..p}).ok_or("Missing base action")?;
    if remove.is_some(){
        if alternate==0&&!allow_exact_inverse{return Err("Cannot remove the last verified hold; restore an unchanged same-session creation exactly or keep another verified hold".into())}
        if !matches!(base,KeyAction::Single(Action::LayerOn(n)) if Some(n)==remove){return Err("Momentary route changed".into())}
    }else if !ordinary(base){return Err("Layer edit requires an ordinary HID base position".into())}
    if target.is_some(){
        // Keep all higher layer slots transparent at the hold coordinate; we
        // never edit that physical route in a subsequent higher layer.
        if (1..s.layers).any(|l|s.at(Position{layer:l,..p})!=Some(KeyAction::Transparent)){
            return Err("Momentary hold key must be transparent on every higher layer".into())
        }
    }
    // All possible simple fallthrough actions at this physical coordinate
    // plus old/new are checked against active combo/fork references.
    let mut refs=vec![g.old,new];
    for l in 0..s.layers{if let Some(a)=s.at(Position{layer:l,..p}){
        if !matches!(a,KeyAction::No|KeyAction::Transparent){refs.push(a)}
    }}
    for combo in &g.combos {
        if combo.actions.is_empty()&&exact(combo.output,KeyAction::No)&&combo.layer.is_none(){continue}
        if refs.iter().any(|a|combo.actions.contains(a)||combo.output==*a){return Err("Layer action or fallthrough is referenced by a combo".into())}
    }
    for fork in &g.forks{
        if *fork==Fork::empty(){continue}
        if refs.iter().any(|a|[fork.trigger,fork.positive_output,fork.negative_output].contains(a)){return Err("Layer action or fallthrough is referenced by a fork".into())}
    }
    Ok(json!({"rows":s.rows,"cols":s.cols,"layers":s.layers,"default":s.default_layer,"current":s.current_layer,
        "actions":s.actions,"physical_positions":s.physical_positions,"combos":g.combos,"forks":g.forks}))
}
fn needs_layer_proof(old:KeyAction,new:KeyAction)->bool{
    matches!(old,KeyAction::Transparent|KeyAction::Single(Action::LayerOn(_)))||
    matches!(new,KeyAction::Transparent|KeyAction::Single(Action::LayerOn(_)))
}
fn ordinary(action:KeyAction)->bool {
    if let KeyAction::Single(Action::Key(KeyCode::Hid(h)))=action {
        serde_json::to_value(h).ok().and_then(|v|v.as_str().and_then(ordinary_hid)).is_some()
    } else {false}
}
// KeyAction PartialEq intentionally ignores tap-hold/sticky profile indices.
// Compare complete serialized representation for transaction/readback identity.
fn exact(a:KeyAction,b:KeyAction)->bool {
    serde_json::to_value(a).ok().zip(serde_json::to_value(b).ok()).is_some_and(|(a,b)|a==b)
}
fn challenge(lock:&LockStatus)->Vec<(u8,u8)> {lock.key_positions.iter().copied().collect()}

fn validate_prerequisites(position:Position,g:&Guard)->Result<(),String> {
    if !g.storage {return Err("Persistent storage is not enabled".into())}
    if !g.physical {return Err("Selected matrix coordinate is not a key in the device's default physical layout".into())}
    if !g.lock.locked || g.lock.unlocking || g.lock.key_positions.is_empty() {
        return Err("A fresh locked physical challenge is required; no editing on an insecure or already-unlocked session".into())
    }
    if g.lock.key_positions.iter().any(|&(r,c)|r==position.row && c==position.col) {
        return Err("Physical unlock challenge keys are protected on every layer".into())
    }
    Ok(())
}

fn validate(position:Position,new:KeyAction,g:&Guard)->Result<(),String> {
    validate_prerequisites(position,g)?;
    if !ordinary(g.old)||!ordinary(new) {return Err("Only ordinary single HID key replacements are supported".into())}
    if exact(g.old,new) {return Err("Old and new action are identical".into())}
    for combo in &g.combos {
        // Combo identity intentionally matches actions (not coordinates).
        // Conservative: block both trigger and output references on all layers.
        if combo.actions.iter().any(|a|*a==g.old||*a==new) || combo.output==g.old || combo.output==new {
            return Err("Old or replacement action is referenced by a combo; edit refused".into())
        }
    }
    if g.forks.iter().any(|f| f.trigger==g.old||f.trigger==new) {
        return Err("Old or replacement action triggers a fork; edit refused".into())
    }
    Ok(())
}

// Separate advanced read-only map proof. It is deliberately limited to
// simple base HID maps (higher allocated slots must still be transparent).
#[derive(Clone)]
pub(super) struct ComboMap{
    rows:u8,cols:u8,layers:u8,default_layer:u8,current_layer:u8,
    physical:Vec<(u8,u8)>,actions:Vec<KeyAction>,indirect_empty:bool
}
impl ComboMap{
    fn index(&self,p:Position)->Option<usize>{
        (p.layer<self.layers&&p.row<self.rows&&p.col<self.cols).then(||
            (usize::from(p.layer)*usize::from(self.rows)+usize::from(p.row))*usize::from(self.cols)+usize::from(p.col))
    }
    fn at(&self,p:Position)->Option<KeyAction>{self.actions.get(self.index(p)?).copied()}
}
fn combo_map_proof(g:&Guard,s:&ComboMap)->Value{
    json!({"rows":s.rows,"cols":s.cols,"layers":s.layers,"default":s.default_layer,
        "current":s.current_layer,"physical":s.physical,"actions":s.actions,
        "combos":g.combos,"forks":g.forks,"ble_enabled":g.ble_enabled,"ble_profiles":g.num_ble_profiles})
}
fn active_combo(c:&Combo)->bool{
    !(c.actions.is_empty()&&exact(c.output,KeyAction::No)&&c.layer.is_none())
}
fn combo_preserve_effect(p:Position,new:KeyAction,g:&Guard,s:&ComboMap)->Result<(Value,String),String>{
    if p.layer!=0||!ordinary(g.old)||!ordinary(new)||exact(g.old,new)||
        !s.indirect_empty||s.current_layer!=0||s.default_layer!=0||s.layers!=g.num_layers||
        s.actions.len()!=usize::from(s.rows)*usize::from(s.cols)*usize::from(s.layers)||
        s.at(p).is_none_or(|a|!exact(a,g.old)){
        return Err("Combo review requires a complete simple base map, unchanged selection and inactive layers".into())
    }
    let physical:std::collections::BTreeSet<_>=s.physical.iter().copied().collect();
    if physical.len()!=s.physical.len()||!physical.contains(&(p.row,p.col))||
        physical.iter().any(|&(r,c)|r>=s.rows||c>=s.cols)||
        g.forks.iter().any(|f|*f!=Fork::empty()){
        return Err("Physical map or fork configuration is ambiguous; no combo edit".into())
    }
    // No layer reachability inference. Every physical base key must be one
    // HID key and all higher physical slots transparent; holes may be No.
    for l in 0..s.layers{for r in 0..s.rows{for c in 0..s.cols{
        let a=s.at(Position{layer:l,row:r,col:c}).ok_or("Incomplete combo map")?;
        if physical.contains(&(r,c)){
            if l==0&&!matches!(a,KeyAction::Single(Action::Key(KeyCode::Hid(_))))||l>0&&a!=KeyAction::Transparent{
                return Err("Complex/active layer mapping cannot be safely reviewed".into())
            }
        }else if !matches!(a,KeyAction::No|KeyAction::Transparent){return Err("Nonphysical action in combo map".into())}
    }}}
    let affected=g.combos.iter().enumerate().filter(|(_,c)|active_combo(c)&&
        (c.actions.contains(&g.old)||c.actions.contains(&new)||c.output==g.old||c.output==new)).collect::<Vec<_>>();
    if affected.is_empty()||affected.len()>8{return Err("Use ordinary edit, or review a smaller unambiguous combo set".into())}
    let mut report=String::from("Review affected live combos. Their definitions will remain unchanged. This changes one key only.");
    for (i,c) in affected{
        if c.layer.is_some_and(|l|l!=0)||c.actions.len()<2||c.actions.iter().any(|a|!ordinary(*a))||
            !(ordinary(c.output)||matches!(c.output,KeyAction::Single(Action::User(n)) if g.ble_enabled&&n<g.num_ble_profiles)){
            return Err(format!("Combo slot {i} has unsupported layer/trigger/output; no advanced edit"))
        }
        if g.lock.key_positions.iter().any(|&(row,col)|s.at(Position{layer:0,row,col}).is_some_and(|a|c.actions.contains(&a))){return Err(format!("Combo slot {i} overlaps the physical unlock challenge; no advanced edit"))}
        if c.actions.iter().enumerate().any(|(n,a)|c.actions[..n].contains(a)){
            return Err(format!("Combo slot {i} has duplicate trigger actions; no advanced edit"))
        }
        if g.combos.iter().enumerate().any(|(j,other)|j!=i&&active_combo(other)&&other.actions.iter().any(|a|c.actions.contains(a))){
            return Err(format!("Combo slot {i} overlaps another combo trigger; no advanced edit"))
        }
        let mut before=true;let mut after=true;let mut counts=Vec::new();
        for &trigger in &c.actions{
            let mut a=0;let mut b=0;
            for &(r,col) in &physical{
                let q=Position{layer:0,row:r,col};
                let old=s.at(q).ok_or("Missing physical trigger")?;
                if exact(old,trigger){a+=1}
                if exact(if q==p{new}else{old},trigger){b+=1}
            }
            if a>1||b>1{return Err(format!("Combo slot {i} has ambiguous duplicate physical trigger; no advanced edit"))}
            before&=a==1;after&=b==1;
            counts.push(format!("{} {a}→{b}",action_label(trigger,g)));
        }
        let scope=c.layer.map_or("all layers".into(),|l|format!("layer {l}"));
        let triggers=c.actions.iter().map(|&a|action_label(a,g)).collect::<Vec<_>>().join(" + ");
        report.push_str(&format!("\nCombo slot {i} ({scope}): {triggers} → {}. Trigger counts: {}. {} → {}.",action_label(c.output,g),counts.join(", "),if before{"reachable"}else{"unreachable"},if after{"reachable"}else{"unreachable"}));
    }
    report.push_str("\nA newly reachable chord may activate during ordinary typing or gaming. Confirm only if this matches your intended behavior.");
    if report.len()>3500{return Err("Combo review too large for explicit confirmation".into())}
    Ok((combo_map_proof(g,s),report))
}
pub(super) trait EditLink {
    async fn guard(&self,p:Position)->Result<Guard,String>;
    async fn layer_snapshot(&self)->Result<LayerSnapshot,String>{Err("Layer snapshot unavailable".into())}
    async fn combo_map(&self)->Result<ComboMap,String>{Err("Combo map unavailable".into())}
    async fn read_key(&self,p:Position)->Result<KeyAction,String>;
    async fn unlock_poll(&self)->Result<LockStatus,String>;
    async fn lock(&self)->Result<(),String>;
    async fn lock_status(&self)->Result<LockStatus,String>;
    async fn write_key_once(&self,p:Position,new:KeyAction)->Result<(),String>;
}
impl EditLink for Client {
    async fn guard(&self,p:Position)->Result<Guard,String> {
        tokio::time::timeout(GUARD_TIMEOUT,async {
            let caps=self.get_capabilities().await.map_err(|e|e.to_string())?;
            if p.layer>=caps.num_layers||p.row>=caps.num_rows||p.col>=caps.num_cols {
                return Err("Key coordinate out of range".into())
            }
            if caps.max_forks>32 {return Err("Fork count exceeds inspection bound".into())}
            let lock=self.get_lock_status().await.map_err(|e|e.to_string())?;
            let layout=self.get_layout().await.map_err(|e|e.to_string())?;
            let physical=layout.variants.get(layout.default_variant as usize)
                .is_some_and(|v|v.keys.iter().any(|k|k.row==p.row&&k.col==p.col));
            let old=self.get_key(p.layer,p.row,p.col).await.map_err(|e|e.to_string())?;
            let combos=self.read_all_combos().await.map_err(|e|e.to_string())?;
            if combos.len()!=caps.max_combos as usize {return Err("Incomplete combo snapshot".into())}
            let mut forks=Vec::with_capacity(caps.max_forks as usize);
            for n in 0..caps.max_forks {forks.push(self.get_fork(n).await.map_err(|e|e.to_string())?);}
            Ok(Guard{old,lock,storage:caps.storage_enabled,physical,num_layers:caps.num_layers,combos,forks,ble_enabled:caps.ble_enabled,num_ble_profiles:caps.num_ble_profiles})
        }).await.map_err(|_|"Edit guard read timed out".to_string())?
    }
    async fn layer_snapshot(&self)->Result<LayerSnapshot,String>{
        tokio::time::timeout(GUARD_TIMEOUT,async{
            let caps=self.get_capabilities().await.map_err(|e|e.to_string())?;
            let count=usize::from(caps.num_layers)*usize::from(caps.num_rows)*usize::from(caps.num_cols);
            if caps.is_split||caps.num_encoders!=0||caps.num_layers<2||caps.num_layers>8||count==0||count>256||
                caps.max_macros>32||caps.max_morses>32||!caps.bulk_transfer_supported{return Err("Layer snapshot exceeds first safe editor scope".into())}
            let layout=self.get_layout().await.map_err(|e|e.to_string())?;
            let physical_positions=layout.variants.get(layout.default_variant as usize).ok_or("Missing default physical layout")?.keys.iter().map(|k|(k.row,k.col)).collect();
            let default_layer=self.get_default_layer().await.map_err(|e|e.to_string())?;
            let current_layer=self.get_current_layer().await.map_err(|e|e.to_string())?;
            let actions=self.read_all_keymap().await.map_err(|e|e.to_string())?;
            if actions.len()!=count{return Err("Incomplete layer map".into())}
            let morses=self.read_all_morses().await.map_err(|e|e.to_string())?;
            if morses.len()!=usize::from(caps.max_morses)||morses.iter().any(|m|!m.actions.is_empty()){return Err("Morse configuration exists or is incomplete".into())}
            for i in 0..caps.max_macros{
                let m=self.get_macro(i).await.map_err(|e|e.to_string())?;
                if !m.as_bytes().is_empty(){return Err("Macro configuration exists; layer edits are unavailable".into())}
            }
            Ok(LayerSnapshot{rows:caps.num_rows,cols:caps.num_cols,layers:caps.num_layers,default_layer,current_layer,actions,indirect_empty:true,physical_positions})
        }).await.map_err(|_|"Layer snapshot read timed out".to_string())?
    }
    async fn combo_map(&self)->Result<ComboMap,String>{
        tokio::time::timeout(GUARD_TIMEOUT,async{
            let caps=self.get_capabilities().await.map_err(|e|e.to_string())?;
            let count=usize::from(caps.num_layers)*usize::from(caps.num_rows)*usize::from(caps.num_cols);
            if caps.is_split||caps.num_encoders!=0||caps.num_layers==0||caps.num_layers>8||count==0||count>256||
                caps.max_macros>32||caps.max_morses>32||!caps.bulk_transfer_supported{return Err("Combo proof exceeds safe map scope".into())}
            let layout=self.get_layout().await.map_err(|e|e.to_string())?;
            let physical=layout.variants.get(layout.default_variant as usize).ok_or("Missing physical layout")?.keys.iter().map(|k|(k.row,k.col)).collect();
            let default_layer=self.get_default_layer().await.map_err(|e|e.to_string())?;
            let current_layer=self.get_current_layer().await.map_err(|e|e.to_string())?;
            let actions=self.read_all_keymap().await.map_err(|e|e.to_string())?;
            if actions.len()!=count{return Err("Incomplete combo map".into())}
            let morses=self.read_all_morses().await.map_err(|e|e.to_string())?;
            if morses.len()!=usize::from(caps.max_morses)||morses.iter().any(|m|!m.actions.is_empty()){return Err("Morse configuration exists or is incomplete".into())}
            for i in 0..caps.max_macros{
                if !self.get_macro(i).await.map_err(|e|e.to_string())?.as_bytes().is_empty(){return Err("Macro configuration exists; no advanced combo edit".into())}
            }
            Ok(ComboMap{rows:caps.num_rows,cols:caps.num_cols,layers:caps.num_layers,default_layer,current_layer,physical,actions,indirect_empty:true})
        }).await.map_err(|_|"Combo map read timed out".to_string())?
    }
    async fn read_key(&self,p:Position)->Result<KeyAction,String> {required(self.get_key(p.layer,p.row,p.col)).await}
    async fn unlock_poll(&self)->Result<LockStatus,String> {required(Client::unlock_poll(self)).await}
    async fn lock(&self)->Result<(),String> {required(Client::lock(self)).await}
    async fn lock_status(&self)->Result<LockStatus,String> {required(self.get_lock_status()).await}
    async fn write_key_once(&self,p:Position,new:KeyAction)->Result<(),String> {
        tokio::time::timeout(WRITE_TIMEOUT,self.set_key(p.layer,p.row,p.col,new)).await
            .map_err(|_|"SetKeyAction timed out".to_string())?.map_err(|e|e.to_string())
    }
}


pub(super) fn plan_rejected(code:&str)->Value {
    json!({"ok":false,"stage":"plan","eligible":false,"error_code":code,
        "write_attempted":false,"apply_authorized":false})
}

// A read-only eligibility check: reuse exactly the existing guarded-edit
// snapshot and validation. Do NOT create Preview/token/pending state, arm
// physical unlock, invoke the setter, or call lock. A positive receipt is
// only a candidate diff for human review, not permission to apply it.
pub(super) async fn read_only_plan<L:EditLink>(link:&L,p:Position,expected:KeyAction,new:KeyAction)->Value {
    let g=match link.guard(p).await {
        Ok(g)=>g,
        Err(reason)=>return plan_rejected(match reason.as_str(){
            "Key coordinate out of range"=>"INVALID_POSITION",
            "Fork count exceeds inspection bound"=>"GUARD_LIMIT",
            "Incomplete combo snapshot"=>"GUARD_INCOMPLETE",
            "Edit guard read timed out"=>"GUARD_TIMEOUT",
            _=>"GUARD_UNAVAILABLE"
        })
    };
    if !exact(g.old,expected){return plan_rejected("EXPECTED_OLD_MISMATCH")}
    if let Err(reason)=validate(p,new,&g) {
        // Stable non-sensitive codes only. Never forward transport errors or
        // combo/fork/challenge contents to the agent.
        return plan_rejected(match reason.as_str(){
            "Persistent storage is not enabled"=>"STORAGE_UNAVAILABLE",
            "Selected matrix coordinate is not a key in the device's default physical layout"=>"NOT_PHYSICAL_POSITION",
            "A fresh locked physical challenge is required; no editing on an insecure or already-unlocked session"=>"FRESH_LOCK_REQUIRED",
            "Physical unlock challenge keys are protected on every layer"=>"PROTECTED_POSITION",
            "Only ordinary single HID key replacements are supported"=>"UNSUPPORTED_ACTION",
            "Old and new action are identical"=>"UNCHANGED_ACTION",
            "Old or replacement action is referenced by a combo; edit refused"=>"COMBO_REFERENCE",
            "Old or replacement action triggers a fork; edit refused"=>"FORK_REFERENCE",
            _=>"GUARD_REJECTED"
        })
    }
    json!({"ok":true,"stage":"plan","eligible":true,"position":p,
        "old_action":g.old,"new_action":new,"write_attempted":false,"apply_authorized":false,
        "physical_confirmation_required":true,"requires_manual_bound_owner":true})
}

// Layer plans are a separate typed read-only policy. Ordinary edit preview/apply
// retain exactly their existing allowlist and never call these functions.
pub(super) fn layer_plan_action(name:&str,allow_old_hid:bool)->Option<KeyAction> {
    match name {
        "No"=>Some(KeyAction::No),
        "Transparent"=>Some(KeyAction::Transparent),
        _=>{
            if let Some(raw)=name.strip_prefix("LayerOn:") {
                if raw.is_empty()||raw.len()>3||!raw.bytes().all(|b|b.is_ascii_digit())||
                    (raw.len()>1&&raw.starts_with('0')) {return None}
                return Some(KeyAction::Single(Action::LayerOn(raw.parse::<u8>().ok()?)))
            }
            if allow_old_hid {return replacement(name.strip_prefix("Hid:")?)}
            None
        }
    }
}
fn layer_action(action:KeyAction)->bool {
    matches!(action,KeyAction::No|KeyAction::Transparent|KeyAction::Single(Action::LayerOn(_)))
}
fn layer_target_in_bounds(action:KeyAction,layers:u8)->bool {
    match action {KeyAction::Single(Action::LayerOn(n))=>n<layers,_=>true}
}

fn layer_plan_guard_code(position:Position,new:KeyAction,g:&Guard)->Result<(),&'static str> {
    validate_prerequisites(position,g).map_err(|reason| match reason.as_str(){
        "Persistent storage is not enabled"=>"STORAGE_UNAVAILABLE",
        "Selected matrix coordinate is not a key in the device's default physical layout"=>"NOT_PHYSICAL_POSITION",
        "A fresh locked physical challenge is required; no editing on an insecure or already-unlocked session"=>"FRESH_LOCK_REQUIRED",
        "Physical unlock challenge keys are protected on every layer"=>"PROTECTED_POSITION",
        _=>"GUARD_REJECTED"
    })?;
    if !(ordinary(g.old)||layer_action(g.old))||!layer_action(new){return Err("UNSUPPORTED_ACTION")}
    if position.layer>=g.num_layers{return Err("INVALID_POSITION")}
    if !layer_target_in_bounds(g.old,g.num_layers)||!layer_target_in_bounds(new,g.num_layers){
        return Err("LAYER_TARGET_OUT_OF_RANGE")
    }
    if exact(g.old,new){return Err("UNCHANGED_ACTION")}
    for combo in &g.combos {
        // Exact empty sentinel, not merely a No output: an active combo
        // with No output still has real trigger dependencies.
        if combo.actions.is_empty()&&exact(combo.output,KeyAction::No)&&combo.layer.is_none(){continue}
        if combo.actions.iter().any(|a|*a==g.old||*a==new)||combo.output==g.old||combo.output==new{
            return Err("COMBO_REFERENCE")
        }
    }
    for fork in &g.forks {
        // Equality with the all-No exact empty sentinel is safe: no
        // TapHold/Sticky comparison can match those KeyAction variants.
        if *fork==Fork::empty(){continue}
        // Include both outputs as well as trigger for the layer policy.
        if [fork.trigger,fork.positive_output,fork.negative_output].iter().any(|a|*a==g.old||*a==new){
            return Err("FORK_REFERENCE")
        }
    }
    Ok(())
}

pub(super) async fn read_only_layer_plan<L:EditLink>(link:&L,p:Position,expected:KeyAction,new:KeyAction)->Value {
    let g=match link.guard(p).await {
        Ok(g)=>g,
        Err(reason)=>return plan_rejected(match reason.as_str(){
            "Key coordinate out of range"=>"INVALID_POSITION",
            "Fork count exceeds inspection bound"=>"GUARD_LIMIT",
            "Incomplete combo snapshot"=>"GUARD_INCOMPLETE",
            "Edit guard read timed out"=>"GUARD_TIMEOUT",
            _=>"GUARD_UNAVAILABLE"
        })
    };
    if !exact(g.old,expected){return plan_rejected("EXPECTED_OLD_MISMATCH")}
    if let Err(code)=layer_plan_guard_code(p,new,&g){return plan_rejected(code)}
    // Guard eligibility is NOT proof of reachability or future apply
    // safety. No entire keymap, macro, Morse or indirect route scan.
    let mut warnings=vec!["ROUTE_REACHABILITY_NOT_ANALYZED","INDIRECT_REFERENCES_NOT_VERIFIED"];
    if matches!(g.old,KeyAction::Single(Action::LayerOn(_))){warnings.push("MAY_REMOVE_LAYER_HOLD_ROUTE")}
    if matches!(g.old,KeyAction::Transparent)||matches!(new,KeyAction::Transparent){warnings.push("TRANSPARENT_FALLTHROUGH_CHANGED")}
    if matches!(new,KeyAction::No){warnings.push("NO_BLOCKS_FALLTHROUGH")}
    if matches!(new,KeyAction::Single(Action::LayerOn(n)) if n==p.layer){warnings.push("SELF_LAYER_HOLD")}
    json!({"ok":true,"stage":"plan","plan_kind":"existing-layer-action","eligible":true,
        "position":p,"old_action":g.old,"new_action":new,"compiled_layer_count":g.num_layers,
        "write_attempted":false,"apply_authorized":false,"layer_apply_supported":false,
        "route_verified":false,"indirect_references_verified":false,"warnings":warnings})
}

// Human-readable exact live typed reference details, never inferred from a
// configured source profile or from a firmware product name. Read-only
// agent eligibility still receives stable code; only opted-in bound owner
// rejection explains the actual live combination.
fn action_label(a:KeyAction,g:&Guard)->String{
    match a{
        KeyAction::Single(Action::Key(KeyCode::Hid(h)))=>serde_json::to_value(h).ok().and_then(|v|v.as_str().map(str::to_owned)).unwrap_or_else(||"HID action".into()),
        KeyAction::Single(Action::User(n)) if g.ble_enabled&&n<g.num_ble_profiles=>format!("User({n}) · BLE profile {n} (zero-based; hold 5s may re-pair)"),
        KeyAction::Single(Action::User(n))=>format!("User({n})"),
        KeyAction::Single(Action::LayerOn(n))=>format!("Hold layer {n}"),
        KeyAction::No=>"No action".into(),
        KeyAction::Transparent=>"Transparent".into(),
        _=>serde_json::to_string(&a).unwrap_or_else(|_|"Unknown typed action".into()).chars().take(150).collect(),
    }
}
fn combo_reference_reason(g:&Guard,new:KeyAction)->String{
    let mut affected=Vec::new();
    for (index,combo) in g.combos.iter().enumerate(){
        if combo.actions.is_empty()&&exact(combo.output,KeyAction::No)&&combo.layer.is_none(){continue}
        let mut roles=Vec::new();
        if combo.actions.contains(&g.old){roles.push("current action is a trigger")}
        if combo.actions.contains(&new){roles.push("proposed action is a trigger")}
        if combo.output==g.old{roles.push("current action is the output")}
        if combo.output==new{roles.push("proposed action is the output")}
        if roles.is_empty(){continue}
        let triggers=combo.actions.iter().map(|&a|action_label(a,g)).collect::<Vec<_>>().join(" + ");
        let scope=combo.layer.map_or("all layers".into(),|n|format!("layer {n}"));
        let output=action_label(combo.output,g);
        affected.push(format!("Combo slot {index} ({scope}): {triggers} → {output}. {}.",roles.join("; ")));
    }
    let mut reason=String::from("Change refused: live combo references this key action. No write attempted.");
    let count=affected.len();
    for line in &affected{
        if reason.len()+line.len()+1>3500{break}
        reason.push('\n');reason.push_str(line);
    }
    reason.push_str(&format!("\n{count} matching combo slot(s). Changing a trigger can enable/disable or change a chord. A combo may fire during normal typing (including gaming). Review combo effects before changing this key; automatic combo changes are not available."));
    reason
}
pub(super) async fn preview<L:EditLink>(link:&L,p:Position,new:KeyAction)->Result<(Preview,Value),String> {
    preview_policy(link,p,new,false,None,false,false).await
}
pub(super) async fn preview_bound<L:EditLink>(link:&L,p:Position,new:KeyAction)->Result<(Preview,Value),String>{
    preview_policy(link,p,new,true,None,false,false).await
}
pub(super) async fn preview_bound_with_undo<L:EditLink>(link:&L,p:Position,new:KeyAction,undo:Option<&UndoReceipt>)->Result<(Preview,Value),String>{
    preview_policy(link,p,new,true,undo,false,false).await
}
pub(super) async fn preview_bound_detailed<L:EditLink>(link:&L,p:Position,new:KeyAction)->Result<(Preview,Value),String>{
    preview_bound(link,p,new).await
}
pub(super) async fn preview_combo_preserve<L:EditLink>(link:&L,p:Position,new:KeyAction)->Result<(Preview,Value),String>{
    preview_policy(link,p,new,true,None,true,false).await
}
pub(super) async fn preview_auto_combo<L:EditLink>(link:&L,p:Position,new:KeyAction)->Result<(Preview,Value),String>{
    preview_policy(link,p,new,true,None,false,true).await
}
async fn preview_policy<L:EditLink>(link:&L,p:Position,new:KeyAction,bound:bool,undo:Option<&UndoReceipt>,preserve_combo:bool,auto_review:bool)->Result<(Preview,Value),String>{
    let g=link.guard(p).await?;
    if auto_review&&(p.layer!=0||!ordinary(g.old)||!ordinary(new)){return Err("Automatic combo review requires an ordinary base key and ordinary replacement".into())}
    let mut exact_inverse=false;
    let mut combo_proof=None;
    let mut instruction=String::from("Confirm this token, then hold all reported physical challenge coordinates simultaneously. No change has been made.");
    let proof=if preserve_combo {
        validate_prerequisites(p,&g)?;
        let (review_proof,review)=combo_preserve_effect(p,new,&g,&link.combo_map().await?)?;
        combo_proof=Some(review_proof);instruction=review;None
    }else if bound&&needs_layer_proof(g.old,new){
        validate_prerequisites(p,&g)?;
        let snapshot=link.layer_snapshot().await?;
        if let Some(receipt)=undo.filter(|r|r.matches(p,g.old,new)){
            let candidate=layer_proof(p,new,&g,&snapshot,true)?;
            if candidate==receipt.expected_snapshot{exact_inverse=true;Some(candidate)}
            else{Some(layer_proof(p,new,&g,&snapshot,false)?)}
        }else{Some(layer_proof(p,new,&g,&snapshot,false)?)}
    }else{
        if let Err(reason)=validate(p,new,&g){
            if auto_review&&reason=="Old or replacement action is referenced by a combo; edit refused"{
                let (review_proof,review)=combo_preserve_effect(p,new,&g,&link.combo_map().await?)
                    .map_err(|e|format!("Combo effects cannot be safely reviewed; no write attempted. {e}"))?;
                combo_proof=Some(review_proof);instruction=review;
            }else{return Err(if bound&&reason=="Old or replacement action is referenced by a combo; edit refused"{combo_reference_reason(&g,new)}else{reason});}
        }
        None
    };
    let time=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos();
    let token=format!("{time:x}-{:x}",NEXT_TOKEN.fetch_add(1,Ordering::Relaxed));
    let challenge=challenge(&g.lock);
    let value=json!({"ok":true,"stage":"preview","token":token,"expires_in_seconds":PREVIEW_TTL.as_secs(),
        "position":p,"old_action":g.old,"new_action":new,"challenge":challenge,
        "write_attempted":false,
        "instruction":instruction});
    Ok((Preview{token,deadline:Instant::now()+PREVIEW_TTL,position:p,old:g.old,new,challenge,layer_proof:proof,exact_inverse,combo_proof},value))
}
pub(super) async fn make_preview(client:&Client,p:Position,new:KeyAction)->Result<(Preview,Value),String> {
    preview(client,p,new).await
}
pub(super) fn take_preview(pending:&mut Option<Preview>,token:&str)->Result<Preview,String> {
    let Some(p)=pending.as_ref() else {return Err("No pending preview in this owner session".into())};
    if Instant::now()>=p.deadline {*pending=None;return Err("Preview expired; read it again".into())}
    if p.token!=token {return Err("Confirmation token does not match pending preview".into())}
    Ok(pending.take().expect("preview exists"))
}

async fn physical_unlock<L:EditLink>(link:&L,p:&Preview,cancelled:&impl Fn()->bool)->Result<(),String> {
    let start=Instant::now();
    loop {
        if cancelled() {return Err("Edit cancelled before write".into())}
        if start.elapsed()>=UNLOCK_TIMEOUT {return Err("Physical challenge timed out; no key write attempted".into())}
        let lock=link.unlock_poll().await?;
        if challenge(&lock)!=p.challenge {return Err("Physical challenge changed; edit refused".into())}
        if !lock.locked {
            if lock.remaining_keys!=0 {return Err("Inconsistent physical challenge result".into())}
            return Ok(())
        }
        tokio::time::sleep(UNLOCK_POLL).await;
    }
}
async fn relock<L:EditLink>(link:&L)->bool {
    if link.lock().await.is_err() {return false}
    // The pinned HostLock::lock clears the unlocked bit but a previously
    // armed challenge may remain "unlocking" until its ~500 ms poll window
    // expires. Poll only passive GetLockStatus, never re-arm or retry a write.
    tokio::time::timeout(RELOCK_WINDOW,async {
        loop {
            match link.lock_status().await {
                Ok(s) if s.locked&&!s.unlocking=>return true,
                Ok(s) if s.locked&&s.unlocking=>tokio::time::sleep(RELOCK_STATUS_POLL).await,
                _=>return false
            }
        }
    }).await.unwrap_or(false)
}
pub(super) async fn apply<L:EditLink>(link:&L,p:Preview,cancelled:impl Fn()->bool)->ApplyResult {
    let fail=|e:String,reconnect:bool| ApplyResult{reply:rejected(e),reconnect};
    if cancelled() {return fail("Edit cancelled before write".into(),false)}
    let g=match link.guard(p.position).await {Ok(g)=>g,Err(e)=>return fail(e,false)};
    if !exact(g.old,p.old) {return fail("Current action changed after preview; read it again".into(),false)}
    if challenge(&g.lock)!=p.challenge {return fail("Physical challenge changed after preview".into(),false)}
    if let Some(expected)=p.layer_proof.as_ref(){
        if let Err(e)=validate_prerequisites(p.position,&g){return fail(e,!g.lock.locked||g.lock.unlocking)}
        let result=match link.layer_snapshot().await {Ok(s)=>layer_proof(p.position,p.new,&g,&s,p.exact_inverse),Err(e)=>Err(e)};
        match result{Ok(actual) if &actual==expected=>{},Ok(_)=>return fail("Layer snapshot changed after preview".into(),false),Err(e)=>return fail(e,false)}
    }else if let Some(expected)=p.combo_proof.as_ref(){
        if let Err(e)=validate_prerequisites(p.position,&g){return fail(e,!g.lock.locked||g.lock.unlocking)}
        let result=match link.combo_map().await{Ok(s)=>combo_preserve_effect(p.position,p.new,&g,&s),Err(e)=>Err(e)};
        match result{Ok((actual,_)) if &actual==expected=>{},Ok(_)=>return fail("Combo proof changed after review".into(),false),Err(e)=>return fail(e,false)}
    }else if let Err(e)=validate(p.position,p.new,&g) {return fail(e,!g.lock.locked||g.lock.unlocking)}
    if cancelled() {return fail("Edit cancelled before write".into(),false)}
    // Always relock after arming an attempt, successful or not.
    let mut write_attempted=false;
    let mut readback=None;
    let outcome=async {
        physical_unlock(link,&p,&cancelled).await?;
        if cancelled() {return Err("Edit cancelled before write".into())}
        if !exact(link.read_key(p.position).await?,p.old) {return Err("Current action changed during challenge".into())}
        if let Some(expected)=p.layer_proof.as_ref(){
            let fresh=link.guard(p.position).await?;
            if !fresh.storage||!fresh.physical||fresh.lock.locked||fresh.lock.unlocking||challenge(&fresh.lock)!=p.challenge{return Err("Layer key or physical challenge changed before write".into())}
            if &layer_proof(p.position,p.new,&fresh,&link.layer_snapshot().await?,p.exact_inverse)?!=expected{return Err("Layer snapshot changed during challenge".into())}
        }else if let Some(expected)=p.combo_proof.as_ref(){
            let fresh=link.guard(p.position).await?;
            if !fresh.storage||!fresh.physical||fresh.lock.locked||fresh.lock.unlocking||challenge(&fresh.lock)!=p.challenge{return Err("Physical combo edit challenge changed".into())}
            if &combo_preserve_effect(p.position,p.new,&fresh,&link.combo_map().await?)?.0!=expected{return Err("Combo proof changed during challenge".into())}
        }
        if cancelled() {return Err("Edit cancelled before write".into())}
        write_attempted=true;
        // Exactly one set request. Even a timeout or storage fault can change
        // RAM first in the firmware; read back, never retry blindly.
        let write=link.write_key_once(p.position,p.new).await;
        let after=link.read_key(p.position).await;
        readback=after.as_ref().ok().copied();
        match (write,after) {
            (Ok(()),Ok(v)) if exact(v,p.new)=>{
                if let Some(expected)=p.combo_proof.as_ref(){
                    let fresh=link.guard(p.position).await?;let snapshot=link.combo_map().await?;
                    let mut post=expected.clone();
                    let i=snapshot.index(p.position).ok_or("Post-write physical coordinate missing")?;
                    *post["actions"].as_array_mut().and_then(|a|a.get_mut(i)).ok_or("Post-write proof missing")?=json!(p.new);
                    if !fresh.storage||!fresh.physical||!exact(fresh.old,p.new)||combo_map_proof(&fresh,&snapshot)!=post{return Err("Key write acknowledged but combo definitions or complete map readback changed; outcome indeterminate".into())}
                }
                Ok(())
            },
            (Err(e),_)=>Err(format!("Write result indeterminate: {e}")),
            (Ok(()),Err(e))=>Err(format!("Write acknowledged but readback failed: {e}")),
            (Ok(()),Ok(_))=>Err("Write acknowledged but readback differs".into()),
        }
    }.await;
    let lock_verified=relock(link).await;
    let persistence=if !write_attempted {"not_attempted"} else if outcome.is_ok() {"acknowledged_and_read_back"} else {"indeterminate"};
    let error=outcome.err().or_else(||(!lock_verified).then(||"Relock not verified; owner will reconnect".into()));
    ApplyResult{reply:json!({"ok":error.is_none(),"stage":"apply","position":p.position,
        "old_action":p.old,"new_action":p.new,"write_attempted":write_attempted,"readback_action":readback,
        "persistence":persistence,"lock_verified":lock_verified,"error":error}),reconnect:!lock_verified}
}
pub(super) async fn apply_preview(client:&Client,p:Preview,cancelled:impl Fn()->bool)->ApplyResult {
    apply(client,p,cancelled).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell,RefCell};
    fn hid(n:&str)->KeyAction {replacement(n).unwrap()}
    fn lock_status(locked:bool)->LockStatus {
        LockStatus{locked,unlocking:false,remaining_keys:if locked{2}else{0},key_positions:[(0,2),(0,10)].into_iter().collect()}
    }
    fn fixture()->Guard {Guard{old:hid("A"),lock:lock_status(true),storage:true,physical:true,num_layers:4,combos:vec![],forks:vec![],ble_enabled:true,num_ble_profiles:5}}
    const POS:Position=Position{layer:1,row:2,col:3};
    struct Fake {
        g:Guard,current:Cell<KeyAction>,locked:Cell<bool>,polls:Cell<u32>,
        writes:Cell<u32>,locks:Cell<u32>,fail_write:bool,allow_unlock:bool,fail_lock:bool,armed_reads:Cell<u32>,status_reads:Cell<u32>,layer:RefCell<Option<LayerSnapshot>>,layer_reads:Cell<u32>,change_on_layer_read:Cell<u32>,combo:RefCell<Option<(Position,ComboMap)>>,map_reads:Cell<u32>,change_map_read:Cell<u32>,change_combo_after_write:bool,
    }
    impl Fake {fn new()->Self {Self{g:fixture(),current:Cell::new(hid("A")),locked:Cell::new(true),
        polls:Cell::new(0),writes:Cell::new(0),locks:Cell::new(0),fail_write:false,allow_unlock:true,fail_lock:false,armed_reads:Cell::new(0),status_reads:Cell::new(0),layer:RefCell::new(None),layer_reads:Cell::new(0),change_on_layer_read:Cell::new(0),combo:RefCell::new(None),map_reads:Cell::new(0),change_map_read:Cell::new(0),change_combo_after_write:false}}}
    impl EditLink for Fake {
        async fn guard(&self,_:Position)->Result<Guard,String> {
            let mut g=self.g.clone();g.old=self.current.get();g.lock=lock_status(self.locked.get());if self.change_combo_after_write&&self.writes.get()>0&&!g.combos.is_empty(){g.combos[0].output=hid("Z");}Ok(g)
        }
        async fn combo_map(&self)->Result<ComboMap,String>{
            let (p,mut s)=self.combo.borrow().clone().ok_or("No combo map fixture")?;
            let i=s.index(p).unwrap();s.actions[i]=self.current.get();
            let n=self.map_reads.get()+1;self.map_reads.set(n);
            if n==self.change_map_read.get(){s.actions[0]=hid("Z")}
            Ok(s)
        }
        async fn layer_snapshot(&self)->Result<LayerSnapshot,String>{
            let n=self.layer_reads.get()+1;self.layer_reads.set(n);
            let mut s=self.layer.borrow().clone().ok_or("No mock layer snapshot")?;
            if self.change_on_layer_read.get()==n{s.actions[0]=hid("Z")}
            Ok(s)
        }
        async fn read_key(&self,_:Position)->Result<KeyAction,String>{Ok(self.current.get())}
        async fn unlock_poll(&self)->Result<LockStatus,String>{self.polls.set(self.polls.get()+1);if self.allow_unlock {self.locked.set(false)};Ok(lock_status(self.locked.get()))}
        async fn lock(&self)->Result<(),String>{self.locks.set(self.locks.get()+1);if self.fail_lock{return Err("mock relock fault".into())};self.locked.set(true);Ok(())}
        async fn lock_status(&self)->Result<LockStatus,String>{
            self.status_reads.set(self.status_reads.get()+1);
            let mut status=lock_status(self.locked.get());
            let n=self.armed_reads.get();if n>0 {status.unlocking=true;self.armed_reads.set(n-1)}
            Ok(status)
        }
        async fn write_key_once(&self,_:Position,new:KeyAction)->Result<(),String>{
            assert!(!self.locked.get());self.writes.set(self.writes.get()+1);self.current.set(new);
            if self.fail_write {Err("mock flash fault after RAM update".into())}else{Ok(())}
        }
    }
    #[test]
    fn guard_refuses_protected_and_referenced_actions() {
        assert!(replacement("KbPower").is_none());
        assert!(replacement("LCtrl").is_none());
        assert!(replacement("No").is_none());
        let mut g=fixture();
        assert!(validate(Position{layer:0,row:0,col:2},hid("B"),&g).is_err());
        assert!(validate(POS,KeyAction::Transparent,&g).is_err());
        g.old=KeyAction::Single(Action::LayerOn(1));assert!(validate(POS,hid("B"),&g).is_err());
        g=fixture();g.combos.push(Combo::new([hid("B"),hid("C")],hid("D"),Some(0)));
        assert!(validate(POS,hid("B"),&g).is_err());
        g=fixture();g.lock=lock_status(false);assert!(validate(POS,hid("B"),&g).is_err());
        g=fixture();g.physical=false;assert!(validate(POS,hid("B"),&g).is_err());
        g=fixture();g.storage=false;assert!(validate(POS,hid("B"),&g).is_err());
    }

    #[tokio::test]
    async fn read_only_plan_reuses_guard_without_token_unlock_or_mutation() {
        let f=Fake::new();
        let v=read_only_plan(&f,POS,hid("A"),hid("F11")).await;
        assert_eq!(v["ok"],true);assert_eq!(v["stage"],"plan");assert_eq!(v["eligible"],true);
        assert_eq!(v["old_action"],serde_json::to_value(hid("A")).unwrap());
        assert_eq!(v["new_action"],serde_json::to_value(hid("F11")).unwrap());
        assert_eq!(v["write_attempted"],false);assert_eq!(v["apply_authorized"],false);
        assert!(v.get("token").is_none()&&v.get("challenge").is_none());
        assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);assert_eq!(f.locks.get(),0);
        assert_eq!(read_only_plan(&f,POS,hid("C"),hid("B")).await["error_code"],"EXPECTED_OLD_MISMATCH");
        assert_eq!(read_only_plan(&f,Position{layer:0,row:0,col:2},hid("A"),hid("B")).await["error_code"],"PROTECTED_POSITION");
        assert_eq!(read_only_plan(&f,POS,hid("A"),hid("A")).await["error_code"],"UNCHANGED_ACTION");
        f.locked.set(false);
        assert_eq!(read_only_plan(&f,POS,hid("A"),hid("B")).await["error_code"],"FRESH_LOCK_REQUIRED");
        assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);assert_eq!(f.locks.get(),0);
        let mut f=Fake::new();f.g.combos.push(Combo::new([hid("B"),hid("C")],hid("D"),Some(0)));
        assert_eq!(read_only_plan(&f,POS,hid("A"),hid("B")).await["error_code"],"COMBO_REFERENCE");
        assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);
    }
    fn simple_layer_fixture(p:Position,old:KeyAction)->Fake{
        let f=Fake::new();f.current.set(old);
        let mut actions=vec![KeyAction::Transparent;64];
        for a in actions.iter_mut().take(16){*a=hid("A")}
        let i=(usize::from(p.layer)*4+usize::from(p.row))*4+usize::from(p.col);
        actions[i]=old;
        *f.layer.borrow_mut()=Some(LayerSnapshot{rows:4,cols:4,layers:4,default_layer:0,current_layer:0,actions,indirect_empty:true,physical_positions:(0..4).flat_map(|r|(0..4).map(move|c|(r,c))).collect()});
        f
    }
    #[tokio::test]
    async fn bound_layer_edit_applies_one_momentary_hold_or_transparent_slot_and_relocks(){
        let base=Position{layer:0,..POS};
        let hold=bound_replacement("LayerOn:2").unwrap();
        for (p,old,new) in [(base,hid("A"),hold),(POS,KeyAction::Transparent,hid("B")),(POS,hid("B"),KeyAction::Transparent)]{
            let f=simple_layer_fixture(p,old);
            let (preview,reply)=preview_bound(&f,p,new).await.unwrap();
            assert_eq!(reply["write_attempted"],false);assert_eq!(f.writes.get(),0);
            let result=apply(&f,preview,||false).await;
            assert_eq!(result.reply["ok"],true,"{:?}",result.reply);
            assert_eq!(f.writes.get(),1);assert!(f.locked.get());assert!(exact(f.current.get(),new));
        }
    }
    #[tokio::test]
    async fn bound_layer_rejects_unallocated_toggle_and_protected_routes(){
        let base=Position{layer:0,..POS};
        for bad in ["LayerOn:0","LayerOn:01","LayerOn:+1","LayerToggle:1","LayerToggleOnly:1","TG(1)","TO(1)","No"]{assert!(bound_replacement(bad).is_none(),"{bad}")}
        let hold=bound_replacement("LayerOn:2").unwrap();
        let f=simple_layer_fixture(base,hid("A"));
        assert!(preview_bound(&f,base,bound_replacement("LayerOn:4").unwrap()).await.is_err());
        assert!(preview_bound(&f,base,KeyAction::Transparent).await.is_err());
        let nonbase=simple_layer_fixture(POS,KeyAction::Transparent);
        assert!(preview_bound(&nonbase,POS,hold).await.is_err());
        let covered=simple_layer_fixture(base,hid("A"));
        covered.layer.borrow_mut().as_mut().unwrap().actions[16+usize::from(base.row)*4+usize::from(base.col)]=hid("B");
        assert!(preview_bound(&covered,base,hold).await.is_err());
        let existing=simple_layer_fixture(POS,KeyAction::Transparent);
        existing.layer.borrow_mut().as_mut().unwrap().actions[usize::from(POS.row)*4+usize::from(POS.col)]=hold;
        assert!(preview_bound(&existing,POS,hid("B")).await.is_err());
        let protected=Position{layer:1,row:0,col:2};
        let f=simple_layer_fixture(protected,KeyAction::Transparent);
        assert!(preview_bound(&f,protected,hid("B")).await.is_err());
    }
    #[tokio::test]
    async fn bound_layer_snapshot_fail_closed_before_and_during_presence(){
        let base=Position{layer:0,..POS};let hold=bound_replacement("LayerOn:2").unwrap();
        let inactive=simple_layer_fixture(base,hid("A"));
        inactive.layer.borrow_mut().as_mut().unwrap().current_layer=1;
        assert!(preview_bound(&inactive,base,hold).await.is_err());
        inactive.layer.borrow_mut().as_mut().unwrap().current_layer=0;
        inactive.layer.borrow_mut().as_mut().unwrap().indirect_empty=false;
        assert!(preview_bound(&inactive,base,hold).await.is_err());
        let mut combo=simple_layer_fixture(POS,KeyAction::Transparent);
        combo.g.combos.push(Combo::new([hid("A"),hid("C")],hid("D"),Some(0)));
        assert!(preview_bound(&combo,POS,hid("B")).await.is_err());
        let mut fork=simple_layer_fixture(base,hid("A"));
        let mut f=Fork::empty();f.trigger=hid("C");f.positive_output=hold;fork.g.forks.push(f);
        assert!(preview_bound(&fork,base,hold).await.is_err());
        let stale=simple_layer_fixture(base,hid("A"));let (p,_)=preview_bound(&stale,base,hold).await.unwrap();
        stale.change_on_layer_read.set(2);let result=apply(&stale,p,||false).await;assert_eq!(result.reply["write_attempted"],false);assert_eq!(stale.writes.get(),0);
        let during=simple_layer_fixture(base,hid("A"));let (p,_)=preview_bound(&during,base,hold).await.unwrap();
        during.change_on_layer_read.set(3);let result=apply(&during,p,||false).await;assert_eq!(result.reply["write_attempted"],false);assert_eq!(during.writes.get(),0);assert!(during.locked.get());
        let cancelled=simple_layer_fixture(base,hid("A"));let (p,_)=preview_bound(&cancelled,base,hold).await.unwrap();
        assert_eq!(apply(&cancelled,p,||true).await.reply["write_attempted"],false);assert_eq!(cancelled.writes.get(),0);
    }
    #[tokio::test]
    async fn bound_momentary_removal_requires_another_physical_same_target_hold(){
        let base=Position{layer:0,..POS};let hold=bound_replacement("LayerOn:2").unwrap();
        let last=simple_layer_fixture(base,hold);
        assert!(preview_bound(&last,base,hid("B")).await.is_err());
        let alt=simple_layer_fixture(base,hold);
        alt.layer.borrow_mut().as_mut().unwrap().actions[5]=hold;
        let (p,v)=preview_bound(&alt,base,hid("B")).await.unwrap();assert_eq!(v["write_attempted"],false);
        let result=apply(&alt,p,||false).await;assert_eq!(result.reply["ok"],true);assert_eq!(alt.writes.get(),1);assert!(alt.locked.get());
        let wrong=simple_layer_fixture(base,hold);
        wrong.layer.borrow_mut().as_mut().unwrap().actions[5]=bound_replacement("LayerOn:3").unwrap();
        assert!(preview_bound(&wrong,base,hid("B")).await.is_err());
        let hole=simple_layer_fixture(base,hold);
        hole.layer.borrow_mut().as_mut().unwrap().actions[5]=hold;
        hole.layer.borrow_mut().as_mut().unwrap().physical_positions.retain(|&p|p!=(1,1));
        assert!(preview_bound(&hole,base,hid("B")).await.is_err());
        let challenge=simple_layer_fixture(base,hold);challenge.layer.borrow_mut().as_mut().unwrap().actions[2]=hold;
        assert!(preview_bound(&challenge,base,hid("B")).await.is_err());
        let covered=simple_layer_fixture(base,hold);covered.layer.borrow_mut().as_mut().unwrap().actions[5]=hold;
        covered.layer.borrow_mut().as_mut().unwrap().actions[21]=hid("C");
        assert!(preview_bound(&covered,base,hid("B")).await.is_err());
    }
    #[tokio::test]
    async fn exact_inverse_receipt_only_restores_recent_unchanged_hold_creation(){
        let base=Position{layer:0,..POS};let hold=bound_replacement("LayerOn:2").unwrap();
        let f=simple_layer_fixture(base,hid("A"));
        let (create,_)=preview_bound(&f,base,hold).await.unwrap();
        let receipt=new_momentary_undo(&create).unwrap();
        assert_eq!(apply(&f,create,||false).await.reply["ok"],true);
        let now=simple_layer_fixture(base,hold);
        assert!(preview_bound(&now,base,hid("A")).await.is_err());
        assert!(preview_bound_with_undo(&now,base,hid("B"),Some(&receipt)).await.is_err());
        let (inverse,_)=preview_bound_with_undo(&now,base,hid("A"),Some(&receipt)).await.unwrap();
        assert!(inverse.exact_inverse);
        let result=apply(&now,inverse,||false).await;assert_eq!(result.reply["ok"],true);
        assert_eq!(now.writes.get(),1);assert!(now.locked.get());
        let changed=simple_layer_fixture(base,hold);changed.layer.borrow_mut().as_mut().unwrap().actions[0]=hid("Z");
        assert!(preview_bound_with_undo(&changed,base,hid("A"),Some(&receipt)).await.is_err());
        let during=simple_layer_fixture(base,hold);
        let (inverse,_)=preview_bound_with_undo(&during,base,hid("A"),Some(&receipt)).await.unwrap();
        during.change_on_layer_read.set(3);
        assert_eq!(apply(&during,inverse,||false).await.reply["write_attempted"],false);
        assert_eq!(during.writes.get(),0);assert!(during.locked.get());
    }
    #[tokio::test]
    async fn ordinary_legacy_preview_cannot_admit_new_layer_types(){
        let f=simple_layer_fixture(Position{layer:0,..POS},hid("A"));
        assert!(preview(&f,Position{layer:0,..POS},bound_replacement("LayerOn:2").unwrap()).await.is_err());
    }
    #[tokio::test]
    async fn bound_combo_refusal_identifies_actual_slot_layer_trigger_and_live_ble_output(){
        let mut f=Fake::new();f.current.set(hid("Up"));
        f.g.combos.extend((0..3).map(|_|Combo::empty()));
        f.g.combos.push(Combo::new([hid("W"),hid("S"),hid("X")],KeyAction::Single(Action::User(3)),Some(0)));
        f.g.combos.push(Combo::empty());
        let result=preview_bound_detailed(&f,POS,hid("W")).await;
        let message=result.err().expect("must refuse");
        for s in ["Combo slot 3 (layer 0)","W + S + X","BLE profile 3","proposed action is a trigger","No write attempted","gaming","1 matching combo"]{assert!(message.contains(s),"{message}")}
        assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);assert_eq!(f.locks.get(),0);
        assert_eq!(preview(&f,POS,hid("W")).await.err().unwrap(),"Old or replacement action is referenced by a combo; edit refused");
        assert_eq!(read_only_plan(&f,POS,hid("Up"),hid("W")).await["error_code"],"COMBO_REFERENCE");
        f.g.ble_enabled=false;
        let message=preview_bound_detailed(&f,POS,hid("W")).await.err().unwrap();
        assert!(message.contains("User(3)"));assert!(!message.contains("BLE profile"));
    }
    #[tokio::test]
    async fn bound_combo_refusal_roles_are_precise_for_old_new_output_and_trigger(){
        let mut f=Fake::new();
        f.g.combos.push(Combo::new([hid("A"),hid("Z")],hid("B"),None));
        f.g.combos.push(Combo::new([hid("B"),hid("Y")],hid("A"),Some(1)));
        let message=preview_bound_detailed(&f,POS,hid("B")).await.err().unwrap();
        for s in ["Combo slot 0 (all layers)","current action is a trigger","proposed action is the output","Combo slot 1 (layer 1)","proposed action is a trigger","current action is the output"]{assert!(message.contains(s),"{message}")}
        assert_eq!(f.writes.get(),0);
    }
    fn combo_restore_fixture()->(Fake,Position){
        let p=Position{layer:0,..POS};let mut f=Fake::new();f.current.set(hid("Up"));
        f.g.combos.push(Combo::new([hid("W"),hid("S"),hid("X")],KeyAction::Single(Action::User(3)),Some(0)));
        let mut actions=vec![KeyAction::Transparent;64];
        for a in actions.iter_mut().take(16){*a=hid("Q")}
        actions[1]=hid("S");actions[3]=hid("X");actions[11]=hid("Up");
        *f.combo.borrow_mut()=Some((p,ComboMap{rows:4,cols:4,layers:4,default_layer:0,current_layer:0,
            physical:(0..4).flat_map(|r|(0..4).map(move|c|(r,c))).collect(),actions,indirect_empty:true}));
        (f,p)
    }
    #[tokio::test]
    async fn advanced_preserve_combo_restores_w_with_explicit_effect_and_exact_unchanged_combo_readback(){
        let (f,p)=combo_restore_fixture();
        assert!(preview_bound_detailed(&f,p,hid("W")).await.is_err());
        let (preview,receipt)=preview_combo_preserve(&f,p,hid("W")).await.unwrap();
        let text=receipt["instruction"].as_str().unwrap();
        for x in ["definitions will remain unchanged","W 0→1","unreachable → reachable","BLE profile 3","gaming"]{assert!(text.contains(x),"{text}")}
        assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);
        let result=apply(&f,preview,||false).await;
        assert_eq!(result.reply["ok"],true,"{}",result.reply);assert_eq!(f.writes.get(),1);assert!(f.locked.get());
    }
    #[tokio::test]
    async fn automatic_review_uses_normal_path_or_same_advanced_proof_without_writes(){
        let (f,p)=combo_restore_fixture();
        let (auto,receipt)=preview_auto_combo(&f,p,hid("W")).await.unwrap();
        let (explicit,expected)=preview_combo_preserve(&f,p,hid("W")).await.unwrap();
        assert_eq!(auto.combo_proof,explicit.combo_proof);
        assert_eq!(receipt["instruction"],expected["instruction"]);
        assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);
        let result=apply(&f,auto,||false).await;
        assert_eq!(result.reply["ok"],true);assert_eq!(f.writes.get(),1);assert!(f.locked.get());
        let (f,p)=combo_restore_fixture();
        let (plain,receipt)=preview_auto_combo(&f,p,hid("B")).await.unwrap();
        assert!(plain.combo_proof.is_none());
        assert!(receipt["instruction"].as_str().unwrap().starts_with("Confirm this token"));
        assert_eq!(f.writes.get(),0);assert_eq!(f.polls.get(),0);
        let (bad,p)=combo_restore_fixture();
        bad.combo.borrow_mut().as_mut().unwrap().1.actions[17]=hid("Y");
        assert!(preview_auto_combo(&bad,p,hid("W")).await.err().unwrap().contains("Combo effects cannot be safely reviewed"));
        assert_eq!(bad.writes.get(),0);assert_eq!(bad.polls.get(),0);
        assert!(preview_auto_combo(&bad,Position{layer:1,..p},hid("W")).await.is_err());
    }
    #[tokio::test]
    async fn advanced_preserve_rejects_reset_output_overlap_duplicates_and_nontransparent_layers(){
        let (mut dangerous,p)=combo_restore_fixture();
        dangerous.g.combos[0].output=KeyAction::Single(Action::User(7));
        assert!(preview_combo_preserve(&dangerous,p,hid("W")).await.is_err());
        let (mut overlap,p)=combo_restore_fixture();overlap.g.combos.push(Combo::new([hid("S"),hid("C")],hid("D"),Some(0)));
        assert!(preview_combo_preserve(&overlap,p,hid("W")).await.is_err());
        let (dup,p)=combo_restore_fixture();dup.combo.borrow_mut().as_mut().unwrap().1.actions[0]=hid("W");dup.combo.borrow_mut().as_mut().unwrap().1.actions[4]=hid("W");
        assert!(preview_combo_preserve(&dup,p,hid("W")).await.is_err());
        let (higher,p)=combo_restore_fixture();higher.combo.borrow_mut().as_mut().unwrap().1.actions[17]=hid("Y");
        assert!(preview_combo_preserve(&higher,p,hid("W")).await.is_err());
        let (macro_used,p)=combo_restore_fixture();macro_used.combo.borrow_mut().as_mut().unwrap().1.indirect_empty=false;
        assert!(preview_combo_preserve(&macro_used,p,hid("W")).await.is_err());
    }
    #[tokio::test]
    async fn advanced_preserve_stale_before_or_after_unlock_never_sets_and_post_combo_change_is_indeterminate(){
        for n in [2,3]{
            let (f,p)=combo_restore_fixture();let (preview,_)=preview_combo_preserve(&f,p,hid("W")).await.unwrap();
            f.change_map_read.set(n);
            let result=apply(&f,preview,||false).await;
            assert_eq!(result.reply["write_attempted"],false);assert_eq!(f.writes.get(),0);assert!(f.locked.get());
        }
        let (mut f,p)=combo_restore_fixture();let (preview,_)=preview_combo_preserve(&f,p,hid("W")).await.unwrap();
        f.change_combo_after_write=true;
        let result=apply(&f,preview,||false).await;
        assert_eq!(result.reply["ok"],false);assert_eq!(result.reply["write_attempted"],true);
        assert_eq!(result.reply["persistence"],"indeterminate");assert_eq!(f.writes.get(),1);assert!(f.locked.get());
    }
    #[tokio::test]
    async fn layer_plan_is_typed_bounded_read_only_and_not_ordinary_apply() {
        let hold=layer_plan_action("LayerOn:3",false).unwrap();
        assert_eq!(json!(hold),json!({"Single":{"LayerOn":3}}));
        assert_eq!(layer_plan_action("Hid:A",true),Some(hid("A")));
        for bad in ["LayerOn:", "LayerOn:-1","LayerOn:256","LayerOn:+1","LayerOn:03","LayerToggle:2","Hid:LCtrl","NoOp","No extra"]{
            assert!(layer_plan_action(bad,true).is_none(),"{bad}");
        }
        assert!(layer_plan_action("Hid:A",false).is_none());
        let f=Fake::new();
        let v=read_only_layer_plan(&f,POS,hid("A"),hold).await;
        assert_eq!(v["eligible"],true);assert_eq!(v["plan_kind"],"existing-layer-action");
        assert_eq!(v["compiled_layer_count"],4);assert_eq!(v["route_verified"],false);
        assert_eq!(v["indirect_references_verified"],false);assert_eq!(v["layer_apply_supported"],false);
        assert_eq!(v["write_attempted"],false);assert_eq!(v["apply_authorized"],false);
        assert!(v.get("token").is_none()&&v.get("challenge").is_none());
        assert_eq!(read_only_plan(&f,POS,hid("A"),hold).await["error_code"],"UNSUPPORTED_ACTION");
        assert!(preview(&f,POS,hold).await.is_err());
        assert_eq!(read_only_layer_plan(&f,POS,hid("B"),hold).await["error_code"],"EXPECTED_OLD_MISMATCH");
        assert_eq!(read_only_layer_plan(&f,POS,hid("A"),KeyAction::Single(Action::LayerOn(4))).await["error_code"],"LAYER_TARGET_OUT_OF_RANGE");
        assert_eq!(read_only_layer_plan(&f,POS,hid("A"),hid("B")).await["error_code"],"UNSUPPORTED_ACTION");
        assert_eq!(read_only_layer_plan(&f,Position{layer:3,row:0,col:2},hid("A"),hold).await["error_code"],"PROTECTED_POSITION");
        // KeyAction equality intentionally ignores the timing profile, so
        // even unsupported composite expected-old data must not alias.
        let composite=KeyAction::TapHold(Action::No,Action::LayerOn(2),1);
        f.current.set(composite);
        assert_eq!(read_only_layer_plan(&f,POS,KeyAction::TapHold(Action::No,Action::LayerOn(2),2),hold).await["error_code"],"EXPECTED_OLD_MISMATCH");
        assert_eq!(read_only_layer_plan(&f,POS,composite,hold).await["error_code"],"UNSUPPORTED_ACTION");
        f.current.set(hid("A"));f.locked.set(false);
        assert_eq!(read_only_layer_plan(&f,POS,hid("A"),hold).await["error_code"],"FRESH_LOCK_REQUIRED");
        assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);assert_eq!(f.locks.get(),0);
    }

    #[tokio::test]
    async fn layer_plan_checks_empty_sentinels_fork_outputs_and_route_warnings() {
        let mut f=Fake::new();
        f.current.set(KeyAction::No);
        f.g.combos.push(Combo::empty());f.g.forks.push(Fork::empty());
        let hold=KeyAction::Single(Action::LayerOn(1));
        let v=read_only_layer_plan(&f,POS,KeyAction::No,hold).await;
        assert_eq!(v["eligible"],true);
        assert!(v["warnings"].as_array().unwrap().contains(&json!("SELF_LAYER_HOLD")));
        f.current.set(hold);
        let v=read_only_layer_plan(&f,POS,hold,KeyAction::Transparent).await;
        assert_eq!(v["eligible"],true);
        assert!(v["warnings"].as_array().unwrap().contains(&json!("MAY_REMOVE_LAYER_HOLD_ROUTE")));
        assert!(v["warnings"].as_array().unwrap().contains(&json!("TRANSPARENT_FALLTHROUGH_CHANGED")));
        let v=read_only_layer_plan(&f,POS,hold,KeyAction::No).await;
        assert_eq!(v["eligible"],true);
        assert!(v["warnings"].as_array().unwrap().contains(&json!("NO_BLOCKS_FALLTHROUGH")));
        assert_eq!(read_only_layer_plan(&f,POS,hold,hold).await["error_code"],"UNCHANGED_ACTION");
        f.g.combos.push(Combo::new([hid("B"),hid("C")],hold,Some(0)));
        assert_eq!(read_only_layer_plan(&f,POS,hold,KeyAction::No).await["error_code"],"COMBO_REFERENCE");
        f.g.combos.pop();
        let mut fork=Fork::empty();fork.trigger=hid("B");fork.positive_output=hold;
        f.g.forks.push(fork);
        assert_eq!(read_only_layer_plan(&f,POS,hold,KeyAction::No).await["error_code"],"FORK_REFERENCE");
        f.g.forks.pop();fork.positive_output=hid("C");fork.negative_output=KeyAction::Transparent;f.g.forks.push(fork);
        assert_eq!(read_only_layer_plan(&f,POS,hold,KeyAction::Transparent).await["error_code"],"FORK_REFERENCE");
        f.g.forks.clear();f.g.storage=false;
        assert_eq!(read_only_layer_plan(&f,POS,hold,KeyAction::Transparent).await["error_code"],"STORAGE_UNAVAILABLE");
        f.g.storage=true;f.g.physical=false;
        assert_eq!(read_only_layer_plan(&f,POS,hold,KeyAction::Transparent).await["error_code"],"NOT_PHYSICAL_POSITION");
        assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);assert_eq!(f.locks.get(),0);
    }
    #[tokio::test]
    async fn one_write_requires_preview_and_physical_challenge_then_relocks() {
        let f=Fake::new();
        let (p,v)=preview(&f,POS,hid("B")).await.unwrap();
        assert_eq!(v["write_attempted"],false);assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);
        let token=p.token.clone();let mut pending=Some(p);
        assert!(take_preview(&mut pending,"wrong").is_err());
        let p=take_preview(&mut pending,&token).unwrap();
        assert!(take_preview(&mut pending,&token).is_err());
        let r=apply(&f,p,||false).await;
        assert_eq!(r.reply["ok"],true);assert_eq!(r.reply["lock_verified"],true);
        assert_eq!(f.writes.get(),1);assert_eq!(f.polls.get(),1);assert_eq!(f.locks.get(),1);
        assert!(exact(f.current.get(),hid("B")));assert!(!r.reconnect);
    }
    #[tokio::test]
    async fn expired_preview_is_consumed_without_unlock_or_write() {
        let f=Fake::new();
        let (mut p,_)=preview(&f,POS,hid("B")).await.unwrap();
        p.deadline=Instant::now();
        let token=p.token.clone();let mut pending=Some(p);
        assert!(take_preview(&mut pending,&token).is_err());
        assert!(pending.is_none());assert_eq!(f.polls.get(),0);assert_eq!(f.writes.get(),0);
    }
    #[tokio::test]
    async fn physical_presence_required_and_relock_failure_reconnects() {
        let mut f=Fake::new();f.allow_unlock=false;
        let (p,_)=preview(&f,POS,hid("B")).await.unwrap();
        let r=apply(&f,p,||f.polls.get()>0).await;
        assert_eq!(r.reply["write_attempted"],false);assert_eq!(f.writes.get(),0);
        assert!(f.locked.get());assert_eq!(f.locks.get(),1);
        let mut f=Fake::new();f.fail_lock=true;
        let (p,_)=preview(&f,POS,hid("B")).await.unwrap();
        let r=apply(&f,p,||false).await;
        assert_eq!(r.reply["ok"],false);assert_eq!(r.reply["lock_verified"],false);assert!(r.reconnect);
        assert_eq!(f.writes.get(),1);assert_eq!(f.locks.get(),1);
    }
    #[tokio::test]
    async fn relock_waits_passively_for_armed_challenge_expiration() {
        let mut f=Fake::new();f.allow_unlock=false;f.armed_reads.set(2);
        let (p,_)=preview(&f,POS,hid("B")).await.unwrap();
        let r=apply(&f,p,||f.polls.get()>0).await;
        assert_eq!(r.reply["write_attempted"],false);
        assert_eq!(r.reply["lock_verified"],true);assert!(!r.reconnect);
        assert_eq!(f.status_reads.get(),3);assert_eq!(f.polls.get(),1);
        assert_eq!(f.writes.get(),0);assert_eq!(f.locks.get(),1);
    }
    #[tokio::test]
    async fn persistent_armed_challenge_times_out_and_reconnects_without_write() {
        let mut f=Fake::new();f.allow_unlock=false;f.armed_reads.set(u32::MAX);
        let (p,_)=preview(&f,POS,hid("B")).await.unwrap();
        let r=apply(&f,p,||f.polls.get()>0).await;
        assert_eq!(r.reply["write_attempted"],false);
        assert_eq!(r.reply["lock_verified"],false);assert!(r.reconnect);
        assert!(f.status_reads.get()>1);assert_eq!(f.polls.get(),1);
        assert_eq!(f.writes.get(),0);assert_eq!(f.locks.get(),1);
    }
    #[tokio::test]
    async fn stale_cancel_and_flash_fault_are_not_retried() {
        let f=Fake::new();
        let (p,_)=preview(&f,POS,hid("B")).await.unwrap();
        f.current.set(hid("C"));assert_eq!(apply(&f,p,||false).await.reply["ok"],false);assert_eq!(f.writes.get(),0);
        f.current.set(hid("A"));let (p,_)=preview(&f,POS,hid("B")).await.unwrap();
        let r=apply(&f,p,||f.polls.get()>0).await;assert_eq!(r.reply["write_attempted"],false);
        assert_eq!(f.writes.get(),0);assert!(f.locked.get());
        let mut f=Fake::new();f.fail_write=true;
        let (p,_)=preview(&f,POS,hid("B")).await.unwrap();
        let r=apply(&f,p,||false).await;
        assert_eq!(r.reply["ok"],false);assert_eq!(r.reply["persistence"],"indeterminate");
        assert_eq!(r.reply["readback_action"],serde_json::to_value(hid("B")).unwrap());
        assert_eq!(f.writes.get(),1);assert!(f.locked.get());assert_eq!(f.locks.get(),1);
    }

    #[cfg(target_os="linux")]
    #[tokio::test]
    async fn bound_owner_fixture_reuses_exact_guarded_setter_once() {
        use crate::edit_identity::{Identity,SocketBinding,PreviewRequest,ApplyRequest,Request};
        use crate::shared::bound::BoundState;
        use std::sync::atomic::AtomicBool;
        let peer=SocketBinding{path:"/run/user/1000/tmk-rmk/test.sock".into(),uid:1000,dev:1,ino:7};
        let identity=Identity{product:"shortblock".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643};
        let mut bound=BoundState::new(peer.clone(),[7;16]).unwrap();
        let s=bound.start(&identity,&identity).unwrap();
        let mut actions=vec![json!("No");66];actions[(1*3+2)*11+3]=serde_json::to_value(hid("A")).unwrap();
        let capture=json!({"device_info":{"product_name":"shortblock","serial_number":"rynk:fixture","vendor_id":0x4c4b,"product_id":0x4643},
            "layout":{"default_variant":0,"variants":[{"keys":[{"row":2,"col":3},{"row":0,"col":2},{"row":0,"col":10}]}]},
            "keymap":{"rows":3,"cols":11,"layers":2,"actions":actions},
            "lock":{"locked":true,"unlocking":false}});
        let f=Fake::new();let flag=AtomicBool::new(false);let clock=std::time::Instant::now();
        let c=bound.capture(&capture,&identity).unwrap();
        let request=|session:&crate::edit_identity::Session,capture_id|PreviewRequest{
            session:session.clone(),capture_id,request_id:1,position:crate::edit_identity::Position{layer:1,row:2,col:3},
            expected_old:serde_json::to_value(hid("A")).unwrap(),candidate_name:"B".into()};
        let mut wrong=s.clone();wrong.serial="rynk:other".into();
        let (wrong_result,_)=bound.process(&f,Request::Preview(request(&wrong,c)),1000,&peer,&flag,&clock,||false).await;
        assert_eq!(wrong_result["ok"],false);assert_eq!(f.writes.get(),0);
        let c=bound.capture(&capture,&identity).unwrap();
        let (preview,_)=bound.process(&f,Request::Preview(request(&s,c)),1000,&peer,&flag,&clock,||false).await;
        assert_eq!(preview["result"]["ok"],true);assert_eq!(f.writes.get(),0);
        // Rejected non-transaction traffic never reaches or consumes the pending preview.
        crate::shared::bound::rejected_noise_never_enqueues().await;
        let token=preview["result"]["token"].as_str().unwrap().to_owned();
        let req=ApplyRequest{session:s.clone(),capture_id:c,request_id:2,preview_request_id:1,
            position:crate::edit_identity::Position{layer:1,row:2,col:3},expected_old:serde_json::to_value(hid("A")).unwrap(),
            expected_new:serde_json::to_value(hid("B")).unwrap(),token};
        let (applied,reconnect)=bound.process(&f,Request::Apply(req.clone()),1000,&peer,&flag,&clock,||false).await;
        assert_eq!(applied["result"]["ok"],true);assert_eq!(applied["result"]["lock_verified"],true);
        assert_eq!(applied["result"]["readback_action"],serde_json::to_value(hid("B")).unwrap());
        assert!(!reconnect);assert_eq!(f.writes.get(),1);assert!(f.locked.get());
        let (repeat,_)=bound.process(&f,Request::Apply(req),1000,&peer,&flag,&clock,||false).await;
        assert_eq!(repeat["ok"],false);assert_eq!(f.writes.get(),1);
    }
    #[tokio::test]
    async fn combo_review_cannot_replace_layer_proof_or_inverse(){
        let base=Position{layer:0,row:2,col:3};
        let f=simple_layer_fixture(base,hid("A"));
        let hold=bound_replacement("LayerOn:1").unwrap();
        assert!(preview_combo_preserve(&f,base,hold).await.is_err());
        assert_eq!(f.writes.get(),0);
        let (p,_)=preview_bound(&f,base,hold).await.unwrap();
        assert!(p.layer_proof.is_some()&&p.combo_proof.is_none());
        let (f,p)=combo_restore_fixture();
        let (preview,_)=preview_combo_preserve(&f,p,hid("W")).await.unwrap();
        assert!(preview.layer_proof.is_none()&&preview.combo_proof.is_some());
        assert!(new_momentary_undo(&preview).is_none());
    }

}
