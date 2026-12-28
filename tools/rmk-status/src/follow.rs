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
    pub fn guard_name(&self)->String {
        // Hex encoding is injective and uses no path separators. Pinned Rynk
        // serial maximum fits usual Unix path length only for short IDs; the
        // CLI refuses longer identifiers at the guard boundary below.
        format!("enrolled-{}.sock",self.serial.bytes().map(|b|format!("{b:02x}")).collect::<String>())
    }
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
pub(super) async fn usb(e:&Enrollment)->Result<Option<UsbDevice>,String> {
    // Match nusb enumeration handles, not bus/address persisted across unplug.
    // No interfaces are opened here.
    let devices=tokio::time::timeout(DISCOVERY_TIMEOUT,UsbDevice::discover()).await
        .map_err(|_|"USB Rynk discovery timed out".to_string())?
        .map_err(|e|format!("USB discovery: {e}"))?;
    let descriptors=usb_serials().await?;
    let matches:Vec<_>=devices.into_iter().filter(|d|descriptors.iter().any(|(id,serial)|id==&d.id()&&serial.as_deref()==Some(e.serial.as_str()))).collect();
    let selected=choose_identity(matches,"USB serial")?;
    if selected.as_ref().is_some_and(|d|d.label()!=e.product) {
        return Err("Enrolled USB descriptor product mismatch; refusing selection".into())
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
async fn ble(e:&Enrollment)->Result<Option<BleDevice>,String> {
    // Pinned Rynk discovery lists already-connected service devices only.
    // Explicit paired check additionally rules out unpaired connections.
    let devices=tokio::time::timeout(DISCOVERY_TIMEOUT,BleDevice::discover()).await
        .map_err(|_|"BLE Rynk discovery timed out".to_string())?
        .map_err(|e|format!("BLE discovery: {e}"))?;
    let mut matches=Vec::new();
    for d in devices {if ble_identity(&d)?==e.ble_id {matches.push(d)}}
    let selected=choose_identity(matches,"BLE OS identity")?;
    if let Some(d)=selected {
        if is_paired_connected(&d).await? {Ok(Some(d))}
        else {Err("Enrolled BLE device is not paired and connected; no connect or pair attempted".into())}
    } else {Ok(None)}
}
pub(super) async fn discover(e:&Enrollment,prefer_usb:bool)->Result<Option<Device>,String> {
    if prefer_usb {if let Some(d)=usb(e).await? {return Ok(Some(Device::Usb(d)))}}
    Ok(ble(e).await?.map(Device::Ble))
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
    }
}
