//! Read-only Rynk 0.3 status client for the 42block family. No key events,
//! configuration writes, unlocks, pairing or profile changes in default mode.
//! An explicit shared owner opt-in permits one guarded ordinary-HID edit. Keymap reads
//! require explicit --layout; ordinary status mode does not read them.
use std::{future::Future, path::PathBuf, time::Duration};
#[cfg(target_os = "linux")]
mod shared;
mod edit;
mod follow;
mod edit_identity;

use rynk::{Client, RynkDevice, RynkHostError};
use rynk::rmk_types::{
    action::KeyAction,
    battery::{BatteryStatus, ChargeState},
    connection::{ConnectionStatus, ConnectionType},
    led_indicator::LedIndicator,
    protocol::rynk::TopicEvent,
};
use rynk_ble::BleDevice;
use rynk_usb::UsbDevice;
use serde::Serialize;
use serde_json::{Value, json};

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(3);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(12);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const INSPECT_TIMEOUT: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_secs(3);
const RESYNC: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport { Auto, Usb, Ble }

#[derive(Debug)]
struct Options {
    transport: Transport,
    device: Option<String>,
    watch: bool,
    waybar: bool,
    list: bool,
    layout: bool,
    exact_device: bool,
    socket: Option<PathBuf>,
    serve: bool,
    stop: bool,
    allow_key_edits: bool,
    key_edit: Option<EditCli>,
    follow: Option<follow::Enrollment>,
    #[cfg(target_os = "linux")]
    bound_edit: Option<shared::bound::BoundSelection>,
    paired_ble_id:Option<String>,
    expected_serial:Option<String>,
    expected_product:Option<String>,
    #[cfg(not(target_os = "linux"))]
    direct_identity: Option<DirectIdentity>,
    #[cfg(not(target_os = "linux"))]
    direct_expected_serial: Option<String>,
    #[cfg(not(target_os = "linux"))]
    direct_expected_product: Option<String>,
}
#[cfg(not(target_os = "linux"))]
#[derive(Debug, Clone, PartialEq, Eq)]
enum DirectIdentity { UsbSerial(String), BleId(String) }
#[cfg(not(target_os = "linux"))]
impl DirectIdentity {
    fn value(&self) -> &str { match self { Self::UsbSerial(s) | Self::BleId(s) => s } }
}
#[derive(Debug)]
enum EditCli { Preview(edit::Position,String), Apply(String) }

#[cfg(target_os = "linux")]
const HELP: &str = "\
rmk-status [--transport auto|usb|ble] [--device NAME] [--watch] [--waybar] [--list] [--layout] [--exact-device] [--socket PATH] [--serve|--stop] [--allow-key-edits] [--follow-serial SERIAL --ble-id JSON]\n\
Read-only by default. Auto prefers USB; BLE uses already-connected devices.\n\
--device NAME   Select a product or BLE profile name (e.g. shortblock or shortblock_1)\n\
--exact-device  Match exact advertised name; requires --device and explicit usb/ble transport\n\
--socket PATH   Use the opt-in local shared session; never falls back to direct USB/BLE\n\
--serve         Own one exact keyboard session and share read-only status/layout on PATH\n\
--follow-serial SERIAL --ble-id JSON   Read-only auto-follow one explicitly enrolled board (requires --device exact product and --serve)\n\
--stop          Stop that local owner process; no keyboard command is sent\n\
--allow-key-edits   Explicit owner opt-in for guarded ordinary-HID edits\n\
--bound-edit-serial SERIAL   Manual USB-only identity-bound versioned edit owner; rejects legacy unbound commands\n\
--edit-preview / --edit-apply   Legacy unbound commands; identity-bound owner refuses them; use the matching guarded viewer\n\
--paired-ble-id JSON   Selected paired BLE OS identity for one read-only layout or serial-pinned watch\n\
--expected-serial SERIAL --expected-product PRODUCT   Required for paired BLE watch; no automatic reconnect or enrollment\n\
--list          Discover available devices without opening/configuring them\n\
--layout        Read live physical geometry and complete keymap once (read-only)\n\
--watch         Emit changed JSON lines; reconnect automatically\n\
--waybar        Format output for a Waybar custom module (combine with --watch)\n\
Default is one JSON snapshot. No device is a valid disconnected status.\n";

#[cfg(not(target_os = "linux"))]
const HELP: &str = "\
rmk-status [--transport auto|usb|ble] [--device NAME] [--watch] [--list] [--layout] [--exact-device]\n\
Read-only direct USB or already-connected Bluetooth on Windows/macOS.\n\
--device NAME   Select a product or BLE profile name\n\
--exact-device  Match exact advertised name; requires --device and explicit usb/ble transport\n\
--direct-usb-serial SERIAL / --direct-ble-id JSON   Require exact identity from --list\n\
--direct-expected-serial SERIAL --direct-expected-product PRODUCT   Pin learned BLE tuple for watch reconnects\n\
--list          Discover available devices without opening/configuring them\n\
--layout        Read live physical geometry and complete keymap once (read-only)\n\
--watch         Emit changed JSON lines; reconnect only with exact stable identity\n\
Default is one JSON snapshot. No device is a valid disconnected status.\n\
Linux-only: shared sockets, owner service, auto-follow, Waybar and guarded edits.\n";

fn parse(args: impl IntoIterator<Item=String>) -> Result<Option<Options>, String> {
    let mut args = args.into_iter();
    let mut opt = Options { transport: Transport::Auto, device: None, watch: false, waybar: false, list: false, layout: false, exact_device: false, socket: None, serve: false, stop: false, allow_key_edits: false, key_edit: None, follow: None, #[cfg(target_os = "linux")] bound_edit:None,paired_ble_id:None,expected_serial:None,expected_product:None, #[cfg(not(target_os = "linux"))] direct_identity: None, #[cfg(not(target_os = "linux"))] direct_expected_serial:None, #[cfg(not(target_os = "linux"))] direct_expected_product:None };
    let mut follow_serial=None;
    let mut ble_id=None;
    #[cfg(target_os = "linux")]
    let mut bound_serial=None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--transport" => opt.transport = match args.next().as_deref() {
                Some("auto") => Transport::Auto, Some("usb") => Transport::Usb, Some("ble") => Transport::Ble,
                _ => return Err("--transport needs auto, usb or ble".into()),
            },
            "--device" => {
                let name = args.next().ok_or("--device needs NAME")?;
                if name.is_empty() || name.starts_with("--") { return Err("--device needs NAME".into()); }
                opt.device = Some(name);
            }
            "--watch" => opt.watch = true,
            "--waybar" => opt.waybar = true,
            "--list" => opt.list = true,
            "--layout" => opt.layout = true,
            "--exact-device" => opt.exact_device = true,
            "--socket" => {
                let path=args.next().ok_or("--socket needs PATH")?;
                if path.is_empty() || path.starts_with("--") { return Err("--socket needs PATH".into()); }
                opt.socket=Some(PathBuf::from(path));
            }
            "--follow-serial" => {
                if follow_serial.is_some(){return Err("Specify one serial".into())}
                follow_serial=Some(args.next().ok_or("--follow-serial needs SERIAL")?);
            },
            #[cfg(target_os = "linux")]
            "--bound-edit-serial" => {
                if bound_serial.is_some(){return Err("Specify one bound edit serial".into())}
                bound_serial=Some(args.next().ok_or("--bound-edit-serial needs SERIAL")?);
            },
            "--ble-id" => {
                if ble_id.is_some(){return Err("Specify one BLE ID".into())}
                ble_id=Some(args.next().ok_or("--ble-id needs JSON ID from --list")?);
            },
            #[cfg(target_os = "linux")]
            "--paired-ble-id" => {
                if opt.paired_ble_id.is_some(){return Err("Specify one paired BLE ID".into())}
                opt.paired_ble_id=Some(follow::canonical_ble_id(&args.next().ok_or("Missing paired BLE ID")?)?);
            },
            #[cfg(target_os = "linux")]
            "--expected-serial" => {
                if opt.expected_serial.is_some(){return Err("Specify one expected serial".into())}
                let serial=args.next().ok_or("Missing expected Rynk serial")?;
                if !valid_ephemeral_serial(&serial){return Err("Invalid Rynk serial".into())}
                opt.expected_serial=Some(serial);
            },
            #[cfg(target_os = "linux")]
            "--expected-product" => {
                if opt.expected_product.is_some(){return Err("Specify one expected product".into())}
                let product=args.next().filter(|p|!p.trim().is_empty()&&p.len()<=128).ok_or("Missing expected Rynk product")?;
                opt.expected_product=Some(product);
            },
            #[cfg(not(target_os = "linux"))]
            "--direct-usb-serial" => {
                let serial=args.next().ok_or("--direct-usb-serial requires the exact serial from --list")?;
                let valid=serial.strip_prefix("rynk:").is_some_and(|id|!id.is_empty()&&!id.eq_ignore_ascii_case("RMK"))
                    && serial.len()<=32 && serial.bytes().all(|b|b.is_ascii_graphic());
                if !valid || opt.direct_identity.is_some(){return Err("Invalid or duplicate direct USB serial".into())}
                opt.direct_identity=Some(DirectIdentity::UsbSerial(serial));
            },
            #[cfg(not(target_os = "linux"))]
            "--direct-ble-id" => {
                let input=args.next().ok_or("--direct-ble-id requires the exact JSON ID from --list")?;
                let id:bluest::DeviceId=serde_json::from_str(&input).map_err(|_|"Invalid direct BLE ID")?;
                let canonical=serde_json::to_string(&id).map_err(|_|"Invalid direct BLE ID")?;
                if input.len()>1024 || opt.direct_identity.is_some(){return Err("Invalid or duplicate direct BLE ID".into())}
                opt.direct_identity=Some(DirectIdentity::BleId(canonical));
            },
            #[cfg(not(target_os = "linux"))]
            "--direct-expected-serial" => {
                let value=args.next().ok_or("Missing expected direct Rynk serial")?;
                if opt.direct_expected_serial.is_some()||!valid_ephemeral_serial(&value){return Err("Invalid or duplicate expected direct serial".into())}
                opt.direct_expected_serial=Some(value);
            },
            #[cfg(not(target_os = "linux"))]
            "--direct-expected-product" => {
                let value=args.next().filter(|p|!p.trim().is_empty()&&p.len()<=128).ok_or("Missing expected direct Rynk product")?;
                if opt.direct_expected_product.is_some(){return Err("Duplicate expected direct product".into())}
                opt.direct_expected_product=Some(value);
            },
            "--serve" => opt.serve = true,
            "--stop" => opt.stop = true,
            "--allow-key-edits" => opt.allow_key_edits = true,
            "--edit-preview" => {
                if opt.key_edit.is_some() {return Err("Choose one edit command".into())}
                let mut number=||args.next().ok_or("--edit-preview needs L R C HID")?.parse::<u8>().map_err(|_|"Invalid key coordinate");
                let position=edit::Position{layer:number()?,row:number()?,col:number()?};
                let key=args.next().ok_or("--edit-preview needs L R C HID")?;
                if edit::replacement(&key).is_none() {return Err("Replacement is not an allowed ordinary HID key".into())}
                opt.key_edit=Some(EditCli::Preview(position,key));
            }
            "--edit-apply" => {
                if opt.key_edit.is_some() {return Err("Choose one edit command".into())}
                let token=args.next().ok_or("--edit-apply needs TOKEN")?;
                if token.is_empty()||token.len()>64||!token.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-') {return Err("Invalid confirmation token".into())}
                opt.key_edit=Some(EditCli::Apply(token));
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    if opt.list && (opt.watch || opt.waybar || opt.layout) { return Err("--list cannot be combined with --watch, --waybar or --layout".into()); }
    if opt.layout && (opt.watch || opt.waybar) { return Err("--layout is a one-shot read and cannot be combined with --watch or --waybar".into()); }
    if opt.exact_device && (opt.device.is_none() || opt.transport == Transport::Auto) {
        return Err("--exact-device requires --device NAME and --transport usb|ble".into());
    }
    if follow_serial.is_some() || ble_id.is_some() {
        if !opt.serve || opt.socket.is_none() || opt.exact_device || opt.transport!=Transport::Auto || opt.allow_key_edits {
            return Err("Auto-follow is a read-only shared owner: use --serve --socket PATH --device PRODUCT --follow-serial SERIAL --ble-id JSON, without --exact-device, explicit transport or edits".into());
        }
        let product=opt.device.clone().ok_or("Auto-follow requires exact USB product via --device")?;
        opt.follow=Some(follow::Enrollment::new(product,follow_serial.ok_or("Auto-follow needs --follow-serial")?,ble_id.ok_or("Auto-follow needs --ble-id")?)?);
    }
    #[cfg(target_os = "linux")]
    if bound_serial.is_some() {
        if !opt.serve||!opt.allow_key_edits||opt.socket.is_none()||!opt.exact_device||opt.follow.is_some()||
            opt.transport!=Transport::Usb {
            return Err("Bound edits require manual --serve --socket PATH --allow-key-edits --exact-device --transport usb --device PRODUCT --bound-edit-serial SERIAL".into())
        }
        opt.bound_edit=Some(shared::bound::BoundSelection::new(opt.device.clone().ok_or("Expected exact product")?,
            bound_serial.ok_or("Expected exact physical serial")?,opt.transport)?);
    }
    #[cfg(target_os = "linux")]
    if opt.paired_ble_id.is_some(){
        if opt.transport!=Transport::Ble||!opt.exact_device||opt.device.is_none()||opt.socket.is_some()||opt.serve||opt.stop||opt.follow.is_some()||opt.bound_edit.is_some()||opt.allow_key_edits||opt.key_edit.is_some()||opt.list||opt.waybar||(!opt.layout&&!opt.watch)|| (opt.watch&&(opt.expected_serial.is_none()||opt.expected_product.is_none())){
            return Err("Paired BLE is an explicit read-only layout or serial-pinned watch, not an owner or enrollment".into())
        }
    }else if opt.expected_serial.is_some()||opt.expected_product.is_some(){return Err("Expected serial requires explicit paired BLE ID".into())}
    if opt.serve {
        if opt.socket.is_none() || (!opt.exact_device && opt.follow.is_none()) || opt.watch || opt.layout || opt.list || opt.waybar || opt.stop || opt.key_edit.is_some() {
            return Err("--serve requires --socket PATH and either explicit exact device/transport or enrolled read-only auto-follow; no other mode".into());
        }
    } else if opt.socket.is_some() {
        if opt.allow_key_edits || (opt.key_edit.is_some() && (opt.watch || opt.layout || opt.waybar || opt.stop || opt.list)) {
            return Err("Edit clients require only explicit --socket and one edit command; --allow-key-edits belongs to the owner".into());
        }
        if opt.device.is_some() || opt.transport != Transport::Auto || opt.exact_device || opt.list || (opt.stop && (opt.watch || opt.layout || opt.waybar)) {
            return Err("Socket clients inherit owner identity; use only --socket with --watch, --waybar, --layout or --stop".into());
        }
    } else if opt.stop || opt.key_edit.is_some() || opt.allow_key_edits { return Err("Owner/edit commands require --socket PATH".into()); }
    #[cfg(not(target_os = "linux"))]
    if opt.socket.is_some() || opt.serve || opt.stop || opt.follow.is_some()
        || opt.allow_key_edits || opt.key_edit.is_some() || opt.waybar {
        return Err("Shared owner, Waybar, auto-follow and edits are Linux-only; use direct read-only status/layout/watch".into());
    }
    #[cfg(not(target_os = "linux"))]
    if let Some(id)=&opt.direct_identity {
        let transport=match id {DirectIdentity::UsbSerial(_)=>Transport::Usb,DirectIdentity::BleId(_)=>Transport::Ble};
        if !opt.exact_device || opt.device.is_none() || opt.transport!=transport || opt.list {
            return Err("Direct identity requires exact device and matching explicit transport, not --list".into());
        }
    }
    #[cfg(not(target_os = "linux"))]
    if opt.direct_expected_serial.is_some()||opt.direct_expected_product.is_some() {
        if !opt.watch||!matches!(&opt.direct_identity,Some(DirectIdentity::BleId(_)))||
            opt.direct_expected_serial.is_none()||opt.direct_expected_product.is_none(){
            return Err("Expected direct tuple requires exact BLE ID and watch, both serial and product".into())
        }
    }
    Ok(Some(opt))
}

fn valid_ephemeral_serial(s:&str)->bool{
    s.len()<=32&&s.bytes().all(|b|b.is_ascii_graphic())&&s.strip_prefix("rynk:").is_some_and(|i|!i.is_empty()&&!i.eq_ignore_ascii_case("RMK"))
}
fn verify_ephemeral_identity(opt:&Options,product:&str,serial:&str)->Result<(),String>{
    if opt.paired_ble_id.is_some() && (!valid_ephemeral_serial(serial)||product.is_empty()||
        !name_matches(opt.device.as_deref().unwrap_or(""),Some(product),false)||
        opt.expected_serial.as_deref().is_some_and(|s|s!=serial)||opt.expected_product.as_deref().is_some_and(|p|p!=product)){
        return Err("Selected paired Bluetooth returned a different or invalid Rynk identity".into())
    }
    Ok(())
}
// Every authoritative identity response must match the selected OS handle and
// the verified physical tuple. A caller cannot turn an OS name into a serial.
#[cfg(not(target_os = "linux"))]
fn verify_direct_identity(opt:&Options,transport:&str,product:&str,serial:&str,first:Option<(&str,&str)>)->Result<(),String>{
    let Some(id)=&opt.direct_identity else{return Ok(())};
    let advertised=opt.device.as_deref().ok_or("Direct Rynk identity: missing advertised name")?;
    if !valid_ephemeral_serial(serial)||product.is_empty()||!name_matches(advertised,Some(product),transport=="usb")||
        matches!(id,DirectIdentity::UsbSerial(expected) if expected!=serial)||
        opt.direct_expected_serial.as_deref().is_some_and(|value|value!=serial)||
        opt.direct_expected_product.as_deref().is_some_and(|value|value!=product)||
        first.is_some_and(|(p,s)|p!=product||s!=serial){
        return Err("Direct Rynk identity: product or serial changed; select again".into());
    }
    Ok(())
}
fn name_matches(label: &str, requested: Option<&str>, exact: bool) -> bool {
    let Some(name) = requested else { return true };
    if exact { return label == name }
    let label = label.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    if label == name { return true }
    // Firmware advertises a one-based suffix such as shortblock_1.
    label.strip_prefix(&name)
        .and_then(|tail| tail.strip_prefix('_'))
        .is_some_and(|n| n.parse::<u8>().is_ok())
}

enum Device { Usb(UsbDevice), Ble(BleDevice) }
impl Device {
    fn label(&self) -> String {
        match self { Self::Usb(d) => d.label(), Self::Ble(d) => d.label() }
    }
    fn transport(&self) -> &'static str {
        match self { Self::Usb(_) => "usb", Self::Ble(_) => "ble" }
    }
}

async fn usb_devices() -> Result<Vec<Device>, String> {
    tokio::time::timeout(DISCOVERY_TIMEOUT, UsbDevice::discover()).await
        .map_err(|_| "USB discovery timed out".to_string())?
        .map(|ds| ds.into_iter().map(Device::Usb).collect())
        .map_err(|e| format!("USB discovery: {e}"))
}
async fn ble_devices() -> Result<Vec<Device>, String> {
    tokio::time::timeout(DISCOVERY_TIMEOUT, BleDevice::discover()).await
        .map_err(|_| "BLE discovery timed out (adapter may be off)".to_string())?
        .map(|ds| ds.into_iter().map(Device::Ble).collect())
        .map_err(|e| format!("BLE discovery: {e}"))
}

fn choose_label(labels: &[String], opt: &Options) -> Result<Option<usize>, String> {
    let matches: Vec<_> = labels.iter().enumerate()
        .filter(|(_,label)| name_matches(label,opt.device.as_deref(),opt.exact_device))
        .collect();
    match matches.as_slice() {
        [] => Ok(None),
        [(index,_)] => Ok(Some(*index)),
        _ => Err(format!("Multiple keyboards matched: {}. Select a unique name with --device.",
            matches.iter().map(|(_,label)|label.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

fn choose(mut devices: Vec<Device>, opt: &Options) -> Result<Option<Device>, String> {
    let labels: Vec<_> = devices.iter().map(Device::label).collect();
    Ok(choose_label(&labels,opt)?.map(|index|devices.swap_remove(index)))
}

async fn discover_one(opt: &Options) -> Result<Option<Device>, String> {
    #[cfg(target_os = "linux")]
    if let Some(id)=opt.paired_ble_id.as_deref() {
        let selected=follow::paired_ble(id).await?;
        if selected.as_ref().is_some_and(|d|opt.device.as_deref()!=Some(d.label().as_str())){return Err("Paired BLE advertisement changed; select again".into())}
        return Ok(selected.map(Device::Ble));
    }
    #[cfg(not(target_os = "linux"))]
    if let Some(id)=&opt.direct_identity {
        let name=opt.device.as_deref().ok_or("Missing exact direct name")?;
        return match id {
            DirectIdentity::UsbSerial(serial)=>follow::direct_usb(name,serial).await.map(|d|d.map(Device::Usb)),
            DirectIdentity::BleId(id)=>follow::direct_ble(name,id).await.map(|d|d.map(Device::Ble)),
        };
    }
    let mut errors = Vec::new();
    if opt.transport != Transport::Ble {
        match usb_devices().await {
            Ok(devices) => if let Some(d) = choose(devices, opt)? { return Ok(Some(d)); },
            Err(e) => errors.push(e),
        }
    }
    if opt.transport != Transport::Usb {
        match ble_devices().await {
            Ok(devices) => if let Some(d) = choose(devices, opt)? { return Ok(Some(d)); },
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() { Ok(None) } else { Err(errors.join("; ")) }
}

async fn discover_all(opt: &Options) -> Value {
    let mut devices = Vec::new();
    let mut errors = Vec::new();
    if opt.transport != Transport::Ble {
        match usb_devices().await { Ok(d) => devices.extend(d), Err(e) => errors.push(e) }
    }
    if opt.transport != Transport::Usb {
        match ble_devices().await { Ok(d) => devices.extend(d), Err(e) => errors.push(e) }
    }
    let mut described=Vec::new();
    for d in devices.into_iter().filter(|d|name_matches(&d.label(),opt.device.as_deref(),opt.exact_device)) {
        described.push(follow::describe(&d).await);
    }
    json!({"devices":described, "errors":errors})
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct Indicators {
    caps_lock: bool, num_lock: bool, scroll_lock: bool,
}
impl From<LedIndicator> for Indicators {
    fn from(v: LedIndicator) -> Self {
        Self { caps_lock: v.caps_lock(), num_lock: v.num_lock(), scroll_lock: v.scroll_lock() }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
struct Status {
    connected: bool,
    device: Option<String>,
    transport: Option<&'static str>,
    // Stable only for explicit local enrollment; not an authorization token.
    owner_identity: Option<String>,
    session_generation: Option<u64>,
    #[serde(skip_serializing_if="Option::is_none")]
    direct_serial:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    edit_session: Option<edit_identity::Session>,
    #[serde(skip_serializing_if="Option::is_none")]
    guarded_single_hid_enabled: Option<bool>,
    #[cfg(not(target_os = "linux"))]
    direct_identity: Option<String>,
    layer: Option<u8>,
    layer_name: Option<String>,
    battery_percent: Option<u8>,
    charge_state: Option<&'static str>,
    profile: Option<u8>,       // protocol zero-based index
    profile_number: Option<u16>, // legacy one-based advertisement suffix, not the firmware label
    connected_profiles: Option<usize>,
    bonded_profiles: Option<usize>,
    active_transport: Option<&'static str>,
    preferred_transport: Option<&'static str>,
    wpm: Option<u16>,
    sleeping: Option<bool>,
    leds: Option<Indicators>,
    error: Option<String>,
}

fn transport_name(v: ConnectionType) -> &'static str {
    match v { ConnectionType::Usb => "usb", ConnectionType::Ble => "ble" }
}

// Rynk gives numeric layer indices only. Read names from this repo's shared
// firmware config at compile time; do not infer names for unrelated keyboards.
fn layer_names() -> Vec<String> {
    let config: toml::Value = toml::from_str(include_str!("../../../keyboard.toml"))
        .expect("checked-in shared keyboard.toml");
    config["keymap"]["layer"].as_array().expect("layer list").iter()
        .map(|l| l["name"].as_str().expect("named layer").to_owned()).collect()
}

fn known_product(name: &str) -> bool {
    ["42block-RMK", "shortblock", "portajohn", "ironhorse"].iter()
        .any(|product| name.eq_ignore_ascii_case(product))
}

impl Status {
    fn disconnected(opt: &Options, error: Option<String>) -> Self {
        Self { device: opt.device.clone(),
            #[cfg(target_os = "linux")]
            owner_identity:opt.follow.as_ref().map(|e|e.serial.clone()).or_else(||opt.bound_edit.as_ref().map(|e|e.expected_serial().to_owned())),
            #[cfg(target_os = "linux")]
            guarded_single_hid_enabled:opt.bound_edit.as_ref().map(|_|false),error, ..Self::default() }
    }
    fn layer(&mut self, v: u8, labels: &[String]) {
        self.layer = Some(v);
        self.layer_name = Some(
            if self.device.as_deref().is_some_and(known_product) {
                labels.get(v as usize).cloned().unwrap_or_else(|| format!("L{v}"))
            } else { format!("L{v}") }
        );
    }
    fn battery(&mut self, battery: BatteryStatus) {
        match battery {
            BatteryStatus::Unavailable => { self.battery_percent = None; self.charge_state = None; }
            BatteryStatus::Available { charge_state, level } => {
                self.battery_percent = level;
                self.charge_state = Some(match charge_state {
                    ChargeState::Charging => "charging", ChargeState::Discharging => "discharging", ChargeState::Unknown => "unknown",
                });
            }
        }
    }
    fn connection(&mut self, v: ConnectionStatus) {
        use rynk::rmk_types::ble::BleState;
        self.active_transport = v.decide_active().map(transport_name);
        self.preferred_transport = Some(transport_name(v.preferred));
        self.profile = (!v.ble.is_empty()).then_some(v.selected);
        self.profile_number = self.profile.map(|p| u16::from(p)+1);
        self.connected_profiles = Some(v.ble.iter().filter(|p| p.state == BleState::Connected).count());
        self.bonded_profiles = Some(v.ble.iter().filter(|p| p.bonded).count());
    }
    fn topic(&mut self, v: TopicEvent, labels: &[String]) {
        match v {
            TopicEvent::LayerChange(v) => self.layer(v, labels),
            TopicEvent::BatteryStatusChange(v) => self.battery(v),
            TopicEvent::ConnectionChange(v) => self.connection(v),
            TopicEvent::WpmUpdate(v) => self.wpm = Some(v),
            TopicEvent::SleepState(v) => self.sleeping = Some(v),
            TopicEvent::LedIndicatorChange(v) => self.leds = Some(v.into()),
            _ => {} // never inspect raw key/other topics
        }
    }
}

async fn required<T>(future: impl Future<Output=Result<T,RynkHostError>>) -> Result<T,String> {
    tokio::time::timeout(REQUEST_TIMEOUT, future).await
        .map_err(|_| "Rynk status request timed out".to_string())?
        .map_err(|e| e.to_string())
}
async fn optional<T>(future: impl Future<Output=Result<T,RynkHostError>>) -> Result<Option<T>,String> {
    match tokio::time::timeout(REQUEST_TIMEOUT, future).await {
        Ok(Ok(v)) => Ok(Some(v)),
        Ok(Err(RynkHostError::Rejected(_) | RynkHostError::Unsupported(..))) => Ok(None),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("Rynk status request timed out".into()),
    }
}

async fn refresh(client: &Client, status: &mut Status, labels: &[String]) -> Result<(),String> {
    // Read only these status endpoints. In particular, get_matrix_state is NOT called.
    status.layer(required(client.get_current_layer()).await?, labels);
    if let Some(b) = optional(client.get_battery_status()).await? { status.battery(b) }
    else { status.battery(BatteryStatus::Unavailable) }
    if let Some(c) = optional(client.get_connection_status()).await? { status.connection(c) }
    else {
        status.active_transport = None; status.preferred_transport = None;
        status.profile = None; status.profile_number = None; status.connected_profiles = None; status.bonded_profiles = None;
    }
    status.wpm = optional(client.get_wpm()).await?;
    status.sleeping = optional(client.get_sleep_state()).await?;
    status.leds = optional(client.get_led_indicator()).await?.map(Into::into);
    Ok(())
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
// Compact aliases for this family's named layers; the tooltip preserves the
// exact source name and numeric layer. Unknown products keep their L<number>.
fn layer_badge(name: &str) -> &str {
    match name {
        "default_layer" => "BASE", "symbols" => "SYM", "numpad" => "NUM",
        "gaming" => "GAME", "vimmy" => "VIM", "switchwin" => "SWITCH",
        "joinwin" => "JOIN", "sendwin" => "SEND", "fkeys" => "FN",
        "media" => "MEDIA", "gaming2" => "GAME2", "Fkeys2" => "FN2",
        other => other,
    }
}
fn waybar(s: &Status) -> Value {
    if !s.connected {
        let title = s.device.as_deref().unwrap_or("RMK");
        let reason = s.error.as_deref().unwrap_or("No matching Rynk keyboard connected");
        return json!({"text": format!("○ {} · offline", escape(title)), "tooltip": escape(reason), "class":"disconnected"});
    }
    let name = s.device.as_deref().unwrap_or("RMK");
    let layer = s.layer_name.as_deref().unwrap_or("?");
    let mut text = format!("⌨ {} · ◆ {}", escape(name), escape(layer_badge(layer)));
    if let Some(p) = s.profile { text.push_str(&format!(" · BT{p}")); }
    text.push_str(&match s.wpm {
        Some(wpm) => format!(" · {wpm} WPM"),
        None => " · — WPM".to_owned(),
    });
    if let Some(b) = s.battery_percent { text.push_str(&format!(" · {b}%")); }
    if s.leds.as_ref().is_some_and(|l| l.caps_lock) { text.push_str(" · CAPS"); }
    let mut tooltip = format!("{}\nLayer {} ({})\nMonitor: {}\nActive input: {}", escape(name),
        s.layer.map_or("?".into(), |v|v.to_string()), escape(layer),
        s.transport.unwrap_or("?"), s.active_transport.unwrap_or("unavailable"));
    if let Some(wpm) = s.wpm { tooltip.push_str(&format!("\n{wpm} WPM")); }
    else { tooltip.push_str("\nWPM unavailable"); }
    if s.battery_percent.is_none() { tooltip.push_str("\nBattery measurement unavailable"); }
    if let Some(p) = s.profile { tooltip.push_str(&format!("\nSelected BLE profile BT{p}")); }
    let classes = vec!["connected".to_owned(), format!("layer-{}", s.layer.unwrap_or(0))];
    json!({"text":text, "tooltip":tooltip, "class": classes})
}

fn emit(s: &Status, opt: &Options, last: &mut Option<Status>) {
    if opt.watch && last.as_ref() == Some(s) { return }
    if opt.waybar { println!("{}", waybar(s)); }
    else { println!("{}", serde_json::to_string(s).expect("status serializes")); }
    // Continuous line output for pipes/Waybar.
    let _ = std::io::Write::flush(&mut std::io::stdout());
    *last = Some(s.clone());
}

// Inspect is a separate one-shot read, so the status-only monitor never reads keymap
// contents. The firmware serves these GET endpoints while locked; never arm
// an unlock attempt, issue a write, request matrix state, or read key events.
fn layout_offline(opt: &Options, error: Option<String>) -> Value {
    json!({
        "connected": false, "device": opt.device, "transport": null, "error": error,
        "layout": null, "keymap": null, "lock": null, "device_info": null, "capabilities": null
    })
}
fn keymap_json(rows: u8, cols: u8, layers: u8, actions: &[KeyAction], names: &[String]) -> Result<Value,String> {
    let expected = usize::from(rows) * usize::from(cols) * usize::from(layers);
    if actions.len() != expected {
        return Err(format!("Incomplete keymap: expected {expected} actions, received {}", actions.len()));
    }
    let labels: Vec<String> = actions.iter().map(|a| format!("{a:?}")).collect();
    Ok(json!({"rows":rows,"cols":cols,"layers":layers,"actions":actions,"labels":labels,"layer_names":names}))
}
async fn inspect_layout(client: &Client, transport: &str, labels: &[String], enrollment:Option<&follow::Enrollment>) -> Result<Value,String> {
    let work = async {
        let info = required(client.get_device_info()).await?;
        if let Some(e)=enrollment {e.verify(info.product_name.as_str(),info.serial_number.as_str())?;}
        let caps = required(client.get_capabilities()).await?;
        let lock = required(client.get_lock_status()).await?;
        let total = usize::from(caps.num_rows) * usize::from(caps.num_cols) * usize::from(caps.num_layers);
        if total == 0 || total > 16_384 || caps.max_bulk_keys == 0 || !caps.bulk_transfer_supported {
            return Err("Unsupported keymap dimensions or bulk-read capability".into());
        }
        // Read the actual default layer, not the highest currently active
        // layer. A failed or changed read leaves route guidance unavailable,
        // without fabricating layer 0 or changing an existing keymap.
        let default_before=tokio::time::timeout(Duration::from_secs(2),client.get_default_layer()).await.ok().and_then(Result::ok);
        let layout = client.get_layout().await.map_err(|e| e.to_string())?;
        let actions = client.read_all_keymap().await.map_err(|e| e.to_string())?;
        let default_after=tokio::time::timeout(Duration::from_secs(2),client.get_default_layer()).await.ok().and_then(Result::ok);
        let default_layer=default_before.filter(|v| Some(*v)==default_after && *v<caps.num_layers);
        let names: Vec<String> = (0..caps.num_layers).map(|layer| {
            if known_product(info.product_name.as_str()) {
                labels.get(layer as usize).cloned().unwrap_or_else(||format!("L{layer}"))
            } else { format!("L{layer}") }
        }).collect();
        let keymap = keymap_json(caps.num_rows,caps.num_cols,caps.num_layers,&actions,&names)?;
        Ok(json!({
            "connected":true,"device":info.product_name.as_str(),"transport":transport,"error":null,
            "layout":layout,"keymap":keymap,"lock":lock,"device_info":info,"capabilities":caps,"default_layer":default_layer
        }))
    };
    tokio::time::timeout(INSPECT_TIMEOUT,work).await
        .map_err(|_| "Rynk layout/keymap read timed out".to_string())?
}

async fn session<D:RynkDevice>(
    device:D, transport:&'static str, opt:&Options, labels:&[String], last:&mut Option<Status>
) -> Result<(),String> {
    let label = device.label();
    // Lock the same runtime BLE identity as enrolled owners before opening
    // its GATT transport. No other enrolled/bound owner is displaced.
    // A watch has already learned its exact serial from the explicitly paired
    // layout session; reserve that serial before GATT opens, matching owner
    // reservation order. First discovery can only reserve serial after GET.
    #[cfg(target_os = "linux")]
    let _known_serial_lease=opt.expected_serial.as_deref().map(|serial|shared::ephemeral_lease(&follow::serial_guard_name(serial))).transpose()?;
    #[cfg(target_os = "linux")]
    let _ble_lease=opt.paired_ble_id.as_deref().map(|id|shared::ephemeral_lease(&follow::ble_guard_name(id))).transpose()?;
    let (client, mut driver) = tokio::time::timeout(HANDSHAKE_TIMEOUT, device.connect()).await
        .map_err(|_| format!("{label}: Rynk handshake timed out"))?
        .map_err(|e| format!("{label}: {e}"))?;
    let work = async {
        #[cfg(not(target_os = "linux"))]
        let first_identity=if opt.direct_identity.is_some(){
            let info=required(client.get_device_info()).await?;
            verify_direct_identity(opt,transport,info.product_name.as_str(),info.serial_number.as_str(),None)?;
            Some((info.product_name.to_string(),info.serial_number.to_string()))
        }else{None};
        #[cfg(not(target_os = "linux"))]
        let first_tuple=first_identity.as_ref().map(|(p,s)|(p.as_str(),s.as_str()));
        #[cfg(not(target_os = "linux"))]
        if opt.layout {
            let mut layout=inspect_layout(&client,transport,labels,None).await?;
            if let Some(id)=&opt.direct_identity {
                let product=layout["device_info"]["product_name"].as_str().ok_or("Direct Rynk identity: missing layout product")?.to_owned();
                let serial=layout["device_info"]["serial_number"].as_str().ok_or("Direct Rynk identity: missing layout serial")?.to_owned();
                verify_direct_identity(opt,transport,&product,&serial,first_tuple)?;
                layout["direct_identity"]=json!(id.value());
                layout["direct_serial"]=json!(serial);
            }
            println!("{layout}");
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        let mut serial_lease=None;
        #[cfg(target_os = "linux")]
        let mut lease_identity=None;
        #[cfg(target_os = "linux")]
        if opt.paired_ble_id.is_some(){
            let info=required(client.get_device_info()).await?;
            verify_ephemeral_identity(opt,info.product_name.as_str(),info.serial_number.as_str())?;
            if opt.expected_serial.is_none(){serial_lease=Some(shared::ephemeral_lease(&follow::serial_guard_name(info.serial_number.as_str()))?);}
            lease_identity=Some((info.product_name.to_string(),info.serial_number.to_string()));
        }
        #[cfg(target_os = "linux")]
        let _serial_lease=serial_lease;
        #[cfg(target_os = "linux")]
        if opt.layout {
            let mut layout=inspect_layout(&client,transport,labels,None).await?;
            if opt.paired_ble_id.is_some(){
                let product=layout["device_info"]["product_name"].as_str().ok_or("Missing Rynk product")?;
                let serial=layout["device_info"]["serial_number"].as_str().ok_or("Missing Rynk serial")?;
                verify_ephemeral_identity(opt,product,serial)?;
                if lease_identity.as_ref().is_none_or(|(p,s)|p!=product||s!=serial){return Err("Rynk identity changed after acquiring lease".into())}
                let serial=serial.to_owned();layout["direct_serial"]=json!(serial);
            }
            println!("{}",layout);
            return Ok(());
        }
        let info = required(client.get_device_info()).await?;
        #[cfg(target_os = "linux")]
        verify_ephemeral_identity(opt,info.product_name.as_str(),info.serial_number.as_str())?;
        let mut status = Status { connected:true, device:Some(info.product_name.to_string()), transport:Some(transport), direct_serial:opt.paired_ble_id.as_ref().map(|_|info.serial_number.to_string()), ..Status::default() };
        #[cfg(not(target_os = "linux"))]
        {
            verify_direct_identity(opt,transport,info.product_name.as_str(),info.serial_number.as_str(),first_tuple)?;
            status.direct_identity=opt.direct_identity.as_ref().map(|id|id.value().to_owned());
            status.direct_serial=opt.direct_identity.as_ref().map(|_|info.serial_number.to_string());
        }
        refresh(&client, &mut status, labels).await?;
        emit(&status,opt,last);
        if !opt.watch { return Ok(()) }
        let mut tick = tokio::time::interval(RESYNC);
        tick.tick().await;
        loop {
            tokio::select! {
                topic = client.next_topic() => {
                    status.topic(topic,labels);
                    emit(&status,opt,last);
                }
                _ = tick.tick() => {
                    #[cfg(not(target_os = "linux"))]
                    if first_tuple.is_some(){
                        let info=required(client.get_device_info()).await?;
                        verify_direct_identity(opt,transport,info.product_name.as_str(),info.serial_number.as_str(),first_tuple)?;
                    }
                    refresh(&client,&mut status,labels).await?;
                    emit(&status,opt,last);
                }
            }
        }
    };
    tokio::select! {
        err = driver.run(&client) => Err(format!("{label}: {err}")),
        result = work => result,
    }
}

// bluest 0.7's BlueZ synchronous GATT UUID access bridges to async via
// tokio::task::block_in_place + Handle::block_on. A current-thread runtime
// panics on this real BLE path. Two worker threads keep the host bounded
// while permitting the library's supported blocking bridge.
fn host_runtime() -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
}
fn main() {
    let runtime = host_runtime().unwrap_or_else(|err| {
        eprintln!("Cannot start RMK host runtime: {err}");
        std::process::exit(1);
    });
    runtime.block_on(run_main());
}
async fn run_main() {
    let opt = match parse(std::env::args().skip(1)) {
        Ok(Some(opt)) => opt,
        Ok(None) => { print!("{HELP}"); return; }
        Err(err) => { eprintln!("{err}\n{HELP}"); std::process::exit(2); }
    };
    #[cfg(target_os = "linux")]
    if opt.socket.is_some() {
        let result=if opt.serve { shared::serve(&opt).await } else { shared::client(&opt).await };
        if let Err(err)=result { eprintln!("{err}"); std::process::exit(1); }
        return;
    }
    if opt.list { println!("{}", discover_all(&opt).await); return }
    let labels = layer_names();
    #[cfg(target_os = "linux")]
    if opt.paired_ble_id.is_some(){
        // GUI holds an anonymous stdin pipe open; EOF cancels the work and
        // drops the runtime leases even during discovery/handshake/read.
        let (closed,rx)=tokio::sync::oneshot::channel();
        std::thread::spawn(move||{let _=std::io::copy(&mut std::io::stdin(),&mut std::io::sink());let _=closed.send(());});
        tokio::select!{_=rx=>{},_=run_direct(&opt,&labels)=>{}}
        return
    }
    run_direct(&opt,&labels).await;
}
async fn run_direct(opt:&Options,labels:&[String]){
    let mut last = None;
    loop {
        let outcome = match discover_one(opt).await {
            Ok(Some(Device::Usb(d))) => session(d,"usb",opt,labels,&mut last).await,
            Ok(Some(Device::Ble(d))) => session(d,"ble",opt,labels,&mut last).await,
            Ok(None) => {
                if opt.layout { println!("{}", layout_offline(&opt,None)); }
                else { emit(&Status::disconnected(&opt,None),&opt,&mut last); }
                Ok(())
            }
            Err(e) => Err(e),
        };
        #[cfg(not(target_os = "linux"))]
        let identity_changed=outcome.as_ref().err().is_some_and(|e|e.starts_with("Direct Rynk identity:")||e.contains("Selected BLE advertisement changed"));
        if let Err(e) = outcome {
            if opt.layout { println!("{}", layout_offline(&opt,Some(e))); }
            else { emit(&Status::disconnected(&opt,Some(e)),&opt,&mut last); }
        }
        if !opt.watch || opt.paired_ble_id.is_some() { break }
        #[cfg(not(target_os = "linux"))]
        if identity_changed || opt.direct_identity.is_none() ||
            (matches!(&opt.direct_identity,Some(DirectIdentity::BleId(_)))&&opt.direct_expected_serial.is_none()) { break } // no name-only or unpinned BLE reattachment
        tokio::time::sleep(RETRY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rynk::rmk_types::{ble::BleState, connection::UsbState};
    #[test]
    fn host_runtime_supports_bluest_sync_uuid_bridge() {
        // Exact shape of bluest 0.7's ServiceImpl::uuid on Linux:
        // call block_in_place from inside the same host runtime, then use
        // its Handle to drive an async operation. The old runtime panics.
        let rt=host_runtime().expect("host runtime");
        assert_eq!(rt.handle().runtime_flavor(), tokio::runtime::RuntimeFlavor::MultiThread);
        rt.block_on(async {
            async fn bridge() -> u8 {
                let handle=tokio::runtime::Handle::current();
                tokio::task::block_in_place(move || handle.block_on(async {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                    42
                }))
            }
            assert_eq!(bridge().await,42); // main direct/session path
            assert_eq!(tokio::spawn(bridge()).await.unwrap(),42); // owner worker path
        });
    }
    #[test]
    fn follow_cli_never_implies_edit_permission_or_unenrolled_auto_owner() {
        let args=|extra:&[&str]| {
            let mut a=vec!["--serve","--socket","/tmp/test.sock","--device","shortblock"];
            a.extend_from_slice(extra);
            parse(a.into_iter().map(str::to_owned))
        };
        assert!(args(&[]).is_err());
        assert!(args(&["--follow-serial","rynk:abc123"]).is_err());
        assert!(args(&["--follow-serial","rynk:abc123","--ble-id","invalid"]).is_err());
        assert!(args(&["--follow-serial","rynk:RMK","--ble-id","invalid"]).is_err());
        assert!(args(&["--follow-serial","rynk:abc123","--ble-id","invalid","--allow-key-edits"]).is_err());
        assert!(args(&["--follow-serial","rynk:abc123","--ble-id","invalid","--transport","usb"]).is_err());
        assert!(parse(["--list","--follow-serial","rynk:abc123","--ble-id","invalid"].into_iter().map(str::to_owned)).is_err());
    }
    #[test]
    fn labels_follow_shared_config_and_unknown_product_falls_back() {
        let labels=layer_names();
        assert_eq!(labels.len(),12);
        let mut s=Status {device:Some("shortblock".into()), ..Status::default()};
        s.layer(8,&labels);
        assert_eq!(s.layer_name.as_deref(),Some("fkeys"));
        s.device=Some("unknown".into()); s.layer(8,&labels);
        assert_eq!(s.layer_name.as_deref(),Some("L8"));
    }
    #[test]
    fn select_profile_suffix_only() {
        assert!(name_matches("shortblock_10",Some("SHORTBLOCK"),false));
        assert!(name_matches("ironhorse",Some("ironhorse"),false));
        assert!(!name_matches("shortblock_fake",Some("shortblock"),false));
        assert!(!name_matches("portajohn",Some("shortblock"),false));
    }
    #[test]
    fn exact_device_matches_only_selected_advertisement_and_refuses_duplicates() {
        let opt=parse(["--transport","ble","--device","shortblock_2","--exact-device"].map(str::to_string)).unwrap().unwrap();
        let names=vec!["shortblock_2".into(),"shortblock_2_3".into(),"SHORTBLOCK_2".into()];
        assert_eq!(choose_label(&names,&opt).unwrap(),Some(0));
        assert!(choose_label(&names[1..],&opt).unwrap().is_none());
        let duplicate=vec!["shortblock_2".into(),"shortblock_2".into()];
        assert!(choose_label(&duplicate,&opt).is_err());
        assert!(!name_matches("shortblock_2",Some("shortblock"),true));
        assert!(name_matches("shortblock_2",Some("shortblock"),false));
        assert!(parse(["--exact-device"].map(str::to_string)).is_err());
        assert!(parse(["--exact-device","--device","shortblock"].map(str::to_string)).is_err());
    }
    #[test]
    fn topic_updates_only_status_and_renders_unavailable_truthfully() {
        let mut s=Status { connected:true,device:Some("portajohn".into()),transport:Some("usb"),..Status::default() };
        let labels=layer_names();
        s.topic(TopicEvent::LayerChange(1),&labels);
        s.topic(TopicEvent::WpmUpdate(64),&labels);
        s.topic(TopicEvent::BatteryStatusChange(BatteryStatus::Unavailable),&labels);
        s.topic(TopicEvent::LedIndicatorChange(LedIndicator::CAPS_LOCK),&labels);
        let mut c=ConnectionStatus::new();
        c.ble.truncate(10);
        c.usb=UsbState::Configured; c.selected=9; c.ble[9].state=BleState::Connected; c.ble[9].bonded=true;
        s.topic(TopicEvent::ConnectionChange(c),&labels);
        assert_eq!(s.layer_name.as_deref(),Some("symbols"));
        assert_eq!(s.profile_number,Some(10));
        assert_eq!(s.wpm,Some(64));
        assert_eq!(s.battery_percent,None);
        assert_eq!(s.active_transport,Some("usb"));
        assert!(waybar(&s)["text"].as_str().unwrap().contains("CAPS"));
        assert!(waybar(&s)["text"].as_str().unwrap().contains("◆ SYM · BT9 · 64 WPM"));
        assert!(waybar(&s)["class"].as_array().unwrap().iter().any(|v| v == "layer-1"));
        assert!(waybar(&s)["tooltip"].as_str().unwrap().contains("BT9"));
        assert!(waybar(&s)["tooltip"].as_str().unwrap().contains("unavailable"));
    }
    #[test]
    fn waybar_uses_raw_zero_based_profile_and_distinguishes_zero_wpm() {
        let mut s = Status { connected:true, device:Some("shortblock".into()), ..Status::default() };
        let mut c = ConnectionStatus::new();
        c.ble.truncate(10);
        c.selected=0;
        s.connection(c);
        assert_eq!(s.profile,Some(0));
        assert_eq!(s.profile_number,Some(1));
        assert!(waybar(&s)["text"].as_str().unwrap().contains("BT0 · — WPM"));
        assert!(waybar(&s)["tooltip"].as_str().unwrap().contains("WPM unavailable"));
        s.topic(TopicEvent::WpmUpdate(0), &layer_names());
        assert!(waybar(&s)["text"].as_str().unwrap().contains("BT0 · 0 WPM"));
        assert!(waybar(&s)["tooltip"].as_str().unwrap().contains("0 WPM"));
        s.topic(TopicEvent::WpmUpdate(73), &layer_names());
        assert!(waybar(&s)["text"].as_str().unwrap().contains("BT0 · 73 WPM"));
        assert_eq!(layer_badge("default_layer"), "BASE");
        assert_eq!(layer_badge("numpad"), "NUM");
        assert_eq!(layer_badge("L7"), "L7");
    }
    #[test]
    fn inspect_preserves_serialized_actions_and_matrix_order() {
        use rynk::rmk_types::action::Action;
        let actions = [KeyAction::No,KeyAction::Transparent,KeyAction::Single(Action::LayerOn(1)),KeyAction::No];
        let map=keymap_json(1,2,2,&actions,&["base".into(),"other".into()]).unwrap();
        assert_eq!(map["rows"],1);
        assert_eq!(map["cols"],2);
        assert_eq!(map["layers"],2);
        assert_eq!(map["actions"][0],"No");
        assert_eq!(map["actions"][1],"Transparent");
        assert_eq!(map["actions"][2],json!({"Single":{"LayerOn":1}}));
        assert_eq!(map["labels"][2],"Single(LayerOn(1))");
        assert_eq!(map["layer_names"][1],"other");
        assert!(keymap_json(1,2,2,&actions[..3],&[]).is_err());
    }
    #[test]
    fn inspect_geometry_uses_upstream_center_and_rotation_schema() {
        use rynk::layout::{Key,LayoutInfo,Rect,Variant};
        let layout=LayoutInfo {
            default_variant:0,variants:vec![Variant{
                name:"fixture".into(),encoders:vec![],keys:vec![Key {
                    row:3,col:4,r:14.0,rect:Rect{x:2.25,y:3.5,w:1.0,h:1.0},rect2:None,pivot:None
                }]
            }]
        };
        let out=serde_json::to_value(layout).unwrap();
        let key=&out["variants"][0]["keys"][0];
        assert_eq!(key["row"],3);
        assert_eq!(key["col"],4);
        assert_eq!(key["rect"]["x"],2.25);
        assert_eq!(key["rect"]["y"],3.5);
        assert_eq!(key["r"],14.0);
        assert!(key["rect2"].is_null());
    }
    #[test]
    fn inspect_keeps_offline_schema_and_disallows_monitor_modes() {
        let opt=parse(["--device","shortblock","--layout"].map(str::to_string)).unwrap().unwrap();
        let s=layout_offline(&opt,None);
        assert_eq!(s["connected"],false);
        assert_eq!(s["device"],"shortblock");
        assert!(s["layout"].is_null() && s["keymap"].is_null() && s["lock"].is_null());
        assert!(parse(["--layout","--watch"].map(str::to_string)).is_err());
        assert!(parse(["--layout","--list"].map(str::to_string)).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn shared_modes_require_explicit_owner_and_no_client_fallback() {
        let owner=parse(["--serve","--socket","/tmp/example.sock","--transport","usb","--device","shortblock","--exact-device"].map(str::to_string)).unwrap().unwrap();
        assert!(owner.serve && owner.exact_device);
        let subscriber=parse(["--socket","/tmp/example.sock","--watch","--waybar"].map(str::to_string)).unwrap().unwrap();
        assert!(!subscriber.serve && subscriber.watch && subscriber.waybar && subscriber.device.is_none());
        assert!(parse(["--socket","/tmp/example.sock","--device","shortblock"].map(str::to_string)).is_err());
        assert!(parse(["--serve","--socket","/tmp/example.sock"].map(str::to_string)).is_err());
        assert!(parse(["--stop"].map(str::to_string)).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn edits_require_explicit_owner_or_socket_client_mode() {
        assert!(parse(["--edit-preview","1","2","3","A"].map(str::to_string)).is_err());
        assert!(parse(["--socket","/tmp/test.sock","--edit-preview","1","2","3","KbPower"].map(str::to_string)).is_err());
        assert!(parse(["--socket","/tmp/test.sock","--edit-preview","1","2","3","A","--watch"].map(str::to_string)).is_err());
        assert!(parse(["--socket","/tmp/test.sock","--allow-key-edits"].map(str::to_string)).is_err());
        let opt=parse(["--socket","/tmp/test.sock","--edit-preview","1","2","3","A"].map(str::to_string)).unwrap().unwrap();
        assert!(matches!(opt.key_edit,Some(EditCli::Preview(edit::Position{layer:1,row:2,col:3},_))));
    }
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn non_linux_rejects_all_shared_owner_and_waybar_modes() {
        for args in [
            vec!["--socket","/tmp/test.sock","--watch"],
            vec!["--serve","--socket","/tmp/test.sock","--transport","usb","--device","shortblock","--exact-device"],
            vec!["--socket","/tmp/test.sock","--edit-preview","0","0","0","A"],
            vec!["--socket","/tmp/test.sock","--stop"],
            vec!["--watch","--waybar"],
            vec!["--bound-edit-serial","rynk:test"],
            vec!["--paired-ble-id","\"fixture\""],
            vec!["--expected-serial","rynk:test"],
            vec!["--expected-product","shortblock"],
        ] { assert!(parse(args.into_iter().map(str::to_owned)).is_err()); }
        for args in [vec!["--list"],vec!["--layout"],vec!["--watch","--transport","ble","--device","shortblock_2","--exact-device"]] {
            assert!(parse(args.into_iter().map(str::to_owned)).unwrap().is_some());
        }
        let stable=parse(["--watch","--transport","usb","--device","shortblock","--exact-device","--direct-usb-serial","rynk:abc"].map(str::to_owned)).unwrap().unwrap();
        assert!(matches!(stable.direct_identity,Some(DirectIdentity::UsbSerial(s)) if s=="rynk:abc"));
        for extra in [
            vec!["--direct-usb-serial","rynk:RMK"],
            vec!["--direct-usb-serial","rynk:abc","--transport","ble","--device","shortblock","--exact-device"],
            vec!["--direct-usb-serial","rynk:abc","--transport","usb","--device","shortblock"],
            vec!["--direct-ble-id","invalid","--transport","ble","--device","shortblock","--exact-device"],
            vec!["--direct-expected-serial","rynk:abc","--watch","--transport","ble","--device","shortblock_2","--exact-device"],
            vec!["--direct-expected-serial","rynk:abc","--direct-expected-product","shortblock","--direct-usb-serial","rynk:abc","--watch","--transport","usb","--device","shortblock","--exact-device"],
        ] { assert!(parse(extra.into_iter().map(str::to_owned)).is_err()); }
    }
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn direct_authoritative_identity_rejects_changed_serial_and_product(){
        let mut opt=parse(["--transport","usb","--device","fixture","--exact-device","--direct-usb-serial","rynk:one","--layout"].map(str::to_owned)).unwrap().unwrap();
        assert!(verify_direct_identity(&opt,"usb","fixture","rynk:one",None).is_ok());
        assert!(verify_direct_identity(&opt,"usb","fixture","rynk:two",Some(("fixture","rynk:one"))).is_err());
        opt.direct_identity=Some(DirectIdentity::BleId("fixture-os-id".into()));
        opt.device=Some("fixture_2".into());
        assert!(verify_direct_identity(&opt,"ble","fixture","rynk:one",None).is_ok());
        assert!(verify_direct_identity(&opt,"ble","fixture","rynk:two",Some(("fixture","rynk:one"))).is_err());
        assert!(verify_direct_identity(&opt,"ble","fixture_2","rynk:one",Some(("fixture","rynk:one"))).is_err());
        opt.direct_expected_serial=Some("rynk:one".into());opt.direct_expected_product=Some("fixture".into());
        assert!(verify_direct_identity(&opt,"ble","fixture","rynk:one",None).is_ok());
        assert!(verify_direct_identity(&opt,"ble","fixture","rynk:two",None).is_err()); // first GET on reconnect
        assert!(verify_direct_identity(&opt,"ble","fixture","rynk:RMK",None).is_err());
    }
    #[test]
    fn offline_and_invalid_arguments() {
        let opt=parse(["--device","shortblock","--watch"].map(str::to_string)).unwrap().unwrap();
        let s=Status::disconnected(&opt,None);
        assert!(!s.connected);
        assert!(waybar(&s)["text"].as_str().unwrap().contains("offline"));
        assert!(parse(["--transport","bogus"].map(str::to_string)).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn bound_edits_require_manual_opt_in_exact_identity_and_transport() {
        let parse_owner=|extra:&[&str]|{
            let mut args=vec!["--serve","--socket","/tmp/test.sock","--transport","usb","--device","shortblock","--exact-device"];
            args.extend_from_slice(extra);parse(args.into_iter().map(str::to_owned))
        };
        assert!(parse_owner(&["--bound-edit-serial","rynk:fixture"]).is_err());
        assert!(parse_owner(&["--allow-key-edits","--bound-edit-serial","rynk:RMK"]).is_err());
        assert!(parse_owner(&["--allow-key-edits","--bound-edit-serial","rynk:fixture"]).unwrap().unwrap().bound_edit.is_some());
        assert!(parse_owner(&["--allow-key-edits","--bound-edit-serial","rynk:fixture","--transport","ble"]).is_err());
        assert!(parse_owner(&["--allow-key-edits","--follow-serial","rynk:fixture","--ble-id","invalid","--bound-edit-serial","rynk:fixture"]).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn paired_ble_protocol_identity_is_pinned_not_advertisement_only(){
        let mut opt=parse(["--transport","ble","--device","shortblock_2","--exact-device","--layout"].map(str::to_string)).unwrap().unwrap();
        opt.paired_ble_id=Some("fixture".into());
        assert!(verify_ephemeral_identity(&opt,"shortblock","rynk:abc").is_ok());
        assert!(verify_ephemeral_identity(&opt,"same-name-other","rynk:abc").is_err());
        assert!(verify_ephemeral_identity(&opt,"shortblock","rynk:RMK").is_err());
        opt.expected_serial=Some("rynk:abc".into());
        opt.expected_product=Some("shortblock".into());
        assert!(verify_ephemeral_identity(&opt,"shortblock_2","rynk:abc").is_err());
        assert!(verify_ephemeral_identity(&opt,"shortblock","rynk:def").is_err());
        assert!(verify_ephemeral_identity(&opt,"shortblock","rynk:abc").is_ok());
    }

}
