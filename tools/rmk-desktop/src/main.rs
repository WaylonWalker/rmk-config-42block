mod analytics;
mod read_recovery;
mod discovery_refresh;
mod connection_view;
#[cfg(all(target_os="linux",feature="factory-source-beta"))]
mod factory_ui;
#[cfg(target_os="linux")]mod remembered_boards;
#[cfg(target_os="linux")]mod remembered_ui;
mod bench;
mod case_reference;
mod maintenance;
mod diagnostic_core;
mod maintenance_diagnostics;
mod live_key_preview;
mod wiring_guide;
mod guide_viewport;
#[cfg(all(target_os="linux",feature="first-flash-beta"))]
mod first_flash;
#[cfg(all(target_os="linux",feature="first-flash-beta"))]
mod first_flash_transfer;
#[cfg(all(target_os="linux",feature="first-flash-beta"))]
mod first_flash_gui;
mod portable;
mod practice;
mod key_course;
mod training_view;
mod wpm_history;
#[cfg(target_os="linux")]
mod editor_state;
#[cfg(target_os="linux")]
mod editor_transport;
#[cfg(target_os="linux")]
mod editor_dialog;
#[cfg(target_os="linux")]
mod edit_access;
#[cfg(target_os="linux")]
mod key_edit_intent;
#[cfg(target_os="linux")]
mod take_control;
#[cfg(target_os="linux")]
mod behavior_inspector;
#[cfg(target_os="linux")]
mod behavior_visual;
#[cfg(target_os="linux")]
mod combo_editor;
#[cfg(target_os="linux")]
mod extended_editor;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Stroke, Vec2};
use serde::Deserialize;
use portable::*;
use std::{
    io::{BufRead, BufReader, Read},
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, atomic::{AtomicU64, Ordering}, mpsc::{self, Receiver, Sender, SyncSender}},
    thread,
    time::{Duration, Instant},
};








#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
struct Device {
    name: String,
    transport: String,
    usb_serial:Option<String>,
    ble_id:Option<String>,
    paired:Option<bool>,
}
impl Device {
    fn eligible_usb(&self)->bool{
        self.transport=="usb" && self.usb_serial.as_deref().and_then(|s|s.strip_prefix("rynk:"))
            .is_some_and(|s|!s.is_empty()&&!s.eq_ignore_ascii_case("RMK"))
    }
    fn eligible_ble(&self)->bool{
        self.transport=="ble"&&self.paired==Some(true)&&self.ble_id.as_ref().is_some_and(|s|!s.is_empty())
    }
    fn supported(&self) -> bool {
        !self.name.is_empty() && matches!(self.transport.as_str(), "usb" | "ble")
    }
    fn matches_product(&self, product: Option<&str>, transport: Option<&str>) -> bool {
        if transport != Some(self.transport.as_str()) { return false; }
        let Some(product) = product else { return false; };
        let product = product.to_ascii_lowercase();
        let selected = self.name.to_ascii_lowercase();
        // Rynk reports firmware product name, while BLE discovery uses a
        // numeric profile advertisement suffix. Selection args remain exact.
        selected == product || (self.transport == "ble" &&
            selected.strip_prefix(&product).and_then(|x| x.strip_prefix('_'))
                .is_some_and(|x| x.parse::<u8>().is_ok()))
    }
}
fn known_ble_identity(raw:&str)->Option<serde_json::Value>{
    if raw.is_empty()||raw.len()>2048{return None}
    let value:serde_json::Value=serde_json::from_str(raw).ok()?;
    let valid=match &value{
        serde_json::Value::String(s)=>!s.trim().is_empty()&&!s.chars().any(char::is_control),
        serde_json::Value::Array(v)=>!v.is_empty(),
        serde_json::Value::Object(v)=>!v.is_empty(),
        _=>false,
    };
    valid.then_some(value)
}
#[derive(Default, Deserialize)]
struct Discovery {
    devices: Vec<Device>,
    #[serde(default)]
    errors: Vec<String>,
}
#[derive(Clone, Debug, Deserialize)]
struct AgentCapability {
    id: String,
    #[serde(default)]
    argv: Vec<String>,
    #[serde(default)]
    access: String,
    #[serde(default)]
    scope: String,
    #[serde(default)]
    optional_flags: Vec<String>,
}
#[derive(Clone, Debug, Deserialize)]
struct AgentSchema {
    schema: String,
    #[serde(default)]
    wire_protocol: String,
    #[serde(default)]
    operations: Vec<AgentCapability>,
    #[serde(default)]
    unavailable: Vec<String>,
    #[serde(default)]
    unimplemented: Vec<String>,
    #[serde(default)]
    note: String,
}
fn load_agent_cli() -> Option<(PathBuf, AgentSchema)> {
    let mut candidates = Vec::new();
    if let Some(path) = std::env::var_os("TMK_CLI") { candidates.push(PathBuf::from(path)); }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() { candidates.push(parent.join("tmk")); }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../rmk-install/tmk"));
    let probe_epoch = AtomicU64::new(0);
    for path in candidates {
        if !path.is_file() { continue; }
        let Ok(output) = capture(&path, &["schema", "--json"], Duration::from_secs(2), &probe_epoch, 0)
            else { continue };
        if output.len() > 128 * 1024 { continue; }
        let Ok(schema) = serde_json::from_str::<AgentSchema>(&output) else { continue; };
        if schema.schema != "tmk.agent.command-registry.v1" || schema.operations.is_empty()
            || schema.operations.len() > 128 || schema.operations.iter().any(|op|op.id.is_empty() || op.argv.is_empty())
        { continue; }
        let mut ids = std::collections::HashSet::new();
        if schema.operations.iter().any(|op|!ids.insert(op.id.as_str())) { continue; }
        return Some((path, schema));
    }
    None
}
#[cfg(test)]
fn load_agent_schema() -> Option<AgentSchema> {
    load_agent_cli().map(|(_, schema)| schema)
}
#[derive(Clone,Default,Debug,Deserialize)]
struct OwnerState{
    configured:bool,
    profile_id:Option<String>,
    alias:Option<String>,
    device:Option<String>,
    owner_identity:Option<String>,
    // Optional local enrollment metadata; older helpers omit it. Not authority.
    enrolled_ble_id:Option<String>,
    service_available:bool,
    active:bool,
    enabled:bool,
    socket:Option<PathBuf>,
    error:Option<String>,
    socket_recovery:Option<SocketRecovery>,
}
#[derive(Clone,Debug,Deserialize)]
struct SocketRecovery{state:String,reason:String,token:Option<String>,archive:Option<String>}
#[derive(Clone,Debug,Deserialize)]
struct SerialLeaseReview{product:String,serial:String,state:String,reason:String,token:Option<String>,archive:Option<String>}

#[derive(Clone,Debug,PartialEq,Eq)]
struct UsbChoice { product:String, serial:String }
impl UsbChoice {
    fn device(d:&Device)->Option<Self>{
        let serial=d.usb_serial.as_deref().filter(|s|d.eligible_usb()&&valid_owner_serial(s))?;
        Some(Self{product:d.name.clone(),serial:serial.into()})
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum UsbAvailability { Offline, Checking, Ready, Busy, Recovery, Unknown }
impl UsbAvailability {
    fn message(self)->&'static str{match self{
        Self::Offline=>"Plug in the keyboard with a USB data cable.",
        Self::Checking=>"Checking this keyboard…",
        Self::Ready=>"USB interface will be checked when opened.",
        Self::Busy=>"Another connection is using this keyboard. Close it or choose the saved board.",
        Self::Recovery=>"A closed connection left a local reservation.",
        Self::Unknown=>"Could not check the local connection. Try Read only or check again."}}
    fn can_try(self)->bool{matches!(self,Self::Ready|Self::Unknown)}
}
fn usb_availability(choice:&UsbChoice,result:Result<SerialLeaseReview,String>)->UsbAvailability{
    match result{
        Ok(r) if r.product==choice.product&&r.serial==choice.serial=>match r.state.as_str(){
            "absent"=>UsbAvailability::Ready,"live"=>UsbAvailability::Busy,"stale"=>UsbAvailability::Recovery,
            _=>UsbAvailability::Unknown},
        _=>UsbAvailability::Unknown
    }
}
struct UsbReadinessJob {
    choice:UsbChoice, revision:u64, generation:u64, rx:Receiver<Result<SerialLeaseReview,String>>,
}
#[derive(Default)]
struct UsbReadiness {
    revision:u64, job:Option<UsbReadinessJob>,
    result:Option<(UsbChoice,u64,Instant,UsbAvailability)>,
    stale_review:Option<(UsbChoice,u64,Instant,SerialLeaseReview)>,
    wake:Option<UiWake>,
}
impl UsbReadiness {
    const REFRESH:Duration=Duration::from_secs(12);
    fn with_wake(wake:UiWake)->Self{Self{wake:Some(wake),..Self::default()}}
    fn refresh_deadline(&self,choice:&UsbChoice,generation:u64)->Option<Instant>{
        self.result.as_ref().filter(|(c,g,_,_)|c==choice&&*g==generation).map(|(_,_,at,_)|*at+Self::REFRESH)
    }
    // Keep at most one in-flight read-only check, including selection changes.
    fn clear(&mut self){self.revision=self.revision.wrapping_add(1);self.result=None;self.stale_review=None;}
    fn stale_token(&self,choice:&UsbChoice,generation:u64,now:Instant)->Option<String>{
        let(c,g,at,r)=self.stale_review.as_ref()?;
        (c==choice&&*g==generation&&now.saturating_duration_since(*at)<Self::REFRESH).then(||r.token.clone()).flatten()
    }
    fn value(&self,choice:&UsbChoice,generation:u64,now:Instant)->UsbAvailability{
        if let Some((c,g,at,v))=&self.result{
            if c==choice&&*g==generation&&now.saturating_duration_since(*at)<Self::REFRESH{return *v}
        }
        UsbAvailability::Checking
    }
    fn tick(&mut self,choice:Option<UsbChoice>,helper:Option<&PathBuf>,epoch:&Arc<AtomicU64>,generation:u64,now:Instant){
        if let Some(job)=self.job.as_ref(){
            match job.rx.try_recv(){
                Ok(result)=>{
                    if choice.as_ref()==Some(&job.choice)&&job.revision==self.revision&&job.generation==generation {
                        self.stale_review=result.as_ref().ok().filter(|r|r.product==job.choice.product&&r.serial==job.choice.serial&&r.state=="stale"&&r.token.is_some()).map(|r|(job.choice.clone(),generation,now,r.clone()));
                        self.result=Some((job.choice.clone(),generation,now,usb_availability(&job.choice,result)));
                    }
                    self.job=None;
                }
                Err(mpsc::TryRecvError::Disconnected)=>{
                    if choice.as_ref()==Some(&job.choice)&&job.revision==self.revision&&job.generation==generation{
                        self.stale_review=None;self.result=Some((job.choice.clone(),generation,now,UsbAvailability::Unknown));
                    }
                    self.job=None;
                }
                Err(mpsc::TryRecvError::Empty)=>return,
            }
        }
        let (Some(choice),Some(helper))=(choice,helper)else{return};
        if self.value(&choice,generation,now)!=UsbAvailability::Checking{
            if let Some(due)=self.refresh_deadline(&choice,generation){wake_after(&self.wake,due.saturating_duration_since(now));}
            return
        }
        let (tx,rx)=mpsc::channel();let command_choice=choice.clone();let path=helper.clone();let epoch=Arc::clone(epoch);
        let revision=self.revision;
        let wake=self.wake.clone();
        self.job=Some(UsbReadinessJob{choice,revision,generation,rx});
        thread::spawn(move||{
            // Existing exact helper inspects local serial socket/descriptors
            // only. No Rynk claim, owner start/stop, archive or registry change.
            let result=capture(&path,&["inspect-serial-lease","--device",&command_choice.product,"--serial",&command_choice.serial],
                Duration::from_secs(35),&epoch,generation).and_then(|raw|serde_json::from_str::<SerialLeaseReview>(&raw)
                    .map_err(|e|format!("Invalid availability response: {e}")));
            if tx.send(result).is_ok(){wake_after(&wake,Duration::ZERO);}
        });
    }
}

#[derive(Clone,Default,Debug,Deserialize)]
struct OwnerRegistry{
    profiles:Vec<OwnerState>,
    service_available:bool,
    default_profile:Option<String>,
    pinned_profile:Option<String>,
    error:Option<String>,
}
fn valid_profile_id(id:&str)->bool{
    id=="default" || id.strip_prefix("board-").is_some_and(|s|s.len()==12 && s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)))
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct ProfileIdentity{
    id:String,
    product:String,
    serial:String,
    socket:PathBuf,
}
impl ProfileIdentity{
    fn from_state(state:&OwnerState)->Result<Self,String>{
        let id=state.profile_id.as_deref().filter(|id|valid_profile_id(id)).ok_or("Invalid board profile ID")?;
        let product=state.device.as_deref().filter(|s|!s.is_empty()).ok_or("Missing board product")?;
        let serial=state.owner_identity.as_deref().filter(|s|valid_owner_serial(s)).ok_or("Invalid board serial")?;
        let path=state.socket.as_ref().filter(|p|p.is_absolute()&&p.to_str().is_some()).ok_or("Invalid board socket")?;
        let filename=if id=="default"{"status.sock".to_owned()}else{format!("{id}.sock")};
        if path.file_name().and_then(|p|p.to_str())!=Some(filename.as_str())||
            path.parent().and_then(|p|p.file_name()).and_then(|p|p.to_str())!=Some("tmk-rmk"){
            return Err("Board profile socket does not match its identity".into())
        }
        Ok(Self{id:id.into(),product:product.into(),serial:serial.into(),socket:path.clone()})
    }
}
struct PendingEnrollment{
    product:String,
    serial:String,
    new:bool,
}
enum OwnerAction{
    Status,
    Start,
    List,
    InspectStale,
    RecoverStale(String),
    InspectSerialLease{product:String,serial:String},
    ArchiveSerialLease{product:String,serial:String,token:String},
    ProfileStatus(String),
    ProfileStart(String),
    Restart{profile:String,product:String,serial:String,socket:String},
    Pin(String),
    Enroll{product:String,serial:String,ble_id:String},
    EnrollNew{product:String,serial:String,ble_id:String,alias:String},
}
impl OwnerAction{
    fn args(&self)->Vec<&str>{
        match self{
            Self::Status=>vec!["status"],
            Self::Start=>vec!["start"],
            Self::List=>vec!["list"],
            Self::InspectStale=>vec!["inspect-stale"],
            Self::RecoverStale(token)=>vec!["recover-stale","--expected-inode",token],
            Self::InspectSerialLease{product,serial}=>vec!["inspect-serial-lease","--device",product,"--serial",serial],
            Self::ArchiveSerialLease{product,serial,token}=>vec!["archive-serial-lease","--device",product,"--serial",serial,"--expected-inode",token],
            Self::ProfileStatus(id)=>vec!["status","--profile",id],
            Self::ProfileStart(id)=>vec!["start","--profile",id],
            Self::Restart{profile,product,serial,socket}=>vec!["restart","--profile",profile,"--expected-device",product,"--expected-serial",serial,"--expected-socket",socket],
            Self::Pin(id)=>vec!["pin","--profile",id],
            Self::EnrollNew{product,serial,ble_id,alias}=>vec!["enroll","--new","--alias",alias,"--device",product,"--follow-serial",serial,"--ble-id",ble_id,"--start"],
            Self::Enroll{product,serial,ble_id}=>vec!["enroll","--device",product,"--follow-serial",serial,"--ble-id",ble_id,"--start"],
        }
    }
}
fn find_owner_helper(backend:&PathBuf)->Option<PathBuf>{
    // Packaged helper ships beside the backend; local developer launch may
    // use PATH. No shell or service startup is implicit here.
    let sibling=backend.parent().filter(|p|!p.as_os_str().is_empty()).map(|p|p.join("tmk-rmk-owner"));
    sibling.into_iter().chain(std::env::var_os("PATH").into_iter().flat_map(|p|std::env::split_paths(&p).collect::<Vec<_>>()).map(|p|p.join("tmk-rmk-owner")))
        .find(|p|p.is_absolute()&&p.is_file())
}
#[derive(Default, Debug, Deserialize)]
struct Status {
    connected: bool,
    device: Option<String>,
    transport: Option<String>,
    owner_identity: Option<String>,
    session_generation: Option<u64>,
    direct_serial:Option<String>,
    #[cfg(target_os="linux")]
    edit_session:Option<editor_state::Session>,
    #[cfg(target_os="linux")]
    guarded_single_hid_enabled:Option<bool>,
    layer: Option<usize>,
    layer_name: Option<String>,
    battery_percent: Option<u8>,
    charge_state: Option<String>,
    profile: Option<u8>,
    connected_profiles: Option<usize>,
    bonded_profiles: Option<usize>,
    active_transport: Option<String>,
    preferred_transport: Option<String>,
    wpm: Option<u16>,
    sleeping: Option<bool>,
    leds: Option<Leds>,
    error: Option<String>,
}
fn battery_badge(status:Option<&Status>)->Option<String>{
    let status=status.filter(|s|s.connected)?;
    let percent=status.battery_percent.filter(|p|*p<=100)?;
    Some(if status.charge_state.as_deref()==Some("charging"){format!("{percent}% · charging")}else{format!("{percent}%")})
}
#[derive(Debug, Deserialize)]
struct Leds {
    caps_lock: bool,
    num_lock: bool,
    scroll_lock: bool,
}
#[derive(Default, Deserialize)]
struct LayoutReply {
    connected: bool,
    device: Option<String>,
    transport: Option<String>,
    owner_identity: Option<String>,
    session_generation: Option<u64>,
    direct_serial:Option<String>,
    #[cfg(target_os="linux")]
    edit_session:Option<editor_state::Session>,
    #[cfg(target_os="linux")]
    guarded_single_hid_enabled:Option<bool>,
    #[cfg(target_os="linux")]
    capture_id:Option<u64>,
    error: Option<String>,
    layout: Option<Layout>,
    keymap: Option<Keymap>,
    lock: Option<Lock>,
}
/// Fence a key's pointer/keyboard interaction against a displayed layer,
/// variant, capture or exact connection changing between press and release.
/// This is an egui interaction identity, never device-write authority.
fn key_surface_id(generation:u64,reply:&LayoutReply,variant:usize,layer:usize,revision:u64)->egui::Id{
    egui::Id::new(("tmk-physical-key-surface-v1",generation,reply.device.as_deref(),reply.transport.as_deref(),
        reply.owner_identity.as_deref(),reply.direct_serial.as_deref(),reply.session_generation,variant,layer,revision))
}
#[derive(Deserialize)]
struct Lock {
    locked: bool,
    unlocking: bool,
}
#[derive(Clone)]
enum Target {
    Direct(Device),
    Shared(PathBuf),
    PairedBle(Device,PathBuf),
    SelectedUsb(Device,PathBuf),
    GuardedUsb(Device,PathBuf,PathBuf),
    ReaderUsb(Device,PathBuf,PathBuf,u64),
    #[cfg(target_os="linux")]
    TakeControl(take_control::Choice,String,PathBuf,PathBuf),
}
impl Target {
    fn backend_args(&self) -> Result<Vec<&str>, String> {
        match self {
            Self::Direct(d) if d.supported() => Ok(vec!["--transport", d.transport.as_str(), "--device", d.name.as_str(), "--exact-device"]),
            Self::Direct(_) => Err("Unsupported device transport".into()),
            Self::PairedBle(d,_) if d.eligible_ble() => Ok(vec!["--transport","ble","--device",d.name.as_str(),"--exact-device","--paired-ble-id",d.ble_id.as_deref().unwrap_or("")]),
            Self::PairedBle(_,_) => Err("Select a paired Bluetooth identity".into()),
            Self::SelectedUsb(d,_) if d.eligible_usb() && d.usb_serial.as_deref().is_some_and(valid_owner_serial) => Ok(vec!["--transport","usb","--device",d.name.as_str(),"--exact-device","--selected-usb-serial",d.usb_serial.as_deref().unwrap_or("")]),
            Self::SelectedUsb(_,_) => Err("Select an exact enumerated USB identity".into()),
            Self::GuardedUsb(_,_,path)|Self::ReaderUsb(_,_,path,_)|Self::Shared(path) => Ok(vec!["--socket", path.to_str().ok_or("Shared socket path must be UTF-8")?]),
            #[cfg(target_os="linux")]
            Self::TakeControl(_,_,_,path)=>Ok(vec!["--socket",path.to_str().ok_or("Edit socket must be UTF-8")?]),
        }
    }
}
#[derive(Clone,Debug,PartialEq,Eq)]
enum OwnerRead { List, Status, ProfileStatus(String) }
impl OwnerRead {
    fn args(&self)->Vec<&str>{match self{Self::List=>vec!["list"],Self::Status=>vec!["status"],Self::ProfileStatus(id)=>vec!["status","--profile",id]}}
}
enum OwnerReadReply { Registry(OwnerRegistry), State(OwnerState) }

// This ticket permits only an exact helper read. UI intent invalidates it
// synchronously, before the worker can start its next attempt.
fn owner_read_capture(helper:&PathBuf,kind:&OwnerRead,epoch:&AtomicU64,generation:u64,ticket:&AtomicU64,id:u64,retry:bool)->Result<OwnerReadReply,String>{
    let current=||epoch.load(Ordering::Acquire)==generation&&ticket.load(Ordering::Acquire)==id;
    let read=||{
        let raw=capture_guarded(helper,&kind.args(),Duration::from_secs(10),epoch,generation,Some((ticket,id)))?;
        match kind{OwnerRead::List=>serde_json::from_str::<OwnerRegistry>(&raw).map(OwnerReadReply::Registry),
            _=>serde_json::from_str::<OwnerState>(&raw).map(OwnerReadReply::State)}.map_err(|e|format!("Invalid owner helper response: {e}"))
    };
    let first=read();
    if first.is_ok()||!retry||!current(){return first}
    // One bounded retry, no UI thread wait and no retry of a structured
    // service/identity error. Cancel even during the backoff or subprocess.
    let due=Instant::now()+Duration::from_millis(350);
    while current()&&Instant::now()<due{thread::sleep(Duration::from_millis(10));}
    if !current(){return Err("Request cancelled".into())}
    read()
}

enum Request {
    Discover(u64),
    Connect(u64, Target),
    RefreshShared(u64, u64, PathBuf),
    #[cfg(target_os="linux")]
    ReadBehaviors(u64,u64,PathBuf),
    #[cfg(target_os="linux")]
    ComboEdit(u64,PathBuf,combo_editor::Request),
    #[cfg(target_os="linux")]
    Edit(u64,PathBuf,editor_transport::Request),
    Owner(u64,PathBuf,OwnerAction),
    OwnerRead(u64,u64,PathBuf,OwnerRead,Arc<AtomicU64>,bool),
    Stop,
    Shutdown,
}
enum Event {
    Devices(u64, Result<Discovery, String>),
    Layout(u64, Result<LayoutReply, String>),
    SharedLayout(u64, u64, Result<LayoutReply, String>),
    #[cfg(target_os="linux")]
    Behaviors(u64,u64,Result<behavior_inspector::Snapshot,String>),
    #[cfg(target_os="linux")]
    ComboEdit(u64,u64,Result<editor_state::BoundReply,String>),
    #[cfg(target_os="linux")]
    Edit(u64,u64,Result<editor_state::BoundReply,String>),
    Owner(u64,Result<OwnerState,String>),
    OwnerRead(u64,u64,OwnerRead,Result<OwnerReadReply,String>),
    Registry(u64,Result<OwnerRegistry,String>),
    SerialLease(u64,Result<SerialLeaseReview,String>),
    DirectEditFinished(u64,bool),
    #[cfg(target_os="linux")]
    TakeControlAcquired(u64,editor_state::Session),
    #[cfg(target_os="linux")]
    TakeControlFinished(u64,bool),
    Status(u64, Status),
    InvalidStatus(u64,String),
    Error(u64, String),
    BackendDiagnostic(u64,String),
    Ended(u64),
    Route(u64,Result<serde_json::Value,String>),
    AgentSchema(Option<(PathBuf, AgentSchema)>),
}

// Preserve owner and identity transitions in order while limiting the
// snapshots a stalled window can queue.
const EVENT_QUEUE_LIMIT: usize = 256;
const FRAME_EVENT_LIMIT: usize = 64;
const FRAME_EVENT_BUDGET: Duration = Duration::from_millis(4);

// Every UI-bound event is delivered unchanged to the same bounded FIFO.
// egui coalesces requests to the earliest deadline per viewport. Delay
// high-rate status by at most 16ms; all terminal/operation events wake now.
// No callback on rejected sends, and no new queue or worker lifetime.
type UiWake = Arc<dyn Fn(Duration) + Send + Sync>;
fn egui_wake(ctx:egui::Context)->UiWake{
    Arc::new(move |delay|ctx.request_repaint_after(delay))
}
fn wake_after(wake:&Option<UiWake>,delay:Duration){
    if let Some(callback)=wake{callback(delay);}
}
#[derive(Clone)]
struct UiEventSender{
    inner:SyncSender<Event>,wake:Option<UiWake>,
}
impl UiEventSender{
    fn delay(event:&Event)->Duration{
        if matches!(event,Event::Status(..)){Duration::from_millis(16)}else{Duration::ZERO}
    }
    fn send(&self,event:Event)->Result<(),mpsc::SendError<Event>>{
        let delay=Self::delay(&event);
        self.inner.send(event)?;
        wake_after(&self.wake,delay);
        Ok(())
    }
    fn try_send(&self,event:Event)->Result<(),mpsc::TrySendError<Event>>{
        let delay=Self::delay(&event);
        self.inner.try_send(event)?;
        wake_after(&self.wake,delay);
        Ok(())
    }
}
fn event_channel_with_wake(wake:Option<UiWake>)->(UiEventSender,Receiver<Event>){
    let (inner,rx)=mpsc::sync_channel(EVENT_QUEUE_LIMIT);
    (UiEventSender{inner,wake},rx)
}
fn event_channel() -> (UiEventSender, Receiver<Event>) {
    event_channel_with_wake(None)
}

// A single serial worker owns all backend process lifetimes. No second USB
// claimant exists: layout process is reaped before the watch child starts.
fn capture(backend: &PathBuf, args: &[&str], timeout: Duration, epoch: &AtomicU64, generation: u64) -> Result<String, String> {
    capture_guarded(backend,args,timeout,epoch,generation,None)
}
fn capture_guarded(backend:&PathBuf,args:&[&str],timeout:Duration,epoch:&AtomicU64,generation:u64,refresh:Option<(&AtomicU64,u64)>)->Result<String,String>{
    let current=||epoch.load(Ordering::Acquire)==generation && refresh.is_none_or(|(latest,id)|latest.load(Ordering::Acquire)==id);
    if !current(){return Err("Request cancelled".into())}
    let ephemeral=args.contains(&"--paired-ble-id")||args.contains(&"--selected-usb-serial");
    let mut child = Command::new(backend).args(args)
        .stdin(if ephemeral{Stdio::piped()}else{Stdio::null()}).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| format!("Cannot start rmk-status: {e}"))?;
    let (status, bytes, errors) = match read_capture(&mut child, timeout, current) {
        Ok(result) => result,
        Err(error) => {
            finish_child(&mut child);
            return Err(error);
        }
    };
    if !status.success() {
        return Err(format!("rmk-status {status}: {}", String::from_utf8_lossy(&errors).trim()));
    }
    String::from_utf8(bytes).map_err(|e| format!("Backend output is not UTF-8: {e}"))
}

#[cfg(target_os = "linux")]
fn read_capture(
    child: &mut Child, timeout: Duration, current: impl Fn() -> bool,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), String> {
    use std::io::{self, ErrorKind};
    use std::os::fd::AsRawFd;

    fn nonblocking(pipe: &impl AsRawFd) -> Result<(), String> {
        let fd = pipe.as_raw_fd();
        // The pipe is owned here and remains open throughout both calls.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        Ok(())
    }

    fn drain(pipe: &mut impl Read, output: &mut Vec<u8>, limit: usize) -> Result<(), String> {
        let mut chunk = [0; 8192];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => return Ok(()),
                Ok(n) if output.len() + n <= limit => output.extend_from_slice(&chunk[..n]),
                Ok(_) => return Err("Backend response exceeded its size limit".into()),
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.to_string()),
            }
        }
    }

    let mut stdout = child.stdout.take().ok_or("Missing backend stdout")?;
    let mut stderr = child.stderr.take().ok_or("Missing backend stderr")?;
    nonblocking(&stdout)?;
    nonblocking(&stderr)?;
    let (mut output, mut errors) = (Vec::new(), Vec::new());
    let start = Instant::now();
    loop {
        if !current() { return Err("Request cancelled".into()); }
        let status = child.try_wait().map_err(|e| e.to_string())?;
        drain(&mut stdout, &mut output, 8 * 1024 * 1024)?;
        drain(&mut stderr, &mut errors, 128 * 1024)?;
        // Descendants can inherit the pipes. Once the requested child exits,
        // drain available output and drop the pipes without waiting for EOF.
        if let Some(status) = status { return Ok((status, output, errors)); }
        if start.elapsed() >= timeout { return Err("rmk-status request timed out".into()); }
        thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(not(target_os = "linux"))]
fn read_capture(
    child: &mut Child, timeout: Duration, current: impl Fn() -> bool,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), String> {
    let stdout = child.stdout.take().ok_or("Missing backend stdout")?;
    let stderr = child.stderr.take().ok_or("Missing backend stderr")?;
    let read = |mut pipe: Box<dyn Read + Send>| -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let out = thread::spawn(move || read(Box::new(stdout)));
    let err = thread::spawn(move || read(Box::new(stderr)));
    let started = Instant::now();
    let status = loop {
        if !current() { return Err("Request cancelled".into()); }
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if started.elapsed() < timeout => thread::sleep(Duration::from_millis(30)),
            None => return Err("rmk-status request timed out".into()),
        }
    };
    let output = out.join().map_err(|_| "Backend reader failed")?.map_err(|e| e.to_string())?;
    let errors = err.join().map_err(|_| "Backend reader failed")?.map_err(|e| e.to_string())?;
    Ok((status, output, errors))
}

fn finish_child(c:&mut Child){
    let pipe=c.stdin.take();let had_pipe=pipe.is_some();drop(pipe);
    if had_pipe{
        // Ephemeral backend owns socket leases and watches its private stdin.
        // EOF lets it drop leases before process termination.
        let deadline=Instant::now()+Duration::from_secs(2);
        while Instant::now()<deadline {if matches!(c.try_wait(),Ok(Some(_))){return} thread::sleep(Duration::from_millis(20));}
    }
    let _=c.kill();let _=c.wait();
}
fn stop(child: &mut Option<(u64, Child)>) {
    if let Some((_, mut c)) = child.take() {
        finish_child(&mut c);
    }
}
// Preserve exact release proof even when an epoch change reaps the old
// selected USB watcher before the queued reader-transition request arrives.
#[derive(Clone,Debug)]
struct SelectedWatch{generation:u64,serial:String,lease:PathBuf}
struct ReleasedWatch{identity:SelectedWatch,clean:bool}
fn path_absent(path:&std::path::Path)->bool{path.symlink_metadata().is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound)}
fn selected_watch(generation:u64,d:&Device)->Option<SelectedWatch>{
    let serial=d.usb_serial.as_deref().filter(|s|valid_owner_serial(s))?.to_owned();
    let runtime=std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p|p.is_absolute())?;
    let hex=serial.bytes().map(|b|format!("{b:02x}")).collect::<String>();
    Some(SelectedWatch{generation,serial,lease:runtime.join("tmk-rmk").join(format!("enrolled-{hex}.sock"))})
}
fn retire_watch(child:&mut Option<(u64,Child)>,direct:&mut Option<SelectedWatch>,released:&mut Option<ReleasedWatch>){
    let Some((generation,mut c))=child.take()else{return};
    if let Some(identity)=direct.take().filter(|i|i.generation==generation){
        // EOF requests a graceful close. Killing or an unknown exit may reap
        // the process but is never permission to open a second HID claimant.
        let mut clean=false;
        if let Some(stdin)=c.stdin.take(){
            drop(stdin);let deadline=Instant::now()+Duration::from_secs(2);
            while Instant::now()<deadline{
                match c.try_wait(){
                    Ok(Some(status))=>{clean=status.success()&&path_absent(&identity.lease);break},
                    Ok(None)=>thread::sleep(Duration::from_millis(20)),
                    Err(_)=>break
                }
            }
        }
        if !clean{finish_child(&mut c);}
        *released=Some(ReleasedWatch{identity,clean});
    }else{finish_child(&mut c);}
}
fn matching_direct_watch(child:&Option<(u64,Child)>,direct:&Option<SelectedWatch>,d:&Device,previous:u64)->bool{
    child.as_ref().is_some_and(|(g,_)|*g==previous)&&selected_watch(previous,d).zip(direct.as_ref()).is_some_and(|(want,actual)|actual.generation==want.generation&&actual.serial==want.serial&&actual.lease==want.lease)
}
fn consume_release(released:&mut Option<ReleasedWatch>,d:&Device,previous:u64)->bool{
    consume_release_for(released,selected_watch(previous,d))
}
fn consume_release_for(released:&mut Option<ReleasedWatch>,want:Option<SelectedWatch>)->bool{
    // Exactly one transition may consume the evidence; an old generation,
    // different serial, changed runtime or reappearing lease fails closed.
    want.zip(released.take()).is_some_and(|(want,p)|p.clean&&
        p.identity.generation==want.generation&&p.identity.serial==want.serial&&p.identity.lease==want.lease&&path_absent(&want.lease))
}
fn verify_empty_owner(helper:&PathBuf,epoch:&AtomicU64,generation:u64)->Result<(),String>{
    let registry:OwnerRegistry=serde_json::from_str(&capture(helper,&["list"],Duration::from_secs(15),epoch,generation)?).map_err(|e|e.to_string())?;
    let owner:OwnerState=serde_json::from_str(&capture(helper,&["status"],Duration::from_secs(15),epoch,generation)?).map_err(|e|e.to_string())?;
    if let Some(e)=registry.error.as_ref().or(owner.error.as_ref()){return Err(format!("Cannot verify local owners: {e}. Refresh boards."))}
    if !registry.service_available||!owner.service_available{return Err("Cannot verify the local owner service. Check setup and refresh boards.".into())}
    if !registry.profiles.is_empty()||owner.configured||owner.active{return Err("A keyboard owner is already configured or in use. Refresh boards and select its owner.".into())}
    Ok(())
}
// Fresh read-only registry check. Other physical boards keep running; never
// stop a service or infer ownership from the product name alone. The backend
// independently reserves the exact serial lease before USB is opened.
fn verify_usb_unowned(helper:&PathBuf,selected:&Device,epoch:&AtomicU64,generation:u64)->Result<(),String>{
    let serial=selected.usb_serial.as_deref().filter(|s|valid_owner_serial(s)).ok_or("Select a valid enumerated USB serial")?;
    let registry:OwnerRegistry=serde_json::from_str(&capture(helper,&["list"],Duration::from_secs(15),epoch,generation)?).map_err(|e|e.to_string())?;
    if let Some(e)=registry.error.as_ref(){return Err(format!("Cannot verify local owners: {e}. Refresh boards."))}
    if !registry.service_available{return Err("Cannot verify the local owner service. Refresh boards.".into())}
    let mut identities=std::collections::HashSet::new();
    for p in &registry.profiles{
        let identity=ProfileIdentity::from_state(p)?;
        if !p.configured||!identities.insert(identity.serial.clone()){return Err("Invalid or ambiguous local owner registry. Refresh boards.".into())}
        if identity.serial==serial{return Err("This exact USB board is already enrolled. Select its board owner; no direct session was started.".into())}
    }
    if identities.is_empty(){verify_empty_owner(helper,epoch,generation)?;}
    Ok(())
}
// The temporary bound owner is not a service. Only close its private parent
// pipe; never kill it while unlock/write/readback/relock may be active.
// A reaped watcher or cancelled edit exchange is NOT owner teardown proof.
fn stop_temporary_edit(child:&mut Option<(u64,Child,PathBuf)>,events:&UiEventSender){
    if let Some((generation,mut owner,path))=child.take(){
        let tx=events.clone();drop(owner.stdin.take());
        thread::spawn(move||{
            let clean=owner.wait().is_ok_and(|s|s.success())&&path.symlink_metadata().is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound);
            let _=tx.send(Event::DirectEditFinished(generation,clean));
        });
    }
}
fn start_temporary_edit(backend:&PathBuf,d:&Device,helper:&PathBuf,path:&PathBuf,epoch:&AtomicU64,generation:u64)->Result<Child,(String,Option<Child>)>{
    verify_usb_unowned(helper,d,epoch,generation).map_err(|e|(e,None))?;
    if epoch.load(Ordering::Acquire)!=generation{return Err(("Edit session cancelled".into(),None))}
    let serial=d.usb_serial.as_deref().filter(|s|valid_owner_serial(s)).ok_or_else(||("Invalid selected serial".into(),None))?;
    let socket=path.to_str().ok_or_else(||("Edit socket must be UTF-8".into(),None))?;
    if !path.symlink_metadata().is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound){return Err(("Edit socket not proved absent; no takeover attempted".into(),None))}
    let args=["--serve","--socket",socket,"--allow-key-edits","--exact-device","--transport","usb","--device",d.name.as_str(),"--bound-edit-serial",serial,"--temporary-bound-edit"];
    let mut owner=Command::new(backend).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|(format!("Cannot start temporary edit session: {e}"),None))?;
    // The backend reserves the same exact serial lease before opening USB.
    // A refused acquisition returns the child to the worker for EOF + reaping.
    let deadline=Instant::now()+Duration::from_secs(25);
    while Instant::now()<deadline && epoch.load(Ordering::Acquire)==generation{
        if !matches!(owner.try_wait(),Ok(None)){break}
        if path.exists(){
            if let Ok(status)=capture(backend,&["--socket",socket],Duration::from_secs(3),epoch,generation)
                .and_then(|s|serde_json::from_str::<Status>(&s).map_err(|e|e.to_string())){
                if status.connected{
                    let matches=status.error.is_none()&&status.transport.as_deref()==Some("usb")&&status.device.as_deref()==Some(d.name.as_str())&&status.owner_identity.as_deref()==Some(serial)&&
                        status.guarded_single_hid_enabled==Some(true)&&status.edit_session.as_ref().is_some_and(|s|s.valid()&&s.socket==socket&&s.product==d.name&&s.serial==serial&&status.session_generation==Some(s.generation));
                    if !matches{return Err(("Temporary edit owner identity mismatch; no editor opened".into(),Some(owner)))}
                    if let Err(e)=verify_usb_unowned(helper,d,epoch,generation){return Err((e,Some(owner)))}
                    if epoch.load(Ordering::Acquire)!=generation||!matches!(owner.try_wait(),Ok(None)){return Err(("Edit owner changed during acquisition".into(),Some(owner)))}
                    return Ok(owner)
                }
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(("Cannot open guarded USB session. Check the exact selected keyboard and close other configurators for it; no edit attempted.".into(),Some(owner)))
}

fn start_temporary_reader(backend:&PathBuf,d:&Device,helper:&PathBuf,path:&PathBuf,epoch:&AtomicU64,generation:u64)->Result<Child,(String,Option<Child>)>{
    verify_usb_unowned(helper,d,epoch,generation).map_err(|e|(e,None))?;
    if epoch.load(Ordering::Acquire)!=generation{return Err(("Inspection cancelled".into(),None))}
    let serial=d.usb_serial.as_deref().filter(|s|valid_owner_serial(s)).ok_or_else(||("Invalid selected serial".into(),None))?;
    let socket=path.to_str().ok_or_else(||("Inspection socket must be UTF-8".into(),None))?;
    if !path_absent(path){return Err(("Inspection socket was not proved absent; no takeover".into(),None))}
    let args=["--serve","--socket",socket,"--exact-device","--transport","usb","--device",d.name.as_str(),"--temporary-read-serial",serial];
    let mut owner=Command::new(backend).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|(format!("Cannot start read-only inspection: {e}"),None))?;
    let deadline=Instant::now()+Duration::from_secs(25);
    while Instant::now()<deadline&&epoch.load(Ordering::Acquire)==generation{
        if !matches!(owner.try_wait(),Ok(None)){break}
        if path.exists(){
            if let Ok(status)=capture(backend,&["--socket",socket],Duration::from_secs(3),epoch,generation)
                .and_then(|s|serde_json::from_str::<Status>(&s).map_err(|e|e.to_string())){
                if status.connected{
                    let matches=status.error.is_none()&&status.transport.as_deref()==Some("usb")&&status.device.as_deref()==Some(d.name.as_str())&&status.owner_identity.as_deref()==Some(serial)&&
                        status.guarded_single_hid_enabled==Some(false)&&status.edit_session.is_none()&&status.session_generation==Some(1);
                    if !matches{return Err(("Inspection identity or read-only capability changed; no reader opened".into(),Some(owner)))}
                    if let Err(e)=verify_usb_unowned(helper,d,epoch,generation){return Err((e,Some(owner)))}
                    if epoch.load(Ordering::Acquire)!=generation||!matches!(owner.try_wait(),Ok(None)){return Err(("Inspection cancelled during acquisition".into(),Some(owner)))}
                    return Ok(owner)
                }
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(("Cannot open read-only inspection. Check the exact selected keyboard and its connection.".into(),Some(owner)))
}

#[cfg(target_os="linux")]
fn stop_take_control(child:&mut Option<(u64,Child,PathBuf)>,events:&UiEventSender){
    if let Some((generation,mut helper,path))=child.take(){
        let tx=events.clone();drop(helper.stdin.take());
        thread::spawn(move||{
            // Exit alone is not enough. The helper returns nonzero if it
            // could not prove its child shut down; the fresh socket must be
            // absent. Never free an edit/firmware fence on uncertain teardown.
            let clean=helper.wait().is_ok_and(|s|s.success())&&path.symlink_metadata().is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound);
            let _=tx.send(Event::TakeControlFinished(generation,clean));
        });
    }
}
fn worker(backend: PathBuf, requests: Receiver<Request>, events: UiEventSender, epoch: Arc<AtomicU64>,latest_refresh:Arc<AtomicU64>,_ctx:egui::Context) {
    let mut child = None;
    let mut direct_watch=None;
    let mut released_watch=None;
    let mut temporary_edit:Option<(u64,Child,PathBuf)>=None;
    #[cfg(target_os="linux")] let mut take_control_child:Option<(u64,Child,PathBuf)>=None;
    loop {
        match requests.recv_timeout(Duration::from_millis(150)) {
            Ok(Request::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                retire_watch(&mut child,&mut direct_watch,&mut released_watch);stop_temporary_edit(&mut temporary_edit,&events);
                #[cfg(target_os="linux")] stop_take_control(&mut take_control_child,&events);
                break;
            }
            Ok(Request::Stop) => {retire_watch(&mut child,&mut direct_watch,&mut released_watch);stop_temporary_edit(&mut temporary_edit,&events);#[cfg(target_os="linux")] stop_take_control(&mut take_control_child,&events);},
            Ok(Request::Discover(generation)) => {
                if epoch.load(Ordering::Acquire) != generation { continue; }
                retire_watch(&mut child,&mut direct_watch,&mut released_watch);stop_temporary_edit(&mut temporary_edit,&events);
                #[cfg(target_os="linux")] stop_take_control(&mut take_control_child,&events);
                let r = capture(&backend, &["--list"], Duration::from_secs(20), &epoch, generation)
                    .and_then(|s| serde_json::from_str::<Discovery>(&s).map_err(|e| e.to_string()));
                let _ = events.send(Event::Devices(generation, r));
            }
            Ok(Request::OwnerRead(generation,id,helper,kind,ticket,retry))=>{
                let result=owner_read_capture(&helper,&kind,&epoch,generation,&ticket,id,retry);
                let _=events.send(Event::OwnerRead(generation,id,kind,result));
            }
            Ok(Request::Owner(generation,helper,action))=>{
                if epoch.load(Ordering::Acquire)!=generation{
                    // No side effect was attempted. Under the transfer feature
                    // settle the queued operation even when generation is stale.
                    {
                        let _=if matches!(action,OwnerAction::InspectSerialLease{..}|OwnerAction::ArchiveSerialLease{..}){
                            events.send(Event::SerialLease(generation,Err("Obsolete queued operation".into())))
                        }else if matches!(action,OwnerAction::List|OwnerAction::Pin(_)){
                            events.send(Event::Registry(generation,Err("Obsolete queued operation".into())))
                        }else{events.send(Event::Owner(generation,Err("Obsolete queued operation".into())))};
                    }
                    continue
                }
                // Explicit GUI selection invokes the local helper as argv;
                // no shell and no direct Rynk transport claim.
                // Once explicitly confirmed, let the archive finish its atomic rename
                // and final kernel check even if the UI closes.
                let archive_epoch=AtomicU64::new(generation);
                let active_epoch=if matches!(action,OwnerAction::ArchiveSerialLease{..}){&archive_epoch}else{&*epoch};
                let raw=capture(&helper,&action.args(),Duration::from_secs(60),active_epoch,generation);
                if matches!(action,OwnerAction::InspectSerialLease{..}|OwnerAction::ArchiveSerialLease{..}){
                    let result=raw.and_then(|s|serde_json::from_str::<SerialLeaseReview>(&s).map_err(|e|format!("Invalid selected lease response: {e}")));
                    let _=events.send(Event::SerialLease(generation,result));
                }else if matches!(action,OwnerAction::List|OwnerAction::Pin(_)){
                    let result=raw.and_then(|s|serde_json::from_str::<OwnerRegistry>(&s).map_err(|e|format!("Invalid board registry response: {e}")));
                    let _=events.send(Event::Registry(generation,result));
                }else{
                    let result=raw.and_then(|s|serde_json::from_str::<OwnerState>(&s).map_err(|e|format!("Invalid owner helper response: {e}")));
                    let _=events.send(Event::Owner(generation,result));
                }
            }
            #[cfg(target_os="linux")]
            Ok(Request::Edit(generation,path,request))=>{
                if epoch.load(Ordering::Acquire)!=generation {
                    #[cfg(feature="first-flash-beta")]
                    let _=events.send(Event::Edit(generation,request.request_id(),Err("Obsolete queued operation".into())));
                    continue
                }
                let id=request.request_id();
                let result=editor_transport::exchange(&path,&request,||epoch.load(Ordering::Acquire)!=generation);
                let _=events.send(Event::Edit(generation,id,result));
            }
            #[cfg(target_os="linux")]
            Ok(Request::ComboEdit(generation,path,request))=>{
                let id=request.request_id();
                let result=if epoch.load(Ordering::Acquire)!=generation{Err("Obsolete queued behavior operation".into())}
                    else{editor_transport::exchange_behavior(&path,&request,||epoch.load(Ordering::Acquire)!=generation)};
                let _=events.send(Event::ComboEdit(generation,id,result));
            },
            #[cfg(target_os="linux")]
            Ok(Request::ReadBehaviors(generation,id,path))=>{
                if epoch.load(Ordering::Acquire)!=generation{continue}
                let result=path.to_str().ok_or("Selected socket unavailable".to_string()).and_then(|p|
                    capture(&backend,&["--socket",p,"--behaviors"],Duration::from_secs(45),&epoch,generation)
                        .map_err(|_|"Couldn’t read behavior from the selected owner".into()))
                    .and_then(|raw|behavior_inspector::Snapshot::parse(&raw));
                let _=events.send(Event::Behaviors(generation,id,result));
            },
            Ok(Request::RefreshShared(generation, request_id, path)) => {
                if epoch.load(Ordering::Acquire) != generation || latest_refresh.load(Ordering::Acquire)!=request_id { continue; }
                // A shared layout read is another socket subscriber, not a
                // second physical claimant or a restart of the live watch.
                let target=Target::Shared(path);
                let result=target.backend_args().and_then(|mut args|{
                    args.push("--layout");
                    capture_guarded(&backend,&args,Duration::from_secs(45),&epoch,generation,Some((&latest_refresh,request_id)))
                        .and_then(|s|serde_json::from_str::<LayoutReply>(&s).map_err(|e|e.to_string()))
                });
                let _=events.send(Event::SharedLayout(generation,request_id,result));
            }
            Ok(Request::Connect(generation, target)) => {
                if epoch.load(Ordering::Acquire) != generation {
                    if let Target::GuardedUsb(_,_,path)=&target{let clean=path_absent(path);let _=events.send(Event::DirectEditFinished(generation,clean));}
                    if let Target::ReaderUsb(d,_,path,previous)=&target{
                        if matching_direct_watch(&child,&direct_watch,d,*previous){retire_watch(&mut child,&mut direct_watch,&mut released_watch);}
                        let clean=consume_release(&mut released_watch,d,*previous)&&path_absent(path);
                        let _=events.send(Event::DirectEditFinished(generation,clean));
                    }
                    #[cfg(target_os="linux")] if matches!(target,Target::TakeControl(..)){let _=events.send(Event::TakeControlFinished(generation,true));}
                    continue;
                }
                if let Target::ReaderUsb(d,_,_,previous)=&target{
                    if child.is_some()&&!matching_direct_watch(&child,&direct_watch,d,*previous){
                        let _=events.send(Event::InvalidStatus(generation,"Previous viewer identity changed; inspection not opened".into()));
                        let _=events.send(Event::DirectEditFinished(generation,false));continue
                    }
                }
                if matches!(&target,Target::ReaderUsb(..))&&temporary_edit.is_some(){
                    let _=events.send(Event::InvalidStatus(generation,"Previous temporary owner is still active; inspection not opened".into()));
                    let _=events.send(Event::DirectEditFinished(generation,false));continue
                }
                #[cfg(target_os="linux")]
                if matches!(&target,Target::ReaderUsb(..))&&take_control_child.is_some(){
                    let _=events.send(Event::InvalidStatus(generation,"Previous Edit connection is still active; inspection not opened".into()));
                    let _=events.send(Event::DirectEditFinished(generation,false));continue
                }
                retire_watch(&mut child,&mut direct_watch,&mut released_watch);stop_temporary_edit(&mut temporary_edit,&events);
                #[cfg(target_os="linux")] stop_take_control(&mut take_control_child,&events);
                if let Target::ReaderUsb(d,helper,path,previous)=&target{
                    if !consume_release(&mut released_watch,d,*previous){
                        let _=events.send(Event::InvalidStatus(generation,"Previous read-only connection did not close cleanly. Check the selected keyboard before inspecting.".into()));
                        let _=events.send(Event::DirectEditFinished(generation,false));continue
                    }
                    match start_temporary_reader(&backend,d,helper,path,&epoch,generation){
                        Ok(owner)=>temporary_edit=Some((generation,owner,path.clone())),
                        Err((error,owner))=>{
                            let _=events.send(Event::InvalidStatus(generation,error));
                            if let Some(owner)=owner{temporary_edit=Some((generation,owner,path.clone()));stop_temporary_edit(&mut temporary_edit,&events);}
                            else{let _=events.send(Event::DirectEditFinished(generation,path_absent(path)));}
                            continue
                        }
                    }
                }else{released_watch=None;}
                #[cfg(target_os="linux")]
                if let Target::TakeControl(choice,token,helper,path)=&target{
                    match take_control::acquire(&backend,helper,choice,token,path,&epoch,generation){
                        Ok((owner,session))=>{
                            take_control_child=Some((generation,owner,path.clone()));
                            if events.send(Event::TakeControlAcquired(generation,session)).is_err(){stop_take_control(&mut take_control_child,&events);continue}
                        }
                        Err((error,owner))=>{
                            let _=events.send(Event::InvalidStatus(generation,error));
                            if let Some(owner)=owner{take_control_child=Some((generation,owner,path.clone()));stop_take_control(&mut take_control_child,&events);}
                            else {let _=events.send(Event::TakeControlFinished(generation,true));}
                            continue
                        }
                    }
                }
                if let Target::GuardedUsb(d,helper,path)=&target {
                    match start_temporary_edit(&backend,d,helper,path,&epoch,generation){
                        Ok(owner)=>temporary_edit=Some((generation,owner,path.clone())),
                        Err((error,owner))=>{
                            let _=events.send(Event::InvalidStatus(generation,error));
                            if let Some(owner)=owner{temporary_edit=Some((generation,owner,path.clone()));stop_temporary_edit(&mut temporary_edit,&events);}
                            else{let clean=path.symlink_metadata().is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound);let _=events.send(Event::DirectEditFinished(generation,clean));}
                            continue
                        }
                    }
                }
                if let Target::PairedBle(_,helper)=&target {
                    if let Err(e)=verify_empty_owner(helper,&epoch,generation){let _=events.send(Event::InvalidStatus(generation,e));continue}
                }
                if let Target::SelectedUsb(d,helper)=&target{
                    if let Err(e)=verify_usb_unowned(helper,d,&epoch,generation){let _=events.send(Event::InvalidStatus(generation,e));continue}
                }
                let mut shared = match target.backend_args() {
                    Ok(args) => args,
                    Err(e) => { let _ = events.send(Event::Error(generation, e)); continue; }
                };
                // A direct physical session is reaped before watch starts.
                // Shared watch starts first; the GUI requests a layout only
                // after the owner has verified a live session identity.
                let mut paired_identity=None;
                if matches!(&target,Target::Direct(_)|Target::PairedBle(_,_)|Target::SelectedUsb(_,_)) {
                    let mut args = shared.to_vec();
                    args.push("--layout");
                    let layout = capture(&backend, &args, Duration::from_secs(45), &epoch, generation)
                        .and_then(|s| serde_json::from_str::<LayoutReply>(&s).map_err(|e| e.to_string()));
                    if epoch.load(Ordering::Acquire) != generation { continue; }
                    if matches!(&target,Target::PairedBle(_,_)){
                        let valid=layout.as_ref().ok().filter(|r|r.connected).and_then(|r|Some((r.direct_serial.as_deref().filter(|x|valid_owner_serial(x))?.to_owned(),r.device.as_ref().filter(|p|!p.is_empty())?.clone())));
                        if valid.is_none(){
                            let msg=match &layout {Err(e)=>e.clone(),Ok(r)=>r.error.clone().unwrap_or("Paired Bluetooth returned no valid identity".into())};
                            let _=events.send(Event::InvalidStatus(generation,msg));continue;
                        }
                        paired_identity=valid;
                    }
                    if let Target::SelectedUsb(d,helper)=&target{
                        let valid=layout.as_ref().ok().is_some_and(|r|r.connected&&r.device.as_deref()==Some(d.name.as_str())&&r.transport.as_deref()==Some("usb")&&r.direct_serial==d.usb_serial);
                        if !valid{
                            let msg=match &layout{Err(e)=>e.clone(),Ok(r)=>r.error.clone().unwrap_or("USB identity changed or layout was unavailable. Check the exact selected keyboard, close its other configuration sessions, and scan again.".into())};
                            let _=events.send(Event::InvalidStatus(generation,msg));continue
                        }
                        if let Err(e)=verify_usb_unowned(helper,d,&epoch,generation){let _=events.send(Event::InvalidStatus(generation,e));continue}
                    }
                    let _ = events.send(Event::Layout(generation, layout));
                }
                if let Some((serial,product))=paired_identity.as_ref(){
                    if let Target::PairedBle(_,helper)=&target{if let Err(e)=verify_empty_owner(helper,&epoch,generation){let _=events.send(Event::InvalidStatus(generation,e));continue}}
                    shared.extend(["--expected-serial",serial.as_str(),"--expected-product",product.as_str()]);
                }
                let result = Command::new(&backend).args(shared).arg("--watch")
                    .stdin(if matches!(&target,Target::PairedBle(_, _)|Target::SelectedUsb(_, _)){Stdio::piped()}else{Stdio::null()}).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
                match result {
                    Ok(mut c) => {
                        let stdout = c.stdout.take().expect("piped stdout");
                        let stderr = c.stderr.take().expect("piped stderr");
                        let tx = events.clone();
                        thread::spawn(move || {
                            for line in BufReader::new(stdout).lines() {
                                match line {
                                    Ok(line) => match serde_json::from_str::<Status>(&line) {
                                        Ok(s) => {
                                            if tx.send(Event::Status(generation, s)).is_err() { break; }
                                        }
                                        Err(e) => { let _ = tx.send(Event::InvalidStatus(generation, format!("Invalid status JSON: {e}"))); break; }
                                    },
                                    Err(e) => { let _ = tx.send(Event::InvalidStatus(generation,format!("Status stream I/O or UTF-8 error: {e}"))); break; }
                                }
                            }
                            // EOF itself is terminal even if backend still
                            // lives. GUI invalidates layout and epoch, worker
                            // reaps child without waiting for try_wait.
                            let _=tx.send(Event::Ended(generation));
                        });
                        let tx = events.clone();
                        thread::spawn(move || {
                            let mut limiter=read_recovery::DiagnosticLimiter::default();
                            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                                if !limiter.admit(Instant::now()){continue}
                                // Diagnostic output is not a status transition or command completion.
                                // Never let noisy stderr backpressure the critical event queue.
                                match tx.try_send(Event::BackendDiagnostic(generation,line.chars().take(512).collect())){
                                    Ok(())|Err(mpsc::TrySendError::Full(_))=>{},Err(mpsc::TrySendError::Disconnected(_))=>break
                                }
                            }
                        });
                        direct_watch=if let Target::SelectedUsb(d,_)=&target{selected_watch(generation,d)}else{None};
                        child = Some((generation, c));
                    }
                    Err(e) => { #[cfg(target_os="linux")] if matches!(&target,Target::TakeControl(..)){let _=events.send(Event::InvalidStatus(generation,format!("Cannot start Edit monitor: {e}")));stop_take_control(&mut take_control_child,&events);continue} if matches!(target,Target::GuardedUsb(..)|Target::ReaderUsb(..)){let _=events.send(Event::InvalidStatus(generation,format!("Cannot start temporary monitor: {e}")));stop_temporary_edit(&mut temporary_edit,&events);}else{let _=events.send(Event::Error(generation, format!("Cannot start monitor: {e}")));} }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if child.as_ref().is_some_and(|(g,_)| epoch.load(Ordering::Acquire) != *g) { retire_watch(&mut child,&mut direct_watch,&mut released_watch); }
        if temporary_edit.as_ref().is_some_and(|(g,_,_)|epoch.load(Ordering::Acquire)!=*g){stop_temporary_edit(&mut temporary_edit,&events)}
        #[cfg(target_os="linux")] {
            if take_control_child.as_ref().is_some_and(|(g,_,_)|epoch.load(Ordering::Acquire)!=*g){stop_take_control(&mut take_control_child,&events);}
            if let Some((g,c,_))=take_control_child.as_mut(){if !matches!(c.try_wait(),Ok(None)){let generation=*g;let _=events.send(Event::InvalidStatus(generation,"Edit connection ended. Checking the saved read-only connection.".into()));stop_take_control(&mut take_control_child,&events);}}
        }
        if let Some((generation,c,_))=temporary_edit.as_mut(){if !matches!(c.try_wait(),Ok(None)){let g=*generation;stop_temporary_edit(&mut temporary_edit,&events);let _=events.send(Event::Ended(g));}}
        if let Some((generation, c)) = child.as_mut() {
            if matches!(c.try_wait(), Ok(Some(_)) | Err(_)) {
                let _ = events.send(Event::Ended(*generation));
                retire_watch(&mut child,&mut direct_watch,&mut released_watch);
            }
        }
    }
}

fn valid_owner_serial(serial:&str)->bool{
    serial.len()<=32 && serial.bytes().all(|b|b.is_ascii_graphic()) &&
        serial.strip_prefix("rynk:").is_some_and(|id|!id.is_empty()&&!id.eq_ignore_ascii_case("RMK"))
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct SharedIdentity {
    product:String,
    transport:String,
    owner:Option<String>,
    generation:Option<u64>,
}
impl SharedIdentity {
    fn live(product:Option<&str>,transport:Option<&str>,owner:Option<&str>,generation:Option<u64>)->Result<Self,String>{
        let product=product.filter(|s|!s.is_empty()).ok_or("Missing shared product")?;
        let transport=transport.filter(|s|matches!(*s,"usb"|"ble")).ok_or("Missing or invalid shared transport")?;
        if !matches!((owner,generation),(None,None)|(Some(_),Some(_))) ||
            owner.is_some_and(|s|!valid_owner_serial(s)) || generation==Some(0) {
            return Err("Incomplete enrolled owner identity".into())
        }
        Ok(Self{product:product.into(),transport:transport.into(),owner:owner.map(str::to_owned),generation})
    }
    fn transition(&self,next:&Self)->Result<bool,String>{
        if self.product!=next.product || self.owner!=next.owner {
            return Err("Shared owner identity changed; viewer stopped".into())
        }
        match (self.generation,next.generation) {
            (None,None) if self.transport==next.transport=>Ok(false),
            (Some(a),Some(b)) if b>a=>Ok(true),
            (Some(a),Some(b)) if a==b && self.transport==next.transport=>Ok(false),
            _=>Err("Shared owner generation/transport changed without a matching enrollment; viewer stopped".into())
        }
    }
    fn status(s:&Status)->Result<Self,String>{
        Self::live(s.device.as_deref(),s.transport.as_deref(),s.owner_identity.as_deref(),s.session_generation)
    }
    fn layout(r:&LayoutReply)->Result<Self,String>{
        Self::live(r.device.as_deref(),r.transport.as_deref(),r.owner_identity.as_deref(),r.session_generation)
    }
}

// Track actual queued/running owner/editor operations independently of UI
// busy or generation; reset_session must not clear unresolved mutations.
#[cfg(all(target_os="linux",feature="first-flash-beta"))]
struct FirmwareMutationFence(Option<usize>);
#[cfg(all(target_os="linux",feature="first-flash-beta"))]
impl Default for FirmwareMutationFence{fn default()->Self{Self(Some(0))}}
#[cfg(all(target_os="linux",feature="first-flash-beta"))]
impl FirmwareMutationFence{
    fn submitted(&mut self){self.0=self.0.and_then(|n|n.checked_add(1));}
    fn settled(&mut self){self.0=self.0.and_then(|n|n.checked_sub(1));}
    fn clear(&self)->bool{self.0==Some(0)}
}
// Only a previously verified managed read-only viewer can reopen its exact
// socket. Keep the last identity through a reconnect, never preserve geometry.
struct SharedWatchRecovery {
    profile:ProfileIdentity,
    identity:SharedIdentity,
    attempts:u8,
    due:Option<Instant>,
    started:Option<Instant>,
    verified_since:Option<Instant>,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum ConnectionFault { Permission, Busy, Other }
impl ConnectionFault{
    fn from_diagnostic(error:&str)->Self{
        let e=error.to_ascii_lowercase();
        if ["permission denied","access denied","errno 13","os error 13"].iter().any(|s|e.contains(*s)){Self::Permission}
        else if ["resource busy","interface busy","errno 16","os error 16"].iter().any(|s|e.contains(*s)){Self::Busy}
        else{Self::Other}
    }
    fn message(self)->&'static str{match self{
        Self::Permission=>"Keyboard access is blocked by device permissions. Check USB access, then choose the keyboard again.",
        Self::Busy=>"Another app is using this keyboard. Close that connection, then choose the keyboard again.",
        Self::Other=>"Couldn’t open the keyboard connection. Choose it again.",
    }}
}
struct UsbReplug {device:Device,seen_absent:bool}
struct Desktop {
    theme:bench::ThemeUi,
    tx: Sender<Request>,
    rx: Receiver<Event>,
    worker: Option<thread::JoinHandle<()>>,
    epoch: Arc<AtomicU64>,
    generation: u64,
    devices: Vec<Device>,
    auto_discovery: discovery_refresh::Refresh,
    usb_replug: Option<UsbReplug>,
    usb_reconnecting: bool,
    #[cfg(target_os="linux")]remembered: remembered_ui::Client,
    #[cfg(target_os="linux")]remember_intent: Option<u64>,
    errors: Vec<String>,
    technical_notes: read_recovery::TechnicalNotes,
    layout_recovery: read_recovery::ReadRecovery<(u64,SharedIdentity,PathBuf)>,
    layout_retry_permitted: bool,
    owner_read_ticket:Arc<AtomicU64>,
    owner_read_pending:Option<(u64,OwnerRead)>,
    owner_other_pending:usize,
    watch_recovery:Option<SharedWatchRecovery>,
    selected: Option<Device>,
    socket: Option<PathBuf>,
    shared_identity: Option<SharedIdentity>,
    announced_owner:Option<(String,String)>,
    latest_refresh:Arc<AtomicU64>,
    helper:Option<PathBuf>,
    owner_state:Option<OwnerState>,
    registry:Option<OwnerRegistry>,
    selected_profile:Option<String>,
    expected_profile:Option<ProfileIdentity>,
    pending_enrollment:Option<PendingEnrollment>,
    launch_profile:Option<String>,
    adding_board:bool,
    enrollment_alias:String,
    enrollment_usb:Option<usize>,
    serial_lease_review:Option<SerialLeaseReview>,
    recovering_usb:Option<UsbChoice>,
    usb_readiness:UsbReadiness,
    pending_usb_edit:Option<UsbChoice>,
    #[cfg(target_os="linux")] direct_edit_pending:Option<(u64,UsbChoice,PathBuf)>,
    #[cfg(target_os="linux")] direct_owner_readonly:bool,
    #[cfg(target_os="linux")] reader_opening:bool,
    #[cfg(target_os="linux")] direct_edit_uncertain:bool,
    #[cfg(target_os="linux")] direct_edit_recheck:bool,
    #[cfg(target_os="linux")] direct_edit_readiness:UsbReadiness,
    #[cfg(target_os="linux")] take_control_readiness:take_control::Readiness,
    #[cfg(target_os="linux")] takeover_pending:Option<(u64,ProfileIdentity,PathBuf)>,
    #[cfg(target_os="linux")] takeover_uncertain:bool,
    #[cfg(target_os="linux")] takeover_recheck:bool,
    #[cfg(target_os="linux")] acquired_edit_session:Option<editor_state::Session>,
    enrollment_ble:Option<usize>,
    enrollment_confirmed:bool,
    ephemeral_ble:bool,
    ephemeral_usb:bool,
    ephemeral_edit:Option<(String,String)>,
    ephemeral_reader:Option<(String,String)>,
    ephemeral_serial:Option<String>,
    refresh_seq:u64,
    pending_refresh:Option<u64>,
    status: Option<Status>,
    layer_usage: analytics::LayerUsage,
    wpm_history: wpm_history::History,
    status_received: Option<Instant>,
    device_rail: bool,
    desktop_rail_collapsed:bool,
    live_key_preview:live_key_preview::Preview,
    practice_open: bool,
    practice: practice::Practice,
    game_open: bool,
    game: key_course::GameView,
    agent_cli: Option<PathBuf>,
    agent_schema: Option<AgentSchema>,
    route_tx:UiEventSender,
    latest_route:Arc<AtomicU64>,
    route_seq:u64,
    training:TrainingState,
    maintenance: maintenance::PanelState,
    #[cfg(all(target_os="linux",feature="factory-source-beta"))]
    factory_project: Option<factory_ui::FactoryPanel>,
    diagnostics: maintenance_diagnostics::PanelState,
    wiring_guide: wiring_guide::PanelState,
    #[cfg(all(target_os="linux",feature="first-flash-beta"))]
    firmware_transfer: first_flash_gui::PanelState,
    #[cfg(all(target_os="linux",feature="first-flash-beta"))]
    firmware_mutations: FirmwareMutationFence,
    layout: Option<LayoutReply>,
    layout_error: Option<String>,
    layout_stale: bool,
    busy: bool,
    monitoring: bool,
    variant: usize,
    preview_layer: Option<usize>,
    search: SearchState,
    selected_key: Option<(usize,usize,usize)>,
    #[cfg(target_os="linux")]
    editor:editor_dialog::Dialog,
    #[cfg(target_os="linux")]
    edit_guide_open: bool,
    #[cfg(target_os="linux")]
    key_edit_intent:Option<key_edit_intent::Intent>,
    #[cfg(target_os="linux")]
    key_edit_notice:Option<&'static str>,
    #[cfg(target_os="linux")]
    editor_layout_revision:u64,
    #[cfg(target_os="linux")]
    editor_highlight:Option<(editor_state::Selection,serde_json::Value)>,
    #[cfg(target_os="linux")]
    editor_reopen:Option<editor_state::Selection>,
    #[cfg(target_os="linux")]
    behavior_panel:behavior_inspector::Panel,
    #[cfg(target_os="linux")]
    combo_panel:combo_editor::Panel,
}
impl Desktop {
    fn new(backend: PathBuf, socket: Option<PathBuf>, profile:Option<String>,ctx:egui::Context) -> Self {
        let theme=bench::ThemeUi::new(&ctx);
        let helper=if socket.is_none(){find_owner_helper(&backend)}else{None};
        let (tx, requests) = mpsc::channel();
        let wake=egui_wake(ctx.clone());
        let (events, rx) = event_channel_with_wake(Some(wake.clone()));
        let route_tx=events.clone();
        let schema_tx = events.clone();
        thread::spawn(move || {
            let schema = load_agent_cli();
            let _ = schema_tx.send(Event::AgentSchema(schema));
        });
        let epoch = Arc::new(AtomicU64::new(0));
        let worker_epoch = Arc::clone(&epoch);
        let latest_refresh=Arc::new(AtomicU64::new(0));
        let worker_refresh=Arc::clone(&latest_refresh);
        let latest_route=Arc::new(AtomicU64::new(0));
        let auto_discovery=discovery_refresh::Refresh::new(backend.clone());
        #[cfg(target_os="linux")]let remembered=remembered_ui::Client::new(ctx.clone());
        let worker = Some(thread::spawn(move || worker(backend, requests, events, worker_epoch,worker_refresh,ctx)));
        let mut this = Self { theme,tx, rx, worker, epoch, generation: 0, devices: Vec::new(), auto_discovery, usb_replug:None,usb_reconnecting:false,#[cfg(target_os="linux")]remembered,#[cfg(target_os="linux")]remember_intent:None,errors: Vec::new(),technical_notes:read_recovery::TechnicalNotes::default(),layout_recovery:read_recovery::ReadRecovery::default(),layout_retry_permitted:false,owner_read_ticket:Arc::new(AtomicU64::new(0)),owner_read_pending:None,owner_other_pending:0,watch_recovery:None,
            selected: None, socket, shared_identity:None, announced_owner:None,latest_refresh,helper,owner_state:None,
            registry:None,selected_profile:None,expected_profile:None,pending_enrollment:None,launch_profile:profile,adding_board:false,enrollment_alias:String::new(),
            enrollment_usb:None,serial_lease_review:None,recovering_usb:None,usb_readiness:UsbReadiness::with_wake(wake.clone()),pending_usb_edit:None,
             #[cfg(target_os="linux")] direct_edit_pending:None,
             #[cfg(target_os="linux")] direct_owner_readonly:false,
             #[cfg(target_os="linux")] reader_opening:false,
             #[cfg(target_os="linux")] direct_edit_uncertain:false,
             #[cfg(target_os="linux")] direct_edit_recheck:false,
             #[cfg(target_os="linux")] direct_edit_readiness:UsbReadiness::with_wake(wake.clone()),
             #[cfg(target_os="linux")] take_control_readiness:take_control::Readiness::with_wake(wake.clone()),
             #[cfg(target_os="linux")] takeover_pending:None,
             #[cfg(target_os="linux")] takeover_uncertain:false,
             #[cfg(target_os="linux")] takeover_recheck:false,
             #[cfg(target_os="linux")] acquired_edit_session:None,
             enrollment_ble:None,enrollment_confirmed:false,ephemeral_ble:false,ephemeral_usb:false,ephemeral_edit:None,ephemeral_reader:None,ephemeral_serial:None,refresh_seq:0,pending_refresh:None,
            status: None, layer_usage: analytics::LayerUsage::default(), wpm_history: wpm_history::History::default(), status_received: None, device_rail: false,desktop_rail_collapsed:false,live_key_preview:live_key_preview::Preview::default(), practice_open: false, practice: practice::Practice::default(), game_open:false, game:key_course::GameView::default(), agent_cli: None, agent_schema: None,
            route_tx,latest_route,route_seq:0,training:TrainingState::default(),
            maintenance: maintenance::PanelState::with_wake(wake.clone()),
            #[cfg(all(target_os="linux",feature="factory-source-beta"))]
            factory_project: None, diagnostics: maintenance_diagnostics::PanelState::default(), wiring_guide: wiring_guide::PanelState::default(), layout: None, layout_error: None, layout_stale: false, busy: false,
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            firmware_transfer: first_flash_gui::PanelState::default(),
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            firmware_mutations:FirmwareMutationFence::default(),
            monitoring: false, variant: 0, preview_layer: None, search: SearchState::default(), selected_key: None,
            #[cfg(target_os="linux")]
            editor:editor_dialog::Dialog::default(),
            #[cfg(target_os="linux")]
            edit_guide_open: false,
            #[cfg(target_os="linux")] key_edit_intent:None,
            #[cfg(target_os="linux")] key_edit_notice:None,
            #[cfg(target_os="linux")]
            editor_layout_revision:0,
            #[cfg(target_os="linux")]
            editor_highlight:None,
            #[cfg(target_os="linux")]
            editor_reopen:None,
            #[cfg(target_os="linux")]
            behavior_panel:behavior_inspector::Panel::default(),
            #[cfg(target_os="linux")]
            combo_panel:combo_editor::Panel::default(),
        };
        if this.socket.is_some(){this.connect_shared();}
        else if this.helper.is_some(){this.owner_action(OwnerAction::List);}
        else if this.launch_profile.is_some(){this.errors.push("A profile requires the installed TMK owner helper; no direct connection attempted".into());}
        else{this.discover();}
        this
    }
    // Keep a bounded fallback for the only screen proven quiescent.
    // Discovery and event delivery are independently scheduled. Never infer
    // that lack of focus means it is safe to delay an active operation.
    fn empty_idle_view(&self)->bool {
        if !self.discovery_quiescent() || self.monitoring || self.selected.is_some() ||
            self.socket.is_some() || self.status.is_some() || self.layout.is_some() ||
            !self.devices.is_empty() || self.usb_replug.is_some() || self.usb_reconnecting ||
            self.selected_profile.is_some() || self.expected_profile.is_some() ||
            self.launch_profile.is_some() || self.adding_board || self.enrollment_usb.is_some() ||
            self.enrollment_ble.is_some() || self.pending_usb_edit.is_some() ||
            self.usb_readiness.job.is_some() || self.serial_lease_review.is_some() ||
            self.ephemeral_usb || self.ephemeral_ble || self.ephemeral_reader.is_some() ||
            self.practice_open || self.wiring_guide.open || self.training.pending ||
            self.owner_read_pending.is_some() || self.owner_other_pending!=0 ||
            self.layout_recovery.pending() || self.watch_recovery.is_some() ||
            self.registry.as_ref().is_some_and(|r|!r.profiles.is_empty()) ||
            self.owner_state.as_ref().is_some_and(|o|o.configured||o.active) {return false}
        #[cfg(target_os="linux")]
        if self.remember_intent.is_some() || self.remembered.busy() || !self.remembered.records().is_empty() ||
            self.direct_edit_readiness.job.is_some() || self.direct_edit_uncertain ||
            self.takeover_uncertain || self.acquired_edit_session.is_some() ||
            self.direct_owner_readonly || self.reader_opening || self.editor_reopen.is_some() {return false}
        true
    }
    fn workbench_poll_interval(&self,backlog:bool,focused:bool)->Duration{
        if !backlog && self.empty_idle_view(){Duration::from_secs(if focused{2}else{5})}
        else {frame_poll_interval(backlog,focused)}
    }
    fn schedule_recovery_repaint(&self,ctx:&egui::Context,now:Instant){
        let mut due=self.layout_recovery.next_deadline();
        if let Some(state)=self.watch_recovery.as_ref(){
            for candidate in [state.due,state.started.filter(|_|self.status.is_none()).map(|t|t+Duration::from_secs(5)),state.verified_since.map(|t|t+Duration::from_secs(10))].into_iter().flatten(){
                due=Some(due.map_or(candidate,|old|old.min(candidate)));
            }
        }
        if let Some(due)=due{ctx.request_repaint_after(due.saturating_duration_since(now));}
    }
    fn diagnostic_snapshot(&self,layer:Option<usize>)->Option<maintenance_diagnostics::Snapshot>{
        let status=self.status.as_ref().filter(|s|s.connected)?;
        let reply=self.layout.as_ref().filter(|r|r.connected&&!self.layout_stale)?;
        if status.device.is_none()||status.device!=reply.device||status.transport!=reply.transport||
            status.owner_identity!=reply.owner_identity||status.session_generation!=reply.session_generation||
            status.direct_serial!=reply.direct_serial{return None;}
        maintenance_diagnostics::Snapshot::capture(reply.layout.as_ref()?,reply.keymap.as_ref()?,
            (self.generation,status.session_generation),layer.or(status.layer)?,reply.device.as_deref()).ok()
    }
    fn reset_session(&mut self) {
        self.live_key_preview.stop();
        self.cancel_usb_replug();
        #[cfg(target_os="linux")]{self.remember_intent=None;}
        self.game_open=false;self.game.clear();
        self.latest_route.fetch_add(1,Ordering::AcqRel);
        self.training=TrainingState::default();
        self.layer_usage.reset();
        self.wpm_history.reset_observation();
        #[cfg(target_os="linux")] {self.editor.observe(None);self.editor.clear_batch();self.editor_highlight=None;self.editor_reopen=None;self.behavior_panel.reset();self.combo_panel.reset();self.key_edit_intent=None;self.key_edit_notice=None;self.edit_guide_open=false;}
        let had_temporary_edit=self.ephemeral_edit.take().is_some();
        let had_temporary_reader=self.ephemeral_reader.take().is_some();
        if had_temporary_edit||had_temporary_reader{self.socket=None;}
        #[cfg(target_os="linux")] {self.reader_opening=false;}
        #[cfg(target_os="linux")] {self.take_control_readiness.clear();self.acquired_edit_session=None;self.direct_edit_readiness.clear();}
        self.ephemeral_ble=false;self.ephemeral_usb=false;self.ephemeral_serial=None;self.recovering_usb=None;self.serial_lease_review=None;self.usb_readiness.clear();self.pending_usb_edit=None;
        self.generation += 1;
        self.epoch.store(self.generation, Ordering::Release);
        self.status = None;
        self.status_received = None;
        self.shared_identity=None;
        self.announced_owner=None;
        self.pending_refresh=None;
        self.latest_refresh.store(0,Ordering::Release);
        self.layout = None;
        self.layout_error = None;
        self.layout_recovery.reset();self.layout_retry_permitted=false;self.technical_notes.clear();
        self.cancel_owner_read();self.watch_recovery=None;
        self.layout_stale = false;
        self.errors.clear();
        self.preview_layer = None;
        self.search = SearchState::default();
        self.selected_key = None;
        self.busy = false;
        self.monitoring = false;
    }
    fn request_training_route(&mut self,hit:SearchHit,gesture:Option<String>){
        self.route_seq=self.route_seq.wrapping_add(1).max(1);
        let id=self.route_seq;self.latest_route.store(id,Ordering::Release);
        self.training.hit=Some(hit.clone());
        self.training.query=self.search.query.clone();
        self.training.gesture=gesture.clone();
        self.training.routes.clear();self.training.reason=None;self.training.selected_route=0;
        self.training.status="unknown".into();self.training.pending=false;
        let Some(profile)=self.selected_profile.clone() else {
            self.training.reason=Some("Route planning needs a selected enrolled owner profile.".into());return
        };
        let Some(cli)=self.agent_cli.clone() else {
            self.training.reason=Some("The installed agent CLI was not found; route planning is unavailable.".into());return
        };
        let supported=self.agent_schema.as_ref().is_some_and(|schema|schema.operations.iter().any(|op|
            op.id=="find"&&op.optional_flags.iter().any(|flag|flag.starts_with("--paths"))));
        if !supported {
            self.training.reason=Some("The installed agent CLI does not advertise `find --paths` in tmk schema --json.".into());return
        }
        self.training.pending=true;
        let mut args=vec!["find".to_owned(),"--profile".into(),profile,"--layer".into(),hit.layer.to_string(),
            "--row".into(),hit.row.to_string(),"--col".into(),hit.col.to_string(),"--paths".into(),"--json".into()];
        if let Some(gesture)=gesture {args.extend(["--gesture".into(),gesture]);}
        let latest=Arc::clone(&self.latest_route);let sender=self.route_tx.clone();
        thread::spawn(move||{
            let refs=args.iter().map(String::as_str).collect::<Vec<_>>();
            let result=capture_guarded(&cli,&refs,Duration::from_secs(20),&latest,id,None)
                .and_then(|output|serde_json::from_str::<serde_json::Value>(&output).map_err(|e|format!("Invalid route JSON: {e}")));
            let _=sender.send(Event::Route(id,result));
        });
    }
    fn cancel_owner_read(&mut self){
        self.owner_read_ticket.fetch_add(1,Ordering::AcqRel);self.owner_read_pending=None;
    }
    fn owner_action(&mut self,action:OwnerAction){
        if self.ephemeral_edit.is_some(){return}
        #[cfg(target_os="linux")] if self.takeover_pending.is_some()||self.direct_edit_pending.is_some(){return}
        let Some(helper)=self.helper.clone() else{return};
        let read=match &action{OwnerAction::List=>Some(OwnerRead::List),OwnerAction::Status=>Some(OwnerRead::Status),
            OwnerAction::ProfileStatus(id)=>Some(OwnerRead::ProfileStatus(id.clone())),_=>None};
        if read.is_some()&&(self.owner_other_pending!=0||self.pending_enrollment.is_some()){return}
        // Explicit owner intent supersedes both queued quiet GET recovery paths.
        self.cancel_owner_read();self.watch_recovery=None;self.layout_recovery.cancel_pending();self.layout_retry_permitted=false;
        self.busy=true;
        let sent=if let Some(kind)=read{
            let id=self.owner_read_ticket.load(Ordering::Acquire);
            let retry=!self.ephemeral_ble&&!self.ephemeral_usb&&!self.diagnostics.open&&!self.training.pending&&!self.game_open&&self.maintenance.transfer_quiescent();
            #[cfg(target_os="linux")] let retry=retry&&!self.editor.active()&&!self.edit_guide_open&&!self.behavior_panel.open&&!self.behavior_panel.is_pending()&&!self.direct_edit_uncertain&&!self.takeover_uncertain;
            self.owner_read_pending=Some((id,kind.clone()));
            self.tx.send(Request::OwnerRead(self.generation,id,helper,kind,self.owner_read_ticket.clone(),retry))
        }else{
            self.owner_other_pending+=1;
            self.tx.send(Request::Owner(self.generation,helper,action))
        };
        if sent.is_err(){
            if self.owner_read_pending.take().is_none(){self.owner_other_pending=self.owner_other_pending.saturating_sub(1);}
            self.busy=false;
        }
        #[cfg(all(target_os="linux",feature="first-flash-beta"))]
        if sent.is_ok(){self.firmware_mutations.submitted();}
    }
    fn apply_owner_read(&mut self,id:u64,kind:OwnerRead,result:Result<OwnerReadReply,String>){
        if self.owner_read_pending.as_ref()!=Some(&(id,kind.clone())){return}
        self.owner_read_pending=None;
        // No stale read completion may consume enrollment, editor authority,
        // or clear the busy indication of a distinct explicit operation.
        if self.owner_other_pending!=0||self.pending_enrollment.is_some()||self.ephemeral_edit.is_some(){return}
        #[cfg(target_os="linux")] if self.direct_edit_pending.is_some()||self.takeover_pending.is_some(){return}
        if let OwnerRead::ProfileStatus(profile)=&kind{
            if self.selected_profile.as_ref()!=Some(profile){return}
        }
        match result{
            Ok(OwnerReadReply::Registry(value))=>self.apply_registry_read(Ok(value)),
            Ok(OwnerReadReply::State(value))=>self.apply_owner_state_read(Ok(value)),
            Err(e)=>{self.technical_notes.push(&e);self.busy=false;self.errors.push("Couldn’t check the saved keyboards. Refresh boards to try again.".into());}
        }
        if self.pending_refresh.is_some()||self.owner_read_pending.is_some(){self.busy=true;}
    }
    fn check_owner(&mut self){
        let action=self.selected_profile.clone().map(OwnerAction::ProfileStatus).unwrap_or(OwnerAction::Status);
        self.owner_action(action);
    }
    fn start_owner(&mut self){
        let action=self.selected_profile.clone().map(OwnerAction::ProfileStart).unwrap_or(OwnerAction::Start);
        self.owner_action(action);
    }
    fn restart_owner(&mut self){
        if self.busy||!self.owner_state.as_ref().is_some_and(|s|s.active){return}
        let Some(expected)=self.expected_profile.clone() else{return};
        let Some(socket)=expected.socket.to_str().map(str::to_owned) else{return};
        // Explicit selected-board recovery after installing a new package.
        // Detach only our viewer first; helper independently verifies the
        // exact enrollment and managed socket before restarting the service.
        self.reset_session();
        let _=self.tx.send(Request::Stop);
        self.owner_action(OwnerAction::Restart{profile:expected.id,product:expected.product,serial:expected.serial,socket});
    }
    fn invalidate_profile(&mut self,error:String,clear_registry:bool){
        self.stop_mismatch(error);
        self.socket=None;self.owner_state=None;self.selected_profile=None;self.expected_profile=None;
        self.pending_enrollment=None;self.adding_board=false;
        // Keep registry initialized to prevent a subsequent refresh from
        // silently opening a newly replaced pinned/default physical board.
        if clear_registry{self.registry=Some(OwnerRegistry::default());}
    }
    fn select_board_from_rail(&mut self,id:&str){
        if self.board_switch_quiescent(){self.select_board(id);}
    }
    fn select_board(&mut self,id:&str){
        let Some(expected)=self.registry.as_ref().and_then(|r|r.profiles.iter().find(|p|p.profile_id.as_deref()==Some(id)))
            .and_then(|p|ProfileIdentity::from_state(p).ok())else{return};
        if !valid_profile_id(id){return}
        // Only detach this viewer subprocess. Never send --stop to a board
        // owner; every other enrolled owner continues independently.
        self.reset_session();let _=self.tx.send(Request::Stop);
        self.socket=None;self.owner_state=None;self.selected=None;
        self.selected_profile=Some(id.into());self.expected_profile=Some(expected);self.pending_enrollment=None;self.adding_board=false;
        self.owner_action(OwnerAction::ProfileStatus(id.into()));
    }
    fn add_board(&mut self){
        if !self.board_switch_quiescent(){return}
        if self.helper.is_none()||!self.registry.as_ref().is_some_and(|r|r.service_available&&!r.profiles.is_empty()){return}
        self.reset_session();let _=self.tx.send(Request::Stop);
        self.socket=None;self.selected=None;self.selected_profile=None;self.expected_profile=None;self.pending_enrollment=None;
        self.owner_state=Some(OwnerState{service_available:true,..OwnerState::default()});
        self.adding_board=true;self.enrollment_alias.clear();
        self.discover();
    }
    fn apply_registry(&mut self,result:Result<OwnerRegistry,String>){
        self.owner_other_pending=self.owner_other_pending.saturating_sub(1);self.apply_registry_read(result);
    }
    fn apply_registry_read(&mut self,result:Result<OwnerRegistry,String>){
        self.busy=false;
        let registry=match result{Ok(r)=>r,Err(e)=>{self.errors.push(e);return}};
        if let Some(e)=registry.error.clone(){self.errors.push(e);return}
        let mut ids=std::collections::HashSet::new();
        let mut serials=std::collections::HashSet::new();
        let mut sockets=std::collections::HashSet::new();
        for p in &registry.profiles{
            let (Some(id),Some(serial),Some(path))=(p.profile_id.as_deref(),p.owner_identity.as_deref(),p.socket.as_ref())else{
                self.errors.push("Invalid board registry identity".into());return
            };
            if !p.configured || ProfileIdentity::from_state(p).is_err()||!valid_profile_id(id)||!valid_owner_serial(serial)||!path.is_absolute()||
                p.device.as_ref().is_none_or(|s|s.is_empty())||!ids.insert(id)||!serials.insert(serial)||!sockets.insert(path){
                self.errors.push("Ambiguous or invalid board registry; no selection made".into());return
            }
        }
        if registry.pinned_profile.as_ref().is_some_and(|p|!ids.contains(p.as_str()))||
            registry.default_profile.as_ref().is_some_and(|p|p!="default"||!ids.contains(p.as_str())){
            self.errors.push("Invalid pinned/default board registry selection".into());return
        }
        let replaced=self.expected_profile.as_ref().is_some_and(|expected|
            registry.profiles.iter().find(|p|p.profile_id.as_deref()==Some(expected.id.as_str()))
                .and_then(|p|ProfileIdentity::from_state(p).ok()).as_ref()!=Some(expected));
        if replaced{
            self.registry=Some(registry);
            self.invalidate_profile("Selected board enrollment changed. Review and explicitly select the board again.".into(),false);
            return
        }
        let initial=self.registry.is_none();
        let selection=self.launch_profile.take().or_else(||if initial{
            registry.pinned_profile.clone().or_else(||registry.default_profile.clone())
        }else{None});
        let empty=registry.profiles.is_empty();
        let available=registry.service_available;
        self.registry=Some(registry);
        if let Some(id)=selection{
            if self.registry.as_ref().is_some_and(|r|r.profiles.iter().any(|p|p.profile_id.as_deref()==Some(id.as_str()))){
                self.select_board(&id);
            }else{self.errors.push("Requested board profile is not enrolled; choose a board explicitly".into());}
        }else if initial&&empty&&available{self.owner_action(OwnerAction::Status);}
    }
    fn apply_owner_state(&mut self,result:Result<OwnerState,String>){
        self.owner_other_pending=self.owner_other_pending.saturating_sub(1);self.apply_owner_state_read(result);
    }
    fn apply_owner_state_read(&mut self,result:Result<OwnerState,String>){
        self.busy=false;
        let pending=self.pending_enrollment.take();
        let state=match result{Ok(s)=>s,Err(e)=>{self.errors.push(e);return}};
        if let Some(recovery)=state.socket_recovery.as_ref(){
            if !self.first_run_recovery()||state.configured||state.active||state.profile_id.as_deref()!=Some("default"){
                self.errors.push("Owner socket changed during recovery. Refresh setup; nothing else will be started.".into());return
            }
            let archived=recovery.state=="archived";
            self.owner_state=Some(state.clone());
            if archived{self.errors.clear();self.discover();}
            return
        }
        let failed=state.error.is_some();
        if let Some(e)=state.error.clone(){self.errors.push(e);}
        let newly_enrolled=state.configured&&pending.is_some();
        if failed&&!state.configured&&self.adding_board{return}
        if state.configured{
            let actual=match ProfileIdentity::from_state(&state){
                Ok(i)=>i,Err(e)=>{self.invalidate_profile(e,true);return}
            };
            let verified=if let Some(expected)=self.expected_profile.as_ref(){
                expected==&actual
            }else if let Some(enrollment)=pending.as_ref(){
                enrollment.product==actual.product&&enrollment.serial==actual.serial&&
                    (enrollment.new==(actual.id!="default"))
            }else{false};
            if !verified{
                self.invalidate_profile("Owner helper returned a different enrollment. Refresh and explicitly reselect the board.".into(),true);
                return
            }
            self.selected_profile=Some(actual.id.clone());self.expected_profile=Some(actual);
        }else if self.selected_profile.is_some(){
            self.invalidate_profile("Selected board enrollment no longer exists; refresh the registry".into(),true);return
        }
        let changed=self.owner_state.as_ref().is_some_and(|old|old.configured && state.configured &&
            (old.device!=state.device||old.owner_identity!=state.owner_identity||old.socket!=state.socket));
        self.owner_state=Some(state.clone());
        if changed{
            self.invalidate_profile("Local enrollment changed. Refresh and explicitly select the board again.".into(),true);return
        }
        if state.configured{
            // Installed configured owner never falls back to manual/direct
            // device claims; fail closed if helper identity/path is missing.
            if state.owner_identity.as_deref().is_none_or(|s|!valid_owner_serial(s)) || state.device.as_ref().is_none_or(|s|s.is_empty()){
                self.errors.push("Configured owner returned incomplete identity; refresh owner setup".into());return
            }
            let Some(path)=state.socket.filter(|p|p.is_absolute()&&p.to_str().is_some()) else{
                self.errors.push("Configured owner did not return an absolute socket".into());return
            };
            self.socket=Some(path);
            self.adding_board=false;
            if state.active && !failed && !self.monitoring {self.connect_shared();}
            else if !state.active && self.monitoring {
                self.disconnect();
                self.errors.push("User owner is stopped. Choose Start configured owner to restore monitoring.".into());
            }
            if newly_enrolled{self.owner_action(OwnerAction::List);}
        } else if state.service_available && !failed {
            if self.socket.is_some(){self.disconnect();self.socket=None;}
            self.discover();
        }
    }
    fn first_run_recovery(&self)->bool{
        self.helper.is_some()&&self.socket.is_none()&&self.selected_profile.is_none()&&!self.adding_board&&!self.ephemeral_ble&&!self.ephemeral_usb&&
        self.registry.as_ref().is_some_and(|r|r.profiles.is_empty()&&r.error.is_none())
    }
    fn recovery_allows_setup(&self)->bool{
        self.owner_state.as_ref().is_none_or(|o|o.socket_recovery.as_ref().is_none_or(|r|matches!(r.state.as_str(),"absent"|"archived")))
    }
    fn enroll_selected(&mut self){
        #[cfg(target_os="linux")] if self.direct_edit_pending.is_some(){return}
        if self.ephemeral_usb||self.ephemeral_ble||!self.recovery_allows_setup(){return}
        if !self.enrollment_confirmed || self.owner_state.as_ref().is_none_or(|s|s.configured||!s.service_available){return}
        let (Some(u),Some(b))=(self.enrollment_usb.and_then(|i|self.devices.get(i)),self.enrollment_ble.and_then(|i|self.devices.get(i))) else{return};
        if !u.eligible_usb()||!b.eligible_ble(){return}
        let (Some(serial),Some(id))=(u.usb_serial.clone(),b.ble_id.clone()) else{return};
        if self.devices.iter().filter(|d|d.usb_serial.as_ref()==Some(&serial)).count()!=1 ||
            self.devices.iter().filter(|d|d.ble_id.as_ref()==Some(&id)).count()!=1{
            self.errors.push("Ambiguous enrollment choices; remove duplicates and scan again".into());return
        }
        let product=u.name.clone();
        if self.adding_board{
            let alias=self.enrollment_alias.trim().to_owned();
            if alias.is_empty(){self.errors.push("Enter a label for this board".into());return}
            self.pending_enrollment=Some(PendingEnrollment{product:product.clone(),serial:serial.clone(),new:true});
            self.owner_action(OwnerAction::EnrollNew{product,serial,ble_id:id,alias});
        }else{
            self.pending_enrollment=Some(PendingEnrollment{product:product.clone(),serial:serial.clone(),new:false});
            self.owner_action(OwnerAction::Enroll{product,serial,ble_id:id});
        }
    }
    /// Reset any selection-bound permission/recovery presentation. An
    /// integration adding another readiness cache must clear it here too.
    #[cfg(target_os="linux")]
    fn remember_verified_open(&mut self,status:&Status){
        if self.remember_intent!=Some(self.generation)||!(self.ephemeral_usb||self.ephemeral_ble)||self.ephemeral_edit.is_some(){return}
        if !status.connected{return}
        // Consume the deliberate intent once. Repeated polling, reconnect
        // and discovery cannot re-create a board after Forget.
        self.remember_intent=None;
        let Some(d)=self.selected.as_ref()else{return};
        if let Some(id)=remembered_ui::verified_identity(d,status){self.remembered.remember(id);}
    }
    #[cfg(target_os="linux")]
    fn forget_local_board(&mut self,id:remembered_boards::Identity){
        self.remember_intent=None;
        if self.usb_replug.as_ref().is_some_and(|w|remembered_ui::matches_detected(&id,&w.device)){self.cancel_usb_replug();}
        self.remembered.forget(id);
    }
    #[cfg(target_os="linux")]
    fn managed_memory_match(p:&OwnerState,id:&remembered_boards::Identity)->bool{
        let Ok(profile)=ProfileIdentity::from_state(p)else{return false};
        if !p.configured||profile.product!=id.product{return false}
        let usb=remembered_boards::Identity::usb(&profile.product,&profile.serial).ok();
        let ble=p.enrolled_ble_id.as_deref().and_then(|os|remembered_boards::Identity::ble(&profile.product,&profile.serial,os).ok());
        usb.as_ref()==Some(id)||ble.as_ref()==Some(id)
    }
    #[cfg(target_os="linux")]
    fn active_local_nickname(&self)->Option<String>{
        let status=self.status.as_ref().filter(|s|s.connected)?;
        let id=if self.ephemeral_usb||self.ephemeral_ble{
            remembered_ui::verified_identity(self.selected.as_ref()?,status)?
        }else if let Some((product,serial))=self.ephemeral_edit.as_ref().or(self.ephemeral_reader.as_ref()){
            if status.device.as_ref()!=Some(product)||status.owner_identity.as_ref()!=Some(serial)||status.transport.as_deref()!=Some("usb"){return None}
            remembered_boards::Identity::usb(product,serial).ok()?
        }else if let Some(profile)=self.expected_profile.as_ref(){
            if status.device.as_deref()!=Some(profile.product.as_str())||status.owner_identity.as_deref()!=Some(profile.serial.as_str()){return None}
            let usb=remembered_boards::Identity::usb(&profile.product,&profile.serial).ok()?;
            if let Some(label)=self.remembered.records().iter().find(|r|r.identity==usb).and_then(|r|r.label.clone()){return Some(label)}
            let owner=self.registry.as_ref()?.profiles.iter().find(|p|ProfileIdentity::from_state(p).ok().as_ref()==Some(profile))?;
            return self.remembered.records().iter().find(|r|Self::managed_memory_match(owner,&r.identity)&&r.label.is_some()).and_then(|r|r.label.clone())
        }else{return None};
        self.remembered.records().iter().find(|r|r.identity==id).and_then(|r|r.label.clone())
    }
    #[cfg(target_os="linux")]
    fn draw_offline_remembered(&mut self,ui:&mut egui::Ui,rendered:&mut std::collections::HashSet<remembered_boards::Identity>){
        use remembered_boards::Link;
        let records=self.remembered.records().to_vec();
        let saved=self.registry.as_ref().filter(|r|r.error.is_none()).map(|r|r.profiles.clone()).unwrap_or_default();
        let detected=self.detected_board_rows();
        for record in records.iter(){
            let id=&record.identity;
            let represented=detected.iter().any(|(_,d,_)|remembered_ui::unique_memory(&records,d).is_some_and(|r|r.identity==*id));
            let managed=saved.iter().any(|p|Self::managed_memory_match(p,id));
            if represented||managed||!rendered.insert(id.clone()){continue}
            let(serial,transport,kind)=match &id.link{Link::Usb{serial}=>(serial,"USB",discovery_refresh::Transport::Usb),Link::Ble{serial,..}=>(serial,"Bluetooth",discovery_refresh::Transport::Ble)};
            let detail=if self.auto_discovery.transport_known(kind){"remembered offline"}else{"remembered · not verified"};
            connection_view::board_panel(ui,false,("offline-board",id),|ui|{
                connection_view::board_identity(ui,record.label.as_deref().unwrap_or(&id.product),&format!("{transport} · {detail}"),serial,false,true);
                if self.remembered.draw_actions(ui,record,false){self.forget_local_board(id.clone());}
            });
        }
        if let Some(e)=self.remembered.error.as_ref(){ui.label("Saved board storage needs attention.");ui.collapsing("Technical details",|ui|{ui.small(e);});}
    }
    fn cancel_usb_replug(&mut self){self.usb_replug=None;self.usb_reconnecting=false;}
    /// Only a previously explicitly opened *and verified* ephemeral USB
    /// reader may be remembered for a one-shot read-only reconnect.
    fn wait_for_usb_replug(&mut self,seen_absent:bool)->bool{
        #[cfg(target_os="linux")]if self.takeover_pending.is_some()||self.direct_edit_pending.is_some(){return false}
        if !self.ephemeral_usb||self.ephemeral_edit.is_some()||self.socket.is_some(){return false}
        let Some(d)=self.selected.as_ref().filter(|d|d.eligible_usb()&&d.usb_serial==self.ephemeral_serial).cloned()else{return false};
        if !self.status.as_ref().is_some_and(|s|s.connected&&s.transport.as_deref()==Some("usb")&&s.device.as_deref()==Some(d.name.as_str())&&s.direct_serial==d.usb_serial){return false}
        self.reset_session();self.selected=None;self.invalidate_discovery_selection();
        self.usb_replug=Some(UsbReplug{device:d,seen_absent});
        let _=self.tx.send(Request::Stop);true
    }
    fn advance_usb_replug(&mut self){
        #[cfg(target_os="linux")]if self.takeover_pending.is_some()||self.direct_edit_pending.is_some(){return}
        let Some(wait)=self.usb_replug.as_ref()else{return};
        let d=wait.device.clone();
        let same_serial=self.devices.iter().filter(|other|other.transport=="usb"&&other.usb_serial==d.usb_serial).count();
        let exact=discovery_refresh::unique_index(&self.devices,&d);
        if same_serial>1||(same_serial==1&&exact.is_none()){
            self.cancel_usb_replug();self.errors.push("USB identity is ambiguous or changed. Choose the keyboard again.".into());return
        }
        if exact.is_none(){
            // An unidentified descriptor with the same label is not proof
            // the old physical controller disappeared.
            if !self.devices.iter().any(|other|other.transport=="usb"&&other.name==d.name&&other.usb_serial.is_none()){
                if let Some(wait)=self.usb_replug.as_mut(){wait.seen_absent=true;}
            }
            return
        }
        if !wait.seen_absent{return}
        // Existing inspector repeats exact current registry/physical-serial
        // claims checks in its worker. A returned descriptor never grants edit.
        if self.can_inspect_usb(&d){
            self.inspect_usb(d);
            #[cfg(target_os="linux")]{self.remember_intent=None;}
            self.usb_reconnecting=self.ephemeral_usb;
        }else{
            self.cancel_usb_replug();self.errors.push("Keyboard returned, but read-only access is not available. Choose it again.".into());
        }
    }
    fn show_usb_replug(&mut self,ui:&mut egui::Ui){
        use connection_view::{Kind,Signal};
        if self.usb_reconnecting{
            connection_view::heading(ui,"Reconnecting keyboard","Read only");
            connection_view::connection_card(ui,Kind::Usb,Signal::Reading,"replug-reading","Reading keyboard","",|_ui|{});
            return
        }
        let Some(wait)=self.usb_replug.as_ref()else{return};
        let label=wait.device.name.clone();
        #[cfg(target_os="linux")]let label=remembered_ui::unique_memory(self.remembered.records(),&wait.device).and_then(|r|r.label.clone()).unwrap_or(label);
        let seen_absent=wait.seen_absent;
        connection_view::heading(ui,"Reconnect your keyboard",&label);
        connection_view::connection_card(ui,Kind::Usb,Signal::Offline,"replug-wait","USB cable",
            if seen_absent{"Plug this keyboard back in."}else{"Unplug, then reconnect the same USB cable."},|ui|{
                ui.label(RichText::new("Reopens in Read only.").size(13.).color(bench::dim()));
                if bench::ghost(ui,"Cancel reconnect",true){self.cancel_usb_replug();}
            });
    }
    fn invalidate_discovery_selection(&mut self){
        self.enrollment_confirmed=false;self.serial_lease_review=None;
        self.usb_readiness.clear();self.pending_usb_edit=None;
    }
    fn discovery_quiescent(&self)->bool{
        #[cfg(target_os="linux")]if self.takeover_pending.is_some()||self.direct_edit_pending.is_some(){return false}
        if self.busy||self.pending_enrollment.is_some()||self.pending_refresh.is_some()||self.ephemeral_edit.is_some()||
            self.game_open||self.diagnostics.open||!self.maintenance.transfer_quiescent()||
            (self.socket.is_some()&&self.helper.is_none())||
            (self.helper.is_none()&&self.launch_profile.is_some()){return false}
        #[cfg(target_os="linux")]
        if self.editor.active()||self.edit_guide_open||self.behavior_panel.open||self.behavior_panel.is_pending()||self.combo_panel.open||self.combo_panel.pending(){return false}
        #[cfg(all(target_os="linux",feature="first-flash-beta"))]
        if self.firmware_transfer.open||self.firmware_transfer.active_transfer()||!self.firmware_mutations.clear(){return false}
        true
    }
    fn apply_auto_discovery(&mut self,scan:discovery_refresh::Scan){
        use discovery_refresh::unique_index;
        if scan.generation!=self.generation||!self.discovery_quiescent(){return}
        let name=scan.transport.name();
        let had_usb=self.enrollment_usb.is_some();let had_ble=self.enrollment_ble.is_some();
        let old_usb=self.enrollment_usb.and_then(|i|self.devices.get(i)).cloned();
        let old_ble=self.enrollment_ble.and_then(|i|self.devices.get(i)).cloned();
        let ok=scan.result.is_ok();
        self.auto_discovery.set_error(scan.transport,!ok);
        // On transport error remove uncertain rows and invalidate selection,
        // but do not infer a live session disconnected from a failed scan.
        self.devices.retain(|d|d.transport!=name);
        if let Ok(rows)=scan.result{self.devices.extend(rows);}
        self.enrollment_usb=old_usb.as_ref().and_then(|d|unique_index(&self.devices,d));
        self.enrollment_ble=old_ble.as_ref().and_then(|d|unique_index(&self.devices,d));
        if had_usb&&self.enrollment_usb.is_none()||had_ble&&self.enrollment_ble.is_none(){
            self.invalidate_discovery_selection();
        }
        // A confirmed missing/ambiguous direct read-only selection is no
        // longer a connected viewer target. Never interrupt shared owners
        // (they can independently follow USB to BLE) or active edits.
        if ok&&self.socket.is_none()&&self.selected.as_ref().is_some_and(|d|d.transport==name&&unique_index(&self.devices,d).is_none()){
            let proven_absent=name=="usb"&&self.selected.as_ref().is_some_and(|d|!self.devices.iter().any(|other|other.transport=="usb"&&(other.usb_serial==d.usb_serial||(other.name==d.name&&other.usb_serial.is_none()))));
            if !proven_absent||!self.wait_for_usb_replug(true){
                self.reset_session();self.selected=None;
                let _=self.tx.send(Request::Stop);
                self.errors.push("Keyboard disconnected or identity changed. Choose it again.".into());
            }
        }
        if ok&&name=="usb"{self.advance_usb_replug();}
    }
    fn tick_auto_discovery(&mut self,ctx:&egui::Context){
        for scan in self.auto_discovery.poll(){self.apply_auto_discovery(scan);}
        if self.discovery_quiescent(){
            self.auto_discovery.schedule(self.generation,&self.epoch,ctx,ctx.input(|i|i.focused),Instant::now());
        }
    }
    /// Only enrolled exact local OS identity or exact USB product+serial
    /// can collapse a discovered card into its managed board. Names and
    /// advertisement suffixes alone are never identity evidence.
    fn enrolled_ble_match(&self,d:&Device)->bool{
        if d.transport!="ble" {return false}
        let Some(id)=d.ble_id.as_deref().and_then(known_ble_identity)else{return false};
        let Some(registry)=self.registry.as_ref().filter(|r|r.error.is_none()&&r.service_available)else{return false};
        let matches:Vec<_>=registry.profiles.iter().filter(|p|p.configured&&p.enrolled_ble_id.as_deref().and_then(known_ble_identity).as_ref()==Some(&id)).collect();
        let [p]=matches.as_slice()else{return false};
        let Ok(profile)=ProfileIdentity::from_state(p)else{return false};
        // A different reported product for this OS identity is ambiguous:
        // keep the visible rows rather than mislabel or hide the device.
        d.matches_product(Some(&profile.product),Some("ble"))&&
            !self.devices.iter().any(|other|other.transport=="ble"&&other.ble_id.as_deref().and_then(known_ble_identity).as_ref()==Some(&id)&&!other.matches_product(Some(&profile.product),Some("ble")))
    }
    fn managed_link_summary(&self,p:&OwnerState)->Vec<&'static str>{
        let Ok(profile)=ProfileIdentity::from_state(p)else{return vec![]};
        if !p.configured{return vec![]}
        let mut links=vec![];
        if self.devices.iter().any(|d|d.transport=="usb"&&d.name==profile.product&&d.usb_serial.as_deref()==Some(profile.serial.as_str())&&
            !self.devices.iter().any(|other|other.transport=="usb"&&other.usb_serial==d.usb_serial&&other.name!=d.name)){links.push("USB detected");}
        if let Some(id)=p.enrolled_ble_id.as_deref().and_then(known_ble_identity){
            if self.devices.iter().any(|d|d.eligible_ble()&&d.ble_id.as_deref().and_then(known_ble_identity).as_ref()==Some(&id)&&self.enrolled_ble_match(d)){links.push("Bluetooth paired");}
        }
        links
    }
    fn detected_board_rows(&self)->Vec<(Option<usize>,Device,bool)>{
        let saved:Vec<_>=self.registry.as_ref().filter(|r|r.error.is_none()).map(|r|r.profiles.iter().filter_map(|p|ProfileIdentity::from_state(p).ok()).collect()).unwrap_or_default();
        let is_saved=|d:&Device|self.enrolled_ble_match(d)||d.transport=="usb"&&d.usb_serial.as_ref().is_some_and(|serial|saved.iter().any(|p|p.product==d.name&&p.serial==*serial)&&!self.devices.iter().any(|other|other.transport=="usb"&&other.usb_serial.as_ref()==Some(serial)&&other.name!=d.name));
        // A managed shared status synthesizes a product/transport-only
        // Device for the layout. It is not a discovery descriptor and must
        // never be rendered as a second detected Bluetooth/USB card.
        let managed_view=self.selected_profile.as_ref().zip(self.expected_profile.as_ref()).is_some_and(|(id,p)|id==&p.id);
        let is_session=|d:&Device|!managed_view&&self.selected.as_ref()==Some(d)&&self.status.as_ref().is_some_and(|s|s.connected);
        let mut rows=self.devices.iter().enumerate().filter(|(_,d)|!is_saved(d)).map(|(i,d)|(Some(i),d.clone(),is_session(d))).collect::<Vec<_>>();
        if let Some(d)=self.selected.as_ref().filter(|d|is_session(d)&&!is_saved(d)&&!rows.iter().any(|(_,other,_)|other==*d)){
            rows.push((None,d.clone(),true));
        }
        // Keep original discovery indices for exact selection, but stabilize
        // visible controls across equivalent transport scan completion order.
        rows.sort_by(|a,b|(
            a.1.transport.as_str(),a.1.name.as_str(),a.1.usb_serial.as_deref(),a.1.ble_id.as_deref(),a.1.paired
        ).cmp(&(
            b.1.transport.as_str(),b.1.name.as_str(),b.1.usb_serial.as_deref(),b.1.ble_id.as_deref(),b.1.paired
        )));
        rows
    }
    /// Explicit scan failures need an actionable plain-language notice.
    /// Passive/retrying owner reads remain quiet; raw backend text is only
    /// retained in bounded local technical notes.
    fn manual_scan_fault(&mut self,raw:&str,total_failure:bool){
        self.technical_notes.push(raw);
        let fault=ConnectionFault::from_diagnostic(raw);
        let message=match fault{
            ConnectionFault::Permission=>Some(fault.message()),
            ConnectionFault::Busy=>Some("Connection already in use. Close the other configurator, then scan again."),
            ConnectionFault::Other if total_failure=>Some("Couldn’t scan for keyboards. Check the connection, then try again."),
            ConnectionFault::Other=>None,
        };
        if let Some(message)=message{
            if !self.errors.iter().any(|e|e==message){self.errors.push(message.into());}
        }
    }
    fn discover(&mut self) {
        if self.socket.is_some() || (self.helper.is_none()&&self.launch_profile.is_some()) { return; }
        self.reset_session();
        self.selected = None;
        self.enrollment_usb=None;self.enrollment_ble=None;self.invalidate_discovery_selection();
        self.busy = true;
        self.devices.clear();
        let _ = self.tx.send(Request::Discover(self.generation));
    }
    fn connect(&mut self, d: Device) {
        if self.socket.is_some()||self.helper.is_some()||self.launch_profile.is_some(){return;}
        self.reset_session();
        self.selected = Some(d.clone());
        self.busy = true;
        self.monitoring = true;
        let _ = self.tx.send(Request::Connect(self.generation, Target::Direct(d)));
    }
    fn can_use_paired_ble(&self)->bool{
        #[cfg(target_os="linux")] if self.direct_edit_pending.is_some(){return false}
        self.recovery_allows_setup()&&!self.ephemeral_ble&&!self.ephemeral_usb&&self.socket.is_none()&&self.launch_profile.is_none()&&self.helper.is_some()&&
        self.registry.as_ref().is_some_and(|r|r.service_available&&r.profiles.is_empty()&&r.error.is_none())&&
        self.owner_state.as_ref().is_some_and(|o|o.service_available&&!o.configured&&!o.active&&o.error.is_none())
    }
    fn connect_paired_ble(&mut self,d:Device){
        if !self.can_use_paired_ble()||self.busy||!d.eligible_ble()||
            self.devices.iter().filter(|other|other.ble_id==d.ble_id).count()!=1 {return}
        self.reset_session();self.selected=Some(d.clone());self.ephemeral_ble=true;
        self.busy=true;self.monitoring=true;
        let sent=self.tx.send(Request::Connect(self.generation,Target::PairedBle(d,self.helper.as_ref().unwrap().clone()))).is_ok();
        #[cfg(target_os="linux")]if sent{self.remember_intent=Some(self.generation);}
        let _=sent;
    }
    fn can_inspect_usb(&self,d:&Device)->bool{
        #[cfg(target_os="linux")] if self.takeover_pending.is_some()||self.direct_edit_pending.is_some(){return false}
        let Some(serial)=d.usb_serial.as_deref().filter(|s|valid_owner_serial(s)) else{return false};
        self.recovery_allows_setup()&&!self.busy&&!self.ephemeral_ble&&!self.ephemeral_usb&&self.socket.is_none()&&self.launch_profile.is_none()&&
        self.selected_profile.is_none()&&self.helper.is_some()&&d.eligible_usb()&&
        self.registry.as_ref().is_some_and(|r|r.service_available&&r.error.is_none()&&r.profiles.iter().all(|p|p.configured&&ProfileIdentity::from_state(p).is_ok_and(|identity|identity.serial!=serial)))&&
        self.owner_state.as_ref().is_some_and(|o|o.service_available&&!o.configured&&!o.active&&o.error.is_none())&&
        self.devices.iter().any(|candidate|candidate==d)&&self.devices.iter().filter(|candidate|candidate.usb_serial.as_deref()==Some(serial)).count()==1
    }
    fn inspect_usb(&mut self,d:Device){
        if !self.can_inspect_usb(&d){return}
        self.begin_exact_usb_read(d);
    }
    /// A different exact USB board may be opened from the existing read-only
    /// viewer. Do not clear an ownership or mutation fence to switch views.
    fn board_switch_quiescent(&self)->bool{
        if !self.discovery_quiescent()||self.owner_other_pending!=0||self.owner_read_pending.is_some()||
            self.pending_usb_edit.is_some()||self.ephemeral_edit.is_some()||self.ephemeral_reader.is_some()||
            self.training.pending||self.wiring_guide.open||self.practice_open||self.usb_reconnecting{return false}
        #[cfg(target_os="linux")]
        if self.reader_opening||self.direct_owner_readonly||self.direct_edit_uncertain||self.takeover_uncertain||
            self.acquired_edit_session.is_some()||self.editor_reopen.is_some()||self.direct_edit_readiness.job.is_some()||
            self.status.as_ref().is_some_and(|s|s.guarded_single_hid_enabled==Some(true)||s.edit_session.is_some()){return false}
        #[cfg(all(target_os="linux",feature="factory-source-beta"))]
        if self.factory_project.is_some(){return false}
        true
    }
    fn can_switch_usb_read_only(&self,d:&Device)->bool{
        let Some(serial)=d.usb_serial.as_deref().filter(|s|valid_owner_serial(s))else{return false};
        self.board_switch_quiescent()&&self.recovery_allows_setup()&&self.launch_profile.is_none()&&self.helper.is_some()&&
            d.eligible_usb()&&self.auto_discovery.transport_known(discovery_refresh::Transport::Usb)&&
            discovery_refresh::unique_index(&self.devices,d).is_some()&&
            !self.ephemeral_serial.as_ref().is_some_and(|current|current==serial)&&
            self.registry.as_ref().is_some_and(|r|r.service_available&&r.error.is_none()&&r.profiles.iter().all(|p|p.configured&&ProfileIdentity::from_state(p).is_ok_and(|i|i.serial!=serial)))&&
            // Shared managed viewers must have exact local profile metadata.
            (self.socket.is_none()||self.expected_profile.as_ref().is_some_and(|p|self.selected_profile.as_ref()==Some(&p.id)&&self.socket.as_ref()==Some(&p.socket)&&self.owner_state.as_ref().and_then(|o|ProfileIdentity::from_state(o).ok()).as_ref()==Some(p)))
    }
    fn switch_usb_read_only(&mut self,d:Device){
        if !self.can_switch_usb_read_only(&d){return}
        self.begin_exact_usb_read(d);
    }
    fn begin_exact_usb_read(&mut self,d:Device){
        let serial=d.usb_serial.clone();let helper=self.helper.as_ref().unwrap().clone();
        // Reset only this viewer and its stale geometry/selection. Connect
        // reaps its prior worker before fresh exact registry and physical
        // serial checks. No owner start/stop, enrollment or edit action.
        self.reset_session();self.socket=None;self.selected_profile=None;self.expected_profile=None;
        self.owner_state=Some(OwnerState{service_available:true,..OwnerState::default()});
        self.pending_enrollment=None;self.adding_board=false;self.enrollment_usb=None;self.enrollment_ble=None;self.enrollment_confirmed=false;
        self.selected=Some(d.clone());self.ephemeral_usb=true;self.ephemeral_serial=serial;
        self.busy=true;self.monitoring=true;
        let sent=self.tx.send(Request::Connect(self.generation,Target::SelectedUsb(d,helper))).is_ok();
        #[cfg(target_os="linux")]if sent{self.remember_intent=Some(self.generation);}
        if !sent{self.reset_session();self.selected=None;self.errors.push("Connection worker unavailable. Refresh boards and choose the keyboard again.".into());}
    }
    #[cfg(target_os="linux")]
    fn can_start_guarded_usb(&self)->bool{
        if self.takeover_pending.is_some()||self.direct_edit_pending.is_some(){return false}
        self.ephemeral_usb&&!self.busy&&self.socket.is_none()&&self.helper.is_some()&&self.selected_profile.is_none()&&
        self.selected.as_ref().is_some_and(|d|d.eligible_usb()&&self.ephemeral_serial.as_ref()==d.usb_serial.as_ref()&&d.usb_serial.as_deref().is_some_and(valid_owner_serial)&&
            self.status.as_ref().is_some_and(|s|s.connected&&s.transport.as_deref()==Some("usb")&&s.device.as_deref()==Some(d.name.as_str())&&s.direct_serial==d.usb_serial)&&!self.layout_stale&&
            self.layout.as_ref().is_some_and(|r|r.connected&&r.transport.as_deref()==Some("usb")&&r.device.as_deref()==Some(d.name.as_str())&&r.direct_serial==d.usb_serial))
    }
    #[cfg(target_os="linux")]
    fn start_guarded_usb(&mut self){
        if !self.can_start_guarded_usb(){return}
        let d=self.selected.as_ref().unwrap().clone();let helper=self.helper.as_ref().unwrap().clone();
        let Some(runtime)=std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p|p.is_absolute())else{self.errors.push("Private XDG runtime directory unavailable".into());return};
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_nanos()).unwrap_or(0);
        if nonce==0{return}
        let path=runtime.join("tmk-rmk").join(format!("gui-edit-{}-{:x}.sock",std::process::id(),nonce));
        // Capture explicit selected identity before invalidating read-only layout.
        let serial=d.usb_serial.as_ref().unwrap().clone();
        let choice=UsbChoice{product:d.name.clone(),serial:serial.clone()};
        self.reset_session();self.selected=Some(d.clone());self.socket=Some(path.clone());self.ephemeral_edit=Some((d.name.clone(),serial));
        self.direct_edit_pending=Some((self.generation,choice,path.clone()));self.direct_edit_uncertain=false;self.direct_edit_recheck=false;self.direct_owner_readonly=false;
        self.busy=true;self.monitoring=true;
        if self.tx.send(Request::Connect(self.generation,Target::GuardedUsb(d,helper,path))).is_err(){self.direct_edit_pending=None;self.reset_session();self.errors.push("Editor worker unavailable".into())}
    }


    #[cfg(target_os="linux")]
    fn can_start_behavior_reader(&self)->bool{
        self.can_start_guarded_usb()&&!self.editor.active()&&!self.edit_guide_open&&!self.behavior_panel.is_pending()
    }
    #[cfg(target_os="linux")]
    fn start_behavior_reader(&mut self,runtime:&std::path::Path){
        if !self.can_start_behavior_reader(){return}
        let d=self.selected.as_ref().unwrap().clone();let helper=self.helper.as_ref().unwrap().clone();
        let Some(choice)=UsbChoice::device(&d)else{return};
        if !runtime.is_absolute(){self.errors.push("Private runtime directory unavailable".into());return}
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_nanos()).unwrap_or(0);
        if nonce==0{return}
        let path=runtime.join("tmk-rmk").join(format!("gui-read-{}-{:x}.sock",std::process::id(),nonce));
        let previous=self.generation;let serial=choice.serial.clone();
        // User explicitly asked to inspect the current exact direct reader,
        // not to enable Edit. Keep the same lifecycle fence until clean EOF.
        self.reset_session();self.selected=Some(d.clone());self.socket=Some(path.clone());self.ephemeral_reader=Some((d.name.clone(),serial));
        self.direct_edit_pending=Some((self.generation,choice,path.clone()));self.direct_edit_uncertain=false;self.direct_edit_recheck=false;
        self.direct_owner_readonly=true;self.reader_opening=true;self.busy=true;self.monitoring=true;
        if self.tx.send(Request::Connect(self.generation,Target::ReaderUsb(d,helper,path,previous))).is_err(){
            // The old watcher may still be releasing. Keep the exact fence;
            // explicit selected-serial lease inspection is required.
            self.reset_session();self.direct_edit_uncertain=true;self.errors.push("Inspection worker unavailable. Check the previous keyboard connection.".into());
        }
    }
    #[cfg(target_os="linux")]
    fn reader_live_owner(&self)->bool{
        let Some((product,serial))=self.ephemeral_reader.as_ref()else{return false};
        self.direct_owner_readonly&&!self.direct_edit_uncertain&&self.direct_edit_pending.as_ref().is_some_and(|(g,choice,path)|*g==self.generation&&&choice.product==product&&&choice.serial==serial&&self.socket.as_ref()==Some(path))&&
            self.status.as_ref().is_some_and(|s|s.connected&&s.error.is_none()&&s.transport.as_deref()==Some("usb")&&s.device.as_ref()==Some(product)&&s.owner_identity.as_ref()==Some(serial)&&s.session_generation==Some(1)&&s.guarded_single_hid_enabled==Some(false)&&s.edit_session.is_none())
    }
    #[cfg(target_os="linux")]
    fn direct_edit_finished(&mut self,generation:u64,clean:bool){
        let Some((g,choice,_))=self.direct_edit_pending.as_ref()else{return};
        if *g!=generation{return}
        let same=self.ephemeral_edit.as_ref().or(self.ephemeral_reader.as_ref()).is_some_and(|(p,s)|p==&choice.product&&s==&choice.serial)&&self.generation==generation;
        let prior=self.errors.last().cloned();
        if same{self.reset_session();let _=self.tx.send(Request::Stop);}
        if let Some(error)=prior{if self.errors.last()!=Some(&error){self.errors.push(error);}}
        if clean{self.direct_edit_pending=None;self.direct_edit_uncertain=false;self.direct_edit_recheck=false;self.direct_owner_readonly=false;self.direct_edit_readiness.clear();}
        else{
            self.direct_edit_uncertain=true;self.direct_edit_recheck=false;self.direct_edit_readiness.clear();
            self.errors.push(if self.direct_owner_readonly{"Inspection closure not verified. Check the previous keyboard before reconnecting.".into()}else{"Edit closure not verified. Check the previous keyboard before editing or flashing.".into()});
        }
    }
    #[cfg(target_os="linux")]
    fn recheck_direct_edit(&mut self){
        if self.direct_edit_pending.is_none()||!self.direct_edit_uncertain||self.busy{return}
        self.direct_edit_readiness.clear();self.direct_edit_recheck=true;
    }
    #[cfg(target_os="linux")]
    fn direct_edit_recovery_choice(&self)->Option<UsbChoice>{
        if !self.direct_edit_uncertain||!self.direct_edit_recheck||self.ephemeral_edit.is_some()||self.ephemeral_reader.is_some(){return None}
        let (_,choice,path)=self.direct_edit_pending.as_ref()?;
        if !path.symlink_metadata().is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound){return None}
        Some(choice.clone())
    }
    #[cfg(target_os="linux")]
    fn tick_direct_edit_recovery(&mut self,now:Instant){
        let choice=self.direct_edit_recovery_choice();
        self.direct_edit_readiness.tick(choice.clone(),self.helper.as_ref(),&self.epoch,self.generation,now);
        // The existing helper independently validates exact product + serial
        // USB descriptor before/after its passive per-serial lease check.
        // Only absent local reservation AND absent exact edit socket resolve
        // uncertainty; no live/stale/unknown or unrelated board can clear it.
        if let Some(choice)=choice{
            if self.direct_edit_recovery_choice().as_ref()==Some(&choice)&&
                self.direct_edit_readiness.value(&choice,self.generation,now)==UsbAvailability::Ready{
                self.direct_edit_pending=None;self.direct_edit_uncertain=false;self.direct_edit_recheck=false;self.direct_owner_readonly=false;self.direct_edit_readiness.clear();
            }
        }
    }
    fn chosen_usb(&self)->Option<Device>{
        let d=self.enrollment_usb.and_then(|i|self.devices.get(i))?.clone();
        let choice=UsbChoice::device(&d)?;
        (self.devices.iter().filter(|other|other.usb_serial.as_deref()==Some(choice.serial.as_str())).count()==1).then_some(d)
    }
    fn selected_usb_availability(&self,now:Instant)->UsbAvailability{
        let Some(d)=self.chosen_usb()else{return UsbAvailability::Offline};
        let Some(choice)=UsbChoice::device(&d)else{return UsbAvailability::Unknown};
        if self.registry.as_ref().is_some_and(|r|r.error.is_none()&&r.profiles.iter().any(|p|
            p.configured&&ProfileIdentity::from_state(p).is_ok_and(|i|i.product==choice.product&&i.serial==choice.serial))){
            return UsbAvailability::Busy;
        }
        if self.selected_lease_device().is_none(){return UsbAvailability::Unknown}
        if let Some(review)=self.serial_lease_review.as_ref().filter(|r|r.product==choice.product&&r.serial==choice.serial){
            if review.state=="stale"{return UsbAvailability::Recovery}
            if review.state=="live"{return UsbAvailability::Busy}
        }
        self.usb_readiness.value(&choice,self.generation,now)
    }
    fn tick_usb_readiness(&mut self,now:Instant){
        let choice=if self.needs_onboarding(){self.selected_lease_device().and_then(|d|UsbChoice::device(&d))}else{None};
        self.usb_readiness.tick(choice,self.helper.as_ref(),&self.epoch,self.generation,now);
    }
    #[cfg(target_os="linux")]
    fn open_usb_edit(&mut self,d:Device){
        if !self.can_inspect_usb(&d){return}
        let Some(choice)=UsbChoice::device(&d)else{return};
        // Explicit human Edit action: first verify read-only identity/layout,
        // then open the guarded session. The physical write gate is unchanged.
        self.inspect_usb(d);
        self.pending_usb_edit=Some(choice);
    }
    #[cfg(target_os="linux")]
    fn advance_usb_edit(&mut self){
        let Some(choice)=self.pending_usb_edit.as_ref()else{return};
        if !self.selected.as_ref().and_then(UsbChoice::device).is_some_and(|d|&d==choice)||
            !self.ephemeral_usb {self.pending_usb_edit=None;return}
        if self.can_start_guarded_usb(){self.pending_usb_edit=None;self.start_guarded_usb();}
    }

    #[cfg(target_os="linux")]
    fn take_control_choice(&self)->Option<take_control::Choice>{
        if self.busy||self.ephemeral_edit.is_some()||self.takeover_pending.is_some()||self.direct_edit_pending.is_some()||self.pending_refresh.is_some()||self.helper.is_none()||self.editor.active(){return None}
        let profile=self.expected_profile.as_ref()?;
        if self.selected_profile.as_deref()!=Some(profile.id.as_str())||self.socket.as_ref()!=Some(&profile.socket){return None}
        let owner=self.owner_state.as_ref().filter(|o|o.configured&&o.active&&o.service_available&&o.error.is_none())?;
        if ProfileIdentity::from_state(owner).ok().as_ref()!=Some(profile){return None}
        let status=self.status.as_ref().filter(|s|s.connected&&s.transport.as_deref()==Some("usb")&&s.guarded_single_hid_enabled!=Some(true)&&s.edit_session.is_none()&&s.error.is_none())?;
        if status.device.as_deref()!=Some(profile.product.as_str())||status.owner_identity.as_deref()!=Some(profile.serial.as_str()){return None}
        let generation=status.session_generation.filter(|g|*g>0)?;
        Some(take_control::Choice{profile:profile.clone(),generation})
    }
    #[cfg(target_os="linux")]
    fn tick_take_control(&mut self,now:Instant){
        let recovery=self.takeover_recheck_choice();
        let choice=recovery.clone().or_else(||if self.edit_guide_open{self.take_control_choice()}else{None});
        self.take_control_readiness.tick(choice,self.helper.as_ref(),&self.epoch,self.generation,now);
        // A fresh visual status alone is not managed-process proof. The same
        // read-only helper must certify the exact service/peer PID, socket,
        // USB identity and generation, after explicit recovery.
        if let Some(c)=recovery{
            if self.takeover_recheck_choice().as_ref()==Some(&c)&&
                self.take_control_readiness.token(&c,self.generation,now).is_some(){
                self.takeover_pending=None;self.takeover_uncertain=false;self.takeover_recheck=false;
                self.take_control_readiness.clear();
            }
        }
    }
    #[cfg(target_os="linux")]
    fn start_take_control(&mut self){
        let Some(choice)=self.take_control_choice()else{return};
        let Some(token)=self.take_control_readiness.token(&choice,self.generation,Instant::now())else{return};
        let helper=self.helper.as_ref().unwrap().clone();
        let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_nanos()).unwrap_or(0);
        let Some(parent)=choice.profile.socket.parent()else{return};
        if nonce==0{return}
        let path=parent.join(format!("gui-edit-{}-{:x}.sock",std::process::id(),nonce));
        let product=choice.profile.product.clone();let serial=choice.profile.serial.clone();
        self.reset_session();self.socket=Some(path.clone());self.ephemeral_edit=Some((product.clone(),serial.clone()));
        self.selected=Some(Device{name:product,transport:"usb".into(),usb_serial:Some(serial),..Default::default()});
        self.takeover_pending=Some((self.generation,choice.profile.clone(),path.clone()));self.takeover_uncertain=false;self.takeover_recheck=false;
        self.busy=true;self.monitoring=true;
        if self.tx.send(Request::Connect(self.generation,Target::TakeControl(choice,token,helper,path))).is_err(){
            self.takeover_pending=None;self.reset_session();self.errors.push("Edit worker unavailable".into());
        }
    }
    #[cfg(target_os="linux")]
    fn take_control_finished(&mut self,generation:u64,clean:bool){
        let Some((g,profile,_))=self.takeover_pending.as_ref()else{return};
        if *g!=generation{return}
        let profile=profile.clone();
        let same=self.expected_profile.as_ref()==Some(&profile)&&self.selected_profile.as_deref()==Some(profile.id.as_str());
        let prior=self.errors.last().cloned();
        if same&&self.ephemeral_edit.is_some(){self.reset_session();let _=self.tx.send(Request::Stop);}
        if !clean {
            self.takeover_uncertain=true;self.takeover_recheck=false;
            if let Some(error)=prior{if self.errors.last()!=Some(&error){self.errors.push(error);}}
            self.errors.push("Could not verify that Edit closed. Check this keyboard before editing or flashing again.".into());
            return
        }
        self.takeover_pending=None;self.takeover_uncertain=false;self.takeover_recheck=false;
        if same&&self.socket.is_none(){
            if let Some(error)=prior{if self.errors.last()!=Some(&error){self.errors.push(error);}}
            self.check_owner();
        }
    }
    #[cfg(target_os="linux")]
    fn recheck_takeover(&mut self){
        let Some((_,profile,_))=self.takeover_pending.as_ref()else{return};
        if !self.takeover_uncertain||self.busy{return}
        let profile=profile.clone();
        if !self.registry.as_ref().is_some_and(|r|r.error.is_none()&&r.profiles.iter().any(|p|ProfileIdentity::from_state(p).ok().as_ref()==Some(&profile))){
            self.errors.push("Saved keyboard changed; cannot verify previous Edit closure.".into());return;
        }
        self.takeover_recheck=true;self.select_board(&profile.id);
    }
    #[cfg(target_os="linux")]
    fn takeover_recheck_choice(&self)->Option<take_control::Choice>{
        if !self.takeover_uncertain||!self.takeover_recheck||self.busy||self.pending_refresh.is_some()||self.ephemeral_edit.is_some(){return None}
        let (_,profile,path)=self.takeover_pending.as_ref()?;
        if self.expected_profile.as_ref()!=Some(profile)||self.selected_profile.as_deref()!=Some(profile.id.as_str())||
           self.socket.as_ref()!=Some(&profile.socket)||!path.symlink_metadata().is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound){return None}
        let owner=self.owner_state.as_ref().filter(|s|s.configured&&s.active&&s.service_available&&s.error.is_none())?;
        if ProfileIdentity::from_state(owner).ok().as_ref()!=Some(profile){return None}
        let status=self.status.as_ref().filter(|s|s.connected&&s.transport.as_deref()==Some("usb")&&s.guarded_single_hid_enabled!=Some(true)&&s.edit_session.is_none()&&s.error.is_none())?;
        if status.device.as_deref()!=Some(profile.product.as_str())||status.owner_identity.as_deref()!=Some(profile.serial.as_str()){return None}
        Some(take_control::Choice{profile:profile.clone(),generation:status.session_generation.filter(|g|*g>0)?})
    }
    fn selected_lease_device(&self)->Option<Device>{
        #[cfg(target_os="linux")] if self.direct_edit_pending.is_some(){return None}
        if self.busy||self.ephemeral_usb||self.ephemeral_ble||self.ephemeral_edit.is_some()||self.socket.is_some()||self.selected_profile.is_some()||self.helper.is_none(){return None}
        let d=self.enrollment_usb.and_then(|i|self.devices.get(i))?.clone();
        let serial=d.usb_serial.as_deref().filter(|s|valid_owner_serial(s))?;
        if !d.eligible_usb()||self.devices.iter().filter(|other|other.usb_serial.as_deref()==Some(serial)).count()!=1||
            !self.registry.as_ref().is_some_and(|r|r.service_available&&r.error.is_none()&&r.profiles.iter().all(|p|p.configured&&ProfileIdentity::from_state(p).is_ok_and(|i|i.serial!=serial))){return None}
        Some(d)
    }
    fn inspect_selected_lease(&mut self){
        if let Some(d)=self.selected_lease_device(){self.serial_lease_review=None;self.owner_action(OwnerAction::InspectSerialLease{product:d.name,serial:d.usb_serial.unwrap()});}
    }
    fn archive_selected_lease(&mut self){
        let Some(d)=self.selected_lease_device()else{return};
        let Some(review)=self.serial_lease_review.as_ref()else{return};
        if review.state!="stale"||review.product!=d.name||Some(&review.serial)!=d.usb_serial.as_ref(){return}
        let Some(token)=review.token.clone()else{return};
        self.serial_lease_review=None;
        self.owner_action(OwnerAction::ArchiveSerialLease{product:d.name,serial:d.usb_serial.unwrap(),token});
    }
    fn recovery_usb_token(&self,now:Instant)->Option<String>{
        let d=self.selected_lease_device()?;
        if !self.can_inspect_usb(&d)||self.owner_other_pending!=0||self.owner_read_pending.is_some(){return None}
        let choice=UsbChoice::device(&d)?;
        // Only automatically obtained fresh exact stale proof can authorize
        // this explicit human action. No guessed tokens, no live takeover.
        self.usb_readiness.stale_token(&choice,self.generation,now)
    }
    fn recover_and_open_usb(&mut self,now:Instant){
        let Some(d)=self.selected_lease_device()else{return};
        let Some(choice)=UsbChoice::device(&d)else{return};
        let Some(token)=self.recovery_usb_token(now)else{return};
        self.serial_lease_review=None;self.usb_readiness.clear();
        self.recovering_usb=Some(choice.clone());
        self.owner_action(OwnerAction::ArchiveSerialLease{product:choice.product,serial:choice.serial,token});
        if !self.busy{self.recovering_usb=None;}
    }
    fn apply_serial_lease(&mut self,result:Result<SerialLeaseReview,String>){
        self.owner_other_pending=self.owner_other_pending.saturating_sub(1);
        self.busy=false;
        if let Some(choice)=self.recovering_usb.take(){
            self.usb_readiness.clear();
            let exact=self.selected_lease_device().filter(|d|UsbChoice::device(d).as_ref()==Some(&choice));
            match (result,exact){
                (Ok(r),Some(d)) if r.product==choice.product&&r.serial==choice.serial&&r.state=="archived"&&r.archive.is_some()&&self.can_inspect_usb(&d)=>{
                    // The helper atomically archives only its still-verified
                    // stale inode. The worker independently verifies the exact
                    // identity and ownership again before opening layout/watch.
                    self.inspect_usb(d);
                }
                (Ok(r),_)=>{self.technical_notes.push(&r.reason);self.serial_lease_review=None;
                    self.errors.push("Connection was not reopened. Check this keyboard again.".into());}
                (Err(e),_)=>{self.technical_notes.push(&e);self.serial_lease_review=None;
                    self.errors.push("Couldn’t recover this connection. Check this keyboard again.".into());}
            }
            return
        }
        match result{
            Ok(r) if self.selected_lease_device().is_some_and(|d|d.name==r.product&&d.usb_serial.as_ref()==Some(&r.serial))=>{self.usb_readiness.clear();self.serial_lease_review=Some(r)},
            Ok(_)=>{self.serial_lease_review=None;self.errors.push("Selected USB identity changed; lease review discarded".into());},
            Err(e)=>{self.serial_lease_review=None;self.errors.push(e);}
        }
    }
    fn needs_onboarding(&self)->bool{
        self.helper.is_some()&&self.socket.is_none()&&!self.ephemeral_ble&&!self.ephemeral_usb&&
        !(self.registry.as_ref().is_some_and(|r|!r.profiles.is_empty())&&self.owner_state.is_none()&&!self.adding_board)
    }
    fn show_setup_usb(&mut self,ui:&mut egui::Ui){
        use connection_view::{Kind,Signal};
        let usb=self.chosen_usb();
        let found=self.devices.iter().filter(|d|d.eligible_usb()).count();
        let availability=usb.as_ref().map(|_|self.selected_usb_availability(Instant::now()));
        let signal=match availability{
            Some(UsbAvailability::Ready)=>Signal::Ready,
            Some(UsbAvailability::Busy)=>Signal::Busy,
            Some(UsbAvailability::Recovery)=>Signal::Recovery,
            Some(UsbAvailability::Unknown)=>Signal::Unknown,
            Some(UsbAvailability::Checking)=>Signal::Checking,
            Some(UsbAvailability::Offline)=>Signal::Offline,
            None if found>0=>Signal::Detected,
            None if self.busy=>Signal::Scanning,
            None=>Signal::Waiting,
        };
        connection_view::connection_card(ui,Kind::Usb,signal,"setup-usb","USB data cable","",|ui|{
            if found==0 {ui.label(RichText::new("Plug in a USB data cable.").size(14.).color(bench::ink()));}
            else{
                ui.label(RichText::new(format!("{found} keyboard{} detected",if found==1{""}else{"s"})).font(bench::display(14.)).color(bench::ink()));
                for (i,d) in self.devices.iter().enumerate().filter(|(_,d)|d.eligible_usb()){
                    let label=d.name.as_str();
                    #[cfg(target_os="linux")]let local=remembered_ui::unique_memory(self.remembered.records(),d);
                    #[cfg(target_os="linux")]let label=local.and_then(|r|r.label.as_deref()).unwrap_or(label);
                    let selected=self.enrollment_usb==Some(i);
                    connection_view::board_panel(ui,selected,("setup-usb",d.name.as_str(),d.usb_serial.as_deref(),i),|ui|{
                        if ui.add_enabled(!self.busy,egui::Button::new(RichText::new(label).font(bench::display(14.))).selected(selected).min_size(Vec2::new(ui.available_width(),32.))).clicked(){
                            self.usb_replug=None;self.enrollment_usb=Some(i);self.enrollment_confirmed=false;self.serial_lease_review=None;self.usb_readiness.clear();self.pending_usb_edit=None;
                        }
                        #[cfg(target_os="linux")] if local.is_some(){ui.label(RichText::new("Saved on this computer").size(11.).color(bench::dim()));}
                        let duplicate=self.devices.iter().filter(|other|other.eligible_usb()&&other.name==d.name).count()>1;
                        if duplicate{ui.label(RichText::new(d.usb_serial.as_deref().unwrap_or("")).font(bench::mono(10.)).color(bench::dim()));}
                        else{ui.collapsing("Identity",|ui|{ui.label(RichText::new(d.usb_serial.as_deref().unwrap_or("")).font(bench::mono(10.)).color(bench::dim()));});}
                    });
                }
            }
            let usb=self.chosen_usb();
            if let Some(d)=usb{
                let availability=self.selected_usb_availability(Instant::now());
                let can=self.can_inspect_usb(&d)&&availability.can_try();
                if self.recovering_usb.is_some(){
                    ui.horizontal(|ui|{ui.spinner();ui.label("Recovering connection…");});
                }else{
                    match availability{
                        UsbAvailability::Recovery=>{
                            ui.label("The previous connection is closed. Workbench will keep its reservation as a backup.");
                            let ready=self.recovery_usb_token(Instant::now()).is_some();
                            if bench::primary(ui,"Recover & open",ready){self.recover_and_open_usb(Instant::now());}
                        }
                        UsbAvailability::Checking=>{ui.horizontal(|ui|{ui.spinner();ui.label("Checking this keyboard…");});}
                        UsbAvailability::Busy=>{
                            ui.label(availability.message());
                            if bench::primary(ui,"Check again",!self.busy){self.usb_readiness.clear();self.serial_lease_review=None;}
                        }
                        UsbAvailability::Offline=>{ui.label(availability.message());}
                        UsbAvailability::Ready|UsbAvailability::Unknown=>{
                            ui.label(RichText::new(availability.message()).size(12.).color(bench::dim()));
                            ui.horizontal_wrapped(|ui|{
                                if bench::primary(ui,"Read only",can){self.inspect_usb(d.clone());}
                                #[cfg(target_os="linux")]
                                if bench::ghost(ui,"Edit",can){self.open_usb_edit(d.clone());}
                                if bench::ghost(ui,"Check again",!self.busy){self.usb_readiness.clear();self.serial_lease_review=None;}
                            });
                            #[cfg(target_os="linux")]
                            ui.label(RichText::new("Edits require confirmation on the keyboard.").size(11.).color(bench::dim()));
                        }
                    }
                }
                egui::CollapsingHeader::new("Connection help").default_open(false).show(ui,|ui|{
                    ui.label("Workbench never stops another app automatically.");
                    if bench::ghost(ui,"Check leftover connection",self.selected_lease_device().is_some()){self.inspect_selected_lease();}
                    if let Some(review)=self.serial_lease_review.clone(){
                        ui.label(match review.state.as_str(){
                            "absent"=>"No leftover local connection found.","live"=>"This connection is still in use.",
                            "stale"=>"A leftover connection was found. Review before moving it.",
                            "archived"=>"Previous connection moved aside. Check availability again.",
                            _=>"Could not verify a leftover connection; nothing changed."
                        });
                        ui.collapsing("Technical details",|ui|{ui.label(format!("{} · {}: {}",review.product,review.serial,review.reason));if let Some(path)=review.archive.as_ref(){ui.label(format!("Backup: {path}"));}});
                        if review.state=="stale"&&bench::ghost(ui,"Move leftover connection aside",self.selected_lease_device().is_some()&&review.token.is_some()){self.archive_selected_lease();}
                    }
                });
            }else if found>0{ui.label(RichText::new("Select a keyboard to check availability.").size(12.).color(bench::dim()));}
        });
    }
    fn show_setup_ble(&mut self,ui:&mut egui::Ui){
        use connection_view::{Kind,Signal};
        let paired:Vec<_>=self.devices.iter().enumerate().filter(|(_,d)|d.eligible_ble()&&!self.enrolled_ble_match(d)).map(|(i,d)|(i,d.clone())).collect();
        let count=paired.len();
        let signal=if count>0{Signal::Detected}else if self.busy{Signal::Scanning}else{Signal::Waiting};
        connection_view::connection_card(ui,Kind::Bluetooth,signal,"setup-ble","Bluetooth","",|ui|{
            if count==0{
                ui.label(RichText::new("Pair in system Bluetooth settings.").size(14.).color(bench::ink()));
                ui.label(RichText::new("Connect it there and return here.").size(12.).color(bench::dim()));
            }else{
                ui.label(RichText::new(format!("{count} paired keyboard{}",if count==1{""}else{"s"})).font(bench::display(14.)).color(bench::ink()));
                for (i,d) in &paired{
                    let i=*i;
                    let label=d.name.as_str();
                    #[cfg(target_os="linux")]let local=remembered_ui::unique_memory(self.remembered.records(),d);
                    #[cfg(target_os="linux")]let label=local.and_then(|r|r.label.as_deref()).unwrap_or(label);
                    let selected=self.enrollment_ble==Some(i);
                    connection_view::board_panel(ui,selected,("setup-ble",d.name.as_str(),d.ble_id.as_deref(),i),|ui|{
                        if ui.add_enabled(!self.busy,egui::Button::new(RichText::new(label).font(bench::display(14.))).selected(selected).min_size(Vec2::new(ui.available_width(),32.))).clicked(){
                            self.usb_replug=None;self.enrollment_ble=Some(i);self.enrollment_confirmed=false;
                        }
                        #[cfg(target_os="linux")]if local.is_some(){ui.label(RichText::new("Saved on this computer").size(11.).color(bench::dim()));}
                        let duplicate=paired.iter().filter(|(_,other)|other.name==d.name).count()>1;
                        if duplicate{ui.label(RichText::new(d.ble_id.as_deref().unwrap_or("")).font(bench::mono(10.)).color(bench::dim()));}
                        else{ui.collapsing("Identity",|ui|{ui.label(RichText::new(d.ble_id.as_deref().unwrap_or("")).font(bench::mono(10.)).color(bench::dim()));});}
                    });
                }
            }
            if self.can_use_paired_ble(){
                let chosen=self.enrollment_ble.and_then(|i|self.devices.get(i)).filter(|d|d.eligible_ble()).cloned();
                if bench::primary(ui,"Use Bluetooth now",!self.busy&&chosen.is_some()){
                    if let Some(d)=chosen.clone(){self.connect_paired_ble(d);}
                }
                ui.label(RichText::new("Read-only, this session.").size(11.).color(bench::dim()));
            }else if count>0{ui.label(RichText::new("Select a paired board for optional automatic switching below.").size(12.).color(bench::dim()));}
        });
    }
    fn show_setup_link(&mut self,ui:&mut egui::Ui){
        connection_view::frame().show(ui,|ui|{
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Automatic USB / Bluetooth switching").font(bench::display(19.)).color(bench::ink()));
            ui.label(RichText::new("Optional. Link the same two physical connections once.").size(13.).color(bench::dim()));
            if self.adding_board{ui.label(RichText::new("Existing boards keep running.").size(12.).color(bench::dim()));}
            if !self.devices.iter().any(Device::eligible_usb){
                ui.label("Connect a USB data cable first.");
            }else if !self.devices.iter().any(Device::eligible_ble){ui.label("Pair and connect Bluetooth in system settings.");}
            if self.adding_board{
                ui.label("Board label");ui.text_edit_singleline(&mut self.enrollment_alias);
            }
            if let (Some(usb),Some(ble))=(self.enrollment_usb.and_then(|i|self.devices.get(i)),self.enrollment_ble.and_then(|i|self.devices.get(i))){
                ui.label(RichText::new(format!("{}  ↔  {}",usb.name,ble.name)).font(bench::display(16.)).color(bench::ink()));
                ui.checkbox(&mut self.enrollment_confirmed,"Both entries are the same physical keyboard.");
                let ready=!self.busy&&self.recovery_allows_setup()&&self.enrollment_confirmed&&(!self.adding_board||!self.enrollment_alias.trim().is_empty());
                if bench::primary(ui,"Enroll, start & enable at login",ready){self.enroll_selected();}
                ui.label(RichText::new("Starts the read-only owner now and at sign-in. Unplug USB after it is live.").size(12.).color(bench::dim()));
            }else if self.devices.iter().any(Device::eligible_usb)&&self.devices.iter().any(Device::eligible_ble){
                ui.label(RichText::new("Select the matching USB and Bluetooth entries above.").size(12.).color(bench::dim()));
            }
        });
    }
    fn show_onboarding(&mut self,ui:&mut egui::Ui){
        connection_view::heading(ui,"Connect your keyboard","Choose USB or Bluetooth.");
        connection_view::errors(ui,&self.errors);
        let recovery=self.owner_state.as_ref().and_then(|s|s.socket_recovery.clone());
        let blocked=self.owner_state.as_ref().and_then(|s|s.error.as_deref()).is_some_and(|e|e.contains("Selected owner socket already exists"));
        if self.first_run_recovery()&&(blocked||recovery.is_some()){
            let details=recovery.as_ref().map(|r|{let mut d=vec![r.reason.clone()];if let Some(a)=r.archive.as_ref(){d.push(format!("Saved backup: {a}"));}d}).unwrap_or_default();
            connection_view::warning(ui,"Finish previous setup","Check the previous local owner connection. An active owner will not be stopped.",&details);
            ui.horizontal_wrapped(|ui|{
                if let Some(r)=recovery.as_ref(){if r.state=="stale"{if let Some(token)=r.token.as_ref(){
                    if bench::ghost(ui,"Move stale socket aside",!self.busy){self.owner_action(OwnerAction::RecoverStale(token.clone()));}
                }}}
                if recovery.as_ref().is_none_or(|r|r.state!="archived")&&bench::ghost(ui,"Check owner socket",!self.busy){self.owner_action(OwnerAction::InspectStale);}
            });
            ui.add_space(8.);
        }
        if self.owner_state.as_ref().is_some_and(|s|s.configured){
            connection_view::warning(ui,"Saved owner needs attention","Check the existing owner before opening another connection.",&[]);
            if bench::ghost(ui,"Check owner",!self.busy){self.check_owner();}
        }else if self.owner_state.as_ref().is_some_and(|s|s.service_available){
            ui.horizontal_wrapped(|ui|{
                if bench::ghost(ui,"Scan devices",!self.busy){self.discover();}
                ui.label(RichText::new("Devices refresh automatically.").size(12.).color(bench::dim()));
            });ui.add_space(8.);
            if ui.available_width()>=690.{
                ui.columns(2,|columns|{self.show_setup_usb(&mut columns[0]);self.show_setup_ble(&mut columns[1]);});
            }else{
                self.show_setup_usb(ui);ui.add_space(10.);self.show_setup_ble(ui);
            }
            ui.add_space(10.);self.show_setup_link(ui);
            #[cfg(target_os="linux")]
            ui.label(RichText::new("Opened boards are saved here automatically.").size(12.).color(bench::dim()));
        }else{
            connection_view::connection_card(ui,connection_view::Kind::Usb,if self.busy{connection_view::Signal::Scanning}else{connection_view::Signal::Unknown},"setup-owner","Prepare connection",
                if self.busy{"Checking owner service…"}else{"Owner service unavailable. Check setup before opening a keyboard."},|ui|{
                    if bench::ghost(ui,"Retry owner check",!self.busy){self.check_owner();}
                });
        }
    }
    fn connect_shared(&mut self) {
        let Some(path) = self.socket.clone() else { return; };
        self.reset_session();
        self.selected = None;
        self.busy = true;
        self.monitoring = true;
        let _ = self.tx.send(Request::Connect(self.generation, Target::Shared(path)));
    }
    fn accept_direct_identity(&self,name:Option<&str>,transport:Option<&str>)->bool{
        self.selected.as_ref().is_some_and(|d|if self.ephemeral_usb{transport==Some("usb")&&name==Some(d.name.as_str())}else{d.matches_product(name,transport)})
    }
    fn clear_layout(&mut self){
        #[cfg(target_os="linux")] {self.editor.observe(None);self.editor_reopen=None;}
        // Invalidate raw actions, search index and selected key together.
        self.layout=None;
        self.layout_error=None;
        self.layout_recovery.reset();self.layout_retry_permitted=false;
        self.layout_stale=false;
        self.preview_layer=None;
        self.search=SearchState::default();
        self.selected_key=None;
        self.variant=0;
        self.pending_refresh=None;
        self.latest_refresh.store(0,Ordering::Release);
    }
    fn stop_mismatch(&mut self,error:String){
        self.reset_session();
        self.selected=None;
        self.errors.push(error);
        let _=self.tx.send(Request::Stop);
    }
    fn refresh_shared(&mut self){
        self.layout_recovery.reset();self.refresh_shared_attempt();
    }
    /// Only an existing managed, exact read-only owner subscription may
    /// re-read its layout. No new owner/service, device claim, write, edit
    /// reopen or uncertain teardown is recoverable through this path.
    fn read_only_layout_key(&self)->Option<(u64,SharedIdentity,PathBuf)>{
        if self.busy||self.owner_other_pending!=0||self.owner_read_pending.is_some()||self.pending_refresh.is_some()||self.pending_enrollment.is_some()||self.pending_usb_edit.is_some()||
            self.ephemeral_edit.is_some()||self.ephemeral_reader.is_some()||self.ephemeral_usb||self.ephemeral_ble||self.diagnostics.open||
            self.wiring_guide.open||self.game_open||self.training.pending||!self.maintenance.transfer_quiescent(){return None}
        #[cfg(target_os="linux")]
        if self.editor.active()||self.edit_guide_open||self.behavior_panel.open||self.behavior_panel.is_pending()||self.combo_panel.open||self.combo_panel.pending()||self.editor_reopen.is_some()||self.takeover_pending.is_some()||
            self.takeover_uncertain||self.direct_edit_pending.is_some()||self.direct_edit_uncertain||self.acquired_edit_session.is_some(){return None}
        #[cfg(all(target_os="linux",feature="first-flash-beta"))]
        if self.firmware_transfer.open||self.firmware_transfer.active_transfer()||!self.firmware_mutations.clear(){return None}
        let profile=self.expected_profile.as_ref()?;
        let path=self.socket.as_ref()?;
        if self.helper.is_none()||self.selected_profile.as_ref()!=Some(&profile.id)||path!=&profile.socket||
            !self.owner_state.as_ref().is_some_and(|s|s.configured&&s.active&&s.error.is_none()&&ProfileIdentity::from_state(s).ok().as_ref()==Some(profile)){return None}
        let status=self.status.as_ref().filter(|s|s.connected&&s.device.as_ref()==Some(&profile.product)&&s.owner_identity.as_ref()==Some(&profile.serial))?;
        #[cfg(target_os="linux")]
        if status.guarded_single_hid_enabled==Some(true)||status.edit_session.is_some(){return None}
        let identity=self.shared_identity.as_ref()?;
        if identity.owner.as_ref()!=Some(&profile.serial)||identity.generation.is_none()||SharedIdentity::status(status).ok().as_ref()!=Some(identity){return None}
        Some((self.generation,identity.clone(),path.clone()))
    }
    fn managed_layout_failed(&mut self,error:String,allow_retry:bool){
        let key=self.read_only_layout_key();
        if !allow_retry{
            self.layout_recovery.reset();
            if key.is_some(){self.technical_notes.push(&error);self.layout_error=Some("Layout read interrupted. Re-read when the keyboard is ready.".into());}else{self.layout_error=Some(error);}
            return
        }
        let Some(key)=key else{self.layout_recovery.reset();self.layout_error=Some(error);return};
        self.technical_notes.push(&error);
        // Never keep an old geometry/action snapshot while recovering.
        self.layout=None;self.search=SearchState::default();self.selected_key=None;self.preview_layer=None;self.variant=0;self.layout_stale=false;
        match self.layout_recovery.failed(key,Instant::now()){
            read_recovery::RecoveryState::Pending=>self.layout_error=None,
            read_recovery::RecoveryState::Exhausted=>self.layout_error=Some("Keyboard connected, layout unavailable. Re-read to try again.".into()),
        }
    }
    fn tick_layout_recovery(&mut self,now:Instant,backlog:bool){
        if !self.layout_recovery.pending()||backlog{return}
        if let Some(key)=self.read_only_layout_key(){
            if self.layout_recovery.take_due(&key,now){self.refresh_shared_attempt();}
        }else{
            self.layout_recovery.cancel_pending();
            if self.status.as_ref().is_some_and(|s|s.connected){self.layout_error=Some("Layout unavailable. Re-read when the keyboard is ready.".into());}
        }
    }
    /// A managed status viewer is a socket-only reader. This gate is
    /// deliberately independent of transient watch/layout busy, but excludes
    /// every explicit owner or editor operation and uncertain teardown.
    fn watch_recovery_profile(&self)->Option<ProfileIdentity>{
        if self.owner_other_pending!=0||self.owner_read_pending.is_some()||self.pending_enrollment.is_some()||
            self.pending_usb_edit.is_some()||self.ephemeral_edit.is_some()||self.ephemeral_reader.is_some()||self.ephemeral_usb||self.ephemeral_ble||
            self.diagnostics.open||self.wiring_guide.open||self.game_open||self.training.pending||!self.maintenance.transfer_quiescent(){return None}
        #[cfg(target_os="linux")]
        if self.editor.active()||self.edit_guide_open||self.behavior_panel.open||self.behavior_panel.is_pending()||self.combo_panel.open||self.combo_panel.pending()||self.editor_reopen.is_some()||
            self.takeover_pending.is_some()||self.takeover_uncertain||self.direct_edit_pending.is_some()||
            self.direct_edit_uncertain||self.acquired_edit_session.is_some(){return None}
        #[cfg(all(target_os="linux",feature="first-flash-beta"))]
        if self.firmware_transfer.open||self.firmware_transfer.active_transfer()||!self.firmware_mutations.clear(){return None}
        let profile=self.expected_profile.as_ref()?;
        if self.helper.is_none()||self.selected_profile.as_ref()!=Some(&profile.id)||self.socket.as_ref()!=Some(&profile.socket)||
            !self.owner_state.as_ref().is_some_and(|s|s.configured&&s.active&&s.error.is_none()&&ProfileIdentity::from_state(s).ok().as_ref()==Some(profile)){return None}
        if self.status.as_ref().is_some_and(|s|s.device.as_ref()!=Some(&profile.product)||s.owner_identity.as_ref()!=Some(&profile.serial)){return None}
        #[cfg(target_os="linux")]
        if self.status.as_ref().is_some_and(|s|s.guarded_single_hid_enabled==Some(true)||s.edit_session.is_some()){return None}
        Some(profile.clone())
    }
    fn schedule_watch_recovery(&mut self,now:Instant)->bool{
        if !self.monitoring{return false}
        let Some(profile)=self.watch_recovery_profile()else{return false};
        let Some(identity)=self.shared_identity.clone().filter(|i|i.product==profile.product&&i.owner.as_ref()==Some(&profile.serial)&&i.generation.is_some())else{return false};
        let mut attempts=0;
        if let Some(prior)=self.watch_recovery.as_ref(){
            if prior.profile!=profile||prior.identity.transition(&identity).is_err(){return false}
            attempts=prior.attempts;
        }
        if attempts>=2{return false}
        let delay=if attempts==0{Duration::from_millis(350)}else{Duration::from_millis(1100)};
        let notes=std::mem::take(&mut self.technical_notes);
        self.reset_session();self.technical_notes=notes;
        self.selected=None;self.shared_identity=Some(identity.clone());
        self.watch_recovery=Some(SharedWatchRecovery{profile,identity,attempts:attempts+1,due:Some(now+delay),started:None,verified_since:None});
        self.busy=true;
        // Close only our old viewer. No service stop or HID acquisition.
        let _=self.tx.send(Request::Stop);
        true
    }
    fn tick_watch_recovery(&mut self,now:Instant,backlog:bool){
        if backlog{return}
        let Some(state)=self.watch_recovery.as_ref()else{return};
        if self.watch_recovery_profile().as_ref()!=Some(&state.profile){
            self.watch_recovery=None;
            return
        }
        if state.verified_since.is_some_and(|since|now.saturating_duration_since(since)>=Duration::from_secs(10)){
            self.watch_recovery=None;return
        }
        if state.started.is_some_and(|start|now.saturating_duration_since(start)>=Duration::from_secs(5))&&self.status.is_none(){
            if !self.schedule_watch_recovery(now){
                self.stop_mismatch("Keyboard status unavailable. Reconnect to try again.".into());
            }
            return
        }
        if !state.due.is_some_and(|due|now>=due){return}
        let path=state.profile.socket.clone();
        let state=self.watch_recovery.as_mut().unwrap();
        state.due=None;state.started=Some(now);
        self.monitoring=true;self.busy=true;
        if self.tx.send(Request::Connect(self.generation,Target::Shared(path))).is_err(){
            self.stop_mismatch("Keyboard status unavailable. Reconnect to try again.".into());
        }
    }
    fn show_technical_notes(&self,ui:&mut egui::Ui){
        if self.technical_notes.empty(){return}
        ui.collapsing("Connection details",|ui|for line in self.technical_notes.entries(){ui.small(line);});
    }
    fn refresh_shared_attempt(&mut self){
        let Some(path)=self.socket.clone() else{return};
        if self.pending_refresh.is_some() || !self.status.as_ref().is_some_and(|s|s.connected) {return}
        self.refresh_seq=self.refresh_seq.wrapping_add(1);
        let id=self.refresh_seq;
        self.pending_refresh=Some(id);
        self.layout_retry_permitted=true;
        self.latest_refresh.store(id,Ordering::Release);
        self.busy=true;
        self.layout_error=None;
        if self.tx.send(Request::RefreshShared(self.generation,id,path)).is_err(){
            self.pending_refresh=None;self.latest_refresh.store(0,Ordering::Release);self.busy=false;
            self.layout_recovery.reset();self.layout_retry_permitted=false;self.layout_error=Some("Couldn’t read the keyboard layout. Reconnect the selected board and re-read.".into());
        }
    }
    fn apply_shared_status(&mut self,status:Status){
        #[cfg(target_os="linux")]
        if self.watch_recovery.is_some()&&(status.guarded_single_hid_enabled==Some(true)||status.edit_session.is_some()){
            self.stop_mismatch("Recovered status was not read-only. Choose the keyboard again.".into());return
        }
        #[cfg(target_os="linux")]
        if self.takeover_pending.is_some()&&self.ephemeral_edit.is_some()&&self.acquired_edit_session.as_ref().is_none_or(|s|status.edit_session.as_ref()!=Some(s)){
            self.stop_mismatch("Take control session changed; no editor opened".into());return
        }
        #[cfg(target_os="linux")]
        if let Some((product,serial))=self.ephemeral_reader.as_ref(){
            if !status.connected||status.error.is_some()||status.transport.as_deref()!=Some("usb")||status.device.as_ref()!=Some(product)||status.owner_identity.as_ref()!=Some(serial)||status.session_generation!=Some(1)||status.guarded_single_hid_enabled!=Some(false)||status.edit_session.is_some(){
                self.stop_mismatch("Read-only inspection connection ended or identity changed. Reconnect explicitly.".into());return
            }
        }
        if let Some((product,serial))=self.ephemeral_edit.as_ref(){
            if !status.connected||status.transport.as_deref()!=Some("usb")||status.device.as_ref()!=Some(product)||status.owner_identity.as_ref()!=Some(serial)||status.guarded_single_hid_enabled!=Some(true){
                self.stop_mismatch(status.error.unwrap_or("Guarded USB session disconnected or identity changed. Reconnect explicitly.".into()));return
            }
        }
        if let Some(serial)=status.owner_identity.as_deref(){
            let Some(product)=status.device.as_deref().filter(|p|!p.is_empty()) else{
                self.stop_mismatch("Enrolled status has no product identity".into());return
            };
            if !valid_owner_serial(serial){self.stop_mismatch("Malformed enrolled owner identity".into());return}
            let announced=(product.to_owned(),serial.to_owned());
            if self.announced_owner.as_ref().is_some_and(|old|old!=&announced){
                self.stop_mismatch("Shared owner changed its announced identity; viewer stopped".into());return
            }
            self.announced_owner=Some(announced);
        }else if self.announced_owner.is_some(){
            self.stop_mismatch("Enrolled owner identity disappeared; viewer stopped".into());return
        }
        if let Some(expected)=self.owner_state.as_ref().filter(|s|s.configured){
            if expected.owner_identity!=status.owner_identity || expected.device!=status.device {
                self.stop_mismatch("Shared status does not match the configured local enrollment; viewer stopped".into());return
            }
        }
        if !status.connected {
            // Offline events for an enrolled owner must preserve its identity.
            // Generation may be absent offline; never render the old keymap.
            if self.shared_identity.as_ref().is_some_and(|old|
                old.owner!=status.owner_identity ||
                status.device.as_ref().is_some_and(|name|name!=&old.product)) {
                self.stop_mismatch("Offline status changed shared owner identity; viewer stopped".into());return
            }
            self.clear_layout();
            if let Some(recovery)=self.watch_recovery.as_mut(){recovery.started=None;recovery.verified_since=None;}
            self.status=Some(status);
            self.busy=false;
            return
        }
        let next=match SharedIdentity::status(&status){Ok(i)=>i,Err(e)=>{self.stop_mismatch(e);return}};
        let changed=match self.shared_identity.as_ref(){
            None=>true,
            Some(old)=>match old.transition(&next){Ok(c)=>c,Err(e)=>{self.stop_mismatch(e);return}}
        };
        let recovering=!self.status.as_ref().is_some_and(|s|s.connected);
        #[cfg(target_os="linux")]
        let changed=changed||self.status.as_ref().is_some_and(|old|old.edit_session!=status.edit_session);
        if changed || recovering {self.clear_layout();}
        if self.ephemeral_reader.is_none(){self.selected=Some(Device{name:next.product.clone(),transport:next.transport.clone(),..Device::default()});}
        else if self.selected.as_ref().is_none_or(|d|d.name!=next.product||d.transport!=next.transport||d.usb_serial!=next.owner){
            self.stop_mismatch("Selected physical USB identity changed during inspection.".into());return
        }
        if let Some(recovery)=self.watch_recovery.as_mut(){
            recovery.identity=next.clone();recovery.started=None;
            if recovery.verified_since.is_none(){recovery.verified_since=Some(Instant::now());}
        }
        self.shared_identity=Some(next);
        self.status=Some(status);
        if changed || recovering {self.refresh_shared();}
        else {self.busy=self.pending_refresh.is_some();}
    }
    fn apply_shared_layout(&mut self,id:u64,result:Result<LayoutReply,String>){
        if self.pending_refresh!=Some(id) {return}
        self.pending_refresh=None;self.latest_refresh.store(0,Ordering::Release);self.busy=false;
        let permitted=std::mem::take(&mut self.layout_retry_permitted);
        #[cfg(target_os="linux")] let reopen=self.editor_reopen.take();
        #[cfg(target_os="linux")] let allow_retry=permitted&&reopen.is_none();
        #[cfg(not(target_os="linux"))] let allow_retry=permitted;
        if !self.status.as_ref().is_some_and(|s|s.connected) {self.layout_recovery.reset();return}
        match result{
            Ok(r) if r.connected=>{
                #[cfg(target_os="linux")]
                if self.ephemeral_reader.is_some()&&(r.guarded_single_hid_enabled!=Some(false)||r.edit_session.is_some()){
                    self.stop_mismatch("Inspection layout was not read-only; viewer stopped.".into());return
                }
                let got=match SharedIdentity::layout(&r){Ok(i)=>i,Err(e)=>{self.stop_mismatch(e);return}};
                let Some(expected)=self.shared_identity.as_ref() else{return};
                if expected.product!=got.product || expected.owner!=got.owner {
                    self.stop_mismatch("Layout returned a different shared owner identity; viewer stopped".into());return
                }
                if expected.generation==got.generation && expected.transport!=got.transport {
                    self.stop_mismatch("Layout transport disagrees with the live session; viewer stopped".into());return
                }
                if expected!=&got {
                    // A late reply can belong to the preceding or next
                    // generation. Do not display it or adopt identity from
                    // layout alone. Wait for status, or explicitly re-read.
                    self.managed_layout_failed("Layout arrived from a different session; waiting for matching live status.".into(),allow_retry);
                    return
                }
                if (r.layout.is_none()||r.keymap.is_none())&&allow_retry&&self.read_only_layout_key().is_some(){
                    self.managed_layout_failed("Incomplete layout or keymap response.".into(),true);return
                }
                self.layout_recovery.reset();
                self.variant=r.layout.as_ref().map_or(0,|l|l.default_variant);
                self.layout=Some(r);
                self.search.variant=None;
                self.layout_stale=false;
                #[cfg(target_os="linux")] {
                    self.on_editor_layout_capture();
                    if let Some(previous)=reopen{self.reopen_editor_after_refresh(previous);}
                }
            }
            Ok(r)=>{
                if self.shared_identity.as_ref().is_some_and(|expected|r.device.as_ref().is_some_and(|p|p!=&expected.product)||r.owner_identity.as_ref().is_some_and(|owner|Some(owner)!=expected.owner.as_ref())){
                    self.stop_mismatch("Offline layout changed selected owner identity; viewer stopped".into());return
                }
                self.managed_layout_failed(r.error.unwrap_or("Layout unavailable for current owner session".into()),allow_retry);
            }
            Err(e)=>self.managed_layout_failed(e,allow_retry)
        }
    }
    #[cfg(target_os="linux")]
    fn behavior_read_allowed(&self)->bool {
        !self.busy&&!self.direct_edit_uncertain&&!self.takeover_uncertain&&
            (self.direct_edit_pending.is_none()&&self.takeover_pending.is_none()||self.bound_edit_owner()||self.reader_live_owner())&&
            !self.editor.active()&&!self.edit_guide_open&&!self.combo_panel.open&&!self.combo_panel.pending()&&self.pending_refresh.is_none()
    }
    #[cfg(target_os="linux")]
    fn read_behavior_panel(&mut self){
        if !self.behavior_read_allowed(){return}
        if self.can_start_behavior_reader(){
            if let Some(runtime)=std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from){self.start_behavior_reader(&runtime);}
            else{self.errors.push("Private runtime directory unavailable".into());}
            return
        }
        let selected=self.socket.as_ref().zip(self.status.as_ref()).and_then(|(p,s)|{
            behavior_inspector::Identity::from_status(s).map(|i|(p.clone(),i))
        });
        let id=self.behavior_panel.begin(selected.as_ref().map(|(_,i)|i.clone()));
        if let (Some(id),Some((path,identity)))=(id,selected){
            if self.tx.send(Request::ReadBehaviors(self.generation,id,path)).is_err(){
                self.behavior_panel.receive(id,Err("Selected owner worker unavailable".into()),Some(&identity));
            }
        }
    }
    #[cfg(target_os="linux")]
    fn bound_edit_owner(&self) -> bool {
        (self.helper.is_none()||self.ephemeral_edit.is_some()) && self.status.as_ref().is_some_and(|status| {
            status.connected && status.transport.as_deref() == Some("usb")
                && status.guarded_single_hid_enabled == Some(true)
                && status.edit_session.as_ref().is_some_and(|session| {
                    session.valid()
                        && self.socket.as_ref().and_then(|path| path.to_str()) == Some(session.socket.as_str())
                        && status.owner_identity.as_deref() == Some(session.serial.as_str())
                        && status.device.as_deref() == Some(session.product.as_str())
                        && status.session_generation == Some(session.generation)
                })
        })
    }

    #[cfg(target_os="linux")]
    fn edit_access(&self, position: Option<editor_state::Position>) -> edit_access::Access {
        use edit_access::Access;
        let Some(status) = self.status.as_ref().filter(|status| status.connected) else {
            return Access::Offline;
        };
        if status.transport.as_deref() != Some("usb") { return Access::ConnectUsb; }
        if !self.bound_edit_owner() { return Access::ReadOnly; }
        if self.pending_refresh.is_some() { return Access::Reading; }
        let Some(reply) = self.layout.as_ref().filter(|_| !self.layout_stale) else { return Access::Refresh; };
        match &reply.lock {
            Some(lock) if lock.unlocking || !lock.locked => return Access::Relock,
            None => return Access::Refresh,
            _ => {}
        }
        if !reply.layout.as_ref().is_some_and(|layout| layout.default_variant == self.variant) {
            return Access::DefaultLayout;
        }
        if let Some(position) = position {
            if !reply.keymap.as_ref().and_then(|map| map.action(
                position.layer.into(), position.row.into(), position.col.into(),
            )).is_some_and(|action| editor_state::editable_old(action,position.layer)) {
                return Access::UnsupportedKey;
            }
            if self.editor_selection(position).is_none() { return Access::Refresh; }
        }
        Access::Ready
    }

    #[cfg(target_os="linux")]
    fn editor_selection(&self,pos:editor_state::Position)->Option<editor_state::Selection>{
        if (self.helper.is_some()&&self.ephemeral_edit.is_none())||self.layout_stale||self.pending_refresh.is_some()||
            self.editor_layout_revision==0||self.editor_layout_revision==u64::MAX{return None}
        let socket=self.socket.as_ref()?;
        let status=self.status.as_ref().filter(|s|s.connected&&s.guarded_single_hid_enabled==Some(true)&&s.transport.as_deref()==Some("usb"))?;
        let reply=self.layout.as_ref().filter(|r|r.connected&&r.guarded_single_hid_enabled==Some(true)&&r.transport.as_deref()==Some("usb"))?;
        let session=status.edit_session.as_ref()?;
        if !session.valid()||socket.to_str()!=Some(session.socket.as_str())||
            status.owner_identity.as_deref()!=Some(session.serial.as_str())||status.device.as_deref()!=Some(session.product.as_str())||
            status.session_generation!=Some(session.generation)||
            reply.edit_session.as_ref()!=Some(session)||reply.session_generation!=Some(session.generation)||
            reply.owner_identity.as_deref()!=Some(session.serial.as_str())||reply.device.as_deref()!=Some(session.product.as_str()){return None}
        let capture=reply.capture_id.filter(|&c|c>0)?;
        let layout=reply.layout.as_ref()?;
        if self.variant!=layout.default_variant{return None}
        let variant=layout.variants.get(layout.default_variant)?;
        let k=reply.keymap.as_ref()?;
        let (layer,row,col)=(usize::from(pos.layer),usize::from(pos.row),usize::from(pos.col));
        let old=k.action(layer,row,col)?.clone();
        let lock=reply.lock.as_ref()?;
        let mut physical_positions=Vec::with_capacity(variant.keys.len());
        for key in &variant.keys{physical_positions.push((u8::try_from(key.row).ok()?,u8::try_from(key.col).ok()?))}
        physical_positions.sort_unstable();
        if physical_positions.windows(2).any(|w|w[0]==w[1]){return None}
        let selection=editor_state::Selection{session:session.clone(),layout_revision:self.editor_layout_revision,capture_id:capture,
            position:pos,old,rows:u16::try_from(k.rows).ok()?,cols:u16::try_from(k.cols).ok()?,layers:u16::try_from(k.layers).ok()?,
            in_default_physical_layout:physical_positions.contains(&(pos.row,pos.col)),physical_positions,
            locked:lock.locked,unlocking:lock.unlocking,guarded_single_hid_enabled:true};
        selection.editable().then_some(selection)
    }
    #[cfg(target_os="linux")]
    fn combo_selection(&self)->Option<combo_editor::Selection>{
        if !self.bound_edit_owner(){return None}
        let reply=self.layout.as_ref()?;let layout=reply.layout.as_ref()?;let variant=layout.variants.get(layout.default_variant)?;
        let keymap=reply.keymap.as_ref()?;
        let selected=variant.keys.iter().find_map(|key|self.editor_selection(editor_state::Position{layer:0,row:u8::try_from(key.row).ok()?,col:u8::try_from(key.col).ok()?}))?;
        let mut triggers=selected.physical_positions.iter().filter_map(|&(r,c)|keymap.action(0,usize::from(r),usize::from(c)).and_then(editor_state::exact_hid).map(str::to_owned)).collect::<Vec<_>>();
        triggers.sort();triggers.dedup();
        Some(combo_editor::Selection{session:selected.session,capture_id:selected.capture_id,revision:selected.layout_revision,physical:selected.physical_positions,triggers})
    }
    #[cfg(target_os="linux")]
    fn send_combo_request(&mut self,request:combo_editor::Request){
        let id=request.request_id();
        let sent=self.socket.clone().is_some_and(|path|self.tx.send(Request::ComboEdit(self.generation,path,request)).is_ok());
        if !sent{let live=self.combo_selection();self.combo_panel.receive(id,Err("Owner worker unavailable".into()),live.as_ref());}
        #[cfg(feature="first-flash-beta")]
        if sent{self.firmware_mutations.submitted();}
    }
    #[cfg(target_os="linux")]
    fn on_editor_layout_capture(&mut self){
        self.editor_layout_revision=self.editor_layout_revision.checked_add(1).unwrap_or(u64::MAX);
        let live=self.editor.target().map(|t|t.position).and_then(|p|self.editor_selection(p));
        self.editor.observe(live.as_ref());
        if let Some((previous,keys))=self.editor.take_restore(){
            let selected=self.combo_selection().filter(|s|s.session==previous.session&&s.capture_id>previous.capture_id&&s.revision>previous.revision);
            let fresh=selected.and_then(|s|keys.iter().map(|k|self.editor_selection(editor_state::Position{layer:0,row:k.row,col:k.col}).filter(|e|e.session==s.session&&e.capture_id==s.capture_id&&e.old==k.old)).collect::<Option<Vec<_>>>());
            if let Some(first)=fresh.and_then(|v|v.into_iter().next()){self.editor.restore_batch(first,keys);}
            else{self.editor.enable_quick();self.editor.note("The keyboard layout changed. Start a fresh draft.".into());}
        }
        if let Some((previous,new))=self.editor_highlight.take(){
            let fresh=self.editor_selection(previous.position);
            if fresh.as_ref().is_some_and(|s|s.session==previous.session&&s.capture_id>previous.capture_id&&s.old==new){
                self.preview_layer=Some(usize::from(previous.position.layer));
                self.selected_key=Some((usize::from(previous.position.layer),usize::from(previous.position.row),usize::from(previous.position.col)));
            }else{self.editor.note("The subsequent layout did not match the acknowledged change; inspect the fresh keymap and lock.".into());}
        }
    }
    #[cfg(target_os="linux")]
    fn key_edit_snapshot(&self,pos:editor_state::Position)->Option<key_edit_intent::Snapshot>{
        if self.layout_stale||self.pending_refresh.is_some(){return None}
        key_edit_intent::Snapshot::capture(self.status.as_ref()?,self.layout.as_ref()?,self.variant,pos)
    }
    #[cfg(target_os="linux")]
    fn activate_key_editor(&mut self,pos:editor_state::Position){
        if self.editor.active()||self.edit_guide_open||self.combo_panel.open||self.behavior_panel.open{return}
        self.key_edit_notice=None;
        if self.edit_access(Some(pos))==edit_access::Access::Ready {self.open_editor(pos);return}
        self.key_edit_intent=self.key_edit_snapshot(pos).map(|snapshot|{
            let label=editor_state::exact_candidate(&snapshot.old).unwrap_or_else(||"Selected key".into());
            key_edit_intent::Intent{snapshot,label,generation:self.generation,opening:false}
        });
        self.edit_guide_open=true;
    }
    #[cfg(target_os="linux")]
    fn begin_key_edit_transition(&mut self,managed:bool){
        // A click on the compact Open Edit action is explicit session intent,
        // never a write authorization. Preserve a local target only if still
        // the same verified board/layout immediately before that transition.
        let intent=self.key_edit_intent.take();
        if intent.as_ref().is_some_and(|i|i.opening||!i.matches(self.generation,self.key_edit_snapshot(i.snapshot.position).as_ref())){
            self.key_edit_notice=Some("The selected key or keyboard changed. Close and choose the key again.");
            self.edit_guide_open=true;return
        }
        let previous=self.generation;
        if managed{self.start_take_control();}else{self.start_guarded_usb();}
        if let Some(mut i)=intent{
            if self.generation!=previous&&self.ephemeral_edit.as_ref().is_some_and(|(product,serial)|
                product==&i.snapshot.choice.product&&serial==&i.snapshot.choice.serial){
                i.begin_opening(self.generation);self.key_edit_intent=Some(i);self.edit_guide_open=true;
            }else if self.generation==previous{
                self.key_edit_intent=Some(i);self.edit_guide_open=true;
            }
            // A failed or changed session never adopts another board.
        }
    }
    #[cfg(target_os="linux")]
    fn advance_key_edit_intent(&mut self){
        let Some(i)=self.key_edit_intent.as_ref().filter(|i|i.opening)else{return};
        if i.generation!=self.generation||!self.ephemeral_edit.as_ref().is_some_and(|(product,serial)|
            product==&i.snapshot.choice.product&&serial==&i.snapshot.choice.serial){
            self.key_edit_intent=None;self.key_edit_notice=Some("The selected keyboard changed. Choose the key again.");return
        }
        if self.busy||self.pending_refresh.is_some()||self.layout.is_none()||self.status.is_none(){return}
        let pos=i.snapshot.position;
        if !i.matches(self.generation,self.key_edit_snapshot(pos).as_ref()){
            self.key_edit_intent=None;self.key_edit_notice=Some("The keyboard layout or binding changed. Close and select the key again.");return
        }
        if self.edit_access(Some(pos))!=edit_access::Access::Ready{return}
        self.key_edit_intent=None;self.edit_guide_open=false;self.key_edit_notice=None;
        self.selected_key=Some((pos.layer.into(),pos.row.into(),pos.col.into()));
        self.preview_layer=Some(pos.layer.into());
        self.open_editor(pos);
    }
    #[cfg(target_os="linux")]
    fn cancel_key_edit_on_escape(&mut self,ctx:&egui::Context){
        // The focused access dialog owns Escape before queued acquisition
        // events can open the next editor. Do not consume another panel's
        // keys, or any input when this application is unfocused.
        if self.edit_guide_open&&!self.editor.active()&&ctx.input(|i|i.focused)&&
            ctx.input_mut(|i|i.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){
            self.close_key_edit_guide();
        }
    }
    #[cfg(target_os="linux")]
    fn close_key_edit_guide(&mut self){
        let cancel_opening=self.key_edit_intent.as_ref().is_some_and(|i|i.opening&&i.generation==self.generation&&
            self.ephemeral_edit.as_ref().is_some_and(|(p,s)|p==&i.snapshot.choice.product&&s==&i.snapshot.choice.serial));
        self.key_edit_intent=None;self.key_edit_notice=None;self.edit_guide_open=false;
        if cancel_opening{self.disconnect();}
    }
    #[cfg(target_os="linux")]
    fn open_editor(&mut self,pos:editor_state::Position){
        let Some(selection)=self.editor_selection(pos)else{return};
        if !editor_dialog::Dialog::supports_quick(&selection){
            if self.editor.has_batch(){self.editor.cancel_quick_target();self.editor.note("Finish or discard your base-layer draft before editing this binding.".into());return}
            if self.editor.quick_mode(){self.editor.clear_batch();}
        }
        let layer=self.layout.as_ref().and_then(|r|r.keymap.as_ref()).map(|k|layer_title(k,usize::from(pos.layer))).unwrap_or_default();
        match self.editor.open(selection.clone(),layer){
            Ok(())=>self.preview_layer=Some(usize::from(pos.layer)),
            Err(editor_dialog::OpenError::RefreshRequired)=>self.refresh_for_editor(selection),
            Err(editor_dialog::OpenError::Other(e))=>self.layout_error=Some(e),
        }
    }
    #[cfg(target_os="linux")]
    fn refresh_for_editor(&mut self,previous:editor_state::Selection){
        // One read-only refresh per explicit edit click. Never rerun a preview,
        // retain a candidate, unlock, confirm or submit a write automatically.
        self.clear_layout();self.refresh_shared();
        if self.pending_refresh.is_some(){self.editor_reopen=Some(previous);}
        else{self.layout_error=Some("Couldn’t refresh the keyboard layout. Reconnect the selected board and re-read.".into());}
    }
    #[cfg(target_os="linux")]
    fn reopen_editor_after_refresh(&mut self,previous:editor_state::Selection){
        // The same physical position must still exist in a strictly newer
        // locked capture on the exact live bound session. No identity adoption.
        let Some(fresh)=self.editor_selection(previous.position).filter(|s|s.session==previous.session&&
            s.layout_revision>previous.layout_revision&&s.capture_id>previous.capture_id)else{
            self.layout_error=Some("Couldn’t refresh the selected key. Re-read the locked layout before editing.".into());return
        };
        let layer=self.layout.as_ref().and_then(|r|r.keymap.as_ref()).map(|k|layer_title(k,usize::from(fresh.position.layer))).unwrap_or_default();
        match self.editor.open(fresh.clone(),layer){
            Ok(())=>{
                self.preview_layer=Some(usize::from(fresh.position.layer));
                self.selected_key=Some((usize::from(fresh.position.layer),usize::from(fresh.position.row),usize::from(fresh.position.col)));
            },
            Err(editor_dialog::OpenError::RefreshRequired)=>self.layout_error=Some("Couldn’t refresh the selected key. Re-read the locked layout before editing.".into()),
            Err(editor_dialog::OpenError::Other(e))=>self.layout_error=Some(e),
        }
    }
    #[cfg(target_os="linux")]
    fn receive_edit(&mut self,id:u64,result:Result<editor_state::BoundReply,String>){
        let live=self.editor.target().map(|t|t.position).and_then(|p|self.editor_selection(p));
        if self.editor.receive(id,result,live.as_ref()){
            self.editor_highlight=self.editor.complete_target();
            self.clear_layout();self.refresh_shared();
        }
    }
    #[cfg(target_os="linux")]
    fn show_editor(&mut self,ctx:&egui::Context){
        self.editor.set_practice_context(self.practice_open);
        let live=self.editor.target().map(|t|t.position).and_then(|p|self.editor_selection(p));
        let geometry=live.as_ref().and_then(|_|self.layout.as_ref()).and_then(|r|{
            let l=r.layout.as_ref()?;Some((l.variants.get(l.default_variant)?,r.keymap.as_ref()?))
        });
        match self.editor.show(ctx,live.as_ref(),geometry){
            Some(editor_dialog::Action::Send(request))=>{
                if let Some(path)=self.socket.clone(){
                    let id=request.request_id();

                    let sent=self.tx.send(Request::Edit(self.generation,path,request));
                    if sent.is_err(){
                        self.receive_edit(id,Err("Owner worker unavailable".into()));
                    }
                    #[cfg(all(target_os="linux",feature="first-flash-beta"))]
                    if sent.is_ok(){self.firmware_mutations.submitted();}
                }
            },
            Some(editor_dialog::Action::Refresh)=>{self.clear_layout();self.refresh_shared();}
            Some(editor_dialog::Action::RefreshEditor(previous))=>self.refresh_for_editor(previous),
            Some(editor_dialog::Action::BatchReview(keys))=>{
                if let Some(request)=self.combo_selection().and_then(|s|self.combo_panel.begin_batch(s,keys)){
                    self.editor.clear_batch();
                    if self.practice_open{self.practice.set_capture_paused(true,ctx.input(|i|i.time));}
                    self.send_combo_request(request);
                }else{self.editor.note("Read the exact keyboard again before review. Your draft is still here.".into());}
            },
            Some(editor_dialog::Action::PairedReview(target,candidate))=>{
                if let Some(s)=self.combo_selection(){if let Some(request)=self.combo_panel.begin_pair(s,target,candidate){self.send_combo_request(request);}}
            },
            None=>{}
        }
    }
    fn disconnect(&mut self) {
        self.reset_session();
        self.selected = None;
        let _ = self.tx.send(Request::Stop);
    }
    #[cfg(all(target_os="linux",feature="first-flash-beta"))]
    fn firmware_transfer_quiescent(&self,backlog:bool)->bool{
        !backlog&&!self.busy&&!self.ephemeral_usb&&self.ephemeral_edit.is_none()&&self.ephemeral_reader.is_none()&&!self.reader_opening&&self.takeover_pending.is_none()&&self.direct_edit_pending.is_none()&&self.firmware_mutations.clear()&&
        self.pending_enrollment.is_none()&&self.pending_refresh.is_none()&&
        !self.training.pending&&!self.editor.active()&&!self.editor.has_batch()&&!self.edit_guide_open&&!self.behavior_panel.is_pending()&&!self.combo_panel.pending()&&!self.combo_panel.open&&
        self.maintenance.transfer_quiescent()
    }
    fn drain(&mut self) -> bool {
        self.maintenance.drain();
        let started = Instant::now();
        for _ in 0..FRAME_EVENT_LIMIT {
            let Ok(event) = self.rx.try_recv() else { return false };
            // Consume completion before generation filtering, including stale
            // operations; never clear this fence merely because UI busy changed.
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            if matches!(&event,Event::Owner(..)|Event::Registry(..)|Event::SerialLease(..)|Event::OwnerRead(..)|Event::Edit(..)|Event::ComboEdit(..)){
                self.firmware_mutations.settled();
            }
            if matches!(&event,Event::Owner(g,_)|Event::Registry(g,_)|Event::SerialLease(g,_) if *g!=self.generation){self.owner_other_pending=self.owner_other_pending.saturating_sub(1);}
            match event {
                Event::Devices(g, result) if g == self.generation => {
                    self.busy = false;
                    match result {
                        Ok(d) => { self.devices = d.devices.into_iter().filter(Device::supported).collect(); for e in d.errors{self.manual_scan_fault(&e,false);} }
                        Err(e) => self.manual_scan_fault(&e,true),
                    }
                }
                Event::Layout(g, result) if g == self.generation => {
                    match result {
                        Ok(r) if r.connected && self.accept_direct_identity(r.device.as_deref(), r.transport.as_deref()) && (!self.ephemeral_ble||r.direct_serial.as_deref().is_some_and(valid_owner_serial)) && (!self.ephemeral_usb||self.ephemeral_serial.is_some()&&r.direct_serial==self.ephemeral_serial) => {
                            if self.ephemeral_ble{self.ephemeral_serial=r.direct_serial.clone();}
                            self.variant = r.layout.as_ref().map_or(0, |l| l.default_variant);
                            self.layout = Some(r);
                            self.search.variant=None;
                            self.layout_stale = false;
                        }
                        Ok(r) if r.connected => {
                            self.reset_session();
                            self.errors.push("Layout returned a different device identity. Monitor stopped.".into());
                            let _ = self.tx.send(Request::Stop);
                        }
                        Ok(r) => self.layout_error = Some(r.error.unwrap_or("Layout unavailable for selected device".into())),
                        Err(e) => self.layout_error = Some(e),
                    }
                }
                Event::OwnerRead(g,id,kind,result) if g==self.generation=>self.apply_owner_read(id,kind,result),
                Event::Owner(g,result) if g==self.generation=>self.apply_owner_state(result),
                Event::Registry(g,result) if g==self.generation=>self.apply_registry(result),
                Event::SerialLease(g,result) if g==self.generation=>self.apply_serial_lease(result),
                #[cfg(target_os="linux")] Event::DirectEditFinished(g,clean)=>self.direct_edit_finished(g,clean),
                #[cfg(target_os="linux")]
                Event::TakeControlAcquired(g,session) if g==self.generation=>{
                    if self.takeover_pending.as_ref().is_some_and(|(expected,profile,_)|*expected==g&&profile.product==session.product&&profile.serial==session.serial)&&
                        self.socket.as_ref().and_then(|p|p.to_str())==Some(session.socket.as_str())&&session.valid(){self.acquired_edit_session=Some(session);}
                    else{self.stop_mismatch("Take control receipt did not match selected keyboard".into());}
                }
                #[cfg(target_os="linux")]
                Event::TakeControlFinished(g,clean)=>self.take_control_finished(g,clean),
                Event::SharedLayout(g,id,result) if g==self.generation=>self.apply_shared_layout(id,result),
                #[cfg(target_os="linux")]
                Event::Behaviors(g,id,result) if g==self.generation=>{
                    let current=self.status.as_ref().and_then(behavior_inspector::Identity::from_status);
                    self.behavior_panel.receive(id,result,current.as_ref());
                },
                #[cfg(target_os="linux")]
                Event::ComboEdit(g,id,result) if g==self.generation=>{
                    let live=self.combo_selection();self.combo_panel.receive(id,result,live.as_ref());
                },
                #[cfg(target_os="linux")]
                Event::Edit(g,id,result) if g==self.generation=>self.receive_edit(id,result),
                Event::Status(g,status) if g==self.generation && self.socket.is_some() => {
                    if let Some(e)=status.error.as_deref(){self.technical_notes.push(e);}
                    self.status_received = Some(Instant::now());
                    self.apply_shared_status(status);
                }
                Event::Status(g, status) if g == self.generation => {
                    if let Some(e)=status.error.as_deref(){self.technical_notes.push(e);}
                    self.status_received = Some(Instant::now());
                    self.busy = false;
                    if self.ephemeral_usb&&!status.connected&&self.wait_for_usb_replug(false){continue;}
                    if (self.ephemeral_ble||self.ephemeral_usb) && (!status.connected||self.ephemeral_serial.is_none()||status.direct_serial!=self.ephemeral_serial||self.layout.as_ref().and_then(|r|r.device.as_ref())!=status.device.as_ref()){
                        let reason=status.error.unwrap_or("Temporary read-only session ended or identity changed; choose the keyboard again".into());
                        let fault=ConnectionFault::from_diagnostic(&reason);
                        if fault==ConnectionFault::Other{self.stop_mismatch(reason);}else{self.stop_mismatch(fault.message().to_owned());self.technical_notes.push(&reason);}
                    } else if status.connected && !self.accept_direct_identity(status.device.as_deref(), status.transport.as_deref()) {
                        self.reset_session();
                        self.errors.push("Monitor returned a different device identity. Monitor stopped.".into());
                        let _ = self.tx.send(Request::Stop);
                    } else {
                        if !status.connected && self.layout.is_some() { self.layout_stale = true; }
                        if self.ephemeral_usb&&status.connected{self.usb_reconnecting=false;}
                        #[cfg(target_os="linux")]self.remember_verified_open(&status);
                        self.status = Some(status);
                    }
                }
                Event::InvalidStatus(g,e) if g==self.generation=>{
                    let fault=ConnectionFault::from_diagnostic(&e);
                    // Initial exact USB reader could fail because another
                    // process or a stale per-serial lease exists. Move back to
                    // the selected identity's passive check, not an automatic
                    // retry or edit. Never adopt an identity mismatch.
                    let lease_attention=e.to_ascii_lowercase().contains("owner lease needs attention");
                    if self.ephemeral_usb&&self.ephemeral_edit.is_none()&&self.layout.is_none()&&self.status.is_none()&&lease_attention&&self.selected.as_ref().is_some_and(|d|discovery_refresh::unique_index(&self.devices,d).is_some())&&self.helper.is_some(){
                        let exact=self.selected.clone();self.reset_session();self.selected=None;
                        self.enrollment_usb=exact.as_ref().and_then(|d|discovery_refresh::unique_index(&self.devices,d));
                        self.technical_notes.push(&e);
                        let _=self.tx.send(Request::Stop);
                        self.tick_usb_readiness(Instant::now());
                    }else if (self.ephemeral_ble||self.ephemeral_usb)&&self.ephemeral_edit.is_none()&&fault!=ConnectionFault::Other{
                        self.stop_mismatch(fault.message().to_owned());self.technical_notes.push(&e);
                    }else if self.socket.is_some()||self.ephemeral_ble||self.ephemeral_usb{self.stop_mismatch(e);}
                    else{self.busy=false;self.errors.push(e);}
                }
                Event::BackendDiagnostic(g,e) if g==self.generation=>self.technical_notes.push(&e),
                Event::Error(g, e) if g == self.generation => {
                    self.busy = false;
                    self.technical_notes.push(&e);
                    if self.schedule_watch_recovery(Instant::now()){continue;}
                    if self.watch_recovery.is_some(){self.stop_mismatch("Keyboard status unavailable. Reconnect to try again.".into());continue;}
                    let guarded=self.ephemeral_edit.is_some();
                    #[cfg(target_os="linux")]let guarded=guarded||self.takeover_pending.is_some()||self.direct_edit_pending.is_some()||self.takeover_uncertain||self.direct_edit_uncertain;
                    let message=if guarded{e}else{ConnectionFault::from_diagnostic(&e).message().to_owned()};
                    if self.errors.last()!=Some(&message){self.errors.push(message);if self.errors.len()>20{self.errors.remove(0);}}
                }
                Event::Ended(g) if g == self.generation => {
                    if self.wait_for_usb_replug(false)||self.schedule_watch_recovery(Instant::now()){continue;}
                    let prior = self.errors.last().cloned().or_else(|| self.layout_error.clone());
                    let notes=std::mem::take(&mut self.technical_notes);
                    self.reset_session();self.technical_notes=notes;
                    if self.socket.is_some() { self.selected = None; }
                    self.errors.push(prior.unwrap_or_else(|| if self.socket.is_some() {
                        "Shared owner unavailable or subscription closed. Reconnect to retry.".into()
                    } else { "Status monitor exited. Reconnect to retry.".into() }));
                }
                Event::AgentSchema(Some((path, schema))) => {
                    self.agent_cli = Some(path);
                    self.agent_schema = Some(schema);
                }
                Event::Route(id,result) if self.latest_route.load(Ordering::Acquire)==id=>{
                    self.training.pending=false;
                    match result {
                        Err(error)=>{self.training.status="unknown".into();self.training.reason=Some(error);}
                        Ok(value)=>{
                            let Some((hit_layer,hit_row,hit_col))=self.training.hit.as_ref().map(|hit|(hit.layer,hit.row,hit.col)) else{continue};
                            let matched=value.get("matches").and_then(serde_json::Value::as_array).and_then(|items|items.first());
                            if matched.and_then(|item|item.get("layer")).and_then(serde_json::Value::as_u64)!=Some(hit_layer as u64)||
                               matched.and_then(|item|item.get("row")).and_then(serde_json::Value::as_u64)!=Some(hit_row as u64)||
                               matched.and_then(|item|item.get("col")).and_then(serde_json::Value::as_u64)!=Some(hit_col as u64){
                                self.training.status="unknown".into();self.training.reason=Some("Route planner returned a different physical binding.".into());continue
                            }
                            let path=matched.and_then(|item|item.get("access_path"));
                            self.training.status=path.and_then(|item|item.get("status")).and_then(serde_json::Value::as_str).unwrap_or("unknown").into();
                            self.training.reason=path.and_then(|item|item.get("reason")).and_then(serde_json::Value::as_str).map(str::to_owned);
                            self.training.routes=matched.and_then(|item|item.get("access_paths")).and_then(serde_json::Value::as_array)
                                .cloned().unwrap_or_default();
                            if self.training.routes.is_empty()&&self.training.status=="candidate"{
                                if let Some(path)=path{self.training.routes.push(path.clone());}
                            }
                            self.training.selected_route=0;
                        }
                    }
                }
                _ => {}
            }
            if self.owner_read_pending.is_some(){self.busy=true;}
            if started.elapsed() >= FRAME_EVENT_BUDGET {
                return true;
            }
        }
        true
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        let _ = self.tx.send(Request::Shutdown);
        let (_, closed) = event_channel();
        // Unblock a background sender before joining the worker.
        drop(std::mem::replace(&mut self.rx, closed));
        if let Some(w) = self.worker.take() { let _ = w.join(); }
    }
}

#[derive(Default)]
struct TrainingState {
    hit:Option<SearchHit>,
    query:String,
    status:String,
    reason:Option<String>,
    routes:Vec<serde_json::Value>,
    selected_route:usize,
    pending:bool,
    overlay:bool,
    gesture:Option<String>,
    details: bool,
}
fn route_marks(training: &TrainingState) -> Vec<RouteMark> {
    training_view::route_marks(training.routes.get(training.selected_route))
}

fn training_panel(ui: &mut egui::Ui, state: &mut TrainingState, keymap: Option<&Keymap>, is_tap_hold: bool) -> (Option<String>, bool) {
    let mut replan = None;
    let mut close = false;
    bench::panel(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if let Some(hit) = &state.hit {
                ui.label(RichText::new(format!("Train {}", hit.face)).font(bench::display(16.)));
            }
            ui.label(RichText::new(if state.pending { "Finding a route…" } else { "From the default layer" })
                .font(bench::mono(10.)).color(bench::dim()));
            training_view::route_picker(ui, state.routes.len(), &mut state.selected_route, false);
            if is_tap_hold {
                for (label, branch) in [("Tap", "tap"), ("Hold", "hold")] {
                    if ui.selectable_label(state.gesture.as_deref() == Some(branch), label).clicked() {
                        replan = Some(branch.into());
                    }
                }
            }
            ui.checkbox(&mut state.overlay, "Floating overlay")
                .on_hover_text("Shows the reported layer without recording keystrokes.");
            if !state.routes.is_empty() || state.reason.is_some() {
                ui.toggle_value(&mut state.details, "Details");
            }
            if ui.button("Close").clicked() { close = true; }
        });
        if let Some(route) = state.routes.get(state.selected_route) {
            training_view::steps(ui, route, keymap, false);
            if state.details {
                ui.label("Candidate route. Physical execution hasn’t been verified.");
                if let (Some(hit), Some(map)) = (&state.hit, keymap) {
                    if let Some(raw) = map.label(hit.layer, hit.row, hit.col) {
                        ui.label(RichText::new(raw).font(bench::mono(11.)));
                    }
                }
                if let Some(assumptions) = route["assumptions"].as_array() {
                    for assumption in assumptions.iter().filter_map(serde_json::Value::as_str) {
                        ui.label(assumption);
                    }
                }
                if route["steps"].as_array().is_some_and(|steps|
                    steps.iter().any(|step| step["target_action"] == "macro_trigger"))
                {
                    ui.label("This key runs a macro. Its body isn’t shown.");
                }
            }
        } else if !state.pending {
            let message = match state.status.as_str() {
                "not_found_within_model" => "No route found in the supported model.",
                "unknown_target_gesture" => "The key is reachable. Its gesture could not be resolved.",
                _ => "Route unavailable for this key.",
            };
            ui.label(RichText::new(message).color(bench::dim()));
            if state.details && let Some(reason) = &state.reason {
                ui.label(reason);
            }
        }
    });
    (replan, close)
}
fn training_overlay(ctx:&egui::Context,state:&TrainingState,active_layer:Option<usize>,active_name:Option<&str>)->bool{
    if !state.overlay{return false}
    let mut open=true;
    egui::Window::new("TMK · TRAINING")
        .id(egui::Id::new("tmk-training-overlay")).default_pos(Pos2::new(790.,470.))
        .resizable(false).collapsible(false).open(&mut open).show(ctx,|ui|{
            ui.set_min_width(220.);ui.set_max_width(280.);
            ui.label(RichText::new("REPORTED ACTIVE LAYER").font(bench::mono_bold(9.)).color(bench::faint()));
            ui.label(RichText::new(active_layer.map(|layer|format!("L{layer}  {}",active_name.unwrap_or(""))).unwrap_or_else(||"—  not reported".into()))
                .font(bench::display(16.)).color(bench::accent()));
            if let Some(hit)=&state.hit {
                ui.separator();
                ui.label(RichText::new("TRAINING TARGET").font(bench::mono_bold(9.)).color(bench::faint()));
                ui.label(RichText::new(format!("{}  ·  L{} {}",compact(&hit.face),hit.layer,hit.layer_name)).font(bench::mono(11.)).color(bench::ink()));
                if let Some(route)=state.routes.get(state.selected_route){
                    if let Some(steps)=route.get("steps").and_then(serde_json::Value::as_array){
                        ui.label(RichText::new(format!("{} ordered steps",steps.len())).font(bench::mono(10.)).color(bench::dim()));
                    }
                }
            }
            ui.label(RichText::new("Read-only layer telemetry · no keypresses recorded")
                .font(bench::mono(8.5)).color(bench::faint()));
        });
    open
}

/// Keep the keyboard work surface readable on very wide monitors. The child
/// stays full-width at normal window sizes and gains balanced side margins on
/// ultrawide displays.
fn centered_work_area<R>(ui: &mut egui::Ui, max_width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let available = ui.available_width();
    let width = available.min(max_width);
    let side = ((available - width) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            add(ui)
        }).inner
    }).inner
}
fn activity_seconds(duration:Duration)->String {
    if duration.is_zero(){"0s".into()}
    else if duration.as_secs()==0{"<1s".into()}
    else {format!("{}s",duration.as_secs())}
}
fn activity_track(ui:&mut egui::Ui,width:f32,duration:Duration,total:Duration,color:Color32) {
    let (rect,_)=ui.allocate_exact_size(Vec2::new(width,24.),egui::Sense::hover());
    let painter=ui.painter_at(rect);
    painter.rect_filled(rect,4.,bench::case());
    painter.rect_stroke(rect,4.,Stroke::new(1.0_f32,bench::etch_soft()),egui::StrokeKind::Inside);
    let share=if total.is_zero(){0.0}else{(duration.as_secs_f32()/total.as_secs_f32()).clamp(0.0,1.0)};
    if share>0.0 {
        let fill=Rect::from_min_max(rect.min,Pos2::new(rect.left()+rect.width()*share,rect.bottom()));
        painter.rect_filled(fill,4.,color);
    }
    for tick in [0.25_f32,0.5,0.75] {
        let x=rect.left()+rect.width()*tick;
        painter.line_segment([Pos2::new(x,rect.top()+5.),Pos2::new(x,rect.bottom()-5.)],
            Stroke::new(1.0_f32,bench::ink().gamma_multiply(0.20)));
    }
    let label=if total.is_zero(){"—".to_owned()}else{format!("{} · {:.0}%",activity_seconds(duration),share*100.0)};
    let text_color=if share>=0.56&&(color==bench::accent()||color==bench::cyan()){bench::accent_ink()}else{bench::ink()};
    painter.text(rect.center(),egui::Align2::CENTER_CENTER,label,bench::mono_bold(9.),text_color);
}
impl Desktop {
    /// Summarize only layers the owner already reports while this GUI is open.
    /// The best-effort stream is not a complete key or layer event log.
    fn layer_activity(&self, ui: &mut egui::Ui) {
        egui::Frame::new().fill(bench::plate_color()).stroke(Stroke::new(1.0_f32,bench::etch_soft()))
            .inner_margin(egui::Margin::same(12)).corner_radius(6).show(ui, |ui| {
                ui.horizontal(|ui|{
                    ui.vertical(|ui|{
                        ui.label(RichText::new("LAYER TIME").font(bench::mono_bold(12.)).color(bench::accent()));
                        ui.label(RichText::new("THIS SESSION · LOCAL SAMPLE").font(bench::mono(9.)).color(bench::faint()));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        ui.label(RichText::new("NO KEY LOG").font(bench::mono_bold(9.)).color(bench::dim()));
                    });
                });
                ui.add_space(7.);
                let seconds = self.layer_usage.observed().as_secs();
                ui.label(RichText::new(format!("About {seconds}s sampled while the workbench was open."))
                    .font(FontId::proportional(12.)).color(bench::dim()));
                let typing=self.layer_usage.typing();
                let idle=self.layer_usage.idle();
                let unclassified=self.layer_usage.unclassified();
                let total=self.layer_usage.observed();
                if total < Duration::from_millis(500) {
                    ui.label(RichText::new("Waiting for reported layer samples…").font(bench::mono(11.)).color(bench::faint()));
                }
                ui.horizontal_wrapped(|ui| {
                    for (label,duration,color) in [
                        ("TYPING",typing,bench::accent()),
                        ("IDLE",idle,bench::cyan()),
                        ("UNCLASSIFIED",unclassified,bench::dim()),
                    ] {
                        egui::Frame::new().fill(bench::plate_color()).stroke(Stroke::new(1.0_f32,bench::etch_soft()))
                            .inner_margin(egui::Margin::symmetric(10,5)).corner_radius(4).show(ui,|ui|{
                                ui.horizontal(|ui|{
                                    ui.label(RichText::new(label).font(bench::mono_bold(9.)).color(color));
                                    ui.label(RichText::new(activity_seconds(duration)).font(bench::mono_bold(12.)).color(bench::ink()));
                                });
                            });
                    }
                });
                if let Some(keymap) = self.layout.as_ref().and_then(|reply| reply.keymap.as_ref()) {
                        let column_names=["LAYER","TYPING","IDLE","UNKNOWN"];
                        let column_colors=[bench::dim(),bench::accent(),bench::cyan(),bench::dim()];
                        let available=ui.available_width();
                        let label_width=190.0_f32.min((available*0.28).max(124.0));
                        let cell_width=((available-label_width-ui.spacing().item_spacing.x*3.0)/3.0).max(72.0);
                        ui.add_space(7.);
                        ui.horizontal(|ui| {
                            ui.add_sized(Vec2::new(label_width,18.),egui::Label::new(RichText::new(column_names[0]).font(bench::mono_bold(9.)).color(column_colors[0])));
                            for (index,denominator) in [typing,idle,unclassified].into_iter().enumerate() {
                                ui.add_sized(Vec2::new(cell_width,18.),egui::Label::new(RichText::new(format!("{} · {}",column_names[index+1],activity_seconds(denominator)))
                                    .font(bench::mono_bold(9.)).color(column_colors[index+1])));
                            }
                        });
                        for layer in 0..keymap.layers.min(256) {
                            let elapsed=self.layer_usage.layer(layer);
                            let rarity=self.layer_usage.rarity(layer);
                            let name=keymap.layer_names.get(layer).filter(|name|!name.is_empty()).map(String::as_str).unwrap_or("unnamed");
                            ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(Vec2::new(label_width,46.),egui::Layout::top_down(egui::Align::Min),|ui|{
                                    ui.set_max_width(label_width);
                                    ui.add_sized(Vec2::new(label_width,16.),egui::Label::new(RichText::new(format!("L{layer} · {name}")).font(bench::mono(10.5)).color(bench::ink())).truncate());
                                    ui.label(RichText::new(rarity.label()).font(bench::mono(10.5)).color(if rarity==analytics::LayerRarity::Rare{bench::cyan()}else{bench::ink()})).on_hover_text("Active-layer telemetry only, not keypress counts or lifetime usage.");
                                });
                                for (duration,denominator,color) in [
                                    (elapsed.typing,typing,bench::accent()),
                                    (elapsed.idle,idle,bench::cyan()),
                                    (elapsed.unclassified,unclassified,bench::dim()),
                                ] {
                                    activity_track(ui,cell_width,duration,denominator,color);
                                }
                            });
                        }
                }
                if self.layer_usage.missed_intervals() > 0 {
                    ui.label(RichText::new(format!("{} long sample gaps excluded", self.layer_usage.missed_intervals()))
                        .font(bench::mono(10.)).color(bench::faint()));
                }
                ui.label(RichText::new("Layer time uses reported WPM and sleep state. All configured layers are listed; not observed here does not mean unused. A rarity estimate needs 10s of sampled time. Per-key counts are not reported by this firmware. Unclassified samples and long gaps remain separate.")
                    .font(FontId::proportional(12.)).color(bench::dim()));
            });
    }
    fn agent_capabilities(&self, ui: &mut egui::Ui) {
        let title = self.agent_schema.as_ref()
            .map(|schema| format!("Agent tools · {} advertised", schema.operations.len()))
            .unwrap_or_else(|| "Agent tools · CLI schema unavailable".into());
        egui::CollapsingHeader::new(RichText::new(title).font(bench::mono_bold(12.)).color(bench::dim()))
            .id_salt("agent-capabilities")
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.);
                if let Some(schema) = &self.agent_schema {
                    ui.label(RichText::new(format!("Runtime contract · tmk schema --json · {} · wire {}",
                        schema.schema, schema.wire_protocol)).font(bench::mono(11.)).color(bench::accent()));
                    ui.label(RichText::new("Only the installed CLI registry determines which agent operations are available. This list describes package support, not a live device or permission to write.")
                        .font(FontId::proportional(12.)).color(bench::dim()));
                    ui.add_space(4.);
                    for operation in &schema.operations {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&operation.id).font(bench::mono_bold(11.)).color(bench::accent()));
                            ui.label(RichText::new(operation.argv.join(" ")).font(bench::mono(11.)).color(bench::ink()));
                            ui.label(RichText::new(format!("{} · {}", operation.access, operation.scope)).font(bench::mono(10.)).color(bench::dim()));
                            if !operation.optional_flags.is_empty() {
                                ui.label(RichText::new(format!("optional {}", operation.optional_flags.join(" "))).font(bench::mono(10.)).color(bench::faint()));
                            }
                        });
                    }
                    if !schema.unavailable.is_empty() {
                        ui.add_space(4.);
                        ui.label(RichText::new(format!("Unavailable in this package: {}", schema.unavailable.join(" · ")))
                            .font(bench::mono(10.)).color(bench::faint()));
                    }
                    if !schema.unimplemented.is_empty() {
                        ui.label(RichText::new(format!("Not implemented: {}", schema.unimplemented.join(" · ")))
                            .font(bench::mono(10.)).color(bench::faint()));
                    }
                    if !schema.note.is_empty() {
                        ui.label(RichText::new(&schema.note).font(FontId::proportional(11.)).color(bench::dim()));
                    }
                } else {
                    ui.label(RichText::new("No sibling `tmk` command returned a valid `tmk.agent.command-registry.v1` document. Agent operations are not guessed.")
                        .font(FontId::proportional(12.)).color(bench::dim()));
                }
            });
    }

    /// One accessible disclosure for technical detail: reported telemetry,
    /// management-link vs output truthfulness, lock state and safety notes.
    fn session_details(&mut self, ui: &mut egui::Ui, bound_owner: bool) {
        egui::CollapsingHeader::new(RichText::new("Session details").font(bench::mono_bold(12.)).color(bench::dim()))
            .id_salt("session-details")
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.);
                let live = self.status.as_ref().filter(|s| s.connected);
                let reported = |x: Option<String>| x.unwrap_or_else(|| "not reported".into());
                egui::Grid::new("telemetry").num_columns(2).spacing([18., 6.]).show(ui, |ui| {
                    let mut row = |label: &str, value: String, accent: bool| {
                        ui.label(RichText::new(label).font(bench::mono(11.)).color(bench::faint()));
                        ui.label(RichText::new(value).font(if accent { bench::mono_bold(13.) } else { bench::mono(13.) }).color(if accent { bench::accent() } else { bench::ink() }));
                        ui.end_row();
                    };
                    row("Active layer", live.and_then(|s| s.layer_name.clone().or_else(|| s.layer.map(|n| format!("L{n}")))).unwrap_or_else(|| "not reported".into()), true);
                    row("Last changed status",self.status_received.map(|t|format!("{}s ago (unchanged reports may be deduplicated)",t.elapsed().as_secs())).unwrap_or_else(||"not reported".into()),false);
                    row("Typing WPM", live.and_then(|s| s.wpm).map(|n| n.to_string()).unwrap_or_else(|| "not reported".into()), false);
                    row("Battery",battery_badge(live).unwrap_or_else(||if live.is_some(){"Firmware doesn’t report battery".into()}else{"Connect keyboard to check".into()}),false);
                    row("Charge", reported(live.and_then(|s| s.charge_state.clone())), false);
                    row("Output profile", live.and_then(|s| s.profile).map(|n| format!("BT{n} (reported)")).unwrap_or_else(|| "not reported".into()), false);
                    row("Receiving host", "not reported by firmware".into(), false);
                    row("Link transport", reported(live.and_then(|s| s.active_transport.clone())), false);
                    row("Preferred", reported(live.and_then(|s| s.preferred_transport.clone())), false);
                    row("Connected / bonded", format!("{} / {}",
                        live.and_then(|s| s.connected_profiles).map(|n| n.to_string()).unwrap_or_else(|| "—".into()),
                        live.and_then(|s| s.bonded_profiles).map(|n| n.to_string()).unwrap_or_else(|| "—".into())), false);
                    row("Sleep", live.and_then(|s| s.sleeping).map(|v| if v { "asleep".into() } else { "awake".into() }).unwrap_or_else(|| "not reported".into()), false);
                    row("Caps / Num / Scroll", live.and_then(|s| s.leds.as_ref()).map(|l| format!("{} / {} / {}",
                        if l.caps_lock { "on" } else { "off" }, if l.num_lock { "on" } else { "off" }, if l.scroll_lock { "on" } else { "off" }))
                        .unwrap_or_else(|| "not reported".into()), false);
                });
                ui.add_space(6.);
                ui.label(RichText::new("The link lamp is the management connection (USB/BLE). Where keystrokes go is separate and only shown when firmware reports it.").font(FontId::proportional(12.)).color(bench::dim()));
                if let Some(l) = self.layout.as_ref().and_then(|r| r.lock.as_ref()) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(if l.unlocking { "Keyboard was unlocking at layout read" } else if l.locked { "Keyboard locked at layout read" } else { "Keyboard unlocked at layout read" }).font(FontId::proportional(12.)).color(bench::dim()));
                        #[cfg(target_os="linux")]
                        if ui.link("Edit").clicked() { self.edit_guide_open = true; }
                    });
                }
                if let Some(path) = &self.socket {
                    ui.label(RichText::new(format!("Owner socket: {}", path.display())).font(bench::mono(11.)).color(bench::faint()));
                }
                ui.add_space(4.);
                let note = if bound_owner {
                    "Guarded USB session. Select a physical key to edit. Changes require a fresh locked capture, explicit preview and physical confirmation. Disconnect ends this temporary session."
                } else if self.socket.is_some() {
                    "An enrolled owner follows the same physical keyboard across USB and paired Bluetooth. Once LIVE, you can unplug USB. Search and layout refresh automatically. Waybar can subscribe too. This viewer never starts a direct device connection or replaces the owner."
                } else if self.ephemeral_usb {
                    "USB, this session only. Exact serial selected, read-only: no enrollment, reconnect, firmware transfer or keymap changes."
                } else if self.ephemeral_ble {
                    "Bluetooth, this session only. Read-only: no enrollment, automatic reconnect, background owner or keymap changes."
                } else {
                    "Read-only by default. The USB monitor is exclusive; stop Waybar before connecting here. Edits require an explicit bound USB owner and physical confirmation."
                };
                ui.label(RichText::new(note).font(FontId::proportional(12.)).color(bench::dim()));
            });
    }
}
fn explicitly_viewing(manual:Option<usize>, search:Option<usize>, viewing:Option<usize>, candidate:usize)->bool{
    (manual.is_some()||search.is_some())&&viewing==Some(candidate)
}
#[cfg(test)]
#[test]
fn follow_live_highlight_is_distinct_from_selected_manual_layer(){
    assert!(!explicitly_viewing(None,None,Some(0),0));
    assert!(explicitly_viewing(Some(1),None,Some(1),1));
    assert!(!explicitly_viewing(Some(1),Some(2),Some(2),1));
    assert!(explicitly_viewing(Some(1),Some(2),Some(2),2));
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.theme.apply(ctx);
        #[cfg(target_os="linux")] self.cancel_key_edit_on_escape(ctx);
        #[cfg(target_os="linux")] self.editor.pre_capture(ctx);
        if !ctx.input(|i|i.focused)||self.practice_open||self.game_open||self.diagnostics.open||self.wiring_guide.open{self.live_key_preview.stop();}
        #[cfg(target_os="linux")]
        if self.reader_opening||self.editor.active()||self.editor.quick_mode()||self.editor.has_batch()||self.edit_guide_open||self.combo_panel.open||self.behavior_panel.open {self.live_key_preview.stop();}
        #[cfg(all(target_os="linux",feature="first-flash-beta"))]
        if self.firmware_transfer.open||self.firmware_transfer.active_transfer(){self.live_key_preview.stop();}
        #[cfg(all(target_os="linux",feature="factory-source-beta"))]
        if self.factory_project.is_some(){self.live_key_preview.stop();}

        #[cfg(all(target_os="linux",feature="first-flash-beta"))]
        {
            self.firmware_transfer.poll();
            if self.firmware_transfer.active_transfer(){
                self.game_open=false;self.game.clear();
                self.diagnostics=maintenance_diagnostics::PanelState::default();
                // Critically before drain(): processing queued events can
                // enqueue owner/editor/maintenance actions.
                self.firmware_transfer.show(ctx,false);
                return;
            }
        }
        let backlog = self.drain();
        self.tick_auto_discovery(ctx);
        self.tick_usb_readiness(Instant::now());
        #[cfg(target_os="linux")] {self.remembered.poll();self.advance_usb_edit();self.tick_take_control(Instant::now());self.tick_direct_edit_recovery(Instant::now());}
        self.tick_watch_recovery(Instant::now(),backlog);
        self.tick_layout_recovery(Instant::now(),backlog);
        if !backlog{self.schedule_recovery_repaint(ctx,Instant::now());}
        #[cfg(target_os="linux")]
        {
            if self.reader_opening{
                if self.reader_live_owner()&&self.behavior_read_allowed(){
                    self.reader_opening=false;self.read_behavior_panel();
                }else{
                    let mut cancel=false;
                    egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(20))).show(ctx,|ui|{
                        ui.heading("Opening read-only behavior inspection");
                        ui.spinner();ui.label("Closing the previous read-only connection and checking the same selected keyboard.");
                        ui.label("No key changes or service changes.");
                        if ui.button("Cancel inspection").clicked(){cancel=true;}
                    });
                    if cancel{self.disconnect();}
                    ctx.request_repaint_after(frame_poll_interval(backlog,ctx.input(|i|i.focused)));return
                }
            }
            let live=if self.combo_panel.open||self.behavior_panel.open{self.combo_selection()}else{None};
            if self.combo_panel.open{
                if let Some(request)=self.combo_panel.observe(live.as_ref()){self.send_combo_request(request);}
                let geometry=self.layout.as_ref().and_then(|r|{let l=r.layout.as_ref()?;Some((l.variants.get(l.default_variant)?,r.keymap.as_ref()?))});
                match self.combo_panel.show(ctx,geometry){
                    Some(combo_editor::Action::Send(request))=>self.send_combo_request(request),
                    Some(combo_editor::Action::Refresh)=>{self.clear_layout();self.refresh_shared();},
                    Some(combo_editor::Action::BackKeyboard(restore))=>{self.combo_panel.reset();self.behavior_panel.reset();self.clear_layout();if let Some((old,keys))=restore{self.editor.queue_restore(old,keys);}self.refresh_shared();},
                    Some(combo_editor::Action::Back)=>{self.combo_panel.reset();self.behavior_panel.reset();self.behavior_panel.open=true;self.clear_layout();self.refresh_shared();},
                    Some(combo_editor::Action::Disconnect)=>self.disconnect(),
                    None=>{}
                }
                ctx.request_repaint_after(frame_poll_interval(backlog,ctx.input(|i|i.focused)));return
            }
            let current=self.status.as_ref().and_then(behavior_inspector::Identity::from_status);
            self.behavior_panel.observe(current.as_ref());
            if self.behavior_panel.open{
                let behavior_layout=if self.layout_stale{None}else{self.layout.as_ref()};
                let behavior_access=self.edit_access(None);
                let behavior_can_read=self.behavior_read_allowed();
                match self.behavior_panel.show(ctx,live.is_some(),behavior_layout,self.variant,current.as_ref(),behavior_access,behavior_can_read){
                    Some(behavior_inspector::Action::Close)=>self.behavior_panel.close(),
                    Some(behavior_inspector::Action::Read)=>self.read_behavior_panel(),
                    Some(behavior_inspector::Action::Devices)=>{self.behavior_panel.close();self.device_rail=true;},
                    Some(behavior_inspector::Action::OpenEditGuide)=>{self.behavior_panel.close();self.edit_guide_open=true;},
                    Some(behavior_inspector::Action::EditCombos)=>if let Some(s)=live{if let Some(request)=self.combo_panel.begin(s){self.send_combo_request(request);}},
                    Some(behavior_inspector::Action::EditExtended(kind,index))=>if let Some(s)=live{if let Some(request)=self.combo_panel.begin_extended(s,kind,index){self.send_combo_request(request);}},
                    None=>{}
                }
                ctx.request_repaint_after(frame_poll_interval(backlog,ctx.input(|i|i.focused)));return
            }
        }
        #[cfg(all(target_os="linux",feature="factory-source-beta"))]
        if let Some(project)=self.factory_project.as_mut(){
            let mut back=false;
            egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(20))).show(ctx,|ui|{
                if bench::ghost(ui,"Back to Workbench",!project.busy()){back=true;}
                project.show(ctx,ui);
            });
            if back{self.factory_project=None;}
            ctx.request_repaint_after(frame_poll_interval(backlog,ctx.input(|i|i.focused)));
            return;
        }
        if self.diagnostics.open {
            let snapshot=self.diagnostic_snapshot(self.diagnostics.tested_layer());
            let layer=self.status.as_ref().filter(|s|s.connected).and_then(|s|s.layer);
            self.diagnostics.show(ctx,snapshot,layer);
            ctx.request_repaint_after(frame_poll_interval(backlog,ctx.input(|i|i.focused)));
            return;
        }
        let usage_key = self.status.as_ref().filter(|status| status.connected).map(|status| format!(
            "{}|{}|{}|{}", self.generation, status.device.as_deref().unwrap_or(""),
            status.owner_identity.as_deref().unwrap_or("direct"), status.session_generation.unwrap_or(0)));
        let usage_layer = self.status.as_ref().filter(|status| status.connected).and_then(|status| status.layer);
        let usage_wpm=self.status.as_ref().filter(|status|status.connected).and_then(|status|status.wpm);
        let usage_sleeping=self.status.as_ref().filter(|status|status.connected).and_then(|status|status.sleeping);
        let now = Instant::now();
        self.layer_usage.observe(usage_key.as_deref(), usage_layer, usage_wpm, usage_sleeping, now);
        let serial = self.status.as_ref().filter(|status| status.connected)
            .and_then(|status| status.owner_identity.as_deref().or(status.direct_serial.as_deref()))
            .filter(|serial| valid_owner_serial(serial))
            .or_else(|| self.expected_profile.as_ref().map(|profile| profile.serial.as_str()));
        // An unchanged value stays current while the owner watch is live.
        // Older owners deliberately deduplicate identical periodic reports.
        let wpm = if usage_sleeping == Some(true) { Some(0) } else { usage_wpm };
        self.wpm_history.observe(serial.or(usage_key.as_deref()), serial, wpm, now);
        if self.game_open {
            // Full in-window test surface. No editor/search/overlay shortcut
            // handling when the course is active. Live map data is optional
            // and is only a configured-output guide, never physical input.
            let challenge = if !self.layout_stale && self.status.as_ref().is_some_and(|s|s.connected) {
                self.layout.as_ref().and_then(|reply| {
                    let status=self.status.as_ref()?;
                    if !reply.connected||reply.device!=status.device||reply.transport!=status.transport{return None}
                    let exact=if let Some(serial)=status.owner_identity.as_ref(){
                        status.session_generation.is_some()&&reply.owner_identity.as_ref()==Some(serial)&&reply.session_generation==status.session_generation
                    }else{reply.owner_identity.is_none()&&status.direct_serial.as_ref().is_some_and(|serial|reply.direct_serial.as_ref()==Some(serial))};
                    if !exact{return None}
                    let variant=reply.layout.as_ref()?.variants.get(self.variant)?;
                    let map=reply.keymap.as_ref()?;
                    Some(key_course::Challenge::from_map_product(variant,map,status.layer?,status.device.as_deref()))
                }).unwrap_or_default()
            } else {key_course::Challenge::default()};
            if self.game.draw(ctx,challenge) {self.game_open=false;self.game.clear();ctx.request_repaint();}
            if backlog {ctx.request_repaint_after(Duration::from_millis(8));}
            return;
        }
        #[cfg(target_os="linux")]
        let mut open_edit=None;
        #[cfg(target_os="linux")] let mut quick_select=None;
        #[cfg(target_os="linux")] let mut direct_select=None;
        #[cfg(target_os="linux")]
        let bound_owner = self.bound_edit_owner();
        #[cfg(not(target_os="linux"))]
        let bound_owner=false;
        ctx.request_repaint_after(self.workbench_poll_interval(backlog, ctx.input(|i| i.focused)));
        // The guide is a full work-surface route, not a floating dialog.
        // Status/transfer polling above remains live; no other editor, overlay or
        // maintenance UI is drawn or accepts input behind this route.
        if self.wiring_guide.open {
            #[cfg(not(all(target_os="linux",feature="first-flash-beta")))]
            let _=self.wiring_guide.show(ctx);
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            {
                let can_continue=self.firmware_transfer.can_accept_wiring_handoff();
                if let Some(id)=self.wiring_guide.show(ctx,can_continue){
                    if self.firmware_transfer.from_wiring_guide(&id){self.wiring_guide.open=false;}
                }
            }
            return;
        }
        // ---- Instrument rail: identity · viewing/live · link lamp ---------
        let connected = self.status.as_ref().is_some_and(|s| s.connected);
        let live_layer = self.status.as_ref().filter(|s| s.connected).and_then(|s| s.layer);
        #[cfg(target_os="linux")]
        let behavior_available=self.behavior_read_allowed();
        let km = self.layout.as_ref().and_then(|r| r.keymap.as_ref());
        let name_of = |i: usize| km.and_then(|k| k.layer_names.get(i)).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| format!("L{i}"));
        let active_layer_label = live_layer.map(|i| {
            let name = name_of(i);
            if name == format!("L{i}") { name } else { format!("L{i} {name}") }
        });
        let reported_offline = self.status.as_ref().is_some_and(|status| !status.connected);
        let board = self.selected.as_ref().map(|d| d.name.clone())
            .or_else(|| self.status.as_ref().and_then(|s| s.device.clone()))
            .unwrap_or_else(|| if self.socket.is_some() { "Shared keyboard".into() } else { "No board selected".into() });
        #[cfg(target_os="linux")]let board=self.active_local_nickname().unwrap_or(board);
        let transport = self.status.as_ref().and_then(|status| status.transport.clone());
        let battery=battery_badge(self.status.as_ref());
        let freshness = if !connected {
            if self.busy { "Working".into() } else { "OFFLINE".into() }
        } else {
            match self.status_received.map(|time| time.elapsed().as_secs()) {
                Some(0..=3) => "Just now".into(),
                Some(seconds @ 4..=59) => format!("{seconds}s ago"),
                Some(seconds) => format!("{}m ago", seconds / 60),
                None => "No report yet".into(),
            }
        };
        let has_board = connected && self.layout.as_ref().is_some_and(|reply| reply.layout.is_some());
        let wide_rail=ctx.screen_rect().width()>=940.;
        // Desktop rail stays open by default; only a deliberate icon action
        // can collapse it. Narrow views retain a visible active-board strip.
        if wide_rail{self.device_rail=false;}
        if !has_board && self.practice_open {
            self.practice_open = false;
            self.practice.clear();
        }
        let mut show_wpm = false;
        let mut show_diagnostics = false;
        #[cfg(target_os="linux")] let mut leave_edit=false;
        #[cfg(target_os="linux")] let mut recheck_edit=false;
        #[cfg(target_os="linux")] let mut recheck_direct_edit=false;
        #[cfg(target_os="linux")] let mut show_behaviors=false;
        #[cfg(target_os="linux")] let behavior_available=self.behavior_read_allowed();
        #[cfg(target_os="linux")] let reader_live=self.reader_live_owner();
        let diagnostic_available=!self.wiring_guide.open;
        #[cfg(target_os="linux")] let diagnostic_available=diagnostic_available&&!self.editor.active()&&!self.edit_guide_open;
        #[cfg(all(target_os="linux",feature="first-flash-beta"))] let diagnostic_available=diagnostic_available&&!self.firmware_transfer.open;
        let mode = if bound_owner { "Edit" } else { "Read only" };
        egui::TopBottomPanel::top("masthead")
            .frame(egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::symmetric(14, 8)))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if wide_rail&&has_board&&bench::sidebar_toggle(ui,!self.desktop_rail_collapsed,false){self.desktop_rail_collapsed=!self.desktop_rail_collapsed;}
                    bench::workbench_identity(ui, &board);
                    self.theme.choose(ui);
                    ui.add_space(8.);
                    let live = transport.as_deref() == Some("ble");
                    bench::status_badge(ui, if live { bench::StatusIcon::Bluetooth } else { bench::StatusIcon::Usb },
                        if connected && live { "BLE live" } else if connected && transport.as_deref() == Some("usb") { "USB live" } else { "Management" },
                        connected, &format!("Management connection. The keyboard can send keystrokes elsewhere. Last changed status: {freshness}."));
                    bench::status_badge(ui, bench::StatusIcon::Layer, active_layer_label.as_deref().unwrap_or("Layer —"),
                        connected && live_layer.is_some(), "Active layer reported by the keyboard.");
                    if let Some(battery)=battery.as_deref(){
                        bench::status_badge(ui,bench::StatusIcon::Battery,battery,
                            self.status.as_ref().is_some_and(|s|s.charge_state.as_deref()==Some("charging")),
                            "Battery percentage and charging state reported by the selected keyboard.");
                    }
                    if !connected||self.layout_stale||self.watch_recovery.is_some(){
                        bench::status_badge(ui,bench::StatusIcon::Freshness,if connected{"Connection needs attention"}else{freshness.as_str()},false,
                            "Last reported connection is offline or its snapshot is no longer current.");
                    }
                    #[cfg(target_os="linux")]
                    if self.takeover_pending.is_some(){
                        if bound_owner{bench::etch(ui,"Edit");if ui.button("Read only").clicked(){leave_edit=true;}}
                        else if self.ephemeral_edit.is_some(){ui.label("Opening Edit…");if ui.button("Cancel Edit").clicked(){leave_edit=true;}}
                        else if self.takeover_uncertain{ui.label(if self.takeover_recheck{"Checking previous Edit connection…"}else{"Edit closure not verified"});if ui.add_enabled(!self.busy,egui::Button::new("Check previous keyboard")).clicked(){recheck_edit=true;}}
                        else{ui.label("Returning to Read only…");}
                    } else if self.direct_edit_pending.is_some()&&self.direct_owner_readonly{
                        if reader_live{bench::etch(ui,"Read only · inspection");if ui.button("Close inspection").clicked(){leave_edit=true;}}
                        else if self.ephemeral_reader.is_some(){ui.label("Opening read-only inspection…");if ui.button("Cancel inspection").clicked(){leave_edit=true;}}
                        else if self.direct_edit_uncertain{ui.label(if self.direct_edit_recheck{"Checking previous inspection…"}else{"Inspection closure not verified"});if ui.add_enabled(!self.busy,egui::Button::new("Check previous keyboard")).clicked(){recheck_direct_edit=true;}}
                        else{ui.label("Closing inspection…");}
                    } else if self.direct_edit_pending.is_some(){
                        if bound_owner{bench::etch(ui,"Edit");if ui.button("Close Edit").clicked(){leave_edit=true;}}
                        else if self.ephemeral_edit.is_some(){ui.label("Opening Edit…");if ui.button("Cancel Edit").clicked(){leave_edit=true;}}
                        else if self.direct_edit_uncertain{ui.label(if self.direct_edit_recheck{"Checking previous Edit connection…"}else{"Edit closure not verified"});if ui.add_enabled(!self.busy,egui::Button::new("Check previous keyboard")).clicked(){recheck_direct_edit=true;}}
                        else{ui.label("Closing Edit…");}
                    } else if connected {if bound_owner {bench::etch(ui,mode);} else {bench::etch(ui,"Read only");if ui.button("Edit").clicked() { self.edit_guide_open = true; }}}
                    #[cfg(not(target_os="linux"))]
                    bench::etch(ui, mode);
                });
                // Navigation is separate from device/connection instruments.
                // Existing guarded route actions below remain authoritative.
                ui.add_space(4.);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if bench::tab(ui,"Keyboard",!self.practice_open,28.).clicked()&&self.practice_open{
                        self.practice_open=false;self.practice.clear();
                    }
                    let game_allowed=!self.wiring_guide.open;
                    #[cfg(target_os="linux")]
                    let game_allowed=game_allowed&&!self.editor.active()&&!self.edit_guide_open;
                    #[cfg(all(target_os="linux",feature="first-flash-beta"))]
                    let game_allowed=game_allowed&&!self.firmware_transfer.open;
                    if ui.add_enabled(game_allowed,egui::Button::new("Key course")).clicked(){
                        self.practice_open=false;self.practice.clear();
                        self.game.clear();self.game_open=true;ctx.request_repaint();
                    }
                    if has_board && km.is_some() && bench::tab(ui,"Practice",self.practice_open,28.).clicked() {
                        self.practice_open = !self.practice_open;
                        if self.practice_open { self.practice.begin(); } else { self.practice.clear(); }
                    }
                    if ui.add_enabled(diagnostic_available&&!self.game_open,egui::Button::new("Diagnostics")).clicked(){show_diagnostics=true;}
                    #[cfg(target_os="linux")]
                    if ui.add_enabled(diagnostic_available&&!self.game_open&&behavior_available,egui::Button::new("Behaviors")).clicked(){show_behaviors=true;}
                    if (has_board || self.expected_profile.is_some()) && ui.button("WPM history").clicked() {
                        self.practice_open = false;
                        self.practice.clear();
                        show_wpm = true;
                    }
                });
            });
        #[cfg(target_os="linux")] if leave_edit{self.disconnect();ctx.request_repaint();return;}
        #[cfg(target_os="linux")] if recheck_edit{self.recheck_takeover();ctx.request_repaint();return;}
        #[cfg(target_os="linux")] if recheck_direct_edit{self.recheck_direct_edit();ctx.request_repaint();return;}
        #[cfg(target_os="linux")]
        if show_behaviors{
            self.practice_open=false;self.practice.clear();self.read_behavior_panel();ctx.request_repaint();return;
        }
        if show_diagnostics {
            self.practice_open=false;self.practice.clear();
            self.game_open=false;self.game.clear();
            let snapshot=self.diagnostic_snapshot(None);
            self.diagnostics.begin(snapshot);
            ctx.request_repaint();return;
        }
        // ---- Bench rail: boards + management link controls ----------------
        if !wide_rail&&has_board{
            egui::TopBottomPanel::top("compact-board-rail").frame(egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::symmetric(14,5))).show(ctx,|ui|{
                ui.horizontal_wrapped(|ui|{
                    ui.label(RichText::new(format!("Active board · {board}")).font(bench::display(13.)).color(bench::accent()));
                    if bench::sidebar_toggle(ui,self.device_rail,true){self.device_rail=!self.device_rail;}
                });
            });
        }
        if (wide_rail&&!self.desktop_rail_collapsed)||(!wide_rail&&self.device_rail)||!has_board {
        egui::SidePanel::left("devices").resizable(false).default_width(204.).frame(egui::Frame::new().fill(bench::plate_color()).stroke(Stroke::new(1.0_f32, bench::etch_soft())).inner_margin(egui::Margin::same(13))).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui,|ui|{
            if self.helper.is_some(){
                bench::etch(ui, "BOARDS");
                ui.add_space(4.);
                #[cfg(target_os="linux")]let memory=self.remembered.records().to_vec();
                // Exactly one nickname editor per persisted identity even
                // when discovery reports duplicate/ambiguous descriptors.
                #[cfg(target_os="linux")]let mut rendered_nicknames=std::collections::HashSet::new();
                if let Some(registry)=self.registry.clone(){
                    let has_profiles=!registry.profiles.is_empty();
                    for p in registry.profiles{
                        let Some(id)=p.profile_id.as_ref()else{continue};
                        let selected=self.selected_profile.as_ref()==Some(id);
                        let pinned=registry.pinned_profile.as_ref()==Some(id);
                        let name=p.alias.as_deref().or(p.device.as_deref()).unwrap_or("Board");
                        #[cfg(target_os="linux")]let mut local:Vec<_>=memory.iter().filter(|r|Self::managed_memory_match(&p,&r.identity)).collect();
                        #[cfg(target_os="linux")]local.sort_by_key(|r|!matches!(&r.identity.link,remembered_boards::Link::Usb{..}));
                        #[cfg(target_os="linux")]let name=local.iter().find_map(|r|r.label.as_deref()).unwrap_or(name);
                        let live=if selected{self.status.as_ref().filter(|s|s.connected).and_then(|s|s.transport.as_deref()).map(str::to_uppercase)}else{None};
                        let links=self.managed_link_summary(&p);
                        let service_active=if selected{self.owner_state.as_ref().map(|s|s.active).unwrap_or(p.active)}else{p.active};
                        let detail = live.as_deref().unwrap_or(if selected && reported_offline {
                            "keyboard offline"
                        } else if service_active {
                            "owner running"
                        } else {
                            "owner stopped"
                        });
                        connection_view::board_panel(ui,selected,("managed-board",id),|ui|{
                            let label=format!("{}{}",if pinned{"• "}else{""},name);
                            if ui.add_enabled(self.board_switch_quiescent(),egui::Button::new(RichText::new(label).font(bench::display(14.)).color(if selected{bench::accent_ink()}else{bench::ink()})).fill(if selected{bench::accent()}else{bench::raised()}).stroke(Stroke::new(if selected{2.}else{1.},if selected{bench::accent()}else{bench::etch_color()})).min_size(Vec2::new(ui.available_width(),32.))).clicked(){self.select_board_from_rail(id);}
                            ui.label(RichText::new(if selected&&reported_offline{"Keyboard offline"}else if live.is_some(){"Verified live connection"}else if service_active{"Owner running · board not verified"}else{"Owner stopped"}).size(11.).color(bench::dim()));
                            ui.label(RichText::new("Managed owner").size(11.).color(bench::ink()));
                            if let Some(link)=live.as_ref(){ui.label(RichText::new(format!("{link} live")).font(bench::mono(10.)).color(bench::accent()));}
                            for link in &links{ui.label(RichText::new(*link).size(10.).color(bench::dim()));}
                            if selected&&!pinned&&bench::ghost(ui,"Pin in Waybar",!self.busy){self.owner_action(OwnerAction::Pin(id.clone()));}
                            #[cfg(target_os="linux")]
                            for record in local.iter().filter(|r|rendered_nicknames.insert(r.identity.clone())){
                                let label=if local.len()>1{match &record.identity.link{remembered_boards::Link::Usb{..}=>"Saved USB nickname",remembered_boards::Link::Ble{..}=>"Saved Bluetooth nickname"}}else{"Saved on this computer"};
                                ui.label(RichText::new(label).size(10.).color(bench::ink()));
                                if self.remembered.draw_actions(ui,record,true){self.forget_local_board(record.identity.clone());}
                            }
                            let _=detail;
                        });
                    }
                    if !registry.service_available{ui.label(RichText::new("User service unavailable").font(FontId::proportional(11.)).color(bench::dim()));}
                    if bench::ghost(ui,"Add another board",self.board_switch_quiescent()&&registry.service_available&&has_profiles){self.add_board();}
                }
                for (index,d,live) in self.detected_board_rows(){
                    let selected=live||index.is_some_and(|i|self.enrollment_usb==Some(i)||self.enrollment_ble==Some(i));
                    let detail=if live{
                        if self.ephemeral_edit.is_some(){"USB · editing"}else if d.transport=="usb"{"USB · read-only"}else{"Bluetooth · read-only"}
                    }else if d.transport=="usb"{"USB · detected"}else if d.eligible_ble()&&d.ble_id.as_deref().and_then(known_ble_identity).is_some(){"Bluetooth · paired · separate identity"}else{"Bluetooth · identity unconfirmed"};
                    // Distinct identities remain visible even when labels match.
                    let identity=d.usb_serial.as_deref().or(d.ble_id.as_deref()).unwrap_or("Identity unavailable");
                    #[cfg(target_os="linux")]let remembered=remembered_ui::unique_memory(&memory,&d);
                    #[cfg(target_os="linux")]let display=remembered.and_then(|r|r.label.as_deref()).unwrap_or(&d.name);
                    #[cfg(not(target_os="linux"))]let display=&d.name;
                    let can_select=self.needs_onboarding()&&!self.busy&&!live&&index.is_some()&&
                        discovery_refresh::unique_index(&self.devices,&d).is_some()&&(d.eligible_usb()||d.eligible_ble());
                    let switch_usb_row=!self.needs_onboarding()&&!live&&index.is_some()&&d.eligible_usb();
                    let can_switch=switch_usb_row&&self.can_switch_usb_read_only(&d);
                    #[cfg(target_os="linux")]let saved=remembered.is_some();
                    #[cfg(not(target_os="linux"))]let saved=false;
                    // The guided main panel owns unsaved discovery choices;
                    // keep the rail focused on saved/managed/live boards.
                    if self.needs_onboarding()&&!saved&&!live{continue}
                    connection_view::board_panel(ui,selected,("detected-board",d.transport.as_str(),identity,d.name.as_str(),index),|ui|{
                        if switch_usb_row{
                            if ui.add_enabled(can_switch,egui::Button::new(RichText::new(display).font(bench::display(14.)).color(bench::ink())).min_size(Vec2::new(ui.available_width(),32.))).on_hover_text(if can_switch{"Open this exact USB keyboard read only; other owners keep running."}else{"Finish the current action or wait for the exact USB check before choosing this keyboard."}).clicked(){self.switch_usb_read_only(d.clone());}
                            ui.label(RichText::new(if can_switch{"USB · open read only"}else{"USB · waiting for a safe connection"}).size(11.).color(bench::dim()));
                            if saved{ui.label(RichText::new("Saved on this computer").size(10.).color(bench::dim()));}
                            ui.collapsing("Identity",|ui|{ui.label(RichText::new(identity).font(bench::mono(10.)).color(bench::dim()));});
                        }else if can_select{
                            if ui.add(egui::Button::new(RichText::new(display).font(bench::display(14.)).color(if selected{bench::accent_ink()}else{bench::ink()})).fill(if selected{bench::accent()}else{bench::raised()}).stroke(Stroke::new(if selected{2.}else{1.},if selected{bench::accent()}else{bench::etch_color()})).min_size(Vec2::new(ui.available_width(),32.))).clicked(){
                                self.cancel_usb_replug();
                                if d.transport=="usb"{self.enrollment_usb=index;}else{self.enrollment_ble=index;}
                                self.invalidate_discovery_selection();
                            }
                            ui.label(RichText::new(detail).size(11.).color(bench::dim()));
                            if saved{ui.label(RichText::new("Saved on this computer").size(10.).color(bench::ink()));}
                            ui.collapsing("Identity",|ui|{ui.label(RichText::new(identity).font(bench::mono(10.)).color(bench::dim()));});
                        }else{connection_view::board_identity(ui,display,detail,identity,selected,saved);}
                        #[cfg(target_os="linux")]
                        if let Some(record)=remembered.filter(|r|rendered_nicknames.insert(r.identity.clone())){
                            if self.remembered.draw_actions(ui,record,false){self.forget_local_board(record.identity.clone());}
                        }
                    });
                }
                #[cfg(target_os="linux")]self.draw_offline_remembered(ui,&mut rendered_nicknames);
                if let Some(warning)=self.auto_discovery.scan_warning(){ui.label(RichText::new(warning).small().color(bench::dim()));}
                if bench::ghost(ui,"Refresh boards",!self.busy&&!self.ephemeral_ble&&!self.ephemeral_usb&&self.ephemeral_edit.is_none()){self.owner_action(OwnerAction::List);}
                ui.add_space(8.);ui.separator();ui.add_space(8.);
            }
            if let Some(path) = self.socket.clone() {
                bench::etch(ui, "MANAGEMENT LINK");
                ui.add_space(4.);
                let link_state = if connected {
                    format!("{} · live", transport.as_deref().unwrap_or("link").to_uppercase())
                } else if !self.monitoring {
                    "viewer stopped".into()
                } else if reported_offline {
                    "keyboard offline".into()
                } else {
                    "connecting…".into()
                };
                ui.label(RichText::new(link_state).font(bench::mono_bold(12.)).color(if connected{bench::accent()}else{bench::dim()}));
                ui.label(RichText::new(if self.owner_state.as_ref().is_some_and(|o|o.enabled){"starts at login"}else{"not enabled at login"}).font(bench::mono(10.)).color(bench::faint()));
                ui.add_space(6.);
                if self.monitoring {
                    if bench::ghost(ui,"Disconnect viewer",true) { self.disconnect(); }
                    if reported_offline {
                        ui.label(RichText::new("Waiting for the enrolled keyboard.").small().color(bench::dim()));
                        if self.helper.is_some() {
                            if bench::ghost(ui, "Check owner", !self.busy) { self.check_owner(); }
                        } else if bench::ghost(ui, "Reconnect to owner", !self.busy) {
                            self.connect_shared();
                        }
                    } else if bench::ghost(ui,"Re-read layout",connected && !self.busy) {
                        self.clear_layout();
                        self.refresh_shared();
                    }
                } else {
                    if self.helper.is_some(){
                        // An ended subscription doesn't prove whether the
                        // daemon is alive. Recheck instead of trusting cached
                        // active=true forever; explicit start is idempotent.
                        if bench::ghost(ui,"Check owner",!self.busy){self.check_owner();}
                        if bench::primary(ui,"Start & enable at login",!self.busy){self.start_owner();}
                    } else if bench::primary(ui,"Reconnect to owner",true) { self.connect_shared(); }
                }
                if self.helper.is_some()&&self.expected_profile.is_some(){
                    if bench::ghost(ui,"Restart selected owner",!self.busy&&self.owner_state.as_ref().is_some_and(|s|s.active)){self.restart_owner();}
                }
                let _ = path; // socket path lives in Session details
            } else if self.ephemeral_ble||self.ephemeral_usb{
                bench::etch(ui, if self.ephemeral_usb{"USB · SESSION"}else{"BLUETOOTH · SESSION"});
                ui.add_space(4.);
                if let Some(d)=self.selected.as_ref(){ui.label(RichText::new(&d.name).font(bench::display(13.)).color(bench::ink()));}
                if let Some(serial)=self.ephemeral_serial.as_ref(){ui.label(RichText::new(serial).font(bench::mono(10.)).color(bench::dim()));}
                ui.label(RichText::new("Read only").font(FontId::proportional(11.)).color(bench::dim()));
                if bench::ghost(ui,"Disconnect",true){self.disconnect();}
            } else if self.helper.is_some()&&self.registry.as_ref().is_some_and(|r|!r.profiles.is_empty())&&self.owner_state.is_none()&&!self.adding_board{
                ui.label(RichText::new("Select an enrolled board above. Other owners keep running.").font(FontId::proportional(12.)).color(bench::dim()));
            } else if self.helper.is_some(){
                ui.label(RichText::new("New keyboard?").font(bench::display(14.)).color(bench::ink()));
                ui.label(RichText::new("Choose USB or Bluetooth in the main panel. Verified opens are saved here.").font(FontId::proportional(11.)).color(bench::dim()));
            } else if self.launch_profile.is_some(){
                ui.label(RichText::new("The installed owner helper is required for this profile.").font(FontId::proportional(11.)).color(bench::dim()));
            } else {
                bench::etch(ui, "DEVICES");
                ui.add_space(4.);
                if bench::primary(ui,"Scan devices",!self.busy) { self.discover(); }
                if self.monitoring && bench::ghost(ui,"Disconnect",true) { self.disconnect(); }
                if let Some(d) = self.selected.clone() {
                    if bench::ghost(ui,"Re-read layout",!self.busy) { self.connect(d); }
                }
                ui.add_space(8.);
                for device in self.devices.clone() {
                    let active = self.selected.as_ref() == Some(&device);
                    let label = format!("{}\n{}", device.name, device.transport.to_uppercase());
                    let unique = self.devices.iter().filter(|x|x.name==device.name&&x.transport==device.transport).count() == 1;
                    if ui.add_enabled(!self.busy && unique, egui::Button::new(RichText::new(label).font(FontId::proportional(12.)).color(if active{bench::accent()}else{bench::ink()}))
                        .fill(if active{bench::accent_fill()}else{bench::raised()}).min_size(Vec2::new(176., 40.))).clicked() {
                        self.connect(device);
                    }
                    if !unique { ui.label(RichText::new("Duplicate name; disconnect the other board first.").font(FontId::proportional(10.)).color(bench::dim())); }
                }
                if self.devices.is_empty() {
                    ui.label(RichText::new(if self.busy { "Discovering devices…" } else { "No devices discovered." }).font(FontId::proportional(11.)).color(bench::dim()));
                }
            }
            });
        });
        }
        // ---- Work surface: search · layers · plate · inspector · details --
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::symmetric(18, 14))).show(ctx, |ui| {
            #[cfg(target_os="linux")]
            let guide_available=!self.editor.active() && !self.edit_guide_open;
            #[cfg(not(target_os="linux"))]
            let guide_available=true;
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            let guide_available=guide_available&&!self.firmware_transfer.open;
            #[cfg(target_os="linux")] if self.bound_edit_owner()&&!self.editor.active()&&!self.editor.quick_mode()&&bench::primary(ui,"Edit keys",true){self.editor.enable_quick();}
            if bench::ghost(ui,"Assembly / wiring guide",guide_available){self.wiring_guide.open=true;}
            #[cfg(all(target_os="linux",feature="factory-source-beta"))]
            if bench::ghost(ui,"Build firmware source",guide_available&&!self.busy&&!self.usb_reconnecting&&self.usb_replug.is_none()){
                // Display context only; do not infer model, wiring, identity or capability.
                // The source project does not open a device or call owner methods.
                let label=self.active_local_nickname().or_else(||self.selected.as_ref().map(|d|d.name.clone()))
                    .or_else(||self.chosen_usb().map(|d|d.name)).or_else(||self.status.as_ref().filter(|s|s.connected).and_then(|s|s.device.clone()));
                self.factory_project=Some(match label{Some(label)=>factory_ui::FactoryPanel::for_selected_board(&label),None=>factory_ui::FactoryPanel::default()});
                ctx.request_repaint();return;
            }
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            if bench::ghost(ui,"Experimental local firmware",true){self.firmware_transfer.open=true;}
            if self.usb_replug.is_some()||self.usb_reconnecting{
                egui::ScrollArea::vertical().show(ui,|ui|{centered_work_area(ui,1040.,|ui|{self.show_usb_replug(ui);connection_view::errors(ui,&self.errors);self.show_technical_notes(ui);});});
                return;
            }
            if self.needs_onboarding(){
                egui::ScrollArea::vertical().show(ui,|ui|{centered_work_area(ui,1120.,|ui|{self.show_onboarding(ui);self.show_technical_notes(ui);});});
                return;
            }
            if self.practice_open {
                if let Some(reply) = &self.layout
                    && let Some(variant) = reply.layout.as_ref().and_then(|layout| layout.variants.get(self.variant))
                    && let Some(map) = &reply.keymap
                {
                    let layer = live_layer.or(self.preview_layer).unwrap_or(0);
                    #[cfg(target_os="linux")] let paused=self.editor.quick_target_active()||self.editor.active();
                    #[cfg(not(target_os="linux"))] let paused=false;
                    #[cfg(target_os="linux")] let quick_mode=self.editor.quick_mode();
                    #[cfg(not(target_os="linux"))] let quick_mode=false;
                    let picked=self.practice.draw(ui,variant,map,layer,reply.device.as_deref(),paused,quick_mode);
                    #[cfg(target_os="linux")]
                    if let Some((layer,r,c))=picked{
                        self.selected_key=Some((layer,r,c));
                        let pos=u8::try_from(layer).ok().zip(u8::try_from(r).ok()).zip(u8::try_from(c).ok()).map(|((layer,row),col)|editor_state::Position{layer,row,col});
                        match pos.and_then(|p|self.editor_selection(p)){
                            Some(s) if editor_dialog::Dialog::supports_quick(&s)=>{
                                self.editor.enable_quick();self.editor.quick_select(s);self.practice.set_capture_paused(true,ctx.input(|i|i.time));
                            },
                            Some(s)=>{open_edit=Some(s.position);},
                            None if self.editor.quick_mode()=>{self.editor.cancel_quick_target();self.editor.note("Quick edit supports ordinary base-layer keys. Use the supported individual or behavior editor for other bindings.".into());},
                            None=>{self.edit_guide_open=true;},
                        }
                    }
                    return;
                }
            }
            let before_preview = self.search.preview().map(|hit| (hit.layer, hit.row, hit.col));
            let mut training_hit=None;
            if self.status.as_ref().is_some_and(|s|s.connected) {
                if let Some(reply)=&self.layout {
                    if let (Some(v),Some(k))=(reply.layout.as_ref().and_then(|l|l.variants.get(self.variant)),reply.keymap.as_ref()) {
                        self.search.ensure_index(self.variant,v,k);
                        if self.layout_stale {ui.label(RichText::new("Prior connection snapshot — Re-read layout to refresh search.").font(FontId::proportional(11.)).color(bench::error()));}
                        let found = centered_work_area(ui, 1540.0, |ui| search_view(ui, &mut self.search, false));
                        if let Some(hit)=found {
                            self.preview_layer=Some(hit.layer);
                            self.selected_key=Some((hit.layer,hit.row,hit.col));
                            training_hit=Some(hit);
                        }
                        ui.add_space(8.);
                    }
                }
            }
            let return_to_board = training_hit.is_some();
            if let Some(hit) = training_hit.filter(|_| self.selected_profile.is_some()) {
                self.request_training_route(hit, None);
            }
            if let Some(hit)=self.training.hit.clone() {
                let is_tap_hold=self.layout.as_ref().and_then(|reply|reply.keymap.as_ref())
                    .and_then(|keymap|keymap.action(hit.layer,hit.row,hit.col)).is_some_and(|action|action.get("TapHold").is_some());
                let map = self.layout.as_ref().and_then(|reply| reply.keymap.as_ref());
                let (gesture, close) = centered_work_area(ui, 1540., |ui| {
                    training_panel(ui, &mut self.training, map, is_tap_hold)
                });
                if close {self.latest_route.fetch_add(1,Ordering::AcqRel);self.training=TrainingState::default();}
                else if let Some(gesture)=gesture {
                    if let Some(hit)=self.training.hit.clone(){self.request_training_route(hit,Some(gesture));}
                }
                ui.add_space(8.);
            }
            // The deliberate focus control is outside the scrolling canvas.
            // Requesting egui focus inside ScrollArea can scroll the board
            // away from the user; the instrument row stays visible instead.
            let preview_variant=self.variant;
            let preview_mapping=(||{
                let s=self.status.as_ref().filter(|s|s.connected)?;
                let reply=self.layout.as_ref().filter(|r|r.connected)?;
                let layer=s.layer?;
                if self.layout_stale||s.device.is_none()||s.device!=reply.device||s.transport!=reply.transport||
                    s.owner_identity!=reply.owner_identity||s.session_generation!=reply.session_generation||s.direct_serial!=reply.direct_serial||
                    self.preview_layer.is_some()||self.search.preview().is_some()||self.practice_open||self.game_open{return None}
                #[cfg(target_os="linux")]
                if self.editor.active()||self.editor.quick_mode()||self.editor.has_batch()||self.edit_guide_open||self.combo_panel.open||self.behavior_panel.open{return None}
                let variant=reply.layout.as_ref()?.variants.get(preview_variant)?;
                let keymap=reply.keymap.as_ref()?;
                live_key_preview::Mapping::from_layout(variant,keymap,self.generation,s.session_generation,layer,preview_variant)
            })();
            let preview_pressed=if self.layout.is_some()&&self.status.as_ref().is_some_and(|s|s.connected){
                centered_work_area(ui,1540.,|ui|self.live_key_preview.show(ui,preview_mapping))
            }else{self.live_key_preview.stop();Vec::new()};
            let mut stage = egui::ScrollArea::vertical();
            let current_preview = self.search.preview().map(|hit| (hit.layer, hit.row, hit.col));
            if return_to_board || (current_preview.is_some() && current_preview != before_preview) {
                stage = stage.vertical_scroll_offset(0.);
            }
            stage.show(ui, |ui| {
                centered_work_area(ui, 1540.0, |ui| {
                let live = self.status.as_ref().filter(|s| s.connected);
                if let Some(reply) = self.layout.as_ref().filter(|_| live.is_some()) {
                    if self.layout_stale { ui.label(RichText::new("Prior connection snapshot · Re-read layout to refresh").font(FontId::proportional(11.)).color(bench::error())); }
                    if let Some(layout) = &reply.layout {
                        let max = layout.variants.len().saturating_sub(1);
                        self.variant = self.variant.min(max);
                        let search_preview = self.search.preview().map(|hit| (hit.layer, hit.row, hit.col));
                        let active = live.and_then(|status| status.layer);
                        let viewing = search_preview.map(|(layer, _, _)| layer).or(self.preview_layer).or(active);
                        egui::ScrollArea::horizontal().id_salt("native-layers").auto_shrink([false, true]).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if layout.variants.len() > 1 {
                                    for (i, variant) in layout.variants.iter().enumerate() {
                                        if layer_chip(ui, &variant.name, self.variant == i, false, false) {
                                            self.variant = i;
                                            self.selected_key = None;
                                            self.search.previewing = false;
                                            #[cfg(target_os="linux")] if self.editor.quick_mode(){self.editor.cancel_quick_target();self.editor.note("Choose a key on the selected board layout.".into());}
                                        }
                                    }
                                    ui.separator();
                                }
                                if let Some(keymap) = &reply.keymap {
                                    if layer_chip(ui, "Follow live", self.preview_layer.is_none() && search_preview.is_none(), false, false) {
                                        self.preview_layer = None;
                                        self.selected_key = None;
                                        self.search.previewing = false;
                                        #[cfg(target_os="linux")] if self.editor.quick_mode(){self.editor.cancel_quick_target();if active.is_some_and(|i|i>0){self.editor.note("Choose a key to edit this layer individually. Finish or discard any base-layer draft first.".into());}}
                                    }
                                    for i in 0..keymap.layers.min(256) {
                                        if layer_chip(ui, &layer_title(keymap, i), explicitly_viewing(self.preview_layer,search_preview.map(|(l,_,_)|l),viewing,i), active == Some(i), false) {
                                            self.preview_layer = Some(i);
                                            self.selected_key = None;
                                            self.search.previewing = false;
                                            #[cfg(target_os="linux")] if self.editor.quick_mode(){self.editor.cancel_quick_target();if i>0{self.editor.note("Choose a key to edit this layer individually. Finish or discard any base-layer draft first.".into());}}
                                        }
                                    }
                                    if let Some(preview) = self.preview_layer
                                        && ui.button(format!("Find keys to L{preview}")).clicked()
                                    {
                                        self.search.query = format!("to:{preview}");
                                        self.search.focus_pending = true;
                                    }
                                }
                            });
                        });
                        if let Some((layer, _, _)) = search_preview {
                            bench::etch(ui, &format!("SEARCH PREVIEW · L{layer}"));
                        }
                        ui.add_space(4.);
                        if let Some(v) = layout.variants.get(self.variant) {
                            // A search preview is transient. Clicking commits the physical selection.
                            let preview = self.search.preview().map(|hit| (hit.layer, hit.row, hit.col));
                            let layer = preview.map(|(layer, _, _)| layer).or(self.preview_layer).or(active).unwrap_or(0);
                            let selected = preview.or(self.selected_key).filter(|(l, _, _)| *l == layer).map(|(_, r, c)| (r, c));
                            let marks = if preview.is_some() { Vec::new() } else { route_marks(&self.training) };
                            #[cfg(target_os="linux")] let draft_map=reply.keymap.as_ref().and_then(|k|self.editor.draft_map(k));
                            #[cfg(target_os="linux")] let draw_map=draft_map.as_ref().or(reply.keymap.as_ref());
                            #[cfg(not(target_os="linux"))] let draw_map=reply.keymap.as_ref();
                            // A clicked layer/variant/search can change
                            // earlier in this frame. Clear stale highlights
                            // immediately rather than painting another map.
                            let pressed=if preview.is_none()&&self.preview_layer.is_none()&&active==Some(layer)&&self.variant==preview_variant{
                                preview_pressed.as_slice()
                            }else{self.live_key_preview.stop();&[]};
                            #[cfg(target_os="linux")]let view_revision=self.editor_layout_revision;
                            #[cfg(not(target_os="linux"))]let view_revision=0;
                            let surface_id=key_surface_id(self.generation,reply,self.variant,layer,view_revision);
                            let picked=ui.push_id(surface_id,|ui|render_keyboard_with_preview(ui,v,draw_map,layer,selected,&[],true,reply.device.as_deref(),&marks,pressed)).inner;
                            if let Some((r,c))=picked {
                                if preview.is_some() {
                                    self.preview_layer = Some(layer);
                                }
                                self.search.previewing = false;
                                self.selected_key = Some((layer, r, c));
                                #[cfg(target_os="linux")] {
                                    let pos=u8::try_from(layer).ok().zip(u8::try_from(r).ok()).zip(u8::try_from(c).ok()).map(|((layer,row),col)|editor_state::Position{layer,row,col});
                                    if self.editor.quick_mode(){quick_select=pos;}
                                    else if !self.editor.active()&&!self.edit_guide_open{direct_select=pos;}
                                }
                            }
                            ui.add_space(8.);
                            // Contextual inspector for the selected physical key.
                            if let Some((l,r,c))=self.selected_key.filter(|(l,_,_)|*l==layer) {
                                if let Some(k)=draw_map {
                                    #[cfg(target_os="linux")]
                                    let edit_position=u8::try_from(l).ok().zip(u8::try_from(r).ok()).zip(u8::try_from(c).ok())
                                        .map(|((layer,row),col)|editor_state::Position{layer,row,col});
                                    #[cfg(target_os="linux")]
                                    let access = self.edit_access(edit_position);
                                    egui::Frame::new().fill(bench::plate_color()).stroke(Stroke::new(1.0_f32,bench::etch_soft())).inner_margin(egui::Margin::same(8)).corner_radius(6).show(ui,|ui|{
                                        ui.horizontal_wrapped(|ui|{
                                            inspector_cap(ui,&face_at(k,l,r,c));
                                            ui.vertical(|ui|{
                                                ui.label(RichText::new(format!("{} · {}",face_at(k,l,r,c),layer_title(k,l))).font(bench::display(15.)).color(bench::ink()));
                                                ui.collapsing("Key details",|ui|{training_view::binding_details(ui,k,l,r,c);});
                                                #[cfg(target_os="linux")]
                                                if access==edit_access::Access::UnsupportedKey{ui.small("Use the supported behavior editor for this binding.");}
                                                #[cfg(not(target_os="linux"))]
                                                ui.small("Edit in the Linux desktop Workbench.");
                                            });
                                            // Search can select a key without clicking the diagram.
                                            // Keep a nearby action for that route, never a required
                                            // second step after the user clicks a physical key.
                                            #[cfg(target_os="linux")]
                                            if !self.editor.active()&&direct_select.is_none()&&edit_position.is_some(){
                                                if bench::ghost(ui,"Edit key",true){direct_select=edit_position;}
                                            }
                                        });
                                    });
                                }
                            } else {
                                ui.label(RichText::new("Select a key on the board — or search any layer (Ctrl+F).").font(FontId::proportional(12.)).color(bench::faint()));
                            }
                        }
                    } else { ui.label(RichText::new("Device did not return a layout.").font(FontId::proportional(12.)).color(bench::dim())); }
                } else {
                    use connection_view::{Kind,Signal};
                    #[cfg(target_os="linux")] let refreshing_editor=self.editor_reopen.is_some();
                    #[cfg(not(target_os="linux"))] let refreshing_editor=false;
                    let waiting=self.busy||refreshing_editor||self.layout_recovery.pending();
                    let selected=self.selected.is_some()||self.expected_profile.is_some();
                    let kind=if transport.as_deref()==Some("ble"){Kind::Bluetooth}else{Kind::Usb};
                    let signal=if waiting&&connected{Signal::Reading}else if waiting{Signal::Scanning}else if connected{Signal::Live}else if reported_offline{Signal::Offline}else{Signal::Waiting};
                    let (title,desc)=if waiting{("Reading keyboard","")}
                        else if connected{("Keyboard connected","The layout isn’t ready yet.")}
                        else if selected||self.socket.is_some(){("Reconnect keyboard","Connect the selected keyboard over USB or Bluetooth.")}
                        else{("Connect a keyboard","Select a detected keyboard in the device list.")};
                    connection_view::heading(ui,title,desc);
                    centered_work_area(ui,900.,|ui|{
                        connection_view::connection_card(ui,kind,signal,"live-empty",if selected{board.as_str()}else{"Management connection"},"",|ui|{
                            if !waiting&&!connected&&self.socket.is_some()&&self.helper.is_some(){
                                if bench::ghost(ui,"Check owner",!self.busy){self.check_owner();}
                            }else if !waiting&&!connected&&self.socket.is_some()&&self.helper.is_none(){
                                if bench::primary(ui,"Reconnect to owner",!self.busy){self.connect_shared();}
                            }else if !waiting&&!connected&&self.helper.is_none()&&self.socket.is_none()&&self.launch_profile.is_none(){
                                if bench::ghost(ui,"Scan devices",!self.busy){self.discover();}
                            }else if connected&&!waiting&&self.socket.is_some(){
                                if bench::primary(ui,"Re-read layout",!self.busy&&(!self.layout_recovery.exhausted()||self.read_only_layout_key().is_some())){self.clear_layout();self.refresh_shared();}
                            }
                        });
                    });
                }
                let mut details=self.errors.clone();
                if let Some(e)=self.layout_error.as_ref(){details.push(format!("Layout: {e}"));}
                if let Some(e)=self.status.as_ref().and_then(|s|s.error.as_ref()){details.push(e.clone());}
                connection_view::errors(ui,&details);
                self.show_technical_notes(ui);
                ui.add_space(12.);
                let history = self.wpm_history.show(ui);
                if show_wpm { ui.scroll_to_rect(history, Some(egui::Align::TOP)); }
                ui.add_space(8.);
                self.layer_activity(ui);
                ui.add_space(4.);
                self.maintenance.show(ui,self.agent_schema.as_ref(),self.agent_cli.as_deref());
                ui.add_space(4.);
                self.agent_capabilities(ui);
                ui.add_space(4.);
                self.session_details(ui, bound_owner);
                });
            });
        });
        let active_layer=self.status.as_ref().filter(|status|status.connected).and_then(|status|status.layer);
        let active_name=self.status.as_ref().and_then(|status|status.layer_name.as_deref());
        self.training.overlay=training_overlay(ctx,&self.training,active_layer,active_name);
        #[cfg(target_os="linux")] {
            if let Some(pos)=quick_select{
                match self.editor_selection(pos){
                    Some(s) if editor_dialog::Dialog::supports_quick(&s)=>self.editor.quick_select(s),
                    Some(_) if !self.editor.has_batch()=>{open_edit=Some(pos);},
                    Some(_)=>{self.editor.cancel_quick_target();self.editor.note("Finish or discard your base-layer draft before editing this binding.".into());},
                    None=>{self.editor.cancel_quick_target();self.editor.note("Quick edit supports ordinary base-layer keys. Use the supported individual or behavior editor for other bindings.".into());},
                }
            }
            if let Some(pos)=open_edit {self.open_editor(pos);}
            if let Some(pos)=direct_select {self.activate_key_editor(pos);}
            if self.edit_guide_open && !self.editor.active() {
                let position=self.key_edit_intent.as_ref().map(|i|i.snapshot.position).or_else(||self.selected_key.and_then(|(layer,row,col)|Some(editor_state::Position{
                    layer:u8::try_from(layer).ok()?,row:u8::try_from(row).ok()?,col:u8::try_from(col).ok()?,
                })));
                let opening=self.key_edit_intent.as_ref().is_some_and(|i|i.opening);
                let choice=self.take_control_choice();
                let takeover_message=choice.as_ref().map(|c|self.take_control_readiness.message(c,self.generation,Instant::now()));
                let can_takeover=choice.as_ref().is_some_and(|c|self.take_control_readiness.token(c,self.generation,Instant::now()).is_some());
                let mut access=self.edit_access(position);
                if opening&&(self.busy||self.pending_refresh.is_some()||self.layout.is_none()&&self.layout_error.is_none()){access=edit_access::Access::Reading;}
                else if opening&&self.layout_error.is_some(){access=edit_access::Access::Refresh;}
                else if !opening&&!self.layout_stale&&position.is_some()&&self.layout.as_ref().and_then(|r|r.layout.as_ref()).is_some_and(|l|l.default_variant!=self.variant){access=edit_access::Access::DefaultLayout;}
                else if !self.layout_stale&&position.is_some_and(|p|self.layout.as_ref().and_then(|r|r.keymap.as_ref()).and_then(|k|k.action(p.layer.into(),p.row.into(),p.col.into())).is_some_and(|a|!editor_state::editable_old(a,p.layer))){
                    access=edit_access::Access::UnsupportedKey;
                }
                let target=self.key_edit_intent.as_ref().map(|i|i.label.as_str());
                let (close,next)=edit_access::guide(ctx,access,target,self.key_edit_notice,opening,self.can_start_guarded_usb(),takeover_message.as_deref(),can_takeover);
                if close&&next.is_none(){self.close_key_edit_guide();}
                else if let Some(next)=next{
                    self.edit_guide_open=false;
                    match next{
                        edit_access::Next::Devices=>{self.close_key_edit_guide();self.device_rail=true;self.desktop_rail_collapsed=false;},
                        edit_access::Next::StartGuarded=>self.begin_key_edit_transition(false),
                        edit_access::Next::TakeControl=>self.begin_key_edit_transition(true),
                        edit_access::Next::CheckTakeControl=>{self.take_control_readiness.clear();self.edit_guide_open=true;},
                        edit_access::Next::Refresh=>{self.refresh_shared();if self.key_edit_intent.is_some(){self.edit_guide_open=true;}},
                        edit_access::Next::DefaultLayout=>{
                            self.key_edit_intent=None;
                            if let Some(layout)=self.layout.as_ref().and_then(|reply|reply.layout.as_ref()){
                                self.variant=layout.default_variant;self.search.previewing=false;
                                let present=position.filter(|p|layout.variants.get(layout.default_variant).is_some_and(|v|v.keys.iter().any(|k|k.row==usize::from(p.row)&&k.col==usize::from(p.col))));
                                if let Some(p)=present{self.selected_key=Some((p.layer.into(),p.row.into(),p.col.into()));self.activate_key_editor(p);}
                                else{self.selected_key=None;}
                            }
                        }
                    }
                }
            }
            // Finish navigation only *after* this frame's access-dialog
            // Cancel/Close response. A press aimed at the waiting modal
            // cannot transfer to the new editor when capture arrives.
            if self.edit_guide_open&&ctx.input(|i|i.focused&&!i.pointer.any_down()){
                self.advance_key_edit_intent();
                if self.editor.active(){ctx.request_repaint();return}
            }
            self.show_editor(ctx);
        }
        #[cfg(all(target_os="linux",feature="first-flash-beta"))]
        {
            // Last interaction in frame: compute guard after any other UI
            // actions have enqueued work. Starting a transfer ends the frame.
            let quiescent=self.firmware_transfer_quiescent(backlog);
            self.firmware_transfer.show(ctx,quiescent);
            if self.firmware_transfer.active_transfer(){return;}
        }
    }
}
fn parse_launch(args: Vec<std::ffi::OsString>) -> Result<(PathBuf, Option<PathBuf>,Option<String>), String> {
    let mut backend = None;
    let mut socket = None;
    let mut profile = None;
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        if flag=="--profile"{
            if profile.is_some(){return Err("Duplicate profile".into())}
            let id=args.next().and_then(|x|x.into_string().ok()).ok_or("Missing profile ID")?;
            if !valid_profile_id(&id){return Err("Invalid profile ID".into())}
            profile=Some(id);continue
        }
        let dest = if flag == "--backend" { &mut backend } else if flag == "--socket" { &mut socket } else { return Err("Unknown option".into()); };
        if dest.is_some() { return Err("Duplicate option".into()); }
        let path = args.next().ok_or("Missing option path")?;
        if path.is_empty() || path.to_string_lossy().starts_with("--") { return Err("Missing option path".into()); }
        *dest = Some(PathBuf::from(path));
    }
    if socket.as_ref().is_some_and(|p| !p.is_absolute() || p.to_str().is_none()) { return Err("Shared socket must be an absolute UTF-8 path".into()); }
    if socket.is_some()&&profile.is_some(){return Err("Choose an enrolled profile OR an explicit socket".into())}
    Ok((backend.or_else(|| std::env::var_os("RMK_STATUS_BIN").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("rmk-status")), socket,profile))
}
// Match winit 0.30.13 Linux backend selection, not XDG_SESSION_TYPE:
// an available nonempty native Wayland display/socket takes precedence over
// X11. The explicit --x11 launcher removes both native Wayland variables.
// See emilk/egui#8631: a blocking EGL vsync swap may miss compositor pings
// when another workspace is visible. Until the pinned eframe is upgraded,
// avoid its blocking native Wayland swap interval, leave X11/other OS alone.
fn wayland_session(display: Option<&str>, socket: Option<&str>) -> bool {
    display.filter(|v| !v.is_empty()).or(socket).is_some_and(|v| !v.is_empty())
}
fn native_vsync() -> bool {
    #[cfg(target_os="linux")]
    {
        !wayland_session(std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
            std::env::var("WAYLAND_SOCKET").ok().as_deref())
    }
    #[cfg(not(target_os="linux"))]
    { true }
}
// Keep event/worker polling bounded when unfocused; never suspend the
// event loop, sleep inside update, or infer that focus means visibility.
fn frame_poll_interval(backlog: bool, focused: bool) -> Duration {
    Duration::from_millis(if backlog { 8 } else if focused { 150 } else { 350 })
}
fn main() -> eframe::Result<()> {
    let (backend, socket,profile) = match parse_launch(std::env::args_os().skip(1).collect()) {
        Ok(args) => args,
        Err(e) => { eprintln!("{e}\nUsage: rmk-desktop [--backend PATH] [--socket PATH | --profile ID]"); std::process::exit(2); }
    };
    let vsync = native_vsync();
    #[cfg(target_os="linux")]
    eprintln!("TMK render pacing: {}", if vsync {"X11/default swap interval"} else {"native Wayland nonblocking swap interval"});
    let options = eframe::NativeOptions { vsync, viewport: egui::ViewportBuilder::default()
        .with_app_id("com.ticklemykeys.rmk")
        .with_inner_size([1120., 900.])
        .with_min_inner_size([760., 520.]), ..Default::default() };
    eframe::run_native("TMK · Device Workbench", options, Box::new(move |cc| {
        bench::install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(bench::visuals());
        cc.egui_ctx.style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(8., 6.);
            s.spacing.button_padding = Vec2::new(10., 5.);
            s.spacing.interact_size = Vec2::new(40., 28.);
            s.visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(4);
            s.visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(4);
            s.visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(4);
            s.visuals.widgets.active.corner_radius = egui::CornerRadius::same(4);
            s.visuals.widgets.open.corner_radius = egui::CornerRadius::same(4);
        });
        Ok(Box::new(Desktop::new(backend, socket,profile,cc.egui_ctx.clone())))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_wayland_selection_matches_winit_and_x11_launcher() {
        assert!(wayland_session(Some("wayland-0"),None));
        assert!(wayland_session(None,Some("12")));
        assert!(wayland_session(Some(""),Some("12")));
        assert!(!wayland_session(None,None));
        assert!(!wayland_session(Some(""),Some("")));
        assert!(!wayland_session(None,Some("")));
    }
    #[test]
    fn repaint_poll_remains_bounded_when_unfocused_or_draining() {
        assert_eq!(frame_poll_interval(false,true),Duration::from_millis(150));
        assert_eq!(frame_poll_interval(false,false),Duration::from_millis(350));
        for focus in [false,true] {
            assert_eq!(frame_poll_interval(true,focus),Duration::from_millis(8));
        }
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn backend_capture_does_not_wait_for_a_descendant_to_close_inherited_pipes() {
        let start = Instant::now();
        let epoch = AtomicU64::new(1);
        let output = capture(
            &"/bin/sh".into(), &["-c", "sleep 3 & printf done"],
            Duration::from_secs(1), &epoch, 1,
        ).unwrap();
        assert_eq!(output, "done");
        assert!(start.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn native_agent_tools_load_the_installed_tmk_schema_contract() {
        let schema=load_agent_schema().expect("source/package tmk CLI should provide its schema");
        assert_eq!(schema.schema,"tmk.agent.command-registry.v1");
        let operation=|id:&str|schema.operations.iter().find(|op|op.id==id);
        assert!(operation("find").is_some_and(|op|op.optional_flags.iter().any(|flag|flag=="--paths")));
        assert!(operation("config.plan").is_some());
        for conditional in ["inventory","firmware.catalog","firmware.model","firmware.verify","firmware.bootloaders",
            "firmware.first-flash-plan","firmware.verify-device","config.layer-plan","skill.install.plan","skill.install.confirm"] {
            assert!(operation(conditional).is_some()||schema.unavailable.iter().any(|id|id==conditional));
        }
    }
    // Use a committed immutable executable rather than writing executable
    // scripts concurrently with subprocess spawning. Each test gets its own
    // symlink and sidecar log; no shared mutable fixture or real owner socket.
    #[cfg(unix)]
    struct TestBackend { dir: PathBuf, path: PathBuf }
    #[cfg(unix)]
    impl TestBackend {
        fn new(name: &str) -> Self {
            static NONCE: AtomicU64 = AtomicU64::new(0);
            let n=NONCE.fetch_add(1,Ordering::Relaxed);
            let nanos=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
            let dir=std::env::temp_dir().join(format!("rmk-desktop-fixture-{}-{nanos}-{n}",std::process::id()));
            std::fs::create_dir(&dir).unwrap();
            let path=dir.join(name);
            std::os::unix::fs::symlink(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/backend.sh"),&path).unwrap();
            Self{dir,path}
        }
    }
    #[cfg(unix)]
    impl Drop for TestBackend { fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.dir); } }
    #[cfg(unix)]
    fn event_description(event: &Event) -> String {
        match event {
            Event::Status(g,status)=>format!("Status({g}, {status:?})"),
            Event::Error(g,e)=>format!("Error({g}, {e})"),
            Event::BackendDiagnostic(g,e)=>format!("BackendDiagnostic({g}, {e})"),
            Event::InvalidStatus(g,e)=>format!("InvalidStatus({g}, {e})"),
            Event::Ended(g)=>format!("Ended({g})"),
            Event::Layout(g,r)=>format!("Layout({g}, {:?})",r.as_ref().map(|l|l.connected)),
            Event::SharedLayout(g,id,r)=>format!("SharedLayout({g}, {id}, {:?})",r.as_ref().map(|l|l.connected)),
            #[cfg(target_os="linux")]
            Event::Behaviors(g,id,r)=>format!("Behaviors({g}, {id}, {})",r.is_ok()),
            #[cfg(target_os="linux")]
            Event::Edit(g,id,r)=>format!("Edit({g}, {id}, {})",r.is_ok()),
            #[cfg(target_os="linux")]
            Event::ComboEdit(g,id,r)=>format!("ComboEdit({g}, {id}, {})",r.is_ok()),
            Event::Devices(g,_)=>format!("Devices({g})"),
            Event::OwnerRead(g,id,kind,_)=>format!("OwnerRead({g},{id},{kind:?})"),
            Event::Owner(g,_)=>format!("Owner({g})"),Event::Registry(g,_)=>format!("Registry({g})"),
            Event::SerialLease(g,_)=>format!("SerialLease({g})"),
            Event::DirectEditFinished(g,clean)=>format!("DirectEditFinished({g},{clean})"),
            #[cfg(target_os="linux")] Event::TakeControlAcquired(g,_)=>format!("TakeControlAcquired({g})"),
            #[cfg(target_os="linux")] Event::TakeControlFinished(g,clean)=>format!("TakeControlFinished({g},{clean})"),
            Event::Route(id,result)=>format!("Route({id}, {})",result.is_ok()),
            Event::AgentSchema(schema) => format!("AgentSchema({})", schema.is_some()),
        }
    }
    #[cfg(all(target_os="linux",feature="first-flash-beta"))]
    #[test]
    fn firmware_transfer_waits_for_owner_completion_even_after_generation_reset(){
        let (mut d,requests)=test_viewer();
        d.helper=Some("/fixture/tmk-rmk-owner".into());
        d.socket=None;d.monitoring=false;
        assert!(d.firmware_transfer_quiescent(false));
        let old=d.generation;
        d.owner_action(OwnerAction::Start);
        assert!(matches!(requests.try_recv().unwrap(),Request::Owner(..)));
        assert!(!d.firmware_transfer_quiescent(false));
        d.reset_session(); // busy/generation change is NOT operation completion
        assert!(!d.busy);assert!(!d.firmware_transfer_quiescent(false));
        // Worker completion is drained even for a now-obsolete generation.
        assert!(d.route_tx.send(Event::Owner(old,Err("fixture obsolete".into()))).is_ok());
        assert!(!d.drain());assert!(d.firmware_mutations.clear());
        assert!(d.firmware_transfer_quiescent(false));
        assert!(!d.firmware_transfer_quiescent(true)); // bounded backlog
        d.busy=true;assert!(!d.firmware_transfer_quiescent(false));d.busy=false;
        d.pending_refresh=Some(1);assert!(!d.firmware_transfer_quiescent(false));d.pending_refresh=None;
        d.edit_guide_open=true;assert!(!d.firmware_transfer_quiescent(false));d.edit_guide_open=false;
        // Unmatched completion poisons the fence, never grants a write.
        d.firmware_mutations.settled();assert!(!d.firmware_transfer_quiescent(false));
    }
    #[cfg(all(target_os="linux",feature="first-flash-beta"))]
    #[test]
    fn combo_completion_and_temporary_reader_keep_firmware_transfer_fenced(){
        let (mut d,_)=test_viewer();
        d.socket=None;d.monitoring=false;
        d.ephemeral_reader=Some(("tmk-sam".into(),"rynk:fixture".into()));
        assert!(!d.firmware_transfer_quiescent(false));
        d.ephemeral_reader=None;d.reader_opening=true;
        assert!(!d.firmware_transfer_quiescent(false));
        d.reader_opening=false;d.combo_panel.open=true;
        assert!(!d.firmware_transfer_quiescent(false));
        let old=d.generation;
        d.firmware_mutations.submitted();
        d.reset_session();
        assert!(!d.firmware_transfer_quiescent(false));
        assert!(d.route_tx.send(Event::ComboEdit(old,1,Err("obsolete fixture".into()))).is_ok());
        d.drain();
        assert!(d.firmware_mutations.clear());
        assert!(d.firmware_transfer_quiescent(false));
    }
    #[test]
    fn ui_events_wake_on_success_and_keep_terminal_events_ordered(){
        let calls=Arc::new(std::sync::Mutex::new(Vec::<Duration>::new()));
        let sink=calls.clone();let wake:UiWake=Arc::new(move|d|sink.lock().unwrap().push(d));
        let (tx,rx)=event_channel_with_wake(Some(wake));
        assert!(tx.send(Event::Status(7,Status::default())).is_ok());
        assert!(tx.send(Event::InvalidStatus(7,"fixture error".into())).is_ok());
        assert!(tx.send(Event::Ended(7)).is_ok());
        assert!(tx.send(Event::DirectEditFinished(7,false)).is_ok());
        #[cfg(target_os="linux")]
        assert!(tx.send(Event::TakeControlFinished(7,false)).is_ok());
        assert!(matches!(rx.recv().unwrap(),Event::Status(7,_)));
        assert!(matches!(rx.recv().unwrap(),Event::InvalidStatus(7,_)));
        assert!(matches!(rx.recv().unwrap(),Event::Ended(7)));
        assert!(matches!(rx.recv().unwrap(),Event::DirectEditFinished(7,false)));
        #[cfg(target_os="linux")]
        assert!(matches!(rx.recv().unwrap(),Event::TakeControlFinished(7,false)));
        let observed=calls.lock().unwrap().clone();
        assert_eq!(observed[0],Duration::from_millis(16));
        assert!(observed[1..].iter().all(|d|*d==Duration::ZERO));
        // A full FIFO remains bounded. Do not request a wake for a rejected
        // try_send, and dropping the receiver unblocks outstanding senders.
        for _ in 0..EVENT_QUEUE_LIMIT{assert!(tx.try_send(Event::Ended(7)).is_ok());}
        let count=calls.lock().unwrap().len();
        assert!(matches!(tx.try_send(Event::Ended(7)),Err(mpsc::TrySendError::Full(_))));
        assert_eq!(calls.lock().unwrap().len(),count);
        drop(rx);
        assert!(tx.send(Event::Ended(7)).is_err());
        assert_eq!(calls.lock().unwrap().len(),count);
    }
    #[test]
    fn empty_idle_poll_never_slows_active_or_animated_operation(){
        let (mut d,_)=test_viewer();
        assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));
        d.socket=None;d.monitoring=false;
        assert_eq!(d.workbench_poll_interval(false,true),Duration::from_secs(2));
        assert_eq!(d.workbench_poll_interval(false,false),Duration::from_secs(5));
        assert_eq!(d.workbench_poll_interval(true,true),Duration::from_millis(8));
        d.busy=true;assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));d.busy=false;
        d.usb_reconnecting=true;assert_eq!(d.workbench_poll_interval(false,false),Duration::from_millis(350));d.usb_reconnecting=false;
        d.game_open=true;assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));d.game_open=false;
        d.wiring_guide.open=true;assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));d.wiring_guide.open=false;
        d.owner_other_pending=1;assert_eq!(d.workbench_poll_interval(false,false),Duration::from_millis(350));d.owner_other_pending=0;
        d.training.pending=true;assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));d.training.pending=false;
        d.pending_refresh=Some(1);assert_eq!(d.workbench_poll_interval(false,false),Duration::from_millis(350));d.pending_refresh=None;
        d.devices.push(Device::default());assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));
    }
    #[test]
    fn usb_readiness_wakes_at_expiry_for_exact_choice(){
        let calls=Arc::new(std::sync::Mutex::new(Vec::<Duration>::new()));
        let sink=calls.clone();let wake:UiWake=Arc::new(move|d|sink.lock().unwrap().push(d));
        let mut r=UsbReadiness::with_wake(wake);
        let choice=UsbChoice{product:"fixture".into(),serial:"rynk:fixture".into()};
        let at=Instant::now();r.result=Some((choice.clone(),1,at,UsbAvailability::Ready));
        assert_eq!(r.refresh_deadline(&choice,1),Some(at+Duration::from_secs(12)));
        assert_eq!(r.refresh_deadline(&choice,2),None);
        r.tick(Some(choice.clone()),Some(&PathBuf::from("/not-executed")), &Arc::new(AtomicU64::new(1)),1,at+Duration::from_secs(3));
        assert_eq!(*calls.lock().unwrap(),vec![Duration::from_secs(9)]);
        assert_eq!(r.value(&choice,1,at+Duration::from_secs(12)),UsbAvailability::Checking);
    }
    fn test_viewer()->(Desktop,Receiver<Request>){
        let (tx,requests)=mpsc::channel();
        let (_events,rx)=event_channel();
        let d=Desktop{theme:bench::ThemeUi::test_default(),tx,rx,worker:None,epoch:Arc::new(AtomicU64::new(1)),generation:1,devices:vec![],auto_discovery:discovery_refresh::Refresh::disabled(),usb_replug:None,usb_reconnecting:false,#[cfg(target_os="linux")]remembered:remembered_ui::Client::disabled(),#[cfg(target_os="linux")]remember_intent:None,errors:vec![],technical_notes:read_recovery::TechnicalNotes::default(),layout_recovery:read_recovery::ReadRecovery::default(),layout_retry_permitted:false,owner_read_ticket:Arc::new(AtomicU64::new(0)),owner_read_pending:None,owner_other_pending:0,watch_recovery:None,
            selected:None,socket:Some("/tmp/test-owner.sock".into()),shared_identity:None,announced_owner:None,latest_refresh:Arc::new(AtomicU64::new(0)),helper:None,owner_state:None,
            registry:None,selected_profile:None,expected_profile:None,pending_enrollment:None,launch_profile:None,adding_board:false,enrollment_alias:String::new(),
            enrollment_usb:None,serial_lease_review:None,recovering_usb:None,usb_readiness:UsbReadiness::default(),pending_usb_edit:None,
             #[cfg(target_os="linux")] direct_edit_pending:None,
             #[cfg(target_os="linux")] direct_owner_readonly:false,
             #[cfg(target_os="linux")] reader_opening:false,
             #[cfg(target_os="linux")] direct_edit_uncertain:false,
             #[cfg(target_os="linux")] direct_edit_recheck:false,
             #[cfg(target_os="linux")] direct_edit_readiness:UsbReadiness::default(),
             #[cfg(target_os="linux")] take_control_readiness:take_control::Readiness::default(),
             #[cfg(target_os="linux")] takeover_pending:None,
             #[cfg(target_os="linux")] takeover_uncertain:false,
             #[cfg(target_os="linux")] takeover_recheck:false,
             #[cfg(target_os="linux")] acquired_edit_session:None,
             enrollment_ble:None,enrollment_confirmed:false,ephemeral_ble:false,ephemeral_usb:false,ephemeral_edit:None,ephemeral_reader:None,ephemeral_serial:None,refresh_seq:0,pending_refresh:None,
            status:None,layer_usage:analytics::LayerUsage::default(),wpm_history:wpm_history::History::default(),status_received:None,device_rail:false,desktop_rail_collapsed:false,live_key_preview:live_key_preview::Preview::default(),practice_open:false,practice:practice::Practice::default(),game_open:false,game:key_course::GameView::default(),agent_cli:None,agent_schema:None,route_tx:_events.clone(),latest_route:Arc::new(AtomicU64::new(0)),route_seq:0,training:TrainingState::default(),maintenance:maintenance::PanelState::default(),
            #[cfg(all(target_os="linux",feature="factory-source-beta"))]
            factory_project: None,diagnostics:maintenance_diagnostics::PanelState::default(),wiring_guide:wiring_guide::PanelState::default(),layout:None,layout_error:None,layout_stale:false,busy:false,monitoring:true,variant:0,
            preview_layer:None,search:SearchState::default(),selected_key:None,
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            firmware_transfer:first_flash_gui::PanelState::default(),
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            firmware_mutations:FirmwareMutationFence::default(),
            #[cfg(target_os="linux")]
            editor:editor_dialog::Dialog::default(),
            #[cfg(target_os="linux")]
            edit_guide_open: false,
            #[cfg(target_os="linux")] key_edit_intent:None,
            #[cfg(target_os="linux")] key_edit_notice:None,
            #[cfg(target_os="linux")]
            editor_layout_revision:0,
            #[cfg(target_os="linux")]
            editor_highlight:None,
            #[cfg(target_os="linux")]
            editor_reopen:None,
            #[cfg(target_os="linux")]
            behavior_panel:behavior_inspector::Panel::default(),
            #[cfg(target_os="linux")]
            combo_panel:combo_editor::Panel::default(),
        };
        (d,requests)
    }
    #[test]
    fn explicit_scan_permission_is_actionable_and_raw_text_stays_in_details(){
        let (mut d,requests)=test_viewer();
        let g=d.generation;
        let raw="Permission denied (synthetic USB access)";
        assert!(d.route_tx.send(Event::Devices(g,Ok(Discovery{devices:vec![],errors:vec![raw.into()]}))).is_ok());
        d.drain();
        assert_eq!(d.errors.len(),1);
        assert_eq!(connection_view::issue_copy(&d.errors[0]).0,"USB access needs permission");
        assert!(!d.errors[0].contains("synthetic"));
        assert!(d.technical_notes.entries().any(|s|s==raw));
        assert!(requests.try_recv().is_err());
        // A passive diagnostic is distinct and does not add a normal notice.
        d.errors.clear();
        assert!(d.route_tx.send(Event::BackendDiagnostic(g,"Permission denied synthetic passive stderr".into())).is_ok());
        d.drain();
        assert!(d.errors.is_empty());
        assert!(d.technical_notes.entries().any(|s|s.contains("passive stderr")));
    }
    fn managed_read_recovery_fixture()->(Desktop,Receiver<Request>){
        let (mut d,requests)=test_viewer();
        let profile=registry_profile("default","rynk:fixture","/tmp/tmk-rmk/status.sock");
        let exact=ProfileIdentity::from_state(&profile).unwrap();
        d.helper=Some("/tmp/fixture-helper".into());d.socket=Some(exact.socket.clone());d.selected_profile=Some(exact.id.clone());d.expected_profile=Some(exact);d.owner_state=Some(profile);
        let status=serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":"usb","owner_identity":"rynk:fixture","session_generation":1,"guarded_single_hid_enabled":false})).unwrap();
        d.apply_shared_status(status);(d,requests)
    }
    #[cfg(target_os="linux")]
    #[test]
    fn combo_review_blocks_managed_read_recovery_without_reclaiming_device(){
        let (mut d,requests)=managed_read_recovery_fixture();
        assert!(matches!(requests.try_recv(),Ok(Request::RefreshShared(..))));
        d.combo_panel.open=true;
        assert!(d.read_only_layout_key().is_none());
        assert!(d.watch_recovery_profile().is_none());
        assert!(!d.schedule_watch_recovery(Instant::now()));
        assert!(requests.try_recv().is_err());
        d.reset_session();
        assert!(!d.combo_panel.open);
    }
    #[test]
    fn managed_layout_quietly_retries_twice_then_explicit_read_and_recovers(){
        let (mut d,requests)=managed_read_recovery_fixture();
        assert!(matches!(requests.try_recv(),Ok(Request::RefreshShared(1,1,_))));
        d.apply_shared_layout(1,Err("synthetic timeout".into()));
        assert!(d.layout_recovery.pending()&&d.layout_error.is_none()&&d.errors.is_empty());
        d.tick_layout_recovery(Instant::now()+Duration::from_secs(2),false);
        assert!(matches!(requests.try_recv(),Ok(Request::RefreshShared(1,2,_))));
        d.apply_shared_layout(1,Err("stale reply".into())); // doesn't consume or schedule anything
        assert_eq!(d.pending_refresh,Some(2));
        d.apply_shared_layout(2,Err("synthetic timeout again".into()));
        d.tick_layout_recovery(Instant::now()+Duration::from_secs(2),false);
        assert!(matches!(requests.try_recv(),Ok(Request::RefreshShared(1,3,_))));
        d.apply_shared_layout(3,Err("synthetic timeout third".into()));
        assert!(d.layout_recovery.exhausted()&&!d.layout_recovery.pending());
        d.tick_layout_recovery(Instant::now()+Duration::from_secs(60),false);assert!(requests.try_recv().is_err());
        assert!(d.layout_error.as_ref().is_some_and(|s|s.contains("Re-read")));
        assert!(d.technical_notes.entries().any(|s|s.contains("timeout third")));
        d.clear_layout();d.refresh_shared();assert!(matches!(requests.try_recv(),Ok(Request::RefreshShared(1,4,_))));
        let reply=serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":"usb","owner_identity":"rynk:fixture","session_generation":1,
            "layout":{"default_variant":0,"variants":[{"name":"fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},
            "keymap":{"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[],"layer_names":["Base"]}})).unwrap();
        d.apply_shared_layout(4,Ok(reply));assert!(d.layout.is_some()&&d.layout_error.is_none()&&!d.layout_recovery.exhausted());
    }
    #[test]
    fn managed_layout_retry_cancelled_on_identity_transition_and_guarded_state(){
        let (mut d,requests)=managed_read_recovery_fixture();let _=requests.try_recv();
        d.apply_shared_layout(1,Err("synthetic".into()));assert!(d.layout_recovery.pending());
        let next=serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":"ble","owner_identity":"rynk:fixture","session_generation":2,"guarded_single_hid_enabled":false})).unwrap();
        d.apply_shared_status(next);assert!(matches!(requests.try_recv(),Ok(Request::RefreshShared(1,2,_))));
        assert!(!d.layout_recovery.pending());d.tick_layout_recovery(Instant::now()+Duration::from_secs(10),false);assert!(requests.try_recv().is_err());
        #[cfg(target_os="linux")]{
            d.direct_edit_uncertain=true;
            d.apply_shared_layout(2,Err("uncertain edit guard".into()));
            assert!(!d.layout_recovery.pending());
            assert!(d.layout_error.as_ref().is_some_and(|s|s=="uncertain edit guard"));
            d.tick_layout_recovery(Instant::now()+Duration::from_secs(10),false);assert!(requests.try_recv().is_err());
        }
        let (mut mismatched,requests)=managed_read_recovery_fixture();let _=requests.try_recv();
        let wrong=serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":"usb","owner_identity":"rynk:wrong","session_generation":1})).unwrap();
        mismatched.apply_shared_layout(1,Ok(wrong));assert!(!mismatched.layout_recovery.pending());assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
    }
    #[test]
    fn explicit_owner_action_cancels_inflight_get_retry_permission(){
        let (mut d,requests)=managed_read_recovery_fixture();
        assert!(matches!(requests.try_recv(),Ok(Request::RefreshShared(1,1,_))));
        assert!(d.layout_retry_permitted);
        d.owner_action(OwnerAction::List);
        assert!(!d.layout_retry_permitted);
        assert!(matches!(requests.try_recv(),Ok(Request::OwnerRead(1,_,_,OwnerRead::List,_,_))));
        d.apply_shared_layout(1,Err("late failure after explicit owner action".into()));
        assert!(!d.layout_recovery.pending());
        d.tick_layout_recovery(Instant::now()+Duration::from_secs(20),false);
        assert!(requests.try_recv().is_err());
    }
    #[test]
    fn owner_read_completion_never_finishes_new_explicit_owner_intent(){
        let (mut d,requests)=test_viewer();
        d.helper=Some("/fixture/tmk-rmk-owner".into());d.socket=None;
        d.owner_action(OwnerAction::List);
        let (id,ticket)=match requests.try_recv().unwrap(){Request::OwnerRead(_,id,_,OwnerRead::List,ticket,true)=>(id,ticket),_=>panic!("expected typed read")};
        d.owner_action(OwnerAction::Start);
        assert!(matches!(requests.try_recv().unwrap(),Request::Owner(_,_,OwnerAction::Start)));
        assert_ne!(ticket.load(Ordering::Acquire),id);
        d.apply_owner_read(id,OwnerRead::List,Err("old helper error".into()));
        assert!(d.busy&&d.owner_other_pending==1&&d.errors.is_empty());
        d.owner_action(OwnerAction::List);
        assert!(requests.try_recv().is_err()); // do not overlap explicit start
        d.apply_owner_state(Err("explicit start failed".into()));
        assert!(!d.busy&&d.owner_other_pending==0);
        assert_eq!(d.errors.last().map(String::as_str),Some("explicit start failed"));
    }
    #[cfg(unix)]
    #[test]
    fn owner_read_worker_retries_only_exact_read_and_cancels_between_attempts(){
        use std::os::unix::fs::PermissionsExt;
        let fixture=TestBackend::new("owner-read-fixture");
        let helper=fixture.dir.join("owner-read");
        let script=r#"#!/bin/sh
set -eu
cd "$(dirname "$0")"
printf '%s\n' "$*" >> calls
case "$*" in
  list) if [ ! -f first ]; then touch first; echo temporary >&2; exit 1; fi
        printf '%s\n' '{"profiles":[],"service_available":true}';;
  status) printf '%s\n' '{"configured":false,"service_available":true,"active":false,"enabled":false,"error":"explicit structured status"}';;
  'status --profile default') echo malformed;;
  *) exit 97;;
esac
"#;
        std::fs::write(&helper,script).unwrap();
        std::fs::set_permissions(&helper,std::fs::Permissions::from_mode(0o700)).unwrap();
        let epoch=AtomicU64::new(1);let ticket=AtomicU64::new(9);
        assert!(matches!(owner_read_capture(&helper,&OwnerRead::List,&epoch,1,&ticket,9,true),Ok(OwnerReadReply::Registry(_))));
        assert!(matches!(owner_read_capture(&helper,&OwnerRead::Status,&epoch,1,&ticket,9,true),Ok(OwnerReadReply::State(s)) if s.error.is_some()));
        assert!(owner_read_capture(&helper,&OwnerRead::ProfileStatus("default".into()),&epoch,1,&ticket,9,true).is_err());
        assert_eq!(std::fs::read_to_string(fixture.dir.join("calls")).unwrap(),"list\nlist\nstatus\nstatus --profile default\nstatus --profile default\n");
        std::fs::remove_file(fixture.dir.join("first")).unwrap();
        std::fs::remove_file(fixture.dir.join("calls")).unwrap();
        thread::scope(|scope|{
            let result=scope.spawn(||owner_read_capture(&helper,&OwnerRead::List,&epoch,1,&ticket,9,true));
            let until=Instant::now()+Duration::from_secs(2);
            while !fixture.dir.join("first").exists()&&Instant::now()<until{thread::sleep(Duration::from_millis(2));}
            assert!(fixture.dir.join("first").exists());
            ticket.store(10,Ordering::Release);
            assert!(result.join().unwrap().is_err());
        });
        assert_eq!(std::fs::read_to_string(fixture.dir.join("calls")).unwrap(),"list\n");
    }
    #[test]
    fn queued_watch_eof_recovers_only_same_managed_socket_bounded_and_discards_stale(){
        let (mut d,requests)=managed_read_recovery_fixture();
        assert!(matches!(requests.try_recv(),Ok(Request::RefreshShared(1,1,_))));
        d.route_tx.send(Event::Ended(1)).unwrap();assert!(!d.drain());
        assert!(d.layout.is_none()&&d.status.is_none()&&d.errors.is_empty()&&d.busy);
        assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
        let g=d.generation;
        d.route_tx.send(Event::Status(1,enrolled_status("rynk:fixture",1,"usb"))).unwrap();
        d.route_tx.send(Event::SharedLayout(1,1,Ok(enrolled_layout("rynk:fixture",1,"usb")))).unwrap();
        assert!(!d.drain());assert!(d.status.is_none()&&d.layout.is_none());
        let now=Instant::now()+Duration::from_secs(2);
        d.tick_watch_recovery(now,false);
        assert!(matches!(requests.try_recv(),Ok(Request::Connect(n,Target::Shared(path))) if n==g&&path==PathBuf::from("/tmp/tmk-rmk/status.sock")));
        d.route_tx.send(Event::Status(g,enrolled_status("rynk:fixture",2,"ble"))).unwrap();assert!(!d.drain());
        assert_eq!(d.shared_identity.as_ref().unwrap().generation,Some(2));
        assert!(matches!(requests.try_recv(),Ok(Request::RefreshShared(n,_,_)) if n==g));
        d.route_tx.send(Event::Ended(g)).unwrap();assert!(!d.drain());
        assert_eq!(d.watch_recovery.as_ref().unwrap().attempts,2);
        assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
        let g=d.generation;
        d.tick_watch_recovery(Instant::now()+Duration::from_secs(3),false);
        assert!(matches!(requests.try_recv(),Ok(Request::Connect(n,Target::Shared(_))) if n==g));
        d.route_tx.send(Event::Ended(g)).unwrap();assert!(!d.drain());
        assert!(d.watch_recovery.is_none()&&d.status.is_none()&&d.layout.is_none()&&!d.monitoring);
        d.tick_watch_recovery(Instant::now()+Duration::from_secs(30),false);
        assert!(requests.try_recv().is_err());
    }
    #[test]
    fn queued_recovery_wrong_serial_regression_guarded_and_explicit_disconnect_never_rebind(){
        for kind in ["serial","regression","guarded","disconnect"]{
            let (mut d,requests)=managed_read_recovery_fixture();
            let _=requests.try_recv();
            d.route_tx.send(Event::Status(1,enrolled_status("rynk:fixture",3,"usb"))).unwrap();assert!(!d.drain());
            // Current old layout request may be superseded; no geometry survives.
            while requests.try_recv().is_ok(){}
            d.route_tx.send(Event::Ended(1)).unwrap();assert!(!d.drain());
            let g=d.generation;assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
            if kind=="disconnect"{
                d.disconnect();assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
                d.tick_watch_recovery(Instant::now()+Duration::from_secs(2),false);
                assert!(requests.try_recv().is_err());continue
            }
            d.tick_watch_recovery(Instant::now()+Duration::from_secs(2),false);
            assert!(matches!(requests.try_recv(),Ok(Request::Connect(_,Target::Shared(_)))));
            let mut s=if kind=="serial"{enrolled_status("rynk:other",3,"usb")}else{enrolled_status("rynk:fixture",if kind=="regression"{2}else{3},"usb")};
            if kind=="guarded"{
                #[cfg(target_os="linux")]{s.guarded_single_hid_enabled=Some(true);}
                #[cfg(not(target_os="linux"))]{continue}
            }
            d.route_tx.send(Event::Status(g,s)).unwrap();assert!(!d.drain());
            assert!(d.watch_recovery.is_none()&&d.status.is_none()&&d.layout.is_none()&&!d.monitoring);
            assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
            assert!(requests.try_recv().is_err());
        }
    }
    #[test]
    fn queued_busy_and_permission_errors_are_contextual_and_never_claim_usb(){
        for (raw,message) in [("HID interface busy: errno 16","Another app"),("usb open: Permission denied (os error 13)","device permissions")]{
            let (mut d,requests,_)=replug_reader_fixture();
            d.status=None;d.layout=None; // read-only selection never proved live
            d.route_tx.send(Event::Error(d.generation,raw.into())).unwrap();
            d.route_tx.send(Event::Ended(d.generation)).unwrap();assert!(!d.drain());
            assert!(d.errors.last().is_some_and(|e|e.contains(message)&&!e.contains(raw)));
            assert!(d.technical_notes.entries().any(|e|e.contains(raw)));
            assert!(d.watch_recovery.is_none()&&d.usb_replug.is_none());
            assert!(requests.try_recv().is_err());
            // The actual selected USB worker's failed layout/identity gate
            // emits InvalidStatus rather than a monitor-spawn Error.
            let (mut d,requests,_)=replug_reader_fixture();d.status=None;d.layout=None;
            d.route_tx.send(Event::InvalidStatus(d.generation,raw.into())).unwrap();
            assert!(!d.drain());assert!(d.errors.last().is_some_and(|e|e.contains(message)&&!e.contains(raw)));
            assert!(d.technical_notes.entries().any(|e|e.contains(raw)));
            assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
            assert!(requests.try_recv().is_err());
        }
    }
    #[cfg(target_os="linux")]
    #[test]
    fn queued_guarded_unplug_requires_actual_closure_receipt_and_explicit_reload(){
        for clean in [false,true]{
            let (mut d,requests,device)=replug_reader_fixture();
            let g=d.generation;let choice=UsbChoice::device(&device).unwrap();
            let path=PathBuf::from("/tmp/tmk-rmk/gui-edit-1-1.sock");
            d.ephemeral_usb=false;d.ephemeral_serial=None;d.socket=Some(path.clone());
            d.ephemeral_edit=Some((choice.product.clone(),choice.serial.clone()));
            d.direct_edit_pending=Some((g,choice.clone(),path));
            d.route_tx.send(Event::Status(g,Status{connected:false,device:Some(choice.product.clone()),owner_identity:Some(choice.serial.clone()),..Status::default()})).unwrap();
            assert!(!d.drain());assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
            assert!(d.direct_edit_pending.is_some()&&d.ephemeral_edit.is_none()&&d.layout.is_none()&&d.watch_recovery.is_none());
            d.route_tx.send(Event::DirectEditFinished(g+1,true)).unwrap();
            d.route_tx.send(Event::Ended(g)).unwrap();
            assert!(!d.drain());assert!(d.direct_edit_pending.is_some());
            d.apply_auto_discovery(discovery_refresh::Scan{generation:d.generation,transport:discovery_refresh::Transport::Usb,result:Ok(vec![device.clone()])});
            assert!(requests.try_recv().is_err()); // exact return doesn't confer write access
            d.route_tx.send(Event::DirectEditFinished(g,clean)).unwrap();assert!(!d.drain());
            if clean{
                assert!(d.direct_edit_pending.is_none()&&!d.direct_edit_uncertain);
                // Explicitly reopening the exact board may start only a read-only
                // inspector; guarded edit is never auto re-established.
                assert!(requests.try_recv().is_err());
                d.inspect_usb(device.clone());
                assert!(matches!(requests.try_recv(),Ok(Request::Connect(_,Target::SelectedUsb(exact,_))) if exact==device));
                assert!(d.ephemeral_edit.is_none()&&d.layout.is_none());
            }else{
                assert!(d.direct_edit_pending.is_some()&&d.direct_edit_uncertain);
                d.inspect_usb(device);assert!(requests.try_recv().is_err());
            }
        }
    }
    #[test]
    fn queued_usb_eof_and_exact_replug_ignore_old_status_until_new_readonly_verifies(){
        let (mut d,requests,a)=replug_reader_fixture();
        let old=d.generation;d.route_tx.send(Event::Ended(old)).unwrap();assert!(!d.drain());
        assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
        let g=d.generation;
        d.route_tx.send(Event::Status(old,Status{connected:true,device:Some(a.name.clone()),transport:Some("usb".into()),direct_serial:a.usb_serial.clone(),..Status::default()})).unwrap();
        d.route_tx.send(Event::Layout(old,Ok(LayoutReply::default()))).unwrap();
        assert!(!d.drain());assert!(d.status.is_none()&&d.layout.is_none());
        let scan=|generation,devices|discovery_refresh::Scan{generation,transport:discovery_refresh::Transport::Usb,result:Ok(devices)};
        d.apply_auto_discovery(scan(g,vec![a.clone()]));assert!(requests.try_recv().is_err());
        d.apply_auto_discovery(scan(g,vec![]));
        let mut other=a.clone();other.usb_serial=Some("rynk:other-sam".into());
        d.apply_auto_discovery(scan(g,vec![other]));assert!(requests.try_recv().is_err());
        d.apply_auto_discovery(scan(g,vec![a.clone()]));
        assert!(matches!(requests.try_recv(),Ok(Request::Connect(_,Target::SelectedUsb(exact,_))) if exact==a));
        assert!(d.ephemeral_usb&&d.ephemeral_edit.is_none()&&d.layout.is_none());
    }
    #[test]
    fn backend_stderr_does_not_complete_busy_or_add_red_error(){
        let (mut d,_)=test_viewer();d.busy=true;
        for i in 0..12{d.route_tx.send(Event::BackendDiagnostic(d.generation,format!("fixture {i}"))).unwrap();}
        d.drain();assert!(d.busy&&d.errors.is_empty()&&d.technical_notes.entries().count()==8);
    }
    #[test]
    fn key_surface_press_and_keyboard_focus_do_not_transfer_to_changed_displayed_target(){
        let mut reply=LayoutReply{connected:true,device:Some("fixture".into()),transport:Some("usb".into()),
            direct_serial:Some("rynk:one".into()),..Default::default()};
        let v:portable::Variant=serde_json::from_value(serde_json::json!({"name":"fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]})).unwrap();
        let k:portable::Keymap=serde_json::from_value(serde_json::json!({"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[{"Single":{"Key":{"Hid":"A"}}}]})).unwrap();
        let first=key_surface_id(1,&reply,0,0,1);
        let layer=key_surface_id(1,&reply,0,1,1);
        let variant=key_surface_id(1,&reply,1,0,1);
        let capture=key_surface_id(1,&reply,0,0,2);
        let generation=key_surface_id(2,&reply,0,0,1);
        reply.direct_serial=Some("rynk:two".into());
        let other=key_surface_id(1,&reply,0,0,1);
        reply.transport=Some("ble".into());
        let transport=key_surface_id(1,&reply,0,0,1);
        let ctx=egui::Context::default();bench::install_fonts(&ctx);
        let frame=|ctx:&egui::Context,scope:egui::Id,events:Vec<egui::Event>|{
            let mut id=None;let mut picked=None;
            let _=ctx.run(egui::RawInput{focused:true,events,..Default::default()},|ctx|{
                egui::CentralPanel::default().show(ctx,|ui|{
                    ui.push_id(scope,|ui|{
                        id=Some(ui.id().with((0usize,0usize)));
                        picked=render_keyboard_with_preview(ui,&v,Some(&k),0,None,&[],true,None,&[],&[]);
                    });
                });
            });
            (id.unwrap(),picked)
        };
        let pointer=|pos,pressed|vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}];
        for changed in [layer,variant,capture,generation,other,transport]{
            assert_ne!(first,changed);
            frame(&ctx,first,vec![]);
            let (id,_)=frame(&ctx,first,vec![]);
            let pos=ctx.read_response(id).unwrap().rect.center();
            assert_eq!(frame(&ctx,first,pointer(pos,true)).1,None);
            let (new_id,_)=frame(&ctx,changed,vec![]);
            assert_ne!(id,new_id);
            assert_eq!(frame(&ctx,changed,pointer(pos,false)).1,None,"release transferred to changed target");
            frame(&ctx,changed,vec![]);
            assert_eq!(frame(&ctx,changed,pointer(pos,true)).1,None);
            assert_eq!(frame(&ctx,changed,pointer(pos,false)).1,Some((0,0)),"normal click on stable new display must work");
        }
        let(id,_)=frame(&ctx,first,vec![]);
        ctx.memory_mut(|mem|mem.request_focus(id));
        let(new_id,_)=frame(&ctx,layer,vec![]);
        let enter=|pressed|vec![egui::Event::Key{key:egui::Key::Enter,physical_key:Some(egui::Key::Enter),pressed,repeat:false,modifiers:egui::Modifiers::NONE}];
        assert_eq!(frame(&ctx,layer,enter(true)).1,None,"old focus must not activate a changed target");
        frame(&ctx,layer,enter(false));ctx.memory_mut(|mem|mem.request_focus(new_id));
        assert_eq!(frame(&ctx,layer,enter(true)).1,Some((0,0)),"explicit new focus must retain keyboard activation");
    }
    #[cfg(target_os="linux")]
    #[test]
    fn focused_escape_cancels_exact_pending_key_navigation_before_late_acquisition_events(){
        let(mut d,requests)=test_viewer();
        let status=serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":"usb","direct_serial":"rynk:fixture"})).unwrap();
        let layout=serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":"usb","direct_serial":"rynk:fixture",
            "layout":{"default_variant":0,"variants":[{"name":"fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},
            "keymap":{"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[{"Single":{"Key":{"Hid":"A"}}}]}})).unwrap();
        let p=editor_state::Position{layer:0,row:0,col:0};
        let snapshot=key_edit_intent::Snapshot::capture(&status,&layout,0,p).unwrap();
        let old=d.generation;let path=PathBuf::from("/tmp/gui-edit-fixture.sock");
        d.ephemeral_edit=Some(("shortblock".into(),"rynk:fixture".into()));
        d.direct_edit_pending=Some((old,snapshot.choice.clone(),path.clone()));
        d.socket=Some(path);
        d.key_edit_intent=Some(key_edit_intent::Intent{snapshot,label:"A".into(),generation:old,opening:true});d.edit_guide_open=true;
        let ctx=egui::Context::default();
        let escape=||vec![egui::Event::Key{key:egui::Key::Escape,physical_key:Some(egui::Key::Escape),pressed:true,repeat:false,modifiers:egui::Modifiers::NONE}];
        let _=ctx.run(egui::RawInput{focused:false,events:escape(),..Default::default()},|ctx|d.cancel_key_edit_on_escape(ctx));
        assert!(d.key_edit_intent.is_some()&&requests.try_recv().is_err());
        let _=ctx.run(egui::RawInput{focused:true,events:escape(),..Default::default()},|ctx|d.cancel_key_edit_on_escape(ctx));
        assert!(d.key_edit_intent.is_none()&&!d.edit_guide_open&&!d.editor.active());
        assert_eq!(d.generation,old+1);
        assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
        assert!(d.direct_edit_pending.is_some(),"pending cleanup fence must remain until exact closure");
        d.route_tx.send(Event::Status(old,status)).unwrap();
        d.route_tx.send(Event::SharedLayout(old,1,Ok(layout))).unwrap();
        d.drain();
        assert!(d.status.is_none()&&d.layout.is_none()&&!d.editor.active()&&requests.try_recv().is_err());
        d.direct_edit_finished(old,false);
        assert!(d.direct_edit_uncertain&&d.direct_edit_pending.is_some());
        assert!(!d.board_switch_quiescent());
    }
    #[cfg(target_os="linux")]
    #[test]
    fn direct_key_click_opens_ready_editor_and_local_read_only_intent_never_writes(){
        let (mut d,requests)=test_viewer();
        let session=serde_json::json!({"socket":"/tmp/test-owner.sock","product":"shortblock","serial":"rynk:fixture",
            "vendor_id":0x4c4b,"product_id":0x4643,"instance":"12".repeat(16),"generation":1});
        let live=serde_json::json!({"connected":true,"device":"shortblock","transport":"usb",
            "owner_identity":"rynk:fixture","session_generation":1,"edit_session":session,"guarded_single_hid_enabled":true});
        let layout=serde_json::json!({"connected":true,"device":"shortblock","transport":"usb",
            "owner_identity":"rynk:fixture","session_generation":1,"edit_session":session,"capture_id":2,
            "guarded_single_hid_enabled":true,"lock":{"locked":true,"unlocking":false},
            "layout":{"default_variant":0,"variants":[{"name":"fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},
            "keymap":{"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[{"Single":{"Key":{"Hid":"A"}}}]}});
        let p=editor_state::Position{layer:0,row:0,col:0};
        d.status=Some(serde_json::from_value(live.clone()).unwrap());
        d.layout=Some(serde_json::from_value(layout.clone()).unwrap());d.editor_layout_revision=1;
        d.activate_key_editor(p);assert!(d.editor.active());assert!(!d.edit_guide_open);assert!(requests.try_recv().is_err());
        // A separate read-only view captures only a local navigation target.
        let (mut d,requests)=test_viewer();
        let mut read_status=live.clone();read_status["guarded_single_hid_enabled"]=false.into();read_status["edit_session"]=serde_json::Value::Null;
        let mut read_layout=layout.clone();read_layout["guarded_single_hid_enabled"]=false.into();read_layout["edit_session"]=serde_json::Value::Null;
        d.status=Some(serde_json::from_value(read_status.clone()).unwrap());
        d.layout=Some(serde_json::from_value(read_layout.clone()).unwrap());
        d.activate_key_editor(p);
        assert!(!d.editor.active()&&d.edit_guide_open&&d.key_edit_intent.is_some());
        assert!(requests.try_recv().is_err());
        d.close_key_edit_guide();assert!(d.key_edit_intent.is_none()&&!d.edit_guide_open);
        assert!(requests.try_recv().is_err());
        // Simulate the successful deliberate handoff; the transport worker
        // guard remains tested separately, not bypassed for hardware.
        for changed in [false,true]{
            d.status=Some(serde_json::from_value(read_status.clone()).unwrap());
            d.layout=Some(serde_json::from_value(read_layout.clone()).unwrap());d.editor.observe(None);
            d.activate_key_editor(p);let mut intent=d.key_edit_intent.take().unwrap();
            d.reset_session();d.socket=Some("/tmp/test-owner.sock".into());d.ephemeral_edit=Some(("shortblock".into(),"rynk:fixture".into()));
            intent.begin_opening(d.generation);d.key_edit_intent=Some(intent);d.edit_guide_open=true;
            d.status=Some(serde_json::from_value(live.clone()).unwrap());
            let mut fresh=layout.clone();
            if changed{fresh["keymap"]["actions"][0]=serde_json::json!({"Single":{"Key":{"Hid":"B"}}});}
            d.layout=Some(serde_json::from_value(fresh).unwrap());d.editor_layout_revision=1;
            d.advance_key_edit_intent();
            if changed{assert!(!d.editor.active()&&d.key_edit_notice.is_some());}
            else{assert!(d.editor.active()&&!d.edit_guide_open&&d.selected_key==Some((0,0,0)));}
            assert!(d.key_edit_intent.is_none()&&requests.try_recv().is_err());
            d.reset_session();d.editor=editor_dialog::Dialog::default();d.socket=Some("/tmp/test-owner.sock".into());
        }
    }
    #[cfg(target_os="linux")]
    #[test]
    fn guarded_editor_selection_requires_same_live_manual_bound_capture_and_physical_key(){
        let (mut d,_)=test_viewer();
        let session=serde_json::json!({"socket":"/tmp/test-owner.sock","product":"shortblock","serial":"rynk:fixture",
            "vendor_id":0x4c4b,"product_id":0x4643,"instance":"12".repeat(16),"generation":1});
        d.status=Some(serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":"usb",
            "owner_identity":"rynk:fixture","session_generation":1,"edit_session":session,
            "guarded_single_hid_enabled":true})).unwrap());
        let layout=serde_json::json!({"connected":true,"device":"shortblock","transport":"usb",
            "owner_identity":"rynk:fixture","session_generation":1,"edit_session":session,"capture_id":2,
            "guarded_single_hid_enabled":true,"lock":{"locked":true,"unlocking":false},
            "layout":{"default_variant":0,"variants":[{"name":"fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},
            "keymap":{"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[{"Single":{"Key":{"Hid":"A"}}}]}});
        d.layout=Some(serde_json::from_value(layout.clone()).unwrap());d.editor_layout_revision=1;
        let p=editor_state::Position{layer:0,row:0,col:0};
        assert!(d.editor_selection(p).is_some());
        assert_eq!(d.edit_access(Some(p)), edit_access::Access::Ready);
        d.layout.as_mut().unwrap().lock.as_mut().unwrap().locked = false;
        assert_eq!(d.edit_access(Some(p)), edit_access::Access::Relock);
        d.layout.as_mut().unwrap().lock.as_mut().unwrap().locked = true;
        // Even identical matrix coordinates in an alternate displayed geometry
        // must not be eligible for a default-physical bound edit.
        let mut alternate=layout.clone();alternate["layout"]["variants"].as_array_mut().unwrap().push(layout["layout"]["variants"][0].clone());
        d.layout=Some(serde_json::from_value(alternate).unwrap());d.variant=1;
        assert!(d.editor_selection(p).is_none());d.variant=0;
        d.layout=Some(serde_json::from_value(layout.clone()).unwrap());
        assert!(d.editor_selection(editor_state::Position{col:1,..p}).is_none());
        d.status.as_mut().unwrap().guarded_single_hid_enabled=Some(false);
        assert!(d.editor_selection(p).is_none());
        assert_eq!(d.edit_access(Some(p)), edit_access::Access::ReadOnly);
        d.status.as_mut().unwrap().guarded_single_hid_enabled=Some(true);
        d.layout.as_mut().unwrap().capture_id=None;assert!(d.editor_selection(p).is_none());
        d.layout=Some(serde_json::from_value(layout.clone()).unwrap());
        d.layout.as_mut().unwrap().edit_session.as_mut().unwrap().instance="23".repeat(16);
        assert!(d.editor_selection(p).is_none());
        d.layout=Some(serde_json::from_value(layout).unwrap());d.layout_stale=true;
        assert!(d.editor_selection(p).is_none());
    }
    #[cfg(target_os="linux")]
    #[test]
    fn stale_edit_click_refreshes_once_and_reopens_only_new_exact_capture(){
        for returned_capture in [2,3]{
            let (mut d,requests)=test_viewer();
            let session=serde_json::json!({"socket":"/tmp/test-owner.sock","product":"shortblock","serial":"rynk:fixture",
                "vendor_id":0x4c4b,"product_id":0x4643,"instance":"12".repeat(16),"generation":1});
            let status=serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":"usb",
                "owner_identity":"rynk:fixture","session_generation":1,"edit_session":session,"guarded_single_hid_enabled":true})).unwrap();
            let mut layout=serde_json::json!({"connected":true,"device":"shortblock","transport":"usb",
                "owner_identity":"rynk:fixture","session_generation":1,"edit_session":session,"capture_id":2,
                "guarded_single_hid_enabled":true,"lock":{"locked":true,"unlocking":false},
                "layout":{"default_variant":0,"variants":[{"name":"fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},
                "keymap":{"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[{"Single":{"Key":{"Hid":"A"}}}]}});
            d.apply_shared_status(status);
            assert!(matches!(requests.try_recv().unwrap(),Request::RefreshShared(1,1,_)));
            d.apply_shared_layout(1,Ok(serde_json::from_value(layout.clone()).unwrap()));
            let p=editor_state::Position{layer:0,row:0,col:0};
            let previous=d.editor_selection(p).unwrap();
            d.open_editor(p);assert!(d.editor.active());
            d.editor.discard_fixture_preview(&previous);
            d.open_editor(p); // stale same capture, exactly one read-only request
            assert!(d.errors.is_empty()&&!d.editor.active()&&d.layout.is_none());
            assert_eq!(d.editor_reopen.as_ref(),Some(&previous));
            assert!(matches!(requests.try_recv().unwrap(),Request::RefreshShared(1,2,_)));
            assert!(requests.try_recv().is_err());
            d.apply_shared_layout(1,Ok(serde_json::from_value(layout.clone()).unwrap())); // obsolete reply ignored
            assert!(d.editor_reopen.is_some()&&!d.editor.active());
            layout["capture_id"]=serde_json::json!(returned_capture);
            d.apply_shared_layout(2,Ok(serde_json::from_value(layout).unwrap()));
            assert!(d.editor_reopen.is_none()&&!d.busy&&requests.try_recv().is_err()); // never auto preview/write
            if returned_capture==3{
                assert!(d.editor.active()&&d.errors.is_empty()&&d.layout_error.is_none());
                assert_eq!(d.editor.target().unwrap().capture_id,3);
                assert_eq!(d.selected_key,Some((0,0,0)));
            }else{
                assert!(!d.editor.active());
                assert!(d.layout_error.as_deref().unwrap().contains("Re-read the locked layout"));
            }
        }
    }
    fn enrolled_status(serial:&str,g:u64,transport:&str)->Status{
        serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":transport,
            "owner_identity":serial,"session_generation":g,"layer":2})).unwrap()
    }
    fn enrolled_layout(serial:&str,g:u64,transport:&str)->LayoutReply{
        serde_json::from_value(serde_json::json!({"connected":true,"device":"shortblock","transport":transport,
            "owner_identity":serial,"session_generation":g,"keymap":{"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":["No"]}})).unwrap()
    }
    #[test]
    fn enrolled_usb_ble_transition_discards_old_layout_and_preserves_socket(){
        let (mut d,requests)=test_viewer();
        d.apply_shared_status(enrolled_status("rynk:abc",7,"usb"));
        assert!(matches!(requests.try_recv().unwrap(),Request::RefreshShared(1,1,_)));
        d.apply_shared_layout(1,Ok(enrolled_layout("rynk:abc",7,"usb")));
        assert!(d.layout.is_some());
        d.preview_layer=Some(0);d.selected_key=Some((0,0,0));d.search.query="A".into();
        d.apply_shared_status(enrolled_status("rynk:abc",8,"ble"));
        assert!(d.layout.is_none()&&d.preview_layer.is_none()&&d.selected_key.is_none()&&d.search.query.is_empty());
        assert!(matches!(requests.try_recv().unwrap(),Request::RefreshShared(1,2,_)));
        d.apply_shared_layout(1,Ok(enrolled_layout("rynk:abc",7,"usb")));
        assert!(d.layout.is_none()); // obsolete request
        d.apply_shared_layout(2,Ok(enrolled_layout("rynk:abc",8,"ble")));
        assert!(d.layout.is_some());
        assert_eq!(d.selected.as_ref().unwrap().transport,"ble");
        d.apply_shared_status(Status{connected:false,device:Some("shortblock".into()),owner_identity:Some("rynk:abc".into()),..Status::default()});
        assert!(d.layout.is_none());
        d.apply_shared_status(enrolled_status("rynk:abc",9,"usb"));
        assert!(matches!(requests.try_recv().unwrap(),Request::RefreshShared(1,3,_)));
        assert!(d.layout.is_none());
        d.apply_shared_layout(3,Ok(enrolled_layout("rynk:abc",9,"usb")));
        assert!(d.layout.is_some());
    }
    #[test]
    fn conflicting_or_regressing_owner_never_displays_or_claims(){
        for (serial,g,transport) in [("rynk:other",8,"ble"),("rynk:abc",7,"ble"),("rynk:abc",6,"usb")]{
            let (mut d,requests)=test_viewer();
            d.apply_shared_status(enrolled_status("rynk:abc",7,"usb"));
            let _=requests.try_recv();
            d.apply_shared_layout(1,Ok(enrolled_layout("rynk:abc",7,"usb")));
            d.apply_shared_status(enrolled_status(serial,g,transport));
            assert!(d.layout.is_none()&&d.status.is_none()&&!d.monitoring);
            assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
        }
    }
    #[test]
    fn legacy_socket_retains_exact_transport_and_rejects_enrollment_upgrade(){
        let (mut d,requests)=test_viewer();
        d.apply_shared_status(Status{connected:true,device:Some("shortblock".into()),transport:Some("usb".into()),..Status::default()});
        let _=requests.try_recv();
        d.apply_shared_status(enrolled_status("rynk:abc",1,"ble"));
        assert!(d.status.is_none()&&d.layout.is_none());
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
    }
    #[test]
    fn layout_cannot_change_identity_or_session(){
        let (mut d,requests)=test_viewer();
        d.apply_shared_status(enrolled_status("rynk:abc",7,"usb"));
        let _=requests.try_recv();
        d.apply_shared_layout(1,Ok(enrolled_layout("rynk:abc",8,"ble")));
        assert!(d.layout.is_none()&&d.status.is_some());
        d.refresh_shared();let _=requests.try_recv();
        d.apply_shared_layout(2,Ok(enrolled_layout("rynk:other",7,"usb")));
        assert!(d.layout.is_none()&&d.status.is_none());
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
    }
    #[test]
    fn onboarding_requires_explicit_pair_confirmation_and_passes_argv_only(){
        let (mut d,requests)=test_viewer();
        d.socket=None;d.helper=Some("/tmp/test-owner-helper".into());
        d.owner_state=Some(OwnerState{service_available:true,..OwnerState::default()});
        d.devices=serde_json::from_value(serde_json::json!([
            {"name":"shortblock","transport":"usb","usb_serial":"rynk:abc"},
            {"name":"shortblock_2","transport":"ble","ble_id":"\"local-id\"","paired":true},
            {"name":"other","transport":"ble","ble_id":"\"other\"","paired":false}
        ])).unwrap();
        d.enrollment_usb=Some(0);d.enrollment_ble=Some(1);
        d.enroll_selected();
        assert!(requests.try_recv().is_err());
        d.enrollment_confirmed=true;d.enrollment_ble=Some(2);
        d.enroll_selected();assert!(requests.try_recv().is_err());
        d.enrollment_ble=Some(1);d.enroll_selected();
        match requests.try_recv().unwrap(){
            Request::Owner(1,_,action)=>assert_eq!(action.args(),vec!["enroll","--device","shortblock","--follow-serial","rynk:abc","--ble-id","\"local-id\"","--start"]),
            _=>panic!("expected explicit enrollment command")
        }
    }
    #[test]
    fn configured_owner_rejects_first_status_with_wrong_enrollment(){
        let (mut d,requests)=test_viewer();
        d.owner_state=Some(OwnerState{configured:true,device:Some("shortblock".into()),owner_identity:Some("rynk:abc".into()),..OwnerState::default()});
        d.apply_shared_status(enrolled_status("rynk:other",1,"usb"));
        assert!(d.status.is_none()&&d.layout.is_none());
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
    }
    #[test]
    fn stopped_owner_clears_viewer_and_can_be_explicitly_started(){
        let (mut d,requests)=test_viewer();
        d.helper=Some("/tmp/test-owner-helper".into());
        d.socket=Some("/tmp/tmk-rmk/status.sock".into());
        let configured=OwnerState{configured:true,profile_id:Some("default".into()),device:Some("shortblock".into()),
            owner_identity:Some("rynk:abc".into()),active:true,service_available:true,socket:d.socket.clone(),..OwnerState::default()};
        d.owner_state=Some(configured.clone());
        d.selected_profile=Some("default".into());d.expected_profile=Some(ProfileIdentity::from_state(&configured).unwrap());
        d.apply_shared_status(enrolled_status("rynk:abc",1,"usb"));
        let _=requests.try_recv();d.apply_shared_layout(1,Ok(enrolled_layout("rynk:abc",1,"usb")));
        d.apply_owner_state(Ok(OwnerState{active:false,..configured}));
        assert!(!d.monitoring&&d.status.is_none()&&d.layout.is_none());
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
        d.owner_action(OwnerAction::Start);
        assert!(matches!(requests.try_recv().unwrap(),Request::Owner(_,_,OwnerAction::Start)));
    }
    #[test]
    fn malformed_or_changed_announced_owner_is_never_adopted(){
        for serial in ["", "rynk:", "other","rynk:RMK","rynk:bad id","rynk:012345678901234567890123456789012345"]{
            let (mut d,requests)=test_viewer();
            d.apply_shared_status(enrolled_status(serial,1,"usb"));
            assert!(d.status.is_none()&&d.layout.is_none()&&!d.monitoring);
            assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
        }
        let (mut d,requests)=test_viewer();
        d.apply_shared_status(Status{connected:false,device:Some("shortblock".into()),owner_identity:Some("rynk:abc".into()),..Status::default()});
        d.apply_shared_status(enrolled_status("rynk:def",1,"ble"));
        assert!(d.status.is_none()&&!d.monitoring);
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
    }
    #[test]
    fn frame_budget_preserves_fifo_and_terminal_identity_under_flood(){
        let (mut d,requests)=test_viewer();
        let (events,rx)=event_channel();d.rx=rx;
        for n in 0..EVENT_QUEUE_LIMIT-2{
            let mut status=enrolled_status("rynk:abc",7,"usb");
            status.wpm=Some(n as u16);
            events.send(Event::Status(1,status)).unwrap();
        }
        let wrong=enrolled_status("rynk:other",8,"usb");
        events.send(Event::Status(1,wrong)).unwrap();
        events.send(Event::Ended(1)).unwrap();
        assert!(matches!(events.try_send(Event::Ended(1)),Err(mpsc::TrySendError::Full(_))));
        assert!(d.drain()); // one frame never consumes the whole queue
        assert_eq!(d.status.as_ref().unwrap().owner_identity.as_deref(),Some("rynk:abc"));
        for _ in 0..32{if !d.drain(){break;}}
        assert!(d.layout.is_none()&&d.status.is_none()&&!d.monitoring);
        assert!(requests.try_iter().any(|r|matches!(r,Request::Stop)));
    }

    #[test]
    fn terminal_stream_events_clear_live_and_cancel_pending_layout(){
        for invalid in [true,false] {
            let (mut d,requests)=test_viewer();
            let (events,rx)=event_channel();d.rx=rx;
            d.apply_shared_status(enrolled_status("rynk:abc",1,"usb"));
            let _=requests.try_recv();
            d.apply_shared_layout(1,Ok(enrolled_layout("rynk:abc",1,"usb")));
            d.refresh_shared();let _=requests.try_recv();
            assert_ne!(d.latest_refresh.load(Ordering::Acquire),0);
            events.send(if invalid{Event::InvalidStatus(1,"malformed stream".into())}else{Event::Ended(1)}).unwrap();
            d.drain();
            assert!(d.status.is_none()&&d.layout.is_none()&&!d.monitoring);
            assert_eq!(d.latest_refresh.load(Ordering::Acquire),0);
        }
    }
    #[cfg(unix)]
    #[test]
    fn obsolete_shared_layout_capture_is_cancelled_and_reaped(){
        let epoch=AtomicU64::new(1);
        let latest=Arc::new(AtomicU64::new(7));let other=latest.clone();
        let t=thread::spawn(move||{thread::sleep(Duration::from_millis(150));other.store(8,Ordering::Release);});
        let start=Instant::now();
        let result=capture_guarded(&"/bin/sh".into(),&["-c","exec sleep 30"],Duration::from_secs(45),&epoch,1,Some((&latest,7)));
        t.join().unwrap();
        assert!(result.unwrap_err().contains("cancelled")&&start.elapsed()<Duration::from_secs(3));
    }
    #[cfg(unix)]
    #[test]
    fn real_watch_worker_reports_eof_and_invalid_utf8_while_child_still_alive(){
        for invalid in [true,false]{
            let fixture=TestBackend::new(if invalid{"invalid.sh"}else{"eof.sh"});
            let path=fixture.path.clone();
            let (tx,requests)=mpsc::channel();let(wake_tx,wake_rx)=mpsc::channel();
            let wake:UiWake=Arc::new(move|delay|{let _=wake_tx.send(delay);});
            let (events,rx)=event_channel_with_wake(Some(wake));
            let epoch=Arc::new(AtomicU64::new(1));let e=epoch.clone();
            let executable=path.clone();
            let w=thread::spawn(move||worker(executable,requests,events,e,Arc::new(AtomicU64::new(0)),egui::Context::default()));
            tx.send(Request::Connect(1,Target::Shared("/tmp/test-owner.sock".into()))).unwrap();
            let observed=rx.recv_timeout(Duration::from_secs(5)).expect("fixture status within 5s");
            assert!(matches!(&observed,Event::Status(1,_)),"unexpected fixture event: {}",event_description(&observed));
            assert_eq!(wake_rx.recv_timeout(Duration::from_secs(1)).unwrap(),Duration::from_millis(16));
            let terminal=rx.recv_timeout(Duration::from_secs(5)).unwrap();
            if invalid{assert!(matches!(terminal,Event::InvalidStatus(1,_)));}else{assert!(matches!(terminal,Event::Ended(1)));}
            assert_eq!(wake_rx.recv_timeout(Duration::from_secs(1)).unwrap(),Duration::ZERO);
            let start=Instant::now();epoch.store(2,Ordering::Release);tx.send(Request::Shutdown).unwrap();w.join().unwrap();
            assert!(start.elapsed()<Duration::from_secs(3));
        }
    }
    #[test]
    fn stale_socket_repair_requires_explicit_action_and_never_enrolls(){
        let (mut d,requests)=test_viewer();
        d.socket=None;d.monitoring=false;d.helper=Some("/fixture/tmk-rmk-owner".into());
        d.registry=Some(OwnerRegistry{service_available:true,..Default::default()});
        d.owner_state=Some(OwnerState{service_available:true,error:Some("Selected owner socket already exists".into()),..Default::default()});
        assert!(d.first_run_recovery());
        d.owner_action(OwnerAction::InspectStale);
        assert!(matches!(requests.try_recv().unwrap(),Request::Owner(_,_,OwnerAction::InspectStale)));
        let result=|state:&str,token:Option<&str>|OwnerState{profile_id:Some("default".into()),service_available:true,
            socket_recovery:Some(SocketRecovery{state:state.into(),reason:"fixture".into(),token:token.map(str::to_owned),archive:None}),..Default::default()};
        d.apply_owner_state(Ok(result("stale",Some("1:2:3"))));
        assert!(!d.recovery_allows_setup());assert!(!d.can_use_paired_ble());
        assert!(requests.try_recv().is_err());
        d.owner_action(OwnerAction::RecoverStale("1:2:3".into()));
        assert!(matches!(requests.try_recv().unwrap(),Request::Owner(_,_,OwnerAction::RecoverStale(t)) if t=="1:2:3"));
        d.apply_owner_state(Ok(result("archived",None)));
        assert!(d.recovery_allows_setup());
        assert!(matches!(requests.try_recv().unwrap(),Request::Discover(_)));
        assert!(requests.try_recv().is_err());
    }
    fn registry_profile(id:&str,serial:&str,socket:&str)->OwnerState{
        OwnerState{configured:true,profile_id:Some(id.into()),alias:Some(id.into()),device:Some("shortblock".into()),
            owner_identity:Some(serial.into()),enrolled_ble_id:None,service_available:true,active:true,enabled:true,socket:Some(socket.into()),error:None,socket_recovery:None}
    }
    fn two_board_registry()->OwnerRegistry{
        OwnerRegistry{profiles:vec![registry_profile("default","rynk:one","/tmp/tmk-rmk/status.sock"),
            registry_profile("board-0123456789ab","rynk:two","/tmp/tmk-rmk/board-0123456789ab.sock")],
            service_available:true,default_profile:Some("default".into()),pinned_profile:Some("default".into()),error:None}
    }
    #[test]
    fn profile_selection_detaches_viewer_only_and_checks_exact_other_board(){
        let (mut d,requests)=test_viewer();
        d.socket=None;d.helper=Some("/tmp/tmk-rmk-owner".into());
        d.launch_profile=Some("board-0123456789ab".into());
        d.apply_registry(Ok(two_board_registry()));
        assert_eq!(d.selected_profile.as_deref(),Some("board-0123456789ab"));
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop)); // only own viewer child
        let g=d.generation;
        match requests.try_recv().unwrap(){
            Request::OwnerRead(n,ticket,_,OwnerRead::ProfileStatus(id),_,_)=>{assert_eq!(n,g);assert_eq!(id,"board-0123456789ab");
                d.apply_owner_read(ticket,OwnerRead::ProfileStatus(id),Ok(OwnerReadReply::State(registry_profile("board-0123456789ab","rynk:two","/tmp/tmk-rmk/board-0123456789ab.sock"))));},
            _=>panic!("expected profile status")
        }
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(_,Target::Shared(path)) if path==PathBuf::from("/tmp/tmk-rmk/board-0123456789ab.sock")));
        d.apply_shared_status(enrolled_status("rynk:two",1,"ble"));
        let _=requests.try_recv();
        d.select_board("default");
        assert!(d.layout.is_none()&&d.status.is_none());
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
        match requests.try_recv().unwrap(){Request::OwnerRead(_,ticket,_,OwnerRead::ProfileStatus(id),_,_) if id=="default"=>d.apply_owner_read(ticket,OwnerRead::ProfileStatus(id),Ok(OwnerReadReply::State(registry_profile("default","rynk:one","/tmp/tmk-rmk/status.sock")))),_=>panic!("expected exact profile read")};
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(_,Target::Shared(path)) if path==PathBuf::from("/tmp/tmk-rmk/status.sock")));
        d.apply_shared_status(enrolled_status("rynk:two",1,"usb"));
        assert!(d.status.is_none()&&!d.monitoring); // same name, wrong physical serial
    }
    #[test]
    fn registry_duplicate_serial_refuses_selection_and_pinning_preserves_viewer(){
        let (mut d,requests)=test_viewer();
        d.socket=None;d.helper=Some("/tmp/tmk-rmk-owner".into());
        let mut same=two_board_registry();same.profiles[1].owner_identity=Some("rynk:one".into());
        d.apply_registry(Ok(same));
        assert!(d.registry.is_none()&&requests.try_recv().is_err());
        d.registry=Some(two_board_registry());d.selected_profile=Some("default".into());
        let g=d.generation;
        let mut pinned=two_board_registry();pinned.pinned_profile=Some("board-0123456789ab".into());
        d.apply_registry(Ok(pinned));
        assert_eq!(d.generation,g);assert_eq!(d.selected_profile.as_deref(),Some("default"));
        assert!(requests.try_recv().is_err());
        d.add_board();
        assert!(d.adding_board&&d.socket.is_none()&&d.selected_profile.is_none());
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
        assert!(matches!(requests.try_recv().unwrap(),Request::Discover(_)));
    }
    #[test]
    fn registry_selected_tuple_cannot_be_replaced_between_list_and_status(){
        for altered in ["serial","product","socket"]{
            let (mut d,requests)=test_viewer();
            d.socket=None;d.helper=Some("/tmp/tmk-rmk-owner".into());
            d.registry=Some(two_board_registry());d.select_board("default");
            let _=requests.try_recv();let _=requests.try_recv();
            let mut replacement=registry_profile("default","rynk:one","/tmp/tmk-rmk/status.sock");
            match altered{"serial"=>replacement.owner_identity=Some("rynk:changed".into()),
                "product"=>replacement.device=Some("different".into()),
                _=>replacement.socket=Some("/other/tmk-rmk/status.sock".into())}
            d.apply_owner_state(Ok(replacement));
            assert!(d.socket.is_none()&&d.selected_profile.is_none()&&d.expected_profile.is_none());
            assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
            assert!(requests.try_recv().is_err()); // no new direct or shared claim
            d.apply_registry(Ok(two_board_registry()));
            assert!(d.selected_profile.is_none()&&requests.try_recv().is_err()); // explicit reselection required
        }
    }
    #[test]
    fn registry_refresh_detects_replacement_without_silent_switch(){
        let (mut d,requests)=test_viewer();
        d.helper=Some("/tmp/tmk-rmk-owner".into());d.registry=Some(two_board_registry());
        d.selected_profile=Some("default".into());
        d.expected_profile=Some(ProfileIdentity::from_state(&d.registry.as_ref().unwrap().profiles[0]).unwrap());
        let mut changed=two_board_registry();changed.profiles[0].owner_identity=Some("rynk:changed".into());
        d.apply_registry(Ok(changed));
        assert!(d.socket.is_none()&&d.selected_profile.is_none()&&d.expected_profile.is_none());
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
        assert_eq!(d.registry.as_ref().unwrap().profiles[0].owner_identity.as_deref(),Some("rynk:changed"));
    }
    #[test]
    fn newly_enrolled_profile_must_match_explicit_usb_product_and_serial(){
        for altered in ["serial","product","default"]{
            let (mut d,requests)=test_viewer();
            d.socket=None;d.helper=Some("/tmp/tmk-rmk-owner".into());d.adding_board=true;
            d.pending_enrollment=Some(PendingEnrollment{product:"shortblock".into(),serial:"rynk:two".into(),new:true});
            let mut result=registry_profile("board-0123456789ab","rynk:two","/tmp/tmk-rmk/board-0123456789ab.sock");
            match altered{"serial"=>result.owner_identity=Some("rynk:bad".into()),
                "product"=>result.device=Some("other".into()),
                _=>result=registry_profile("default","rynk:two","/tmp/tmk-rmk/status.sock")}
            d.apply_owner_state(Ok(result));
            assert!(d.socket.is_none()&&d.expected_profile.is_none());
            assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
            assert!(requests.try_recv().is_err());
        }
        let (mut d,requests)=test_viewer();
        d.socket=None;d.helper=Some("/tmp/tmk-rmk-owner".into());d.adding_board=true;d.monitoring=false;
        d.pending_enrollment=Some(PendingEnrollment{product:"shortblock".into(),serial:"rynk:two".into(),new:true});
        d.apply_owner_state(Ok(registry_profile("board-0123456789ab","rynk:two","/tmp/tmk-rmk/board-0123456789ab.sock")));
        assert_eq!(d.expected_profile.as_ref().unwrap().serial,"rynk:two");
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(_,Target::Shared(_))));
        assert!(matches!(requests.try_recv().unwrap(),Request::OwnerRead(_,_,_,OwnerRead::List,_,_)));
    }
    #[test]
    fn explicit_owner_restart_is_scoped_to_exact_selected_tuple(){
        let (mut d,requests)=test_viewer();
        d.helper=Some("/tmp/tmk-rmk-owner".into());
        let p=registry_profile("board-0123456789ab","rynk:two","/tmp/tmk-rmk/board-0123456789ab.sock");
        d.owner_state=Some(p.clone());d.expected_profile=Some(ProfileIdentity::from_state(&p).unwrap());
        d.selected_profile=p.profile_id.clone();d.socket=p.socket.clone();
        d.apply_shared_status(enrolled_status("rynk:two",1,"usb"));
        let _=requests.try_recv();
        let mut complete=enrolled_layout("rynk:two",1,"usb");
        complete.layout=Some(serde_json::from_value(serde_json::json!({"default_variant":0,"variants":[{"name":"fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]})).unwrap());
        complete.keymap=Some(serde_json::from_value(serde_json::json!({"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[],"layer_names":["Base"]})).unwrap());
        d.apply_shared_layout(1,Ok(complete));
        assert!(d.layout.is_some());
        d.restart_owner();
        assert!(d.layout.is_none()&&d.status.is_none()&&!d.monitoring);
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
        match requests.try_recv().unwrap(){
            Request::Owner(_,_,action@OwnerAction::Restart{..})=>assert_eq!(action.args(),vec!["restart","--profile","board-0123456789ab",
                "--expected-device","shortblock","--expected-serial","rynk:two","--expected-socket","/tmp/tmk-rmk/board-0123456789ab.sock"]),
            _=>panic!("expected explicit selected owner restart")
        }
        d.apply_owner_state(Ok(p));
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(_,Target::Shared(path)) if path==PathBuf::from("/tmp/tmk-rmk/board-0123456789ab.sock")));
    }
    #[test]
    fn status_zero_is_valid_and_missing_is_unknown() {
        let s: Status = serde_json::from_str(r#"{"connected":true,"profile":0,"layer":0,"wpm":0,"device":"TEST","transport":"usb"}"#).unwrap();
        assert_eq!(s.profile, Some(0));
        assert_eq!(s.wpm, Some(0));
        assert_eq!(s.battery_percent, None);
        let offline: Status = serde_json::from_str(r#"{"connected":false,"error":"unavailable"}"#).unwrap();
        assert!(!offline.connected);
        assert_eq!(offline.layer, None);
    }
    #[test]
    fn key_label_uses_matrix_coordinates_and_layer() {
        let k: Keymap = serde_json::from_str(r#"{"rows":2,"cols":2,"layers":2,"labels":["0","1","2","3","4","5","6","7"]}"#).unwrap();
        assert_eq!(k.label(1,0,1), Some("5"));
        assert_eq!(k.label(2,0,0), None);
        assert_eq!(k.label(0,99,0), None);
    }
    #[test]
    fn pinned_rynk_action_labels_use_typed_serde_and_keep_raw_hover() {
        use serde_json::json;
        let cases= [
            (json!({"Single":{"Key":{"Hid":"A"}}}),"A"),
            (json!({"Single":{"Key":{"Hid":"Kc3"}}}),"3"),
            (json!({"Single":{"Key":{"Hid":"LeftBracket"}}}),"["),
            (json!("Transparent"),"Trns"),
            (json!("No"),"—"),
            (json!({"Single":{"LayerOn":2}}),"MO2"),
            (json!({"TapHold":[{"Key":{"Hid":"Space"}},{"LayerOn":1},255]}),"Space/MO1"),
        ];
        for (raw,expected) in cases { assert_eq!(key_action_label(&raw).as_deref(),Some(expected)); }
        let mods=json!({"left_ctrl":true,"left_shift":false,"left_alt":false,"left_gui":false,
            "right_ctrl":false,"right_shift":false,"right_alt":false,"right_gui":false});
        assert_eq!(key_action_label(&json!({"Single":{"Modifier":mods}})).as_deref(),Some("LCtrl"));
        let future=json!({"Single":{"FutureAction":7}});
        assert_eq!(key_action_label(&future),None);
        let k:Keymap=serde_json::from_value(json!({"rows":1,"cols":1,"layers":1,
            "labels":["Single(Key(Hid(A)))"],"actions":[{"Single":{"Key":{"Hid":"A"}}}]})).unwrap();
        assert_eq!(k.label(0,0,0),Some("Single(Key(Hid(A)))"));
        assert_eq!(key_action_label(k.action(0,0,0).unwrap()).as_deref(),Some("A"));
        assert!(k.action(0,1,0).is_none());
    }
    #[test]
    fn cross_layer_search_matches_aliases_coordinates_and_real_positions_only() {
        use serde_json::json;
        let v:Variant=serde_json::from_value(json!({"name":"fixture","keys":[
            {"row":0,"col":0,"rect":{"x":0.0,"y":0.0,"w":1.0,"h":1.0}},
            {"row":0,"col":2,"rect":{"x":2.0,"y":0.0,"w":1.0,"h":1.0}}
        ]})).unwrap();
        let k:Keymap=serde_json::from_value(json!({"rows":1,"cols":3,"layers":2,"layer_names":["Base","Symbols"],
            "labels":["Single(Key(Hid(A)))","Single(Key(Hid(Enter)))","Single(Key(Hid(Enter)))",
                "Single(Key(Hid(Backspace)))","No","TapHold(Key(Hid(A)),Modifier(LCtrl),255)"],
            "actions":[{"Single":{"Key":{"Hid":"A"}}},{"Single":{"Key":{"Hid":"Enter"}}},{"Single":{"Key":{"Hid":"Enter"}}},
                {"Single":{"Key":{"Hid":"Backspace"}}},"No",{"TapHold":[{"Key":{"Hid":"A"}},{"Modifier":{"left_ctrl":true,"left_shift":false,"left_alt":false,"left_gui":false,"right_ctrl":false,"right_shift":false,"right_alt":false,"right_gui":false}},255]}]
        })).unwrap();
        let index=build_search_index(&v,&k);
        let enter=filter_search(&index,"return");
        assert_eq!(enter.len(),1); assert_eq!((enter[0].layer,enter[0].col),(0,2));
        assert_eq!(filter_search(&index,"a").len(),2);
        assert_eq!(filter_search(&index,"layer:symbols key:a")[0].layer,1);
        assert!(filter_search(&index,"layer:1 control+a").is_empty()); // tap/hold is not a chord
        assert_eq!(filter_search(&index,"row:0 col:2").len(),2);
        assert_eq!(filter_search(&index,"backspace")[0].face,"Bksp");
        assert!(filter_search(&index,"col:1").is_empty());
        assert!(filter_search(&index,"").is_empty());
    }
    #[test]
    fn training_marks_use_ordered_unique_physical_positions(){
        use serde_json::json;
        let mut state=TrainingState::default();
        state.routes=vec![json!({"steps":[
            {"gesture":"hold","key":{"row":0,"col":2}},
            {"gesture":"press_release","complete_target_before_setup_release":true,"key":{"row":3,"col":4}},
            {"gesture":"release","key":{"row":0,"col":2}}
        ]})];
        let marks=route_marks(&state);
        assert_eq!(marks.iter().map(|mark|(mark.row,mark.col,mark.number,mark.target)).collect::<Vec<_>>(),
            vec![(0,2,1,false),(3,4,2,true)]);
        state.selected_route=1;
        assert!(route_marks(&state).is_empty());
    }
    #[test]
    fn stale_training_reply_is_ignored_and_matching_coordinates_are_checked(){
        use serde_json::json;
        let (mut desktop,_)=test_viewer();
        desktop.training.hit=Some(SearchHit{layer:1,row:2,col:3,face:"Enter".into(),layer_name:"Symbols".into(),
            access_target:None,access_name:None,rank:0});
        desktop.training.pending=true;desktop.latest_route.store(2,Ordering::Release);
        let path=json!({"status":"candidate","physically_verified":false,"steps":[]});
        let result=json!({"matches":[{"layer":1,"row":2,"col":3,"access_path":path,"access_paths":[path]}]});
        desktop.route_tx.send(Event::Route(1,Ok(result.clone()))).unwrap();desktop.drain();
        assert!(desktop.training.pending);assert!(desktop.training.routes.is_empty());
        desktop.route_tx.send(Event::Route(2,Ok(result))).unwrap();desktop.drain();
        assert!(!desktop.training.pending);assert_eq!(desktop.training.status,"candidate");assert_eq!(desktop.training.routes.len(),1);
        let wrong=json!({"matches":[{"layer":1,"row":2,"col":4,"access_path":{"status":"candidate"}}]});
        desktop.training.pending=true;desktop.latest_route.store(3,Ordering::Release);
        desktop.route_tx.send(Event::Route(3,Ok(wrong))).unwrap();desktop.drain();
        assert_eq!(desktop.training.status,"unknown");
        assert!(desktop.training.reason.as_deref().unwrap_or_default().contains("different physical binding"));
    }
    #[test]
    fn layer_queries_find_access_keys_by_destination() {
        use serde_json::json;
        let v:Variant=serde_json::from_value(json!({"name":"fixture","keys":[
            {"row":0,"col":0,"rect":{"x":0.0,"y":0.0,"w":1.0,"h":1.0}},
            {"row":0,"col":1,"rect":{"x":1.0,"y":0.0,"w":1.0,"h":1.0}}
        ]})).unwrap();
        let k:Keymap=serde_json::from_value(json!({"rows":1,"cols":2,"layers":3,"layer_names":["Base","Symbols","Numpad"],
            "labels":["MO1","MO2","A","B","C","D"],
            "actions":[
                {"Single":{"LayerOn":1}},
                {"TapHold":[{"Key":{"Hid":"Space"}},{"LayerToggleOnly":2},200]},
                {"Single":{"Key":{"Hid":"A"}}},{"Single":{"Key":{"Hid":"B"}}},
                {"Single":{"Key":{"Hid":"C"}}},{"Single":{"Key":{"Hid":"D"}}}
            ]
        })).unwrap();
        let index=build_search_index(&v,&k);
        let to_symbols=filter_search(&index,"to:symbols");
        assert_eq!(to_symbols.len(),1);
        assert_eq!((to_symbols[0].layer,to_symbols[0].row,to_symbols[0].col),(0,0,0));
        assert_eq!(to_symbols[0].access_name.as_deref(),Some("Symbols"));
        assert_eq!(filter_search(&index,"access:1").len(),1);
        assert_eq!(filter_search(&index,"M01").len(),1);
        assert_eq!(filter_search(&index,"to:2")[0].col,1);
        assert_eq!(filter_search(&index,"layer").len(),2);
        assert_eq!(filter_search(&index,"layer:symbols").len(),3);
        assert!(filter_search(&index,"M1").is_empty());
    }
    #[test]
    fn exact_layer_and_literal_chords_do_not_blend_tap_hold() {
        use serde_json::json;
        let v:Variant=serde_json::from_value(json!({"name":"fixture","keys":[{"row":0,"col":0,"rect":{"x":0.0,"y":0.0,"w":1.0,"h":1.0}}]})).unwrap();
        let mods=json!({"left_ctrl":true,"left_shift":false,"left_alt":false,"left_gui":false,"right_ctrl":false,"right_shift":false,"right_alt":false,"right_gui":false});
        let mut actions=vec![json!("No");11];let mut labels=vec!["No".to_owned();11];
        actions[1]=json!({"Single":{"KeyWithModifier":["Kc1",mods.clone()]}});labels[1]="Single(KeyWithModifier(Kc1,LCtrl))".into();
        actions[10]=json!({"TapHold":[{"Key":{"Hid":"Kc1"}},{"Modifier":mods},255]});labels[10]="TapHold(Key(Hid(Kc1)),Modifier(LCtrl),255)".into();
        let k:Keymap=serde_json::from_value(json!({"rows":1,"cols":1,"layers":11,"layer_names":(0..11).map(|n|format!("Layer {n}")).collect::<Vec<_>>(),"labels":labels,"actions":actions})).unwrap();
        let index=build_search_index(&v,&k);
        assert_eq!(filter_search(&index,"layer:1").iter().map(|h|h.layer).collect::<Vec<_>>(),vec![1]);
        assert_eq!(filter_search(&index,"ctrl+1").iter().map(|h|h.layer).collect::<Vec<_>>(),vec![1]);
        assert_eq!(filter_search(&index,"key:1").len(),2);
        let mut state=SearchState::default();state.query="ctrl+1".into();
        state.ensure_index(0,&v,&k);state.refresh();assert_eq!(state.hits.len(),1);
        assert_eq!(state.previous_query.as_deref(),Some("ctrl+1"));
    }
    #[test]
    fn discovery_uses_exact_transport_name() {
        let d: Discovery = serde_json::from_str(r#"{"devices":[{"name":"same","transport":"usb"},{"name":"same","transport":"ble"}],"errors":[]}"#).unwrap();
        assert_ne!(d.devices[0], d.devices[1]);
        assert!(d.devices.iter().all(Device::supported));
        assert!(Device {name:"shortblock_1".into(),transport:"ble".into(),..Device::default()}.matches_product(Some("shortblock"),Some("ble")));
        assert!(!Device {name:"shortblock_1".into(),transport:"ble".into(),..Device::default()}.matches_product(Some("ironhorse"),Some("ble")));
    }
    #[cfg(unix)]
    #[test]
    fn capture_cancellation_reaps_backend() {
        let epoch = Arc::new(AtomicU64::new(1));
        let other = Arc::clone(&epoch);
        let t = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            other.store(2, Ordering::Release);
        });
        let start = Instant::now();
        let r = capture(&PathBuf::from("/bin/sh"), &["-c", "exec sleep 30"], Duration::from_secs(45), &epoch, 1);
        t.join().unwrap();
        assert!(r.unwrap_err().contains("cancelled"));
        assert!(start.elapsed() < Duration::from_secs(3));
    }
    #[cfg(unix)]
    #[test]
    fn worker_layout_then_status_and_shutdown_fixture() {
        let fixture=TestBackend::new("direct.sh");
        let path=fixture.path.clone();
        let (tx,requests)=mpsc::channel(); let (events,rx)=event_channel();
        let epoch=Arc::new(AtomicU64::new(1)); let other=Arc::clone(&epoch);
        let executable=path.clone();
        let child=thread::spawn(move ||worker(executable,requests,events,other,Arc::new(AtomicU64::new(7)),egui::Context::default()));
        tx.send(Request::Connect(1,Target::Direct(Device{name:"fixture".into(),transport:"usb".into(),..Device::default()}))).unwrap();
        match rx.recv_timeout(Duration::from_secs(5)).unwrap(){Event::Layout(1,Ok(_))=>{},Event::Layout(_,Err(e))=>panic!("fixture layout: {e}"),_=>panic!("unexpected fixture event")};
        let observed=rx.recv_timeout(Duration::from_secs(5)).expect("fixture status within 5s");
        assert!(matches!(&observed,Event::Status(1,Status{profile:Some(0),..})),"unexpected fixture event: {}",event_description(&observed));
        let start=Instant::now(); epoch.store(2,Ordering::Release); tx.send(Request::Shutdown).unwrap();
        child.join().unwrap();
        assert!(start.elapsed()<Duration::from_secs(3));
    }
    #[test]
    fn shared_launch_arguments_never_claim_a_device() {
        let (backend, socket,profile)=parse_launch(["--socket","/run/user/1000/tmk-rmk/status.sock","--backend","/tmp/bin"].map(Into::into).to_vec()).unwrap();
        assert_eq!(backend,PathBuf::from("/tmp/bin"));
        assert!(profile.is_none());
        assert!(parse_launch(["--profile","board-0123456789ab"].map(Into::into).to_vec()).unwrap().2.is_some());
        assert!(parse_launch(["--profile","../bad"].map(Into::into).to_vec()).is_err());
        assert!(parse_launch(["--profile","default","--socket","/tmp/x"].map(Into::into).to_vec()).is_err());
        let target=Target::Shared(socket.unwrap());
        assert_eq!(target.backend_args().unwrap(),vec!["--socket","/run/user/1000/tmk-rmk/status.sock"]);
        assert!(parse_launch(["--socket","relative"].map(Into::into).to_vec()).is_err());
        assert!(parse_launch(["--socket","--backend"].map(Into::into).to_vec()).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn shared_worker_uses_only_socket_subscribers_and_keeps_owner_untouched() {
        let fixture=TestBackend::new("shared.sh");
        let path=fixture.path.clone();
        let log=PathBuf::from(format!("{}.log",path.display()));
        let (tx,requests)=mpsc::channel(); let (events,rx)=event_channel();
        let epoch=Arc::new(AtomicU64::new(1)); let other=Arc::clone(&epoch);
        let executable=path.clone();
        let child=thread::spawn(move ||worker(executable,requests,events,other,Arc::new(AtomicU64::new(7)),egui::Context::default()));
        tx.send(Request::Connect(1,Target::Shared(PathBuf::from("/tmp/test-owner.sock")))).unwrap();
        let observed=rx.recv_timeout(Duration::from_secs(5)).expect("fixture status within 5s");
        assert!(matches!(&observed,Event::Status(1,Status{profile:Some(0),..})),"unexpected fixture event: {}",event_description(&observed));
        tx.send(Request::RefreshShared(1,7,PathBuf::from("/tmp/test-owner.sock"))).unwrap();
        let observed=rx.recv_timeout(Duration::from_secs(5)).expect("fixture layout within 5s");
        assert!(matches!(&observed,Event::SharedLayout(1,7,Ok(LayoutReply{connected:true,..}))),"unexpected fixture event: {}",event_description(&observed));
        epoch.store(2,Ordering::Release); tx.send(Request::Shutdown).unwrap(); child.join().unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(),"--socket /tmp/test-owner.sock --watch\n--socket /tmp/test-owner.sock --layout\n");
    }
    #[test]
    fn authored_42_geometry_fixture_uses_final_centers_and_rotation_once() {
        // Derived from repository keyboard.toml, not captured from hardware.
        // Upstream pivot is editor metadata: rect and r already carry final geometry.
        let layout: Layout=serde_json::from_str(include_str!("../tests/fixtures/42-source-layout.json")).unwrap();
        let keys=&layout.variants[0].keys;
        assert_eq!(keys.len(),42);
        assert_eq!(keys.iter().filter(|k|k.row==3).count(),6);
        assert_eq!(keys.iter().find(|k|k.row==3&&k.col==5).unwrap().r,14.);
        for k in keys {
            let points=geometry_points(k.rect,k.r,(k.rect.x,k.rect.y)).unwrap();
            let center=points.iter().fold(Vec2::ZERO,|a,p|a+p.to_vec2())/4.;
            assert!((center.x-k.rect.x).abs()<1e-5 && (center.y-k.rect.y).abs()<1e-5);
        }
    }
    #[test]
    fn rotation_preserves_key_center() {
        let g = Geometry {x: 2., y: 3., w: 1., h: 1.};
        let p = geometry_points(g,90.,(2.,3.)).unwrap();
        assert!((p[0].x-2.5).abs()<1e-6 && (p[0].y-2.5).abs()<1e-6);
    }
    #[test]
    fn onboarding_ble_no_usb_is_explicit_only_and_not_enrollment(){
        let (mut d,requests)=test_viewer();d.socket=None;d.monitoring=false;d.helper=Some("/tmp/tmk-rmk-owner".into());
        d.registry=Some(OwnerRegistry{service_available:true,..Default::default()});
        d.owner_state=Some(OwnerState{service_available:true,..Default::default()});
        let b=Device{name:"shortblock_2".into(),transport:"ble".into(),paired:Some(true),ble_id:Some("os-id".into()),..Default::default()};
        d.devices=vec![b.clone()];assert!(d.can_use_paired_ble());assert!(requests.try_recv().is_err());
        d.connect_paired_ble(b.clone());assert!(d.ephemeral_ble);assert!(d.pending_enrollment.is_none());
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(_,Target::PairedBle(_,_))));
        d.disconnect();let _=requests.try_recv();assert!(!d.ephemeral_ble);
        d.devices.push(b.clone());d.connect_paired_ble(b.clone());assert!(requests.try_recv().is_err());
        d.devices.pop();d.owner_state.as_mut().unwrap().configured=true;d.connect_paired_ble(b);assert!(requests.try_recv().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn paired_ble_worker_pins_os_id_and_actual_read_serial(){
        let fixture=TestBackend::new("paired.sh");
        let (tx,requests)=mpsc::channel();let (events,rx)=event_channel();
        let epoch=Arc::new(AtomicU64::new(1));let other=Arc::clone(&epoch);
        let path=fixture.path.clone();
        let child=thread::spawn(move||worker(path,requests,events,other,Arc::new(AtomicU64::new(0)),egui::Context::default()));
        let d=Device{name:"fixture_2".into(),transport:"ble".into(),paired:Some(true),ble_id:Some("os-id".into()),..Default::default()};
        tx.send(Request::Connect(1,Target::PairedBle(d,fixture.path.clone()))).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Layout(1,Ok(r)) if r.direct_serial.as_deref()==Some("rynk:fixture")));
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Status(1,s) if s.direct_serial.as_deref()==Some("rynk:fixture")));
        epoch.store(2,Ordering::Release);tx.send(Request::Shutdown).unwrap();child.join().unwrap();
    }

    #[test]
    fn onboarding_link_requires_two_selected_and_explicit_consent(){
        let (mut d,requests)=test_viewer();d.socket=None;d.monitoring=false;d.helper=Some("/tmp/tmk-rmk-owner".into());
        d.registry=Some(OwnerRegistry{service_available:true,..Default::default()});
        d.owner_state=Some(OwnerState{service_available:true,..Default::default()});
        let b=Device{name:"shortblock_2".into(),transport:"ble".into(),paired:Some(true),ble_id:Some("os-id".into()),..Default::default()};
        let u=Device{name:"shortblock".into(),transport:"usb".into(),usb_serial:Some("rynk:fixture".into()),..Default::default()};
        d.devices=vec![b.clone()];d.enrollment_ble=Some(0);d.enrollment_confirmed=true;
        d.enroll_selected();assert!(requests.try_recv().is_err());
        d.devices.push(u);d.enrollment_usb=Some(1);d.enrollment_confirmed=false;
        d.enroll_selected();assert!(requests.try_recv().is_err());
        d.enrollment_confirmed=true;d.enroll_selected();
        assert!(matches!(requests.try_recv().unwrap(),Request::Owner(_,_,OwnerAction::Enroll{product,serial,ble_id}) if product=="shortblock"&&serial=="rynk:fixture"&&ble_id=="os-id"));
        d.apply_owner_state(Ok(OwnerState{service_available:true,error:Some("fixture refusal".into()),..Default::default()}));
        assert!(d.socket.is_none());assert!(d.pending_enrollment.is_none());
    }

    #[test]
    fn same_advertisement_distinct_os_ids_require_explicit_choice(){
        let (mut d,requests)=test_viewer();d.socket=None;d.monitoring=false;d.helper=Some("/tmp/tmk-rmk-owner".into());
        d.registry=Some(OwnerRegistry{service_available:true,..Default::default()});
        d.owner_state=Some(OwnerState{service_available:true,..Default::default()});
        let b=Device{name:"shortblock_2".into(),transport:"ble".into(),paired:Some(true),ble_id:Some("id-one".into()),..Default::default()};
        let other=Device{ble_id:Some("id-two".into()),..b.clone()};
        d.devices=vec![b,other.clone()];
        assert!(requests.try_recv().is_err());assert!(d.enrollment_ble.is_none());
        d.connect_paired_ble(other);
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(_,Target::PairedBle(x,_)) if x.ble_id.as_deref()==Some("id-two")));
    }

    #[cfg(unix)]
    #[test]
    fn stale_empty_registry_refuses_paired_ble_before_backend_open(){
        let backend=TestBackend::new("paired.sh");let helper=TestBackend::new("stale.sh");
        let (tx,requests)=mpsc::channel();let (events,rx)=event_channel();
        let epoch=Arc::new(AtomicU64::new(1));let other=Arc::clone(&epoch);
        let path=backend.path.clone();
        let child=thread::spawn(move||worker(path,requests,events,other,Arc::new(AtomicU64::new(0)),egui::Context::default()));
        let d=Device{name:"fixture_2".into(),transport:"ble".into(),paired:Some(true),ble_id:Some("os-id".into()),..Default::default()};
        tx.send(Request::Connect(1,Target::PairedBle(d,helper.path.clone()))).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::InvalidStatus(1,e) if e.contains("already configured or in use")));
        tx.send(Request::Shutdown).unwrap();child.join().unwrap();
    }

    #[test]
    fn autoscan_reorders_exact_selection_but_does_not_rebind_or_grant(){
        use discovery_refresh::{Scan,Transport};
        let (mut d,requests)=test_viewer();d.socket=None;d.helper=Some("/tmp/fixture-helper".into());
        let a=temporary_usb_fixture();let mut b=a.clone();b.usb_serial=Some("rynk:other-sam".into());
        d.devices=vec![a.clone(),b.clone()];d.enrollment_usb=Some(0);d.enrollment_confirmed=true;
        d.serial_lease_review=Some(SerialLeaseReview{product:a.name.clone(),serial:a.usb_serial.clone().unwrap(),state:"stale".into(),reason:"fixture".into(),token:Some("1:2:3".into()),archive:None});
        let scan=|generation,devices|Scan{generation,transport:Transport::Usb,result:Ok(devices)};
        d.apply_auto_discovery(scan(0,vec![b.clone()])); // stale generation
        assert_eq!(d.enrollment_usb,Some(0));
        d.apply_auto_discovery(scan(d.generation,vec![b.clone(),a.clone()]));
        assert_eq!(d.enrollment_usb,Some(1));assert!(d.enrollment_confirmed);assert!(d.serial_lease_review.is_some());
        d.apply_auto_discovery(scan(d.generation,vec![b]));
        assert_eq!(d.enrollment_usb,None);assert!(!d.enrollment_confirmed);assert!(d.serial_lease_review.is_none());
        assert!(requests.try_recv().is_err());
    }
    #[test]
    fn discovery_selection_invalidation_clears_pending_edit_readiness(){
        let (mut d,requests)=test_viewer();
        let a=temporary_usb_fixture();
        d.pending_usb_edit=UsbChoice::device(&a);
        d.enrollment_confirmed=true;
        d.invalidate_discovery_selection();
        assert!(!d.enrollment_confirmed);
        assert!(d.pending_usb_edit.is_none());
        assert!(requests.try_recv().is_err());
    }
    #[test]
    fn autoscan_confirmed_unplug_clears_read_only_session_but_not_shared_owner(){
        use discovery_refresh::{Scan,Transport};
        let (mut d,requests)=test_viewer();d.socket=None;d.helper=Some("/tmp/fixture-helper".into());
        let a=temporary_usb_fixture();d.devices=vec![a.clone()];d.selected=Some(a.clone());d.ephemeral_usb=true;
        d.ephemeral_serial=a.usb_serial.clone();d.layout=Some(LayoutReply::default());d.selected_key=Some((0,0,0));
        d.status=Some(Status{connected:true,device:Some(a.name.clone()),transport:Some("usb".into()),direct_serial:a.usb_serial.clone(),..Status::default()});
        d.apply_auto_discovery(Scan{generation:d.generation,transport:Transport::Usb,result:Err("enumeration error".into())});
        assert!(d.selected.is_some());assert!(d.layout.is_some());assert!(requests.try_recv().is_err());
        d.apply_auto_discovery(Scan{generation:d.generation,transport:Transport::Usb,result:Ok(vec![])});
        assert!(d.selected.is_none()&&d.layout.is_none()&&d.selected_key.is_none()&&d.status.is_none());
        assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
        let (mut owned,requests)=test_viewer();owned.helper=Some("/tmp/fixture-helper".into());
        owned.status=Some(Status{connected:true,device:Some("shortblock".into()),transport:Some("ble".into()),..Status::default()});
        owned.apply_auto_discovery(Scan{generation:owned.generation,transport:Transport::Usb,result:Ok(vec![])});
        assert!(owned.socket.is_some()&&owned.status.as_ref().is_some_and(|s|s.connected));assert!(requests.try_recv().is_err());
    }
    fn replug_reader_fixture()->(Desktop,Receiver<Request>,Device){
        let (mut d,requests)=test_viewer();d.socket=None;d.helper=Some("/tmp/fixture-helper".into());
        d.registry=Some(OwnerRegistry{service_available:true,..Default::default()});
        d.owner_state=Some(OwnerState{service_available:true,..Default::default()});
        let a=temporary_usb_fixture();d.devices=vec![a.clone()];d.selected=Some(a.clone());
        d.ephemeral_usb=true;d.ephemeral_serial=a.usb_serial.clone();
        d.layout=Some(LayoutReply::default());d.status=Some(Status{connected:true,device:Some(a.name.clone()),transport:Some("usb".into()),direct_serial:a.usb_serial.clone(),..Status::default()});
        (d,requests,a)
    }
    #[test]
    fn detected_rows_keep_stable_visual_identity_order_across_transport_refresh(){
        use discovery_refresh::{Scan,Transport};
        let (mut d,_requests,a)=replug_reader_fixture();
        let mut b=a.clone();b.name="other-sam".into();b.usb_serial=Some("rynk:another-sam".into());
        let ble=Device{name:"tmk-sam".into(),transport:"ble".into(),ble_id:Some("fixture-paired-os-id".into()),paired:Some(true),..Default::default()};
        d.devices=vec![a.clone(),ble.clone(),b.clone()];
        let order=|d:&Desktop|d.detected_board_rows().into_iter().map(|(i,device,live)|{
            if let Some(i)=i{assert_eq!(d.devices[i],device);}
            (device,live)
        }).collect::<Vec<_>>();
        let before=order(&d);
        let g=d.generation;
        d.apply_auto_discovery(Scan{generation:g,transport:Transport::Usb,result:Ok(vec![b.clone(),a.clone()])});
        assert_eq!(order(&d),before);
        d.apply_auto_discovery(Scan{generation:g,transport:Transport::Ble,result:Ok(vec![ble.clone()])});
        assert_eq!(order(&d),before);
        assert_eq!(d.selected.as_ref(),Some(&a));
        assert_eq!(d.ephemeral_serial,a.usb_serial);
        assert_eq!(before.iter().filter(|(_,live)|*live).count(),1);
    }
    #[test]
    fn replug_requires_confirmed_absence_then_unique_exact_usb_and_read_only_target(){
        use discovery_refresh::{Scan,Transport};
        let (mut d,requests,a)=replug_reader_fixture();
        assert!(d.wait_for_usb_replug(false));assert!(matches!(requests.try_recv(),Ok(Request::Stop)));
        assert!(d.layout.is_none()&&d.status.is_none());
        let g=d.generation;
        let scan=|generation,devices|Scan{generation,transport:Transport::Usb,result:Ok(devices)};
        d.apply_auto_discovery(scan(g,vec![a.clone()])); // still present, not a replug
        assert!(requests.try_recv().is_err());assert!(!d.usb_replug.as_ref().unwrap().seen_absent);
        d.apply_auto_discovery(scan(g-1,vec![])); // stale result cannot arm reconnect
        assert!(!d.usb_replug.as_ref().unwrap().seen_absent);
        d.apply_auto_discovery(scan(g,vec![]));assert!(d.usb_replug.as_ref().unwrap().seen_absent);
        let mut other=a.clone();other.usb_serial=Some("rynk:other-sam".into());
        d.apply_auto_discovery(scan(g,vec![other]));assert!(requests.try_recv().is_err());
        d.apply_auto_discovery(scan(g,vec![a.clone()]));
        assert!(matches!(requests.try_recv(),Ok(Request::Connect(_,Target::SelectedUsb(ref exact,_))) if exact==&a));
        assert!(d.ephemeral_usb&&d.usb_replug.is_none()&&d.usb_reconnecting);
        #[cfg(target_os="linux")]assert!(d.remember_intent.is_none());
        assert!(d.ephemeral_edit.is_none()&&d.layout.is_none());
        assert!(requests.try_recv().is_err());
    }
    #[cfg(target_os="linux")]
    #[test]
    fn remembered_intent_is_consumed_once_and_forget_cancels_pending_creation(){
        let (mut d,_requests,a)=replug_reader_fixture();
        d.remember_intent=Some(d.generation);
        let status=Status{connected:true,device:Some(a.name.clone()),transport:Some("usb".into()),direct_serial:a.usb_serial.clone(),..Status::default()};
        d.remember_verified_open(&status);assert!(d.remember_intent.is_none());
        d.remember_verified_open(&status);assert!(d.remember_intent.is_none());
        d.remember_intent=Some(d.generation);
        let id=remembered_boards::Identity::usb(&a.name,a.usb_serial.as_deref().unwrap()).unwrap();
        d.forget_local_board(id);assert!(d.remember_intent.is_none());
        d.remember_verified_open(&status);assert!(d.remember_intent.is_none());
    }
    #[test]
    fn replug_ambiguous_or_cancelled_never_opens_even_same_name(){
        use discovery_refresh::{Scan,Transport};
        let (mut d,requests,a)=replug_reader_fixture();
        assert!(d.wait_for_usb_replug(true));let _=requests.try_recv();
        let mut conflict=a.clone();conflict.name="different-product".into();
        let g=d.generation;
        d.apply_auto_discovery(Scan{generation:g,transport:Transport::Usb,result:Ok(vec![a.clone(),conflict])});
        assert!(d.usb_replug.is_none()&&requests.try_recv().is_err());
        d.apply_auto_discovery(Scan{generation:g,transport:Transport::Usb,result:Ok(vec![a.clone()])});
        assert!(requests.try_recv().is_err());
        let (mut d,requests,a)=replug_reader_fixture();assert!(d.wait_for_usb_replug(true));let _=requests.try_recv();
        d.cancel_usb_replug();d.apply_auto_discovery(Scan{generation:d.generation,transport:Transport::Usb,result:Ok(vec![a])});
        assert!(requests.try_recv().is_err());
    }
    #[test]
    fn autoscan_ignores_results_during_active_operation_and_sidebar_keeps_distinct_serials(){
        use discovery_refresh::{Scan,Transport};
        let (mut d,requests)=test_viewer();d.socket=None;d.helper=Some("/tmp/fixture-helper".into());d.registry=Some(two_board_registry());
        let a=temporary_usb_fixture();
        let saved=Device{name:"shortblock".into(),transport:"usb".into(),usb_serial:Some("rynk:one".into()),..Device::default()};
        let distinct=Device{usb_serial:Some("rynk:new".into()),..saved.clone()};
        d.devices=vec![saved,distinct.clone(),a.clone()];
        let rows=d.detected_board_rows();assert_eq!(rows.len(),2);assert!(rows.iter().any(|(_,x,_)|x==&distinct));
        d.selected=Some(a.clone());d.status=Some(Status{connected:true,device:Some(a.name.clone()),transport:Some("usb".into()),..Status::default()});
        assert!(d.detected_board_rows().iter().any(|(_,x,live)|x==&a&&*live));
        d.busy=true;d.apply_auto_discovery(Scan{generation:d.generation,transport:Transport::Usb,result:Ok(vec![])});
        assert_eq!(d.devices.len(),3);assert!(requests.try_recv().is_err());
        d.busy=false;d.devices.clear();
        assert!(d.detected_board_rows().iter().any(|(i,x,live)|i.is_none()&&x==&a&&*live));
    }
    fn temporary_usb_fixture()->Device{
        Device{name:"tmk-sam".into(),transport:"usb".into(),usb_serial:Some("rynk:sam-fixture".into()),..Default::default()}
    }
    fn other_enrolled_owner(serial:&str)->OwnerState{
        OwnerState{configured:true,profile_id:Some("board-aaaaaaaaaaaa".into()),device:Some("shortblock".into()),owner_identity:Some(serial.into()),service_available:true,active:true,enabled:true,socket:Some("/tmp/tmk-rmk/board-aaaaaaaaaaaa.sock".into()),..Default::default()}
    }
    fn live_managed_usb_switch_fixture()->(Desktop,Receiver<Request>,Device){
        let (mut d,requests)=test_viewer();
        let old=other_enrolled_owner("rynk:old");
        let p=ProfileIdentity::from_state(&old).unwrap();
        d.socket=Some(p.socket.clone());d.helper=Some("/fixture/helper".into());d.monitoring=true;
        d.selected_profile=Some(p.id.clone());d.expected_profile=Some(p);d.owner_state=Some(old.clone());
        d.registry=Some(OwnerRegistry{profiles:vec![old],service_available:true,..Default::default()});
        d.selected=Some(Device{name:"shortblock".into(),transport:"ble".into(),..Default::default()});
        d.status=Some(Status{connected:true,device:Some("shortblock".into()),transport:Some("ble".into()),owner_identity:Some("rynk:old".into()),session_generation:Some(1),..Default::default()});
        d.layout=Some(LayoutReply::default());d.selected_key=Some((0,0,0));
        let usb=temporary_usb_fixture();d.devices=vec![usb.clone()];
        d.auto_discovery.set_error(discovery_refresh::Transport::Usb,false);
        (d,requests,usb)
    }
    #[test]
    fn active_managed_ble_view_switches_exact_usb_read_only_without_owner_action(){
        let (mut d,requests,usb)=live_managed_usb_switch_fixture();
        assert!(d.can_switch_usb_read_only(&usb));
        let generation=d.generation;
        d.switch_usb_read_only(usb.clone());
        assert_eq!(d.generation,generation+1);
        assert!(d.socket.is_none()&&d.selected_profile.is_none()&&d.expected_profile.is_none()&&d.layout.is_none()&&d.status.is_none()&&d.selected_key.is_none());
        assert!(d.ephemeral_usb&&!d.ephemeral_ble&&d.ephemeral_edit.is_none()&&d.pending_enrollment.is_none());
        assert_eq!(d.ephemeral_serial,usb.usb_serial);
        assert_eq!(d.selected.as_ref(),Some(&usb));
        assert!(d.registry.as_ref().unwrap().profiles[0].active);
        assert!(matches!(requests.try_recv(),Ok(Request::Connect(_,Target::SelectedUsb(ref selected,_))) if selected==&usb));
        assert!(requests.try_recv().is_err());
    }
    #[test]
    fn switch_refuses_ambiguous_unknown_or_enrolled_serial_and_inflight_read(){
        let (mut d,requests,usb)=live_managed_usb_switch_fixture();
        d.auto_discovery.set_error(discovery_refresh::Transport::Usb,true);
        assert!(!d.can_switch_usb_read_only(&usb));
        d.auto_discovery.set_error(discovery_refresh::Transport::Usb,false);
        d.devices.push(usb.clone());assert!(!d.can_switch_usb_read_only(&usb));d.devices.pop();
        d.owner_other_pending=1;assert!(!d.can_switch_usb_read_only(&usb));d.owner_other_pending=0;
        d.registry.as_mut().unwrap().profiles[0].owner_identity=usb.usb_serial.clone();
        assert!(!d.can_switch_usb_read_only(&usb));
        d.switch_usb_read_only(usb);
        assert!(d.status.as_ref().is_some_and(|s|s.connected)&&d.socket.is_some());
        assert!(requests.try_recv().is_err());
    }
    #[cfg(target_os="linux")]
    #[test]
    fn switch_does_not_clear_uncertain_edit_or_temporary_reader_fence(){
        let (mut d,requests,usb)=live_managed_usb_switch_fixture();
        d.direct_edit_uncertain=true;assert!(!d.can_switch_usb_read_only(&usb));d.switch_usb_read_only(usb.clone());
        d.direct_edit_uncertain=false;d.ephemeral_reader=Some(("shortblock".into(),"rynk:old".into()));
        assert!(!d.can_switch_usb_read_only(&usb));d.switch_usb_read_only(usb);
        assert!(requests.try_recv().is_err()&&d.ephemeral_reader.is_some());
    }
    #[test]
    fn battery_only_shows_actual_connected_firmware_values(){
        assert!(battery_badge(None).is_none());
        let mut status=Status{connected:true,..Default::default()};
        assert!(battery_badge(Some(&status)).is_none());
        status.battery_percent=Some(101);assert!(battery_badge(Some(&status)).is_none());
        status.battery_percent=Some(0);assert_eq!(battery_badge(Some(&status)).as_deref(),Some("0%"));
        status.battery_percent=Some(42);status.charge_state=Some("charging".into());
        assert_eq!(battery_badge(Some(&status)).as_deref(),Some("42% · charging"));
        status.connected=false;assert!(battery_badge(Some(&status)).is_none());
    }
    #[test]
    fn detected_rows_collapse_only_managed_synthetic_and_exact_enrolled_ble_alias(){
        let (mut d,_requests,usb)=live_managed_usb_switch_fixture();
        d.registry.as_mut().unwrap().profiles[0].enrolled_ble_id=Some(r#""exact-peer""#.into());
        let ble=Device{name:"shortblock_2".into(),transport:"ble".into(),ble_id:Some(r#""exact-peer""#.into()),paired:Some(true),..Default::default()};
        let other=Device{ble_id:Some(r#""different-peer""#.into()),..ble.clone()};
        d.devices=vec![usb.clone(),ble.clone(),other.clone()];
        let rows=d.detected_board_rows();
        assert_eq!(d.managed_link_summary(&d.registry.as_ref().unwrap().profiles[0]),vec!["Bluetooth paired"]);
        d.devices[1].paired=Some(false);assert!(d.managed_link_summary(&d.registry.as_ref().unwrap().profiles[0]).is_empty());d.devices[1].paired=Some(true);
        assert_eq!(rows.len(),2);assert!(rows.iter().any(|(_,x,_)|x==&usb)&&rows.iter().any(|(_,x,_)|x==&other));
        assert!(!rows.iter().any(|(_,x,_)|x==&ble||x.name=="shortblock"));
        d.devices.push(Device{name:"unrelated".into(),..ble.clone()});
        assert!(d.detected_board_rows().iter().any(|(_,x,_)|x==&ble));
        d.devices.pop();d.registry.as_mut().unwrap().profiles[0].enrolled_ble_id=None;
        assert!(d.detected_board_rows().iter().any(|(_,x,_)|x==&ble));
    }
    #[test]
    fn onboard_usb_inspection_is_explicit_non_enrolling_and_pinned_with_other_owners(){
        let (mut d,requests)=test_viewer();d.socket=None;d.monitoring=false;d.helper=Some("/tmp/tmk-rmk-owner".into());d.adding_board=true;
        d.registry=Some(OwnerRegistry{service_available:true,profiles:vec![other_enrolled_owner("rynk:other")],..Default::default()});
        d.owner_state=Some(OwnerState{service_available:true,..Default::default()});
        let u=temporary_usb_fixture();d.devices=vec![u.clone()];
        assert!(d.can_inspect_usb(&u));assert!(requests.try_recv().is_err());
        d.inspect_usb(u.clone());assert!(d.ephemeral_usb);assert!(!d.ephemeral_ble);assert!(d.pending_enrollment.is_none());
        assert_eq!(d.ephemeral_serial.as_deref(),Some("rynk:sam-fixture"));
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(_,Target::SelectedUsb(ref b,_)) if b==&u));
        assert!(!d.accept_direct_identity(Some("TMK-SAM"),Some("usb")));
        d.enroll_selected();assert!(requests.try_recv().is_err());
        d.disconnect();let _=requests.try_recv();assert!(!d.ephemeral_usb);
        d.devices.push(u.clone());assert!(!d.can_inspect_usb(&u));d.devices.pop();
        d.registry.as_mut().unwrap().profiles[0].owner_identity=u.usb_serial.clone();assert!(!d.can_inspect_usb(&u));
    }
    #[cfg(target_os="linux")]
    #[test]
    fn temporary_guarded_edit_requires_live_selected_usb_identity_and_clears_session(){
        let (mut d,_)=test_viewer();d.socket=None;d.helper=Some("/fixture/helper".into());d.ephemeral_usb=true;
        d.selected=Some(temporary_usb_fixture());d.ephemeral_serial=Some("rynk:sam-fixture".into());
        d.status=Some(serde_json::from_value(serde_json::json!({"connected":true,"device":"tmk-sam","transport":"usb","direct_serial":"rynk:sam-fixture"})).unwrap());
        d.layout=Some(serde_json::from_value(serde_json::json!({"connected":true,"device":"tmk-sam","transport":"usb","direct_serial":"rynk:sam-fixture"})).unwrap());
        assert!(d.can_start_guarded_usb());assert_eq!(d.edit_access(None),edit_access::Access::ReadOnly);
        d.status.as_mut().unwrap().direct_serial=Some("rynk:wrong".into());assert!(!d.can_start_guarded_usb());
        d.ephemeral_usb=false;d.ephemeral_edit=Some(("tmk-sam".into(),"rynk:sam-fixture".into()));d.socket=Some("/tmp/test.sock".into());
        let (mut state,_)=test_viewer();state.socket=d.socket.clone();state.ephemeral_edit=d.ephemeral_edit.clone();
        state.apply_shared_status(serde_json::from_value(serde_json::json!({"connected":true,"device":"tmk-sam","transport":"usb","owner_identity":"rynk:wrong","guarded_single_hid_enabled":true})).unwrap());
        assert!(state.socket.is_none());assert!(state.ephemeral_edit.is_none());
        d.reset_session();assert!(d.socket.is_none());assert!(d.ephemeral_edit.is_none());
    }
    #[cfg(unix)]
    #[test]
    fn guarded_usb_worker_uses_exact_owner_and_closes_parent_pipe_without_service_mutation(){
        for (backend_name,serial_matches) in [("temp-edit.sh",true),("temp-edit-mismatch.sh",false)]{
            let backend=TestBackend::new(backend_name);let helper=TestBackend::new("selected-usb.sh");
            let socket=backend.dir.join("temporary.sock");
            let(tx,requests)=mpsc::channel();let(events,rx)=event_channel();
            let epoch=Arc::new(AtomicU64::new(1));let e=Arc::clone(&epoch);let path=backend.path.clone();
            let worker_thread=thread::spawn(move||worker(path,requests,events,e,Arc::new(AtomicU64::new(0)),egui::Context::default()));
            tx.send(Request::Connect(1,Target::GuardedUsb(temporary_usb_fixture(),helper.path.clone(),socket.clone()))).unwrap();
            let event=rx.recv_timeout(Duration::from_secs(5)).unwrap();
            if serial_matches{assert!(matches!(event,Event::Status(1,s) if s.owner_identity.as_deref()==Some("rynk:sam-fixture")));}
            else{assert!(matches!(event,Event::InvalidStatus(1,e) if e.contains("identity mismatch")));}
            epoch.store(2,Ordering::Release);tx.send(Request::Shutdown).unwrap();worker_thread.join().unwrap();
            let deadline=Instant::now()+Duration::from_secs(3);
            while socket.exists()&&Instant::now()<deadline{thread::sleep(Duration::from_millis(20));}
            assert!(!socket.exists());assert!(backend.path.with_extension("sh.closed").exists());
            let log=std::fs::read_to_string(backend.path.with_extension("sh.log")).unwrap();
            assert!(log.contains("--allow-key-edits --exact-device --transport usb --device tmk-sam --bound-edit-serial rynk:sam-fixture --temporary-bound-edit"));
            assert_eq!(log.contains("--watch"),serial_matches);
            assert!(!log.contains("--stop"));assert!(!log.contains("enroll"));
        }
    }
    #[test]
    fn selected_serial_recovery_requires_explicit_review_same_device_and_token(){
        let (mut d,requests)=test_viewer();d.socket=None;d.monitoring=false;d.helper=Some("/fixture/helper".into());d.adding_board=true;
        d.registry=Some(OwnerRegistry{service_available:true,profiles:vec![other_enrolled_owner("rynk:other")],..Default::default()});
        let selected=temporary_usb_fixture();d.devices=vec![selected.clone()];d.enrollment_usb=Some(0);
        d.archive_selected_lease();assert!(requests.try_recv().is_err());
        d.inspect_selected_lease();assert!(matches!(requests.try_recv().unwrap(),Request::Owner(_,_,OwnerAction::InspectSerialLease{product,serial}) if product=="tmk-sam"&&serial=="rynk:sam-fixture"));
        d.apply_serial_lease(Ok(SerialLeaseReview{product:"tmk-sam".into(),serial:"rynk:other".into(),state:"stale".into(),reason:"fixture".into(),token:Some("1:2:3".into()),archive:None}));
        assert!(d.serial_lease_review.is_none());d.archive_selected_lease();assert!(requests.try_recv().is_err());
        d.apply_serial_lease(Ok(SerialLeaseReview{product:"tmk-sam".into(),serial:"rynk:sam-fixture".into(),state:"stale".into(),reason:"fixture".into(),token:Some("1:2:3".into()),archive:None}));
        d.archive_selected_lease();assert!(matches!(requests.try_recv().unwrap(),Request::Owner(_,_,OwnerAction::ArchiveSerialLease{product,serial,token}) if product=="tmk-sam"&&serial=="rynk:sam-fixture"&&token=="1:2:3"));
        assert!(d.serial_lease_review.is_none());d.busy=false;d.registry.as_mut().unwrap().profiles[0].owner_identity=selected.usb_serial.clone();
        assert!(d.selected_lease_device().is_none());
    }
    #[cfg(unix)]
    #[test]
    fn selected_usb_worker_uses_exact_descriptor_serial_and_does_not_stop_other_owners(){
        let backend=TestBackend::new("selected-usb.sh");
        let(tx,requests)=mpsc::channel();let(events,rx)=event_channel();
        let epoch=Arc::new(AtomicU64::new(1));let other=Arc::clone(&epoch);let path=backend.path.clone();
        let child=thread::spawn(move||worker(path,requests,events,other,Arc::new(AtomicU64::new(0)),egui::Context::default()));
        tx.send(Request::Connect(1,Target::SelectedUsb(temporary_usb_fixture(),backend.path.clone()))).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Layout(1,Ok(r)) if r.direct_serial.as_deref()==Some("rynk:sam-fixture")));
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Status(1,s) if s.direct_serial.as_deref()==Some("rynk:sam-fixture")));
        epoch.store(2,Ordering::Release);tx.send(Request::Shutdown).unwrap();child.join().unwrap();
        let log=std::fs::read_to_string(backend.path.with_extension("sh.log")).unwrap();
        assert_eq!(log.lines().collect::<Vec<_>>(),["--transport usb --device tmk-sam --exact-device --selected-usb-serial rynk:sam-fixture --layout","--transport usb --device tmk-sam --exact-device --selected-usb-serial rynk:sam-fixture --watch"]);
    }
    #[cfg(unix)]
    #[test]
    fn selected_usb_worker_rejects_owned_serial_or_wrong_layout_before_watch(){
        for (backend_name,helper_name,expect) in [("selected-usb.sh","usb-owned.sh","already enrolled"),("usb-mismatch.sh","usb-mismatch.sh","USB identity changed")]{
            let backend=TestBackend::new(backend_name);let helper=TestBackend::new(helper_name);
            let(tx,requests)=mpsc::channel();let(events,rx)=event_channel();
            let epoch=Arc::new(AtomicU64::new(1));let other=Arc::clone(&epoch);let path=backend.path.clone();
            let child=thread::spawn(move||worker(path,requests,events,other,Arc::new(AtomicU64::new(0)),egui::Context::default()));
            tx.send(Request::Connect(1,Target::SelectedUsb(temporary_usb_fixture(),helper.path.clone()))).unwrap();
            assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::InvalidStatus(1,e) if e.contains(expect)));
            tx.send(Request::Shutdown).unwrap();child.join().unwrap();
            if helper_name=="usb-owned.sh"{assert!(!backend.path.with_extension("sh.log").exists());}
            else{let log=std::fs::read_to_string(backend.path.with_extension("sh.log")).unwrap();assert_eq!(log.lines().count(),1);assert!(log.ends_with("--layout\n"));assert!(!log.contains("--watch"));}
        }
    }

    fn readiness_review(choice:&UsbChoice,state:&str)->SerialLeaseReview{
        SerialLeaseReview{product:choice.product.clone(),serial:choice.serial.clone(),state:state.into(),reason:"fixture".into(),token:None,archive:None}
    }
    #[test]
    fn stale_recover_and_open_requires_fresh_exact_token_and_verified_archive(){
        let (mut d,requests,usb)=live_managed_usb_switch_fixture();
        d.add_board();assert!(matches!(requests.try_recv(),Ok(Request::Stop)));assert!(matches!(requests.try_recv(),Ok(Request::Discover(_))));d.busy=false;
        d.enrollment_usb=Some(0);d.devices=vec![usb.clone()];
        let choice=UsbChoice::device(&usb).unwrap();let now=Instant::now();
        let mut review=readiness_review(&choice,"stale");review.token=Some("1:2:3".into());
        d.usb_readiness.stale_review=Some((choice.clone(),d.generation,now,review));
        assert_eq!(d.recovery_usb_token(now).as_deref(),Some("1:2:3"));
        assert!(d.recovery_usb_token(now+Duration::from_secs(13)).is_none());
        d.recover_and_open_usb(now);
        assert!(matches!(requests.try_recv(),Ok(Request::Owner(_,_,OwnerAction::ArchiveSerialLease{product,serial,token})) if product==choice.product&&serial==choice.serial&&token=="1:2:3"));
        assert!(requests.try_recv().is_err()&&d.busy);
        let mut archived=readiness_review(&choice,"archived");archived.archive=Some("/fixture/backup".into());
        d.apply_serial_lease(Ok(archived));
        assert!(matches!(requests.try_recv(),Ok(Request::Connect(_,Target::SelectedUsb(ref selected,_))) if selected==&usb));
        assert!(requests.try_recv().is_err()&&d.ephemeral_usb&&d.pending_usb_edit.is_none());
    }
    #[test]
    fn recovery_never_archives_live_or_opens_blocked_and_mismatching_receipts(){
        for blocked in ["live","blocked","other"]{
            let (mut d,requests,usb)=live_managed_usb_switch_fixture();
            d.add_board();assert!(matches!(requests.try_recv(),Ok(Request::Stop)));assert!(matches!(requests.try_recv(),Ok(Request::Discover(_))));d.busy=false;d.enrollment_usb=Some(0);d.devices=vec![usb.clone()];
            let choice=UsbChoice::device(&usb).unwrap();let now=Instant::now();
            let mut review=readiness_review(&choice,"stale");review.token=Some("1:2:3".into());
            d.usb_readiness.result=Some((choice.clone(),d.generation,now,UsbAvailability::Busy));
            d.recover_and_open_usb(now);assert!(requests.try_recv().is_err());
            d.usb_readiness.stale_review=Some((choice.clone(),d.generation,now,review));
            d.recover_and_open_usb(now);assert!(matches!(requests.try_recv(),Ok(Request::Owner(_,_,OwnerAction::ArchiveSerialLease{..}))));
            let mut response=readiness_review(&choice,blocked);
            if blocked=="other"{response.state="archived".into();response.serial="rynk:other".into();response.archive=Some("/fixture/backup".into());}
            d.apply_serial_lease(Ok(response));assert!(requests.try_recv().is_err()&&!d.ephemeral_usb&&!d.busy);
        }
    }
    #[test]
    fn readiness_labels_are_exact_and_do_not_claim_an_os_interface(){
        let choice=UsbChoice::device(&temporary_usb_fixture()).unwrap();
        for (state,expected) in [("absent",UsbAvailability::Ready),("live",UsbAvailability::Busy),("stale",UsbAvailability::Recovery),("blocked",UsbAvailability::Unknown),("archived",UsbAvailability::Unknown)]{
            assert_eq!(usb_availability(&choice,Ok(readiness_review(&choice,state))),expected);
        }
        let mut wrong=readiness_review(&choice,"absent");wrong.serial="rynk:other".into();
        assert_eq!(usb_availability(&choice,Ok(wrong)),UsbAvailability::Unknown);
        let mut wrong=readiness_review(&choice,"absent");wrong.product="shortblock".into();
        assert_eq!(usb_availability(&choice,Ok(wrong)),UsbAvailability::Unknown);
        assert!(!UsbAvailability::Busy.can_try());assert!(!UsbAvailability::Recovery.can_try());assert!(!UsbAvailability::Checking.can_try());
        assert!(UsbAvailability::Ready.message().contains("USB interface will be checked"));
    }
    #[test]
    fn readiness_cannot_adopt_stale_generation_or_selection(){
        let choice=UsbChoice::device(&temporary_usb_fixture()).unwrap();let now=Instant::now();
        let mut r=UsbReadiness::default();
        let (sender,rx)=mpsc::channel();r.job=Some(UsbReadinessJob{choice:choice.clone(),revision:r.revision,generation:1,rx});
        r.clear();sender.send(Ok(readiness_review(&choice,"absent"))).unwrap();
        let epoch=Arc::new(AtomicU64::new(1));r.tick(Some(choice.clone()),None,&epoch,1,now);
        assert_eq!(r.value(&choice,1,now),UsbAvailability::Checking);assert!(r.job.is_none());
        r.result=Some((choice.clone(),1,now,UsbAvailability::Ready));
        assert_eq!(r.value(&choice,2,now),UsbAvailability::Checking);
        assert_eq!(r.value(&choice,1,now+Duration::from_secs(13)),UsbAvailability::Checking);
    }
    #[cfg(unix)]
    #[test]
    fn passive_availability_checks_only_selected_helper_and_no_device_claim(){
        let fixture=TestBackend::new("usb-readiness.sh");
        let choice=UsbChoice::device(&temporary_usb_fixture()).unwrap();
        let(wake_tx,wake_rx)=mpsc::channel();let wake:UiWake=Arc::new(move|delay|{let _=wake_tx.send(delay);});
        let mut r=UsbReadiness::with_wake(wake);
        let epoch=Arc::new(AtomicU64::new(1));
        r.tick(Some(choice.clone()),Some(&fixture.path),&epoch,1,Instant::now());
        assert_eq!(wake_rx.recv_timeout(Duration::from_secs(3)).unwrap(),Duration::ZERO);
        r.tick(Some(choice.clone()),Some(&fixture.path),&epoch,1,Instant::now());
        assert!(wake_rx.recv_timeout(Duration::from_secs(1)).unwrap()<=Duration::from_secs(12));
        assert_eq!(r.value(&choice,1,Instant::now()),UsbAvailability::Ready);
        let log=std::fs::read_to_string(fixture.path.with_extension("sh.log")).unwrap();
        assert_eq!(log.trim(),"inspect-serial-lease --device tmk-sam --serial rynk:sam-fixture");
    }
    #[cfg(target_os="linux")]
    #[test]
    fn reader_transition_consumes_only_expected_clean_reaped_watch(){
        for success in [true,false]{
            let temp=TestBackend::new("usb-readiness.sh");
            let lease=temp.dir.join("selected-reader-lease");std::fs::write(&lease,"fixture").unwrap();
            let identity=SelectedWatch{generation:7,serial:"rynk:test".into(),lease:lease.clone()};
            let mut c=Command::new("sh");
            c.arg("-c").arg(if success{"cat >/dev/null; rm -f \"$1\"; exit 0"}else{"cat >/dev/null; rm -f \"$1\"; exit 7"})
                .arg("_").arg(&lease).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
            let mut child=Some((7,c.spawn().unwrap()));let mut direct=Some(identity.clone());let mut released=None;
            retire_watch(&mut child,&mut direct,&mut released);assert!(child.is_none()&&direct.is_none()&&path_absent(&lease));
            assert_eq!(released.as_ref().unwrap().clean,success);
            let mut wrong=identity.clone();wrong.generation=6;
            let mut stale=Some(ReleasedWatch{identity:identity.clone(),clean:success});
            assert!(!consume_release_for(&mut stale,Some(wrong)));assert!(stale.is_none());
            assert_eq!(consume_release_for(&mut released,Some(identity.clone())),success);
            assert!(!consume_release_for(&mut released,Some(identity)));
        }
    }
    #[cfg(target_os="linux")]
    #[test]
    fn reader_open_is_explicit_and_never_marks_edit_authority(){
        let (mut d,requests)=test_viewer();let temp=TestBackend::new("usb-readiness.sh");
        let choice=temporary_usb_fixture();let serial=choice.usb_serial.clone().unwrap();
        d.socket=None;d.helper=Some("/fixture/helper".into());d.ephemeral_usb=true;d.ephemeral_serial=Some(serial.clone());d.selected=Some(choice.clone());d.busy=false;
        d.status=Some(serde_json::from_value(serde_json::json!({"connected":true,"device":choice.name,"transport":"usb","direct_serial":serial})).unwrap());
        d.layout=Some(serde_json::from_value(serde_json::json!({"connected":true,"device":choice.name,"transport":"usb","direct_serial":serial})).unwrap());
        let old=d.generation;assert!(d.can_start_behavior_reader());
        d.start_behavior_reader(&temp.dir);assert!(d.reader_opening&&d.direct_owner_readonly&&d.direct_edit_pending.is_some());
        assert!(d.ephemeral_edit.is_none()&&!d.bound_edit_owner()&&!d.reader_live_owner());
        let g=d.generation;
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(n,Target::ReaderUsb(_,_,_,previous)) if n==g&&previous==old));
        assert!(requests.try_recv().is_err()); // no preview/apply/claim of another board
        d.disconnect();assert!(d.direct_edit_pending.is_some()&&!d.reader_opening);
        d.direct_edit_finished(g+1,true);assert!(d.direct_edit_pending.is_some());
        d.direct_edit_finished(g,false);assert!(d.direct_edit_uncertain&&d.direct_owner_readonly);
        assert!(!d.behavior_read_allowed());
    }
    #[cfg(target_os="linux")]
    #[test]
    fn edit_button_requests_exact_readonly_first_and_never_implicitly_switches_board(){
        let (mut d,requests)=test_viewer();d.socket=None;d.monitoring=false;d.helper=Some("/fixture/helper".into());d.adding_board=true;
        d.registry=Some(OwnerRegistry{service_available:true,profiles:vec![other_enrolled_owner("rynk:other")],..Default::default()});
        d.owner_state=Some(OwnerState{service_available:true,..Default::default()});
        let u=temporary_usb_fixture();d.devices=vec![u.clone()];d.enrollment_usb=Some(0);
        d.open_usb_edit(u.clone());assert_eq!(d.pending_usb_edit,UsbChoice::device(&u));
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(_,Target::SelectedUsb(ref b,_)) if b==&u));
        d.advance_usb_edit();assert!(requests.try_recv().is_err());
        d.selected=Some(Device{name:"shortblock".into(),transport:"usb".into(),usb_serial:Some("rynk:other".into()),..Default::default()});
        d.advance_usb_edit();assert!(d.pending_usb_edit.is_none());assert!(requests.try_recv().is_err());
        d.reset_session();assert!(d.pending_usb_edit.is_none());
    }

    #[cfg(target_os="linux")]
    #[test]
    fn take_control_worker_requires_acquisition_receipt_and_fresh_exact_status_before_watch_and_reaps_on_eof(){
        let profile=ProfileIdentity{id:"board-aaaaaaaaaaaa".into(),product:"tmk-sam".into(),serial:"rynk:sam-fixture".into(),socket:"/tmp/tmk-rmk/board-aaaaaaaaaaaa.sock".into()};
        for (helper_name,backend_name,allowed,clean) in [("handoff-helper.sh","handoff-status.sh",true,true),("handoff-helper-mismatch.sh","handoff-status.sh",false,true),("handoff-helper.sh","handoff-status-mismatch.sh",false,true),("handoff-helper-leftover.sh","handoff-status.sh",true,false)]{
            let helper=TestBackend::new(helper_name);let backend=TestBackend::new(backend_name);
            let socket=helper.dir.join("gui-edit-1-1.sock");
            let (tx,requests)=mpsc::channel();let(events,rx)=event_channel();
            let epoch=Arc::new(AtomicU64::new(1));let e=Arc::clone(&epoch);let path=backend.path.clone();
            let worker_thread=thread::spawn(move||worker(path,requests,events,e,Arc::new(AtomicU64::new(0)),egui::Context::default()));
            tx.send(Request::Connect(1,Target::TakeControl(take_control::Choice{profile:profile.clone(),generation:4},"1:2:3:4:5".into(),helper.path.clone(),socket.clone()))).unwrap();
            let event=rx.recv_timeout(Duration::from_secs(5)).unwrap();
            if allowed {
                assert!(matches!(event,Event::TakeControlAcquired(1,s) if s.serial=="rynk:sam-fixture"));
                assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Status(1,s) if s.owner_identity.as_deref()==Some("rynk:sam-fixture")));
                epoch.store(2,Ordering::Release);tx.send(Request::Stop).unwrap();
            }else{assert!(matches!(event,Event::InvalidStatus(1,_)));}
            let deadline=Instant::now()+Duration::from_secs(5);let mut finished=false;
            while Instant::now()<deadline{if let Ok(Event::TakeControlFinished(1,actual))=rx.recv_timeout(Duration::from_millis(150)){assert_eq!(actual,clean);finished=true;break;}}
            assert!(finished);tx.send(Request::Shutdown).unwrap();worker_thread.join().unwrap();
            assert_eq!(!socket.exists(),clean);assert!(helper.path.with_extension("sh.closed").exists());
            let backend_log=std::fs::read_to_string(backend.path.with_extension("sh.log")).unwrap_or_default();
            assert_eq!(backend_log.contains("--watch"),allowed);
            assert!(!backend_log.contains("--allow-key-edits"));assert!(!backend_log.contains("--stop"));assert!(!backend_log.contains("apply"));
        }
    }
    #[cfg(target_os="linux")]
    #[test]
    fn takeover_choice_only_exact_saved_live_usb_generation_and_cleanup_fence(){
        let(mut d,requests)=test_viewer();let owner=other_enrolled_owner("rynk:sam-fixture");
        let mut owner=owner;owner.device=Some("tmk-sam".into());
        let profile=ProfileIdentity::from_state(&owner).unwrap();
        d.helper=Some("/fixture/helper".into());d.owner_state=Some(owner);d.selected_profile=Some(profile.id.clone());d.expected_profile=Some(profile.clone());d.socket=Some(profile.socket.clone());
        d.status=Some(serde_json::from_value(serde_json::json!({"connected":true,"device":"tmk-sam","transport":"usb","owner_identity":"rynk:sam-fixture","session_generation":4})).unwrap());
        assert_eq!(d.take_control_choice().unwrap().generation,4);
        d.start_take_control();assert!(requests.try_recv().is_err()); // No inspection token, no request.
        d.status.as_mut().unwrap().transport=Some("ble".into());assert!(d.take_control_choice().is_none());
        d.takeover_pending=Some((1,profile,"/tmp/tmk-rmk/gui-edit-1-1.sock".into()));d.reset_session();
        assert!(d.takeover_pending.is_some());d.owner_action(OwnerAction::Start);assert!(requests.try_recv().is_err());
        d.take_control_finished(99,true);assert!(d.takeover_pending.is_some());
        d.take_control_finished(1,false);assert!(d.takeover_pending.is_some()&&d.takeover_uncertain);
    }

    #[cfg(target_os="linux")]
    #[test]
    fn behavior_inspection_cannot_start_during_uncertain_edit_teardown(){
        let (mut d,requests,_)=replug_reader_fixture();
        d.direct_edit_uncertain=true;
        assert!(!d.behavior_read_allowed());
        d.read_behavior_panel();
        assert!(requests.try_recv().is_err());
        d.direct_edit_uncertain=false;d.takeover_uncertain=true;
        assert!(!d.behavior_read_allowed());
        d.read_behavior_panel();
        assert!(requests.try_recv().is_err());
    }

    #[cfg(target_os="linux")]
    #[test]
    fn uncertain_takeover_fence_blocks_background_discovery_and_replug(){
        let (mut d,requests,_)=replug_reader_fixture();
        let mut owner=other_enrolled_owner("rynk:sam-fixture");owner.device=Some("tmk-sam".into());
        let profile=ProfileIdentity::from_state(&owner).unwrap();
        d.takeover_pending=Some((d.generation,profile,"/tmp/tmk-rmk/gui-edit-1-1.sock".into()));
        d.takeover_uncertain=true;
        assert!(!d.discovery_quiescent());
        assert!(!d.wait_for_usb_replug(true));
        assert!(requests.try_recv().is_err());
        assert!(d.takeover_pending.is_some()&&d.takeover_uncertain);
    }

    #[cfg(target_os="linux")]
    #[test]
    fn uncertain_takeover_fence_requires_explicit_exact_managed_peer_review_and_absent_edit_socket(){
        let(mut d,_)=test_viewer();let fixture=TestBackend::new("handoff-review.sh");
        let mut owner=other_enrolled_owner("rynk:sam-fixture");owner.device=Some("tmk-sam".into());
        let profile=ProfileIdentity::from_state(&owner).unwrap();let path=fixture.dir.join("gui-edit-1-1.sock");
        d.helper=Some(fixture.path.clone());d.owner_state=Some(owner);d.takeover_pending=Some((1,profile.clone(),path.clone()));d.takeover_uncertain=true;
        d.expected_profile=Some(profile.clone());d.selected_profile=Some(profile.id.clone());d.socket=Some(profile.socket.clone());
        d.status=Some(serde_json::from_value(serde_json::json!({"connected":true,"device":"tmk-sam","transport":"usb","owner_identity":"rynk:sam-fixture","session_generation":7})).unwrap());
        assert!(d.takeover_recheck_choice().is_none());
        d.takeover_recheck=true;std::fs::write(&path,"held").unwrap();assert!(d.takeover_recheck_choice().is_none());
        std::fs::remove_file(&path).unwrap();assert!(d.takeover_recheck_choice().is_some());
        assert!(d.takeover_pending.is_some()); // visual status is insufficient
        let deadline=Instant::now()+Duration::from_secs(3);
        while Instant::now()<deadline&&d.takeover_pending.is_some(){d.tick_take_control(Instant::now());thread::sleep(Duration::from_millis(20));}
        assert!(d.takeover_pending.is_none()&&!d.takeover_uncertain&&!d.takeover_recheck);
        let log=std::fs::read_to_string(fixture.path.with_extension("sh.log")).unwrap();
        assert_eq!(log.trim(),"inspect-take-control --profile board-aaaaaaaaaaaa --expected-device tmk-sam --expected-serial rynk:sam-fixture --expected-socket /tmp/tmk-rmk/board-aaaaaaaaaaaa.sock --expected-generation 7");
    }

    #[cfg(target_os="linux")]
    #[test]
    fn direct_guarded_owner_eof_waits_for_actual_reap_and_absent_socket(){
        for (name,clean,delay) in [("temp-edit-delayed.sh",true,true),("temp-edit-leftover.sh",false,false),("temp-edit-exitfail.sh",false,false)]{
            let backend=TestBackend::new(name);let helper=TestBackend::new("selected-usb.sh");
            let socket=backend.dir.join("gui-edit-1-1.sock");
            let(tx,requests)=mpsc::channel();let(events,rx)=event_channel();
            let epoch=Arc::new(AtomicU64::new(1));let e=Arc::clone(&epoch);let path=backend.path.clone();
            let t=thread::spawn(move||worker(path,requests,events,e,Arc::new(AtomicU64::new(0)),egui::Context::default()));
            tx.send(Request::Connect(1,Target::GuardedUsb(temporary_usb_fixture(),helper.path.clone(),socket.clone()))).unwrap();
            assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Status(1,s) if s.owner_identity.as_deref()==Some("rynk:sam-fixture")));
            epoch.store(2,Ordering::Release);tx.send(Request::Stop).unwrap();
            if delay{
                let deadline=Instant::now()+Duration::from_secs(3);
                while Instant::now()<deadline&&!backend.path.with_extension("sh.waiting").exists(){thread::sleep(Duration::from_millis(20));}
                assert!(backend.path.with_extension("sh.waiting").exists());assert!(socket.exists());
                // Old watcher EOF is permitted, but actual owner completion
                // cannot arrive before the simulated graceful cleanup.
                let deadline=Instant::now()+Duration::from_millis(150);
                while Instant::now()<deadline{if let Ok(event)=rx.recv_timeout(Duration::from_millis(20)){assert!(!matches!(event,Event::DirectEditFinished(..)));}}
                std::fs::write(backend.path.with_extension("sh.release"),"release").unwrap();
            }
            let deadline=Instant::now()+Duration::from_secs(5);let mut finished=false;
            while Instant::now()<deadline{if let Ok(Event::DirectEditFinished(1,actual))=rx.recv_timeout(Duration::from_millis(100)){assert_eq!(actual,clean);finished=true;break;}}
            assert!(finished);tx.send(Request::Shutdown).unwrap();t.join().unwrap();
            assert!(backend.path.with_extension("sh.closed").exists());
            assert_eq!(socket.exists(),name=="temp-edit-leftover.sh");
        }
    }
    #[cfg(target_os="linux")]
    #[test]
    fn direct_uncertain_cleanup_requires_explicit_same_serial_absent_lease_review(){
        let(mut d,requests)=test_viewer();let fixture=TestBackend::new("usb-readiness.sh");let path=fixture.dir.join("gui-edit-1-1.sock");
        let choice=UsbChoice::device(&temporary_usb_fixture()).unwrap();
        d.socket=None;d.monitoring=false;d.helper=Some(fixture.path.clone());
        let old=d.generation;d.direct_edit_pending=Some((old,choice.clone(),path.clone()));
        d.reset_session();assert!(d.direct_edit_pending.is_some());
        d.direct_edit_finished(old+1,true);assert!(d.direct_edit_pending.is_some());
        d.direct_edit_finished(old,false);assert!(d.direct_edit_uncertain);
        d.owner_action(OwnerAction::Start);assert!(requests.try_recv().is_err());
        assert!(!d.discovery_quiescent());assert!(d.direct_edit_recovery_choice().is_none());
        d.recheck_direct_edit();std::fs::write(&path,"held").unwrap();assert!(d.direct_edit_recovery_choice().is_none());
        std::fs::remove_file(&path).unwrap();assert_eq!(d.direct_edit_recovery_choice(),Some(choice));
        let deadline=Instant::now()+Duration::from_secs(3);
        while Instant::now()<deadline&&d.direct_edit_pending.is_some(){d.tick_direct_edit_recovery(Instant::now());thread::sleep(Duration::from_millis(20));}
        assert!(d.direct_edit_pending.is_none()&&!d.direct_edit_uncertain&&!d.direct_edit_recheck);
        let log=std::fs::read_to_string(fixture.path.with_extension("sh.log")).unwrap();
        assert_eq!(log.trim(),"inspect-serial-lease --device tmk-sam --serial rynk:sam-fixture");
        assert!(requests.try_recv().is_err());
    }
    #[cfg(all(target_os="linux",feature="first-flash-beta"))]
    #[test]
    fn stale_edit_completion_cannot_release_direct_owner_teardown_firmware_fence(){
        let(mut d,requests)=test_viewer();d.socket=None;d.monitoring=false;d.helper=Some("/fixture/helper".into());
        assert!(d.firmware_transfer_quiescent(false));
        let old=d.generation;d.direct_edit_pending=Some((old,UsbChoice::device(&temporary_usb_fixture()).unwrap(),"/tmp/tmk-rmk/gui-edit-1-1.sock".into()));
        d.firmware_mutations.submitted();d.reset_session();
        d.route_tx.send(Event::Edit(old,1,Err("Cancelled exchange, backend still closing".into()))).unwrap();assert!(!d.drain());
        assert!(d.firmware_mutations.clear());assert!(!d.firmware_transfer_quiescent(false));
        d.owner_action(OwnerAction::Start);assert!(requests.try_recv().is_err());
        d.direct_edit_finished(old+1,true);assert!(!d.firmware_transfer_quiescent(false));
        d.direct_edit_finished(old,true);assert!(d.firmware_transfer_quiescent(false));
    }

}
