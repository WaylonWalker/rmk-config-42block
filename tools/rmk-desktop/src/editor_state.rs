//! Pure, offline prototype of a transaction-bound single-key editor.
//! Not linked into the desktop binary and not an authorization or I/O layer.
//! The future backend must enforce every binding before opening an edit.
use serde::{Deserialize,Serialize};
use serde_json::{Value,json};

const MAX_TTL_MS:u64=60_000;
const VID:u16=0x4c4b;
const PID:u16=0x4643;
pub const ORDINARY:&[&str]=&[
    "Enter","Escape","Backspace","Tab","Space","Minus","Equal","LeftBracket",
    "RightBracket","Backslash","Semicolon","Quote","Grave","Comma","Dot","Slash",
    "Insert","Home","PageUp","Delete","End","PageDown","Right","Left","Down","Up",
    "F1","F2","F3","F4","F5","F6","F7","F8","F9","F10","F11","F12",
];
pub fn ordinary(name:&str)->bool {
    (name.len()==1 && name.as_bytes()[0].is_ascii_uppercase()) ||
    name.strip_prefix("Kc").is_some_and(|s|s.len()==1 && s.as_bytes()[0].is_ascii_digit()) ||
    ORDINARY.contains(&name)
}
pub fn hid(name:&str)->Option<Value> {
    ordinary(name).then(||json!({"Single":{"Key":{"Hid":name}}}))
}
pub fn exact_hid(action:&Value)->Option<&str> {
    let name=action.get("Single")?.get("Key")?.get("Hid")?.as_str()?;
    (hid(name).as_ref()==Some(action)).then_some(name)
}
pub fn replacement(name:&str)->Option<Value>{
    if name=="Transparent"{return Some(json!("Transparent"))}
    if let Some(raw)=name.strip_prefix("LayerOn:"){
        let n=raw.parse::<u8>().ok()?;
        if n==0||n.to_string()!=raw{return None}
        return Some(json!({"Single":{"LayerOn":n}}))
    }
    hid(name)
}
pub fn exact_candidate(action:&Value)->Option<String>{
    if let Some(n)=exact_hid(action){return Some(n.into())}
    if action==&json!("Transparent"){return Some("Transparent".into())}
    let n=action.get("Single")?.get("LayerOn")?.as_u64()?;
    let name=format!("LayerOn:{n}");
    (replacement(&name).as_ref()==Some(action)).then_some(name)
}
pub fn editable_old(action:&Value,layer:u8)->bool{
    exact_hid(action).is_some()||(layer>0&&action==&json!("Transparent"))||(layer==0&&exact_candidate(action).is_some_and(|name|name.starts_with("LayerOn:")))
}
pub fn candidate_allowed(target:&Selection,name:&str)->bool{
    if name=="Transparent"{return target.position.layer>0&&exact_hid(&target.old).is_some()}
    if let Some(raw)=name.strip_prefix("LayerOn:"){
        return target.position.layer==0&&exact_hid(&target.old).is_some()&&raw.parse::<u8>().ok().is_some_and(|n|n>0&&u16::from(n)<target.layers&&n.to_string()==raw)
    }
    ordinary(name)&&editable_old(&target.old,target.position.layer)
}
fn valid_serial(s:&str)->bool {
    s.strip_prefix("rynk:").is_some_and(|r|!r.is_empty()&&r.len()<=27 &&
        !r.eq_ignore_ascii_case("rmk")&&r.bytes().all(|b|(b'!'..=b'~').contains(&b)))
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub socket:String, pub product:String, pub serial:String,
    pub vendor_id:u16, pub product_id:u16,
    // Future backend-issued random owner instance, changes across restarts.
    pub instance:String, pub generation:u64,
}
impl Session {
    pub(crate) fn valid(&self)->bool {
        self.socket.starts_with("/") && !self.socket.contains('\0') &&
        !self.product.trim().is_empty() && self.product.len()<=128 &&
        valid_serial(&self.serial) && self.vendor_id==VID && self.product_id==PID && self.instance.len()==32 &&
        self.instance.bytes().all(|b|b.is_ascii_hexdigit()) && self.generation>0
    }
}
#[derive(Debug,Clone,Copy,Deserialize,Serialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct Position {pub layer:u8,pub row:u8,pub col:u8}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Selection {
    pub session:Session, pub layout_revision:u64,
    // Owner-issued monotonic counter, scoped to its instance nonce. This is
    // distinct from the globally monotonic local GUI layout revision.
    pub capture_id:u64,
    pub position:Position, pub old:Value,
    pub rows:u16,pub cols:u16,pub layers:u16,
    pub in_default_physical_layout:bool,
    pub physical_positions:Vec<(u8,u8)>,
    pub locked:bool, pub unlocking:bool,
    // Must be explicitly advertised by the owner, never inferred from a device
    // supporting Rynk. Installed auto-follow service remains read-only.
    pub guarded_single_hid_enabled:bool,
}
impl Selection {
    pub(crate) fn editable(&self)->bool {
        self.session.valid() && self.layout_revision>0 && self.capture_id>0 &&
        self.guarded_single_hid_enabled && self.in_default_physical_layout &&
        self.physical_positions.contains(&(self.position.row,self.position.col)) &&
        self.physical_positions.iter().all(|&(r,c)|u16::from(r)<self.rows&&u16::from(c)<self.cols) &&
        self.locked&&!self.unlocking && editable_old(&self.old,self.position.layer) &&
        u16::from(self.position.row)<self.rows &&
        u16::from(self.position.col)<self.cols &&
        u16::from(self.position.layer)<self.layers
    }
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct PreviewIntent {
    pub request_id:u64, pub target:Selection, pub candidate:Value,
    pub combo_preserve:bool,
    pub auto_combo_review:bool,
    pub requested_at_ms:u64,
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Confirmation {
    pub intent:PreviewIntent, pub token:String, pub challenge:Vec<(u8,u8)>,
    pub expires_at_ms:u64,
    pub combo_review:Option<String>,
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct ApplyIntent {pub request_id:u64,pub confirmation:Confirmation}

/// Strict outer wire envelope from the actual verified owner socket.
/// Transport must establish peer UID/path/instance evidence independently;
/// deserialization alone is not authorization.
#[derive(Debug,Clone,PartialEq,Eq,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoundReply {
    session:Session, capture_id:u64, request_id:u64, result:Value,
}
impl BoundReply {
    pub(crate) fn result(&self)->&Value{&self.result}
    pub(crate) fn matches(&self,session:&Session,capture:u64,request:u64)->bool{
        &self.session==session&&self.capture_id==capture&&self.request_id==request
    }
}
#[derive(Debug,Clone,Serialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {
    pub session:Session,pub capture_id:u64,pub request_id:u64,pub position:Position,
    pub expected_old:Value,pub candidate_name:String,
}
#[derive(Debug,Clone,Serialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    pub session:Session,pub capture_id:u64,pub request_id:u64,pub preview_request_id:u64,
    pub position:Position,pub expected_old:Value,pub expected_new:Value,pub token:String,
}
impl PreviewIntent {
    pub fn wire(&self)->Option<PreviewRequest>{
        Some(PreviewRequest{session:self.target.session.clone(),capture_id:self.target.capture_id,
            request_id:self.request_id,position:self.target.position,expected_old:self.target.old.clone(),
            candidate_name:if self.combo_preserve{format!("ComboPreserve:{}",exact_hid(&self.candidate)?)}else if self.auto_combo_review{format!("AutoComboReview:{}",exact_hid(&self.candidate)?)}else{exact_candidate(&self.candidate)?}})
    }
}
impl ApplyIntent {
    pub fn wire(&self)->ApplyRequest {
        let i=&self.confirmation.intent;
        ApplyRequest{session:i.target.session.clone(),capture_id:i.target.capture_id,
            request_id:self.request_id,preview_request_id:i.request_id,position:i.target.position,
            expected_old:i.target.old.clone(),expected_new:i.candidate.clone(),token:self.confirmation.token.clone()}
    }
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub enum Phase {
    Idle,
    Waiting(PreviewIntent),
    Ready(Confirmation),
    Applying(ApplyIntent),
    Rejected(String),
    Stale(String),
    Complete, // acknowledgement + exact readback + lock confirmed, not reboot persistence
    Uncertain(String), // do not retry; refresh/reconnect/relock required
}
pub struct Editor {phase:Phase,next_request:u64,last_target:Option<Selection>,min_capture_revision:u64,min_owner_capture:Option<(String,u64)>}
impl Default for Editor {fn default()->Self{Self{phase:Phase::Idle,next_request:1,last_target:None,min_capture_revision:0,min_owner_capture:None}}}
fn exact_position(value:&Value,p:Position)->bool {
    serde_json::from_value::<Position>(value.clone()).ok()==Some(p)
}
fn token_valid(token:&str)->bool {
    !token.is_empty()&&token.len()<=64&&token.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-')
}
fn error_text(value:&Value)->String {
    value.get("error").and_then(Value::as_str).unwrap_or("Owner did not return a definitive result").chars().take(300).collect()
}
fn same_live(target:&Selection, live:Option<&Selection>)->bool {
    live.is_some_and(|s|s==target && s.editable())
}
fn bare_rejection(value:&Value)->bool {
    value.as_object().is_some_and(|o|o.len()==3&&o.get("ok")==Some(&Value::Bool(false))&&
        o.get("write_attempted")==Some(&Value::Bool(false))&&
        o.get("error").and_then(Value::as_str).is_some_and(|e|!e.trim().is_empty()))
}
fn allowed_fields(value:&Value,fields:&[&str])->bool {
    value.as_object().is_some_and(|o|o.keys().all(|k|fields.contains(&k.as_str())))
}
fn result_matches(value:&Value,target:&Selection,candidate:&Value)->bool {
    value.get("position").is_some_and(|p|exact_position(p,target.position)) &&
    value.get("old_action")==Some(&target.old)&&value.get("new_action")==Some(candidate)
}
/// A capture freshness refusal is never permission to retry a write.
pub const FRESH_CAPTURE_REQUIRED:&str="A new globally monotonic layout capture is required";
impl Editor {
    pub fn phase(&self)->&Phase {&self.phase}
    fn id(&mut self)->Result<u64,&'static str> {
        let id=self.next_request;
        self.next_request=id.checked_add(1).ok_or("Request counter exhausted")?;
        Ok(id)
    }
    /// Explicit action to request owner validation, not an edit.
    pub fn request_preview(&mut self,target:Selection,name:&str,now_ms:u64)->Result<PreviewIntent,&'static str>{
        self.request_preview_mode(target,name,now_ms,false,false)
    }
    pub fn request_combo_preview(&mut self,target:Selection,name:&str,now_ms:u64)->Result<PreviewIntent,&'static str>{
        self.request_preview_mode(target,name,now_ms,true,false)
    }
    pub fn request_auto_combo_preview(&mut self,target:Selection,name:&str,now_ms:u64)->Result<PreviewIntent,&'static str>{
        self.request_preview_mode(target,name,now_ms,false,true)
    }
    fn request_preview_mode(&mut self,target:Selection,name:&str,now_ms:u64,combo_preserve:bool,auto_combo_review:bool)->Result<PreviewIntent,&'static str>{
        if (combo_preserve||auto_combo_review)&&(target.position.layer!=0||exact_hid(&target.old).is_none()||!ordinary(name)){return Err("Combo effect review requires an ordinary base key and ordinary replacement")}
        if self.phase!=Phase::Idle{return Err("Start from a fresh read-only selection")}
        if !target.editable(){return Err("Selected board/key is not eligible for guarded editing")}
        if target.layout_revision<self.min_capture_revision || self.last_target.as_ref().is_some_and(|old|target.layout_revision<=old.layout_revision)||
           self.min_owner_capture.as_ref().is_some_and(|(instance,capture)|instance==&target.session.instance&&target.capture_id<*capture){
            return Err(FRESH_CAPTURE_REQUIRED)
        }
        if !candidate_allowed(&target,name){return Err("Select an ordinary key or a supported allocated layer action")}
        let candidate=replacement(name).ok_or("Unsupported candidate")?;
        if candidate==target.old{return Err("No change to preview")}
        let intent=PreviewIntent{request_id:self.id()?,target,candidate,requested_at_ms:now_ms,combo_preserve,auto_combo_review};
        self.min_capture_revision=intent.target.layout_revision;
        self.min_owner_capture=Some((intent.target.session.instance.clone(),intent.target.capture_id));
        self.last_target=Some(intent.target.clone());
        self.phase=Phase::Waiting(intent.clone());Ok(intent)
    }
    /// Future response envelope must be verified against the actual server
    /// instance, serial, generation and request ID. A client-side stamp alone
    /// is insufficient; this argument models a server-validated envelope.
    pub fn accept_preview(&mut self,reply:&BoundReply,live:Option<&Selection>,now_ms:u64) {
        let Phase::Waiting(intent)=self.phase.clone() else{return};
        if reply.request_id!=intent.request_id{return}
        if intent.target.session!=reply.session||intent.target.capture_id!=reply.capture_id||!same_live(&intent.target,live) {
            self.phase=Phase::Stale("Board, session or layout changed; read again".into());return
        }
        let value=&reply.result;
        if bare_rejection(value) {
            self.phase=Phase::Rejected(error_text(value));return
        }
        let valid=(||{
            if !allowed_fields(value,&["ok","stage","token","expires_in_seconds","position","old_action","new_action","challenge","write_attempted","instruction"])||
               value.get("ok")!=Some(&Value::Bool(true))||
               value.get("stage").and_then(Value::as_str)!=Some("preview")||
               value.get("write_attempted")!=Some(&Value::Bool(false))||
               !result_matches(value,&intent.target,&intent.candidate){return None}
            let token=value.get("token")?.as_str()?;
            if !token_valid(token){return None}
            let ttl=value.get("expires_in_seconds")?.as_u64()?.checked_mul(1000)?;
            if ttl==0||ttl>MAX_TTL_MS||now_ms<intent.requested_at_ms{return None}
            // Clock starts at request, not delayed arrival; conservative
            // expiration can reject a valid server token but never extend it.
            let expires=intent.requested_at_ms.checked_add(ttl)?;
            if now_ms>=expires{return None}
            let challenge:Vec<(u8,u8)>=serde_json::from_value(value.get("challenge")?.clone()).ok()?;
            if challenge.is_empty()||challenge.len()>16{return None}
            let mut unique=challenge.clone();unique.sort_unstable();unique.dedup();
            if unique.len()!=challenge.len()||challenge.iter().any(|&(r,c)|{
                u16::from(r)>=intent.target.rows||u16::from(c)>=intent.target.cols||
                !intent.target.physical_positions.contains(&(r,c))||
                (r,c)==(intent.target.position.row,intent.target.position.col)
            }){return None}
            let instruction=value.get("instruction").and_then(Value::as_str);
            let review=instruction.is_some_and(|s|s.starts_with("Review affected live combos."));
            let combo_review=if review{
                if !(intent.combo_preserve||intent.auto_combo_review){return None}
                let text=instruction?;
                if text.len()>4096{return None}
                Some(text.to_owned())
            }else{
                if intent.combo_preserve{return None}
                if intent.auto_combo_review&&instruction!=Some("Confirm this token, then hold all reported physical challenge coordinates simultaneously. No change has been made."){return None}
                None
            };
            Some(Confirmation{intent:intent.clone(),token:token.into(),challenge,expires_at_ms:expires,combo_review})
        })();
        self.phase=match valid {Some(v)=>Phase::Ready(v),None=>Phase::Stale("Malformed or expired preview; no write requested".into())};
    }
    /// Separate, deliberate confirm click. Returns a future transport intent,
    /// not a raw command. No method can auto-confirm or retry a write.
    pub fn confirm(&mut self,live:Option<&Selection>,now_ms:u64)->Result<ApplyIntent,&'static str>{
        let Phase::Ready(preview)=self.phase.clone() else{return Err("No confirmed preview available")};
        if !same_live(&preview.intent.target,live)||now_ms>=preview.expires_at_ms||
           now_ms<preview.intent.requested_at_ms {
            self.phase=Phase::Stale("Preview expired or live board changed; read again".into());
            return Err("Preview is stale")
        }
        let result=ApplyIntent{request_id:self.id()?,confirmation:preview};
        self.phase=Phase::Applying(result.clone());Ok(result)
    }
    /// Any changed live snapshot invalidates the draft. Once apply may have
    /// reached the owner, never describe an interruption as no write.
    pub fn observe(&mut self,live:Option<&Selection>) {
        match &self.phase {
            Phase::Waiting(i) if !same_live(&i.target,live) => self.phase=Phase::Stale("Board or layout changed".into()),
            Phase::Ready(c) if !same_live(&c.intent.target,live) => self.phase=Phase::Stale("Board or layout changed".into()),
            // During application, firmware may be temporarily unlocked; compare
            // identity/selection, not the live locking flag or replacement action.
            Phase::Applying(a) if !live.is_some_and(|s|s.session==a.confirmation.intent.target.session&&
                s.layout_revision==a.confirmation.intent.target.layout_revision&&
                s.capture_id==a.confirmation.intent.target.capture_id&&
                s.position==a.confirmation.intent.target.position) =>
                self.phase=Phase::Uncertain("Session interrupted after confirmation; refresh and verify lock".into()),
            _=>{}
        }
    }
    /// An explicit new verified layout capture is required after every terminal
    /// transaction. Preserve the monotonically increasing request IDs.
    pub fn reset_after_refresh(&mut self, fresh:&Selection)->Result<(),&'static str>{
        if !matches!(self.phase,Phase::Complete|Phase::Rejected(_)|Phase::Stale(_)|Phase::Uncertain(_))||
           !fresh.editable(){return Err("Finish the current transaction and refresh first")}
        let previous=self.last_target.as_ref().ok_or("No prior transaction")?;
        if fresh.layout_revision<=previous.layout_revision ||
           (fresh.session.instance==previous.session.instance&&fresh.capture_id<=previous.capture_id) {
            return Err(FRESH_CAPTURE_REQUIRED)
        }
        if matches!(self.phase,Phase::Uncertain(_)) &&
           (previous.session.product!=fresh.session.product || previous.session.serial!=fresh.session.serial) {
            return Err("Reconnect the same board and verify its lock before continuing")
        }
        self.min_capture_revision=fresh.layout_revision;
        self.min_owner_capture=Some((fresh.session.instance.clone(),fresh.capture_id));
        self.phase=Phase::Idle;
        Ok(())
    }
    pub fn abandon(&mut self) {
        self.phase=match &self.phase {
            Phase::Applying(_)=>Phase::Uncertain("Edit request may have reached the owner; wait for readback and relock, then refresh".into()),
            Phase::Waiting(_)|Phase::Ready(_)=>Phase::Stale("Preview discarded; no write requested".into()),
            _=>return,
        }
    }
    pub fn accept_apply(&mut self,reply:&BoundReply) {
        let Phase::Applying(apply)=self.phase.clone() else{return};
        if reply.request_id!=apply.request_id{return}
        let i=&apply.confirmation.intent;
        if reply.session!=i.target.session||reply.capture_id!=i.target.capture_id{
            self.phase=Phase::Uncertain("Apply response session mismatch; reconnect and verify".into());return
        }
        let value=&reply.result;
        let apply_fields=allowed_fields(value,&["ok","stage","position","old_action","new_action","write_attempted","readback_action","persistence","lock_verified","error"]);
        let complete=apply_fields&&value.get("ok")==Some(&Value::Bool(true))&&
            value.get("stage").and_then(Value::as_str)==Some("apply")&&
            result_matches(value,&i.target,&i.candidate)&&
            value.get("write_attempted")==Some(&Value::Bool(true))&&
            value.get("readback_action")==Some(&i.candidate)&&
            value.get("persistence").and_then(Value::as_str)==Some("acknowledged_and_read_back")&&
            value.get("lock_verified")==Some(&Value::Bool(true))&&value.get("error")==Some(&Value::Null);
        // Pre-write rejection is definitive only when accompanied by a
        // verified same server envelope. A failed relock requires reconnect.
        let rejected=bare_rejection(value)||(apply_fields&&value.get("ok")==Some(&Value::Bool(false))&&
            value.get("stage").and_then(Value::as_str)==Some("apply")&&
            result_matches(value,&i.target,&i.candidate)&&
            value.get("write_attempted")==Some(&Value::Bool(false))&&
            value.get("readback_action")==Some(&Value::Null)&&
            value.get("persistence").and_then(Value::as_str)==Some("not_attempted")&&
            value.get("lock_verified")==Some(&Value::Bool(true))&&
            value.get("error").and_then(Value::as_str).is_some_and(|e|!e.trim().is_empty()));
        self.phase=if complete{Phase::Complete}else if rejected{Phase::Rejected(error_text(value))}
            else{Phase::Uncertain(error_text(value))};
    }
}
