//! Display-only guide viewport. Published references are pinned offline SVG
//! derivatives, never interpreted as physical device identity or flash permits.
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use serde::Deserialize;
use crate::portable::{geometry_points, Geometry};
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

// Only the already-approved original42 case projection carries a complete
// CAD-to-firmware registration. Keep product id, exact electrical source
// blob, full RC set and outline identity bound; no other 42-key case inherits it.
const PORTA: &str = include_str!("../assets/portajohn-original42-outline.json");
const PORTA_MATRIX_BLOB: &str = "34f594efdbe2c89f9127a80057c42231f961e431";
#[derive(Deserialize)]
pub(crate) struct PhysicalLayout {
    source_repo: String, source_commit: String, source_path: String,
    pitch_mm: f32, point_count: usize, all_vertices_in_projected_envelope: bool,
    outline: Vec<[f32;2]>, keys: Vec<PhysicalKey>,
}
#[derive(Deserialize)]
struct PhysicalKey { row: usize, col: usize, x: f32, y: f32, r: f32 }
impl PhysicalKey {
    fn rc(&self)->(usize,usize){(self.row,self.col)}
    fn center(&self)->Pos2{Pos2::new(self.x,self.y)}
    fn cap(&self)->Option<[Pos2;4]>{
        // Same final center/yaw convention as Workbench; cap is illustrative.
        geometry_points(Geometry{x:self.x,y:self.y,w:0.86,h:0.86},self.r,(self.x,self.y))
    }
    fn contains(&self,xy:Pos2)->bool{
        let d=xy-self.center();
        let (sin,cos)=self.r.to_radians().sin_cos();
        (d.x*cos+d.y*sin).abs()<=0.43 && (-d.x*sin+d.y*cos).abs()<=0.43
    }
}
impl PhysicalLayout {
    fn parse(raw:&str)->Option<Self>{
        let g:Self=serde_json::from_str(raw).ok()?;
        let mut ids=HashSet::new();
        if g.source_repo!="ticklemykeys/keyboards" || g.source_commit!="c00e6937aab08d5c6f04c1ed39103ff17c7a12b0"
            || g.source_path!="cad/v22/dec26-joined-family-full-source-ci/case_outer.py"
            || g.pitch_mm!=19. || g.point_count!=104 || g.outline.len()!=104 || !g.all_vertices_in_projected_envelope
            || g.outline.iter().flatten().any(|n|!n.is_finite()||n.abs()>=100.)
            || g.keys.len()!=42 || g.keys.iter().any(|k|k.row>=4||k.col>=12||!ids.insert(k.rc())||k.cap().is_none())
        {return None}
        Some(g)
    }
    fn cells_match(&self,cells:&[(usize,usize)])->bool{
        let unique:HashSet<_>=cells.iter().copied().collect();
        cells.len()==self.keys.len() && unique.len()==cells.len() && self.keys.iter().all(|k|unique.contains(&k.rc()))
    }
    fn bounds(&self)->Rect{
        let mut bounds=Rect::NOTHING;
        for [x,y] in &self.outline{bounds.extend_with(Pos2::new(*x,*y));}
        for k in &self.keys{if let Some(cap)=k.cap(){for xy in cap{bounds.extend_with(xy);}}}
        bounds
    }
}
pub(crate) fn physical_layout(model:&str,matrix_id:&str,source_blob:&str,cells:&[(usize,usize)])->Option<&'static PhysicalLayout>{
    static GEOMETRY:OnceLock<Option<PhysicalLayout>>=OnceLock::new();
    if model!="portajohn" || matrix_id!="42-key" || source_blob!=PORTA_MATRIX_BLOB {return None}
    let g=GEOMETRY.get_or_init(||PhysicalLayout::parse(PORTA)).as_ref()?;
    g.cells_match(cells).then_some(g)
}
// Mirror the whole registered geometry, not the electrical identifiers.
// The rear edge remains up on both views.
fn screen_map(xy:Pos2,bounds:Rect,view:Rect,underside:bool)->Pos2{
    let f=Vec2::new((xy.x-bounds.left())/bounds.width(),(xy.y-bounds.top())/bounds.height());
    Pos2::new(view.left()+(if underside{1.-f.x}else{f.x})*view.width(),view.top()+f.y*view.height())
}
fn inverse_map(xy:Pos2,bounds:Rect,view:Rect,underside:bool)->Pos2{
    let f=Vec2::new((xy.x-view.left())/view.width(),(xy.y-view.top())/view.height());
    Pos2::new(bounds.left()+(if underside{1.-f.x}else{f.x})*bounds.width(),bounds.top()+f.y*bounds.height())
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
    fn frame(&mut self,ui:&mut egui::Ui,logical:Vec2)->(egui::Painter,Rect,egui::Response) {
        let size=ui.available_size().max(Vec2::new(1.,1.));
        let (rect,response)=ui.allocate_exact_size(size,Sense::click_and_drag());
        let painter=ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect,8.,bench::plate_color());
        painter.rect_stroke(rect,8.,Stroke::new(1.0_f32,bench::etch_color()),egui::StrokeKind::Inside);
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
        (painter,Rect::from_center_size(inner.center()+self.pan,image_size),response)
    }
    pub(crate) fn reference(&mut self,ui:&mut egui::Ui,reference:Reference) {
        ui.label(reference.caption());
        self.controls(ui);
        if !self.textures.contains_key(&reference) {
            let Ok(decoded)=image::load_from_memory_with_format(reference.png(),image::ImageFormat::Png) else {
                ui.colored_label(bench::error(),"Reference unavailable. No substitute geometry.");
                return;
            };
            let rgba=decoded.into_rgba8();
            let color=egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize,rgba.height() as usize],rgba.as_raw());
            self.textures.insert(reference,ui.ctx().load_texture(reference.caption(),color,egui::TextureOptions::LINEAR));
        }
        let (id,size)={let t=&self.textures[&reference];(t.id(),t.size_vec2())};
        let (p,r,_)=self.frame(ui,size);
        p.image(id,r,Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.)),Color32::WHITE);
    }
    pub(crate) fn physical(&mut self,ui:&mut egui::Ui,layout:&PhysicalLayout,underside:bool,row_net:bool,
        highlighted:impl Fn(usize,usize)->bool,selected:Option<(usize,usize)>)->Option<(usize,usize)> {
        ui.label("CAD reference · PortaJohn original42");
        ui.small("Registered centers / yaw · illustrative faces · highlighted net is a connection sketch, not a cable route.");
        self.controls(ui);
        let bounds=layout.bounds().expand(0.24);
        let logical=bounds.size();
        let (p,r,response)=self.frame(ui,logical);
        let map=|xy|screen_map(xy,bounds,r,underside);
        let scale=r.width()/bounds.width();
        p.add(egui::Shape::closed_line(layout.outline.iter().map(|[x,y]|map(Pos2::new(*x,*y))).collect(),Stroke::new(1.6_f32,bench::key_edge())));
        let mut nets:Vec<_>=layout.keys.iter().filter(|key|highlighted(key.row,key.col)).collect();
        nets.sort_by_key(|key|if row_net{key.col}else{key.row});
        // Dashed links connect only members of this net, not routing or solder sites.
        for pair in nets.windows(2){
            let a=map(pair[0].center());let b=map(pair[1].center());
            let n=((b-a).length()/8.).ceil().max(1.).min(400.)as usize;
            for i in (0..n).step_by(2) {
                let s=i as f32/n as f32;let e=(i+1)as f32/n as f32;
                p.line_segment([a+(b-a)*s,a+(b-a)*e],Stroke::new(1.5_f32,bench::accent()));
            }
        }
        for k in &layout.keys {
            let Some(cap)=k.cap()else{continue};
            let corners=cap.map(map);
            let active=highlighted(k.row,k.col);
            let chosen=selected==Some(k.rc());
            // Mirror preserves identity but reverses winding.
            let corners=if underside{[corners[0],corners[3],corners[2],corners[1]]}else{corners};
            let points=bench::rounded_key_quad(corners,(scale*0.11).clamp(1.,6.));
            p.add(egui::Shape::convex_polygon(points,if active{bench::accent_fill()}else{bench::key()},
                Stroke::new(if chosen{2.6_f32}else if active{1.8_f32}else{1.0_f32},if chosen||active{bench::accent()}else{bench::key_edge()})));
            let center=map(k.center());
            p.text(center,Align2::CENTER_CENTER,format!("{}:{}",k.row,k.col),bench::mono((scale*0.22).clamp(6.,16.)),if active||chosen{bench::ink()}else{bench::dim()});
        }
        if response.clicked() && let Some(pos)=response.interact_pointer_pos(){
            let xy=inverse_map(pos,bounds,r,underside);
            return layout.keys.iter().find(|key|key.contains(xy)).map(PhysicalKey::rc);
        }
        None
    }
    pub(crate) fn matrix(&mut self,ui:&mut egui::Ui,rows:usize,cols:usize,underside:bool,
        occupied:impl Fn(usize,usize)->bool,highlighted:impl Fn(usize,usize)->bool) {
        ui.label("Electrical matrix · populated cells only · not physical CAD");
        self.controls(ui);
        let logical=Vec2::new((cols+1) as f32*54.,(rows+1) as f32*56.);
        let (p,r,_)=self.frame(ui,logical);
        let dx=r.width()/(cols+1)as f32;
        let dy=r.height()/(rows+1)as f32;
        let font=bench::mono(dx.min(dy).mul_add(0.28,0.).clamp(8.,24.));
        for i in 0..cols {
            let c=if underside{cols-1-i}else{i};
            let x=r.left()+(i as f32+1.5)*dx;
            p.text(Pos2::new(x,r.top()+dy/2.),Align2::CENTER_CENTER,format!("C{c}"),font.clone(),bench::dim());
        }
        for row in 0..rows {
            let y=r.top()+(row as f32+1.5)*dy;
            p.text(Pos2::new(r.left()+dx/2.,y),Align2::CENTER_CENTER,format!("R{row}"),font.clone(),bench::dim());
            for i in 0..cols {
                let c=if underside{cols-1-i}else{i};
                if !occupied(row,c){continue;}
                let x=r.left()+(i as f32+1.5)*dx;
                let key=Rect::from_center_size(Pos2::new(x,y),Vec2::new(dx*0.80,dy*0.77));
                let active=highlighted(row,c);
                p.rect_filled(key,5.,if active{bench::accent_fill()}else{bench::key()});
                p.rect_stroke(key,5.,Stroke::new(if active{2.0_f32}else{1.0_f32},if active{bench::accent()}else{bench::key_edge()}),egui::StrokeKind::Inside);
                p.circle_filled(key.center(),(dx.min(dy)*0.095).max(1.),if active{bench::accent()}else{bench::dim()});
            }
        }
    }
    pub(crate) fn hold(&mut self,ui:&mut egui::Ui,title:&str,reason:&str) {
        let (r,_)=ui.allocate_exact_size(ui.available_size().max(Vec2::new(1.,1.)),Sense::hover());
        let p=ui.painter().with_clip_rect(r);
        p.rect_filled(r,8.,bench::plate_color());
        p.rect_stroke(r,8.,Stroke::new(1.0_f32,bench::etch_color()),egui::StrokeKind::Inside);
        let text_width=(r.width()-40.).max(1.);
        let title_galley=p.layout(title.to_owned(),bench::display(23.),bench::accent(),text_width);
        let reason_galley=p.layout(reason.to_owned(),egui::FontId::proportional(15.),bench::dim(),text_width);
        let title_height=title_galley.size().y;
        let top=r.center().y-(title_height+reason_galley.size().y+12.)*0.5;
        p.galley(Pos2::new(r.center().x-title_galley.size().x*0.5,top),title_galley,bench::accent());
        p.galley(Pos2::new(r.center().x-reason_galley.size().x*0.5,top+title_height+12.),reason_galley,bench::dim());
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
    #[test] fn physical_registration_and_mirror_are_exact(){
        let g=PhysicalLayout::parse(PORTA).unwrap();
        let layout:crate::portable::Layout=serde_json::from_str(include_str!("../tests/fixtures/42-source-layout.json")).unwrap();
        let keys=&layout.variants[0].keys;
        let cells:Vec<_>=keys.iter().map(|k|(k.row,k.col)).collect();
        assert!(physical_layout("portajohn","42-key",PORTA_MATRIX_BLOB,&cells).is_some());
        assert!(physical_layout("shortblock","42-key",PORTA_MATRIX_BLOB,&cells).is_none());
        assert!(physical_layout("tmk-sam","42-key",PORTA_MATRIX_BLOB,&cells).is_none());
        assert!(physical_layout("wyatt-macro15","42-key",PORTA_MATRIX_BLOB,&cells).is_none());
        assert!(physical_layout("portajohn","42-key","wrong",&cells).is_none());
        let mut duplicate=cells.clone();duplicate[0]=duplicate[1];
        assert!(physical_layout("portajohn","42-key",PORTA_MATRIX_BLOB,&duplicate).is_none());
        let bounds=g.bounds();let view=Rect::from_min_size(Pos2::new(11.,17.),Vec2::new(1000.,500.));
        for key in &g.keys{
            let authored=keys.iter().find(|k|(k.row,k.col)==key.rc()).unwrap();
            assert!((authored.rect.x-key.x).abs()<1e-6 && (authored.rect.y-key.y).abs()<1e-6 && authored.r==key.r);
            let cap=key.cap().unwrap();
            let center=cap.iter().fold(Vec2::ZERO,|a,p|a+p.to_vec2())/4.;
            assert!((center-key.center().to_vec2()).length()<1e-5);
            assert!(key.contains(key.center()));
            for xy in cap.into_iter().chain(std::iter::once(key.center())){
                let top=screen_map(xy,bounds,view,false);let bottom=screen_map(xy,bounds,view,true);
                assert!((top.x+bottom.x-view.left()-view.right()).abs()<0.001);
                assert_eq!(top.y,bottom.y);
                assert!((inverse_map(bottom,bounds,view,true)-xy).length()<1e-5);
            }
        }
        assert_eq!(g.keys.iter().filter(|k|k.row==3).map(|k|k.r as i32).collect::<Vec<_>>(),vec![-2,6,14,-14,-6,2]);
    }
    #[test] fn zoom_is_bounded_and_fit_resets() {
        let mut view=Viewport::default();
        view.change_zoom(100.);assert_eq!(view.zoom(),8.);
        view.pan=Vec2::new(5.,10.);view.fit();
        assert_eq!(view.zoom(),1.);assert_eq!(view.pan,Vec2::ZERO);
    }
}
