//! Offline owner-side envelope model. Not linked to the binary or socket parser.
//! The real broker must supply trusted OS/device evidence and retain its existing
//! edit.rs physical guards, typed allowlist, one setter, readback and relock.
use serde::{Deserialize, Serialize};
use rynk::rmk_types::action::KeyAction;
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Read};

const VID:u16=0x4c4b;
const PID:u16=0x4643;
const TTL_MS:u64=60_000;
pub const MAX_REQUEST_BYTES:usize=4096;

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct SocketBinding {pub path:String,pub uid:u32,pub dev:u64,pub ino:u64}
impl SocketBinding {
    fn valid(&self)->bool {
        self.path.starts_with('/')&&!self.path.contains('\0')&&self.ino>0
    }
}
/// These values come from the selected physical handle and fresh GetDeviceInfo,
/// never from a remote request. For BLE, the independently verified tuple was
/// explicitly chosen by the owner from the physical board (not its name alone).
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Identity {pub product:String,pub serial:String,pub vendor_id:u16,pub product_id:u16}
impl Identity {
    pub(crate) fn valid(&self)->bool {
        self.vendor_id==VID&&self.product_id==PID&&!self.product.trim().is_empty()&&self.product.len()<=128&&
        self.serial.strip_prefix("rynk:").is_some_and(|s| !s.is_empty()&&s.len()<=27&&
            !s.eq_ignore_ascii_case("rmk")&&s.bytes().all(|b|b.is_ascii_graphic()))
    }
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub socket:String,pub product:String,pub serial:String,pub vendor_id:u16,pub product_id:u16,
    pub instance:String,pub generation:u64,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {pub layer:u8,pub row:u8,pub col:u8}

#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {
    pub session:Session,pub capture_id:u64,pub request_id:u64,pub position:Position,
    pub expected_old:Value,pub candidate_name:String,
}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    pub session:Session,pub capture_id:u64,pub request_id:u64,pub preview_request_id:u64,
    pub position:Position,pub expected_old:Value,pub expected_new:Value,pub token:String,
}
/// Versioned wire representation; the real AF_UNIX reader must enforce the
/// bound before allocating/decoding. No peer UID or socket inode is on wire.
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireRequest {pub version:u8,pub request:Request}
#[derive(Debug,Deserialize)]
#[serde(tag="op",content="data",rename_all="snake_case",deny_unknown_fields)]
pub enum Request {Preview(PreviewRequest),Apply(ApplyRequest)}
pub fn decode_wire_request(frame:&[u8])->Result<WireRequest,String> {
    if frame.is_empty()||frame.len()>MAX_REQUEST_BYTES||frame.contains(&b'\n')||frame.contains(&b'\r') {
        return Err("Invalid bounded JSON frame".into())
    }
    let req:WireRequest=serde_json::from_slice(frame).map_err(|_|"Invalid guarded edit request JSON")?;
    if req.version!=1 {return Err("Unsupported guarded edit request version".into())}
    Ok(req)
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoundReply {
    pub session:Session,pub capture_id:u64,pub request_id:u64,pub result:Value,
}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct BareReject {ok:bool,error:String,write_attempted:bool}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct PositivePreview {
    ok:bool,stage:String,position:Position,old_action:Value,new_action:Value,
    write_attempted:bool,token:String,expires_in_seconds:u64,challenge:Vec<(u8,u8)>,
    instruction:Option<String>,
}
#[derive(Debug,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
enum Persistence {NotAttempted,Indeterminate,AcknowledgedAndReadBack}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyReceipt {
    ok:bool,stage:String,position:Position,old_action:Value,new_action:Value,
    write_attempted:bool,readback_action:Value,persistence:Persistence,lock_verified:bool,error:Value,
}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct UnknownReceipt {ok:bool,error:String,write_attempted:Value,persistence:Persistence,lock_verified:Value}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Ticket {
    session:Session,capture_id:u64,request_id:u64,position:Position,old:Value,new:Value,started_at:u64,
}
impl Ticket {
    pub fn position(&self)->Position {self.position}
    pub fn old(&self)->&Value {&self.old}
    pub fn new(&self)->&Value {&self.new}
}
#[derive(Clone,Debug)]
struct Pending {ticket:Ticket,token:String,expires_at:u64}
#[derive(Clone,Debug)]
enum Phase {Ready,Previewing(Ticket),Pending(Pending),Applying(Ticket),BehaviorPreviewing(BehaviorTicket),BehaviorPending(BehaviorPending),BehaviorApplying(BehaviorTicket),NeedsCapture}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum BehaviorKind {Combo,KeyCombo,KeyBatch,Morse,Sticky,Fork}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct BehaviorTicket {pub session:Session,pub capture_id:u64,pub request_id:u64,pub kind:BehaviorKind,pub slot:u8,pub expected_old:Value,pub expected_new:Option<Value>,started_at:u64}
#[derive(Clone,Debug)]
struct BehaviorPending{ticket:BehaviorTicket,token:String,expires_at:u64}
struct Capture {id:u64,keys:BTreeMap<Position,Value>}
pub struct OwnerGate {
    socket:SocketBinding,instance:String,manual_edits:bool,auto_follow:bool,
    generation:u64,next_capture:u64,session:Option<Session>,capture:Option<Capture>,phase:Phase,
}
/// OS-backed randomness. Invoke once per actual newly bound owner process.
/// The nonce is a session-instance marker, not an authorization secret.
pub fn owner_instance_nonce()->Result<[u8;16],String> {
    let mut bytes=[0u8;16];
    std::fs::File::open("/dev/urandom").and_then(|mut f|f.read_exact(&mut bytes))
        .map_err(|e|format!("Cannot create owner instance nonce: {e}"))?;
    if bytes==[0;16] {return Err("Invalid owner instance nonce".into())}
    Ok(bytes)
}
impl OwnerGate {
    pub fn new(socket:SocketBinding,nonce:[u8;16],manual_edits:bool,auto_follow:bool)->Result<Self,String> {
        if !socket.valid()||nonce==[0;16] {return Err("Invalid owner socket or instance".into())}
        // Existing CLI prohibits this combination; preserve defense in depth.
        if manual_edits&&auto_follow {return Err("Auto-follow owners are read-only".into())}
        Ok(Self{socket,instance:nonce.iter().map(|b|format!("{b:02x}")).collect(),
            manual_edits,auto_follow,generation:0,next_capture:1,session:None,capture:None,phase:Phase::NeedsCapture})
    }
    pub fn revoke(&mut self) {self.session=None;self.invalidate_capture();}
    pub fn invalidate_capture(&mut self){self.capture=None;self.phase=Phase::NeedsCapture;}
    /// For USB independent is the selected USB descriptor tuple; for BLE an
    /// exact previously verified physical tuple selected by the owner. Live
    /// GetDeviceInfo must match all four fields; display names are insufficient.
    pub fn start_session(&mut self,independent:&Identity,reported:&Identity)->Result<Session,String> {
        self.revoke();
        if !independent.valid()||independent!=reported {return Err("Physical identity mismatch".into())}
        self.generation=self.generation.checked_add(1).ok_or("Session generation exhausted")?;
        let s=Session{socket:self.socket.path.clone(),product:reported.product.clone(),serial:reported.serial.clone(),
            vendor_id:reported.vendor_id,product_id:reported.product_id,instance:self.instance.clone(),generation:self.generation};
        self.session=Some(s.clone());Ok(s)
    }
    pub fn capability(&self)->bool {self.manual_edits&&!self.auto_follow&&self.session.is_some()}
    fn authorize(&self,peer_uid:u32,live_socket:&SocketBinding,expected:&Session)->Result<(),String> {
        if !self.capability()||peer_uid!=self.socket.uid||live_socket!=&self.socket||
            self.session.as_ref()!=Some(expected) {return Err("Read-only owner or stale/unverified owner identity".into())}
        Ok(())
    }
    /// Called only by the broker after it obtains a fresh actual physical
    /// default-layout/keymap capture and lock from the same live driver.
    /// Global owner-process capture IDs advance across reconnect generations.
    pub fn capture(&mut self,keys:BTreeMap<Position,Value>,locked:bool,unlocking:bool)->Result<u64,String> {
        if !self.capability()||matches!(self.phase,Phase::Applying(_)|Phase::Previewing(_)|Phase::BehaviorApplying(_)|Phase::BehaviorPreviewing(_)) {
            return Err("Owner not ready for fresh capture".into())
        }
        if !locked||unlocking||keys.is_empty()||keys.len()>8192 {
            self.capture=None;self.phase=Phase::NeedsCapture;
            return Err("Fresh locked physical capture required".into())
        }
        let id=self.next_capture;self.next_capture=id.checked_add(1).ok_or("Capture counter exhausted")?;
        self.capture=Some(Capture{id,keys});self.phase=Phase::Ready;Ok(id)
    }
    /// Behavior selection shares the same peer/physical session and layout capture.
    pub(crate) fn behavior_inspect(&self,uid:u32,socket:&SocketBinding,session:&Session,capture_id:u64,request_id:u64)->Result<(),String>{
        self.authorize(uid,socket,session)?;
        if !matches!(self.phase,Phase::Ready)||request_id==0||self.capture.as_ref().is_none_or(|c|c.id!=capture_id){return Err("Fresh current owner layout capture required".into())}
        Ok(())
    }
    pub(crate) fn begin_key_combo_preview(&mut self,uid:u32,socket:&SocketBinding,session:&Session,capture_id:u64,request_id:u64,row:u8,col:u8,old:Value,now:u64)->Result<BehaviorTicket,String>{
        self.behavior_inspect(uid,socket,session,capture_id,request_id)?;
        let captured=self.capture.as_ref().and_then(|c|c.keys.get(&Position{layer:0,row,col}));
        if captured!=Some(&old){return Err("Captured exact base key mismatch".into())}
        self.begin_behavior_preview(uid,socket,session,capture_id,request_id,BehaviorKind::KeyCombo,row,json!({"col":col,"key":old}),now)
    }
    pub(crate) fn begin_batch_preview(&mut self,uid:u32,socket:&SocketBinding,session:&Session,capture_id:u64,request_id:u64,keys:&[(u8,u8,Value)],now:u64)->Result<BehaviorTicket,String>{
        self.behavior_inspect(uid,socket,session,capture_id,request_id)?;
        if keys.is_empty()||keys.len()>8||keys.windows(2).any(|w|(w[0].0,w[0].1)>=(w[1].0,w[1].1)){return Err("Invalid bounded key batch".into())}
        for (row,col,old) in keys{if self.capture.as_ref().and_then(|c|c.keys.get(&Position{layer:0,row:*row,col:*col}))!=Some(old){return Err("Captured exact batch key mismatch".into())}}
        self.begin_behavior_preview(uid,socket,session,capture_id,request_id,BehaviorKind::KeyBatch,0,json!(keys.iter().map(|(row,col,key)|json!({"row":row,"col":col,"key":key})).collect::<Vec<_>>()),now)
    }
    pub(crate) fn begin_behavior_preview(&mut self,uid:u32,socket:&SocketBinding,session:&Session,capture_id:u64,request_id:u64,kind:BehaviorKind,slot:u8,old:Value,now:u64)->Result<BehaviorTicket,String>{
        self.behavior_inspect(uid,socket,session,capture_id,request_id)?;
        let ticket=BehaviorTicket{session:session.clone(),capture_id,request_id,kind,slot,expected_old:old,expected_new:None,started_at:now};
        self.phase=Phase::BehaviorPreviewing(ticket.clone());Ok(ticket)
    }
    pub(crate) fn finish_behavior_preview(&mut self,ticket:&BehaviorTicket,new:Value,token:&str,challenge:&[(u8,u8)],ttl_seconds:u64,now:u64)->Result<(),String>{
        if !matches!(&self.phase,Phase::BehaviorPreviewing(t) if t==ticket)||self.session.as_ref()!=Some(&ticket.session){return Err("Behavior preview interrupted".into())}
        self.phase=Phase::NeedsCapture;
        let c=self.capture.as_ref().filter(|c|c.id==ticket.capture_id).ok_or("Stale behavior capture")?;
        let mut unique=challenge.to_vec();unique.sort_unstable();unique.dedup();
        if token.is_empty()||token.len()>64||!token.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-')||new==ticket.expected_old||
            unique.is_empty()||unique.len()>16||unique.len()!=challenge.len()||unique.iter().any(|&(r,col)|!c.keys.keys().any(|p|p.row==r&&p.col==col)){
            return Err("Malformed behavior preview".into())
        }
        let ttl=ttl_seconds.checked_mul(1000).filter(|&v|v>0&&v<=TTL_MS).ok_or("Invalid behavior preview expiry")?;
        let expires_at=ticket.started_at.checked_add(ttl).ok_or("Behavior preview clock overflow")?;
        if now<ticket.started_at||now>=expires_at{return Err("Behavior preview arrived stale".into())}
        let mut ticket=ticket.clone();ticket.expected_new=Some(new);
        self.phase=Phase::BehaviorPending(BehaviorPending{ticket,token:token.into(),expires_at});Ok(())
    }
    pub(crate) fn begin_behavior_apply(&mut self,uid:u32,socket:&SocketBinding,session:&Session,capture_id:u64,request_id:u64,preview_request_id:u64,kind:BehaviorKind,slot:u8,old:&Value,new:&Value,token:&str,now:u64)->Result<BehaviorTicket,String>{
        self.authorize(uid,socket,session)?;
        let Phase::BehaviorPending(p)=&self.phase else{return Err("No confirmable behavior preview".into())};
        let t=&p.ticket;
        if now<t.started_at||now>=p.expires_at||request_id<=t.request_id||preview_request_id!=t.request_id||capture_id!=t.capture_id||
            kind!=t.kind||slot!=t.slot||old!=&t.expected_old||Some(new)!=t.expected_new.as_ref()||token!=p.token||session!=&t.session{
            self.phase=Phase::NeedsCapture;return Err("Confirmation does not match exact behavior preview".into())
        }
        let mut ticket=t.clone();ticket.request_id=request_id;self.capture=None;self.phase=Phase::BehaviorApplying(ticket.clone());Ok(ticket)
    }
    pub(crate) fn finish_behavior_apply(&mut self,ticket:&BehaviorTicket)->Result<(),String>{
        if !matches!(&self.phase,Phase::BehaviorApplying(t) if t==ticket)||self.session.as_ref()!=Some(&ticket.session){return Err("Behavior apply interrupted".into())}
        self.phase=Phase::NeedsCapture;Ok(())
    }
    /// allowed_new is the exact serialization of existing edit::replacement
    /// after its existing allowlist. It is not supplied by the wire request.
    /// No new HID values are introduced by this model.
    pub fn begin_preview(&mut self,peer_uid:u32,live_socket:&SocketBinding,req:&PreviewRequest,
        allowed_new:Option<Value>,now_ms:u64)->Result<Ticket,String> {
        self.authorize(peer_uid,live_socket,&req.session)?;
        if !matches!(self.phase,Phase::Ready)||req.request_id==0 {return Err("Fresh capture required".into())}
        let c=self.capture.as_ref().filter(|c|c.id==req.capture_id).ok_or("Stale capture")?;
        let old=c.keys.get(&req.position).ok_or("Not a captured physical key")?;
        if old!=&req.expected_old {return Err("Captured exact action mismatch".into())}
        let expected_shape=if req.candidate_name=="Transparent"{json!("Transparent")}
            else if let Some(raw)=req.candidate_name.strip_prefix("LayerOn:"){
                let n=raw.parse::<u8>().map_err(|_|"Invalid layer hold candidate")?;
                if n==0||n.to_string()!=raw{return Err("Invalid layer hold candidate".into())}
                json!({"Single":{"LayerOn":n}})
            }else{let name=req.candidate_name.strip_prefix("ComboPreserve:").or_else(||req.candidate_name.strip_prefix("AutoComboReview:")).unwrap_or(&req.candidate_name);json!({"Single":{"Key":{"Hid":name}}})};
        let new=allowed_new.filter(|v|v!=old&&v==&expected_shape).ok_or("Unsupported, mismatched or unchanged action")?;
        let ticket=Ticket{session:req.session.clone(),capture_id:c.id,request_id:req.request_id,position:req.position,
            old:old.clone(),new,started_at:now_ms};
        self.phase=Phase::Previewing(ticket.clone());Ok(ticket)
    }
    /// The real edit::make_preview result must still agree with captured old
    /// action and allowed new action (guard was re-read on the actual driver).
    /// The server stores that function's opaque token; no second implementation.
    pub fn finish_preview(&mut self,ticket:&Ticket,reply:&Value,now_ms:u64)->Result<BoundReply,String> {
        if !matches!(&self.phase,Phase::Previewing(t) if t==ticket)||
            self.session.as_ref()!=Some(&ticket.session) {return Err("Preview interrupted".into())}
        // Failure must leave no confirmable state.
        self.phase=Phase::NeedsCapture;
        if bare_reject(reply) {return Ok(envelope(ticket,reply.clone()))}
        let p:PositivePreview=serde_json::from_value(reply.clone()).map_err(|_|"Malformed backend preview")?;
        if !p.ok||p.stage!="preview"||p.write_attempted||p.position!=ticket.position||
            p.old_action!=ticket.old||p.new_action!=ticket.new||
            p.instruction.as_ref().is_some_and(|s|s.len()>4096) {
            return Err("Malformed or changed backend preview".into())
        }
        if p.token.is_empty()||p.token.len()>64||!p.token.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-') {
            return Err("Invalid backend token".into())
        }
        let c=self.capture.as_ref().filter(|c|c.id==ticket.capture_id).ok_or("Stale preview capture")?;
        let mut unique=p.challenge.clone();unique.sort_unstable();unique.dedup();
        if unique.is_empty()||unique.len()>16||unique.len()!=p.challenge.len()||
            unique.iter().any(|&(r,col)| (r,col)==(ticket.position.row,ticket.position.col)||
                !c.keys.keys().any(|pos|pos.row==r&&pos.col==col)) {
            return Err("Malformed or nonphysical backend challenge".into())
        }
        let ttl=p.expires_in_seconds.checked_mul(1000).filter(|&v|v>0&&v<=TTL_MS).ok_or("Invalid preview expiry")?;
        let expires_at=ticket.started_at.checked_add(ttl).ok_or("Preview clock overflow")?;
        if now_ms<ticket.started_at||now_ms>=expires_at {return Err("Backend preview arrived stale".into())}
        self.phase=Phase::Pending(Pending{ticket:ticket.clone(),token:p.token,expires_at});
        Ok(envelope(ticket,reply.clone()))
    }
    /// Consume the exact matching pending transaction once, BEFORE the real
    /// edit::take_preview/apply_preview call. Never issue a second setter.
    /// The real edit.rs token deadline is authoritative (our check only narrows).
    pub fn begin_apply(&mut self,peer_uid:u32,live_socket:&SocketBinding,req:&ApplyRequest,now_ms:u64)->Result<Ticket,String> {
        self.authorize(peer_uid,live_socket,&req.session)?;
        let Phase::Pending(p)=&self.phase else{return Err("No confirmable preview".into())};
        let t=&p.ticket;
        if now_ms<t.started_at||now_ms>=p.expires_at {self.phase=Phase::NeedsCapture;return Err("Preview expired".into())}
        if req.request_id<=t.request_id||req.preview_request_id!=t.request_id||
            req.capture_id!=t.capture_id||req.position!=t.position||req.expected_old!=t.old||req.expected_new!=t.new||
            req.token!=p.token||req.session!=t.session {return Err("Apply does not match exact owner preview".into())}
        let mut ticket=t.clone();ticket.request_id=req.request_id;
        self.phase=Phase::Applying(ticket.clone());self.capture=None;Ok(ticket)
    }
    /// Only the actual backend response can complete a transaction. A nominal
    /// success missing exact readback/relock becomes indeterminate. No retry.
    pub fn finish_apply(&mut self,ticket:&Ticket,actual:&Value)->Result<BoundReply,String> {
        if !matches!(&self.phase,Phase::Applying(t) if t==ticket)||
            self.session.as_ref()!=Some(&ticket.session) {return Err("Apply interrupted; outcome unknown".into())}
        self.phase=Phase::NeedsCapture;
        let result=if bare_reject(actual)||unknown_receipt(actual)||consistent_apply(ticket,actual) {actual.clone()} else {
            json!({"ok":false,"error":"Malformed or indeterminate apply result; reconnect and verify",
                "write_attempted":null,"persistence":"indeterminate","lock_verified":null})
        };
        Ok(envelope(ticket,result))
    }
}
fn error_text(s:&str)->bool {!s.trim().is_empty()&&s.len()<=4096}
fn bare_reject(value:&Value)->bool {
    serde_json::from_value::<BareReject>(value.clone()).is_ok_and(|r|!r.ok&&!r.write_attempted&&error_text(&r.error))
}
fn unknown_receipt(value:&Value)->bool {
    serde_json::from_value::<UnknownReceipt>(value.clone()).is_ok_and(|r|!r.ok&&error_text(&r.error)&&
        r.write_attempted.is_null()&&r.lock_verified.is_null()&&r.persistence==Persistence::Indeterminate)
}
fn exact_action(value:&Value)->bool {
    serde_json::from_value::<KeyAction>(value.clone()).ok()
        .and_then(|a|serde_json::to_value(a).ok()).as_ref()==Some(value)
}
fn consistent_apply(t:&Ticket,value:&Value)->bool {
    let Ok(r)=serde_json::from_value::<ApplyReceipt>(value.clone()) else{return false};
    if r.stage!="apply"||r.position!=t.position||r.old_action!=t.old||r.new_action!=t.new {return false}
    if r.ok {
        return r.write_attempted&&r.lock_verified&&r.persistence==Persistence::AcknowledgedAndReadBack&&
            r.readback_action==t.new&&r.error.is_null()
    }
    if !r.error.as_str().is_some_and(error_text) {return false}
    if !r.write_attempted {
        return r.persistence==Persistence::NotAttempted&&r.readback_action.is_null()
    }
    match r.persistence {
        Persistence::Indeterminate=>r.readback_action.is_null()||exact_action(&r.readback_action),
        // Real backend acknowledged exact write/readback, but relock failed.
        Persistence::AcknowledgedAndReadBack=>!r.lock_verified&&r.readback_action==t.new,
        Persistence::NotAttempted=>false,
    }
}
fn envelope(t:&Ticket,result:Value)->BoundReply {
    BoundReply{session:t.session.clone(),capture_id:t.capture_id,request_id:t.request_id,result}
}
