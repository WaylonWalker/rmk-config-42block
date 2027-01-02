//! Source-pinned, read-only wiring reference. No device, network, or flash action.
use eframe::egui::{self, RichText};
use serde::Deserialize;
use std::collections::HashSet;
use crate::{bench,guide_viewport::{Reference,Viewport,physical_layout}};

const LICENSE: &str = include_str!("../assets/wiring/LICENSE");
const GUIDE: &str = include_str!("../assets/wiring/setup-guide-proposal-v1.json");
const MATRIX: &str = include_str!("../assets/wiring/matrix-reference.json");
const CATALOG: &str = include_str!("../assets/wiring/catalog-v1.json");

#[derive(Deserialize)]
struct Guide {
    schema: String, boards: Vec<Model>, steps: Vec<Checklist>, matrix: Pin, catalog: CatalogPin,
}
#[derive(Deserialize)] struct Pin { source: String }
#[derive(Deserialize)] struct CatalogPin { source: String, release: String }
#[derive(Deserialize)]
struct Model {
    id: String, display: String, intended_positions: usize, firmware_entry: String,
    wiring_reference_id: Option<String>, wiring_status: String, wiring_link: Option<String>,
    schematic_link: Option<String>, source_blob: Option<String>, stop_reason: Option<String>,
    source_config: String, flash_action: String, physical_compatibility: String,
}
#[derive(Deserialize)] struct Checklist { title: String, required: String }
#[derive(Deserialize)] struct Matrix { schema: String, source_commit: String, boards: Vec<Board> }
#[derive(Deserialize)]
struct Board {
    id: String, source_blob: String, row2col: bool, matrix_rows: usize, matrix_columns: usize,
    positions: Vec<Cell>, row_gpios: Vec<String>, column_gpios: Vec<String>, wire_order: Vec<Wire>,
}
#[derive(Deserialize, Clone, Copy, Hash, Eq, PartialEq)] struct Cell { row: usize, col: usize }
#[derive(Deserialize)] struct Wire { step: usize, net: String, gpio: String, terminal: String, positions: usize }
#[derive(Deserialize)]
struct Catalog { schema_version: u32, release_version: String, source_sha: String, entries: Vec<Entry> }
#[derive(Deserialize)] struct Entry { id: String, layout: Counts }
#[derive(Deserialize)] struct Counts { intended_positions: usize }
struct Data { guide: Guide, matrix: Matrix }

fn model_label(model:&Model)->String {
    if model.display.contains(&format!("{} intended positions",model.intended_positions)) ||
        model.display.contains(&format!("{} keys",model.intended_positions)) {
        model.display.clone()
    } else {
        format!("{} · {} intended positions",model.display,model.intended_positions)
    }
}
fn wire_index(w: &Wire) -> Option<(bool,usize)> {
    let row = w.net.starts_with('R');
    if !row && !w.net.starts_with('C') { return None; }
    Some((row, w.net.get(1..)?.parse().ok()?))
}
fn matches(w: &Wire, c: Cell) -> bool {
    wire_index(w).is_some_and(|(r, i)| if r { c.row == i } else { c.col == i })
}
fn load(guide: &str, matrix: &str, catalog: &str) -> Result<Data, &'static str> {
    let g: Guide = serde_json::from_str(guide).map_err(|_| "Invalid setup reference")?;
    let m: Matrix = serde_json::from_str(matrix).map_err(|_| "Invalid matrix reference")?;
    let c: Catalog = serde_json::from_str(catalog).map_err(|_| "Invalid firmware catalog")?;
    if g.schema != "tmk-first-setup-guide-proposal-v1" || m.schema != "tmk-rmk-matrix-reference-v1"
        || c.schema_version != 1 || g.catalog.source != c.source_sha || g.catalog.release != c.release_version
        || g.matrix.source != m.source_commit || g.boards.len() != 6 || m.boards.len() != 3
        || c.entries.len() != 6 || g.steps.len() != 9 {
        return Err("Reference revision mismatch");
    }
    let mut ids = HashSet::new();
    for board in &m.boards {
        if !ids.insert(board.id.as_str()) || board.row2col || board.matrix_rows == 0 || board.matrix_rows > 4
            || board.matrix_columns == 0 || board.matrix_columns > 12
            || board.row_gpios.len() != board.matrix_rows || board.column_gpios.len() != board.matrix_columns
            || board.wire_order.len() != board.matrix_rows + board.matrix_columns {
            return Err("Invalid matrix shape");
        }
        let mut gpios = HashSet::new();
        if board.row_gpios.iter().chain(&board.column_gpios).any(|gpio| !gpios.insert(gpio.as_str())) {
            return Err("Duplicate GPIO");
        }
        let mut cells = HashSet::new();
        if board.positions.iter().any(|c| c.row >= board.matrix_rows || c.col >= board.matrix_columns || !cells.insert(*c)) {
            return Err("Invalid populated cells");
        }
        let mut nets = HashSet::new();
        for (i,w) in board.wire_order.iter().enumerate() {
            let Some((r,n))=wire_index(w) else { return Err("Invalid net"); };
            let gpio = if r { board.row_gpios.get(n) } else { board.column_gpios.get(n) };
            if w.step != i+1 || !nets.insert((r,n)) || gpio != Some(&w.gpio)
                || w.terminal != if r {"diode_cathode"} else {"switch"}
                || w.positions == 0 || w.positions != board.positions.iter().filter(|cell|matches(w,**cell)).count() {
                return Err("Invalid wiring step");
            }
        }
    }
    let mut models = HashSet::new();
    for b in &g.boards {
        if !models.insert(b.id.as_str()) || b.id != b.firmware_entry || b.flash_action != "none"
            || b.physical_compatibility != "unverified"
            || c.entries.iter().filter(|e|e.id==b.id && e.layout.intended_positions==b.intended_positions).count()!=1 {
            return Err("Invalid model identity");
        }
        if let Some(id)=&b.wiring_reference_id {
            let Some(x)=m.boards.iter().find(|x|&x.id==id) else{return Err("Missing model matrix");};
            if x.positions.len()!=b.intended_positions || b.source_blob.as_deref()!=Some(x.source_blob.as_str()) {
                return Err("Model matrix mismatch");
            }
        }
        // Only the three source-matched model identities can show a guide.
        let expected=match b.id.as_str() {
            "shortblock"|"portajohn"=>(Some("42-key"),"source_matched_physical_unverified"),
            "wyatt-macro15"=>(Some("wyatt-macro15"),"source_matched_physical_unverified"),
            "tmk-sam"=>(Some("tmk-sam-rev1"),"hold_population_mismatch"),
            "ironhorse"|"experimental"=>(None,"no_reviewed_model_specific_guide"),
            _=>return Err("Unknown model"),
        };
        if b.wiring_reference_id.as_deref()!=expected.0 || b.wiring_status!=expected.1 {
            return Err("Model wiring gate mismatch");
        }
    }
    Ok(Data { guide:g,matrix:m })
}

#[cfg(all(target_os="linux",feature="first-flash-beta"))]
fn setup_model_id(model: &Model) -> Option<&str> {
    (model.wiring_status=="source_matched_physical_unverified"
        && matches!(model.id.as_str(),"shortblock"|"portajohn"|"wyatt-macro15"))
        .then_some(model.id.as_str())
}

/// Ordered navigation for an offline reference, not a completion checklist or a flash gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page { Check(usize), Mechanical, Wire(usize) }
fn pages(model:&Model, board:Option<&Board>)->Vec<Page> {
    let mut pages=vec![Page::Check(0),Page::Mechanical];
    if model.wiring_status!="source_matched_physical_unverified" {return pages;}
    let Some(board)=board else{return pages;};
    pages.insert(1,Page::Check(1));
    pages.extend((0..board.wire_order.len()).map(Page::Wire));
    pages.extend((3..9).map(Page::Check));
    pages
}
fn page_label(page:Page,guide:&Guide,board:Option<&Board>)->String {
    match page {
        Page::Check(i)=>guide.steps[i].title.clone(),
        Page::Mechanical=>"Mechanical assembly / repair reference".into(),
        Page::Wire(i)=>board.and_then(|b|b.wire_order.get(i)).map(|w|format!("Wire {} · {} → {}",w.step,w.net,w.gpio)).unwrap_or("Reference unavailable".into()),
    }
}
fn bounded_step(step:usize,delta:isize,total:usize)->usize { step.saturating_add_signed(delta).min(total.saturating_sub(1)) }

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum WireView { #[default] Physical, Matrix, Schematic }
#[derive(Default)]
pub struct PanelState {
    pub open: bool,
    model: Option<usize>, step: usize, underside: bool,
    data: Option<Result<Data,&'static str>>,
    viewport: Viewport, wire_view: WireView, selected_cell: Option<(usize,usize)>,
}
impl PanelState {
    pub fn show(&mut self, ctx: &egui::Context,
        #[cfg(all(target_os="linux",feature="first-flash-beta"))] can_continue: bool,
    ) -> Option<String> {
        if !self.open { return None; }
        #[cfg(all(target_os="linux",feature="first-flash-beta"))]
        let mut chosen=None;
        #[cfg(not(all(target_os="linux",feature="first-flash-beta")))]
        let chosen=None;
        if self.data.is_none(){self.data=Some(load(GUIDE,MATRIX,CATALOG));}
        let previous=self.model;
        egui::TopBottomPanel::top("assembly-guide-header")
            .frame(egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::same(12)))
            .show(ctx,|ui|{
                let inline_model=ctx.screen_rect().width()>=680.;
                let mut choose_model=|ui:&mut egui::Ui|{
                    if self.model.is_some() {
                        ui.label("Physical model");
                        if let Some(Ok(data))=&self.data {
                            egui::ComboBox::from_id_salt("wiring-model")
                                .selected_text(self.model.and_then(|i|data.guide.boards.get(i)).map(|m|m.display.as_str()).unwrap_or("Choose the physical model"))
                                .show_ui(ui,|ui|{
                                    ui.selectable_value(&mut self.model,None,"I don't know");
                                    for (i,m) in data.guide.boards.iter().enumerate(){ui.selectable_value(&mut self.model,Some(i),&m.display);}
                                });
                        }
                    }
                };
                let mut close=false;
                ui.horizontal(|ui|{
                    if bench::back_icon(ui,"Back to Workbench"){close=true;}
                    ui.heading("Assembly & wiring");
                    if inline_model{choose_model(ui);}
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                        if bench::close_icon(ui,"Close assembly guide"){close=true;}
                    });
                });
                if !inline_model{ui.horizontal_wrapped(|ui|choose_model(ui));}
                if close{self.open=false;}
                ui.small("Offline reference · no device changes · disconnect USB and battery before continuity checks.");
            });
        if previous!=self.model {self.step=0;self.underside=false;self.wire_view=WireView::Physical;self.selected_cell=None;self.viewport.fit();}
        if ctx.input(|i|i.key_pressed(egui::Key::Escape))&&!ctx.wants_keyboard_input(){self.open=false;}
        let Some(Ok(data))=&self.data else {
            egui::CentralPanel::default().show(ctx,|ui|self.viewport.hold(ui,"Reference unavailable","No model guidance or flash."));
            return None;
        };
        let Some(model)=self.model.and_then(|i|data.guide.boards.get(i)) else {
            egui::CentralPanel::default().show(ctx,|ui|{
                egui::ScrollArea::vertical().show(ui,|ui|{
                    ui.vertical_centered(|ui|{
                        ui.add_space(18.);
                        ui.heading("Choose your physical model");
                        ui.label("Match the board in front of you and confirm its switch count.");
                        ui.small("A USB ID, controller name or bootloader alone cannot identify the keyboard.");
                        ui.add_space(16.);
                        for (i,m) in data.guide.boards.iter().enumerate(){
                            let label=model_label(m);
                            if ui.add_sized(egui::vec2(ui.available_width().min(440.),38.),egui::Button::new(label)
                                .fill(bench::raised()).stroke(egui::Stroke::new(1.,bench::etch_soft()))).clicked(){
                                self.model=Some(i);self.step=0;self.underside=false;self.wire_view=WireView::Physical;
                                self.selected_cell=None;self.viewport.fit();ctx.request_repaint();
                            }
                        }
                        ui.add_space(10.);
                        ui.hyperlink_to("Don't know your model? View the assembly guide","https://ticklemykeys.com/assembly/");
                    });
                });
            });
            return None;
        };
        let board=model.wiring_reference_id.as_ref().and_then(|id|data.matrix.boards.iter().find(|b|&b.id==id));
        let cells:Vec<_>=board.map(|b|b.positions.iter().map(|p|(p.row,p.col)).collect()).unwrap_or_default();
        let physical=board.and_then(|b|physical_layout(&model.id,&b.id,&b.source_blob,&cells));
        let order=pages(model,board);
        let old=self.step;
        self.step=self.step.min(order.len()-1);
        if !ctx.wants_keyboard_input() {
            if ctx.input(|i|i.key_pressed(egui::Key::ArrowLeft)){self.step=bounded_step(self.step,-1,order.len());}
            if ctx.input(|i|i.key_pressed(egui::Key::ArrowRight)){self.step=bounded_step(self.step,1,order.len());}
            if ctx.input(|i|i.key_pressed(egui::Key::Home)){self.step=0;}
            if ctx.input(|i|i.key_pressed(egui::Key::End)){self.step=order.len()-1;}
        }
        egui::TopBottomPanel::bottom("assembly-guide-nav")
            .frame(egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::same(10)))
            .show(ctx,|ui|{
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled(self.step>0,egui::Button::new("First")).clicked(){self.step=0;}
                    if ui.add_enabled(self.step>0,egui::Button::new("‹ Previous")).clicked(){self.step=bounded_step(self.step,-1,order.len());}
                    ui.label(RichText::new(format!("{} / {}",self.step+1,order.len())).color(bench::accent()).strong());
                    if ui.add_enabled(self.step+1<order.len(),egui::Button::new("Last")).clicked(){self.step=order.len()-1;}
                    egui::ComboBox::from_id_salt("assembly-guide-step")
                        .selected_text(page_label(order[self.step],&data.guide,board))
                        .show_ui(ui,|ui|{for (i,p) in order.iter().enumerate(){ui.selectable_value(&mut self.step,i,page_label(*p,&data.guide,board));}});
                    if bench::primary(ui,"Next ›",self.step+1<order.len()){self.step=bounded_step(self.step,1,order.len());}
                });
                ui.add(egui::ProgressBar::new((self.step+1)as f32/order.len()as f32).desired_width(ui.available_width()));
                ui.small("Step position, not completion · ← → navigate · Home/End jump · Esc close");
            });
        if old!=self.step{self.viewport.fit();self.wire_view=WireView::Physical;self.selected_cell=None;}
        if physical.is_none() && self.wire_view==WireView::Physical {self.wire_view=WireView::Matrix;}
        let current=order[self.step];
        let held=model.wiring_status!="source_matched_physical_unverified";
        let mut details=|ui:&mut egui::Ui|{
            ui.heading(page_label(current,&data.guide,board));
            if !matches!(current,Page::Wire(_)){ui.label(model_label(model));}
            if held {
                ui.colored_label(bench::warning(),"Model review needed");
                ui.label("No wiring or firmware instructions for this model.");
                if let Some(reason)=&model.stop_reason{ui.label(reason);}
            } else {
                ui.small("Source wiring diagram · physical compatibility unverified.");
            }
            ui.separator();
            match current {
                Page::Mechanical=>{
                    ui.colored_label(bench::warning(),"Assembly sequence not yet approved");
                    ui.label("No exact revision-matched exploded assembly or repair sequence is bundled. Do not infer fastener order, component placement, soldering or snap-out instructions from an outline.");
                }
                Page::Wire(i)=>{
                    if let Some(w)=board.and_then(|b|b.wire_order.get(i)) {
                        ui.label(if w.terminal=="diode_cathode"{"Join the banded diode cathodes to the source-listed row GPIO."}else{"Join the column-side switch terminals to the source-listed column GPIO."});
                        ui.small("Diode direction: column → switch → anode → banded cathode → row.");
                        ui.label(format!("{} populated cells · check continuity and isolation before continuing.",w.positions));
                        ui.horizontal(|ui|{
                            if ui.selectable_value(&mut self.underside,false,"Typing side").changed(){self.viewport.fit();}
                            if ui.selectable_value(&mut self.underside,true,"Underside").changed(){self.viewport.fit();}
                        });
                        ui.small("Rear edge up · underside mirrors geometry, preserving R/C identity.");
                        ui.horizontal_wrapped(|ui|{
                            if physical.is_some() && ui.selectable_value(&mut self.wire_view,WireView::Physical,"CAD view").changed(){self.viewport.fit();}
                            if ui.selectable_value(&mut self.wire_view,WireView::Matrix,"Matrix").changed(){self.viewport.fit();}
                            if ui.selectable_value(&mut self.wire_view,WireView::Schematic,"Schematic").changed(){self.viewport.fit();}
                        });
                        if physical.is_none(){ui.colored_label(bench::dim(),"CAD key positions HOLD · electrical reference only.");}
                        if let Some((row,col))=self.selected_cell {
                            ui.label(format!("Selected R{row}/C{col} · {}",if matches(w,Cell{row,col}){"on this net"}else{"not on this net"}));
                        }else if physical.is_some(){ui.small("Select a key to inspect its matrix coordinate.");}
                    }
                }
                Page::Check(i)=>{ui.label(&data.guide.steps[i].required);}
            }
            ui.separator();
            if !held {
                ui.collapsing("Source links", |ui|{
                    if let Some(url)=&model.wiring_link{ui.hyperlink_to("Website wiring reference",url);}
                    if let Some(url)=&model.schematic_link{ui.hyperlink_to("Original electrical SVG",url);}
                    ui.hyperlink_to("Pinned firmware source",&model.source_config);
                    ui.hyperlink_to("Manual first flash reference","https://ticklemykeys.com/workbench/#first-flash");
                });
            }
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            if let Some(id)=setup_model_id(model) {
                if matches!(current,Page::Check(4|5|6)){
                    ui.small("Experimental firmware setup is separate; confirm the actual board again.");
                    if ui.add_enabled(can_continue,egui::Button::new("Continue to firmware setup")).clicked(){chosen=Some(id.to_owned());}
                    if !can_continue{ui.small("Finish or close existing setup first.");}
                }
            }
            ui.collapsing("Reference license",|ui|{ui.label(LICENSE);});
        };
        // With no meaningful reference image, show the actual instruction
        // instead of a large placeholder canvas.
        let visual=!held&&match current {
            Page::Wire(_)|Page::Check(1|8)=>true,
            Page::Mechanical=>physical.is_some()||Reference::mechanical(&model.id).is_some(),
            _=>false,
        };
        if !visual {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(16))).show(ctx,|ui|{
                egui::ScrollArea::vertical().show(ui,|ui|{
                    ui.vertical_centered(|ui|{
                        ui.add_space(16.);
                        ui.allocate_ui_with_layout(egui::vec2(ui.available_width().min(560.),0.),egui::Layout::top_down(egui::Align::Min),|ui|{
                            ui.set_max_width(560.);
                            bench::panel(egui::Margin::same(18)).show(ui,|ui|details(ui));
                        });
                    });
                });
            });
            return chosen;
        }
        if ctx.screen_rect().width()>=760. {
            egui::SidePanel::right("assembly-guide-inspector").resizable(false).default_width(300.)
                .frame(egui::Frame::new().fill(bench::plate_color()).inner_margin(egui::Margin::same(12)))
                .show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|details(ui));});
        } else {
            egui::TopBottomPanel::top("assembly-guide-compact-inspector").default_height(150.).min_height(136.).max_height(230.).resizable(true)
                .show(ctx,|ui|{egui::ScrollArea::vertical().show(ui,|ui|details(ui));});
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(12))).show(ctx,|ui|{
            match current {
                Page::Mechanical=>{
                    if !held && let Some(layout)=physical {
                        if let Some(cell)=self.viewport.physical(ui,layout,false,true,|_,_|false,self.selected_cell){self.selected_cell=Some(cell);}
                    } else if !held && let Some(reference)=Reference::mechanical(&model.id) {
                        self.viewport.reference(ui,reference);
                    } else {
                        self.viewport.hold(ui,"Assembly / repair media HOLD","No exact model and revision-matched CAD assembly asset is available. No substitute geometry.");
                    }
                }
                Page::Wire(i) if !held=>{
                    if let Some(b)=board && let Some(w)=b.wire_order.get(i) {
                        if self.wire_view==WireView::Schematic {
                            if let Some(reference)=Reference::matrix(&b.id){self.viewport.reference(ui,reference);}
                            else{self.viewport.hold(ui,"Schematic unavailable","No model-specific reviewed schematic.");}
                        } else if self.wire_view==WireView::Physical && let Some(layout)=physical {
                            if let Some(cell)=self.viewport.physical(ui,layout,self.underside,wire_index(w).is_some_and(|(row,_)|row),
                                |row,col|matches(w,Cell{row,col}),self.selected_cell){self.selected_cell=Some(cell);}
                        }else {
                            self.viewport.matrix(ui,b.matrix_rows,b.matrix_columns,self.underside,
                                |row,col|b.positions.contains(&Cell{row,col}),
                                |row,col|matches(w,Cell{row,col}));
                        }
                    } else {self.viewport.hold(ui,"Wire unavailable","No reviewed source net.");}
                }
                Page::Check(1|8) if !held=>self.viewport.reference(ui,Reference::PowerReset),
                Page::Check(_) if !held=>self.viewport.hold(ui,"Manual review", "Use the exact source reference and actual hardware. Advancing the view does not certify this step."),
                _=>self.viewport.hold(ui,"Model HOLD","No wiring, flash, or inferred assembly instructions for this model."),
            }
        });
        chosen
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn model_picker_labels_keep_one_source_count() {
        let data=load(GUIDE,MATRIX,CATALOG).unwrap();
        for model in &data.guide.boards {
            let label=model_label(model);
            assert!(label.contains(&model.display));
            let count=format!("{} intended positions",model.intended_positions);
            if model.display.contains(&count)||model.display.contains(&format!("{} keys",model.intended_positions)){
                assert_eq!(label,model.display);
            } else {assert!(label.ends_with(&count));}
        }
    }
    #[test] fn exact_bundle_and_gates() {
        let d=load(GUIDE,MATRIX,CATALOG).unwrap();
        assert_eq!(d.guide.boards.len(),6);
        assert_eq!(d.matrix.boards.iter().map(|b|b.positions.len()).collect::<Vec<_>>(),vec![42,15,21]);
        let sam=d.guide.boards.iter().find(|b|b.id=="tmk-sam").unwrap();
        assert_eq!(sam.wiring_status,"hold_population_mismatch");
        assert!(d.guide.boards.iter().filter(|b|["ironhorse","experimental"].contains(&b.id.as_str())).all(|b|b.wiring_reference_id.is_none()));
    }
    #[cfg(all(target_os="linux",feature="first-flash-beta"))]
    #[test] fn setup_link_only_source_matched_models() {
        let d=load(GUIDE,MATRIX,CATALOG).unwrap();
        let allowed: Vec<_>=d.guide.boards.iter().filter_map(setup_model_id).collect();
        assert_eq!(allowed,vec!["shortblock","portajohn","wyatt-macro15"]);
    }
    #[test] fn source_reviewed_pages_expand_wires_and_keep_held_models_closed() {
        let data=load(GUIDE,MATRIX,CATALOG).unwrap();
        for model in &data.guide.boards {
            let board=model.wiring_reference_id.as_ref().and_then(|id|data.matrix.boards.iter().find(|b|&b.id==id));
            let steps=pages(model,board);
            if model.wiring_status=="source_matched_physical_unverified" {
                let b=board.unwrap();
                assert_eq!(steps.len(),9+b.wire_order.len());
                assert_eq!(steps[2],Page::Mechanical);
                assert_eq!(steps[3],Page::Wire(0));
                assert_eq!(steps.last(),Some(&Page::Check(8)));
            } else {
                assert_eq!(steps,vec![Page::Check(0),Page::Mechanical]);
            }
        }
    }
    #[test] fn navigation_stays_in_bounds() {
        assert_eq!(bounded_step(0,-1,4),0);
        assert_eq!(bounded_step(3,1,4),3);
        assert_eq!(bounded_step(2,-1,4),1);
        assert_eq!(bounded_step(usize::MAX,1,4),3);
    }
    #[test] fn guide_renders_across_viewports_without_hardware() {
        for size in [egui::Vec2::new(1280.,900.),egui::Vec2::new(390.,740.)] {
            let ctx=egui::Context::default();
            crate::bench::install_fonts(&ctx);
            ctx.set_visuals(crate::bench::visuals());
            let mut p=PanelState {open:true,model:Some(1),step:2,..Default::default()};
            let out=ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),..Default::default()},|ctx|{
                #[cfg(not(all(target_os="linux",feature="first-flash-beta")))]
                assert!(p.show(ctx).is_none());
                #[cfg(all(target_os="linux",feature="first-flash-beta"))]
                assert!(p.show(ctx,false).is_none());
            });
            assert!(!out.shapes.is_empty());
            p.step=3;
            let out=ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),..Default::default()},|ctx|{
                #[cfg(not(all(target_os="linux",feature="first-flash-beta")))]
                assert!(p.show(ctx).is_none());
                #[cfg(all(target_os="linux",feature="first-flash-beta"))]
                assert!(p.show(ctx,false).is_none());
            });
            assert!(!out.shapes.is_empty());
        }
    }
    #[test] fn registered_physical_model_only_and_all_wire_members(){
        let d=load(GUIDE,MATRIX,CATALOG).unwrap();
        for model in &d.guide.boards {
            let b=model.wiring_reference_id.as_ref().and_then(|id|d.matrix.boards.iter().find(|b|&b.id==id));
            let layout=b.and_then(|b|physical_layout(&model.id,&b.id,&b.source_blob,&b.positions.iter().map(|c|(c.row,c.col)).collect::<Vec<_>>()));
            assert_eq!(layout.is_some(),model.id=="portajohn");
            if let Some(b)=b{for w in &b.wire_order{
                assert_eq!(b.positions.iter().filter(|c|matches(w,**c)).count(),w.positions);
            }}
        }
    }
    #[test] fn fail_closed_on_mismatch() {
        assert!(load(&GUIDE.replace("hold_population_mismatch","source_matched_physical_unverified"),MATRIX,CATALOG).is_err());
        assert!(load(GUIDE,&MATRIX.replace("\"row2col\": false","\"row2col\": true"),CATALOG).is_err());
        assert!(load(GUIDE,MATRIX,&CATALOG.replace("2026.12.28.1","wrong")).is_err());
        // Wrong pin only in row list disagrees with its wire step.
        assert!(load(GUIDE,&MATRIX.replacen("P0.10","P0.12",1),CATALOG).is_err());
        // Even matching duplicate pin in row and step must refuse.
        let duplicated=MATRIX.replace("P0.10","P0.09");
        assert!(load(GUIDE,&duplicated,CATALOG).is_err());
    }
}
