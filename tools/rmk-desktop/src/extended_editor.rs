//! Structured editor for the supported guarded behavior subset.
//! JSON is internal exact wire evidence, not a user-editable interface.
use crate::editor_state;
use eframe::egui;
use serde::{Serialize,Deserialize};
use serde_json::{Value,json};
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub(crate) enum Kind{Morse,Sticky,Fork}
impl Kind{
    pub(crate) fn title(self)->&'static str{match self{Self::Morse=>"Morse / tap dance",Self::Sticky=>"Sticky profile",Self::Fork=>"Fork / key override"}}
    pub(crate) fn key(self)->&'static str{match self{Self::Morse=>"morse",Self::Sticky=>"sticky",Self::Fork=>"fork"}}
    pub(crate) fn slot_label(self,index:u8)->String{if self==Self::Sticky&&index==255{"Default profile (255)".into()}else{format!("Slot {index}")}}
    pub(crate) fn slot(self,index:u8)->Value{match self{Self::Morse=>json!({"Morse":index}),Self::Sticky=>json!({"Sticky":index}),Self::Fork=>json!({"Fork":index})}}
}
const MODS:[&str;8]=["left_ctrl","left_shift","left_alt","left_gui","right_ctrl","right_shift","right_alt","right_gui"];
const LEDS:[&str;5]=["num_lock","caps_lock","scroll_lock","compose","kana"];
const BUILTIN:[&str;9]=["alpha","number","symbol","navigation","modifier","media","mouse","left_hand","right_hand"];
const MOUSE:[&str;8]=["button1","button2","button3","button4","button5","button6","button7","button8"];
fn name(s:&str)->String{s.replace('_'," ")}
fn bools(fields:&[&str])->Value{Value::Object(fields.iter().map(|s|((*s).into(),json!(false))).collect())}
fn bits(v:&Value,keys:&[&str])->bool{v.as_object().is_some_and(|o|o.len()==keys.len()&&keys.iter().all(|k|o.get(*k).is_some_and(Value::is_boolean)))}
fn state_bits(v:&Value)->bool{v.as_object().is_some_and(|x|x.len()==3)&&bits(&v["modifiers"],&MODS)&&bits(&v["leds"],&LEDS)&&bits(&v["mouse"],&MOUSE)}
fn state_empty()->Value{json!({"modifiers":bools(&MODS),"leds":bools(&LEDS),"mouse":bools(&MOUSE)})}
fn empty_fork()->Value{json!({"trigger":"No","negative_output":"No","positive_output":"No","match_any":state_empty(),"match_none":state_empty(),"kept_modifiers":bools(&MODS),"bindable":false,"layers":u32::MAX})}
fn enabled_bits(v:&Value,keys:&[&str])->String{let s=keys.iter().filter(|k|v[**k]==true).map(|k|name(k)).collect::<Vec<_>>().join(" + ");if s.is_empty(){"None".into()}else{s}}
fn action_name(v:&Value)->String{
    if let Some(s)=editor_state::exact_hid(v){return s.into()}
    if let Some(s)=v.get("Key").and_then(|k|k.get("Hid")).and_then(Value::as_str){return s.into()}
    if v==&json!("Transparent"){return "Transparent".into()}
    if v==&json!("No"){return "None".into()}
    if let Some(m)=v.get("Modifier"){return enabled_bits(m,&MODS)}
    if let Some(a)=v.get("KeyWithModifier").and_then(Value::as_array).filter(|a|a.len()==2){return format!("{} + {}",a[0].as_str().map(str::to_owned).unwrap_or_else(||a[0].to_string()),enabled_bits(&a[1],&MODS));}
    if let Some(a)=v.get("Single"){return action_name(a)}
    format!("Existing typed action: {}",v.to_string().chars().take(240).collect::<String>())
}
fn candidates()->Vec<String>{
    let mut a:Vec<String>=(b'A'..=b'Z').map(|c|(c as char).to_string()).collect();
    a.extend((0..=9).map(|n|format!("Kc{n}")));
    a.extend(editor_state::ORDINARY.iter().map(|s|s.to_string()));a
}
fn hid_action(name:&str)->Option<Value>{editor_state::hid(name).and_then(|v|v.get("Single").cloned())}
fn pattern_steps(n:u16)->Option<Vec<Value>>{
    if n<2{return None}
    let length=15-n.leading_zeros();
    Some((0..length).rev().map(|shift|json!(if n&(1<<shift)==0{"tap"}else{"hold"})).collect())
}
fn time_label(v:&Value)->String{if v.is_null(){"Inherited".into()}else if v==&json!(0){"Off".into()}else{format!("{v} ms")}}
fn bool_label(v:&Value)->&'static str{match v.as_bool(){Some(true)=>"On",Some(false)=>"Off",None=>"Inherited"}}
fn bounded_ms(v:&Value,max:u64)->bool{v.as_u64().is_some_and(|n|n<=max)}
fn nullable_ms(v:&Value,max:u64,min:u64)->bool{v.is_null()||v.as_u64().is_some_and(|n|n>=min&&n<=max)}
fn timing(v:&Value)->bool{
    v.as_object().is_some_and(|o|o.len()==6&&["unilateral_tap","enable_flow_tap"].iter().all(|k|o.get(*k).is_some_and(|x|x.is_null()||x.is_boolean())))&&
    (v["mode"].is_null()||matches!(v["mode"].as_str(),Some("Normal"|"PermissiveHold"|"HoldOnOtherPress")))&&
    nullable_ms(&v["hold_timeout_ms"],8191,1)&&nullable_ms(&v["gap_timeout_ms"],8191,1)&&nullable_ms(&v["quick_tap_timeout_ms"],8191,0)
}
pub(crate) struct Draft{
    pub kind:Kind,pub index:u8,pub old:Value,pub fields:Value,max_patterns:usize,max_custom:usize,num_layers:u8,physical:Vec<(u8,u8)>,
}
impl Draft{
    pub(crate) fn from_inspect(kind:Kind,index:u8,result:&Value,physical:&[(u8,u8)])->Option<Self>{
        if result["ok"]!=true||result["stage"]!="extended_inspect"||result["kind"]!=json!(kind)||result["index"]!=index||result["write_attempted"]!=false{return None}
        let old=result.get("value")?.clone();if old["kind"]!=kind.key(){return None}
        let v=&old["value"];let max_patterns=usize::try_from(result["max_patterns_per_key"].as_u64()?).ok()?.min(64);
        let max_custom=usize::try_from(result["max_key_group_items"].as_u64()?).ok()?.min(64);
        let num_layers=u8::try_from(result["num_layers"].as_u64()?).ok()?;if !(1..=32).contains(&num_layers){return None}
        let fields=match kind{
            Kind::Morse=>{
                if !timing(&v["profile"]){return None}
                let actions=v["actions"].as_array()?;if actions.len()>max_patterns{return None}
                let patterns=actions.iter().map(|a|{
                    let a=a.as_array()?;if a.len()!=2{return None}
                    let n=u16::try_from(a[0].as_u64()?).ok()?;
                    Some(json!({"steps":pattern_steps(n)?,"action":a[1]}))
                }).collect::<Option<Vec<_>>>()?;
                json!({"timing":v["profile"],"patterns":patterns})
            },
            Kind::Sticky=>{
                if !matches!(v["release_on"]["key"].as_str(),Some("None"|"BeforePress"|"AfterPress"|"AfterRelease"))||!v["release_on"]["layer_change"].is_boolean()||
                    !bounded_ms(&v["wait_timeout_ms"],65535)||!bounded_ms(&v["hold_timeout_ms"],65535)||!bits(&v["ignore"]["builtin"],&BUILTIN)||
                    v["ignore"]["keys"].as_array()?.len()>max_custom{return None}
                json!({"release_on":v["release_on"],"builtin":v["ignore"]["builtin"],"custom":v["ignore"]["keys"],"wait_timeout_ms":v["wait_timeout_ms"],"hold_timeout_ms":v["hold_timeout_ms"]})
            },
            Kind::Fork=>{
                if !state_bits(&v["match_any"])||!state_bits(&v["match_none"])||!bits(&v["kept_modifiers"],&MODS)||
                    !v["bindable"].is_boolean()||!bounded_ms(&v["layers"],u32::MAX as u64){return None}v.clone()
            }
        };
        Some(Self{kind,index,old,fields,max_patterns,max_custom,num_layers,physical:physical.to_vec()})
    }
    pub(crate) fn wire(&self)->Value{
        if self.kind==Kind::Fork{json!({"kind":"fork","index":self.index,"expected":self.old["value"],"next":self.fields})}
        else{json!({"kind":self.kind.key(),"index":self.index,"expected":self.old["value"],"draft":self.fields})}
    }
    pub(crate) fn draw(&mut self,ui:&mut egui::Ui){
        ui.heading(self.kind.title());ui.label(self.kind.slot_label(self.index));
        match self.kind{
            Kind::Morse=>{
                let t=&mut self.fields["timing"];
                ui.horizontal_wrapped(|ui|{optional_bool(ui,"Flow tap",&mut t["enable_flow_tap"]);optional_bool(ui,"Unilateral tap",&mut t["unilateral_tap"]);});
                select(ui,"Decision mode",&mut t["mode"],&[Value::Null,json!("Normal"),json!("PermissiveHold"),json!("HoldOnOtherPress")]);
                optional_ms(ui,"Hold",&mut t["hold_timeout_ms"],1,8191);optional_ms(ui,"Gap",&mut t["gap_timeout_ms"],1,8191);optional_ms(ui,"Quick tap",&mut t["quick_tap_timeout_ms"],0,8191);
                ui.separator();ui.label("Tap / hold patterns");
                let Some(patterns)=self.fields["patterns"].as_array_mut()else{return};let mut remove=None;
                for (i,p) in patterns.iter_mut().enumerate(){ui.push_id(i,|ui|{
                    ui.group(|ui|{
                        if let Some(steps)=p["steps"].as_array_mut(){ui.horizontal_wrapped(|ui|{
                            for (j,s) in steps.iter_mut().enumerate(){ui.push_id(j,|ui|select(ui,"Step",s,&[json!("tap"),json!("hold")]));}
                            if ui.add_enabled(steps.len()<15,egui::Button::new("Add tap")).clicked(){steps.push(json!("tap"))}
                            if ui.add_enabled(steps.len()>1,egui::Button::new("Remove last")).clicked(){steps.pop();}
                        });}
                        action_picker(ui,"Output",&mut p["action"],false,false);
                        if ui.button("Remove pattern").clicked(){remove=Some(i);}
                    });
                });}if let Some(i)=remove{patterns.remove(i);}
                if ui.add_enabled(patterns.len()<self.max_patterns,egui::Button::new("Add pattern")).clicked(){patterns.push(json!({"steps":["tap"],"action":hid_action("A")}));}
            },
            Kind::Sticky=>{
                select(ui,"Release on next key",&mut self.fields["release_on"]["key"],&[json!("None"),json!("BeforePress"),json!("AfterPress"),json!("AfterRelease")]);
                check(ui,"Release on layer change",&mut self.fields["release_on"]["layer_change"]);
                ms(ui,"Wait timeout",&mut self.fields["wait_timeout_ms"],0,65535);ms(ui,"Hold timeout",&mut self.fields["hold_timeout_ms"],0,65535);
                ui.label("Ignored groups");bit_controls(ui,&mut self.fields["builtin"],&BUILTIN);
                ui.label("Ignored physical keys / actions");
                let Some(custom)=self.fields["custom"].as_array_mut()else{return};let mut remove=None;
                for (i,item) in custom.iter().enumerate(){ui.horizontal(|ui|{
                    if let Some(pos)=item.get("Pos"){ui.label(format!("Row {} / col {}",pos["row"],pos["col"]));}
                    else if let Some(a)=item.get("Action"){ui.label(action_name(a));}
                    else{ui.label("Existing custom entry");}
                    if ui.button("Remove").clicked(){remove=Some(i);}
                });}if let Some(i)=remove{custom.remove(i);}
                ui.menu_button("Add ignored physical key",|ui|for &(r,c) in &self.physical{
                    let value=json!({"Pos":{"row":r,"col":c}});
                    if ui.add_enabled(custom.len()<self.max_custom&&!custom.contains(&value),egui::Button::new(format!("Row {r} / col {c}"))).clicked(){custom.push(value);ui.close_menu();}
                });
            },
            Kind::Fork=>{
                action_picker(ui,"Trigger",&mut self.fields["trigger"],true,false);action_picker(ui,"Positive output",&mut self.fields["positive_output"],true,false);
                action_picker(ui,"Negative output",&mut self.fields["negative_output"],true,true);
                for (key,title) in [("match_any","Match any active"),("match_none","Suppress when active")]{
                    ui.collapsing(title,|ui|{ui.label("Modifiers");bit_controls(ui,&mut self.fields[key]["modifiers"],&MODS);
                        ui.label("LEDs");bit_controls(ui,&mut self.fields[key]["leds"],&LEDS);});
                }
                ui.label("Keep modifiers");bit_controls(ui,&mut self.fields["kept_modifiers"],&MODS);
                ui.label("Mouse conditions and chained overrides are read-only.");
                let mut mask=self.fields["layers"].as_u64().unwrap_or(0) as u32;
                if ui.button("All layers").clicked(){mask=u32::MAX;}
                let allocated=if self.num_layers==32{u32::MAX}else{(1u32<<self.num_layers)-1};
                ui.horizontal_wrapped(|ui|for i in 0..self.num_layers{let mut enabled=mask&(1<<i)!=0;if ui.checkbox(&mut enabled,i.to_string()).changed(){mask&=allocated;if enabled{mask|=1<<i}else{mask&=!(1<<i)}}});
                self.fields["layers"]=json!(mask);
                if ui.button("Remove this fork").clicked(){self.fields=empty_fork();}
            },
        }
    }
}
fn check(ui:&mut egui::Ui,label:&str,v:&mut Value){if let Some(mut b)=v.as_bool(){if ui.checkbox(&mut b,label).changed(){*v=json!(b);}}}
fn bit_controls(ui:&mut egui::Ui,v:&mut Value,keys:&[&str]){ui.horizontal_wrapped(|ui|for k in keys{check(ui,&name(k),&mut v[*k]);});}
fn option_label(v:&Value)->&str{match v.as_str(){
    None=>"Inherit",Some("None")=>"Never",Some("BeforePress")=>"Before next key press",Some("AfterPress")=>"After next key press",Some("AfterRelease")=>"After next key release",
    Some("PermissiveHold")=>"Permissive hold",Some("HoldOnOtherPress")=>"Hold on other key press",Some("tap")=>"Tap",Some("hold")=>"Hold",Some(s)=>s}}
fn select(ui:&mut egui::Ui,label:&str,v:&mut Value,values:&[Value]){
    ui.horizontal(|ui|{ui.label(label);egui::ComboBox::from_id_salt(label).selected_text(option_label(v)).show_ui(ui,|ui|for val in values{
        ui.selectable_value(v,val.clone(),option_label(val));
    });});
}
fn optional_bool(ui:&mut egui::Ui,label:&str,v:&mut Value){
    ui.horizontal(|ui|{ui.label(label);for (name,c) in [("Inherit",Value::Null),("On",json!(true)),("Off",json!(false))]{ui.selectable_value(v,c,name);}});
}
fn ms(ui:&mut egui::Ui,label:&str,v:&mut Value,min:u64,max:u64){
    if let Some(mut n)=v.as_u64(){ui.horizontal(|ui|{ui.label(label);if ui.add(egui::DragValue::new(&mut n).range(min..=max).suffix(" ms")).changed(){*v=json!(n);}});}
}
fn optional_ms(ui:&mut egui::Ui,label:&str,v:&mut Value,min:u64,max:u64){
    let mut explicit=!v.is_null();ui.horizontal(|ui|{if ui.checkbox(&mut explicit,format!("{label} override")).changed(){*v=if explicit{json!(min.max(100))}else{Value::Null};}if explicit{ms(ui,label,v,min,max);}});
}
fn action_picker(ui:&mut egui::Ui,label:&str,v:&mut Value,key_action:bool,transparent:bool){
    ui.horizontal(|ui|{ui.label(label);egui::ComboBox::from_id_salt(label).selected_text(action_name(v)).show_ui(ui,|ui|{
        if transparent{ui.selectable_value(v,json!("Transparent"),"Transparent");}
        for name in candidates(){if let Some(a)=if key_action{editor_state::hid(&name)}else{hid_action(&name)}{ui.selectable_value(v,a,name);}}
    });});
}
pub(crate) fn summarize(ui:&mut egui::Ui,kind:Kind,value:&Value){
    let v=&value["value"];
    match kind{
        Kind::Morse=>{
            ui.label(format!("Decision: {}",option_label(&v["profile"]["mode"])));
            ui.label(format!("Hold: {}   Gap: {}",time_label(&v["profile"]["hold_timeout_ms"]),time_label(&v["profile"]["gap_timeout_ms"])));
            ui.label(format!("Quick tap: {}",time_label(&v["profile"]["quick_tap_timeout_ms"])));
            ui.label(format!("Flow tap: {}   Unilateral: {}",bool_label(&v["profile"]["enable_flow_tap"]),bool_label(&v["profile"]["unilateral_tap"])));
            if let Some(actions)=v["actions"].as_array(){if actions.is_empty(){ui.label("No patterns");}for a in actions{
                if let Some(steps)=a[0].as_u64().and_then(|n|u16::try_from(n).ok()).and_then(pattern_steps){
                    ui.label(format!("{} → {}",steps.iter().map(option_label).collect::<Vec<_>>().join(" + "),action_name(&a[1])));}
            }}
        },
        Kind::Sticky=>{
            ui.label(format!("Release: {}",option_label(&v["release_on"]["key"])));
            ui.label(format!("Release on layer change: {}",bool_label(&v["release_on"]["layer_change"])));
            ui.label(format!("Wait: {}   Hold: {}",time_label(&v["wait_timeout_ms"]),time_label(&v["hold_timeout_ms"])));
            let enabled=BUILTIN.iter().filter(|k|v["ignore"]["builtin"][**k]==true).map(|k|name(k)).collect::<Vec<_>>().join(", ");
            ui.label(format!("Ignore groups: {}",if enabled.is_empty(){"None".into()}else{enabled}));
            if let Some(keys)=v["ignore"]["keys"].as_array(){for k in keys{if let Some(pos)=k.get("Pos"){ui.label(format!("Ignore row {} / col {}",pos["row"],pos["col"]));}else if let Some(a)=k.get("Action"){ui.label(format!("Ignore {}",action_name(a)));}}}
        },
        Kind::Fork=>{
            ui.label(format!("{} → {}",action_name(&v["trigger"]),action_name(&v["positive_output"])));
            ui.label(format!("Otherwise: {}",action_name(&v["negative_output"])));
            for (key,title) in [("match_any","Match any"),("match_none","Suppress when")]{
                let enabled=MODS.iter().filter(|k|v[key]["modifiers"][**k]==true).chain(LEDS.iter().filter(|k|v[key]["leds"][**k]==true)).chain(MOUSE.iter().filter(|k|v[key]["mouse"][**k]==true)).map(|k|name(k)).collect::<Vec<_>>().join(", ");
                ui.label(format!("{title}: {}",if enabled.is_empty(){"None".into()}else{enabled}));}
            ui.label(format!("Keep modifiers: {}",enabled_bits(&v["kept_modifiers"],&MODS)));
            let mask=v["layers"].as_u64().unwrap_or(0) as u32;
            let layers=if mask==u32::MAX{"All".into()}else{(0..32).filter(|i|mask&(1u32<<*i)!=0).map(|i|i.to_string()).collect::<Vec<_>>().join(", ")};
            ui.label(format!("Layers: {layers}"));
            if v["bindable"]==true{ui.label("Chained override");}
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn inspect(kind:Kind,index:u8,value:Value)->Value{json!({"ok":true,"stage":"extended_inspect","kind":kind,"index":index,"value":{"kind":kind.key(),"value":value},
        "max_patterns_per_key":4,"max_key_group_items":4,"num_layers":2,"write_attempted":false})}
    #[test]
    fn packed_morse_patterns_and_inheritance_roundtrip_to_typed_draft(){
        let timing=json!({"unilateral_tap":null,"enable_flow_tap":false,"mode":"Normal","hold_timeout_ms":200,"gap_timeout_ms":180,"quick_tap_timeout_ms":0});
        let old=json!({"profile":timing,"actions":[[2,hid_action("A")],[5,hid_action("C")]]});
        let mut d=Draft::from_inspect(Kind::Morse,0,&inspect(Kind::Morse,0,old.clone()),&[(0,0)]).unwrap();
        assert_eq!(d.fields["patterns"][0]["steps"],json!(["tap"]));assert_eq!(d.fields["patterns"][1]["steps"],json!(["tap","hold"]));
        d.fields["timing"]["quick_tap_timeout_ms"]=Value::Null;
        assert_eq!(d.wire()["expected"],old);assert!(d.wire()["draft"]["timing"]["quick_tap_timeout_ms"].is_null());
        assert!(Draft::from_inspect(Kind::Morse,1,&inspect(Kind::Morse,0,old),&[]).is_none());
    }
    #[test]
    fn sticky_and_fork_preserve_exact_expected_values(){
        let old=json!({"release_on":{"key":"AfterRelease","layer_change":false},"ignore":{"builtin":bools(&BUILTIN),"keys":[{"Pos":{"row":0,"col":0}}]},"wait_timeout_ms":200,"hold_timeout_ms":0});
        let mut d=Draft::from_inspect(Kind::Sticky,255,&inspect(Kind::Sticky,255,old.clone()),&[(0,0)]).unwrap();
        d.fields["wait_timeout_ms"]=json!(300);assert_eq!(d.wire()["expected"],old);assert_eq!(d.wire()["draft"]["custom"],old["ignore"]["keys"]);
        let old=empty_fork();let mut d=Draft::from_inspect(Kind::Fork,0,&inspect(Kind::Fork,0,old.clone()),&[]).unwrap();
        d.fields["trigger"]=editor_state::hid("A").unwrap();d.fields["match_any"]["modifiers"]["left_shift"]=true.into();
        assert_eq!(d.wire()["expected"],old);assert_eq!(d.wire()["next"]["match_any"]["modifiers"]["left_shift"],true);
    }
}
