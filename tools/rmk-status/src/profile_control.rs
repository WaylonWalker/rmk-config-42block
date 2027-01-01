//! Source-only owner-mediated Bluetooth host profile control experiment.
//! A preview is read-only; one explicit confirmation is fenced to an existing
//! exact enrolled session. No pairing, default-layer edits, direct connection,
//! retry of a switch command, or key/storage mutation.
use super::*;
use serde::{Deserialize,Serialize};
use std::{io::Read,time::Instant};
const TTL:Duration=Duration::from_secs(15);
const READBACK_ATTEMPTS:usize=3;
const READBACK_TIMEOUT:Duration=Duration::from_secs(4);

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity{pub product:String,pub serial:String,pub generation:u64}
impl Identity{
    pub fn valid(&self)->bool{
        !self.product.is_empty()&&self.product.len()<=128&&!self.product.chars().any(char::is_control)&&
        self.serial.len()<=32&&self.serial.bytes().all(|b|b.is_ascii_graphic())&&
        self.serial.strip_prefix("rynk:").is_some_and(|v|!v.is_empty()&&!v.eq_ignore_ascii_case("RMK"))&&self.generation>0
    }
}
#[derive(Debug,Clone,Deserialize)]
#[serde(tag="op",rename_all="snake_case",deny_unknown_fields)]
pub(super) enum Command{
    Inspect{expected:Identity},
    Preview{expected:Identity,target:u8},
    Confirm{expected:Identity,target:u8,token:String},
}
impl Command{
    pub fn expected(&self)->&Identity{match self{Self::Inspect{expected}|Self::Preview{expected,..}|Self::Confirm{expected,..}=>expected}}
    pub fn committing(&self)->bool{matches!(self,Self::Confirm{..})}
    pub fn matches_status(&self,status:&Status)->bool{
        let expected=self.expected();status.connected&&status.edit_session.is_none()&&status.device.as_ref()==Some(&expected.product)&&status.owner_identity.as_ref()==Some(&expected.serial)&&status.session_generation==Some(expected.generation)&&matches!(status.transport,Some("usb"|"ble"))
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire{schema:u8,command:Command}
pub(super) fn parse(s:&str)->Result<Command,()>{
    if s.len()>480{return Err(())}
    let request:Wire=serde_json::from_str(s).map_err(|_|())?;
    if request.schema!=1||!request.command.expected().valid(){return Err(())}
    if let Command::Confirm{token,..}=&request.command{
        if token.len()!=32||!token.bytes().all(|b|b.is_ascii_hexdigit()&& !b.is_ascii_uppercase()){return Err(())}
    }
    Ok(request.command)
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum TransportLink{Usb,Ble}
impl TransportLink{fn label(self)->&'static str{match self{Self::Usb=>"usb",Self::Ble=>"ble"}}}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Snapshot{
    pub identity:Identity,pub transport:TransportLink,pub ble_enabled:bool,
    pub host_count:u8,pub dongle:Option<u8>,pub selected:u8,pub bonded:Vec<bool>,
}
impl Snapshot{
    fn valid(&self,expected:&Identity)->bool{
        self.identity==*expected&&self.identity.valid()&&self.ble_enabled&&self.host_count>0&&
        usize::from(self.host_count)<=self.bonded.len()&&self.bonded.len()<=256&&
        self.dongle.is_none_or(|v|v>=self.host_count&&usize::from(v)<self.bonded.len())&&
        self.selected<self.host_count // conservative: don't switch out of a dongle in this lab
    }
    fn bonded_target(&self,target:u8)->bool{target<self.host_count&&self.dongle!=Some(target)&&self.bonded.get(target as usize)==Some(&true)}
    fn bonded_hosts(&self)->Vec<u8>{(0..self.host_count).filter(|n|self.bonded_target(*n)).collect()}
    fn same_preflight(&self,before:&Self,target:u8)->bool{
        self.valid(&before.identity)&&self.transport==before.transport&&self.host_count==before.host_count&&self.dongle==before.dongle&&
        self.selected==before.selected&&self.bonded==before.bonded&&self.bonded_target(target)
    }
    fn confirms(&self,before:&Self,target:u8)->bool{
        self.valid(&before.identity)&&self.transport==TransportLink::Usb&&self.host_count==before.host_count&&self.dongle==before.dongle&&self.bonded_target(target)&&self.selected==target
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Ack{Accepted,Rejected,NotSent,Unknown}
pub(super) trait Link{
    async fn snapshot(&self)->Result<Snapshot,String>;
    async fn switch_once(&self,target:u8)->Ack;
}
pub(super) struct ClientLink<'a>{
    pub client:&'a Client,pub enrollment:&'a follow::Enrollment,pub generation:u64,pub transport:TransportLink
}
impl Link for ClientLink<'_>{
    async fn snapshot(&self)->Result<Snapshot,String>{
        let info=required(self.client.get_device_info()).await?;
        self.enrollment.verify(info.product_name.as_str(),info.serial_number.as_str())?;
        if info.vendor_id!=0x4c4b||info.product_id!=0x4643{return Err("Unexpected firmware identity".into())}
        let caps=required(self.client.get_capabilities()).await?;
        let after=required(self.client.get_device_info()).await?;
        self.enrollment.verify(after.product_name.as_str(),after.serial_number.as_str())?;
        if after.vendor_id!=info.vendor_id||after.product_id!=info.product_id{return Err("Firmware identity changed".into())}
        // Read connection state last on this same, already verified driver.
        let status=required(self.client.get_connection_status()).await?;
        Ok(Snapshot{identity:Identity{product:info.product_name.to_string(),serial:info.serial_number.to_string(),generation:self.generation},
            transport:self.transport,ble_enabled:caps.ble_enabled,host_count:caps.num_ble_profiles,dongle:caps.dongle_profile,selected:status.selected,bonded:status.ble.iter().map(|s|s.bonded).collect()})
    }
    async fn switch_once(&self,target:u8)->Ack{
        match tokio::time::timeout(REQUEST_TIMEOUT,self.client.switch_ble_profile(target)).await{
            Ok(Ok(()))=>Ack::Accepted,
            Ok(Err(RynkHostError::Rejected(_)))=>Ack::Rejected,
            Ok(Err(RynkHostError::Unsupported(..)|RynkHostError::Encode(_)))=>Ack::NotSent,
            _=>Ack::Unknown,
        }
    }
}
fn token()->Result<String,String>{
    let mut bytes=[0u8;16];
    std::fs::File::open("/dev/urandom").and_then(|mut f|f.read_exact(&mut bytes)).map_err(|_|"Cannot create confirmation token".to_string())?;
    Ok(bytes.iter().map(|b|format!("{b:02x}")).collect())
}
struct Pending{token:String,before:Snapshot,target:u8,deadline:Instant}
#[derive(Default)]
pub(super) struct Control{pending:Option<Pending>}
pub(super) fn refused(reason:&str)->Value{
    json!({"schema":1,"status":"refused","switch_attempted":false,"accepted":false,"verified":false,"reason":reason,"automatic_retry":false})
}
pub(super) fn interrupted()->Value{
    json!({"schema":1,"status":"hold","switch_attempted":null,"accepted":null,"verified":false,"reason":"Connection or confirmation response interrupted; inspect the same keyboard before any further request.","automatic_retry":false})
}
fn result(status:&str,p:&Pending,ack:Ack,observed:Option<u8>,reason:&str,verified:bool)->Value{
    let accepted=match ack{Ack::Accepted=>Some(true),Ack::Rejected|Ack::NotSent=>Some(false),Ack::Unknown=>None};
    let attempted=match ack{Ack::NotSent=>Some(false),Ack::Unknown=>None,_=>Some(true)};
    json!({"schema":1,"status":status,"device":p.before.identity.product,"generation":p.before.identity.generation,
        "transport":p.before.transport.label(),"from":p.before.selected,"requested":p.target,"observed":observed,
        "switch_attempted":attempted,"accepted":accepted,"verified":verified,"reason":reason,"automatic_retry":false})
}
impl Control{
    pub fn clear(&mut self){self.pending=None;}
    pub async fn process<L:Link>(&mut self,link:&L,cmd:Command,cancelled:impl Fn()->bool)->Value{
        if cancelled(){self.pending=None;return refused("Request cancelled before send")}
        match cmd{
            Command::Inspect{expected}=>{
                // Inspection does not grant or retain confirmation authority.
                self.pending=None;
                let Ok(s)=link.snapshot().await else{return refused("Cannot verify current owner session")};
                if cancelled()||!s.valid(&expected){return refused("Exact profile owner/session or BLE capability could not be verified")}
                json!({"schema":1,"status":"inspect","device":s.identity.product,"generation":s.identity.generation,"transport":s.transport.label(),
                    "current":s.selected,"host_profile_count":s.host_count,"bonded_host_profiles":s.bonded_hosts(),"switch_attempted":false,"verified":true,"automatic_retry":false})
            },
            Command::Preview{expected,target}=>{
                self.pending=None;
                let Ok(s)=link.snapshot().await else{return refused("Cannot verify current owner session")};
                if cancelled()||!s.valid(&expected)||!s.bonded_target(target){return refused("Exact session or bonded host profile could not be verified")}
                if s.selected==target{
                    return json!({"schema":1,"status":"already_selected","device":s.identity.product,"generation":s.identity.generation,"current":target,"switch_attempted":false,"verified":true,"automatic_retry":false})
                }
                let Ok(t)=token() else{return refused("Cannot create confirmation token")};
                let value=json!({"schema":1,"status":"preview","device":s.identity.product,"generation":s.identity.generation,"transport":s.transport.label(),
                    "from":s.selected,"requested":target,"token":t,"expires_in_seconds":TTL.as_secs(),"switch_attempted":false,"verified":false,"automatic_retry":false,
                    "instruction":"Confirm this exact profile choice. Bluetooth input may move to another bonded host and this management connection may disconnect."});
                if !cancelled(){self.pending=Some(Pending{token:t,before:s,target,deadline:Instant::now()+TTL});value}else{refused("Preview cancelled")}
            },
            Command::Confirm{expected,target,token}=>{
                let Some(p)=self.pending.take() else{return refused("No active preview; inspect the keyboard and preview again")};
                if p.token!=token||p.target!=target||p.before.identity!=expected||Instant::now()>=p.deadline||cancelled(){
                    return refused("Preview expired, mismatched or cancelled; no switch sent")
                }
                let Ok(current)=link.snapshot().await else{return refused("Cannot recheck exact session; no switch sent")};
                if !current.same_preflight(&p.before,target)||cancelled()||Instant::now()>=p.deadline{
                    return refused("Profile, bond, capability or selected owner changed; no switch sent")
                }
                // The only device control send site. Never repeat after uncertainty.
                let ack=link.switch_once(target).await;
                if matches!(ack,Ack::Rejected|Ack::NotSent){
                    return result("rejected",&p,ack,None,"Device rejected or could not encode the request; no automatic retry.",false)
                }
                if p.before.transport==TransportLink::Ble{
                    return result("hold",&p,ack,None,"BLE management may disconnect. Reinspect the same exact keyboard; never repeat automatically.",false)
                }
                let mut observed=None;
                for attempt in 0..READBACK_ATTEMPTS{
                    if attempt>0{tokio::time::sleep(Duration::from_millis(250)).await;}
                    match tokio::time::timeout(READBACK_TIMEOUT,link.snapshot()).await{
                        Ok(Ok(s)) if s.valid(&expected)&&s.transport==TransportLink::Usb=>{
                            observed=Some(s.selected);
                            if s.confirms(&p.before,target){return result("verified",&p,ack,observed,"Exact USB readback verifies requested bonded host profile.",true)}
                        },
                        _=>break,
                    }
                }
                result("hold",&p,ack,observed,"Switch outcome could not be verified on the exact USB owner. Inspect before another request; no automatic retry.",false)
            },
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::cell::{Cell,RefCell};
    fn id()->Identity{Identity{product:"tmk-sam".into(),serial:"rynk:fixture".into(),generation:7}}
    fn snapshot(transport:TransportLink)->Snapshot{Snapshot{identity:id(),transport,ble_enabled:true,host_count:3,dongle:Some(3),selected:0,bonded:vec![true,true,false,true]}}
    struct Fake{state:RefCell<Snapshot>,calls:Cell<u32>,reads:Cell<u32>,ack:Cell<Ack>,move_to_target:Cell<bool>,readable:Cell<bool>,delay_ms:Cell<u64>}
    impl Fake{
        fn new(t:TransportLink)->Self{Self{state:RefCell::new(snapshot(t)),calls:Cell::new(0),reads:Cell::new(0),ack:Cell::new(Ack::Accepted),move_to_target:Cell::new(true),readable:Cell::new(true),delay_ms:Cell::new(0)}}
    }
    impl Link for Fake{
        async fn snapshot(&self)->Result<Snapshot,String>{
            self.reads.set(self.reads.get()+1);if self.delay_ms.get()>0{tokio::time::sleep(Duration::from_millis(self.delay_ms.get())).await;}if !self.readable.get(){return Err("Synthetic session unavailable".into())}Ok(self.state.borrow().clone())
        }
        async fn switch_once(&self,target:u8)->Ack{
            self.calls.set(self.calls.get()+1);
            if self.move_to_target.get(){self.state.borrow_mut().selected=target;}
            self.ack.get()
        }
    }
    async fn preview(c:&mut Control,f:&Fake,target:u8)->String{
        let v=c.process(f,Command::Preview{expected:id(),target},||false).await;
        assert_eq!(v["status"],"preview");assert_eq!(v["switch_attempted"],false);assert_eq!(f.calls.get(),0);
        v["token"].as_str().unwrap().to_owned()
    }
    fn confirm(s:String,target:u8)->Command{Command::Confirm{expected:id(),target,token:s}}
    #[tokio::test]
    async fn exact_bonded_usb_switch_once_and_verified_readback(){
        let f=Fake::new(TransportLink::Usb);let mut c=Control::default();
        let info=c.process(&f,Command::Inspect{expected:id()},||false).await;
        assert_eq!(info["bonded_host_profiles"],json!([0,1]));
        for target in [2,3,4,255]{assert_eq!(c.process(&f,Command::Preview{expected:id(),target},||false).await["status"],"refused");}
        assert_eq!(c.process(&f,Command::Preview{expected:id(),target:0},||false).await["status"],"already_selected");
        let t=preview(&mut c,&f,1).await;
        let v=c.process(&f,confirm(t.clone(),1),||false).await;
        assert_eq!(v["status"],"verified");assert_eq!(v["observed"],1);assert_eq!(v["accepted"],true);assert_eq!(v["verified"],true);assert_eq!(f.calls.get(),1);
        assert_eq!(c.process(&f,confirm(t,1),||false).await["status"],"refused");assert_eq!(f.calls.get(),1);
    }
    #[tokio::test]
    async fn exact_preview_fences_generation_profile_bond_target_and_expiry(){
        for kind in 0..7{
            let f=Fake::new(TransportLink::Usb);let mut c=Control::default();let t=preview(&mut c,&f,1).await;
            let mut expected=id();let mut target=1;
            match kind{
                0=>f.state.borrow_mut().identity.generation+=1,
                1=>f.state.borrow_mut().selected=1,
                2=>f.state.borrow_mut().bonded[1]=false,
                3=>f.state.borrow_mut().host_count=2,
                4=>expected.serial="rynk:wrong".into(),
                5=>target=2,
                _=>c.pending.as_mut().unwrap().deadline=Instant::now(),
            }
            let v=c.process(&f,Command::Confirm{expected,target,token:t.clone()},||false).await;assert_eq!(v["status"],"refused");assert_eq!(f.calls.get(),0);
            assert_eq!(c.process(&f,confirm(t,1),||false).await["status"],"refused");
        }
    }
    #[tokio::test]
    async fn token_expires_during_recheck_and_cannot_survive_owner_restart(){
        let f=Fake::new(TransportLink::Usb);let mut c=Control::default();let t=preview(&mut c,&f,1).await;
        c.pending.as_mut().unwrap().deadline=Instant::now()+Duration::from_millis(50);
        f.delay_ms.set(100);
        assert_eq!(c.process(&f,confirm(t,1),||false).await["status"],"refused");assert_eq!(f.calls.get(),0);
        f.delay_ms.set(0);let t=preview(&mut c,&f,1).await;
        // A new broker session (including restart with the same generation number) has no pending token.
        drop(c);let mut restarted=Control::default();
        assert_eq!(restarted.process(&f,confirm(t,1),||false).await["status"],"refused");assert_eq!(f.calls.get(),0);
    }
    #[tokio::test]
    async fn ble_ack_hold_and_no_retry_with_or_without_response(){
        for a in [Ack::Accepted,Ack::Unknown]{
            let f=Fake::new(TransportLink::Ble);f.ack.set(a);let mut c=Control::default();let t=preview(&mut c,&f,1).await;let reads=f.reads.get();
            let v=c.process(&f,confirm(t,1),||false).await;
            assert_eq!(v["status"],"hold");assert_eq!(v["verified"],false);assert_eq!(v["automatic_retry"],false);assert_eq!(f.calls.get(),1);assert_eq!(f.reads.get(),reads+1);
        }
    }
    #[tokio::test]
    async fn usb_uncertain_response_can_verify_exact_slot_but_never_retry(){
        let f=Fake::new(TransportLink::Usb);f.ack.set(Ack::Unknown);let mut c=Control::default();let t=preview(&mut c,&f,1).await;
        let v=c.process(&f,confirm(t,1),||false).await;assert_eq!(v["status"],"verified");assert_eq!(v["accepted"],Value::Null);assert_eq!(f.calls.get(),1);
        let f=Fake::new(TransportLink::Usb);f.move_to_target.set(false);let mut c=Control::default();let t=preview(&mut c,&f,1).await;
        let v=c.process(&f,confirm(t,1),||false).await;assert_eq!(v["status"],"hold");assert_eq!(v["verified"],false);assert_eq!(f.calls.get(),1);
    }
    #[tokio::test]
    async fn cancellation_and_explicit_rejection_never_retry(){
        let f=Fake::new(TransportLink::Usb);let mut c=Control::default();let t=preview(&mut c,&f,1).await;
        assert_eq!(c.process(&f,confirm(t,1),||true).await["status"],"refused");assert_eq!(f.calls.get(),0);
        let f=Fake::new(TransportLink::Usb);let mut c=Control::default();let t=preview(&mut c,&f,1).await;
        assert_eq!(c.process(&f,confirm(t,1),||f.calls.get()>0).await["status"],"verified");assert_eq!(f.calls.get(),1);
        for a in [Ack::Rejected,Ack::NotSent]{
            let f=Fake::new(TransportLink::Usb);f.ack.set(a);f.move_to_target.set(false);let mut c=Control::default();let t=preview(&mut c,&f,1).await;
            assert_eq!(c.process(&f,confirm(t,1),||false).await["status"],"rejected");assert_eq!(f.calls.get(),1);
        }
    }
    #[test]
    fn typed_wire_refuses_unknown_fields_and_wrong_identity(){
        let valid=json!({"schema":1,"command":{"op":"preview","expected":id(),"target":1}});
        assert!(matches!(parse(&valid.to_string()).unwrap(),Command::Preview{target:1,..}));
        let mut bad=valid.clone();bad["command"]["target"]=json!(256);assert!(parse(&bad.to_string()).is_err());
        let mut bad=valid.clone();bad["command"]["expected"]["serial"]=json!("rynk:RMK");assert!(parse(&bad.to_string()).is_err());
        let mut bad=valid.clone();bad["command"]["allow_pairing"]=json!(true);assert!(parse(&bad.to_string()).is_err());
        assert!(parse(&"x".repeat(481)).is_err());
    }
}
