//! Bounded discovery-only side lane. No transport open/claim, owner calls or
//! watcher lifecycle; results carry generation and exact transport.
use super::{capture,Device,Discovery};
use eframe::egui;
use std::{path::PathBuf,sync::{Arc,atomic::AtomicU64,mpsc::{self,Receiver,TryRecvError}},thread,time::{Duration,Instant}};

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Transport {Usb,Ble}
impl Transport {
    pub(super) fn name(self)->&'static str {match self{Self::Usb=>"usb",Self::Ble=>"ble"}}
    fn interval(self,focused:bool)->Duration {Duration::from_secs(match(self,focused){(Self::Usb,true)=>2,(Self::Usb,false)=>5,(Self::Ble,true)=>6,(Self::Ble,false)=>15})}
    fn timeout(self)->Duration {Duration::from_secs(match self{Self::Usb=>8,Self::Ble=>12})}
}
pub(super) struct Scan {pub generation:u64,pub transport:Transport,pub result:Result<Vec<Device>,String>}
struct Lane {next:Instant,pending:Option<Receiver<Scan>>,error:bool,seen:bool}
impl Lane {
    fn new()->Self{Self{next:Instant::now(),pending:None,error:false,seen:false}}
    fn prioritize_focus(&mut self,transport:Transport,focused:bool,now:Instant){
        // Exact stable PR84 behavior: focus shortens a pending background
        // deadline, never extends an already-earlier explicit deadline.
        if focused{self.next=self.next.min(now+transport.interval(true));}
    }
}
pub(super)struct Refresh { backend:Option<PathBuf>,usb:Lane,ble:Lane }
impl Refresh{
    pub(super) fn new(backend:PathBuf)->Self{Self{backend:Some(backend),usb:Lane::new(),ble:Lane::new()}}
    #[cfg(test)]pub(super) fn disabled()->Self{Self{backend:None,usb:Lane::new(),ble:Lane::new()}}
    pub(super) fn scan_warning(&self)->Option<&'static str>{
        match(self.usb.error,self.ble.error){(true,true)=>Some("USB and Bluetooth discovery unavailable; retrying"),(true,false)=>Some("USB discovery unavailable; retrying"),(false,true)=>Some("Bluetooth discovery unavailable; retrying"),_=>None}
    }
    pub(super) fn set_error(&mut self,t:Transport,error:bool){let l=match t{Transport::Usb=>&mut self.usb,Transport::Ble=>&mut self.ble};l.error=error;if !error{l.seen=true;}}
    pub(super) fn transport_known(&self,t:Transport)->bool{let l=match t{Transport::Usb=>&self.usb,Transport::Ble=>&self.ble};l.seen&&!l.error}
    pub(super) fn poll(&mut self)->Vec<Scan>{
        let mut out=Vec::new();
        for lane in [&mut self.usb,&mut self.ble]{
            let Some(rx)=lane.pending.as_ref()else{continue};
            match rx.try_recv(){Ok(s)=>{lane.pending=None;out.push(s)},Err(TryRecvError::Disconnected)=>{lane.pending=None;lane.error=true;},Err(TryRecvError::Empty)=>{}}
        }
        out
    }
    pub(super) fn schedule(&mut self,generation:u64,epoch:&Arc<AtomicU64>,ctx:&egui::Context,focused:bool,now:Instant){
        let Some(backend)=self.backend.as_ref()else{return};
        for(t,lane)in [(Transport::Usb,&mut self.usb),(Transport::Ble,&mut self.ble)]{
            lane.prioritize_focus(t,focused,now);
            if lane.pending.is_none()&&now>=lane.next{
                lane.next=now+t.interval(focused);
                let backend=backend.clone();let epoch=Arc::clone(epoch);let ctx=ctx.clone();let(tx,rx)=mpsc::sync_channel(1);
                if thread::Builder::new().name(format!("tmk-discover-{}",t.name())).spawn(move||{
                    let r=capture(&backend,&["--list","--transport",t.name()],t.timeout(),&epoch,generation)
                        .and_then(|raw|serde_json::from_str::<Discovery>(&raw).map_err(|_|"Invalid discovery output".into()))
                        .and_then(|d|validate(t,d));
                    let _=tx.send(Scan{generation,transport:t,result:r});ctx.request_repaint();
                }).is_ok(){lane.pending=Some(rx);}else{lane.error=true;}
            }
            if lane.pending.is_none(){ctx.request_repaint_after(lane.next.saturating_duration_since(now));}
        }
    }
}
fn validate(t:Transport,d:Discovery)->Result<Vec<Device>,String>{
    if !d.errors.is_empty()||d.devices.len()>128||d.devices.iter().any(|x|x.transport!=t.name()||!x.supported()){
        return Err("Transport discovery incomplete".into())
    }
    Ok(d.devices)
}
/// The input is from the exact selected enumeration row, never product-only
/// rebinding. Duplicate identities are ambiguous and never return an index.
pub(super) fn unique_index(devices:&[Device],selection:&Device)->Option<usize>{
    let same_identity=|d:&Device|d.transport==selection.transport&&if selection.transport=="usb"{
        selection.usb_serial.as_ref().map_or(d.name==selection.name,|serial|d.usb_serial.as_ref()==Some(serial))
    }else{selection.ble_id.as_ref().map_or(d.name==selection.name,|id|d.ble_id.as_ref()==Some(id))};
    let mut matches=devices.iter().enumerate().filter(|(_,d)|same_identity(d));
    let (i,d)=matches.next()?;(*d==*selection&&matches.next().is_none()).then_some(i)
}
#[cfg(test)]mod tests{
    use super::*;
    fn usb(name:&str,serial:&str)->Device{Device{name:name.into(),transport:"usb".into(),usb_serial:Some(serial.into()),..Device::default()}}
    #[test]fn focused_deadline_only_accelerates_existing_background_deadline(){
        let start=Instant::now();
        for(t,background,foreground)in [(Transport::Usb,5,2),(Transport::Ble,15,6)]{
            assert_eq!(t.interval(false),Duration::from_secs(background));
            assert_eq!(t.interval(true),Duration::from_secs(foreground));
            let mut lane=Lane::new();lane.next=start+t.interval(false);
            let regained=start+Duration::from_millis(100);
            lane.prioritize_focus(t,false,regained);
            assert_eq!(lane.next,start+t.interval(false));
            lane.prioritize_focus(t,true,regained);
            let expected=regained+t.interval(true);
            assert_eq!(lane.next,expected);
            lane.prioritize_focus(t,true,regained+Duration::from_millis(100));
            assert_eq!(lane.next,expected,"repeated focused frames must not extend deadline");
            lane.prioritize_focus(t,false,regained+Duration::from_millis(200));
            assert_eq!(lane.next,expected,"losing focus must not postpone an already due check");
            lane.next=start;lane.prioritize_focus(t,true,regained);
            assert_eq!(lane.next,start,"an earlier explicit deadline must survive");
        }
    }
    #[test]fn exact_identity_survives_order_not_substitution_or_duplicate(){
        let a=usb("sam","rynk:a");let b=usb("sam","rynk:b");
        assert_eq!(unique_index(&[b.clone(),a.clone()],&a),Some(1));
        assert_eq!(unique_index(&[b],&a),None);assert_eq!(unique_index(&[a.clone(),a.clone()],&a),None);
        let conflicting=usb("other-product","rynk:a");assert_eq!(unique_index(&[a.clone(),conflicting],&a),None);
    }
    #[test]fn failed_or_wrong_transport_snapshot_is_not_authority(){
        let a=usb("sam","rynk:a");
        assert!(validate(Transport::Ble,Discovery{devices:vec![a.clone()],errors:vec![]}).is_err());
        assert!(validate(Transport::Usb,Discovery{devices:vec![a],errors:vec!["error".into()]}).is_err());
        assert!(validate(Transport::Usb,Discovery::default()).unwrap().is_empty());
    }
}
