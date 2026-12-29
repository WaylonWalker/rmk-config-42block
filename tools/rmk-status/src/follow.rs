//! Explicit per-board USB/BLE association. No name-only discovery, pairing,
//! profile changes or write authorization. Device serials are identifiers,
//! not authentication secrets; the pinned nRF default is only a 24-bit hash.
use super::*;

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Enrollment {
    pub product: String,
    pub serial: String,
    pub ble_id: String,
}
impl Enrollment {
    pub fn new(product:String,serial:String,ble_id:String)->Result<Self,String> {
        let id=serial.strip_prefix("rynk:").ok_or("Expected a Rynk serial from --list (rynk:...)")?;
        if id.is_empty() || id.eq_ignore_ascii_case("RMK") || serial.len()>32 ||
            !serial.bytes().all(|x|x.is_ascii_graphic()) {
            return Err("Enrollment requires a non-default, printable device serial".into())
        }
        let parsed:bluest::DeviceId=serde_json::from_str(&ble_id).map_err(|_|"Expected exact JSON-encoded BLE ID from --list")?;
        let canonical=serde_json::to_string(&parsed).map_err(|e|e.to_string())?;
        if product.trim().is_empty() || product.len()>128 {return Err("Expected exact product name from USB".into())}
        Ok(Self{product,serial,ble_id:canonical})
    }
    pub fn verify(&self,product:&str,serial:&str)->Result<(),String> {
        if self.product!=product || self.serial!=serial {
            return Err("Enrolled board identity mismatch; no status or layout accepted".into())
        }
        Ok(())
    }
    pub fn ble_guard_name(&self)->String {
        // Stable fixed-size FNV-1a of canonical local OS identity. A hash
        // collision refuses the extra owner, never authorizes a selection.
        ble_guard_name(&self.ble_id)
    }
    pub fn guard_name(&self)->String {
        // Hex encoding is injective and uses no path separators. Pinned Rynk
        // serial maximum fits usual Unix path length only for short IDs; the
        // CLI refuses longer identifiers at the guard boundary below.
        serial_guard_name(&self.serial)
    }
}

pub(super) fn ble_guard_name(id:&str)->String{
    let hash=id.bytes().fold(0xcbf29ce484222325u64,|h,b|(h^u64::from(b)).wrapping_mul(0x100000001b3));
    format!("enrolled-ble-{hash:016x}.sock")
}
pub(super) fn serial_guard_name(serial:&str)->String{
    format!("enrolled-{}.sock",serial.bytes().map(|b|format!("{b:02x}")).collect::<String>())
}
fn choose_identity<T>(matches:Vec<T>,description:&str)->Result<Option<T>,String> {
    match matches.len() {
        0=>Ok(None),1=>Ok(matches.into_iter().next()),
        _=>Err(format!("Ambiguous enrolled {description}; refusing to select a board"))
    }
}

async fn usb_serials()->Result<Vec<(nusb::DeviceId,Option<String>)>,String> {
    let infos=tokio::time::timeout(DISCOVERY_TIMEOUT,async {nusb::list_devices().await}).await
        .map_err(|_|"USB descriptor discovery timed out".to_string())?
        .map_err(|e|format!("USB descriptor discovery: {e}"))?;
    Ok(infos.map(|i|(i.id(),i.serial_number().map(str::to_owned))).collect())
}
#[derive(Debug)]
pub(super) enum UsbSelectionError {
    Unavailable(String),
    Identity(String),
}
impl std::fmt::Display for UsbSelectionError {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
        match self {Self::Unavailable(s)|Self::Identity(s)=>f.write_str(s)}
    }
}
pub(super) async fn usb(e:&Enrollment)->Result<Option<UsbDevice>,UsbSelectionError> {
    // Match nusb enumeration handles, not bus/address persisted across unplug.
    // No interfaces are opened here.
    let devices=tokio::time::timeout(DISCOVERY_TIMEOUT,UsbDevice::discover()).await
        .map_err(|_|UsbSelectionError::Unavailable("USB Rynk discovery timed out".into()))?
        .map_err(|e|UsbSelectionError::Unavailable(format!("USB discovery: {e}")))?;
    let descriptors=usb_serials().await.map_err(UsbSelectionError::Unavailable)?;
    let matches:Vec<_>=devices.into_iter().filter(|d|descriptors.iter().any(|(id,serial)|id==&d.id()&&serial.as_deref()==Some(e.serial.as_str()))).collect();
    let selected=choose_identity(matches,"USB serial").map_err(UsbSelectionError::Identity)?;
    if selected.as_ref().is_some_and(|d|d.label()!=e.product) {
        return Err(UsbSelectionError::Identity("Enrolled USB descriptor product mismatch; refusing selection".into()))
    }
    Ok(selected)
}

fn ble_identity(d:&BleDevice)->Result<String,String> {
    serde_json::to_string(&d.id()).map_err(|e|format!("BLE identity: {e}"))
}
async fn is_paired_connected(d:&BleDevice)->Result<bool,String> {
    let id=d.id();
    tokio::time::timeout(DISCOVERY_TIMEOUT,async {
        let adapter=bluest::Adapter::default().await.map_err(|e|format!("No default BLE adapter: {e}"))?;
        let board=adapter.open_device(&id).await.map_err(|e|format!("BLE identity lookup: {e}"))?;
        if !board.is_connected().await {return Ok(false)}
        board.is_paired().await.map_err(|e|format!("BLE pairing status: {e}"))
    }).await.map_err(|_|"BLE paired-device check timed out".to_string())?
}
pub(super) fn canonical_ble_id(value:&str)->Result<String,String>{
    let parsed:bluest::DeviceId=serde_json::from_str(value).map_err(|_|"Expected exact JSON-encoded BLE ID from --list")?;
    serde_json::to_string(&parsed).map_err(|e|e.to_string())
}
async fn ble(e:&Enrollment)->Result<Option<BleDevice>,String> { paired_ble(&e.ble_id).await }
pub(super) async fn paired_ble(id:&str)->Result<Option<BleDevice>,String> {
    // Pinned Rynk discovery lists already-connected service devices only.
    // Explicit paired check additionally rules out unpaired connections.
    let devices=tokio::time::timeout(DISCOVERY_TIMEOUT,BleDevice::discover()).await
        .map_err(|_|"BLE Rynk discovery timed out".to_string())?
        .map_err(|e|format!("BLE discovery: {e}"))?;
    let mut matches=Vec::new();
    for d in devices {if ble_identity(&d)?==id {matches.push(d)}}
    let selected=choose_identity(matches,"BLE OS identity")?;
    if let Some(d)=selected {
        if is_paired_connected(&d).await? {Ok(Some(d))}
        else {Err("Enrolled BLE device is not paired and connected; no connect or pair attempted".into())}
    } else {Ok(None)}
}
pub(super) async fn discover(e:&Enrollment,prefer_usb:bool)->Result<Option<Device>,String> {
    if prefer_usb {
        match usb(e).await {
            Ok(Some(d))=>return Ok(Some(Device::Usb(d))),
            Ok(None)=>{},
            Err(UsbSelectionError::Identity(e))=>return Err(e),
            Err(UsbSelectionError::Unavailable(usb_err))=>{
                // A platform enumeration failure is not identity ambiguity;
                // try only the exact enrolled paired BLE link, then still
                // verify protocol identity in the owner before publishing.
                return match ble(e).await {
                    Ok(Some(d))=>Ok(Some(Device::Ble(d))),
                    Ok(None)=>Err(format!("{usb_err}; enrolled BLE unavailable")),
                    Err(ble_err)=>Err(format!("{usb_err}; {ble_err}"))
                }
            }
        }
    }
    Ok(ble(e).await?.map(Device::Ble))
}
// Direct desktop identity selection does not enroll, pair, switch transport,
// or authorize edits. USB descriptor serial uniqueness is checked before open;
// BLE uses the exact already-connected OS DeviceId (pairing state not required).
#[cfg(not(target_os = "linux"))]
pub(super) async fn direct_usb(product:&str,serial:&str)->Result<Option<UsbDevice>,String> {
    let selected=Enrollment{product:product.to_owned(),serial:serial.to_owned(),ble_id:String::new()};
    usb(&selected).await.map_err(|err|match err{
        UsbSelectionError::Unavailable(e)|UsbSelectionError::Identity(e)=>e
    })
}
#[cfg(not(target_os = "linux"))]
pub(super) async fn direct_ble(label:&str,id:&str)->Result<Option<BleDevice>,String> {
    let devices=tokio::time::timeout(DISCOVERY_TIMEOUT,BleDevice::discover()).await
        .map_err(|_|"BLE Rynk discovery timed out".to_string())?
        .map_err(|e|format!("BLE discovery: {e}"))?;
    let mut matches=Vec::new();
    for device in devices { if ble_identity(&device)?==id {matches.push(device);} }
    let selected=choose_identity(matches,"BLE OS identity")?;
    if selected.as_ref().is_some_and(|d|d.label()!=label) {
        return Err("Selected BLE advertisement changed; refusing selection".into());
    }
    Ok(selected)
}
pub(super) async fn describe(d:&Device)->Value {
    match d {
        Device::Usb(u)=>{
            let serial=usb_serials().await.ok().and_then(|items|items.into_iter().find(|(id,_)|id==&u.id()).and_then(|(_,s)|s));
            json!({"name":u.label(),"transport":"usb","usb_serial":serial})
        },
        Device::Ble(b)=>{
            let paired=is_paired_connected(b).await.ok();
            json!({"name":b.label(),"transport":"ble","ble_id":ble_identity(b).ok(),"paired":paired})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_ambiguous_identity_even_if_labels_match() {
        assert!(choose_identity(vec!["same","same"],"USB serial").is_err());
        assert_eq!(choose_identity(vec!["same"],"USB serial").unwrap(),Some("same"));
        assert_eq!(choose_identity::<&str>(vec![],"BLE ID").unwrap(),None);
    }
    #[test]
    fn protocol_serial_and_exact_product_gate() {
        let e=Enrollment{product:"shortblock".into(),serial:"rynk:123abc".into(),ble_id:"test-only".into()};
        assert!(e.verify("shortblock","rynk:123abc").is_ok());
        assert!(e.verify("shortblock","rynk:123abd").is_err());
        assert!(e.verify("portajohn","rynk:123abc").is_err());
        assert!(e.verify("SHORTBLOCK","rynk:123abc").is_err());
        assert_eq!(e.guard_name(),"enrolled-72796e6b3a313233616263.sock");
        let other=Enrollment{serial:"rynk:other".into(),..e.clone()};
        assert_ne!(e.guard_name(),other.guard_name());
        assert_eq!(e.ble_guard_name(),other.ble_guard_name());
        assert_ne!(e.ble_guard_name(),Enrollment{ble_id:"other".into(),..e.clone()}.ble_guard_name());
    }
}
