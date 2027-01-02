//! Native, full-screen maintenance diagnostics. In-memory, observed evidence only.
use crate::{bench, case_reference, diagnostic_core::{self, Evidence, Finding, Position, Trial}, portable};
use eframe::egui::{self,Color32,Pos2,Rect,RichText,Shape,Stroke,Vec2};
use std::collections::BTreeSet;

const MATRIX:&str=include_str!("../assets/wiring/matrix-reference.json");




#[derive(Clone,Debug,PartialEq)]
struct ViewKey {
    pos:Position, poly:[Pos2;4], poly2:Option<[Pos2;4]>,
    face:String, can_observe:bool, action:Option<serde_json::Value>, auto_key:Option<egui::Key>,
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
            let auto_key=action.as_ref().and_then(ordinary_os_key);
            keys.push(ViewKey{pos,poly,poly2,face,can_observe,action,auto_key});
        }
        keys.sort_by_key(|k|k.pos);
        // A key event from any keyboard cannot tell which of two positions
        // emitted the same logical output. Never guess. Manual check remains.
        let unique:Vec<_>=keys.iter().map(|k|k.auto_key.filter(|code|keys.iter().filter(|other|other.auto_key==Some(*code)).count()==1)).collect();
        for (k,code) in keys.iter_mut().zip(unique){k.auto_key=code;}
        // The selected firmware product plus every actual center and yaw must
        // match exactly. The diagnostic model dropdown cannot grant a case.
        let outline=case_reference::for_layout(product,variant).map(|case|ReferenceOutline {
            label:case.display_label.clone(),points:case.points().collect(),
        });
        Ok(Self{outline,epoch,layer,rows:keymap.rows,cols:keymap.cols,keys})
    }
    pub(super) fn layer(&self)->usize{self.layer}
}

// Strict, ordinary single HID action shape only. Logical OS events may
// differ due to OS remapping or keyboard layouts; never translate a mismatch.
// Tab/Escape are focus navigation; use manual for these and shortcuts.
fn ordinary_os_key(v:&serde_json::Value)->Option<egui::Key>{
    let single=v.as_object().filter(|m|m.len()==1)?.get("Single")?;
    let key=single.as_object().filter(|m|m.len()==1)?.get("Key")?;
    let hid=key.as_object().filter(|m|m.len()==1)?.get("Hid")?.as_str()?;
    if !diagnostic_core::observable_hid(hid){return None}
    egui::Key::from_name(hid).or_else(||egui::Key::from_name(&portable::hid_label(hid)))
        .filter(|k|!matches!(k,egui::Key::Tab|egui::Key::Escape|egui::Key::Copy|egui::Key::Cut|egui::Key::Paste))
}
#[derive(Default)]
struct OsTest {
    focus_pending:bool, armed:bool, free:bool, pending:Option<(usize,egui::Key)>,
    flash:Option<(usize,f64)>,
}
impl OsTest {
    fn stop(&mut self){self.focus_pending=false;self.armed=false;self.pending=None;}
    fn input(&mut self,focused:bool,events:&[egui::Event],expected:impl Fn(egui::Key)->Option<usize>)->Option<usize>{
        if !focused{self.stop();return None}
        if !self.armed{return None}
        for event in events{
            if let egui::Event::Key{key,pressed,repeat,modifiers,..}=event{
                if *modifiers!=egui::Modifiers::NONE{self.pending=None;continue}
                if *pressed&&!*repeat{
                    // Mismatched/extra simultaneous presses invalidate the
                    // pending pair. No repeat, no release-only observation.
                    if self.pending.is_some(){self.pending=None;continue}
                    self.pending=expected(*key).map(|index|(index,*key));
                }else if !*pressed{
                    if self.pending.is_some_and(|(_,k)|k==*key){return self.pending.take().map(|(index,_)|index)}
                }
            }
        }
        None
    }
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
    cursor:usize, results:bool, model:Model, os:OsTest,
    copied:bool, invalid:bool,
}
impl PanelState {
    pub(super) fn begin(&mut self,s:Option<Snapshot>){
        *self=Self::default();self.open=true;self.os.focus_pending=true;
        if let Some(s)=s{
            self.trials=s.keys.iter().map(|k|Trial{pos:k.pos,can_observe:k.can_observe,evidence:Evidence::Untested}).collect();
            self.snapshot=Some(s);
        }
    }
    pub(super) fn tested_layer(&self)->Option<usize>{self.snapshot.as_ref().map(Snapshot::layer)}
    fn move_by(&mut self,delta:isize){if !self.trials.is_empty(){self.cursor=self.cursor.saturating_add_signed(delta).min(self.trials.len()-1);}self.os.pending=None;self.copied=false;}
    fn observe(&mut self,e:Evidence){
        if let Some(t)=self.trials.get_mut(self.cursor){
            if e==Evidence::ObservedNoResponse&&!t.can_observe{return}
            t.evidence=e;self.copied=false;
            if self.cursor+1==self.trials.len(){self.results=true;}else{self.cursor+=1;}
        }
    }
    fn counts(&self)->[usize;4]{
        let mut n=[0;4];for t in &self.trials{n[match t.evidence{Evidence::Untested=>0,Evidence::ObservedResponse|Evidence::ObservedOsResponse=>1,Evidence::ObservedNoResponse=>2,Evidence::Skipped=>3}]+=1;}n
    }
    fn report(&self)->String{
        let counts=self.counts();
        // Deliberately excludes serial, product, profile, paths, timestamps,
        // keymap labels/actions, input codes or any raw typing.
        let mut out=format!("TMK observed position check (manual and focused OS responses, not device scan)\nModel choice: {}\nObserved: {} · No response observed: {} · Skipped: {} · Untested: {}\n",self.model.label(),counts[1],counts[2],counts[3],counts[0]);
        if self.model==Model::Sam{out+="Wiring status: HOLD (physical population and thumb mapping unverified)\n";}
        for t in &self.trials{out+=&format!("R{} C{}: {}\n",t.pos.row,t.pos.col,t.evidence.text());}
        out
    }
    fn draw_map(&self,ui:&mut egui::Ui,s:&Snapshot){
        let mut bounds=Rect::NOTHING;
        for k in &s.keys{for q in k.poly.iter().chain(k.poly2.iter().flatten()){bounds.extend_with(*q);}}
        if let Some(outline)=&s.outline{
            for p in &outline.points{bounds.extend_with(*p);}
            ui.label(egui::RichText::new(&outline.label).small().color(bench::dim()));
        }else{
            ui.label(egui::RichText::new("Case outline unavailable · keys from device").small().color(bench::dim()));
        }
        let width=ui.available_width().max(1.);
        let scale=((width-22.).max(1.)/bounds.width().max(0.1)).min(270./bounds.height().max(0.1)).min(60.);
        let (space,_)=ui.allocate_exact_size(Vec2::new(width,bounds.height()*scale+24.),egui::Sense::hover());
        let painter=ui.painter_at(space);
        painter.rect_filled(space,10.,bench::raised());
        let origin=space.center()-bounds.center().to_vec2()*scale;
        let map=|xy:Pos2|origin+xy.to_vec2()*scale;
        if let Some(outline)=&s.outline{
            painter.add(Shape::closed_line(outline.points.iter().copied().map(map).collect(),Stroke::new(1.5_f32,bench::key_edge())));
        }
        for (i,k) in s.keys.iter().enumerate(){
            let e=self.trials[i].evidence;
            let color=match e{Evidence::ObservedResponse|Evidence::ObservedOsResponse=>bench::accent(),Evidence::ObservedNoResponse=>bench::error(),Evidence::Skipped=>bench::warning(),Evidence::Untested=>bench::key_edge()};
            let active=!self.results&&i==self.cursor;
            let flashed=self.os.flash.is_some_and(|(index,until)|index==i&&ui.input(|x|x.time)<until);
            let fill=if flashed{bench::accent()}else if active{bench::accent_fill()}else{bench::plate_color()};
            for shape in std::iter::once(&k.poly).chain(k.poly2.iter()){
                let p:Vec<_>=shape.iter().copied().map(map).collect();
                painter.add(Shape::convex_polygon(p,fill,Stroke::new(if active{3.0_f32}else{1.6_f32},if active{bench::accent()}else{color})));
            }
            let mid=k.poly.iter().fold(Vec2::ZERO,|sum,p|sum+p.to_vec2())/4.;
            let center=map(Pos2::new(mid.x,mid.y));
            let glyph=match e{Evidence::ObservedResponse=>"✓",Evidence::ObservedOsResponse=>"OS",Evidence::ObservedNoResponse=>"!",Evidence::Skipped=>"–",Evidence::Untested=>""};
            painter.text(center,egui::Align2::CENTER_CENTER,format!("{} {}",portable::compact(&k.face),glyph),bench::mono_bold((scale*0.25).clamp(8.,15.)),if flashed{bench::accent_ink()}else if active{bench::ink()}else if e==Evidence::Untested{bench::dim()}else{color});
        }
        ui.horizontal_wrapped(|ui|{
            ui.colored_label(bench::accent(),"✓ Observed");ui.colored_label(bench::error(),"! No response observed");ui.colored_label(bench::warning(),"– Skipped");ui.colored_label(bench::dim(),"Untested");
        });
    }
    fn focus_meter(&mut self,ui:&mut egui::Ui,s:&Snapshot,live:bool){
        if !live||self.results{self.os.stop();return}
        let eligible=self.os.free||s.keys[self.cursor].auto_key.is_some();
        ui.horizontal_wrapped(|ui|{
            if ui.checkbox(&mut self.os.free,"Free typing").changed(){self.os.pending=None;self.os.focus_pending=true;self.os.armed=false;}
            
        });
        let eligible=eligible||self.os.free;
        let (rect,_)=ui.allocate_exact_size(Vec2::new(ui.available_width().min(480.),48.),egui::Sense::hover());
        let response=ui.interact(rect,ui.make_persistent_id("diagnostic-os-test-area"),egui::Sense::click());
        let focused=ui.input(|i|i.focused);
        if (self.os.focus_pending||response.clicked_by(egui::PointerButton::Primary))&&focused{
            response.request_focus();self.os.focus_pending=false;self.os.armed=true;self.os.pending=None;
        }else if !focused||!response.has_focus(){self.os.stop();}
        else if self.os.armed{
            if eligible {
                let current=self.cursor;let free=self.os.free;
                // The focused window event buffer is read only for this explicit
                // check. No text, timestamps, raw keystrokes or device claims.
                if let Some(index)=ui.input(|i|self.os.input(true,&i.events,|code|{
                    if free{s.keys.iter().position(|k|k.auto_key==Some(code))}
                    else{(s.keys[current].auto_key==Some(code)).then_some(current)}
                })){
                    self.os.flash=Some((index,ui.input(|i|i.time)+0.35));ui.ctx().request_repaint_after(std::time::Duration::from_millis(360));
                    if self.os.free{
                        if self.trials[index].evidence==Evidence::Untested{self.trials[index].evidence=Evidence::ObservedOsResponse;self.copied=false;}
                        if let Some(next)=self.trials.iter().position(|t|t.evidence==Evidence::Untested){self.cursor=next;}else{self.results=true;self.os.stop();}
                    }else{self.observe(Evidence::ObservedOsResponse);}
                }
            }else{self.os.pending=None;}
        }
        let active=self.os.armed&&response.has_focus()&&focused;
        let text=if !eligible{"Manual check required for this binding"}else if !active{"Click to resume focused test"}else if self.os.pending.is_some(){"OS saw expected key · release it"}else if self.os.free{"Listening · free typing"}else{"Listening · focused"};
        let edge=if active{bench::accent()}else{bench::key_edge()};
        ui.painter().rect_filled(rect,8.,bench::raised());
        ui.painter().rect_stroke(rect,8.,Stroke::new(1.5_f32,edge),egui::StrokeKind::Inside);
        ui.painter().text(rect.center(),egui::Align2::CENTER_CENTER,text,bench::display(13.),if active{bench::accent()}else{bench::ink()});
        ui.label(RichText::new("Press and release to record. Any keyboard can supply these OS responses; not device-confirmed.").small().color(bench::dim()));
    }
    fn findings(&self,ui:&mut egui::Ui,reference:Reference){
        let sourced=matches!(reference,Reference::Matched(_));
        match reference{
            Reference::Matched(link)=>{ui.label("Reported coordinates match the selected model's source. Physical wiring still unverified.");ui.hyperlink_to("Model-specific wiring and assembly ↗",link);}
            Reference::Hold(reason)=>{ui.colored_label(bench::warning(),reason);ui.hyperlink_to("Assembly overview ↗","https://ticklemykeys.com/assembly/");}
        }
        if self.model==Model::Sam{
            ui.colored_label(bench::warning(),"No targeted row/column repair while SAM population/overlay is unresolved. Record observations only.");return;
        }
        let results=diagnostic_core::analyze(&self.trials);
        for f in results.iter().take(8){
            match f{
                Finding::NoResponses=>{ui.label("No responses observed anywhere tested. Before opening the board, check selected keyboard, active output (USB or BLE) and test focus.");}
                Finding::Row(n,count)|Finding::Column(n,count)=>{
                    let axis=if matches!(f,Finding::Row(..)){"row"}else{"column"};
                    ui.colored_label(bench::warning(),format!("Reported {axis} {n}: all {count} populated positions had no observed response."));
                    if sourced{ui.label("Possible shared net issue. Power off, disconnect battery if safely accessible, and compare the source wiring with the actual board before inspecting continuity.");}
                    else{ui.label("A reported coordinate pattern only. No physical wire or GPIO is identified.");}
                }
                Finding::Isolated(pos)=>{
                    ui.label(format!("R{} C{}: no response observed near responding positions.",pos.row,pos.col));
                    if self.model!=Model::Sam{ui.label("Power off. Inspect the switch seating, bent switch pins or loose socket. Try a known-good switch only if the socket is intact; do not force it.");}
                }
                Finding::MixedOrIncomplete=>{ui.label("Incomplete or mixed observations. Re-test skipped or uncertain positions; no shared-net diagnosis yet.");}
                Finding::CompleteObserved=>{ui.label("Every displayed position had an observed response. This is not electrical, force or reliability certification.");}
                Finding::NoEvidence=>{ui.label("No missing responses recorded. Unknown or skipped positions are not tested.");}
            }
        }
        ui.label(RichText::new("No firmware reset, flash, binding change or live continuity test is performed here.").small().color(bench::dim()));
    }
    pub(super) fn show(&mut self,ctx:&egui::Context,current:Option<Snapshot>,layer:Option<usize>){
        if !self.open{return}
        if self.snapshot.is_some()&&current.as_ref()!=self.snapshot.as_ref(){self.invalid=true;self.os.stop();}
        let mut close=false;let mut restart=false;
        egui::TopBottomPanel::top("tmk-diagnostics-top").frame(
            egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::symmetric(18,12))
        ).show(ctx,|ui|{
            ui.horizontal(|ui|{
                if bench::back_icon(ui,"Back to keyboard"){close=true;}
                ui.heading("Key diagnostics");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if bench::close_icon(ui,"Close diagnostics"){close=true;}
                    if bench::ghost(ui,"Reset test",current.is_some()){restart=true;}
                });
            });
        });
        egui::CentralPanel::default().frame(
            egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(20))
        ).show(ctx,|ui|{
            egui::ScrollArea::vertical().show(ui,|ui|{
              super::centered_work_area(ui,940.,|ui|{
                ui.spacing_mut().item_spacing.y=8.;
                if self.invalid{
                    ui.colored_label(bench::warning(),"The keyboard or layout changed.");
                    ui.label("Re-read the selected board, then restart. Old observations cannot be exported.");return;
                }
                let Some(s)=self.snapshot.clone()else{
                    ui.heading("Connect and read a layout first");
                    ui.label("Return to Keyboard, select the actual board and read its layout.");return;
                };
                let live=layer==Some(s.layer);
                if !live{self.os.stop();ui.colored_label(bench::warning(),format!("Return to layer {} before recording observations.",s.layer));}
                let n=self.counts();let total=self.trials.len();
                ui.add(egui::ProgressBar::new((total-n[0]) as f32/total as f32).text(format!("{} / {} reviewed",total-n[0],total)));
                ui.label(format!("{} observed · {} no response observed · {} skipped · {} untested",n[1],n[2],n[3],n[0]));
                self.draw_map(ui,&s);
                ui.add_space(6.);
                if !self.results{
                    let k=&s.keys[self.cursor];
                    bench::panel(egui::Margin::same(14)).show(ui,|ui|{
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui|{
                            let prompt=if self.os.free{"Try a unique ordinary key".to_owned()}else{format!("Press {}",k.face)};
                            ui.label(RichText::new(prompt).size(24.).strong());
                            if !self.os.free{ui.label(RichText::new(format!("Step {} / {}",self.cursor+1,total)).font(bench::mono(12.)).color(bench::dim()));}
                        });
                        if !self.os.free{
                            if !k.can_observe{ui.label("This binding may not emit an ordinary key. Check its behavior or skip.");}
                            else if k.auto_key.is_none(){ui.label("Several keys can produce this response. Check this key manually.");}
                        }
                        self.focus_meter(ui,&s,live&&!self.results);
                        if !self.results {
                            let k=&s.keys[self.cursor];
                            ui.horizontal_wrapped(|ui|{
                                if k.auto_key.is_none()&&bench::ghost(ui,"Works",live){self.observe(Evidence::ObservedResponse);}
                                if bench::ghost(ui,"Record no response",live&&k.can_observe){self.observe(Evidence::ObservedNoResponse);}
                                if bench::ghost(ui,"Skip / unsure",true){self.observe(Evidence::Skipped);}
                            });
                        }
                    });
                    ui.horizontal_wrapped(|ui|{
                        if ui.add_enabled(self.cursor>0,egui::Button::new("Back")).clicked(){self.move_by(-1);}
                        if ui.add_enabled(self.cursor+1<total,egui::Button::new("Next")).clicked(){self.move_by(1);}
                        if bench::ghost(ui,"Review results",true){self.results=true;self.os.stop();}
                    });
                }else{
                    self.os.stop();ui.heading("Observed results");
                    ui.label("OS responses can come from any keyboard. Confirm actual wiring before making repairs.");
                    self.findings(ui,reference(&s,self.model));
                    ui.horizontal_wrapped(|ui|{
                        if ui.button("Review tests").clicked(){self.results=false;self.copied=false;}
                        if ui.button("Copy anonymous report").clicked(){ui.ctx().copy_text(self.report());self.copied=true;}
                        if self.copied{ui.label("Copied position outcomes only; no typing or device identity.");}
                    });
                }
                if self.model==Model::Sam{ui.colored_label(bench::warning(),"SAM switch population and thumb wiring remain unverified. Skip absent or unknown positions.");}
                ui.collapsing("Details and physical model",|ui|{
                    ui.horizontal_wrapped(|ui|{
                        ui.label("Confirm physical model:");
                        egui::ComboBox::from_id_salt("diag-model").selected_text(self.model.label()).show_ui(ui,|ui|{
                            for m in Model::ALL{if ui.selectable_value(&mut self.model,m,m.label()).changed(){self.copied=false;}}
                        });
                    });
                    let k=&s.keys[self.cursor];
                    ui.label(format!("Layer {} · reported R{} C{}",s.layer,k.pos.row,k.pos.col));
                    ui.label("The OS test only resolves uniquely matching ordinary key values; duplicate, remapped and special bindings need manual observation. No background input or device scan.");
                    if !self.results&&k.auto_key.is_some()&&bench::ghost(ui,"Works (manual confirmation)",live){self.observe(Evidence::ObservedResponse);}
                });
              });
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
    fn event(key:egui::Key,pressed:bool,repeat:bool)->egui::Event{
        egui::Event::Key{key,physical_key:None,pressed,repeat,modifiers:egui::Modifiers::NONE}
    }
    #[test] fn focused_matching_press_release_only_and_focus_loss_discards_pending(){
        use egui::Key::{A,W};
        let mut os=OsTest{armed:true,..Default::default()};
        let expected=|k|(k==W).then_some(7);
        assert_eq!(os.input(true,&[event(A,true,false),event(A,false,false)],expected),None);
        assert_eq!(os.input(true,&[event(W,false,false)],expected),None);
        assert_eq!(os.input(true,&[event(W,true,false),event(W,true,true)],expected),None);
        assert_eq!(os.input(false,&[event(W,false,false)],expected),None);
        assert!(!os.armed&&os.pending.is_none());
        assert_eq!(os.input(true,&[event(W,true,false),event(W,false,false)],expected),None);
        os.armed=true;
        assert_eq!(os.input(true,&[event(W,true,false),event(W,false,false)],expected),Some(7));
        assert_eq!(os.input(true,&[event(W,false,false)],expected),None);
        assert_eq!(os.input(true,&[event(W,true,false),event(A,true,false),event(W,false,false)],expected),None);
    }
    #[test] fn duplicate_and_nonordinary_bindings_cannot_auto_match(){
        let mut s=fixture();
        assert_eq!(s.keys[0].auto_key,Some(egui::Key::A));assert!(s.keys[1].auto_key.is_none());
        let layout:portable::Layout=serde_json::from_str(r#"{"default_variant":0,"variants":[{"name":"test","keys":[{"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}},{"row":0,"col":1,"rect":{"x":1,"y":0,"w":1,"h":1}}]}]}"#).unwrap();
        let map:portable::Keymap=serde_json::from_str(r#"{"rows":1,"cols":2,"layers":1,"labels":["A","A"],"actions":[{"Single":{"Key":{"Hid":"A"}}},{"Single":{"Key":{"Hid":"A"}}}]}"#).unwrap();
        s=Snapshot::capture(&layout,&map,(1,Some(2)),0,None).unwrap();
        assert!(s.keys.iter().all(|k|k.auto_key.is_none()&&k.can_observe));
        assert!(ordinary_os_key(&serde_json::json!({"Single":{"Key":{"Hid":"A","other":1}}})).is_none());
        assert!(ordinary_os_key(&serde_json::json!({"TapHold":{"Hid":"A"}})).is_none());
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
