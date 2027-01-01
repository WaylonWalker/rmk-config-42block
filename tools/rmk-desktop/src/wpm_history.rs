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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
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

/// One plotted aggregate and its real wall-time span. The persisted Samples
/// remain five-second observed-duration aggregates, not reconstructed events.
#[derive(Clone, Copy, Debug)]
struct PlotPoint {
    axis_start: u64,
    axis_end: u64,
    wall_start: u64,
    wall_end: u64,
    sample: Sample,
    break_before: bool,
}

struct CachedPlot {
    range: (u64, u64),
    include_idle: bool,
    total: Sample,
    axis_ms: u64,
    points: Vec<PlotPoint>,
    /// Zero-width discontinuity markers on compressed typing time.
    gaps: Vec<u64>,
}

impl CachedPlot {
    fn build(samples: &BTreeMap<u64, Sample>, range: (u64, u64), include_idle: bool) -> Self {
        let span = range.1.saturating_sub(range.0);
        let mut plot = Self {
            range, include_idle, total: Sample::default(), axis_ms: 0,
            points: Vec::new(), gaps: Vec::new(),
        };
        if span == 0 { return plot; }
        // The selectable wall window remains the filter in both modes.
        // No proportional slicing of aggregate buckets: their internal
        // ordering is unknown. The UI always chooses aligned boundaries.
        let within = |time: u64| time >= range.0 && time.saturating_add(STEP_MS) <= range.1;
        for (&time, &sample) in samples.range(range.0..range.1) {
            if within(time) { plot.total.add(sample); }
        }
        plot.axis_ms = if include_idle { span } else { plot.total.typing_ms };
        let step = plot.axis_ms.div_ceil(140).max(STEP_MS);
        let mut active = 0_u64;
        let mut last_wall = range.0;
        let mut missing = false;
        for (&time, &sample) in samples.range(range.0..range.1) {
            if !within(time) { continue; }
            let end = time + STEP_MS;
            // A missing bucket or an incompletely observed bucket is not
            // known idle. We do not know where an internal gap occurred.
            missing |= time > last_wall || sample.duration() != STEP_MS;
            last_wall = end;
            let partial = sample.duration() != STEP_MS;
            if sample.average(include_idle).is_none() {
                // Fully observed zero-WPM buckets are removed only from the
                // active axis. They do not themselves break connectivity.
                continue;
            }
            let (axis_start, axis_end) = if include_idle {
                (time - range.0, end - range.0)
            } else {
                let start = active;
                active += sample.typing_ms;
                (start, active)
            };
            if missing && !include_idle && plot.gaps.last() != Some(&axis_start) {
                plot.gaps.push(axis_start);
            }
            // Downsample contiguous observed buckets only. Do not merge a
            // missing/partial region into the previous visible aggregate.
            let join = !missing && plot.points.last().is_some_and(|last|
                last.axis_start / step == axis_start / step);
            if join {
                let last = plot.points.last_mut().unwrap();
                last.axis_end = axis_end;
                last.wall_end = end;
                last.sample.add(sample);
            } else {
                plot.points.push(PlotPoint {
                    axis_start, axis_end, wall_start: time, wall_end: end,
                    sample, break_before: missing,
                });
            }
            // A partially observed bucket stands on its own, on both sides.
            missing = partial;
        }
        if !include_idle && plot.axis_ms > 0
            && (missing || last_wall < range.1)
            && plot.gaps.last() != Some(&plot.axis_ms)
        {
            plot.gaps.push(plot.axis_ms);
        }
        plot
    }

    fn point_at(&self, offset: u64) -> Option<&PlotPoint> {
        let index = self.points.partition_point(|point| point.axis_end < offset);
        self.points.get(index).filter(|p| p.axis_start <= offset && p.axis_end >= offset)
    }

    fn wall_selection(&self, from: u64, to: u64) -> Option<(u64, u64)> {
        if self.include_idle {
            let first = (self.range.0 + from) / STEP_MS * STEP_MS;
            let last = (self.range.0 + to).div_ceil(STEP_MS) * STEP_MS;
            return Some((first.max(self.range.0), last.min(self.range.1)));
        }
        // A compressed-axis selection represents the actual wall span of
        // the plotted samples (including known idle or unknown time between).
        let first = self.points.partition_point(|p| p.axis_end <= from);
        let last = self.points.partition_point(|p| p.axis_start < to);
        if first >= last { return None; }
        Some((self.points[first].wall_start, self.points[last - 1].wall_end))
    }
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
                    .on_hover_text("Wall clock includes reported idle and sleep as 0 WPM. Off shows cumulative observed typing time; missing observations stay discontinuous.");
            });
            let now = unix_ms();
            let end = now.div_ceil(STEP_MS) * STEP_MS;
            let range = self.range.unwrap_or((end.saturating_sub(RANGES[self.preset].1 * 1000), end));
            let idle = self.include_idle;
            let total = self.plot(range, idle).total;
            ui.horizontal_wrapped(|ui| {
                let average = total.average(self.include_idle).map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into());
                ui.label(RichText::new(format!("{average} WPM average")).font(bench::display(22.)).color(bench::accent()));
                let sampled = if idle { total.duration() } else { total.typing_ms };
                bench::etch(ui, &format!("{} {} sampled", sample_duration(sampled), if idle { "observed" } else { "typing" }));
                if self.range.is_some() && bench::ghost(ui, "Reset range", true) { self.range = None; }
            });
            ui.label(RichText::new(if idle {
                "Wall clock · reported idle = 0 WPM · missing data = gaps"
            } else {
                "Typing time · observed idle removed · breaks = missing samples"
            }).font(bench::mono(11.)).color(bench::dim()));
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

    fn plot(&mut self, range: (u64, u64), idle: bool) -> &CachedPlot {
        if self.cached.as_ref().is_none_or(|p| p.range != range || p.include_idle != idle) {
            self.cached = Some(CachedPlot::build(&self.samples, range, idle));
        }
        self.cached.as_ref().unwrap()
    }

    fn chart(&mut self, ui: &mut egui::Ui, range: (u64, u64), now: u64) {
        let idle = self.include_idle;
        let mut drag_start = self.drag_start;
        let plot = self.plot(range, idle);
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
        let high = (plot.points.iter().filter_map(|p| p.sample.average(idle))
            .fold(0., f32::max).max(20.) / 20.).ceil() * 20.;
        for fraction in [0., 0.5, 1.] {
            let y = rect.bottom() - rect.height() * fraction;
            painter.hline(rect.x_range(), y, Stroke::new(1_f32, bench::etch_soft()));
            painter.text(
                Pos2::new(rect.left() - 5., y), Align2::RIGHT_CENTER,
                format!("{:.0}", high * fraction), bench::mono(9.), bench::dim(),
            );
        }
        let span = plot.axis_ms.max(1) as f64;
        let x = |offset: u64| rect.left() + (offset as f64 / span).clamp(0., 1.) as f32 * rect.width();
        let position = |point: &PlotPoint| Pos2::new(
            x(point.axis_start + (point.axis_end - point.axis_start) / 2),
            rect.bottom() - point.sample.average(idle).unwrap_or(0.) / high * rect.height(),
        );
        // Sparse gaps can make a week of data contain many independent
        // aggregates. Bound painting by pixel columns without inventing
        // lines between disjoint points that happen to share a column.
        let mut index = 0;
        let mut previous = None;
        while index < plot.points.len() {
            let first = &plot.points[index];
            let point = position(first);
            let column = point.x.round() as i32;
            let mut next = index + 1;
            while next < plot.points.len() && position(&plot.points[next]).x.round() as i32 == column {
                next += 1;
            }
            if next == index + 1 {
                if !first.break_before {
                    if let Some(last) = previous {
                        painter.line_segment([last, point], Stroke::new(1.6_f32, bench::accent()));
                    }
                }
                painter.circle_filled(point, 2., bench::accent());
                previous = Some(point);
            } else {
                let mut low = point;
                let mut high_point = point;
                for aggregate in &plot.points[index + 1..next] {
                    let p = position(aggregate);
                    if p.y < high_point.y { high_point = p; }
                    if p.y > low.y { low = p; }
                }
                painter.circle_filled(low, 2., bench::accent());
                if high_point.y != low.y { painter.circle_filled(high_point, 2., bench::accent()); }
                previous = None;
            }
            index = next;
        }
        // Unknown time has no fabricated width on the typing axis. The
        // broken line and compact slash marker distinguish it from known idle.
        let mut last_marker = None;
        for &gap in &plot.gaps {
            let px = x(gap);
            let column = px.round() as i32;
            if last_marker == Some(column) { continue; }
            last_marker = Some(column);
            let stroke = Stroke::new(1.5_f32, bench::cyan());
            for shift in [-2., 2.] {
                painter.line_segment([
                    Pos2::new((px + shift - 2.).clamp(rect.left(), rect.right()), rect.top() + 9.),
                    Pos2::new((px + shift + 2.).clamp(rect.left(), rect.right()), rect.top() + 2.),
                ], stroke);
            }
        }
        for (fraction, align) in [
            (0., Align2::LEFT_TOP), (0.5, Align2::CENTER_TOP), (1., Align2::RIGHT_TOP),
        ] {
            if !idle && plot.axis_ms == 0 && fraction > 0. { continue; }
            let offset = (plot.axis_ms as f64 * fraction as f64) as u64;
            let label = if idle {
                let time = range.0 + offset;
                if now.saturating_sub(time) < 5000 { "Now".into() }
                else { format!("{} ago", axis_duration(now.saturating_sub(time) / 1000)) }
            } else {
                sample_duration(offset)
            };
            painter.text(
                Pos2::new(rect.left() + rect.width() * fraction, rect.bottom() + 5.),
                align, label, bench::mono(9.), bench::dim(),
            );
        }
        if plot.total.average(idle).is_none() {
            painter.text(
                rect.center(), Align2::CENTER_CENTER,
                if plot.total.duration() > 0 { "No typing in this range" }
                else { "No WPM samples in this range" },
                bench::mono(12.), bench::dim(),
            );
        }

        let axis_at = |px: f32| (((px - rect.left()) / rect.width().max(1.)).clamp(0., 1.) as f64 * plot.axis_ms as f64) as u64;
        if let Some(pointer) = response.hover_pos().filter(|pos| rect.contains(*pos)) {
            let offset = axis_at(pointer.x);
            if let Some(point) = plot.point_at(offset) {
                let value = point.sample.average(idle).unwrap_or(0.);
                painter.vline(pointer.x, rect.y_range(), Stroke::new(1_f32, bench::etch_color()));
                response.clone().on_hover_text(format!(
                    "{value:.0} WPM · {}–{} UTC\n{} typing sampled · {} observed in plotted aggregate\nWall span; only reported samples contribute.",
                    wall_stamp(point.wall_start), wall_stamp(point.wall_end),
                    sample_duration(point.sample.typing_ms), sample_duration(point.sample.duration())
                ));
            }
        }
        if response.drag_started()
            && plot.axis_ms > 0
            && let Some(origin) = ui.input(|input| input.pointer.press_origin())
        {
            drag_start = Some(origin.x.clamp(rect.left(), rect.right()));
        }
        let mut selected = None;
        if let Some(start) = drag_start {
            let end = response.interact_pointer_pos().map_or(start, |p| p.x.clamp(rect.left(), rect.right()));
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(start.min(end), rect.top()),
                    Pos2::new(start.max(end), rect.bottom()),
                ), 0., bench::accent().gamma_multiply(0.18),
            );
            if response.drag_stopped() {
                drag_start = None;
                if (start - end).abs() >= 6. {
                    selected = plot.wall_selection(axis_at(start.min(end)), axis_at(start.max(end)))
                        .filter(|(from, to)| to.saturating_sub(*from) >= STEP_MS);
                }
            }
        }
        self.drag_start = drag_start;
        if let Some(range) = selected { self.range = Some(range); }

        ui.collapsing("Select wall-time window", |ui| {
            ui.label("Drag across plotted samples to select their wall-time span, or choose how far back to start and end.");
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

fn sample_duration(ms: u64) -> String {
    if ms == 0 { return "0s".into(); }
    if ms < 100 { return "<0.1s".into(); }
    if ms < 1000 { return format!("{:.1}s", ms as f64 / 1000.); }
    let seconds = ms / 1000;
    match seconds {
        0..=59 => format!("{seconds}s"),
        60..=3599 => format!("{}m {:02}s", seconds / 60, seconds % 60),
        3600..=86399 => format!("{}h {:02}m", seconds / 3600, seconds / 60 % 60),
        _ => format!("{}d {:02}h", seconds / DAY, seconds / 3600 % 24),
    }
}

// Gregorian civil date from days since Unix epoch. UTC avoids depending on
// the host timezone or storing any additional event/timestamp information.
fn wall_stamp(ms: u64) -> String {
    let seconds = ms / 1000;
    let days = (seconds / DAY) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 { year += 1; }
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", seconds / 3600 % 24, seconds / 60 % 60, seconds % 60)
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
    fn observed(typing_ms: u64, idle_ms: u64, wpm: u16) -> Sample {
        Sample { typing_ms, idle_ms, wpm_ms: typing_ms * u64::from(wpm) }
    }

    #[test]
    fn active_time_removes_known_idle_without_losing_wall_filter() {
        let mut samples = BTreeMap::new();
        for index in 0..60 {
            let sample = if index == 2 { observed(5000, 0, 20) }
                else if index == 50 { observed(5000, 0, 40) }
                else { observed(0, 5000, 0) };
            samples.insert(index * STEP_MS, sample);
        }
        let active = CachedPlot::build(&samples, (0, 300_000), false);
        assert_eq!(active.range, (0, 300_000));
        assert_eq!(active.axis_ms, 10_000);
        assert_eq!(active.total.typing_ms, 10_000);
        assert_eq!(active.total.duration(), 300_000);
        assert_eq!(active.total.average(false), Some(30.));
        assert_eq!(active.points.len(), 2);
        assert_eq!((active.points[0].axis_start, active.points[0].axis_end), (0, 5000));
        assert_eq!((active.points[1].axis_start, active.points[1].axis_end), (5000, 10_000));
        assert_eq!(active.points[0].wall_start, 10_000);
        assert_eq!(active.points[1].wall_start, 250_000);
        assert!(!active.points[1].break_before);
        assert!(active.gaps.is_empty());
        assert_eq!(active.wall_selection(1000, 9000), Some((10_000, 255_000)));
        assert_eq!(active.point_at(7500).unwrap().wall_start, 250_000);
        let wall = CachedPlot::build(&samples, (0, 300_000), true);
        assert_eq!(wall.axis_ms, 300_000);
        assert_eq!(wall.total.average(true), Some(1.));
        assert_eq!(wall.point_at(25_000).unwrap().sample.average(true), Some(0.));
        assert_eq!(wall.points[50].axis_start, 250_000);
    }

    #[test]
    fn missing_and_partial_buckets_break_both_axes_not_idle() {
        let samples = BTreeMap::from([
            (0, observed(5000, 0, 20)),
            // 5s bucket missing, not known zero.
            (10_000, observed(5000, 0, 40)),
            (15_000, observed(2000, 1000, 30)), // internal unknown placement
            (20_000, observed(5000, 0, 50)),
            (25_000, observed(0, 5000, 0)),
        ]);
        let active = CachedPlot::build(&samples, (0, 30_000), false);
        assert_eq!(active.axis_ms, 17_000);
        assert_eq!(active.total.duration(), 23_000);
        assert_eq!(active.points.len(), 4);
        assert_eq!(active.gaps, vec![5000, 10_000, 12_000]);
        assert_eq!(active.points.iter().map(|p| p.break_before).collect::<Vec<_>>(), vec![false, true, true, true]);
        assert_eq!(active.points[2].sample.duration(), 3000);
        assert_eq!(active.points[2].wall_start, 15_000);
        assert_eq!(active.point_at(13_000).unwrap().wall_start, 20_000);
        let wall = CachedPlot::build(&samples, (0, 30_000), true);
        assert!(wall.point_at(7500).is_none());
        assert!(wall.points[1].break_before && wall.points[2].break_before && wall.points[3].break_before);
        assert_eq!(wall.point_at(27_500).unwrap().sample.average(true), Some(0.));
        assert_eq!(wall.wall_selection(7000, 24_000), Some((5000, 25_000)));
    }

    #[test]
    fn zero_and_absent_samples_are_distinct_and_never_fabricated() {
        let only_idle = BTreeMap::from([(0, observed(0, 5000, 0)), (5000, observed(0, 5000, 0))]);
        let active = CachedPlot::build(&only_idle, (0, 10_000), false);
        assert_eq!(active.axis_ms, 0);
        assert_eq!(active.total.duration(), 10_000);
        assert_eq!(active.total.average(false), None);
        assert!(active.points.is_empty() && active.gaps.is_empty());
        assert_eq!(active.wall_selection(0, 1), None);
        let wall = CachedPlot::build(&only_idle, (0, 10_000), true);
        assert_eq!(wall.total.average(true), Some(0.));
        assert_eq!(wall.points.len(), 2);
        let absent = CachedPlot::build(&BTreeMap::new(), (0, 10_000), false);
        assert_eq!(absent.total.duration(), 0);
        assert!(absent.points.is_empty() && absent.gaps.is_empty());
        assert_eq!(absent.total.average(false), None);
    }

    #[test]
    fn single_partial_sample_has_real_wall_span_and_compact_breaks() {
        let samples = BTreeMap::from([(25_000, observed(1100, 0, 24))]);
        let p = CachedPlot::build(&samples, (0, 300_000), false);
        assert_eq!(p.axis_ms, 1100);
        assert_eq!(p.points.len(), 1);
        assert_eq!(p.gaps, vec![0, 1100]);
        assert_eq!(p.point_at(550).unwrap().wall_start, 25_000);
        assert_eq!(p.wall_selection(0, 1100), Some((25_000, 30_000)));
        assert_eq!(p.total.average(false), Some(24.));
    }

    #[test]
    fn long_week_window_preserves_time_order_and_no_bridge_across_offline_hours() {
        let begin = 2 * DAY * 1000;
        let end = begin + WEEK * 1000;
        let last = end - STEP_MS;
        let mut samples = BTreeMap::new();
        // Insert reverse order and outside selected window.
        samples.insert(last, observed(5000, 0, 60));
        samples.insert(begin - STEP_MS, observed(5000, 0, 99));
        samples.insert(begin, observed(5000, 0, 20));
        samples.insert(end, observed(5000, 0, 99));
        let p = CachedPlot::build(&samples, (begin, end), false);
        assert_eq!(p.total.average(false), Some(40.));
        assert_eq!(p.axis_ms, 10_000);
        assert_eq!(p.points[0].wall_start, begin);
        assert_eq!(p.points[1].wall_start, last);
        assert!(p.points[1].break_before);
        assert_eq!(p.gaps, vec![5000]);
        let day = CachedPlot::build(&samples, (end - DAY * 1000, end), false);
        assert_eq!(day.total.average(false), Some(60.));
        assert_eq!(day.axis_ms, 5000);
        let wall = CachedPlot::build(&samples, (begin, end), true);
        assert_eq!(wall.axis_ms, WEEK * 1000);
        assert!(wall.point_at(DAY * 1000).is_none());
        assert!(wall.points[1].break_before);
    }

    #[test]
    fn coarse_aggregates_never_combine_unknown_regions() {
        let begin = 0;
        let end = WEEK * 1000;
        let samples = BTreeMap::from([
            (0, observed(1000, 0, 20)),
            (5000, observed(1000, 0, 60)),
            (10_000, observed(5000, 0, 40)),
        ]);
        let wall = CachedPlot::build(&samples, (begin, end), true);
        // All three fit in one coarse display bin, but unknown time prevents
        // them being merged or connected.
        assert_eq!(wall.points.len(), 3);
        assert!(wall.points.iter().all(|p| p.break_before));
        assert_eq!(wall.points[0].sample.average(true), Some(20.));
        assert_eq!(wall.points[1].sample.average(true), Some(60.));
    }

    #[test]
    fn dense_day_is_downsampled_and_toggle_rebuilds_axis() {
        let end = DAY * 1000;
        let samples: BTreeMap<_, _> = (0..end / STEP_MS)
            .map(|i| (i * STEP_MS, observed(2000, 3000, 55))).collect();
        let mut h = History { samples, ..Default::default() };
        let active = h.plot((0, end), false);
        assert!(active.points.len() <= 145);
        assert_eq!(active.total.average(false), Some(55.));
        assert_eq!(active.axis_ms, end / STEP_MS * 2000);
        let wall = h.plot((0, end), true);
        assert!(wall.points.len() <= 145);
        assert_eq!(wall.axis_ms, end);
        assert_eq!(wall.total.average(true), Some(22.));
        assert!(wall.include_idle);
        assert!(!h.plot((0, end), false).include_idle);
    }

    #[test]
    fn timestamps_and_sample_labels_are_honest() {
        assert_eq!(wall_stamp(0), "1970-01-01 00:00:00");
        assert_eq!(wall_stamp(1_709_164_800_000), "2024-02-29 00:00:00");
        assert_eq!(sample_duration(0), "0s");
        assert_eq!(sample_duration(50), "<0.1s");
        assert_eq!(sample_duration(230), "0.2s");
        assert_eq!(sample_duration(32_000), "32s");
        assert_eq!(sample_duration(65_000), "1m 05s");
    }

}
