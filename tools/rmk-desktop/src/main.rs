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

const BG: Color32 = Color32::from_rgb(17, 19, 22);
const PANEL: Color32 = Color32::from_rgb(24, 27, 31);
const INK: Color32 = Color32::from_rgb(232, 234, 231);
const MUTED: Color32 = Color32::from_rgb(149, 159, 163);
const ACCENT: Color32 = Color32::from_rgb(213, 242, 90);
const ERR: Color32 = Color32::from_rgb(255, 151, 126);

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct Device {
    name: String,
    transport: String,
}
impl Device {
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
#[derive(Default, Debug, Deserialize)]
struct Status {
    connected: bool,
    device: Option<String>,
    transport: Option<String>,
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
}
impl Target {
    fn backend_args(&self) -> Result<Vec<&str>, String> {
        match self {
            Self::Direct(d) if d.supported() => Ok(vec!["--transport", d.transport.as_str(), "--device", d.name.as_str(), "--exact-device"]),
            Self::Direct(_) => Err("Unsupported device transport".into()),
            Self::Shared(path) => Ok(vec!["--socket", path.to_str().ok_or("Shared socket path must be UTF-8")?]),
        }
    }
}
enum Request {
    Discover(u64),
    Connect(u64, Target),
    Stop,
    Shutdown,
}
enum Event {
    Devices(u64, Result<Discovery, String>),
    Layout(u64, Result<LayoutReply, String>),
    Status(u64, Status),
    Error(u64, String),
    Ended(u64),
}

// A single serial worker owns all backend process lifetimes. No second USB
// claimant exists: layout process is reaped before the watch child starts.
fn capture(backend: &PathBuf, args: &[&str], timeout: Duration, epoch: &AtomicU64, generation: u64) -> Result<String, String> {
    if epoch.load(Ordering::Acquire) != generation { return Err("Request cancelled".into()); }
    let mut child = Command::new(backend).args(args)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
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
            Ok(None) if started.elapsed() < timeout && epoch.load(Ordering::Acquire) == generation => thread::sleep(Duration::from_millis(30)),
            Ok(None) => { let _ = child.kill(); let _ = child.wait(); break None; }
            Err(e) => { let _ = child.kill(); let _ = child.wait(); return Err(e.to_string()); }
        }
    };
    let bytes = out.join().map_err(|_| "Backend reader failed")?.map_err(|e| e.to_string())?;
    let errors = err.join().map_err(|_| "Backend reader failed")?.map_err(|e| e.to_string())?;
    let Some(status) = status else { return Err(if epoch.load(Ordering::Acquire) != generation { "Request cancelled".into() } else { "rmk-status request timed out".into() }); };
    if !status.success() {
        return Err(format!("rmk-status {status}: {}", String::from_utf8_lossy(&errors).trim()));
    }
    String::from_utf8(bytes).map_err(|e| format!("Backend output is not UTF-8: {e}"))
}
fn stop(child: &mut Option<(u64, Child)>) {
    if let Some((_, mut c)) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}
fn worker(backend: PathBuf, requests: Receiver<Request>, events: Sender<Event>, epoch: Arc<AtomicU64>) {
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
            Ok(Request::Connect(generation, target)) => {
                if epoch.load(Ordering::Acquire) != generation { continue; }
                stop(&mut child);
                let shared = match target.backend_args() {
                    Ok(args) => args,
                    Err(e) => { let _ = events.send(Event::Error(generation, e)); continue; }
                };
                // In shared mode both children are subscribers only; neither
                // opens a device, spawns an owner or issues --stop.
                let mut args = shared.to_vec();
                args.push("--layout");
                let layout = capture(&backend, &args, Duration::from_secs(45), &epoch, generation)
                    .and_then(|s| serde_json::from_str::<LayoutReply>(&s).map_err(|e| e.to_string()));
                if epoch.load(Ordering::Acquire) != generation { continue; }
                let _ = events.send(Event::Layout(generation, layout));
                let result = Command::new(&backend).args(shared).arg("--watch")
                    .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
                match result {
                    Ok(mut c) => {
                        let stdout = c.stdout.take().expect("piped stdout");
                        let stderr = c.stderr.take().expect("piped stderr");
                        let tx = events.clone();
                        thread::spawn(move || {
                            for line in BufReader::new(stdout).lines() {
                                match line {
                                    Ok(line) => match serde_json::from_str::<Status>(&line) {
                                        Ok(s) => { if tx.send(Event::Status(generation, s)).is_err() { break; } }
                                        Err(e) => { let _ = tx.send(Event::Error(generation, format!("Invalid status JSON: {e}"))); }
                                    },
                                    Err(e) => { let _ = tx.send(Event::Error(generation, e.to_string())); break; }
                                }
                            }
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
    status: Option<Status>,
    layout: Option<LayoutReply>,
    layout_error: Option<String>,
    layout_stale: bool,
    busy: bool,
    monitoring: bool,
    variant: usize,
    preview_layer: Option<usize>,
    search: String,
    search_cursor: usize,
    selected_key: Option<(usize,usize,usize)>,
}
impl Desktop {
    fn new(backend: PathBuf, socket: Option<PathBuf>) -> Self {
        let (tx, requests) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let epoch = Arc::new(AtomicU64::new(0));
        let worker_epoch = Arc::clone(&epoch);
        let worker = Some(thread::spawn(move || worker(backend, requests, events, worker_epoch)));
        let mut this = Self { tx, rx, worker, epoch, generation: 0, devices: Vec::new(), errors: Vec::new(),
            selected: None, socket, status: None, layout: None, layout_error: None, layout_stale: false, busy: false,
            monitoring: false, variant: 0, preview_layer: None, search: String::new(), search_cursor: 0, selected_key: None };
        if this.socket.is_some() { this.connect_shared(); } else { this.discover(); }
        this
    }
    fn reset_session(&mut self) {
        self.generation += 1;
        self.epoch.store(self.generation, Ordering::Release);
        self.status = None;
        self.layout = None;
        self.layout_error = None;
        self.layout_stale = false;
        self.errors.clear();
        self.preview_layer = None;
        self.search.clear();
        self.search_cursor = 0;
        self.selected_key = None;
        self.busy = false;
        self.monitoring = false;
    }
    fn discover(&mut self) {
        if self.socket.is_some() { return; }
        self.reset_session();
        self.selected = None;
        self.busy = true;
        self.devices.clear();
        let _ = self.tx.send(Request::Discover(self.generation));
    }
    fn connect(&mut self, d: Device) {
        if self.socket.is_some() { return; }
        self.reset_session();
        self.selected = Some(d.clone());
        self.busy = true;
        self.monitoring = true;
        let _ = self.tx.send(Request::Connect(self.generation, Target::Direct(d)));
    }
    fn connect_shared(&mut self) {
        let Some(path) = self.socket.clone() else { return; };
        self.reset_session();
        self.selected = None;
        self.busy = true;
        self.monitoring = true;
        let _ = self.tx.send(Request::Connect(self.generation, Target::Shared(path)));
    }
    // The owner gives actual product + transport, not a local discovery
    // selection. Bind both live streams to the same exact reported identity.
    fn accept_identity(&mut self, name: Option<&str>, transport: Option<&str>) -> bool {
        if self.socket.is_none() {
            return self.selected.as_ref().is_some_and(|d| d.matches_product(name, transport));
        }
        let (Some(name), Some(transport)) = (name, transport) else { return false; };
        let d = Device { name: name.into(), transport: transport.into() };
        if !d.supported() { return false; }
        if let Some(previous) = &self.selected { return *previous == d; }
        self.selected = Some(d);
        true
    }
    fn disconnect(&mut self) {
        self.reset_session();
        self.selected = None;
        let _ = self.tx.send(Request::Stop);
    }
    fn drain(&mut self) {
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
                        Ok(r) if r.connected && self.accept_identity(r.device.as_deref(), r.transport.as_deref()) => {
                            self.variant = r.layout.as_ref().map_or(0, |l| l.default_variant);
                            self.layout = Some(r);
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
                Event::Status(g, status) if g == self.generation => {
                    self.busy = false;
                    if status.connected && !self.accept_identity(status.device.as_deref(), status.transport.as_deref()) {
                        self.reset_session();
                        self.errors.push("Monitor returned a different device identity. Monitor stopped.".into());
                        let _ = self.tx.send(Request::Stop);
                    } else {
                        if !status.connected && self.layout.is_some() { self.layout_stale = true; }
                        self.status = Some(status);
                    }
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
// Only real coordinates from the chosen layout are indexed; unused matrix
// cells are never returned. The search is local and never changes firmware.
fn search_keymap(variant:&Variant,keymap:&Keymap,query:&str)->Vec<SearchHit> {
    let q=query.trim().to_ascii_lowercase();
    if q.is_empty() {return Vec::new();}
    let terms:Vec<_>=q.split_whitespace().collect();
    let mut positions:Vec<_>=variant.keys.iter().map(|k|(k.row,k.col)).collect();
    positions.sort_unstable(); positions.dedup();
    let mut out=Vec::new();
    for layer in 0..keymap.layers.min(256) {
        let name=layer_title(keymap,layer);
        let layer_lower=name.to_ascii_lowercase();
        let layer_number=format!("l{layer}");
        for &(row,col) in &positions {
            let Some(raw)=keymap.label(layer,row,col) else {continue;};
            let face=face_at(keymap,layer,row,col);
            let face_lower=face.to_ascii_lowercase();
            let raw_lower=raw.to_ascii_lowercase();
            // Single-character queries use whole HID/face tokens; searching A
            // must not match every "Tap" or "Layer" debug wrapper.
            let one=|term:&str| {
                let term=match term {
                    "return"=>"enter", "spacebar"=>"space", "escape"=>"esc",
                    "backspace"=>"bksp", "control"=>"ctrl", "super"|"command"|"cmd"|"win"=>"gui",
                    "option"=>"alt", _=>term,
                };
                let words=|v:&str|v.split(|c:char|!c.is_ascii_alphanumeric()).any(|w|w==term);
                if term.len()==1 {face_lower==term || words(&face_lower) || words(&raw_lower)}
                else {face_lower.contains(term)||raw_lower.contains(term)}
            };
            let action_matches=|term:&str| if term.contains('+')&&term!="+" {
                term.split('+').all(|p|!p.is_empty()&&one(p))
            } else {one(term)};
            let matches=terms.iter().all(|&term| {
                if let Some(v)=term.strip_prefix("layer:") {
                    !v.is_empty()&&(layer_lower.contains(v)||layer_number==v||layer.to_string()==v)
                } else if let Some(v)=term.strip_prefix("key:") { !v.is_empty()&&action_matches(v) }
                else if let Some(v)=term.strip_prefix("row:") { v.parse::<usize>().ok()==Some(row) }
                else if let Some(v)=term.strip_prefix("col:") { v.parse::<usize>().ok()==Some(col) }
                else {action_matches(term)|| (term.len()>1&&(layer_lower.contains(term)||layer_number==term))}
            });
            if matches {
                let rank=if face_lower==q {0} else if face_lower.starts_with(&q) {1} else {2};
                out.push(SearchHit{layer,row,col,face,layer_name:name.clone(),raw_label:raw.into(),rank});
            }
        }
    }
    out.sort_by_key(|h|(h.layer,h.rank,h.row,h.col));
    out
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
    let width = ui.available_width().max(1.0);
    let scale = ((width - 30.0).max(1.) / bounds.width().max(0.1)).min(52.0);
    let height = bounds.height() * scale + 36.0;
    let (space, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    if jump {ui.scroll_to_rect(space,Some(egui::Align::Center));}
    let p = ui.painter_at(space);
    let origin = space.center() - bounds.center().to_vec2() * scale;
    let map = |xy: Pos2| origin + xy.to_vec2() * scale;
    for (key, a, b) in keys {
        let label = keymap.and_then(|k| k.label(layer, key.row, key.col)).unwrap_or("—");
        let raw = keymap.and_then(|k| k.action(layer,key.row,key.col));
        let face = raw.and_then(key_action_label).unwrap_or_else(||label.into());
        let pos=(key.row,key.col);
        let focused=selected==Some(pos);
        let matched=matches.contains(&pos);
        let shape = |r: [Pos2; 4]| {
            let center = r.iter().fold(Vec2::ZERO, |a, p| a + p.to_vec2()) / 4.0;
            let pts: Vec<Pos2> = r.map(|p| map((center + (p.to_vec2()-center)*0.92).to_pos2())).to_vec();
            let (fill,stroke)=if focused {(Color32::from_rgb(70,86,37),Stroke::new(2.5,ACCENT))}
                else if matched {(Color32::from_rgb(49,59,35),Stroke::new(1.5,ACCENT))}
                else {(Color32::from_rgb(42,47,50),Stroke::new(1.,Color32::from_rgb(70,77,79)))};
            Shape::convex_polygon(pts,fill,stroke)
        };
        p.add(shape(a));
        if let Some(b) = b { p.add(shape(b)); }
        let center = map(Pos2::new(key.rect.x, key.rect.y));
        let face=compact(&face);
        let max_font=(key.rect.w*scale*0.8)/(face.chars().count().max(1) as f32*0.64);
        let font=(scale*0.24).min(max_font).clamp(6.,13.);
        p.text(center, egui::Align2::CENTER_CENTER, face, FontId::monospace(font), INK);
        let key_box = Rect::from_points(&a.map(map));
        let response=ui.interact(key_box,ui.id().with((key.row,key.col)),egui::Sense::click())
            .on_hover_text(format!("Row {} · Col {}\n{}{}",key.row,key.col,label,
                raw.map(|v|format!("\n{v}")).unwrap_or_default()));
        if response.clicked() {picked=Some(pos);}
    }
    picked
}
fn search_view(ui:&mut egui::Ui,variant:&Variant,keymap:&Keymap,query:&mut String,cursor:&mut usize) -> (Vec<SearchHit>,Option<SearchHit>) {
    let ctx=ui.ctx().clone();
    let field_id=egui::Id::new("cross-layer-search");
    let focused=ctx.memory(|m|m.has_focus(field_id));
    // Consume navigation before TextEdit interprets Enter/arrow keys.
    let (jump,next,prev,clear,focus)=ctx.input_mut(|i|(
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::Enter),
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown),
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp),
        focused&&i.consume_key(egui::Modifiers::NONE,egui::Key::Escape),
        i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND,egui::Key::F))
    ));
    let mut chosen=None;
    let hits=egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(12)).corner_radius(8).show(ui,|ui|{
        ui.horizontal(|ui|{
            ui.label(RichText::new("FIND ANY KEY").small().strong().color(ACCENT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                ui.label(RichText::new("Ctrl+F · ↑↓ · Enter").small().color(MUTED));
            });
        });
        let mut changed=clear;
        if clear {query.clear();}
        ui.horizontal(|ui|{
            let response=ui.add(egui::TextEdit::singleline(query)
                .id(field_id).hint_text("Search all layers… e.g. return, layer:symbols, key:a")
                .desired_width((ui.available_width()-58.).max(100.)));
            changed|=response.changed();
            if focus {response.request_focus();}
            if ui.add_enabled(!query.is_empty(),egui::Button::new("Clear")).clicked() {query.clear();changed=true;response.request_focus();}
        });
        if changed {*cursor=0;}
        let hits=search_keymap(variant,keymap,query);
        if query.trim().is_empty() {
            ui.label(RichText::new("Action, key face, layer, or matrix coordinates · Try ctrl+a or row:3 col:4").small().color(MUTED));
        } else {
            ui.label(RichText::new(format!("{} matches across {} layers",hits.len(),
                hits.iter().map(|h|h.layer).collect::<std::collections::BTreeSet<_>>().len())).small().color(MUTED));
            if hits.is_empty() {ui.label("No matching keys. Try fewer search terms.");}
            else {
                let shown=hits.len().min(250);
                *cursor=(*cursor).min(shown-1);
                if next {*cursor=(*cursor+1).min(shown-1);}
                if prev {*cursor=cursor.saturating_sub(1);}
                if jump {chosen=Some(hits[*cursor].clone());}
                egui::ScrollArea::vertical().id_salt("search-results").max_height(160.).show(ui,|ui|{
                    let mut last_layer=None;
                    for (i,hit) in hits.iter().take(shown).enumerate() {
                        if last_layer!=Some(hit.layer) {
                            ui.label(RichText::new(format!("L{}  {}",hit.layer,hit.layer_name)).small().strong().color(ACCENT));
                            last_layer=Some(hit.layer);
                        }
                        ui.push_id(i,|ui|{
                            let text=format!("{:<12} R{} C{}  ·  {}",compact(&hit.face),hit.row,hit.col,hit.raw_label);
                            let r=ui.add_sized([ui.available_width(),24.],egui::Button::new(RichText::new(text).monospace()).selected(i==*cursor));
                            if r.clicked(){*cursor=i;chosen=Some(hit.clone());}
                            if i==*cursor&&(next||prev) {r.scroll_to_me(Some(egui::Align::Center));}
                            r.on_hover_text(&hit.raw_label);
                        });
                    }
                });
                if shown<hits.len(){ui.label(RichText::new("Showing first 250 matches; refine the query.").small().color(MUTED));}
            }
        }
        hits
    }).inner;
    (hits,chosen)
}
fn metric(ui: &mut egui::Ui, title: &str, value: String) {
    egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(14)).corner_radius(10).show(ui, |ui| {
        ui.set_min_width(118.);
        ui.label(RichText::new(title).size(11.).color(MUTED));
        ui.label(RichText::new(value).size(25.).strong().color(INK));
    });
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain();
        ctx.request_repaint_after(Duration::from_millis(150));
        egui::TopBottomPanel::top("masthead").frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(18))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("tmk").size(31.).strong().color(ACCENT));
                ui.separator();
                ui.vertical(|ui| {
                    ui.label(RichText::new("DEVICE WORKBENCH").small().strong().color(INK));
                    ui.label(RichText::new(if self.socket.is_some() { "RYNK / SHARED / READ-ONLY" } else { "RYNK / READ-ONLY" }).monospace().small().color(MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (label, color) = if self.status.as_ref().is_some_and(|s| s.connected) { ("●  LIVE", ACCENT) }
                        else if self.busy { ("●  WORKING", MUTED) } else { ("○  OFFLINE", MUTED) };
                    ui.label(RichText::new(label).monospace().strong().color(color));
                });
            });
        });
        egui::SidePanel::left("devices").resizable(false).default_width(238.).frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(16))).show(ctx, |ui| {
            if let Some(path) = self.socket.clone() {
                ui.label(RichText::new("01 / SHARED OWNER").small().strong().color(MUTED));
                ui.add_space(12.);
                ui.label(RichText::new(path.display().to_string()).small().monospace().color(MUTED));
                if self.monitoring {
                    if ui.button("Disconnect viewer").clicked() { self.disconnect(); }
                    if ui.add_enabled(!self.busy, egui::Button::new("Re-read layout")).clicked() { self.connect_shared(); }
                } else if ui.button("Reconnect to owner").clicked() { self.connect_shared(); }
                if let Some(d) = &self.selected {
                    ui.add_space(12.);
                    ui.label(RichText::new(format!("{} · {}", d.name, d.transport.to_uppercase())).strong().color(INK));
                } else if let Some(owner) = self.status.as_ref().and_then(|s| s.device.as_ref()) {
                    ui.label(RichText::new(format!("Owner selected: {owner}")).color(MUTED));
                }
                ui.add_space(14.);
                ui.separator();
                ui.label(RichText::new("The owner stays running. Waybar may subscribe to this same socket. This viewer never claims USB/BLE.").small().color(MUTED));
            } else {
            ui.label(RichText::new("01 / DEVICES").small().strong().color(MUTED));
            ui.add_space(12.);
            let scan = ui.add_enabled(!self.busy, egui::Button::new("Scan devices"));
            if scan.clicked() { self.discover(); }
            if self.monitoring && ui.button("Disconnect").clicked() { self.disconnect(); }
            if let Some(d) = self.selected.clone() {
                if ui.add_enabled(!self.busy, egui::Button::new("Re-read layout")).clicked() { self.connect(d); }
            }
            ui.add_space(12.);
            for device in self.devices.clone() {
                let active = self.selected.as_ref() == Some(&device);
                let label = format!("{}\n{}", device.name, device.transport.to_uppercase());
                let unique = self.devices.iter().filter(|x| *x == &device).count() == 1;
                if ui.add_enabled(!self.busy && unique, egui::Button::new(label).selected(active).min_size(Vec2::new(195., 48.))).clicked() {
                    self.connect(device);
                }
                if !unique { ui.label(RichText::new("Duplicate device name; disconnect the other board first.").small().color(ERR)); }
            }
            if self.devices.is_empty() {
                ui.label(RichText::new(if self.busy { "Discovering devices…" } else { "No devices discovered." }).color(MUTED));
            }
            ui.add_space(14.);
            ui.separator();
            ui.label(RichText::new("USB monitor is exclusive. Stop Waybar before connecting here.").small().color(MUTED));
            }
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(24))).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let live = self.status.as_ref().filter(|s| s.connected);
                let title = self.selected.as_ref().map(|d| d.name.as_str()).unwrap_or(if self.socket.is_some() { "Shared keyboard" } else { "Find your keyboard" });
                ui.heading(RichText::new(title).size(32.).strong().color(INK));
                ui.label(RichText::new(if self.socket.is_some() { "Read-only view of the selected local owner · No direct device claim." } else if self.selected.is_some() { "Device overview · Nothing is written to the board." } else { "Connect a USB keyboard or an already-connected Bluetooth device." }).color(MUTED));
                ui.add_space(18.);
                ui.horizontal_wrapped(|ui| {
                    metric(ui, "ACTIVE LAYER", live.and_then(|s| s.layer_name.clone().or_else(|| s.layer.map(|n| n.to_string()))).unwrap_or("—".into()));
                    metric(ui, "TYPING / WPM", live.and_then(|s| s.wpm).map(|n| n.to_string()).unwrap_or("—".into()));
                    metric(ui, "BATTERY", live.and_then(|s| s.battery_percent).map(|n| format!("{n}%")).unwrap_or("—".into()));
                    metric(ui, "PROFILE", live.and_then(|s| s.profile).map(|n| format!("BT{n}")).unwrap_or("—".into()));
                });
                if let Some(s) = live {
                    let v = |x: &Option<String>| x.clone().unwrap_or("—".into());
                    ui.label(RichText::new(format!("Transport  {}  ·  Preferred  {}  ·  Charge  {}  ·  Connected/Bonded  {}/{}",
                        v(&s.active_transport), v(&s.preferred_transport), v(&s.charge_state),
                        s.connected_profiles.map(|x| x.to_string()).unwrap_or("—".into()),
                        s.bonded_profiles.map(|x| x.to_string()).unwrap_or("—".into()))).small().color(MUTED));
                    ui.label(RichText::new(format!("Sleep: {}  ·  Caps: {}  ·  Num: {}  ·  Scroll: {}",
                        s.sleeping.map(|v| if v {"asleep"} else {"awake"}).unwrap_or("—"),
                        s.leds.as_ref().map(|x| if x.caps_lock {"on"} else {"off"}).unwrap_or("—"),
                        s.leds.as_ref().map(|x| if x.num_lock {"on"} else {"off"}).unwrap_or("—"),
                        s.leds.as_ref().map(|x| if x.scroll_lock {"on"} else {"off"}).unwrap_or("—"))).small().color(MUTED));
                }
                ui.add_space(24.);
                ui.label(RichText::new("02 / KEYMAP").small().strong().color(MUTED));
                if let Some(reply) = self.layout.as_ref().filter(|_| live.is_some()) {
                    if self.layout_stale { ui.label(RichText::new("Prior connection snapshot · Re-read layout to refresh").small().color(ERR)); }
                    if let Some(layout) = &reply.layout {
                        let max = layout.variants.len().saturating_sub(1);
                        self.variant = self.variant.min(max);
                        ui.horizontal_wrapped(|ui| {
                            for (i, variant) in layout.variants.iter().enumerate() {
                                if ui.selectable_label(self.variant == i, &variant.name).clicked() { self.variant = i; self.selected_key=None; self.search_cursor=0; }
                            }
                            if let Some(keymap) = &reply.keymap {
                                let active = live.and_then(|s| s.layer).unwrap_or(0);
                                if ui.selectable_label(self.preview_layer.is_none(), "Follow live").clicked() { self.preview_layer = None; self.selected_key=None; }
                                for i in 0..keymap.layers.min(256) {
                                    let title = keymap.layer_names.get(i).map(String::as_str).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| i.to_string());
                                    if ui.selectable_label(self.preview_layer == Some(i), title).clicked() { self.preview_layer = Some(i); self.selected_key=None; }
                                }
                                ui.label(RichText::new(format!("Layer {active} active")).small().color(ACCENT));
                            }
                        });
                        if let Some(v) = layout.variants.get(self.variant) {
                            let mut hits=Vec::new();
                            let mut jump=false;
                            if let Some(keymap)=&reply.keymap {
                                let (results,chosen)=search_view(ui,v,keymap,&mut self.search,&mut self.search_cursor);
                                hits=results;
                                if let Some(hit)=chosen {
                                    jump=true;
                                    self.preview_layer=Some(hit.layer);
                                    self.selected_key=Some((hit.layer,hit.row,hit.col));
                                }
                            }
                            let layer=self.preview_layer.or_else(||live.and_then(|s|s.layer)).unwrap_or(0);
                            let selected=self.selected_key.filter(|(l,_,_)|*l==layer).map(|(_,r,c)|(r,c));
                            let matches:Vec<_>=hits.iter().filter(|h|h.layer==layer).map(|h|(h.row,h.col)).collect();
                            ui.add_space(6.);
                            if let Some((r,c))=keyboard(ui,v,reply.keymap.as_ref(),layer,selected,&matches,jump) {
                                self.selected_key=Some((layer,r,c));
                            }
                            if let Some((l,r,c))=self.selected_key.filter(|(l,_,_)|*l==layer) {
                                if let Some(k)=&reply.keymap {
                                    egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(12)).corner_radius(8).show(ui,|ui|{
                                        ui.label(RichText::new(format!("{}  ·  L{} {}  ·  Row {} / Col {}",face_at(k,l,r,c),l,layer_title(k,l),r,c)).strong().color(ACCENT));
                                        ui.label(RichText::new(k.label(l,r,c).unwrap_or("Unavailable")).monospace().small());
                                        ui.label(RichText::new("Preview only — no layer change or write sent to keyboard.").small().color(MUTED));
                                    });
                                }
                            }
                        }
                        if let Some(l) = &reply.lock { ui.label(RichText::new(if l.unlocking { "Device was unlocking (layout snapshot)" } else if l.locked { "Device lock at layout read: locked" } else { "Device lock at layout read: unlocked; app read-only" }).small().color(MUTED)); }
                        ui.label(RichText::new("Device geometry read at connection. Select a preview layer; this does not alter the active layer. Hover a key for its raw action label.").small().color(MUTED));
                    } else { ui.label(RichText::new("Device did not return a layout.").color(MUTED)); }
                } else {
                    egui::Frame::new().fill(PANEL).corner_radius(10).inner_margin(egui::Margin::same(24)).show(ui, |ui| {
                        ui.set_min_width((ui.available_width()-12.).max(1.));
                        ui.label(RichText::new("No live layout").size(21.).strong());
                        ui.label(RichText::new("Cross-layer key search becomes available when the device reports its live keymap.").small().color(ACCENT));
                        ui.label(RichText::new(if self.busy { "Waiting for the read-only device response." } else { "A keyboard appears here when the selected device provides its actual geometry and keymap." }).color(MUTED));
                    });
                }
                if let Some(e) = &self.layout_error { ui.label(RichText::new(format!("Layout: {e}")).small().color(ERR)); }
                if let Some(e) = self.status.as_ref().and_then(|s| s.error.as_ref()) { ui.label(RichText::new(e).color(ERR)); }
                for e in &self.errors { ui.label(RichText::new(e).small().color(ERR)); }
                ui.add_space(18.);
                ui.label(RichText::new("03 / SESSION · No raw key capture, keymap writes or unlock commands.").small().color(MUTED));
            });
        });
    }
}
fn parse_launch(args: Vec<std::ffi::OsString>) -> Result<(PathBuf, Option<PathBuf>), String> {
    let mut backend = None;
    let mut socket = None;
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        let dest = if flag == "--backend" { &mut backend } else if flag == "--socket" { &mut socket } else { return Err("Unknown option".into()); };
        if dest.is_some() { return Err("Duplicate option".into()); }
        let path = args.next().ok_or("Missing option path")?;
        if path.is_empty() || path.to_string_lossy().starts_with("--") { return Err("Missing option path".into()); }
        *dest = Some(PathBuf::from(path));
    }
    if socket.as_ref().is_some_and(|p| !p.is_absolute() || p.to_str().is_none()) { return Err("Shared socket must be an absolute UTF-8 path".into()); }
    Ok((backend.or_else(|| std::env::var_os("RMK_STATUS_BIN").map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("rmk-status")), socket))
}
fn main() -> eframe::Result<()> {
    let (backend, socket) = match parse_launch(std::env::args_os().skip(1).collect()) {
        Ok(args) => args,
        Err(e) => { eprintln!("{e}\nUsage: rmk-desktop [--backend PATH] [--socket PATH]"); std::process::exit(2); }
    };
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([1120., 760.]).with_min_inner_size([760., 520.]), ..Default::default() };
    eframe::run_native("TMK · Device Workbench", options, Box::new(move |cc| {
        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(INK);
        visuals.panel_fill = BG;
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(41, 46, 49);
        visuals.selection.bg_fill = Color32::from_rgb(73, 83, 39);
        cc.egui_ctx.set_visuals(visuals);
        Ok(Box::new(Desktop::new(backend, socket)))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let enter=search_keymap(&v,&k,"return");
        assert_eq!(enter.len(),1); assert_eq!((enter[0].layer,enter[0].col),(0,2));
        assert_eq!(search_keymap(&v,&k,"a").len(),2);
        assert_eq!(search_keymap(&v,&k,"layer:symbols key:a")[0].layer,1);
        assert_eq!(search_keymap(&v,&k,"layer:1 control+a")[0].col,2);
        assert_eq!(search_keymap(&v,&k,"row:0 col:2").len(),2);
        assert_eq!(search_keymap(&v,&k,"backspace")[0].face,"Bksp");
        assert!(search_keymap(&v,&k,"col:1").is_empty());
        assert!(search_keymap(&v,&k,"").is_empty());
    }
    #[test]
    fn discovery_uses_exact_transport_name() {
        let d: Discovery = serde_json::from_str(r#"{"devices":[{"name":"same","transport":"usb"},{"name":"same","transport":"ble"}],"errors":[]}"#).unwrap();
        assert_ne!(d.devices[0], d.devices[1]);
        assert!(d.devices.iter().all(Device::supported));
        assert!(Device {name:"shortblock_1".into(),transport:"ble".into()}.matches_product(Some("shortblock"),Some("ble")));
        assert!(!Device {name:"shortblock_1".into(),transport:"ble".into()}.matches_product(Some("ironhorse"),Some("ble")));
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
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("rmk-desktop-test-{}.sh", std::process::id()));
        let fake = r#"#!/bin/sh
case "$*" in
  *--layout*) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb"}' ;;
  *--watch*) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb","profile":0}'; exec sleep 30 ;;
  *--list*) printf '%s\n' '{"devices":[{"name":"fixture","transport":"usb"}],"errors":[]}' ;;
esac
"#;
        std::fs::write(&path, fake).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let (tx,requests)=mpsc::channel(); let (events,rx)=mpsc::channel();
        let epoch=Arc::new(AtomicU64::new(1)); let other=Arc::clone(&epoch);
        let executable=path.clone();
        let child=thread::spawn(move ||worker(executable,requests,events,other));
        tx.send(Request::Connect(1,Target::Direct(Device{name:"fixture".into(),transport:"usb".into()}))).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Layout(1,Ok(_))));
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Status(1,Status{profile:Some(0),..})));
        let start=Instant::now(); epoch.store(2,Ordering::Release); tx.send(Request::Shutdown).unwrap();
        child.join().unwrap(); std::fs::remove_file(path).unwrap();
        assert!(start.elapsed()<Duration::from_secs(3));
    }
    #[test]
    fn shared_launch_arguments_never_claim_a_device() {
        let (backend, socket)=parse_launch(["--socket","/run/user/1000/tmk-rmk/status.sock","--backend","/tmp/bin"].map(Into::into).to_vec()).unwrap();
        assert_eq!(backend,PathBuf::from("/tmp/bin"));
        let target=Target::Shared(socket.unwrap());
        assert_eq!(target.backend_args().unwrap(),vec!["--socket","/run/user/1000/tmk-rmk/status.sock"]);
        assert!(parse_launch(["--socket","relative"].map(Into::into).to_vec()).is_err());
        assert!(parse_launch(["--socket","--backend"].map(Into::into).to_vec()).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn shared_worker_uses_only_socket_subscribers_and_keeps_owner_untouched() {
        use std::os::unix::fs::PermissionsExt;
        let path=std::env::temp_dir().join(format!("rmk-desktop-shared-test-{}.sh",std::process::id()));
        let fake=r#"#!/bin/sh
printf '%s\n' "$*" >> "$0.log"
if [ "$#" != 3 ] || [ "$1" != "--socket" ] || [ "$2" != "/tmp/test-owner.sock" ]; then exit 12; fi
case "$3" in
  --layout) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb"}' ;;
  --watch) printf '%s\n' '{"connected":true,"device":"fixture","transport":"usb","profile":0}'; exec sleep 30 ;;
  *) exit 13 ;;
esac
"#;
        // Use a sidecar named by the fake script, not a real owner socket.
        let log=PathBuf::from(format!("{}.log",path.display()));
        let _=std::fs::remove_file(&log);
        std::fs::write(&path,fake).unwrap();
        std::fs::set_permissions(&path,std::fs::Permissions::from_mode(0o700)).unwrap();
        let (tx,requests)=mpsc::channel(); let (events,rx)=mpsc::channel();
        let epoch=Arc::new(AtomicU64::new(1)); let other=Arc::clone(&epoch);
        let executable=path.clone();
        let child=thread::spawn(move ||worker(executable,requests,events,other));
        tx.send(Request::Connect(1,Target::Shared(PathBuf::from("/tmp/test-owner.sock")))).unwrap();
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Layout(1,Ok(LayoutReply{connected:true,..}))));
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),Event::Status(1,Status{profile:Some(0),..})));
        epoch.store(2,Ordering::Release); tx.send(Request::Shutdown).unwrap(); child.join().unwrap();
        assert_eq!(std::fs::read_to_string(&log).unwrap(),"--socket /tmp/test-owner.sock --layout\n--socket /tmp/test-owner.sock --watch\n");
        std::fs::remove_file(path).unwrap(); std::fs::remove_file(log).unwrap();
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
}
