//! Native visual fixture; deliberately no device, socket, subprocess or OS I/O.
#[path="../src/editor_state.rs"]
mod editor_state;
use editor_state::{Editor,Selection,Session,Position,Phase,BoundReply,hid,ORDINARY};
use eframe::egui::{self,Align2,Color32,FontId,RichText,Stroke,Vec2};
use serde_json::{Value,json};
use std::time::Instant;

const BG:Color32=Color32::from_rgb(17,19,22);
const PANEL:Color32=Color32::from_rgb(28,31,35);
const CARD:Color32=Color32::from_rgb(36,40,44);
const BORDER:Color32=Color32::from_rgb(63,68,72);
const INK:Color32=Color32::from_rgb(232,234,231);
const MUTED:Color32=Color32::from_rgb(149,159,163);
const ACCENT:Color32=Color32::from_rgb(213,242,90);
const ERR:Color32=Color32::from_rgb(255,151,126);

fn mock_selection()->Selection{
    Selection{session:Session{socket:"/fixture/not-a-real-socket".into(),product:"shortblock-demo".into(),
        serial:"rynk:fixture-demo".into(),vendor_id:0x4c4b,product_id:0x4643,
        instance:"0123456789abcdef0123456789abcdef".into(),generation:1},
        layout_revision:1,capture_id:1,position:Position{layer:2,row:1,col:2},
        old:hid("A").unwrap(),rows:3,cols:5,layers:4,
        in_default_physical_layout:true,physical_positions:vec![(0,1),(0,2),(0,4),(1,1),(1,2)],locked:true,unlocking:false,guarded_single_hid_enabled:true}
}
fn reply(s:&Selection,id:u64,value:Value)->BoundReply{
    serde_json::from_value(json!({"session":s.session,"capture_id":s.capture_id,"request_id":id,"result":value})).expect("fixture envelope")
}
fn pos(s:&Selection)->Value{json!({"layer":s.position.layer,"row":s.position.row,"col":s.position.col})}
fn label(name:&str)->String{
    match name{
        "Enter"=>"Enter".into(),"Backspace"=>"Backspace".into(),"Escape"=>"Esc".into(),
        "Space"=>"Space".into(),"LeftBracket"=>"[".into(),"RightBracket"=>"]".into(),
        "Backslash"=>"\\".into(),"Semicolon"=>";".into(),"Quote"=>"'".into(),"Grave"=>"`".into(),
        "Comma"=>",".into(),"Dot"=>".".into(),"Slash"=>"/".into(),"Minus"=>"-".into(),"Equal"=>"=".into(),
        "Left"=>"Left".into(),"Right"=>"Right".into(),"Up"=>"Up".into(),"Down"=>"Down".into(),
        v if v.starts_with("Kc")=>v[2..].into(),v=>v.into(),
    }
}
fn choices()->Vec<String>{
    let mut keys:Vec<String>=(b'A'..=b'Z').map(|n|(n as char).to_string()).collect();
    keys.extend((0..=9).map(|n|format!("Kc{n}")));
    keys.extend(ORDINARY.iter().map(|s|s.to_string()));keys
}
struct Fixture{
    editor:Editor,selection:Selection,candidate:String,search:String,clock:Instant,
    mock_apply_id:Option<u64>,simulate_uncertain:bool,open:bool,
}
impl Fixture{
    fn new(state:&str)->Self{
        let mut s=Self{editor:Editor::default(),selection:mock_selection(),candidate:"B".into(),search:String::new(),
            clock:Instant::now(),mock_apply_id:None,simulate_uncertain:false,open:true};
        if matches!(state,"preview"|"applying"|"complete"|"uncertain"){s.check();}
        if matches!(state,"applying"|"complete"|"uncertain"){s.confirm();}
        if state=="complete"{s.mock_receipt(false);}
        if state=="uncertain"{s.mock_receipt(true);}
        s
    }
    fn now(&self)->u64{self.clock.elapsed().as_millis().try_into().unwrap_or(u64::MAX)}
    fn check(&mut self){
        let now=self.now();
        if let Ok(i)=self.editor.request_preview(self.selection.clone(),&self.candidate,now){
            let v=json!({"ok":true,"stage":"preview","token":"abc-1","expires_in_seconds":60,
                "position":pos(&self.selection),"old_action":self.selection.old,"new_action":i.candidate,
                "challenge":[[0,1],[0,4]],"write_attempted":false});
            let reply_now=self.now();
            self.editor.accept_preview(&reply(&self.selection,i.request_id,v),Some(&self.selection),reply_now);
        }
    }
    fn confirm(&mut self){
        let now=self.now();
        if let Ok(a)=self.editor.confirm(Some(&self.selection),now){self.mock_apply_id=Some(a.request_id);}
    }
    fn mock_receipt(&mut self,uncertain:bool){
        let Some(id)=self.mock_apply_id.take()else{return};
        if uncertain{self.editor.abandon();return}
        let new=hid(&self.candidate).expect("allowlisted fixture choice");
        let v=json!({"ok":true,"stage":"apply","position":pos(&self.selection),"old_action":self.selection.old,
            "new_action":new,"write_attempted":true,"readback_action":new,
            "persistence":"acknowledged_and_read_back","lock_verified":true,"error":null});
        self.editor.accept_apply(&reply(&self.selection,id,v));
    }
    fn reset(&mut self){
        // Synthetic fresh locked capture, never an actual device read.
        self.selection.layout_revision+=1;self.selection.capture_id+=1;
        if matches!(self.editor.phase(),Phase::Complete){self.selection.old=hid(&self.candidate).unwrap();}
        if self.editor.reset_after_refresh(&self.selection).is_ok(){
            self.search.clear();
            self.candidate=if self.selection.old==hid("B").unwrap(){"C".into()}else{"B".into()};
        }
        self.mock_apply_id=None;
    }
}
fn panel(ui:&mut egui::Ui,fill:Color32,body:impl FnOnce(&mut egui::Ui)){
    egui::Frame::new().fill(fill).stroke(Stroke::new(1.,BORDER)).inner_margin(egui::Margin::same(14))
        .corner_radius(8).show(ui,body);
}
fn small(ui:&mut egui::Ui,text:impl Into<String>){ui.label(RichText::new(text.into()).size(13.).color(MUTED));}
fn title(ui:&mut egui::Ui,text:&str){ui.label(RichText::new(text).size(27.).strong().color(INK));}
fn button(ui:&mut egui::Ui,text:&str,enabled:bool,primary:bool)->bool{
    let b=egui::Button::new(RichText::new(text).size(15.).strong().color(if primary&&enabled{BG}else{INK}))
        .fill(if primary&&enabled{ACCENT}else{CARD})
        .min_size(Vec2::new(0.,40.)).stroke(Stroke::new(1.,if primary&&enabled{ACCENT}else{BORDER}));
    ui.add_enabled(enabled,b).clicked()
}
fn cap(ui:&mut egui::Ui,name:&str,chosen:bool){
    let (rect,_)=ui.allocate_exact_size(Vec2::new(88.,70.),egui::Sense::hover());
    ui.painter().rect_filled(rect,10.,if chosen{Color32::from_rgb(61,71,35)}else{CARD});
    ui.painter().rect_stroke(rect,10.,Stroke::new(1.5,if chosen{ACCENT}else{BORDER}),egui::StrokeKind::Inside);
    let text=label(name);let size=if text.chars().count()>5{12.}else if text.chars().count()>3{18.}else{31.};
    ui.painter().text(rect.center(),Align2::CENTER_CENTER,text,FontId::proportional(size),if chosen{ACCENT}else{INK});
}
fn mini_keyboard(ui:&mut egui::Ui,challenge:bool){
    ui.vertical(|ui|{
    let names=[["Q","W","E","R","P"],["S","D","A","F","G"],["Z","X","C","V","B"]];
    for (r,row) in names.iter().enumerate(){
        ui.horizontal(|ui|{
            for (c,name) in row.iter().enumerate(){
                let selected=(r,c)==(1,2);
                let marked=challenge&&((r,c)==(0,1)||(r,c)==(0,4));
                let (rect,_)=ui.allocate_exact_size(Vec2::new(48.,39.),egui::Sense::hover());
                ui.painter().rect_filled(rect,6.,if marked{ACCENT}else if selected{Color32::from_rgb(58,67,36)}else{CARD});
                ui.painter().rect_stroke(rect,6.,Stroke::new(1.,if marked||selected{ACCENT}else{BORDER}),egui::StrokeKind::Inside);
                ui.painter().text(rect.center(),Align2::CENTER_CENTER,*name,FontId::proportional(16.),if marked{BG}else{INK});
            }
        });
    }
    });
}
fn change_arrow(ui:&mut egui::Ui){
    let (r,_)=ui.allocate_exact_size(Vec2::new(42.,70.),egui::Sense::hover());
    let c=r.center();let stroke=Stroke::new(2.,MUTED);
    ui.painter().line_segment([c-Vec2::new(14.,0.),c+Vec2::new(13.,0.)],stroke);
    ui.painter().line_segment([c+Vec2::new(5.,-7.),c+Vec2::new(13.,0.)],stroke);
    ui.painter().line_segment([c+Vec2::new(5.,7.),c+Vec2::new(13.,0.)],stroke);
}
fn receipt_check(ui:&mut egui::Ui,text:&str){
    ui.horizontal(|ui|{
        let (r,_)=ui.allocate_exact_size(Vec2::new(24.,24.),egui::Sense::hover());
        let c=r.center();let stroke=Stroke::new(2.,ACCENT);
        ui.painter().circle_stroke(c,9.,Stroke::new(1.,ACCENT));
        ui.painter().line_segment([c+Vec2::new(-4.,0.),c+Vec2::new(-1.,3.)],stroke);
        ui.painter().line_segment([c+Vec2::new(-1.,3.),c+Vec2::new(5.,-4.)],stroke);
        ui.label(RichText::new(text).color(ACCENT).strong().size(17.));
    });
}
impl eframe::App for Fixture{
    fn update(&mut self,ctx:&egui::Context,_:&mut eframe::Frame){
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        egui::TopBottomPanel::top("mock-header").frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(18))).show(ctx,|ui|{
            ui.horizontal(|ui|{
                ui.label(RichText::new("tmk.").strong().size(27.).color(ACCENT));
                ui.label(RichText::new("DEVICE WORKBENCH").strong().size(16.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    ui.label(RichText::new("NATIVE UI FIXTURE  /  NO DEVICE").strong().color(ERR));
                });
            });
        });
        egui::SidePanel::left("mock-side").exact_width(222.).frame(egui::Frame::new().fill(PANEL).inner_margin(egui::Margin::same(18))).show(ctx,|ui|{
            small(ui,"01 / SELECTED BOARD");
            ui.add_space(12.);
            ui.heading("shortblock-demo");
            ui.label(RichText::new("rynk:fixture-demo").monospace().size(13.).color(MUTED));
            small(ui,"USB · simulated only");
            ui.add_space(20.);
            ui.separator();
            small(ui,"No physical keyboard, no owner socket, no firmware writes.");
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::same(28))).show(ctx,|ui|{
            title(ui,"shortblock-demo");
            small(ui,"Fixture overview · layer 2 preview");
            ui.add_space(22.);
            ui.label(RichText::new("02 / KEYMAP").strong().small().color(MUTED));
            mini_keyboard(ui,false);
            ui.add_space(15.);
            panel(ui,PANEL,|ui|{
                ui.label(RichText::new("A · L2 Navigation · Row 1 / Col 2").strong().color(ACCENT));
                small(ui,"Illustrative matrix, not an actual layout export.");
                if !self.open&&button(ui,"Open fixture editor",true,false){self.open=true;}
            });
        });
        if !self.open{return}
        // Egui's actual modal intercepts backdrop input, not a drawn mockup.
        let response=egui::Modal::new(egui::Id::new("fixture-editor"))
            .backdrop_color(Color32::from_black_alpha(155))
            .frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.,BORDER))
                .corner_radius(14).inner_margin(egui::Margin::same(24)))
            .show(ctx,|ui|{
                ui.set_width(650.);ui.set_max_width(650.);
                let phase=self.editor.phase().clone();
                ui.horizontal(|ui|{
                    ui.label(RichText::new("GUARDED EDIT  /  FIXTURE").size(12.).strong().color(ACCENT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        ui.label(RichText::new("SIMULATED · NO WRITE").size(12.).strong().color(ERR));
                    });
                });
                ui.add_space(8.);
                title(ui,match &phase{Phase::Ready(_)=>"Review one key",Phase::Applying(_)=>"Hold the challenge keys",
                    Phase::Complete=>"Change verified",Phase::Uncertain(_)=>"Outcome unknown",
                    Phase::Rejected(_)=>"Change refused",Phase::Stale(_)=>"Preview expired",_=>"Edit one key"});
                small(ui,"shortblock-demo  /  rynk:fixture-demo  /  USB (fixture)");
                ui.add_space(2.);
                ui.label(RichText::new(format!("L2  NAVIGATION     ·     Row 1 / Col 2     ·     Physical key {}",editor_state::exact_hid(&self.selection.old).unwrap_or("No"))).monospace().size(13.).color(INK));
                ui.add_space(14.);
                panel(ui,CARD,|ui|{
                    ui.horizontal(|ui|{
                        ui.vertical(|ui|{
                            small(ui,"CURRENT ACTION");cap(ui,editor_state::exact_hid(&self.selection.old).unwrap_or("No"),false);
                        });
                        ui.add_space(12.);change_arrow(ui);ui.add_space(12.);
                        ui.vertical(|ui|{small(ui,"PROPOSED ACTION");cap(ui,&self.candidate,true);});
                        ui.add_space(16.);
                        ui.vertical(|ui|{
                            ui.label(RichText::new("Single HID key").strong().color(INK));
                            small(ui,"No macros, layers or modifiers.");
                            ui.set_max_width(290.);
                            small(ui,"The target is pinned to this board and coordinate.");
                        });
                    });
                });
                ui.add_space(16.);
                match phase {
                    Phase::Idle=>{
                        ui.label(RichText::new("CHOOSE THE REPLACEMENT").size(12.).strong().color(MUTED));
                        ui.add_space(6.);
                        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search letters, digits or key names").desired_width(620.));
                        let q=self.search.trim().to_ascii_lowercase();
                        let mut list=choices();if q.is_empty(){list=vec!["B","C","D","E","F","Enter","Space","Backspace","Left","Right","Up","Down"].into_iter().map(str::to_owned).collect();}
                        let list:Vec<_>=list.into_iter().filter(|n|q.is_empty()||n.to_ascii_lowercase().contains(&q)||label(n).to_ascii_lowercase().contains(&q)).take(20).collect();
                        ui.add_space(7.);
                        ui.horizontal_wrapped(|ui|{
                            for n in list{
                                if ui.add_enabled(hid(&n).as_ref()!=Some(&self.selection.old),
                                  egui::Button::new(label(&n)).selected(self.candidate==n).min_size(Vec2::new(48.,33.))).clicked(){self.candidate=n;}
                            }
                        });
                        ui.add_space(10.);
                        small(ui,"Checking a change never unlocks the keyboard or writes a key.");
                        ui.add_space(14.);
                        ui.horizontal(|ui|{
                            if button(ui,"Close fixture",true,false){self.open=false;}
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                if button(ui,"Check change",true,true){self.check();}
                            });
                        });
                    }
                    Phase::Waiting(_)=>{small(ui,"Checking the owner and current action; no write requested.");}
                    Phase::Ready(c)=>{
                        ui.horizontal(|ui|{
                            ui.label(RichText::new("PHYSICAL CHALLENGE").size(12.).strong().color(MUTED));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                let remaining=c.expires_at_ms.saturating_sub(self.now()).div_ceil(1000);
                                ui.label(RichText::new(format!("Expires in {remaining}s")).monospace().color(ACCENT));
                            });
                        });
                        ui.add_space(6.);
                        ui.columns(2,|columns|{
                            mini_keyboard(&mut columns[0],true);
                            let ui=&mut columns[1];
                            ui.label(RichText::new("W + P").strong().size(26.).color(ACCENT));
                            small(ui,"Row 0 / Col 1 and Row 0 / Col 4");
                            small(ui,"Hold both keys after confirming.");
                            small(ui,"The owner checks the physical challenge, writes once, reads back and relocks.");
                        });
                        ui.add_space(16.);
                        ui.horizontal(|ui|{
                            if button(ui,"Discard preview",true,false){self.editor.abandon();}
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                let valid=self.now()<c.expires_at_ms;
                                if button(ui,"Confirm & hold keys",valid,true){self.confirm();}
                            });
                        });
                    }
                    Phase::Applying(_)=>{
                        ui.label(RichText::new("W + P  ·  Row 0 / Col 1 and Row 0 / Col 4").strong().size(22.).color(ACCENT));
                        ui.add_space(6.);mini_keyboard(ui,true);
                        ui.add_space(8.);ui.label("Waiting for physical challenge, single write, exact readback and relock.");
                        small(ui,"In a real session, keep the owner running. Here all receipts are mocked.");
                        ui.add_space(12.);
                        ui.checkbox(&mut self.simulate_uncertain,"Simulate interrupted receipt");
                        if button(ui,"Simulate owner receipt",true,true){self.mock_receipt(self.simulate_uncertain);}
                    }
                    Phase::Complete=>{
                        receipt_check(ui,"Change acknowledged");
                        receipt_check(ui,"Exact action read back");
                        receipt_check(ui,"Lock verified");
                        ui.add_space(8.);small(ui,"This mock receipt does not establish persistence after reboot.");
                        ui.add_space(14.);
                        if button(ui,"Simulate fresh layout",true,true){self.reset();}
                    }
                    Phase::Uncertain(message)=>{
                        ui.label(RichText::new("Do not retry this edit.").strong().size(18.).color(ERR));
                        ui.label(message);ui.add_space(6.);
                        small(ui,"Reconnect the same board, read the keymap and verify its lock. No success claimed.");
                        ui.add_space(14.);
                        if button(ui,"Simulate verified reconnect",true,true){self.reset();}
                    }
                    Phase::Rejected(message)|Phase::Stale(message)=>{
                        ui.label(RichText::new(message).color(ERR));small(ui,"Fresh locked layout required before another edit.");
                        ui.add_space(12.);
                        if button(ui,"Simulate fresh layout",true,true){self.reset();}
                    }
                }
                ui.add_space(12.);ui.separator();
                small(ui,"NATIVE FIXTURE ONLY · Uses the offline editor state and synthetic owner envelopes. No socket or keyboard access.");
        });
        if response.should_close()&&!matches!(self.editor.phase(),Phase::Applying(_)){
            self.editor.abandon();self.open=false;
        }
    }
}
fn main()->eframe::Result<()>{
    let state=std::env::args().nth(1).unwrap_or_else(||"choose".into());
    assert!(matches!(state.as_str(),"choose"|"preview"|"applying"|"complete"|"uncertain"),"fixture state");
    let options=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([1180.,820.]).with_min_inner_size([900.,720.]),..Default::default()};
    eframe::run_native("TMK · Guarded Editor Fixture",options,Box::new(move|cc|{
        let mut visuals=egui::Visuals::dark();visuals.override_text_color=Some(INK);visuals.panel_fill=BG;
        visuals.widgets.inactive.bg_fill=CARD;visuals.selection.bg_fill=Color32::from_rgb(73,83,39);
        cc.egui_ctx.set_visuals(visuals);
        Ok(Box::new(Fixture::new(&state)))
    }))
}
