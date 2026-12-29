//! Read-only native review prototype. There is no production flash button
//! or mounted-volume copy path. Do not infer keyboard model from controller.
use crate::first_flash::{self,Discovery,Validated,FIRMWARE};
use eframe::egui::{self,Color32,RichText};
use std::{path::Path,sync::mpsc::{self,Receiver,TryRecvError},thread,time::Duration};

#[derive(Default)]
pub struct Dialog{
    open:bool,models:Option<usize>,discovery:Discovery,volume:Option<usize>,
    path:String,validated:Option<Validated>,error:Option<String>,
    pending_scan:Option<Receiver<Result<Discovery,String>>>,
    pending_verify:Option<(usize,String,Receiver<Result<Validated,String>>)>,
    #[cfg(feature="first-flash-beta")]
    pending_plan:Option<(usize,first_flash::Volume,String,Receiver<Result<crate::first_flash_transfer::Plan,String>>)>,
    #[cfg(feature="first-flash-beta")]
    plan:Option<crate::first_flash_transfer::Plan>,
    #[cfg(feature="first-flash-beta")]
    confirmation:String,
    #[cfg(feature="first-flash-beta")]
    physical_confirmed:bool,
    #[cfg(feature="first-flash-beta")]
    pending_transfer:Option<Receiver<crate::first_flash_transfer::Outcome>>,
    #[cfg(feature="first-flash-beta")]
    outcome:Option<crate::first_flash_transfer::Outcome>,
    #[cfg(feature="first-flash-beta")]
    backend:std::path::PathBuf,
    #[cfg(feature="first-flash-beta")]
    postverify:crate::first_flash_postverify::Viewer,
    #[cfg(feature="first-flash-beta")]
    last_transfer_model:Option<crate::first_flash::Firmware>,
}
impl Dialog{
    pub fn open(&mut self){
        self.open=true;
        #[cfg(feature="first-flash-beta")] if self.pending_transfer.is_some(){return}
        self.scan();
    }
    fn scan(&mut self){
        if self.pending_scan.is_some(){return}
        #[cfg(feature="first-flash-beta")] {
            if self.pending_transfer.is_some(){return}
            self.invalidate_plan();
        }
        self.volume=None;self.discovery=Discovery::default();self.error=None;
        let (tx,rx)=mpsc::channel();self.pending_scan=Some(rx);
        thread::spawn(move||{let _=tx.send(first_flash::discover());});
    }
    fn verify(&mut self,index:usize,path:String){
        if self.pending_verify.is_some(){return}
        self.validated=None;self.error=None;
        let (tx,rx)=mpsc::channel();self.pending_verify=Some((index,path.clone(),rx));
        thread::spawn(move||{let _=tx.send(first_flash::validate_file(Path::new(&path),FIRMWARE[index]));});
    }
    fn poll(&mut self,ctx:&egui::Context){
        if let Some(rx)=self.pending_scan.take(){match rx.try_recv(){
            Ok(Ok(d))=>self.discovery=d,
            Ok(Err(e))=>self.error=Some(e),
            Err(TryRecvError::Empty)=>self.pending_scan=Some(rx),
            Err(TryRecvError::Disconnected)=>self.error=Some("Bootloader scan worker ended".into()),
        }}
        if let Some((index,path,rx))=self.pending_verify.take(){match rx.try_recv(){
            Ok(result)=>if self.models==Some(index)&&self.path.trim()==path{match result{Ok(v)=>self.validated=Some(v),Err(e)=>self.error=Some(e)}},
            Err(TryRecvError::Empty)=>self.pending_verify=Some((index,path,rx)),
            Err(TryRecvError::Disconnected)=>if self.models==Some(index)&&self.path.trim()==path{self.error=Some("Firmware verification worker ended".into())},
        }}
        if self.pending_scan.is_some()||self.pending_verify.is_some(){ctx.request_repaint_after(Duration::from_millis(100));}
        #[cfg(feature="first-flash-beta")] self.poll_transfer(ctx);
    }
    #[cfg(feature="first-flash-beta")]
    pub fn set_backend(&mut self,path:std::path::PathBuf){self.backend=path;}
    #[cfg(feature="first-flash-beta")]
    pub fn transfer_active(&self)->bool{self.pending_transfer.is_some()}
    #[cfg(feature="first-flash-beta")]
    fn invalidate_plan(&mut self){self.plan=None;self.confirmation.clear();self.physical_confirmed=false;}
    #[cfg(feature="first-flash-beta")]
    fn prepare_transfer(&mut self){
        if self.pending_plan.is_some()||self.pending_transfer.is_some()||self.outcome.is_some(){return}
        let (Some(index),Some(volume))=(self.models,self.volume.and_then(|i|self.discovery.volumes.get(i)).cloned())else{return};
        if self.validated.as_ref().is_none_or(|v|v.model!=FIRMWARE[index])||!volume.mount.writable{return}
        self.invalidate_plan();self.error=None;
        let path=self.path.trim().to_owned();let (tx,rx)=mpsc::channel();
        self.pending_plan=Some((index,volume.clone(),path.clone(),rx));
        thread::spawn(move||{let _=tx.send(crate::first_flash_transfer::Plan::prepare(FIRMWARE[index],volume,Path::new(&path)));});
    }
    #[cfg(feature="first-flash-beta")]
    fn poll_transfer(&mut self,ctx:&egui::Context){
        if let Some((index,volume,path,rx))=self.pending_plan.take(){match rx.try_recv(){
            Ok(result)=>if self.models==Some(index)&&self.volume.and_then(|i|self.discovery.volumes.get(i))==Some(&volume)&&self.path.trim()==path{
                match result{Ok(p)=>self.plan=Some(p),Err(e)=>self.error=Some(e)}
            },
            Err(TryRecvError::Empty)=>self.pending_plan=Some((index,volume,path,rx)),
            Err(TryRecvError::Disconnected)=>self.error=Some("Firmware review worker ended".into()),
        }}
        if let Some(rx)=self.pending_transfer.take(){match rx.try_recv(){
            Ok(outcome)=>self.outcome=Some(outcome),
            Err(TryRecvError::Empty)=>self.pending_transfer=Some(rx),
            Err(TryRecvError::Disconnected)=>self.outcome=Some(crate::first_flash_transfer::Outcome::Uncertain{acknowledged:0,reason:"Transfer worker ended unexpectedly".into()}),
        }}
        if self.pending_plan.is_some()||self.pending_transfer.is_some(){ctx.request_repaint_after(Duration::from_millis(100));}
    }
    #[cfg(feature="first-flash-beta")]
    fn show_transfer(&mut self,ui:&mut egui::Ui){
        use crate::first_flash_transfer::{Outcome,DESTINATION};
        if let Some(outcome)=self.outcome.as_ref(){
            match outcome{
                Outcome::NotStarted(e)=>{ui.label(RichText::new(format!("Not started: {e}")).color(Color32::LIGHT_RED));},
                Outcome::Uncertain{acknowledged,reason}=>{
                    ui.label(RichText::new("Transfer uncertain — do not retry automatically").color(Color32::LIGHT_RED).strong());
                    ui.label(format!("{acknowledged} bytes acknowledged by host; not proof of firmware. {reason}"));
                    ui.label("Verify the actual controller, reboot/recovery access, and live keyboard before any further action.");
                }
                Outcome::CopiedAwaitingVerification{acknowledged,product}=>{
                    ui.label(RichText::new("Copied — device not yet verified").color(Color32::LIGHT_GREEN).strong());
                    ui.label(format!("{acknowledged} bytes copied for {product}. Wait for bootloader to reboot; verify the live Rynk identity and actual model layout explicitly."));
                }
            }
            ui.label("No automatic retry, storage erase, bond clear, or enrollment. Verify/recover the physical keyboard, then restart this app for a new review.");
            return
        }
        if self.pending_transfer.is_some(){ui.label(RichText::new("Writing selected firmware — do not unplug or close the app").color(Color32::YELLOW).strong());return}
        if self.pending_plan.is_some(){ui.label("Preparing exact in-memory firmware review…");return}
        if let Some(plan)=self.plan.as_ref(){
            let phrase=plan.phrase();let model=plan.model();let bytes=plan.bytes();
            ui.label(RichText::new(format!("{} → {}",model.model,plan.volume().mount.path.display())).strong());
            ui.label(format!("{bytes} exact reviewed bytes · destination {DESTINATION} · no overwrite"));
            if !crate::first_flash_transfer::approved_spare(model,plan.volume()){
                ui.label(RichText::new("Physical transfer locked: this exact spare controller/session has not been independently approved.").color(Color32::LIGHT_RED));
                ui.label("Capture its bootloader INFO and exact USB identity; review flash map and known-good recovery before the first physical test.");
                ui.add_enabled(false,egui::Button::new("Flash disabled — spare review required"));return
            }
            ui.checkbox(&mut self.physical_confirmed,"I confirm this physical keyboard is the selected model, controller profile is known, and I have recovery access.");
            ui.label(format!("Type {phrase} to authorize a single experimental transfer:"));
            ui.text_edit_singleline(&mut self.confirmation);
            if ui.add_enabled(self.physical_confirmed&&self.confirmation==phrase,egui::Button::new("Flash selected keyboard — experimental")).clicked(){
                // Consume the plan. Closing/reopening cannot replay it.
                if let Some(plan)=self.plan.take(){
                    self.last_transfer_model=Some(plan.model());
                    let confirmation=std::mem::take(&mut self.confirmation);
                    let physical=self.physical_confirmed;self.physical_confirmed=false;
                    let (tx,rx)=mpsc::channel();self.pending_transfer=Some(rx);
                    thread::spawn(move||{let _=tx.send(plan.execute_mounted(&confirmation,physical));});
                }
            }
        }else{
            let ready=self.models.is_some()&&self.volume.and_then(|i|self.discovery.volumes.get(i)).is_some_and(|v|v.mount.writable)&&
                self.validated.as_ref().is_some_and(|v|self.models.is_some_and(|i|v.model==FIRMWARE[i]));
            if ui.add_enabled(ready,egui::Button::new("Review experimental transfer")).clicked(){self.prepare_transfer();}
            ui.label("No flash occurs until exact review and explicit confirmation.");
        }
    }
    pub fn show(&mut self,ctx:&egui::Context,#[allow(unused_variables)] available:bool){
        self.poll(ctx);
        if !self.open{return}
        let mut open=self.open;
        let title=if cfg!(feature="first-flash-beta") {"First firmware / Experimental local beta"}else{"First firmware / Preview only"};
        let window=egui::Window::new(title).default_width(680.).default_height(610.).resizable(true).vscroll(true);
        #[cfg(feature="first-flash-beta")] let writing=self.pending_transfer.is_some();
        #[cfg(not(feature="first-flash-beta"))] let writing=false;
        let window=if writing{window}else{window.open(&mut open)};
        window.show(ctx,|ui|{
                ui.heading("Set up a new keyboard");
                #[cfg(not(feature="first-flash-beta"))] ui.label("Read-only preview. No firmware will be written in this version.");
                #[cfg(feature="first-flash-beta")] {
                    ui.label("Experimental local build. Select and verify one physical keyboard and confirm explicitly.");
                    if self.pending_transfer.is_some(){self.show_transfer(ui);return}
                    if self.outcome.is_some(){
                        self.show_transfer(ui);
                        if let Some(model)=self.last_transfer_model{self.postverify.show(ui,model,&self.backend,available);}
                        return
                    }
                }
                ui.separator();
                ui.label(RichText::new("1 / Choose your keyboard model").strong().size(18.));
                ui.label("The controller cannot tell the keyboard’s layout. Select the physical model you own.");
                for (i,m) in FIRMWARE.iter().enumerate(){
                    let label=format!("{}  ·  {} keys/positions  ·  {}×{} matrix",m.model,m.positions,m.rows,m.cols);
                    let before=self.models;
                    ui.radio_value(&mut self.models,Some(i),label);
                    if self.models!=before{self.validated=None;self.error=None;#[cfg(feature="first-flash-beta")] self.invalidate_plan();}
                }
                ui.separator();
                ui.label(RichText::new("2 / Connect the controller in bootloader mode").strong().size(18.));
                ui.label("Double-tap the physical reset button; mount the UF2 drive using your operating system.");
                if ui.add_enabled(self.pending_scan.is_none(),egui::Button::new("Scan USB bootloaders")).clicked(){self.scan();}
                if self.pending_scan.is_some(){ui.label("Checking mounted USB devices…");}
                else if self.discovery.volumes.is_empty(){ui.label("No matching mounted nice!nano bootloader profile found. Unknown controllers are not accepted automatically.");}
                for (i,v) in self.discovery.volumes.iter().enumerate(){
                    let label=format!("{}  ·  {}\n{}",v.mount.path.display(),v.info.board,v.info.bootloader);
                    if ui.selectable_label(self.volume==Some(i),label).clicked()&&self.volume!=Some(i){self.volume=Some(i);#[cfg(feature="first-flash-beta")] {self.plan=None;self.confirmation.clear();self.physical_confirmed=false;}}
                }
                for w in &self.discovery.warnings{ui.label(RichText::new(w).color(Color32::LIGHT_RED));}
                if let Some(v)=self.volume.and_then(|i|self.discovery.volumes.get(i)){
                    ui.label(format!("USB profile 239A:00B3 · bus {} device {} · {}",v.usb.bus,v.usb.device,if v.mount.writable{"mounted writable (not used)"}else{"mounted read-only"}));
                    if let Some(s)=&v.info.softdevice{ui.label(format!("Reported SoftDevice: {s}"));}
                    ui.collapsing("Controller details for review",|ui|{
                        ui.monospace(format!("ID: {}\\nBootloader: {}\\nModel: {}\\nSoftDevice: {}\\nUSB parent: {}\\nBus/device: {}/{}\\nUSB serial: {}\\nMount ID: {} ({}:{})",v.info.board,v.info.bootloader,v.info.model.as_deref().unwrap_or("not reported"),v.info.softdevice.as_deref().unwrap_or("not reported"),v.usb.parent.display(),v.usb.bus,v.usb.device,v.usb.serial.as_deref().unwrap_or("not reported"),v.mount.id,v.mount.major,v.mount.minor));
                    });
                    ui.label("Matching controller metadata is only a review signal. It does not prove the keyboard model, clone authenticity, or a safe flash map.");
                }
                ui.separator();
                ui.label(RichText::new("3 / Verify the model's firmware").strong().size(18.));
                if let Some(m)=self.models.map(|i|FIRMWARE[i]){
                    ui.label(format!("{} · {} · tested CI artifact {}",m.model,m.file,m.artifact));
                    ui.hyperlink_to("Reviewed build artifacts",format!("https://github.com/WaylonWalker/rmk-config-42block/actions/runs/{}",first_flash::RUN));
                    ui.label(format!("Firmware source {}",&first_flash::SOURCE[..8]));
                }else{ui.label("Select a keyboard model above first.");}
                ui.label("Extract the exact UF2 from the reviewed build ZIP. Enter its absolute local path.");
                let edited=ui.text_edit_singleline(&mut self.path).changed();
                if edited{self.validated=None;self.error=None;#[cfg(feature="first-flash-beta")] self.invalidate_plan();}
                if ui.add_enabled(self.pending_verify.is_none()&&self.models.is_some()&&!self.path.trim().is_empty(),egui::Button::new("Verify local UF2")).clicked(){
                    self.verify(self.models.expect("enabled"),self.path.trim().to_owned());
                }
                if self.pending_verify.is_some(){ui.label("Checking local firmware…");}
                if let Some(v)=&self.validated{
                    ui.label(RichText::new(format!("Verified {} · {} bytes",v.model.file,v.bytes)).color(Color32::LIGHT_GREEN).strong());
                    ui.label(RichText::new(&v.sha256).monospace().small());
                }
                if let Some(e)=&self.error{ui.label(RichText::new(e).color(Color32::LIGHT_RED));}
                ui.separator();
                ui.label(RichText::new(if cfg!(feature="first-flash-beta"){"4 / Review and confirm"}else{"4 / Review (no flash action)"}).strong().size(18.));
                if let (Some(m),Some(v),Some(verified))=(self.models.map(|i|FIRMWARE[i]),self.volume.and_then(|i|self.discovery.volumes.get(i)),self.validated.as_ref()){
                    if m==verified.model{ui.label(format!("{} → {}",m.model,v.mount.path.display()));#[cfg(not(feature="first-flash-beta"))] ui.label("Review ready. Actual transfer intentionally disabled pending physical test.");}
                }else{ui.label("Choose the model, exact controller volume, and verify its firmware.");}
                ui.label("Keep your original working model UF2 before a future flash. Existing RMK stored keymaps/layout may override defaults; no silent storage erase or bond reset.");
                #[cfg(not(feature="first-flash-beta"))] ui.add_enabled(false,egui::Button::new("Flash disabled — preview only"));
                #[cfg(feature="first-flash-beta")] {
                    self.show_transfer(ui);
                    if let Some(model)=self.models.map(|i|FIRMWARE[i]){
                        if self.pending_transfer.is_none(){self.postverify.show(ui,model,&self.backend,available);}
                    }
                }
            });
        #[cfg(feature="first-flash-beta")] if self.open&&!open{self.postverify.cancel();}
        self.open=open;
    }
}
