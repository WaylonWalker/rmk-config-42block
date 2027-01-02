//! Pure planning only: emulate physical-position combos on current action
//! based Rynk 0.4 by reviewing an explicit multi-object diff. Not linked to
//! owner/transport; no setter or rollback. Future execution must consume a
//! single confirmation, physical challenge, bounded ordered steps, readback
//! after every attempt, relock and classify exact partial state.
use crate::behavior_combo_policy::{self as p,Binding,Snapshot,Effect,Draft};
use rynk::rmk_types::{action::KeyAction,combo::Combo};
use serde::{Serialize,Deserialize};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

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
    // Use the same exact collision/order policy for a one-key review and a
    // quick draft. No affected shortcut now correctly defaults to physical.
    let keys=[BatchKey{row,col,old:expected_old.clone(),new:json!(replacement)}];
    let convert=|choice|batch_plan(s,&keys,choice).map(|(r,mut plan)|{
        let mut selected=r.selected;
        if choice==Choice::PreserveValues{
            // Keep the prior single-key review's output-only references visible
            // even though action-based outputs are not rewritten or moved.
            let mut after=s.clone();let i=usize::from(row)*usize::from(s.limits.cols)+usize::from(col);after.actions[i]=replacement;
            if let (Ok(before),Ok(final_effects))=(batch_effects(s),batch_effects(&after)){
                for (i,c) in s.combos.iter().enumerate(){
                    if !p::empty(c)&&!ambiguous(&before[i])&&!ambiguous(&final_effects[i])&&(json!(c.output)==expected_old||p::exact(&c.output,&replacement))&&!selected.iter().any(|ch|usize::from(ch.slot)==i){
                        selected.push(ChordChange{slot:i as u8,before:before[i].clone(),after:final_effects[i].clone(),before_definition:json!(c),after_definition:json!(c),matching_original_values_after:final_effects[i].clone()});
                    }
                }
                selected.sort_by_key(|ch|ch.slot);
            }
        }
        let alternatives=selected.iter().filter_map(|ch|(ch.before!=ch.matching_original_values_after).then_some(ch.slot)).collect();
        plan.review=Review{choice,row,col,old_key:expected_old.clone(),new_key:json!(replacement),selected,key_value_alternative_changes:alternatives,step_count:r.step_count,
            instruction:if choice==Choice::PreservePhysical{"Keep shortcuts on the same physical keys. Apply only the verified ordered writes. Some changes may remain if a step fails; no automatic rollback."}else{"Keep matching original key values. Combo definitions stay unchanged; shortcuts may stop or start working on specific physical keys."}};
        plan
    });
    let (physical,physical_hold)=match convert(Choice::PreservePhysical){Ok(p)=>(Some(p),None),Err(e)=>(None,Some(e))};
    let (values,values_hold)=match convert(Choice::PreserveValues){Ok(p)=>(Some(p),None),Err(e)=>(None,Some(e))};
    Options{physical,values,physical_hold,values_hold}
}
impl Plan{
    pub(crate) fn steps(&self)->&[Step]{&self.steps}
    pub(crate) fn rewritten_slots(&self)->Vec<u8>{let mut slots=self.steps.iter().filter_map(|s|match s{Step::Combo{slot,..}=>Some(*slot),Step::Key{..}=>None}).collect::<Vec<_>>();slots.sort_unstable();slots}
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
fn batch_effects(s:&Snapshot)->Result<Vec<Effect>,String>{
    use rynk::rmk_types::{action::Action,keycode::KeyCode};
    // The pinned firmware matches the incoming KeyAction on its active layer.
    // validate_snapshot requires base HID + transparent upper layers, so
    // scoped chords have the same physical mapping on every allowed layer.
    let mut by_action:BTreeMap<String,Vec<(u8,u8)>>=BTreeMap::new();
    let idx=|r:u8,c:u8|usize::from(r)*usize::from(s.limits.cols)+usize::from(c);
    for &(r,c) in &s.physical{
        by_action.entry(serde_json::to_string(&s.actions[idx(r,c)]).map_err(|_|"Cannot encode physical action")?).or_default().push((r,c));
    }
    s.combos.iter().map(|c|{
        if p::empty(c){return p::effect(s,c)}
        if c.actions.iter().any(|a|!matches!(a,KeyAction::Single(Action::Key(KeyCode::Hid(_))))){return Err("Existing shortcut has unsupported trigger semantics".into())}
        let mut triggers=Vec::new();
        for a in &c.actions{
            let encoded=serde_json::to_string(a).map_err(|_|"Cannot encode shortcut trigger")?;
            let coordinates=by_action.get(&encoded).cloned().unwrap_or_default();
            triggers.push(p::Trigger{action:json!(a),coordinates});
        }
        // Multiple matching coordinates are visible, not silently collapsed.
        // A plan may keep an existing ambiguous chord unchanged; it may never
        // create or modify one because the wire protocol has no positions.
        Ok(Effect{reachable:triggers.iter().all(|t|!t.coordinates.is_empty()),empty:false,triggers,layer:c.layer,output:json!(c.output)})
    }).collect()
}
fn ambiguous(e:&Effect)->bool{e.triggers.iter().any(|t|t.coordinates.len()>1)}
fn batch_overlaps(effects:&[Effect])->Vec<(usize,usize,Vec<(u8,u8)>)>{
    // Conservatively include all candidate coordinates of an already
    // ambiguous chord. An unchanged ambiguous definition is not authority
    // to introduce a new reachable shortcut sharing any of those candidates.
    let mut result=Vec::new();
    for (i,a) in effects.iter().enumerate(){
        if !a.reachable||a.empty{continue}
        let keys=a.triggers.iter().flat_map(|t|t.coordinates.iter().copied()).collect::<BTreeSet<_>>();
        for (j,b) in effects.iter().enumerate().skip(i+1){
            if !b.reachable||b.empty||a.layer.is_some()&&b.layer.is_some()&&a.layer!=b.layer{continue}
            let other=b.triggers.iter().flat_map(|t|t.coordinates.iter().copied()).collect::<BTreeSet<_>>();
            let shared=keys.intersection(&other).copied().collect::<Vec<_>>();
            if !shared.is_empty(){result.push((i,j,shared));}
        }
    }result
}
fn challenge_can_trigger(e:&Effect,challenge:&[(u8,u8)])->bool{
    e.reachable&&!e.empty&&e.triggers.iter().all(|t|t.coordinates.iter().any(|rc|challenge.contains(rc)))
}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct Collision{
    pub action:Value,pub before:Vec<(u8,u8)>,pub after:Vec<(u8,u8)>,pub draft_positions:Vec<(u8,u8)>
}
/// No authority and no speculative position mapping. Exact local evidence
/// for highlighting duplicate assignments when a plan is unavailable.
pub(crate) fn batch_collisions(s:&Snapshot,keys:&[BatchKey])->Vec<Collision>{
    if p::validate_snapshot(s).is_err()||keys.len()>8{return vec![]}
    let idx=|r:u8,c:u8|usize::from(r)*usize::from(s.limits.cols)+usize::from(c);
    let mut after=s.actions.clone();let mut changed=Vec::new();
    for k in keys{
        if !s.physical.contains(&(k.row,k.col)){return vec![]}
        let i=idx(k.row,k.col);let Ok(new)=serde_json::from_value::<KeyAction>(k.new.clone())else{return vec![]};
        if json!(s.actions[i])!=k.old||json!(new)!=k.new||!p::ordinary(&new){return vec![]}
        after[i]=new;changed.push((k.row,k.col));
    }
    let mut seen=BTreeSet::new();let mut collisions=Vec::new();
    for k in keys{for value in [&k.old,&k.new]{
        let Ok(encoded)=serde_json::to_string(value)else{continue};if !seen.insert(encoded){continue}
        let mut before=s.physical.iter().copied().filter(|&(r,c)|json!(s.actions[idx(r,c)])==*value).collect::<Vec<_>>();before.sort_unstable();
        let mut final_keys=s.physical.iter().copied().filter(|&(r,c)|json!(after[idx(r,c)])==*value).collect::<Vec<_>>();final_keys.sort_unstable();
        if before.len()<=1&&final_keys.len()<=1&&(before.is_empty()||final_keys.is_empty()||before==final_keys){continue}
        let draft_positions=changed.iter().copied().filter(|rc|before.contains(rc)||final_keys.contains(rc)).collect::<Vec<_>>();
        collisions.push(Collision{action:value.clone(),before,after:final_keys,draft_positions});
    }}
    collisions
}
// A subset of distinct writes describes one exact intermediate snapshot,
// independent of order. Memoize failed subsets; at most 2^12 states.
// No scratch binding, duplicated setter, reset, or firmware-side atomicity.
fn ordered_steps(s:&Snapshot,candidates:&[Step],safe:&impl Fn(&Snapshot)->bool)->Option<Vec<Step>>{
    if candidates.is_empty()||candidates.len()>12{return None}
    let count=1usize<<candidates.len();let mut failed=vec![false;count];let mut path=Vec::new();let mut map=s.clone();
    fn set(map:&mut Snapshot,step:&Step,forward:bool){
        match step{
            Step::Combo{slot,old,new}=>map.combos[usize::from(*slot)]=if forward{new.clone()}else{old.clone()},
            Step::Key{row,col,old,new}=>{let i=usize::from(*row)*usize::from(map.limits.cols)+usize::from(*col);map.actions[i]=if forward{*new}else{*old};}
        }
    }
    fn walk(map:&mut Snapshot,steps:&[Step],mask:usize,failed:&mut [bool],path:&mut Vec<Step>,safe:&impl Fn(&Snapshot)->bool)->bool{
        if mask==failed.len()-1{return true}
        if failed[mask]{return false}
        for (i,step) in steps.iter().enumerate(){
            let bit=1usize<<i;if mask&bit!=0||failed[mask|bit]{continue}
            set(map,step,true);
            if safe(map){
                path.push(step.clone());
                if walk(map,steps,mask|bit,failed,path,safe){return true}
                path.pop();
            }else{failed[mask|bit]=true}
            set(map,step,false);
        }
        failed[mask]=true;false
    }
    walk(&mut map,candidates,0,&mut failed,&mut path,safe).then_some(path)
}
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
        changes.push((k.row,k.col,old,new));new_map.actions[i]=new;
    }
    let before=batch_effects(s)?;let alt=batch_effects(&new_map)?;
    // An otherwise unchanged chord consisting solely of challenge keys may
    // fire while the user unlocks. The typed challenge must never itself
    // become an activation path for any reachable existing shortcut.
    if before.iter().any(|e|challenge_can_trigger(e,&s.challenge)){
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
        if (ambiguous(a)||ambiguous(b))&&(a!=b||rew){return Err("A shortcut trigger would match multiple physical keys. Keep its coordinates unique or choose a different action.".into())}
        if a!=b&&(!p::permitted_output(&s.combos[i].output,&s.limits)||a.triggers.iter().chain(&b.triggers).any(|t|t.coordinates.iter().any(|rc|s.challenge.contains(rc)))){return Err("Draft would alter a protected shortcut or one using an unlock key".into())}
        if rew||a!=b{selected.push(ChordChange{slot:i as u8,before:a.clone(),after:b.clone(),before_definition:json!(s.combos[i]),after_definition:json!(after.combos[i]),matching_original_values_after:alt[i].clone()});}
    }
    let base_overlap=batch_overlaps(&before);
    if choice==Choice::PreservePhysical&&base_overlap!=batch_overlaps(&final_effects){return Err("Shortcut overlap would change".into())}
    // A moved value may already be assigned to another draft key. Rather
    // than blanket-rejecting, search ordering of the exact final setters.
    // Every intermediate snapshot is checked; cycles that would need a
    // scratch mapping (or an atomic firmware primitive) remain on HOLD.
    let safe_prefix=|map:&Snapshot|->bool{
        if no_equal_chords(map).is_err(){return false}
        let Ok(effects)=batch_effects(map)else{return false};
        if batch_overlaps(&effects).iter().any(|x|!base_overlap.contains(x)){return false}
        for (i,e) in effects.iter().enumerate(){
            if challenge_can_trigger(e,&s.challenge){return false}
            if ambiguous(e){if e!=&before[i]{return false}continue}
            if e.reachable&&sorted_keys(e)!=sorted_keys(&before[i])&&sorted_keys(e)!=sorted_keys(&final_effects[i]){return false}
            if choice==Choice::PreservePhysical&&!rewritten.contains(&(i as u8))&&e!=&before[i]{return false}
        }
        true
    };
    let mut candidates=Vec::new();
    for &slot in &rewritten{let i=usize::from(slot);candidates.push(Step::Combo{slot,old:s.combos[i].clone(),new:after.combos[i].clone()});}
    for &(row,col,old,new) in &changes{candidates.push(Step::Key{row,col,old,new});}
    let steps=ordered_steps(s,&candidates,&safe_prefix).ok_or("No safe order for these exact writes. Move a conflicting binding in the draft or split the changes; swaps that require an intermediate value cannot be proven by this firmware.")?;
    let mut intermediate=s.clone();let mut prefix=vec![snapshot_value(s)];
    for step in &steps{
        match step{Step::Combo{slot,new,..}=>intermediate.combos[usize::from(*slot)]=new.clone(),
            Step::Key{row,col,new,..}=>intermediate.actions[idx(*row,*col)]=*new}
        if !safe_prefix(&intermediate){return Err("Ordered write proof changed".into())}
        prefix.push(snapshot_value(&intermediate));
    }
    if snapshot_value(&intermediate)!=snapshot_value(&after){return Err("Final batch differs from review".into())}
    let batch=BatchReview{choice,keys:keys.to_vec(),selected,rewritten_slots:rewritten,step_count:steps.len()};
    let first=&keys[0];
    // Shared execution guards and exact-prefix readback; the single-key review
    // is not exposed for this batch.
    let plan=Plan{review:Review{choice,row:first.row,col:first.col,old_key:first.old.clone(),new_key:first.new.clone(),selected:vec![],key_value_alternative_changes:vec![],step_count:steps.len(),instruction:"Batch execution only"},steps,binding:s.binding.clone(),prefix};
    Ok((batch,plan))
}

#[cfg(test)]
mod ordered_batch_tests{
    use super::*;
    fn hid(name:&str)->KeyAction{serde_json::from_value(json!({"Single":{"Key":{"Hid":name}}})).unwrap()}
    fn fixture(names:&[&str],layers:u8,combos:Vec<Combo>)->Snapshot{
        let cols=u8::try_from(names.len()).unwrap();
        let mut actions=names.iter().map(|n|hid(n)).collect::<Vec<_>>();
        actions.extend(std::iter::repeat_n(KeyAction::Transparent,usize::from(layers-1)*usize::from(cols)));
        let mut table=combos;while table.len()<4{table.push(Combo::empty());}
        Snapshot{binding:Binding{product:"tmk-sam".into(),serial:"rynk:ordered".into(),vendor_id:0x4c4b,product_id:0x4643,instance:"0123456789abcdef0123456789abcdef".into(),generation:1,capture_id:1,exact_usb:true},limits:p::Limits{rows:1,cols,layers,max_combos:4,max_combo_keys:4,storage_enabled:true,ble_enabled:true,num_ble_profiles:3},locked:true,unlocking:false,challenge:vec![(0,0),(0,1)],physical:(0..cols).map(|c|(0,c)).collect(),actions,current_layer:0,default_layer:0,indirect_empty:true,combos:table}
    }
    fn chord(a:&str,b:&str,layer:Option<u8>)->Combo{Combo::new([hid(a),hid(b)],hid("F1"),layer)}
    fn key(col:u8,old:&str,new:&str)->BatchKey{BatchKey{row:0,col,old:json!(hid(old)),new:json!(hid(new))}}
    fn apply_prefix(s:&Snapshot,plan:&Plan)->Snapshot{
        let mut map=s.clone();assert_eq!(plan.classify_locked_readback(&map),Readback::ExactPrefix(0));
        for (i,step) in plan.steps().iter().enumerate(){
            match step{
                Step::Combo{slot,new,..}=>map.combos[usize::from(*slot)]=new.clone(),
                Step::Key{row,col,new,..}=>map.actions[usize::from(*row)*usize::from(map.limits.cols)+usize::from(*col)]=*new
            }
            assert_eq!(plan.classify_locked_readback(&map),Readback::ExactPrefix(i+1));
            let before=batch_effects(s).unwrap();let current=batch_effects(&map).unwrap();
            for (original,now) in before.iter().zip(&current){assert!(!challenge_can_trigger(now,&map.challenge));if ambiguous(now){assert_eq!(now,original)}else if now.reachable{assert_eq!(sorted_keys(now),sorted_keys(original));}}

        }map
    }
    #[test]fn sam_wasd_to_arrows_preserves_unique_physical_shortcuts(){
        let s=fixture(&["Escape","F","W","A","S","D","Q","Z"],1,vec![chord("W","A",None),chord("S","D",Some(0))]);
        let keys=[key(2,"W","Up"),key(3,"A","Left"),key(4,"S","Down"),key(5,"D","Right")];
        let (review,plan)=batch_plan(&s,&keys,Choice::PreservePhysical).unwrap();
        assert_eq!(review.step_count,6);assert_eq!(plan.rewritten_slots(),vec![0,1]);
        let final_map=apply_prefix(&s,&plan);assert_eq!(final_map.actions[2],hid("Up"));
        assert_eq!(physical_keys(&batch_effects(&s).unwrap()[0]),physical_keys(&batch_effects(&final_map).unwrap()[0]));
    }
    #[test]fn ordinary_duplicate_without_shortcut_is_legal_but_ambiguous_chord_is_not(){
        let s=fixture(&["Escape","F","W","Up","Q","Z"],1,vec![chord("Q","Z",None)]);
        let keys=[key(2,"W","Up")];let (_,plan)=batch_plan(&s,&keys,Choice::PreservePhysical).unwrap();
        assert_eq!(plan.steps().len(),1);assert_eq!(batch_collisions(&s,&keys)[0].after,vec![(0,2),(0,3)]);
        let mut used=s.clone();used.combos[0]=chord("W","Q",None);
        let o=batch_options(&used,&keys);assert!(o.physical.is_none());assert!(o.values.is_some()); // explicit value-policy choice, no arbitrary reassignment
        let mut both=used.clone();both.combos[1]=chord("Up","Z",None);
        let o=batch_options(&both,&keys);assert!(o.physical.is_none()&&o.values.is_none());
    }
    #[test]fn dependency_chain_orders_existing_values_without_scratch(){
        let s=fixture(&["Escape","F","A","B","D","E"],1,vec![chord("A","D",None),chord("B","E",None)]);
        let keys=[key(2,"A","B"),key(3,"B","C")];
        let (_,plan)=batch_plan(&s,&keys,Choice::PreservePhysical).unwrap();
        assert_eq!(plan.rewritten_slots(),vec![0,1]);
        let writes=plan.steps().iter().filter_map(|x|if let Step::Key{col,..}=x{Some(*col)}else{None}).collect::<Vec<_>>();
        let mut written= writes.clone();written.sort_unstable();assert_eq!(written,vec![2,3]);let final_map=apply_prefix(&s,&plan);
        // The solver may rewrite a chord first so a temporary duplicate is
        // not referenced by any shortcut; the exact prefix proof, not a
        // guessed row ordering, establishes safety.
        assert_eq!(final_map.actions[2],hid("B"));assert_eq!(final_map.actions[3],hid("C"));
    }
    #[test]fn affected_swap_cycle_requires_hold_but_unrelated_swap_has_exact_prefix(){
        let s=fixture(&["Escape","F","A","B","D","E"],1,vec![chord("A","D",None),chord("B","E",None)]);
        let keys=[key(2,"A","B"),key(3,"B","A")];let o=batch_options(&s,&keys);assert!(o.physical.is_none()&&o.values.is_none());
        assert_eq!(batch_collisions(&s,&keys).len(),2);
        let mut unused=s.clone();unused.combos[0]=chord("D","E",None);unused.combos[1]=Combo::empty();
        let (_,plan)=batch_plan(&unused,&keys,Choice::PreservePhysical).unwrap();
        assert_eq!(plan.steps().len(),2);apply_prefix(&unused,&plan);
        let cycle=fixture(&["Escape","F","A","B","C","D","E","G"],1,vec![chord("A","D",None),chord("B","E",None)]);
        let keys=[key(2,"A","B"),key(3,"B","C"),key(4,"C","A")];
        // C has no existing shortcut trigger; an exact order can temporarily
        // duplicate that ordinary value after the relevant rewrite.
        let (_,safe)=batch_plan(&cycle,&keys,Choice::PreservePhysical).unwrap();apply_prefix(&cycle,&safe);
        let mut fully_referenced=cycle.clone();fully_referenced.combos[2]=chord("C","G",None);
        assert!(batch_plan(&fully_referenced,&keys,Choice::PreservePhysical).is_err());
    }
    #[test]fn transparent_upper_layers_preserve_disjoint_exact_scopes(){
        let s=fixture(&["Escape","F","W","A","Q"],2,vec![chord("W","A",Some(0)),chord("W","A",Some(1))]);
        let keys=[key(2,"W","Up")];let (review,plan)=batch_plan(&s,&keys,Choice::PreservePhysical).unwrap();
        assert_eq!(review.rewritten_slots,vec![0,1]);let final_map=apply_prefix(&s,&plan);
        assert_eq!(final_map.combos[1].layer,Some(1));assert_eq!(final_map.actions[5],KeyAction::Transparent);
    }
    #[test]fn unchanged_ambiguous_shortcut_is_not_permission_for_new_overlap(){
        let s=fixture(&["Escape","F","A","A","Q","W","E"],1,vec![chord("A","Q",None),chord("Up","Q",None)]);
        let keys=[key(5,"W","Up")];let o=batch_options(&s,&keys);assert!(o.physical.is_none()&&o.values.is_none());
        let mut independent=s.clone();independent.combos[1]=chord("Up","E",None);
        let o=batch_options(&independent,&keys);assert!(o.physical.is_none()&&o.values.is_some()); // explicit value policy, no possible shared key
    }
    #[test]fn existing_ambiguous_challenge_never_authorizes_write_and_exact_snapshot_still_fenced(){
        let s=fixture(&["Escape","F","Escape","W","A"],1,vec![chord("Escape","F",None)]);
        assert!(batch_plan(&s,&[key(3,"W","Up")],Choice::PreservePhysical).is_err());
        let s=fixture(&["Escape","F","W","A","Q"],1,vec![chord("W","A",None)]);
        assert!(batch_plan(&s,&[key(2,"W","W")],Choice::PreservePhysical).is_err());
        let (_,plan)=batch_plan(&s,&[key(2,"W","Up")],Choice::PreservePhysical).unwrap();
        let mut stale=s.clone();stale.actions[4]=hid("Z");assert!(!plan.precondition_matches(&stale));assert_eq!(plan.classify_locked_readback(&stale),Readback::Unknown);
    }
}
