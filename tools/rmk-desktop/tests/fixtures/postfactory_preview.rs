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
        panel.draft.model_name="Synthetic six GPIO switches".into();panel.draft.part="SYNTHETIC-DIRECT".into();
        panel.draft.direct_mode=true;panel.draft.row_pins.clear();panel.draft.col_pins.clear();panel.draft.row2col=None;
        panel.draft.direct_grid="P1_06 - P1_11\nP1_13 P1_15 -\n- P0_02 P0_29".into();
        panel.draft.direct_low_active=Some(true);panel.draft.wiring_confirmed=false;panel.draft.positions.clear();
        panel.draft.unlock="0,0 2,2".into();panel.draft.layers="A B C D E F".into();panel.draft.layer_capacity=Some(2);
        // Use the exact managed defaults. No manual paths or checkout.
        panel.source_path.clear();
    }else{assert!(args.is_empty(),"unsupported preview arguments")}
    let options=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1050.0,1250.0]),..Default::default()};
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
