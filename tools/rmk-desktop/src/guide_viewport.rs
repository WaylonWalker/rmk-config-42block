//! Display-only guide viewport. Published references are pinned offline SVG
//! derivatives, never interpreted as physical device identity or flash permits.
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::HashMap;
use crate::bench;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum Reference {
    Matrix42, Macro15, PowerReset, PortaOuter,
}
impl Reference {
    pub(crate) fn matrix(id: &str) -> Option<Self> {
        match id { "42-key" => Some(Self::Matrix42), "wyatt-macro15" => Some(Self::Macro15), _ => None }
    }
    pub(crate) fn mechanical(model: &str) -> Option<Self> {
        (model == "portajohn").then_some(Self::PortaOuter)
    }
    pub(crate) fn caption(self) -> &'static str {
        match self {
            Self::Matrix42 => "Reviewed electrical schematic · 42-key · not physical CAD",
            Self::Macro15 => "Reviewed electrical schematic · Wyatt Macro15 · not physical CAD",
            Self::PowerReset => "Reviewed concept only · actual controller / pack / pads unverified",
            Self::PortaOuter => "Source CAD outer envelope · original42 · not assembly or actual hardware",
        }
    }
    fn png(self) -> &'static [u8] {
        match self {
            Self::Matrix42 => include_bytes!("../assets/assembly-guide/42-key.png"),
            Self::Macro15 => include_bytes!("../assets/assembly-guide/wyatt-macro15.png"),
            Self::PowerReset => include_bytes!("../assets/assembly-guide/power-reset-reference.png"),
            Self::PortaOuter => include_bytes!("../assets/assembly-guide/portajohn-outer-envelope.png"),
        }
    }
}

#[derive(Default)]
pub(crate) struct Viewport {
    zoom: f32,
    pan: Vec2,
    textures: HashMap<Reference, egui::TextureHandle>,
}
impl Viewport {
    pub(crate) fn fit(&mut self) { self.zoom=1.; self.pan=Vec2::ZERO; }
    pub(crate) fn zoom(&self)->f32 { if self.zoom.is_finite() && self.zoom>=1. {self.zoom} else {1.} }
    fn change_zoom(&mut self, factor:f32) {
        self.zoom=(self.zoom()*factor).clamp(1.,8.);
        if self.zoom==1. {self.pan=Vec2::ZERO;}
    }
    pub(crate) fn controls(&mut self, ui:&mut egui::Ui) {
        ui.horizontal(|ui|{
            if ui.button("−").clicked(){self.change_zoom(1./1.25);}
            ui.label(format!("{:0.0}%",self.zoom()*100.));
            if ui.button("+").clicked(){self.change_zoom(1.25);}
            if ui.button("Fit").clicked(){self.fit();}
            ui.small("Drag to pan · scroll to zoom");
        });
    }
    fn frame(&mut self,ui:&mut egui::Ui,logical:Vec2)->(egui::Painter,Rect) {
        let size=ui.available_size().max(Vec2::new(1.,1.));
        let (rect,response)=ui.allocate_exact_size(size,Sense::drag());
        let painter=ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect,8.,bench::PLATE);
        painter.rect_stroke(rect,8.,Stroke::new(1.0_f32,bench::ETCH),egui::StrokeKind::Inside);
        if response.hovered() {
            let scroll=ui.input(|i|i.smooth_scroll_delta.y);
            if scroll.is_finite() && scroll.abs()>0.01 {self.change_zoom((scroll*0.0025).exp().clamp(0.5,2.));}
        }
        if response.dragged() {self.pan+=ui.input(|i|i.pointer.delta());}
        let inner=rect.shrink(12.);
        let scale=(inner.width()/logical.x).min(inner.height()/logical.y).max(0.001)*self.zoom();
        let image_size=logical*scale;
        // Pan only where the fitted content actually exceeds the viewport.
        let limit=(image_size-inner.size()).max(Vec2::ZERO)*0.5;
        self.pan.x=self.pan.x.clamp(-limit.x,limit.x);
        self.pan.y=self.pan.y.clamp(-limit.y,limit.y);
        (painter,Rect::from_center_size(inner.center()+self.pan,image_size))
    }
    pub(crate) fn reference(&mut self,ui:&mut egui::Ui,reference:Reference) {
        ui.label(reference.caption());
        self.controls(ui);
        if !self.textures.contains_key(&reference) {
            let Ok(decoded)=image::load_from_memory_with_format(reference.png(),image::ImageFormat::Png) else {
                ui.colored_label(bench::ERR,"Reference unavailable. No substitute geometry.");
                return;
            };
            let rgba=decoded.into_rgba8();
            let color=egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize,rgba.height() as usize],rgba.as_raw());
            self.textures.insert(reference,ui.ctx().load_texture(reference.caption(),color,egui::TextureOptions::LINEAR));
        }
        let (id,size)={let t=&self.textures[&reference];(t.id(),t.size_vec2())};
        let (p,r)=self.frame(ui,size);
        p.image(id,r,Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),Color32::WHITE);
    }
    pub(crate) fn matrix(&mut self,ui:&mut egui::Ui,rows:usize,cols:usize,underside:bool,
        occupied:impl Fn(usize,usize)->bool,highlighted:impl Fn(usize,usize)->bool) {
        ui.label("Electrical matrix · populated cells only · not physical CAD");
        self.controls(ui);
        let logical=Vec2::new((cols+1) as f32*54.,(rows+1) as f32*56.);
        let (p,r)=self.frame(ui,logical);
        let dx=r.width()/(cols+1)as f32;
        let dy=r.height()/(rows+1)as f32;
        let font=bench::mono(dx.min(dy).mul_add(0.28,0.).clamp(8.,24.));
        for i in 0..cols {
            let c=if underside{cols-1-i}else{i};
            let x=r.left()+(i as f32+1.5)*dx;
            p.text(Pos2::new(x,r.top()+dy/2.),Align2::CENTER_CENTER,format!("C{c}"),font.clone(),bench::DIM);
        }
        for row in 0..rows {
            let y=r.top()+(row as f32+1.5)*dy;
            p.text(Pos2::new(r.left()+dx/2.,y),Align2::CENTER_CENTER,format!("R{row}"),font.clone(),bench::DIM);
            for i in 0..cols {
                let c=if underside{cols-1-i}else{i};
                if !occupied(row,c){continue;}
                let x=r.left()+(i as f32+1.5)*dx;
                let key=Rect::from_center_size(Pos2::new(x,y),Vec2::new(dx*0.80,dy*0.77));
                let active=highlighted(row,c);
                p.rect_filled(key,5.,if active{bench::LIME_DEEP}else{bench::KEY});
                p.rect_stroke(key,5.,Stroke::new(if active{2.0_f32}else{1.0_f32},if active{bench::LIME}else{bench::KEY_EDGE}),egui::StrokeKind::Inside);
                p.circle_filled(key.center(),(dx.min(dy)*0.095).max(1.),if active{bench::LIME}else{bench::DIM});
            }
        }
    }
    pub(crate) fn hold(&mut self,ui:&mut egui::Ui,title:&str,reason:&str) {
        let (r,_)=ui.allocate_exact_size(ui.available_size().max(Vec2::new(1.,1.)),Sense::hover());
        let p=ui.painter().with_clip_rect(r);
        p.rect_filled(r,8.,bench::PLATE);
        p.rect_stroke(r,8.,Stroke::new(1.0_f32,bench::ETCH),egui::StrokeKind::Inside);
        let text_width=(r.width()-40.).max(1.);
        let title_galley=p.layout(title.to_owned(),bench::display(23.),bench::LIME,text_width);
        let reason_galley=p.layout(reason.to_owned(),egui::FontId::proportional(15.),bench::DIM,text_width);
        let title_height=title_galley.size().y;
        let top=r.center().y-(title_height+reason_galley.size().y+12.)*0.5;
        p.galley(Pos2::new(r.center().x-title_galley.size().x*0.5,top),title_galley,bench::LIME);
        p.galley(Pos2::new(r.center().x-reason_galley.size().x*0.5,top+title_height+12.),reason_galley,bench::DIM);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn only_pinned_reference_models() {
        assert!(Reference::matrix("tmk-sam-rev1").is_none());
        assert!(Reference::mechanical("shortblock").is_none());
        assert!(Reference::mechanical("tmk-sam").is_none());
        assert_eq!(Reference::mechanical("portajohn"),Some(Reference::PortaOuter));
    }
    #[test] fn all_embedded_pngs_decode() {
        for id in [Reference::Matrix42,Reference::Macro15,Reference::PowerReset,Reference::PortaOuter] {
            let data=image::load_from_memory_with_format(id.png(),image::ImageFormat::Png).unwrap();
            assert_eq!(data.width(),1440);
            assert!(data.height()>100);
        }
    }
    #[test] fn zoom_is_bounded_and_fit_resets() {
        let mut view=Viewport::default();
        view.change_zoom(100.);assert_eq!(view.zoom(),8.);
        view.pan=Vec2::new(5.,10.);view.fit();
        assert_eq!(view.zoom(),1.);assert_eq!(view.pan,Vec2::ZERO);
    }
}
