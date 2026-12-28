//! Apple-only byte transport; uses the exact upstream Rust protocol client.
//! Based on the public upstream rynk-ble byte-link contract, not an alternate protocol.
//! Keep adapter/device outside the session so we can explicitly close even on timeout.
use super::{ExpectedIdentity, exact_index, one_shot};
use std::{io, time::Duration};
use async_stream::stream;
use bluest::{Adapter, Characteristic, Device, Uuid};
use futures_util::{StreamExt, stream::BoxStream};
use rynk::{Client, RynkDevice, RynkHostError, io::{ErrorType, Read, Write}};
use rynk::rmk_types::protocol::rynk::{
    RYNK_SERVICE_UUID, RYNK_INPUT_CHAR_UUID, RYNK_OUTPUT_CHAR_UUID,
};
use tokio::sync::oneshot;

const SERVICE: Uuid = Uuid::from_u128(RYNK_SERVICE_UUID);
const INPUT: Uuid = Uuid::from_u128(RYNK_INPUT_CHAR_UUID);
const OUTPUT: Uuid = Uuid::from_u128(RYNK_OUTPUT_CHAR_UUID);
const DISCOVERY: Duration = Duration::from_secs(8);
const SESSION: Duration = Duration::from_secs(20);
const CLOSE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub struct Candidate { pub os_id: String, pub name: String }
pub struct Picker {
    adapter: Adapter,
    devices: Vec<(Candidate, Device)>,
}
#[derive(Debug)]
pub struct Snapshot {
    pub product: String,
    pub serial: String,
    pub layer: u8,
}
impl Picker {
    /// Foreground user action only. No scan, name guessing or pairing requests.
    /// The app must supply NSBluetoothAlwaysUsageDescription and OS consent.
    pub async fn discover_connected() -> Result<Self, String> {
        tokio::time::timeout(DISCOVERY, async {
            let adapter = Adapter::default().await.map_err(|e| e.to_string())?;
            adapter.wait_available().await.map_err(|e| e.to_string())?;
            let mut devices = Vec::new();
            for device in adapter.connected_devices_with_services(&[SERVICE]).await.map_err(|e| e.to_string())? {
                let os_id = serde_json::to_string(&device.id()).map_err(|e| e.to_string())?;
                let name = device.name_async().await.unwrap_or_else(|_| "Unnamed connected keyboard".into());
                devices.push((Candidate { os_id, name }, device));
            }
            Ok(Self { adapter, devices })
        }).await.map_err(|_| "Bluetooth permission, power or discovery timed out".to_owned())?
    }
    pub fn candidates(&self) -> impl Iterator<Item = &Candidate> {
        self.devices.iter().map(|(candidate, _)| candidate)
    }
    /// One-shot picker: no automatic retry or background connection. The caller must
    /// await completion (including cleanup); cancel via channel, never abort the task.
    /// BLE has no trusted USB descriptor: require the exact product + physical serial
    /// previously read from the physical board over USB, in addition to VID/PID.
    pub async fn probe(
        self, selected_os_id: &str, expected: &ExpectedIdentity, cancel: oneshot::Receiver<()>,
    ) -> Result<Snapshot, String> {
        let i = exact_index(self.devices.iter().map(|(c, _)| c.os_id.as_str()), selected_os_id)?;
        let (candidate, device) = &self.devices[i];
        let link = Link { adapter: &self.adapter, device, label: &candidate.name };
        let attempted = std::cell::Cell::new(false);
        let work = async {
            attempted.set(true);
            let (client, mut driver) = link.connect().await.map_err(|e| e.to_string())?;
            tokio::select! {
                e = driver.run(&client) => Err(e.to_string()),
                result = snapshot(&client, expected) => result,
            }
        };
        // This central owns only its local app attachment. Apple's cancel does not
        // inherently detach other system/app clients. Verify typing on real hardware.
        let cleanup = async {
            if !attempted.get() { return Ok(()); }
            self.adapter.disconnect_device(device).await.map_err(|e| e.to_string())
        };
        one_shot(work, cleanup, cancel, SESSION, CLOSE).await
    }
}
async fn snapshot(client: &Client, expected: &ExpectedIdentity) -> Result<Snapshot, String> {
    let info = client.get_device_info().await.map_err(|e| e.to_string())?;
    expected.verify(info.vendor_id, info.product_id, info.product_name.as_str(), info.serial_number.as_str())?;
    // Only after the exact identity gate. No matrix, keymap, topics, config or unlock.
    let layer = client.get_current_layer().await.map_err(|e| e.to_string())?;
    Ok(Snapshot { product: info.product_name.to_string(), serial: info.serial_number.to_string(), layer })
}

struct Link<'a> { adapter: &'a Adapter, device: &'a Device, label: &'a str }
struct Reader { stream: BoxStream<'static, io::Result<Vec<u8>>>, pending: Vec<u8> }
struct Writer(Characteristic);
impl ErrorType for Reader { type Error = io::Error; }
impl ErrorType for Writer { type Error = io::Error; }
impl Read for Reader {
    async fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        while self.pending.is_empty() {
            match self.stream.next().await {
                Some(Ok(data)) => self.pending = data,
                Some(Err(e)) => return Err(e),
                None => return Ok(0),
            }
        }
        let n = buf.len().min(self.pending.len());
        buf[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Ok(n)
    }
}
impl Write for Writer {
    async fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() { return Ok(0); }
        let n = buf.len().min(20);
        self.0.write(&buf[..n]).await.map_err(io::Error::other)?;
        Ok(n)
    }
    async fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
fn transport(stage: &'static str, error: impl std::fmt::Display) -> RynkHostError {
    RynkHostError::Transport(stage, error.to_string())
}
impl RynkDevice for Link<'_> {
    type Read = Reader;
    type Write = Writer;
    fn label(&self) -> String { self.label.to_owned() }
    async fn open(self) -> Result<(Reader, Writer), RynkHostError> {
        self.adapter.connect_device(self.device).await.map_err(|e| transport("connect", e))?;
        let services = self.device.discover_services_with_uuid(SERVICE).await.map_err(|e| transport("service", e))?;
        if services.len() != 1 { return Err(RynkHostError::DeviceNotFound("Expected exactly one custom Rynk service".into())); }
        let mut input = Vec::new();
        let mut output = Vec::new();
        for c in services[0].discover_characteristics().await.map_err(|e| transport("characteristics", e))? {
            match c.uuid_async().await.map_err(|e| transport("uuid", e))? {
                INPUT => input.push(c),
                OUTPUT => output.push(c),
                _ => {}
            }
        }
        if input.len() != 1 || output.len() != 1 {
            return Err(RynkHostError::DeviceNotFound("Expected exact custom Rynk characteristics".into()));
        }
        let input = input.pop().unwrap();
        let mut stream = stream! {
            match input.notify().await {
                Ok(updates) => {
                    yield Ok(Vec::new()); // subscription ready (not protocol bytes)
                    futures_util::pin_mut!(updates);
                    while let Some(data) = updates.next().await { yield data.map_err(io::Error::other); }
                }
                Err(e) => yield Err(io::Error::other(e)),
            }
        }.boxed();
        match stream.next().await {
            Some(Ok(_)) => Ok((Reader { stream, pending: Vec::new() }, Writer(output.pop().unwrap()))),
            Some(Err(e)) => Err(transport("notify", e)),
            None => Err(RynkHostError::Disconnected),
        }
    }
}
