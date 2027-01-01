//! In-window typing practice. Receives text from its focused editor only.
use crate::{
    bench,
    portable::{Keymap, Variant, render_keyboard},
};
use eframe::egui::{self, RichText, Vec2};
use serde_json::Value;

const PASSAGES: &[&str] = &[
    "map the keys and find a quiet rhythm then let your hands move lightly across the board",
    "small steps make a steady rhythm rest your hands and press each key with care",
    "keep your eyes on the next word and let the keys guide you through each line",
];

#[derive(Default)]
pub(crate) struct Practice {
    passage: usize,
    typed: String,
    start: Option<f64>,
    end: Option<f64>,
    last: Option<(char, f64)>,
    attempts: usize,
    correct_attempts: usize,
    focus: bool,
    paused_at: Option<f64>,
    selected: Option<(usize,usize,usize)>,
}

impl Practice {
    pub(crate) fn begin(&mut self) {
        *self = Self {
            focus: true,
            ..Self::default()
        };
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    fn reset(&mut self, next: bool) {
        let passage = (self.passage + usize::from(next)) % PASSAGES.len();
        *self = Self {
            passage,
            focus: true,
            ..Self::default()
        };
    }

    pub(crate) fn set_capture_paused(&mut self,paused:bool,now:f64){
        if paused{if self.paused_at.is_none(){self.paused_at=Some(now);self.last=None;}}
        else if let Some(at)=self.paused_at.take(){if self.end.is_none(){if let Some(start)=self.start.as_mut(){*start+=(now-at).max(0.);}}self.focus=true;}
    }

    fn passage(&self) -> &'static str {
        PASSAGES[self.passage]
    }

    fn record(&mut self, before: &str, now: f64) {
        if self.typed == before {
            return;
        }
        let shared = before
            .chars()
            .zip(self.typed.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let old_tail = before.chars().skip(shared).collect::<Vec<_>>();
        let new_tail = self.typed.chars().skip(shared).collect::<Vec<_>>();
        let shared_end = old_tail
            .iter()
            .rev()
            .zip(new_tail.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        for (offset, &ch) in new_tail[..new_tail.len() - shared_end].iter().enumerate() {
            let index = shared + offset;
            self.start.get_or_insert(now);
            self.attempts += 1;
            self.correct_attempts += usize::from(self.passage().chars().nth(index) == Some(ch));
            self.last = Some((ch, now));
        }
        if self.typed == self.passage() {
            self.end = Some(now);
        }
    }

    fn speed(&self, now: f64) -> u32 {
        let Some(start) = self.start else { return 0 };
        let elapsed = (self.end.unwrap_or(self.paused_at.unwrap_or(now)) - start).max(1.);
        let correct = self
            .typed
            .chars()
            .zip(self.passage().chars())
            .filter(|(typed, expected)| typed == expected)
            .count();
        (correct as f64 * 12. / elapsed).round() as u32
    }

    fn accuracy(&self) -> Option<u32> {
        (self.attempts != 0).then(|| (self.correct_attempts * 100 / self.attempts) as u32)
    }

    fn prompt(&self, ui: &mut egui::Ui) {
        use egui::text::LayoutJob;
        let mut job = LayoutJob::default();
        let mut typed = self.typed.chars();
        let cursor = self.typed.chars().count();
        for (index, ch) in self.passage().chars().enumerate() {
            let mut format = egui::TextFormat::simple(bench::mono_bold(23.), bench::dim());
            match typed.next() {
                Some(value) if value == ch => format.color = bench::accent(),
                Some(_) => {
                    format.color = bench::error();
                    format.underline = egui::Stroke::new(1_f32, bench::error());
                }
                None if index == cursor => {
                    format.color = bench::ink();
                    format.underline = egui::Stroke::new(2_f32, bench::accent());
                }
                None => {}
            }
            // Keep spaces as word breaks in the prompt and show an incorrect
            // or upcoming space without hiding it.
            let value = if ch == ' ' && format.underline.width > 0. {
                '·'
            } else {
                ch
            };
            job.append(value.encode_utf8(&mut [0; 4]), 0., format);
        }
        ui.add(egui::Label::new(job).wrap());
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        variant: &Variant,
        map: &Keymap,
        layer: usize,
        product: Option<&str>,
        paused: bool,
        edit_mode: bool,
    ) -> Option<(usize,usize,usize)> {
        let now = ui.input(|input| input.time);
        self.set_capture_paused(paused,now);
        let mut picked=None;
        let width = ui.available_width().min(1540.);
        ui.vertical_centered(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(width, ui.available_height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    egui::ScrollArea::vertical()
                        .id_salt("typing-practice")
                        .show(ui, |ui| {
                            bench::panel(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("Typing practice").font(bench::display(20.)),
                                    );
                                    bench::etch(ui, &format!("{} WPM", self.speed(now)));
                                    bench::etch(
                                        ui,
                                        &self.accuracy().map_or_else(
                                            || "Accuracy —".into(),
                                            |n| format!("{n}% accuracy"),
                                        ),
                                    );
                                    if paused {ui.label(RichText::new("Binding edit · practice paused").color(bench::accent()));}
                                    if self.end.is_some() {
                                        ui.label(RichText::new("Finished").color(bench::accent()));
                                    }
                                    if ui
                                        .add_enabled(!paused,
                                            egui::Button::new("Restart")
                                                .min_size(Vec2::new(0., 36.)),
                                        )
                                        .clicked()
                                    {
                                        self.reset(false);
                                    }
                                    if ui
                                        .add_enabled(!paused,
                                            egui::Button::new("New text")
                                                .min_size(Vec2::new(0., 36.)),
                                        )
                                        .clicked()
                                    {
                                        self.reset(true);
                                    }
                                });
                                self.prompt(ui);
                                let input_id = ui.id().with("practice-input");
                                if ui.memory(|memory| memory.has_focus(input_id)) {
                                    // Paste does not enter the practice score.
                                    ui.input_mut(|input| {
                                        input
                                            .events
                                            .retain(|event| !matches!(event, egui::Event::Paste(_)))
                                    });
                                }
                                let previous = self.typed.clone();
                                let limit = self.passage().chars().count();
                                let response = ui.add_enabled(
                                    self.end.is_none()&&!paused,
                                    egui::TextEdit::singleline(&mut self.typed)
                                        .id(input_id)
                                        .hint_text("Type here")
                                        .font(bench::mono(15.))
                                        .min_size(Vec2::new(0., 36.))
                                        .desired_width(ui.available_width())
                                        .char_limit(limit),
                                );
                                if !paused&&std::mem::take(&mut self.focus) {
                                    response.request_focus();
                                }
                                if !paused&&response.changed() {
                                    self.record(&previous, now);
                                }
                                ui.label(
                                    RichText::new(format!(
                                        "L{layer} · {} · Key lights match the text entered here.",
                                        crate::portable::layer_title(map, layer)
                                    ))
                                    .font(bench::mono(10.))
                                    .color(bench::dim()),
                                );
                            });
                            ui.add_space(6.);
                            let flash = self.last.filter(|(_, at)| now - at < 0.24);
                            let positions = flash
                                .map(|(ch, _)| positions(variant, map, layer, ch))
                                .unwrap_or_default();
                            let selected = self.selected.filter(|(l,_,_)|*l==layer).map(|(_,r,c)|(r,c)).or_else(||(positions.len()==1).then(||positions[0]));
                            if let Some((r,c)) = render_keyboard(
                                ui,
                                variant,
                                Some(map),
                                layer,
                                selected,
                                &positions,
                                true,
                                product,
                                &[],
                            ) {
                                self.selected=Some((layer,r,c));
                                if edit_mode{picked=Some((layer,r,c));}
                            }
                            if let Some((l,r,c))=self.selected.filter(|(l,_,_)|*l==layer){
                                ui.horizontal(|ui|{ui.label(format!("Selected: {}",crate::portable::face_at(map,l,r,c)));
                                    if ui.add_enabled(!paused,egui::Button::new("Edit this key")).clicked(){picked=Some((l,r,c));}
                                    if ui.add_enabled(!paused,egui::Button::new("Resume typing")).clicked(){self.selected=None;self.focus=true;}
                                });
                            }
                            if flash.is_some() || self.start.is_some() && self.end.is_none() {
                                ui.ctx()
                                    .request_repaint_after(std::time::Duration::from_millis(100));
                            }
                        });
                },
            );
        });
        picked
    }
}

/// Typed characters describe output, not a physical switch event. Mark
/// matching bindings on this layer only, including the tap side of TapHold.
fn positions(variant: &Variant, map: &Keymap, layer: usize, typed: char) -> Vec<(usize, usize)> {
    variant
        .keys
        .iter()
        .filter_map(|key| {
            let action = map.action(layer, key.row, key.col)?;
            let tap = action
                .get("Single")
                .or_else(|| action.get("Tap"))
                .or_else(|| {
                    action
                        .get("TapHold")
                        .and_then(Value::as_array)
                        .and_then(|actions| actions.first())
                })?;
            let hid = tap.get("Key")?.get("Hid")?.as_str()?;
            let matches = if typed == ' ' {
                hid == "Space"
            } else if typed.is_ascii_alphabetic() {
                hid.as_bytes().len() == 1
                    && hid
                        .chars()
                        .next()
                        .is_some_and(|ch| ch.eq_ignore_ascii_case(&typed))
            } else if typed.is_ascii_digit() {
                [hid, hid.strip_prefix("Kc").unwrap_or(hid)]
                    .iter()
                    .any(|value| value.len() == 1 && value.starts_with(typed))
            } else {
                false
            };
            matches.then_some((key.row, key.col))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_pause_does_not_count_time_attempts_or_change_text(){
        let mut s=Practice::default();s.typed="map".into();s.record("",10.);let speed=s.speed(15.);let attempts=s.attempts;
        s.set_capture_paused(true,15.);assert_eq!(s.speed(90.),speed);assert_eq!(s.typed,"map");assert_eq!(s.attempts,attempts);
        s.set_capture_paused(false,90.);assert_eq!(s.speed(90.),speed);assert!(s.focus);assert_eq!(s.accuracy(),Some(100));
    }
    #[test]
    fn corrections_can_finish_the_prompt_without_erasing_attempts() {
        let mut state = Practice::default();
        state.typed = "mx".into();
        state.record("", 10.);
        assert_eq!(state.accuracy(), Some(50));
        let old = state.typed.clone();
        state.typed = "m".into();
        state.record(&old, 11.);
        assert_eq!(state.accuracy(), Some(50));
        state.typed = state.passage().into();
        state.record("m", 30.);
        assert_eq!(state.end, Some(30.));
        assert!(state.speed(30.) > 0);
        assert_eq!(state.speed(30.), state.speed(100.));
        state.clear();
        assert!(state.typed.is_empty() && state.accuracy().is_none());
    }
}
