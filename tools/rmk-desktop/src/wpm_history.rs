//! Local time-weighted WPM summaries. Input is owner telemetry only.
use crate::bench;
use eframe::egui::{self, Align2, Pos2, Rect, RichText, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const STEP_MS: u64 = 5_000;
const DAY: u64 = 86_400;
const WEEK: u64 = 7 * DAY;
const RANGES: [(&str, u64); 4] = [("5 min", 300), ("Hour", 3600), ("Day", DAY), ("Week", WEEK)];

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
struct Sample {
    typing_ms: u64,
    idle_ms: u64,
    wpm_ms: u64,
}

impl Sample {
    fn duration(self) -> u64 {
        self.typing_ms + self.idle_ms
    }

    fn add(&mut self, other: Self) {
        self.typing_ms += other.typing_ms;
        self.idle_ms += other.idle_ms;
        self.wpm_ms += other.wpm_ms;
    }

    fn average(self, idle: bool) -> Option<f32> {
        let time = if idle {
            self.duration()
        } else {
            self.typing_ms
        };
        (time > 0).then(|| self.wpm_ms as f32 / time as f32)
    }
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

enum Task {
    Load {
        directory: PathBuf,
        serial: String,
        now: u64,
    },
    Append {
        directory: PathBuf,
        start: u64,
        sample: Sample,
    },
}

type Loaded = (String, Result<BTreeMap<u64, Sample>, std::io::Error>);

struct Storage {
    root: PathBuf,
    requests: SyncSender<Task>,
    results: Receiver<Loaded>,
}

impl Storage {
    fn new() -> Option<Self> {
        let mut root = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .map(|home| home.join(".local/state"))
            })?;
        root.push("tmk-workbench/wpm-v1");
        let (requests, queue) = mpsc::sync_channel(16);
        let (done, results) = mpsc::channel();
        std::thread::spawn(move || {
            for task in queue {
                match task {
                    Task::Load {
                        directory,
                        serial,
                        now,
                    } => {
                        let _ = done.send((serial, load(&directory, now)));
                    }
                    Task::Append {
                        directory,
                        start,
                        sample,
                    } => {
                        if let Err(error) = append(&directory, start, sample) {
                            let _ = done.send((
                                directory
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                                Err(error),
                            ));
                        }
                    }
                }
            }
        });
        Some(Self {
            root,
            requests,
            results,
        })
    }
}

fn load(directory: &Path, now: u64) -> std::io::Result<BTreeMap<u64, Sample>> {
    let mut samples = BTreeMap::new();
    let files = match fs::read_dir(directory) {
        Ok(files) => files,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(samples),
        Err(error) => return Err(error),
    };
    let start = now.saturating_sub(WEEK * 1000);
    for file in files {
        let file = file?;
        let path = file.path();
        let day = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.parse::<u64>().ok());
        let Some(day) = day.filter(|_| path.extension().is_some_and(|ext| ext == "jsonl")) else {
            continue;
        };
        if !file.file_type()?.is_file() {
            continue;
        }
        if day < start / (DAY * 1000) {
            let _ = fs::remove_file(path);
            continue;
        }
        if day > now / (DAY * 1000) {
            continue;
        }
        for line in BufReader::new(File::open(path)?.take(4_000_000)).lines() {
            let Ok((time, sample)) = serde_json::from_str::<(u64, Sample)>(&line?) else {
                continue;
            };
            if time >= start
                && time <= now
                && time % STEP_MS == 0
                && sample.typing_ms <= STEP_MS
                && sample.idle_ms <= STEP_MS
                && sample.duration() <= STEP_MS
                && sample.wpm_ms <= sample.typing_ms * u64::from(u16::MAX)
            {
                merge(&mut samples, time, sample);
            }
        }
    }
    Ok(samples)
}

fn merge(samples: &mut BTreeMap<u64, Sample>, start: u64, sample: Sample) {
    let current = samples.entry(start).or_default();
    // Two open Workbench windows may independently observe the same board.
    // Keep the better-covered aggregate for that slot rather than double-count.
    if sample.duration() > current.duration() {
        *current = sample;
    }
}

fn append(directory: &Path, start: u64, sample: Sample) -> std::io::Result<()> {
    fs::create_dir_all(directory)?;
    let path = directory.join(format!("{}.jsonl", start / (DAY * 1000)));
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut line = serde_json::to_vec(&(start, sample))?;
    line.push(b'\n');
    options.open(path)?.write_all(&line)
}

#[derive(Default)]
pub(crate) struct History {
    id: Option<String>,
    disk_id: Option<String>,
    storage: Option<Storage>,
    storage_checked: bool,
    storage_error: bool,
    samples: BTreeMap<u64, Sample>,
    current: Option<(u64, Sample)>,
    previous: Option<(Instant, u64, u16)>,
    preset: usize,
    range: Option<(u64, u64)>,
    drag_start: Option<f32>,
    include_idle: bool,
    cached: Option<CachedPlot>,
}

struct CachedPlot {
    range: (u64, u64),
    total: Sample,
    bins: Vec<Sample>,
    step: u64,
}

impl History {
    pub(crate) fn reset_observation(&mut self) {
        self.finish();
        self.previous = None;
    }

    /// Caller supplies a stable ID only for an identity verified by the
    /// owner. Legacy sessions are kept in memory and never combined by name.
    pub(crate) fn observe(
        &mut self,
        id: Option<&str>,
        serial: Option<&str>,
        wpm: Option<u16>,
        now: Instant,
    ) {
        let wall = unix_ms();
        if id.is_none() && self.id.is_some() {
            self.reset_observation();
            self.id = None;
            self.disk_id = None;
            self.samples.clear();
            self.cached = None;
            self.range = None;
            self.storage_error = false;
        }
        if let Some(id) = id
            && Some(id) != self.id.as_deref()
        {
            self.reset_observation();
            self.id = Some(id.to_owned());
            self.samples.clear();
            self.cached = None;
            self.range = None;
            self.storage_error = false;
            self.disk_id = serial.map(|serial| {
                serial
                    .bytes()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            });
            if let Some(serial) = self.disk_id.clone() {
                if !self.storage_checked {
                    self.storage = Storage::new();
                    self.storage_checked = true;
                }
                if let Some(storage) = &self.storage {
                    let task = Task::Load {
                        directory: storage.root.join(&serial),
                        serial,
                        now: wall,
                    };
                    self.storage_error = storage.requests.try_send(task).is_err();
                }
            }
        }
        if let Some(storage) = &self.storage {
            for (key, result) in storage.results.try_iter() {
                if self.disk_id.as_deref() != Some(&key) {
                    continue;
                }
                match result {
                    Ok(samples) => {
                        for (start, sample) in samples {
                            merge(&mut self.samples, start, sample);
                        }
                        self.cached = None;
                    }
                    Err(_) => self.storage_error = true,
                }
            }
        }
        let Some(value) = wpm.filter(|_| id.is_some()) else {
            self.reset_observation();
            return;
        };
        let previous = self.previous.replace((now, wall, value));
        let Some((then, start, prior)) = previous else {
            return;
        };
        let elapsed = now.saturating_duration_since(then).as_millis() as u64;
        // Discard stalls, backwards clock changes and gaps in telemetry.
        if elapsed > 600 || wall < start || (wall - start).abs_diff(elapsed) > 150 {
            return;
        }
        let mut cursor = start;
        while cursor < wall {
            let bucket = cursor / STEP_MS * STEP_MS;
            let end = wall.min(bucket + STEP_MS);
            if self.current.is_some_and(|(time, _)| time != bucket) {
                self.finish();
            }
            let (_, sample) = self.current.get_or_insert((bucket, Sample::default()));
            let length = end - cursor;
            if prior == 0 {
                sample.idle_ms += length;
            } else {
                sample.typing_ms += length;
                sample.wpm_ms += length * u64::from(prior);
            }
            cursor = end;
        }
    }

    fn finish(&mut self) {
        let Some((start, sample)) = self.current.take() else {
            return;
        };
        merge(&mut self.samples, start, sample);
        let first = start.saturating_sub(WEEK * 1000);
        while self
            .samples
            .first_key_value()
            .is_some_and(|(time, _)| *time < first)
        {
            self.samples.pop_first();
        }
        self.cached = None;
        if let (Some(storage), Some(serial)) = (&self.storage, &self.disk_id) {
            let task = Task::Append {
                directory: storage.root.join(serial),
                start,
                sample,
            };
            if storage.requests.try_send(task).is_err() {
                self.storage_error = true;
            }
        }
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> Rect {
        bench::panel(egui::Margin::same(12)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("WPM over time").font(bench::display(17.)).color(bench::ink()));
                for (index, (label, _)) in RANGES.iter().enumerate() {
                    if ui.selectable_label(self.range.is_none() && self.preset == index, *label).clicked() {
                        self.preset = index;
                        self.range = None;
                    }
                }
                ui.checkbox(&mut self.include_idle, "Include idle")
                    .on_hover_text("Count reported idle and sleep as 0 WPM.");
            });
            let now = unix_ms();
            let end = now.div_ceil(STEP_MS) * STEP_MS;
            let range = self.range.unwrap_or((end.saturating_sub(RANGES[self.preset].1 * 1000), end));
            let total = self.plot(range).total;
            ui.horizontal_wrapped(|ui| {
                let average = total.average(self.include_idle).map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into());
                ui.label(RichText::new(format!("{average} WPM average")).font(bench::display(22.)).color(bench::accent()));
                bench::etch(ui, &format!("{} sampled", duration(total.duration() / 1000)));
                if self.range.is_some() && bench::ghost(ui, "Reset range", true) { self.range = None; }
            });
            self.chart(ui, range, now);
            let note = if self.storage_error {
                "Workbench could not read or save some local history."
            } else if self.disk_id.is_some() && self.storage.is_some() {
                "Samples are saved on this computer while Workbench is open. Offline and missing data leave gaps."
            } else {
                "This session only. Saved history needs a verified keyboard identity."
            };
            ui.label(RichText::new(note).font(bench::mono(10.)).color(bench::dim()));
        }).response.rect
    }

    fn plot(&mut self, range: (u64, u64)) -> &CachedPlot {
        if self.cached.as_ref().is_none_or(|plot| plot.range != range) {
            let span = range.1 - range.0;
            let step = span.div_ceil(140).div_ceil(STEP_MS).max(1) * STEP_MS;
            let mut plot = CachedPlot {
                range,
                total: Sample::default(),
                bins: vec![Sample::default(); span.div_ceil(step) as usize],
                step,
            };
            for (&time, &sample) in self.samples.range(range.0..range.1) {
                plot.bins[((time - range.0) / step) as usize].add(sample);
                plot.total.add(sample);
            }
            self.cached = Some(plot);
        }
        self.cached.as_ref().unwrap()
    }

    fn chart(&mut self, ui: &mut egui::Ui, range: (u64, u64), now: u64) {
        let idle = self.include_idle;
        let plot = self.plot(range);
        let (frame, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), 172.),
            egui::Sense::click_and_drag(),
        );
        let rect = Rect::from_min_max(
            frame.min + Vec2::new(34., 8.),
            frame.max - Vec2::new(8., 22.),
        );
        let painter = ui.painter();
        painter.rect_filled(rect, 4., bench::case());
        let high = (plot
            .bins
            .iter()
            .filter_map(|bin| bin.average(idle))
            .fold(0., f32::max)
            .max(20.)
            / 20.)
            .ceil()
            * 20.;
        for fraction in [0., 0.5, 1.] {
            let y = rect.bottom() - rect.height() * fraction;
            painter.hline(rect.x_range(), y, Stroke::new(1_f32, bench::etch_soft()));
            painter.text(
                Pos2::new(rect.left() - 5., y),
                Align2::RIGHT_CENTER,
                format!("{:.0}", high * fraction),
                bench::mono(9.),
                bench::dim(),
            );
        }
        let span = (range.1 - range.0) as f32;
        let mut previous = None;
        for (index, sample) in plot.bins.iter().enumerate() {
            let Some(value) = sample.average(idle) else {
                previous = None;
                continue;
            };
            let fraction = ((index as f32 + 0.5) * plot.step as f32 / span).min(1.);
            let point = Pos2::new(
                rect.left() + fraction * rect.width(),
                rect.bottom() - value / high * rect.height(),
            );
            if let Some(last) = previous {
                painter.line_segment([last, point], Stroke::new(1.6_f32, bench::accent()));
            }
            painter.circle_filled(point, 2., bench::accent());
            previous = Some(point);
        }
        for (fraction, align) in [
            (0., Align2::LEFT_TOP),
            (0.5, Align2::CENTER_TOP),
            (1., Align2::RIGHT_TOP),
        ] {
            let time = range.0 + (span * fraction) as u64;
            let label = if now.saturating_sub(time) < 5000 {
                "Now".into()
            } else {
                format!("{} ago", axis_duration(now.saturating_sub(time) / 1000))
            };
            painter.text(
                Pos2::new(rect.left() + rect.width() * fraction, rect.bottom() + 5.),
                align,
                label,
                bench::mono(9.),
                bench::dim(),
            );
        }
        if plot.total.average(idle).is_none() {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                if plot.total.duration() > 0 {
                    "No typing in this range"
                } else {
                    "No WPM samples in this range"
                },
                bench::mono(12.),
                bench::dim(),
            );
        }

        if let Some(pointer) = response.hover_pos().filter(|pos| rect.contains(*pos)) {
            let offset = ((pointer.x - rect.left()) / rect.width() * span) as u64;
            let bin = (offset / plot.step) as usize;
            if let Some(value) = plot.bins.get(bin).and_then(|sample| sample.average(idle)) {
                painter.vline(pointer.x, rect.y_range(), Stroke::new(1_f32, bench::etch_color()));
                response.clone().on_hover_text(format!(
                    "{value:.0} WPM · {} ago",
                    duration(now.saturating_sub(range.0 + offset) / 1000)
                ));
            }
        }
        if response.drag_started()
            && let Some(origin) = ui.input(|input| input.pointer.press_origin())
        {
            self.drag_start = Some(origin.x.clamp(rect.left(), rect.right()));
        }
        if let Some(start) = self.drag_start {
            let end = response
                .interact_pointer_pos()
                .map_or(start, |p| p.x.clamp(rect.left(), rect.right()));
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(start.min(end), rect.top()),
                    Pos2::new(start.max(end), rect.bottom()),
                ),
                0.,
                bench::accent().gamma_multiply(0.18),
            );
            if response.drag_stopped() {
                self.drag_start = None;
                let time_at = |x: f32| range.0 + ((x - rect.left()) / rect.width() * span) as u64;
                let from = (time_at(start.min(end)) / STEP_MS * STEP_MS).max(range.0);
                let to = (time_at(start.max(end)).div_ceil(STEP_MS) * STEP_MS).min(range.1);
                if (start - end).abs() >= 6. && to.saturating_sub(from) >= STEP_MS {
                    self.range = Some((from, to));
                }
            }
        }
        ui.collapsing("Select time window", |ui| {
            ui.label("Drag across the chart or choose how far back to start and end.");
            let age = |time| end_age(now, time);
            let mut from = age(range.0).max(5);
            let mut to = age(range.1);
            let changed = ui
                .add(
                    egui::Slider::new(&mut from, (to + 5)..=WEEK)
                        .logarithmic(true)
                        .text("Start · seconds ago"),
                )
                .changed();
            let changed = ui
                .add(
                    egui::Slider::new(&mut to, 0..=from - 5)
                        .logarithmic(true)
                        .text("End · seconds ago"),
                )
                .changed()
                || changed;
            if changed {
                let anchor = now / STEP_MS * STEP_MS;
                self.range = Some((
                    anchor.saturating_sub(from * 1000) / STEP_MS * STEP_MS,
                    (anchor.saturating_sub(to * 1000) / STEP_MS * STEP_MS)
                        .max(anchor.saturating_sub(from * 1000) / STEP_MS * STEP_MS + STEP_MS),
                ));
            }
        });
    }
}

fn end_age(now: u64, time: u64) -> u64 {
    (now.saturating_sub(time) / 1000).min(WEEK - 5)
}

fn axis_duration(seconds: u64) -> String {
    // Round near the start of a preset so its label stays stable as the newest
    // five-second interval moves. Custom windows keep second precision under a minute.
    if seconds < 60 {
        return duration(seconds);
    }
    let unit = if seconds >= DAY - 30 {
        DAY
    } else if seconds >= 3600 - 30 {
        3600
    } else {
        60
    };
    duration(((seconds + unit / 2) / unit) * unit)
}

fn duration(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m", seconds / 60),
        3600..=86399 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / DAY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_only_observed_typing_and_optionally_counts_idle() {
        let mut sample = Sample {
            typing_ms: 1_000,
            idle_ms: 1_000,
            wpm_ms: 60_000,
        };
        sample.add(Sample {
            typing_ms: 2_000,
            idle_ms: 1_000,
            wpm_ms: 60_000,
        });
        assert_eq!(sample.average(false), Some(40.));
        assert_eq!(sample.average(true), Some(24.));
        assert_eq!(Sample::default().average(true), None);
    }

    #[test]
    fn overlapping_windows_do_not_double_count_a_bucket() {
        let mut samples = BTreeMap::new();
        merge(
            &mut samples,
            10_000,
            Sample {
                typing_ms: 1_000,
                idle_ms: 0,
                wpm_ms: 60_000,
            },
        );
        merge(
            &mut samples,
            10_000,
            Sample {
                typing_ms: 2_000,
                idle_ms: 0,
                wpm_ms: 120_000,
            },
        );
        assert_eq!(samples[&10_000].duration(), 2_000);
    }
}
