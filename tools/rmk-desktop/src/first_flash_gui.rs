//! Private Linux-only feature-gated GUI coordinator for the native transfer.
//! No shell/TTY/agent RPC; no live scan until explicit click. The shared
//! review-only feature compiles no native transfer sink; private transfer
//! feature remains denied by its empty reviewed-spare admission table.

use crate::{first_flash::{self,Firmware,Volume},first_flash_transfer::{self,Outcome,Plan}};
use eframe::egui;
use std::{path::{Path,PathBuf,Component},sync::mpsc::{self,Receiver,TryRecvError},thread};

#[derive(Default)]
struct Confirmation{physical:bool,recovery:bool,phrase:String}
impl Confirmation{
    fn matches(&self,expected:&str)->bool{
        self.physical&&self.recovery&&!expected.is_empty()&&self.phrase==expected
    }
}

// One-shot move of an already reviewed plan; never clone or serialize it.
// A visible enabled-button action is the only caller, but this repeats the
// actual admission and exact phrase checks before consuming it.
fn consume_confirmed<T>(slot:&mut Option<T>,confirmation:&mut Confirmation,
    admitted:bool,expected:&str)->Option<(T,Confirmation)>{
    if !admitted||!confirmation.matches(expected){return None}
    let plan=slot.take()?;
    Some((plan,std::mem::take(confirmation)))
}

enum Work{
    Scan(Result<Vec<Volume>,()>),
    Review(Result<Plan,()>),
    Transfer(Outcome),
}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Busy{Scan,Review,Transfer}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum ReviewBlocker{Busy,ChooseModel,ModelHold,ChooseController,ReadOnlyController,ChooseFile,AbsoluteFile}
impl ReviewBlocker{
    fn message(self)->&'static str{
        match self{
            Self::Busy=>"Wait for the current local check.",
            Self::ChooseModel=>"Choose your physical keyboard first.",
            Self::ModelHold=>"This model is held. Confirm its physical wiring before proceeding.",
            Self::ChooseController=>"Scan, then choose the mounted controller yourself.",
            Self::ReadOnlyController=>"Choose a writable mounted bootloader; no transfer was started.",
            Self::ChooseFile=>"Enter the path to the extracted UF2 file.",
            Self::AbsoluteFile=>"Use an absolute path without parent-directory segments.",
        }
    }
}
struct Pending{kind:Busy,rx:Receiver<Work>,cancelled:bool}

#[derive(Default)]
pub(super)struct PanelState{
    pub(super)open:bool,
    model:Option<Firmware>,
    guide_model:Option<Firmware>,
    candidates:Vec<Volume>,
    selected:Option<usize>,
    local_file:String,
    plan:Option<Plan>,
    confirmation:Confirmation,
    pending:Option<Pending>,
    status:&'static str,
    acknowledged:Option<usize>,
}

fn review_plan(model:Firmware,selected:Volume,file:PathBuf)->Result<Plan,()>{
    if !first_flash::review_model_allowed(model){return Err(())}
    let id=first_flash::candidate_id(&selected);
    let before=first_flash::select_candidate(&id).map_err(|_|())?;
    if before!=selected{return Err(())}
    let plan=Plan::prepare(model,before.clone(),&file).map_err(|_|())?;
    let after=first_flash::select_candidate(&id).map_err(|_|())?;
    if after!=before{return Err(())}
    Ok(plan)
}

impl PanelState{
    pub(super)fn active_transfer(&self)->bool{
        self.pending.as_ref().is_some_and(|p|p.kind==Busy::Transfer)
    }
    fn busy(&self)->bool{self.pending.is_some()}
    pub(super)fn can_accept_wiring_handoff(&self)->bool{
        // Never replace an open review, worker or outstanding transfer result.
        !self.open&&!self.busy()&&self.acknowledged.is_none()
            &&self.status!="Transfer outcome unknown. Stop; use verified manual recovery."
    }
    pub(super)fn from_wiring_guide(&mut self,id:&str)->bool{
        if !self.can_accept_wiring_handoff()
            || !matches!(id,"shortblock"|"portajohn"|"wyatt-macro15"){return false}
        let Ok(model)=(if id=="wyatt-macro15"{first_flash::select_beta_review_model(id)}else{first_flash::select_model(id)})else{return false};
        if !first_flash::review_model_allowed(model){return false}
        // A guide selection is a suggestion, NOT a flash model or confirmation.
        // Discard all previous review inputs even if the same board was selected.
        self.invalidate_review();self.model=None;self.guide_model=Some(model);
        self.candidates.clear();self.selected=None;self.local_file.clear();
        self.status="Confirm the exact physical model to begin a new review.";
        self.open=true;true
    }
    fn invalidate_review(&mut self){
        self.plan=None;self.confirmation=Confirmation::default();self.acknowledged=None;
        if let Some(p)=self.pending.as_mut(){if p.kind!=Busy::Transfer{p.cancelled=true;}}
    }
    fn cancel_or_close(&mut self){
        // Never cancel/kill a started copy. Close handling is blocked while
        // its worker owns the consumed plan and its actual result is pending.
        if self.active_transfer(){return}
        if self.plan.is_some()||self.pending.is_some(){
            self.invalidate_review();self.status="Review discarded";
        }
        self.selected=None;self.candidates.clear();self.guide_model=None;self.open=false;
    }
    fn spawn(&mut self,ctx:&egui::Context,kind:Busy,job:impl FnOnce()->Work+Send+'static)->bool{
        if self.pending.is_some(){return false}
        let(sender,rx)=mpsc::sync_channel(1);let ctx=ctx.clone();
        // No unbounded jobs or process-level helper. One worker owns one
        // captured input. Cancelled read-only results remain inert; retain the worker slot until it exits.
        if thread::Builder::new().name("tmk-native-flash".into()).spawn(move||{
            let _=sender.send(job());
            ctx.request_repaint();
        }).is_err(){
            self.status="Could not start local worker";return false
        }
        self.pending=Some(Pending{kind,rx,cancelled:false});true
    }
    fn scan(&mut self,ctx:&egui::Context){
        if self.busy()||!self.model.is_some_and(first_flash::review_model_allowed){return}
        self.invalidate_review();self.candidates.clear();self.selected=None;
        if self.spawn(ctx,Busy::Scan,||Work::Scan(first_flash::discover().map(|d|d.volumes).map_err(|_|()))){
            self.status="Checking recognized mounted controllers…";
        }
    }
    fn file(&self)->Option<PathBuf>{
        if self.local_file.is_empty()||self.local_file.len()>4096{return None}
        let path=PathBuf::from(&self.local_file);
        (path.is_absolute()&&!path.components().any(|p|matches!(p,Component::ParentDir))).then_some(path)
    }
    fn change_model(&mut self,selected:Option<Firmware>){
        if self.busy()||selected==self.model{return}
        self.model=selected;self.guide_model=None;self.invalidate_review();
        self.selected=None;self.candidates.clear();self.local_file.clear();
        self.status="Choose recognized controller and exact firmware";
    }
    // Same review gate, split into an actionable, read-only explanation.
    // A path or filename is never firmware identity; Plan verifies bytes.
    fn review_blocker(&self)->Option<ReviewBlocker>{
        if self.busy(){return Some(ReviewBlocker::Busy)}
        let Some(model)=self.model else{return Some(ReviewBlocker::ChooseModel)};
        if !first_flash::review_model_allowed(model){return Some(ReviewBlocker::ModelHold)}
        let Some(volume)=self.selected.and_then(|i|self.candidates.get(i)) else{
            return Some(ReviewBlocker::ChooseController)
        };
        if !volume.mount.writable{return Some(ReviewBlocker::ReadOnlyController)}
        if self.local_file.is_empty(){return Some(ReviewBlocker::ChooseFile)}
        if self.file().is_none(){return Some(ReviewBlocker::AbsoluteFile)}
        None
    }
    fn local_file_is_zip(&self)->bool{
        Path::new(&self.local_file).extension().and_then(|e|e.to_str())
            .is_some_and(|e|e.eq_ignore_ascii_case("zip"))
    }
    fn can_review(&self)->bool{self.review_blocker().is_none()}
    fn review(&mut self,ctx:&egui::Context){
        if !self.can_review(){return}
        let (Some(model),Some(volume),Some(file))=(self.model,self.selected.and_then(|i|self.candidates.get(i)).cloned(),self.file())else{return};
        self.invalidate_review();
        if self.spawn(ctx,Busy::Review,move||Work::Review(review_plan(model,volume,file))){
            self.status="Verifying exact local firmware and selected bootloader…";
        }
    }
    fn can_transfer(&self,host_quiescent:bool)->bool{
        if self.busy()||!host_quiescent{return false}
        self.plan.as_ref().is_some_and(|p| first_flash::transfer_model_allowed(p.model())&&
            first_flash_transfer::approved_spare(p.model(),p.volume())&&
            self.confirmation.matches(&p.phrase()))
    }
    fn transfer(&mut self,ctx:&egui::Context,host_quiescent:bool){
        // Visible button only. Do not start on a close-request frame.
        if !self.can_transfer(host_quiescent)||ctx.input(|i|i.viewport().close_requested()){return}
        let Some(reviewed)=self.plan.as_ref()else{return};
        let admitted=first_flash_transfer::approved_spare(reviewed.model(),reviewed.volume());
        let expected=reviewed.phrase();
        let Some((plan,confirmation))=consume_confirmed(&mut self.plan,&mut self.confirmation,admitted&&host_quiescent,&expected)else{return};
        if self.spawn(ctx,Busy::Transfer,move||Work::Transfer(
            plan.execute_mounted(&confirmation.phrase,confirmation.physical,confirmation.recovery))){
            self.status="Copying verified bytes. Keep this window open. Do not unplug.";
        }else{
            // Plan was consumed/dropped; an explicit new review is required.
            self.status="Transfer worker did not start. Review again.";
        }
    }
    pub(super)fn poll(&mut self){
        let Some(pending)=self.pending.as_ref()else{return};
        let kind=pending.kind;let cancelled=pending.cancelled;
        let result=pending.rx.try_recv();
        if matches!(&result,Err(TryRecvError::Empty)){return}
        self.pending=None;
        if cancelled&&kind!=Busy::Transfer{return}
        match (kind,result){
            (Busy::Scan,Ok(Work::Scan(Ok(rows))))=>{
                self.status=if rows.is_empty(){"No recognized mounted bootloader"}else{"Choose the physical controller yourself"};
                self.candidates=rows;self.selected=None;
            },
            (Busy::Review,Ok(Work::Review(Ok(plan))))=>{
                self.confirmation=Confirmation::default();self.plan=Some(plan);
                self.status="Exact local bytes and selected bootloader reviewed";
            },
            (Busy::Transfer,Ok(Work::Transfer(Outcome::CopiedAwaitingVerification{acknowledged,..})))=>{
                self.acknowledged=Some(acknowledged);
                self.status="Copied. Reconnect and verify runtime model and every key; flash success not verified.";
                self.selected=None;self.candidates.clear();
            },
            (Busy::Transfer,Ok(Work::Transfer(Outcome::NotStarted(_))))=>{
                self.status="No transfer started. Review again.";
                self.selected=None;self.candidates.clear();
            },
            (Busy::Transfer,Ok(Work::Transfer(Outcome::Uncertain{acknowledged,..})))=>{
                self.acknowledged=Some(acknowledged);
                self.status="Transfer uncertain. Stop; use verified manual recovery. Do not retry automatically.";
                self.selected=None;self.candidates.clear();
            },
            (Busy::Transfer,_)=>{
                self.status="Transfer outcome unknown. Stop; use verified manual recovery.";
                self.acknowledged=None;self.selected=None;self.candidates.clear();
            },
            (Busy::Scan,_)=>{
                self.status="Bootloader review failed. No changes made.";self.candidates.clear();self.selected=None;
            },
            (Busy::Review,_)=>{
                self.status="Exact local firmware or selected bootloader review failed. No changes made.";
                self.plan=None;
            },
        }
    }
    pub(super)fn show(&mut self,ctx:&egui::Context,host_quiescent:bool){
        self.poll();
        if !self.open&&!self.active_transfer(){return}
        let mut still_open=true;
        let window=egui::Window::new("Firmware setup")
            .id(egui::Id::new("native-first-flash-beta")).collapsible(false).resizable(true).default_width(480.);
        if self.active_transfer(){
            if ctx.input(|i|i.viewport().close_requested()){ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);}
            window.show(ctx,|ui|{self.contents(ui,ctx,host_quiescent);});
        }else{
            window.open(&mut still_open).show(ctx,|ui|{self.contents(ui,ctx,host_quiescent);});
        }
        if !still_open{self.cancel_or_close();}
        if self.busy(){ctx.request_repaint_after(std::time::Duration::from_millis(80));}
    }
    fn contents(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,host_quiescent:bool){
        ui.label("Choose, verify, then review. No automatic flash.");
        if first_flash::firmware().is_err(){ui.label("Recovery catalog unavailable.");}
        if first_flash::beta_review_firmware().is_err(){ui.label("Rynk 0.4 build catalog unavailable; use only known-good recovery files.");}
        if self.active_transfer(){
            ui.spinner();ui.label(self.status);
            ui.label("Closing or unplugging now may leave the firmware uncertain.");
            return
        }
        let busy=self.busy();
        ui.add_enabled_ui(!busy,|ui|{
            let mut selected_model=self.model;
            ui.label("1 · Choose the actual physical keyboard");
            if let Some(suggested)=self.guide_model {
                ui.label(format!("Wiring guide selected {}. Confirm that this is the physical board.",suggested.id));
                if ui.button(format!("Choose {} · Rynk {}",suggested.id,suggested.protocol)).clicked(){
                    selected_model=Some(suggested);self.guide_model=None;
                }
            }
            egui::ComboBox::from_id_salt("native-flash-model")
                .selected_text(selected_model.map_or("Choose model".into(),|m|format!("{} · Rynk {}",m.id,m.protocol)))
                .show_ui(ui,|ui|{
                    if let Ok(models)=first_flash::beta_review_firmware(){
                        ui.label("Rynk 0.4 · build verified, physical review pending");
                        for &model in models{
                            ui.selectable_value(&mut selected_model,Some(model),format!("{} · 0.4",model.id));
                        }
                        ui.separator();
                    }
                    if let Ok(models)=first_flash::firmware(){
                        ui.label("Rynk 0.3 · recovery only");
                        for &model in models{
                            ui.selectable_value(&mut selected_model,Some(model),format!("{} · 0.3",model.id));
                        }
                    }
                });
            self.change_model(selected_model);
            if let Some(model)=self.model{
                if model.protocol=="0.4" {
                    ui.label(egui::RichText::new(
                        "Build verified, hardware not yet verified. Back up your current layout and keep your known-good recovery UF2. First boot can reset saved bindings and Bluetooth pairings. No transfer will start from this review."
                    ).small());
                    ui.label(egui::RichText::new(format!("{} keys · {}×{} matrix · Rynk 0.4",model.positions,model.rows,model.cols)).small());
                    if model.id=="ironhorse" {ui.label("Standalone central 42-key Ironhorse only. Not the nine-key View peripheral.");}
                }else{
                    ui.label(egui::RichText::new(
                        "Rynk 0.3 recovery firmware. Do not use it for a 0.4 update. Review only until the exact physical controller is approved."
                    ).small());
                }
            }
            if self.model.is_some_and(|m|m.id=="tmk-sam"){
                ui.colored_label(crate::bench::error(),"SAM HOLD: populated switches and wiring not confirmed.");
            }
            ui.label("2 · Enter bootloader manually, then choose it");
            if ui.add_enabled(self.model.is_some_and(first_flash::review_model_allowed),egui::Button::new("Scan mounted bootloaders")).clicked(){self.scan(ctx);}
            let mut selection=self.selected;
            let selected_text=selection.and_then(|i|self.candidates.get(i)).map(first_flash::candidate_id).unwrap_or("Choose controller".into());
            egui::ComboBox::from_id_salt("native-flash-controller").selected_text(selected_text).show_ui(ui,|ui|{
                for (i,v) in self.candidates.iter().enumerate(){
                    ui.selectable_value(&mut selection,Some(i),format!("{}{}",first_flash::candidate_id(v),if v.mount.writable{""}else{" · read-only"}));
                }
            });
            if selection!=self.selected{self.selected=selection;self.invalidate_review();}
            if let Some(v)=self.selected.and_then(|i|self.candidates.get(i)){
                ui.label(format!("Controller: {} · Bootloader {}",v.info.board,v.info.bootloader));
                if let Some(model)=v.info.model.as_deref(){ui.label(format!("Reported controller model: {model}"));}
                if let Some(serial)=v.usb.serial.as_deref(){ui.label(format!("USB serial: {serial}"));}
                else{ui.label("No USB serial reported; controller identity still needs review.");}
                ui.label(egui::RichText::new("These controller details do not identify the physical keyboard or its wiring.").small());
            }
            ui.label("3 · Choose the downloaded UF2 file");
            if let Some(model)=self.model.filter(|m|first_flash::review_model_allowed(*m)){
                ui.label(egui::RichText::new(format!("Expected: {} · {} bytes · build {}",model.file,model.blocks*512,model.run)).small());
            }
            let dropped=ctx.input(|i|i.raw.dropped_files.clone());
            if dropped.len()==1 {if let Some(path)=dropped[0].path.as_ref().and_then(|p|p.to_str()){
                if path.ends_with(".uf2")&&path.len()<=4096{self.local_file=path.into();self.invalidate_review();}
            }}
            if ui.add(egui::TextEdit::singleline(&mut self.local_file).hint_text("Drop a UF2 here or enter its full path")).changed(){self.invalidate_review();}
            if let Some(blocker)=self.review_blocker(){ui.label(egui::RichText::new(blocker.message()).small());}
            else if self.local_file_is_zip(){ui.label(egui::RichText::new("ZIP download? Extract the exact UF2 locally; this panel does not extract archives.").small());}
            if ui.add_enabled(self.can_review(),egui::Button::new("Review exact file and controller")).clicked(){self.review(ctx);}
        });
        if busy{ui.spinner();}
        if let Some(plan)=self.plan.as_ref(){
            let model=plan.model();let phrase=plan.phrase();
            ui.separator();
            ui.label(format!("{} · Rynk {} · {} bytes",model.id,model.protocol,plan.bytes()));
            ui.monospace(model.sha256);
            ui.label(first_flash::candidate_id(plan.volume()));
            let admitted=first_flash_transfer::approved_spare(model,plan.volume());
            if !admitted{
                ui.label("File verified. Before flashing, confirm the actual board wiring, controller identity and recovery image.");
                ui.label("Keep this reviewed file; no controller writes were made.");
            }
            if !host_quiescent{ui.colored_label(crate::bench::error(),"Wait for existing owner, editor and maintenance work to finish. No existing operation will be cancelled.");}
            if admitted {ui.add_enabled_ui(host_quiescent,|ui|{
                ui.checkbox(&mut self.confirmation.physical,"I identified this physical keyboard and controller.");
                ui.checkbox(&mut self.confirmation.recovery,"I have known-good firmware and verified recovery access.");
                ui.label("Type the exact one-time review phrase:");
                ui.monospace(&phrase);
                ui.text_edit_singleline(&mut self.confirmation.phrase);
            });}
            if ui.add_enabled(self.can_transfer(host_quiescent),egui::Button::new("Flash selected controller")).clicked(){self.transfer(ctx,host_quiescent);}
            if ui.button("Discard review").clicked(){self.invalidate_review();self.status="Review discarded";}
        }
        if !self.status.is_empty(){ui.label(self.status);}
        if let Some(n)=self.acknowledged{ui.label(format!("Host acknowledged {n} bytes."));}
        if ui.button("Close").clicked(){self.cancel_or_close();}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn confirmation_requires_exact_phrase_and_two_explicit_checks(){
        let mut c=Confirmation{physical:true,recovery:false,phrase:"FLASH shortblock exact".into()};
        assert!(!c.matches("FLASH shortblock exact"));c.recovery=true;
        assert!(c.matches("FLASH shortblock exact"));
        assert!(!c.matches("FLASH shortblock another"));c.physical=false;
        assert!(!c.matches("FLASH shortblock exact"));
    }
    #[test]fn one_shot_consumption_even_on_repeated_click(){
        let mut slot=Some("synthetic in-process plan");let mut c=Confirmation{physical:true,recovery:true,phrase:"FLASH fixture digest".into()};
        assert!(consume_confirmed(&mut slot,&mut c,false,"FLASH fixture digest").is_none());
        assert!(slot.is_some());
        let consumed=consume_confirmed(&mut slot,&mut c,true,"FLASH fixture digest");
        assert_eq!(consumed.map(|(token,_)|token),Some("synthetic in-process plan"));
        assert!(slot.is_none());assert!(!c.physical);assert!(c.phrase.is_empty());
        assert!(consume_confirmed(&mut slot,&mut c,true,"FLASH fixture digest").is_none());
    }
    #[test]fn close_invalidates_read_only_worker_and_selection_but_never_transfer(){
        let mut p=PanelState::default();p.open=true;p.model=Some(first_flash::select_model("shortblock").unwrap());
        p.local_file="/tmp/test.uf2".into();p.confirmation.physical=true;
        let(tx,rx)=mpsc::sync_channel(1);p.pending=Some(Pending{kind:Busy::Review,rx,cancelled:false});
        p.cancel_or_close();assert!(!p.open);assert!(p.busy());assert!(!p.confirmation.physical);
        assert!(p.pending.as_ref().unwrap().cancelled);
        assert!(tx.send(Work::Review(Err(()))).is_ok());p.poll();assert!(!p.busy());
        let(_tx,rx)=mpsc::sync_channel(1);p.open=true;p.pending=Some(Pending{kind:Busy::Transfer,rx,cancelled:false});
        p.cancel_or_close();assert!(p.open);assert!(p.active_transfer());
    }
    #[test]fn transfer_outcome_retains_uncertainty_without_retry(){
        let mut p=PanelState::default();let(tx,rx)=mpsc::sync_channel(1);
        p.pending=Some(Pending{kind:Busy::Transfer,rx,cancelled:false});
        assert!(tx.send(Work::Transfer(Outcome::Uncertain{acknowledged:17,reason:"private fixture".into()})).is_ok());
        p.poll();assert_eq!(p.acknowledged,Some(17));assert!(p.status.contains("uncertain"));assert!(!p.status.contains("private"));assert!(!p.can_transfer(true));
        let(tx,rx)=mpsc::sync_channel(1);p.pending=Some(Pending{kind:Busy::Transfer,rx,cancelled:false});drop(tx);
        p.poll();assert!(p.status.contains("unknown"));assert_eq!(p.acknowledged,None);assert!(!p.can_transfer(true));
    }
    #[test]fn wiring_handoff_is_suggestion_only_and_clears_old_inputs(){
        let mut p=PanelState::default();
        p.model=Some(first_flash::select_model("portajohn").unwrap());
        p.local_file="/tmp/old.uf2".into();p.confirmation.physical=true;
        p.confirmation.recovery=true;p.confirmation.phrase="old".into();
        assert!(p.from_wiring_guide("shortblock"));
        assert!(p.open);assert!(p.model.is_none());assert_eq!(p.guide_model.unwrap().id,"shortblock");
        assert!(p.local_file.is_empty());assert!(p.selected.is_none());assert!(p.candidates.is_empty());
        assert!(p.pending.is_none());assert!(p.plan.is_none());assert!(!p.confirmation.physical);
        assert!(!p.confirmation.recovery);assert!(p.confirmation.phrase.is_empty());
        assert!(!p.can_review());assert!(!p.can_transfer(true));
        // Existing open panel is not replaced by another suggestion.
        assert!(!p.from_wiring_guide("portajohn"));
        p.cancel_or_close();assert!(p.guide_model.is_none());
    }
    #[test]fn wiring_handoff_refuses_held_busy_or_uncertain(){
        let mut p=PanelState::default();
        for id in ["tmk-sam","ironhorse","experimental","unknown"]{assert!(!p.from_wiring_guide(id));}
        let(_tx,rx)=mpsc::sync_channel(1);p.pending=Some(Pending{kind:Busy::Transfer,rx,cancelled:false});
        assert!(!p.from_wiring_guide("shortblock"));assert!(p.active_transfer());
        p.pending=None;p.acknowledged=Some(3);
        assert!(!p.from_wiring_guide("shortblock"));assert_eq!(p.acknowledged,Some(3));
        p.acknowledged=None;p.status="Transfer outcome unknown. Stop; use verified manual recovery.";
        assert!(!p.from_wiring_guide("shortblock"));assert!(p.status.contains("unknown"));
        assert!(!p.open);
    }
    fn controller_fixture(writable:bool)->Volume{
        Volume{
            mount:first_flash::Mount{id:1,major:8,minor:1,path:PathBuf::from("/fixture/mount"),writable},
            usb:first_flash::UsbIdentity{parent:PathBuf::from("/fixture/usb"),bus:1,device:2,serial:None,parent_inode:(1,2)},
            info:first_flash::BootInfo{board:"fixture".into(),bootloader:"fixture".into(),model:None,softdevice:None},
        }
    }
    #[test]fn beta_review_panel_renders_without_hardware(){
        let ctx=egui::Context::default();crate::bench::install_fonts(&ctx);ctx.set_visuals(crate::bench::visuals());
        let mut p=PanelState::default();p.open=true;p.model=Some(first_flash::select_beta_review_model("ironhorse").unwrap());
        p.candidates=vec![controller_fixture(true)];p.selected=Some(0);
        let out=ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::Vec2::new(900.,720.))),..Default::default()},|ctx|p.show(ctx,false));
        assert!(!out.shapes.is_empty());assert!(!p.can_transfer(true));
    }
    #[test]fn beta_review_models_are_visible_candidates_not_transfer_grants(){
        let mut p=PanelState::default();
        for id in ["wyatt-macro15","ironhorse"]{
            let model=first_flash::select_beta_review_model(id).unwrap();
            p.model=Some(model);p.candidates=vec![controller_fixture(true)];p.selected=Some(0);
            p.local_file="/fixture/file.uf2".into();
            assert!(p.can_review());assert!(!p.can_transfer(true));
            assert!(!first_flash_transfer::approved_spare(model,&p.candidates[0]));
        }
        let mut p=PanelState::default();assert!(p.from_wiring_guide("wyatt-macro15"));
        assert_eq!(p.guide_model.unwrap().protocol,"0.4");assert!(p.model.is_none());
        assert!(!p.can_transfer(true));
    }
    #[test]fn review_blocker_explains_existing_gate_without_expanding_it(){
        let mut p=PanelState::default();
        assert_eq!(p.review_blocker(),Some(ReviewBlocker::ChooseModel));
        p.model=Some(first_flash::select_model("tmk-sam").unwrap());
        assert_eq!(p.review_blocker(),Some(ReviewBlocker::ModelHold));
        p.model=Some(first_flash::select_model("shortblock").unwrap());
        assert_eq!(p.review_blocker(),Some(ReviewBlocker::ChooseController));
        p.candidates.push(controller_fixture(false));p.selected=Some(0);
        assert_eq!(p.review_blocker(),Some(ReviewBlocker::ReadOnlyController));
        p.candidates[0].mount.writable=true;
        assert_eq!(p.review_blocker(),Some(ReviewBlocker::ChooseFile));
        p.local_file="relative.uf2".into();
        assert_eq!(p.review_blocker(),Some(ReviewBlocker::AbsoluteFile));
        p.local_file="/fixture/download.ZIP".into();
        assert!(p.local_file_is_zip());assert!(p.can_review());
        // Advisory only: exact content remains the verifier's responsibility.
        p.local_file="/fixture/renamed.bin".into();
        assert!(!p.local_file_is_zip());assert!(p.can_review());assert!(!p.can_transfer(true));
        let(_tx,rx)=mpsc::sync_channel(1);p.pending=Some(Pending{kind:Busy::Scan,rx,cancelled:false});
        assert_eq!(p.review_blocker(),Some(ReviewBlocker::Busy));assert!(!p.can_review());
    }
    #[test]fn changing_model_discards_old_local_file_and_review_inputs(){
        let mut p=PanelState::default();let short=first_flash::select_model("shortblock").unwrap();
        let porta=first_flash::select_model("portajohn").unwrap();p.model=Some(short);
        p.local_file="/fixture/old.uf2".into();p.candidates.push(controller_fixture(true));p.selected=Some(0);
        p.confirmation.physical=true;p.confirmation.recovery=true;p.confirmation.phrase="old".into();
        p.change_model(Some(porta));assert_eq!(p.model,Some(porta));assert!(p.local_file.is_empty());
        assert!(p.candidates.is_empty());assert!(p.selected.is_none());assert!(p.plan.is_none());
        assert!(!p.confirmation.physical);assert!(!p.confirmation.recovery);assert!(p.confirmation.phrase.is_empty());
        p.local_file="/fixture/new.uf2".into();p.change_model(Some(porta));assert_eq!(p.local_file,"/fixture/new.uf2");
        let(_tx,rx)=mpsc::sync_channel(1);p.pending=Some(Pending{kind:Busy::Review,rx,cancelled:false});
        p.change_model(Some(short));assert_eq!(p.model,Some(porta));assert_eq!(p.local_file,"/fixture/new.uf2");
    }
    #[test]fn invalid_local_path_and_sam_never_enable_review(){
        let mut p=PanelState::default();p.model=Some(first_flash::select_model("tmk-sam").unwrap());
        for path in ["relative.uf2","/tmp/../other.uf2",""]{p.local_file=path.into();assert!(p.file().is_none());assert!(!p.can_review());}
        p.local_file="/tmp/fixture.uf2".into();assert!(!p.can_review());assert!(!p.can_transfer(true));
    }
}
