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
pub(super) struct Scan {pub generation:u64,pub transport:Transport,pub revision:u64,pub result:Result<Vec<Device>,String>}
struct Lane {next:Instant,pending:Option<Receiver<Scan>>,error:bool,seen:bool}
impl Lane {
    fn new()->Self{Self{next:Instant::now(),pending:None,error:false,seen:false}}
    fn prioritize_focus(&mut self,transport:Transport,focused:bool,now:Instant){
        // A scan begun before a window receives focus may have scheduled the
        // longer background interval. Never keep that delay after focus, and
        // never move an already-earlier deadline forward.
        if focused{self.next=self.next.min(now+transport.interval(true));}
    }
}
pub(super)struct Refresh { backend:Option<PathBuf>,usb:Lane,ble:Lane,watcher:Option<Hotplug>,seen_revision:u64 }
impl Refresh{
    pub(super) fn new(backend:PathBuf,ctx:egui::Context)->Self{Self{backend:Some(backend),usb:Lane::new(),ble:Lane::new(),watcher:Hotplug::start(ctx),seen_revision:0}}
    #[cfg(test)]pub(super) fn disabled()->Self{Self{backend:None,usb:Lane::new(),ble:Lane::new(),watcher:None,seen_revision:0}}
    pub(super) fn enabled(&self)->bool{self.backend.is_some()}
    pub(super) fn scanning(&self)->bool{self.usb.pending.is_some()||self.ble.pending.is_some()}
    pub(super) fn refresh_now(&mut self){self.usb.next=Instant::now();self.ble.next=Instant::now();}
    pub(super) fn scan_warning(&self)->Option<&'static str>{
        match(self.usb.error,self.ble.error){(true,true)=>Some("USB and Bluetooth discovery unavailable; retrying"),(true,false)=>Some("USB discovery unavailable; retrying"),(false,true)=>Some("Bluetooth discovery unavailable; retrying"),_=>None}
    }
    pub(super) fn set_error(&mut self,t:Transport,error:bool){let l=match t{Transport::Usb=>&mut self.usb,Transport::Ble=>&mut self.ble};l.error=error;if !error{l.seen=true;}}
    pub(super) fn transport_known(&self,t:Transport)->bool{let l=match t{Transport::Usb=>&self.usb,Transport::Ble=>&self.ble};l.seen&&!l.error}
    fn note_usb_hint(&mut self,revision:u64,now:Instant){
        if revision!=self.seen_revision{
            self.seen_revision=revision;self.usb.seen=false;
            // A burst must not keep moving the earliest scan deadline forward.
            self.usb.next=self.usb.next.min(now+Duration::from_millis(125));
        }
    }
    pub(super) fn poll(&mut self)->Vec<Scan>{
        let current=self.watcher.as_ref().map_or(0,|w|w.revision.load(std::sync::atomic::Ordering::Acquire));
        self.note_usb_hint(current,Instant::now());
        let mut out=Vec::new();
        for lane in [&mut self.usb,&mut self.ble]{
            let Some(rx)=lane.pending.as_ref()else{continue};
            match rx.try_recv(){Ok(s)=>{lane.pending=None;if s.transport!=Transport::Usb||s.revision==current{out.push(s)}else{lane.next=lane.next.min(Instant::now()+Duration::from_millis(125));}},Err(TryRecvError::Disconnected)=>{lane.pending=None;lane.error=true;},Err(TryRecvError::Empty)=>{}}
        }
        out
    }
    pub(super) fn schedule(&mut self,generation:u64,epoch:&Arc<AtomicU64>,ctx:&egui::Context,focused:bool,now:Instant){
        let Some(backend)=self.backend.as_ref()else{return};
        let revision=self.seen_revision;
        for(t,lane)in [(Transport::Usb,&mut self.usb),(Transport::Ble,&mut self.ble)]{
            lane.prioritize_focus(t,focused,now);
            if lane.pending.is_none()&&now>=lane.next{
                lane.next=now+t.interval(focused);
                let backend=backend.clone();let epoch=Arc::clone(epoch);let ctx=ctx.clone();let(tx,rx)=mpsc::sync_channel(1);
                if thread::Builder::new().name(format!("tmk-discover-{}",t.name())).spawn(move||{
                    let r=capture(&backend,&["--list","--transport",t.name()],t.timeout(),&epoch,generation)
                        .and_then(|raw|serde_json::from_str::<Discovery>(&raw).map_err(|_|"Invalid discovery output".into()))
                        .and_then(|d|validate(t,d));
                    let _=tx.send(Scan{generation,transport:t,revision,result:r});ctx.request_repaint();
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

use std::sync::atomic::{AtomicBool,Ordering};
struct Hotplug{revision:Arc<AtomicU64>,stop:Arc<AtomicBool>,thread:Option<thread::JoinHandle<()>>}
impl Drop for Hotplug{fn drop(&mut self){self.stop.store(true,Ordering::Release);if let Some(t)=self.thread.take(){let _=t.join();}}}
impl Hotplug{
    #[cfg(not(target_os="linux"))]fn start(_ctx:egui::Context)->Option<Self>{None}
    #[cfg(target_os="linux")]fn start(ctx:egui::Context)->Option<Self>{
        use std::os::fd::{AsRawFd,FromRawFd,OwnedFd};
        // Passive kernel uevents are hints only, never USB identity/permission authority.
        // Raw kernel events can precede udev ACLs; debounce and bounded fallback rescan.
        let raw=unsafe{libc::socket(libc::AF_NETLINK,libc::SOCK_DGRAM|libc::SOCK_CLOEXEC|libc::SOCK_NONBLOCK,libc::NETLINK_KOBJECT_UEVENT)};
        if raw<0{return None}
        let fd=unsafe{OwnedFd::from_raw_fd(raw)};
        let mut address:libc::sockaddr_nl=unsafe{std::mem::zeroed()};
        address.nl_family=libc::AF_NETLINK as _;address.nl_pid=0;address.nl_groups=1;
        if unsafe{libc::bind(fd.as_raw_fd(),(&address as *const libc::sockaddr_nl).cast(),std::mem::size_of_val(&address) as _)}!=0{return None}
        let revision=Arc::new(AtomicU64::new(0));let stop=Arc::new(AtomicBool::new(false));
        let change=Arc::clone(&revision);let done=Arc::clone(&stop);
        let handle=thread::Builder::new().name("tmk-usb-hotplug".into()).spawn(move||{
            let mut buf=[0u8;8192];
            while !done.load(Ordering::Acquire){
                let mut p=libc::pollfd{fd:fd.as_raw_fd(),events:libc::POLLIN,revents:0};
                let n=unsafe{libc::poll(&mut p,1,250)};
                if n<0{if std::io::Error::last_os_error().raw_os_error()==Some(libc::EINTR){continue}break}
                if n==0{continue}
                if p.revents&(libc::POLLERR|libc::POLLHUP|libc::POLLNVAL)!=0{change.fetch_add(1,Ordering::AcqRel);ctx.request_repaint();break}
                let mut dirty=false;
                for _ in 0..32{
                    let mut sender:libc::sockaddr_nl=unsafe{std::mem::zeroed()};
                    let mut len=std::mem::size_of_val(&sender) as libc::socklen_t;
                    let n=unsafe{libc::recvfrom(fd.as_raw_fd(),buf.as_mut_ptr().cast(),buf.len(),libc::MSG_TRUNC,(&mut sender as *mut libc::sockaddr_nl).cast(),&mut len)};
                    if n<0{if std::io::Error::last_os_error().raw_os_error()==Some(libc::ENOBUFS){dirty=true}break}
                    if sender.nl_family!=libc::AF_NETLINK as libc::sa_family_t||sender.nl_pid!=0{continue}
                    if n as usize>buf.len()||usb_hint(&buf[..n as usize]){dirty=true}
                }
                if dirty{change.fetch_add(1,Ordering::AcqRel);ctx.request_repaint();}
            }
        }).ok()?;
        Some(Self{revision,stop,thread:Some(handle)})
    }
}
fn usb_hint(message:&[u8])->bool{
    let mut usb=false;let mut device=false;let mut action=false;
    for entry in message.split(|b|*b==0){usb|=entry==b"SUBSYSTEM=usb";device|=entry==b"DEVTYPE=usb_device";action|=matches!(entry,b"ACTION=add"|b"ACTION=remove"|b"ACTION=change");}
    usb&&device&&action
}
#[cfg(test)]
mod hotplug_tests{
    use super::*;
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
            lane.next=start;
            lane.prioritize_focus(t,true,regained);
            assert_eq!(lane.next,start,"a hotplug/explicit earlier deadline must survive");
        }
    }
    #[test]fn event_burst_never_postpones_scan_and_invalidates_prior_presence(){
        let mut r=Refresh::disabled();let start=Instant::now();r.usb.seen=true;r.usb.next=start+Duration::from_secs(2);
        r.note_usb_hint(1,start);let deadline=r.usb.next;assert_eq!(deadline,start+Duration::from_millis(125));
        r.note_usb_hint(2,start+Duration::from_millis(100));assert_eq!(r.usb.next,deadline);assert!(!r.transport_known(Transport::Usb));
    }
    #[test]fn only_usb_device_events_are_dirty_hints(){
        assert!(usb_hint(b"add@/devices/something\0ACTION=add\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0"));
        assert!(usb_hint(b"ACTION=remove\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0"));
        assert!(!usb_hint(b"ACTION=add\0SUBSYSTEM=usb\0DEVTYPE=usb_interface\0"));
        assert!(!usb_hint(b"ACTION=add\0SUBSYSTEM=input\0DEVTYPE=usb_device\0"));
    }
}
