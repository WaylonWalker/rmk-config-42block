//! Worker-only durable local board memory. This layer stores no authority and
//! never calls transport, owner, enrollment, firmware, or edit commands.
#![cfg(target_os="linux")]
use super::{Device,Status};
use crate::remembered_boards::{Identity,Link,RememberedBoard,RememberedBoards,normalize_label};
use eframe::egui;
use std::{sync::mpsc::{self,Receiver,SyncSender,TryRecvError},thread};

enum Work{Remember(Identity),Forget(Identity),Rename(Identity,String)}
struct RenameDraft{identity:Identity,label:String,focus:bool}
fn nickname_field_id(identity:&Identity)->egui::Id{egui::Id::new(("tmk-local-nickname-field-v1",identity))}
fn nickname_action_id(identity:&Identity,action:&'static str)->egui::Id{
    egui::Id::new(("tmk-local-nickname-action-v1",identity,action))
}
/// The device rail may rebuild its UI hierarchy after a passive scan. The
/// selected board's exact local-memory identity (including transport identity)
/// must own the press/release and keyboard focus, not an ephemeral row index.
/// Keep the normal egui button interaction and accessibility metadata.
fn nickname_button(ui:&mut egui::Ui,identity:&Identity,action:&'static str,label:&'static str,width:f32,enabled:bool)->egui::Response{
    let (_,rect)=ui.allocate_space(egui::vec2(width,28.0));
    let enabled=enabled&&ui.is_enabled();
    let response=ui.interact(rect,nickname_action_id(identity,action),if enabled{egui::Sense::click()}else{egui::Sense::hover()});
    response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,enabled,label));
    if ui.is_rect_visible(rect){
        let visuals=if enabled{ui.style().interact(&response)}else{&ui.visuals().widgets.noninteractive};
        ui.painter().rect(rect.expand(visuals.expansion),visuals.corner_radius,visuals.weak_bg_fill,visuals.bg_stroke,egui::StrokeKind::Inside);
        ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,label,egui::FontId::proportional(13.0),if enabled{visuals.text_color()}else{crate::bench::dim()});
    }
    response
}
struct Reply{mutation:bool,result:Result<Vec<RememberedBoard>,String>}
pub(super)struct Client{tx:Option<SyncSender<Work>>,rx:Receiver<Reply>,records:Vec<RememberedBoard>,initial_loaded:bool,pending:usize,rename_draft:Option<RenameDraft>,forget_draft:Option<Identity>,pub error:Option<String>}
impl Client{
    pub(super)fn new(ctx:egui::Context)->Self{
        let(tx,requests)=mpsc::sync_channel::<Work>(8);let(events,rx)=mpsc::sync_channel(9);
        let worker=thread::Builder::new().name("tmk-remembered-boards".into()).spawn(move||{
            let load=||RememberedBoards::load().map(|s|s.records().to_vec());
            if events.send(Reply{mutation:false,result:load()}).is_err(){return}ctx.request_repaint();
            while let Ok(work)=requests.recv(){
                let result=RememberedBoards::load().and_then(|mut s|{
                    match work{Work::Remember(id)=>s.remember_verified(id)?,Work::Forget(id)=>{s.forget(&id)?;},Work::Rename(id,label)=>s.rename(&id,&label)?}
                    Ok(s.records().to_vec())
                });
                if events.send(Reply{mutation:true,result}).is_err(){break}ctx.request_repaint();
            }
        });
        let error=worker.as_ref().err().map(|_|"Local remembered boards worker unavailable".to_owned());
        Self{tx:worker.ok().map(|_|tx),rx,records:vec![],initial_loaded:false,pending:0,rename_draft:None,forget_draft:None,error}
    }
    #[cfg(test)]pub(super)fn disabled()->Self{let(_,rx)=mpsc::sync_channel(1);Self{tx:None,rx,records:vec![],initial_loaded:false,pending:0,rename_draft:None,forget_draft:None,error:None}}
    pub(super)fn records(&self)->&[RememberedBoard]{&self.records}
    /// An empty vector before the asynchronous disk read is not proof that
    /// the person has no saved boards. Only compact an empty onboarding rail
    /// after a successful local read, with no pending mutation or storage error.
    pub(super)fn known_empty(&self)->bool{self.initial_loaded&&self.tx.is_some()&&self.records.is_empty()&&!self.busy()&&self.error.is_none()}
    pub(super)fn busy(&self)->bool{self.pending>0}
    fn submit(&mut self,work:Work)->bool{
        if self.tx.as_ref().is_some_and(|tx|tx.try_send(work).is_ok()){self.pending=self.pending.saturating_add(1);true}
        else{self.error=Some("Could not update local remembered boards. Try again.".into());false}
    }
    pub(super)fn remember(&mut self,id:Identity){let _=self.submit(Work::Remember(id));}
    pub(super)fn forget(&mut self,id:Identity){if self.rename_draft.as_ref().is_some_and(|d|d.identity==id){self.rename_draft=None;}if self.forget_draft.as_ref()==Some(&id){self.forget_draft=None;}let _=self.submit(Work::Forget(id));}
    fn begin_rename(&mut self,record:&RememberedBoard){
        self.forget_draft=None;self.rename_draft=Some(RenameDraft{identity:record.identity.clone(),label:record.label.clone().unwrap_or_else(||record.identity.product.clone()),focus:true});
    }
    fn save_rename(&mut self)->bool{
        if self.busy(){return false}
        let Some(d)=self.rename_draft.as_ref()else{return false};
        let Ok(label)=normalize_label(&d.label)else{return false};let id=d.identity.clone();
        if !self.records.iter().any(|r|r.identity==id){return false}
        if self.submit(Work::Rename(id,label)){self.rename_draft=None;true}else{false}
    }
    /// Same explicit local editor for detected, live, offline and matching
    /// managed-profile rows. Typing is a local draft, never a storage write.
    pub(super)fn draw_rename(&mut self,ui:&mut egui::Ui,record:&RememberedBoard){
        ui.push_id(&record.identity,|ui|{
            let active=self.rename_draft.as_ref().is_some_and(|d|d.identity==record.identity);
            if !active{
                if nickname_button(ui,&record.identity,"rename","Rename",62.,!self.busy()).on_hover_text("Set a nickname on this computer only.").clicked()&&!self.busy(){self.begin_rename(record);}
                return
            }
            let busy=self.busy();let mut save=false;let mut cancel=false;
            if let Some(draft)=self.rename_draft.as_mut(){
                // This exact ID survives changing parent layout/row index and
                // transitions between live and remembered-offline rendering.
                // It is local UI identity only, never device authority.
                let response=ui.add(egui::TextEdit::singleline(&mut draft.label).id(nickname_field_id(&record.identity)).hint_text("Local nickname").char_limit(64).desired_width(158.));
                if draft.focus{response.request_focus();draft.focus=false;}
                let valid=normalize_label(&draft.label).is_ok();
                if !valid{ui.small("1–64 printable characters");}
                ui.horizontal(|ui|{
                    save=nickname_button(ui,&record.identity,"rename-save","Save",54.,valid&&!busy).clicked()&&valid&&!busy;
                    cancel=nickname_button(ui,&record.identity,"rename-cancel","Cancel",60.,true).clicked();
                });
            }
            if cancel{self.rename_draft=None;}else if save{let _=self.save_rename();}
        });
    }
    /// Contextual local actions. The explicit confirmation returns an intent
    /// to Desktop, which cancels any pending auto-remember/replug as before.
    /// It never edits owner registry, pairing, or firmware.
    fn begin_forget(&mut self,record:&RememberedBoard){
        self.rename_draft=None;
        self.forget_draft=Some(record.identity.clone());
    }
    fn confirm_forget(&mut self,record:&RememberedBoard)->bool{
        if self.busy()||self.forget_draft.as_ref()!=Some(&record.identity){return false}
        self.forget_draft=None;true
    }
    pub(super)fn draw_actions(&mut self,ui:&mut egui::Ui,record:&RememberedBoard,managed:bool)->bool{
        ui.push_id((&record.identity,"board-actions"),|ui|{
            if self.forget_draft.as_ref()==Some(&record.identity){
                ui.label(egui::RichText::new("Forget this saved board?").strong().size(12.));
                ui.label(egui::RichText::new(if managed{"Only its local nickname/record is removed. Managed owner and Bluetooth pairing stay."}else{"Only the local record is removed. Device, Bluetooth pairing and configuration stay."}).size(11.).color(crate::bench::dim()));
                let mut confirm=false;
                ui.horizontal_wrapped(|ui|{
                    confirm=nickname_button(ui,&record.identity,"forget-confirm","Forget locally",94.,!self.busy()).clicked()&&!self.busy();
                    if nickname_button(ui,&record.identity,"forget-cancel","Cancel",60.,true).clicked(){self.forget_draft=None;}
                });
                return confirm&&self.confirm_forget(record)
            }
            let renaming=self.rename_draft.as_ref().is_some_and(|d|d.identity==record.identity);
            if renaming{self.draw_rename(ui,record);return false}
            ui.horizontal_wrapped(|ui|{
                self.draw_rename(ui,record);
                if nickname_button(ui,&record.identity,"forget","Forget",60.,!self.busy()).on_hover_text("Remove only this local saved record.").clicked()&&!self.busy(){self.begin_forget(record);}
            });false
        }).inner
    }
    pub(super)fn poll(&mut self){
        loop{match self.rx.try_recv(){
            Ok(reply)=>{if reply.mutation{self.pending=self.pending.saturating_sub(1);}
                match reply.result{Ok(records)=>{if self.rename_draft.as_ref().is_some_and(|d|!records.iter().any(|r|r.identity==d.identity)){self.rename_draft=None;}if self.forget_draft.as_ref().is_some_and(|id|!records.iter().any(|r|r.identity==*id)){self.forget_draft=None;}self.records=records;self.initial_loaded=true;self.error=None;},Err(e)=>self.error=Some(e)}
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
    #[test]fn known_empty_requires_completed_local_read_and_no_uncertainty(){
        let(tx,_requests)=mpsc::sync_channel(8);let(events,rx)=mpsc::sync_channel(4);
        let mut client=Client{tx:Some(tx),rx,records:vec![],initial_loaded:false,pending:0,rename_draft:None,forget_draft:None,error:None};
        assert!(!client.known_empty());
        events.send(Reply{mutation:false,result:Ok(vec![])}).unwrap();client.poll();assert!(client.known_empty());
        client.pending=1;assert!(!client.known_empty());client.pending=0;
        events.send(Reply{mutation:false,result:Err("storage unavailable".into())}).unwrap();client.poll();assert!(!client.known_empty());
        let id=Identity::usb("fixture","rynk:saved").unwrap();
        events.send(Reply{mutation:false,result:Ok(vec![RememberedBoard{identity:id,label:None}])}).unwrap();client.poll();assert!(!client.known_empty());
        events.send(Reply{mutation:false,result:Ok(vec![])}).unwrap();client.poll();assert!(client.known_empty());
        drop(events);client.poll();assert!(!client.known_empty());
    }
    #[test]fn rename_text_focus_survives_parent_row_move_without_storage_write(){
        let(tx,requests)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(1);
        let identity=Identity::usb("shortblock","rynk:fixture").unwrap();
        let record=RememberedBoard{identity:identity.clone(),label:Some("Original".into())};
        let mut client=Client{tx:Some(tx),rx,records:vec![record.clone()],initial_loaded:true,pending:0,rename_draft:None,forget_draft:None,error:None};
        let ctx=egui::Context::default();let id=nickname_field_id(&identity);
        client.begin_rename(&record);
        let frame=|ctx:&egui::Context,client:&mut Client,scope:&str,events:Vec<egui::Event>|{
            let _=ctx.run(egui::RawInput{focused:true,events,..Default::default()},|ctx|{
                egui::CentralPanel::default().show(ctx,|ui|{
                    ui.push_id(scope,|ui|{client.draw_rename(ui,&record);});
                });
            });
        };
        frame(&ctx,&mut client,"first-row",vec![]);
        assert!(ctx.memory(|m|m.has_focus(id)));
        frame(&ctx,&mut client,"reordered-row",vec![]);
        assert!(ctx.memory(|m|m.has_focus(id)));
        frame(&ctx,&mut client,"offline-row",vec![egui::Event::Text(" draft".into())]);
        assert!(ctx.memory(|m|m.has_focus(id)));
        assert!(client.rename_draft.as_ref().unwrap().label.contains(" draft"));
        assert!(requests.try_recv().is_err());assert_eq!(client.records[0].label.as_deref(),Some("Original"));
        let another=Identity::usb("shortblock","rynk:other").unwrap();assert_ne!(nickname_field_id(&another),id);
    }
    #[test]fn rename_buttons_keep_exact_identity_when_parent_changes_between_press_and_release(){
        let(tx,requests)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(1);
        let id=Identity::usb("shortblock","rynk:fixture").unwrap();
        let other=Identity::usb("shortblock","rynk:other").unwrap();
        let record=RememberedBoard{identity:id.clone(),label:Some("Original".into())};
        let another=RememberedBoard{identity:other.clone(),label:Some("Other".into())};
        let mut client=Client{tx:Some(tx),rx,records:vec![record.clone(),another.clone()],initial_loaded:true,pending:0,rename_draft:None,forget_draft:None,error:None};
        let ctx=egui::Context::default();
        let frame=|ctx:&egui::Context,client:&mut Client,scope:&str,record:&RememberedBoard,events:Vec<egui::Event>|{
            let _=ctx.run(egui::RawInput{focused:true,events,..Default::default()},|ctx|{
                egui::CentralPanel::default().show(ctx,|ui|{
                    ui.push_id(scope,|ui|{client.draw_actions(ui,record,false);});
                });
            });
        };
        let pointer=|pos,pressed|vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}];
        for (action,should_write) in [("rename-cancel",false),("rename-save",true)]{
            client.begin_rename(&record);
            client.rename_draft.as_mut().unwrap().label="Draft only".into();
            frame(&ctx,&mut client,"first-row",&record,vec![]);
            frame(&ctx,&mut client,"first-row",&record,vec![]);
            let action_id=nickname_action_id(&id,action);
            assert_ne!(action_id,nickname_action_id(&other,action));
            let pos=ctx.read_response(action_id).unwrap().rect.center();
            frame(&ctx,&mut client,"first-row",&record,pointer(pos,true));
            assert!(requests.try_recv().is_err());
            assert!(client.rename_draft.is_some());
            frame(&ctx,&mut client,"reordered-row",&record,vec![]);
            frame(&ctx,&mut client,"offline-row",&record,pointer(pos,false));
            assert!(client.rename_draft.is_none(),"{action} lost when exact board moved to different parent");
            if should_write{
                assert!(matches!(requests.try_recv(),Ok(Work::Rename(ref actual,ref label)) if actual==&id&&label=="Draft only"));
            }else{assert!(requests.try_recv().is_err());}
        }
        client.pending=0;client.begin_rename(&record);
        frame(&ctx,&mut client,"keyboard-row",&record,vec![]);
        frame(&ctx,&mut client,"keyboard-row",&record,vec![]);
        ctx.memory_mut(|m|m.request_focus(nickname_action_id(&id,"rename-cancel")));
        frame(&ctx,&mut client,"keyboard-row",&record,vec![egui::Event::Key{key:egui::Key::Space,physical_key:Some(egui::Key::Space),pressed:true,repeat:false,modifiers:egui::Modifiers::NONE}]);
        assert!(client.rename_draft.is_none(),"focused Cancel must respond to Space");
        assert!(requests.try_recv().is_err());
        frame(&ctx,&mut client,"keyboard-row",&record,vec![egui::Event::Key{key:egui::Key::Space,physical_key:Some(egui::Key::Space),pressed:false,repeat:false,modifiers:egui::Modifiers::NONE}]);
        client.begin_rename(&record);
        frame(&ctx,&mut client,"first-row",&record,vec![]);
        frame(&ctx,&mut client,"first-row",&record,vec![]);
        let pos=ctx.read_response(nickname_action_id(&id,"rename-save")).unwrap().rect.center();
        frame(&ctx,&mut client,"first-row",&record,pointer(pos,true));
        frame(&ctx,&mut client,"replaced-row",&another,vec![]);
        frame(&ctx,&mut client,"replaced-row",&another,pointer(pos,false));
        assert!(requests.try_recv().is_err(),"release must not transfer authority to another board");
        assert_eq!(client.rename_draft.as_ref().unwrap().identity,id);
        // A press that began in rename may not activate the differently
        // scoped Cancel in the local forget confirmation.
        frame(&ctx,&mut client,"rename-row",&record,vec![]);
        frame(&ctx,&mut client,"rename-row",&record,vec![]);
        let old_cancel=nickname_action_id(&id,"rename-cancel");
        let forget_cancel=nickname_action_id(&id,"forget-cancel");
        assert_ne!(old_cancel,forget_cancel);
        let pos=ctx.read_response(old_cancel).unwrap().rect.center();
        frame(&ctx,&mut client,"rename-row",&record,pointer(pos,true));
        client.begin_forget(&record);
        frame(&ctx,&mut client,"forget-row",&record,vec![]);
        frame(&ctx,&mut client,"forget-row",&record,pointer(pos,false));
        assert_eq!(client.forget_draft.as_ref(),Some(&id));
        assert!(requests.try_recv().is_err());
    }
    #[test]fn rename_only_explicit_save_and_exact_identity(){
        let (tx,requests)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(1);
        let id=Identity::usb("shortblock","rynk:s").unwrap();
        let rec=RememberedBoard{identity:id.clone(),label:None};
        let mut c=Client{tx:Some(tx),rx,records:vec![rec.clone()],initial_loaded:true,pending:0,rename_draft:None,forget_draft:None,error:None};
        c.begin_rename(&rec);c.rename_draft.as_mut().unwrap().label="  Workshop Sam  ".into();
        assert!(requests.try_recv().is_err());
        assert!(c.save_rename());assert!(matches!(requests.try_recv(),Ok(Work::Rename(ref actual,ref label)) if actual==&id&&label=="Workshop Sam"));
        assert!(c.rename_draft.is_none());c.pending=0;
        c.begin_rename(&rec);c.rename_draft.as_mut().unwrap().label=" ".into();assert!(!c.save_rename());assert!(requests.try_recv().is_err());
        c.rename_draft=None;assert!(requests.try_recv().is_err());
    }
    #[test]fn forget_intent_is_exact_and_never_submitted_without_desktop_confirmation(){
        let (tx,requests)=mpsc::sync_channel(8);let(_,rx)=mpsc::sync_channel(1);
        let id=Identity::usb("sam","rynk:a").unwrap();let other=Identity::usb("sam","rynk:b").unwrap();
        let a=RememberedBoard{identity:id.clone(),label:None};let b=RememberedBoard{identity:other,label:None};
        let mut c=Client{tx:Some(tx),rx,records:vec![a.clone(),b.clone()],initial_loaded:true,pending:0,rename_draft:None,forget_draft:None,error:None};
        c.begin_forget(&a);assert!(!c.confirm_forget(&b));assert!(requests.try_recv().is_err());
        assert!(c.confirm_forget(&a));assert!(requests.try_recv().is_err()); // only Desktop handles returned intent
        c.forget(id.clone());assert!(matches!(requests.try_recv(),Ok(Work::Forget(x)) if x==id));
        assert!(!c.confirm_forget(&a));
    }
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
