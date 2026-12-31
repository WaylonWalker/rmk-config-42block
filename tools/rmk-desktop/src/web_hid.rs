//! Small read-only adapter for RMK's Rynk vendor WebHID interface.
//!
//! Wire schema pinned to rmk-rs/rmk c803cdf737f6f0b3395a7a0021434176a7009082 (Rynk 0.4).
//! The codec is intentionally standalone so its wire behavior can be tested
//! without pulling the embedded `rmk-types`/firmware dependency graph into a
//! browser build. WebHID bindings are gated to wasm32 and expect the features
//! listed in the module documentation below.

pub const USAGE_PAGE: u16 = 0xFF14;
pub const USAGE: u16 = 0x0061;
pub const REPORT_ID: u8 = 0;
pub const REPORT_SIZE: usize = 32;
pub const MAX_FRAME_SIZE: usize = 4096;
pub const REQUEST_TIMEOUT_MS: u32 = 4_000;
#[cfg(any(test, target_arch = "wasm32"))]
const SUPPORTED_PROTOCOL: (u8, u8) = (0, 4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Command {
    GetVersion = 0x0001,
    GetDeviceInfo = 0x000A,
    GetConnectionStatus = 0x0702,
    GetCurrentLayer = 0x0801,
    GetBatteryStatus = 0x0803,
    GetSleepState = 0x0806,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub vendor_id: u16,
    pub product_id: u16,
    pub product_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub rmk_version: (u8, u8, u8),
    pub vendor_id: u16,
    pub product_id: u16,
    pub manufacturer: String,
    pub product_name: String,
    pub serial_number: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatteryStatus {
    Unavailable,
    Available {
        charging: ChargeState,
        level: Option<u8>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeState {
    Charging,
    Discharging,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbState {
    Disabled,
    Enabled,
    Configured,
    Suspended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BleState {
    Advertising,
    Connected,
    Inactive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionType {
    Usb,
    Ble,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BleProfile {
    pub state: BleState,
    pub bonded: bool,
    pub suspended: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepState {
    Active,
    Idle,
    Sleep,
    Dormant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionStatus {
    pub usb: UsbState,
    pub ble: Vec<BleProfile>,
    pub selected: u8,
    pub preferred: ConnectionType,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    TooLarge,
    Malformed,
    WrongCommand,
    WrongSequence,
    Device(String),
    VersionMismatch { firmware: (u8, u8) },
    IdentityMismatch,
    Disconnected,
    TimedOut,
    Stale,
}

#[cfg(any(test, target_arch = "wasm32"))]
fn check_protocol_version(firmware: (u8, u8)) -> Result<(), Error> {
    if firmware != SUPPORTED_PROTOCOL {
        return Err(Error::VersionMismatch { firmware });
    }
    Ok(())
}

#[cfg(any(test, target_arch = "wasm32"))]
pub fn version_mismatch_message(firmware: (u8, u8)) -> String {
    format!(
        "Keyboard uses Rynk {}.{}; this Workbench uses {}.{}. Use a matching configurator before considering a firmware update. Do not reset or erase to fix this mismatch.",
        firmware.0, firmware.1, SUPPORTED_PROTOCOL.0, SUPPORTED_PROTOCOL.1
    )
}

pub fn request_frame(command: Command, sequence: u8) -> Vec<u8> {
    let raw = [
        (command as u16).to_le_bytes()[0],
        (command as u16).to_le_bytes()[1],
        sequence,
    ];
    cobs_encode(&raw)
}

pub fn report_chunks(frame: &[u8]) -> Result<Vec<[u8; REPORT_SIZE]>, Error> {
    if frame.is_empty() || frame.len() > MAX_FRAME_SIZE {
        return Err(Error::TooLarge);
    }
    Ok(frame
        .chunks(REPORT_SIZE)
        .map(|chunk| {
            let mut report = [0; REPORT_SIZE];
            report[..chunk.len()].copy_from_slice(chunk);
            report
        })
        .collect())
}

/// Join padded 32-byte input reports and return the first complete non-empty
/// COBS frame. Empty padding frames are ignored, as in Rynk's HID receiver.
#[cfg(test)]
pub fn collect_frame(reports: &[[u8; REPORT_SIZE]]) -> Result<Vec<u8>, Error> {
    let mut frame = Vec::new();
    for report in reports {
        for byte in report {
            if *byte == 0 {
                if !frame.is_empty() {
                    return Ok(cobs_decode(&frame)?);
                }
            } else {
                if frame.len() >= MAX_FRAME_SIZE {
                    return Err(Error::TooLarge);
                }
                frame.push(*byte);
            }
        }
    }
    Err(Error::Malformed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pending {
    pub generation: u64,
    pub sequence: u8,
    pub command: Command,
}

impl Pending {
    /// Browser exchange disposition: 0 = unrelated frame, 1 = exact reply,
    /// 2 = malformed/stale. Payload is still decoded only by the normal Rust path.
    #[cfg(any(test, target_arch = "wasm32"))]
    fn disposition(self, bytes: &[u8]) -> u8 {
        match self.accept(self.generation, bytes) {
            Ok(_) => 1,
            Err(Error::WrongCommand | Error::WrongSequence) => 0,
            Err(_) => 2,
        }
    }

    pub fn accept(self, generation: u64, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        if generation != self.generation {
            return Err(Error::Stale);
        }
        let raw = cobs_decode(bytes)?;
        if raw.len() < 4 {
            return Err(Error::Malformed);
        }
        let cmd = u16::from_le_bytes([raw[0], raw[1]]);
        if cmd != self.command as u16 {
            return Err(Error::WrongCommand);
        }
        if raw[2] != self.sequence {
            return Err(Error::WrongSequence);
        }
        Ok(raw[3..].to_vec())
    }
}

pub fn verify_identity(info: &DeviceInfo, expected: &Identity) -> Result<(), Error> {
    let base = &info.product_name;
    let same_product = &expected.product_name == base
        || expected
            .product_name
            .strip_prefix(base)
            .and_then(|suffix| suffix.strip_prefix('_'))
            .is_some_and(|suffix| suffix.parse::<u8>().is_ok());
    let unique_serial = info
        .serial_number
        .strip_prefix("rynk:")
        .is_some_and(|serial| {
            !serial.is_empty()
                && !serial.eq_ignore_ascii_case("RMK")
                && serial.bytes().all(|b| b.is_ascii_graphic())
        });
    if same_product
        && unique_serial
        && !base.trim().is_empty()
        && info.vendor_id == expected.vendor_id
        && info.product_id == expected.product_id
    {
        Ok(())
    } else {
        Err(Error::IdentityMismatch)
    }
}

pub fn decode_response(command: Command, payload: &[u8]) -> Result<Response, Error> {
    let mut d = Decoder::new(payload);
    let result = d.varint()?;
    if result != 0 {
        return Err(Error::Device(format!("Rynk error variant {result}")));
    }
    let value = match command {
        Command::GetVersion => Response::Version((d.byte()?, d.byte()?)),
        Command::GetDeviceInfo => {
            let version = (d.byte()?, d.byte()?, d.byte()?);
            let vendor_id = d.u16()?;
            let product_id = d.u16()?;
            Response::DeviceInfo(DeviceInfo {
                rmk_version: version,
                vendor_id,
                product_id,
                manufacturer: d.string()?,
                product_name: d.string()?,
                serial_number: d.string()?,
            })
        }
        Command::GetCurrentLayer => Response::CurrentLayer(d.byte()?),
        Command::GetBatteryStatus => {
            let status = match d.varint()? {
                0 => BatteryStatus::Unavailable,
                1 => {
                    let charging = match d.varint()? {
                        0 => ChargeState::Charging,
                        1 => ChargeState::Discharging,
                        2 => ChargeState::Unknown,
                        _ => return Err(Error::Malformed),
                    };
                    let level = match d.varint()? {
                        0 => None,
                        1 => Some(d.byte()?),
                        _ => return Err(Error::Malformed),
                    };
                    if level.is_some_and(|level| level > 100) {
                        return Err(Error::Malformed);
                    }
                    BatteryStatus::Available { charging, level }
                }
                _ => return Err(Error::Malformed),
            };
            Response::Battery(status)
        }
        Command::GetSleepState => Response::Sleep(match d.varint()? {
            0 => SleepState::Active,
            1 => SleepState::Idle,
            2 => SleepState::Sleep,
            3 => SleepState::Dormant,
            _ => return Err(Error::Malformed),
        }),
        Command::GetConnectionStatus => {
            let usb = match d.varint()? {
                0 => UsbState::Disabled,
                1 => UsbState::Enabled,
                2 => UsbState::Configured,
                3 => UsbState::Suspended,
                _ => return Err(Error::Malformed),
            };
            let count = d.varint()? as usize;
            if count > 32 {
                return Err(Error::TooLarge);
            }
            let mut ble = Vec::with_capacity(count);
            for _ in 0..count {
                let state = match d.varint()? {
                    0 => BleState::Advertising,
                    1 => BleState::Connected,
                    2 => BleState::Inactive,
                    _ => return Err(Error::Malformed),
                };
                let bonded = d.boolean()?;
                let suspended = d.boolean()?;
                // Rynk 0.4 BleStatus adds this field; only a connected host can suspend.
                if suspended && state != BleState::Connected { return Err(Error::Malformed); }
                ble.push(BleProfile { state, bonded, suspended });
            }
            let selected = d.byte()?;
            let preferred = match d.varint()? {
                0 => ConnectionType::Usb,
                1 => ConnectionType::Ble,
                _ => return Err(Error::Malformed),
            };
            Response::Connection(ConnectionStatus {
                usb,
                ble,
                selected,
                preferred,
            })
        }
    };
    if !d.done() {
        return Err(Error::Malformed);
    }
    Ok(value)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    Version((u8, u8)),
    DeviceInfo(DeviceInfo),
    CurrentLayer(u8),
    Battery(BatteryStatus),
    Connection(ConnectionStatus),
    Sleep(SleepState),
}

struct Decoder<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    fn varint(&mut self) -> Result<u32, Error> {
        let mut value = 0u32;
        for shift in (0..35).step_by(7) {
            let b = self.byte()?;
            if shift == 28 && b > 0x0f {
                return Err(Error::Malformed);
            }
            value |= ((b & 0x7f) as u32) << shift;
            if b & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Error::Malformed)
    }
    fn byte(&mut self) -> Result<u8, Error> {
        let b = *self.bytes.get(self.pos).ok_or(Error::Malformed)?;
        self.pos += 1;
        Ok(b)
    }
    // Postcard serializes unsigned integers as unsigned LEB128 varints.
    fn u16(&mut self) -> Result<u16, Error> {
        self.varint()?.try_into().map_err(|_| Error::Malformed)
    }
    fn boolean(&mut self) -> Result<bool, Error> {
        match self.varint()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::Malformed),
        }
    }
    fn string(&mut self) -> Result<String, Error> {
        let len = self.varint()? as usize;
        if len > 32 {
            return Err(Error::TooLarge);
        }
        let end = self.pos.checked_add(len).ok_or(Error::TooLarge)?;
        let s = std::str::from_utf8(self.bytes.get(self.pos..end).ok_or(Error::Malformed)?)
            .map_err(|_| Error::Malformed)?;
        self.pos = end;
        Ok(s.into())
    }
    fn done(&self) -> bool {
        self.pos == self.bytes.len()
    }
}

fn cobs_encode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() + 2);
    let mut code_at = 0;
    out.push(0);
    let mut code = 1u8;
    for &b in input {
        if b == 0 {
            out[code_at] = code;
            code_at = out.len();
            out.push(0);
            code = 1;
        } else {
            out.push(b);
            code = code.wrapping_add(1);
            if code == 0xff {
                out[code_at] = code;
                code_at = out.len();
                out.push(0);
                code = 1;
            }
        }
    }
    out[code_at] = code;
    out.push(0);
    out
}
fn cobs_decode(input: &[u8]) -> Result<Vec<u8>, Error> {
    let encoded = if input.last() == Some(&0) {
        &input[..input.len() - 1]
    } else {
        input
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < encoded.len() {
        let code = encoded[i] as usize;
        if code == 0 {
            return Err(Error::Malformed);
        }
        i += 1;
        let end = i.checked_add(code - 1).ok_or(Error::Malformed)?;
        if end > encoded.len() {
            return Err(Error::Malformed);
        }
        out.extend_from_slice(&encoded[i..end]);
        i = end;
        if code != 0xff && i < encoded.len() {
            out.push(0);
        }
    }
    Ok(out)
}

#[cfg(target_arch = "wasm32")]
pub mod browser {
    //! No `web-sys` HID feature is needed: this narrow surface uses browser JS
    //! bindings through wasm-bindgen. Minimum Cargo features: existing optional
    //! `wasm-bindgen` and `wasm-bindgen-futures`, enabled by the app's `web` feature.
    use super::*;
    use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};
    use wasm_bindgen_futures::JsFuture;

    #[wasm_bindgen(inline_js = r#"
      export function rynkSecureAvailable() {
        return !!(globalThis.isSecureContext && navigator.hid && navigator.hid.requestDevice);
      }
      // This non-async function invokes the chooser synchronously from the
      // caller's click handler, preserving transient browser user activation.
      export function rynkBeginChooser(usagePage, usage) {
        if (!rynkSecureAvailable()) throw new Error('WebHID requires a secure context and browser support');
        return navigator.hid.requestDevice({filters:[{usagePage, usage}]});
      }
      function deadline(promise, timeoutMs) {
        let timer;
        const timeout = new Promise((_, reject) => {
          timer = setTimeout(() => reject(new Error('Rynk WebHID timed out')), timeoutMs);
        });
        return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
      }
      export function rynkWatchDisconnect(device, callback) {
        const hid = navigator.hid;
        const onDisconnect = event => { if (event.device === device) callback(); };
        hid.addEventListener('disconnect', onDisconnect);
        return () => hid.removeEventListener('disconnect', onDisconnect);
      }
      export function rynkPause(ms) { return new Promise(resolve => setTimeout(resolve, ms)); }
      // A deadline rejects the caller, not the browser operation. Keep the
      // same device reserved until the underlying open/close really settles.
      const lifecycleBusy = new WeakSet();
      export async function rynkDisconnect(device) {
        if (lifecycleBusy.has(device)) throw new Error('Rynk WebHID lifecycle pending');
        if (!device.opened) return;
        lifecycleBusy.add(device);
        const closing = Promise.resolve().then(() => device.close())
          .finally(() => lifecycleBusy.delete(device));
        await deadline(closing, 4000);
        if (device.opened) throw new Error('Rynk WebHID handle still open');
      }
      export async function rynkOpen(device, usagePage, usage) {
        if (lifecycleBusy.has(device) || device.opened || !device.collections.some(c => c.usagePage === usagePage && c.usage === usage))
          throw new Error('Cannot open this Rynk WebHID collection');
        lifecycleBusy.add(device);
        const opening = Promise.resolve().then(() => device.open());
        try {
          await deadline(opening, 4000);
          if (!device.opened) throw new Error('Rynk WebHID handle did not open');
          lifecycleBusy.delete(device);
        } catch (error) {
          // Never let late cleanup race a newer open on this same object.
          opening.then(() => device.opened ? device.close() : undefined)
            .catch(() => {}).finally(() => lifecycleBusy.delete(device));
          throw error;
        }
      }
      export async function rynkExchange(device, reports, timeoutMs, maxBytes, reportId, reportSize, disposition) {
        if (!device.opened) throw new Error('Device is disconnected');
        let resolveReport, rejectReport;
        const result = new Promise((resolve, reject) => { resolveReport=resolve; rejectReport=reject; });
        let bytes=[];
        const hid = navigator.hid;
        const onDisconnect = event => { if (event.device === device) rejectReport(new Error('Device disconnected')); };
        const onReport = event => {
          if (event.reportId !== reportId) return;
          const data = event.data;
          if (data.byteLength !== reportSize) { rejectReport(new Error('Unexpected Rynk report size')); return; }
          for (let i=0;i<data.byteLength;i++) {
            const b=data.getUint8(i);
            if (b===0) {
              if (!bytes.length) continue;
              const frame = new Uint8Array([...bytes,0]);
              bytes = [];
              // The first frame can be an unsolicited topic or old response.
              // Keep parsing this report and wait for the exact command/seq.
              const decision = disposition(frame);
              if (decision===1) { resolveReport(frame); return; }
              if (decision!==0) { rejectReport(new Error('Malformed Rynk frame')); return; }
            }
            else { if (bytes.length >= maxBytes) { rejectReport(new Error('Rynk report limit exceeded')); return; } bytes.push(b); }
          }
        };
        device.addEventListener('inputreport', onReport);
        hid.addEventListener('disconnect', onDisconnect);
        try {
          const writes = Promise.resolve().then(async () => {
            for (const report of reports) await device.sendReport(reportId, report);
          });
          const [, reply] = await deadline(Promise.all([writes, result]), timeoutMs);
          return reply;
        } finally {
          device.removeEventListener('inputreport', onReport);
          hid.removeEventListener('disconnect', onDisconnect);
        }
      }
    "#)]
    extern "C" {
        #[wasm_bindgen(js_name=rynkSecureAvailable)]
        fn secure_available() -> bool;
        #[wasm_bindgen(catch, js_name=rynkBeginChooser)]
        fn begin_chooser(usage_page: u16, usage: u16) -> Result<js_sys::Promise, JsValue>;
        #[wasm_bindgen(js_name=rynkWatchDisconnect)]
        fn watch_disconnect(device: &JsValue, callback: &js_sys::Function) -> js_sys::Function;
        #[wasm_bindgen(js_name=rynkPause)]
        fn pause(ms: u32) -> js_sys::Promise;
        #[wasm_bindgen(js_name=rynkOpen)]
        fn open_device(device: &JsValue, usage_page: u16, usage: u16) -> js_sys::Promise;
        #[wasm_bindgen(js_name=rynkDisconnect)]
        fn close_device(device: &JsValue) -> js_sys::Promise;
        #[wasm_bindgen(js_name=rynkExchange)]
        fn exchange(
            device: &JsValue,
            reports: &js_sys::Array,
            timeout_ms: u32,
            max_bytes: u32,
            report_id: u8,
            report_size: usize,
            disposition: &js_sys::Function,
        ) -> js_sys::Promise;
    }

    pub fn secure_context_available() -> bool {
        secure_available()
    }

    /// Invoke from the explicit user click handler, without awaiting before
    /// this call. Resolving/opening the chosen device can happen asynchronously.
    pub fn begin_chooser_from_user_gesture() -> Result<js_sys::Promise, Error> {
        if !secure_context_available() {
            return Err(Error::Device("WebHID unavailable in this context".into()));
        }
        begin_chooser(USAGE_PAGE, USAGE).map_err(|_| Error::Disconnected)
    }

    pub async fn pause_between_samples() {
        let _ = JsFuture::from(pause(1500)).await;
    }

    pub struct DisconnectListener {
        remove: js_sys::Function,
        _callback: Closure<dyn FnMut()>,
    }

    impl Drop for DisconnectListener {
        fn drop(&mut self) {
            let _ = self.remove.call0(&JsValue::UNDEFINED);
        }
    }

    /// The chooser returns browser device objects. Identity strings are held
    /// only in memory and are never emitted to console/logging.
    pub struct WebHidAdapter {
        device: JsValue,
        generation: u64,
        sequence: u8,
        identity: Identity,
        reported: Option<DeviceInfo>,
    }
    impl WebHidAdapter {
        pub fn identity_of(device: &JsValue) -> Result<Identity, Error> {
            let property = |name| {
                js_sys::Reflect::get(device, &JsValue::from_str(name))
                    .map_err(|_| Error::IdentityMismatch)
            };
            let id = |name| {
                property(name)?
                    .as_f64()
                    .filter(|id| (1.0..=65535.0).contains(id) && id.fract() == 0.)
                    .map(|id| id as u16)
                    .ok_or(Error::IdentityMismatch)
            };
            let product_name = property("productName")?
                .as_string()
                .filter(|name| !name.trim().is_empty() && name.len() <= 96)
                .ok_or(Error::IdentityMismatch)?;
            Ok(Identity {
                vendor_id: id("vendorId")?,
                product_id: id("productId")?,
                product_name,
            })
        }
        pub async fn connect(device: JsValue, expected: Identity, current: impl Fn() -> bool) -> Result<Self, Error> {
            JsFuture::from(open_device(&device, USAGE_PAGE, USAGE))
                .await
                .map_err(|_| Error::Disconnected)?;
            let mut adapter = Self {
                device,
                generation: 1,
                sequence: 0,
                identity: expected,
                reported: None,
            };
            let checked = async {
                if !current() { return Err(Error::Stale); }
                let version = adapter.get_version().await?;
                if !current() { return Err(Error::Stale); }
                check_protocol_version(version)?;
                adapter.check_identity().await
            }
            .await;
            if let Err(error) = checked {
                let _ = adapter.disconnect().await;
                return Err(error);
            }
            Ok(adapter)
        }
        pub fn on_disconnect(&self, callback: impl FnMut() + 'static) -> DisconnectListener {
            let callback = Closure::<dyn FnMut()>::new(callback);
            let remove = watch_disconnect(&self.device, callback.as_ref().unchecked_ref());
            DisconnectListener {
                remove,
                _callback: callback,
            }
        }

        pub async fn check_identity(&mut self) -> Result<(String, String), Error> {
            let info = self.get_device_info().await?;
            verify_identity(&info, &self.identity)?;
            if let Some(previous) = &self.reported
                && previous != &info
            {
                return Err(Error::IdentityMismatch);
            }
            let product = info.product_name.clone();
            // Keep the full protocol serial within this session. The UI can
            // distinguish identical product names with a short local hint.
            let serial = info
                .serial_number
                .strip_prefix("rynk:")
                .ok_or(Error::IdentityMismatch)?;
            let suffix = if serial.len() > 4 {
                serial[serial.len() - 4..].to_owned()
            } else {
                "—".into()
            };
            self.reported = Some(info);
            Ok((product, suffix))
        }
        pub async fn disconnect(&mut self) -> Result<(), Error> {
            self.generation = self.generation.wrapping_add(1);
            JsFuture::from(close_device(&self.device)).await
                .map(|_| ()).map_err(|_| Error::Disconnected)
        }
        async fn call(&mut self, command: Command) -> Result<Response, Error> {
            let pending = Pending {
                generation: self.generation,
                sequence: self.sequence,
                command,
            };
            self.sequence = self.sequence.wrapping_add(1);
            let encoded = request_frame(command, pending.sequence);
            let chunks = report_chunks(&encoded)?;
            let reports = js_sys::Array::new();
            for chunk in chunks {
                reports.push(&js_sys::Uint8Array::from(&chunk[..]));
            }
            let classify = Closure::<dyn FnMut(js_sys::Uint8Array) -> u8>::new(move |frame: js_sys::Uint8Array| {
                pending.disposition(&frame.to_vec())
            });
            let result = JsFuture::from(exchange(
                &self.device,
                &reports,
                REQUEST_TIMEOUT_MS,
                MAX_FRAME_SIZE as u32,
                REPORT_ID,
                REPORT_SIZE,
                classify.as_ref().unchecked_ref(),
            ))
            .await
            .map_err(|_| Error::TimedOut)?;
            let generation = pending.generation;
            if self.generation != generation {
                return Err(Error::Stale);
            }
            let encoded = js_sys::Uint8Array::new(&result).to_vec();
            let payload = pending.accept(generation, &encoded)?;
            decode_response(command, &payload)
        }
        pub async fn get_version(&mut self) -> Result<(u8, u8), Error> {
            match self.call(Command::GetVersion).await? {
                Response::Version(v) => Ok(v),
                _ => Err(Error::Malformed),
            }
        }
        pub async fn get_device_info(&mut self) -> Result<DeviceInfo, Error> {
            match self.call(Command::GetDeviceInfo).await? {
                Response::DeviceInfo(v) => Ok(v),
                _ => Err(Error::Malformed),
            }
        }
        pub async fn get_current_layer(&mut self) -> Result<u8, Error> {
            match self.call(Command::GetCurrentLayer).await? {
                Response::CurrentLayer(v) => Ok(v),
                _ => Err(Error::Malformed),
            }
        }
        pub async fn get_battery_status(&mut self) -> Result<BatteryStatus, Error> {
            match self.call(Command::GetBatteryStatus).await? {
                Response::Battery(v) => Ok(v),
                _ => Err(Error::Malformed),
            }
        }
        pub async fn get_sleep_state(&mut self) -> Result<SleepState, Error> {
            match self.call(Command::GetSleepState).await? {
                Response::Sleep(v) => Ok(v),
                _ => Err(Error::Malformed),
            }
        }
        pub async fn get_connection_status(&mut self) -> Result<ConnectionStatus, Error> {
            match self.call(Command::GetConnectionStatus).await? {
                Response::Connection(v) => Ok(v),
                _ => Err(Error::Malformed),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reply(command: Command, seq: u8, payload: &[u8]) -> Vec<u8> {
        let mut raw = vec![(command as u16) as u8, ((command as u16) >> 8) as u8, seq];
        raw.extend(payload);
        cobs_encode(&raw)
    }
    #[test]
    fn incompatible_protocol_is_typed_and_actionable() {
        assert_eq!(check_protocol_version((0, 4)), Ok(()));
        for version in [(0, 2), (0, 3), (0, 5), (1, 4)] {
            assert_eq!(
                check_protocol_version(version),
                Err(Error::VersionMismatch { firmware: version })
            );
            let message = version_mismatch_message(version);
            assert!(message.contains(format!("Keyboard uses Rynk {}.{}", version.0, version.1).as_str()));
            assert!(message.contains("this Workbench uses 0.4"));
            assert!(message.contains("Use a matching configurator"));
            assert!(message.contains("Do not reset or erase"));
        }
    }
    #[test]
    fn report_padding_and_cobs_round_trip() {
        let request = request_frame(Command::GetVersion, 0x42);
        assert_eq!(cobs_decode(&request).unwrap(), [1, 0, 0x42]);
        let frame = reply(Command::GetVersion, 3, &[0, 0, 4]);
        let reports = report_chunks(&frame).unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(
            collect_frame(&reports).unwrap(),
            cobs_decode(&frame).unwrap()
        );
        assert_eq!(reports[0][REPORT_SIZE - 1], 0);
    }
    #[test]
    fn exact_identity_match_and_reject() {
        let info = DeviceInfo {
            rmk_version: (1, 2, 3),
            vendor_id: 0x1209,
            product_id: 42,
            manufacturer: "RMK".into(),
            product_name: "Board".into(),
            serial_number: "rynk:private".into(),
        };
        let expected = Identity {
            vendor_id: 0x1209,
            product_id: 42,
            product_name: "Board_2".into(),
        };
        assert_eq!(verify_identity(&info, &expected), Ok(()));
        let mut wrong = expected;
        wrong.product_id += 1;
        assert_eq!(verify_identity(&info, &wrong), Err(Error::IdentityMismatch));
    }
    #[test]
    fn stale_generation_and_sequence_are_rejected() {
        let pending = Pending {
            generation: 7,
            sequence: 9,
            command: Command::GetCurrentLayer,
        };
        let f = reply(Command::GetCurrentLayer, 9, &[3]);
        assert_eq!(pending.accept(8, &f), Err(Error::Stale));
        let wrong = reply(Command::GetCurrentLayer, 8, &[3]);
        assert_eq!(pending.accept(7, &wrong), Err(Error::WrongSequence));
        assert_eq!(pending.accept(7, &f), Ok(vec![3]));
    }
    #[test]
    fn disposition_ignores_other_command_and_sequence_but_not_bad_framing() {
        let pending = Pending { generation: 1, sequence: 255, command: Command::GetCurrentLayer };
        assert_eq!(pending.disposition(&reply(Command::GetCurrentLayer, 254, &[0, 4])), 0);
        assert_eq!(pending.disposition(&reply(Command::GetBatteryStatus, 255, &[0, 1, 1, 1, 87])), 0);
        assert_eq!(pending.disposition(&reply(Command::GetCurrentLayer, 255, &[0, 4])), 1);
        assert_eq!(pending.disposition(&[4, 1, 0]), 2);
        let wrapped = Pending { sequence: 0, ..pending };
        assert_eq!(wrapped.disposition(&reply(Command::GetCurrentLayer, 255, &[0, 4])), 0);
        assert_eq!(wrapped.disposition(&reply(Command::GetCurrentLayer, 0, &[0, 4])), 1);
    }
    #[test]
    fn typed_status_payloads_decode_exactly() {
        assert_eq!(
            decode_response(Command::GetCurrentLayer, &[0, 4]),
            Ok(Response::CurrentLayer(4))
        );
        assert_eq!(
            decode_response(Command::GetBatteryStatus, &[0, 1, 1, 1, 87]),
            Ok(Response::Battery(BatteryStatus::Available {
                charging: ChargeState::Discharging,
                level: Some(87)
            }))
        );
    }
    #[test]
    fn upstream_04_golden_connection_and_sleep_frames() {
        // Exact frames from c803cdf.../rmk-types/src/protocol/rynk/snapshots/wire_frames.snap.
        let pending = Pending { generation: 1, sequence: 1, command: Command::GetConnectionStatus };
        let frame = [0x04,0x02,0x07,0x01,0x05,0x02,0x02,0x01,0x01,0x01,0x02,0x01,0x03,0x01,0x01,0x00];
        let payload = pending.accept(1, &frame).unwrap();
        assert_eq!(decode_response(Command::GetConnectionStatus, &payload), Ok(Response::Connection(ConnectionStatus {
            usb: UsbState::Configured,
            ble: vec![BleProfile { state: BleState::Connected, bonded: true, suspended: false },
                      BleProfile { state: BleState::Advertising, bonded: true, suspended: false }],
            selected: 1, preferred: ConnectionType::Ble,
        })));
        let sleep = Pending { command: Command::GetSleepState, ..pending };
        assert_eq!(request_frame(Command::GetSleepState, 1), [0x04,0x06,0x08,0x01,0x00]);
        let payload = sleep.accept(1, &[0x04,0x06,0x08,0x01,0x02,0x02,0x00]).unwrap();
        assert_eq!(decode_response(Command::GetSleepState, &payload), Ok(Response::Sleep(SleepState::Sleep)));
        assert_eq!(request_frame(Command::GetVersion, 1), [0x02,0x01,0x02,0x01,0x00]);
        let version = Pending { command: Command::GetVersion, ..pending };
        let data = version.accept(1, &[0x02,0x01,0x02,0x01,0x01,0x02,0x04,0x00]).unwrap();
        assert_eq!(decode_response(Command::GetVersion, &data), Ok(Response::Version((0,4))));
    }
    #[test]
    fn strict_connection_and_sleep_reject_03_or_malformed_fields() {
        // Rynk0.3 had no suspended bool per profile.
        assert_eq!(decode_response(Command::GetConnectionStatus, &[0,3,1,1,1,0,1]), Err(Error::Malformed));
        assert_eq!(decode_response(Command::GetConnectionStatus, &[0,3,1,1,1,1,0,1]), Ok(Response::Connection(ConnectionStatus {
            usb: UsbState::Suspended, ble: vec![BleProfile { state: BleState::Connected,bonded:true,suspended:true }],
            selected: 0, preferred: ConnectionType::Ble
        })));
        for data in [&[0,3,1,1,1,2,0,1][..], &[0,3,1,0,1,1,0,1][..], &[0,3,1,1,1,1,0,1,0][..]] {
            assert_eq!(decode_response(Command::GetConnectionStatus,data),Err(Error::Malformed));
        }
        for (byte,state) in [(0,SleepState::Active),(1,SleepState::Idle),(2,SleepState::Sleep),(3,SleepState::Dormant)] {
            assert_eq!(decode_response(Command::GetSleepState,&[0,byte]),Ok(Response::Sleep(state)));
        }
        for data in [&[0][..],&[0,4][..],&[0,2,0][..]] {
            assert_eq!(decode_response(Command::GetSleepState,data),Err(Error::Malformed));
        }
    }
    #[test]
    fn device_info_uses_postcard_varints_and_bounded_strings() {
        let bytes = [
            0, 1, 2, 3, 0x89, 0x24, 0x2a, 3, b'R', b'M', b'K', 5, b'B', b'o', b'a', b'r', b'd', 0,
        ];
        let info = decode_response(Command::GetDeviceInfo, &bytes).unwrap();
        assert_eq!(
            info,
            Response::DeviceInfo(DeviceInfo {
                rmk_version: (1, 2, 3),
                vendor_id: 0x1209,
                product_id: 42,
                manufacturer: "RMK".into(),
                product_name: "Board".into(),
                serial_number: "".into()
            })
        );
        assert_eq!(
            decode_response(Command::GetDeviceInfo, &[0, 1, 2, 3, 0x89, 0x24, 0x2a, 33]),
            Err(Error::TooLarge)
        );
    }
}
