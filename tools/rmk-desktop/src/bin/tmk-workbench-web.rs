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
#[path = "../practice.rs"]
mod practice;
#[cfg(target_arch = "wasm32")]
#[path = "../training_view.rs"]
mod training_view;

#[cfg(target_arch = "wasm32")]
use eframe::egui::{self, RichText};
#[cfg(target_arch = "wasm32")]
use portable::{
    Keymap, Layout, SearchState, face_at, layer_chip, layer_title, render_keyboard, search_view,
};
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
    selected: Option<(usize, usize, usize)>,
    routes: Vec<serde_json::Value>,
    route: usize,
    zoom: f32,
    practice_open: bool,
    practice: practice::Practice,
    live: Option<web_live::LivePanel>,
    theme_preference: bench::theme::Preference,
    theme_applied: Option<bench::theme::Palette>,
    theme_query: String,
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
        search.ensure_index(layout.default_variant, variant, &keymap);
        search.refresh();
        Self {
            layout,
            keymap,
            search,
            layer: 0,
            selected: None,
            routes: Vec::new(),
            route: 0,
            zoom: 1.,
            practice_open: false,
            practice: practice::Practice::default(),
            live: web_live::LivePanel::mount(&cc.egui_ctx),
            theme_preference: web_sys::window().and_then(|w|w.local_storage().ok().flatten()).and_then(|s|s.get_item("tmk-workbench-theme-v1").ok().flatten()).and_then(|s|bench::theme::Preference::from_key(&s)).unwrap_or(bench::theme::Preference::FollowSystem),
            theme_applied: None,
            theme_query: String::new(),
        }
    }
    fn select(&mut self, layer: usize, row: usize, col: usize) {
        self.layer = layer;
        self.selected = Some((layer, row, col));
        self.search.previewing = false;
        self.route = 0;
        self.routes.clear();
        // The demo shows the known momentary paths encoded in its own fixture.
        // Browser telemetry never supplies geometry or a route.
        if layer != 1 || face_at(&self.keymap, layer, row, col) != "Enter" {
            return;
        }
        let variant = &self.layout.variants[self.layout.default_variant];
        let target = json!({"layer":layer,"row":row,"col":col});
        for (i, setup) in variant.keys.iter().take(2).enumerate() {
            let key = json!({"layer":0,"row":setup.row,"col":setup.col});
            self.routes.push(json!({"steps":[
                {"gesture":if i == 0 { "hold" } else { "hold_wait_for_layer" }, "activates_layer":1,"key":key},
                {"gesture":"press_release","key":target,"complete_target_before_setup_release":true},
                {"gesture":"release","key":key}
            ]}));
        }
    }

    fn selection_panel(&mut self, ui: &mut egui::Ui, touch: bool) {
        let Some((layer, row, col)) = self.selected else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(face_at(&self.keymap, layer, row, col))
                    .font(bench::display(18.))
                    .color(bench::accent()),
            );
            ui.label(
                RichText::new(format!("L{layer} {}", layer_title(&self.keymap, layer)))
                    .font(bench::mono(12.))
                    .color(bench::dim()),
            );
            if ui
                .add(
                    egui::Button::new("Close")
                        .min_size(egui::vec2(48., if touch { 44. } else { 26. })),
                )
                .clicked()
            {
                self.selected = None;
                self.routes.clear();
            }
        });
        if let Some(route) = self.routes.get(self.route) {
            training_view::route_picker(ui, self.routes.len(), &mut self.route, touch);
            let route = self.routes.get(self.route).unwrap_or(route);
            training_view::steps(ui, route, Some(&self.keymap), touch);
        }
        training_view::binding_details(ui, &self.keymap, layer, row, col);
    }
}

#[cfg(target_arch = "wasm32")]
impl eframe::App for BrowserWorkbench {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let system_dark=web_sys::window().and_then(|w|w.match_media("(prefers-color-scheme: dark)").ok().flatten()).map_or(true,|m|m.matches());
        let theme=bench::theme::resolve(self.theme_preference,system_dark,None);
        bench::set_palette(theme);
        if self.theme_applied!=Some(theme){let t=if theme.dark{egui::Theme::Dark}else{egui::Theme::Light};ctx.set_theme(t);ctx.set_visuals_of(t,bench::visuals());self.theme_applied=Some(theme);}
        if self.theme_preference==bench::theme::Preference::FollowSystem{ctx.request_repaint_after(std::time::Duration::from_secs(2));}
        let touch = ctx.screen_rect().width() < 700.;
        egui::TopBottomPanel::top("browser_identity")
            .frame(
                egui::Frame::new()
                    .fill(bench::plate_color())
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                let controls = if self.live.is_some() { 115. } else { 0. };
                let width = (ui.available_width() - controls).max(1.);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(width);
                        ui.horizontal_wrapped(|ui| {
                            bench::workbench_identity(ui, "PortaJohn");
                            ui.add_space(4.);
                            // Keep the original mobile header height: the compact theme picker
                            // replaces the demo badge, rather than wrapping Practice to a new row.
                            if !touch{bench::etch(ui, "SYNTHETIC DEMO");}
                            let previous=self.theme_preference;
                            let theme_label=if touch{"DEMO · Theme"}else{previous.label()};
                            egui::ComboBox::from_id_salt("browser-theme").width(if touch{92.}else{120.}).selected_text(theme_label).height(280.).show_ui(ui,|ui|{
                                ui.text_edit_singleline(&mut self.theme_query);
                                let q=self.theme_query.to_lowercase();
                                for p in bench::theme::Preference::all().filter(|p|p.label().to_lowercase().contains(&q)||p.key().contains(&q)){ui.selectable_value(&mut self.theme_preference,p,p.label());}
                            });
                            if previous!=self.theme_preference{if let Some(storage)=web_sys::window().and_then(|w|w.local_storage().ok().flatten()){let _=storage.set_item("tmk-workbench-theme-v1",self.theme_preference.key());}ctx.request_repaint();}
                            if ui
                                .add(
                                    egui::Button::new("Practice")
                                        .selected(self.practice_open)
                                        .min_size(egui::vec2(0., if touch { 44. } else { 26. })),
                                )
                                .clicked()
                            {
                                self.practice_open = !self.practice_open;
                                if self.practice_open {
                                    self.practice.begin();
                                } else {
                                    self.practice.clear();
                                }
                            }
                            if let Some(live) = &self.live {
                                live.draw(ui);
                            }
                        });
                    },
                );
            });

        if touch && !self.practice_open && self.selected.is_some() {
            let desired = if self.routes.is_empty() { 114. } else { 286. };
            let height = (ctx.screen_rect().height() * 0.46).min(desired);
            egui::TopBottomPanel::bottom("selected_key_sheet")
                .exact_height(height)
                .frame(bench::panel(egui::Margin::symmetric(12, 6)).corner_radius(
                    egui::CornerRadius {
                        nw: 12,
                        ne: 12,
                        sw: 0,
                        se: 0,
                    },
                ))
                .show(ctx, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let (handle, _) =
                            ui.allocate_exact_size(egui::vec2(28., 3.), egui::Sense::hover());
                        ui.painter().rect_filled(handle, 2., bench::etch_color());
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("mobile-selected-content")
                        .auto_shrink([false, false])
                        .max_height(ui.available_height())
                        .show(ui, |ui| self.selection_panel(ui, true));
                });
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(bench::case())
                    .inner_margin(egui::Margin::symmetric(if touch { 8 } else { 18 }, 8)),
            )
            .show(ctx, |ui| {
                if self.practice_open {
                    let variant = &self.layout.variants[self.layout.default_variant];
                    self.practice
                        .draw(ui, variant, &self.keymap, self.layer, Some(DEMO_PRODUCT), false, false);
                    return;
                }
                let width = ui.available_width().min(1540.);
                ui.vertical_centered(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(width);
                            if let Some(hit) = search_view(ui, &mut self.search, touch) {
                                self.select(hit.layer, hit.row, hit.col);
                            }
                            let preview = self
                                .search
                                .preview()
                                .map(|hit| (hit.layer, hit.row, hit.col));
                            let layer = preview.map(|(layer, _, _)| layer).unwrap_or(self.layer);
                            egui::ScrollArea::horizontal()
                                .id_salt("demo-layers")
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        for i in 0..self.keymap.layers {
                                            if layer_chip(
                                                ui,
                                                &layer_title(&self.keymap, i),
                                                layer == i,
                                                false,
                                                touch,
                                            ) {
                                                self.layer = i;
                                                self.selected = None;
                                                self.routes.clear();
                                                self.search.previewing = false;
                                            }
                                        }
                                    })
                                });
                            if let Some((layer, _, _)) = preview {
                                bench::etch(
                                    ui,
                                    &format!(
                                        "SEARCH PREVIEW · {}",
                                        layer_title(&self.keymap, layer)
                                    ),
                                );
                            }
                            if touch {
                                ui.horizontal(|ui| {
                                    bench::etch(ui, "BOARD ZOOM");
                                    if ui
                                        .add_enabled(
                                            self.zoom > 1.,
                                            egui::Button::new("−").min_size(egui::vec2(44., 44.)),
                                        )
                                        .clicked()
                                    {
                                        self.zoom = (self.zoom / 1.3).max(1.);
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(format!(
                                                "{}%",
                                                (self.zoom * 100.).round() as u32
                                            ))
                                            .min_size(egui::vec2(58., 44.)),
                                        )
                                        .on_hover_text("Reset board zoom")
                                        .clicked()
                                    {
                                        self.zoom = 1.;
                                    }
                                    if ui
                                        .add_enabled(
                                            self.zoom < 2.6,
                                            egui::Button::new("+").min_size(egui::vec2(44., 44.)),
                                        )
                                        .clicked()
                                    {
                                        self.zoom = (self.zoom * 1.3).min(2.6);
                                    }
                                });
                            }
                            if !touch && self.selected.is_some() {
                                bench::panel(egui::Margin::same(8))
                                    .show(ui, |ui| self.selection_panel(ui, false));
                            }
                            let selected = preview
                                .or(self.selected)
                                .filter(|(l, _, _)| *l == layer)
                                .map(|(_, row, col)| (row, col));
                            let marks = training_view::route_marks(if preview.is_none() {
                                self.routes.get(self.route)
                            } else {
                                None
                            });
                            let mut picked = None;
                            let stage = egui::ScrollArea::vertical()
                                .id_salt("browser-workbench-stage")
                                .show(ui, |ui| {
                                    let variant =
                                        &self.layout.variants[self.layout.default_variant];
                                    let draw = |ui: &mut egui::Ui| {
                                        render_keyboard(
                                            ui,
                                            variant,
                                            Some(&self.keymap),
                                            layer,
                                            selected,
                                            &[],
                                            true,
                                            Some(DEMO_PRODUCT),
                                            &marks,
                                        )
                                    };
                                    if touch && self.zoom > 1. {
                                        let full_width = ui.available_width() * self.zoom;
                                        egui::ScrollArea::horizontal()
                                            .id_salt("zoomed-board")
                                            .auto_shrink([false, true])
                                            .show(ui, |ui| {
                                                ui.set_width(full_width);
                                                picked = draw(ui);
                                            });
                                    } else {
                                        picked = draw(ui);
                                    }
                                });
                            if touch
                                && let Some(gesture) = ui.input(|input| input.multi_touch())
                                && stage.inner_rect.contains(gesture.center_pos)
                            {
                                self.zoom = (self.zoom * gesture.zoom_delta).clamp(1., 2.6);
                            }
                            if let Some((row, col)) = picked {
                                self.select(layer, row, col);
                            }
                        },
                    );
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
