//! Worker-only durable local board memory. This layer stores no authority and
//! never calls transport, owner, enrollment, firmware, or edit commands.
#![cfg(target_os="linux")]
use super::{Device,Status};
use crate::remembered_boards::{Identity,Link,RememberedBoard,RememberedBoards};
use eframe::egui;
use std::{sync::mpsc::{self,Receiver,SyncSender,TryRecvError},thread};

enum Work{Remember(Identity),Forget(Identity)}
struct Reply{mutation:bool,result:Result<Vec<RememberedBoard>,String>}
pub(super)struct Client{tx:Option<SyncSender<Work>>,rx:Receiver<Reply>,records:Vec<RememberedBoard>,pending:usize,pub error:Option<String>}
impl Client{
    pub(super)fn new(ctx:egui::Context)->Self{
        let(tx,requests)=mpsc::sync_channel::<Work>(8);let(events,rx)=mpsc::sync_channel(9);
        let worker=thread::Builder::new().name("tmk-remembered-boards".into()).spawn(move||{
            let load=||RememberedBoards::load().map(|s|s.records().to_vec());
            if events.send(Reply{mutation:false,result:load()}).is_err(){return}ctx.request_repaint();
            while let Ok(work)=requests.recv(){
                let result=RememberedBoards::load().and_then(|mut s|{
                    match work{Work::Remember(id)=>s.remember_verified(id)?,Work::Forget(id)=>{s.forget(&id)?;}}
                    Ok(s.records().to_vec())
                });
                if events.send(Reply{mutation:true,result}).is_err(){break}ctx.request_repaint();
            }
        });
        let error=worker.as_ref().err().map(|_|"Local remembered boards worker unavailable".to_owned());
        Self{tx:worker.ok().map(|_|tx),rx,records:vec![],pending:0,error}
    }
    #[cfg(test)]pub(super)fn disabled()->Self{let(_,rx)=mpsc::sync_channel(1);Self{tx:None,rx,records:vec![],pending:0,error:None}}
    pub(super)fn records(&self)->&[RememberedBoard]{&self.records}
    pub(super)fn busy(&self)->bool{self.pending>0}
    fn submit(&mut self,work:Work){
        if self.tx.as_ref().is_some_and(|tx|tx.try_send(work).is_ok()){self.pending=self.pending.saturating_add(1);}
        else{self.error=Some("Could not update local remembered boards. Try again.".into());}
    }
    pub(super)fn remember(&mut self,id:Identity){self.submit(Work::Remember(id));}
    pub(super)fn forget(&mut self,id:Identity){self.submit(Work::Forget(id));}
    pub(super)fn poll(&mut self){
        loop{match self.rx.try_recv(){
            Ok(reply)=>{if reply.mutation{self.pending=self.pending.saturating_sub(1);}
                match reply.result{Ok(records)=>{self.records=records;self.error=None;},Err(e)=>self.error=Some(e)}
            }
            Err(TryRecvError::Empty)=>break,
            Err(TryRecvError::Disconnected)=>{self.tx=None;self.pending=0;break}
        }}
    }
}
/// Only an accepted live reader can supply a memory identity. BLE runtime
/// product/serial and OS identity are both required; no cross-link merging.
pub(super)fn verified_identity(d:&Device,status:&Status)->Option<Identity>{
    let product=status.device.as_deref()?;let serial=status.direct_serial.as_deref()?;
    if !status.connected||status.transport.as_deref()!=Some(d.transport.as_str())||!d.matches_product(Some(product),status.transport.as_deref()){return None}
    match d.transport.as_str(){
        "usb" if d.eligible_usb()&&d.usb_serial.as_deref()==Some(serial)&&d.name==product=>Identity::usb(product,serial).ok(),
        "ble" if d.eligible_ble()=>Identity::ble(product,serial,d.ble_id.as_deref()?).ok(),
        _=>None
    }
}
pub(super)fn matches_detected(id:&Identity,d:&Device)->bool{
    match &id.link{
        Link::Usb{serial}=>d.transport=="usb"&&d.name==id.product&&d.usb_serial.as_ref()==Some(serial),
        // OS identity known from a prior explicit verified read is a display
        // match only. The serial must still be freshly verified on any open.
        Link::Ble{serial,os_id:_}=>d.eligible_ble()&&d.matches_product(Some(&id.product),Some("ble"))&&
            d.ble_id.as_deref().and_then(|os|Identity::ble(&id.product,serial,os).ok()).as_ref()==Some(id),
    }
}
pub(super)fn unique_memory<'a>(records:&'a[RememberedBoard],d:&Device)->Option<&'a RememberedBoard>{
    let mut m=records.iter().filter(|r|matches_detected(&r.identity,d));let r=m.next()?;
    m.next().is_none().then_some(r)
}
#[cfg(test)]mod tests{
    use super::*;
    fn status(product:&str,transport:&str,serial:&str)->Status{Status{connected:true,device:Some(product.into()),transport:Some(transport.into()),direct_serial:Some(serial.into()),..Default::default()}}
    #[test]fn only_verified_runtime_identity_and_no_cross_link_dedup(){
        let usb=Device{name:"shortblock".into(),transport:"usb".into(),usb_serial:Some("rynk:s".into()),..Default::default()};
        let ble=Device{name:"shortblock_2".into(),transport:"ble".into(),ble_id:Some("\"os-id\"".into()),paired:Some(true),..Default::default()};
        let u=verified_identity(&usb,&status("shortblock","usb","rynk:s")).unwrap();
        let b=verified_identity(&ble,&status("shortblock","ble","rynk:s")).unwrap();
        assert_ne!(u,b);assert!(!matches_detected(&u,&ble));assert!(!matches_detected(&b,&usb));
        assert!(verified_identity(&usb,&status("shortblock","usb","rynk:other")).is_none());
        assert!(verified_identity(&usb,&Status::default()).is_none());
        let records=[RememberedBoard{identity:u.clone(),label:None},RememberedBoard{identity:b,label:None}];
        assert_eq!(unique_memory(&records,&usb).unwrap().identity,u);
    }
}
