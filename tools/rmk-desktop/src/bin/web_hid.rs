//! Small read-only adapter for RMK's Rynk vendor WebHID interface.
//!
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Command {
    GetVersion = 0x0001,
    GetDeviceInfo = 0x000A,
    GetConnectionStatus = 0x0702,
    GetCurrentLayer = 0x0801,
    GetBatteryStatus = 0x0803,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub vendor_id: u16,
    pub product_id: u16,
    pub manufacturer: String,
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
    IdentityMismatch,
    Disconnected,
    TimedOut,
    Stale,
}

pub fn request_frame(command: Command, sequence: u8) -> Vec<u8> {
    let raw = [
        (command as u16).to_le_bytes()[0],
        (command as u16).to_le_bytes()[1],
        sequence,
        0,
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
    if info.vendor_id == expected.vendor_id
        && info.product_id == expected.product_id
        && info.manufacturer == expected.manufacturer
        && info.product_name == expected.product_name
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
                    BatteryStatus::Available { charging, level }
                }
                _ => return Err(Error::Malformed),
            };
            Response::Battery(status)
        }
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
                ble.push(BleProfile { state, bonded });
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
        if len > 256 {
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
    use wasm_bindgen::{JsValue, prelude::wasm_bindgen};
    use wasm_bindgen_futures::JsFuture;

    #[wasm_bindgen(inline_js = r#"
      export function rynkSecureAvailable() {
        return !!(globalThis.isSecureContext && navigator.hid && navigator.hid.requestDevice);
      }
      // This non-async function invokes the chooser synchronously from the
      // caller's click handler, preserving transient browser user activation.
      export function rynkBeginChooser() {
        if (!rynkSecureAvailable()) throw new Error('WebHID requires a secure context and browser support');
        return navigator.hid.requestDevice({filters:[{usagePage:0xFF14, usage:0x61}]});
      }
      export function rynkDisconnect(device) { if (device.opened) return device.close(); }
      export async function rynkOpen(device) {
        if (!device.collections.some(c => c.usagePage === 0xFF14 && c.usage === 0x61))
          throw new Error('Selected device has no Rynk WebHID collection');
        await device.open();
      }
      export async function rynkExchange(device, reports, timeoutMs, maxBytes) {
        if (!device.opened) throw new Error('Device is disconnected');
        let resolveReport, rejectReport;
        const result = new Promise((resolve, reject) => { resolveReport=resolve; rejectReport=reject; });
        let bytes=[], timer;
        const hid = navigator.hid;
        const onDisconnect = event => { if (event.device === device) rejectReport(new Error('Device disconnected')); };
        const onReport = event => {
          if (event.reportId !== 0) return;
          const data = event.data;
          for (let i=0;i<data.byteLength;i++) {
            const b=data.getUint8(i);
            if (b===0) { if (bytes.length) { resolveReport(new Uint8Array([...bytes,0])); return; } }
            else { if (bytes.length >= maxBytes) { rejectReport(new Error('Rynk report limit exceeded')); return; } bytes.push(b); }
          }
        };
        device.addEventListener('inputreport', onReport);
        hid.addEventListener('disconnect', onDisconnect);
        timer=setTimeout(() => rejectReport(new Error('Rynk request timed out')), timeoutMs);
        try {
          for (const report of reports) await device.sendReport(0, report);
          return await result;
        } finally { clearTimeout(timer); device.removeEventListener('inputreport', onReport); hid.removeEventListener('disconnect', onDisconnect); }
      }
    "#)]
    extern "C" {
        #[wasm_bindgen(js_name=rynkSecureAvailable)]
        fn secure_available() -> bool;
        #[wasm_bindgen(js_name=rynkBeginChooser)]
        fn begin_chooser() -> js_sys::Promise;
        #[wasm_bindgen(js_name=rynkOpen)]
        fn open_device(device: &JsValue) -> js_sys::Promise;
        #[wasm_bindgen(js_name=rynkDisconnect)]
        fn close_device(device: &JsValue) -> js_sys::Promise;
        #[wasm_bindgen(js_name=rynkExchange)]
        fn exchange(
            device: &JsValue,
            reports: &js_sys::Array,
            timeout_ms: u32,
            max_bytes: u32,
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
        Ok(begin_chooser())
    }

    /// The chooser returns browser device objects. Identity strings are held
    /// only in memory and are never emitted to console/logging.
    pub struct WebHidAdapter {
        device: JsValue,
        generation: u64,
        sequence: u8,
        identity: Identity,
    }
    impl WebHidAdapter {
        pub async fn connect(device: JsValue, expected: Identity) -> Result<Self, Error> {
            JsFuture::from(open_device(&device))
                .await
                .map_err(|_| Error::Disconnected)?;
            let mut adapter = Self {
                device,
                generation: 1,
                sequence: 0,
                identity: expected,
            };
            match adapter
                .get_device_info()
                .await
                .and_then(|info| verify_identity(&info, &adapter.identity).map(|_| info))
            {
                Ok(_) => Ok(adapter),
                Err(e) => {
                    adapter.disconnect().await;
                    Err(e)
                }
            }
        }
        pub async fn disconnect(&mut self) {
            self.generation = self.generation.wrapping_add(1);
            let _ = JsFuture::from(close_device(&self.device)).await;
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
            let result = JsFuture::from(exchange(
                &self.device,
                &reports,
                REQUEST_TIMEOUT_MS,
                MAX_FRAME_SIZE as u32,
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
    fn report_padding_and_cobs_round_trip() {
        let frame = reply(Command::GetVersion, 3, &[0, 3, 4]);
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
            serial_number: "private".into(),
        };
        let expected = Identity {
            vendor_id: 0x1209,
            product_id: 42,
            manufacturer: "RMK".into(),
            product_name: "Board".into(),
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
            decode_response(
                Command::GetDeviceInfo,
                &[0, 1, 2, 3, 0x89, 0x24, 0x2a, 0xff, 0xff, 0xff, 0xff, 0x10]
            ),
            Err(Error::TooLarge)
        );
    }
}
