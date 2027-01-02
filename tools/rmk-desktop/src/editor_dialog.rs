//! Actual GUI controller for an already explicitly started bound owner.
//! I/O remains in editor_transport + existing worker. No owner start/stop.
use super::{Variant,Keymap,keyboard,hid_label,bench};
use crate::{editor_state::{Editor,Selection,Phase,BoundReply,exact_candidate,exact_hid,ordinary,replacement,candidate_allowed,FRESH_CAPTURE_REQUIRED,ORDINARY},
    editor_transport::Request};
use eframe::egui::{self,Color32,FontId,Align2,RichText,Stroke,Vec2};
use std::time::Instant;

pub enum Action{Send(Request),Refresh,RefreshEditor(Selection),PairedReview(Selection,String),BatchReview(Vec<crate::combo_editor::BatchKey>)}
#[derive(Debug,PartialEq,Eq)]
pub enum OpenError{RefreshRequired,Other(String)}
pub struct Dialog{
    editor:Editor,target:Option<Selection>,layer_name:String,candidate:Option<String>,
    query:String,open:bool,clock:Instant,pending:Option<u64>,note:Option<String>,combo_preserve:bool,batch:Vec<crate::combo_editor::BatchKey>,batch_origin:Option<Selection>,capture:bool,quick_mode:bool,quick_target:bool,practice_context:bool,restore_pending:Option<(crate::combo_editor::Selection,Vec<crate::combo_editor::BatchKey>)>,
}
impl Default for Dialog {
    fn default()->Self{Self{editor:Editor::default(),target:None,layer_name:String::new(),candidate:None,
        query:String::new(),open:false,clock:Instant::now(),pending:None,note:None,combo_preserve:false,batch:vec![],batch_origin:None,capture:true,quick_mode:false,quick_target:false,practice_context:false,restore_pending:None}}
}
impl Dialog{
    fn now(&self)->u64{self.clock.elapsed().as_millis().try_into().unwrap_or(u64::MAX)}
    pub fn target(&self)->Option<&Selection>{self.target.as_ref()}
    pub fn active(&self)->bool{self.open}
    pub fn open(&mut self,target:Selection,layer_name:String)->Result<(),OpenError>{
        if self.open{return Err(OpenError::Other("An edit dialog is already open".into()))}
        if !target.editable(){return Err(OpenError::Other("Read a fresh, locked layout before editing.".into()))}
        if !matches!(self.editor.phase(),Phase::Idle){
            self.editor.reset_after_refresh(&target).map_err(|e|if e==FRESH_CAPTURE_REQUIRED{OpenError::RefreshRequired}else{OpenError::Other(e.into())})?;
        }
        self.target=Some(target);self.layer_name=layer_name;self.candidate=None;self.query.clear();self.combo_preserve=false;self.capture=true;
        self.note=None;self.pending=None;self.open=true;Ok(())
    }
    #[cfg(test)]
    pub(crate) fn discard_fixture_preview(&mut self,live:&Selection){
        self.candidate=Some("B".into());
        assert!(matches!(self.request_preview(Some(live)),Some(Action::Send(Request::Preview(_)))));
        assert!(self.close());
    }
    pub(crate) fn draft_map(&self,map:&Keymap)->Option<Keymap>{batch_map(map,&self.batch)}
    pub fn has_batch(&self)->bool{!self.batch.is_empty()||self.restore_pending.is_some()}
    pub fn clear_batch(&mut self){self.batch.clear();self.batch_origin=None;self.quick_target=false;self.quick_mode=false;self.restore_pending=None;}
    pub fn queue_restore(&mut self,old:crate::combo_editor::Selection,keys:Vec<crate::combo_editor::BatchKey>){self.restore_pending=Some((old,keys));}
    pub fn take_restore(&mut self)->Option<(crate::combo_editor::Selection,Vec<crate::combo_editor::BatchKey>)>{self.restore_pending.take()}
    pub fn restore_batch(&mut self,origin:Selection,keys:Vec<crate::combo_editor::BatchKey>){self.clear_batch();self.target=Some(origin.clone());self.batch_origin=Some(origin);self.batch=keys;self.quick_mode=true;self.note=Some("Draft restored. Nothing was written.".into());}
    pub fn quick_mode(&self)->bool{self.quick_mode}
    pub fn quick_target_active(&self)->bool{self.quick_mode&&self.quick_target}
    pub fn set_practice_context(&mut self,active:bool){self.practice_context=active;}
    pub fn enable_quick(&mut self){self.quick_mode=true;self.quick_target=false;self.note=None;}
    pub fn cancel_quick_target(&mut self){self.quick_target=false;self.candidate=None;}
    pub fn supports_quick(target:&Selection)->bool{target.position.layer==0&&exact_hid(&target.old).is_some()}
    pub fn quick_select(&mut self,target:Selection){
        if !self.quick_mode{return}
        if !Self::supports_quick(&target){self.quick_target=false;self.note=Some("Use Edit this key for this binding, or finish the current draft first.".into());return}
        self.target=Some(target.clone());self.candidate=self.batch.iter().find(|k|(k.row,k.col)==(target.position.row,target.position.col)).and_then(|k|exact_hid(&k.new).map(str::to_owned));self.note=None;self.quick_target=true;
    }
    pub fn pre_capture(&mut self,ctx:&egui::Context){
        if !self.quick_mode||!self.quick_target{return}
        if !ctx.input(|i|i.focused){self.cancel_quick_target();self.note=Some("Binding capture paused. Select the key again to continue.".into());return}
        let Some(target)=self.target.clone()else{return};
        let events=ctx.input_mut(|i|{let events=i.events.clone();i.events.retain(|e|!matches!(e,egui::Event::Key{..}|egui::Event::Text(_)));events});
        for event in events{if let egui::Event::Key{key,pressed:true,repeat:false,modifiers,..}=event{
            if modifiers.ctrl||modifiers.alt||modifiers.shift||modifiers.mac_cmd||modifiers.command{self.note=Some("Modified bindings aren’t available in quick edit yet.".into());continue}
            if key==egui::Key::Escape{self.quick_target=false;self.candidate=None;return}
            if key==egui::Key::Enter&&self.candidate.is_some(){if self.add_batch(&target){self.quick_target=false;return}}
            if let Some(n)=capture_name(key).filter(|n|candidate_allowed(&target,n)){self.candidate=Some(n);self.note=None;}
        }}
    }
    pub fn observe(&mut self,live:Option<&Selection>){
        self.editor.observe(live);
        if self.batch_origin.as_ref().is_some_and(|o|live.is_none_or(|l|l.session!=o.session||l.capture_id!=o.capture_id||l.layout_revision!=o.layout_revision)){self.clear_batch();}
    }
    fn add_batch(&mut self,target:&Selection)->bool{
        let Some(candidate)=self.candidate.as_deref().filter(|s|ordinary(s))else{return false};
        let Some(new)=replacement(candidate)else{return false};
        if target.position.layer!=0||exact_hid(&target.old).is_none(){return false}
        if self.batch_origin.as_ref().is_some_and(|o|o.session!=target.session||o.capture_id!=target.capture_id||o.layout_revision!=target.layout_revision){self.clear_batch();}
        let (row,col)=(target.position.row,target.position.col);
        if new==target.old{
            self.batch.retain(|k|(k.row,k.col)!=(row,col));
            self.batch_origin=if self.batch.is_empty(){None}else{Some(target.clone())};
            self.open=false;self.capture=false;self.quick_target=false;self.note=Some("Original binding restored in your draft. Nothing was written.".into());return true
        }
        if !self.batch.iter().any(|k|(k.row,k.col)==(row,col))&&self.batch.len()>=8{return false}
        self.batch.retain(|k|(k.row,k.col)!=(row,col));self.batch.push(crate::combo_editor::BatchKey{row,col,old:target.old.clone(),new});self.batch.sort_by_key(|k|(k.row,k.col));
        self.batch_origin=Some(target.clone());self.open=false;self.capture=false;self.quick_target=false;true
    }
    fn draft_bar(&mut self,ctx:&egui::Context)->Option<Action>{
        if self.batch.is_empty()&&!self.quick_mode{return None}
        let mut action=None;let mut discard=false;let mut remove=None;
        egui::Window::new("Pending changes").id(egui::Id::new(if self.practice_context{"practice-draft-key-batch"}else{"draft-key-batch"})).anchor(egui::Align2::RIGHT_BOTTOM,Vec2::new(-18.,-18.)).default_width(235.).resizable(false).collapsible(false).show(ctx,|ui|{
            ui.label(format!("{} of 8 keys · not written",self.batch.len()));
            if self.quick_target{if let Some(t)=&self.target{ui.heading(format!("{} → {}",exact_hid(&t.old).map(hid_label).unwrap_or_default(),self.candidate.as_deref().map(candidate_label).unwrap_or_else(||"press a key".into())));ui.label("Press a key then Enter. Escape cancels this binding.");}}
            if let Some(note)=&self.note{ui.label(note);}
            for (i,k) in self.batch.iter().enumerate(){ui.horizontal(|ui|{
                ui.label(format!("{} → {}",exact_hid(&k.old).map(hid_label).unwrap_or_default(),exact_hid(&k.new).map(hid_label).unwrap_or_default()));
                if ui.small_button("Remove").clicked(){remove=Some(i);}
            });}
            ui.label(if self.batch.is_empty(){"Select a base-layer key, press the binding, then Enter."}else{"Select another base-layer key to keep editing."});
            if ui.add_enabled(!self.batch.is_empty()&&!self.quick_target,egui::Button::new("Review changes")).clicked(){action=Some(Action::BatchReview(self.batch.clone()));}
            if ui.button("Discard draft").clicked(){discard=true;}
        });
        if let Some(i)=remove{self.batch.remove(i);}
        if discard{self.clear_batch();}
        action
    }
    pub fn receive(&mut self,id:u64,result:Result<BoundReply,String>,live:Option<&Selection>)->bool{
        if self.pending!=Some(id){return false}
        self.pending=None;self.editor.observe(live);
        match result{
            Ok(reply)=>{
                let now=self.now();
                match self.editor.phase(){
                    Phase::Waiting(_)=>{
                        self.editor.accept_preview(&reply,live,now);
                        self.combo_preserve=matches!(self.editor.phase(),Phase::Ready(c) if c.combo_review.is_some());
                    },
                    Phase::Applying(_)=>self.editor.accept_apply(&reply),
                    _=>{}
                }
            },
            Err(error)=>{self.note=Some(error);self.editor.abandon();}
        }
        matches!(self.editor.phase(),Phase::Complete)
    }
    pub fn complete_target(&self)->Option<(Selection,serde_json::Value)>{
        if !matches!(self.editor.phase(),Phase::Complete){return None}
        Some((self.target.clone()?,replacement(self.candidate.as_deref()?)?))
    }
    pub fn note(&mut self,note:String){self.note=Some(note)}
    /// All dismissal paths, including Escape and the backdrop, require the
    /// same read-only refresh after a preview or terminal refusal.
    pub fn close(&mut self)->bool{
        if !self.open||matches!(self.editor.phase(),Phase::Applying(_)){return false}
        let refresh=matches!(self.editor.phase(),Phase::Waiting(_)|Phase::Ready(_)|Phase::Rejected(_)|Phase::Stale(_)|Phase::Uncertain(_));
        self.editor.abandon();self.open=false;refresh
    }
    fn request_preview(&mut self,live:Option<&Selection>)->Option<Action>{
        let s=self.target.as_ref()?;
        if live!=Some(s){self.note=Some("Read the exact key again; the capture changed".into());return None}
        let candidate=self.candidate.as_deref()?;
        let now=self.now();
        // Isolated/complex edit uses only the ordinary guarded one-key path.
        // It refuses referenced shortcuts rather than silently preserving values.
        let request=self.editor.request_preview(s.clone(),candidate,now);
        match request{
            Ok(i)=>{self.pending=Some(i.request_id);i.wire().map(|r|Action::Send(Request::Preview(r)))},
            Err(e) if e==FRESH_CAPTURE_REQUIRED=>{
                let previous=s.clone();self.close();Some(Action::RefreshEditor(previous))
            },
            Err(e)=>{self.note=Some(e.into());None}
        }
    }
    fn review_current(&mut self,target:&Selection,live:Option<&Selection>)->Option<Action>{
        if live!=Some(target){self.note=Some("Read the exact keyboard again. Your draft is still here.".into());return None}
        if target.position.layer==0&&exact_hid(&target.old).is_some()&&self.candidate.as_deref().is_some_and(ordinary){
            if self.add_batch(target)&&!self.batch.is_empty(){return Some(Action::BatchReview(self.batch.clone()))}
            return None
        }
        self.request_preview(live)
    }
    fn confirm(&mut self,live:Option<&Selection>)->Option<Action>{
        let now=self.now();
        match self.editor.confirm(live,now){
            Ok(i)=>{self.pending=Some(i.request_id);Some(Action::Send(Request::Apply(i.wire())))},
            Err(e)=>{self.note=Some(e.into());None}
        }
    }
    pub fn show(&mut self,ctx:&egui::Context,live:Option<&Selection>,geometry:Option<(&Variant,&Keymap)>)->Option<Action>{
        self.observe(live);
        if !self.open{return self.draft_bar(ctx)}
        let target=self.target.clone()?;
        let old=exact_candidate(&target.old).unwrap_or_else(||"Unavailable".into());
        let phase=self.editor.phase().clone();
        let mut action=None;
        let batchable=target.position.layer==0&&exact_hid(&target.old).is_some()&&matches!(phase,Phase::Idle);
        if batchable&&self.capture{
            let (events,mods)=ctx.input(|i|(i.events.clone(),i.modifiers));
            for event in events{if let egui::Event::Key{key,pressed:true,repeat:false,modifiers,..}=event{
                if modifiers.ctrl||modifiers.alt||modifiers.shift||modifiers.mac_cmd||modifiers.command{self.note=Some("Modified bindings aren’t supported in this editor yet.".into());continue}
                if key==egui::Key::Escape{self.open=false;self.capture=false;return None}
                if key==egui::Key::Enter&&self.candidate.is_some(){if self.add_batch(&target){return None}}
                if let Some(n)=capture_name(key).filter(|n|candidate_allowed(&target,n)){
                    self.candidate=Some(n);self.note=None;
                }
            }}
            if mods.ctrl||mods.alt||mods.shift||mods.mac_cmd{self.note=Some("Release modifiers for an ordinary key binding.".into());}
        }
        let dialog_width=(ctx.screen_rect().width()-48.).clamp(280.,620.);
        let response=egui::Modal::new(egui::Id::new("guarded-key-editor"))
            .backdrop_color(Color32::from_black_alpha(155))
            .frame(egui::Frame::new().fill(bench::plate_color()).stroke(Stroke::new(1_f32,bench::etch_color()))
              .corner_radius(14).inner_margin(egui::Margin::same(20)))
            .show(ctx,|ui|{
                ui.set_width(dialog_width);ui.set_max_width(dialog_width);
                ui.horizontal(|ui|{
                    ui.label(RichText::new("EDIT KEY").size(12.).strong().color(bench::accent()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        ui.label(RichText::new("DRAFT · NOT WRITTEN").size(12.).color(bench::dim()));
                    });
                });
                ui.add_space(6.);
                ui.heading(RichText::new(match &phase{
                    Phase::Ready(_)=>"Review one key",Phase::Applying(_)=>"Hold the physical challenge",
                    Phase::Complete=>"Change verified",Phase::Uncertain(_)=>"Outcome unknown",
                    Phase::Rejected(_)=>"Change refused",Phase::Stale(_)=>"Preview stale",_=>"Edit one key"
                }).size(27.).strong().color(bench::ink()));
                muted(ui,format!("{} / {} / USB",target.session.product,target.session.serial));
                ui.label(RichText::new(format!("L{} {} · Row {} / Col {}",target.position.layer,self.layer_name,target.position.row,target.position.col)).monospace().small());
                ui.add_space(10.);
                egui::Frame::new().fill(bench::raised()).stroke(Stroke::new(1_f32,bench::etch_color())).inner_margin(egui::Margin::same(12)).corner_radius(8).show(ui,|ui|{
                    ui.horizontal(|ui|{
                        ui.vertical(|ui|{muted(ui,"CURRENT ACTION");cap(ui,&candidate_label(&old),false);});
                        change_arrow(ui);
                        ui.vertical(|ui|{muted(ui,"PROPOSED ACTION");cap(ui,&self.candidate.as_deref().map(candidate_label).unwrap_or("Select".into()),true);});
                        ui.add_space(12.);
                        ui.vertical(|ui|{
                            ui.set_max_width(260.);
                            ui.label(RichText::new("Choose a key").strong());
                            muted(ui,"Press a key, then Enter to add it to your draft.");
                        });
                    });
                });
                ui.add_space(12.);
                match phase{
                    Phase::Idle=>{
                        ui.label(RichText::new("CHOOSE A REPLACEMENT").size(12.).strong().color(bench::dim()));
                        if batchable{if ui.selectable_label(self.capture,"Capture a key · Enter to draft").clicked(){self.capture=true;}}
                        let search=ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search allowed key names, letters, digits…").desired_width((dialog_width-20.).max(180.)));if search.gained_focus(){self.capture=false;}
                        if target.layers>1{
                            ui.horizontal_wrapped(|ui|{
                                if candidate_allowed(&target,"Transparent")&&ui.selectable_label(self.candidate.as_deref()==Some("Transparent"),"Transparent · fall through").clicked(){self.candidate=Some("Transparent".into());}
                                if target.position.layer==0{
                                    for n in 1..target.layers.min(256){
                                        let name=format!("LayerOn:{n}");
                                        if candidate_allowed(&target,&name)&&ui.selectable_label(self.candidate.as_ref()==Some(&name),format!("Hold layer {n}")).clicked(){self.candidate=Some(name);}
                                    }
                                }
                            });
                            muted(ui,"Hold activates an existing layer only while pressed. Keep its physical button transparent on upper layers. Restore a just-created hold to its exact previous key in the same unchanged session, or keep another verified hold for that layer.");
                        }
                        let q=self.query.trim().to_ascii_lowercase();
                        let mut names:Vec<String>=(b'A'..=b'Z').map(|v|(v as char).to_string()).collect();
                        names.extend((0..=9).map(|v|format!("Kc{v}")));names.extend(ORDINARY.iter().map(|s|s.to_string()));
                        egui::ScrollArea::vertical().max_height(110.).show(ui,|ui|{
                            ui.horizontal_wrapped(|ui|for n in names.iter().filter(|s|q.is_empty()||
                                s.to_ascii_lowercase().contains(&q)||hid_label(s).to_ascii_lowercase().contains(&q)){
                                if ui.add_enabled(candidate_allowed(&target,n)&&(batchable||replacement(n).as_ref()!=Some(&target.old)),
                                    egui::Button::new(hid_label(n)).selected(self.candidate.as_ref()==Some(n)).min_size(Vec2::new(45.,32.))).clicked(){
                                    self.candidate=Some(n.clone());
                                }
                            });
                        });
                        if batchable&&self.candidate.as_deref().is_some_and(ordinary){
                            if button(ui,"Add to draft",live==Some(&target),true){self.add_batch(&target);}
                        }
                        let ordinary_base=target.position.layer==0&&exact_hid(&target.old).is_some()&&self.candidate.as_deref().is_some_and(|n|ordinary(n)&&replacement(n).as_ref()!=Some(&target.old))&&self.batch.is_empty();
                        if ordinary_base{
                            muted(ui,"Review keeps shortcuts on the same physical keys by default. You can explicitly choose the original-value policy.");
                            ui.collapsing("Advanced",|ui|{
                                muted(ui,"Check an isolated key only. The owner refuses if any shortcut refers to this key or its replacement.");
                                if button(ui,"Check isolated key only",live==Some(&target),false){action=self.request_preview(live);}
                            });
                        }
                        muted(ui,"Checking a change never unlocks the keyboard or writes a key.");
                        ui.horizontal(|ui|{
                            if button(ui,"Close",true,false){self.close();}
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                if button(ui,"Check change",self.batch.is_empty()&&self.candidate.as_deref().is_some_and(|n|replacement(n).as_ref()!=Some(&target.old))&&live==Some(&target),false){
                                    action=self.review_current(&target,live);
                                }
                            });
                        });
                    }
                    Phase::Waiting(_)=>{
                        ui.spinner();muted(ui,"Owner is checking the selected action and protected keys. No write requested.");
                        if button(ui,"Discard preview",true,false){self.close();action=Some(Action::Refresh);}
                    }
                    Phase::Ready(c)=>{
                        if let Some(review)=c.combo_review.as_ref(){egui::ScrollArea::vertical().max_height(180.).show(ui,|ui|{ui.label(RichText::new(review).color(bench::accent()));});}
                        let remaining=c.expires_at_ms.saturating_sub(self.now()).div_ceil(1000);
                        ui.horizontal(|ui|{
                            ui.label(RichText::new("PHYSICAL CHALLENGE").size(12.).strong().color(bench::dim()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                ui.label(RichText::new(format!("Expires in {remaining}s")).monospace().color(bench::accent()));
                            });
                        });
                        challenge(ui,&c.challenge,geometry);
                        muted(ui,"After confirming, hold all highlighted physical keys simultaneously. The owner checks, writes once, reads back and relocks.");
                        ui.horizontal(|ui|{
                            if button(ui,"Discard preview",true,false){self.close();action=Some(Action::Refresh);}
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                if button(ui,"Confirm & hold keys",remaining>0&&live==Some(&target),true){action=self.confirm(live);}
                            });
                        });
                    }
                    Phase::Applying(a)=>{
                        challenge(ui,&a.confirmation.challenge,geometry);
                        ui.spinner();
                        ui.label(RichText::new("Waiting for physical challenge, write, readback and relock.").strong());
                        muted(ui,"Keep the owner running. Closing this application may leave the outcome unknown; no automatic retry.");
                    }
                    Phase::Complete=>{
                        receipt(ui,"Change acknowledged");receipt(ui,"Exact action read back");receipt(ui,"Lock verified");
                        if self.combo_preserve{receipt(ui,"Combo definitions and complete map readback verified");}
                        muted(ui,"Verified in this session; persistence across reboot has not been tested.");
                        if self.candidate.as_deref().is_some_and(|n|n.starts_with("LayerOn:")){muted(ui,format!("To undo this newly created hold, reselect it and choose {} in this same unchanged session. Do not disconnect or edit another key first.",candidate_label(&old)));}
                        if button(ui,"Close",true,true){self.close();}
                    }
                    Phase::Uncertain(message)=>{
                        ui.label(RichText::new("Do not retry this edit.").strong().size(18.).color(bench::error()));
                        ui.label(message);muted(ui,"Reconnect the same board and read the layout and lock before another edit.");
                        if button(ui,"Close and re-read layout",true,false){self.close();action=Some(Action::Refresh);}
                    }
                    Phase::Rejected(message)|Phase::Stale(message)=>{
                        egui::ScrollArea::vertical().max_height(250.).show(ui,|ui|{ui.label(RichText::new(&message).color(bench::error()));});
                        if message.contains("live combo references this key action") {
                            ui.label(RichText::new("This key is part of a shortcut that Workbench cannot safely change in this layout yet. No key was written.").color(bench::accent()));
                        }
                        muted(ui,"A fresh locked layout is required before another edit.");
                        if button(ui,"Close and re-read layout",true,false){self.close();action=Some(Action::Refresh);}
                    }
                }
                if let Some(note)=&self.note{ui.add_space(8.);ui.label(RichText::new(note).small().color(bench::error()));}
            });
        if response.should_close()&&self.close(){action=Some(Action::Refresh);}
        action
    }
}


fn muted(ui:&mut egui::Ui,text:impl Into<String>){ui.label(RichText::new(text.into()).size(13.).color(bench::dim()));}
fn button(ui:&mut egui::Ui,text:&str,enabled:bool,primary:bool)->bool{
    ui.add_enabled(enabled,egui::Button::new(RichText::new(text).strong().color(if primary&&enabled{bench::case()}else{bench::ink()}))
        .fill(if primary&&enabled{bench::accent()}else{bench::raised()}).min_size(Vec2::new(0.,38.))).clicked()
}
fn candidate_label(name:&str)->String{
    if name=="Transparent"{"Transparent".into()}
    else if let Some(n)=name.strip_prefix("LayerOn:"){format!("Hold L{n}")}
    else{hid_label(name)}
}
fn cap(ui:&mut egui::Ui,text:&str,selected:bool){
    let (r,_)=ui.allocate_exact_size(Vec2::new(82.,58.),egui::Sense::hover());
    ui.painter().rect_filled(r,8.,if selected{bench::accent_fill()}else{bench::plate_color()});
    ui.painter().rect_stroke(r,8.,Stroke::new(1.5_f32,if selected{bench::accent()}else{bench::etch_color()}),egui::StrokeKind::Inside);
    let font=if text.chars().count()>5{12.}else if text.chars().count()>3{18.}else{30.};
    ui.painter().text(r.center(),Align2::CENTER_CENTER,text,FontId::proportional(font),if selected{bench::accent()}else{bench::ink()});
}
fn change_arrow(ui:&mut egui::Ui){
    let (r,_)=ui.allocate_exact_size(Vec2::new(42.,58.),egui::Sense::hover());
    let c=r.center()+Vec2::new(0.,10.);let stroke=Stroke::new(2_f32,bench::dim());
    for pair in [[c-Vec2::new(14.,0.),c+Vec2::new(13.,0.)],
                 [c+Vec2::new(5.,-7.),c+Vec2::new(13.,0.)],
                 [c+Vec2::new(5.,7.),c+Vec2::new(13.,0.)]]{ui.painter().line_segment(pair,stroke);}
}
fn receipt(ui:&mut egui::Ui,text:&str){
    ui.horizontal(|ui|{
        let (r,_)=ui.allocate_exact_size(Vec2::new(22.,22.),egui::Sense::hover());
        let c=r.center();let stroke=Stroke::new(2_f32,bench::accent());
        ui.painter().circle_stroke(c,8.,Stroke::new(1_f32,bench::accent()));
        ui.painter().line_segment([c+Vec2::new(-4.,0.),c+Vec2::new(-1.,3.)],stroke);
        ui.painter().line_segment([c+Vec2::new(-1.,3.),c+Vec2::new(5.,-4.)],stroke);
        ui.label(RichText::new(text).color(bench::accent()).strong().size(17.));
    });
}
pub(crate) fn challenge(ui:&mut egui::Ui,positions:&[(u8,u8)],geometry:Option<(&Variant,&Keymap)>){
    let matches:Vec<_>=positions.iter().map(|&(r,c)|(usize::from(r),usize::from(c))).collect();
    ui.horizontal_wrapped(|ui|for &(r,c) in &matches{
        let label=geometry.map(|(_,k)|super::face_at(k,0,r,c)).unwrap_or_default();
        ui.label(RichText::new(format!("{}  R{} C{}",label,r,c)).color(bench::accent()).strong());
    });
    if let Some((v,k))=geometry{
        muted(ui,"Default physical geometry · labels from base layer, use positions");
        egui::ScrollArea::vertical().max_height(180.).show(ui,|ui|{
            let _=keyboard(ui,v,Some(k),0,None,&matches);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor_state::{Session,Position,hid};
    fn selection()->Selection{Selection{session:Session{socket:"/tmp/test-owner.sock".into(),product:"shortblock".into(),serial:"rynk:fixture".into(),vendor_id:0x4c4b,product_id:0x4643,instance:"12".repeat(16),generation:1},layout_revision:4,capture_id:3,position:Position{layer:0,row:0,col:0},old:hid("A").unwrap(),rows:1,cols:2,layers:2,in_default_physical_layout:true,physical_positions:vec![(0,0),(0,1)],locked:true,unlocking:false,guarded_single_hid_enabled:true}}
    #[test]
    fn ordinary_modal_check_uses_same_batch_review_and_retains_draft_until_admitted(){
        let mut d=Dialog::default();let s=selection();d.open(s.clone(),"Base".into()).unwrap();d.candidate=Some("B".into());
        assert!(matches!(d.review_current(&s,Some(&s)),Some(Action::BatchReview(ref keys)) if keys.len()==1));
        assert!(d.has_batch());assert_eq!(d.batch[0].new,hid("B").unwrap());assert!(d.pending.is_none());
        let mut d=Dialog::default();d.open(s.clone(),"Base".into()).unwrap();d.candidate=Some("B".into());
        if let Some(Action::Send(Request::Preview(request)))=d.request_preview(Some(&s)){assert_eq!(request.candidate_name,"B");}else{panic!("Explicit isolated request expected")}
    }
    #[test]
    fn original_binding_removes_only_that_draft_and_never_requests_write(){
        let mut d=Dialog::default();let s=selection();d.enable_quick();d.quick_select(s.clone());d.candidate=Some("B".into());assert!(d.add_batch(&s));assert_eq!(d.batch.len(),1);
        let mut second=s.clone();second.position.col=1;second.old=hid("C").unwrap();d.quick_select(second.clone());d.candidate=Some("D".into());assert!(d.add_batch(&second));assert_eq!(d.batch.len(),2);
        d.quick_select(s.clone());d.candidate=Some("A".into());assert!(d.add_batch(&s));assert_eq!(d.batch.len(),1);assert_eq!(d.batch[0].col,1);assert!(d.pending.is_none());
        d.quick_select(second.clone());d.candidate=Some("C".into());assert!(d.add_batch(&second));assert!(d.batch.is_empty());assert!(d.batch_origin.is_none());assert!(d.pending.is_none());
    }
    #[test]
    fn quick_scope_is_base_ordinary_only(){
        let mut s=selection();assert!(Dialog::supports_quick(&s));
        s.position.layer=1;assert!(!Dialog::supports_quick(&s));
        s.position.layer=0;s.old=serde_json::json!({"Single":{"LayerOn":1}});assert!(!Dialog::supports_quick(&s));
    }
    #[test]
    fn refused_dialog_backdrop_refreshes_and_stale_open_requires_read_only_recovery(){
        let mut d=Dialog::default();let s=selection();d.open(s.clone(),"Base".into()).unwrap();
        d.candidate=Some("B".into());assert!(matches!(d.request_preview(Some(&s)),Some(Action::Send(Request::Preview(_)))));
        let id=d.pending.unwrap();let reply:BoundReply=serde_json::from_value(serde_json::json!({"session":s.session,"capture_id":s.capture_id,"request_id":id,"result":{"ok":false,"write_attempted":false,"error":"Protected combo"}})).unwrap();
        assert!(!d.receive(id,Ok(reply),Some(&s)));assert!(matches!(d.editor.phase(),Phase::Rejected(_)));
        assert!(d.close()); // same method used by escape/backdrop
        assert_eq!(d.open(s.clone(),"Base".into()),Err(OpenError::RefreshRequired));
        let mut fresh=s.clone();fresh.layout_revision+=1;
        assert_eq!(d.open(fresh.clone(),"Base".into()),Err(OpenError::RefreshRequired));
        fresh.capture_id+=1;d.open(fresh.clone(),"Base".into()).unwrap();
        assert_eq!(d.target(),Some(&fresh));assert!(d.candidate.is_none());assert!(d.pending.is_none());assert!(matches!(d.editor.phase(),Phase::Idle));assert!(!d.close());
    }
    #[test]
    fn discard_waiting_preview_never_sends_apply_and_requires_refresh(){
        let mut d=Dialog::default();let s=selection();d.open(s.clone(),"Base".into()).unwrap();d.candidate=Some("B".into());
        assert!(matches!(d.request_preview(Some(&s)),Some(Action::Send(Request::Preview(_)))));
        assert!(d.close());assert!(matches!(d.editor.phase(),Phase::Stale(_)));
        assert_eq!(d.open(s,"Base".into()),Err(OpenError::RefreshRequired));
    }
}

fn capture_name(key:egui::Key)->Option<String>{
    let name=format!("{key:?}");
    let x=match name.as_str(){"ArrowUp"=>"Up","ArrowDown"=>"Down","ArrowLeft"=>"Left","ArrowRight"=>"Right","Num0"=>"Kc0","Num1"=>"Kc1","Num2"=>"Kc2","Num3"=>"Kc3","Num4"=>"Kc4","Num5"=>"Kc5","Num6"=>"Kc6","Num7"=>"Kc7","Num8"=>"Kc8","Num9"=>"Kc9","Minus"=>"Minus","Equals"=>"Equal","OpenBracket"=>"LeftBracket","CloseBracket"=>"RightBracket","Period"=>"Dot","Backtick"=>"Grave","Questionmark"=>return None,_=>name.as_str()};
    ordinary(x).then(||x.to_string())
}

pub(crate) fn batch_map(map:&Keymap,keys:&[crate::combo_editor::BatchKey])->Option<Keymap>{
    if keys.is_empty(){return None}
    let mut out=Keymap{rows:map.rows,cols:map.cols,layers:map.layers,labels:map.labels.clone(),actions:map.actions.clone(),layer_names:map.layer_names.clone()};
    for k in keys{let i=out.index(0,usize::from(k.row),usize::from(k.col))?;
        if out.actions.get(i)!=Some(&k.old){return None}
        *out.actions.get_mut(i)?=k.new.clone();*out.labels.get_mut(i)?=exact_hid(&k.new)?.to_owned();
    }
    Some(out)
}

pub(crate) fn batch_diagram(ui:&mut egui::Ui,positions:&[(u8,u8)],geometry:Option<(&Variant,&Keymap)>,product:Option<&str>){
    let matches:Vec<_>=positions.iter().map(|&(r,c)|(usize::from(r),usize::from(c))).collect();
    if let Some((v,k))=geometry{
        ui.horizontal_wrapped(|ui|for &(r,c) in &matches{ui.label(RichText::new(super::face_at(k,0,r,c)).strong().color(bench::accent()));});
        let _=super::render_keyboard(ui,v,Some(k),0,None,&matches,false,product,&[]);
    }else{ui.label("Physical diagram unavailable. Open details before proceeding.");ui.collapsing("Details",|ui|{ui.label(format!("Positions: {positions:?}"));});}
}
