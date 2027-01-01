//! Opt-in focused OS logical-key preview. Never reads raw device events,
//! records typing, claims hardware, or infers which keyboard emitted a key.
use crate::{bench,diagnostic_core,portable};
use eframe::egui::{self,Key,Pos2,RichText,Vec2};
use std::{collections::BTreeSet,time::{Duration,Instant}};
type Position=(usize,usize);

fn direct_key(v:&serde_json::Value)->Option<Key>{
    let single=v.as_object().filter(|m|m.len()==1)?.get("Single")?;
    let key=single.as_object().filter(|m|m.len()==1)?.get("Key")?;
    let hid=key.as_object().filter(|m|m.len()==1)?.get("Hid")?.as_str()?;
    if !diagnostic_core::observable_hid(hid){return None}
    Key::from_name(hid).or_else(||Key::from_name(&portable::hid_label(hid)))
        .filter(|k|!matches!(k,Key::Tab|Key::Escape|Key::Copy|Key::Cut|Key::Paste))
}
#[derive(Debug,PartialEq,Eq)]
pub(super) struct Mapping {
    generation:u64, session:Option<u64>, layer:usize, variant:usize,
    keys:Vec<(Key,Position)>,
}
impl Mapping{
    pub(super) fn from_layout(v:&portable::Variant,map:&portable::Keymap,generation:u64,session:Option<u64>,layer:usize,variant:usize)->Option<Self>{
        if layer>=map.layers||v.keys.is_empty()||v.keys.len()>256{return None}
        let mut positions=BTreeSet::new();let mut keys=Vec::new();
        for k in &v.keys{
            let pos=(k.row,k.col);
            if k.row>=map.rows||k.col>=map.cols||!positions.insert(pos){return None}
            if let Some(key)=map.action(layer,k.row,k.col).and_then(direct_key){keys.push((key,pos));}
        }
        // Duplicate logical outputs are not identifiable from a foreground
        // OS event. Keep neither; users can test those manually.
        let unique:Vec<_>=keys.iter().copied().filter(|(k,_)|keys.iter().filter(|(other,_)|other==k).count()==1).collect();
        if unique.is_empty(){return None}
        Some(Self{generation,session,layer,variant,keys:unique})
    }
    fn position(&self,key:Key)->Option<Position>{self.keys.iter().find_map(|(k,p)|(*k==key).then_some(*p))}
}
#[derive(Debug)]
struct Lit{key:Key,pos:Position,held:bool,until:Instant}
#[derive(Default)]
pub(super) struct Preview {active:bool,focus_pending:bool,map:Option<Mapping>,lit:Vec<Lit>}
impl Preview {
    pub(super) fn stop(&mut self){self.pause();self.map=None}
    fn pause(&mut self){self.active=false;self.focus_pending=false;self.lit.clear();}
    fn replace(&mut self,map:Option<Mapping>){if self.map!=map{self.pause();self.map=map;}}
    fn consume(&mut self,focused:bool,events:&[egui::Event],now:Instant)->Vec<Position>{
        if !focused||!self.active{self.pause();return vec![]}
        self.lit.retain(|l|now<l.until);
        let Some(map)=self.map.as_ref()else{self.pause();return vec![]};
        for e in events{
            if let egui::Event::Key{key,pressed,repeat,modifiers,..}=e{
                if *modifiers!=egui::Modifiers::NONE{
                    // Do not infer shortcuts, chords or remapped actions.
                    self.lit.clear();continue
                }
                let Some(pos)=map.position(*key)else{continue};
                if *pressed{
                    if let Some(l)=self.lit.iter_mut().find(|l|l.key==*key&&l.held){
                        l.until=now+Duration::from_secs(2);
                    }else if !*repeat{
                        self.lit.retain(|l|l.key!=*key);
                        self.lit.push(Lit{key:*key,pos,held:true,until:now+Duration::from_secs(2)});
                    }
                }else if let Some(l)=self.lit.iter_mut().find(|l|l.key==*key&&l.held){
                    l.held=false;l.until=now+Duration::from_millis(120);
                }
            }
        }
        self.lit.iter().map(|l|l.pos).collect()
    }
    pub(super) fn show(&mut self,ui:&mut egui::Ui,map:Option<Mapping>)->Vec<Position>{
        self.replace(map);
        let Some(map)=self.map.as_ref()else{ui.label(RichText::new("Live key preview · follow a verified live layer").small().color(bench::dim()));return vec![]};
        let mapped=map.keys.len();
        // Use a standard explicit action, separate from the focused input
        // area. Starting or stopping cannot be accidentally triggered by a
        // matching key event or double activation of one toggle.
        ui.horizontal_wrapped(|ui|{
            if self.active{
                if ui.button("Stop live preview").clicked(){self.pause();}
            }else if ui.add(egui::Button::new("Start live key preview").min_size(Vec2::new(180.,34.))).clicked(){
                self.active=true;self.focus_pending=true;self.lit.clear();
            }
        });
        let mut lit=vec![];
        if self.active{
            let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width().min(364.),34.),egui::Sense::hover());
            let response=ui.interact(rect,ui.make_persistent_id("live-key-preview-focus"),egui::Sense::click());
            let focused=ui.input(|i|i.focused);
            let now=Instant::now();
            if (self.focus_pending||response.clicked_by(egui::PointerButton::Primary))&&focused{
                response.request_focus();self.focus_pending=false;self.lit.clear();
                ui.ctx().request_repaint();
            }else{
                // Response::has_focus reads egui memory. Do not call it
                // while ui.input holds the context input lock.
                let widget_focused=focused&&response.has_focus();
                lit=ui.input(|i|self.consume(widget_focused,&i.events,now));
            }
            let color=if self.active{bench::accent()}else{bench::dim()};
            ui.painter().rect_filled(rect,6.,bench::raised());
            ui.painter().rect_stroke(rect,6.,egui::Stroke::new(1.4_f32,color),egui::StrokeKind::Inside);
            ui.painter().text(Pos2::new(rect.left()+10.,rect.center().y),egui::Align2::LEFT_CENTER,
                if self.active{"Focused · press a key"}else{"Focus lost · preview paused"},bench::display(13.),color);
            if let Some(until)=self.lit.iter().map(|l|l.until).min(){ui.ctx().request_repaint_after(until.saturating_duration_since(now));}
        }
        ui.label(RichText::new(format!("{mapped} unique ordinary keys · focused OS input from any keyboard, not device-confirmed. No history.")).small().color(bench::dim()));
        lit
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn key_event(key:Key,pressed:bool,repeat:bool)->egui::Event{egui::Event::Key{key,physical_key:None,pressed,repeat,modifiers:egui::Modifiers::NONE}}
    fn map()->Mapping{Mapping{generation:1,session:Some(1),layer:0,variant:0,keys:vec![(Key::W,(0,1)),(Key::A,(1,0))]}}
    #[test]fn focused_two_frame_render_does_not_reenter_egui_input_lock(){
        // A recursive context lock previously froze the whole UI immediately
        // after Start. Exercise the actual panel through two focused frames
        // on an isolated thread; bounded completion makes the failure finite.
        let (tx,rx)=std::sync::mpsc::channel();
        std::thread::spawn(move||{
            let ctx=egui::Context::default();
            bench::install_fonts(&ctx);
            let mut p=Preview{active:true,focus_pending:true,map:Some(map()),..Default::default()};
            for _ in 0..2{
                let _=ctx.run(egui::RawInput{focused:true,..Default::default()},|ctx|{
                    egui::CentralPanel::default().show(ctx,|ui|{
                        let _=p.show(ui,Some(map()));
                    });
                });
            }
            tx.send(()).unwrap();
        });
        rx.recv_timeout(Duration::from_secs(3)).expect("focused preview render must not deadlock");
    }
    #[test]fn held_release_timeout_and_focus_loss(){
        let mut p=Preview{active:true,map:Some(map()),..Default::default()};let now=Instant::now();
        assert_eq!(p.consume(true,&[key_event(Key::W,true,false)],now),vec![(0,1)]);
        assert_eq!(p.consume(true,&[key_event(Key::W,false,false)],now),vec![(0,1)]);
        assert!(p.consume(true,&[],now+Duration::from_millis(121)).is_empty());
        assert!(p.consume(true,&[key_event(Key::W,true,true)],now).is_empty());
        p.consume(true,&[key_event(Key::W,true,false)],now);
        assert!(p.consume(false,&[],now).is_empty());
        assert!(p.consume(true,&[key_event(Key::A,true,false)],now).is_empty());
        p.active=true;p.consume(true,&[key_event(Key::W,true,false)],now);
        assert!(p.consume(true,&[],now+Duration::from_secs(3)).is_empty());
    }
    #[test]fn layer_or_mapping_change_clears_and_disarms(){
        let mut p=Preview{active:true,map:Some(map()),..Default::default()};let now=Instant::now();
        p.consume(true,&[key_event(Key::W,true,false)],now);
        let mut m=map();m.layer=1;p.replace(Some(m));
        assert!(!p.active&&p.lit.is_empty());
    }
    #[test]fn duplicate_logical_and_complex_binding_not_mapped(){
        let layout:portable::Layout=serde_json::from_str(r#"{"default_variant":0,"variants":[{"name":"test","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}},{"row":0,"col":1,"rect":{"x":1,"y":0,"w":1,"h":1}},{"row":0,"col":2,"rect":{"x":2,"y":0,"w":1,"h":1}},{"row":0,"col":3,"rect":{"x":3,"y":0,"w":1,"h":1}}]}]}"#).unwrap();
        let k:portable::Keymap=serde_json::from_str(r#"{"rows":1,"cols":4,"layers":1,"labels":["W","Q","Q","MO1"],"actions":[{"Single":{"Key":{"Hid":"W"}}},{"Single":{"Key":{"Hid":"Q"}}},{"Single":{"Key":{"Hid":"Q"}}},{"Single":{"LayerOn":1}}]}"#).unwrap();
        let m=Mapping::from_layout(&layout.variants[0],&k,1,Some(1),0,0).unwrap();
        assert_eq!(m.keys,[(Key::W,(0,0))]);assert!(m.position(Key::Q).is_none());
    }
}
