//! Version 2 behavior owner envelope. Separate from legacy key-edit v1.
use crate::edit_identity::Session;
use crate::behavior_combo_policy::Draft;
use rynk::rmk_types::action::KeyAction;
use serde::Deserialize;
use serde_json::{Value,json};
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity {pub session:Session,pub capture_id:u64,pub request_id:u64}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DraftWire {pub triggers:Vec<Value>,pub output:Value,pub layer:Option<u8>}
fn exact_action(v:Value)->Result<KeyAction,String>{
    let a:KeyAction=serde_json::from_value(v.clone()).map_err(|_|"Invalid typed combo action")?;
    if json!(a)!=v{return Err("Noncanonical combo action".into())}
    Ok(a)
}
impl DraftWire{
    pub(crate) fn typed(self)->Result<Draft,String>{
        if self.triggers.len()>32{return Err("Combo draft exceeds read bound".into())}
        Ok(Draft{triggers:self.triggers.into_iter().map(exact_action).collect::<Result<_,_>>()?,
            output:exact_action(self.output)?,layer:self.layer})
    }
}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewCombo {pub identity:Identity,pub slot:u8,pub expected_old:Value,pub draft:DraftWire}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplyCombo {pub identity:Identity,pub slot:u8,pub expected_old:Value,pub expected_new:Value,
    pub preview_request_id:u64,pub token:String}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewKeyCombo {pub identity:Identity,pub row:u8,pub col:u8,pub expected_old:Value,pub candidate_name:String}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplyKeyCombo {pub identity:Identity,pub row:u8,pub col:u8,pub expected_old:Value,pub expected_new:Value,
    pub preview_request_id:u64,pub token:String,pub choice:crate::behavior_keep_position_policy::Choice,pub rewritten_slots:Vec<u8>}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewBatch {pub identity:Identity,pub keys:Vec<crate::behavior_keep_position_policy::BatchKey>}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplyBatch {pub identity:Identity,pub keys:Vec<crate::behavior_keep_position_policy::BatchKey>,pub preview_request_id:u64,pub token:String,pub choice:crate::behavior_keep_position_policy::Choice,pub rewritten_slots:Vec<u8>}
#[derive(Clone,Copy,Debug,Deserialize,serde::Serialize)]
#[serde(rename_all="snake_case")]
pub(crate) enum ExtendedKind{Morse,Sticky,Fork}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InspectExtended{pub identity:Identity,pub kind:ExtendedKind,pub index:u8}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PreviewExtended{pub identity:Identity,pub draft:Value}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplyExtended{pub identity:Identity,pub kind:ExtendedKind,pub index:u8,pub expected_old:Value,pub expected_new:Value,pub preview_request_id:u64,pub token:String}
#[derive(Debug,Deserialize)]
#[serde(tag="op",content="data",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum Request {InspectCombos(Identity),PreviewCombo(PreviewCombo),ApplyCombo(ApplyCombo),PreviewKeyCombo(PreviewKeyCombo),ApplyKeyCombo(ApplyKeyCombo),PreviewBatch(PreviewBatch),ApplyBatch(ApplyBatch),InspectExtended(InspectExtended),PreviewExtended(PreviewExtended),ApplyExtended(ApplyExtended)}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WireRequest {pub version:u8,pub request:Request}
impl Request{
    pub(crate) fn identity(&self)->&Identity{match self{Self::InspectCombos(i)=>i,Self::PreviewCombo(p)=>&p.identity,Self::ApplyCombo(a)=>&a.identity,Self::PreviewKeyCombo(p)=>&p.identity,Self::ApplyKeyCombo(a)=>&a.identity,Self::PreviewBatch(p)=>&p.identity,Self::ApplyBatch(a)=>&a.identity,Self::InspectExtended(i)=>&i.identity,Self::PreviewExtended(p)=>&p.identity,Self::ApplyExtended(a)=>&a.identity}}
    pub(crate) fn is_extended(&self)->bool{matches!(self,Self::InspectExtended(_)|Self::PreviewExtended(_)|Self::ApplyExtended(_))}
    pub(crate) fn is_apply(&self)->bool{matches!(self,Self::ApplyCombo(_)|Self::ApplyKeyCombo(_)|Self::ApplyBatch(_)|Self::ApplyExtended(_))}
}
pub(crate) fn decode(frame:&[u8])->Result<WireRequest,String>{
    if frame.is_empty()||frame.len()>crate::edit_identity::MAX_REQUEST_BYTES||frame.contains(&b'\n')||frame.contains(&b'\r'){
        return Err("Invalid bounded behavior frame".into())
    }
    let req:WireRequest=serde_json::from_slice(frame).map_err(|_|"Invalid versioned behavior request")?;
    if req.version!=2{return Err("Unsupported behavior request version".into())}
    if req.request.identity().request_id==0{return Err("Invalid behavior request identity".into())}
    Ok(req)
}
