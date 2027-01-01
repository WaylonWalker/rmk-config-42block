//! Pure planning only: emulate physical-position combos on current action
//! based Rynk 0.4 by reviewing an explicit multi-object diff. Not linked to
//! owner/transport; no setter or rollback. Future execution must consume a
//! single confirmation, physical challenge, bounded ordered steps, readback
//! after every attempt, relock and classify exact partial state.
use crate::behavior_combo_policy::{self as p,Binding,Snapshot,Effect,Draft};
use rynk::rmk_types::{action::KeyAction,combo::Combo};
use serde::{Serialize,Deserialize};
use serde_json::{Value,json};
use std::collections::BTreeSet;

const MAX_COMBO_REWRITES:usize=4;
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Choice{PreservePhysical,PreserveValues}
#[derive(Clone,Debug)]
pub struct Request {
    pub row:u8,pub col:u8,pub expected_old:Value,pub replacement:KeyAction,
    /// Explicitly selected exact live slot set, never guessed or silently expanded.
    pub selected_slots:Vec<u8>,
}
#[derive(Clone,Debug,Serialize)]
pub struct ChordChange {
    pub slot:u8,pub before:Effect,pub after:Effect,
    pub before_definition:Value,pub after_definition:Value,
    pub matching_original_values_after:Effect,
}
#[derive(Clone,Debug,Serialize)]
pub struct Review {
    pub choice:Choice,pub row:u8,pub col:u8,pub old_key:Value,pub new_key:Value,
    pub selected:Vec<ChordChange>,pub key_value_alternative_changes:Vec<u8>,
    pub step_count:usize,pub instruction:&'static str,
}
#[derive(Clone,Debug)]
pub(crate) enum Step{
    Combo{slot:u8,old:Combo,new:Combo},
    Key{row:u8,col:u8,old:KeyAction,new:KeyAction}
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum Readback{ExactPrefix(usize),Unknown}
#[derive(Clone,Debug)]
pub struct Plan {
    pub review:Review,steps:Vec<Step>,binding:Binding,prefix:Vec<Value>,
}
fn snapshot_value(s:&Snapshot)->Value{json!({"context":p::context(s),"combos":s.combos})}
fn physical_keys(e:&Effect)->Option<Vec<(u8,u8)>>{
    if e.empty||!e.reachable{return None}
    e.triggers.iter().map(|t|if t.coordinates.len()==1{Some(t.coordinates[0])}else{None}).collect()
}
fn sorted_keys(e:&Effect)->Option<BTreeSet<(u8,u8)>>{physical_keys(e).map(|v|v.into_iter().collect())}
fn all_effects(s:&Snapshot)->Result<Vec<Effect>,String>{s.combos.iter().map(|c|p::effect(s,c)).collect()}
fn same_scope(a:&Combo,b:&Combo)->bool{
    a.layer.is_none()||b.layer.is_none()||a.layer==b.layer
}
fn no_equal_chords(s:&Snapshot)->Result<(),String>{
    for (i,a) in s.combos.iter().enumerate(){
        if p::empty(a){continue}
        for b in s.combos.iter().skip(i+1){
            if p::empty(b)||!same_scope(a,b){continue}
            if a.actions.len()==b.actions.len()&&a.actions.iter().all(|x|b.actions.iter().any(|y|p::exact(x,y))){
                return Err("Duplicate chord definitions are ambiguous".into())
            }
        }
    }
    Ok(())
}
fn overlaps(effects:&[Effect])->Vec<(usize,usize,Vec<(u8,u8)>)>{
    let mut result=vec![];
    for (i,a) in effects.iter().enumerate(){
        let Some(a)=sorted_keys(a) else{continue};
        for (j,b) in effects.iter().enumerate().skip(i+1){
            let Some(b)=sorted_keys(b) else{continue};
            let shared=a.intersection(&b).copied().collect::<Vec<_>>();
            if !shared.is_empty(){result.push((i,j,shared))}
        }
    }
    result
}
pub fn review_keep_position(s:&Snapshot,req:&Request)->Result<Plan,String>{
    p::validate_snapshot(s)?;
    no_equal_chords(s)?;
    if !s.physical.contains(&(req.row,req.col))||s.challenge.contains(&(req.row,req.col)){
        return Err("Selected coordinate is not an editable physical key".into())
    }
    let index=usize::from(req.row)*usize::from(s.limits.cols)+usize::from(req.col);
    let old=s.actions[index];let new=req.replacement;
    if json!(old)!=req.expected_old||!p::ordinary(&old)||!p::ordinary(&new)||p::exact(&old,&new){
        return Err("Fresh ordinary base key and distinct ordinary replacement required".into())
    }
    // The action protocol cannot distinguish two physical keys with the same
    // action. For position preservation the new trigger must be unused before
    // the change; otherwise the rewritten chord could activate on another key.
    if s.physical.iter().any(|&(r,c)|p::exact(&s.actions[usize::from(r)*usize::from(s.limits.cols)+usize::from(c)],&new)){
        return Err("Replacement action already has another physical coordinate".into())
    }
    let affected=s.combos.iter().enumerate().filter_map(|(i,c)|
        (!p::empty(c)&&c.actions.iter().any(|a|p::exact(a,&old))).then_some(i as u8)).collect::<Vec<_>>();
    if affected.is_empty()||affected.len()>MAX_COMBO_REWRITES{
        return Err("No affected trigger or too many slots for one bounded review".into())
    }
    let requested:BTreeSet<_>=req.selected_slots.iter().copied().collect();
    if requested.len()!=req.selected_slots.len()||requested!=affected.iter().copied().collect::<BTreeSet<_>>(){
        return Err("Select every affected combo explicitly, or choose keep matching original values".into())
    }
    let before=all_effects(s)?;
    let mut after=s.clone();after.actions[index]=new;
    for &slot in &affected{
        let c=&s.combos[usize::from(slot)];
        let draft=Draft{triggers:c.actions.iter().map(|a|if p::exact(a,&old){new}else{*a}).collect(),output:c.output,layer:c.layer};
        after.combos[usize::from(slot)]=p::checked_draft(s,&draft)?;
    }
    no_equal_chords(&after)?;
    let final_effects=all_effects(&after)?;
    let mut alternate=s.clone();alternate.actions[index]=new;
    let alt=all_effects(&alternate)?;
    let mut changes=vec![];
    for (slot,(a,b)) in before.iter().zip(&final_effects).enumerate(){
        if requested.contains(&(slot as u8)){
            let Some(before_keys)=physical_keys(a) else{return Err("Affected chord cannot be mapped uniquely to hardware".into())};
            if physical_keys(b)!=Some(before_keys)||a.layer!=b.layer||a.output!=b.output{
                return Err("Rewritten chord would not preserve exact physical triggers, layer and output".into())
            }
            changes.push(ChordChange{slot:slot as u8,before:a.clone(),after:b.clone(),
                before_definition:json!(s.combos[slot]),after_definition:json!(after.combos[slot]),matching_original_values_after:alt[slot].clone()});
        }else if a!=b{return Err("Key change would alter an unselected combo; larger review required".into())}
    }
    if overlaps(&before)!=overlaps(&final_effects){return Err("Chord overlap or shadowing would change".into())}

    // Ordered non-atomic plan. Each rewritten chord is inactive until final
    // key write, because its new trigger is absent from the old physical map.
    // Every unchanged chord stays unchanged; overlap can only disappear in
    // intermediate prefixes, never add a reachable shared chord.
    let mut intermediate=s.clone();let mut prefix=vec![snapshot_value(s)];let mut steps=vec![];
    for &slot in &affected{
        let i=slot as usize;let original=intermediate.combos[i].clone();let replacement=after.combos[i].clone();
        intermediate.combos[i]=replacement.clone();
        let effects=all_effects(&intermediate)?;
        if effects[i].reachable||effects.iter().enumerate().any(|(j,e)|!requested.contains(&(j as u8))&&e!=&before[j]){
            return Err("Intermediate prefix would activate or change an unrelated chord".into())
        }
        if overlaps(&effects).iter().any(|x|!overlaps(&before).contains(x)){return Err("Intermediate overlap would be new".into())}
        steps.push(Step::Combo{slot,old:original,new:replacement});
        prefix.push(snapshot_value(&intermediate));
    }
    intermediate.actions[index]=new;
    if snapshot_value(&intermediate)!=snapshot_value(&after){return Err("Final diff does not match exact reviewed plan".into())}
    steps.push(Step::Key{row:req.row,col:req.col,old,new});
    prefix.push(snapshot_value(&intermediate));
    let alternatives=before.iter().zip(&alt).enumerate().filter_map(|(i,(a,b))|(a!=b).then_some(i as u8)).collect();
    Ok(Plan{review:Review{choice:Choice::PreservePhysical,row:req.row,col:req.col,old_key:json!(old),new_key:json!(new),selected:changes,
        key_value_alternative_changes:alternatives,step_count:steps.len(),
        instruction:"Keep shortcut on the same physical keys. Definitions change first, then the key. Firmware does not support atomic multi-object writes; partial changes may remain if a step fails. No automatic rollback."},
        steps,binding:s.binding.clone(),prefix})
}
/// Alternative: preserve the original action-based combo definitions and
/// review actual effect changes. No combo setter exists in this plan.
pub fn review_keep_values(s:&Snapshot,req:&Request)->Result<Plan,String>{
    p::validate_snapshot(s)?;no_equal_chords(s)?;
    if !req.selected_slots.is_empty(){return Err("Keeping original values does not rewrite combo slots".into())}
    if !s.physical.contains(&(req.row,req.col))||s.challenge.contains(&(req.row,req.col)){
        return Err("Selected coordinate is not an editable physical key".into())
    }
    let index=usize::from(req.row)*usize::from(s.limits.cols)+usize::from(req.col);
    let old=s.actions[index];let new=req.replacement;
    if json!(old)!=req.expected_old||!p::ordinary(&old)||!p::ordinary(&new)||p::exact(&old,&new){
        return Err("Fresh ordinary base key and distinct ordinary replacement required".into())
    }
    let before=all_effects(s)?;
    let mut after=s.clone();after.actions[index]=new;
    let final_effects=all_effects(&after)?;
    // Action-based semantics may enable/disable a chord, but no new shared
    // reachable chord or shadow relationship is approved in first scope.
    if overlaps(&final_effects).iter().any(|x|!overlaps(&before).contains(x)){
        return Err("Original-value option would create a new overlapping reachable chord".into())
    }
    let mut changes=Vec::new();
    for (i,(a,b)) in before.iter().zip(&final_effects).enumerate(){
        let combo=&s.combos[i];
        if !p::empty(combo)&&(combo.actions.iter().any(|k|p::exact(k,&old)||p::exact(k,&new))||
            p::exact(&combo.output,&old)||p::exact(&combo.output,&new)||a!=b){
            changes.push(ChordChange{slot:i as u8,before:a.clone(),after:b.clone(),
                before_definition:json!(combo),after_definition:json!(combo),matching_original_values_after:b.clone()});
        }
    }
    let affected=before.iter().zip(&final_effects).enumerate().filter_map(|(i,(a,b))|(a!=b).then_some(i as u8)).collect();
    Ok(Plan{review:Review{choice:Choice::PreserveValues,row:req.row,col:req.col,old_key:json!(old),new_key:json!(new),
        selected:changes,key_value_alternative_changes:affected,step_count:1,
        instruction:"Keep matching original key values. Combo definitions stay unchanged; chords may stop or start working on specific physical keys. One key write only."},
        steps:vec![Step::Key{row:req.row,col:req.col,old,new}],binding:s.binding.clone(),
        prefix:vec![snapshot_value(s),snapshot_value(&after)]})
}
#[derive(Clone,Debug)]
pub struct Options{pub physical:Option<Plan>,pub values:Option<Plan>,pub physical_hold:Option<String>,pub values_hold:Option<String>}
/// Read-only generation of both choices. The selected slot set is derived for
/// display from the exact owner snapshot, not an automatic authorization.
pub fn options(s:&Snapshot,row:u8,col:u8,expected_old:Value,replacement:KeyAction)->Options{
    let affected=if row<s.limits.rows&&col<s.limits.cols{
        s.actions.get(usize::from(row)*usize::from(s.limits.cols)+usize::from(col)).map(|old|s.combos.iter().enumerate().filter_map(|(i,c)|
            (!p::empty(c)&&c.actions.iter().any(|a|p::exact(a,old))).then_some(i as u8)).collect()).unwrap_or_default()
    }else{vec![]};
    let physical=review_keep_position(s,&Request{row,col,expected_old:expected_old.clone(),replacement,selected_slots:affected});
    let values=review_keep_values(s,&Request{row,col,expected_old,replacement,selected_slots:vec![]});
    let (physical,physical_hold)=match physical{Ok(p)=>(Some(p),None),Err(e)=>(None,Some(e))};
    let (values,values_hold)=match values{Ok(p)=>(Some(p),None),Err(e)=>(None,Some(e))};
    Options{physical,values,physical_hold,values_hold}
}
impl Plan{
    pub(crate) fn steps(&self)->&[Step]{&self.steps}
    pub(crate) fn rewritten_slots(&self)->Vec<u8>{self.steps.iter().filter_map(|s|match s{Step::Combo{slot,..}=>Some(*slot),Step::Key{..}=>None}).collect()}
    pub(crate) fn classify_unlocked_readback(&self,s:&Snapshot)->Readback{
        if s.locked||s.unlocking||s.binding!=self.binding{return Readback::Unknown}
        let mut locked=s.clone();locked.locked=true;self.classify_locked_readback(&locked)
    }
    pub fn precondition_matches(&self,s:&Snapshot)->bool{
        p::validate_snapshot(s).is_ok()&&s.binding==self.binding&&snapshot_value(s)==self.prefix[0]
    }
    /// Exact locked same-session readback, not proof that a setter was or was
    /// not attempted, and not proof of persistence across reboot. A failed
    /// command that produced its intended prefix is still indeterminate.
    pub fn classify_locked_readback(&self,s:&Snapshot)->Readback{
        if p::validate_snapshot(s).is_err()||!self.binding.same_session(&s.binding)||s.binding.capture_id<self.binding.capture_id{return Readback::Unknown}
        self.prefix.iter().position(|v|v==&snapshot_value(s)).map(Readback::ExactPrefix).unwrap_or(Readback::Unknown)
    }
}

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct BatchKey{pub row:u8,pub col:u8,pub old:Value,pub new:Value}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct BatchReview{pub choice:Choice,pub keys:Vec<BatchKey>,pub selected:Vec<ChordChange>,pub rewritten_slots:Vec<u8>,pub step_count:usize}
pub(crate) struct BatchOptions{pub physical:Option<(BatchReview,Plan)>,pub values:Option<(BatchReview,Plan)>,pub physical_hold:Option<String>,pub values_hold:Option<String>}
pub(crate) fn batch_options(s:&Snapshot,keys:&[BatchKey])->BatchOptions{
    let physical=batch_plan(s,keys,Choice::PreservePhysical);
    let values=batch_plan(s,keys,Choice::PreserveValues);
    let (physical,physical_hold)=match physical{Ok(p)=>(Some(p),None),Err(e)=>(None,Some(e))};
    let (values,values_hold)=match values{Ok(p)=>(Some(p),None),Err(e)=>(None,Some(e))};
    // An alternative is meaningful only if keeping values changes shortcut
    // behavior or physical preservation is unavailable; never require a choice
    // when both plans are identical.
    let values=values.filter(|(r,_)|physical.is_none()||!r.selected.is_empty());
    BatchOptions{physical,values,physical_hold,values_hold}
}
// Existing typed HID triggers (including modifiers) and opaque output
// definitions can be read exactly even when they are not editable by the
// ordinary-key setter. Never change the meaning/physical positions of a
// protected output or a combo that includes an unlock key.
fn batch_effect(s:&Snapshot,c:&Combo)->Result<Effect,String>{
    use rynk::rmk_types::{action::Action,keycode::KeyCode};
    if p::empty(c){return p::effect(s,c)}
    if c.layer.is_some_and(|l|l!=0)||c.actions.iter().any(|a|!matches!(a,KeyAction::Single(Action::Key(KeyCode::Hid(_))))){return Err("Existing shortcut has unsupported trigger semantics".into())}
    let mut triggers=Vec::new();
    for a in &c.actions{
        let coordinates=s.physical.iter().copied().filter(|&(r,col)|p::exact(a,&s.actions[usize::from(r)*usize::from(s.limits.cols)+usize::from(col)])).collect::<Vec<_>>();
        if coordinates.len()>1{return Err("A shortcut trigger matches multiple physical keys".into())}
        triggers.push(p::Trigger{action:json!(a),coordinates});
    }
    Ok(Effect{reachable:triggers.iter().all(|t|t.coordinates.len()==1),empty:false,triggers,layer:c.layer,output:json!(c.output)})
}
fn batch_effects(s:&Snapshot)->Result<Vec<Effect>,String>{s.combos.iter().map(|c|batch_effect(s,c)).collect()}
fn batch_plan(s:&Snapshot,keys:&[BatchKey],choice:Choice)->Result<(BatchReview,Plan),String>{
    p::validate_snapshot(s)?;no_equal_chords(s)?;
    if keys.is_empty()||keys.len()>8||keys.windows(2).any(|w|(w[0].row,w[0].col)>=(w[1].row,w[1].col)){return Err("Select 1–8 distinct sorted physical keys".into())}
    let idx=|r:u8,c:u8|usize::from(r)*usize::from(s.limits.cols)+usize::from(c);
    let mut changes=Vec::new();let mut new_map=s.clone();
    for k in keys{
        if !s.physical.contains(&(k.row,k.col))||s.challenge.contains(&(k.row,k.col)){return Err("A selected position is not editable or is an unlock key".into())}
        let i=idx(k.row,k.col);let old=s.actions[i];
        let new:KeyAction=serde_json::from_value(k.new.clone()).map_err(|_|"Invalid replacement")?;
        if json!(old)!=k.old||json!(new)!=k.new||!p::ordinary(&old)||!p::ordinary(&new)||p::exact(&old,&new){return Err("Exact old ordinary keys and distinct ordinary replacements required".into())}
        if s.physical.iter().any(|&(r,c)|p::exact(&s.actions[idx(r,c)],&new))||changes.iter().any(|(_,_,_,n)|p::exact(n,&new)){
            return Err("A replacement already has a physical key. Choose unused actions for safe ordered editing.".into())
        }
        changes.push((k.row,k.col,old,new));new_map.actions[i]=new;
    }
    let before=batch_effects(s)?;let alt=batch_effects(&new_map)?;
    // An otherwise unchanged chord consisting solely of challenge keys may
    // fire while the user unlocks. The typed challenge must never itself
    // become an activation path for any reachable existing shortcut.
    if before.iter().filter_map(physical_keys).any(|keys|keys.iter().all(|rc|s.challenge.contains(rc))){
        return Err("Physical unlock keys would activate an existing shortcut; stop and use another supported configuration path".into())
    }
    let mut after=new_map.clone();let mut rewritten=Vec::new();
    if choice==Choice::PreservePhysical{
        for (i,c) in s.combos.iter().enumerate(){
            let mut affected=false;
            let triggers=c.actions.iter().map(|a|{
                if let Some((_,_,_,n))=changes.iter().find(|(_,_,o,_)|p::exact(a,o)){affected=true;*n}else{*a}
            }).collect::<Vec<_>>();
            if affected{
                if physical_keys(&before[i]).is_none(){return Err("Affected shortcut cannot be mapped uniquely to physical keys".into())}
                if !p::permitted_output(&c.output,&s.limits)||before[i].triggers.iter().any(|t|t.coordinates.iter().any(|rc|s.challenge.contains(rc))){return Err("A protected shortcut cannot be rewritten; preserve its existing behavior or revise the draft".into())}
                if triggers.iter().enumerate().any(|(j,a)|triggers[..j].iter().any(|b|p::exact(a,b))){return Err("Rewritten shortcut has duplicate trigger values".into())}
                let replacement=Combo::new(triggers.iter().copied(),c.output,c.layer);
                if replacement.actions.len()!=triggers.len(){return Err("Shortcut encoding would truncate".into())}
                after.combos[i]=replacement;
                rewritten.push(i as u8);
            }
        }
        if rewritten.len()>MAX_COMBO_REWRITES{return Err("More than four shortcuts need changes; use a smaller draft".into())}
    }
    no_equal_chords(&after)?;let final_effects=batch_effects(&after)?;
    let mut selected=Vec::new();
    for (i,(a,b)) in before.iter().zip(&final_effects).enumerate(){
        let rew=rewritten.contains(&(i as u8));
        if choice==Choice::PreservePhysical{
            if rew&&(physical_keys(a)!=physical_keys(b)||a.layer!=b.layer||a.output!=b.output){return Err("Shortcut would not preserve its exact physical keys, layer and output".into())}
            if !rew&&a!=b{return Err("Unselected shortcut would change; choose original values or revise draft".into())}
        }
        if a!=b&&(!p::permitted_output(&s.combos[i].output,&s.limits)||a.triggers.iter().chain(&b.triggers).any(|t|t.coordinates.iter().any(|rc|s.challenge.contains(rc)))){return Err("Draft would alter a protected shortcut or one using an unlock key".into())}
        if rew||a!=b{selected.push(ChordChange{slot:i as u8,before:a.clone(),after:b.clone(),before_definition:json!(s.combos[i]),after_definition:json!(after.combos[i]),matching_original_values_after:alt[i].clone()});}
    }
    let base_overlap=overlaps(&before);
    if choice==Choice::PreservePhysical&&base_overlap!=overlaps(&final_effects){return Err("Shortcut overlap would change".into())}
    let mut intermediate=s.clone();let mut prefix=vec![snapshot_value(s)];let mut steps=Vec::new();
    // Never introduce an active new shortcut in an intermediate state. An
    // affected chord can only disappear and reappear on its reviewed set.
    let safe_prefix=|map:&Snapshot|->Result<(),String>{
        let effects=batch_effects(map)?;
        if overlaps(&effects).iter().any(|x|!base_overlap.contains(x)){return Err("Intermediate shortcut overlap would be new".into())}
        for (i,e) in effects.iter().enumerate(){
            if e.reachable&&sorted_keys(e)!=sorted_keys(&before[i])&&sorted_keys(e)!=sorted_keys(&final_effects[i]){return Err("Intermediate shortcut would activate on unreviewed keys".into())}
            if choice==Choice::PreservePhysical&&!rewritten.contains(&(i as u8))&&e!=&before[i]{return Err("Intermediate unrelated shortcut would change".into())}
        }
        Ok(())
    };
    for &slot in &rewritten{let i=usize::from(slot);let old=intermediate.combos[i].clone();let new=after.combos[i].clone();intermediate.combos[i]=new.clone();safe_prefix(&intermediate)?;
        steps.push(Step::Combo{slot,old,new});prefix.push(snapshot_value(&intermediate));}
    for &(row,col,old,new) in &changes{intermediate.actions[idx(row,col)]=new;safe_prefix(&intermediate)?;steps.push(Step::Key{row,col,old,new});prefix.push(snapshot_value(&intermediate));}
    if snapshot_value(&intermediate)!=snapshot_value(&after){return Err("Final batch differs from review".into())}
    let batch=BatchReview{choice,keys:keys.to_vec(),selected,rewritten_slots:rewritten,step_count:steps.len()};
    let first=&keys[0];
    // Shared execution guards and exact-prefix readback; the single-key review
    // is not exposed for this batch.
    let plan=Plan{review:Review{choice,row:first.row,col:first.col,old_key:first.old.clone(),new_key:first.new.clone(),selected:vec![],key_value_alternative_changes:vec![],step_count:steps.len(),instruction:"Batch execution only"},steps,binding:s.binding.clone(),prefix};
    Ok((batch,plan))
}
