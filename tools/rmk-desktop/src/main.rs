mod analytics;
mod bench;
mod case_reference;
mod maintenance;
#[cfg(target_os="linux")]
mod editor_state;
#[cfg(target_os="linux")]
mod editor_transport;
#[cfg(target_os="linux")]
mod editor_dialog;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Shape, Stroke, Vec2};
use serde::Deserialize;
use std::{
    io::{BufRead, BufReader, Read},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Arc, atomic::{AtomicU64, Ordering}, mpsc::{self, Receiver, Sender}},
    thread,
    time::{Duration, Instant},
};

const BG: Color32 = bench::CASE;
const PANEL: Color32 = bench::PLATE;
const INK: Color32 = bench::INK;
const MUTED: Color32 = bench::DIM;
const ACCENT: Color32 = bench::LIME;
const ERR: Color32 = bench::ERR;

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
    for path in candidates {
        if !path.is_file() { continue; }
        let Ok(output) = Command::new(&path).arg("schema").arg("--json")
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).output() else { continue; };
        if !output.status.success() || output.stdout.len() > 128 * 1024 { continue; }
        let Ok(schema) = serde_json::from_slice::<AgentSchema>(&output.stdout) else { continue; };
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
    service_available:bool,
    active:bool,
    enabled:bool,
    socket:Option<PathBuf>,
    error:Option<String>,
    socket_recovery:Option<SocketRecovery>,
}
#[derive(Clone,Debug,Deserialize)]
struct SocketRecovery{state:String,reason:String,token:Option<String>,archive:Option<String>}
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
#[derive(Deserialize)]
struct Lock {
    locked: bool,
    unlocking: bool,
}
#[derive(Deserialize)]
struct Layout {
    default_variant: usize,
    variants: Vec<Variant>,
}
#[derive(Deserialize)]
struct Variant {
    name: String,
    keys: Vec<Key>,
}
#[derive(Deserialize)]
struct Key {
    row: usize,
    col: usize,
    rect: Geometry,
    #[serde(default)]
    r: f32,
    rect2: Option<Geometry>,
}
#[derive(Clone, Copy, Deserialize)]
struct Geometry {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
#[derive(Deserialize)]
struct Keymap {
    rows: usize,
    cols: usize,
    layers: usize,
    labels: Vec<String>,
    #[serde(default)]
    actions: Vec<serde_json::Value>,
    #[serde(default)]
    layer_names: Vec<String>,
}
impl Keymap {
    fn index(&self, layer: usize, row: usize, col: usize) -> Option<usize> {
        if layer >= self.layers || row >= self.rows || col >= self.cols { return None; }
        layer.checked_mul(self.rows)?.checked_add(row)?.checked_mul(self.cols)?.checked_add(col)
    }
    fn label(&self, layer: usize, row: usize, col: usize) -> Option<&str> {
        self.labels.get(self.index(layer,row,col)?).map(String::as_str)
    }
    fn action(&self, layer: usize, row: usize, col: usize) -> Option<&serde_json::Value> {
        self.actions.get(self.index(layer,row,col)?)
    }
}

#[derive(Clone)]
enum Target {
    Direct(Device),
    Shared(PathBuf),
    PairedBle(Device,PathBuf),
}
impl Target {
    fn backend_args(&self) -> Result<Vec<&str>, String> {
        match self {
            Self::Direct(d) if d.supported() => Ok(vec!["--transport", d.transport.as_str(), "--device", d.name.as_str(), "--exact-device"]),
            Self::Direct(_) => Err("Unsupported device transport".into()),
            Self::PairedBle(d,_) if d.eligible_ble() => Ok(vec!["--transport","ble","--device",d.name.as_str(),"--exact-device","--paired-ble-id",d.ble_id.as_deref().unwrap_or("")]),
            Self::PairedBle(_,_) => Err("Select a paired Bluetooth identity".into()),
            Self::Shared(path) => Ok(vec!["--socket", path.to_str().ok_or("Shared socket path must be UTF-8")?]),
        }
    }
}
enum Request {
    Discover(u64),
    Connect(u64, Target),
    RefreshShared(u64, u64, PathBuf),
    #[cfg(target_os="linux")]
    Edit(u64,PathBuf,editor_transport::Request),
    Owner(u64,PathBuf,OwnerAction),
    Stop,
    Shutdown,
}
enum Event {
    Devices(u64, Result<Discovery, String>),
    Layout(u64, Result<LayoutReply, String>),
    SharedLayout(u64, u64, Result<LayoutReply, String>),
    #[cfg(target_os="linux")]
    Edit(u64,u64,Result<editor_state::BoundReply,String>),
    Owner(u64,Result<OwnerState,String>),
    Registry(u64,Result<OwnerRegistry,String>),
    Status(u64, Status),
    InvalidStatus(u64,String),
    Error(u64, String),
    Ended(u64),
    Route(u64,Result<serde_json::Value,String>),
}

// A single serial worker owns all backend process lifetimes. No second USB
// claimant exists: layout process is reaped before the watch child starts.
fn capture(backend: &PathBuf, args: &[&str], timeout: Duration, epoch: &AtomicU64, generation: u64) -> Result<String, String> {
    capture_guarded(backend,args,timeout,epoch,generation,None)
}
fn capture_guarded(backend:&PathBuf,args:&[&str],timeout:Duration,epoch:&AtomicU64,generation:u64,refresh:Option<(&AtomicU64,u64)>)->Result<String,String>{
    let current=||epoch.load(Ordering::Acquire)==generation && refresh.is_none_or(|(latest,id)|latest.load(Ordering::Acquire)==id);
    if !current(){return Err("Request cancelled".into())}
    let ephemeral=args.contains(&"--paired-ble-id");
    let mut child = Command::new(backend).args(args)
        .stdin(if ephemeral{Stdio::piped()}else{Stdio::null()}).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| format!("Cannot start rmk-status: {e}"))?;
    let stdout = child.stdout.take().ok_or("Missing backend stdout")?;
    let stderr = child.stderr.take().ok_or("Missing backend stderr")?;
    let read = |mut r: Box<dyn Read + Send>| -> std::io::Result<Vec<u8>> {
        let mut b = Vec::new();
        r.read_to_end(&mut b)?;
        Ok(b)
    };
    let out = thread::spawn(move || read(Box::new(stdout)));
    let err = thread::spawn(move || read(Box::new(stderr)));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < timeout && current() => thread::sleep(Duration::from_millis(30)),
            Ok(None) => { finish_child(&mut child); break None; }
            Err(e) => { finish_child(&mut child); return Err(e.to_string()); }
        }
    };
    let bytes = out.join().map_err(|_| "Backend reader failed")?.map_err(|e| e.to_string())?;
    let errors = err.join().map_err(|_| "Backend reader failed")?.map_err(|e| e.to_string())?;
    let Some(status) = status else { return Err(if !current() { "Request cancelled".into() } else { "rmk-status request timed out".into() }); };
    if !status.success() {
        return Err(format!("rmk-status {status}: {}", String::from_utf8_lossy(&errors).trim()));
    }
    String::from_utf8(bytes).map_err(|e| format!("Backend output is not UTF-8: {e}"))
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
fn verify_empty_owner(helper:&PathBuf,epoch:&AtomicU64,generation:u64)->Result<(),String>{
    let registry:OwnerRegistry=serde_json::from_str(&capture(helper,&["list"],Duration::from_secs(15),epoch,generation)?).map_err(|e|e.to_string())?;
    let owner:OwnerState=serde_json::from_str(&capture(helper,&["status"],Duration::from_secs(15),epoch,generation)?).map_err(|e|e.to_string())?;
    if let Some(e)=registry.error.as_ref().or(owner.error.as_ref()){return Err(format!("Cannot verify local owners: {e}. Refresh boards."))}
    if !registry.service_available||!owner.service_available{return Err("Cannot verify the local owner service. Check setup and refresh boards.".into())}
    if !registry.profiles.is_empty()||owner.configured||owner.active{return Err("A keyboard owner is already configured or in use. Refresh boards and select its owner.".into())}
    Ok(())
}
fn worker(backend: PathBuf, requests: Receiver<Request>, events: Sender<Event>, epoch: Arc<AtomicU64>,latest_refresh:Arc<AtomicU64>,ctx:egui::Context) {
    let mut child = None;
    loop {
        match requests.recv_timeout(Duration::from_millis(150)) {
            Ok(Request::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                stop(&mut child);
                break;
            }
            Ok(Request::Stop) => stop(&mut child),
            Ok(Request::Discover(generation)) => {
                if epoch.load(Ordering::Acquire) != generation { continue; }
                stop(&mut child);
                let r = capture(&backend, &["--list"], Duration::from_secs(20), &epoch, generation)
                    .and_then(|s| serde_json::from_str::<Discovery>(&s).map_err(|e| e.to_string()));
                let _ = events.send(Event::Devices(generation, r));
            }
            Ok(Request::Owner(generation,helper,action))=>{
                if epoch.load(Ordering::Acquire)!=generation{continue}
                // Explicit GUI selection invokes the local helper as argv;
                // no shell and no direct Rynk transport claim.
                let raw=capture(&helper,&action.args(),Duration::from_secs(60),&epoch,generation);
                if matches!(action,OwnerAction::List|OwnerAction::Pin(_)){
                    let result=raw.and_then(|s|serde_json::from_str::<OwnerRegistry>(&s).map_err(|e|format!("Invalid board registry response: {e}")));
                    let _=events.send(Event::Registry(generation,result));
                }else{
                    let result=raw.and_then(|s|serde_json::from_str::<OwnerState>(&s).map_err(|e|format!("Invalid owner helper response: {e}")));
                    let _=events.send(Event::Owner(generation,result));
                }
            }
            #[cfg(target_os="linux")]
            Ok(Request::Edit(generation,path,request))=>{
                if epoch.load(Ordering::Acquire)!=generation {continue}
                let id=request.request_id();
                let result=editor_transport::exchange(&path,&request,||epoch.load(Ordering::Acquire)!=generation);
                let _=events.send(Event::Edit(generation,id,result));
            }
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
                if epoch.load(Ordering::Acquire) != generation { continue; }
                stop(&mut child);
                if let Target::PairedBle(_,helper)=&target {
                    if let Err(e)=verify_empty_owner(helper,&epoch,generation){let _=events.send(Event::InvalidStatus(generation,e));continue}
                }
                let mut shared = match target.backend_args() {
                    Ok(args) => args,
                    Err(e) => { let _ = events.send(Event::Error(generation, e)); continue; }
                };
                // A direct physical session is reaped before watch starts.
                // Shared watch starts first; the GUI requests a layout only
                // after the owner has verified a live session identity.
                let mut paired_identity=None;
                if matches!(&target,Target::Direct(_)|Target::PairedBle(_,_)) {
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
                    let _ = events.send(Event::Layout(generation, layout));
                }
                if let Some((serial,product))=paired_identity.as_ref(){
                    if let Target::PairedBle(_,helper)=&target{if let Err(e)=verify_empty_owner(helper,&epoch,generation){let _=events.send(Event::InvalidStatus(generation,e));continue}}
                    shared.extend(["--expected-serial",serial.as_str(),"--expected-product",product.as_str()]);
                }
                let result = Command::new(&backend).args(shared).arg("--watch")
                    .stdin(if matches!(&target,Target::PairedBle(_, _)){Stdio::piped()}else{Stdio::null()}).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
                match result {
                    Ok(mut c) => {
                        let stdout = c.stdout.take().expect("piped stdout");
                        let stderr = c.stderr.take().expect("piped stderr");
                        let tx = events.clone();
                        let status_ctx=ctx.clone();
                        thread::spawn(move || {
                            for line in BufReader::new(stdout).lines() {
                                match line {
                                    Ok(line) => match serde_json::from_str::<Status>(&line) {
                                        Ok(s) => {
                                            if tx.send(Event::Status(generation, s)).is_err() { break; }
                                            // Wake egui as soon as the owner publishes a new layer/status.
                                            // The regular frame timer remains for local sample accounting.
                                            status_ctx.request_repaint();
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
                            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                                if tx.send(Event::Error(generation, line)).is_err() { break; }
                            }
                        });
                        child = Some((generation, c));
                    }
                    Err(e) => { let _ = events.send(Event::Error(generation, format!("Cannot start monitor: {e}"))); }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if child.as_ref().is_some_and(|(g,_)| epoch.load(Ordering::Acquire) != *g) { stop(&mut child); }
        if let Some((generation, c)) = child.as_mut() {
            if matches!(c.try_wait(), Ok(Some(_)) | Err(_)) {
                let _ = events.send(Event::Ended(*generation));
                stop(&mut child);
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

struct Desktop {
    tx: Sender<Request>,
    rx: Receiver<Event>,
    worker: Option<thread::JoinHandle<()>>,
    epoch: Arc<AtomicU64>,
    generation: u64,
    devices: Vec<Device>,
    errors: Vec<String>,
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
    enrollment_ble:Option<usize>,
    enrollment_confirmed:bool,
    ephemeral_ble:bool,
    ephemeral_serial:Option<String>,
    refresh_seq:u64,
    pending_refresh:Option<u64>,
    status: Option<Status>,
    layer_usage: analytics::LayerUsage,
    agent_cli: Option<PathBuf>,
    agent_schema: Option<AgentSchema>,
    route_tx:Sender<Event>,
    latest_route:Arc<AtomicU64>,
    route_seq:u64,
    training:TrainingState,
    maintenance: maintenance::PanelState,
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
    editor_layout_revision:u64,
    #[cfg(target_os="linux")]
    editor_highlight:Option<(editor_state::Selection,serde_json::Value)>,
}
impl Desktop {
    fn new(backend: PathBuf, socket: Option<PathBuf>, profile:Option<String>,ctx:egui::Context) -> Self {
        let (agent_cli, agent_schema) = match load_agent_cli() {
            Some((path, schema)) => (Some(path), Some(schema)),
            None => (None, None),
        };
        let helper=if socket.is_none(){find_owner_helper(&backend)}else{None};
        let (tx, requests) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let route_tx=events.clone();
        let epoch = Arc::new(AtomicU64::new(0));
        let worker_epoch = Arc::clone(&epoch);
        let latest_refresh=Arc::new(AtomicU64::new(0));
        let worker_refresh=Arc::clone(&latest_refresh);
        let latest_route=Arc::new(AtomicU64::new(0));
        let worker = Some(thread::spawn(move || worker(backend, requests, events, worker_epoch,worker_refresh,ctx)));
        let mut this = Self { tx, rx, worker, epoch, generation: 0, devices: Vec::new(), errors: Vec::new(),
            selected: None, socket, shared_identity:None, announced_owner:None,latest_refresh,helper,owner_state:None,
            registry:None,selected_profile:None,expected_profile:None,pending_enrollment:None,launch_profile:profile,adding_board:false,enrollment_alias:String::new(),
            enrollment_usb:None,enrollment_ble:None,enrollment_confirmed:false,ephemeral_ble:false,ephemeral_serial:None,refresh_seq:0,pending_refresh:None,
            status: None, layer_usage: analytics::LayerUsage::default(), agent_cli, agent_schema,
            route_tx,latest_route,route_seq:0,training:TrainingState::default(),
            maintenance: maintenance::PanelState::default(), layout: None, layout_error: None, layout_stale: false, busy: false,
            monitoring: false, variant: 0, preview_layer: None, search: SearchState::default(), selected_key: None,
            #[cfg(target_os="linux")]
            editor:editor_dialog::Dialog::default(),
            #[cfg(target_os="linux")]
            editor_layout_revision:0,
            #[cfg(target_os="linux")]
            editor_highlight:None,
        };
        if this.socket.is_some(){this.connect_shared();}
        else if this.helper.is_some(){this.owner_action(OwnerAction::List);}
        else if this.launch_profile.is_some(){this.errors.push("A profile requires the installed TMK owner helper; no direct connection attempted".into());}
        else{this.discover();}
        this
    }
    fn reset_session(&mut self) {
        self.latest_route.fetch_add(1,Ordering::AcqRel);
        self.training=TrainingState::default();
        self.layer_usage.reset();
        #[cfg(target_os="linux")] {self.editor.observe(None);self.editor_highlight=None;}
        self.ephemeral_ble=false;self.ephemeral_serial=None;
        self.generation += 1;
        self.epoch.store(self.generation, Ordering::Release);
        self.status = None;
        self.shared_identity=None;
        self.announced_owner=None;
        self.pending_refresh=None;
        self.latest_refresh.store(0,Ordering::Release);
        self.layout = None;
        self.layout_error = None;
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
    fn owner_action(&mut self,action:OwnerAction){
        let Some(helper)=self.helper.clone() else{return};
        self.busy=true;
        let _=self.tx.send(Request::Owner(self.generation,helper,action));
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
        if self.helper.is_none()||!self.registry.as_ref().is_some_and(|r|r.service_available&&!r.profiles.is_empty()){return}
        self.reset_session();let _=self.tx.send(Request::Stop);
        self.socket=None;self.selected=None;self.selected_profile=None;self.expected_profile=None;self.pending_enrollment=None;
        self.owner_state=Some(OwnerState{service_available:true,..OwnerState::default()});
        self.adding_board=true;self.enrollment_alias.clear();
        self.discover();
    }
    fn apply_registry(&mut self,result:Result<OwnerRegistry,String>){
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
        self.helper.is_some()&&self.socket.is_none()&&self.selected_profile.is_none()&&!self.adding_board&&!self.ephemeral_ble&&
        self.registry.as_ref().is_some_and(|r|r.profiles.is_empty()&&r.error.is_none())
    }
    fn recovery_allows_setup(&self)->bool{
        self.owner_state.as_ref().is_none_or(|o|o.socket_recovery.as_ref().is_none_or(|r|matches!(r.state.as_str(),"absent"|"archived")))
    }
    fn enroll_selected(&mut self){
        if !self.recovery_allows_setup(){return}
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
    fn discover(&mut self) {
        if self.socket.is_some() || (self.helper.is_none()&&self.launch_profile.is_some()) { return; }
        self.reset_session();
        self.selected = None;
        self.enrollment_usb=None;self.enrollment_ble=None;self.enrollment_confirmed=false;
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
        self.recovery_allows_setup()&&self.socket.is_none()&&self.launch_profile.is_none()&&self.helper.is_some()&&
        self.registry.as_ref().is_some_and(|r|r.service_available&&r.profiles.is_empty()&&r.error.is_none())&&
        self.owner_state.as_ref().is_some_and(|o|o.service_available&&!o.configured&&!o.active&&o.error.is_none())
    }
    fn connect_paired_ble(&mut self,d:Device){
        if !self.can_use_paired_ble()||self.busy||!d.eligible_ble()||
            self.devices.iter().filter(|other|other.ble_id==d.ble_id).count()!=1 {return}
        self.reset_session();self.selected=Some(d.clone());self.ephemeral_ble=true;
        self.busy=true;self.monitoring=true;
        let _=self.tx.send(Request::Connect(self.generation,Target::PairedBle(d,self.helper.as_ref().unwrap().clone())));
    }
    fn needs_onboarding(&self)->bool{
        self.helper.is_some()&&self.socket.is_none()&&!self.ephemeral_ble&&
        !(self.registry.as_ref().is_some_and(|r|!r.profiles.is_empty())&&self.owner_state.is_none()&&!self.adding_board)
    }
    fn show_onboarding(&mut self,ui:&mut egui::Ui){
                ui.heading(RichText::new("Connect your keyboard").size(32.).strong().color(INK));
                ui.add_space(12.);
                ui.label("Use Bluetooth right away, or link USB once for automatic switching.");
                let recovery=self.owner_state.as_ref().and_then(|s|s.socket_recovery.clone());
                let blocked=self.owner_state.as_ref().and_then(|s|s.error.as_deref()).is_some_and(|e|e.contains("Selected owner socket already exists"));
                if self.first_run_recovery()&&(blocked||recovery.is_some()){
                    ui.separator();ui.label(RichText::new("Finish previous setup").strong().size(22.));
                    if let Some(r)=recovery.as_ref(){
                        ui.label(&r.reason);
                        if let Some(archive)=r.archive.as_ref(){ui.label(RichText::new(format!("Saved backup: {archive}")).small().color(MUTED));}
                        if r.state=="stale"{
                            if let Some(token)=r.token.as_ref(){
                                if ui.add_enabled(!self.busy,egui::Button::new("Move stale socket aside")).clicked(){self.owner_action(OwnerAction::RecoverStale(token.clone()));}
                            }
                        }
                    }else{ui.label("A previous setup left an owner socket. Check it before continuing; an active owner will not be stopped.");}
                    if recovery.as_ref().is_none_or(|r|r.state!="archived")&&ui.add_enabled(!self.busy,egui::Button::new("Check owner socket")).clicked(){self.owner_action(OwnerAction::InspectStale);}
                    ui.separator();
                }
                if self.owner_state.as_ref().is_some_and(|s|s.configured){
                    ui.label(RichText::new("A configured owner needs attention. No direct device connection will be attempted.").small().color(ERR));
                    if ui.add_enabled(!self.busy,egui::Button::new("Check owner")).clicked(){self.check_owner();}
                }else if self.owner_state.as_ref().is_some_and(|s|s.service_available){
                    if ui.add_enabled(!self.busy,egui::Button::new("Scan devices")).clicked(){self.discover();}
                    ui.add_space(8.);ui.label(RichText::new("1 / Choose Bluetooth").size(20.).strong());
                    ui.label(RichText::new("Pair and connect in system Bluetooth settings. Compatible Rynk keyboards appear here.").color(MUTED));
                    for (i,d) in self.devices.iter().enumerate().filter(|(_,d)|d.eligible_ble()){
                        let text=format!("{}\n{}",d.name,d.ble_id.as_deref().unwrap_or(""));
                        if ui.selectable_label(self.enrollment_ble==Some(i),text).clicked(){self.enrollment_ble=Some(i);self.enrollment_confirmed=false;}
                    }
                    if self.can_use_paired_ble(){
                        if self.devices.iter().filter(|d|d.eligible_ble()).count()>1{ui.label(RichText::new("More than one paired keyboard found. Choose its exact Bluetooth entry above.").small().color(MUTED));}
                        let eligible:Vec<_>=self.devices.iter().filter(|d|d.eligible_ble()).collect();
                        let chosen=self.enrollment_ble.and_then(|i|self.devices.get(i)).filter(|d|d.eligible_ble()).or_else(||if eligible.len()==1{eligible.first().copied()}else{None}).cloned();
                        if ui.add_enabled(!self.busy&&chosen.is_some(),egui::Button::new(RichText::new("Use Bluetooth now").color(BG).strong().size(17.)).fill(ACCENT).min_size(Vec2::new(260.,44.))).clicked(){if let Some(d)=chosen.clone(){self.connect_paired_ble(d);}}
                        if let Some(d)=chosen.as_ref(){ui.label(RichText::new(format!("{} · read-only, this session",d.name)).color(INK));}
                        ui.label(RichText::new("No USB or setup needed to read layout and status.").color(MUTED));
                    }
                    ui.separator();
                    ui.label(RichText::new("OPTIONAL / AUTO SWITCHING").small().strong().color(MUTED));
                    if self.adding_board{ui.label(RichText::new("Existing boards keep running. Link a new board once using USB; temporary Bluetooth reading is for first setup only.").small().color(MUTED));}
                    ui.add_space(8.);ui.label(RichText::new("2 / Connect USB once").size(20.).strong());
                    ui.label(RichText::new("Leave Bluetooth connected, plug in a USB data cable, then scan again.").color(MUTED));
                    for (i,d) in self.devices.iter().enumerate().filter(|(_,d)|d.eligible_usb()){
                        let text=format!("{} · {}",d.name,d.usb_serial.as_deref().unwrap_or(""));
                        if ui.selectable_label(self.enrollment_usb==Some(i),text).clicked(){self.enrollment_usb=Some(i);self.enrollment_confirmed=false;}
                    }
                    if !self.devices.iter().any(Device::eligible_usb){
                        ui.label(RichText::new("USB not found yet. Connect a data cable and scan again.").color(MUTED));
                    }else if !self.devices.iter().any(Device::eligible_ble){ui.label(RichText::new("Bluetooth not found yet. Pair/connect in system settings, then scan.").color(MUTED));}
                    ui.add_space(8.);
                    if self.adding_board{
                        ui.label("Board label");ui.text_edit_singleline(&mut self.enrollment_alias);
                    }
                    ui.label(RichText::new("3 / Review and link").size(20.).strong());
                    if let (Some(u),Some(b))=(self.enrollment_usb.and_then(|i|self.devices.get(i)),self.enrollment_ble.and_then(|i|self.devices.get(i))){ui.label(RichText::new(format!("{} ↔ {}",u.name,b.name)).small().color(INK));}
                    ui.checkbox(&mut self.enrollment_confirmed,"Both entries are the same physical keyboard.");
                    if ui.add_enabled(!self.busy&&self.recovery_allows_setup()&&self.enrollment_usb.is_some()&&self.enrollment_ble.is_some()&&self.enrollment_confirmed&&(!self.adding_board||!self.enrollment_alias.trim().is_empty()),
                        egui::Button::new("Enroll, start & enable at login")).clicked(){self.enroll_selected();}
                    ui.label(RichText::new("Starts the read-only owner now and at sign-in. After it is live, unplug USB.").color(MUTED));
                } else{
                    ui.label(RichText::new(if self.busy{"Checking owner service…"}else{"Automatic owner service unavailable. Check setup."}).color(MUTED));
                    if ui.add_enabled(!self.busy,egui::Button::new("Retry owner check")).clicked(){self.check_owner();}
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
        self.selected.as_ref().is_some_and(|d|d.matches_product(name,transport))
    }
    fn clear_layout(&mut self){
        #[cfg(target_os="linux")] self.editor.observe(None);
        // Invalidate raw actions, search index and selected key together.
        self.layout=None;
        self.layout_error=None;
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
        let Some(path)=self.socket.clone() else{return};
        if self.pending_refresh.is_some() || !self.status.as_ref().is_some_and(|s|s.connected) {return}
        self.refresh_seq=self.refresh_seq.wrapping_add(1);
        let id=self.refresh_seq;
        self.pending_refresh=Some(id);
        self.latest_refresh.store(id,Ordering::Release);
        self.busy=true;
        self.layout_error=None;
        let _=self.tx.send(Request::RefreshShared(self.generation,id,path));
    }
    fn apply_shared_status(&mut self,status:Status){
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
        self.selected=Some(Device{name:next.product.clone(),transport:next.transport.clone(),..Device::default()});
        self.shared_identity=Some(next);
        self.status=Some(status);
        if changed || recovering {self.refresh_shared();}
        else {self.busy=self.pending_refresh.is_some();}
    }
    fn apply_shared_layout(&mut self,id:u64,result:Result<LayoutReply,String>){
        if self.pending_refresh!=Some(id) {return}
        self.pending_refresh=None;self.latest_refresh.store(0,Ordering::Release);self.busy=false;
        if !self.status.as_ref().is_some_and(|s|s.connected) {return}
        match result{
            Ok(r) if r.connected=>{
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
                    self.layout_error=Some("Layout arrived from a different session; waiting for matching live status.".into());
                    return
                }
                self.variant=r.layout.as_ref().map_or(0,|l|l.default_variant);
                self.layout=Some(r);
                self.search.variant=None;
                self.layout_stale=false;
                #[cfg(target_os="linux")] self.on_editor_layout_capture();
            }
            Ok(r)=>self.layout_error=Some(r.error.unwrap_or("Layout unavailable for current owner session".into())),
            Err(e)=>self.layout_error=Some(e)
        }
    }
    #[cfg(target_os="linux")]
    fn editor_selection(&self,pos:editor_state::Position)->Option<editor_state::Selection>{
        if self.helper.is_some()||self.layout_stale||self.pending_refresh.is_some()||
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
    fn on_editor_layout_capture(&mut self){
        self.editor_layout_revision=self.editor_layout_revision.checked_add(1).unwrap_or(u64::MAX);
        let live=self.editor.target().map(|t|t.position).and_then(|p|self.editor_selection(p));
        self.editor.observe(live.as_ref());
        if let Some((previous,new))=self.editor_highlight.take(){
            let fresh=self.editor_selection(previous.position);
            if fresh.as_ref().is_some_and(|s|s.session==previous.session&&s.capture_id>previous.capture_id&&s.old==new){
                self.preview_layer=Some(usize::from(previous.position.layer));
                self.selected_key=Some((usize::from(previous.position.layer),usize::from(previous.position.row),usize::from(previous.position.col)));
            }else{self.editor.note("The subsequent layout did not match the acknowledged change; inspect the fresh keymap and lock.".into());}
        }
    }
    #[cfg(target_os="linux")]
    fn open_editor(&mut self,pos:editor_state::Position){
        let Some(selection)=self.editor_selection(pos)else{return};
        let layer=self.layout.as_ref().and_then(|r|r.keymap.as_ref()).map(|k|layer_title(k,usize::from(pos.layer))).unwrap_or_default();
        if let Err(e)=self.editor.open(selection,layer){self.errors.push(e);return}
        self.preview_layer=Some(usize::from(pos.layer));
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
        let live=self.editor.target().map(|t|t.position).and_then(|p|self.editor_selection(p));
        let geometry=live.as_ref().and_then(|_|self.layout.as_ref()).and_then(|r|{
            let l=r.layout.as_ref()?;Some((l.variants.get(l.default_variant)?,r.keymap.as_ref()?))
        });
        match self.editor.show(ctx,live.as_ref(),geometry){
            Some(editor_dialog::Action::Send(request))=>{
                if let Some(path)=self.socket.clone(){
                    let id=request.request_id();
                    if self.tx.send(Request::Edit(self.generation,path,request)).is_err(){
                        self.receive_edit(id,Err("Owner worker unavailable".into()));
                    }
                }
            },
            Some(editor_dialog::Action::Refresh)=>{self.clear_layout();self.refresh_shared();}
            None=>{}
        }
    }
    fn disconnect(&mut self) {
        self.reset_session();
        self.selected = None;
        let _ = self.tx.send(Request::Stop);
    }
    fn drain(&mut self) {
        self.maintenance.drain();
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Devices(g, result) if g == self.generation => {
                    self.busy = false;
                    match result {
                        Ok(d) => { self.devices = d.devices.into_iter().filter(Device::supported).collect(); self.errors = d.errors; }
                        Err(e) => self.errors.push(e),
                    }
                }
                Event::Layout(g, result) if g == self.generation => {
                    match result {
                        Ok(r) if r.connected && self.accept_direct_identity(r.device.as_deref(), r.transport.as_deref()) && (!self.ephemeral_ble||r.direct_serial.as_deref().is_some_and(valid_owner_serial)) => {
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
                Event::Owner(g,result) if g==self.generation=>self.apply_owner_state(result),
                Event::Registry(g,result) if g==self.generation=>self.apply_registry(result),
                Event::SharedLayout(g,id,result) if g==self.generation=>self.apply_shared_layout(id,result),
                #[cfg(target_os="linux")]
                Event::Edit(g,id,result) if g==self.generation=>self.receive_edit(id,result),
                Event::Status(g,status) if g==self.generation && self.socket.is_some()=>self.apply_shared_status(status),
                Event::Status(g, status) if g == self.generation => {
                    self.busy = false;
                    if self.ephemeral_ble && (!status.connected||self.ephemeral_serial.is_none()||status.direct_serial!=self.ephemeral_serial||self.layout.as_ref().and_then(|r|r.device.as_ref())!=status.device.as_ref()){
                        self.stop_mismatch(status.error.unwrap_or("Paired Bluetooth session ended or identity changed; select again".into()));
                    } else if status.connected && !self.accept_direct_identity(status.device.as_deref(), status.transport.as_deref()) {
                        self.reset_session();
                        self.errors.push("Monitor returned a different device identity. Monitor stopped.".into());
                        let _ = self.tx.send(Request::Stop);
                    } else {
                        if !status.connected && self.layout.is_some() { self.layout_stale = true; }
                        self.status = Some(status);
                    }
                }
                Event::InvalidStatus(g,e) if g==self.generation=>{
                    if self.socket.is_some()||self.ephemeral_ble{self.stop_mismatch(e);}
                    else{self.busy=false;self.errors.push(e);}
                }
                Event::Error(g, e) if g == self.generation => {
                    self.busy = false;
                    if self.errors.last() != Some(&e) {
                        self.errors.push(e);
                        if self.errors.len() > 20 { self.errors.remove(0); }
                    }
                }
                Event::Ended(g) if g == self.generation => {
                    let prior = self.errors.last().cloned().or_else(|| self.layout_error.clone());
                    self.reset_session();
                    if self.socket.is_some() { self.selected = None; }
                    self.errors.push(prior.unwrap_or_else(|| if self.socket.is_some() {
                        "Shared owner unavailable or subscription closed. Reconnect to retry.".into()
                    } else { "Status monitor exited. Reconnect to retry.".into() }));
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
        }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        let _ = self.tx.send(Request::Shutdown);
        if let Some(w) = self.worker.take() { let _ = w.join(); }
    }
}

fn compact(s: &str) -> String {
    if s.chars().count() <= 10 { s.to_string() } else {
        format!("{}…", s.chars().take(9).collect::<String>())
    }
}
fn text_width(ui: &egui::Ui, text: &str, font: FontId) -> f32 {
    ui.fonts(|fonts| fonts.layout_no_wrap(text.to_owned(), font, Color32::WHITE).size().x)
}
/// A rendered keycap glyph beside the inspector text, echoing the selected cap.
fn inspector_cap(ui: &mut egui::Ui, face: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(56., 56.), egui::Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 9., bench::LIME_DEEP);
    p.rect_stroke(r, 9., Stroke::new(1.5_f32, ACCENT), egui::StrokeKind::Inside);
    let face = compact(face);
    let font = (30. / (face.chars().count().max(1) as f32 * 0.6)).clamp(11., 26.);
    p.text(r.center(), egui::Align2::CENTER_CENTER, face, bench::mono_bold(font), ACCENT);
}
// Pinned RMK 357ec559 rmk-types serde enums, not debug-string parsing.
// Unknown or newly introduced actions keep their raw debug text as fallback.
fn hid_label(name: &str) -> String {
    if let Some(n)=name.strip_prefix("Kc").filter(|s| s.len()==1 && s.bytes().all(|c|c.is_ascii_digit())) { return n.into(); }
    match name {
        "No"=>"—", "Escape"=>"Esc", "Backspace"=>"Bksp", "Enter"=>"Enter",
        "Space"=>"Space", "Minus"=>"-", "Equal"=>"=", "LeftBracket"=>"[", "RightBracket"=>"]",
        "Backslash"=>"\\", "Semicolon"=>";", "Quote"=>"'", "Grave"=>"`", "Comma"=>",", "Dot"=>".", "Slash"=>"/",
        "CapsLock"=>"Caps", "Delete"=>"Del", "Insert"=>"Ins", "PageUp"=>"PgUp", "PageDown"=>"PgDn",
        "PrintScreen"=>"PrtSc", "ScrollLock"=>"ScrLk", "NumLock"=>"NumLk",
        _=>name,
    }.into()
}
fn mod_label(v: &serde_json::Value) -> Option<String> {
    let fields=[("left_ctrl","LCtrl"),("left_shift","LShift"),("left_alt","LAlt"),("left_gui","LGui"),
        ("right_ctrl","RCtrl"),("right_shift","RShift"),("right_alt","RAlt"),("right_gui","RGui")];
    let object=v.as_object()?;
    if !fields.iter().all(|(name,_)|object.get(*name).and_then(|x|x.as_bool()).is_some()) { return None; }
    Some(fields.iter().filter(|(name,_)|object.get(*name).and_then(|x|x.as_bool())==Some(true))
        .map(|(_,label)|*label).collect::<Vec<_>>().join("+"))
}
fn action_label(v: &serde_json::Value) -> Option<String> {
    if v.as_str()==Some("No") { return Some("—".into()); }
    if let Some(k)=v.get("Key") {
        if let Some(n)=k.get("Hid").and_then(|x|x.as_str()) {return Some(hid_label(n));}
        for kind in ["Consumer","SystemControl"] {
            if let Some(n)=k.get(kind).and_then(|x|x.as_str()) {return Some(n.into());}
        }
    }
    if let Some(m)=v.get("Modifier") { return mod_label(m); }
    if let Some(a)=v.get("KeyWithModifier").and_then(|x|x.as_array()).filter(|a|a.len()==2) {
        return Some(format!("{}+{}",mod_label(&a[1])?,hid_label(a[0].as_str()?)));
    }
    for (tag,prefix) in [("LayerOn","MO"),("LayerOff","OFF"),("LayerToggle","TG"),("DefaultLayer","DF"),
        ("LayerToggleOnly","TO"),("OneShotLayer","OSL"),("PersistentDefaultLayer","PDF"),("TriggerMacro","M"),("User","U")] {
        if let Some(n)=v.get(tag).and_then(|x|x.as_u64()) { return Some(format!("{prefix}{n}")); }
    }
    if let Some(n)=v.get("Special").and_then(|x|x.as_str()) { return Some(n.into()); }
    None
}
fn key_action_label(v: &serde_json::Value) -> Option<String> {
    match v.as_str() { Some("No")=>return Some("—".into()), Some("Transparent")=>return Some("Trns".into()), _=>{} }
    if let Some(a)=v.get("Single").or_else(||v.get("Tap")) { return action_label(a); }
    if let Some(a)=v.get("TapHold").and_then(|x|x.as_array()).filter(|a|a.len()==3) {
        return Some(format!("{}/{}", action_label(&a[0])?,action_label(&a[1])?));
    }
    if let Some(n)=v.get("Morse").and_then(|x|x.as_u64()) {return Some(format!("Morse{n}"));}
    if let Some(a)=v.get("Sticky").and_then(|x|x.as_array()).filter(|a|a.len()==2) {
        return Some(format!("S:{}",action_label(&a[0])?));
    }
    None
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct SearchHit {
    layer: usize, row: usize, col: usize,
    face: String, layer_name: String, raw_label: String,
    access_target: Option<usize>, access_name: Option<String>,
    rank: u8,
}
fn layer_title(keymap:&Keymap, layer:usize)->String {
    keymap.layer_names.get(layer).filter(|s|!s.is_empty())
        .cloned().unwrap_or_else(||format!("L{layer}"))
}
fn face_at(keymap:&Keymap,layer:usize,row:usize,col:usize)->String {
    keymap.action(layer,row,col).and_then(key_action_label)
        .unwrap_or_else(||keymap.label(layer,row,col).unwrap_or("—").into())
}
fn layer_access_target(value:&serde_json::Value)->Option<usize> {
    for tag in ["LayerOn","LayerToggle","LayerToggleOnly","OneShotLayer","DefaultLayer","PersistentDefaultLayer"] {
        if let Some(target)=value.get(tag).and_then(|value|value.as_u64()).and_then(|target|usize::try_from(target).ok()) {
            return Some(target);
        }
    }
    if let Some(action)=value.get("Single").or_else(||value.get("Tap")) {
        return layer_access_target(action);
    }
    if let Some(actions)=value.get("TapHold").and_then(serde_json::Value::as_array).filter(|actions|actions.len()==3) {
        return layer_access_target(&actions[0]).or_else(||layer_access_target(&actions[1]));
    }
    if let Some(actions)=value.get("Sticky").and_then(serde_json::Value::as_array).filter(|actions|actions.len()==2) {
        return layer_access_target(&actions[0]);
    }
    None
}
fn layer_query_matches(term:&str,layer:usize,name:&str)->bool {
    if let Ok(index)=term.parse::<usize>() { layer==index }
    else if let Some(index)=term.strip_prefix('l').and_then(|n|n.parse::<usize>().ok()) { layer==index }
    else { !term.is_empty()&&name.to_ascii_lowercase().contains(term) }
}
// M01 is a common visual miss for MO1. Keep M1 itself available for macros.
fn explicit_access_target(term:&str)->Option<usize> {
    if let Some(number)=term.strip_prefix("mo").and_then(|value|value.parse::<usize>().ok()) {
        return Some(number);
    }
    let number=term.strip_prefix('m')?;
    (number.len()>1&&number.starts_with('0')).then(||number.parse::<usize>().ok()).flatten()
}
// Index only actual positions from the selected layout. Cache the index by
// layout/variant and filter only when the query changes.
struct SearchEntry {
    hit:SearchHit, face_lower:String, raw_lower:String, layer_lower:String,
    tokens:Vec<String>, chords:Vec<Vec<String>>,
}
#[derive(Default)]
struct SearchState {
    query:String, previous_query:Option<String>, cursor:usize,
    focus_pending:bool,
    variant:Option<usize>, index:Vec<SearchEntry>, hits:Vec<SearchHit>,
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
}
#[derive(Clone)]
struct RouteMark { row:usize, col:usize, number:u8, target:bool }
fn alias(term:&str)->&str {
    match term {
        "return"=>"enter", "spacebar"=>"space", "escape"=>"esc", "backspace"=>"bksp",
        "control"=>"ctrl", "super"|"command"|"cmd"|"win"=>"gui", "option"=>"alt", _=>term,
    }
}
fn hid_tokens(name:&str)->Vec<String> {
    let mut t=vec![name.to_ascii_lowercase(),hid_label(name).to_ascii_lowercase()];
    match name {
        "KpPlus"=>t.push("+".into()),"KpAsterisk"=>t.push("*".into()),
        "KpMinus"=>t.push("-".into()),"KpSlash"=>t.push("/".into()),_=>{}
    }
    if let Some(n)=name.strip_prefix("Kp").filter(|s|s.len()==1&&s.bytes().all(|b|b.is_ascii_digit())) {t.push(n.into());}
    t
}
fn modifiers(v:&serde_json::Value)->Vec<String> {
    [("left_ctrl","lctrl","ctrl"),("left_shift","lshift","shift"),("left_alt","lalt","alt"),("left_gui","lgui","gui"),
     ("right_ctrl","rctrl","ctrl"),("right_shift","rshift","shift"),("right_alt","ralt","alt"),("right_gui","rgui","gui")]
        .iter().flat_map(|(name,side,generic)|if v.get(*name).and_then(|v|v.as_bool())==Some(true) {
            vec![(*side).into(),(*generic).into()]
        } else {Vec::new()}).collect()
}
fn index_action(v:&serde_json::Value,tokens:&mut Vec<String>,chords:&mut Vec<Vec<String>>) {
    if let Some(n)=v.get("Key").and_then(|x|x.get("Hid")).and_then(|x|x.as_str()) {tokens.extend(hid_tokens(n));}
    if let Some(m)=v.get("Modifier") {tokens.extend(modifiers(m));}
    if let Some(a)=v.get("KeyWithModifier").and_then(|x|x.as_array()).filter(|a|a.len()==2) {
        if let Some(n)=a[0].as_str() {
            let mut parts=hid_tokens(n);parts.extend(modifiers(&a[1]));
            tokens.extend(parts.iter().cloned());chords.push(parts);
        }
    }
}
fn action_index(v:&serde_json::Value)->(Vec<String>,Vec<Vec<String>>) {
    let mut tokens=Vec::new();let mut chords=Vec::new();
    if let Some(a)=v.get("Single").or_else(||v.get("Tap")) {index_action(a,&mut tokens,&mut chords);}
    if let Some(a)=v.get("TapHold").and_then(|x|x.as_array()).filter(|a|a.len()==3) {
        index_action(&a[0],&mut tokens,&mut chords);index_action(&a[1],&mut tokens,&mut chords);
    }
    if let Some(a)=v.get("Sticky").and_then(|x|x.as_array()).filter(|a|a.len()==2) {index_action(&a[0],&mut tokens,&mut chords);}
    (tokens,chords)
}
fn build_search_index(variant:&Variant,keymap:&Keymap)->Vec<SearchEntry> {
    let mut positions:Vec<_>=variant.keys.iter().map(|k|(k.row,k.col)).collect();
    positions.sort_unstable();positions.dedup();
    let mut out=Vec::new();
    for layer in 0..keymap.layers.min(256) {
        let name=layer_title(keymap,layer);
        for &(row,col) in &positions {
            let Some(raw)=keymap.label(layer,row,col) else {continue;};
            let face=face_at(keymap,layer,row,col);
            let (tokens,chords)=keymap.action(layer,row,col).map(action_index).unwrap_or_default();
            let access_target=keymap.action(layer,row,col).and_then(layer_access_target);
            let access_name=access_target.map(|target|layer_title(keymap,target));
            out.push(SearchEntry{face_lower:face.to_ascii_lowercase(),raw_lower:raw.to_ascii_lowercase(),
                layer_lower:name.to_ascii_lowercase(),tokens,chords,
                hit:SearchHit{layer,row,col,face,layer_name:name.clone(),raw_label:raw.into(),access_target,access_name,rank:2}});
        }
    }
    out
}
fn filter_search(index:&[SearchEntry],query:&str)->Vec<SearchHit> {
    let q=query.trim().to_ascii_lowercase();
    if q.is_empty(){return Vec::new();}
    let terms:Vec<_>=q.split_whitespace().collect();
    let mut out=Vec::new();
    for e in index {
        let h=&e.hit;
        let layer_number=format!("l{}",h.layer);
        let one=|term:&str| {
            let term=alias(term);
            if term.len()==1 {e.face_lower==term||e.tokens.iter().any(|t|t==term)}
            else {e.face_lower.contains(term)||e.raw_lower.contains(term)||e.tokens.iter().any(|t|t==term)}
        };
        let action_matches=|term:&str| {
            if term.contains('+')&&term!="+" {
                let (prefix,plus)=term.strip_suffix("++").map_or((term,false),|x|(x,true));
                let mut parts:Vec<_>=prefix.split('+').map(alias).collect();
                if plus {parts.push("+");}
                // Components must coexist in one typed chord, not merely
                // occur separately in a tap-hold action.
                !parts.iter().any(|p|p.is_empty())&&e.chords.iter().any(|chord|parts.iter().all(|p|chord.iter().any(|c|c.as_str()==*p)))
            } else {one(term)}
        };
        let matches=terms.iter().all(|&term| {
            if let Some(v)=term.strip_prefix("layer:") {
                layer_query_matches(v,h.layer,&e.layer_lower)
                    || h.access_target.zip(h.access_name.as_deref())
                        .is_some_and(|(target,name)|layer_query_matches(v,target,name))
            } else if let Some(v)=term.strip_prefix("to:").or_else(||term.strip_prefix("access:")) {
                h.access_target.zip(h.access_name.as_deref())
                    .is_some_and(|(target,name)|layer_query_matches(v,target,name))
            } else if term=="layer"||term=="layers" {
                h.access_target.is_some()
            } else if let Some(v)=term.strip_prefix("key:") {!v.is_empty()&&action_matches(v)}
            else if let Some(v)=term.strip_prefix("row:") {v.parse::<usize>().ok()==Some(h.row)}
            else if let Some(v)=term.strip_prefix("col:") {v.parse::<usize>().ok()==Some(h.col)}
            else {explicit_access_target(term).is_some_and(|target|h.access_target==Some(target))
                ||action_matches(term)||(term.len()>1&&(e.layer_lower.contains(term)||layer_number==term
                    ||h.access_name.as_deref().is_some_and(|name|name.to_ascii_lowercase().contains(term))))}
        });
        if matches {
            let mut h=h.clone();h.rank=if e.face_lower==q {0}else if e.face_lower.starts_with(&q){1}else{2};
            out.push(h);
        }
    }
    out.sort_by_key(|h|(h.layer,h.rank,h.row,h.col));out
}
fn route_marks(training:&TrainingState)->Vec<RouteMark>{
    let Some(route)=training.routes.get(training.selected_route) else{return Vec::new()};
    let Some(steps)=route.get("steps").and_then(serde_json::Value::as_array) else{return Vec::new()};
    let mut marks=Vec::new();let mut used=std::collections::HashSet::new();let mut number=1u8;
    for step in steps {
        if step.get("gesture").and_then(serde_json::Value::as_str)==Some("release"){continue}
        let Some(key)=step.get("key") else{continue};
        let Some(row)=key.get("row").and_then(serde_json::Value::as_u64).and_then(|v|usize::try_from(v).ok()) else{continue};
        let Some(col)=key.get("col").and_then(serde_json::Value::as_u64).and_then(|v|usize::try_from(v).ok()) else{continue};
        if !used.insert((row,col)){continue}
        let target=step.get("complete_target_before_setup_release").and_then(serde_json::Value::as_bool)==Some(true);
        marks.push(RouteMark{row,col,number,target});number=number.saturating_add(1);
    }
    marks
}
fn route_gesture_title(value:&str)->&str{
    match value {
        "hold"=>"HOLD","hold_wait_for_layer"=>"HOLD · LAYER","hold_wait_for_resolution"=>"HOLD · RESOLVE",
        "tap_to_toggle"=>"TAP · TOGGLE","tap_to_toggle_only"=>"TAP · SET LAYER","tap_to_arm_layer"=>"TAP · ONE SHOT",
        "tap"=>"TAP","press_release"=>"PRESS · RELEASE","release"=>"RELEASE",
        "tap_or_hold_unknown"=>"TAP-HOLD · UNKNOWN","unsupported_target_action"=>"ACTION · UNKNOWN",
        _=>"STEP",
    }
}
impl SearchState {
    fn ensure_index(&mut self,variant:usize,geometry:&Variant,keymap:&Keymap) {
        if self.variant!=Some(variant) {
            self.index=build_search_index(geometry,keymap);
            self.variant=Some(variant);self.previous_query=None;self.cursor=0;
        }
    }
    fn refresh(&mut self) {
        if self.previous_query.as_ref()!=Some(&self.query) {
            self.hits=filter_search(&self.index,&self.query);
            self.previous_query=Some(self.query.clone());self.cursor=0;
        }
    }
}
// Upstream Rynk layout Key.rect/r are final geometry. The optional pivot is editor metadata only, never applied again.
fn geometry_points(g: Geometry, degrees: f32, anchor: (f32, f32)) -> Option<[Pos2; 4]> {
    if ![g.x, g.y, g.w, g.h, degrees].iter().all(|v| v.is_finite() && v.abs() < 1000.0)
        || g.w <= 0.0 || g.h <= 0.0 { return None; }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (cx, cy) = anchor;
    Some([(-g.w / 2., -g.h / 2.), (g.w / 2., -g.h / 2.),
          (g.w / 2., g.h / 2.), (-g.w / 2., g.h / 2.)].map(|(x, y)| {
        let x = x + g.x - cx; let y = y + g.y - cy;
        Pos2::new(cx + x * cos - y * sin, cy + x * sin + y * cos)
    }))
}
fn keyboard(ui: &mut egui::Ui, variant: &Variant, keymap: Option<&Keymap>, layer: usize, selected: Option<(usize,usize)>, matches: &[(usize,usize)], jump:bool) -> Option<(usize,usize)> {
    render_keyboard(ui, variant, keymap, layer, selected, matches, jump, None, &[])
}
// The workbench passes the reported product so a source-verified CAD silhouette
// can replace the derived plate envelope; the editor challenge passes None.
fn render_keyboard(ui: &mut egui::Ui, variant: &Variant, keymap: Option<&Keymap>, layer: usize, selected: Option<(usize,usize)>, matches: &[(usize,usize)], jump:bool, product:Option<&str>, route_marks:&[RouteMark]) -> Option<(usize,usize)> {
    let keys: Vec<_> = variant.keys.iter().filter_map(|key| {
        let a = (key.rect.x, key.rect.y);
        let polygon = geometry_points(key.rect, key.r, a)?;
        let polygon2 = key.rect2.and_then(|g| geometry_points(g, key.r, a));
        Some((key, polygon, polygon2))
    }).collect();
    if keys.is_empty() || keys.len() != variant.keys.len() {
        ui.label(RichText::new("Device returned invalid or empty key geometry.").color(ERR));
        return None;
    }
    let mut picked=None;
    let mut bounds = Rect::NOTHING;
    for (_, a, b) in &keys {
        for p in a.iter().chain(b.iter().flatten()) { bounds.extend_with(*p); }
    }
    let reference = product.and_then(|p| case_reference::for_layout(Some(p), variant));
    // Use a verified CAD silhouette when available. The fallback is a marked
    // geometry work surface, never presented as a physical case outline.
    let mut plate_bounds = bounds;
    if let Some(case) = reference { for p in case.points() { plate_bounds.extend_with(p); } }
    let pad_x = 0.55; let pad_top = 0.5; let pad_bottom = 0.95;
    let plate_units = Rect::from_min_max(
        Pos2::new(plate_bounds.left() - pad_x, plate_bounds.top() - pad_top),
        Pos2::new(plate_bounds.right() + pad_x, plate_bounds.bottom() + pad_bottom));
    let width = ui.available_width().max(1.0);
    let width_scale = ((width - 24.0).max(1.) / plate_units.width().max(0.1)).min(52.0);
    let scale=if route_marks.is_empty(){width_scale}else{
        let height_budget=(ui.available_height()-18.0).max(180.);
        width_scale.min((height_budget/plate_units.height().max(0.1)).max(18.))
    };
    let height = plate_units.height() * scale + 12.0;
    let (space, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    if jump {ui.scroll_to_rect(space,Some(egui::Align::Center));}
    let p = ui.painter_at(space);
    let origin = space.center() - plate_units.center().to_vec2() * scale;
    let map = |xy: Pos2| origin + xy.to_vec2() * scale;
    let plate_rect = Rect::from_min_max(map(plate_units.min), map(plate_units.max));
    // Split seam echoes the physical gap between halves.
    let seam_x = if reference.is_none() { Some(map(Pos2::new(bounds.center().x, 0.)).x) } else { None };
    bench::plate(&p, plate_rect, scale, seam_x);
    if let Some(case) = reference {
        p.add(Shape::closed_line(case.points().map(map).collect(), Stroke::new(1.5_f32, bench::KEY_EDGE)));
        p.text(plate_rect.left_top() + Vec2::new(12., 9.), egui::Align2::LEFT_TOP,
            case.display_label.clone(), bench::mono(10.), bench::DIM);
    } else if let Some(k) = keymap {
        p.text(plate_rect.left_top() + Vec2::new(12., 9.), egui::Align2::LEFT_TOP,
            format!("NO VERIFIED {} CASE OUTLINE", product.unwrap_or("MODEL").to_ascii_uppercase()),
            bench::mono_bold(10.), bench::DIM);
        p.text(plate_rect.left_bottom() + Vec2::new(12., -9.), egui::Align2::LEFT_BOTTOM,
            format!("{} KEYS · {}×{} MATRIX · GEOMETRY FROM DEVICE", variant.keys.len(), k.rows, k.cols),
            bench::mono(10.), bench::FAINT);
    }
    // Crosshair under the caps, over the plate, for the selected physical key.
    if let Some((row, col)) = selected {
        if let Some((key, _, _)) = keys.iter().find(|(k, _, _)| (k.row, k.col) == (row, col)) {
            bench::crosshair(&p, plate_rect, map(Pos2::new(key.rect.x, key.rect.y)), row, col, scale);
        }
    }
    for (key, a, b) in keys {
        let label = keymap.and_then(|k| k.label(layer, key.row, key.col)).unwrap_or("—");
        let raw = keymap.and_then(|k| k.action(layer,key.row,key.col));
        let face = raw.and_then(key_action_label).unwrap_or_else(||label.into());
        let pos=(key.row,key.col);
        let focused=selected==Some(pos);
        let route_mark=route_marks.iter().find(|mark|mark.row==key.row&&mark.col==key.col);
        let matched=matches.contains(&pos)||route_mark.is_some();
        let shape = |r: [Pos2; 4]| {
            let center = r.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / 4.0;
            let corners: Vec<Pos2> = r.map(|p| map((center + (p.to_vec2()-center)*0.90).to_pos2())).to_vec();
            let pts = bench::rounded_key_quad([corners[0],corners[1],corners[2],corners[3]], (scale*0.14).clamp(2.,7.));
            bench::keycap(pts, focused, matched)
        };
        p.add(shape(a));
        if let Some(b) = b { p.add(shape(b)); }
        let center = map(Pos2::new(key.rect.x, key.rect.y));
        if let Some(mark)=route_mark {
            let badge=map(Pos2::new(key.rect.x+key.rect.w*0.34,key.rect.y-key.rect.h*0.34));
            let radius=(scale*0.17).clamp(7.,10.);
            p.circle_filled(badge,radius,if mark.target{bench::LIME}else{bench::PLATE_RAISE});
            p.circle_stroke(badge,radius,Stroke::new(1.0_f32,if mark.target{bench::LIME}else{bench::KEY_EDGE}));
            p.text(badge,egui::Align2::CENTER_CENTER,mark.number.to_string(),bench::mono_bold((radius*1.15).clamp(8.,11.)),if mark.target{bench::LIME_INK}else{INK});
        }
        let legend_color = if focused { bench::LIME } else if matched { bench::INK } else { bench::INK };
        // Tap/hold dual-role legends stack: tap above, hold below a hairline.
        if let Some((tap, hold)) = face.split_once('/') {
            let tap = compact(tap); let hold = compact(hold);
            let base = (scale * 0.26).clamp(7., 15.);
            let fit = |s: &str, f: f32| f.min((key.rect.w*scale*0.82)/(s.chars().count().max(1) as f32*0.62));
            let tf = fit(&tap, base).max(6.); let hf = fit(&hold, base*0.82).max(5.5);
            p.text(center + Vec2::new(0., -tf*0.42), egui::Align2::CENTER_CENTER, tap, bench::mono_bold(tf), legend_color);
            p.line_segment([center + Vec2::new(-key.rect.w*scale*0.26, tf*0.18), center + Vec2::new(key.rect.w*scale*0.26, tf*0.18)],
                Stroke::new(1.0_f32, if focused { bench::LIME } else { bench::ETCH }));
            p.text(center + Vec2::new(0., tf*0.52 + hf*0.3), egui::Align2::CENTER_CENTER, hold, bench::mono(hf), if focused { bench::LIME } else { bench::DIM });
        } else {
            let face = compact(&face);
            let base = (scale * 0.30).clamp(7., 16.);
            let font = base.min((key.rect.w*scale*0.82)/(face.chars().count().max(1) as f32*0.62)).max(6.);
            p.text(center, egui::Align2::CENTER_CENTER, face, bench::mono_bold(font), legend_color);
        }
        let key_box = Rect::from_points(&a.map(map));
        let response=ui.interact(key_box,ui.id().with((key.row,key.col)),egui::Sense::click())
            .on_hover_text(format!("Row {} · Col {}\n{}{}",key.row,key.col,label,
                raw.map(|v|format!("\n{v}")).unwrap_or_default()));
        if response.clicked() {picked=Some(pos);}
    }
    picked
}
fn search_view(ui:&mut egui::Ui,state:&mut SearchState,is_compact:bool,variant:&Variant,product:Option<&str>,training_open:bool)->Option<SearchHit> {
    let ctx=ui.ctx().clone();
    let field_id=egui::Id::new("cross-layer-search");
    let focused=ctx.memory(|m|m.has_focus(field_id));
    let focus_pending=std::mem::take(&mut state.focus_pending);
    let (jump,next,prev,clear,focus)=ctx.input_mut(|i|(
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::Enter),
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown),
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp),
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::Escape),
        i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND,egui::Key::F))
    ));
    let mut chosen=None;
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, bench::ETCH_SOFT)).inner_margin(egui::Margin::symmetric(10, 8)).corner_radius(6).show(ui,|ui|{
        if clear {state.query.clear();}
        ui.horizontal(|ui|{
            ui.label(RichText::new("FIND").font(bench::mono_bold(10.)).color(ACCENT));
            let reserve = 84.0 + if state.query.trim().is_empty() { 0.0 } else { 76.0 };
            let field_width = (ui.available_width() - reserve).clamp(160.0, 860.0);
            let response=ui.add(egui::TextEdit::singleline(&mut state.query)
                .id(field_id).hint_text("Find keys — layer, to:symbols, M01, return, key:a")
                .font(bench::mono(13.))
                .desired_width(field_width));
            if focus||focus_pending {response.request_focus();}
            state.refresh();
            if !state.query.trim().is_empty() {
                let count=if state.hits.len()>4 {format!("{} matches · scroll",state.hits.len())}else{format!("{} matches",state.hits.len())};
                ui.label(RichText::new(count).font(bench::mono(11.)).color(MUTED));
            }
            if ui.add_enabled(!state.query.is_empty(),egui::Button::new(RichText::new("Clear").font(FontId::proportional(12.))).min_size(Vec2::new(0.,26.))).clicked() {state.query.clear();response.request_focus();}
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
            ui.label(RichText::new("Ctrl+F · Up/Down · Enter · Esc").font(bench::mono(10.)).color(bench::FAINT));
        });
        let hits=&state.hits;
        if !state.query.trim().is_empty() {
            if hits.is_empty() {ui.label(RichText::new("No matching keys. Try fewer terms.").font(FontId::proportional(12.)).color(MUTED));}
            else {
                state.cursor=state.cursor.min(hits.len()-1);
                if next {state.cursor=(state.cursor+1).min(hits.len()-1);}
                if prev {state.cursor=state.cursor.saturating_sub(1);}
                if jump {chosen=Some(hits[state.cursor].clone());}
                let mut rows=Vec::with_capacity(hits.len()+256);
                let mut last_layer=None;
                for (i,h) in hits.iter().enumerate() {
                    if last_layer!=Some(h.layer){rows.push((i,true));last_layer=Some(h.layer);}
                    rows.push((i,false));
                }
                ui.add_space(4.);
                let matches=hits.iter().map(|hit|(hit.row,hit.col)).collect::<Vec<_>>();
                if training_open {
                    search_result_rows(ui,state,&rows,next,prev,true,&mut chosen);
                } else if ui.available_width()>=820. {
                    let map_width=250.;
                    let list_width=(ui.available_width()-map_width-10.).max(260.);
                    ui.horizontal(|ui|{
                        ui.allocate_ui_with_layout(Vec2::new(list_width,136.),egui::Layout::top_down(egui::Align::Min),|ui|{
                            ui.set_min_width(list_width);
                            ui.set_max_width(list_width);
                            search_result_rows(ui,state,&rows,next,prev,is_compact,&mut chosen);
                        });
                        let selected=state.hits[state.cursor].clone();
                        ui.add_space(8.);
                        ui.allocate_ui_with_layout(Vec2::new(map_width,136.),egui::Layout::top_down(egui::Align::Min),|ui|{
                            ui.set_min_width(map_width);
                            ui.set_max_width(map_width);
                            search_minimap(ui,variant,product,&selected,&matches,116.);
                        });
                    });
                } else {
                    search_result_rows(ui,state,&rows,next,prev,is_compact,&mut chosen);
                    let selected=state.hits[state.cursor].clone();
                    ui.add_space(6.);
                    search_minimap(ui,variant,product,&selected,&matches,108.);
                }
            }
        }
    });
    chosen
}

fn search_result_rows(ui:&mut egui::Ui,state:&mut SearchState,rows:&[(usize,bool)],next:bool,prev:bool,
    is_compact:bool,chosen:&mut Option<SearchHit>) {
    // Virtualize every result, not only the first N keys.
    let results_height=if is_compact { 52. } else { 118. };
    let mut area=egui::ScrollArea::vertical().id_salt("search-results")
        .max_height(results_height).min_scrolled_height(results_height);
    if next||prev {
        if let Some(row)=rows.iter().position(|&(i,heading)|i==state.cursor&&!heading) {
            area=area.vertical_scroll_offset((row.saturating_sub(2) as f32)*(24.+ui.spacing().item_spacing.y));
        }
    }
    area.show_rows(ui,24.,rows.len(),|ui,range|{
        for row in range {
            let (i,heading)=rows[row];let hit=&state.hits[i];
            if heading {
                let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width(),24.),egui::Sense::hover());
                ui.painter().text(rect.left_center()+Vec2::new(10.,0.),egui::Align2::LEFT_CENTER,
                    format!("L{}  {}",hit.layer,hit.layer_name),bench::mono_bold(11.),ACCENT);
            } else {
                ui.push_id(i,|ui|{
                    let (rect,r)=ui.allocate_exact_size(Vec2::new(ui.available_width(),24.),egui::Sense::click());
                    if r.hovered(){state.cursor=i;}
                    let selected=i==state.cursor;
                    if selected||r.hovered(){ui.painter().rect_filled(rect,3.,if selected{bench::LIME_DEEP}else{bench::PLATE_RAISE});}
                    if selected{ui.painter().rect_stroke(rect,3.,Stroke::new(1.0_f32,ACCENT),egui::StrokeKind::Inside);}
                    let col_key=rect.left()+12.;
                    let col_pos=rect.left()+112.;
                    let col_action=rect.left()+202.;
                    ui.painter().text(egui::pos2(col_key,rect.center().y),egui::Align2::LEFT_CENTER,
                        compact(&hit.face),bench::mono_bold(12.),if selected{ACCENT}else{INK});
                    ui.painter().text(egui::pos2(col_pos,rect.center().y),egui::Align2::LEFT_CENTER,
                        format!("R{} · C{}",hit.row,hit.col),bench::mono(11.),MUTED);
                    let max_chars=((rect.right()-col_action-12.)/7.0).max(1.0) as usize;
                    let action=hit.access_name.as_ref().map(|name|format!("opens {name}"))
                        .unwrap_or_else(||hit.raw_label.clone());
                    let too_long=action.chars().count()>max_chars;
                    let action=action.chars().take(max_chars).collect::<String>();
                    let action=if too_long{format!("{action}…")}else{action};
                    ui.painter().text(egui::pos2(col_action,rect.center().y),egui::Align2::LEFT_CENTER,
                        action,bench::mono(11.),MUTED);
                    if r.clicked(){state.cursor=i;*chosen=Some(hit.clone());}
                    r.on_hover_text(&hit.raw_label);
                });
            }
        }
    });
}

fn training_panel(ui:&mut egui::Ui,state:&mut TrainingState,keymap:Option<&Keymap>,is_tap_hold:bool)->(Option<String>,bool){
    let mut replan=None;let mut close=false;
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32,bench::ETCH_SOFT))
        .inner_margin(egui::Margin::symmetric(12,10)).corner_radius(6).show(ui,|ui|{
            let status_label=if state.pending{"PLANNING".to_owned()}else{state.status.to_ascii_uppercase()};
            ui.horizontal(|ui|{
                ui.label(RichText::new("TRAIN THIS KEY").font(bench::mono_bold(10.)).color(ACCENT));
                ui.label(RichText::new(status_label)
                    .font(bench::mono_bold(9.)).color(if state.pending{bench::CYAN}else if state.status=="candidate"{ACCENT}else{bench::FAINT}));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if ui.small_button("×").on_hover_text("Close training route").clicked(){close=true;}
                });
            });
            if let Some(hit)=&state.hit {
                ui.horizontal_wrapped(|ui|{
                    ui.label(RichText::new(format!("{}  ·  L{} {}  ·  R{} C{}",compact(&hit.face),hit.layer,hit.layer_name,hit.row,hit.col))
                        .font(bench::display(13.)).color(INK));
                    ui.label(RichText::new("FROM DEFAULT").font(bench::mono_bold(9.)).color(bench::FAINT));
                });
            }
            if is_tap_hold {
                ui.horizontal(|ui|{
                    ui.label(RichText::new("Choose the dual-role branch:").font(FontId::proportional(11.)).color(MUTED));
                    if ui.small_button("Tap").clicked(){replan=Some("tap".into());}
                    if ui.small_button("Hold").clicked(){replan=Some("hold".into());}
                });
            }
            if state.pending {
                ui.label(RichText::new("Reading a bounded candidate route from the selected owner…").font(FontId::proportional(11.)).color(MUTED));
            } else if state.routes.is_empty() {
                let message=state.reason.as_deref().unwrap_or(match state.status.as_str(){
                    "not_found_within_model"=>"No route in the supported model. This does not prove the binding is unreachable.",
                    "unknown_target_gesture"=>"The binding is reachable, but its action gesture is ambiguous or unsupported.",
                    _=>"Route status is unknown until a stable reported default layer and typed model are available.",
                });
                ui.label(RichText::new(message).font(FontId::proportional(11.)).color(MUTED));
            } else {
                let path_count=state.routes.len();
                ui.horizontal_wrapped(|ui|{
                    if path_count>1 {
                        ui.label(RichText::new("ROUTES").font(bench::mono_bold(9.)).color(bench::FAINT));
                        for index in 0..path_count {
                            if ui.selectable_label(state.selected_route==index,RichText::new(format!("{:02}",index+1)).font(bench::mono_bold(10.))).clicked(){state.selected_route=index;}
                        }
                        ui.label(RichText::new("ordered by length · not reliability").font(bench::mono(9.)).color(bench::FAINT));
                    }
                    let route_label=if state.status=="candidate"{"CANDIDATE · NOT VERIFIED"}else{"GESTURE UNKNOWN · NOT VERIFIED"};
                    ui.label(RichText::new(route_label).font(bench::mono_bold(9.)).color(bench::CYAN));
                });
                if let Some(route)=state.routes.get(state.selected_route){
                    if let Some(steps)=route.get("steps").and_then(serde_json::Value::as_array){
                        ui.horizontal_wrapped(|ui|{
                            for (index,step) in steps.iter().enumerate(){
                                let gesture=step.get("gesture").and_then(serde_json::Value::as_str).unwrap_or("step");
                                let key=step.get("key");
                                let layer_index=key.and_then(|value|value.get("layer")).and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
                                let row=key.and_then(|value|value.get("row")).and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
                                let col=key.and_then(|value|value.get("col")).and_then(serde_json::Value::as_u64).unwrap_or(0) as usize;
                                let face=keymap.map(|map|compact(&face_at(map,layer_index,row,col))).unwrap_or_else(||"key".into());
                                let layer=key.and_then(|value|value.get("layer_name")).and_then(serde_json::Value::as_str).unwrap_or("layer");
                                egui::Frame::new().fill(bench::PLATE_RAISE).inner_margin(egui::Margin::symmetric(8,5)).corner_radius(4).show(ui,|ui|{
                                    ui.vertical(|ui|{
                                        ui.horizontal(|ui|{
                                            ui.label(RichText::new(format!("{:02}",index+1)).font(bench::mono_bold(10.)).color(ACCENT));
                                            ui.label(RichText::new(route_gesture_title(gesture)).font(bench::mono_bold(9.)).color(INK));
                                        });
                                        ui.label(RichText::new(format!("{} · {} · R{row} C{col}",face,compact(layer)))
                                            .font(bench::mono(9.)).color(MUTED));
                                    });
                                });
                            }
                        });
                    }
                    if route.get("target_action").and_then(serde_json::Value::as_str)==Some("macro_trigger") ||
                       route.get("steps").and_then(serde_json::Value::as_array).is_some_and(|steps|steps.iter().any(|step|step.get("target_action").and_then(serde_json::Value::as_str)==Some("macro_trigger"))){
                        ui.label(RichText::new("This key invokes the macro; its body is not expanded.").font(bench::mono(9.)).color(bench::FAINT));
                    }
                }
            }
            ui.horizontal(|ui|{
                ui.checkbox(&mut state.overlay,"Floating layer overlay");
                ui.label(RichText::new("follows reported layer · no key capture").font(bench::mono(9.)).color(bench::FAINT));
            });
        });
    (replan,close)
}
fn training_overlay(ctx:&egui::Context,state:&TrainingState,active_layer:Option<usize>,active_name:Option<&str>)->bool{
    if !state.overlay{return false}
    let mut open=true;
    egui::Window::new("TMK · TRAINING")
        .id(egui::Id::new("tmk-training-overlay")).default_pos(Pos2::new(790.,470.))
        .resizable(false).collapsible(false).open(&mut open).show(ctx,|ui|{
            ui.set_min_width(220.);ui.set_max_width(280.);
            ui.label(RichText::new("REPORTED ACTIVE LAYER").font(bench::mono_bold(9.)).color(bench::FAINT));
            ui.label(RichText::new(active_layer.map(|layer|format!("L{layer}  {}",active_name.unwrap_or(""))).unwrap_or_else(||"—  not reported".into()))
                .font(bench::display(16.)).color(ACCENT));
            if let Some(hit)=&state.hit {
                ui.separator();
                ui.label(RichText::new("TRAINING TARGET").font(bench::mono_bold(9.)).color(bench::FAINT));
                ui.label(RichText::new(format!("{}  ·  L{} {}",compact(&hit.face),hit.layer,hit.layer_name)).font(bench::mono(11.)).color(INK));
                if let Some(route)=state.routes.get(state.selected_route){
                    if let Some(steps)=route.get("steps").and_then(serde_json::Value::as_array){
                        ui.label(RichText::new(format!("{} ordered steps",steps.len())).font(bench::mono(10.)).color(MUTED));
                    }
                }
            }
            ui.label(RichText::new("Read-only layer telemetry · no keypresses recorded")
                .font(bench::mono(8.5)).color(bench::FAINT));
        });
    open
}

fn search_minimap(ui:&mut egui::Ui,variant:&Variant,product:Option<&str>,hit:&SearchHit,matches:&[(usize,usize)],height:f32) {
    let width=ui.available_width().max(160.);
    let reference=product.and_then(|name|case_reference::for_layout(Some(name),variant));
    ui.horizontal_wrapped(|ui|{
        ui.label(RichText::new("BOARD MINIMAP").font(bench::mono_bold(9.)).color(bench::FAINT));
        let access=hit.access_name.as_ref().map(|name|format!("{} → {name}",compact(&hit.face)));
        ui.label(RichText::new(access.unwrap_or_else(||format!("{} · R{} C{}",compact(&hit.face),hit.row,hit.col)))
            .font(bench::mono_bold(10.)).color(ACCENT));
    });
    let geometry_status=reference.map(|case|case.display_label.clone()).unwrap_or_else(||
        format!("No verified {} case outline · device key geometry only",product.unwrap_or("model")));
    ui.label(RichText::new(geometry_status)
        .font(bench::mono(9.)).color(if reference.is_some(){bench::DIM}else{bench::FAINT}));
    let (rect,_)=ui.allocate_exact_size(Vec2::new(width,height),egui::Sense::hover());
    let mut bounds=Rect::NOTHING;
    let mut shapes=Vec::with_capacity(variant.keys.len());
    for key in &variant.keys {
        let anchor=(key.rect.x,key.rect.y);
        let Some(poly)=geometry_points(key.rect,key.r,anchor)else{continue};
        let poly2=key.rect2.and_then(|geometry|geometry_points(geometry,key.r,anchor));
        for point in poly.iter().chain(poly2.iter().flatten()){bounds.extend_with(*point);}
        shapes.push((key,poly,poly2));
    }
    let outline=reference.map(|case|case.points().collect::<Vec<_>>());
    if let Some(points)=&outline { for point in points { bounds.extend_with(*point); } }
    if shapes.len()!=variant.keys.len()||bounds.is_negative(){
        ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,"Board geometry unavailable",bench::mono(10.),bench::DIM);
        return;
    }
    let padded=Rect::from_min_max(bounds.min-Vec2::new(0.4,0.4),bounds.max+Vec2::new(0.4,0.4));
    let scale=((rect.width()-16.).max(1.)/padded.width()).min((rect.height()-14.).max(1.)/padded.height());
    let map=|point:Pos2|rect.center()+(point-padded.center())*scale;
    let painter=ui.painter_at(rect);
    painter.rect_filled(rect,5.,PANEL);
    painter.rect_stroke(rect,5.,Stroke::new(1.0_f32,bench::ETCH_SOFT),egui::StrokeKind::Inside);
    if let Some(points)=outline {
        painter.add(Shape::closed_line(points.into_iter().map(map).collect(),Stroke::new(1.4_f32,bench::KEY_EDGE)));
    }
    for (key,poly,poly2) in shapes {
        let is_selected=key.row==hit.row&&key.col==hit.col;
        let is_match=matches.contains(&(key.row,key.col));
        painter.add(bench::keycap(poly.iter().map(|point|map(*point)).collect(),is_selected,is_match));
        if let Some(poly2)=poly2 {
            painter.add(bench::keycap(poly2.iter().map(|point|map(*point)).collect(),is_selected,is_match));
        }
        if is_selected {
            let center=map(Pos2::new(key.rect.x,key.rect.y));
            painter.text(center,egui::Align2::CENTER_CENTER,compact(&hit.face),bench::mono_bold(8.),ACCENT);
        }
    }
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
    painter.rect_filled(rect,4.,bench::CASE);
    painter.rect_stroke(rect,4.,Stroke::new(1.0_f32,bench::ETCH_SOFT),egui::StrokeKind::Inside);
    let share=if total.is_zero(){0.0}else{(duration.as_secs_f32()/total.as_secs_f32()).clamp(0.0,1.0)};
    if share>0.0 {
        let fill=Rect::from_min_max(rect.min,Pos2::new(rect.left()+rect.width()*share,rect.bottom()));
        painter.rect_filled(fill,4.,color);
    }
    for tick in [0.25_f32,0.5,0.75] {
        let x=rect.left()+rect.width()*tick;
        painter.line_segment([Pos2::new(x,rect.top()+5.),Pos2::new(x,rect.bottom()-5.)],
            Stroke::new(1.0_f32,Color32::from_rgba_unmultiplied(230,234,230,48)));
    }
    let label=if total.is_zero(){"—".to_owned()}else{format!("{} · {:.0}%",activity_seconds(duration),share*100.0)};
    let text_color=if share>=0.56&&(color==ACCENT||color==bench::CYAN){bench::LIME_INK}else{bench::INK};
    painter.text(rect.center(),egui::Align2::CENTER_CENTER,label,bench::mono_bold(9.),text_color);
}
impl Desktop {
    /// Summarize only layers the owner already reports while this GUI is open.
    /// The best-effort stream is not a complete key or layer event log.
    fn layer_activity(&self, ui: &mut egui::Ui) {
        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32,bench::ETCH_SOFT))
            .inner_margin(egui::Margin::same(12)).corner_radius(6).show(ui, |ui| {
                ui.horizontal(|ui|{
                    ui.vertical(|ui|{
                        ui.label(RichText::new("LAYER TIME").font(bench::mono_bold(12.)).color(ACCENT));
                        ui.label(RichText::new("THIS SESSION · LOCAL SAMPLE").font(bench::mono(9.)).color(bench::FAINT));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        ui.label(RichText::new("NO KEY LOG").font(bench::mono_bold(9.)).color(bench::DIM));
                    });
                });
                ui.add_space(7.);
                let seconds = self.layer_usage.observed().as_secs();
                ui.label(RichText::new(format!("About {seconds}s sampled while the workbench was open."))
                    .font(FontId::proportional(12.)).color(MUTED));
                let typing=self.layer_usage.typing();
                let idle=self.layer_usage.idle();
                let unclassified=self.layer_usage.unclassified();
                let total=self.layer_usage.observed();
                if total < Duration::from_millis(500) {
                    ui.label(RichText::new("Waiting for reported layer samples…").font(bench::mono(11.)).color(bench::FAINT));
                }
                ui.horizontal_wrapped(|ui| {
                    for (label,duration,color) in [
                        ("TYPING",typing,ACCENT),
                        ("IDLE",idle,bench::CYAN),
                        ("UNCLASSIFIED",unclassified,bench::DIM),
                    ] {
                        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32,bench::ETCH_SOFT))
                            .inner_margin(egui::Margin::symmetric(10,5)).corner_radius(4).show(ui,|ui|{
                                ui.horizontal(|ui|{
                                    ui.label(RichText::new(label).font(bench::mono_bold(9.)).color(color));
                                    ui.label(RichText::new(activity_seconds(duration)).font(bench::mono_bold(12.)).color(INK));
                                });
                            });
                    }
                });
                if total >= Duration::from_millis(500) {
                    if let Some(keymap) = self.layout.as_ref().and_then(|reply| reply.keymap.as_ref()) {
                        let column_names=["LAYER","TYPING","IDLE","UNKNOWN"];
                        let column_colors=[bench::DIM,ACCENT,bench::CYAN,bench::DIM];
                        let available=ui.available_width();
                        let label_width=170.0_f32.min((available*0.28).max(112.0));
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
                            if elapsed.total().is_zero(){continue;}
                            let name=keymap.layer_names.get(layer).filter(|name|!name.is_empty()).map(String::as_str).unwrap_or("unnamed");
                            ui.horizontal(|ui| {
                                ui.add_sized(Vec2::new(label_width,24.),egui::Label::new(RichText::new(format!("L{layer} · {name}")).font(bench::mono(10.5)).color(INK)).truncate());
                                for (duration,denominator,color) in [
                                    (elapsed.typing,typing,ACCENT),
                                    (elapsed.idle,idle,bench::CYAN),
                                    (elapsed.unclassified,unclassified,bench::DIM),
                                ] {
                                    activity_track(ui,cell_width,duration,denominator,color);
                                }
                            });
                        }
                    }
                }
                if self.layer_usage.missed_intervals() > 0 {
                    ui.label(RichText::new(format!("{} long sample gaps excluded", self.layer_usage.missed_intervals()))
                        .font(bench::mono(10.)).color(bench::FAINT));
                }
                ui.label(RichText::new("Typing and idle use the owner’s reported WPM and sleep state. Unknown stays unclassified. Long gaps are dropped. This is not a switch count or keypress heat map; TMK never captures or stores key presses.")
                    .font(FontId::proportional(12.)).color(MUTED));
            });
    }
    fn agent_capabilities(&self, ui: &mut egui::Ui) {
        let title = self.agent_schema.as_ref()
            .map(|schema| format!("Agent tools · {} advertised", schema.operations.len()))
            .unwrap_or_else(|| "Agent tools · CLI schema unavailable".into());
        egui::CollapsingHeader::new(RichText::new(title).font(bench::mono_bold(12.)).color(bench::DIM))
            .id_salt("agent-capabilities")
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.);
                if let Some(schema) = &self.agent_schema {
                    ui.label(RichText::new(format!("Runtime contract · tmk schema --json · {} · wire {}",
                        schema.schema, schema.wire_protocol)).font(bench::mono(11.)).color(ACCENT));
                    ui.label(RichText::new("Only the installed CLI registry determines which agent operations are available. This list describes package support, not a live device or permission to write.")
                        .font(FontId::proportional(12.)).color(MUTED));
                    ui.add_space(4.);
                    for operation in &schema.operations {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&operation.id).font(bench::mono_bold(11.)).color(ACCENT));
                            ui.label(RichText::new(operation.argv.join(" ")).font(bench::mono(11.)).color(INK));
                            ui.label(RichText::new(format!("{} · {}", operation.access, operation.scope)).font(bench::mono(10.)).color(MUTED));
                            if !operation.optional_flags.is_empty() {
                                ui.label(RichText::new(format!("optional {}", operation.optional_flags.join(" "))).font(bench::mono(10.)).color(bench::FAINT));
                            }
                        });
                    }
                    if !schema.unavailable.is_empty() {
                        ui.add_space(4.);
                        ui.label(RichText::new(format!("Unavailable in this package: {}", schema.unavailable.join(" · ")))
                            .font(bench::mono(10.)).color(bench::FAINT));
                    }
                    if !schema.unimplemented.is_empty() {
                        ui.label(RichText::new(format!("Not implemented: {}", schema.unimplemented.join(" · ")))
                            .font(bench::mono(10.)).color(bench::FAINT));
                    }
                    if !schema.note.is_empty() {
                        ui.label(RichText::new(&schema.note).font(FontId::proportional(11.)).color(MUTED));
                    }
                } else {
                    ui.label(RichText::new("No sibling `tmk` command returned a valid `tmk.agent.command-registry.v1` document. Agent operations are not guessed.")
                        .font(FontId::proportional(12.)).color(MUTED));
                }
            });
    }

    /// One accessible disclosure for technical detail: reported telemetry,
    /// management-link vs output truthfulness, lock state and safety notes.
    fn session_details(&self, ui: &mut egui::Ui, bound_owner: bool) {
        egui::CollapsingHeader::new(RichText::new("Session details").font(bench::mono_bold(12.)).color(bench::DIM))
            .id_salt("session-details")
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.);
                let live = self.status.as_ref().filter(|s| s.connected);
                let reported = |x: Option<String>| x.unwrap_or_else(|| "not reported".into());
                egui::Grid::new("telemetry").num_columns(2).spacing([18., 6.]).show(ui, |ui| {
                    let mut row = |label: &str, value: String, accent: bool| {
                        ui.label(RichText::new(label).font(bench::mono(11.)).color(bench::FAINT));
                        ui.label(RichText::new(value).font(if accent { bench::mono_bold(13.) } else { bench::mono(13.) }).color(if accent { ACCENT } else { INK }));
                        ui.end_row();
                    };
                    row("Active layer", live.and_then(|s| s.layer_name.clone().or_else(|| s.layer.map(|n| format!("L{n}")))).unwrap_or_else(|| "not reported".into()), true);
                    row("Typing WPM", live.and_then(|s| s.wpm).map(|n| n.to_string()).unwrap_or_else(|| "not reported".into()), false);
                    row("Battery", live.and_then(|s| s.battery_percent).map(|n| format!("{n}%")).unwrap_or_else(|| "not reported".into()), false);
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
                ui.label(RichText::new("The link lamp is the management connection (USB/BLE). Where keystrokes go is separate and only shown when firmware reports it.").font(FontId::proportional(12.)).color(MUTED));
                if let Some(l) = self.layout.as_ref().and_then(|r| r.lock.as_ref()) {
                    ui.label(RichText::new(if l.unlocking { "Device was unlocking at layout read." } else if l.locked { "Device lock at layout read: locked." } else { "Device lock at layout read: unlocked; app read-only." }).font(FontId::proportional(12.)).color(MUTED));
                }
                if let Some(path) = &self.socket {
                    ui.label(RichText::new(format!("Owner socket: {}", path.display())).font(bench::mono(11.)).color(bench::FAINT));
                }
                ui.add_space(4.);
                let note = if bound_owner {
                    "Manual identity-bound USB owner. Select a physical key to check edit eligibility. No automatic owner start, stop or mode change. Edits require a fresh locked capture and explicit physical confirmation."
                } else if self.socket.is_some() {
                    "An enrolled owner follows the same physical keyboard across USB and paired Bluetooth. Once LIVE, you can unplug USB. Search and layout refresh automatically. Waybar can subscribe too. This viewer never starts a direct device connection or replaces the owner."
                } else if self.ephemeral_ble {
                    "Bluetooth, this session only. Read-only: no enrollment, automatic reconnect, background owner or keymap changes."
                } else {
                    "Read-only by default. The USB monitor is exclusive; stop Waybar before connecting here. Edits require an explicit bound USB owner and physical confirmation."
                };
                ui.label(RichText::new(note).font(FontId::proportional(12.)).color(MUTED));
            });
    }
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain();
        let usage_key = self.status.as_ref().filter(|status| status.connected).map(|status| format!(
            "{}|{}|{}|{}", self.generation, status.device.as_deref().unwrap_or(""),
            status.owner_identity.as_deref().unwrap_or("direct"), status.session_generation.unwrap_or(0)));
        let usage_layer = self.status.as_ref().filter(|status| status.connected).and_then(|status| status.layer);
        let usage_wpm=self.status.as_ref().filter(|status|status.connected).and_then(|status|status.wpm);
        let usage_sleeping=self.status.as_ref().filter(|status|status.connected).and_then(|status|status.sleeping);
        self.layer_usage.observe(usage_key.as_deref(), usage_layer, usage_wpm, usage_sleeping, Instant::now());
        #[cfg(target_os="linux")]
        let mut open_edit=None;
        #[cfg(target_os="linux")]
        let bound_owner=self.helper.is_none()&&self.status.as_ref().is_some_and(|s|s.connected&&s.guarded_single_hid_enabled==Some(true)&&s.edit_session.as_ref().is_some_and(|e|e.valid()&&
            self.socket.as_ref().and_then(|p|p.to_str())==Some(e.socket.as_str())&&s.transport.as_deref()==Some("usb")));
        #[cfg(not(target_os="linux"))]
        let bound_owner=false;
        ctx.request_repaint_after(Duration::from_millis(150));
        // ---- Instrument rail: identity · viewing/live · link lamp ---------
        let connected = self.status.as_ref().is_some_and(|s| s.connected);
        let live_layer = self.status.as_ref().filter(|s| s.connected).and_then(|s| s.layer);
        let km = self.layout.as_ref().and_then(|r| r.keymap.as_ref());
        let name_of = |i: usize| km.and_then(|k| k.layer_names.get(i)).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| format!("L{i}"));
        let viewing = self.preview_layer.or(live_layer).unwrap_or(0);
        let following = self.preview_layer.is_none();
        let board = self.selected.as_ref().map(|d| d.name.clone())
            .or_else(|| self.status.as_ref().and_then(|s| s.device.clone()))
            .unwrap_or_else(|| if self.socket.is_some() { "Shared keyboard".into() } else { "No board selected".into() });
        let transport = self.status.as_ref().and_then(|s| s.transport.clone())
            .or_else(|| self.selected.as_ref().map(|d| d.transport.clone())).unwrap_or_else(|| "link".into()).to_uppercase();
        let lamp_text = if connected { format!("MANAGEMENT · {transport} LIVE") } else if self.busy { "MANAGEMENT · WORKING".into() } else { "MANAGEMENT · OFFLINE".into() };
        let mode = if bound_owner { "GUARDED EDIT" } else if self.socket.is_some() { "SHARED · READ-ONLY" } else if self.ephemeral_ble { "BLUETOOTH · SESSION" } else { "READ-ONLY" };
        egui::TopBottomPanel::top("masthead").frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, bench::ETCH_SOFT)).inner_margin(egui::Margin::symmetric(16, 9))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("tmk").font(bench::mono_bold(13.)).color(ACCENT));
                        ui.label(RichText::new("DEVICE WORKBENCH").font(bench::mono(9.)).color(bench::FAINT));
                    });
                    ui.label(RichText::new(&board).font(bench::display(18.)).color(INK));
                });
                ui.add_space(10.);
                ui.separator();
                ui.add_space(10.);
                ui.vertical(|ui| {
                    ui.label(RichText::new(if following { "VIEWING · FOLLOWING LIVE" } else { "VIEWING" }).font(bench::mono(9.)).color(bench::FAINT));
                    ui.label(RichText::new(format!("L{} {}", viewing, name_of(viewing))).font(bench::mono_bold(15.)).color(if following { ACCENT } else { INK }));
                });
                ui.add_space(14.);
                ui.vertical(|ui| {
                    ui.label(RichText::new("LIVE ON BOARD").font(bench::mono(9.)).color(bench::FAINT));
                    ui.label(RichText::new(live_layer.map(|i| format!("L{} {}", i, name_of(i))).unwrap_or_else(|| "—".into())).font(bench::mono(13.)).color(MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    bench::lamp(ui, connected, self.busy, &lamp_text);
                    ui.add_space(6.);
                    let (badge_fill, badge_edge, badge_ink) = if bound_owner {
                        (bench::LIME_DEEP, ACCENT, ACCENT)
                    } else {
                        (bench::PLATE_RAISE, bench::ETCH, INK)
                    };
                    egui::Frame::new().fill(badge_fill).stroke(Stroke::new(1.0_f32, badge_edge))
                        .inner_margin(egui::Margin::symmetric(6, 2)).corner_radius(egui::CornerRadius::same(4)).show(ui, |ui| {
                            ui.label(RichText::new(mode).font(bench::mono_bold(10.)).color(badge_ink));
                        });
                });
            });
        });
        // ---- Bench rail: boards + management link controls ----------------
        egui::SidePanel::left("devices").resizable(false).default_width(204.).frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32, bench::ETCH_SOFT)).inner_margin(egui::Margin::same(13))).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui,|ui|{
            if self.helper.is_some(){
                bench::etch(ui, "BOARDS");
                ui.add_space(4.);
                if let Some(registry)=self.registry.clone(){
                    let has_profiles=!registry.profiles.is_empty();
                    for p in registry.profiles{
                        let Some(id)=p.profile_id.as_ref()else{continue};
                        let selected=self.selected_profile.as_ref()==Some(id);
                        let pinned=registry.pinned_profile.as_ref()==Some(id);
                        let name=p.alias.as_deref().or(p.device.as_deref()).unwrap_or("Board");
                        let live=if selected{self.status.as_ref().filter(|s|s.connected).and_then(|s|s.transport.as_deref()).map(str::to_uppercase)}else{None};
                        let service_active=if selected{self.owner_state.as_ref().map(|s|s.active).unwrap_or(p.active)}else{p.active};
                        let detail=live.as_deref().unwrap_or(if service_active{"owner running"}else{"owner stopped"});
                        let label=format!("{}{}\n{detail}",if pinned{"• "}else{""},name);
                        if ui.add_enabled(!self.busy,egui::Button::new(RichText::new(label).font(FontId::proportional(12.)).color(if selected{ACCENT}else{INK}))
                            .fill(if selected{bench::LIME_DEEP}else{bench::PLATE_RAISE}).stroke(if selected{Stroke::new(1.0_f32,ACCENT)}else{Stroke::new(1.0_f32,bench::ETCH_SOFT)}).min_size(Vec2::new(176.,40.))).clicked(){self.select_board(id);}
                        if selected&&!pinned && bench::ghost(ui,"Pin in Waybar",!self.busy){self.owner_action(OwnerAction::Pin(id.clone()));}
                    }
                    if !registry.service_available{ui.label(RichText::new("User service unavailable").font(FontId::proportional(11.)).color(ERR));}
                    if bench::ghost(ui,"Add another board",!self.busy&&registry.service_available&&has_profiles){self.add_board();}
                }
                if bench::ghost(ui,"Refresh boards",!self.busy&&!self.ephemeral_ble){self.owner_action(OwnerAction::List);}
                ui.add_space(8.);ui.separator();ui.add_space(8.);
            }
            if let Some(path) = self.socket.clone() {
                bench::etch(ui, "MANAGEMENT LINK");
                ui.add_space(4.);
                let link_state = if self.monitoring { if connected { format!("{transport} · live") } else { "connecting…".into() } } else { "viewer stopped".into() };
                ui.label(RichText::new(link_state).font(bench::mono_bold(12.)).color(if connected{ACCENT}else{MUTED}));
                ui.label(RichText::new(if self.owner_state.as_ref().is_some_and(|o|o.enabled){"starts at login"}else{"not enabled at login"}).font(bench::mono(10.)).color(bench::FAINT));
                ui.add_space(6.);
                if self.monitoring {
                    if bench::ghost(ui,"Disconnect viewer",true) { self.disconnect(); }
                    if bench::ghost(ui,"Re-read layout",!self.busy) { self.clear_layout(); self.refresh_shared(); }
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
            } else if self.ephemeral_ble{
                bench::etch(ui, "BLUETOOTH · SESSION");
                ui.add_space(4.);
                if let Some(d)=self.selected.as_ref(){ui.label(RichText::new(&d.name).font(bench::display(13.)).color(INK));}
                if let Some(serial)=self.ephemeral_serial.as_ref(){ui.label(RichText::new(serial).font(bench::mono(10.)).color(MUTED));}
                ui.label(RichText::new("Read-only, this session.").font(FontId::proportional(11.)).color(MUTED));
                if bench::ghost(ui,"Disconnect",true){self.disconnect();}
            } else if self.helper.is_some()&&self.registry.as_ref().is_some_and(|r|!r.profiles.is_empty())&&self.owner_state.is_none()&&!self.adding_board{
                ui.label(RichText::new("Select an enrolled board above. Other owners keep running.").font(FontId::proportional(12.)).color(MUTED));
            } else if self.helper.is_some(){
                ui.label(RichText::new("First setup").font(bench::display(14.)).color(INK));
                ui.label(RichText::new("Choose a keyboard in the main panel.").font(FontId::proportional(11.)).color(MUTED));
            } else if self.launch_profile.is_some(){
                ui.label(RichText::new("The installed owner helper is required for this profile. No direct connection attempted.").font(FontId::proportional(11.)).color(ERR));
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
                    if ui.add_enabled(!self.busy && unique, egui::Button::new(RichText::new(label).font(FontId::proportional(12.)).color(if active{ACCENT}else{INK}))
                        .fill(if active{bench::LIME_DEEP}else{bench::PLATE_RAISE}).min_size(Vec2::new(176., 40.))).clicked() {
                        self.connect(device);
                    }
                    if !unique { ui.label(RichText::new("Duplicate name; disconnect the other board first.").font(FontId::proportional(10.)).color(ERR)); }
                }
                if self.devices.is_empty() {
                    ui.label(RichText::new(if self.busy { "Discovering devices…" } else { "No devices discovered." }).font(FontId::proportional(11.)).color(MUTED));
                }
            }
            });
        });
        // ---- Work surface: search · layers · plate · inspector · details --
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(18, 14))).show(ctx, |ui| {
            if self.needs_onboarding(){
                egui::ScrollArea::vertical().show(ui,|ui|{ui.set_max_width(560.);self.show_onboarding(ui);for e in &self.errors{ui.label(RichText::new(e).color(ERR));}});
                return;
            }
            let mut jump=false;
            let mut training_hit=None;
            if self.status.as_ref().is_some_and(|s|s.connected) {
                if let Some(reply)=&self.layout {
                    if let (Some(v),Some(k))=(reply.layout.as_ref().and_then(|l|l.variants.get(self.variant)),reply.keymap.as_ref()) {
                        self.search.ensure_index(self.variant,v,k);
                        if self.layout_stale {ui.label(RichText::new("Prior connection snapshot — Re-read layout to refresh search.").font(FontId::proportional(11.)).color(ERR));}
                        let compact_search = ui.available_width() < 820.0;
                        let product=self.selected.as_ref().map(|device|device.name.clone())
                            .or_else(||self.status.as_ref().and_then(|status|status.device.clone()));
                        let found = centered_work_area(ui, 1240.0, |ui| search_view(ui, &mut self.search, compact_search, v,product.as_deref(),self.training.hit.is_some()));
                        if let Some(hit)=found {
                            jump=true;
                            self.preview_layer=Some(hit.layer);
                            self.selected_key=Some((hit.layer,hit.row,hit.col));
                            training_hit=Some(hit);
                        }
                        ui.add_space(8.);
                    }
                }
            }
            if let Some(hit)=training_hit {self.request_training_route(hit,None);}
            if let Some(hit)=self.training.hit.clone() {
                let is_tap_hold=self.layout.as_ref().and_then(|reply|reply.keymap.as_ref())
                    .and_then(|keymap|keymap.action(hit.layer,hit.row,hit.col)).is_some_and(|action|action.get("TapHold").is_some());
                let (gesture,close)=training_panel(ui,&mut self.training,self.layout.as_ref().and_then(|reply|reply.keymap.as_ref()),is_tap_hold);
                if close {self.latest_route.fetch_add(1,Ordering::AcqRel);self.training=TrainingState::default();}
                else if let Some(gesture)=gesture {
                    if let Some(hit)=self.training.hit.clone(){self.request_training_route(hit,Some(gesture));}
                }
                ui.add_space(8.);
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                centered_work_area(ui, 1240.0, |ui| {
                let live = self.status.as_ref().filter(|s| s.connected);
                if let Some(reply) = self.layout.as_ref().filter(|_| live.is_some()) {
                    if self.layout_stale { ui.label(RichText::new("Prior connection snapshot · Re-read layout to refresh").font(FontId::proportional(11.)).color(ERR)); }
                    if let Some(layout) = &reply.layout {
                        let max = layout.variants.len().saturating_sub(1);
                        self.variant = self.variant.min(max);
                        // Layer strip: live dot vs browsed outline, never color alone.
                        let prev_spacing = ui.spacing().item_spacing;
                        let prev_pad = ui.spacing().button_padding;
                        ui.spacing_mut().item_spacing = Vec2::new(2., 4.);
                        ui.spacing_mut().button_padding = Vec2::new(5., 3.);
                        centered_work_area(ui, 1100.0, |ui| {
                            let spacing=ui.spacing().item_spacing.x;
                            let padding=ui.spacing().button_padding.x*2.0;
                            let mut widths=Vec::new();
                            if layout.variants.len()>1 {
                                widths.extend(layout.variants.iter().map(|variant|text_width(ui,&variant.name,FontId::proportional(12.))+padding));
                                widths.push(8.0);
                            } else if let Some(variant)=layout.variants.first() {
                                widths.push(text_width(ui,&variant.name,bench::mono(10.)));
                                widths.push(8.0);
                            }
                            if let Some(keymap)=&reply.keymap {
                                widths.push(text_width(ui,"Follow live",bench::mono(11.))+padding);
                                let active=live.and_then(|s|s.layer).unwrap_or(0);
                                for i in 0..keymap.layers.min(256) {
                                    let title=keymap.layer_names.get(i).map(String::as_str).filter(|s|!s.is_empty()).unwrap_or("");
                                    let title=if title.is_empty(){i.to_string()}else{title.to_owned()};
                                    let text=format!("{}{title}",if i==active{"• "}else{""});
                                    let font=if self.preview_layer==Some(i){bench::mono_bold(11.)}else{bench::mono(11.)};
                                    widths.push(text_width(ui,&text,font)+padding);
                                }
                            }
                            let group_width=widths.iter().sum::<f32>()+spacing*(widths.len().saturating_sub(1) as f32);
                            let available=ui.available_width();
                            let side=if available>=1098.0 {((available-group_width)*0.5).max(0.0)} else {0.0};
                            ui.horizontal_wrapped(|ui| {
                            ui.add_space(side);
                            if layout.variants.len() > 1 {
                                for (i, variant) in layout.variants.iter().enumerate() {
                                    if ui.selectable_label(self.variant == i, RichText::new(&variant.name).font(FontId::proportional(12.))).clicked() { self.variant = i; self.selected_key=None; }
                                }
                                ui.separator();
                            } else if let Some(v) = layout.variants.first() {
                                ui.label(RichText::new(&v.name).font(bench::mono(10.)).color(bench::FAINT));
                                ui.separator();
                            }
                            if let Some(keymap) = &reply.keymap {
                                let active = live.and_then(|s| s.layer).unwrap_or(0);
                                let follow_sel = self.preview_layer.is_none();
                                if ui.selectable_label(follow_sel, RichText::new("Follow live").font(bench::mono(11.)).color(if follow_sel{ACCENT}else{INK})).clicked() { self.preview_layer = None; self.selected_key=None; }
                                for i in 0..keymap.layers.min(256) {
                                    let title = keymap.layer_names.get(i).map(String::as_str).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| i.to_string());
                                    let browsed = self.preview_layer == Some(i);
                                    let is_live = i == active;
                                    let text = format!("{}{title}", if is_live { "• " } else { "" });
                                    let rt = RichText::new(text).font(if browsed{bench::mono_bold(11.)}else{bench::mono(11.)}).color(if browsed{ACCENT}else if is_live{INK}else{MUTED});
                                    if ui.selectable_label(browsed, rt).clicked() { self.preview_layer = Some(i); self.selected_key=None; }
                                }
                            }
                            });
                        });
                        ui.spacing_mut().item_spacing = prev_spacing;
                        ui.spacing_mut().button_padding = prev_pad;
                        ui.add_space(6.);
                        if let (Some(viewing),Some(keymap))=(self.preview_layer,reply.keymap.as_ref()) {
                            let live_layer=live.and_then(|s|s.layer);
                            let live_name=live_layer.map(|layer|layer_title(keymap,layer)).unwrap_or_else(||"not reported".into());
                            egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32,bench::ETCH_SOFT))
                                .inner_margin(egui::Margin::symmetric(10,5)).corner_radius(4).show(ui,|ui|{
                                    ui.horizontal_wrapped(|ui|{
                                        ui.label(RichText::new("PREVIEW ONLY").font(bench::mono_bold(10.)).color(ACCENT));
                                        ui.label(RichText::new(format!("Viewing L{viewing} {} · live on board {} · nothing is sent to the keyboard.",
                                            layer_title(keymap,viewing),live_layer.map(|layer|format!("L{layer} {live_name}")).unwrap_or_else(||"unknown".into())))
                                            .font(FontId::proportional(11.)).color(MUTED));
                                        let access=ui.add(egui::Button::new(RichText::new(format!("Find keys to L{viewing}")).font(bench::mono_bold(10.)))
                                            .min_size(Vec2::new(0.,26.)));
                                        if access.clicked(){
                                            self.search.query=format!("to:{viewing}");
                                            self.search.focus_pending=true;
                                        }
                                        access.on_hover_text("Find every key that activates this layer, across the whole board.");
                                    });
                                });
                            ui.add_space(6.);
                        }
                        if let Some(v) = layout.variants.get(self.variant) {
                            let layer=self.preview_layer.or_else(||live.and_then(|s|s.layer)).unwrap_or(0);
                            let selected=self.selected_key.filter(|(l,_,_)|*l==layer).map(|(_,r,c)|(r,c));
                            let matches:Vec<_>=if self.search.variant==Some(self.variant) {self.search.hits.iter().filter(|h|h.layer==layer).map(|h|(h.row,h.col)).collect()}else{Vec::new()};
                            let marks=route_marks(&self.training);
                            if let Some((r,c))=render_keyboard(ui,v,reply.keymap.as_ref(),layer,selected,&matches,jump,reply.device.as_deref(),&marks) {
                                self.selected_key=Some((layer,r,c));
                            }
                            ui.add_space(8.);
                            // Contextual inspector for the selected physical key.
                            if let Some((l,r,c))=self.selected_key.filter(|(l,_,_)|*l==layer) {
                                if let Some(k)=&reply.keymap {
                                    #[cfg(target_os="linux")]
                                    let edit_position=u8::try_from(l).ok().zip(u8::try_from(r).ok()).zip(u8::try_from(c).ok())
                                        .map(|((layer,row),col)|editor_state::Position{layer,row,col});
                                    #[cfg(target_os="linux")]
                                    let edit_ready=edit_position.is_some_and(|position|self.editor_selection(position).is_some())&&!self.editor.active();
                                    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32,bench::ETCH_SOFT)).inner_margin(egui::Margin::same(12)).corner_radius(6).show(ui,|ui|{
                                        ui.horizontal(|ui|{
                                            inspector_cap(ui, &face_at(k,l,r,c));
                                            ui.add_space(10.);
                                            ui.vertical(|ui|{
                                                ui.label(RichText::new(format!("{}  ·  L{} {}",face_at(k,l,r,c),l,layer_title(k,l))).font(bench::display(16.)).color(ACCENT));
                                                ui.label(RichText::new(format!("Row {r} / Col {c}  ·  {}",k.label(l,r,c).unwrap_or("Unavailable"))).font(bench::mono(11.)).color(MUTED));
                                                #[cfg(target_os="linux")]
                                                let safety_copy=if edit_ready {
                                                    "Preview only — no write is sent until the guarded edit flow confirms your proposal."
                                                } else {
                                                    "Read-only preview. Editing needs a manually started, identity-bound USB owner and fresh locked capture."
                                                };
                                                #[cfg(not(target_os="linux"))]
                                                let safety_copy="Read-only preview — this platform does not expose the guarded edit flow.";
                                                ui.label(RichText::new(safety_copy).font(FontId::proportional(11.)).color(MUTED));
                                            });
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                                #[cfg(target_os="linux")] {
                                                    let response=ui.add_enabled(edit_ready,egui::Button::new(RichText::new("Edit this key").font(bench::display(13.)).color(if edit_ready{bench::LIME_INK}else{MUTED}))
                                                        .fill(if edit_ready{ACCENT}else{bench::PLATE_RAISE}).min_size(Vec2::new(0.,36.)));
                                                    if response.clicked(){open_edit=edit_position;}
                                                    response.on_disabled_hover_text("Read-only unless a manually started, identity-bound USB edit owner supplies a fresh locked physical capture.");
                                                }
                                            });
                                        });
                                    });
                                }
                            } else {
                                ui.label(RichText::new("Select a key on the board — or search any layer (Ctrl+F).").font(FontId::proportional(12.)).color(bench::FAINT));
                            }
                        }
                    } else { ui.label(RichText::new("Device did not return a layout.").font(FontId::proportional(12.)).color(MUTED)); }
                } else {
                    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0_f32,bench::ETCH_SOFT)).corner_radius(8).inner_margin(egui::Margin::same(22)).show(ui, |ui| {
                        ui.set_min_width((ui.available_width()-12.).max(1.));
                        ui.label(RichText::new("No live layout").font(bench::display(20.)).color(INK));
                        ui.label(RichText::new("The board appears here when the selected device reports its actual geometry and keymap.").font(FontId::proportional(12.)).color(MUTED));
                        ui.label(RichText::new(if self.busy { "Waiting for the read-only device response…" } else { "Cross-layer search unlocks with a live keymap." }).font(FontId::proportional(12.)).color(ACCENT));
                    });
                }
                if let Some(e) = &self.layout_error { ui.label(RichText::new(format!("Layout: {e}")).font(FontId::proportional(11.)).color(ERR)); }
                if let Some(e) = self.status.as_ref().and_then(|s| s.error.as_ref()) { ui.label(RichText::new(e).font(FontId::proportional(12.)).color(ERR)); }
                for e in &self.errors { ui.label(RichText::new(e).font(FontId::proportional(11.)).color(ERR)); }
                ui.add_space(12.);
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
            if let Some(pos)=open_edit {self.open_editor(pos);}
            self.show_editor(ctx);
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
fn main() -> eframe::Result<()> {
    let (backend, socket,profile) = match parse_launch(std::env::args_os().skip(1).collect()) {
        Ok(args) => args,
        Err(e) => { eprintln!("{e}\nUsage: rmk-desktop [--backend PATH] [--socket PATH | --profile ID]"); std::process::exit(2); }
    };
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default()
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
            Event::InvalidStatus(g,e)=>format!("InvalidStatus({g}, {e})"),
            Event::Ended(g)=>format!("Ended({g})"),
            Event::Layout(g,r)=>format!("Layout({g}, {:?})",r.as_ref().map(|l|l.connected)),
            Event::SharedLayout(g,id,r)=>format!("SharedLayout({g}, {id}, {:?})",r.as_ref().map(|l|l.connected)),
            #[cfg(target_os="linux")]
            Event::Edit(g,id,r)=>format!("Edit({g}, {id}, {})",r.is_ok()),
            Event::Devices(g,_)=>format!("Devices({g})"),
            Event::Owner(g,_)=>format!("Owner({g})"),Event::Registry(g,_)=>format!("Registry({g})"),
            Event::Route(id,result)=>format!("Route({id}, {})",result.is_ok()),
        }
    }
    fn test_viewer()->(Desktop,Receiver<Request>){
        let (tx,requests)=mpsc::channel();
        let (_events,rx)=mpsc::channel();
        let d=Desktop{tx,rx,worker:None,epoch:Arc::new(AtomicU64::new(1)),generation:1,devices:vec![],errors:vec![],
            selected:None,socket:Some("/tmp/test-owner.sock".into()),shared_identity:None,announced_owner:None,latest_refresh:Arc::new(AtomicU64::new(0)),helper:None,owner_state:None,
            registry:None,selected_profile:None,expected_profile:None,pending_enrollment:None,launch_profile:None,adding_board:false,enrollment_alias:String::new(),
            enrollment_usb:None,enrollment_ble:None,enrollment_confirmed:false,ephemeral_ble:false,ephemeral_serial:None,refresh_seq:0,pending_refresh:None,
            status:None,layer_usage:analytics::LayerUsage::default(),agent_cli:None,agent_schema:None,route_tx:_events.clone(),latest_route:Arc::new(AtomicU64::new(0)),route_seq:0,training:TrainingState::default(),maintenance:maintenance::PanelState::default(),layout:None,layout_error:None,layout_stale:false,busy:false,monitoring:true,variant:0,
            preview_layer:None,search:SearchState::default(),selected_key:None,
            #[cfg(target_os="linux")]
            editor:editor_dialog::Dialog::default(),
            #[cfg(target_os="linux")]
            editor_layout_revision:0,
            #[cfg(target_os="linux")]
            editor_highlight:None,
        };
        (d,requests)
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
        // Even identical matrix coordinates in an alternate displayed geometry
        // must not be eligible for a default-physical bound edit.
        let mut alternate=layout.clone();alternate["layout"]["variants"].as_array_mut().unwrap().push(layout["layout"]["variants"][0].clone());
        d.layout=Some(serde_json::from_value(alternate).unwrap());d.variant=1;
        assert!(d.editor_selection(p).is_none());d.variant=0;
        d.layout=Some(serde_json::from_value(layout.clone()).unwrap());
        assert!(d.editor_selection(editor_state::Position{col:1,..p}).is_none());
        d.status.as_mut().unwrap().guarded_single_hid_enabled=Some(false);
        assert!(d.editor_selection(p).is_none());
        d.status.as_mut().unwrap().guarded_single_hid_enabled=Some(true);
        d.layout.as_mut().unwrap().capture_id=None;assert!(d.editor_selection(p).is_none());
        d.layout=Some(serde_json::from_value(layout.clone()).unwrap());
        d.layout.as_mut().unwrap().edit_session.as_mut().unwrap().instance="23".repeat(16);
        assert!(d.editor_selection(p).is_none());
        d.layout=Some(serde_json::from_value(layout).unwrap());d.layout_stale=true;
        assert!(d.editor_selection(p).is_none());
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
    fn terminal_stream_events_clear_live_and_cancel_pending_layout(){
        for invalid in [true,false] {
            let (mut d,requests)=test_viewer();
            let (events,rx)=mpsc::channel();d.rx=rx;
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
            let (tx,requests)=mpsc::channel();let (events,rx)=mpsc::channel();
            let epoch=Arc::new(AtomicU64::new(1));let e=epoch.clone();
            let executable=path.clone();
            let w=thread::spawn(move||worker(executable,requests,events,e,Arc::new(AtomicU64::new(0)),egui::Context::default()));
            tx.send(Request::Connect(1,Target::Shared("/tmp/test-owner.sock".into()))).unwrap();
            let observed=rx.recv_timeout(Duration::from_secs(5)).expect("fixture status within 5s");
            assert!(matches!(&observed,Event::Status(1,_)),"unexpected fixture event: {}",event_description(&observed));
            let terminal=rx.recv_timeout(Duration::from_secs(5)).unwrap();
            if invalid{assert!(matches!(terminal,Event::InvalidStatus(1,_)));}else{assert!(matches!(terminal,Event::Ended(1)));}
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
            owner_identity:Some(serial.into()),service_available:true,active:true,enabled:true,socket:Some(socket.into()),error:None,socket_recovery:None}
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
            Request::Owner(n,_,OwnerAction::ProfileStatus(id))=>{assert_eq!(n,g);assert_eq!(id,"board-0123456789ab");},
            _=>panic!("expected profile status")
        }
        d.apply_owner_state(Ok(registry_profile("board-0123456789ab","rynk:two","/tmp/tmk-rmk/board-0123456789ab.sock")));
        assert!(matches!(requests.try_recv().unwrap(),Request::Connect(_,Target::Shared(path)) if path==PathBuf::from("/tmp/tmk-rmk/board-0123456789ab.sock")));
        d.apply_shared_status(enrolled_status("rynk:two",1,"ble"));
        let _=requests.try_recv();
        d.select_board("default");
        assert!(d.layout.is_none()&&d.status.is_none());
        assert!(matches!(requests.try_recv().unwrap(),Request::Stop));
        assert!(matches!(requests.try_recv().unwrap(),Request::Owner(_,_,OwnerAction::ProfileStatus(id)) if id=="default"));
        d.apply_owner_state(Ok(registry_profile("default","rynk:one","/tmp/tmk-rmk/status.sock")));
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
        assert!(matches!(requests.try_recv().unwrap(),Request::Owner(_,_,OwnerAction::List)));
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
        d.apply_shared_layout(1,Ok(enrolled_layout("rynk:two",1,"usb")));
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
            raw_label:"Single(Key(Hid(Enter)))".into(),access_target:None,access_name:None,rank:0});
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
        let (tx,requests)=mpsc::channel(); let (events,rx)=mpsc::channel();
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
        let (tx,requests)=mpsc::channel(); let (events,rx)=mpsc::channel();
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
        let (tx,requests)=mpsc::channel();let (events,rx)=mpsc::channel();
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
        let (tx,requests)=mpsc::channel();let (events,rx)=mpsc::channel();
        let epoch=Arc::new(AtomicU64::new(1));let other=Arc::clone(&epoch);
        let path=backend.path.clone();
        let child=thread::spawn(move||worker(path,requests,events,other,Arc::new(AtomicU64::new(0)),egui::Context::default()));
        let d=Device{name:"fixture_2".into(),transport:"ble".into(),paired:Some(true),ble_id:Some("os-id".into()),..Default::default()};
        tx.send(Request::Connect(1,Target::PairedBle(d,helper.path.clone()))).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::InvalidStatus(1,e) if e.contains("already configured or in use")));
        tx.send(Request::Shutdown).unwrap();child.join().unwrap();
    }

}
