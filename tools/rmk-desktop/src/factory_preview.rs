//! Test-only standalone factory GUI harness. Do not package or enable in Workbench.
#[path = "factory_ui.rs"]
mod factory_ui;
#[path = "bench.rs"]
#[allow(dead_code)]
mod bench;

use eframe::egui;
use std::path::PathBuf;

struct Preview(factory_ui::FactoryPanel);
impl eframe::App for Preview{
    fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
        egui::CentralPanel::default().show(ctx,|ui|self.0.show(ctx,ui));
    }
}
fn main()->eframe::Result{
    let mut panel=factory_ui::FactoryPanel::default();
    let args=std::env::args().skip(1).collect::<Vec<_>>();
    // Explicit synthetic fixture mode only, never starts a build on launch.
    if args.len()==3&&args[0]=="--fixture"{
        let source=PathBuf::from(&args[1]);let root=PathBuf::from(&args[2]);
        assert!(source.is_absolute()&&root.is_absolute()&&root.is_dir());
        panel=factory_ui::FactoryPanel::for_selected_board("Synthetic selected board");
        panel.draft=factory_ui::Draft::synthetic();
        panel.draft.connector_kind="usb-c".into();panel.draft.connector_x="12000".into();panel.draft.connector_y="-1000".into();panel.draft.connector_yaw="90000".into();panel.draft.connector_confirmed=true;
        panel.recovery_path=root.join("recovery.json").to_string_lossy().into_owned();
        // Default to the embedded seven verified source blobs, no checkout needed.
        panel.source_path.clear();
        panel.output_path=root.join("source").to_string_lossy().into_owned();
        panel.cache_path=root.join("cache").to_string_lossy().into_owned();
        panel.draft_path=root.join("draft.json").to_string_lossy().into_owned();
    }else{assert!(args.is_empty(),"unsupported preview arguments")}
    let options=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1050.0,1000.0]),..Default::default()};
    eframe::run_native("TMK Factory Source Preview",options,Box::new(move|cc|{
        bench::install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_visuals(bench::visuals());
        let mut style=(*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing=egui::vec2(8.,8.);
        style.spacing.button_padding=egui::vec2(10.,5.);
        cc.egui_ctx.set_style(style);
        Ok(Box::new(Preview(panel)))
    }))
}
