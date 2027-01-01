//! Optional standalone local source builder. No backend, owner, status/watch,
//! firmware transfer, actual hardware read, or automatic compilation.
#[path = "../factory_ui.rs"]
mod factory_ui;
#[path = "../bench.rs"]
#[allow(dead_code)]
mod bench;
use eframe::egui;
use std::path::PathBuf;

struct FactoryTool(factory_ui::FactoryPanel);
impl eframe::App for FactoryTool{
    fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
        egui::CentralPanel::default().show(ctx,|ui|self.0.show(ctx,ui));
    }
}
fn main()->eframe::Result{
    let args=std::env::args_os().skip(1).collect::<Vec<_>>();
    let mut panel=factory_ui::FactoryPanel::default();
    match args.as_slice(){
        []=>{},
        [flag,recipe] if flag=="--recipe"=>{
            let p=PathBuf::from(recipe);
            if !p.is_absolute()||p.components().any(|x|matches!(x,std::path::Component::ParentDir))||p.to_str().is_none(){
                eprintln!("Choose a local absolute recovery path without parent-directory segments.");
                std::process::exit(2)
            }
            // Select a path only. No read, validation or build starts until
            // the user clicks Open recovery recipe in the existing panel.
            panel.recovery_path=p.to_string_lossy().into_owned();
        },
        _=>{eprintln!("Usage: tmk-factory-tool [--recipe ABSOLUTE_LOCAL_FILE]");std::process::exit(2)}
    }
    let options=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1050.0,1000.0]),..Default::default()};
    eframe::run_native("TMK Factory · Local source",options,Box::new(move|cc|{
        bench::install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(bench::visuals());
        let mut style=(*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing=egui::vec2(8.,8.);
        style.spacing.button_padding=egui::vec2(10.,5.);
        cc.egui_ctx.set_style(style);
        Ok(Box::new(FactoryTool(panel)))
    }))
}
