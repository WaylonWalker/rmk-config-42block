//! Focused OS logical-key course. No device I/O, global hooks, keymap writes,
//! text capture, persistence, or per-event log.
use crate::{bench,case_reference, portable::{self, Keymap, Variant}};
use eframe::egui::{self, Align2, Color32, Key, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Logical { Key(Key), Ctrl, Shift, Alt }
impl Logical {
    fn name(self) -> &'static str {
        match self { Self::Key(Key::Escape) => "Esc", Self::Key(k) => k.name(), Self::Ctrl => "Ctrl", Self::Shift => "Shift", Self::Alt => "Alt" }
    }
    fn key(k: Key) -> Option<Self> {
        // Tab retains normal focus navigation. Esc is pause/back. Clipboard
        // actions are not individual key events, and are never monitored.
        (!matches!(k, Key::Tab|Key::Copy|Key::Cut|Key::Paste)).then_some(Self::Key(k))
    }
}
const CORE: [Logical; 11] = [
    Logical::Key(Key::W),Logical::Key(Key::A),Logical::Key(Key::S),Logical::Key(Key::D),
    Logical::Key(Key::Space),Logical::Ctrl,Logical::Shift,Logical::Key(Key::Num1),Logical::Key(Key::Num2),Logical::Key(Key::Enter),Logical::Key(Key::Escape),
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
    // A view transition clears gameplay keys, but retains a real observed
    // menu Enter/Esc press until its release. Focus loss always clears all.
    fn transition(&mut self,current:&BTreeSet<Logical>) {
        let clear:Vec<_>=self.held.keys().copied().filter(|k|!matches!(k,Logical::Key(Key::Enter|Key::Escape))).collect();
        for k in clear{self.release(k,false);}
        self.active=true;
        self.ignored=current.iter().copied().filter(|k|!self.held.contains_key(k)).collect();
        self.fresh.clear();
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
const GRAVITY:f32=1900.;
const JUMP_SPEED:f32=535.;
const GATE_RANGE:f32=98.;
#[derive(Clone,Copy)]
struct Block { x:f32, y:f32, w:f32, h:f32, gate:u8, label:&'static str }
const BLOCKS:[Block;6]=[
    Block{x:184.,y:0.,w:52.,h:42.,gate:0,label:"JUMP"},
    Block{x:338.,y:25.,w:94.,h:92.,gate:0,label:"CROUCH"},
    Block{x:600.,y:82.,w:120.,h:10.,gate:0,label:"PLATFORM"},
    Block{x:590.,y:0.,w:14.,h:220.,gate:3,label:"LADDER"},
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
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum GateFeedback { Open(u8), TooFar(u8), Wrong(u8) }
struct Course { x:f32,y:f32,vx:f32,vy:f32,height:f32,acc:f32,badge:u8,opened:u8,bumps:u32,blocked:bool,done:bool,jump_queued:bool,feedback:Option<GateFeedback>,feedback_time:f32,ladder_up:u8,ladder_down:u8,ladder_latched:bool }
impl Default for Course {
    fn default()->Self{Self{x:25.,y:0.,vx:0.,vy:0.,height:STAND,acc:0.,badge:0,opened:0,bumps:0,blocked:false,done:false,jump_queued:false,feedback:None,feedback_time:0.,ladder_up:0,ladder_down:0,ladder_latched:false}}
}
impl Course {
    fn ladder_complete(&self)->bool{self.ladder_up==4&&self.ladder_down==4}
    fn solid(&self,b:Block)->bool{if b.gate==3{!self.ladder_complete()}else{b.gate==0||self.opened&(1<<b.gate)==0}}
    fn grounded(&self)->bool{
        self.y<=0. || BLOCKS.iter().copied().any(|b|self.solid(b)&&self.x<b.x+b.w&&self.x+BODY_WIDTH>b.x&&(self.y-b.y-b.h).abs()<0.02)
    }
    fn pause(&mut self){self.acc=0.;self.vx=0.;self.jump_queued=false;}
    fn near_gate(&self)->Option<u8>{
        if !self.ladder_complete(){return None}
        BLOCKS.iter().find(|b|matches!(b.gate,1|2)&&self.solid(**b)&&self.x+BODY_WIDTH>=b.x-GATE_RANGE&&self.x<=b.x+b.w).map(|b|b.gate)
    }
    fn press_gate(&mut self,g:u8){
        self.feedback=Some(match self.near_gate(){
            Some(expected) if expected==g=>{self.badge=g;self.opened|=1<<g;GateFeedback::Open(g)},
            Some(expected)=>GateFeedback::Wrong(expected),
            None=>GateFeedback::TooFar(g)
        });
        self.feedback_time=1.35;
    }
    fn tick(&mut self, dt:f32, drive:Drive) {
        if self.done{return}
        if let Some(g)=drive.gate.filter(|g|matches!(*g,1|2)) {self.press_gate(g);}
        self.feedback_time=(self.feedback_time-if dt.is_finite(){dt.clamp(0.,0.10)}else{0.}).max(0.);
        if self.feedback_time==0.{self.feedback=None;}
        self.jump_queued |= drive.jump;
        self.acc+=(if dt.is_finite(){dt.clamp(0.,0.10)}else{0.});
        while self.acc>=STEP {
            self.acc-=STEP;
            self.step(drive);
            if self.done {self.pause();break}
        }
    }
    fn step(&mut self, d:Drive) {
        // The checkpoint cannot be bypassed from the floor or by jumping.
        // Enter the ladder only from its foot; holding W/S changes actual
        // height through four up and four down rungs before the gate opens.
        let zone=self.x+BODY_WIDTH>510.&&self.x<590.;
        if !self.ladder_complete()&&(self.ladder_latched||(zone&&d.up&&!d.down&&self.grounded()&&self.y<=0.02)){
            self.ladder_latched=true;self.vx=0.;self.vy=0.;self.jump_queued=false;self.blocked=false;
            if self.ladder_up<4{
                if d.up&&!d.down{self.y=(self.y+145.*STEP).min(92.);self.ladder_up=(self.y/23.).floor().clamp(0.,4.) as u8;}
            }else if d.down&&!d.up{
                self.y=(self.y-145.*STEP).max(0.);self.ladder_down=((92.-self.y)/23.).floor().clamp(0.,4.) as u8;
                if self.ladder_complete(){self.ladder_latched=false;}
            }
            return
        }
        let wanted=if d.crouch{CROUCH}else{STAND};
        if !BLOCKS.iter().copied().any(|b|self.solid(b)&&b.overlaps(self.x,self.y,wanted)){self.height=wanted;}
        let speed=if self.height==CROUCH{115.}else if d.sprint{350.}else{245.};
        let target=((d.right as i8)-(d.left as i8)) as f32*speed;
        let accel=if target==0.{2800.}else{2200.};
        self.vx+=(target-self.vx).clamp(-accel*STEP,accel*STEP);
        let dx=self.vx*STEP;
        let nx=(self.x+dx).clamp(0.,WIDTH-BODY_WIDTH);
        let hit=dx!=0. && BLOCKS.iter().copied().any(|b|self.solid(b)&&b.overlaps(nx,self.y,self.height));
        if hit {if !self.blocked{self.bumps=self.bumps.saturating_add(1);}}else{self.x=nx;}
        self.blocked=hit;
        if std::mem::take(&mut self.jump_queued)&&self.grounded(){self.vy=JUMP_SPEED;}
        self.vy-=GRAVITY*STEP;
        let mut ny=(self.y+self.vy*STEP).max(0.);
        if ny==0.{self.vy=0.;}
        for b in BLOCKS {
            if !self.solid(b)|| self.x>=b.x+b.w || self.x+BODY_WIDTH<=b.x {continue}
            if self.y>=b.y+b.h && ny<b.y+b.h {ny=b.y+b.h;self.vy=0.;}
            else if self.y+self.height<=b.y && ny+self.height>b.y {ny=b.y-self.height;self.vy=0.;}
        }
        self.y=ny.max(0.);
        if self.x>=WIDTH-BODY_WIDTH-10. && self.ladder_complete() && self.opened&0b110==0b110 {self.done=true;}
    }
}
#[derive(Clone, PartialEq)]
struct BoardKey { row:usize,col:usize,label:String,logical:Option<Logical>,shape:Option<[Pos2;4]>,shape2:Option<[Pos2;4]> }
#[derive(Clone,PartialEq,Default)]
pub(crate) struct Challenge { keys:Vec<BoardKey>, outputs:Vec<Logical>, layer:String,case_outline:Option<Vec<Pos2>> }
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
    pub(crate) fn from_map(variant:&Variant,map:&Keymap,layer:usize)->Self{Self::from_map_product(variant,map,layer,None)}
    pub(crate) fn from_map_product(variant:&Variant,map:&Keymap,layer:usize,product:Option<&str>)->Self{
        let mut keys=Vec::new();let mut outputs=Vec::new();
        if layer>=map.layers||variant.keys.is_empty()||variant.keys.len()>256{return Self::default()}
        let full_map=map.rows.checked_mul(map.cols).and_then(|v|v.checked_mul(map.layers))==Some(map.actions.len())&&
            variant.keys.iter().all(|p|p.row<map.rows&&p.col<map.cols);
        for pos in &variant.keys {
            let label=portable::face_at(map,layer,pos.row,pos.col);
            let logical=if full_map{map.action(layer,pos.row,pos.col).and_then(direct_logical)}else{None};
            if let Some(k)=logical{if !outputs.contains(&k){outputs.push(k);}}
            let anchor=(pos.rect.x,pos.rect.y);let shape=portable::geometry_points(pos.rect,pos.r,anchor);
            let shape2=pos.rect2.and_then(|g|portable::geometry_points(g,pos.r,anchor));
            keys.push(BoardKey{row:pos.row,col:pos.col,label,logical,shape,shape2});
        }
        let case_outline=case_reference::for_layout(product,variant).map(|c|c.points().collect());
        Self{keys,outputs,layer:portable::layer_title(map,layer),case_outline}
    }
    fn targets(&self)->Vec<Logical>{if self.keys.is_empty(){CORE.to_vec()}else{self.outputs.clone()}}
    fn multiplicity(&self)->BTreeMap<Logical,usize>{
        let mut found=BTreeMap::new();for k in &self.keys{if let Some(out)=k.logical{*found.entry(out).or_default()+=1;}}found
    }
    fn ambiguous_positions(&self)->usize{self.multiplicity().values().filter(|n|**n>1).sum()}
}
#[derive(Clone,Copy,PartialEq,Eq,Default)]
enum Mode{#[default]Course,Challenge}
// The test board is the primary work surface. Size it to available viewport
// rather than a fixed miniature; short windows remain scrollable.
fn challenge_canvas_height(width:f32,viewport_height:f32,has_keys:bool)->f32{
    if !has_keys{return 106.}
    (width*0.50).min((viewport_height-250.).max(200.)).clamp(200.,540.)
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum Menu { #[default] Title, Playing, Paused, Complete }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum MenuAction { Start, Resume, Restart, Back }
impl Menu {
    fn choices(self)->&'static [(MenuAction,&'static str)] {
        use MenuAction::*;
        match self{
            Self::Title=>&[(Start,"Start course"),(Back,"Back to Workbench")],
            Self::Paused=>&[(Resume,"Resume"),(Restart,"Restart course"),(Back,"Back to Workbench")],
            Self::Complete=>&[(Restart,"Play again"),(Back,"Back to Workbench")],
            Self::Playing=>&[],
        }
    }
}
fn menu_key(k:Logical)->bool{matches!(k,Logical::Key(Key::W|Key::S|Key::ArrowUp|Key::ArrowDown|Key::Enter|Key::Escape))}
fn menu_command(menu:Menu,selected:&mut usize,fresh:&[Logical])->Option<MenuAction>{
    let choices=menu.choices();
    if choices.is_empty(){return None}
    *selected=(*selected).min(choices.len()-1);
    for k in fresh{
        match k{
            Logical::Key(Key::W|Key::ArrowUp)=>*selected=(*selected+choices.len()-1)%choices.len(),
            Logical::Key(Key::S|Key::ArrowDown)=>*selected=(*selected+1)%choices.len(),
            Logical::Key(Key::Enter)=>return Some(choices[*selected].0),
            Logical::Key(Key::Escape)=>return Some(if menu==Menu::Paused{MenuAction::Resume}else{MenuAction::Back}),
            _=>{}
        }
    }
    None
}
pub(crate) struct GameView {
    course:Course,input:InputTracker, mode:Mode,challenge:Challenge, active:bool,
    start_requested:bool,reason:&'static str,
    menu:Menu,menu_selected:usize,focus_requested:bool,canvas_owned:bool,celebration:f32,
}
impl Default for GameView{
    fn default()->Self{Self{course:Course::default(),input:InputTracker::default(),mode:Mode::Course,challenge:Challenge::default(),active:false,start_requested:true,reason:"",menu:Menu::Playing,menu_selected:0,focus_requested:true,canvas_owned:false,celebration:0.}}
}
impl GameView {
    pub(crate) fn clear(&mut self){*self=Self::default()}
    fn begin_mode(&mut self,mode:Mode){
        self.input.stop();self.input=InputTracker::default();self.course=Course::default();
        self.mode=mode;self.active=false;self.menu=Menu::Playing;self.menu_selected=0;
        self.start_requested=true;self.focus_requested=true;self.canvas_owned=false;self.reason="";self.celebration=0.;
    }
    fn request_resume(&mut self){self.start_requested=true;self.focus_requested=true;self.reason="";}
    fn pause(&mut self,reason:&'static str){
        if self.mode==Mode::Course&&self.menu==Menu::Playing{self.menu=Menu::Paused;self.menu_selected=0;}
        self.active=false;self.start_requested=false;self.canvas_owned=false;self.input.stop();self.course.pause();self.reason=reason;
    }
    fn enter_menu(&mut self,menu:Menu,current:&BTreeSet<Logical>){
        self.active=false;self.menu=menu;self.menu_selected=0;self.course.pause();
        self.input.transition(current);
        if menu==Menu::Complete{self.celebration=0.;}
    }
    fn menu_action(&mut self,action:MenuAction,current:&BTreeSet<Logical>)->bool{
        match action{
            MenuAction::Back=>{self.pause("");true},
            MenuAction::Start|MenuAction::Resume|MenuAction::Restart=>{
                if action==MenuAction::Restart{self.course=Course::default();self.celebration=0.;self.input=InputTracker::default();self.input.start(current);}
                else{self.input.transition(current);}
                self.menu=Menu::Playing;self.active=true;self.reason="";false
            }
        }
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
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(16))).show(ctx,|ui|{
            ui.horizontal_wrapped(|ui|{
                if ui.button("← Back to Workbench").on_hover_text("Stop the focused test and return to Workbench").clicked(){self.pause("");close=true;}
                ui.heading("Keyboard test");
                ui.label(RichText::new("Read-only · focused OS logical input").small().color(bench::dim()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if bench::close_icon(ui,"Close keyboard test"){self.pause("");close=true;}
                });
            });
            if close{return}
            ui.horizontal_wrapped(|ui|{
                for (mode,label) in [(Mode::Course,"Key course"),(Mode::Challenge,"All-key challenge")]{
                    let selected=self.mode==mode;
                    let button=egui::Button::new(RichText::new(label).font(bench::display(16.)).color(if selected{bench::accent()}else{bench::ink()}))
                        .fill(if selected{bench::accent_fill()}else{bench::raised()})
                        .stroke(Stroke::new(1.,if selected{bench::accent()}else{bench::key_edge()}));
                    if ui.add_sized([150.,36.],button).clicked()&&self.mode!=mode{self.begin_mode(mode);}
                }
                if self.active {
                    if ui.button("Pause").clicked(){self.pause("Paused");self.focus_requested=self.mode==Mode::Course;}
                }else if self.menu!=Menu::Complete&&!self.start_requested {
                    if ui.button("Resume").clicked(){self.request_resume();}
                }
                if ui.button("Reset").clicked(){self.begin_mode(self.mode);}
                ui.label(RichText::new(if self.active{"Input active"}else if self.reason.is_empty(){"Ready"}else{self.reason}).small().color(if self.active{bench::accent()}else{bench::dim()}));
            });
            let (now,window_focused)=ctx.input(|i|(i.time,i.focused));
            egui::ScrollArea::vertical().id_salt("key-course-scroll").show(ui,|ui|{
                if self.mode==Mode::Course{
                    ui.label("A/D move · Space jump · Ctrl crouch · Shift sprint · W/S ladder · 1/2 gates · Esc pause · Enter select");
                }else{
                    ui.label("Press the next logical output. Green = unique output seen. ? = duplicate output; position unknown. Esc pauses.");
                }
                let canvas_h=if self.mode==Mode::Course{(ui.available_width()*0.29).clamp(250.,370.)}
                    else{challenge_canvas_height(ui.available_width(),ctx.screen_rect().height(),!self.challenge.keys.is_empty())};
                let (rect,response)=ui.allocate_exact_size(Vec2::new(ui.available_width(),canvas_h),Sense::click());
                let mut just_started=false;
                if self.start_requested{
                    self.start_requested=false;self.focus_requested=false;
                    if window_focused&&(self.mode==Mode::Course||!self.challenge.targets().is_empty()){
                        response.request_focus();self.active=true;self.menu=Menu::Playing;self.reason="";
                        self.input.start(&ctx.input(Self::current_keys));self.canvas_owned=true;just_started=true;
                    }else{
                        self.pause(if window_focused{"No direct outputs recognized"}else{"Window unfocused · resume"});
                    }
                }else if self.focus_requested||response.clicked(){
                    response.request_focus();self.focus_requested=false;
                }
                // Egui releases widget focus on Esc before draw. Recover only
                // an already-owned in-window canvas, never pointer/Tab/focus loss.
                let esc_return=window_focused&&self.canvas_owned&&!response.has_focus()&&ctx.input(|i|
                    i.key_pressed(Key::Escape)&&!i.key_pressed(Key::Tab)&&
                    !i.events.iter().any(|e|matches!(e,egui::Event::PointerButton{pressed:true,..})));
                if esc_return{response.request_focus();}
                let focused=window_focused&&(response.has_focus()||esc_return||just_started);
                self.canvas_owned=focused;
                if !focused{
                    if self.active{self.pause("Input cleared · focus lost");}
                    else{self.input.stop();}
                    if self.menu==Menu::Complete{self.celebration=1.8;}
                }else if !just_started{
                    if self.mode==Mode::Course{
                        let (dt,current,mut events,_)=Self::snapshot(ctx);
                        if self.menu==Menu::Playing&&self.active{
                            if !self.input.active{self.input.start(&current);}
                            else{
                                self.input.frame(true,now,&current,&events);
                                if self.input.fresh.contains(&Logical::Key(Key::Escape)){
                                    self.enter_menu(Menu::Paused,&current);self.reason="Paused · Esc";
                                }else{
                                    self.course.tick(dt,Drive::from_tracker(&self.input));
                                    if self.course.done{self.enter_menu(Menu::Complete,&current);self.reason="Course complete";}
                                }
                            }
                        }else if self.menu!=Menu::Playing{
                            let menu_current=current.iter().copied().filter(|k|menu_key(*k)).collect();
                            if !self.input.active{self.input.start(&menu_current);}
                            else{
                                events.retain(|(k,_,_)|menu_key(*k));
                                self.input.frame(true,now,&menu_current,&events);
                                if let Some(action)=menu_command(self.menu,&mut self.menu_selected,&self.input.fresh){
                                    close|=self.menu_action(action,&current);
                                }
                            }
                        }
                        if self.menu==Menu::Complete{self.celebration=(self.celebration+dt.clamp(0.,0.10)).min(1.8);}
                    }else if self.active{
                        let (_,current,events,escape)=Self::snapshot(ctx);
                        self.input.frame(true,now,&current,&events);
                        if escape{self.pause("Paused · Esc");ctx.request_repaint();}
                    }
                }
                let p=ui.painter_at(rect);
                p.rect_filled(rect,10.,bench::case());
                if self.mode==Mode::Course{
                    draw_course(&p,rect,&self.course);
                    if self.menu==Menu::Complete&&self.celebration<1.8{draw_confetti(&p,rect,self.celebration);}
                    if self.menu!=Menu::Playing{
                        if let Some(action)=draw_menu(ui,&p,rect,self.menu,self.menu_selected,focused){
                            response.request_focus();let current=ctx.input(Self::current_keys);
                            if window_focused{self.canvas_owned=true;close|=self.menu_action(action,&current);}
                        }
                    }
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui|{for k in CORE{key_chip(ui,&self.input,k);}});
                    ui.label(RichText::new(format!("Observed controls {}/{} · Ladder {}/8 · Gates {}/2",
                        CORE.iter().filter(|k|self.input.seen(**k)).count(),CORE.len(),self.course.ladder_up+self.course.ladder_down,(self.course.opened&0b110).count_ones())).color(bench::ink()));
                    ui.horizontal_wrapped(|ui|for (seen,name) in self.input.combos.into_iter().zip(["Move + Shift","Move + Space","Move + Ctrl"]){
                        ui.label(RichText::new(format!("{} {name}",if seen{"✓"}else{"○"})).font(bench::mono(11.)).color(if seen{bench::accent()}else{bench::dim()}));
                    });
                }else{
                    let targets=self.challenge.targets();
                    let title=if targets.is_empty(){"No direct outputs recognized".into()}else{self.target().map(|k|format!("Next output: {}",k.name())).unwrap_or_else(||"All observable outputs seen".into())};
                    p.text(Pos2::new(rect.center().x,rect.top()+12.),Align2::CENTER_TOP,title,bench::display(22.),bench::accent());
                    if !self.challenge.keys.is_empty(){
                        let board=Rect::from_min_max(rect.left_top()+Vec2::new(12.,47.),rect.right_bottom()-Vec2::new(12.,23.));
                        challenge_board(&p,board,&self.challenge,&self.input);
                        p.text(rect.center_bottom()-Vec2::new(0.,6.),Align2::CENTER_BOTTOM,if self.challenge.case_outline.is_some(){"Verified case outline · configured logical outputs"}else{"Device key positions · no verified case outline"},bench::mono(10.),bench::dim());
                    }else{
                        p.text(rect.center(),Align2::CENTER_CENTER,"No current readable board map · core controls only",bench::mono(11.),bench::dim());
                        ui.horizontal_wrapped(|ui|for k in CORE{key_chip(ui,&self.input,k);});
                    }
                    // Keep progress aligned with the board and next-output target.
                    ui.vertical_centered(|ui|{
                        ui.label(RichText::new(format!("Logical outputs seen {}/{} · released {}/{}",
                            targets.iter().filter(|k|self.input.seen(**k)).count(),targets.len(),targets.iter().filter(|k|self.input.released(**k)).count(),targets.len())).color(bench::ink()));
                        if !self.challenge.keys.is_empty(){
                            ui.label(RichText::new(format!("{} · {} duplicate positions",self.challenge.layer,self.challenge.ambiguous_positions())).small().color(bench::dim()));
                            let unmapped=self.challenge.keys.iter().filter(|k|k.logical.is_none()).count();
                            if unmapped>0{ui.label(RichText::new(format!("{unmapped} not individually observable")).small().color(bench::dim()));}
                        }
                    });
                }
                egui::CollapsingHeader::new(RichText::new("Details").small().color(bench::dim())).show(ui,|ui|{
                    ui.label(RichText::new(format!("Max held together {} · held ≥3s {}",self.input.largest_combo,self.input.long_held(now))).small().color(bench::dim()));
                    if self.mode==Mode::Course{ui.label(RichText::new(format!("Released {} · cleared {} · course bumps {}",CORE.iter().filter(|k|self.input.released(**k)).count(),CORE.iter().filter(|k|self.input.cleared(**k)).count(),self.course.bumps)).small().color(bench::dim()));}
                    ui.label(RichText::new("Only the focused window receives OS logical output. Other keyboards can produce the same output; duplicate positions, modifier sides and layer or macro actions cannot be distinguished. No text or event history saved.").small().color(bench::dim()));
                });
                if self.active||(self.mode==Mode::Course&&self.menu==Menu::Complete&&self.celebration<1.8){ctx.request_repaint_after(std::time::Duration::from_millis(16));}
            });
        });
        close
    }
}
fn challenge_board(p:&egui::Painter,rect:Rect,c:&Challenge,input:&InputTracker){
    let shapes:Vec<_>=c.keys.iter().filter_map(|k|k.shape.map(|s|(k,s))).collect();
    if shapes.is_empty()||shapes.len()!=c.keys.len(){
        p.text(rect.center(),Align2::CENTER_CENTER,"Board geometry unavailable",bench::mono(12.),bench::dim());return
    }
    let mut bounds=Rect::NOTHING;for (k,a) in &shapes{for point in a.iter().chain(k.shape2.iter().flatten()){bounds.extend_with(*point);}}
    if let Some(case)=&c.case_outline{for point in case{bounds.extend_with(*point);}}
    let scale=((rect.width()-20.).max(1.)/bounds.width().max(0.1)).min((rect.height()-12.).max(1.)/bounds.height().max(0.1));
    if !scale.is_finite()||scale<=0.{return}
    let origin=rect.center()-bounds.center().to_vec2()*scale;
    let map=|point:Pos2|origin+point.to_vec2()*scale;
    if let Some(case)=&c.case_outline{p.add(Shape::closed_line(case.iter().copied().map(map).collect(),Stroke::new(1.4,bench::key_edge())));}
    let counts=c.multiplicity();
    for (k,shape) in shapes{
        let ambiguous=k.logical.is_some_and(|v|counts.get(&v).copied().unwrap_or(0)>1);
        let seen=!ambiguous&&k.logical.is_some_and(|v|input.seen(v));
        let held=!ambiguous&&k.logical.is_some_and(|v|input.down(v));
        let (fill,edge,ink)=if ambiguous{(bench::key(),bench::cyan(),bench::dim())}
            else if held{(bench::accent(),bench::accent(),bench::accent_ink())}
            else if seen{(bench::accent_fill(),bench::accent(),bench::accent())}
            else if k.logical.is_none(){(bench::case(),bench::etch_color(),bench::dim())}
            else{(bench::key(),bench::key_edge(),bench::ink())};
        for points in std::iter::once(shape).chain(k.shape2){
            let center=points.iter().fold(Vec2::ZERO,|a,p|a+p.to_vec2())/4.;
            let pts=points.map(|point|map((center+(point.to_vec2()-center)*0.88).to_pos2())).to_vec();
            p.add(Shape::convex_polygon(pts,fill,Stroke::new(1.,edge)));
        }
        let center=shape.iter().fold(Vec2::ZERO,|a,p|a+p.to_vec2())/4.;
        let label=portable::compact(&k.label);
        let size=(scale*0.23).clamp(6.,18.).min((scale*0.8/(label.chars().count().max(1) as f32*0.6)).max(5.));
        p.text(map(center.to_pos2()),Align2::CENTER_CENTER,label,bench::mono_bold(size),ink);
        if ambiguous{p.text(map(shape[1])+Vec2::new(-3.,3.),Align2::RIGHT_TOP,"?",bench::mono_bold(9.),bench::cyan());}
    }
}
fn key_chip(ui:&mut egui::Ui,i:&InputTracker,k:Logical){
    let (rect,_)=ui.allocate_exact_size(Vec2::new(82.,36.),Sense::hover());
    let color=if i.down(k){bench::accent()}else if i.seen(k){bench::ink()}else{bench::dim()};
    let p=ui.painter_at(rect);p.rect_filled(rect,6.,if i.seen(k){bench::raised()}else{bench::case()});
    p.rect_stroke(rect,6.,Stroke::new(1.0_f32,color),StrokeKind::Inside);
    p.text(rect.center_top()+Vec2::new(0.,10.),Align2::CENTER_CENTER,k.name(),bench::mono_bold(12.),color);
    let note=if i.down(k){"held"}else if i.released(k){"release ✓"}else if i.cleared(k){"cleared"}else if i.seen(k){"seen"}else{"—"};
    p.text(rect.center_bottom()-Vec2::new(0.,8.),Align2::CENTER_CENTER,note,bench::mono(9.),color);
}
fn draw_menu(ui:&mut egui::Ui,p:&egui::Painter,r:Rect,menu:Menu,selected:usize,focused:bool)->Option<MenuAction>{
    let choices=menu.choices();if choices.is_empty(){return None}
    let w=(r.width()-22.).min(342.);let h=94.+choices.len() as f32*29.;
    let card=Rect::from_center_size(r.center(),Vec2::new(w,h));
    p.rect_filled(card,12.,bench::plate_color());
    p.rect_stroke(card,12.,Stroke::new(1.5_f32,if menu==Menu::Complete{bench::accent()}else{bench::dim()}),StrokeKind::Inside);
    let title=match menu{Menu::Title=>"KEY COURSE",Menu::Paused=>"PAUSED",Menu::Complete=>"COURSE COMPLETE!",Menu::Playing=>""};
    p.text(card.center_top()+Vec2::new(0.,16.),Align2::CENTER_TOP,title,bench::display(21.),bench::accent());
    p.text(card.center_top()+Vec2::new(0.,43.),Align2::CENTER_TOP,match menu{Menu::Title=>"Jump · crouch · climb · open both gates",Menu::Paused=>"Inputs released. Pick up where you left off.",Menu::Complete=>"Two gates cleared — nice run!",_=>""},bench::mono(11.),bench::ink());
    let mut chosen=None;
    // Overlay widgets must not move the parent layout cursor behind the canvas.
    let mut menu_ui=ui.new_child(egui::UiBuilder::new().id_salt("key-course-menu-overlay").max_rect(card));
    for (i,(action,label)) in choices.iter().enumerate(){
        let rr=Rect::from_center_size(Pos2::new(card.center().x,card.top()+70.+i as f32*29.),Vec2::new(w-30.,25.));
        let chosen_here=focused&&i==selected;
        let button=egui::Button::new(RichText::new(if chosen_here{format!("›  {label}")}else{label.to_string()}).color(if chosen_here{bench::accent()}else{bench::ink()})).fill(if chosen_here{bench::raised()}else{bench::case()}).stroke(Stroke::new(1.0_f32,if chosen_here{bench::accent()}else{bench::dim()}));
        if menu_ui.put(rr,button).clicked(){chosen=Some(*action);}
    }
    p.text(card.center_bottom()-Vec2::new(0.,8.),Align2::CENTER_BOTTOM,if focused{"W/S or ↑/↓ select · Enter · Esc"}else{"Click to focus · or choose a button"},bench::mono(10.),bench::dim());
    chosen
}
fn draw_confetti(p:&egui::Painter,r:Rect,t:f32){
    let colors=[bench::accent(),Color32::from_rgb(235,182,87),Color32::from_rgb(96,211,211),Color32::from_rgb(244,141,191),Color32::from_rgb(194,174,246)];
    // Deterministic bounded animation only, no input/event history or RNG state.
    for j in 0..56{
        let f=j as f32;
        let x=r.left()+r.width()*(((j*37)%59)as f32/59.)+(f*1.7+t*5.).sin()*27.*t;
        let y=r.top()-((j*23)%101)as f32+70.*t+85.*t*t;
        if y>r.bottom()||x<r.left()||x>r.right(){continue}
        let angle=f*1.25+t*(2.+(j%4)as f32);
        let center=Pos2::new(x,y);
        let axis=Vec2::new(angle.cos(),angle.sin())*(3.+(j%4)as f32);
        p.line_segment([center-axis,center+axis],Stroke::new(3.0_f32,colors[j%colors.len()]));
    }
}
fn draw_course(p:&egui::Painter,r:Rect,c:&Course){
    let scale=((r.width()-24.)/WIDTH).min((r.height()-46.)/235.).max(0.10);
    let left=r.center().x-WIDTH*scale/2.;let ground=r.bottom()-30.;
    let pt=|x:f32,y:f32|Pos2::new(left+x*scale,ground-y*scale);
    let box_at=|x,y,w,h|Rect::from_min_max(pt(x,y+h),pt(x+w,y));
    p.line_segment([pt(0.,0.),pt(WIDTH,0.)],Stroke::new(2.0_f32,bench::dim()));
    for b in BLOCKS {
        let color=if b.gate==1{bench::warning()}else if b.gate==2{bench::cyan()}else{bench::raised()};
        let rr=box_at(b.x,b.y,b.w,b.h);
        if c.solid(b){p.rect_filled(rr,3.,color);}else{p.rect_stroke(rr,3.,Stroke::new(1.0_f32,color),StrokeKind::Inside);}

        if b.gate==3{
            p.text(pt(b.x+b.w/2.,213.),Align2::CENTER_BOTTOM,if c.ladder_complete(){"LADDER COMPLETE"}else{"CLIMB FIRST"},bench::mono_bold(10.),if c.ladder_complete(){bench::accent()}else{bench::dim()});
        }else if b.gate==0{
            p.text(pt(b.x+b.w/2.,b.y+b.h+12.),Align2::CENTER_BOTTOM,b.label,bench::mono_bold(11.),bench::dim());
        }else{
            let key=Rect::from_center_size(pt(b.x+b.w/2.,177.),Vec2::new(29.,27.));
            p.rect_filled(key,5.,bench::case());
            p.rect_stroke(key,5.,Stroke::new(if c.near_gate()==Some(b.gate){3.0_f32}else{1.5_f32},color),StrokeKind::Inside);
            p.text(key.center(),Align2::CENTER_CENTER,if c.solid(b){b.label}else{"✓"},bench::display(19.),color);
            p.text(pt(b.x+b.w/2.,213.),Align2::CENTER_BOTTOM,if c.solid(b){format!("PRESS [{}]",b.gate)}else{format!("GATE {} OPEN",b.gate)},bench::mono_bold(12.),color);
        }
    }
    for x in [520.,555.] {p.line_segment([pt(x,0.),pt(x,92.)],Stroke::new(2.0_f32,bench::dim()));}
    for rung in 1..=4 {
        let y=rung as f32*23.;
        let color=if c.ladder_up>=rung{bench::accent()}else{bench::dim()};
        p.line_segment([pt(520.,y),pt(555.,y)],Stroke::new(2.5_f32,color));
        p.circle_filled(pt(516.,y),2.5, color);
        p.circle_filled(pt(559.,y),2.5,if c.ladder_down>=5-rung{bench::cyan()}else{bench::dim()});
    }
    let ladder_text=if c.ladder_complete(){"LADDER ✓"}else if c.ladder_up==4{"S · DESCEND"}else{"W · CLIMB"};
    p.text(pt(537.,104.),Align2::CENTER_BOTTOM,ladder_text,bench::mono_bold(10.),if c.ladder_complete(){bench::accent()}else{bench::ink()});
    let rr=box_at(c.x,c.y,BODY_WIDTH,c.height);p.rect_filled(rr,4.,bench::accent());
    p.circle_filled(Pos2::new(rr.right()-6.*scale,rr.top()+9.*scale),2.8*scale,bench::accent_ink());
    p.line_segment([pt(WIDTH-8.,0.),pt(WIDTH-8.,80.)],Stroke::new(2.0_f32,bench::accent()));
    p.text(pt(WIDTH-16.,90.),Align2::RIGHT_BOTTOM,"FINISH",bench::mono_bold(10.),bench::accent());

    p.text(Pos2::new(r.left()+10.,r.top()+10.),Align2::LEFT_TOP,format!("{}%  ·  Ladder {}/8  ·  Gates {}/2",((c.x/(WIDTH-BODY_WIDTH))*100.) as u32,c.ladder_up+c.ladder_down,(c.opened&0b110).count_ones()),bench::mono(12.),bench::ink());
    let prompt=match c.feedback{
        Some(GateFeedback::Open(g))=>format!("Gate {g} opened! Keep moving →"),
        Some(GateFeedback::Wrong(g))=>format!("Wrong key — press [{g}] here"),
        Some(GateFeedback::TooFar(g))=>format!("Gate {g}: move closer, then press [{g}]"),
        None=>if c.x+BODY_WIDTH>510.&&!c.ladder_complete(){if c.ladder_up<4{"Hold W · climb all four rungs".into()}else{"Hold S · descend all four rungs".into()}}else{c.near_gate().map(|g|format!("Gate {g} · PRESS [{g}] to open")).unwrap_or_default()}
    };
    if !prompt.is_empty(){p.text(Pos2::new(r.center().x,r.top()+15.),Align2::CENTER_TOP,prompt,bench::mono_bold(13.),bench::accent());}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn challenge_board_height_uses_desktop_space_and_remains_scrollable(){
        assert_eq!(challenge_canvas_height(1248.,900.,true),540.);
        assert_eq!(challenge_canvas_height(688.,600.,true),344.);
        assert_eq!(challenge_canvas_height(420.,340.,true),200.);
        assert_eq!(challenge_canvas_height(1248.,900.,false),106.);
    }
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
        a.ladder_up=4;a.ladder_down=4;a.x=760.;a.y=0.;a.vy=0.;for _ in 0..80{a.tick(STEP,Drive{right:true,gate:Some(1),..Drive::default()});}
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
    #[test]fn snappy_jump_is_bounded_and_gate_needs_local_fresh_press(){
        let mut c=Course::default();let mut peak=0.;let mut frames=0;
        c.tick(STEP,Drive{jump:true,..Drive::default()});
        while !c.grounded()&&frames<120{peak=f32::max(peak,c.y);c.tick(STEP,Drive::default());frames+=1;}
        assert!((65.0..80.0).contains(&peak),"{peak}");assert!((60..=70).contains(&frames),"{frames}");assert_eq!(c.y,0.);
        c.press_gate(1);assert_eq!(c.feedback,Some(GateFeedback::TooFar(1)));assert_eq!(c.opened,0);
        c.ladder_up=4;c.ladder_down=4;c.x=760.;c.press_gate(2);assert_eq!(c.feedback,Some(GateFeedback::Wrong(1)));assert_eq!(c.opened,0);
        c.press_gate(1);assert_eq!(c.feedback,Some(GateFeedback::Open(1)));assert_eq!(c.opened,2);
        c.press_gate(2);assert_eq!(c.opened,2);c.x=970.;c.press_gate(2);assert_eq!(c.opened,6);
        c.x=WIDTH-BODY_WIDTH-10.;c.tick(STEP,Drive::default());assert!(c.done);
    }
    #[test]fn auto_start_is_explicit_transition_not_focus_loss_resume(){
        let mut g=GameView::default();assert!(g.start_requested&&!g.active&&g.menu==Menu::Playing);
        g.start_requested=false;g.active=true;g.input.start(&set(&[]));
        g.pause("Input cleared · focus lost");assert!(!g.start_requested&&!g.active&&!g.input.active);
        g.begin_mode(Mode::Challenge);assert!(g.start_requested&&!g.active&&g.mode==Mode::Challenge);
        g.pause("Window unfocused · resume");assert!(!g.start_requested&&!g.active);
        g.request_resume();assert!(g.start_requested&&!g.active);
    }
    #[test]fn ladder_requires_grounded_w_then_s_and_never_jump_bypass(){
        let mut c=Course::default();c.x=565.;c.y=35.;c.vy=0.;
        for _ in 0..10{c.tick(STEP,Drive{up:true,..Drive::default()});}
        assert_eq!(c.ladder_up,0,"airborne W is not a rung proof");
        c.y=0.;c.vy=0.;
        for _ in 0..110{c.tick(STEP,Drive{up:true,..Drive::default()});}
        assert_eq!(c.ladder_up,4);assert_eq!(c.ladder_down,0);assert!(c.solid(BLOCKS[3])||!c.ladder_complete());
        for _ in 0..100{c.tick(STEP,Drive{right:true,jump:true,..Drive::default()});}
        assert_eq!(c.ladder_down,0);assert!(!c.ladder_complete());assert_eq!(c.y,92.);
        c.pause();for _ in 0..110{c.tick(STEP,Drive{down:true,..Drive::default()});}
        assert!(c.ladder_complete());assert_eq!(c.y,0.);
    }
    #[test]fn menu_replay_w_s_enter_esc_and_release_survive_local_transitions(){
        let mut g=GameView::default();assert!(g.start_requested&&g.menu==Menu::Playing);g.menu=Menu::Title;g.start_requested=false;let w=Logical::Key(Key::W);let s=Logical::Key(Key::S);let e=Logical::Key(Key::Enter);let esc=Logical::Key(Key::Escape);
        g.input.start(&set(&[]));
        for (k,t) in [(s,0.),(w,1.)]{
            g.input.frame(true,t,&set(&[k]),&[(k,true,false)]);
            assert_eq!(menu_command(g.menu,&mut g.menu_selected,&g.input.fresh),None);
            g.input.frame(true,t+0.1,&set(&[]),&[(k,false,false)]);
        }
        assert_eq!(g.menu_selected,0);assert!(g.input.released(w)&&g.input.released(s));
        g.input.frame(true,2.,&set(&[e]),&[(e,true,false)]);
        let action=menu_command(g.menu,&mut g.menu_selected,&g.input.fresh).unwrap();assert_eq!(action,MenuAction::Start);
        assert!(!g.menu_action(action,&set(&[e])));assert_eq!(g.menu,Menu::Playing);
        g.input.frame(true,2.1,&set(&[]),&[(e,false,false)]);assert!(g.input.released(e));
        let d=Logical::Key(Key::D);g.input.frame(true,3.,&set(&[d,esc]),&[(d,true,false),(esc,true,false)]);
        g.enter_menu(Menu::Paused,&set(&[d,esc]));assert!(!g.input.down(d));assert!(g.input.cleared(d));assert!(g.input.down(esc));
        g.input.frame(true,3.1,&set(&[]),&[(esc,false,false)]);assert!(g.input.released(esc));
        g.input.frame(true,4.,&set(&[esc]),&[(esc,true,false)]);
        let a=menu_command(g.menu,&mut g.menu_selected,&g.input.fresh).unwrap();assert_eq!(a,MenuAction::Resume);
        g.menu_action(a,&set(&[esc]));assert_eq!(g.menu,Menu::Playing);
        g.enter_menu(Menu::Complete,&set(&[]));assert_eq!(g.celebration,0.);
        assert_eq!(menu_command(g.menu,&mut g.menu_selected,&[e]),Some(MenuAction::Restart));
        let mut item=0;assert_eq!(menu_command(Menu::Title,&mut item,&[esc]),Some(MenuAction::Back));
    }
    #[test]fn full_course_replay_with_both_gates_and_no_simultaneous_wrong_action(){
        let mut g=Course::default();
        for _ in 0..110{g.tick(STEP,Drive{right:true,..Drive::default()});}
        assert!(g.x+BODY_WIDTH<=184.);
        for j in 0..110{g.tick(STEP,Drive{right:true,jump:j==0,..Drive::default()});}
        assert!(g.x>236.&&g.x+BODY_WIDTH<=338.,"{}",g.x);
        for _ in 0..150{g.tick(STEP,Drive{right:true,crouch:true,..Drive::default()});}
        assert!(g.x>432.,"{}",g.x);
        for _ in 0..200{g.tick(STEP,Drive{right:true,..Drive::default()});}
        assert!(g.x+BODY_WIDTH<=590.&&!g.ladder_complete());
        for j in 0..120{g.tick(STEP,Drive{right:true,jump:j%40==0,..Drive::default()});}
        assert!(g.x+BODY_WIDTH<=590.&&!g.ladder_complete(),"jump must not bypass ladder");
        for _ in 0..140{g.tick(STEP,Drive{up:true,..Drive::default()});}
        assert_eq!(g.ladder_up,4);assert_eq!(g.ladder_down,0);assert!(!g.ladder_complete());
        for _ in 0..100{g.tick(STEP,Drive{down:true,..Drive::default()});}
        assert!(g.ladder_complete());
        for _ in 0..200{g.tick(STEP,Drive{right:true,..Drive::default()});}
        assert_eq!(g.near_gate(),Some(1));assert!(g.x+BODY_WIDTH<=790.);
        g.tick(STEP,Drive{gate:Some(1),..Drive::default()});
        for _ in 0..150{g.tick(STEP,Drive{right:true,..Drive::default()});}
        assert_eq!(g.near_gate(),Some(2));assert!(g.x+BODY_WIDTH<=990.);
        g.tick(STEP,Drive{gate:Some(2),..Drive::default()});
        for _ in 0..150{g.tick(STEP,Drive{right:true,..Drive::default()});}
        assert!(g.done);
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
        assert_eq!(c.keys[0].logical,c.keys[1].logical);assert_eq!(c.ambiguous_positions(),2);assert_eq!(c.keys[3].label,"MO1");assert_eq!(c.keys[3].logical,None);
    }
    #[test]fn only_known_direct_outputs_not_matrix_claim(){
        let v=serde_json::json!({"Single":{"Key":{"Hid":"Kc1"}}});assert_eq!(direct_logical(&v),Some(Logical::Key(Key::Num1)));
        assert_eq!(direct_logical(&serde_json::json!({"Single":{"Key":{"Hid":"Escape"}}})),Some(Logical::Key(Key::Escape)));
        assert_eq!(direct_logical(&serde_json::json!({"TapHold":[{"Key":{"Hid":"A"}},{"LayerOn":1},0]})),None);
        assert_eq!(direct_logical(&serde_json::json!({"Single":{"Modifier":{"left_ctrl":true,"right_ctrl":false}}})),Some(Logical::Ctrl));
        assert_eq!(direct_logical(&serde_json::json!({"Single":{"Modifier":{"left_ctrl":true,"left_shift":true}}})),None);
    }
}
