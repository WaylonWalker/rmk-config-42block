#[cfg(target_arch = "wasm32")]
#[path = "../web_hid.rs"]
mod web_hid;
#[cfg(target_arch = "wasm32")]
#[path = "../web_live.rs"]
mod web_live;

#[cfg(target_arch = "wasm32")]
#[path = "../bench.rs"]
#[allow(dead_code)]
mod bench;
#[cfg(target_arch = "wasm32")]
#[path = "../case_reference.rs"]
mod case_reference;
#[cfg(target_arch = "wasm32")]
#[path = "../portable.rs"]
#[allow(dead_code)]
mod portable;

#[cfg(target_arch = "wasm32")]
use eframe::egui::{self, FontId, RichText};
#[cfg(target_arch = "wasm32")]
use portable::{Keymap, Layout, SearchState, layer_title, render_keyboard, search_view};
#[cfg(target_arch = "wasm32")]
use serde_json::json;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
const DEMO_PRODUCT: &str = "portajohn";
#[cfg(target_arch = "wasm32")]
const LAYER_NAMES: [&str; 12] = [
    "Base", "Symbols", "Numpad", "Gaming", "Vim", "Switch", "Join", "Send", "FKeys", "Media",
    "Gaming2", "FKeys2",
];

#[cfg(target_arch = "wasm32")]
struct BrowserWorkbench {
    layout: Layout,
    keymap: Keymap,
    search: SearchState,
    layer: usize,
    selected: Option<(usize, usize)>,
    live: Option<web_live::LivePanel>,
}

#[cfg(target_arch = "wasm32")]
impl BrowserWorkbench {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        bench::install_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.set_visuals(bench::visuals());
        let layout: Layout =
            serde_json::from_str(include_str!("../../tests/fixtures/42-source-layout.json"))
                .expect("checked-in source-derived geometry fixture is valid");
        let variant = &layout.variants[layout.default_variant];
        let rows = variant.keys.iter().map(|key| key.row).max().unwrap_or(0) + 1;
        let cols = variant.keys.iter().map(|key| key.col).max().unwrap_or(0) + 1;
        let mut actions = vec![json!("No"); rows * cols * LAYER_NAMES.len()];
        let mut labels = vec!["No".to_owned(); actions.len()];
        let alphabet = "QWERTYUIOPASDFGHJKLZXCVBNM";
        for (layer, _) in LAYER_NAMES.iter().enumerate() {
            for (n, key) in variant.keys.iter().enumerate() {
                let action = if layer == 0 && n == 0 {
                    json!({"Single":{"LayerOn":1}})
                } else if layer == 0 && n == 1 {
                    json!({"TapHold":[{"Key":{"Hid":"Escape"}},{"LayerOn":1},180]})
                } else if layer == 1 && n == 2 {
                    json!({"Single":{"LayerOn":2}})
                } else {
                    let hid = if n == 40 {
                        "Enter".to_owned()
                    } else if n == 41 {
                        "Space".to_owned()
                    } else if layer == 8 {
                        format!("F{}", (n % 12) + 1)
                    } else if layer == 2 {
                        format!("Kc{}", n % 10)
                    } else {
                        alphabet
                            .chars()
                            .nth((n + layer) % alphabet.len())
                            .unwrap()
                            .to_string()
                    };
                    json!({"Single":{"Key":{"Hid":hid}}})
                };
                let index = (layer * rows + key.row) * cols + key.col;
                labels[index] = action.to_string();
                actions[index] = action;
            }
        }
        let keymap = Keymap {
            rows,
            cols,
            layers: LAYER_NAMES.len(),
            labels,
            actions,
            layer_names: LAYER_NAMES.iter().map(|name| (*name).to_owned()).collect(),
        };
        let mut search = SearchState::default();
        search.query = "to:symbols".into();
        search.ensure_index(layout.default_variant, variant, &keymap);
        search.refresh();
        Self {
            layout,
            keymap,
            search,
            layer: 0,
            selected: None,
            live: web_live::LivePanel::mount(&cc.egui_ctx),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl eframe::App for BrowserWorkbench {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("browser_identity")
            .frame(
                egui::Frame::new()
                    .fill(bench::CASE)
                    .inner_margin(egui::Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("TMK")
                            .font(bench::display(25.))
                            .color(bench::LIME),
                    );
                    ui.label(
                        RichText::new("DEVICE WORKBENCH")
                            .font(bench::mono_bold(10.))
                            .color(bench::DIM),
                    );
                    ui.add_space(12.);
                    ui.label(
                        RichText::new("SYNTHETIC DEMO")
                            .font(bench::mono_bold(10.))
                            .color(bench::CYAN),
                    );
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(bench::CASE)
                    .inner_margin(egui::Margin::symmetric(18, 14)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("browser-workbench-scroll")
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(1240.));
                        if let Some(live) = &self.live {
                            live.draw(ui);
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("PortaJohn · 42 keys")
                                        .font(bench::display(21.))
                                        .color(bench::INK),
                                );
                                ui.label(
                                    RichText::new(
                                        "Choose a layer or find a key across all 12 layers.",
                                    )
                                    .font(FontId::proportional(12.))
                                    .color(bench::DIM),
                                );
                            });
                        });
                        ui.add_space(12.);

                        let variant_index = self.layout.default_variant;
                        let variant = &self.layout.variants[variant_index];
                        self.search
                            .ensure_index(variant_index, variant, &self.keymap);
                        let compact = ui.available_width() < 720.;
                        if let Some(hit) = search_view(
                            ui,
                            &mut self.search,
                            compact,
                            variant,
                            Some(DEMO_PRODUCT),
                            false,
                        ) {
                            self.layer = hit.layer;
                            self.selected = Some((hit.row, hit.col));
                        }
                        ui.add_space(10.);

                        egui::Frame::new()
                            .fill(bench::PLATE)
                            .stroke(egui::Stroke::new(1.0_f32, bench::ETCH_SOFT))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .corner_radius(6)
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    bench::etch(ui, "LAYERS");
                                    for layer in 0..self.keymap.layers {
                                        let label = format!(
                                            "L{layer} {}",
                                            layer_title(&self.keymap, layer)
                                        );
                                        let button = egui::Button::new(
                                            RichText::new(label).font(bench::mono(11.)),
                                        )
                                        .selected(self.layer == layer)
                                        .min_size(egui::vec2(0., if compact { 28. } else { 22. }));
                                        if ui.add(button).clicked() {
                                            self.layer = layer;
                                            self.selected = None;
                                        }
                                    }
                                });
                            });
                        ui.add_space(8.);

                        let variant = &self.layout.variants[variant_index];
                        let matches = self
                            .search
                            .hits
                            .iter()
                            .filter(|hit| hit.layer == self.layer)
                            .map(|hit| (hit.row, hit.col))
                            .collect::<Vec<_>>();
                        let board_width = ui.available_width().min(872.);
                        let picked = ui
                            .vertical_centered(|ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(board_width, 0.),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        render_keyboard(
                                            ui,
                                            variant,
                                            Some(&self.keymap),
                                            self.layer,
                                            self.selected,
                                            &matches,
                                            false,
                                            Some(DEMO_PRODUCT),
                                            &[],
                                        )
                                    },
                                )
                                .inner
                            })
                            .inner;
                        if let Some(key) = picked {
                            self.selected = Some(key);
                        }
                        ui.add_space(6.);
                        if let Some((row, col)) = self.selected {
                            egui::Frame::new()
                                .fill(bench::PLATE)
                                .stroke(egui::Stroke::new(1.0_f32, bench::ETCH_SOFT))
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .corner_radius(5)
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new("SELECTED")
                                                .font(bench::mono_bold(9.))
                                                .color(bench::FAINT),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{} · L{} {} · R{row} C{col}",
                                                portable::face_at(
                                                    &self.keymap,
                                                    self.layer,
                                                    row,
                                                    col
                                                ),
                                                self.layer,
                                                layer_title(&self.keymap, self.layer)
                                            ))
                                            .font(bench::mono_bold(11.))
                                            .color(bench::LIME),
                                        );
                                    });
                                });
                        }
                    });
            });
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let canvas = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("tmk-canvas"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        .ok_or_else(|| JsValue::from_str("TMK canvas not found"))?;
    let runner = eframe::WebRunner::new();
    wasm_bindgen_futures::spawn_local(async move {
        let result = runner
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| Ok(Box::new(BrowserWorkbench::new(cc)))),
            )
            .await;
        if let Err(error) = &result {
            web_sys::console::error_1(error);
        }
        if let Some(boot) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("boot"))
        {
            if result.is_ok() {
                let _ = boot.set_attribute("hidden", "");
            } else {
                boot.set_text_content(Some("TMK needs a browser with WebGL enabled."));
            }
        }
    });
    Ok(())
}

fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("Build this entry point for wasm32-unknown-unknown with web/build.sh.");
}
