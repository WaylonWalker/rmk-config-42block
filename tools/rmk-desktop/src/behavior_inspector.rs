//! First-class read-only behavior browser for the exact selected owner.
//! No edits, unlocking, macro contents, exports or analytics.
use super::{Status,LayoutReply,bench,valid_owner_serial};
use crate::{behavior_visual as visual,edit_access::Access,portable::{Variant,Keymap}};
use eframe::egui::{self,RichText};
use serde::Deserialize;
use serde_json::Value;
const UNSUPPORTED_SUMMARY:&str="The selected owner reports an unsupported behavior summary format";

#[derive(Clone,Debug,PartialEq,Eq,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity{product:String,serial:String,transport:String,generation:u64,instance:Option<String>}
impl Identity{
    pub(crate) fn from_status(s:&Status)->Option<Self>{
        let serial=s.owner_identity.as_ref().filter(|v|valid_owner_serial(v))?;
        let product=s.device.as_ref().filter(|p|!p.is_empty())?;
        let generation=s.session_generation.filter(|g|*g>0)?;
        let transport=s.transport.as_ref().filter(|t|matches!(t.as_str(),"usb"|"ble"))?;
        if !s.connected{return None}
        if let Some(e)=s.edit_session.as_ref(){
            if !e.valid()||&e.serial!=serial||&e.product!=product||e.generation!=generation{return None}
        }
        Some(Self{product:product.clone(),serial:serial.clone(),transport:transport.clone(),generation,instance:s.edit_session.as_ref().map(|s|s.instance.clone())})
    }
}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot{schema:String,connected:bool,identity:Identity,combos:Section,macros:Section,morse:Section,sticky:Section,forks:Section,timings:Option<Value>,macro_space_bytes:u16,macro_writable:bool,#[serde(default)]user_action_context:Option<Value>}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Section{state:String,slots:u8,rows:Vec<Value>,reason:Option<String>}
impl Section{
    fn valid(&self)->bool{
        match self.state.as_str(){
            "available"=>self.slots>0&&self.slots<=64&&self.rows.len()==usize::from(self.slots),
            "unsupported"|"unavailable"=>self.rows.is_empty()&&self.reason.is_some(),
            _=>false
        }
    }
}
#[derive(Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct MacroRow{slot:u8,configured:bool,encoded_bytes:usize,operations:usize,text_steps:usize}
impl Snapshot{
    pub(crate) fn parse(raw:&str)->Result<Self,String>{
        if raw.len()>1_048_576{return Err("Behavior reply exceeds its read bound".into())}
        let value:Value=serde_json::from_str(raw).map_err(|_|"Behavior information unavailable from the selected owner".to_string())?;
        if value.get("schema").and_then(Value::as_str).is_some_and(|v|v!="tmk.behaviors.v1"){return Err(UNSUPPORTED_SUMMARY.into())}
        let s:Self=serde_json::from_value(value).map_err(|_|"Behavior information unavailable from the selected owner".to_string())?;
        if s.schema!="tmk.behaviors.v1"||!s.connected||![&s.combos,&s.macros,&s.morse,&s.sticky,&s.forks].iter().all(|v|v.valid())||
            !valid_rows(&s.combos,Tab::Combos)||!valid_rows(&s.morse,Tab::Morse)||!valid_rows(&s.sticky,Tab::Sticky)||!valid_rows(&s.forks,Tab::Forks)||
            s.timings.as_ref().is_some_and(|t|!timing_valid(t)){
            return Err("Behavior reply was incomplete".into())
        }
        // Never admit raw macro bytes or any extra fields from a response.
        if !s.macros.rows.iter().enumerate().all(|(i,row)|{
            serde_json::from_value::<MacroRow>(row.clone()).is_ok_and(|m|usize::from(m.slot)==i&&m.encoded_bytes<=usize::from(s.macro_space_bytes)&&m.text_steps<=m.operations&&m.configured==(m.encoded_bytes>0))
        }){return Err("Macro summary was not safely redacted".into())}
        Ok(s)
    }
}
fn keys(v:&Value,fields:&[&str])->bool{v.as_object().is_some_and(|o|o.len()==fields.len()&&fields.iter().all(|k|o.contains_key(*k)))}
fn string(v:&Value)->bool{v.as_str().is_some_and(|s|!s.is_empty()&&s.len()<=512)}
fn optional_u16(v:&Value)->bool{v.is_null()||v.as_u64().is_some_and(|n|n<=u16::MAX as u64)}
fn u16_value(v:&Value)->bool{v.as_u64().is_some_and(|n|n<=u16::MAX as u64)}
fn optional_flag(v:&Value)->bool{v.is_null()||v.is_boolean()}
fn profile_valid(p:&Value)->bool{
    keys(p,&["mode","hold_timeout_ms","gap_timeout_ms","quick_tap_timeout_ms","flow_tap","unilateral_tap"])&&
        (p["mode"].is_null()||string(&p["mode"]))&&optional_u16(&p["hold_timeout_ms"])&&optional_u16(&p["gap_timeout_ms"])&&optional_u16(&p["quick_tap_timeout_ms"])&&
        optional_flag(&p["flow_tap"])&&optional_flag(&p["unilateral_tap"])
}
fn timing_valid(t:&Value)->bool{
    keys(t,&["combo_timeout_ms","tap_interval_ms","tap_capslock_interval_ms","morse_prior_idle_time_ms","morse_default"])&&
        ["combo_timeout_ms","tap_interval_ms","tap_capslock_interval_ms","morse_prior_idle_time_ms"].iter().all(|k|u16_value(&t[*k]))&&profile_valid(&t["morse_default"])
}
fn valid_rows(section:&Section,tab:Tab)->bool{
    section.rows.iter().enumerate().all(|(i,r)|{
        let slot=if tab==Tab::Sticky&&i+1==section.rows.len(){255}else{i as u64};
        if r["slot"].as_u64()!=Some(slot){return false}
        match tab{
            Tab::Combos=>keys(r,&["slot","configured","triggers","output","layer"])&&
                r["triggers"].as_array().is_some_and(|a|a.len()<=64&&a.iter().all(string)&&r["configured"].as_bool()==Some(!a.is_empty()))&&
                string(&r["output"])&&(r["layer"].is_null()||r["layer"].as_u64().is_some_and(|n|n<=u8::MAX as u64)),
            Tab::Morse=>keys(r,&["slot","configured","patterns","profile"])&&profile_valid(&r["profile"])&&
                r["patterns"].as_array().is_some_and(|a|a.len()<=64&&a.iter().all(|p|keys(p,&["gesture","action"])&&string(&p["gesture"])&&string(&p["action"]))&&r["configured"].as_bool()==Some(!a.is_empty())),
            Tab::Sticky=>keys(r,&["slot","release_key","release_on_layer_change","wait_timeout_ms","hold_timeout_ms","ignore"])&&string(&r["release_key"])&&r["release_on_layer_change"].is_boolean()&&u16_value(&r["wait_timeout_ms"])&&u16_value(&r["hold_timeout_ms"])&&r["ignore"].to_string().len()<=8192,
            Tab::Forks=>keys(r,&["slot","configured","trigger","positive","negative","match_any","match_none","kept_modifiers","bindable","layers"])&&r["configured"].is_boolean()&&
                ["trigger","positive","negative"].iter().all(|k|string(&r[*k]))&&r["bindable"].is_boolean()&&r["layers"].as_u64().is_some_and(|n|n<=u32::MAX as u64)&&
                ["match_any","match_none","kept_modifiers"].iter().all(|k|r[*k].to_string().len()<=8192),
            Tab::Macros=>false
        }
    })
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum Tab{#[default] Combos,Macros,Morse,Sticky,Forks}
impl Tab{
    const ALL:[Self;5]=[Self::Combos,Self::Macros,Self::Morse,Self::Sticky,Self::Forks];
    fn name(self)->&'static str{match self{Self::Combos=>"Combos",Self::Macros=>"Macros",Self::Morse=>"Morse",Self::Sticky=>"Sticky",Self::Forks=>"Forks"}}
}
pub(crate) enum Action{Close,Read,Devices,OpenEditGuide,EditCombos,EditExtended(crate::extended_editor::Kind,u8)}
#[derive(Default)]
pub(crate) struct Panel{pub(crate) open:bool,seq:u64,pending:Option<(u64,Identity)>,snapshot:Option<Snapshot>,error:Option<String>,tab:Tab}
impl Panel{
    pub(crate) fn reset(&mut self){self.open=false;self.pending=None;self.snapshot=None;self.error=None;}
    pub(crate) fn close(&mut self){self.open=false;self.snapshot=None;self.error=None;}
    pub(crate) fn begin(&mut self,identity:Option<Identity>)->Option<u64>{
        self.open=true;self.snapshot=None;self.error=None;
        if self.pending.is_some(){return None}
        let Some(id)=identity else{self.error=Some("Connect an exact enrolled owner or open the guarded USB session first.".into());return None};
        self.seq=self.seq.checked_add(1)?;
        self.pending=Some((self.seq,id));Some(self.seq)
    }
    pub(crate) fn is_pending(&self)->bool{self.pending.is_some()}
    pub(crate) fn observe(&mut self,current:Option<&Identity>){
        if self.pending.as_ref().is_some_and(|(_,i)|Some(i)!=current)||self.snapshot.as_ref().is_some_and(|s|Some(&s.identity)!=current){
            self.pending=None;self.snapshot=None;self.error=Some("Selected keyboard or connection changed. Read again to inspect it.".into());
        }
    }
    pub(crate) fn receive(&mut self,id:u64,result:Result<Snapshot,String>,current:Option<&Identity>){
        if !self.pending.as_ref().is_some_and(|(n,_)|*n==id){return}
        let (_,expected)=self.pending.take().unwrap();
        if !self.open{return}
        if Some(&expected)!=current{self.error=Some("Selected keyboard or connection changed. Read again.".into());return}
        match result{
            Ok(s) if s.identity==expected=>self.snapshot=Some(s),
            Ok(_)=>self.error=Some("Behavior reply came from a different keyboard or connection.".into()),
            Err(e)=>self.error=Some(e)
        }
    }
    pub(crate) fn show(&mut self,ctx:&egui::Context,combo_edit_available:bool,layout:Option<&LayoutReply>,variant_index:usize,current:Option<&Identity>,access:Access,can_read:bool)->Option<Action>{
        let mut action=None;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(20))).show(ctx,|ui|{
            ui.horizontal(|ui|{
                if ui.button("← Back to keyboard").on_hover_text("Return to the selected keyboard without changing settings").clicked(){action=Some(Action::Close);}
                ui.heading(RichText::new("Keyboard behavior").font(bench::display(25.)).color(bench::ink()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if bench::close_icon(ui,"Close keyboard behavior"){action=Some(Action::Close);}
                    if ui.add_enabled(!self.is_pending()&&can_read,egui::Button::new("Read again")).on_hover_text("Refresh the behavior summary from the same selected owner").clicked(){action=Some(Action::Read);}
                });
            });
            ui.label(RichText::new("Live selected owner · inspection only").color(bench::dim()));
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui|for tab in Tab::ALL{if bench::tab(ui,tab.name(),self.tab==tab,28.).clicked(){self.tab=tab;}});
            ui.separator();
            if self.is_pending(){ui.spinner();ui.label(RichText::new("Reading keyboard behavior…").color(bench::accent()));return}
            if let Some(e)=&self.error{
                let geometry=current.zip(layout).and_then(|(id,r)|identity_geometry(id,r,variant_index));
                action=keep_header_action(action.take(),recovery_card(ui,access,can_read,e,geometry.map(|(v,_)|(v,current.map(|id|id.product.as_str()).unwrap_or("")))));
                return
            }
            let Some(s)=&self.snapshot else{
                action=keep_header_action(action.take(),recovery_card(ui,access,can_read,"No current behavior read",None));
                return
            };
            ui.label(RichText::new(format!("{} · {} · {}",s.identity.product,s.identity.serial,s.identity.transport.to_uppercase())).color(bench::dim()).small());
            let user_context=s.user_action_context.as_ref().and_then(visual::UserActionContext::parse);
            let sec=match self.tab{Tab::Combos=>&s.combos,Tab::Macros=>&s.macros,Tab::Morse=>&s.morse,Tab::Sticky=>&s.sticky,Tab::Forks=>&s.forks};
            if sec.state!="available"{
                let reason=sec.reason.as_deref().unwrap_or("Behavior unavailable");
                if sec.state=="unsupported"{
                    ui.add_space(8.);
                    egui::Frame::new().fill(bench::plate_color()).corner_radius(8).inner_margin(egui::Margin::same(12)).show(ui,|ui|{
                        ui.heading("Not available on this firmware");
                        ui.label(RichText::new("There are no supported slots for this behavior in the current read.").color(bench::dim()));
                        egui::CollapsingHeader::new("Details").show(ui,|ui|{ui.label(RichText::new(reason).color(bench::dim()));});
                    });
                }else{action=keep_header_action(action.take(),recovery_card(ui,access,can_read,reason,None));}
                return
            }
            let configured=sec.rows.iter().filter(|row|self.tab==Tab::Sticky||row["configured"].as_bool()==Some(true)).count();
            let empty=sec.rows.iter().find(|row|row["configured"].as_bool()==Some(false)).and_then(|r|r["slot"].as_u64()).and_then(|i|u8::try_from(i).ok());
            ui.horizontal_wrapped(|ui|{
                if self.tab==Tab::Sticky{ui.label(RichText::new(format!("{} profiles · includes default",sec.slots)).color(bench::dim()));}
                else{ui.label(RichText::new(format!("{configured} configured / {} slots",sec.slots)).color(bench::dim()));}
                match self.tab{
                    Tab::Combos=>{
                        if ui.add_enabled(combo_edit_available,egui::Button::new("Edit combos")).clicked(){action=Some(Action::EditCombos);}
                        if combo_edit_available&&empty.is_some()&&ui.button("Add combo").clicked(){action=Some(Action::EditCombos);}
                    }
                    Tab::Morse|Tab::Forks=>{
                        if let Some(index)=empty{
                            let (kind,label)=if self.tab==Tab::Morse{(crate::extended_editor::Kind::Morse,"Add Morse")}else{(crate::extended_editor::Kind::Fork,"Add fork")};
                            if combo_edit_available&&ui.button(label).clicked(){action=Some(Action::EditExtended(kind,index));}
                        }
                    }
                    Tab::Macros=>{ui.label(RichText::new("Read only").small().color(bench::dim()));}
                    Tab::Sticky=>{}
                }
            });
            if !combo_edit_available&&self.tab!=Tab::Macros{
                ui.horizontal_wrapped(|ui|{
                    ui.label(RichText::new(match access{Access::ConnectUsb=>"Plug in this keyboard to edit.",Access::Offline=>"Choose your keyboard to edit.",_=>"Read only · open Edit to change behavior."}).small().color(bench::dim()));
                    match access{
                        Access::ConnectUsb=>if ui.button("Connect by USB").clicked(){action=Some(Action::OpenEditGuide);},
                        Access::ReadOnly|Access::Refresh|Access::DefaultLayout|Access::Relock=>if ui.button("Open editor").clicked(){action=Some(Action::OpenEditGuide);},
                        Access::Offline=>if ui.button("Choose keyboard").clicked(){action=Some(Action::Devices);},
                        _=>{}
                    }
                });
                if access==Access::ConnectUsb{
                    if let Some((variant,_))=layout.and_then(|r|matching_geometry(s,r,variant_index)){
                        visual::mini_board(ui,variant,&s.identity.product,&visual::ChordMap::default());
                        ui.label(RichText::new("USB port location not verified.").small().color(bench::dim()));
                    }
                }
            }
            if self.tab==Tab::Macros{
                ui.label(RichText::new(format!("{} bytes total storage · owner reads slots only to count steps",s.macro_space_bytes)).color(bench::dim()).small());
            }
            if let Some(t)=&s.timings{
                if self.tab==Tab::Combos{ui.label(RichText::new(format!("Combo timeout: {} ms",num(t,"combo_timeout_ms"))).color(bench::dim()).small());}
                if self.tab==Tab::Morse{
                    ui.horizontal_wrapped(|ui|{ui.label(RichText::new(format!("Prior idle: {} ms",num(t,"morse_prior_idle_time_ms"))).small().color(bench::dim()));ui.label(RichText::new("Default profile").small().color(bench::dim()));profile(ui,&t["morse_default"]);});
                }
            }else if matches!(self.tab,Tab::Combos|Tab::Morse){ui.label(RichText::new("Global timing unavailable").small().color(bench::dim()));}
            ui.add_space(8.);
            let geometry=layout.and_then(|r|matching_geometry(s,r,variant_index));
            let tab=self.tab;
            egui::ScrollArea::vertical().id_salt(("behavior-cards",tab.name())).show(ui,|ui|{
                if configured==0{
                    let (title,description)=match tab{
                        Tab::Combos=>("No combos yet","Press keys together to trigger another action."),
                        Tab::Macros=>("No macros configured","Macro summaries appear here when the firmware has saved macros."),
                        Tab::Morse=>("No Morse gestures yet","Give one key different actions for tap and hold patterns."),
                        Tab::Forks=>("No forks yet","Change an output when a modifier or another condition matches."),
                        Tab::Sticky=>("No profiles","Sticky key profiles are unavailable."),
                    };
                    egui::Frame::new().fill(bench::plate_color()).corner_radius(9).inner_margin(egui::Margin::same(15)).show(ui,|ui|{
                        ui.set_min_width((ui.available_width()-4.).max(1.));
                        ui.heading(RichText::new(title).color(bench::ink()));ui.label(RichText::new(description).color(bench::dim()));
                    });
                    return
                }
                for row in &sec.rows{
                    if tab!=Tab::Sticky&&row["configured"].as_bool()!=Some(true){continue}
                    egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::same(11)).corner_radius(8).show(ui,|ui|{
                        ui.set_min_width((ui.available_width()-4.).max(1.));
                        let slot=row.get("slot").and_then(Value::as_u64);
                        ui.horizontal_wrapped(|ui|{
                            ui.label(RichText::new(if tab==Tab::Combos{layer_caption(row,geometry.map(|(_,k)|k))}else if tab==Tab::Sticky&&slot==Some(255){"Default profile".into()}else{format!("Slot {}",num(row,"slot"))}).strong().color(bench::accent()));
                            let editable_kind=match tab{Tab::Morse=>Some(crate::extended_editor::Kind::Morse),Tab::Sticky=>Some(crate::extended_editor::Kind::Sticky),Tab::Forks=>Some(crate::extended_editor::Kind::Fork),_=>None};
                            if combo_edit_available{
                                if let (Some(kind),Some(index))=(editable_kind,slot.and_then(|n|u8::try_from(n).ok())){
                                    if ui.button("Edit this slot").clicked(){action=Some(Action::EditExtended(kind,index));}
                                }
                            }
                        });
                        match tab{
                            Tab::Combos=>{
                                ui.horizontal_wrapped(|ui|{
                                    if let Some(triggers)=row["triggers"].as_array(){for (i,t) in triggers.iter().enumerate(){if i>0{ui.label(RichText::new("+").color(bench::dim()));}visual::action_chip_with_context(ui,t.as_str().unwrap_or("Unknown"),false,user_context.as_ref());}}
                                    ui.label(RichText::new("→").color(bench::accent()).strong());
                                    visual::action_chip_with_context(ui,row["output"].as_str().unwrap_or("Unknown"),true,user_context.as_ref());
                                });
                                if let (Some((variant,map)),Some(triggers))=(geometry,row["triggers"].as_array()){
                                    let layer=row["layer"].as_u64().and_then(|v|usize::try_from(v).ok());
                                    let chord=visual::chord_map(variant,map,triggers,layer);
                                    visual::mini_board(ui,variant,&s.identity.product,&chord);
                                }else{ui.label(RichText::new("No verified key positions for this read").small().color(bench::dim()));}
                            }
                            Tab::Macros=>{if let Ok(m)=serde_json::from_value::<MacroRow>(row.clone()){
                                ui.horizontal_wrapped(|ui|{metric(ui,m.operations.to_string(),"operations");metric(ui,m.encoded_bytes.to_string(),"bytes");metric(ui,m.text_steps.to_string(),"text steps");});
                            }}
                            Tab::Morse=>{
                                profile(ui,&row["profile"]);
                                if let Some(pats)=row["patterns"].as_array(){for p in pats{
                                    ui.horizontal_wrapped(|ui|{visual::gesture(ui,p["gesture"].as_str().unwrap_or(""));ui.label(RichText::new("→").color(bench::accent()));visual::action_chip_with_context(ui,p["action"].as_str().unwrap_or("Unknown"),true,user_context.as_ref());});
                                }}
                            }
                            Tab::Sticky=>{
                                ui.label(RichText::new(visual::release_label(row["release_key"].as_str().unwrap_or(""))).strong().color(bench::ink()));
                                ui.horizontal_wrapped(|ui|{metric(ui,visual::time(&row["wait_timeout_ms"]),"wait");metric(ui,visual::time(&row["hold_timeout_ms"]),"hold");ui.label(RichText::new(if row["release_on_layer_change"].as_bool()==Some(true){"Release on layer change"}else{"Keep across layers"}).small().color(bench::dim()));});
                                ui.label(RichText::new(format!("Ignore: {}",visual::ignore_group(&row["ignore"]))).small().color(bench::dim()));
                            }
                            Tab::Forks=>{
                                ui.horizontal_wrapped(|ui|{ui.label("Trigger");visual::action_chip_with_context(ui,row["trigger"].as_str().unwrap_or("Unknown"),false,user_context.as_ref());});
                                ui.horizontal_wrapped(|ui|{ui.label(RichText::new("If any match").small().color(bench::dim()));visual::action_chip_with_context(ui,row["positive"].as_str().unwrap_or("Unknown"),true,user_context.as_ref());ui.label(RichText::new("Otherwise").small().color(bench::dim()));visual::action_chip_with_context(ui,row["negative"].as_str().unwrap_or("Unknown"),false,user_context.as_ref());});
                                ui.label(RichText::new(format!("Match any: {}",visual::condition(&row["match_any"]))).color(bench::dim()).small());
                                ui.label(RichText::new(format!("Suppress when: {}",visual::condition(&row["match_none"]))).color(bench::dim()).small());
                                ui.label(RichText::new(format!("{} · Keep {}",visual::layer_mask(&row["layers"]),visual::modifiers(&row["kept_modifiers"]))).small().color(bench::dim()));
                            }
                        }
                        ui.push_id(("behavior-raw",tab.name(),slot),|ui|{
                            egui::CollapsingHeader::new(RichText::new("Technical details").small().color(bench::dim())).show(ui,|ui|{
                                let raw=serde_json::to_string_pretty(row).unwrap_or_default();
                                let mut text:String=raw.chars().take(3000).collect();
                                if raw.chars().count()>3000{text.push_str("\n…");}
                                ui.label(RichText::new(text).monospace().size(10.).color(bench::dim()));
                            });
                        });
                    });ui.add_space(6.);
                }
            });
        });action
    }
}
/// A recovery card has its own optional actions. Do not erase the Read again,
/// Back or Close chosen in the header when no card action was clicked.
fn keep_header_action(header:Option<Action>,card:Option<Action>)->Option<Action>{card.or(header)}
fn recovery_card(ui:&mut egui::Ui,access:Access,can_read:bool,reason:&str,geometry:Option<(&Variant,&str)>)->Option<Action>{
    let mut action=None;
    ui.add_space(12.);
    egui::Frame::new().fill(bench::plate_color()).corner_radius(10).inner_margin(egui::Margin::same(16)).show(ui,|ui|{
        let (title,detail)=if access==Access::Offline{("Keyboard disconnected","Choose the exact keyboard to continue.")}
        else if reason==UNSUPPORTED_SUMMARY{("Behavior format not supported","The selected owner uses a different summary format. Use matching Workbench or refresh the connection. No firmware change is needed to try again.")}
        else{("Behavior read unavailable","The selected owner did not return a complete summary. Refresh this read, or open the connection guide.")};
        ui.heading(RichText::new(title).color(bench::ink()));ui.label(RichText::new(detail).color(bench::dim()));
        if access==Access::ConnectUsb{
            if let Some((v,product))=geometry{visual::mini_board(ui,v,product,&visual::ChordMap::default());}
            ui.label(RichText::new("For editing, connect this keyboard with a USB data cable. Port location not verified.").small().color(bench::dim()));
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui|{
            if access==Access::Offline{
                if bench::primary(ui,"Choose keyboard",true){action=Some(Action::Devices);}
            }else if bench::primary(ui,"Refresh",can_read){action=Some(Action::Read);}
            match access{
                Access::ConnectUsb=>if ui.button("Connect by USB").clicked(){action=Some(Action::OpenEditGuide);},
                Access::ReadOnly|Access::Refresh|Access::DefaultLayout|Access::Relock=>if ui.button("Open editor").clicked(){action=Some(Action::OpenEditGuide);},
                _=>{}
            }
            if !can_read&&access!=Access::Offline&&ui.button("Choose keyboard").clicked(){action=Some(Action::Devices);}
        });
        egui::CollapsingHeader::new("Details").show(ui,|ui|{ui.label(RichText::new(reason).color(bench::dim()));});
    });
    action
}
fn matching_geometry<'a>(s:&Snapshot,r:&'a LayoutReply,index:usize)->Option<(&'a Variant,&'a Keymap)>{
    identity_geometry(&s.identity,r,index)
}
fn identity_geometry<'a>(id:&Identity,r:&'a LayoutReply,index:usize)->Option<(&'a Variant,&'a Keymap)>{
    // Layout is an independently captured read. Do not draw stale or foreign
    // geometry when the behavior owner or its session changed.
    if !r.connected||r.device.as_ref()!=Some(&id.product)||r.transport.as_ref()!=Some(&id.transport)||
        r.owner_identity.as_ref()!=Some(&id.serial)||r.session_generation!=Some(id.generation)||
        r.edit_session.as_ref().map(|e|e.instance.as_str())!=id.instance.as_deref(){return None}
    Some((r.layout.as_ref()?.variants.get(index)?,r.keymap.as_ref()?))
}
fn layer_caption(row:&Value,map:Option<&Keymap>)->String{
    if row["layer"].is_null(){return "All layers".into()}
    let Some(n)=row["layer"].as_u64().and_then(|v|usize::try_from(v).ok())else{return "Layer unavailable".into()};
    let name=map.and_then(|m|m.layer_names.get(n)).map(|s|s.trim()).unwrap_or("");
    layer_caption_name(n,name)
}
fn layer_caption_name(n:usize,name:&str)->String{
    let short=format!("L{n}");let long=format!("Layer {n}");
    let clean=[short.as_str(),long.as_str()].into_iter().find_map(|prefix|{
        let tail=name.strip_prefix(prefix)?;
        if tail.is_empty()||tail.chars().next().is_some_and(|c|matches!(c,' '|'·'|':'|'-')){Some(tail.trim_matches(|c:char|c.is_whitespace()||matches!(c,'·'|':'|'-')))}else{None}
    }).unwrap_or(name);
    if clean.is_empty(){long}else{format!("{clean} · {short}")}
}
fn num(v:&Value,key:&str)->String{v.get(key).and_then(Value::as_u64).map(|n|n.to_string()).unwrap_or("—".into())}
fn metric(ui:&mut egui::Ui,value:String,label:&str){
    egui::Frame::new().fill(bench::raised()).corner_radius(5).inner_margin(egui::Margin::symmetric(8,4)).show(ui,|ui|{
        ui.horizontal(|ui|{ui.label(RichText::new(value).strong().color(bench::ink()));ui.label(RichText::new(label).small().color(bench::dim()));});
    });
}
fn profile(ui:&mut egui::Ui,p:&Value){
    ui.horizontal_wrapped(|ui|{
        if let Some(mode)=p["mode"].as_str(){ui.label(RichText::new(mode).small().color(bench::dim()));}
        metric(ui,visual::profile_time(&p["hold_timeout_ms"]),"hold");
        metric(ui,visual::profile_time(&p["gap_timeout_ms"]),"gap");
        metric(ui,visual::time(&p["quick_tap_timeout_ms"]),"quick tap");
    });
}

#[cfg(test)]
mod tests{
    use super::*;
    fn sample()->Value{serde_json::json!({"schema":"tmk.behaviors.v1","connected":true,"identity":{"product":"SAM","serial":"rynk:fixture","transport":"usb","generation":1,"instance":null},
        "combos":{"state":"available","slots":1,"rows":[{"slot":0,"configured":true,"triggers":["A","B"],"output":"C","layer":null}]},
        "macros":{"state":"available","slots":1,"rows":[{"slot":0,"configured":true,"encoded_bytes":2,"operations":1,"text_steps":1}]},
        "morse":{"state":"unsupported","slots":0,"rows":[],"reason":"No slots"},"sticky":{"state":"unavailable","slots":1,"rows":[],"reason":"Read failed"},
        "forks":{"state":"unsupported","slots":0,"rows":[],"reason":"No slots"},"timings":null,"macro_space_bytes":16,"macro_writable":true})}
    #[test]
    fn recovery_card_without_a_click_preserves_header_read_and_close(){
        assert!(matches!(keep_header_action(Some(Action::Read),None),Some(Action::Read)));
        assert!(matches!(keep_header_action(Some(Action::Close),None),Some(Action::Close)));
        assert!(keep_header_action(None,None).is_none());
        assert!(matches!(keep_header_action(None,Some(Action::Read)),Some(Action::Read)));
        assert!(matches!(keep_header_action(None,Some(Action::Devices)),Some(Action::Devices)));
    }
    fn recovery_panel(which:u8)->Panel{
        let mut panel=Panel::default();panel.open=true;
        match which{
            0=>panel.error=Some("read failed".into()),
            1=>{},
            2=>{panel.snapshot=Some(Snapshot::parse(&sample().to_string()).unwrap());panel.tab=Tab::Sticky;},
            _=>unreachable!(),
        }
        panel
    }
    fn rendered_action(mut panel:Panel,point:egui::Pos2)->Option<Action>{
        let ctx=egui::Context::default();bench::install_fonts(&ctx);ctx.set_visuals(bench::visuals());
        ctx.style_mut(|s|{s.spacing.item_spacing=egui::vec2(8.,6.);s.spacing.button_padding=egui::vec2(10.,5.);s.spacing.interact_size=egui::vec2(40.,28.);});
        let mut action=None;
        let mut frame=|events:Vec<egui::Event>|{
            let input=egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1120.,900.))),events,..Default::default()};
            let _=ctx.run(input,|ctx|{action=panel.show(ctx,false,None,0,None,Access::Ready,true);});
        };
        frame(vec![]);frame(vec![]);
        frame(vec![egui::Event::PointerMoved(point),egui::Event::PointerButton{pos:point,button:egui::PointerButton::Primary,pressed:true,modifiers:egui::Modifiers::NONE}]);
        frame(vec![egui::Event::PointerButton{pos:point,button:egui::PointerButton::Primary,pressed:false,modifiers:egui::Modifiers::NONE}]);
        action
    }
    #[test]
    fn rendered_recovery_error_empty_and_unavailable_preserve_header_and_inline_actions(){
        // Exact Workbench 1120×900 layout: header Back at left, Read again and
        // Close at right; recovery card Refresh below message. Each case is
        // rendered and receives actual egui press/release input.
        for which in 0..3{
            assert!(matches!(rendered_action(recovery_panel(which),egui::pos2(1015.,37.)),Some(Action::Read)),"header Read again, branch {which}");
            assert!(matches!(rendered_action(recovery_panel(which),egui::pos2(75.,35.)),Some(Action::Close)),"header Back, branch {which}");
            assert!(matches!(rendered_action(recovery_panel(which),egui::pos2(1083.,37.)),Some(Action::Close)),"header Close, branch {which}");
            assert!((210..=280).step_by(5).any(|y|matches!(rendered_action(recovery_panel(which),egui::pos2(72.,y as f32)),Some(Action::Read))),"inline Refresh, branch {which}");
        }
    }
    #[test]
    fn layer_name_is_not_repeated_in_combo_caption(){
        assert_eq!(layer_caption_name(0,"L0 Base"),"Base · L0");
        assert_eq!(layer_caption_name(1,"Layer 1 · Symbols"),"Symbols · L1");
        assert_eq!(layer_caption_name(2,"L2"),"Layer 2");
        assert_eq!(layer_caption_name(1,"L10 Other"),"L10 Other · L1");
    }
    #[test]
    fn unknown_summary_format_is_not_mislabeled_as_disconnected(){
        let mut v=sample();v["schema"]=serde_json::json!("tmk.behaviors.v0");
        assert_eq!(Snapshot::parse(&v.to_string()).unwrap_err(),UNSUPPORTED_SUMMARY);
    }
    #[test]
    fn strict_summary_rejects_private_macro_payload_and_partial_slots(){
        let mut v=sample();assert!(Snapshot::parse(&v.to_string()).is_ok());
        v["macros"]["rows"][0]["content"]=serde_json::json!("private");assert!(Snapshot::parse(&v.to_string()).is_err());
        let mut v=sample();v["combos"]["slots"]=serde_json::json!(2);assert!(Snapshot::parse(&v.to_string()).is_err());
        let mut v=sample();v["combos"]["rows"][0].as_object_mut().unwrap().remove("configured");assert!(Snapshot::parse(&v.to_string()).is_err());
    }
    #[test]
    fn behavior_geometry_requires_exact_current_layout_identity(){
        let s=Snapshot::parse(&sample().to_string()).unwrap();
        let raw=serde_json::json!({"connected":true,"device":"SAM","transport":"usb","owner_identity":"rynk:fixture","session_generation":1,
            "layout":{"default_variant":0,"variants":[{"name":"Fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}}]}]},
            "keymap":{"rows":1,"cols":1,"layers":1,"labels":["A"],"actions":[{"Single":{"Key":{"Hid":"A"}}}]}});
        let mut r:LayoutReply=serde_json::from_value(raw).unwrap();
        assert!(matching_geometry(&s,&r,0).is_some());assert!(matching_geometry(&s,&r,1).is_none());
        r.owner_identity=Some("rynk:other".into());assert!(matching_geometry(&s,&r,0).is_none());
        r.owner_identity=Some("rynk:fixture".into());r.session_generation=Some(2);assert!(matching_geometry(&s,&r,0).is_none());
    }
    #[test]
    fn selected_identity_and_late_reply_fail_closed(){
        let s=Snapshot::parse(&sample().to_string()).unwrap();let id=s.identity.clone();let mut p=Panel::default();
        let n=p.begin(Some(id.clone())).unwrap();p.receive(n+1,Ok(s),Some(&id));assert!(p.is_pending()&&p.snapshot.is_none());
        let mut wrong=id.clone();wrong.serial="rynk:another".into();
        p.observe(Some(&wrong));assert!(!p.is_pending()&&p.snapshot.is_none());
        let n=p.begin(Some(id.clone())).unwrap();p.receive(n,Ok(Snapshot::parse(&sample().to_string()).unwrap()),Some(&id));assert!(p.snapshot.is_some());
        p.reset();assert!(!p.open&&p.snapshot.is_none());
    }
}
