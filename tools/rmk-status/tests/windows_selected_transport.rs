//! Source/build experiment only. No test invokes the real transport.
//! The binary/GUI never import this integration test, nor advertises its capability.
#![cfg(windows)]
#[path = "../research/native-lease/windows_gate.rs"]
mod windows_gate;
use windows_gate::Lease;
use std::{future::Future, time::Duration};
use rynk::{RynkDevice, RynkHostError};
use rynk::rmk_types::protocol::rynk::{
    RYNK_USB_INTERFACE_CLASS, RYNK_USB_INTERFACE_PROTOCOL, RYNK_USB_INTERFACE_SUBCLASS,
};
use rynk_usb::UsbDevice;
type Result<T> = std::result::Result<T,String>;
const DISCOVERY: Duration = Duration::from_secs(3);
const HANDSHAKE: Duration = Duration::from_secs(12);
const REQUEST: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Eq, PartialEq)]
struct Identity {
    product: String,
    serial: String,
    instance: String,
    parent: String,
    port: u32,
    vendor: u16,
    pid: u16,
}
fn canonical_instance(text: &str) -> Result<String> {
    // Do not use lossy UTF-16 conversion or a Debug representation of DeviceId.
    // Windows device-instance identifiers are case-insensitive; only accept an
    // unambiguous ASCII representation for this initial experiment.
    if text.is_empty() || text.len() > 512 || !text.bytes().all(|v| v.is_ascii_graphic()) {
        return Err("device instance ID unavailable or noncanonical".into());
    }
    Ok(text.to_ascii_uppercase())
}
fn valid_identity(id: &Identity) -> bool {
    let valid_serial = id.serial.len() <= 32 && id.serial.bytes().all(|v| v.is_ascii_graphic())
        && id.serial.strip_prefix("rynk:").is_some_and(|s| !s.is_empty() && !s.eq_ignore_ascii_case("RMK"));
    valid_serial && id.vendor == 0x4c4b && id.pid == 0x4643
        && !id.product.trim().is_empty() && id.product.len() <= 128 && !id.product.chars().any(char::is_control)
        && canonical_instance(&id.instance).is_ok_and(|value| value == id.instance)
        && canonical_instance(&id.parent).is_ok_and(|value| value == id.parent)
        && id.port != 0
}
struct SelectedLease {
    // Order is protocol, instance, physical port; release reverse order.
    _port: Lease,
    _instance: Lease,
    _serial: Lease,
}
impl SelectedLease {
    fn acquire(id: &Identity) -> Result<Self> {
        if !valid_identity(id) { return Err("invalid selected identity".into()); }
        let serial = Lease::acquire(&["protocol",&id.serial])?;
        let instance = Lease::acquire(&["endpoint",&id.instance])?;
        let port = Lease::acquire(&["physical-port",&id.parent,&id.port.to_string()])?;
        Ok(Self { _port: port, _instance: instance, _serial: serial })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Observed<T> { identity: Identity, enum_id: T }
fn select<T: Eq + Clone>(wanted: &Identity, rows: &[Observed<T>]) -> Result<Observed<T>> {
    if !valid_identity(wanted) { return Err("selected identity not valid".into()); }
    // Any same-serial, same-instance, or same-parent-port ambiguity is a hold,
    // even if only one of the conflicting entries has the expected product.
    let matches: Vec<_> = rows.iter().filter(|r| {
        let id = &r.identity;
        id.serial == wanted.serial || id.instance == wanted.instance || (id.parent == wanted.parent && id.port == wanted.port)
    }).collect();
    match matches.as_slice() {
        [entry] if entry.identity == *wanted => Ok((*entry).clone()),
        _ => Err("exact device unavailable, changed, or ambiguous".into()),
    }
}

async fn required<T>(request: impl Future<Output=std::result::Result<T,RynkHostError>>) -> Result<T> {
    tokio::time::timeout(REQUEST, request).await.map_err(|_| "read timed out".to_string())?
        .map_err(|e| format!("read denied or failed: {e}"))
}
async fn passive_rows() -> Result<Vec<Observed<nusb::DeviceId>>> {
    let rows = tokio::time::timeout(DISCOVERY, async { nusb::list_devices().await }).await
        .map_err(|_| "enumeration timed out".to_string())?
        .map_err(|e| format!("enumeration failed: {e}"))?;
    let mut result = Vec::new();
    for info in rows {
        let count = info.interfaces().filter(|i| {
            i.class()==RYNK_USB_INTERFACE_CLASS && i.subclass()==RYNK_USB_INTERFACE_SUBCLASS && i.protocol()==RYNK_USB_INTERFACE_PROTOCOL
        }).count();
        if count == 0 { continue; }
        // Ambiguous vendor interface count is never delegated to UsbDevice's first-match logic.
        if count != 1 { return Err("ambiguous Rynk vendor interfaces".into()); }
        let product = info.product_string().ok_or("cached product missing")?.to_string();
        let serial = info.serial_number().ok_or("cached serial missing")?.to_string();
        let instance = canonical_instance(info.instance_id().to_str().ok_or("invalid instance ID")?)?;
        let parent = canonical_instance(info.parent_instance_id().to_str().ok_or("invalid parent ID")?)?;
        result.push(Observed {
            identity: Identity { product,serial,instance,parent,port:info.port_number(),vendor:info.vendor_id(),pid:info.product_id() },
            enum_id: info.id(),
        });
    }
    Ok(result)
}

#[derive(Debug, Eq, PartialEq)]
struct ReadSnapshot { layer: u8 }

// Concrete future for production consideration, not exposed, never called by
// the tests. A selected exact passive snapshot must come from the same user
// interaction (no auto-select/fallback). Protocol GETs send request frames,
// but the only permitted operations are DeviceInfo and GetCurrentLayer.
#[allow(dead_code)]
async fn read_exact_layer(wanted: Identity) -> Result<ReadSnapshot> {
    let first = select(&wanted,&passive_rows().await?)?;
    let _leases = SelectedLease::acquire(&wanted)?;
    let second = select(&wanted,&passive_rows().await?)?;
    if first != second { return Err("enumeration changed while reserving".into()); }
    let devices = tokio::time::timeout(DISCOVERY,UsbDevice::discover()).await
        .map_err(|_|"vendor discovery timed out".to_string())?
        .map_err(|e|format!("vendor discovery failed: {e}"))?;
    let mut candidates = devices.into_iter().filter(|device| device.id() == second.enum_id);
    let device = candidates.next().ok_or("selected vendor interface missing")?;
    if candidates.next().is_some() || device.label() != wanted.product {
        return Err("vendor enumeration identity changed".into());
    }
    // Fence again after upstream discovery, before opening.
    if select(&wanted,&passive_rows().await?)? != second { return Err("identity changed just before claim".into()); }
    // This line uses the real upstream transport, but no test/entry point calls it.
    // No auto fallback, no edit lease, no UI, no actual physical qualification.
    let (client, mut driver) = tokio::time::timeout(HANDSHAKE,device.connect()).await
        .map_err(|_| "handshake timed out".to_string())?
        .map_err(|e| format!("handshake failed: {e}"))?;
    let work = async {
        let before = required(client.get_device_info()).await?;
        if before.product_name.as_str()!=wanted.product || before.serial_number.as_str()!=wanted.serial {
            return Err("postclaim protocol identity mismatch".into());
        }
        if select(&wanted,&passive_rows().await?)? != second { return Err("physical enumeration changed after claim".into()); }
        let layer = required(client.get_current_layer()).await?;
        let after = required(client.get_device_info()).await?;
        if after.product_name.as_str()!=wanted.product || after.serial_number.as_str()!=wanted.serial {
            return Err("protocol identity changed during read".into());
        }
        if select(&wanted,&passive_rows().await?)? != second { return Err("physical enumeration changed during read".into()); }
        Ok(ReadSnapshot {layer})
    };
    tokio::select! {
        err=driver.run(&client)=>Err(format!("driver ended: {err}")),
        result=work=>result,
    }
    // Driver and client drop before native lease handles.
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime,UNIX_EPOCH};
    fn fixture() -> Identity {
        let tag=format!("{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos());
        Identity { product:"synthetic-sam".into(),serial:format!("rynk:{tag}"),instance:format!("USB\\VID_4C4B&PID_4643\\{tag}"),
            parent:format!("USB\\ROOT_HUB\\{tag}"),port:2,vendor:0x4c4b,pid:0x4643 }
    }
    #[test] fn exact_or_hold() {
        let id=fixture();
        let row=Observed{identity:id.clone(),enum_id:42};
        assert_eq!(select(&id,&[row.clone()]).unwrap(),row);
        assert!(select::<u8>(&id,&[]).is_err());
        let mut changed=row.clone(); changed.identity.product.push('x');
        assert!(select(&id,&[changed.clone()]).is_err());
        assert!(select(&id,&[row.clone(),changed.clone()]).is_err());
        changed.identity.serial.push('x'); changed.identity.instance.push('x');
        assert!(select(&id,&[row.clone(),changed]).is_err()); // same port
        let mut changed=row.clone();changed.enum_id=43;
        assert_ne!(select(&id,&[changed]).unwrap(),row); // re-enumeration fences native handle changes
    }
    #[test] fn canonicalization_and_refusal() {
        assert_eq!(canonical_instance("usb\\root").unwrap(),"USB\\ROOT");
        assert!(canonical_instance("").is_err());assert!(canonical_instance("A\nB").is_err());
        let mut id=fixture();id.serial="rynk:rmk".into();assert!(!valid_identity(&id));
        id=fixture();id.port=0;assert!(!valid_identity(&id));
        id=fixture();id.pid=0x1234;assert!(!valid_identity(&id));
    }
    #[test] fn three_reservations_and_rollback() {
        let id=fixture();
        let lease=SelectedLease::acquire(&id).unwrap();
        assert!(SelectedLease::acquire(&id).is_err());
        let mut changed=id.clone();changed.serial.push('X');changed.instance.push('X');
        assert!(SelectedLease::acquire(&changed).is_err()); // same port
        assert!(Lease::acquire(&["protocol",&changed.serial]).is_ok()); // rollback
        assert!(Lease::acquire(&["endpoint",&changed.instance]).is_ok());
        drop(lease);
        assert!(SelectedLease::acquire(&changed).is_ok());
    }
}
