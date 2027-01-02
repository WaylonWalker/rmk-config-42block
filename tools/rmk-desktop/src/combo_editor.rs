//! First guarded action-combo editor. Only explicit USB owner actions, no
//! direct device I/O or raw setters. Every value is validated against an exact
//! bound review; disconnect/unknown applies never become retry buttons.
use crate::editor_state::{self,BoundReply,Session};
use crate::extended_editor::{self,Kind};
use super::{bench};
use eframe::egui::{self,RichText};
use serde::{Serialize,Deserialize};
use serde_json::{Value,json};
use std::{time::Instant,path::{Path,PathBuf},fs,io::Write};

#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct Selection{
    pub session:Session,pub capture_id:u64,pub revision:u64,pub physical:Vec<(u8,u8)>,pub triggers:Vec<String>,
}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct Identity{session:Session,capture_id:u64,request_id:u64}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct DraftWire{triggers:Vec<Value>,output:Value,layer:Option<u8>}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct Preview{identity:Identity,slot:u8,expected_old:Value,draft:DraftWire}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct Apply{identity:Identity,slot:u8,expected_old:Value,expected_new:Value,preview_request_id:u64,token:String}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
enum PairChoice{PreservePhysical,PreserveValues}
fn policy_path()->Option<PathBuf>{
    let root=std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p|p.is_absolute())
        .or_else(||std::env::var_os("HOME").map(PathBuf::from).filter(|p|p.is_absolute()).map(|p|p.join(".config")))?;
    Some(root.join("ticklemykeys").join("shortcut-policy-v1"))
}
fn read_preference(path:&Path)->PairChoice{
    let value=fs::symlink_metadata(path).ok().filter(|m|m.is_file()&&m.len()<=64).and_then(|_|fs::read_to_string(path).ok());
    match value.as_deref().map(str::trim){Some("preserve_values")=>PairChoice::PreserveValues,_=>PairChoice::PreservePhysical}
}
fn persist_preference(path:&Path,choice:PairChoice)->std::io::Result<()>{
    let parent=path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;fs::create_dir_all(parent)?;
    if let Ok(m)=fs::symlink_metadata(path){if !m.is_file(){return Err(std::io::ErrorKind::InvalidData.into())}}
    let tmp=path.with_extension(format!("tmp-{}",std::process::id()));
    let mut opts=fs::OpenOptions::new();opts.write(true).create_new(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
    let mut file=opts.open(&tmp)?;
    let value=match choice{PairChoice::PreservePhysical=>"preserve_physical\n",PairChoice::PreserveValues=>"preserve_values\n"};
    let result=(||{file.write_all(value.as_bytes())?;file.sync_all()?;drop(file);fs::rename(&tmp,path)})();
    if result.is_err(){let _=fs::remove_file(tmp);}result
}
fn preferred_default()->PairChoice{
    #[cfg(test)]{PairChoice::PreservePhysical}
    #[cfg(not(test))]{policy_path().as_deref().map(read_preference).unwrap_or(PairChoice::PreservePhysical)}
}
fn choose_preference(preferred:PairChoice,physical:bool,values:bool,equivalent:bool)->Option<PairChoice>{
    match preferred{
        PairChoice::PreservePhysical=>physical.then_some(PairChoice::PreservePhysical),
        PairChoice::PreserveValues=>if values{Some(PairChoice::PreserveValues)}else if physical&&equivalent{Some(PairChoice::PreservePhysical)}else{None},
    }
}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct PairPreview{identity:Identity,row:u8,col:u8,expected_old:Value,candidate_name:String}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct PairApply{identity:Identity,row:u8,col:u8,expected_old:Value,expected_new:Value,preview_request_id:u64,token:String,choice:PairChoice,rewritten_slots:Vec<u8>}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BatchKey{pub row:u8,pub col:u8,pub old:Value,pub new:Value}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct BatchPreview{identity:Identity,keys:Vec<BatchKey>}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct BatchApply{identity:Identity,keys:Vec<BatchKey>,preview_request_id:u64,token:String,choice:PairChoice,rewritten_slots:Vec<u8>}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct ExtInspect{identity:Identity,kind:Kind,index:u8}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct ExtPreview{identity:Identity,draft:Value}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct ExtApply{identity:Identity,kind:Kind,index:u8,expected_old:Value,expected_new:Value,preview_request_id:u64,token:String}
#[derive(Clone,Debug,Serialize)]
#[serde(tag="op",content="data",rename_all="snake_case")]
pub(crate) enum Request{InspectCombos(Identity),PreviewCombo(Preview),ApplyCombo(Apply),PreviewKeyCombo(PairPreview),ApplyKeyCombo(PairApply),PreviewBatch(BatchPreview),ApplyBatch(BatchApply),InspectExtended(ExtInspect),PreviewExtended(ExtPreview),ApplyExtended(ExtApply)}
impl Request{
    pub(crate) fn binding(&self)->(&Session,u64,u64){
        let i=match self{Self::InspectCombos(i)=>i,Self::PreviewCombo(p)=>&p.identity,Self::ApplyCombo(a)=>&a.identity,Self::PreviewKeyCombo(p)=>&p.identity,Self::ApplyKeyCombo(a)=>&a.identity,Self::PreviewBatch(p)=>&p.identity,Self::ApplyBatch(a)=>&a.identity,Self::InspectExtended(a)=>&a.identity,Self::PreviewExtended(a)=>&a.identity,Self::ApplyExtended(a)=>&a.identity};
        (&i.session,i.capture_id,i.request_id)
    }
    pub(crate) fn request_id(&self)->u64{self.binding().2}
}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition{actions:Vec<Value>,output:Value,layer:Option<u8>}
impl Definition{
    fn value(&self)->Value{json!({"actions":self.actions,"output":self.output,"layer":self.layer})}
    fn empty(&self)->bool{self.actions.is_empty()&&self.output==json!("No")&&self.layer.is_none()}
    fn editable(&self)->bool{self.empty()||(self.actions.len()>=2&&self.actions.iter().all(|a|editor_state::exact_hid(a).is_some())&&output_name(&self.output).is_some()&&self.layer.is_none_or(|l|l==0))}
}
fn output_name(v:&Value)->Option<String>{
    if let Some(s)=editor_state::exact_hid(v){return Some(s.into())}
    let n=v.get("Single")?.get("User")?.as_u64().filter(|n|*n<=u8::MAX as u64)?;
    (v==&json!({"Single":{"User":n}})).then(||format!("BLE profile {n}"))
}
fn output_value(name:&str)->Option<Value>{
    if let Some(raw)=name.strip_prefix("BLE profile "){let n=raw.parse::<u8>().ok()?;return Some(json!({"Single":{"User":n}}))}
    editor_state::hid(name)
}
fn scope_label(layer:Option<u8>)->String{match layer{None=>"Scope: All layers".into(),Some(0)=>"Scope: Base layer".into(),Some(n)=>format!("Scope: Layer {n}")}}
fn action_label(a:&Value)->String{output_name(a).unwrap_or_else(||if a==&json!("No"){"None".into()}else{"Unsupported action".into()})}
fn brief(d:&Definition)->String{
    if d.empty(){return "Unused".into()}
    format!("{} → {}",d.actions.iter().map(action_label).collect::<Vec<_>>().join(" + "),action_label(&d.output))
}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Inspect{ok:bool,stage:String,slots:Vec<Definition>,max_combo_keys:u8,editable:bool,reason:Option<String>,write_attempted:bool,ble_enabled:bool,num_ble_profiles:u8}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Trigger{action:Value,coordinates:Vec<(u8,u8)>}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Effect{triggers:Vec<Trigger>,reachable:bool,empty:bool,layer:Option<u8>,output:Value}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Review{slot:u8,before:Effect,after:Effect,preserves_other_slots:bool,definitions_are_action_based:bool,warning:String}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt{token:String,request_id:u64,expires_in_seconds:u64,review:Review,challenge:Vec<(u8,u8)>,write_attempted:bool,old_definition:Value,new_definition:Value}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewReply{ok:bool,stage:String,receipt:Receipt}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyReceipt{status:String,write_attempted:bool,lock_verified:bool,reconnect:bool,reason:Option<String>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyReply{ok:bool,stage:String,slot:u8,old_definition:Value,new_definition:Value,receipt:ApplyReceipt}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Refusal{ok:bool,error:String,write_attempted:bool}
fn refusal(v:&Value)->Option<String>{
    let r:Refusal=serde_json::from_value(v.clone()).ok()?;
    (!r.ok&&!r.write_attempted&&!r.error.trim().is_empty()&&r.error.len()<=4096).then_some(r.error)
}
fn unique_physical(rc:&[(u8,u8)],physical:&[(u8,u8)])->bool{
    let mut v=rc.to_vec();v.sort_unstable();v.dedup();
    v.len()==rc.len()&&rc.iter().all(|x|physical.contains(x))
}
fn effect_matches_mode(e:&Effect,definition:&Value,physical:&[(u8,u8)],display_ambiguous:bool)->bool{
    let Ok(d)=serde_json::from_value::<Definition>(definition.clone())else{return false};
    if e.empty!=d.empty()||e.layer!=d.layer||e.output!=d.output||e.triggers.len()!=d.actions.len(){return false}
    if e.empty{return !e.reachable}
    if !e.triggers.iter().zip(d.actions).all(|(t,a)|t.action==a&&(display_ambiguous||t.coordinates.len()<=1)&&unique_physical(&t.coordinates,physical)){return false}
    let coordinates=e.triggers.iter().flat_map(|t|t.coordinates.iter().copied()).collect::<Vec<_>>();
    unique_physical(&coordinates,physical)&&e.reachable==e.triggers.iter().all(|t|if display_ambiguous{!t.coordinates.is_empty()}else{t.coordinates.len()==1})
}
fn effect_matches(e:&Effect,definition:&Value,physical:&[(u8,u8)])->bool{effect_matches_mode(e,definition,physical,false)}
struct DraftUi{slot:u8,triggers:Vec<String>,output:String,base:bool}
#[derive(Clone)]
struct Intent{slot:u8,old:Value,new:Value,request_id:u64,requested:Instant}
struct Confirm{intent:Intent,receipt:Receipt}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct PairChord{slot:u8,before:Effect,after:Effect,before_definition:Value,after_definition:Value,matching_original_values_after:Effect}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct PairReview{choice:PairChoice,row:u8,col:u8,old_key:Value,new_key:Value,selected:Vec<PairChord>,key_value_alternative_changes:Vec<u8>,step_count:usize,instruction:String}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct PairReceipt{token:String,request_id:u64,expires_in_seconds:u64,row:u8,col:u8,old_key:Value,new_key:Value,recommended:Option<PairChoice>,
    preserve_physical:Option<PairReview>,preserve_values:Option<PairReview>,physical_hold:Option<String>,values_hold:Option<String>,physical_rewrite_slots:Vec<u8>,
    challenge:Vec<(u8,u8)>,write_attempted:bool}
#[derive(Clone)]
struct PairIntent{row:u8,col:u8,old:Value,new:Value,id:u64,requested:Instant}
struct PairConfirm{intent:PairIntent,receipt:PairReceipt,choice:Option<PairChoice>}
fn pair_review_valid(r:&PairReview,i:&PairIntent,c:PairChoice,slots:&[u8],physical:&[(u8,u8)])->bool{
    if r.choice!=c||r.row!=i.row||r.col!=i.col||r.old_key!=i.old||r.new_key!=i.new||r.selected.len()>64||
        r.instruction.is_empty()||r.instruction.len()>4096||r.key_value_alternative_changes.len()>64{return false}
    let mut ids=r.selected.iter().map(|x|x.slot).collect::<Vec<_>>();ids.sort_unstable();ids.dedup();
    if ids.len()!=r.selected.len()||!r.selected.iter().all(|x|effect_matches(&x.before,&x.before_definition,physical)&&
        effect_matches(&x.after,&x.after_definition,physical)&&effect_matches_mode(&x.matching_original_values_after,&x.before_definition,physical,true)){return false}
    match c{PairChoice::PreserveValues=>r.step_count==1&&r.selected.iter().all(|x|x.before_definition==x.after_definition),
        PairChoice::PreservePhysical=>r.step_count==slots.len()+1&&slots.len()<=4&&ids==slots&&r.selected.iter().all(|x|x.before_definition!=x.after_definition)}
}
#[derive(Clone)]
struct BatchIntent{keys:Vec<BatchKey>,id:u64,requested:Instant}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchReview{choice:PairChoice,keys:Vec<BatchKey>,selected:Vec<PairChord>,rewritten_slots:Vec<u8>,step_count:usize}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchReceipt{token:String,request_id:u64,expires_in_seconds:u64,keys:Vec<BatchKey>,preserve_physical:Option<BatchReview>,preserve_values:Option<BatchReview>,physical_hold:Option<String>,values_hold:Option<String>,challenge:Vec<(u8,u8)>,write_attempted:bool}
struct BatchConfirm{intent:BatchIntent,receipt:BatchReceipt,choice:Option<PairChoice>}
#[derive(Clone,Debug,PartialEq,Eq,Deserialize)]
#[serde(deny_unknown_fields)]
struct Collision{action:Value,before:Vec<(u8,u8)>,after:Vec<(u8,u8)>,draft_positions:Vec<(u8,u8)>}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockedBatch{request_id:u64,keys:Vec<BatchKey>,physical_hold:String,values_hold:String,collisions:Vec<Collision>,write_attempted:bool}
fn local_collisions(keys:&[BatchKey],geometry:Option<(&super::Variant,&super::Keymap)>)->Vec<Collision>{
    let Some((variant,map))=geometry else{return vec![]};
    let Some(after)=crate::editor_dialog::batch_map(map,keys)else{return vec![]};
    let mut physical=variant.keys.iter().filter_map(|k|Some((u8::try_from(k.row).ok()?,u8::try_from(k.col).ok()?))).collect::<Vec<_>>();physical.sort_unstable();
    let draft=keys.iter().map(|k|(k.row,k.col)).collect::<Vec<_>>();
    let mut seen=Vec::new();let mut result=Vec::new();
    for k in keys{for action in [&k.old,&k.new]{
        if seen.contains(action){continue}seen.push(action.clone());
        let matches=|m:&super::Keymap|physical.iter().copied().filter(|&(r,c)|m.action(0,usize::from(r),usize::from(c))==Some(action)).collect::<Vec<_>>();
        let before=matches(map);let after=matches(&after);
        if before.len()<=1&&after.len()<=1&&(before.is_empty()||after.is_empty()||before==after){continue}
        let draft_positions=draft.iter().copied().filter(|rc|before.contains(rc)||after.contains(rc)).collect();
        result.push(Collision{action:action.clone(),before,after,draft_positions});
    }}result
}
fn show_collision_diagram(ui:&mut egui::Ui,keys:&[BatchKey],collisions:&[Collision],geometry:Option<(&super::Variant,&super::Keymap)>,product:Option<&str>){
    if collisions.is_empty(){return}
    // Never draw guessed key positions. Owner diagnostics are exact, and
    // we also compare their locations against the current visible map.
    let local=local_collisions(keys,geometry);
    if local!=collisions{ui.label("Read the keyboard again to show exact conflicting keys.");return}
    for c in collisions{
        let name=action_label(&c.action);
        if c.after.len()>1{ui.label(RichText::new(format!("{name} would match {} physical keys",c.after.len())).strong().color(bench::ink()));ui.label("Keep this binding on one highlighted key, or change the other matching key in your draft.");}
        else if c.before.len()>1{ui.label(RichText::new(format!("{name} already matches {} physical keys",c.before.len())).strong());ui.label("An existing shortcut cannot identify a single original key. Make that assignment unique before preserving positions.");}
        else{ui.label(RichText::new(format!("{name} moves between physical keys")).strong());ui.label("Review the highlighted positions; this combination may require an order the firmware cannot safely represent.");}
        if let Some((v,map))=geometry{if let Some(after)=crate::editor_dialog::batch_map(map,keys){
            ui.columns(2,|cols|{
                cols[0].label("Before");crate::editor_dialog::batch_diagram(&mut cols[0],&c.before,Some((v,map)),product);
                cols[1].label("Draft");crate::editor_dialog::batch_diagram(&mut cols[1],&c.after,Some((v,&after)),product);
            });
        }}else{ui.label("Physical diagram unavailable until the exact keyboard is read.");}
    }
}
fn blocked_valid(p:&BlockedBatch,i:&BatchIntent,physical:&[(u8,u8)])->bool{
    let draft=i.keys.iter().map(|k|(k.row,k.col)).collect::<Vec<_>>();
    p.request_id==i.id&&p.keys==i.keys&&!p.write_attempted&&p.physical_hold.len()<=4096&&!p.physical_hold.is_empty()&&p.values_hold.len()<=4096&&!p.values_hold.is_empty()&&p.collisions.len()<=16&&
        p.collisions.iter().all(|c|editor_state::exact_hid(&c.action).is_some()&&i.keys.iter().any(|k|k.old==c.action||k.new==c.action)&&unique_physical(&c.before,physical)&&unique_physical(&c.after,physical)&&unique_physical(&c.draft_positions,physical)&&c.draft_positions.iter().all(|rc|draft.contains(rc)&&(c.before.contains(rc)||c.after.contains(rc))))
}
fn batch_review_valid(r:&BatchReview,i:&BatchIntent,choice:PairChoice,physical:&[(u8,u8)])->bool{
    if r.choice!=choice||r.keys!=i.keys||r.selected.len()>64||r.rewritten_slots.len()>4||!r.rewritten_slots.windows(2).all(|w|w[0]<w[1])||
        r.step_count!=i.keys.len()+r.rewritten_slots.len(){return false}
    let ids=r.selected.iter().map(|x|x.slot).collect::<Vec<_>>();
    if !ids.windows(2).all(|w|w[0]<w[1])||!r.selected.iter().all(|x|effect_matches(&x.before,&x.before_definition,physical)&&effect_matches(&x.after,&x.after_definition,physical)&&effect_matches_mode(&x.matching_original_values_after,&x.before_definition,physical,true)){return false}
    match choice{PairChoice::PreservePhysical=>ids==r.rewritten_slots&&r.selected.iter().all(|x|x.before_definition!=x.after_definition),
        PairChoice::PreserveValues=>r.rewritten_slots.is_empty()&&r.selected.iter().all(|x|x.before_definition==x.after_definition)}
}
struct ExtIntent{kind:Kind,index:u8,old:Value,request_id:u64,requested:Instant}
struct ExtConfirm{intent:ExtIntent,after:Value,token:Option<String>,expires:u64,challenge:Vec<(u8,u8)>,review:Value}
enum Phase{BatchWaiting(BatchIntent),BatchBlocked(BlockedBatch),BatchReview(BatchConfirm),BatchApplying(BatchIntent,PairChoice,u64,usize,Vec<(u8,u8)>),BatchComplete(usize,usize),ExtLoading(Kind,u8,u64),ExtDraft(extended_editor::Draft),ExtWaiting(ExtIntent),ExtReview(ExtConfirm),ExtApplying(Kind,u8,u64,Vec<(u8,u8)>),ExtComplete(Kind,u8),PairWaiting(PairIntent),PairReview(PairConfirm),PairApplying(PairIntent,PairChoice,u64,usize,Vec<(u8,u8)>),PairComplete(PairChoice,usize),Idle,Reading(u64),Ready,Draft(DraftUi),Previewing(Intent),Review(Confirm),Applying(Confirm,u64),Complete,
    Refused(String),Uncertain(String),Stale(String),AwaitFresh(Selection)}
pub(crate) enum Action{Send(Request),Back,BackKeyboard(Option<(Selection,Vec<BatchKey>)>),Refresh,Disconnect}
pub(crate) struct Panel{pub open:bool,selection:Option<Selection>,seq:u64,phase:Phase,table:Option<Inspect>,inflight_apply:Option<u64>,batch_recover:Option<(Selection,Vec<BatchKey>)>,preferred:PairChoice,preference_note:Option<String>}
impl Default for Panel{fn default()->Self{Self{open:false,selection:None,seq:0,phase:Phase::Idle,table:None,inflight_apply:None,batch_recover:None,preferred:preferred_default(),preference_note:None}}}
impl Panel{
    pub(crate) fn reset(&mut self){self.open=false;self.selection=None;self.phase=Phase::Idle;self.table=None;self.inflight_apply=None;self.batch_recover=None;}
    pub(crate) fn pending(&self)->bool{self.inflight_apply.is_some()||matches!(self.phase,Phase::Reading(_)|Phase::Previewing(_)|Phase::Applying(..)|Phase::PairWaiting(_)|Phase::PairApplying(..)|Phase::BatchWaiting(_)|Phase::BatchApplying(..)|Phase::ExtLoading(..)|Phase::ExtWaiting(_)|Phase::ExtApplying(..))}
    pub(crate) fn applying(&self)->bool{self.inflight_apply.is_some()||matches!(self.phase,Phase::Applying(..)|Phase::PairApplying(..)|Phase::BatchApplying(..)|Phase::ExtApplying(..))}
    fn id(&mut self)->Option<Identity>{
        let s=self.selection.as_ref()?;self.seq=self.seq.checked_add(1)?;
        Some(Identity{session:s.session.clone(),capture_id:s.capture_id,request_id:self.seq})
    }
    pub(crate) fn begin(&mut self,s:Selection)->Option<Request>{
        if self.open{return None}
        self.open=true;self.selection=Some(s);self.table=None;self.read()
    }
    pub(crate) fn begin_batch(&mut self,s:Selection,keys:Vec<BatchKey>)->Option<Request>{
        if self.open||keys.is_empty()||keys.len()>8||!keys.windows(2).all(|w|(w[0].row,w[0].col)<(w[1].row,w[1].col))||
            keys.iter().any(|k|!s.physical.contains(&(k.row,k.col))||editor_state::exact_hid(&k.old).is_none()||editor_state::exact_hid(&k.new).is_none()||k.old==k.new){return None}
        self.batch_recover=Some((s.clone(),keys.clone()));self.open=true;self.selection=Some(s);self.table=None;let identity=self.id()?;
        self.phase=Phase::BatchWaiting(BatchIntent{keys:keys.clone(),id:identity.request_id,requested:Instant::now()});
        Some(Request::PreviewBatch(BatchPreview{identity,keys}))
    }
    fn confirm_batch(&mut self)->Option<Request>{
        let Phase::BatchReview(c)=&self.phase else{return None};
        if c.intent.requested.elapsed().as_secs()>=c.receipt.expires_in_seconds{return None}
        let choice=c.choice?;let review=match choice{PairChoice::PreservePhysical=>c.receipt.preserve_physical.as_ref()?,PairChoice::PreserveValues=>c.receipt.preserve_values.as_ref()?};
        let slots=review.rewritten_slots.clone();let planned=review.step_count;let i=c.intent.clone();let token=c.receipt.token.clone();let challenge=c.receipt.challenge.clone();
        let identity=self.id()?;let id=identity.request_id;
        let req=Request::ApplyBatch(BatchApply{identity,keys:i.keys.clone(),preview_request_id:i.id,token,choice,rewritten_slots:slots});
        self.batch_recover=None;self.inflight_apply=Some(id);self.phase=Phase::BatchApplying(i,choice,id,planned,challenge);Some(req)
    }
    pub(crate) fn begin_pair(&mut self,s:Selection,target:editor_state::Selection,candidate:String)->Option<Request>{
        if self.open||target.position.layer!=0||target.session!=s.session||target.capture_id!=s.capture_id||target.layout_revision!=s.revision||
            !s.physical.contains(&(target.position.row,target.position.col))||editor_state::exact_hid(&target.old).is_none(){return None}
        let new=editor_state::hid(&candidate)?;if new==target.old{return None}
        self.open=true;self.selection=Some(s);self.table=None;
        let identity=self.id()?;let p=target.position;
        self.phase=Phase::PairWaiting(PairIntent{row:p.row,col:p.col,old:target.old.clone(),new,id:identity.request_id,requested:Instant::now()});
        Some(Request::PreviewKeyCombo(PairPreview{identity,row:p.row,col:p.col,expected_old:target.old,candidate_name:candidate}))
    }
    fn confirm_pair(&mut self)->Option<Request>{
        let Phase::PairReview(c)=&self.phase else{return None};
        if c.intent.requested.elapsed().as_secs()>=c.receipt.expires_in_seconds{return None}
        let choice=c.choice?;let slots=match choice{PairChoice::PreservePhysical=>{c.receipt.preserve_physical.as_ref()?;c.receipt.physical_rewrite_slots.clone()},PairChoice::PreserveValues=>{c.receipt.preserve_values.as_ref()?;vec![]}};
        let i=c.intent.clone();let token=c.receipt.token.clone();let challenge=c.receipt.challenge.clone();let identity=self.id()?;let id=identity.request_id;
        let req=Request::ApplyKeyCombo(PairApply{identity,row:i.row,col:i.col,expected_old:i.old.clone(),expected_new:i.new.clone(),preview_request_id:i.id,token,choice,rewritten_slots:slots.clone()});
        self.inflight_apply=Some(id);self.phase=Phase::PairApplying(i,choice,id,slots.len()+1,challenge);Some(req)
    }
    pub(crate) fn begin_extended(&mut self,s:Selection,kind:Kind,index:u8)->Option<Request>{
        if self.open{return None}
        self.open=true;self.selection=Some(s);self.table=None;
        let identity=self.id()?;self.phase=Phase::ExtLoading(kind,index,identity.request_id);
        Some(Request::InspectExtended(ExtInspect{identity,kind,index}))
    }
    fn submit_extended(&mut self)->Option<Request>{
        let Phase::ExtDraft(d)=&self.phase else{return None};
        let (kind,index,old,draft)=(d.kind,d.index,d.old.clone(),d.wire());
        let identity=self.id()?;self.phase=Phase::ExtWaiting(ExtIntent{kind,index,old,request_id:identity.request_id,requested:Instant::now()});
        Some(Request::PreviewExtended(ExtPreview{identity,draft}))
    }
    fn confirm_extended(&mut self)->Option<Request>{
        let Phase::ExtReview(c)=&self.phase else{return None};
        let token=c.token.clone()?;if c.intent.requested.elapsed().as_secs()>=c.expires{return None}
        let (kind,index,old,after,id,challenge)=(c.intent.kind,c.intent.index,c.intent.old.clone(),c.after.clone(),c.intent.request_id,c.challenge.clone());
        let identity=self.id()?;let n=identity.request_id;self.inflight_apply=Some(n);self.phase=Phase::ExtApplying(kind,index,n,challenge);
        Some(Request::ApplyExtended(ExtApply{identity,kind,index,expected_old:old,expected_new:after,preview_request_id:id,token}))
    }
    fn read(&mut self)->Option<Request>{
        let identity=self.id()?;self.phase=Phase::Reading(identity.request_id);Some(Request::InspectCombos(identity))
    }
    pub(crate) fn observe(&mut self,live:Option<&Selection>)->Option<Request>{
        if !self.open{return None}
        if let Phase::AwaitFresh(previous)=&self.phase{
            if let Some(s)=live.filter(|s|s.session==previous.session&&s.capture_id>previous.capture_id&&s.revision>previous.revision){
                self.selection=Some(s.clone());return self.read()
            }
            if live.is_some_and(|s|s.session!=previous.session){self.phase=Phase::Stale("Owner changed. Reopen the editor.".into())}
        }else if self.selection.as_ref()!=live&&!matches!(self.phase,Phase::Stale(_)|Phase::Uncertain(_)|Phase::Complete|Phase::PairComplete(..)|Phase::BatchComplete(..)|Phase::ExtComplete(..)){
            self.phase=if self.applying(){Phase::Uncertain("Owner or capture changed during confirmation. Reconnect and inspect; do not retry.".into())}
            else{Phase::Stale("Owner or layout changed. Read a fresh layout.".into())};self.table=None;
        }
        None
    }
    fn start_draft(&mut self,slot:u8)->Option<()>{
        let t=self.table.as_ref()?;let d=t.slots.get(slot as usize)?;
        if !t.editable||!d.editable(){return None}
        let choices=&self.selection.as_ref()?.triggers;
        let triggers=if d.empty(){
            if choices.len()<2{return None}vec![choices[0].clone(),choices[1].clone()]
        }else{d.actions.iter().map(|a|editor_state::exact_hid(a).map(str::to_owned)).collect::<Option<Vec<_>>>()?};
        let output=if d.empty(){"Enter".into()}else{output_name(&d.output)?};
        self.phase=Phase::Draft(DraftUi{slot,triggers,output,base:d.empty()||d.layer==Some(0)});Some(())
    }
    fn submit_draft(&mut self,d:DraftWire,slot:u8)->Option<Request>{
        let table=self.table.as_ref()?;let old=table.slots.get(slot as usize)?.value();
        let new=json!({"actions":d.triggers,"output":d.output,"layer":d.layer});
        if !table.editable||old==new{return None}
        let identity=self.id()?;
        self.phase=Phase::Previewing(Intent{slot,old:old.clone(),new,request_id:identity.request_id,requested:Instant::now()});
        Some(Request::PreviewCombo(Preview{identity,slot,expected_old:old,draft:d}))
    }
    fn confirm(&mut self)->Option<Request>{
        let Phase::Review(c)=&self.phase else{return None};
        if c.intent.requested.elapsed().as_secs()>=c.receipt.expires_in_seconds{return None}
        let c=Confirm{intent:c.intent.clone(),receipt:c.receipt.clone()};
        let identity=self.id()?;let id=identity.request_id;
        let request=Request::ApplyCombo(Apply{identity,slot:c.intent.slot,expected_old:c.intent.old.clone(),expected_new:c.intent.new.clone(),
            preview_request_id:c.intent.request_id,token:c.receipt.token.clone()});
        self.inflight_apply=Some(id);self.phase=Phase::Applying(c,id);Some(request)
    }
    pub(crate) fn receive(&mut self,id:u64,result:Result<BoundReply,String>,live:Option<&Selection>){
        let was_apply=self.inflight_apply==Some(id);
        if was_apply{self.inflight_apply=None;}
        if !self.open{return}
        if self.selection.as_ref()!=live{
            if was_apply{self.phase=Phase::Uncertain("Owner or capture changed during confirmation. Reconnect and inspect; do not retry.".into());self.table=None;}
            return
        }
        let Some(s)=self.selection.as_ref()else{return};
        match &self.phase{
            Phase::BatchWaiting(i) if i.id==id=>{
                let i=i.clone();self.phase=Phase::Refused("Draft could not be checked. Read the keyboard again.".into());
                if let Ok(reply)=result{if !reply.matches(&s.session,s.capture_id,id){return}let v=reply.result();
                    if let Some(e)=refusal(v){self.phase=Phase::Refused(e);return}
                    if v["ok"]==false&&v["stage"]=="batch_blocked"{
                        if let Ok(p)=serde_json::from_value::<BlockedBatch>(v["receipt"].clone()){
                            if blocked_valid(&p,&i,&s.physical){self.phase=Phase::BatchBlocked(p);}
                        }return
                    }
                    if v["ok"]!=true||v["stage"]!="batch_preview"{return}
                    if let Ok(p)=serde_json::from_value::<BatchReceipt>(v["receipt"].clone()){
                        let valid=p.keys==i.keys&&p.request_id==id&&!p.write_attempted&&!p.token.is_empty()&&p.token.len()<=64&&p.token.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-')&&
                            (1..=60).contains(&p.expires_in_seconds)&&i.requested.elapsed().as_secs()<p.expires_in_seconds&&!p.challenge.is_empty()&&p.challenge.len()<=16&&unique_physical(&p.challenge,&s.physical)&&
                            !i.keys.iter().any(|k|p.challenge.contains(&(k.row,k.col)))&&
                            p.preserve_physical.as_ref().is_none_or(|r|batch_review_valid(r,&i,PairChoice::PreservePhysical,&s.physical))&&
                            p.preserve_values.as_ref().is_none_or(|r|batch_review_valid(r,&i,PairChoice::PreserveValues,&s.physical))&&(p.preserve_physical.is_some()||p.preserve_values.is_some());
                        if valid{let choice=choose_preference(self.preferred,p.preserve_physical.is_some(),p.preserve_values.is_some(),p.values_hold.is_none());self.phase=Phase::BatchReview(BatchConfirm{intent:i,receipt:p,choice});}
                    }
                }
            },
            Phase::BatchApplying(i,choice,n,planned,_) if *n==id=>{
                let (keys,choice,planned)=(i.keys.clone(),*choice,*planned);
                self.phase=Phase::Uncertain("Update outcome unknown. Reconnect and inspect; do not retry.".into());self.table=None;
                if let Ok(reply)=result{if !reply.matches(&s.session,s.capture_id,id){return}let v=reply.result();let a=&v["receipt"];
                    if v["stage"]!="batch_apply"||v["keys"]!=json!(keys)||v["choice"]!=json!(choice){return}
                    if v["ok"]==true&&a["status"]=="verified"&&a["write_attempted"]==true&&a["lock_verified"]==true&&a["reconnect"]==false&&a["reason"].is_null()&&
                        ["planned_steps","attempted_steps","acknowledged_steps","verified_prefix_steps","observed_exact_prefix"].iter().all(|k|a[*k].as_u64()==Some(planned as u64)){
                        self.phase=Phase::BatchComplete(keys.len(),planned-keys.len());
                    }else if v["ok"]==false&&a["status"]=="not_attempted"&&a["write_attempted"]==false&&a["lock_verified"]==true&&a["reconnect"]==false{
                        self.phase=Phase::Refused("Nothing changed. Read the keyboard again.".into());
                    }else if a["status"]=="indeterminate"{let count=|k:&str|a[k].as_u64().filter(|n|*n<=planned as u64);
                        if let (Some(attempted),Some(verified))=(count("attempted_steps"),count("verified_prefix_steps")){
                            self.phase=Phase::Uncertain(format!("Some changes may remain. {attempted} attempted, {verified} verified. Reconnect and inspect; do not retry."));
                        }
                    }
                }
            },
            Phase::PairWaiting(i) if i.id==id=>{
                let i=i.clone();self.phase=Phase::Refused("Paired review unavailable. Read fresh layout.".into());
                if let Ok(reply)=result{
                    if !reply.matches(&s.session,s.capture_id,id){return}
                    let v=reply.result();if let Some(e)=refusal(v){self.phase=Phase::Refused(e);return}
                    if v["ok"]!=true||v["stage"]!="key_combo_preview"{return}
                    if let Ok(p)=serde_json::from_value::<PairReceipt>(v["receipt"].clone()){
                        let valid=p.row==i.row&&p.col==i.col&&p.old_key==i.old&&p.new_key==i.new&&p.request_id==id&&!p.write_attempted&&
                            !p.token.is_empty()&&p.token.len()<=64&&p.token.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-')&&
                            (1..=60).contains(&p.expires_in_seconds)&&i.requested.elapsed().as_secs()<p.expires_in_seconds&&
                            !p.challenge.is_empty()&&p.challenge.len()<=16&&!p.challenge.contains(&(i.row,i.col))&&unique_physical(&p.challenge,&s.physical)&&
                            p.physical_rewrite_slots.windows(2).all(|w|w[0]<w[1])&&p.physical_rewrite_slots.len()<=4&&
                            p.preserve_physical.as_ref().is_none_or(|r|pair_review_valid(r,&i,PairChoice::PreservePhysical,&p.physical_rewrite_slots,&s.physical))&&
                            p.preserve_values.as_ref().is_none_or(|r|pair_review_valid(r,&i,PairChoice::PreserveValues,&[],&s.physical))&&
                            p.recommended==p.preserve_physical.as_ref().map(|_|PairChoice::PreservePhysical)&&
                            (p.preserve_physical.is_some()||p.preserve_values.is_some());
                        if valid{let choice=choose_preference(self.preferred,p.preserve_physical.is_some(),p.preserve_values.is_some(),false);self.phase=Phase::PairReview(PairConfirm{intent:i,receipt:p,choice});}
                    }
                }
            },
            Phase::PairApplying(i,choice,n,planned,_) if *n==id=>{
                let (row,col,choice,planned)=(i.row,i.col,*choice,*planned);
                self.phase=Phase::Uncertain("Paired outcome unknown. Reconnect and inspect; do not retry.".into());self.table=None;
                if let Ok(reply)=result{
                    if !reply.matches(&s.session,s.capture_id,id){return}
                    let v=reply.result();let a=&v["receipt"];
                    if v["stage"]!="key_combo_apply"||v["row"]!=row||v["col"]!=col||v["choice"]!=json!(choice){return}
                    if v["ok"]==true&&a["status"]=="verified"&&a["write_attempted"]==true&&a["lock_verified"]==true&&a["reconnect"]==false&&a["reason"].is_null()&&
                        ["planned_steps","attempted_steps","acknowledged_steps","verified_prefix_steps","observed_exact_prefix"].iter().all(|k|a[*k].as_u64()==Some(planned as u64)){
                        self.phase=Phase::PairComplete(choice,planned);
                    }else if v["ok"]==false&&a["status"]=="not_attempted"&&a["write_attempted"]==false&&a["lock_verified"]==true&&a["reconnect"]==false{
                        self.phase=Phase::Refused("No change attempted. Re-read the keyboard before another choice.".into());
                    }else if a["status"]=="indeterminate"{
                        let count=|k:&str|a[k].as_u64().filter(|n|*n<=planned as u64);
                        if let (Some(attempted),Some(verified))=(count("attempted_steps"),count("verified_prefix_steps")){
                            let observed=count("observed_exact_prefix").map(|n|n.to_string()).unwrap_or_else(||"unknown".into());
                            self.phase=Phase::Uncertain(format!("Partial change may remain. {attempted}/{planned} steps attempted; {verified} verified before interruption. Exact locked prefix: {observed}. Reconnect and inspect; do not retry."));
                        }
                    }
                }
            },
            Phase::ExtLoading(kind,index,n) if *n==id=>{
                let (kind,index)=(*kind,*index);self.phase=Phase::Refused("Could not read exact behavior slot. Read a fresh layout.".into());
                if let Ok(reply)=result{
                    if !reply.matches(&s.session,s.capture_id,id){return}
                    if let Some(e)=refusal(reply.result()){self.phase=Phase::Refused(e);return}
                    if let Some(d)=extended_editor::Draft::from_inspect(kind,index,reply.result(),&s.physical){self.phase=Phase::ExtDraft(d);}
                }
            },
            Phase::ExtWaiting(i) if i.request_id==id=>{
                let intent=ExtIntent{kind:i.kind,index:i.index,old:i.old.clone(),request_id:i.request_id,requested:i.requested};
                self.phase=Phase::Refused("Exact typed review unavailable. Read a fresh layout.".into());
                if let Ok(reply)=result{
                    if !reply.matches(&s.session,s.capture_id,id){return}
                    let v=reply.result();if let Some(e)=refusal(v){self.phase=Phase::Refused(e);return}
                    let p=&v["receipt"];let review=&p["review"];
                    let expected_binding=json!({"product":s.session.product,"serial":s.session.serial,"vendor_id":s.session.vendor_id,"product_id":s.session.product_id,
                        "socket":s.session.socket,"instance":s.session.instance,"generation":s.session.generation,"capture_id":s.capture_id,"transport":"usb"});
                    if v["ok"]!=true||v["stage"]!="extended_preview"||v["kind"]!=json!(intent.kind)||v["index"]!=intent.index||
                        p["request_id"]!=id.to_string()||review["binding"]!=expected_binding||review["slot"]!=intent.kind.slot(intent.index)||
                        review["before"]!=intent.old||review["after"]["kind"]!=intent.kind.key()||review["write_attempted"]!=false||review["write_authorized"]!=false{return}
                    let Some(holds)=review["holds"].as_array()else{return};let Some(warnings)=review["warnings"].as_array()else{return};
                    if holds.len()>64||warnings.len()>64||holds.iter().chain(warnings).any(|v|v.as_str().is_none_or(|s|s.len()>4096)){return}
                    let Ok(challenge)=serde_json::from_value::<Vec<(u8,u8)>>(p["challenge"].clone())else{return};
                    if challenge.is_empty()||challenge.len()>16||!unique_physical(&challenge,&s.physical){return}
                    let Some(expires)=p["expires_in_seconds"].as_u64()else{return};
                    let token=p["token"].as_str().map(str::to_owned);
                    if holds.is_empty(){
                        if review["after"]==intent.old||token.as_ref().is_none_or(|t|t.is_empty()||t.len()>64||!t.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-'))||
                            !(1..=60).contains(&expires)||intent.requested.elapsed().as_secs()>=expires{return}
                    }else if token.is_some()||expires!=0{return}
                    self.phase=Phase::ExtReview(ExtConfirm{intent,after:review["after"].clone(),token,expires,challenge,review:review.clone()});
                }
            },
            Phase::ExtApplying(kind,index,n,_) if *n==id=>{
                let (kind,index)=(*kind,*index);self.phase=Phase::Uncertain("Behavior change outcome unknown. Reconnect and inspect; do not retry.".into());
                if let Ok(reply)=result{
                    if !reply.matches(&s.session,s.capture_id,id){return}
                    let v=reply.result();let a=&v["receipt"];
                    if v["stage"]!="extended_apply"||v["kind"]!=json!(kind)||v["index"]!=index||a["request_id"]!=id.to_string(){return}
                    if v["ok"]==true&&a["ok"]==true&&a["write_attempted"]==true&&a["write_acknowledged"]==true&&a["full_readback_verified"]==true&&a["lock_verified"]==true&&a["reconnect_required"]==false&&a["error"].is_null(){
                        self.phase=Phase::ExtComplete(kind,index);
                    }else if v["ok"]==false&&a["ok"]==false&&a["write_attempted"]==false&&a["lock_verified"]==true&&a["reconnect_required"]==false{
                        self.phase=Phase::Refused("No change attempted. Re-read the keyboard before another review.".into());
                    }
                }
            },
            Phase::Reading(n) if *n==id=>{
                self.phase=Phase::Refused("Could not read the guarded combo table.".into());
                if let Ok(reply)=result{
                    if !reply.matches(&s.session,s.capture_id,id){return}
                    let v=reply.result();
                    if let Some(e)=refusal(v){self.phase=Phase::Refused(e);return}
                    if let Ok(t)=serde_json::from_value::<Inspect>(v.clone()){
                        if t.ok&&t.stage=="combo_inspect"&&!t.write_attempted&&!t.slots.is_empty()&&t.slots.len()<=64&&
                            (2..=32).contains(&t.max_combo_keys)&&t.slots.iter().all(|d|d.actions.len()<=usize::from(t.max_combo_keys))&&
                            (t.editable==t.reason.is_none()){
                            self.table=Some(t);self.phase=Phase::Ready;
                        }
                    }
                }
            },
            Phase::Previewing(i) if i.request_id==id=>{
                let i=i.clone();self.phase=Phase::Refused("Combo review unavailable; read a fresh layout.".into());
                if let Ok(reply)=result{
                    if !reply.matches(&s.session,s.capture_id,id){return}
                    let v=reply.result();if let Some(e)=refusal(v){self.phase=Phase::Refused(e);return}
                    if let Ok(r)=serde_json::from_value::<PreviewReply>(v.clone()){
                        let p=r.receipt;
                        if r.ok&&r.stage=="combo_preview"&&!p.write_attempted&&p.request_id==id&&p.review.slot==i.slot&&
                            p.old_definition==i.old&&p.new_definition==i.new&&p.review.preserves_other_slots&&p.review.definitions_are_action_based&&
                            !p.review.warning.is_empty()&&p.review.warning.len()<=4096&&!p.token.is_empty()&&p.token.len()<=64&&p.token.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-')&&
                            (1..=60).contains(&p.expires_in_seconds)&&i.requested.elapsed().as_secs()<p.expires_in_seconds&&
                            !p.challenge.is_empty()&&p.challenge.len()<=16&&unique_physical(&p.challenge,&s.physical)&&
                            effect_matches(&p.review.before,&i.old,&s.physical)&&effect_matches(&p.review.after,&i.new,&s.physical){
                            self.phase=Phase::Review(Confirm{intent:i,receipt:p});
                        }
                    }
                }
            },
            Phase::Applying(c,n) if *n==id=>{
                let slot=c.intent.slot;let old=c.intent.old.clone();let new=c.intent.new.clone();
                self.phase=Phase::Uncertain("Combo outcome unknown. Reconnect and inspect; do not retry.".into());self.table=None;
                if let Ok(reply)=result{
                    if !reply.matches(&s.session,s.capture_id,id){return}
                    if let Ok(r)=serde_json::from_value::<ApplyReply>(reply.result().clone()){
                        if r.stage!="combo_apply"||r.slot!=slot||r.old_definition!=old||r.new_definition!=new{return}
                        let a=r.receipt;
                        if r.ok&&a.status=="verified"&&a.write_attempted&&a.lock_verified&&!a.reconnect&&a.reason.is_none(){
                            self.phase=Phase::Complete;
                        }else if !r.ok&&a.status=="not_attempted"&&!a.write_attempted&&a.lock_verified&&!a.reconnect{
                            self.phase=Phase::Refused(a.reason.unwrap_or_else(||"Change not attempted".into()));
                        }
                    }
                }
            },
            _=>{}
        }
    }
    fn fresh(&mut self)->Option<Action>{
        let previous=self.selection.clone()?;self.table=None;self.phase=Phase::AwaitFresh(previous);Some(Action::Refresh)
    }
    pub(crate) fn show(&mut self,ctx:&egui::Context,geometry:Option<(&super::Variant,&super::Keymap)>)->Option<Action>{
        if !self.open{return None}
        let product=self.selection.as_ref().map(|s|s.session.product.clone());
        let batch_flow=self.batch_recover.is_some()||matches!(self.phase,Phase::BatchWaiting(_)|Phase::BatchReview(_)|Phase::BatchApplying(..)|Phase::BatchComplete(..));
        let mut action=None;let mut preference=None;let mut edit=None;let mut submit=None;let mut confirm=false;let mut pair_confirm=false;let mut batch_confirm=false;let mut ext_preview=false;let mut ext_confirm=false;let mut refresh=false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(20))).show(ctx,|ui|{
            ui.horizontal(|ui|{
                let title=match self.phase{Phase::ExtLoading(..)|Phase::ExtDraft(_)|Phase::ExtWaiting(_)|Phase::ExtReview(_)|Phase::ExtApplying(..)|Phase::ExtComplete(..)=>"Behavior editor",
                    Phase::BatchWaiting(_)|Phase::BatchBlocked(_)|Phase::BatchReview(_)|Phase::BatchApplying(..)|Phase::BatchComplete(..)=>"Review keyboard changes",Phase::PairWaiting(_)|Phase::PairReview(_)|Phase::PairApplying(..)|Phase::PairComplete(..)=>"Key and combo editor",_=>"Combo editor"};
                ui.heading(RichText::new(title).font(bench::display(25.)).color(bench::ink()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if matches!(self.phase,Phase::Uncertain(_)){
                        if ui.add_enabled(!self.applying(),egui::Button::new("Disconnect to recover")).clicked(){action=Some(Action::Disconnect)}
                    }else if batch_flow{if ui.add_enabled(!self.applying(),egui::Button::new("Back to keyboard")).clicked(){action=Some(Action::BackKeyboard(self.batch_recover.clone()));}}
                    else if ui.add_enabled(!self.applying(),egui::Button::new("Back to behaviors")).clicked(){action=Some(Action::Back)}
                });
            });
            if let Some(s)=&self.selection{ui.label(RichText::new(format!("{} · {} · Guarded USB",s.session.product,s.session.serial)).color(bench::dim()));}
            ui.separator();
            match &mut self.phase{
                Phase::ExtLoading(..)=>{ui.spinner();ui.label("Reading the keyboard…");},
                Phase::ExtDraft(d)=>{
                    egui::ScrollArea::vertical().max_height((ui.available_height()-80.).max(100.)).show(ui,|ui|d.draw(ui));
                    if ui.button("Review behavior change").clicked(){ext_preview=true;}
                },
                Phase::ExtWaiting(_)=>{ui.spinner();ui.label("Checking your change…");},
                Phase::ExtReview(c)=>{
                    ui.heading(format!("{} · {}",c.intent.kind.title(),c.intent.kind.slot_label(c.intent.index)));
                    ui.label("Review your changes before updating the keyboard.");
                    let left=c.expires.saturating_sub(c.intent.requested.elapsed().as_secs());
                    egui::ScrollArea::vertical().max_height((ui.available_height()-130.).max(120.)).show(ui,|ui|{
                        ui.columns(2,|cols|{
                            for (i,title,value) in [(0,"Before",&c.intent.old),(1,"After",&c.after)]{
                                egui::Frame::new().fill(bench::raised()).inner_margin(egui::Margin::same(14)).corner_radius(8)
                                    .stroke(egui::Stroke::new(1_f32,if i==1{bench::accent()}else{bench::etch_soft()})).show(&mut cols[i],|ui|{
                                        ui.set_min_width((ui.available_width()-2.).max(0.));
                                        ui.heading(RichText::new(title).color(if i==1{bench::accent()}else{bench::dim()}));
                                        ui.add_space(4.);extended_editor::summarize(ui,c.intent.kind,value);
                                    });
                            }
                        });
                        ui.add_space(8.);
                        for key in ["holds","warnings"]{if let Some(items)=c.review[key].as_array(){for item in items{if let Some(s)=item.as_str(){ui.label(s);}}}}
                        if let Some(items)=c.review["references"].as_array(){if !items.is_empty(){ui.label(format!("Affects {} key or shortcut locations",items.len()));}}
                        ui.collapsing("Change details",|ui|{
                            if let Some(items)=c.review["references"].as_array(){ui.label(format!("{} exact captured reference locations",items.len()));
                            for item in items{let site=&item["site"];let label=match site["site"].as_str(){Some("key")=>format!("Layer {} · row {} / col {}",site["layer"],site["row"],site["col"]),Some("combo_trigger"|"combo_output")=>format!("Combo slot {} · {}",site["slot"],site["site"].as_str().unwrap_or("reference").replace('_'," ")),Some("fork_trigger"|"fork_positive"|"fork_negative")=>format!("Fork slot {} · {}",site["slot"],site["site"].as_str().unwrap_or("reference").replace('_'," ")),Some("encoder_clockwise"|"encoder_counter_clockwise")=>format!("Encoder {} · layer {} · {}",site["index"],site["layer"],site["site"].as_str().unwrap_or("reference").replace('_'," ")),_=>"Other captured reference".into()};ui.label(format!("{label} · configured index {}{}",item["configured_index"],if item["default_fallback"]==true{" · default fallback"}else{""}));}}
                            if !c.review["pool_before"].is_null(){ui.label(format!("Shared pool: {} → {}",c.review["pool_before"],c.review["pool_after"]));}
                            ui.label(format!("Physical unlock: {:?}",c.challenge));
                        });
                    });
                    if c.token.is_some(){ui.label(format!("Hold the required keys to unlock · {left}s"));
                        ui.label(format!("Row / column: {:?}",c.challenge));
                        if ui.add_enabled(left>0,egui::Button::new("Confirm reviewed behavior")).clicked(){ext_confirm=true;}}
                    else{ui.label("No change will be made. Review the explanation above.");}
                },
                Phase::ExtApplying(_,_,_,challenge)=>{ui.spinner();ui.heading("Updating your keyboard…");ui.label("Keep it connected while we check the change.");ui.label(format!("Hold the required keys: {challenge:?}"));},
                Phase::ExtComplete(kind,index)=>{ui.heading(RichText::new("Behavior change verified").color(bench::accent()));ui.label(format!("{} · {}",kind.title(),kind.slot_label(*index)));ui.label("Keyboard updated and checked. Lock restored.");ui.label("Persistence across reboot not tested.");},
                Phase::BatchWaiting(_)=>{ui.spinner();ui.label("Checking your draft and shortcuts. Nothing has been written.");},
                Phase::BatchBlocked(p)=>{
                    ui.heading("Your draft is still here");
                    ui.label("Nothing was written. The keyboard matches shortcuts by key value, so some assignments cannot keep their original physical positions safely.");
                    egui::ScrollArea::vertical().id_salt(("batch-blocked",p.request_id)).max_height((ui.available_height()-60.).max(80.)).show(ui,|ui|{
                        show_collision_diagram(ui,&p.keys,&p.collisions,geometry,product.as_deref());
                        if p.collisions.is_empty(){ui.label("Choose a smaller set of edits or revise the affected shortcut. The available firmware could not prove this exact order.");}
                        ui.collapsing("Why this draft is held",|ui|{ui.label(format!("Same physical keys: {}",p.physical_hold));ui.label(format!("Original key values: {}",p.values_hold));});
                    });
                    if ui.button("Edit draft").clicked(){action=Some(Action::BackKeyboard(self.batch_recover.clone()));}
                },
                Phase::BatchApplying(_,_,_,_,challenge)=>{ui.spinner();ui.heading("Updating your keyboard…");ui.label("Hold the highlighted keys.");crate::editor_dialog::batch_diagram(ui,challenge,geometry,product.as_deref());},
                Phase::BatchComplete(keys,combos)=>{ui.heading(RichText::new("Changes verified").color(bench::accent()));ui.label(format!("{keys} keys and {combos} shortcuts updated. Exact readback and lock verified."));ui.label("Reboot persistence not tested.");if ui.button("Done").clicked(){action=Some(Action::BackKeyboard(None));}},
                Phase::BatchReview(c)=>{
                    ui.heading(format!("{} key changes",c.intent.keys.len()));
                    let left=c.receipt.expires_in_seconds.saturating_sub(c.intent.requested.elapsed().as_secs());
                    if c.receipt.preserve_values.is_some()||c.receipt.physical_hold.is_some()||c.receipt.values_hold.is_some(){
                        ui.add_enabled_ui(c.receipt.preserve_physical.is_some(),|ui|{ui.radio_value(&mut c.choice,Some(PairChoice::PreservePhysical),"Keep shortcuts on the same keys");});
                        ui.add_enabled_ui(c.receipt.preserve_values.is_some(),|ui|{ui.radio_value(&mut c.choice,Some(PairChoice::PreserveValues),"Keep matching original key values");});
                    }
                    if c.receipt.preserve_physical.is_none(){ui.label("The same physical shortcut cannot be safely preserved with these assignments. Edit the draft, or explicitly choose the verified original-value option.");}
                    if let Some(chosen)=c.choice{if chosen!=self.preferred&&ui.small_button("Use this policy for future reviews").clicked(){preference=Some(chosen);}}
                    if let Some(note)=&self.preference_note{ui.small(note);}

                    let review=match c.choice{Some(PairChoice::PreservePhysical)=>c.receipt.preserve_physical.as_ref(),Some(PairChoice::PreserveValues)=>c.receipt.preserve_values.as_ref(),None=>None};
                    // Keep the exact physical challenge and consent outside the
                    // detail scroller. The miniature is sized to the viewport
                    // and does not participate in keyboard or pointer capture.
                    ui.separator();
                    ui.label(RichText::new("Hold these keys after applying").strong());
                    if let Some((variant,map))=geometry{
                        crate::behavior_visual::challenge_board(ui,variant,map,product.as_deref(),&c.receipt.challenge);
                    }else{
                        ui.label("Physical diagram unavailable.");
                        ui.collapsing("Challenge details",|ui|{ui.label(format!("Positions: {:?}",c.receipt.challenge));});
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().id_salt(("batch-review-details",c.intent.id)).max_height((ui.available_height()-85.).clamp(50.,500.)).show(ui,|ui|{
                        ui.horizontal_wrapped(|ui|for k in &c.intent.keys{
                            ui.label(RichText::new(format!("{}  →  {}",action_label(&k.old),action_label(&k.new))).strong().color(bench::ink()));
                        });
                        if let Some((variant,map))=geometry{if let Some(after)=crate::editor_dialog::batch_map(map,&c.intent.keys){
                            let marks=c.intent.keys.iter().map(|k|(k.row,k.col)).collect::<Vec<_>>();
                            ui.columns(2,|cols|{cols[0].label("Before");crate::editor_dialog::batch_diagram(&mut cols[0],&marks,Some((variant,map)),product.as_deref());cols[1].label("After");crate::editor_dialog::batch_diagram(&mut cols[1],&marks,Some((variant,&after)),product.as_deref());});
                        }}
                        if c.receipt.preserve_physical.is_none(){let collisions=local_collisions(&c.intent.keys,geometry);show_collision_diagram(ui,&c.intent.keys,&collisions,geometry,product.as_deref());}
                        if let Some(r)=review{for ch in &r.selected{
                            ui.separator();let label=action_label(&ch.after.output);
                            ui.label(RichText::new(if !ch.before.reachable&&ch.after.reachable{format!("This shortcut will now be usable · {label}")}else if ch.before.reachable&&!ch.after.reachable{format!("This shortcut will no longer be usable · {label}")}else{format!("Shortcut · {label}")}).strong().color(bench::ink()));
                            ui.horizontal_wrapped(|ui|{
                                for t in &ch.before.triggers{ui.label(RichText::new(action_label(&t.action)).background_color(bench::raised()).color(bench::dim()));}
                                ui.label("→");
                                for t in &ch.after.triggers{ui.label(RichText::new(action_label(&t.action)).background_color(bench::raised()).color(bench::accent()));}
                            });
                        }}
                        ui.collapsing("Details",|ui|{ui.label("Changes are ordered, not atomic. If a step fails, some changes may remain. No automatic retry.");if let Some(r)=review{ui.label(format!("{} writes; shortcut slots {:?}",r.step_count,r.rewritten_slots));}});
                    });
                    if let Some((_,map))=geometry{ui.label(format!("Hold {} after applying · {left}s",c.receipt.challenge.iter().map(|&(r,col)|super::face_at(map,0,usize::from(r),usize::from(col))).collect::<Vec<_>>().join(" + ")));}else{ui.label(format!("Review expires in {left}s"));}
                    if ui.add_enabled(left>0&&review.is_some(),egui::Button::new("Apply all changes")).clicked(){batch_confirm=true;}
                },
                Phase::PairComplete(choice,steps)=>{ui.heading(RichText::new("Key change verified").color(bench::accent()));
                    ui.label(format!("{steps} reviewed steps verified. Full resulting keymap and combo table read back; lock verified."));
                    ui.label(match choice{PairChoice::PreservePhysical=>"Shortcut remains on the reviewed physical keys.",PairChoice::PreserveValues=>"Combo definitions retain the original key values."});
                    ui.label("Reboot persistence not tested.");if ui.button("Read fresh combo table").clicked(){refresh=true;}},
                Phase::PairWaiting(_)=>{ui.spinner();ui.label("Checking both combo choices. No write requested.");},
                Phase::PairApplying(_,_,_,_,challenge)=>{ui.spinner();ui.label("Waiting for physical unlock and exact readback. Do not disconnect or repeat.");ui.label(format!("Hold challenge keys: {challenge:?}"));},
                Phase::PairReview(c)=>{
                    ui.heading(format!("Change {} to {} · row {} / col {}",action_label(&c.intent.old),action_label(&c.intent.new),c.intent.row,c.intent.col));
                    let left=c.receipt.expires_in_seconds.saturating_sub(c.intent.requested.elapsed().as_secs());
                    ui.label(format!("Review expires in {left}s"));
                    // Consent controls must remain in view even when detail scrolling
                    // restores an earlier offset or the window resizes. The choice
                    // and confirmation are deliberately outside the ScrollArea.
                    let options=[
                        (PairChoice::PreservePhysical,"Keep same physical keys (recommended when available)","Physical-key effects",&c.receipt.preserve_physical,&c.receipt.physical_hold),
                        (PairChoice::PreserveValues,"Keep matching original key values","Original-value effects",&c.receipt.preserve_values,&c.receipt.values_hold),
                    ];
                    for (choice,label,_,review,_) in options{
                        ui.add_enabled_ui(review.is_some(),|ui|{ui.radio_value(&mut c.choice,Some(choice),label);});
                    }
                    if let Some(chosen)=c.choice{if chosen!=self.preferred&&ui.small_button("Use this policy for future reviews").clicked(){preference=Some(chosen);}}
                    if let Some(note)=&self.preference_note{ui.small(note);}
                    ui.separator();
                    let detail_height=(ui.available_height()-85.).clamp(40.,360.);
                    egui::ScrollArea::vertical().id_salt(("pair-review-details",c.intent.id,c.intent.requested)).max_height(detail_height).show(ui,|ui|{
                        for (_,_,title,review,hold) in options{
                            ui.label(RichText::new(title).strong().color(bench::accent()));
                            if let Some(r)=review{
                                ui.label(&r.instruction);
                                for ch in &r.selected{
                                    ui.label(RichText::new(format!("Slot {}",ch.slot)).strong());
                                    for (title,e) in [("Before",&ch.before),("After",&ch.after)]{
                                        ui.label(format!("{title}: {} · {} · {}",scope_label(e.layer),action_label(&e.output),if e.reachable{"Reachable"}else{"Unreachable"}));
                                        for tr in &e.triggers{ui.label(format!("{} · {:?}",action_label(&tr.action),tr.coordinates));}
                                    }
                                }
                            }else{ui.label(hold.as_deref().unwrap_or("Unavailable"));}
                            ui.add_space(6.);
                        }
                    });
                    ui.label(format!("Hold challenge keys: {:?}",c.receipt.challenge));
                    let confirm_label=match c.choice{
                        Some(PairChoice::PreservePhysical)=>"Confirm chosen change · keep physical keys",
                        Some(PairChoice::PreserveValues)=>"Confirm chosen change · keep original values",
                        None=>"Confirm chosen change",
                    };
                    if ui.add_enabled(left>0&&c.choice.is_some(),egui::Button::new(confirm_label)).clicked(){pair_confirm=true;}
                },
                Phase::Idle|Phase::Reading(_)|Phase::AwaitFresh(_)=>{ui.spinner();ui.label("Reading exact combo slots…");},
                Phase::Ready=>{
                    let Some(t)=&self.table else{return};
                    if let Some(reason)=&t.reason{ui.label(RichText::new(reason).color(bench::error()));}
                    ui.label(format!("{} allocated slots · up to {} keys per chord",t.slots.len(),t.max_combo_keys));
                    egui::ScrollArea::vertical().show(ui,|ui|{
                        for (i,d) in t.slots.iter().enumerate(){
                            egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::same(12)).corner_radius(8).show(ui,|ui|{
                                ui.horizontal(|ui|{
                                    ui.vertical(|ui|{ui.label(RichText::new(format!("Slot {i}")).strong().color(bench::accent()));ui.label(brief(d));
                                        if !d.empty(){ui.label(RichText::new(if d.layer.is_none(){"All layers".into()}else{format!("Layer {}",d.layer.unwrap())}).color(bench::dim()));}});
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                        if ui.add_enabled(t.editable&&d.editable(),egui::Button::new(if d.empty(){format!("Add combo {i}")}else{format!("Edit combo {i}")})).clicked(){edit=Some(i as u8)}
                                    });
                                });
                            });ui.add_space(6.);
                        }
                    });
                },
                Phase::Draft(d)=>{
                    let Some(t)=&self.table else{return};
                    ui.heading(format!("Slot {}",d.slot));
                    ui.label("Trigger keys");
                    let choices=&self.selection.as_ref().unwrap().triggers;
                    for (i,key) in d.triggers.iter_mut().enumerate(){
                        egui::ComboBox::from_id_salt(("combo-trigger",i)).selected_text(key.as_str()).show_ui(ui,|ui|{
                            for choice in choices{ui.selectable_value(key,choice.clone(),choice);}
                        });
                    }
                    ui.horizontal(|ui|{
                        if ui.add_enabled(d.triggers.len()<usize::from(t.max_combo_keys),egui::Button::new("Add trigger")).clicked(){
                            if let Some(k)=choices.iter().find(|k|!d.triggers.contains(k)){d.triggers.push(k.clone());}
                        }
                        if ui.add_enabled(d.triggers.len()>2,egui::Button::new("Remove trigger")).clicked(){d.triggers.pop();}
                    });
                    ui.label("Output action");
                    let mut outputs:Vec<String>=(b'A'..=b'Z').map(|n|(n as char).to_string()).collect();
                    outputs.extend((0..=9).map(|n|format!("Kc{n}")));outputs.extend(editor_state::ORDINARY.iter().map(|s|s.to_string()));
                    if t.ble_enabled{outputs.extend((0..t.num_ble_profiles).map(|n|format!("BLE profile {n}")));}
                    egui::ComboBox::from_id_salt("combo-output").selected_text(&d.output).show_ui(ui,|ui|for name in outputs{ui.selectable_value(&mut d.output,name.clone(),name);});
                    ui.horizontal(|ui|{ui.radio_value(&mut d.base,true,"Base layer");ui.radio_value(&mut d.base,false,"All layers");});
                    ui.label(RichText::new("Combos match assigned key actions. Review the exact physical trigger keys before applying.").color(bench::dim()));
                    let mut distinct=d.triggers.clone();distinct.sort();distinct.dedup();
                    let valid=distinct.len()==d.triggers.len()&&d.triggers.iter().all(|s|editor_state::ordinary(s))&&output_value(&d.output).is_some();
                    if ui.add_enabled(valid,egui::Button::new("Review combo")).clicked(){
                        submit=Some((d.slot,DraftWire{triggers:d.triggers.iter().filter_map(|s|editor_state::hid(s)).collect(),output:output_value(&d.output).unwrap(),layer:d.base.then_some(0)}));
                    }
                    if !t.slots[d.slot as usize].empty()&&ui.button("Review deletion").clicked(){submit=Some((d.slot,DraftWire{triggers:vec![],output:json!("No"),layer:None}));}
                    if ui.button("Cancel draft").clicked(){refresh=true;}
                },
                Phase::Previewing(_)=>{ui.spinner();ui.label("Checking combo. No write requested.");},
                Phase::Review(c)=>{
                    let left=c.receipt.expires_in_seconds.saturating_sub(c.intent.requested.elapsed().as_secs());
                    ui.heading(format!("Review combo {}",c.intent.slot));ui.label(RichText::new(format!("Expires in {left}s")).color(bench::accent()));
                    ui.horizontal_wrapped(|ui|{
                        for (title,e) in [("Before",&c.receipt.review.before),("After",&c.receipt.review.after)]{
                            egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::same(12)).corner_radius(8).show(ui,|ui|{
                                ui.set_min_width(220.);
                                ui.label(RichText::new(title).strong().color(bench::accent()));
                                if e.empty{ui.label("Unused slot");}else{
                                    ui.label(RichText::new(scope_label(e.layer)).strong().color(bench::ink()));
                                    for tr in &e.triggers{
                                        let locations=tr.coordinates.iter().map(|(r,c)|format!("row {r} / col {c}")).collect::<Vec<_>>().join(", ");
                                        ui.label(format!("{} · {}",action_label(&tr.action),if locations.is_empty(){"No matching physical key".into()}else{locations}));
                                    }
                                    ui.label(format!("Output: {} · {}",action_label(&e.output),if e.reachable{"Reachable"}else{"Unreachable"}));
                                }
                            });
                        }
                    });
                    ui.add_space(8.);
                    ui.label(RichText::new(&c.receipt.review.warning).color(bench::dim()));
                    ui.label(format!("Hold challenge keys: {}",c.receipt.challenge.iter().map(|(r,c)|format!("R{r} C{c}")).collect::<Vec<_>>().join(" + ")));
                    ui.horizontal(|ui|{
                        if ui.button("Discard review").clicked(){refresh=true;}
                        if ui.add_enabled(left>0,egui::Button::new("Confirm combo & hold keys")).clicked(){confirm=true;}
                    });
                },
                Phase::Applying(..)=>{ui.spinner();ui.heading("Hold the physical challenge");ui.label("Waiting for one write, full readback and relock. Do not disconnect.");},
                Phase::Complete=>{ui.heading(RichText::new("Combo change verified").color(bench::accent()));ui.label("Full combo table and unchanged keymap read back. Lock verified. Reboot persistence not tested.");
                    if ui.button("Read fresh combo table").clicked(){refresh=true;}},
                Phase::Refused(m)|Phase::Stale(m)=>{
                    if batch_flow&&self.batch_recover.is_some(){
                        ui.heading("Your draft is still here");ui.label("No write was requested by this review. Read the exact keyboard again to revise your changes.");
                        ui.collapsing("Details",|ui|{ui.label(m.as_str());});
                        if ui.button("Edit draft").clicked(){action=Some(Action::BackKeyboard(self.batch_recover.clone()));}
                    }else{ui.label(RichText::new(m.as_str()).color(bench::error()));if ui.button("Read fresh combo table").clicked(){refresh=true;}}
                },
                Phase::Uncertain(m)=>{ui.heading(RichText::new("Do not retry").color(bench::error()));ui.label(m.as_str());ui.label("Reconnect the same keyboard and inspect its full combo table and lock.");}
            }
        });
        if action.is_some(){return action}
        if let Some(slot)=edit{self.start_draft(slot);}
        if let Some((slot,d))=submit{action=self.submit_draft(d,slot).map(Action::Send)}
        if confirm{action=self.confirm().map(Action::Send)}
        if pair_confirm{action=self.confirm_pair().map(Action::Send)}
        if let Some(choice)=preference{match policy_path().ok_or(std::io::ErrorKind::NotFound.into()).and_then(|path|persist_preference(&path,choice)){Ok(())=>{self.preferred=choice;self.preference_note=Some("Shortcut policy saved on this computer.".into());},Err(_)=>self.preference_note=Some("Could not save preference. Your current review choice is unchanged.".into())}}
        if batch_confirm{action=self.confirm_batch().map(Action::Send)}
        if ext_preview{action=self.submit_extended().map(Action::Send)}
        if ext_confirm{action=self.confirm_extended().map(Action::Send)}
        if refresh{action=self.fresh();}
        action
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn selected()->Selection{Selection{session:Session{socket:"/run/user/1000/tmk-rmk/x.sock".into(),product:"fixture".into(),serial:"rynk:fixture".into(),
        vendor_id:0x4c4b,product_id:0x4643,instance:"12".repeat(16),generation:1},capture_id:4,revision:1,
        physical:vec![(0,0),(0,1),(0,2)],triggers:vec!["A".into(),"B".into(),"C".into()]}}
    fn envelope(s:&Selection,id:u64,v:Value)->BoundReply{
        serde_json::from_value(json!({"session":s.session,"capture_id":s.capture_id,"request_id":id,"result":v})).unwrap()
    }
    #[test]
    fn blocked_batch_is_exact_display_only_and_retains_draft(){
        let s=selected();let keys=vec![BatchKey{row:0,col:0,old:editor_state::hid("A").unwrap(),new:editor_state::hid("B").unwrap()}];
        let mut panel=Panel::default();let req=panel.begin_batch(s.clone(),keys.clone()).unwrap();let id=req.request_id();
        let result=json!({"ok":false,"stage":"batch_blocked","receipt":{"request_id":id,"keys":keys,"physical_hold":"Duplicate action","values_hold":"Existing shortcut uses this action","collisions":[{"action":editor_state::hid("B").unwrap(),"before":[[0,1]],"after":[[0,0],[0,1]],"draft_positions":[[0,0]]}],"write_attempted":false}});
        panel.receive(id,Ok(envelope(&s,id,result)),Some(&s));
        assert!(matches!(panel.phase,Phase::BatchBlocked(_)));assert!(panel.confirm_batch().is_none());assert_eq!(panel.batch_recover,Some((s,keys)));
    }
    #[test]
    fn shortcut_preference_never_silently_falls_back_to_different_semantics(){
        assert_eq!(choose_preference(PairChoice::PreservePhysical,true,true,false),Some(PairChoice::PreservePhysical));
        assert_eq!(choose_preference(PairChoice::PreservePhysical,false,true,false),None);
        assert_eq!(choose_preference(PairChoice::PreserveValues,true,true,false),Some(PairChoice::PreserveValues));
        assert_eq!(choose_preference(PairChoice::PreserveValues,true,false,false),None);
        assert_eq!(choose_preference(PairChoice::PreserveValues,true,false,true),Some(PairChoice::PreservePhysical));
        let root=std::env::temp_dir().join(format!("tmk-shortcut-pref-test-{}",std::process::id()));let _=fs::remove_dir_all(&root);let path=root.join("shortcut-policy-v1");
        assert_eq!(read_preference(&path),PairChoice::PreservePhysical);
        persist_preference(&path,PairChoice::PreserveValues).unwrap();assert_eq!(read_preference(&path),PairChoice::PreserveValues);
        persist_preference(&path,PairChoice::PreservePhysical).unwrap();assert_eq!(read_preference(&path),PairChoice::PreservePhysical);fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn batch_cancel_retains_only_local_draft_before_confirmation(){
        let s=selected();let keys=vec![BatchKey{row:0,col:0,old:editor_state::hid("A").unwrap(),new:editor_state::hid("E").unwrap()}];
        let mut panel=Panel::default();assert!(matches!(panel.begin_batch(s.clone(),keys.clone()),Some(Request::PreviewBatch(_))));
        assert_eq!(panel.batch_recover,Some((s.clone(),keys.clone())));assert!(panel.confirm_batch().is_none());
        panel.reset();assert!(panel.batch_recover.is_none());
    }
    #[test]
    fn paired_review_requires_explicit_choice_and_exact_target(){
        let s=selected();let mut p=Panel::default();p.open=true;p.selection=Some(s.clone());p.seq=1;
        let i=PairIntent{row:0,col:0,old:editor_state::hid("A").unwrap(),new:editor_state::hid("E").unwrap(),id:1,requested:Instant::now()};
        p.phase=Phase::PairWaiting(i.clone());
        let review=json!({"choice":"preserve_values","row":0,"col":0,"old_key":i.old,"new_key":i.new,"selected":[],"key_value_alternative_changes":[],"step_count":1,"instruction":"Keep values."});
        let reply=json!({"ok":true,"stage":"key_combo_preview","receipt":{"token":"aa-1","request_id":1,"expires_in_seconds":60,"row":0,"col":0,"old_key":i.old,"new_key":i.new,"recommended":null,
            "preserve_physical":null,"preserve_values":review,"physical_hold":"Ambiguous","values_hold":null,"physical_rewrite_slots":[],"challenge":[[0,2]],"write_attempted":false}});
        let mut wrong=reply.clone();wrong["receipt"]["col"]=json!(1);
        p.receive(1,Ok(envelope(&s,1,wrong)),Some(&s));assert!(matches!(p.phase,Phase::Refused(_)));
        p.phase=Phase::PairWaiting(i);
        p.receive(1,Ok(envelope(&s,1,reply)),Some(&s));assert!(p.confirm_pair().is_none());
        let Phase::PairReview(ref mut c)=p.phase else{panic!("expected exact review")};c.choice=Some(PairChoice::PreserveValues);
        let req=p.confirm_pair().unwrap();assert_eq!(json!(req)["data"]["choice"],"preserve_values");
        assert_eq!(json!(req)["data"]["rewritten_slots"],json!([]));assert!(p.applying());assert!(p.confirm_pair().is_none());
        p.receive(2,Ok(envelope(&s,2,json!({"ok":true,"stage":"key_combo_apply","row":0,"col":0,"choice":"preserve_values",
            "receipt":{"status":"verified","write_attempted":true,"lock_verified":true,"reconnect":false,"reason":null,
            "planned_steps":1,"attempted_steps":1,"acknowledged_steps":1,"verified_prefix_steps":1,"observed_exact_prefix":1}}))),Some(&s));
        assert!(matches!(p.phase,Phase::PairComplete(PairChoice::PreserveValues,1)));
    }
    #[test]
    fn extended_slot_uses_exact_review_and_refuses_hold(){
        let s=selected();let old_value=json!({"release_on":{"key":"AfterRelease","layer_change":false},"ignore":{"builtin":{"alpha":false,"number":false,"symbol":false,"navigation":false,"modifier":false,"media":false,"mouse":false,"left_hand":false,"right_hand":false},"keys":[]},"wait_timeout_ms":200,"hold_timeout_ms":0});
        let old=json!({"kind":"sticky","value":old_value});let mut new=old.clone();new["value"]["wait_timeout_ms"]=json!(300);
        for hold in [true,false]{
            let mut p=Panel::default();let kind=Kind::Sticky;
            let inspect=p.begin_extended(s.clone(),kind,255).unwrap();assert_eq!(json!(inspect)["op"],"inspect_extended");
            p.receive(1,Ok(envelope(&s,1,json!({"ok":true,"stage":"extended_inspect","kind":"sticky","index":255,"value":old,"max_patterns_per_key":4,"max_key_group_items":4,"num_layers":2,"write_attempted":false}))),Some(&s));
            let Phase::ExtDraft(ref mut d)=p.phase else{panic!("expected typed draft")};d.fields["wait_timeout_ms"]=json!(300);
            let request=p.submit_extended().unwrap();assert_eq!(json!(request)["data"]["draft"]["expected"],old["value"]);
            let binding=json!({"product":s.session.product,"serial":s.session.serial,"vendor_id":s.session.vendor_id,"product_id":s.session.product_id,
                "socket":s.session.socket,"instance":s.session.instance,"generation":s.session.generation,"capture_id":s.capture_id,"transport":"usb"});
            let review=json!({"binding":binding,"slot":{"Sticky":255},"before":old,"after":new,"warnings":[],"holds":if hold{vec!["Unsupported dependency"]}else{vec![]},"write_attempted":false,"write_authorized":false});
            p.receive(2,Ok(envelope(&s,2,json!({"ok":true,"stage":"extended_preview","kind":"sticky","index":255,"receipt":{"request_id":"2","review":review,"token":if hold{None}else{Some("ab-1")},"expires_in_seconds":if hold{0}else{60},"challenge":[[0,2]]}}))),Some(&s));
            assert!(matches!(p.phase,Phase::ExtReview(_)));
            if hold{assert!(p.confirm_extended().is_none());}else{
                let apply=p.confirm_extended().unwrap();assert_eq!(json!(apply)["data"]["expected_new"],new);
                p.receive(3,Ok(envelope(&s,3,json!({"ok":true,"stage":"extended_apply","kind":"sticky","index":255,
                    "receipt":{"request_id":"3","ok":true,"write_attempted":true,"write_acknowledged":true,"full_readback_verified":true,"lock_verified":true,"reconnect_required":false,"error":null}}))),Some(&s));
                assert!(matches!(p.phase,Phase::ExtComplete(Kind::Sticky,255)));
            }
        }
    }
    fn old()->Value{json!({"actions":[],"output":"No","layer":null})}
    fn draft()->DraftWire{DraftWire{triggers:vec![editor_state::hid("A").unwrap(),editor_state::hid("B").unwrap()],output:editor_state::hid("Enter").unwrap(),layer:Some(0)}}
    fn new()->Value{let d=draft();json!({"actions":d.triggers,"output":d.output,"layer":d.layer})}
    fn inspect()->Value{json!({"ok":true,"stage":"combo_inspect","slots":[old()],"max_combo_keys":2,"editable":true,"reason":null,"write_attempted":false,"ble_enabled":false,"num_ble_profiles":0})}
    fn reply(id:u64)->Value{json!({"ok":true,"stage":"combo_preview","receipt":{"token":"abc-1","request_id":id,"expires_in_seconds":60,
        "review":{"slot":0,"before":{"triggers":[],"reachable":false,"empty":true,"layer":null,"output":"No"},
            "after":{"triggers":[{"action":editor_state::hid("A"),"coordinates":[[0,0]]},{"action":editor_state::hid("B"),"coordinates":[[0,1]]}],
                "reachable":true,"empty":false,"layer":0,"output":editor_state::hid("Enter")},
            "preserves_other_slots":true,"definitions_are_action_based":true,"warning":"Review exact keys."},
        "challenge":[[0,2]],"write_attempted":false,"old_definition":old(),"new_definition":new()}})}
    fn prepared(s:&Selection)->(Panel,u64){
        let mut p=Panel::default();let read=p.begin(s.clone()).unwrap();
        p.receive(read.request_id(),Ok(envelope(s,read.request_id(),inspect())),Some(s));
        assert!(matches!(p.phase,Phase::Ready));p.start_draft(0).unwrap();
        let req=p.submit_draft(draft(),0).unwrap();assert!(p.confirm().is_none());(p,req.request_id())
    }
    #[test]
    fn exact_review_requires_explicit_confirmation_then_verified_receipt(){
        let s=selected();let(mut p,id)=prepared(&s);p.receive(id,Ok(envelope(&s,id,reply(id))),Some(&s));
        assert!(matches!(p.phase,Phase::Review(_)));assert!(!p.applying());
        let apply=p.confirm().unwrap();assert!(p.applying());assert!(p.confirm().is_none());
        let id=apply.request_id();
        p.receive(id,Ok(envelope(&s,id,json!({"ok":true,"stage":"combo_apply","slot":0,"old_definition":old(),"new_definition":new(),
            "receipt":{"status":"verified","write_attempted":true,"lock_verified":true,"reconnect":false,"reason":null}}))),Some(&s));
        assert!(matches!(p.phase,Phase::Complete));assert!(!p.pending());
        assert!(p.fresh().is_some());let mut next=s.clone();next.capture_id+=1;next.revision+=1;
        assert!(matches!(p.observe(Some(&next)),Some(Request::InspectCombos(_))));
    }
    #[test]
    fn malformed_or_unbound_preview_never_arms_confirm(){
        let s=selected();
        for mode in 0..5{let(mut p,id)=prepared(&s);let mut r=reply(id);match mode{
            0=>r["receipt"]["write_attempted"]=json!(true),1=>r["receipt"]["challenge"]=json!([[9,9]]),
            2=>r["receipt"]["new_definition"]=old(),3=>r["receipt"]["review"]["after"]["triggers"][0]["coordinates"]=json!([[9,9]]),
            _=>r["receipt"]["review"]["preserves_other_slots"]=json!(false),
        }p.receive(id,Ok(envelope(&s,id,r)),Some(&s));assert!(p.confirm().is_none());assert!(matches!(p.phase,Phase::Refused(_)));}
    }
    #[test]
    fn before_and_after_scope_labels_are_distinct(){assert_eq!(scope_label(Some(0)),"Scope: Base layer");assert_eq!(scope_label(None),"Scope: All layers");}
    #[test]
    fn lost_apply_cannot_reopen_or_retry_until_disconnect(){
        let s=selected();let(mut p,id)=prepared(&s);p.receive(id,Ok(envelope(&s,id,reply(id))),Some(&s));
        let apply=p.confirm().unwrap();let mut wrong=s.clone();wrong.capture_id+=1;
        p.observe(Some(&wrong));assert!(matches!(p.phase,Phase::Uncertain(_)));assert!(p.applying());
        p.receive(apply.request_id(),Err("connection lost".into()),Some(&wrong));
        assert!(!p.applying());assert!(matches!(p.phase,Phase::Uncertain(_)));assert!(p.confirm().is_none());
    }
}
