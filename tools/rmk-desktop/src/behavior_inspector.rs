//! First-class read-only behavior browser for the exact selected owner.
//! No edits, unlocking, macro contents, exports or analytics.
use super::{Status,bench,valid_owner_serial};
use eframe::egui::{self,RichText};
use serde::Deserialize;
use serde_json::Value;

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
pub(crate) struct Snapshot{schema:String,connected:bool,identity:Identity,combos:Section,macros:Section,morse:Section,sticky:Section,forks:Section,timings:Option<Value>,macro_space_bytes:u16,macro_writable:bool}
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
        let s:Self=serde_json::from_str(raw).map_err(|_|"Behavior information unavailable from the selected owner".to_string())?;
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
pub(crate) enum Action{Close,Read,EditCombos,EditExtended(crate::extended_editor::Kind,u8)}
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
    pub(crate) fn show(&mut self,ctx:&egui::Context,combo_edit_available:bool)->Option<Action>{
        let mut action=None;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(20))).show(ctx,|ui|{
            ui.horizontal(|ui|{
                ui.heading(RichText::new("Keyboard behavior").font(bench::display(25.)).color(bench::ink()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if ui.button("Back to keyboard").clicked(){action=Some(Action::Close);}
                    if ui.add_enabled(!self.is_pending(),egui::Button::new("Read again")).clicked(){action=Some(Action::Read);}
                });
            });
            ui.label(RichText::new("Live selected owner · inspection only").color(bench::dim()));
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui|for tab in Tab::ALL{if bench::tab(ui,tab.name(),self.tab==tab,28.).clicked(){self.tab=tab;}});
            ui.separator();
            if self.tab==Tab::Combos{
                if ui.add_enabled(combo_edit_available&&!self.is_pending(),egui::Button::new("Edit combos")).clicked(){action=Some(Action::EditCombos);}
                if !combo_edit_available{ui.label(RichText::new("Guarded USB required to edit.").color(bench::dim()));}
            }
            if self.is_pending(){ui.spinner();ui.label(RichText::new("Reading keyboard behavior…").color(bench::accent()));return}
            if let Some(e)=&self.error{ui.label(RichText::new(e).color(bench::error()));return}
            let Some(s)=&self.snapshot else{ui.label("Read the selected keyboard to see its actual behavior.");return};
            ui.label(RichText::new(format!("{} · {} · {}",s.identity.product,s.identity.serial,s.identity.transport.to_uppercase())).color(bench::accent()));
            let sec=match self.tab{Tab::Combos=>&s.combos,Tab::Macros=>&s.macros,Tab::Morse=>&s.morse,Tab::Sticky=>&s.sticky,Tab::Forks=>&s.forks};
            if sec.state!="available"{ui.label(RichText::new(sec.reason.as_deref().unwrap_or("Behavior unavailable")).color(bench::dim()));return}
            ui.label(RichText::new(format!("{} {} allocated",sec.slots,if self.tab==Tab::Sticky{"profiles (including default)"}else{"slots"})).color(bench::dim()));
            if self.tab==Tab::Macros{
                ui.label(format!("Macro storage: {} bytes · {}",s.macro_space_bytes,if s.macro_writable{"View only in Workbench"}else{"Read-only firmware"}));
                ui.label(RichText::new("The local owner reads macro slots to count operations. Macro contents are not returned to Workbench or saved.").color(bench::dim()));
            }
            if let Some(t)=&s.timings{
                if self.tab==Tab::Combos{ui.label(format!("Combo timeout: {} ms",num(t,"combo_timeout_ms")));}
                if self.tab==Tab::Morse{ui.label(format!("Prior idle: {} ms",num(t,"morse_prior_idle_time_ms")));profile(ui,&t["morse_default"]);}
            }else if matches!(self.tab,Tab::Combos|Tab::Morse){ui.label(RichText::new("Global timing read unavailable").color(bench::dim()));}
            egui::ScrollArea::vertical().show(ui,|ui|{
                let mut shown=0;
                for row in &sec.rows{
                    if self.tab!=Tab::Sticky&&row.get("configured").and_then(Value::as_bool)==Some(false)&&!(combo_edit_available&&matches!(self.tab,Tab::Morse|Tab::Forks)){continue}
                    shown+=1;
                    egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::same(12)).corner_radius(8).show(ui,|ui|{
                        ui.set_min_width((ui.available_width()-4.).max(1.));
                        let slot=row.get("slot").and_then(Value::as_u64);
                        ui.label(RichText::new(if self.tab==Tab::Sticky&&slot==Some(255){"Default profile".into()}else{format!("Slot {}",num(row,"slot"))}).strong().color(bench::accent()));
                        let editable_kind=match self.tab{Tab::Morse=>Some(crate::extended_editor::Kind::Morse),Tab::Sticky=>Some(crate::extended_editor::Kind::Sticky),Tab::Forks=>Some(crate::extended_editor::Kind::Fork),_=>None};
                        if let (Some(kind),Some(index))=(editable_kind,slot.and_then(|n|u8::try_from(n).ok())){
                            if ui.add_enabled(combo_edit_available&&!self.is_pending(),egui::Button::new("Edit this slot")).clicked(){action=Some(Action::EditExtended(kind,index));}
                        }
                        match self.tab{
                            Tab::Combos=>{ui.label(format!("{} → {}",labels(&row["triggers"]),label(row,"output")));ui.label(if row["layer"].is_null(){"All layers".into()}else{format!("Layer {}",num(row,"layer"))});},
                            Tab::Macros=>{if let Ok(m)=serde_json::from_value::<MacroRow>(row.clone()){ui.label(format!("{} operations · {} encoded bytes · {} text steps",m.operations,m.encoded_bytes,m.text_steps));}},
                            Tab::Morse=>{profile(ui,&row["profile"]);if let Some(pats)=row["patterns"].as_array(){for p in pats{ui.label(format!("{} → {}",label(p,"gesture"),label(p,"action")));}}},
                            Tab::Sticky=>{ui.label(format!("Release: {} · On layer change: {}",label(row,"release_key"),flag(row,"release_on_layer_change")));ui.label(format!("Wait {} ms · Hold {} ms",num(row,"wait_timeout_ms"),num(row,"hold_timeout_ms")));ui.label(format!("Ignore: {}",safe_json(&row["ignore"])));},
                            Tab::Forks=>{ui.label(format!("Trigger: {}",label(row,"trigger")));ui.label(format!("Match: {} · No match: {}",label(row,"positive"),label(row,"negative")));ui.label(format!("Any {} · None {}",safe_json(&row["match_any"]),safe_json(&row["match_none"])));ui.label(format!("Layer mask {} · Chain {} · Keep {}",num(row,"layers"),flag(row,"bindable"),safe_json(&row["kept_modifiers"])));}
                        }
                    });ui.add_space(6.);
                }
                if shown==0{ui.label("No configured entries in the allocated slots.");}
            });
        });action
    }
}
fn num(v:&Value,key:&str)->String{v.get(key).and_then(Value::as_u64).map(|n|n.to_string()).unwrap_or("—".into())}
fn flag(v:&Value,key:&str)->&'static str{match v.get(key).and_then(Value::as_bool){Some(true)=>"Yes",Some(false)=>"No",None=>"—"}}
fn label(v:&Value,key:&str)->String{v.get(key).and_then(Value::as_str).map(|s|s.chars().take(180).collect()).unwrap_or("—".into())}
fn labels(v:&Value)->String{v.as_array().map(|a|a.iter().filter_map(Value::as_str).map(|s|s.chars().take(100).collect::<String>()).collect::<Vec<_>>().join(" + ")).unwrap_or("—".into())}
fn safe_json(v:&Value)->String{v.to_string().chars().take(350).collect()}
fn profile(ui:&mut egui::Ui,p:&Value){
    ui.label(format!("Mode {} · Hold {} ms · Gap {} ms · Quick tap {} ms",label(p,"mode"),num(p,"hold_timeout_ms"),num(p,"gap_timeout_ms"),num(p,"quick_tap_timeout_ms")));
    ui.label(format!("Flow tap {} · Unilateral tap {} · — = firmware default",flag(p,"flow_tap"),flag(p,"unilateral_tap")));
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
    fn strict_summary_rejects_private_macro_payload_and_partial_slots(){
        let mut v=sample();assert!(Snapshot::parse(&v.to_string()).is_ok());
        v["macros"]["rows"][0]["content"]=serde_json::json!("private");assert!(Snapshot::parse(&v.to_string()).is_err());
        let mut v=sample();v["combos"]["slots"]=serde_json::json!(2);assert!(Snapshot::parse(&v.to_string()).is_err());
        let mut v=sample();v["combos"]["rows"][0].as_object_mut().unwrap().remove("configured");assert!(Snapshot::parse(&v.to_string()).is_err());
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
