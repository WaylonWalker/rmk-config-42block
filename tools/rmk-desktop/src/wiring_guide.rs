//! Source-pinned, read-only wiring reference. No device, network, or flash action.
use eframe::egui::{self, RichText};
use serde::Deserialize;
use std::collections::HashSet;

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

#[derive(Default)]
pub struct PanelState { pub open: bool, model: Option<usize>, step: usize, underside: bool, data: Option<Result<Data,&'static str>> }
impl PanelState {
    pub fn show(&mut self, ctx: &egui::Context,
        #[cfg(all(target_os="linux",feature="first-flash-beta"))] can_continue: bool,
    ) -> Option<String> {
        if !self.open { return None; }
        #[cfg(all(target_os="linux",feature="first-flash-beta"))]
        let mut chosen=None;
        #[cfg(not(all(target_os="linux",feature="first-flash-beta")))]
        let chosen=None;
        let mut open=self.open;
        if self.data.is_none(){self.data=Some(load(GUIDE,MATRIX,CATALOG));}
        egui::Window::new("Wiring guide").open(&mut open).default_width(610.)
            .vscroll(true).show(ctx,|ui|{
            ui.label(RichText::new("Choose the physical board you are building.").strong());
            ui.label("Offline source reference · no connection or flash. Confirm the exact controller revision and actual switch count.");
            let Some(Ok(data))=&self.data else {
                ui.colored_label(crate::bench::ERR,"Reference unavailable. No model guidance or flash.");
                return;
            };
            let previous=self.model;
            egui::ComboBox::from_id_salt("wiring-model")
                .selected_text(self.model.and_then(|i|data.guide.boards.get(i)).map(|m|m.display.as_str()).unwrap_or("I don't know / choose a model"))
                .show_ui(ui,|ui|{
                    ui.selectable_value(&mut self.model,None,"I don't know");
                    for (i,m) in data.guide.boards.iter().enumerate(){ui.selectable_value(&mut self.model,Some(i),&m.display);}
                });
            if previous!=self.model {self.step=0;self.underside=false;}
            let Some(model)=self.model.and_then(|i|data.guide.boards.get(i)) else {
                ui.label("Stop until you can identify the actual board. The controller name and bootloader do not identify a keyboard.");
                ui.hyperlink_to("Website assembly guide","https://ticklemykeys.com/assembly/");
                return;
            };
            ui.separator();
            ui.label(format!("{} intended positions · experimental firmware", model.intended_positions));
            if let Some(reason)=&model.stop_reason {ui.colored_label(crate::bench::LIME,reason);}
            ui.label("Physical compatibility is not verified. Remove USB and battery and isolate the controller before passive continuity checks.");
            let held=model.wiring_status!="source_matched_physical_unverified";
            if model.wiring_status=="hold_population_mismatch" {
                ui.colored_label(crate::bench::ERR,"HOLD — source diagram only. Confirm actual population and wiring; no flash selection.");
            }
            if let Some(id)=&model.wiring_reference_id {
                if let Some(board)=data.matrix.boards.iter().find(|b|&b.id==id) {
                    let w=&board.wire_order[self.step.min(board.wire_order.len()-1)];
                    ui.heading(format!("Wire {} / {}  ·  {} → {}",w.step,board.wire_order.len(),w.net,w.gpio));
                    ui.label(if held {"Source-only reference; do not wire an unverified board from this map."}else if w.terminal=="diode_cathode"{"Join the banded diode cathodes to the verified row GPIO."}else{"Join the column-side switch terminals to the verified column GPIO."});
                    ui.label("Diodes conduct column → switch → anode → banded cathode → row.");
                    ui.horizontal(|ui|{
                        ui.selectable_value(&mut self.underside,false,"Typing side");
                        ui.selectable_value(&mut self.underside,true,"Underside");
                    });
                    ui.label("Rear edge up; columns mirror underneath. Electrical cells, not physical dimensions.");
                    egui::Grid::new("wiring-matrix").spacing(egui::vec2(5.,6.)).show(ui,|ui|{
                        ui.label("");
                        for i in 0..board.matrix_columns{
                            let c=if self.underside {board.matrix_columns-1-i}else{i};
                            ui.label(format!("C{c}"));
                        }ui.end_row();
                        for row in 0..board.matrix_rows {
                            ui.label(format!("R{row}"));
                            for i in 0..board.matrix_columns{
                                let col=if self.underside {board.matrix_columns-1-i}else{i};
                                let cell=Cell{row,col};
                                if !board.positions.contains(&cell){ui.label("·");}
                                else if matches(w,cell){ui.label(RichText::new("●").color(crate::bench::LIME).strong());}
                                else{ui.label("○");}
                            }ui.end_row();
                        }
                    });
                    ui.label(format!("● {} highlighted populated cells. Check continuity, diode direction and isolation before continuing.",w.positions));
                    ui.horizontal(|ui|{
                        if ui.add_enabled(self.step>0,egui::Button::new("Previous")).clicked(){self.step-=1;}
                        if ui.add_enabled(self.step+1<board.wire_order.len(),egui::Button::new("Next wire")).clicked(){self.step+=1;}
                    });
                }
            } else {ui.colored_label(crate::bench::ERR,"No reviewed model-specific wiring guide. Do not substitute a similar board.");}
            if let Some(url)=&model.wiring_link {ui.hyperlink_to("Printable wiring guide",url);}
            if let Some(url)=&model.schematic_link {ui.hyperlink_to("Full-size electrical schematic",url);}
            ui.hyperlink_to("Pinned firmware source",&model.source_config);
            ui.separator();
            if !held { ui.collapsing("First board checklist / manual only",|ui|{
                for s in &data.guide.steps {ui.label(RichText::new(&s.title).strong());ui.label(&s.required);}
            }); }
            ui.hyperlink_to("Separate power / reset schematic","https://ticklemykeys.com/assembly/power-reset-reference.svg");
            if !held {ui.hyperlink_to("Public manual first flash instructions (reference only)","https://ticklemykeys.com/workbench/#first-flash");}
            #[cfg(all(target_os="linux",feature="first-flash-beta"))]
            if let Some(id)=setup_model_id(model) {
                ui.label("Experimental firmware setup · review only. Choose your actual model again in the next panel.");
                if ui.add_enabled(can_continue,egui::Button::new("Continue to firmware setup")).clicked(){
                    chosen=Some(id.to_owned());
                }
                if !can_continue {
                    ui.label("Finish or close the existing firmware setup first. No active or uncertain transfer is replaced.");
                }
            }
            ui.collapsing("Wiring reference license",|ui|{ui.label(LICENSE);});
        });
        self.open=open;
        chosen
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
