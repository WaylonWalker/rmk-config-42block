//! Native setup presentation only. Animation is decorative and never
//! determines discovery, trust, ownership, permission or connection state.
use eframe::egui::{self,Color32,FontId,Pos2,Rect,RichText,Shape,Stroke,Vec2};
use crate::bench;
use std::time::Duration;
fn warm()->Color32{bench::warning()}
fn warm_bg()->Color32{bench::raised()}
fn outline()->Color32{bench::key_edge()}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Kind{Usb,Bluetooth}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Signal{Waiting,Scanning,Checking,Detected,Ready,Busy,Recovery,Unknown,Reading,Live,Offline}
impl Signal{
    pub fn label(self)->&'static str{match self{
        Self::Waiting=>"Waiting for a keyboard",Self::Scanning=>"Looking for keyboards",Self::Checking=>"Checking availability",
        Self::Detected=>"Detected · not opened",Self::Ready=>"Ready to open",
        Self::Busy=>"Connection in use",Self::Recovery=>"Connection needs attention",
        Self::Unknown=>"Availability unknown",Self::Reading=>"Reading keyboard",
        Self::Live=>"Live management connection",Self::Offline=>"Keyboard offline",
    }}
    fn color(self)->Color32{match self{Self::Ready|Self::Live=>bench::accent(),Self::Busy|Self::Recovery|Self::Unknown=>warm(),
        Self::Detected|Self::Reading|Self::Scanning|Self::Checking=>bench::cyan(),_=>bench::dim()}}
    fn inserted(self)->bool{matches!(self,Self::Detected|Self::Checking|Self::Ready|Self::Busy|Self::Recovery|Self::Unknown|Self::Reading|Self::Live)}
}
#[derive(Clone,Copy)]
struct Transition{signal:Signal,from:f32,at:f64}
const MOTION_TIME:f64=1.05;
fn ease(t:f32)->f32{t*t*(3.-2.*t)}
fn target(s:Signal)->f32{if s.inserted(){1.}else{0.}}
/// The waiting illustration approaches a port without showing an inserted
/// connection. The actual detected/read/live distinction is always text.
fn sample(t:Transition,now:f64,motion:bool)->(f32,bool){
    let elapsed=(now-t.at).max(0.);
    if !motion||elapsed>=MOTION_TIME{return (target(t.signal),false)}
    let phase=(elapsed/MOTION_TIME)as f32;
    let progress=if !t.signal.inserted()&&t.from==0.{0.52*(std::f32::consts::PI*phase).sin()}else{
        t.from+(target(t.signal)-t.from)*ease(phase)
    };
    (progress.clamp(0.,1.),true)
}
fn reduced(ui:&egui::Ui)->bool{
    let setting=ui.ctx().data(|d|d.get_temp::<bool>(egui::Id::new("setup-reduced-motion"))).unwrap_or(false);
    setting||std::env::var("TMK_REDUCE_MOTION").ok().as_deref()==Some("1")||ui.ctx().style().animation_time<=0.
}
pub fn motion_toggle(ui:&mut egui::Ui){
    let forced=std::env::var("TMK_REDUCE_MOTION").ok().as_deref()==Some("1")||ui.ctx().style().animation_time<=0.;
    let id=egui::Id::new("setup-reduced-motion");
    let mut value=forced||ui.ctx().data(|d|d.get_temp::<bool>(id)).unwrap_or(false);
    if ui.add_enabled(!forced,egui::Checkbox::new(&mut value,"Reduce motion")).on_hover_text("Pause setup illustrations. Connection detection continues.").changed(){
        ui.ctx().data_mut(|d|d.insert_temp(id,value));
    }
}
pub fn frame()->egui::Frame{egui::Frame::new().fill(bench::plate_color()).stroke(Stroke::new(1.,bench::etch_soft())).corner_radius(12).inner_margin(16)}
fn label_status(ui:&mut egui::Ui,signal:Signal){
    ui.horizontal(|ui|{
        let (r,_)=ui.allocate_exact_size(Vec2::splat(9.),egui::Sense::hover());
        ui.painter().circle_filled(r.center(),3.5,signal.color());
        ui.label(RichText::new(signal.label()).font(bench::mono_bold(11.)).color(signal.color()));
    });
}
pub fn heading(ui:&mut egui::Ui,title:&str,sub:&str){
    ui.horizontal_wrapped(|ui|{ui.label(RichText::new(title).font(bench::display(30.)).color(bench::ink()));ui.add_space(6.);motion_toggle(ui);});
    if !sub.is_empty(){ui.label(RichText::new(sub).size(14.).color(bench::dim()));}
    ui.add_space(12.);
}
pub fn illustration(ui:&mut egui::Ui,kind:Kind,signal:Signal,id:&str,height:f32){
    let width=ui.available_width().max(1.);
    let (rect,_)=ui.allocate_exact_size(Vec2::new(width,height),egui::Sense::hover());
    let visible=ui.is_rect_visible(rect);
    let now=ui.ctx().input(|i|i.time);
    let motion=visible&&!reduced(ui)&&ui.ctx().input(|i|i.focused);
    let state_id=ui.id().with(("guided-illustration",id));
    let t=ui.ctx().data_mut(|d|{
        let mut t=d.get_temp::<Transition>(state_id).unwrap_or(Transition{signal,from:0.,at:now});
        if t.signal!=signal{
            let (from,_)=sample(t,now,motion);
            t=Transition{signal,from,at:now};
        }
        if !motion{t.at=now-MOTION_TIME;t.from=target(signal);}
        d.insert_temp(state_id,t);t
    });
    let (progress,animate)=sample(t,now,motion);
    if animate{ui.ctx().request_repaint_after(Duration::from_millis(33));}
    if !visible{return}
    let p=ui.painter_at(rect);
    p.rect_filled(rect,10.,bench::case());
    p.rect_stroke(rect,10.,Stroke::new(1.,bench::etch_soft()),egui::StrokeKind::Inside);
    // A restrained baseline of registration dots, not a schematic or board.
    let dot=bench::key();
    let mut y=rect.top()+16.;
    while y<rect.bottom()-12.{let mut x=rect.left()+16.;while x<rect.right()-10.{p.circle_filled(Pos2::new(x,y),0.8,dot);x+=24.;}y+=24.;}
    let scale=((rect.width()-28.)/280.).min((rect.height()-20.)/126.).clamp(0.15,1.55);
    let center=rect.center();
    let pt=|x:f32,y:f32|center+Vec2::new(x*scale,y*scale);
    let boxr=|x:f32,y:f32,w:f32,h:f32|Rect::from_center_size(pt(x,y),Vec2::new(w*scale,h*scale));
    let edge=Stroke::new((1.45*scale).max(1.),outline());
    let accent=Stroke::new((2.*scale).max(1.2),signal.color());
    match kind{
        Kind::Usb=>{
            // Generic USB-C connector and port only. No CAD geometry or
            // implication the physical board has this exact port position.
            let port=boxr(82.,0.,93.,82.);
            p.rect_filled(port,12.*scale,bench::raised());p.rect_stroke(port,12.*scale,edge,egui::StrokeKind::Inside);
            let slot=boxr(39.,0.,13.,28.);
            p.rect_filled(slot,6.*scale,bench::case());p.rect_stroke(slot,6.*scale,edge,egui::StrokeKind::Inside);
            p.line_segment([pt(39.,-7.),pt(39.,7.)],Stroke::new(2.*scale,outline()));
            for i in 0..3 {p.line_segment([pt(68.+i as f32*13.,-23.),pt(68.+i as f32*13.,23.)],Stroke::new(1.*scale,bench::etch_color()));}
            let tip=26.-(1.-progress)*44.;let body=boxr(tip-31.,0.,46.,36.);
            let metal=boxr(tip-2.,0.,14.,22.);
            let cable=vec![pt(-132.,37.),pt(-117.,37.),pt(-105.,32.),pt(-100.,22.),pt(-100.,9.),pt(tip-56.,0.)];
            p.add(Shape::line(cable.clone(),Stroke::new(11.*scale,bench::case())));
            p.add(Shape::line(cable,Stroke::new(7.*scale,outline())));
            p.rect_filled(metal,6.*scale,bench::dim());p.rect_stroke(metal,6.*scale,edge,egui::StrokeKind::Inside);
            p.rect_filled(body,8.*scale,bench::raised());p.rect_stroke(body,8.*scale,accent,egui::StrokeKind::Inside);
            for i in 0..3{p.line_segment([pt(tip-44.+i as f32*5.,-10.),pt(tip-44.+i as f32*5.,10.)],Stroke::new(1.*scale,bench::etch_color()));}
            if signal.inserted(){p.circle_filled(pt(111.,-26.),3.2*scale,signal.color());}
            else{p.line_segment([pt(tip+13.,0.),pt(29.,0.)],Stroke::new(1.2*scale,bench::dim()));}
        }
        Kind::Bluetooth=>{
            let left=boxr(-91.,0.,63.,82.);let right=boxr(91.,0.,63.,82.);
            for r in [left,right]{p.rect_filled(r,12.*scale,bench::raised());p.rect_stroke(r,12.*scale,edge,egui::StrokeKind::Inside);}
            p.rect_filled(boxr(-91.,-5.,44.,45.),7.*scale,bench::case());
            p.rect_stroke(boxr(91.,0.,41.,30.),5.*scale,edge,egui::StrokeKind::Inside);
            p.line_segment([pt(72.,13.),pt(110.,13.)],Stroke::new(1.1*scale,outline()));
            p.circle_filled(pt(-91.,27.),3.*scale,bench::dim());
            let bluetooth=vec![pt(-12.,-12.),pt(13.,12.),pt(0.,25.),pt(0.,-25.),pt(13.,-12.),pt(-12.,12.)];
            p.circle_filled(pt(0.,0.),34.*scale,bench::case());
            p.circle_stroke(pt(0.,0.),34.*scale,accent);
            p.add(Shape::line(bluetooth,accent));
            for i in 0..3{let y=-14.+i as f32*14.;let col=if progress>i as f32/3.{if signal.inserted(){signal.color()}else{bench::cyan().gamma_multiply(0.7)}}else{bench::etch_color()};
                p.circle_filled(pt(-45.,y),2.2*scale,col);p.circle_filled(pt(45.,y),2.2*scale,col);}
        }
    }
}
/// On a short display, discovery and connection recovery controls get
/// the first available height. The illustration remains below them,
/// while waiting/replug still shows the physical instruction first.
fn controls_first(viewport_height:f32,signal:Signal)->bool{
    viewport_height<760.&&signal.inserted()
}
pub fn connection_card(ui:&mut egui::Ui,kind:Kind,signal:Signal,id:&str,title:&str,description:&str,contents:impl FnOnce(&mut egui::Ui)){
    ui.push_id(id,|ui|{frame().show(ui,|ui|{
        ui.set_min_width(ui.available_width());
        let viewport_height=ui.ctx().screen_rect().height();
        let controls_first=controls_first(viewport_height,signal);
        let height=if viewport_height<760.{100.}else{146.};
        if !controls_first{illustration(ui,kind,signal,id,height);ui.add_space(7.);}
        ui.label(RichText::new(title).font(bench::display(22.)).color(bench::ink()));
        if !description.is_empty(){ui.label(RichText::new(description).size(13.).color(bench::dim()));}
        label_status(ui,signal);
        ui.add_space(8.);
        contents(ui);
        if controls_first{ui.add_space(7.);illustration(ui,kind,signal,id,height);}
    });});
}
pub fn warning(ui:&mut egui::Ui,title:&str,description:&str,details:&[String]){
    ui.push_id(("setup-notice",title),|ui|{egui::Frame::new().fill(warm_bg()).stroke(Stroke::new(1.,warm())).inner_margin(12).corner_radius(10).show(ui,|ui|{
        ui.set_min_width(ui.available_width());
        ui.label(RichText::new(title).font(bench::display(16.)).color(warm()));
        ui.label(RichText::new(description).size(13.).color(bench::ink()));
        if !details.is_empty(){ui.collapsing("Technical details",|ui|{for d in details{ui.label(RichText::new(d).font(bench::mono(11.)).color(bench::dim()));}});}
    });});
}
pub fn issue_copy(raw:&str)->(&'static str,&'static str){
    let v=raw.to_ascii_lowercase();
    if v.contains("indeterminate")||v.contains("relock")||v.contains("closure not verified")||v.contains("write result"){
        ("Previous edit needs verification","Do not repeat the change. Reconnect the same keyboard and verify its layout and lock.")
    }else if v.contains("permission")||v.contains("access denied")||v.contains("errno 13"){
        ("USB access needs permission","Check USB permissions, then reconnect this keyboard.")
    }else if v.contains("busy")||v.contains("in use")||v.contains("errno 16")||v.contains("already exists"){
        ("Connection already in use","Close the other configurator or choose the saved board.")
    }else if v.contains("protocol version")||v.contains("version mismatch"){
        ("Firmware uses a different protocol","Use a compatible Workbench version. Do not reset the keyboard.")
    }else if v.contains("disconnect")||v.contains("offline")||v.contains("not found"){
        ("Keyboard not available","Reconnect by USB or Bluetooth, then choose the keyboard again.")
    }else{("Connection needs attention","Check the selected keyboard and try again.")}
}
pub fn errors(ui:&mut egui::Ui,details:&[String]){
    if let Some(last)=details.iter().rev().find(|e|issue_copy(e).0=="Previous edit needs verification").or_else(||details.last()){let (title,desc)=issue_copy(last);ui.add_space(8.);warning(ui,title,desc,details);}
}
pub fn board_panel(ui:&mut egui::Ui,selected:bool,id:impl std::hash::Hash,contents:impl FnOnce(&mut egui::Ui)){
    ui.push_id(id,|ui|{egui::Frame::new().fill(if selected{bench::accent_fill()}else{bench::raised()})
        .stroke(Stroke::new(1.,if selected{bench::accent()}else{bench::etch_soft()})).corner_radius(8).inner_margin(9).show(ui,|ui|{
            ui.set_min_width(ui.available_width());contents(ui);
        });});
}
pub fn board_identity(ui:&mut egui::Ui,name:&str,detail:&str,identity:&str,selected:bool,saved:bool){
    ui.label(RichText::new(name).font(bench::display(14.)).color(if selected{bench::accent()}else{bench::ink()}));
    ui.label(RichText::new(detail).size(11.).color(bench::dim()));
    if saved{ui.label(RichText::new("Saved on this computer").size(10.).color(bench::ink()));}
    ui.collapsing("Identity",|ui|{ui.label(RichText::new(identity).font(bench::mono(10.)).color(bench::dim()));});
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn motion_finite_and_reduced_exact_endpoints(){
        let t=Transition{signal:Signal::Waiting,from:0.,at:0.};
        assert_eq!(sample(t,0.,false),(0.,false));
        assert_eq!(sample(t,2.,true),(0.,false));
        assert!(sample(t,0.5,true).0<1.);
        let t=Transition{signal:Signal::Detected,from:0.,at:1.};
        assert_eq!(sample(t,1.,true),(0.,true));
        assert_eq!(sample(t,1.1,false),(1.,false));
        assert_eq!(sample(t,3.,true),(1.,false));
        let t=Transition{signal:Signal::Offline,from:1.,at:1.};
        assert_eq!(sample(t,3.,true),(0.,false));
    }
    #[test]fn short_discovered_cards_prioritize_controls_but_replug_keeps_illustration(){
        for signal in [Signal::Detected,Signal::Checking,Signal::Ready,Signal::Busy,Signal::Recovery,Signal::Unknown,Signal::Reading,Signal::Live]{
            assert!(controls_first(700.,signal));
            assert!(!controls_first(760.,signal));
            assert!(!controls_first(900.,signal));
        }
        for signal in [Signal::Waiting,Signal::Scanning,Signal::Offline]{assert!(!controls_first(520.,signal));assert!(!controls_first(700.,signal));}
    }
    #[test]fn labels_never_call_discovery_verified_connection(){
        assert_eq!(Signal::Detected.label(),"Detected · not opened");assert_eq!(Signal::Ready.label(),"Ready to open");
        assert_ne!(Signal::Ready.label(),Signal::Live.label());assert!(!Signal::Waiting.inserted());
        assert_eq!(issue_copy("Permission denied").0,"USB access needs permission");
        assert_eq!(issue_copy("interface busy errno 16").0,"Connection already in use");assert_eq!(issue_copy("Write result indeterminate").0,"Previous edit needs verification");
    }
}
