//! Read-only native review prototype. There is no production flash button
//! or mounted-volume copy path. Do not infer keyboard model from controller.
use crate::first_flash::{self,Discovery,Validated,FIRMWARE};
use eframe::egui::{self,Color32,RichText};
use std::path::Path;

#[derive(Default)]
pub struct Dialog{
    open:bool,models:Option<usize>,discovery:Discovery,volume:Option<usize>,
    path:String,validated:Option<Validated>,error:Option<String>,
}
impl Dialog{
    pub fn open(&mut self){self.open=true;self.scan();}
    fn scan(&mut self){
        self.volume=None;
        match first_flash::discover(){
            Ok(d)=>{self.discovery=d;self.error=None},
            Err(e)=>{self.discovery=Discovery::default();self.error=Some(e)}
        }
    }
    pub fn show(&mut self,ctx:&egui::Context){
        if !self.open{return}
        let mut open=self.open;
        egui::Window::new("First firmware / Preview only")
            .open(&mut open).default_width(640.).resizable(true).vscroll(true)
            .show(ctx,|ui|{
                ui.heading("Set up a new keyboard");
                ui.label("Read-only preview. No firmware will be written in this version.");
                ui.separator();
                ui.label(RichText::new("1 / Choose your keyboard model").strong().size(18.));
                ui.label("The controller cannot tell the keyboard’s layout. Select the physical model you own.");
                for (i,m) in FIRMWARE.iter().enumerate(){
                    let label=format!("{}  ·  {} keys/positions  ·  {}×{} matrix",m.model,m.positions,m.rows,m.cols);
                    if ui.selectable_label(self.models==Some(i),label).clicked()&&self.models!=Some(i){self.models=Some(i);self.validated=None;self.error=None;}
                }
                ui.separator();
                ui.label(RichText::new("2 / Connect the controller in bootloader mode").strong().size(18.));
                ui.label("Double-tap the physical reset button; mount the UF2 drive using your operating system.");
                if ui.button("Scan USB bootloaders").clicked(){self.scan();}
                if self.discovery.volumes.is_empty(){ui.label("No matching mounted nice!nano bootloader profile found. Unknown controllers are not accepted automatically.");}
                for (i,v) in self.discovery.volumes.iter().enumerate(){
                    let label=format!("{}  ·  {}\n{}",v.mount.path.display(),v.info.board,v.info.bootloader);
                    if ui.selectable_label(self.volume==Some(i),label).clicked(){self.volume=Some(i);}
                }
                for w in &self.discovery.warnings{ui.label(RichText::new(w).color(Color32::LIGHT_RED));}
                if let Some(v)=self.volume.and_then(|i|self.discovery.volumes.get(i)){
                    ui.label(format!("USB profile 239A:00B3 · {}",if v.mount.writable{"mounted writable (not used)"}else{"mounted read-only"}));
                    if let Some(s)=&v.info.softdevice{ui.label(format!("Reported SoftDevice: {s}"));}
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
                if edited{self.validated=None;self.error=None;}
                if ui.add_enabled(self.models.is_some()&&!self.path.trim().is_empty(),egui::Button::new("Verify local UF2")).clicked(){
                    self.validated=None;self.error=None;
                    match first_flash::validate_file(Path::new(self.path.trim()),FIRMWARE[self.models.expect("enabled")]){
                        Ok(v)=>self.validated=Some(v),Err(e)=>self.error=Some(e),
                    }
                }
                if let Some(v)=&self.validated{
                    ui.label(RichText::new(format!("Verified {} · {} bytes",v.model.file,v.bytes)).color(Color32::LIGHT_GREEN).strong());
                    ui.label(RichText::new(&v.sha256).monospace().small());
                }
                if let Some(e)=&self.error{ui.label(RichText::new(e).color(Color32::LIGHT_RED));}
                ui.separator();
                ui.label(RichText::new("4 / Review (no flash action)").strong().size(18.));
                if let (Some(m),Some(v),Some(verified))=(self.models.map(|i|FIRMWARE[i]),self.volume.and_then(|i|self.discovery.volumes.get(i)),self.validated.as_ref()){
                    if m==verified.model{ui.label(format!("{} → {}",m.model,v.mount.path.display()));ui.label("Review ready. Actual transfer intentionally disabled pending physical test.");}
                }else{ui.label("Choose the model, exact controller volume, and verify its firmware.");}
                ui.label("Keep your original working model UF2 before a future flash. Existing RMK stored keymaps/layout may override defaults; no silent storage erase or bond reset.");
                ui.add_enabled(false,egui::Button::new("Flash disabled — preview only"));
            });
        self.open=open;
    }
}
