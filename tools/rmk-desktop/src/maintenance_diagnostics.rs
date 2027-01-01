//! Native, full-screen maintenance diagnostics. In-memory, observed evidence only.
use crate::{bench, case_reference, diagnostic_core::{self, Evidence, Finding, FocusPulse, Position, Trial}, portable};
use eframe::egui::{self,Color32,Pos2,Rect,RichText,Shape,Stroke,Vec2};
use std::collections::BTreeSet;

const MATRIX:&str=include_str!("../assets/wiring/matrix-reference.json");
const AMBER:Color32=Color32::from_rgb(224,175,85);
const GREEN:Color32=bench::LIME;
const BAD:Color32=bench::ERR;
const DIM:Color32=bench::DIM;

#[derive(Clone,Debug,PartialEq)]
struct ViewKey {
    pos:Position, poly:[Pos2;4], poly2:Option<[Pos2;4]>,
    face:String, can_observe:bool, action:Option<serde_json::Value>,
}
#[derive(Clone,Debug,PartialEq)]
struct ReferenceOutline {
    label:String, points:Vec<Pos2>,
}
#[derive(Clone,Debug,PartialEq)]
pub(super) struct Snapshot {
    outline:Option<ReferenceOutline>, epoch:(u64,Option<u64>), layer:usize, rows:usize, cols:usize, keys:Vec<ViewKey>,
}
impl Snapshot {
    pub(super) fn capture(layout:&portable::Layout,keymap:&portable::Keymap,epoch:(u64,Option<u64>),layer:usize,product:Option<&str>)->Result<Self,&'static str>{
        if !(1..=64).contains(&keymap.rows)||!(1..=64).contains(&keymap.cols)||layer>=keymap.layers {
            return Err("Reported matrix dimensions or layer unavailable.");
        }
        let variant=layout.variants.get(layout.default_variant).ok_or("Default physical layout unavailable.")?;
        if variant.keys.is_empty()||variant.keys.len()>256{return Err("Empty or oversized physical layout.");}
        let mut keys=Vec::with_capacity(variant.keys.len());let mut seen=BTreeSet::new();
        for key in &variant.keys {
            let pos=Position{row:key.row,col:key.col};
            if key.row>=keymap.rows||key.col>=keymap.cols||!seen.insert(pos){
                return Err("Duplicate or out-of-range position in reported layout.");
            }
            let anchor=(key.rect.x,key.rect.y);
            let poly=portable::geometry_points(key.rect,key.r,anchor).ok_or("Invalid reported key geometry.")?;
            let poly2=key.rect2.map(|g|portable::geometry_points(g,key.r,anchor).ok_or("Invalid second key rectangle.")).transpose()?;
            let action=keymap.action(layer,key.row,key.col).cloned();
            let can_observe=action.as_ref().and_then(|v|v.get("Single")?.get("Key")?.get("Hid")?.as_str()).is_some_and(diagnostic_core::observable_hid);
            let face=portable::face_at(keymap,layer,key.row,key.col).chars().take(24).collect();
            keys.push(ViewKey{pos,poly,poly2,face,can_observe,action});
        }
        keys.sort_by_key(|k|k.pos);
        // The selected firmware product plus every actual center and yaw must
        // match exactly. The diagnostic model dropdown cannot grant a case.
        let outline=case_reference::for_layout(product,variant).map(|case|ReferenceOutline {
            label:case.display_label.clone(),points:case.points().collect(),
        });
        Ok(Self{outline,epoch,layer,rows:keymap.rows,cols:keymap.cols,keys})
    }
    pub(super) fn layer(&self)->usize{self.layer}
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
enum Model {#[default] Unknown,Shortblock,PortaJohn,Ironhorse,Wyatt,Sam}
impl Model {
    const ALL:[Self;6]=[Self::Unknown,Self::Shortblock,Self::PortaJohn,Self::Ironhorse,Self::Wyatt,Self::Sam];
    fn label(self)->&'static str{match self {
        Self::Unknown=>"Model not confirmed",Self::Shortblock=>"Shortblock",Self::PortaJohn=>"PortaJohn",Self::Ironhorse=>"Ironhorse",Self::Wyatt=>"Wyatt Macro 15",Self::Sam=>"TMK SAM Rev 1"}}
    fn reference(self)->Option<(&'static str,&'static str)>{match self {
        Self::Shortblock|Self::PortaJohn=>Some(("42-key","https://ticklemykeys.com/assembly/#wire-42-key")),
        Self::Wyatt=>Some(("wyatt-macro15","https://ticklemykeys.com/assembly/#wire-wyatt-macro15")),
        _=>None}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Reference {Matched(&'static str),Hold(&'static str)}
fn reference(s:&Snapshot,m:Model)->Reference{
    if m==Model::Sam{return Reference::Hold("SAM HOLD: reported 18 switches versus authored 21; confirm actual switch population and thumb wiring before choosing a net or firmware.")}
    if m==Model::Ironhorse{return Reference::Hold("Ironhorse HOLD: reversed column transform; no reviewed model-specific wire map.")}
    let Some((id,link))=m.reference() else{return Reference::Hold("Select your actual physical model explicitly; the app does not guess from product name.")};
    let Ok(data)=serde_json::from_str::<serde_json::Value>(MATRIX) else{return Reference::Hold("Bundled source wiring reference unavailable.")};
    if data.get("schema").and_then(|v|v.as_str())!=Some("tmk-rmk-matrix-reference-v1")||
        data.get("source_commit").and_then(|v|v.as_str())!=Some("cc3cbf5afe8882e3327595b1a185615b19165164"){
        return Reference::Hold("Bundled wiring source identity mismatch.");
    }
    let Some(b)=data.get("boards").and_then(|v|v.as_array()).and_then(|v|v.iter().find(|x|x.get("id").and_then(|x|x.as_str())==Some(id)))else{
        return Reference::Hold("No matching source reference.");
    };
    if b.get("matrix_rows").and_then(|v|v.as_u64())!=Some(s.rows as u64)||b.get("matrix_columns").and_then(|v|v.as_u64())!=Some(s.cols as u64){
        return Reference::Hold("Reported dimensions differ from the selected model source.");
    }
    let Some(p)=b.get("positions").and_then(|v|v.as_array()) else{return Reference::Hold("Source coordinates unavailable.")};
    let coords:Option<BTreeSet<Position>>=p.iter().map(|c|Some(Position{row:usize::try_from(c.get("row")?.as_u64()?).ok()?,col:usize::try_from(c.get("col")?.as_u64()?).ok()?})).collect();
    let actual:BTreeSet<_>=s.keys.iter().map(|k|k.pos).collect();
    if coords.as_ref()!=Some(&actual)||p.len()!=actual.len(){
        return Reference::Hold("Reported populated positions differ from the selected model source.");
    }
    Reference::Matched(link)
}

#[derive(Default)]
pub(super) struct PanelState {
    pub open:bool, snapshot:Option<Snapshot>, trials:Vec<Trial>,
    cursor:usize, results:bool, model:Model, pulse:FocusPulse,
    copied:bool, invalid:bool,
}
impl PanelState {
    pub(super) fn begin(&mut self,s:Option<Snapshot>){
        *self=Self::default();self.open=true;
        if let Some(s)=s{
            self.trials=s.keys.iter().map(|k|Trial{pos:k.pos,can_observe:k.can_observe,evidence:Evidence::Untested}).collect();
            self.snapshot=Some(s);
        }
    }
    pub(super) fn tested_layer(&self)->Option<usize>{self.snapshot.as_ref().map(Snapshot::layer)}
    fn move_by(&mut self,delta:isize){if !self.trials.is_empty(){self.cursor=self.cursor.saturating_add_signed(delta).min(self.trials.len()-1);}self.pulse.clear();self.copied=false;}
    fn observe(&mut self,e:Evidence){
        if let Some(t)=self.trials.get_mut(self.cursor){
            if e==Evidence::ObservedNoResponse&&!t.can_observe{return}
            t.evidence=e;self.pulse.clear();self.copied=false;
            if self.cursor+1==self.trials.len(){self.results=true;}else{self.cursor+=1;}
        }
    }
    fn counts(&self)->[usize;4]{
        let mut n=[0;4];for t in &self.trials{n[match t.evidence{Evidence::Untested=>0,Evidence::ObservedResponse=>1,Evidence::ObservedNoResponse=>2,Evidence::Skipped=>3}]+=1;}n
    }
    fn report(&self)->String{
        let counts=self.counts();
        // Deliberately excludes serial, product, profile, paths, timestamps,
        // keymap labels/actions, input codes or any raw typing.
        let mut out=format!("TMK observed position check (manual, not device scan)\nModel choice: {}\nObserved: {} · No response observed: {} · Skipped: {} · Untested: {}\n",self.model.label(),counts[1],counts[2],counts[3],counts[0]);
        if self.model==Model::Sam{out+="Wiring status: HOLD (physical population and thumb mapping unverified)\n";}
        for t in &self.trials{out+=&format!("R{} C{}: {}\n",t.pos.row,t.pos.col,t.evidence.text());}
        out
    }
    fn draw_map(&self,ui:&mut egui::Ui,s:&Snapshot){
        let mut bounds=Rect::NOTHING;
        for k in &s.keys{for q in k.poly.iter().chain(k.poly2.iter().flatten()){bounds.extend_with(*q);}}
        if let Some(outline)=&s.outline{
            for p in &outline.points{bounds.extend_with(*p);}
            ui.label(egui::RichText::new(&outline.label).small().color(DIM));
        }else{
            ui.label(egui::RichText::new("Case outline unavailable · keys from device").small().color(DIM));
        }
        let width=ui.available_width().max(1.);
        let scale=((width-22.).max(1.)/bounds.width().max(0.1)).min(270./bounds.height().max(0.1)).min(60.);
        let (space,_)=ui.allocate_exact_size(Vec2::new(width,bounds.height()*scale+24.),egui::Sense::hover());
        let painter=ui.painter_at(space);
        painter.rect_filled(space,10.,bench::PLATE_RAISE);
        let origin=space.center()-bounds.center().to_vec2()*scale;
        let map=|xy:Pos2|origin+xy.to_vec2()*scale;
        if let Some(outline)=&s.outline{
            painter.add(Shape::closed_line(outline.points.iter().copied().map(map).collect(),Stroke::new(1.5_f32,bench::CASE_EDGE)));
        }
        for (i,k) in s.keys.iter().enumerate(){
            let e=self.trials[i].evidence;
            let color=match e{Evidence::ObservedResponse=>GREEN,Evidence::ObservedNoResponse=>BAD,Evidence::Skipped=>AMBER,Evidence::Untested=>bench::KEY_EDGE};
            let active=!self.results&&i==self.cursor;
            let fill=if active{bench::LIME_DEEP}else{bench::PLATE};
            for shape in std::iter::once(&k.poly).chain(k.poly2.iter()){
                let p:Vec<_>=shape.iter().copied().map(map).collect();
                painter.add(Shape::convex_polygon(p,fill,Stroke::new(if active{3.0_f32}else{1.6_f32},if active{GREEN}else{color})));
            }
            let mid=k.poly.iter().fold(Vec2::ZERO,|sum,p|sum+p.to_vec2())/4.;
            let center=map(Pos2::new(mid.x,mid.y));
            let glyph=match e{Evidence::ObservedResponse=>"✓",Evidence::ObservedNoResponse=>"!",Evidence::Skipped=>"–",Evidence::Untested=>""};
            painter.text(center,egui::Align2::CENTER_CENTER,format!("{} {}",portable::compact(&k.face),glyph),bench::mono_bold((scale*0.25).clamp(8.,15.)),if active{GREEN}else{color});
        }
        ui.horizontal_wrapped(|ui|{
            ui.colored_label(GREEN,"✓ observed");ui.colored_label(BAD,"! no response");ui.colored_label(AMBER,"– skipped");ui.colored_label(DIM,"Untested");
        });
    }
    fn focus_meter(&mut self,ui:&mut egui::Ui,eligible:bool){
        if !eligible{self.pulse.clear();return}
        ui.label(RichText::new("Optional focused OS-event check").strong());
        let response=ui.add(egui::Button::new(if self.pulse.armed{if self.pulse.down&&self.pulse.up{"OS saw press + release"}else if self.pulse.down{"OS saw a press · release it"}else{"Focused · press highlighted key"}}else{"Click to focus test area"}).min_size(Vec2::new(ui.available_width().min(360.),42.)));
        if response.clicked_by(egui::PointerButton::Primary){response.request_focus();self.pulse.arm();}
        else if self.pulse.armed {
            let focused=response.has_focus()&&ui.input(|i|i.focused);
            if focused {
                let (down,up)=ui.input(|i|{
                    let mut down=false;let mut up=false;
                    for event in &i.events{
                        // Never inspect the key code, character or global input.
                        if let egui::Event::Key{pressed,repeat,..}=event{if *pressed&&!*repeat{down=true;}if !*pressed{up=true;}}
                    }(down,up)
                });
                self.pulse.observe(true,down,up);
            }else{self.pulse.clear();}
        }
        ui.label(RichText::new("Events from any keyboard. Not a device-confirmed matrix scan; nothing is recorded automatically.").small().color(DIM));
    }
    fn findings(&self,ui:&mut egui::Ui,reference:Reference){
        let sourced=matches!(reference,Reference::Matched(_));
        match reference{
            Reference::Matched(link)=>{ui.label("Reported coordinates match the selected model's source. Physical wiring still unverified.");ui.hyperlink_to("Model-specific wiring and assembly ↗",link);}
            Reference::Hold(reason)=>{ui.colored_label(AMBER,reason);ui.hyperlink_to("Assembly overview ↗","https://ticklemykeys.com/assembly/");}
        }
        if self.model==Model::Sam{
            ui.colored_label(AMBER,"No targeted row/column repair while SAM population/overlay is unresolved. Record observations only.");return;
        }
        let results=diagnostic_core::analyze(&self.trials);
        for f in results.iter().take(8){
            match f{
                Finding::NoResponses=>{ui.label("No responses observed anywhere tested. Before opening the board, check selected keyboard, active output (USB or BLE) and test focus.");}
                Finding::Row(n,count)|Finding::Column(n,count)=>{
                    let axis=if matches!(f,Finding::Row(..)){"row"}else{"column"};
                    ui.colored_label(AMBER,format!("Reported {axis} {n}: all {count} populated positions had no observed response."));
                    if sourced{ui.label("Possible shared net issue. Power off, disconnect battery if safely accessible, and compare the source wiring with the actual board before inspecting continuity.");}
                    else{ui.label("A reported coordinate pattern only. No physical wire or GPIO is identified.");}
                }
                Finding::Isolated(pos)=>{
                    ui.label(format!("R{} C{}: isolated missing response near responding positions.",pos.row,pos.col));
                    if self.model!=Model::Sam{ui.label("Power off. Inspect the switch seating, bent switch pins or loose socket. Try a known-good switch only if the socket is intact; do not force it.");}
                }
                Finding::MixedOrIncomplete=>{ui.label("Incomplete or mixed observations. Re-test skipped or uncertain positions; no shared-net diagnosis yet.");}
                Finding::CompleteObserved=>{ui.label("Every displayed position had an observed response. This is not electrical, force or reliability certification.");}
                Finding::NoEvidence=>{ui.label("No missing responses recorded. Unknown or skipped positions are not tested.");}
            }
        }
        ui.label(RichText::new("No firmware reset, flash, binding change or live continuity test is performed here.").small().color(DIM));
    }
    pub(super) fn show(&mut self,ctx:&egui::Context,current:Option<Snapshot>,layer:Option<usize>){
        if !self.open{return}
        if self.snapshot.is_some()&&current.as_ref()!=self.snapshot.as_ref(){self.invalid=true;self.pulse.clear();}
        let mut close=false;let mut restart=false;
        egui::TopBottomPanel::top("tmk-diagnostics-top").show(ctx,|ui|{
            ui.horizontal_wrapped(|ui|{
                ui.heading("Maintenance · Key diagnostics");
                if ui.button("Close").clicked(){close=true;}
                if ui.add_enabled(current.is_some(),egui::Button::new("Reset test")).clicked(){restart=true;}
            });
            ui.label(RichText::new("Read-only observed-position check · no device scan").small().color(DIM));
        });
        egui::CentralPanel::default().show(ctx,|ui|{
            egui::ScrollArea::vertical().show(ui,|ui|{
                if self.invalid{
                    ui.colored_label(BAD,"The device, layout or connection changed. This test is no longer current.");
                    ui.label("Re-read the selected board, then restart the test. Stale evidence cannot be exported.");return;
                }
                let Some(s)=self.snapshot.clone()else{
                    ui.heading("Connect and read a layout first");
                    ui.label("Close this page, select the actual keyboard and read its default physical layout. No board is guessed.");return;
                };
                let live=layer==Some(s.layer);
                if !live{self.pulse.clear();ui.colored_label(AMBER,format!("Return to tested layer {} before recording observations.",s.layer));}
                ui.horizontal_wrapped(|ui|{
                    ui.label("Confirm physical model:");
                    egui::ComboBox::from_id_salt("diag-model").selected_text(self.model.label()).show_ui(ui,|ui|{
                        for m in Model::ALL{if ui.selectable_value(&mut self.model,m,m.label()).changed(){self.copied=false;self.pulse.clear();}}
                    });
                });
                if self.model==Model::Sam{ui.colored_label(AMBER,"SAM HOLD · 18 vs 21 positions and thumb overlay not verified. Skip absent or unverified positions. Mark no response only when you know the actual physical key was pressed; no physical wiring conclusion.");}
                let n=self.counts();let total=self.trials.len();
                ui.add(egui::ProgressBar::new((total-n[0]) as f32/total as f32).text(format!("{} / {} reviewed",total-n[0],total)));
                ui.label(format!("{} observed · {} missing response · {} skipped · {} untested",n[1],n[2],n[3],n[0]));
                self.draw_map(ui,&s);
                if !self.results{
                    let k=&s.keys[self.cursor];ui.heading(format!("Step {} / {} · R{} C{}",self.cursor+1,total,k.pos.row,k.pos.col));
                    ui.label(RichText::new(format!("Press the highlighted key: {}",k.face)).size(19.).strong());
                    if !k.can_observe{ui.label("This action may not emit an ordinary OS key. Record an observed behavior or skip; absence is not a failure.");}
                    ui.horizontal_wrapped(|ui|{
                        if ui.add_enabled(live,egui::Button::new("Observed response")).clicked(){self.observe(Evidence::ObservedResponse);}
                        if ui.add_enabled(live&&k.can_observe,egui::Button::new("No response observed")).clicked(){self.observe(Evidence::ObservedNoResponse);}
                        if ui.button("Skip / unsure").clicked(){self.observe(Evidence::Skipped);}
                    });
                    self.focus_meter(ui,live&&k.can_observe&&!self.results&&self.cursor<total&&self.trials[self.cursor].pos==k.pos);
                    ui.horizontal_wrapped(|ui|{
                        if ui.add_enabled(self.cursor>0,egui::Button::new("Back")).clicked(){self.move_by(-1);}
                        if ui.add_enabled(self.cursor+1<total,egui::Button::new("Next")).clicked(){self.move_by(1);}
                        if ui.button("Review results").clicked(){self.results=true;self.pulse.clear();}
                    });
                }else{
                    self.pulse.clear();ui.heading("Observed results");
                    self.findings(ui,reference(&s,self.model));
                    ui.horizontal_wrapped(|ui|{
                        if ui.button("Review tests").clicked(){self.results=false;self.copied=false;}
                        if ui.button("Copy anonymous report").clicked(){ui.ctx().copy_text(self.report());self.copied=true;}
                        if self.copied{ui.label("Copied position outcomes only; no typing or device identity.");}
                    });
                }
                ui.add_space(8.);
                ui.label(RichText::new("Device-confirmed scan is unavailable here. A future explicitly armed Rynk matrix check must verify the current session and relock, and never collect background input.").small().color(DIM));
            });
        });
        if close{*self=Self::default();}else if restart{self.begin(current);}
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn fixture()->Snapshot{
        let layout:portable::Layout=serde_json::from_str(r#"{"default_variant":0,"variants":[{"name":"test","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}},{"row":0,"col":1,"rect":{"x":1,"y":0,"w":1,"h":1}}]}]}"#).unwrap();
        let keymap:portable::Keymap=serde_json::from_str(r#"{"rows":1,"cols":2,"layers":1,"labels":["A","MO1"],"actions":[{"Single":{"Key":{"Hid":"A"}}},{"Single":{"LayerOn":1}}]}"#).unwrap();
        Snapshot::capture(&layout,&keymap,(1,Some(2)),0,None).unwrap()
    }
    #[test] fn diagnostic_uses_exact_same_registered_outline_as_workbench(){
        let mut layout:portable::Layout=serde_json::from_str(include_str!("../tests/fixtures/42-source-layout.json")).unwrap();
        let map=portable::Keymap{rows:4,cols:12,layers:1,labels:vec!["—".into();48],actions:vec![],layer_names:vec![]};
        let known=Snapshot::capture(&layout,&map,(1,None),0,Some("portajohn")).unwrap();
        let exact=case_reference::for_layout(Some("portajohn"),&layout.variants[0]).unwrap();
        assert_eq!(known.outline.as_ref().unwrap().points,exact.points().collect::<Vec<_>>());
        assert_eq!(known.outline.as_ref().unwrap().label,exact.display_label);
        let unknown=Snapshot::capture(&layout,&map,(1,None),0,Some("shortblock")).unwrap();
        assert!(unknown.outline.is_none());
        let mut panel=PanelState::default();panel.begin(Some(unknown));panel.model=Model::PortaJohn;
        assert!(panel.snapshot.as_ref().unwrap().outline.is_none(),"dropdown cannot infer a different case");
        layout.variants[0].keys[0].rect.x+=0.01;
        assert!(Snapshot::capture(&layout,&map,(1,None),0,Some("portajohn")).unwrap().outline.is_none());
    }
    #[test] fn non_hid_missing_refused_and_export_no_key_labels(){
        let s=fixture();let mut p=PanelState::default();p.begin(Some(s));p.observe(Evidence::ObservedResponse);
        p.observe(Evidence::ObservedNoResponse);assert_eq!(p.trials[1].evidence,Evidence::Untested);
        let r=p.report();assert!(r.contains("R0 C0: Observed response")&&!r.contains("MO1")&&!r.contains("Hid"));
    }
    #[test] fn sam_manual_missing_is_observable_but_wiring_held(){
        let mut p=PanelState::default();p.begin(Some(fixture()));p.model=Model::Sam;
        p.observe(Evidence::ObservedNoResponse);assert_eq!(p.trials[0].evidence,Evidence::ObservedNoResponse);
        assert!(p.report().contains("Wiring status: HOLD"));
        assert!(matches!(reference(p.snapshot.as_ref().unwrap(),Model::Sam),Reference::Hold(_)));
    }
    #[test] fn sam_always_hold_and_model_mismatch(){
        let s=fixture();assert!(matches!(reference(&s,Model::Sam),Reference::Hold(_)));
        assert!(matches!(reference(&s,Model::Wyatt),Reference::Hold(_)));
    }
    #[test] fn source_match_requires_exact_reported_coordinates(){
        let map:serde_json::Value=serde_json::from_str(MATRIX).unwrap();
        let b=&map["boards"][1];assert_eq!(b["id"],"wyatt-macro15");
        let mut s=fixture();s.rows=3;s.cols=5;
        let prototype=s.keys[0].clone();
        s.keys=b["positions"].as_array().unwrap().iter().map(|v|{
            let mut k=prototype.clone();k.pos=Position{row:v["row"].as_u64().unwrap()as usize,col:v["col"].as_u64().unwrap()as usize};k
        }).collect();
        assert!(matches!(reference(&s,Model::Wyatt),Reference::Matched(_)));
        s.keys.pop();assert!(matches!(reference(&s,Model::Wyatt),Reference::Hold(_)));
    }
}
