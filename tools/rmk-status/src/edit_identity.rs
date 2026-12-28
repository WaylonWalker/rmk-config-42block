//! Offline owner-side envelope model. Not linked to the binary or socket parser.
//! The real broker must supply trusted OS/device evidence and retain its existing
//! edit.rs physical guards, typed allowlist, one setter, readback and relock.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Read};

const VID:u16=0x4c4b;
const PID:u16=0x4643;
const TTL_MS:u64=60_000;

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
    fn valid(&self)->bool {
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
enum Phase {Ready,Previewing(Ticket),Pending(Pending),Applying(Ticket),NeedsCapture}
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
    pub fn revoke(&mut self) {self.session=None;self.capture=None;self.phase=Phase::NeedsCapture;}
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
        if !self.capability()||matches!(self.phase,Phase::Applying(_)|Phase::Previewing(_)) {
            return Err("Owner not ready for fresh capture".into())
        }
        if !locked||unlocking||keys.is_empty()||keys.len()>8192 {
            self.capture=None;self.phase=Phase::NeedsCapture;
            return Err("Fresh locked physical capture required".into())
        }
        let id=self.next_capture;self.next_capture=id.checked_add(1).ok_or("Capture counter exhausted")?;
        self.capture=Some(Capture{id,keys});self.phase=Phase::Ready;Ok(id)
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
        let expected_shape=json!({"Single":{"Key":{"Hid":&req.candidate_name}}});
        let new=allowed_new.filter(|v|v!=old&&v==&expected_shape).ok_or("Unsupported, mismatched or unchanged action")?;
        let ticket=Ticket{session:req.session.clone(),capture_id:c.id,request_id:req.request_id,position:req.position,
            old:old.clone(),new,started_at:now_ms};
        self.phase=Phase::Previewing(ticket.clone());Ok(ticket)
    }
    /// The real edit::make_preview result must still agree with captured old
    /// action and allowed new action (guard was re-read on the actual driver).
    /// The server stores that function's opaque token; no second implementation.
    pub fn finish_preview(&mut self,ticket:&Ticket,reply:&Value,now_ms:u64)->Result<Value,String> {
        if !matches!(&self.phase,Phase::Previewing(t) if t==ticket)||
            self.session.as_ref()!=Some(&ticket.session) {return Err("Preview interrupted".into())}
        // Failure must leave no confirmable state.
        self.phase=Phase::NeedsCapture;
        if reply.get("ok")==Some(&json!(false))&&reply.get("write_attempted")==Some(&json!(false)) {
            return Ok(envelope(ticket,reply.clone()))
        }
        if reply.get("ok")!=Some(&json!(true))||reply.get("stage")!=Some(&json!("preview"))||
            reply.get("write_attempted")!=Some(&json!(false))||!matches_receipt(ticket,reply) {
            return Err("Malformed or changed backend preview".into())
        }
        let token=reply.get("token").and_then(Value::as_str).filter(|s|!s.is_empty()&&s.len()<=64&&
            s.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-')).ok_or("Invalid backend token")?;
        let ttl=reply.get("expires_in_seconds").and_then(Value::as_u64).and_then(|v|v.checked_mul(1000))
            .filter(|&v|v>0&&v<=TTL_MS).ok_or("Invalid preview expiry")?;
        let expires_at=ticket.started_at.checked_add(ttl).ok_or("Preview clock overflow")?;
        if now_ms<ticket.started_at||now_ms>=expires_at {return Err("Backend preview arrived stale".into())}
        self.phase=Phase::Pending(Pending{ticket:ticket.clone(),token:token.into(),expires_at});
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
        if req.request_id==0||req.request_id==t.request_id||req.preview_request_id!=t.request_id||
            req.capture_id!=t.capture_id||req.position!=t.position||req.expected_old!=t.old||req.expected_new!=t.new||
            req.token!=p.token||req.session!=t.session {return Err("Apply does not match exact owner preview".into())}
        let mut ticket=t.clone();ticket.request_id=req.request_id;
        self.phase=Phase::Applying(ticket.clone());self.capture=None;Ok(ticket)
    }
    /// Only the actual backend response can complete a transaction. A nominal
    /// success missing exact readback/relock becomes indeterminate. No retry.
    pub fn finish_apply(&mut self,ticket:&Ticket,actual:&Value)->Result<Value,String> {
        if !matches!(&self.phase,Phase::Applying(t) if t==ticket)||
            self.session.as_ref()!=Some(&ticket.session) {return Err("Apply interrupted; outcome unknown".into())}
        self.phase=Phase::NeedsCapture;
        let complete=actual.get("ok")==Some(&json!(true))&&actual.get("stage")==Some(&json!("apply"))&&
            matches_receipt(ticket,actual)&&actual.get("write_attempted")==Some(&json!(true))&&
            actual.get("readback_action")==Some(&ticket.new)&&actual.get("lock_verified")==Some(&json!(true))&&
            actual.get("persistence")==Some(&json!("acknowledged_and_read_back"))&&actual.get("error")==Some(&Value::Null);
        let rejected=actual.get("ok")==Some(&json!(false))&&actual.get("error").and_then(Value::as_str).is_some();
        let result=if complete||rejected {actual.clone()} else {
            json!({"ok":false,"error":"Malformed or indeterminate apply result; reconnect and verify",
                "write_attempted":null,"persistence":"indeterminate","lock_verified":null})
        };
        Ok(envelope(ticket,result))
    }
}
fn matches_receipt(t:&Ticket,reply:&Value)->bool {
    reply.get("position").and_then(|v|serde_json::from_value::<Position>(v.clone()).ok())==Some(t.position)&&
        reply.get("old_action")==Some(&t.old)&&reply.get("new_action")==Some(&t.new)
}
fn envelope(t:&Ticket,result:Value)->Value {
    json!({"session":&t.session,"capture_id":t.capture_id,"request_id":t.request_id,"result":result})
}
