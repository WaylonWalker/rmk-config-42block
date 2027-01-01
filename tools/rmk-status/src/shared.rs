//! Opt-in local shared session, read-only unless owner explicitly enables guarded edits. Exactly one owner opens the
//! chosen USB/BLE link. Clients only send a small fixed vocabulary over AF_UNIX.
use super::*;
pub(super) mod bound;
use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc,atomic::{AtomicBool,Ordering}},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{Semaphore, OwnedSemaphorePermit, mpsc, oneshot, watch},
};

const IO_TIMEOUT: Duration = Duration::from_secs(3);
const LAYOUT_REPLY_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_RESPONSE: u64 = 4 * 1024 * 1024;
const MAX_PEERS: usize = 16;
const EDIT_REPLY_TIMEOUT:Duration=Duration::from_secs(90);
#[derive(Clone,Copy)]
enum PlanMode { Ordinary,ExistingLayer }
enum OwnerRequest {
    Layout(oneshot::Sender<Value>),
    Behaviors(oneshot::Sender<Value>,OwnedSemaphorePermit),
    Plan(edit::Position,rynk::rmk_types::action::KeyAction,rynk::rmk_types::action::KeyAction,PlanMode,oneshot::Sender<Value>),
    Preview(edit::Position,rynk::rmk_types::action::KeyAction,oneshot::Sender<Value>),
    Apply(String,oneshot::Sender<Value>),
    Bound(edit_identity::WireRequest,u32,oneshot::Sender<Value>),
    BehaviorBound(behavior_wire::WireRequest,u32,oneshot::Sender<Value>),
    #[cfg(feature="profile-switch-lab")]
    ProfileControl(profile_control::Command,oneshot::Sender<Value>),
}
impl OwnerRequest {
    fn disconnected(self,device:Option<String>,reason:String) {
        match self {
            Self::Layout(reply)=>{let _=reply.send(layout_error(device,reason));},
            Self::Behaviors(reply,_permit)=>{let _=reply.send(behavior_inspection::unavailable("Selected owner disconnected"));},
            Self::Plan(_,_,_,_,reply)=>{let _=reply.send(edit::plan_rejected("OWNER_UNAVAILABLE"));},
            Self::Preview(_,_,reply)|Self::Apply(_,reply)=>{let _=reply.send(edit::rejected(reason));}
            Self::Bound(req,_,reply)=>{let _=reply.send(match req.request{edit_identity::Request::Apply(_)=>interrupted_edit(),_=>edit::rejected(reason)});}
            Self::BehaviorBound(req,_,reply)=>{let _=reply.send(if req.request.is_apply(){interrupted_edit()}else{edit::rejected(reason)});}
            #[cfg(feature="profile-switch-lab")]
            Self::ProfileControl(cmd,reply)=>{let _=reply.send(if cmd.committing(){profile_control::interrupted()}else{profile_control::refused("Exact owner session unavailable")});}
        }
    }
}
fn interrupted_edit()->Value {
    json!({"ok":false,"error":"Apply interrupted; write state is unknown. Reconnect and inspect the key before any retry.",
        "write_attempted":null,"persistence":"indeterminate","lock_verified":null})
}
fn parse_socket_edit(command:&str,reply:oneshot::Sender<Value>)->Result<OwnerRequest,String> {
    let fields:Vec<_>=command.split_whitespace().collect();
    match fields.as_slice() {
        ["edit-preview",l,r,c,name]=>{
            let num=|s:&str|s.parse::<u8>().map_err(|_|"Invalid key coordinate".to_string());
            let p=edit::Position{layer:num(l)?,row:num(r)?,col:num(c)?};
            let new=edit::replacement(name).ok_or("Replacement is not an allowed ordinary HID key")?;
            Ok(OwnerRequest::Preview(p,new,reply))
        }
        ["edit-apply",token] if !token.is_empty()&&token.len()<=64&&token.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-')=>
            Ok(OwnerRequest::Apply((*token).into(),reply)),
        _=>Err("Invalid guarded edit command".into())
    }
}

fn parse_socket_plan(command:&str,reply:oneshot::Sender<Value>)->Result<OwnerRequest,()> {
    let fields:Vec<_>=command.split_whitespace().collect();
    match fields.as_slice() {
        ["plan-key",l,r,c,expected,name]=>{
            let num=|s:&str|s.parse::<u8>().map_err(|_|());
            let p=edit::Position{layer:num(l)?,row:num(r)?,col:num(c)?};
            let old=edit::replacement(expected).ok_or(())?;
            let new=edit::replacement(name).ok_or(())?;
            Ok(OwnerRequest::Plan(p,old,new,PlanMode::Ordinary,reply))
        },
        ["plan-layer-key",l,r,c,expected,name]=>{
            let num=|s:&str|s.parse::<u8>().map_err(|_|());
            let p=edit::Position{layer:num(l)?,row:num(r)?,col:num(c)?};
            let old=edit::layer_plan_action(expected,true).ok_or(())?;
            let new=edit::layer_plan_action(name,false).ok_or(())?;
            Ok(OwnerRequest::Plan(p,old,new,PlanMode::ExistingLayer,reply))
        },
        _=>Err(())
    }
}
struct ActiveEdit<'a>(&'a AtomicBool);
impl<'a> ActiveEdit<'a> {
    fn acquire(flag:&'a AtomicBool)->Option<Self> {
        flag.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).ok().map(|_|Self(flag))
    }
}
impl Drop for ActiveEdit<'_> {fn drop(&mut self){self.0.store(false,Ordering::Release);}}

fn safe_path_in(runtime: &Path, path: &Path, create: bool) -> Result<u32,String> {
    // Linux-only application: /proc/self is owned by this process's UID.
    let uid=fs::metadata("/proc/self").map_err(|e|e.to_string())?.uid();
    let meta=fs::symlink_metadata(runtime).map_err(|e|format!("XDG_RUNTIME_DIR: {e}"))?;
    if !runtime.is_absolute() || !meta.is_dir() || meta.uid()!=uid || meta.mode() & 0o077 != 0 {
        return Err("XDG_RUNTIME_DIR must be an absolute private directory owned by this user".into());
    }
    let dir=runtime.join("tmk-rmk");
    if path.parent()!=Some(dir.as_path()) || path.file_name().is_none() {
        return Err(format!("Socket must be directly inside {}",dir.display()));
    }
    if create {
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => {},
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists => {},
            Err(e) => return Err(format!("Create socket directory: {e}")),
        }
    }
    let meta=fs::symlink_metadata(&dir).map_err(|e|format!("Socket directory: {e}"))?;
    if !meta.is_dir() || meta.uid()!=uid || meta.mode() & 0o077 != 0 {
        return Err("Socket directory must be private, owner-owned, and not a symlink".into());
    }
    Ok(uid)
}

fn safe_path(path: &Path, create:bool) -> Result<u32,String> {
    let runtime=std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    safe_path_in(Path::new(&runtime),path,create)
}

struct SocketGuard { path:PathBuf, dev:u64, ino:u64 }
impl Drop for SocketGuard {
    fn drop(&mut self) {
        // Remove only this listener's original socket, never another file.
        if let Ok(meta)=fs::symlink_metadata(&self.path) {
            if meta.file_type().is_socket() && meta.dev()==self.dev && meta.ino()==self.ino {
                let _=fs::remove_file(&self.path);
            }
        }
    }
}

fn bind(path: &Path) -> Result<(UnixListener,SocketGuard),String> {
    // Never unlink stale/foreign paths automatically.
    let listener=UnixListener::bind(path).map_err(|e|format!("Bind socket {}: {e}; inspect any existing owner/socket before restarting",path.display()))?;
    let meta=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    let guard=SocketGuard{path:path.to_owned(),dev:meta.dev(),ino:meta.ino()};
    fs::set_permissions(path,fs::Permissions::from_mode(0o600)).map_err(|e|e.to_string())?;
    Ok((listener,guard))
}

pub(super) struct EphemeralLease(#[allow(dead_code)] UnixListener, #[allow(dead_code)] SocketGuard);
pub(super) fn ephemeral_lease(name:&str)->Result<EphemeralLease,String>{
    let runtime=std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    ephemeral_lease_at(Path::new(&runtime),name)
}
fn ephemeral_lease_at(runtime:&Path,name:&str)->Result<EphemeralLease,String>{
    if !name.starts_with("enrolled-")||name.contains('/')||!name.ends_with(".sock"){return Err("Invalid owner lease".into())}
    let path=runtime.join("tmk-rmk").join(name);
    safe_path_in(runtime,&path,true)?;
    let (listener,guard)=bind(&path).map_err(|_|"This keyboard is already in use or its owner lease needs attention. Disconnect its owner or refresh boards.".to_owned())?;
    Ok(EphemeralLease(listener,guard))
}
fn layout_error(device:Option<String>,reason:String)->Value {
    json!({"connected":false,"device":device,"transport":null,"error":reason,
        "layout":null,"keymap":null,"lock":null,"device_info":null,"capabilities":null})
}
fn encoded(status:&Status, for_waybar:bool)->Value {
    if for_waybar { waybar(status) } else { serde_json::to_value(status).expect("status serializes") }
}
fn publish(state:&watch::Sender<Status>, next:Status) {
    state.send_if_modified(|old| {
        if *old==next { false } else { *old=next; true }
    });
}
async fn write_json(stream:&mut UnixStream,value:Value)->Result<(),String> {
    let mut data=serde_json::to_vec(&value).map_err(|e|e.to_string())?;
    data.push(b'\n');
    if data.len() as u64>MAX_RESPONSE { return Err("Response exceeds size limit".into()) }
    tokio::time::timeout(IO_TIMEOUT,stream.write_all(&data)).await
        .map_err(|_| "Socket client write timed out".to_string())?
        .map_err(|e|e.to_string())
}

async fn read_request(stream:&mut UnixStream)->Result<String,String> {
    // Read exactly one bounded ASCII command, terminated by newline.
    tokio::time::timeout(IO_TIMEOUT,async {
        let mut line=Vec::with_capacity(32);
        let limit=if cfg!(feature="profile-switch-lab"){512}else{160};
        for _ in 0..limit {
            let byte=stream.read_u8().await.map_err(|e|e.to_string())?;
            if byte==b'\n' {
                return String::from_utf8(line).map_err(|_|"Invalid request".to_string())
            }
            line.push(byte);
            if line.len()>=160&&(!cfg!(feature="profile-switch-lab")||!line.starts_with(b"profile-control ")){return Err("Request exceeds size limit".into())}
        }
        Err("Request exceeds size limit".into())
    }).await.map_err(|_|"Socket request timed out".to_string())?
}

#[cfg(test)]
async fn serve_peer(stream:UnixStream,state:watch::Receiver<Status>,layouts:mpsc::Sender<OwnerRequest>,stop:mpsc::Sender<()>,allow_edits:bool,editing:Arc<AtomicBool>)->Result<(),String>{
    serve_peer_with_behavior_gate(stream,state,layouts,stop,allow_edits,editing,Arc::new(Semaphore::new(1))).await
}
async fn serve_peer_with_behavior_gate(stream:UnixStream,state:watch::Receiver<Status>,
    layouts:mpsc::Sender<OwnerRequest>,stop:mpsc::Sender<()>,allow_edits:bool,editing:Arc<AtomicBool>,behavior_reads:Arc<Semaphore>)->Result<(),String>{
    serve_peer_with_controls(stream,state,layouts,stop,allow_edits,false,editing,behavior_reads).await
}
async fn serve_peer_with_controls(mut stream:UnixStream, state:watch::Receiver<Status>,
    layouts:mpsc::Sender<OwnerRequest>, stop:mpsc::Sender<()>, allow_edits:bool,allow_profile:bool,editing:Arc<AtomicBool>,behavior_reads:Arc<Semaphore>) -> Result<(),String> {
    let command=read_request(&mut stream).await?;
    serve_peer_command_with_profile(stream,state,layouts,stop,allow_edits,allow_profile,editing,behavior_reads,command).await
}
async fn serve_peer_command(stream:UnixStream,state:watch::Receiver<Status>,
    layouts:mpsc::Sender<OwnerRequest>,stop:mpsc::Sender<()>,allow_edits:bool,editing:Arc<AtomicBool>,behavior_reads:Arc<Semaphore>,command:String)->Result<(),String>{
    serve_peer_command_with_profile(stream,state,layouts,stop,allow_edits,false,editing,behavior_reads,command).await
}
async fn serve_peer_command_with_profile(mut stream:UnixStream,mut state:watch::Receiver<Status>,
    layouts:mpsc::Sender<OwnerRequest>, stop:mpsc::Sender<()>, allow_edits:bool,allow_profile:bool,editing:Arc<AtomicBool>,behavior_reads:Arc<Semaphore>,command:String)->Result<(),String>{
    #[cfg(not(feature="profile-switch-lab"))]let _=allow_profile;
    match command.as_str() {
        "status"|"waybar" => {
            let value=encoded(&state.borrow(),command=="waybar");
            write_json(&mut stream,value).await
        }
        "watch"|"watch-waybar"|"watch-waybar-profile" => {
            let wb=command=="watch-waybar";
            loop {
                // Local profile helper verifies the complete read-only status
                // identity before forwarding only the existing Waybar output.
                let value=if command=="watch-waybar-profile"{
                    let status=state.borrow_and_update();
                    json!({"status":&*status,"waybar":waybar(&status)})
                }else{encoded(&state.borrow_and_update(),wb)};
                write_json(&mut stream,value).await?;
                let mut byte=[0u8;1];
                tokio::select! {
                    changed=state.changed()=>if changed.is_err(){return Ok(())},
                    // Detect a disconnected or misbehaving subscriber even if the status is idle.
                    _=stream.read(&mut byte)=>return Ok(())
                }
            }
        }
        "behaviors" => {
            let snapshot=state.borrow().clone();
            let answer=if !snapshot.connected||snapshot.owner_identity.is_none()||snapshot.session_generation.is_none()||editing.load(Ordering::Acquire){
                behavior_inspection::unavailable("An exact connected owner and idle editor are required")
            }else if let Ok(permit)=behavior_reads.try_acquire_owned(){
                let (tx,rx)=oneshot::channel();
                if layouts.try_send(OwnerRequest::Behaviors(tx,permit)).is_err(){behavior_inspection::unavailable("The selected owner is busy")}
                else{
                    let mut byte=[0u8;1];
                    tokio::select!{
                        r=tokio::time::timeout(LAYOUT_REPLY_TIMEOUT,rx)=>match r{Ok(Ok(v))=>v,_=>behavior_inspection::unavailable("Behavior read interrupted")},
                        _=stream.read(&mut byte)=>return Ok(())
                    }
                }
            }else{behavior_inspection::unavailable("Behavior read already in progress")};
            write_json(&mut stream,answer).await
        }
        "layout" => {
            let snapshot=state.borrow().clone();
            let answer=if !snapshot.connected {
                layout_error(snapshot.device,snapshot.error.unwrap_or_else(||"Keyboard disconnected".into()))
            } else {
                let (tx,rx)=oneshot::channel();
                if layouts.try_send(OwnerRequest::Layout(tx)).is_err() {
                    layout_error(snapshot.device,"Layout request queue is busy".into())
                } else {
                    match tokio::time::timeout(LAYOUT_REPLY_TIMEOUT,rx).await {
                        Ok(Ok(v))=>v,
                        _=>layout_error(snapshot.device,"Shared layout request interrupted or timed out".into())
                    }
                }
            };
            write_json(&mut stream,answer).await
        }

        #[cfg(feature="profile-switch-lab")]
        command if command.starts_with("profile-control ")=>{
            if !allow_profile||allow_edits{
                return write_json(&mut stream,profile_control::refused("Existing owner has not explicitly enabled bonded profile control")).await
            }
            let Ok(req)=profile_control::parse(&command["profile-control ".len()..]) else{return write_json(&mut stream,profile_control::refused("Invalid profile control request")).await};
            let exact={let snapshot=state.borrow();req.matches_status(&snapshot)};
            if !exact||editing.load(Ordering::Acquire){
                return write_json(&mut stream,profile_control::refused("Exact selected owner session not verified or busy")).await
            }
            let committing=req.committing();let(tx,rx)=oneshot::channel();
            if layouts.try_send(OwnerRequest::ProfileControl(req,tx)).is_err(){
                return write_json(&mut stream,profile_control::refused("Owner request queue busy")).await
            }
            let mut byte=[0u8;1];
            let answer=tokio::select!{
                result=tokio::time::timeout(LAYOUT_REPLY_TIMEOUT,rx)=>match result{
                    Ok(Ok(v))=>v,
                    _ if committing=>profile_control::interrupted(),
                    _=>profile_control::refused("Profile preview interrupted")
                },
                _=stream.read(&mut byte)=>return Ok(())
            };
            write_json(&mut stream,answer).await
        },
        command if command.starts_with("plan-key ")||command.starts_with("plan-layer-key ")=>{
            let snapshot=state.borrow().clone();
            // Agent eligibility checking is restricted to the already
            // enrolled read-only USB owner; never the bound/edit owner.
            if !snapshot.connected||allow_edits||snapshot.edit_session.is_some()||
                snapshot.transport!=Some("usb")||snapshot.owner_identity.is_none(){
                return write_json(&mut stream,edit::plan_rejected("ENROLLED_USB_OWNER_REQUIRED")).await
            }
            let (tx,rx)=oneshot::channel();
            let req=match parse_socket_plan(command,tx) {
                Ok(req)=>req,Err(())=>return write_json(&mut stream,edit::plan_rejected("INVALID_REQUEST")).await
            };
            if layouts.try_send(req).is_err(){
                return write_json(&mut stream,edit::plan_rejected("OWNER_BUSY")).await
            }
            let mut byte=[0u8;1];
            let answer=tokio::select!{
                result=tokio::time::timeout(LAYOUT_REPLY_TIMEOUT,rx)=>match result {
                    Ok(Ok(v))=>v,_=>edit::plan_rejected("OWNER_UNAVAILABLE")
                },
                _=stream.read(&mut byte)=>return Ok(())
            };
            write_json(&mut stream,answer).await
        }
        "stop" => {
            if editing.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).is_err() {
                return write_json(&mut stream,json!({"stopped":false,"error":"Guarded edit in progress or owner already stopping; wait for readback/relock"})).await
            }
            // Reserve the same activity gate before awaiting the response; a
            // pending apply cannot begin while stop is being acknowledged.
            if let Err(e)=write_json(&mut stream,json!({"stopped":true})).await {
                editing.store(false,Ordering::Release);return Err(e)
            }
            let _=stop.try_send(());
            Ok(())
        }
        command if command.starts_with("edit-preview ")||command.starts_with("edit-apply ")=>{
            if !allow_edits {return write_json(&mut stream,edit::rejected("Owner is read-only; guarded editing is not enabled")).await}
            let snapshot=state.borrow().clone();
            if !snapshot.connected {return write_json(&mut stream,edit::rejected("Keyboard disconnected")).await}
            let apply=command.starts_with("edit-apply ");
            let (tx,rx)=oneshot::channel();
            let req=match parse_socket_edit(command,tx){Ok(req)=>req,Err(e)=>return write_json(&mut stream,edit::rejected(e)).await};
            if layouts.try_send(req).is_err() {return write_json(&mut stream,edit::rejected("Owner request queue is busy")).await}
            let mut byte=[0u8;1];
            // If the client closes during physical presence, dropping rx
            // cancels before set_key. After set_key starts, owner finishes
            // readback/relock independently of the client.
            let answer=tokio::select! {
                result=tokio::time::timeout(EDIT_REPLY_TIMEOUT,rx)=>match result {
                    Ok(Ok(v))=>v,
                    _ if apply=>interrupted_edit(),
                    _=>edit::rejected("Preview interrupted or timed out"),
                },
                _=stream.read(&mut byte)=>return Ok(())
            };
            write_json(&mut stream,answer).await
        }
        _=>write_json(&mut stream,json!({"error":"Unsupported read-only socket command"})).await
    }
}

async fn accept_loop(listener:UnixListener, uid:u32, state:watch::Receiver<Status>,
    layouts:mpsc::Sender<OwnerRequest>, stop:mpsc::Sender<()>, allow_edits:bool,allow_profile:bool,editing:Arc<AtomicBool>) -> Result<(),String> {
    let permits=Arc::new(Semaphore::new(MAX_PEERS));
    let behavior_reads=Arc::new(Semaphore::new(1));
    loop {
        let (stream,_)=listener.accept().await.map_err(|e|e.to_string())?;
        if stream.peer_cred().map(|cred|cred.uid()!=uid).unwrap_or(true) { continue }
        let Ok(permit)=permits.clone().try_acquire_owned() else { continue };
        let (state,layouts,stop,editing)=(state.clone(),layouts.clone(),stop.clone(),editing.clone());
        let behavior_reads=behavior_reads.clone();
        tokio::spawn(async move {
            let _permit=permit;
            let _=serve_peer_with_controls(stream,state,layouts,stop,allow_edits,allow_profile,editing,behavior_reads).await;
        });
    }
}

// Same upstream Rynk driver, discovery and refresh helpers as direct mode.
// While a layout is read, the driver keeps pumping protocol traffic, and the
// single consumer resumes status topics immediately afterwards.
async fn during_topics<F:Future>(client:&Client,labels:&[String],state:&watch::Sender<Status>,status:&mut Status,work:F)->F::Output {
    tokio::pin!(work);
    loop {
        tokio::select! {
            result=&mut work=>return result,
            topic=client.next_topic()=>{status.topic(topic,labels);publish(state,status.clone());}
        }
    }
}
async fn broker_session<D:RynkDevice>(device:D,transport:&'static str,labels:&[String],
    state:&watch::Sender<Status>, layouts:&mut mpsc::Receiver<OwnerRequest>,allow_edits:bool,allow_profile:bool,editing:&AtomicBool,
    enrollment:Option<&follow::Enrollment>,generation:u64,usb_retry_at:tokio::time::Instant)->Result<(),String> {
    let label=device.label();
    let (client,mut driver)=tokio::time::timeout(HANDSHAKE_TIMEOUT,device.connect()).await
        .map_err(|_|format!("{label}: Rynk handshake timed out"))?
        .map_err(|e|format!("{label}: {e}"))?;
    let work=async {
        let info=required(client.get_device_info()).await?;
        if let Some(e)=enrollment {e.verify(info.product_name.as_str(),info.serial_number.as_str())?;}
        // Do not publish before exact protocol identity verification.
        let mut status=Status{connected:true,device:Some(info.product_name.to_string()),
            transport:Some(transport),owner_identity:enrollment.map(|e|e.serial.clone()),
            session_generation:enrollment.map(|_|generation),..Status::default()};
        refresh(&client,&mut status,labels).await?;
        publish(state,status.clone());
        let mut tick=tokio::time::interval(RESYNC);
        tick.tick().await;
        let mut pending=None;
        #[cfg(feature="profile-switch-lab")]let mut profile=profile_control::Control::default();
        #[cfg(not(feature="profile-switch-lab"))]let _=allow_profile;
        let mut prefer=tokio::time::interval(RETRY);
        prefer.tick().await;
        loop {
            tokio::select! {
                topic=client.next_topic()=>{status.topic(topic,labels);publish(state,status.clone());},
                _=tick.tick()=>{refresh_live(&client, &mut status, labels, |status| publish(state, status.clone())).await?;},
                _=prefer.tick(), if transport=="ble" && enrollment.is_some() && tokio::time::Instant::now()>=usb_retry_at=>{
                    // Only inert descriptor discovery while BLE is owned; drop
                    // the BLE session before opening the preferred USB link.
                    match follow::usb(enrollment.expect("guarded enrollment")).await {
                        Ok(Some(_))=>return Ok(()),
                        Ok(None)=>{status.error=None;publish(state,status.clone());},
                        Err(e)=>{status.error=Some(format!("Staying on verified BLE: {e}"));publish(state,status.clone());}
                    }
                },
                req=layouts.recv()=>{
                    match req {
                        Some(OwnerRequest::Layout(reply))=>if !reply.is_closed() {
                            let name=status.device.clone();
                            let mut answer=during_topics(&client,labels,state,&mut status,inspect_layout(&client,transport,labels,enrollment)).await
                                .unwrap_or_else(|e|layout_error(name,e));
                            if let Some(e)=enrollment {
                                answer["owner_identity"]=json!(e.serial);
                                answer["session_generation"]=json!(generation);
                            }
                            let _=reply.send(answer);
                        },

                        Some(OwnerRequest::Behaviors(reply,_permit))=>{
                            if reply.is_closed(){continue}
                            if enrollment.is_none()||editing.load(Ordering::Acquire){let _=reply.send(behavior_inspection::unavailable("An exact enrolled owner and idle editor are required"));continue}
                            let snapshot=status.clone();
                            let answer=during_topics(&client,labels,state,&mut status,behavior_inspection::inspect(&client,&snapshot,||reply.is_closed())).await;
                            let _=reply.send(answer);
                        },
                        Some(OwnerRequest::Plan(p,old,new,mode,reply))=>{
                            if reply.is_closed(){continue}
                            let Some(e)=enrollment.filter(|_|!allow_edits&&transport=="usb") else {
                                let _=reply.send(edit::plan_rejected("ENROLLED_USB_OWNER_REQUIRED"));continue
                            };
                            let work=async{
                                let first=required(client.get_device_info()).await?;
                                e.verify(first.product_name.as_str(),first.serial_number.as_str())?;
                                if first.vendor_id!=0x4c4b||first.product_id!=0x4643{
                                    return Err("Unexpected guarded firmware identity".to_owned())
                                }
                                let mut result=match mode {
                                    PlanMode::Ordinary=>edit::read_only_plan(&client,p,old,new).await,
                                    PlanMode::ExistingLayer=>edit::read_only_layer_plan(&client,p,old,new).await,
                                };
                                let after=required(client.get_device_info()).await?;
                                e.verify(after.product_name.as_str(),after.serial_number.as_str())?;
                                if after.vendor_id!=0x4c4b||after.product_id!=0x4643{
                                    return Err("Unexpected guarded firmware identity".to_owned())
                                }
                                result["device"]=json!(&e.product);result["owner_identity"]=json!(&e.serial);
                                result["session_generation"]=json!(generation);result["transport"]=json!(transport);
                                Ok::<Value,String>(result)
                            };
                            let answer=during_topics(&client,labels,state,&mut status,work).await
                                .unwrap_or_else(|_|edit::plan_rejected("IDENTITY_OR_LINK_UNVERIFIED"));
                            let _=reply.send(answer);
                        },
                        Some(OwnerRequest::Preview(p,new,reply))=>{
                            pending=None;
                            if !allow_edits {let _=reply.send(edit::rejected("Owner is read-only"));continue}
                            if reply.is_closed(){continue}
                            let preview=during_topics(&client,labels,state,&mut status,edit::make_preview(&client,p,new)).await;
                            let answer=match preview {
                                Ok((p,mut value))=>{
                                    value["device"]=json!(status.device);
                                    value["transport"]=json!(transport);
                                    if !reply.is_closed(){pending=Some(p)}
                                    value
                                },
                                Err(e)=>edit::rejected(e)
                            };
                            let _=reply.send(answer);
                        },
                        Some(OwnerRequest::Apply(token,reply))=>{
                            if !allow_edits {let _=reply.send(edit::rejected("Owner is read-only"));continue}
                            if reply.is_closed(){continue}
                            let p=match edit::take_preview(&mut pending,&token){
                                Ok(p)=>p,Err(e)=>{let _=reply.send(edit::rejected(e));continue}
                            };
                            let Some(_active)=ActiveEdit::acquire(editing) else {
                                let _=reply.send(edit::rejected("Owner is stopping or an edit is already active"));continue
                            };
                            let result=during_topics(&client,labels,state,&mut status,edit::apply_preview(&client,p,||reply.is_closed())).await;
                            let reconnect=result.reconnect;
                            let mut value=result.reply;value["device"]=json!(status.device);value["transport"]=json!(transport);
                            let _=reply.send(value);
                            if reconnect{return Err("Edit relock not verified; restarting session".into())}
                        },
                        #[cfg(feature="profile-switch-lab")]
                        Some(OwnerRequest::ProfileControl(req,reply))=>{
                            let Some(e)=enrollment.filter(|_|allow_profile&&!allow_edits)else{
                                let _=reply.send(profile_control::refused("Explicit enrolled profile authority unavailable"));continue
                            };
                            if !req.matches_status(&status)||reply.is_closed(){profile.clear();let _=reply.send(profile_control::refused("Exact owner session changed or request cancelled"));continue}
                            let _active=if req.committing(){
                                match ActiveEdit::acquire(editing){Some(g)=>Some(g),None=>{profile.clear();let _=reply.send(profile_control::refused("Owner is stopping or another action is active"));continue}}
                            }else{None};
                            let link=profile_control::ClientLink{client:&client,enrollment:e,generation,transport:if transport=="usb"{profile_control::TransportLink::Usb}else{profile_control::TransportLink::Ble}};
                            let answer=during_topics(&client,labels,state,&mut status,profile.process(&link,req,||reply.is_closed())).await;
                            let refresh_after_receipt=answer["status"]=="verified"&&transport=="usb";
                            // If the preview/receipt client disconnected before receiving it,
                            // do not retain any unseen authority in this owner session.
                            if reply.send(answer).is_err(){profile.clear();}
                            drop(_active);
                            if refresh_after_receipt{
                                // Existing read-only refresh preserves newer topics that arrive
                                // during the read; never publish an optimistic selected slot.
                                let _=refresh_live(&client,&mut status,labels,|s|publish(state,s.clone())).await;
                            }
                        },
                        Some(OwnerRequest::Bound(_,_,reply)|OwnerRequest::BehaviorBound(_,_,reply))=>{let _=reply.send(edit::rejected("Bound edits require a manual bound owner"));},
                        None=>return Ok(())
                    }
                }
            }
        }
    };
    tokio::select! {
        err=driver.run(&client)=>Err(format!("{label}: {err}")),
        result=work=>result
    }
}

async fn owner_loop(opt:&Options,state:watch::Sender<Status>,mut layouts:mpsc::Receiver<OwnerRequest>,editing:Arc<AtomicBool>) {
    let labels=layer_names();
    let mut generation=0u64;
    let mut usb_retry_at=tokio::time::Instant::now();
    loop {
        let chosen=if let Some(e)=&opt.follow {
            follow::discover(e,tokio::time::Instant::now()>=usb_retry_at).await
        } else {discover_one(opt).await};
        generation=generation.wrapping_add(1);
        let result=match chosen {
            Ok(Some(Device::Usb(d)))=>{
                let result=broker_session(d,"usb",&labels,&state,&mut layouts,opt.allow_key_edits,opt.profile_switch_enabled(),&editing,opt.follow.as_ref(),generation,usb_retry_at).await;
                // A blocked or unplugged USB link must not cause repeated
                // BLE→USB interruptions. Give the verified BLE link a short
                // preference cooldown before trying USB again.
                if opt.follow.is_some() && result.is_err() {usb_retry_at=tokio::time::Instant::now()+Duration::from_secs(10);}
                result
            },
            Ok(Some(Device::Ble(d)))=>broker_session(d,"ble",&labels,&state,&mut layouts,opt.allow_key_edits,opt.profile_switch_enabled(),&editing,opt.follow.as_ref(),generation,usb_retry_at).await,
            Ok(None)=>Ok(()),
            Err(e)=>Err(e)
        };
        let error=result.err();
        publish(&state,Status::disconnected(opt,error.clone()));
        // Finish any request queued just before the link disconnected, rather
        // than accidentally handling it against a later session.
        while let Ok(req)=layouts.try_recv() {
            req.disconnected(opt.device.clone(),error.clone().unwrap_or_else(||"Keyboard disconnected".into()));
        }
        let delay=tokio::time::sleep(RETRY);
        tokio::pin!(delay);
        loop {
            tokio::select! {
                _=&mut delay=>break,
                req=layouts.recv()=>match req {
                    Some(req)=>req.disconnected(opt.device.clone(),error.clone().unwrap_or_else(||"Keyboard disconnected".into())),
                    None=>return,
                }
            }
        }
    }
}

pub(super) async fn serve(opt:&Options)->Result<(),String> {
    if opt.bound_read.is_some(){return bound::readonly::serve(opt).await}
    if opt.bound_edit.is_some(){return bound::serve(opt).await}
    let path=opt.socket.as_ref().ok_or("Missing socket path")?;
    let uid=safe_path(path,true)?;
    let (listener,_guard)=bind(path)?;
    // Prevent a second enrolled owner for the same serial under a different
    // socket name. This is not a global lock against legacy direct clients.
    let _identity_guards=if let Some(e)=&opt.follow {
        let dir=path.parent().ok_or("Missing runtime socket directory")?;
        let serial_guard=bind(&dir.join(e.guard_name()))?;
        let ble_guard=bind(&dir.join(e.ble_guard_name()))?;
        Some((serial_guard,ble_guard))
    } else {None};
    let (state,state_rx)=watch::channel(Status::disconnected(opt,None));
    let (layout_tx,layout_rx)=mpsc::channel(4);
    let (stop_tx,mut stop_rx)=mpsc::channel(1);
    let editing=Arc::new(AtomicBool::new(false));
    eprintln!("Shared RMK owner listening on {} ({})",path.display(),if opt.allow_key_edits {"guarded edits enabled"}else{"read-only"});
    tokio::select! {
        r=accept_loop(listener,uid,state_rx,layout_tx,stop_tx,opt.allow_key_edits,opt.profile_switch_enabled(),editing.clone())=>r,
        _=owner_loop(opt,state,layout_rx,editing)=>Ok(()),
        _=stop_rx.recv()=>Ok(())
    }
}

pub(super) async fn client(opt:&Options)->Result<(),String> {
    let path=opt.socket.as_ref().ok_or("Missing socket path")?;
    let uid=safe_path(path,false)?;
    let meta=fs::symlink_metadata(path).map_err(|e|format!("Shared socket unavailable: {e}"))?;
    if !meta.file_type().is_socket() || meta.uid()!=uid || meta.mode()&0o077!=0 {
        return Err("Shared socket is not a private owner-owned Unix socket".into());
    }
    let mut stream=tokio::time::timeout(IO_TIMEOUT,UnixStream::connect(path)).await
        .map_err(|_|"Shared socket connect timed out".to_string())?
        .map_err(|e|format!("Shared socket unavailable: {e}"))?;
    if stream.peer_cred().map_err(|e|e.to_string())?.uid()!=uid {
        return Err("Shared socket owner UID mismatch".into());
    }
    let request=if let Some(cmd)=&opt.key_edit {
        match cmd {
            EditCli::Preview(p,name)=>format!("edit-preview {} {} {} {name}",p.layer,p.row,p.col),
            EditCli::Apply(token)=>{eprintln!("Confirming preview. Hold all challenge keys shown in the preview; the owner will check physical presence after revalidation.");format!("edit-apply {token}")}
        }
    } else { (if opt.stop {"stop"} else if opt.layout {"layout"} else if opt.behaviors {"behaviors"} else if opt.watch {
        if opt.waybar {"watch-waybar"} else {"watch"}
    } else if opt.waybar {"waybar"} else {"status"}).to_owned() };
    let applying=matches!(&opt.key_edit,Some(EditCli::Apply(_)));
    if let Err(e)=stream.write_all(format!("{request}\n").as_bytes()).await {
        if applying {println!("{}",interrupted_edit());return Ok(())}
        return Err(e.to_string())
    }
    let mut reader=BufReader::new(stream);
    let mut first=true;
    loop {
        let mut line=String::new();
        let mut bounded=(&mut reader).take(MAX_RESPONSE+1);
        let read=bounded.read_line(&mut line);
        let response=if first {
            tokio::time::timeout(if opt.key_edit.is_some(){EDIT_REPLY_TIMEOUT+IO_TIMEOUT}else{LAYOUT_REPLY_TIMEOUT+IO_TIMEOUT},read).await
                .map_err(|_|"Shared owner response timed out".to_string()).and_then(|r|r.map_err(|e|e.to_string()))
        } else { read.await.map_err(|e|e.to_string()) };
        first=false;
        let parsed=response.and_then(|n| {
            if n==0 {return Err("Shared owner disconnected".into())}
            if n as u64>MAX_RESPONSE || !line.ends_with('\n') {return Err("Invalid shared owner response".into())}
            serde_json::from_str::<Value>(&line).map_err(|e|format!("Invalid shared owner JSON: {e}"))
        });
        let value=match parsed {
            Ok(v)=>v,Err(_) if applying=>{println!("{}",interrupted_edit());return Ok(())},
            Err(e)=>return Err(e)
        };
        println!("{value}");
        let _=std::io::Write::flush(&mut std::io::stdout());
        if !opt.watch { return Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn behavior_summary_admission_survives_peer_disconnect_and_never_queues_macro_writes(){
        let (_state,rx)=watch::channel(Status{connected:true,device:Some("shortblock".into()),
            transport:Some("usb"),owner_identity:Some("rynk:fixture".into()),session_generation:Some(7),..Status::default()});
        let (tx,mut requests)=mpsc::channel(4);let(stop,_)=mpsc::channel(1);
        let gate=Arc::new(Semaphore::new(1));let editing=Arc::new(AtomicBool::new(false));
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer_with_behavior_gate(b,rx.clone(),tx.clone(),stop.clone(),false,editing.clone(),gate.clone()));
        a.write_all(b"behaviors\n").await.unwrap();
        let OwnerRequest::Behaviors(reply,permit)=requests.recv().await.unwrap()else{panic!("expected summary request")};
        assert_eq!(gate.available_permits(),0);
        let (mut a2,b2)=UnixStream::pair().unwrap();
        let second=tokio::spawn(serve_peer_with_behavior_gate(b2,rx.clone(),tx.clone(),stop.clone(),false,editing.clone(),gate.clone()));
        a2.write_all(b"behaviors\n").await.unwrap();
        let mut line=String::new();BufReader::new(a2).read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["error"],"Behavior read already in progress");
        assert!(requests.try_recv().is_err());second.await.unwrap().unwrap();
        drop(a);peer.await.unwrap().unwrap();assert!(reply.is_closed());assert_eq!(gate.available_permits(),0);
        drop(permit);drop(reply);assert_eq!(gate.available_permits(),1);
        for command in ["set-macro 0 SECRET","get-macro 0","macro-apply x"]{
            let (mut a,b)=UnixStream::pair().unwrap();
            let job=tokio::spawn(serve_peer_with_behavior_gate(b,rx.clone(),tx.clone(),stop.clone(),false,editing.clone(),gate.clone()));
            a.write_all(format!("{command}\n").as_bytes()).await.unwrap();
            let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["error"],"Unsupported read-only socket command");
            assert!(!line.contains("SECRET"));assert!(requests.try_recv().is_err());job.await.unwrap().unwrap();
        }
    }

    #[tokio::test]
    async fn read_only_plan_only_queues_exact_usb_enrolled_request() {
        let (_state,rx)=watch::channel(Status{connected:true,device:Some("shortblock".into()),
            transport:Some("usb"),owner_identity:Some("rynk:fixture".into()),session_generation:Some(7),..Status::default()});
        let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx,tx,stop,false,Arc::new(AtomicBool::new(false))));
        a.write_all(b"plan-key 1 2 3 A F11\n").await.unwrap();
        let OwnerRequest::Plan(p,old,new,PlanMode::Ordinary,reply)=requests.recv().await.unwrap()else{panic!("expected read-only plan")};
        assert_eq!(json!(p),json!({"layer":1,"row":2,"col":3}));
        assert_eq!(json!(old),json!({"Single":{"Key":{"Hid":"A"}}}));
        assert_eq!(json!(new),json!({"Single":{"Key":{"Hid":"F11"}}}));
        reply.send(edit::plan_rejected("GUARD_UNAVAILABLE")).unwrap();
        let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
        let answer:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(answer["write_attempted"],false);assert_eq!(answer["apply_authorized"],false);
        assert!(answer.get("token").is_none());peer.await.unwrap().unwrap();
        for bad in ["plan-key 1 2 999 A B","plan-key 1 2 3 LCtrl B","plan-key 1 2 3 A KbPower","plan-key 1 2 3 A B extra"] {
            assert!(parse_socket_plan(bad,oneshot::channel().0).is_err());
        }
    }
    #[tokio::test]
    async fn layer_plan_only_queues_typed_nonmutating_request() {
        let (_state,rx)=watch::channel(Status{connected:true,device:Some("shortblock".into()),
            transport:Some("usb"),owner_identity:Some("rynk:fixture".into()),session_generation:Some(7),..Status::default()});
        let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx,tx,stop,false,Arc::new(AtomicBool::new(false))));
        a.write_all(b"plan-layer-key 1 2 3 Hid:A LayerOn:2\n").await.unwrap();
        let OwnerRequest::Plan(p,old,new,PlanMode::ExistingLayer,reply)=requests.recv().await.unwrap()else{panic!("expected layer plan")};
        assert_eq!(json!(p),json!({"layer":1,"row":2,"col":3}));
        assert_eq!(json!(old),json!({"Single":{"Key":{"Hid":"A"}}}));
        assert_eq!(json!(new),json!({"Single":{"LayerOn":2}}));
        reply.send(edit::plan_rejected("GUARD_UNAVAILABLE")).unwrap();
        let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
        let answer:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(answer["write_attempted"],false);assert_eq!(answer["apply_authorized"],false);
        assert!(answer.get("token").is_none());peer.await.unwrap().unwrap();
        for bad in ["plan-layer-key 1 2 999 No Transparent","plan-layer-key 1 2 3 Hid:LCtrl No",
            "plan-layer-key 1 2 3 No Hid:A","plan-layer-key 1 2 3 No LayerOn:256",
            "plan-key 1 2 3 A LayerOn:2","plan-layer-key 1 2 3 No Transparent extra"]{
            assert!(parse_socket_plan(bad,oneshot::channel().0).is_err());
        }
        for (transport,identity,allow_edits) in [(Some("ble"),Some("rynk:fixture"),false),
            (Some("usb"),None,false),(Some("usb"),Some("rynk:fixture"),true)]{
            let (_state,rx)=watch::channel(Status{connected:true,device:Some("shortblock".into()),
                transport,owner_identity:identity.map(str::to_owned),..Status::default()});
            let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
            let (mut a,b)=UnixStream::pair().unwrap();
            let peer=tokio::spawn(serve_peer(b,rx,tx,stop,allow_edits,Arc::new(AtomicBool::new(false))));
            a.write_all(b"plan-layer-key 1 2 3 No Transparent\n").await.unwrap();
            let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
            let answer:Value=serde_json::from_str(&line).unwrap();
            assert_eq!(answer["error_code"],"ENROLLED_USB_OWNER_REQUIRED");
            assert!(requests.try_recv().is_err());peer.await.unwrap().unwrap();
        }
    }
    #[tokio::test]
    async fn read_only_plan_refuses_non_usb_unenrolled_or_edit_owner() {
        for (transport,identity,allow_edits) in [(Some("ble"),Some("rynk:fixture"),false),
            (Some("usb"),None,false),(Some("usb"),Some("rynk:fixture"),true)] {
            let (_state,rx)=watch::channel(Status{connected:true,device:Some("shortblock".into()),
                transport,owner_identity:identity.map(str::to_owned),..Status::default()});
            let (tx,mut requests)=mpsc::channel(4);let (stop,_)=mpsc::channel(1);
            let (mut a,b)=UnixStream::pair().unwrap();
            let peer=tokio::spawn(serve_peer(b,rx,tx,stop,allow_edits,Arc::new(AtomicBool::new(false))));
            a.write_all(b"plan-key 1 2 3 A B\n").await.unwrap();
            let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
            let answer:Value=serde_json::from_str(&line).unwrap();
            assert_eq!(answer["error_code"],"ENROLLED_USB_OWNER_REQUIRED");
            assert!(requests.try_recv().is_err());peer.await.unwrap().unwrap();
        }
    }

    #[tokio::test]
    async fn pinned_waybar_envelope_preserves_private_identity_and_existing_format(){
        let (state,rx)=watch::channel(Status{connected:false,device:Some("shortblock".into()),owner_identity:Some("rynk:fixture".into()),..Status::default()});
        let (layout_tx,_layout_rx)=mpsc::channel(4);let (stop_tx,_)=mpsc::channel(1);
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx,layout_tx,stop_tx,false,Arc::new(AtomicBool::new(false))));
        a.write_all(b"watch-waybar-profile\n").await.unwrap();
        let mut reader=BufReader::new(a);let mut line=String::new();
        reader.read_line(&mut line).await.unwrap();
        let value:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(value["status"]["owner_identity"],"rynk:fixture");
        assert_eq!(value["waybar"]["class"],"disconnected");
        assert!(value["waybar"].get("owner_identity").is_none());
        publish(&state,Status{connected:true,device:Some("shortblock".into()),owner_identity:Some("rynk:fixture".into()),session_generation:Some(1),transport:Some("usb"),..Status::default()});
        line.clear();reader.read_line(&mut line).await.unwrap();
        let value:Value=serde_json::from_str(&line).unwrap();
        assert_eq!(value["status"]["session_generation"],1);
        drop(reader);peer.await.unwrap().unwrap();
    }
    #[tokio::test]
    async fn shared_watch_and_layout_use_same_fake_session() {
        let (state,rx)=watch::channel(Status{connected:true,device:Some("shortblock".into()),layer:Some(0),..Status::default()});
        let (layout_tx,mut layout_rx)=mpsc::channel(4);
        let (stop_tx,_)=mpsc::channel(1);
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx.clone(),layout_tx.clone(),stop_tx.clone(),false,Arc::new(AtomicBool::new(false))));
        a.write_all(b"watch\n").await.unwrap();
        let mut reader=BufReader::new(a);
        let mut line=String::new();
        reader.read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["layer"],0);
        let (mut a2,b2)=UnixStream::pair().unwrap();
        let peer2=tokio::spawn(serve_peer(b2,rx.clone(),layout_tx.clone(),stop_tx.clone(),false,Arc::new(AtomicBool::new(false))));
        a2.write_all(b"watch\n").await.unwrap();
        let mut reader2=BufReader::new(a2);
        let mut line2=String::new();
        reader2.read_line(&mut line2).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line2).unwrap()["layer"],0);
        publish(&state,Status{connected:true,device:Some("shortblock".into()),layer:Some(4),..Status::default()});
        line.clear(); reader.read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["layer"],4);
        line2.clear(); reader2.read_line(&mut line2).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line2).unwrap()["layer"],4);

        let (mut c,d)=UnixStream::pair().unwrap();
        let inspector=tokio::spawn(serve_peer(d,rx,layout_tx,stop_tx,false,Arc::new(AtomicBool::new(false))));
        c.write_all(b"layout\n").await.unwrap();
        // The sole fake session handles the request while the watcher remains open.
        let OwnerRequest::Layout(reply)=layout_rx.recv().await.unwrap() else {panic!("expected layout")};
        reply.send(json!({"connected":true,"layout":{"fixture":true}})).unwrap();
        let mut result=String::new();
        BufReader::new(c).read_line(&mut result).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&result).unwrap()["layout"]["fixture"],true);
        inspector.await.unwrap().unwrap();
        drop(reader); peer.await.unwrap().unwrap();
        drop(reader2); peer2.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn refuses_duplicate_bind_and_preserves_regular_files_and_symlinks() {
        // Fresh, private runtime root; do not touch actual user runtime paths.
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root=std::env::temp_dir().join(format!("rmk-socket-test-{}-{nonce}",std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let path=root.join("tmk-rmk/test.sock");
        safe_path_in(&root,&path,true).unwrap();
        let (listener,guard)=bind(&path).unwrap();
        assert!(bind(&path).is_err());
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_socket());
        assert_eq!(fs::symlink_metadata(&path).unwrap().mode()&0o777,0o600);
        drop(listener); drop(guard);
        assert!(!path.exists());
        fs::write(&path,b"not a socket").unwrap();
        assert!(bind(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(),b"not a socket");
        fs::remove_file(&path).unwrap();
        let target=root.join("target");
        fs::write(&target,b"unrelated").unwrap();
        std::os::unix::fs::symlink(&target,&path).unwrap();
        assert!(bind(&path).is_err());
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&target).unwrap(),b"unrelated");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn ephemeral_lease_uses_same_identity_names_and_refuses_conflicts(){
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root=std::env::temp_dir().join(format!("rmk-ephemeral-test-{}-{nonce}",std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let enrolled=follow::Enrollment{product:"fixture".into(),serial:"rynk:fixture".into(),ble_id:"fixture-os-id".into()};
        let names=[enrolled.ble_guard_name(),enrolled.guard_name()];
        for name in names{
            let path=root.join("tmk-rmk").join(&name);
            safe_path_in(&root,&path,true).unwrap();
            let (owner,guard)=bind(&path).unwrap();
            assert!(ephemeral_lease_at(&root,&name).is_err());
            drop(owner);drop(guard);
            let ephemeral=ephemeral_lease_at(&root,&name).unwrap();
            assert!(bind(&path).is_err());
            drop(ephemeral);assert!(!path.exists());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn status_subscriber_keeps_receiving_during_pending_edit_request() {
        let (state,rx)=watch::channel(Status{connected:true,device:Some("fixture".into()),layer:Some(0),..Status::default()});
        let (tx,mut requests)=mpsc::channel(4);
        let (stop_tx,_)=mpsc::channel(1);let flag=Arc::new(AtomicBool::new(false));
        let (mut a,b)=UnixStream::pair().unwrap();
        let watcher=tokio::spawn(serve_peer(b,rx.clone(),tx.clone(),stop_tx.clone(),true,flag.clone()));
        a.write_all(b"watch\n").await.unwrap();
        let mut reader=BufReader::new(a);let mut line=String::new();
        reader.read_line(&mut line).await.unwrap();assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["layer"],0);
        let (mut a,b)=UnixStream::pair().unwrap();
        let edit_peer=tokio::spawn(serve_peer(b,rx,tx,stop_tx,true,flag.clone()));
        a.write_all(b"edit-apply a-b\n").await.unwrap();
        let OwnerRequest::Apply(_,reply)=requests.recv().await.unwrap() else{panic!("expected typed apply")};
        let active=ActiveEdit::acquire(&flag).unwrap();
        publish(&state,Status{connected:true,device:Some("fixture".into()),layer:Some(3),..Status::default()});
        line.clear();reader.read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["layer"],3);
        // Fake read-only result: no actual keyboard or write is involved.
        reply.send(edit::rejected("fake edit result")).unwrap();drop(active);
        line.clear();BufReader::new(a).read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["write_attempted"],false);
        edit_peer.await.unwrap().unwrap();
        drop(reader);watcher.await.unwrap().unwrap();
    }

    #[cfg(feature="profile-switch-lab")]
    #[test]
    fn profile_control_lost_owner_receipt_never_claims_acceptance_or_retries(){
        let expected=profile_control::Identity{product:"tmk-sam".into(),serial:"rynk:fixture".into(),generation:4};
        let (tx,mut rx)=oneshot::channel();
        OwnerRequest::ProfileControl(profile_control::Command::Confirm{expected:expected.clone(),target:1,token:"0123456789abcdef0123456789abcdef".into()},tx).disconnected(Some("tmk-sam".into()),"Driver ended".into());
        let value=rx.try_recv().unwrap();assert_eq!(value["status"],"hold");assert_eq!(value["switch_attempted"],Value::Null);assert_eq!(value["accepted"],Value::Null);assert_eq!(value["automatic_retry"],false);
        let (tx,mut rx)=oneshot::channel();
        OwnerRequest::ProfileControl(profile_control::Command::Preview{expected,target:1},tx).disconnected(None,"Driver ended".into());
        let value=rx.try_recv().unwrap();assert_eq!(value["status"],"refused");assert_eq!(value["switch_attempted"],false);
    }
    #[cfg(feature="profile-switch-lab")]
    #[tokio::test]
    async fn profile_control_peer_requires_explicit_exact_owner_and_typed_request(){
        let expected=profile_control::Identity{product:"tmk-sam".into(),serial:"rynk:fixture".into(),generation:4};
        let s=Status{connected:true,device:Some(expected.product.clone()),owner_identity:Some(expected.serial.clone()),session_generation:Some(expected.generation),transport:Some("usb"),..Status::default()};
        for (permission,wrong_generation,editing) in [(false,false,false),(true,true,false),(true,false,true)]{
            let (a,b)=UnixStream::pair().unwrap();let (_state,rx)=watch::channel(s.clone());let(tx,mut requests)=mpsc::channel(4);let(stop,_)=mpsc::channel(1);
            let peer=tokio::spawn(serve_peer_with_controls(b,rx,tx,stop,false,permission,Arc::new(AtomicBool::new(editing)),Arc::new(Semaphore::new(1))));
            let mut a=a;let mut wire=expected.clone();if wrong_generation{wire.generation+=1}
            a.write_all(format!("profile-control {}\n",json!({"schema":1,"command":{"op":"preview","expected":wire,"target":1}})).as_bytes()).await.unwrap();
            let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
            let response:Value=serde_json::from_str(&line).unwrap();assert_eq!(response["status"],"refused");assert_eq!(response["switch_attempted"],false);assert!(requests.try_recv().is_err());peer.await.unwrap().unwrap();
        }
        let(a,b)=UnixStream::pair().unwrap();let(_state,rx)=watch::channel(s.clone());let(tx,mut requests)=mpsc::channel(4);let(stop,_)=mpsc::channel(1);
        let peer=tokio::spawn(serve_peer_with_controls(b,rx,tx,stop,false,true,Arc::new(AtomicBool::new(false)),Arc::new(Semaphore::new(1))));
        let mut a=a;a.write_all(format!("profile-control {}\n",json!({"schema":1,"command":{"op":"confirm","expected":expected,"target":1,"token":"0123456789abcdef0123456789abcdef"}})).as_bytes()).await.unwrap();
        let OwnerRequest::ProfileControl(cmd,reply)=requests.recv().await.unwrap()else{panic!("Typed profile control expected")};
        assert!(cmd.committing());assert!(cmd.matches_status(&s));
        drop(a);peer.await.unwrap().unwrap();assert!(reply.is_closed());
    }
    #[test]
    fn activity_gate_prevents_apply_start_during_stop_reservation() {
        let flag=AtomicBool::new(false);
        let guard=ActiveEdit::acquire(&flag).unwrap();
        assert!(ActiveEdit::acquire(&flag).is_none());
        drop(guard);
        assert!(flag.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).is_ok());
        assert!(ActiveEdit::acquire(&flag).is_none());
    }
    #[tokio::test]
    async fn socket_edits_are_opt_in_and_cancelled_clients_drop_reply() {
        let (_state,rx)=watch::channel(Status{connected:true,device:Some("fixture".into()),..Status::default()});
        let (tx,mut requests)=mpsc::channel(4);
        let (stop_tx,mut stop_rx)=mpsc::channel(1);
        let flag=Arc::new(AtomicBool::new(false));
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx.clone(),tx.clone(),stop_tx.clone(),false,flag.clone()));
        a.write_all(b"edit-preview 1 2 3 A\n").await.unwrap();
        let mut line=String::new();BufReader::new(a).read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["write_attempted"],false);
        assert!(requests.try_recv().is_err());peer.await.unwrap().unwrap();

        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx.clone(),tx.clone(),stop_tx.clone(),true,flag.clone()));
        a.write_all(b"edit-apply a-b\n").await.unwrap();
        let OwnerRequest::Apply(token,reply)=requests.recv().await.unwrap() else{panic!("expected typed apply")};
        assert_eq!(token,"a-b");drop(a);
        peer.await.unwrap().unwrap();assert!(reply.is_closed());

        flag.store(true,Ordering::Release);
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx,tx,stop_tx,true,flag));
        a.write_all(b"stop\n").await.unwrap();line.clear();BufReader::new(a).read_line(&mut line).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["stopped"],false);
        assert!(stop_rx.try_recv().is_err());peer.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn refuses_unrecognized_command_and_replies_to_stop() {
        let (_state,rx)=watch::channel(Status::default());
        let (layout_tx,_)=mpsc::channel(4);
        let (stop_tx,mut stop_rx)=mpsc::channel(1);
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx.clone(),layout_tx.clone(),stop_tx.clone(),false,Arc::new(AtomicBool::new(false))));
        a.write_all(b"unlock\n").await.unwrap();
        let mut result=String::new();
        BufReader::new(a).read_line(&mut result).await.unwrap();
        assert!(serde_json::from_str::<Value>(&result).unwrap()["error"].is_string());
        peer.await.unwrap().unwrap();
        let (mut a,b)=UnixStream::pair().unwrap();
        let peer=tokio::spawn(serve_peer(b,rx,layout_tx,stop_tx,false,Arc::new(AtomicBool::new(false))));
        a.write_all(b"stop\n").await.unwrap();
        result.clear(); BufReader::new(a).read_line(&mut result).await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&result).unwrap()["stopped"],true);
        assert_eq!(stop_rx.recv().await,Some(()));
        peer.await.unwrap().unwrap();
    }
}
