//! Presentation for native planner replies and the browser's explicit demo routes.
use crate::{
    bench,
    portable::{Keymap, RouteMark, face_at, layer_title},
};
use eframe::egui::{self, RichText, Vec2};
use serde_json::Value;

fn position(step: &Value) -> Option<(usize, usize)> {
    let key = step.get("key")?;
    Some((index(key.get("row")?)?, index(key.get("col")?)?))
}

fn index(value: &Value) -> Option<usize> {
    value.as_u64()?.try_into().ok()
}

pub fn route_marks(route: Option<&Value>) -> Vec<RouteMark> {
    let Some(steps) = route.and_then(|route| route["steps"].as_array()) else {
        return Vec::new();
    };
    let mut marks: Vec<RouteMark> = Vec::new();
    for step in steps {
        if step["gesture"] == "release" {
            continue;
        }
        let Some((row, col)) = position(step) else {
            continue;
        };
        let target = step["complete_target_before_setup_release"].as_bool() == Some(true);
        if let Some(mark) = marks
            .iter_mut()
            .find(|mark| (mark.row, mark.col) == (row, col))
        {
            if target {
                mark.target = true;
                mark.source_layer = index(&step["key"]["layer"]);
            }
        } else {
            marks.push(RouteMark {
                row,
                col,
                number: (marks.len() + 1).min(255) as u8,
                target,
                source_layer: index(&step["key"]["layer"]),
            });
        }
    }
    marks
}

pub fn route_picker(ui: &mut egui::Ui, count: usize, selected: &mut usize, touch: bool) {
    if count < 2 {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        bench::etch(ui, "ROUTE");
        for i in 0..count {
            let label = if i == 0 {
                "1 · First route".to_owned()
            } else {
                format!("{} · Alternate", i + 1)
            };
            if ui
                .add(
                    egui::Button::new(RichText::new(label).font(bench::mono(11.)))
                        .selected(*selected == i)
                        .min_size(Vec2::new(0., if touch { 44. } else { 26. })),
                )
                .clicked()
            {
                *selected = i;
            }
        }
    });
}

pub fn steps(ui: &mut egui::Ui, route: &Value, map: Option<&Keymap>, touch: bool) {
    let Some(steps) = route["steps"].as_array() else {
        return;
    };
    let marks = route_marks(Some(route));
    let draw = |ui: &mut egui::Ui| {
        for step in steps {
            let Some((row, col)) = position(step) else {
                continue;
            };
            let mark = marks.iter().find(|mark| (mark.row, mark.col) == (row, col));
            let source = index(&step["key"]["layer"]);
            let face = source
                .zip(map)
                .map(|(layer, map)| face_at(map, layer, row, col))
                .unwrap_or_else(|| "this key".into());
            let label = match step["gesture"].as_str().unwrap_or("") {
                "hold" => "Hold this key".into(),
                "hold_wait_for_layer" => "Hold until the layer opens".into(),
                "hold_wait_for_resolution" => format!("Hold {face}"),
                "tap_to_toggle" => "Tap to toggle".into(),
                "tap_to_toggle_only" => "Tap to switch layers".into(),
                "tap_to_arm_layer" => "Tap once".into(),
                "tap" | "press_release" if step["target_action"] == "macro_trigger" => {
                    "Tap to run macro".into()
                }
                "tap" | "press_release" => format!("Tap {face}"),
                "release" => "Release this key".into(),
                _ => "Gesture unavailable".into(),
            };
            let activation = index(&step["activates_layer"]).or_else(|| {
                if matches!(
                    step["gesture"].as_str(),
                    Some(
                        "hold"
                            | "hold_wait_for_layer"
                            | "tap_to_toggle"
                            | "tap_to_toggle_only"
                            | "tap_to_arm_layer"
                    )
                ) {
                    source
                        .zip(map)
                        .and_then(|(layer, map)| map.action(layer, row, col))
                        .and_then(crate::portable::layer_access_target)
                } else {
                    None
                }
            });
            let note = activation
                .map(|layer| format!("Opens {}", layer_name(map, layer)))
                .or_else(|| {
                    (step["gesture"] != "release")
                        .then(|| source.map(|layer| layer_name(map, layer)))
                        .flatten()
                });
            bench::panel(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                if touch {
                    ui.set_min_width(ui.available_width());
                }
                ui.horizontal(|ui| {
                    if let Some(mark) = mark {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::splat(22.), egui::Sense::hover());
                        bench::number_mark(
                            ui.painter(),
                            rect.center(),
                            10.,
                            mark.number,
                            mark.target,
                        );
                    }
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(label)
                                .font(bench::display(13.))
                                .color(bench::ink()),
                        );
                        if let Some(note) = note {
                            ui.label(RichText::new(note).font(bench::mono(10.)).color(bench::dim()));
                        }
                    });
                });
            });
        }
    };
    if touch {
        ui.vertical(draw);
    } else {
        egui::ScrollArea::horizontal()
            .id_salt("route-steps")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(draw);
            });
    }
}

fn layer_name(map: Option<&Keymap>, layer: usize) -> String {
    map.map(|map| layer_title(map, layer))
        .unwrap_or_else(|| format!("L{layer}"))
}

pub fn binding_details(ui: &mut egui::Ui, map: &Keymap, layer: usize, row: usize, col: usize) {
    ui.collapsing("Details", |ui| {
        ui.label(
            RichText::new(format!("Matrix row {row} · column {col}"))
                .font(bench::mono(11.))
                .color(bench::dim()),
        );
        if let Some(raw) = map.label(layer, row, col) {
            ui.label(RichText::new(raw).font(bench::mono(11.)).color(bench::ink()));
        }
    });
}
