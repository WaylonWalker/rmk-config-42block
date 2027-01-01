//! Focused OS logical-key course. No device I/O, global hooks, keymap writes,
//! text capture, persistence, or per-event log.
use crate::{bench, portable::{self, Keymap, Variant}};
use eframe::egui::{self, Align2, Color32, Key, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Logical { Key(Key), Ctrl, Shift, Alt }
impl Logical {
    fn name(self) -> &'static str {
        match self { Self::Key(k) => k.name(), Self::Ctrl => "Ctrl", Self::Shift => "Shift", Self::Alt => "Alt" }
    }
    fn key(k: Key) -> Option<Self> {
        // Tab retains normal focus navigation. Esc is pause/back. Clipboard
        // actions are not individual key events, and are never monitored.
        (!matches!(k, Key::Tab|Key::Escape|Key::Copy|Key::Cut|Key::Paste)).then_some(Self::Key(k))
    }
}
const CORE: [Logical; 9] = [
    Logical::Key(Key::W),Logical::Key(Key::A),Logical::Key(Key::S),Logical::Key(Key::D),
    Logical::Key(Key::Space),Logical::Ctrl,Logical::Shift,Logical::Key(Key::Num1),Logical::Key(Key::Num2),
];
#[derive(Default, Clone)]
struct Counts { presses: u32, releases: u32, cleared: u32 }
#[derive(Default)]
struct InputTracker {
    active: bool,
    held: BTreeMap<Logical,f64>,
    ignored: BTreeSet<Logical>,
    counts: BTreeMap<Logical,Counts>,
    fresh: Vec<Logical>,
    largest_combo: usize,
    combos: [bool;3],
}
impl InputTracker {
    fn start(&mut self, current: &BTreeSet<Logical>) {
        self.stop();
        self.active=true;
        // A key already held at start/resume is not a new observed press.
        self.ignored=current.clone();
    }
    fn stop(&mut self) {
        for k in std::mem::take(&mut self.held).keys() {
            let c=self.counts.entry(*k).or_default();
            c.cleared=c.cleared.saturating_add(1);
        }
        self.active=false; self.ignored.clear(); self.fresh.clear();
    }
    fn press(&mut self,k:Logical,now:f64) {
        if self.ignored.contains(&k)||self.held.contains_key(&k){return}
        self.held.insert(k,now);
        let c=self.counts.entry(k).or_default(); c.presses=c.presses.saturating_add(1);
        self.fresh.push(k);
        self.largest_combo=self.largest_combo.max(self.held.len());
        let moving=self.down(Logical::Key(Key::A))||self.down(Logical::Key(Key::D));
        if moving {
            let sprint=self.down(Logical::Shift);let jump=self.down(Logical::Key(Key::Space));let crouch=self.down(Logical::Ctrl);
            self.combos[0]|=sprint;self.combos[1]|=jump;self.combos[2]|=crouch;
        }
    }
    fn release(&mut self,k:Logical, observed:bool) {
        self.ignored.remove(&k);
        if self.held.remove(&k).is_some() {
            let c=self.counts.entry(k).or_default();
            if observed {c.releases=c.releases.saturating_add(1);} else {c.cleared=c.cleared.saturating_add(1);}
        }
    }
    fn frame(&mut self, focused:bool, now:f64, current:&BTreeSet<Logical>, events:&[(Logical,bool,bool)]) {
        self.fresh.clear();
        if !focused {self.stop();return}
        if !self.active {return}
        // Logical only; don't use physical_key or Text events.
        for &(key,pressed,repeat) in events {
            if pressed { if !repeat {self.press(key,now);} }
            else {self.release(key,true);}
        }
        // egui exposes aggregate modifier levels, not left/right events.
        for key in [Logical::Ctrl,Logical::Shift,Logical::Alt] {
            if current.contains(&key){self.press(key,now);}else{self.release(key,true);}
        }
        // If an event was lost, do not claim an observed release. Reconcile
        // current OS level so a held/missing key cannot remain latched.
        let stale: Vec<_>=self.held.keys().copied().filter(|k|!current.contains(k)).collect();
        for key in stale {self.release(key,false);}
        self.ignored.retain(|k|current.contains(k));
    }
    fn down(&self,k:Logical)->bool{self.held.contains_key(&k)}
    fn seen(&self,k:Logical)->bool{self.counts.get(&k).is_some_and(|c|c.presses>0)}
    fn released(&self,k:Logical)->bool{self.counts.get(&k).is_some_and(|c|c.releases>0)}
    fn cleared(&self,k:Logical)->bool{self.counts.get(&k).is_some_and(|c|c.cleared>0)}
    fn long_held(&self,now:f64)->usize{self.held.values().filter(|t|now-**t>=3.).count()}
}
const WIDTH:f32=1200.;
const BODY_WIDTH:f32=24.;
const STAND:f32=34.;
const CROUCH:f32=18.;
const STEP:f32=1./120.;
#[derive(Clone,Copy)]
struct Block { x:f32, y:f32, w:f32, h:f32, gate:u8, label:&'static str }
const BLOCKS:[Block;5]=[
    Block{x:184.,y:0.,w:52.,h:42.,gate:0,label:"JUMP"},
    Block{x:338.,y:25.,w:94.,h:92.,gate:0,label:"CROUCH"},
    Block{x:564.,y:82.,w:156.,h:10.,gate:0,label:"PLATFORM"},
    Block{x:790.,y:0.,w:16.,h:220.,gate:1,label:"1"},
    Block{x:990.,y:0.,w:16.,h:220.,gate:2,label:"2"},
];
impl Block {
    fn overlaps(self,x:f32,y:f32,height:f32)->bool{
        x<self.x+self.w && x+BODY_WIDTH>self.x && y<self.y+self.h && y+height>self.y
    }
}
#[derive(Default,Clone,Copy)]
struct Drive { left:bool, right:bool, up:bool, down:bool, jump:bool, crouch:bool, sprint:bool, gate:Option<u8> }
impl Drive {
    fn from_tracker(i:&InputTracker)->Self{
        let k=|key|i.down(Logical::Key(key));
        Self{left:k(Key::A),right:k(Key::D),up:k(Key::W),down:k(Key::S),jump:i.fresh.contains(&Logical::Key(Key::Space)),
            crouch:i.down(Logical::Ctrl),sprint:i.down(Logical::Shift),gate:i.fresh.iter().rev().find_map(|k|match k{Logical::Key(Key::Num1)=>Some(1),Logical::Key(Key::Num2)=>Some(2),_=>None})}
    }
}
struct Course { x:f32,y:f32,vy:f32,height:f32,acc:f32,badge:u8,opened:u8,bumps:u32,blocked:bool,done:bool,jump_queued:bool }
impl Default for Course {
    fn default()->Self{Self{x:25.,y:0.,vy:0.,height:STAND,acc:0.,badge:0,opened:0,bumps:0,blocked:false,done:false,jump_queued:false}}
}
impl Course {
    fn solid(&self,b:Block)->bool{b.gate==0||self.opened&(1<<b.gate)==0}
    fn grounded(&self)->bool{
        self.y<=0. || BLOCKS.iter().copied().any(|b|self.solid(b)&&self.x<b.x+b.w&&self.x+BODY_WIDTH>b.x&&(self.y-b.y-b.h).abs()<0.02)
    }
    fn pause(&mut self){self.acc=0.;self.jump_queued=false;}
    fn tick(&mut self, dt:f32, drive:Drive) {
        if self.done{return}
        if let Some(g)=drive.gate.filter(|g|matches!(*g,1|2)) {self.badge=g;self.opened|=1<<g;}
        self.jump_queued |= drive.jump;
        self.acc+=(if dt.is_finite(){dt.clamp(0.,0.10)}else{0.});
        while self.acc>=STEP {
            self.acc-=STEP;
            self.step(drive);
            if self.done {self.pause();break}
        }
    }
    fn step(&mut self, d:Drive) {
        let wanted=if d.crouch{CROUCH}else{STAND};
        if !BLOCKS.iter().copied().any(|b|self.solid(b)&&b.overlaps(self.x,self.y,wanted)){self.height=wanted;}
        let speed=if self.height==CROUCH{105.}else if d.sprint{310.}else{180.};
        let dx=((d.right as i8)-(d.left as i8)) as f32*speed*STEP;
        let nx=(self.x+dx).clamp(0.,WIDTH-BODY_WIDTH);
        let hit=dx!=0. && BLOCKS.iter().copied().any(|b|self.solid(b)&&b.overlaps(nx,self.y,self.height));
        if hit {if !self.blocked{self.bumps=self.bumps.saturating_add(1);}}else{self.x=nx;}
        self.blocked=hit;
        let ladder=self.x+BODY_WIDTH>510.&&self.x<568.&&self.y<=92.;
        let climbing=ladder&&(d.up||d.down);
        if std::mem::take(&mut self.jump_queued)&&self.grounded(){self.vy=445.;}
        if climbing {
            self.vy=0.;
            let ny=(self.y+((d.up as i8)-(d.down as i8)) as f32*145.*STEP).clamp(0.,92.);
            if !BLOCKS.iter().copied().any(|b|self.solid(b)&&b.overlaps(self.x,ny,self.height)){self.y=ny;}
        }else{
            self.vy-=980.*STEP;
            let mut ny=(self.y+self.vy*STEP).max(0.);
            if ny==0.{self.vy=0.;}
            for b in BLOCKS {
                if !self.solid(b)|| self.x>=b.x+b.w || self.x+BODY_WIDTH<=b.x {continue}
                if self.y>=b.y+b.h && ny<b.y+b.h {ny=b.y+b.h;self.vy=0.;}
                else if self.y+self.height<=b.y && ny+self.height>b.y {ny=b.y-self.height;self.vy=0.;}
            }
            self.y=ny.max(0.);
        }
        if self.x>=WIDTH-BODY_WIDTH-10.{self.done=true;}
    }
}
#[derive(Clone, PartialEq, Eq)]
struct BoardKey { row:usize,col:usize,label:String,logical:Option<Logical> }
#[derive(Clone,PartialEq,Eq,Default)]
pub(crate) struct Challenge { keys:Vec<BoardKey>, outputs:Vec<Logical>, layer:String }
fn direct_logical(action:&serde_json::Value)->Option<Logical>{
    let a=action.get("Single").or_else(||action.get("Tap"))?;
    if let Some(name)=a.get("Key").and_then(|v|v.get("Hid")).and_then(|v|v.as_str()){
        return match name {
            "LeftControl"|"RightControl"|"LCtrl"|"RCtrl"=>Some(Logical::Ctrl),
            "LeftShift"|"RightShift"|"LShift"|"RShift"=>Some(Logical::Shift),
            "LeftAlt"|"RightAlt"|"LAlt"|"RAlt"=>Some(Logical::Alt),
            _=>Key::from_name(name).or_else(||Key::from_name(&portable::hid_label(name))).and_then(Logical::key),
        }
    }
    let m=a.get("Modifier")?.as_object()?;
    let fields=[("left_ctrl",Logical::Ctrl),("right_ctrl",Logical::Ctrl),("left_shift",Logical::Shift),("right_shift",Logical::Shift),
        ("left_alt",Logical::Alt),("right_alt",Logical::Alt)];
    // Only one known individual modifier; never infer unknown/compound output.
    if m.values().filter(|v|v.as_bool()==Some(true)).count()!=1{return None}
    fields.into_iter().find_map(|(name,k)|(m.get(name).and_then(|v|v.as_bool())==Some(true)).then_some(k))
}
impl Challenge {
    pub(crate) fn from_map(variant:&Variant,map:&Keymap,layer:usize)->Self{
        let mut keys=Vec::new();let mut outputs=Vec::new();
        if layer>=map.layers{return Self::default()}
        for pos in variant.keys.iter().take(256) {
            let label=portable::face_at(map,layer,pos.row,pos.col);
            let logical=map.action(layer,pos.row,pos.col).and_then(direct_logical);
            if let Some(k)=logical{if !outputs.contains(&k){outputs.push(k);}}
            keys.push(BoardKey{row:pos.row,col:pos.col,label,logical});
        }
        Self{keys,outputs,layer:portable::layer_title(map,layer)}
    }
    fn targets(&self)->Vec<Logical>{if self.keys.is_empty(){CORE.to_vec()}else{self.outputs.clone()}}
}
#[derive(Clone,Copy,PartialEq,Eq,Default)]
enum Mode{#[default]Course,Challenge}
#[derive(Default)]
pub(crate) struct GameView {
    course:Course,input:InputTracker, mode:Mode,challenge:Challenge, active:bool,
    start_requested:bool,reason:&'static str,
}
impl GameView {
    pub(crate) fn clear(&mut self){*self=Self::default()}
    fn pause(&mut self,reason:&'static str){
        self.active=false;self.start_requested=false;self.input.stop();self.course.pause();self.reason=reason;
    }
    fn set_challenge(&mut self,next:Challenge){
        if self.challenge!=next {
            if self.active{self.pause("Map changed · resume");}
            self.challenge=next;self.input=InputTracker::default();
        }
    }
    fn target(&self)->Option<Logical>{self.challenge.targets().into_iter().find(|k|!self.input.seen(*k))}
    fn current_keys(i:&egui::InputState)->BTreeSet<Logical>{
        let mut current:BTreeSet<_>=i.keys_down.iter().copied().filter_map(Logical::key).collect();
        for (pressed,key) in [(i.modifiers.ctrl,Logical::Ctrl),(i.modifiers.shift,Logical::Shift),(i.modifiers.alt,Logical::Alt)]{
            if pressed{current.insert(key);}
        }
        current
    }
    fn snapshot(ctx:&egui::Context)->(f32,BTreeSet<Logical>,Vec<(Logical,bool,bool)>,bool){
        // Called only with OS and game-canvas focus, while active.
        ctx.input(|i|{
            let events=i.events.iter().filter_map(|e|match e{
                egui::Event::Key{key,pressed,repeat,..}=>Logical::key(*key).map(|k|(k,*pressed,*repeat)),_=>None,
            }).take(256).collect();
            (i.stable_dt,Self::current_keys(i),events,i.key_pressed(Key::Escape))
        })
    }
    pub(crate) fn draw(&mut self,ctx:&egui::Context,challenge:Challenge)->bool {
        self.set_challenge(challenge);
        let mut close=false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::CASE).inner_margin(egui::Margin::same(16))).show(ctx,|ui|{
            ui.horizontal_wrapped(|ui|{
                if ui.button("Back to Workbench").clicked(){self.pause("");close=true;}
                ui.heading("Key course");
                ui.label(RichText::new("Read-only · focused OS logical input").small().color(bench::DIM));
            });
            if close{return}
            ui.horizontal_wrapped(|ui|{
                if ui.selectable_label(self.mode==Mode::Course,"Course").clicked()&&self.mode!=Mode::Course {self.pause("Choose Start");self.mode=Mode::Course;}
                if ui.selectable_label(self.mode==Mode::Challenge,"All-key challenge").clicked()&&self.mode!=Mode::Challenge {self.pause("Choose Start");self.mode=Mode::Challenge;}
                if self.active {if ui.button("Pause").clicked(){self.pause("Paused");}}
                else if ui.add_enabled(self.mode!=Mode::Course||!self.course.done,egui::Button::new(if self.input.counts.is_empty(){"Start"}else{"Resume"})).clicked(){self.start_requested=true;}
                if ui.button("Reset").clicked(){let mode=self.mode;let c=self.challenge.clone();self.clear();self.mode=mode;self.challenge=c;self.reason="Reset · choose Start";}
                ui.label(RichText::new(if self.active{"Input active"}else if self.reason.is_empty(){"Press Start to capture input here"}else{self.reason}).color(if self.active{bench::LIME}else{bench::DIM}));
            });
            let (now,window_focused)=ctx.input(|i|(i.time,i.focused));
            egui::ScrollArea::vertical().id_salt("key-course-scroll").show(ui,|ui|{
                ui.label(RichText::new("A/D move · W/S ladder · Space jump · Ctrl crouch · Shift sprint · 1/2 gates").color(bench::INK));
                let canvas_h=if self.mode==Mode::Course{(ui.available_width()*0.23).clamp(190.,310.)}else{106.};
                let (rect,response)=ui.allocate_exact_size(Vec2::new(ui.available_width(),canvas_h),Sense::click());
                if self.start_requested {
                    response.request_focus();self.start_requested=false;self.active=window_focused;
                    if self.active{
                        // Explicit Start: only sample the current level to
                        // suppress pre-held keys. Do not consume key events.
                        self.input.start(&ctx.input(Self::current_keys));self.reason="";
                    }else{self.pause("Window unfocused · resume");ctx.request_repaint();}
                }else if self.active && (!window_focused||!response.has_focus()) {
                    self.pause("Input cleared · focus lost");ctx.request_repaint();
                }else if self.active {
                    let (dt,current,events,escape)=Self::snapshot(ctx);
                    if escape {self.pause("Paused · Esc");ctx.request_repaint();}
                    else {
                        self.input.frame(true,now,&current,&events);
                        if self.mode==Mode::Course {
                            self.course.tick(dt,Drive::from_tracker(&self.input));
                            if self.course.done{self.pause("Course complete");ctx.request_repaint();}
                        }
                    }
                }
                let p=ui.painter_at(rect);
                p.rect_filled(rect,10.,Color32::from_rgb(22,28,32));
                if self.mode==Mode::Course {draw_course(&p,rect,&self.course);}
                else {
                    let title=if self.challenge.targets().is_empty(){"No direct outputs recognized".into()}else{self.target().map(|k|format!("Next output: {}",k.name())).unwrap_or_else(||"All observable outputs seen".into())};
                    p.text(rect.center(),Align2::CENTER_CENTER,title,bench::display(24.),bench::LIME);
                }
                if !self.active {
                    p.text(Pos2::new(rect.center().x,rect.bottom()-14.),Align2::CENTER_BOTTOM,"Choose Start or Resume",bench::mono(12.),bench::DIM);
                }else{ctx.request_repaint_after(std::time::Duration::from_millis(16));}
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui|{
                    for k in CORE { key_chip(ui,&self.input,k); }
                });
                ui.label(RichText::new(format!("Observed controls {}/{} · released {} · cleared {} · max held together {} · held ≥3s {} · course bumps {}",
                    CORE.iter().filter(|k|self.input.seen(**k)).count(),CORE.len(),CORE.iter().filter(|k|self.input.released(**k)).count(),CORE.iter().filter(|k|self.input.cleared(**k)).count(),
                    self.input.largest_combo,self.input.long_held(now),self.course.bumps)).color(bench::DIM));
                ui.horizontal_wrapped(|ui|{
                    for (seen,name) in self.input.combos.into_iter().zip(["Move + Shift","Move + Space","Move + Ctrl"]) {
                        ui.label(RichText::new(format!("{} {name}",if seen{"✓"}else{"○"})).font(bench::mono(11.)).color(if seen{bench::LIME}else{bench::DIM}));
                    }
                });
                ui.label(RichText::new("Filled = seen; lime = held; release ✓ = observed up; cleared = focus/reset or missing up. Bumps are game misses, not failed keys.").small().color(bench::DIM));
                if self.mode==Mode::Challenge {
                    let targets=self.challenge.targets();
                    ui.separator();
                    ui.label(RichText::new(format!("Logical outputs seen {}/{} · released {}/{}",targets.iter().filter(|k|self.input.seen(**k)).count(),targets.len(),targets.iter().filter(|k|self.input.released(**k)).count(),targets.len())).color(bench::INK));
                    if self.challenge.keys.is_empty(){ui.label("No current readable board map · core controls only.");}
                    else {
                        ui.label(format!("Configured labels · {} (snapshot, not physical matrix)",self.challenge.layer));
                        ui.horizontal_wrapped(|ui|{
                            for pos in &self.challenge.keys {
                                let suffix=match pos.logical{Some(k) if self.input.down(k)=>" · held",Some(k) if self.input.released(k)=>" · released",Some(k) if self.input.seen(k)=>" · seen",Some(_)=>"",None=>" · not individual"};
                                let color=match pos.logical{Some(k) if self.input.down(k)=>bench::LIME,Some(k) if self.input.seen(k)=>bench::INK,_=>bench::DIM};
                                ui.label(RichText::new(format!("r{}c{} {}{}",pos.row,pos.col,portable::compact(&pos.label),suffix)).font(bench::mono(11.)).color(color));
                            }
                        });
                    }
                }
                ui.label(RichText::new("Only this focused window receives OS logical output. Other keyboards can produce the same output; duplicate positions/modifier sides and layer/macro actions cannot be distinguished. No text or event history saved.").small().color(bench::DIM));
            });
        });
        close
    }
}
fn key_chip(ui:&mut egui::Ui,i:&InputTracker,k:Logical){
    let (rect,_)=ui.allocate_exact_size(Vec2::new(82.,36.),Sense::hover());
    let color=if i.down(k){bench::LIME}else if i.seen(k){bench::INK}else{bench::DIM};
    let p=ui.painter_at(rect);p.rect_filled(rect,6.,if i.seen(k){bench::PLATE_RAISE}else{bench::CASE});
    p.rect_stroke(rect,6.,Stroke::new(1.,color),StrokeKind::Inside);
    p.text(rect.center_top()+Vec2::new(0.,10.),Align2::CENTER_CENTER,k.name(),bench::mono_bold(12.),color);
    let note=if i.down(k){"held"}else if i.released(k){"release ✓"}else if i.cleared(k){"cleared"}else if i.seen(k){"seen"}else{"—"};
    p.text(rect.center_bottom()-Vec2::new(0.,8.),Align2::CENTER_CENTER,note,bench::mono(9.),color);
}
fn draw_course(p:&egui::Painter,r:Rect,c:&Course){
    let scale=((r.width()-24.)/WIDTH).min((r.height()-46.)/235.).max(0.10);
    let left=r.center().x-WIDTH*scale/2.;let ground=r.bottom()-30.;
    let pt=|x:f32,y:f32|Pos2::new(left+x*scale,ground-y*scale);
    let box_at=|x,y,w,h|Rect::from_min_max(pt(x,y+h),pt(x+w,y));
    p.line_segment([pt(0.,0.),pt(WIDTH,0.)],Stroke::new(2.,bench::DIM));
    for b in BLOCKS {
        let color=if b.gate==1{Color32::from_rgb(235,182,87)}else if b.gate==2{Color32::from_rgb(96,211,211)}else{bench::PLATE_RAISE};
        let rr=box_at(b.x,b.y,b.w,b.h);
        if c.solid(b){p.rect_filled(rr,3.,color);}else{p.rect_stroke(rr,3.,Stroke::new(1.,color),StrokeKind::Inside);}
        p.text(pt(b.x+b.w/2.,if b.gate==0{b.y+b.h+12.}else{200.}),Align2::CENTER_BOTTOM,b.label,bench::mono_bold(10.),if b.gate==0{bench::DIM}else{color});
    }
    for x in [520.,555.] {p.line_segment([pt(x,0.),pt(x,92.)],Stroke::new(2.,bench::DIM));}
    for y in (8..92).step_by(10){p.line_segment([pt(520.,y as f32),pt(555.,y as f32)],Stroke::new(1.5,bench::DIM));}
    p.text(pt(537.,104.),Align2::CENTER_BOTTOM,"W / S",bench::mono_bold(10.),bench::DIM);
    let rr=box_at(c.x,c.y,BODY_WIDTH,c.height);p.rect_filled(rr,4.,bench::LIME);
    p.circle_filled(Pos2::new(rr.right()-6.*scale,rr.top()+9.*scale),2.8*scale,Color32::from_rgb(22,28,32));
    p.line_segment([pt(WIDTH-8.,0.),pt(WIDTH-8.,80.)],Stroke::new(2.,bench::LIME));
    p.text(pt(WIDTH-16.,90.),Align2::RIGHT_BOTTOM,"FINISH",bench::mono_bold(10.),bench::LIME);
    p.text(Pos2::new(r.left()+10.,r.top()+10.),Align2::LEFT_TOP,format!("{}% · Gate {}",((c.x/(WIDTH-BODY_WIDTH))*100.) as u32,c.badge),bench::mono(12.),bench::INK);
}

#[cfg(test)]
mod tests{
    use super::*;
    fn set(xs:&[Logical])->BTreeSet<Logical>{xs.iter().copied().collect()}
    #[test] fn input_only_after_focus_fresh_and_actual_release(){
        let space=Logical::Key(Key::Space);let d=Logical::Key(Key::D);let one=Logical::Key(Key::Num1);let two=Logical::Key(Key::Num2);
        let mut i=InputTracker::default();i.frame(true,0.,&set(&[space]),&[(space,true,false)]);assert!(!i.seen(space));
        i.start(&set(&[space]));i.frame(true,1.,&set(&[space]),&[(space,true,true)]);assert!(!i.seen(space));
        i.frame(true,1.1,&set(&[]),&[(space,false,false)]);
        i.frame(true,1.2,&set(&[space,d,Logical::Shift,one,two]),&[(space,true,false),(d,true,false),(one,true,false),(two,true,false)]);
        assert!(i.down(space)&&i.down(one)&&i.down(two)&&i.down(Logical::Shift));
        assert_eq!(Drive::from_tracker(&i).gate,Some(2));assert!(Drive::from_tracker(&i).jump);
        i.frame(true,1.3,&set(&[d,Logical::Shift]),&[(space,false,false),(one,false,false),(two,false,false)]);
        assert!(i.released(space)&&i.released(one)&&i.released(two));
        i.frame(false,1.4,&set(&[d]),&[]);assert!(!i.down(d));assert!(i.cleared(d));assert!(!i.released(d));
        assert!(!i.active);assert!(i.largest_combo>=4);assert!(i.combos[0]&&i.combos[1]);
    }
    #[test]fn quick_pair_and_lost_release_distinct(){
        let w=Logical::Key(Key::W);let mut i=InputTracker::default();i.start(&set(&[]));
        i.frame(true,1.,&set(&[]),&[(w,true,false),(w,false,false)]);assert!(i.seen(w)&&i.released(w));assert!(!i.down(w));
        i.frame(true,2.,&set(&[w]),&[(w,true,false)]);i.frame(true,3.,&set(&[]),&[]);assert!(i.cleared(w));assert_eq!(i.counts[&w].releases,1);
    }
    #[test]fn deterministic_course_and_gate_actions(){
        let mut a=Course::default();let mut b=Course::default();
        for _ in 0..100 {a.tick(STEP,Drive{right:true,..Drive::default()});b.tick(STEP,Drive{right:true,..Drive::default()});}
        assert_eq!(a.x,b.x);assert_eq!(a.y,b.y);assert!(a.x<184.);
        for j in 0..100 {a.tick(STEP,Drive{right:true,jump:j==0,..Drive::default()});}
        assert!(a.x>236.);
        a.x=760.;a.y=0.;a.vy=0.;for _ in 0..80{a.tick(STEP,Drive{right:true,gate:Some(1),..Drive::default()});}
        assert!(a.x>806.);assert_eq!(a.badge,1);
        a.x=970.;a.y=0.;for _ in 0..80{a.tick(STEP,Drive{right:true,gate:Some(2),..Drive::default()});}
        assert!(a.x>1006.);assert_eq!(a.badge,2);
    }
    #[test]fn crouch_ladder_sprint_and_pause(){
        let mut a=Course::default();a.x=310.;for _ in 0..170{a.tick(STEP,Drive{right:true,crouch:true,..Drive::default()});}
        assert!(a.x>432.);a.x=528.;a.y=0.;for _ in 0..85{a.tick(STEP,Drive{up:true,..Drive::default()});}
        assert_eq!(a.y,92.);for _ in 0..70{a.tick(STEP,Drive{down:true,..Drive::default()});}assert!(a.y<20.);
        let mut s=Course::default();let mut w=Course::default();for _ in 0..30{s.tick(STEP,Drive{right:true,sprint:true,..Drive::default()});w.tick(STEP,Drive{right:true,..Drive::default()});}assert!(s.x>w.x);
        a.jump_queued=true;a.pause();assert!(!a.jump_queued);assert_eq!(a.acc,0.);
    }
    #[test]fn actual_labels_and_duplicate_outputs_remain_distinct_positions(){
        let variant:Variant=serde_json::from_value(serde_json::json!({"name":"fixture","keys":[
            {"row":0,"col":0,"rect":{"x":0.,"y":0.,"w":1.,"h":1.}},
            {"row":0,"col":1,"rect":{"x":1.,"y":0.,"w":1.,"h":1.}},
            {"row":0,"col":2,"rect":{"x":2.,"y":0.,"w":1.,"h":1.}},
            {"row":0,"col":3,"rect":{"x":3.,"y":0.,"w":1.,"h":1.}}]})).unwrap();
        let map:Keymap=serde_json::from_value(serde_json::json!({"rows":1,"cols":4,"layers":1,"labels":["A","A","Space","MO1"],"layer_names":["Base"],"actions":[
            {"Single":{"Key":{"Hid":"A"}}},{"Single":{"Key":{"Hid":"A"}}},{"Single":{"Key":{"Hid":"Space"}}},{"Single":{"LayerOn":1}}]})).unwrap();
        let c=Challenge::from_map(&variant,&map,0);
        assert_eq!(c.keys.len(),4);assert_eq!(c.outputs,vec![Logical::Key(Key::A),Logical::Key(Key::Space)]);
        assert_eq!(c.keys[0].logical,c.keys[1].logical);assert_eq!(c.keys[3].label,"MO1");assert_eq!(c.keys[3].logical,None);
    }
    #[test]fn only_known_direct_outputs_not_matrix_claim(){
        let v=serde_json::json!({"Single":{"Key":{"Hid":"Kc1"}}});assert_eq!(direct_logical(&v),Some(Logical::Key(Key::Num1)));
        assert_eq!(direct_logical(&serde_json::json!({"Single":{"Key":{"Hid":"Escape"}}})),None);
        assert_eq!(direct_logical(&serde_json::json!({"TapHold":[{"Key":{"Hid":"A"}},{"LayerOn":1},0]})),None);
        assert_eq!(direct_logical(&serde_json::json!({"Single":{"Modifier":{"left_ctrl":true,"right_ctrl":false}}})),Some(Logical::Ctrl));
        assert_eq!(direct_logical(&serde_json::json!({"Single":{"Modifier":{"left_ctrl":true,"left_shift":true}}})),None);
    }
}
