//! Presentation-only helpers for the read-only behavior browser.
//! The owner still supplies bounded debug strings. Only recognized forms are
//! converted to labels; exact typed layout matches are conservative and never
//! authorize an edit or prove a reachable chord.
use crate::{bench,case_reference,portable::{self,Keymap,Variant}};
use eframe::egui::{self,Pos2,Rect,RichText,Shape,Stroke,Vec2};
use serde::Deserialize;
use serde_json::{json,Value};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct DisplayAction{pub label:String,pub category:&'static str}
fn wrap<'a>(s:&'a str,name:&str)->Option<&'a str>{
    let inner=s.strip_prefix(name)?.strip_prefix('(')?.strip_suffix(')')?;
    // Avoid interpreting extra trailing arguments or malformed parentheses.
    let mut depth=0i32;
    for c in inner.chars(){match c{'('=>depth+=1,')'=>{depth-=1;if depth<0{return None}},_=>{}}}
    (depth==0).then_some(inner)
}
fn token(s:&str)->bool{!s.is_empty()&&s.len()<=64&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')}
fn index(s:&str)->Option<u8>{let n=s.parse::<u8>().ok()?;(n.to_string()==s).then_some(n)}
fn display(label:impl Into<String>,category:&'static str)->DisplayAction{DisplayAction{label:label.into(),category}}
fn keyboard_label(name:&str)->Option<&'static str>{Some(match name{
    "Bootloader"=>"Bootloader","Reboot"=>"Restart keyboard","ClearEeprom"=>"Reset saved settings",
    "ComboOn"=>"Enable combos","ComboOff"=>"Disable combos","ComboToggle"=>"Toggle combos",
    "CapsWordToggle"=>"Toggle Caps Word",_=>return None,
})}
fn layer_label(tag:&str)->Option<&'static str>{Some(match tag{
    "LayerOn"=>"Hold layer","LayerOff"=>"Turn off layer","LayerToggle"=>"Toggle layer",
    "DefaultLayer"=>"Default layer","LayerToggleOnly"=>"Switch to layer","PersistentDefaultLayer"=>"Save default layer",
    _=>return None,
})}
fn hid_face(s:&str)->String{match s{
    "LCtrl"=>"Left Ctrl".into(),"RCtrl"=>"Right Ctrl".into(),"LShift"=>"Left Shift".into(),"RShift"=>"Right Shift".into(),
    "LAlt"=>"Left Alt".into(),"RAlt"=>"Right Alt".into(),"LGui"=>"Left GUI".into(),"RGui"=>"Right GUI".into(),
    _=>portable::hid_label(s),
}}
fn modifier_list(raw:&str)->Option<(String,Value)>{
    let body=raw.strip_prefix('[')?.strip_suffix(']')?;
    let mut active=BTreeSet::new();
    if !body.is_empty(){for item in body.split(',').map(str::trim){
        if !["LCtrl","LShift","LAlt","LGui","RCtrl","RShift","RAlt","RGui"].contains(&item)||!active.insert(item){return None}
    }}
    let pairs=[("LCtrl","left_ctrl"),("LShift","left_shift"),("LAlt","left_alt"),("LGui","left_gui"),("RCtrl","right_ctrl"),("RShift","right_shift"),("RAlt","right_alt"),("RGui","right_gui")];
    let value=Value::Object(pairs.iter().map(|(short,name)|(name.to_string(),json!(active.contains(short)))).collect());
    let names=pairs.iter().filter(|(short,_)|active.contains(short)).map(|(short,_)|hid_face(short)).collect::<Vec<_>>().join(" + ");
    Some((if names.is_empty(){"No modifiers".into()}else{names},value))
}
fn action(s:&str)->Option<(DisplayAction,Value)>{
    if s=="No"{return Some((display("No action",""),json!("No")))}
    if let Some(k)=wrap(s,"Key"){
        for (variant,kind) in [("Hid","Key"),("Consumer","Media"),("SystemControl","System")]{
            if let Some(v)=wrap(k,variant).filter(|x|token(x)){
                let label=if variant=="Hid"{hid_face(v)}else{v.to_string()};
                return Some((display(label,kind),json!({"Key":{(variant):v}})));
            }
        }
        return None
    }
    if let Some(v)=wrap(s,"Modifier"){let (label,m)=modifier_list(v)?;return Some((display(label,"Modifier"),json!({"Modifier":m})))}
    if let Some(v)=wrap(s,"KeyWithModifier"){let parts=split_args(v);if parts.len()!=2||!token(parts[0]){return None}let (label,m)=modifier_list(parts[1])?;return Some((display(format!("{label} + {}",hid_face(parts[0])),"Key"),json!({"KeyWithModifier":[parts[0],m]})))}
    if let Some(v)=wrap(s,"LayerOnWithModifier"){let parts=split_args(v);if parts.len()!=2{return None}let n=index(parts[0])?;let (label,m)=modifier_list(parts[1])?;return Some((display(format!("Hold layer {n} + {label}"),"Layer"),json!({"LayerOnWithModifier":[n,m]})))}
    if s=="TriLayerLower"||s=="TriLayerUpper"{return Some((display(if s=="TriLayerLower"{"Tri-layer lower"}else{"Tri-layer upper"},"Layer"),json!(s)))}
    if let Some(v)=wrap(s,"KeyboardControl"){return Some((display(keyboard_label(v)?,"Keyboard"),json!({"KeyboardControl":v})))}
    for tag in ["LayerOn","LayerOff","LayerToggle","DefaultLayer","LayerToggleOnly","PersistentDefaultLayer"]{
        if let Some(n)=wrap(s,tag).and_then(index){return Some((display(format!("{} {}",layer_label(tag)?,n),"Layer"),json!({(tag):n})))}
    }
    if let Some(n)=wrap(s,"TriggerMacro").and_then(index){return Some((display(format!("Macro {n}"),"Macro"),json!({"TriggerMacro":n})))}
    if let Some(n)=wrap(s,"User").and_then(index){return Some((display("Custom firmware action","Custom"),json!({"User":n})))}
    if let Some(v)=wrap(s,"Special"){
        let name=match v{"GraveEscape"=>"Grave / Esc","Repeat"=>"Repeat key",_=>return None};
        return Some((display(name,"Special"),json!({"Special":v})))
    }
    None
}
fn split_args(s:&str)->Vec<&str>{
    let mut parts=Vec::new();let mut depth=0i32;let mut begin=0;
    for (i,c) in s.char_indices(){match c{'('| '['|'{' =>depth+=1,')'|']'|'}'=>depth-=1,',' if depth==0=>{parts.push(s[begin..i].trim());begin=i+1},_=>{}}if depth<0{return vec![]}}
    if depth!=0{return vec![]}parts.push(s[begin..].trim());parts
}
pub(crate) fn describe(raw:&str)->DisplayAction{
    if raw=="Transparent"{return display("Pass through","")}
    for tag in ["Single","Tap"]{
        if let Some(inner)=wrap(raw,tag){
            if let Some((mut d,_))=action(inner){
                if tag=="Tap"{d.label=format!("Tap {}",d.label);d.category="Tap";}
                return d
            }
        }
    }
    if let Some(n)=wrap(raw,"Morse").and_then(index){return display(format!("Morse {n}"),"Gesture")}
    if let Some(inner)=wrap(raw,"Sticky"){let a=split_args(inner);if a.len()==2&&index(a[1]).is_some(){return display(format!("Sticky {}",action(a[0]).map(|v|v.0.label).unwrap_or_else(||"action".into())),"Sticky")}}
    if let Some(inner)=wrap(raw,"TapHold"){let a=split_args(inner);if a.len()==3&&index(a[2]).is_some(){return display(format!("{} / {}",action(a[0]).map(|v|v.0.label).unwrap_or_else(||"Tap".into()),action(a[1]).map(|v|v.0.label).unwrap_or_else(||"Hold".into())),"Tap / hold")}}
    if let Some((d,_))=action(raw){return d}
    // Legacy synthetic summaries used bare ordinary HID labels. Do not guess
    // arbitrary strings or user-code meanings.
    if crate::editor_state::ordinary(raw){return display(hid_face(raw),"Key")}
    display("Unknown action","Details")
}
fn typed_trigger(raw:&str)->Option<Value>{
    // Only simple exact actions: RMK's tap-hold/sticky profile-insensitive
    // equality and layer fallthrough are deliberately not reconstructed here.
    for tag in ["Single","Tap"]{
        if let Some(inner)=wrap(raw,tag){
            let (_,a)=action(inner)?;
            if a==json!("No"){return None}
            return Some(json!({(tag):a}))
        }
    }
    crate::editor_state::hid(raw)
}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UserActionContext{mapping:String,ble_profiles:u8,usb_confirmed:bool,split:bool,dongle:bool}
impl UserActionContext{
    pub(crate) fn parse(v:&Value)->Option<Self>{
        let context:Self=serde_json::from_value(v.clone()).ok()?;
        (context.mapping=="tmk-rmk-0.9.0-user-actions-v1"&&(1..=250).contains(&context.ble_profiles)).then_some(context)
    }
    fn meaning(&self,id:u8)->Option<(DisplayAction,&'static str)>{
        let n=self.ble_profiles;
        if id<n{return Some((display(format!("Bluetooth profile {id}"),"Bluetooth"),"Press to select this zero-based Bluetooth profile. Holding for 5 seconds may re-pair it."))}
        Some(match id-n{
            0=>(display("Next Bluetooth profile","Bluetooth"),"Select next allocated Bluetooth profile on release."),
            1=>(display("Previous Bluetooth profile","Bluetooth"),"Select previous allocated Bluetooth profile on release."),
            2=>(display("Clear Bluetooth bond","Bluetooth"),"Clears the current profile's bond on release."),
            3 if self.usb_confirmed=>(display("Toggle USB / Bluetooth","Connection"),"Toggle the preferred host transport on release."),
            4 if self.split=>(display("Clear split peer pairing","Bluetooth"),"Hold for 5 seconds to clear the split peer."),
            5 if self.dongle=>(display("Dongle profile","Bluetooth"),"Press selects the dongle profile; holding for 5 seconds may re-pair it."),
            _=>return None
        })
    }
}
fn describe_context(raw:&str,context:Option<&UserActionContext>)->(DisplayAction,Option<&'static str>){
    let (inner,tap)=if let Some(s)=wrap(raw,"Single"){(s,false)}else if let Some(s)=wrap(raw,"Tap"){(s,true)}else{(raw,false)};
    if let Some(n)=wrap(inner,"User").and_then(index){
        if let Some((mut d,hint))=context.and_then(|c|c.meaning(n)){
            if tap{d.label=format!("Tap {}",d.label);}
            return (d,Some(hint))
        }
    }
    (describe(raw),None)
}
pub(crate) fn action_chip(ui:&mut egui::Ui,raw:&str,output:bool){action_chip_with_context(ui,raw,output,None)}
pub(crate) fn action_chip_with_context(ui:&mut egui::Ui,raw:&str,output:bool,context:Option<&UserActionContext>){
    let (d,hint)=describe_context(raw,context);
    egui::Frame::new().fill(if output{bench::accent_fill()}else{bench::key()})
        .stroke(Stroke::new(1.,if output{bench::accent()}else{bench::key_edge()})).corner_radius(6)
        .inner_margin(egui::Margin::symmetric(9,5)).show(ui,|ui|{
            ui.label(RichText::new(d.label).font(bench::mono_bold(15.)).color(if output{bench::accent()}else{bench::ink()}));
        }).response.on_hover_text(if let Some(hint)=hint{format!("{hint}\nTechnical: {raw}")}else if d.category.is_empty(){raw.to_string()}else{format!("{} · {}",d.category,raw)});
}
pub(crate) fn gesture(ui:&mut egui::Ui,text:&str){
    let values=text.split(" · ").collect::<Vec<_>>();
    if values.is_empty()||values.len()>15||!values.iter().all(|v|matches!(*v,"Tap"|"Hold")){
        ui.label(RichText::new("Unknown gesture").color(bench::dim()));return
    }
    for v in values{
        egui::Frame::new().fill(bench::raised()).corner_radius(4).inner_margin(egui::Margin::symmetric(6,4)).show(ui,|ui|{
            ui.label(RichText::new(v).small().color(bench::ink()));
        });
    }
}
pub(crate) fn active_names(v:&Value,fields:&[(&str,&str)])->Option<Vec<String>>{
    let o=v.as_object()?;
    if o.len()!=fields.len()||!fields.iter().all(|(k,_)|o.get(*k).and_then(Value::as_bool).is_some()){return None}
    Some(fields.iter().filter(|(k,_)|o.get(*k).and_then(Value::as_bool)==Some(true)).map(|(_,v)|v.to_string()).collect())
}
const MODS:[(&str,&str);8]=[("left_ctrl","Left Ctrl"),("left_shift","Left Shift"),("left_alt","Left Alt"),("left_gui","Left GUI"),("right_ctrl","Right Ctrl"),("right_shift","Right Shift"),("right_alt","Right Alt"),("right_gui","Right GUI")];
const LEDS:[(&str,&str);5]=[("num_lock","Num Lock"),("caps_lock","Caps Lock"),("scroll_lock","Scroll Lock"),("compose","Compose"),("kana","Kana")];
const MOUSE:[(&str,&str);8]=[("button1","Left mouse"),("button2","Right mouse"),("button3","Middle mouse"),("button4","Mouse 4"),("button5","Mouse 5"),("button6","Mouse 6"),("button7","Mouse 7"),("button8","Mouse 8")];
pub(crate) fn condition(v:&Value)->String{
    let mut list=Vec::new();
    for (key,fields) in [("modifiers",MODS.as_slice()),("leds",LEDS.as_slice()),("mouse",MOUSE.as_slice())]{
        let Some(values)=active_names(&v[key],fields) else{return "See details".into()};list.extend(values);
    }
    if list.is_empty(){"None".into()}else{list.join(" · ")}
}
pub(crate) fn modifiers(v:&Value)->String{match active_names(v,&MODS){Some(a) if a.is_empty()=>"None".into(),Some(a)=>a.join(" · "),None=>"See details".into()}}
pub(crate) fn ignore_group(v:&Value)->String{
    const GROUPS:[(&str,&str);9]=[("alpha","Letters"),("number","Numbers"),("symbol","Symbols"),("navigation","Navigation"),("modifier","Modifiers"),("media","Media"),("mouse","Mouse"),("left_hand","Left hand"),("right_hand","Right hand")];
    let (Some(mut g),Some(keys))=(active_names(&v["builtin"],&GROUPS),v["keys"].as_array())else{return "See details".into()};
    if !keys.is_empty(){g.push(format!("{} custom keys",keys.len()))}
    if g.is_empty(){"None".into()}else{g.join(" · ")}
}
pub(crate) fn release_label(s:&str)->&str{match s{"None"=>"Timeout, layer change or cancel only","BeforePress"=>"Before next key press","AfterPress"=>"After next key press","AfterRelease"=>"After next key release",_=>"See details"}}
pub(crate) fn profile_time(v:&Value)->String{match v.as_u64(){Some(n)=>format!("{n} ms"),None=>"Inherited".into()}}
pub(crate) fn time(v:&Value)->String{match v.as_u64(){Some(0)=>"Off".into(),Some(n)=>format!("{n} ms"),None=>"Inherited".into()}}
pub(crate) fn layer_mask(v:&Value)->String{match v.as_u64(){Some(n) if n==u32::MAX as u64=>"All layers".into(),Some(n) if n<=u32::MAX as u64=>{let layers=(0u32..32).filter(|i|n&(1u64<<*i)!=0).map(|i|i.to_string()).collect::<Vec<_>>();if layers.is_empty(){"No layers".into()}else{format!("Layers {}",layers.join(", "))}},_=>"See details".into()}}
#[derive(Default,Debug,PartialEq,Eq)]
pub(crate) struct ChordMap{pub exact:BTreeSet<(usize,usize)>,pub candidates:BTreeSet<(usize,usize)>,pub ambiguous:usize,pub missing:usize,pub unsupported:usize}
pub(crate) fn chord_map(variant:&Variant,map:&Keymap,triggers:&[Value],layer:Option<usize>)->ChordMap{
    let mut result=ChordMap::default();
    let count=map.rows.checked_mul(map.cols).and_then(|v|v.checked_mul(map.layers));
    let coords=variant.keys.iter().map(|k|(k.row,k.col)).collect::<BTreeSet<_>>();
    if variant.keys.len()>256||coords.len()!=variant.keys.len()||map.layers==0||map.layers>32||count!=Some(map.actions.len())||
        variant.keys.iter().any(|k|k.row>=map.rows||k.col>=map.cols)||layer.is_some_and(|l|l>=map.layers){result.unsupported=triggers.len();return result}
    let mut unique=BTreeMap::<(usize,usize),usize>::new();
    let layers:Vec<usize>=layer.map(|l|vec![l]).unwrap_or_else(||(0..map.layers).collect());
    for value in triggers{
        let Some(target)=value.as_str().and_then(typed_trigger) else{result.unsupported+=1;continue};
        let mut found=BTreeSet::new();
        for key in &variant.keys{
            if layers.iter().any(|l|map.action(*l,key.row,key.col)==Some(&target)){found.insert((key.row,key.col));}
        }
        match found.len(){0=>result.missing+=1,1=>{let pos=*found.iter().next().unwrap();*unique.entry(pos).or_default()+=1},_=>{result.ambiguous+=1;result.candidates.extend(found)}}
    }
    for (pos,count) in unique{
        if count==1&&!result.candidates.contains(&pos){result.exact.insert(pos);}else{result.ambiguous+=count;result.candidates.insert(pos);}
    }
    result
}
fn mini_scale(bounds:Rect,size:Vec2)->Option<f32>{
    if ![bounds.left(),bounds.right(),bounds.top(),bounds.bottom()].iter().all(|v|v.is_finite())||bounds.width()<=0.||bounds.height()<=0.||!size.x.is_finite()||!size.y.is_finite()||size.x<=12.||size.y<=12.{return None}
    let scale=((size.x-12.)/bounds.width().max(0.1)).min((size.y-12.)/bounds.height().max(0.1));
    (scale.is_finite()&&scale>0.).then_some(scale)
}
fn challenge_positions(variant:&Variant,map:&Keymap,positions:&[(u8,u8)])->Option<BTreeSet<(usize,usize)>>{
    let keys=variant.keys.iter().map(|k|(k.row,k.col)).collect::<BTreeSet<_>>();
    let exact=positions.iter().map(|&(r,c)|(usize::from(r),usize::from(c))).collect::<BTreeSet<_>>();
    if exact.is_empty()||exact.len()!=positions.len()||keys.len()!=variant.keys.len()||
        !exact.iter().all(|&(r,c)|keys.contains(&(r,c))&&map.action(0,r,c).is_some()){return None}
    Some(exact)
}
/// Presentation only. The owner's challenge remains authoritative; no input,
/// consent, or device state is consumed by this non-interactive miniature.
pub(crate) fn challenge_board(ui:&mut egui::Ui,variant:&Variant,map:&Keymap,product:Option<&str>,positions:&[(u8,u8)]){
    let exact=challenge_positions(variant,map,positions);
    let size=Vec2::new(ui.available_width().min(420.).max(1.),(ui.available_height()*0.24).clamp(64.,110.));
    let result=exact.and_then(|exact|render_mini_board(ui,variant,product,&ChordMap{exact,..Default::default()},size,Some(map)));
    match result{
        Some(true)=>{ui.label(RichText::new("Required keys highlighted · verified case outline").small().color(bench::dim()));},
        Some(false)=>{ui.label(RichText::new("Required keys highlighted · device key positions").small().color(bench::dim()));},
        None=>{ui.label("Physical diagram unavailable. Check the required positions in details.");ui.collapsing("Challenge details",|ui|{ui.label(format!("Positions: {positions:?}"));});}
    }
}
fn render_mini_board(ui:&mut egui::Ui,variant:&Variant,product:Option<&str>,chord:&ChordMap,size:Vec2,labels:Option<&Keymap>)->Option<bool>{
    let keys:Vec<_>=variant.keys.iter().filter_map(|k|{
        let anchor=(k.rect.x,k.rect.y);
        let p=portable::geometry_points(k.rect,k.r,anchor)?;
        let q=match k.rect2{Some(g)=>Some(portable::geometry_points(g,k.r,anchor)?),None=>None};
        Some((k,p,q))
    }).collect();
    if keys.is_empty()||keys.len()!=variant.keys.len()||keys.len()>256{
        return None
    }
    let reference=product.and_then(|p|case_reference::for_layout(Some(p),variant));
    let mut bounds=Rect::NOTHING;
    for (_,a,b) in &keys{for p in a.iter().chain(b.iter().flatten()){bounds.extend_with(*p);}}
    if let Some(case)=reference{for p in case.points(){bounds.extend_with(p);}}
    let scale=mini_scale(bounds,size)?;
    let (space,_)=ui.allocate_exact_size(size,egui::Sense::hover());
    let painter=ui.painter_at(space);
    let origin=space.center()-bounds.center().to_vec2()*scale;
    let map=|p:Pos2|origin+p.to_vec2()*scale;
    if let Some(case)=reference{painter.add(Shape::closed_line(case.points().map(map).collect(),Stroke::new(1.2,bench::key_edge())));}
    for (k,a,b) in keys{
        let pos=(k.row,k.col);
        let (fill,edge)=if chord.exact.contains(&pos){(bench::accent_fill(),bench::accent())}
            else if chord.candidates.contains(&pos){(bench::raised(),bench::cyan())}else{(bench::key(),bench::key_edge())};
        for points in std::iter::once(a).chain(b){
            let center=points.iter().fold(Vec2::ZERO,|a,p|a+p.to_vec2())/4.;
            let corners=points.map(|p|map((center+(p.to_vec2()-center)*0.82).to_pos2())).to_vec();
            painter.add(Shape::convex_polygon(corners,fill,Stroke::new(1.,edge)));
        }
        if let Some(layout)=labels.filter(|_|chord.exact.contains(&pos)){
            let face=super::face_at(layout,0,k.row,k.col);
            let font=(scale*k.rect.w*0.75/(face.chars().count().max(1) as f32*0.62)).min(14.).max(5.);
            painter.text(map(Pos2::new(k.rect.x,k.rect.y)),egui::Align2::CENTER_CENTER,face,bench::mono_bold(font),bench::accent());
        }
    }
    Some(reference.is_some())
}
pub(crate) fn mini_board(ui:&mut egui::Ui,variant:&Variant,product:&str,chord:&ChordMap){
    let size=Vec2::new(ui.available_width().min(310.).max(1.),115.);
    let Some(reference)=render_mini_board(ui,variant,Some(product),chord,size,None)else{
        ui.label(RichText::new("Key position preview unavailable").small().color(bench::dim()));return
    };
    ui.label(RichText::new(if reference{"Verified case outline · stored key positions"}else{"Device key positions · no verified case outline"}).small().color(bench::dim()));
    ui.horizontal_wrapped(|ui|{
        if !chord.exact.is_empty(){ui.label(RichText::new(if chord.ambiguous+chord.missing+chord.unsupported==0{"Highlighted keys match this shortcut".into()}else{format!("{} matching trigger keys highlighted",chord.exact.len())}).small().color(bench::accent()));}
        if chord.ambiguous>0{ui.label(RichText::new(format!("{} trigger value(s) match multiple physical keys",chord.ambiguous)).small().color(bench::cyan()));}
        if chord.missing>0{ui.label(RichText::new(format!("{} trigger value(s) not present in this layout",chord.missing)).small().color(bench::dim()));}
        if chord.unsupported>0{ui.label(RichText::new(format!("{} trigger position(s) cannot be verified",chord.unsupported)).small().color(bench::dim()));}
    });
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn challenge_miniature_fits_wide_and_tall_geometry(){
        for bounds in [Rect::from_min_max(Pos2::new(-5.,-1.),Pos2::new(5.,1.)),Rect::from_min_max(Pos2::new(-1.,-8.),Pos2::new(1.,8.))]{
            for size in [Vec2::new(420.,110.),Vec2::new(240.,64.)]{
                let scale=mini_scale(bounds,size).unwrap();
                assert!(bounds.width()*scale<=size.x-11.9&&bounds.height()*scale<=size.y-11.9);
            }
        }
        assert!(mini_scale(Rect::NOTHING,Vec2::new(420.,110.)).is_none());
    }
    #[test]fn known_user_action_labels_require_verified_firmware_context(){
        let context=UserActionContext::parse(&json!({"mapping":"tmk-rmk-0.9.0-user-actions-v1","ble_profiles":3,"usb_confirmed":true,"split":false,"dongle":false})).unwrap();
        assert_eq!(describe_context("Single(User(1))",Some(&context)).0.label,"Bluetooth profile 1");
        assert!(describe_context("Single(User(1))",Some(&context)).1.unwrap().contains("5 seconds"));
        assert_eq!(describe_context("Single(User(3))",Some(&context)).0.label,"Next Bluetooth profile");
        assert_eq!(describe_context("Single(User(6))",Some(&context)).0.label,"Toggle USB / Bluetooth");
        assert_eq!(describe_context("Single(User(7))",Some(&context)).0.label,"Custom firmware action");
        assert_eq!(describe_context("Single(User(1))",None).0.label,"Custom firmware action");
        assert!(UserActionContext::parse(&json!({"mapping":"unknown","ble_profiles":3,"usb_confirmed":true,"split":false,"dongle":false})).is_none());
    }
    #[test]fn explicit_debug_labels_are_not_guesses(){
        assert_eq!(describe("Single(Key(Hid(Escape)))").label,"Esc");
        assert_eq!(describe("Single(KeyboardControl(Bootloader))").label,"Bootloader");
        assert_eq!(describe("Single(User(3))").label,"Custom firmware action");
        assert_eq!(describe("Single(KeyboardControl(Future))").label,"Unknown action");
        assert_eq!(describe("Single(Key(Hid(A))) trailing").label,"Unknown action");
        assert_eq!(describe("TapHold(Key(Hid(A)), LayerOn(2), 255)").label,"A / Hold layer 2");
        assert_eq!(describe("Single(Modifier([LCtrl, LShift]))").label,"Left Ctrl + Left Shift");
        assert!(typed_trigger("TapHold(Key(Hid(A)), LayerOn(2), 255)").is_none());
    }
    #[test]fn chord_never_guesses_duplicate_or_missing_positions(){
        let variant:Variant=serde_json::from_value(json!({"name":"Fixture","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}},{"row":0,"col":1,"rect":{"x":1,"y":0,"w":1,"h":1}},{"row":0,"col":2,"rect":{"x":2,"y":0,"w":1,"h":1}}]})).unwrap();
        let map:Keymap=serde_json::from_value(json!({"rows":1,"cols":3,"layers":2,"labels":["A","B","B","B","A","C"],"actions":[{"Single":{"Key":{"Hid":"A"}}},{"Single":{"Key":{"Hid":"B"}}},{"Single":{"Key":{"Hid":"B"}}},{"Single":{"Key":{"Hid":"B"}}},{"Single":{"Key":{"Hid":"A"}}},{"Single":{"Key":{"Hid":"C"}}}]})).unwrap();
        let triggers=vec![json!("Single(Key(Hid(A)))"),json!("Single(Key(Hid(B)))"),json!("Single(Key(Hid(D)))"),json!("Unsupported")];
        let m=chord_map(&variant,&map,&triggers,Some(0));
        assert_eq!(m.exact,BTreeSet::from([(0,0)]));assert_eq!(m.candidates,BTreeSet::from([(0,1),(0,2)]));assert_eq!((m.ambiguous,m.missing,m.unsupported),(1,1,1));
        let all=chord_map(&variant,&map,&triggers,None);assert!(all.exact.is_empty());assert_eq!(all.ambiguous,2);
        assert_eq!(challenge_positions(&variant,&map,&[(0,2)]),Some(BTreeSet::from([(0,2)])));
        assert!(challenge_positions(&variant,&map,&[(0,3)]).is_none());
        assert!(challenge_positions(&variant,&map,&[(0,2),(0,2)]).is_none());
        assert!(challenge_positions(&variant,&map,&[]).is_none());
    }
    #[test]fn condition_schema_not_raw_numeric_masks(){
        assert_eq!(condition(&json!({"modifiers":1,"leds":0,"mouse":0})),"See details");
        assert_eq!(release_label("AfterRelease"),"After next key release");
        assert_eq!(layer_mask(&json!(4294967295u64)),"All layers");
    }
}
