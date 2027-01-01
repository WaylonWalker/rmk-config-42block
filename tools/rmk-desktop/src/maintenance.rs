use super::{AgentCapability, AgentSchema,UiWake,wake_after};
use eframe::egui::{self, FontId, RichText};
use serde_json::Value;
use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

const FIRMWARE_URL: &str = "https://ticklemykeys.com/firmware/";
const EXPECTED_RELEASE: &str = "tmk-firmware-2026.12.28.1";

#[derive(Clone, Debug)]
struct Model {
    id: String,
    product: String,
}

#[derive(Clone, Debug)]
struct Candidate {
    id: String,
    board: String,
    version: String,
    writable: bool,
}

#[derive(Clone, Debug)]
enum Task {
    Catalog,
    Model(String),
    Verify { model: String, file: String },
    Bootloaders,
    FirstFlash {
        model: String,
        file: String,
        candidate: String,
        snapshot: String,
    },
}

impl Task {
    fn operation(&self) -> &'static str {
        match self {
            Self::Catalog => "firmware.catalog",
            Self::Model(_) => "firmware.model",
            Self::Verify { .. } => "firmware.verify",
            Self::Bootloaders => "firmware.bootloaders",
            Self::FirstFlash { .. } => "firmware.first-flash-plan",
        }
    }
}

struct TaskResult {
    revision: u64,
    task: Task,
    result: Result<(Value, String), String>,
}

pub(super) struct PanelState {
    tx: Sender<TaskResult>,
    rx: Receiver<TaskResult>,
    wake:Option<UiWake>,
    busy: bool,
    review_revision: u64,
    models: Vec<Model>,
    release_tag: Option<String>,
    selected_model: Option<String>,
    model_detail: Option<Value>,
    file_path: String,
    verification: Option<Value>,
    discovery: Option<Value>,
    discovery_raw: Option<String>,
    candidates: Vec<Candidate>,
    selected_candidate: Option<String>,
    snapshot_path: String,
    saved_snapshot: Option<PathBuf>,
    plan: Option<Value>,
    message: Option<(String, bool)>,
}

impl Default for PanelState {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            wake:None,
            busy: false,
            review_revision: 0,
            models: Vec::new(),
            release_tag: None,
            selected_model: None,
            model_detail: None,
            file_path: String::new(),
            verification: None,
            discovery: None,
            discovery_raw: None,
            candidates: Vec::new(),
            selected_candidate: None,
            snapshot_path: String::new(),
            saved_snapshot: None,
            plan: None,
            message: None,
        }
    }
}

impl PanelState {
    pub(super) fn with_wake(wake:UiWake)->Self{Self{wake:Some(wake),..Self::default()}}
    pub(super) fn transfer_quiescent(&self)->bool{!self.busy}
    // An edit invalidates a displayed or in-flight review, even if the
    // user changes a field back before its asynchronous response arrives.
    fn review_inputs_changed(&mut self) {
        self.review_revision = self.review_revision.wrapping_add(1);
        self.plan = None;
        self.message = None;
    }

    fn current_first_flash(&self, task: &Task) -> bool {
        let Task::FirstFlash { model, file, candidate, snapshot } = task else {
            return true;
        };
        self.selected_model.as_deref() == Some(model.as_str())
            && self.file_path.trim() == file.as_str()
            && self.selected_candidate.as_deref() == Some(candidate.as_str())
            && self.candidates.iter().filter(|item| item.id.as_str() == candidate.as_str()).count() == 1
            && self.discovery_raw.is_some()
            && self.snapshot_path.trim() == snapshot.as_str()
            && self.saved_snapshot.as_deref() == Some(Path::new(snapshot))
    }

    pub(super) fn drain(&mut self) {
        while let Ok(result) = self.rx.try_recv() {
            self.busy = false;
            if result.revision != self.review_revision || !self.current_first_flash(&result.task) {
                // Do not present a previous review (or its error) as current.
                continue;
            }
            match result.result {
                Ok((value, raw)) => self.apply_result(result.task, value, raw),
                Err(error) => {
                    self.plan = None;
                    self.message = Some((error, true));
                }
            }
        }
    }

    fn apply_result(&mut self, task: Task, value: Value, raw: String) {
        if refused(&value) {
            self.plan = None;
            self.message = Some((
                format!("Native review refused · {} · no changes made", safe_code(&value)),
                true,
            ));
            return;
        }
        match task {
            Task::Catalog => match parse_catalog(&value) {
                Ok((release, models)) => {
                    self.release_tag = Some(release.clone());
                    self.models = models;
                    self.selected_model = None;
                    self.model_detail = None;
                    self.verification = None;
                    self.discovery = None;
                    self.discovery_raw = None;
                    self.candidates.clear();
                    self.selected_candidate = None;
                    self.saved_snapshot = None;
                    self.plan = None;
                    self.message = Some((format!("Loaded {release} · choose a physical model explicitly"), false));
                }
                Err(error) => self.message = Some((error, true)),
            },
            Task::Model(model) => {
                let result = value.get("result").cloned();
                if result.as_ref().and_then(|v| v.get("id")).and_then(Value::as_str) == Some(&model) {
                    self.model_detail = result;
                    self.message = Some((format!("Loaded exact model record · {model}"), false));
                } else {
                    self.message = Some(("Model response did not match the selected catalog ID".into(), true));
                }
            }
            Task::Verify { model, file } => {
                let result = value.get("result").cloned();
                let exact = result.as_ref().is_some_and(|v| {
                    v.get("model_id").and_then(Value::as_str) == Some(&model)
                        && v.get("exact_asset_verified").and_then(Value::as_bool) == Some(true)
                        && v.get("structure_verified").and_then(Value::as_bool) == Some(true)
                        && v.get("flash_authorized").and_then(Value::as_bool) == Some(false)
                });
                if exact {
                    self.verification = result;
                    self.message = Some((format!("Local UF2 verified · {model} · no transfer"), false));
                } else {
                    self.verification = None;
                    self.message = Some((format!("Native verify did not confirm the selected file for {model} · {file}"), true));
                }
            }
            Task::Bootloaders => match parse_bootloaders(&value) {
                Ok(candidates) => {
                    self.discovery = Some(value);
                    self.discovery_raw = Some(raw);
                    self.candidates = candidates;
                    self.selected_candidate = None;
                    self.saved_snapshot = None;
                    self.plan = None;
                    self.message = Some((
                        if self.candidates.is_empty() {
                            "No recognized mounted bootloader candidate · no device was changed".into()
                        } else {
                            format!("{} transient candidate(s) · choose one explicitly", self.candidates.len())
                        },
                        false,
                    ));
                }
                Err(error) => self.message = Some((error, true)),
            },
            Task::FirstFlash { model, candidate, .. } => {
                let valid = value.get("schema").and_then(Value::as_u64) == Some(1)
                    && value.get("operation").and_then(Value::as_str) == Some("first-flash-plan")
                    && value.get("status").and_then(Value::as_str) == Some("reviewed-read-only")
                    && value.get("read_only").and_then(Value::as_bool) == Some(true)
                    && value.get("device_writes").and_then(Value::as_bool) == Some(false)
                    && value.get("exact_local_asset_verified").and_then(Value::as_bool) == Some(true)
                    && value.get("structure_verified").and_then(Value::as_bool) == Some(true)
                    && value.get("selected_public_snapshot_equal").and_then(Value::as_bool) == Some(true)
                    && value.get("model_id").and_then(Value::as_str) == Some(&model)
                    && value.get("candidate_id").and_then(Value::as_str) == Some(&candidate)
                    && value.get("release_tag").and_then(Value::as_str) == Some(EXPECTED_RELEASE)
                    && value.get("flash_authorized").and_then(Value::as_bool) == Some(false)
                    && value.get("transfer_attempted").and_then(Value::as_bool) == Some(false)
                    && value.get("reusable_authorization").and_then(Value::as_bool) == Some(false);
                if valid {
                    self.plan = Some(value);
                    self.message = Some(("Read-only plan complete · firmware was not transferred".into(), false));
                } else {
                    self.plan = None;
                    self.message = Some(("First-flash response did not match the reviewed read-only contract".into(), true));
                }
            }
        }
    }

    fn begin(&mut self, task: Task, schema: &AgentSchema, cli: &Path) {
        if self.busy {
            return;
        }
        let operation = task.operation();
        let Some(capability) = schema.operations.iter().find(|item| item.id == operation) else {
            self.message = Some((format!("{operation} is not advertised by the installed tmk schema"), true));
            return;
        };
        let args = match materialize_args(capability, &task) {
            Ok(args) => args,
            Err(error) => {
                self.message = Some((error, true));
                return;
            }
        };
        // Starting a new review invalidates any prior displayed result.
        if matches!(&task, Task::Catalog | Task::Bootloaders | Task::FirstFlash { .. }) {
            self.review_inputs_changed();
        }
        let cli = cli.to_path_buf();
        let tx = self.tx.clone();
        let wake=self.wake.clone();
        let revision = self.review_revision;
        self.busy = true;
        self.message = Some((format!("Running native {operation} review…"), false));
        thread::spawn(move || {
            let result = run_json(&cli, &args, operation);
            if tx.send(TaskResult { revision, task, result }).is_ok(){wake_after(&wake,std::time::Duration::ZERO);}
        });
    }

    fn save_discovery(&mut self) {
        self.review_inputs_changed();
        let Some(raw) = self.discovery_raw.as_deref() else {
            self.message = Some(("Inspect a mounted bootloader before saving a snapshot".into(), true));
            return;
        };
        let path = PathBuf::from(self.snapshot_path.trim());
        if !path.is_absolute() || path.file_name().is_none() {
            self.message = Some(("Choose an absolute snapshot path in an existing directory".into(), true));
            return;
        }
        let result = OpenOptions::new().write(true).create_new(true).open(&path)
            .and_then(|mut file| file.write_all(raw.as_bytes()));
        match result {
            Ok(()) => {
                self.saved_snapshot = Some(path.clone());
                self.plan = None;
                self.message = Some((format!("Saved reviewed redacted snapshot · {}", path.display()), false));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                self.saved_snapshot = None;
                self.message = Some(("That file already exists; choose a new path. Nothing was overwritten".into(), true));
            }
            Err(_) => {
                self.saved_snapshot = None;
                self.message = Some(("Could not save the snapshot at that path. Check the directory and permissions".into(), true));
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, schema: Option<&AgentSchema>, cli: Option<&Path>) {
        let title = RichText::new("Maintenance · first-flash review")
            .font(super::bench::mono_bold(12.0)).color(super::bench::dim());
        egui::CollapsingHeader::new(title)
            .id_salt("maintenance-first-flash")
            .default_open(false)
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("PINNED EXPERIMENTAL CATALOG").font(super::bench::mono_bold(10.0)).color(super::bench::accent()));
                    ui.hyperlink_to("ticklemykeys.com/firmware ↗", FIRMWARE_URL);
                    if let Some(tag) = &self.release_tag {
                        ui.label(RichText::new(tag).font(super::bench::mono(11.0)).color(super::bench::ink()));
                    } else {
                        ui.label(RichText::new(EXPECTED_RELEASE).font(super::bench::mono(11.0)).color(super::bench::dim()));
                    }
                });
                ui.label(RichText::new("Choose the exact physical model yourself. A matching controller or bootloader label does not establish the keyboard or its wiring.")
                    .font(FontId::proportional(12.0)).color(super::bench::dim()));
                self.capability_rail(ui, schema);
                ui.add_space(6.0);

                let Some(schema) = schema else {
                    ui.label(RichText::new("Native CLI schema unavailable. Maintenance actions are not guessed.")
                        .font(FontId::proportional(12.0)).color(super::bench::error()));
                    self.transfer_locked(ui);
                    return;
                };
                let Some(cli) = cli else {
                    ui.label(RichText::new("No validated sibling tmk command is available.")
                        .font(FontId::proportional(12.0)).color(super::bench::error()));
                    self.transfer_locked(ui);
                    return;
                };

                ui.horizontal_wrapped(|ui| {
                    step(ui, "01", "Catalog");
                    let available = advertised(schema, "firmware.catalog");
                    if ui.add_enabled(available && !self.busy, egui::Button::new("Load pinned catalog")).clicked() {
                        self.begin(Task::Catalog, schema, cli);
                    }
                    status_label(ui, schema, "firmware.catalog");
                });
                if !self.models.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        step(ui, "02", "Physical model");
                        let label = self.selected_model.as_ref()
                            .and_then(|id| self.models.iter().find(|model| &model.id == id))
                            .map(|model| format!("{} · {}", model.id, model.product))
                            .unwrap_or_else(|| "Choose a model…".into());
                        egui::ComboBox::from_id_salt("maintenance-model-select")
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                let mut changed = false;
                                for model in &self.models {
                                    if ui.selectable_value(
                                        &mut self.selected_model,
                                        Some(model.id.clone()),
                                        format!("{} · {}", model.id, model.product),
                                    ).changed() {
                                        changed = true;
                                    }
                                }
                                if changed {
                                    self.model_detail = None;
                                    self.verification = None;
                                    self.review_inputs_changed();
                                }
                            });
                        if self.selected_model.is_some() {
                            let enabled = advertised(schema, "firmware.model") && !self.busy;
                            if ui.add_enabled(enabled, egui::Button::new("Review model record")).clicked() {
                                if let Some(model) = self.selected_model.clone() {
                                    self.begin(Task::Model(model), schema, cli);
                                }
                            }
                            status_label(ui, schema, "firmware.model");
                        }
                    });
                    if let Some(model) = &self.model_detail {
                        if let (Some(id), Some(product)) = (
                            model.get("id").and_then(Value::as_str),
                            model.get("product").and_then(Value::as_str),
                        ) {
                            ui.label(RichText::new(format!("Exact catalog record · {id} · expected product {product} · physical qualification unverified"))
                                .font(super::bench::mono(11.0)).color(super::bench::ink()));
                        }
                    }
                    self.uf2_picker(ui);
                    ui.horizontal_wrapped(|ui| {
                        step(ui, "03", "Local UF2");
                        let ready = self.selected_model.is_some() && !self.file_path.trim().is_empty();
                        let enabled = ready && advertised(schema, "firmware.verify") && !self.busy;
                        if ui.add_enabled(enabled, egui::Button::new("Verify local UF2")).clicked() {
                            if let Some(model) = self.selected_model.clone() {
                                self.begin(Task::Verify { model, file: self.file_path.trim().into() }, schema, cli);
                            }
                        }
                        status_label(ui, schema, "firmware.verify");
                    });
                    if let Some(verified) = &self.verification {
                        let digest = verified.get("uf2_sha256").and_then(Value::as_str).unwrap_or("digest unavailable");
                        let bytes = verified.get("uf2_bytes").and_then(Value::as_u64).unwrap_or(0);
                        ui.label(RichText::new(format!("Exact local asset verified · {bytes} bytes · SHA-256 {digest}"))
                            .font(super::bench::mono(10.0)).color(super::bench::accent()));
                    }

                    ui.horizontal_wrapped(|ui| {
                        step(ui, "04", "Mounted bootloader");
                        let enabled = advertised(schema, "firmware.bootloaders") && !self.busy;
                        if ui.add_enabled(enabled, egui::Button::new("Inspect mounted bootloader")).clicked() {
                            self.begin(Task::Bootloaders, schema, cli);
                        }
                        status_label(ui, schema, "firmware.bootloaders");
                    });
                    if !self.candidates.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Candidate · choose explicitly").font(FontId::proportional(12.0)).color(super::bench::ink()));
                            egui::ComboBox::from_id_salt("maintenance-candidate-select")
                                .selected_text(self.selected_candidate.clone().unwrap_or_else(|| "Choose candidate…".into()))
                                .show_ui(ui, |ui| {
                                    let mut changed = false;
                                    for candidate in &self.candidates {
                                        let label = format!("{} · {} · {} · {}", candidate.id, candidate.board,
                                            candidate.version, if candidate.writable { "mounted read/write" } else { "mounted read-only" });
                                        if ui.selectable_value(&mut self.selected_candidate, Some(candidate.id.clone()), label).changed() {
                                            changed = true;
                                        }
                                    }
                                    if changed {
                                        self.saved_snapshot = None;
                                        self.review_inputs_changed();
                                    }
                                });
                        });
                        ui.horizontal_wrapped(|ui| {
                            step(ui, "05", "Reviewed snapshot");
                            if ui.add(egui::TextEdit::singleline(&mut self.snapshot_path)
                                .hint_text("Absolute path for a new local JSON snapshot")
                                .desired_width(360.0)).changed() {
                                self.saved_snapshot = None;
                                self.review_inputs_changed();
                            }
                            if ui.add_enabled(!self.busy && self.discovery_raw.is_some() && self.selected_candidate.is_some()
                                && Path::new(self.snapshot_path.trim()).is_absolute(), egui::Button::new("Save redacted snapshot"))
                                .clicked() {
                                self.save_discovery();
                            }
                        });
                        if let Some(path) = &self.saved_snapshot {
                            ui.label(RichText::new(format!("Reviewed snapshot · {} · create-only; existing files are not replaced", path.display()))
                                .font(super::bench::mono(10.0)).color(super::bench::dim()));
                        }
                    }

                    ui.horizontal_wrapped(|ui| {
                        step(ui, "06", "Read-only plan");
                        let ready = self.selected_model.is_some() && self.selected_candidate.is_some()
                            && !self.file_path.trim().is_empty()
                            && self.saved_snapshot.as_ref().is_some_and(|path| path == Path::new(self.snapshot_path.trim()));
                        let enabled = ready && advertised(schema, "firmware.first-flash-plan") && !self.busy;
                        if ui.add_enabled(enabled, egui::Button::new("Review first-flash plan")).clicked() {
                            if let (Some(model), Some(candidate), Some(snapshot)) = (
                                self.selected_model.clone(), self.selected_candidate.clone(), self.saved_snapshot.clone(),
                            ) {
                                self.plan = None;
                                self.begin(Task::FirstFlash {
                                    model,
                                    file: self.file_path.trim().into(),
                                    candidate,
                                    snapshot: snapshot.to_string_lossy().into_owned(),
                                }, schema, cli);
                            }
                        }
                        status_label(ui, schema, "firmware.first-flash-plan");
                    });
                    if let Some(plan) = &self.plan {
                        let digest = plan.get("uf2_sha256").and_then(Value::as_str).unwrap_or("—");
                        let bytes = plan.get("uf2_bytes").and_then(Value::as_u64).unwrap_or(0);
                        let candidate = plan.get("candidate_id").and_then(Value::as_str).unwrap_or("—");
                        egui::Frame::new().fill(super::bench::accent_fill())
                            .stroke(egui::Stroke::new(1.0_f32, super::bench::accent()))
                            .inner_margin(egui::Margin::same(9)).corner_radius(5).show(ui, |ui| {
                                ui.label(RichText::new("REVIEWED · READ ONLY · NO TRANSFER")
                                    .font(super::bench::mono_bold(11.0)).color(super::bench::accent()));
                                ui.label(RichText::new(format!("{} · candidate {} · {bytes} bytes", plan["model_id"], candidate))
                                    .font(super::bench::mono(11.0)).color(super::bench::ink()));
                                ui.label(RichText::new(format!("SHA-256 {digest}"))
                                    .font(super::bench::mono(10.0)).color(super::bench::ink()));
                                ui.label(RichText::new("Physical keyboard identity, wiring, continuous device identity, and recovery remain unverified.")
                                    .font(FontId::proportional(11.0)).color(super::bench::dim()));
                                ui.label(RichText::new("flash_authorized=false · transfer_attempted=false · reusable_authorization=false")
                                    .font(super::bench::mono(10.0)).color(super::bench::accent()));
                            });
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        step(ui, "01", "Catalog");
                        let enabled = advertised(schema, "firmware.catalog") && !self.busy;
                        if ui.add_enabled(enabled, egui::Button::new("Load pinned catalog")).clicked() {
                            self.begin(Task::Catalog, schema, cli);
                        }
                        status_label(ui, schema, "firmware.catalog");
                    });
                }

                if let Some((message, error)) = &self.message {
                    ui.add_space(4.0);
                    ui.label(RichText::new(message).font(FontId::proportional(12.0))
                        .color(if *error { super::bench::error() } else { super::bench::accent() }));
                }
                ui.add_space(4.0);
                self.transfer_locked(ui);
            });
    }

    fn uf2_picker(&mut self, ui: &mut egui::Ui) {
        let dropped = ui.ctx().input(|input| input.raw.dropped_files.clone());
        if let Some(path) = dropped.into_iter().filter_map(|file| file.path)
            .find(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("uf2"))) {
            self.file_path = path.to_string_lossy().into_owned();
            self.verification = None;
            self.review_inputs_changed();
        }
        let changed = ui.add(egui::TextEdit::singleline(&mut self.file_path)
            .hint_text("Drop a .uf2 here or enter its absolute path")
            .desired_width(520.0)).changed();
        if changed {
            self.verification = None;
            self.review_inputs_changed();
        }
    }

    fn capability_rail(&self, ui: &mut egui::Ui, schema: Option<&AgentSchema>) {
        let capabilities = [
            "firmware.catalog", "firmware.model", "firmware.verify", "firmware.bootloaders",
            "firmware.first-flash-plan", "firmware.verify-device", "inventory", "config.layer-plan",
        ];
        ui.horizontal_wrapped(|ui| {
            for id in capabilities {
                let state = schema.map(|schema| capability_state(schema, id)).unwrap_or("schema unavailable");
                let color = if state == "ready" { super::bench::accent() } else { super::bench::dim() };
                ui.label(RichText::new(format!("{id} · {state}"))
                    .font(super::bench::mono(10.0)).color(color));
            }
        });
    }

    fn transfer_locked(&self, ui: &mut egui::Ui) {
        ui.collapsing("Firmware transfer availability", |ui| {
            ui.label(RichText::new("Workbench can review the first-flash plan. The native CLI currently exposes no firmware transfer operation.")
                .font(FontId::proportional(11.0)).color(super::bench::dim()));
        });
    }
}

fn step(ui: &mut egui::Ui, number: &str, label: &str) {
    ui.label(RichText::new(number).font(super::bench::mono_bold(10.0)).color(super::bench::accent()));
    ui.label(RichText::new(label).font(FontId::proportional(12.0)).color(super::bench::ink()));
}

fn advertised(schema: &AgentSchema, id: &str) -> bool {
    schema.operations.iter().any(|operation| operation.id == id)
}

fn capability_state(schema: &AgentSchema, id: &str) -> &'static str {
    if advertised(schema, id) {
        "ready"
    } else if schema.unavailable.iter().any(|item| item == id) {
        "unavailable"
    } else {
        "not advertised"
    }
}

fn status_label(ui: &mut egui::Ui, schema: &AgentSchema, id: &str) {
    let label = capability_state(schema, id);
    ui.label(RichText::new(label).font(super::bench::mono(10.0)).color(
        if label == "ready" { super::bench::accent() } else { super::bench::dim() },
    ));
}

fn materialize_args(capability: &AgentCapability, task: &Task) -> Result<Vec<String>, String> {
    if capability.argv.first().map(String::as_str) != Some("tmk") {
        return Err("The installed schema did not describe a tmk command".into());
    }
    if capability.id != task.operation() {
        return Err("The selected command does not match its native capability ID".into());
    }
    let model = match task {
        Task::Model(model) | Task::Verify { model, .. } | Task::FirstFlash { model, .. } => Some(model.as_str()),
        _ => None,
    };
    let file = match task {
        Task::Verify { file, .. } | Task::FirstFlash { file, .. } => Some(file.as_str()),
        _ => None,
    };
    let candidate = match task {
        Task::FirstFlash { candidate, .. } => Some(candidate.as_str()),
        _ => None,
    };
    let snapshot = match task {
        Task::FirstFlash { snapshot, .. } => Some(snapshot.as_str()),
        _ => None,
    };
    let mut args = Vec::new();
    let mut previous = "";
    for token in capability.argv.iter().skip(1) {
        let value = match token.as_str() {
            "MODEL" => model,
            "ID" if previous == "--candidate" => candidate,
            "ID" => model,
            "FILE" => file,
            "SNAPSHOT" => snapshot,
            _ => Some(token.as_str()),
        }.ok_or_else(|| format!("The {0} capability is missing an explicit selection", capability.id))?;
        args.push(value.to_owned());
        previous = token;
    }
    Ok(args)
}

fn run_json(cli: &Path, args: &[String], operation: &str) -> Result<(Value, String), String> {
    let output = Command::new(cli).args(args).stdin(Stdio::null()).stdout(Stdio::piped())
        .stderr(Stdio::null()).output().map_err(|_| "Could not start the installed tmk command".to_owned())?;
    if output.stdout.len() > 256 * 1024 || !matches!(output.status.code(), Some(0 | 1)) {
        return Err("The installed tmk command returned an invalid response".into());
    }
    let raw = String::from_utf8(output.stdout).map_err(|_| "The installed tmk command returned non-UTF-8 output".to_owned())?;
    let value: Value = serde_json::from_str(&raw).map_err(|_| "The installed tmk command returned invalid JSON".to_owned())?;
    if value.get("schema").and_then(Value::as_u64) != Some(1)
        || value.get("operation").and_then(Value::as_str) != Some(operation)
        || value.get("device_writes").and_then(Value::as_bool) != Some(false)
        || value.get("network_used").and_then(Value::as_bool) != Some(false)
    {
        return Err("The installed tmk command returned an unexpected operation contract".into());
    }
    Ok((value, raw))
}

fn refused(value: &Value) -> bool {
    value.get("status").and_then(Value::as_str) == Some("refused")
        || value.get("error_code").is_some()
}

fn safe_code(value: &Value) -> String {
    value.get("error_code").and_then(Value::as_str)
        .filter(|code| !code.is_empty() && code.len() <= 80
            && code.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_'))
        .unwrap_or("review refused")
        .to_owned()
}

fn parse_catalog(value: &Value) -> Result<(String, Vec<Model>), String> {
    if value.get("operation").and_then(Value::as_str) != Some("catalog") {
        return Err("Catalog response did not match the installed operation".into());
    }
    let release = value.get("release_tag").and_then(Value::as_str)
        .filter(|tag| *tag == EXPECTED_RELEASE)
        .ok_or_else(|| "Catalog release did not match the pinned experimental tag".to_owned())?;
    let entries = value.pointer("/result/entries").and_then(Value::as_array)
        .ok_or_else(|| "Catalog response did not contain model records".to_owned())?;
    if entries.is_empty() || entries.len() > 32 {
        return Err("Catalog returned an invalid number of models".into());
    }
    let mut models = Vec::with_capacity(entries.len());
    for entry in entries {
        let id = entry.get("id").and_then(Value::as_str).filter(|id| valid_id(id))
            .ok_or_else(|| "Catalog contained an invalid model ID".to_owned())?;
        let product = entry.get("product").and_then(Value::as_str).filter(|text| safe_label(text))
            .ok_or_else(|| "Catalog contained an invalid product label".to_owned())?;
        if models.iter().any(|model: &Model| model.id == id) {
            return Err("Catalog contained duplicate model IDs".into());
        }
        models.push(Model { id: id.to_owned(), product: product.to_owned() });
    }
    Ok((release.to_owned(), models))
}

fn parse_bootloaders(value: &Value) -> Result<Vec<Candidate>, String> {
    if value.get("operation").and_then(Value::as_str) != Some("bootloaders")
        || value.get("read_only").and_then(Value::as_bool) != Some(true)
    {
        return Err("Bootloader response did not match the read-only discovery contract".into());
    }
    let rows = value.get("candidates").and_then(Value::as_array)
        .ok_or_else(|| "Bootloader response did not contain a candidate list".to_owned())?;
    if rows.len() > 64 {
        return Err("Bootloader candidate list exceeded its limit".into());
    }
    let mut candidates = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.get("candidate_id").and_then(Value::as_str).filter(|id| safe_label(id))
            .ok_or_else(|| "Bootloader candidate ID was malformed".to_owned())?;
        let board = row.get("board_id").and_then(Value::as_str).filter(|text| safe_label(text))
            .ok_or_else(|| "Bootloader board metadata was malformed".to_owned())?;
        let version = row.get("bootloader_version").and_then(Value::as_str).filter(|text| safe_label(text))
            .ok_or_else(|| "Bootloader version metadata was malformed".to_owned())?;
        let writable = row.get("mount_writable").and_then(Value::as_bool)
            .ok_or_else(|| "Bootloader mount metadata was malformed".to_owned())?;
        if row.get("physical_keyboard_model").is_none_or(|model| !model.is_null())
            || row.get("flash_authorized").and_then(Value::as_bool) != Some(false)
        {
            return Err("Bootloader response attempted to infer a physical model or transfer authority".into());
        }
        if candidates.iter().any(|candidate: &Candidate| candidate.id == id) {
            return Err("Bootloader response contained duplicate candidate IDs".into());
        }
        candidates.push(Candidate { id: id.to_owned(), board: board.to_owned(), version: version.to_owned(), writable });
    }
    Ok(candidates)
}

fn valid_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= 80
        && text.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn safe_label(text: &str) -> bool {
    !text.is_empty() && text.len() <= 128 && text.chars().all(|character| !character.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn review_fixture() -> (PanelState, Task) {
        let mut state = PanelState::default();
        state.selected_model = Some("tmk-sam".into());
        state.file_path = "/fixture/selected.uf2".into();
        state.selected_candidate = Some("fixture-candidate".into());
        state.candidates.push(Candidate { id: "fixture-candidate".into(), board: "nRF52840-nicenano".into(), version: "0.9.2".into(), writable: true });
        state.discovery_raw = Some("fixture".into());
        state.snapshot_path = "/fixture/snapshot.json".into();
        state.saved_snapshot = Some(PathBuf::from("/fixture/snapshot.json"));
        let task = Task::FirstFlash { model: "tmk-sam".into(), file: state.file_path.clone(),
            candidate: "fixture-candidate".into(), snapshot: state.snapshot_path.clone() };
        (state, task)
    }

    fn fixture_receipt() -> Value {
        serde_json::json!({"schema":1,"operation":"first-flash-plan","status":"reviewed-read-only",
            "read_only":true,"device_writes":false,"exact_local_asset_verified":true,"structure_verified":true,
            "selected_public_snapshot_equal":true,"model_id":"tmk-sam","candidate_id":"fixture-candidate",
            "release_tag":EXPECTED_RELEASE,"flash_authorized":false,"transfer_attempted":false,
            "reusable_authorization":false})
    }

    fn finish(state: &mut PanelState, task: Task, revision: u64, value: Value) {
        state.busy = true;
        state.tx.send(TaskResult { revision, task, result: Ok((value, String::new())) }).unwrap();
        state.drain();
        assert!(!state.busy);
    }

    #[test]
    fn current_review_accepted_and_edit_clears_it() {
        let (mut state, task) = review_fixture();
        finish(&mut state, task, 0, fixture_receipt());
        assert!(state.plan.is_some());
        state.review_inputs_changed();
        assert!(state.plan.is_none());
    }

    #[test]
    fn edited_then_restored_selection_cannot_revive_pending_review() {
        let (mut state, task) = review_fixture();
        state.file_path = "/fixture/other.uf2".into();
        state.review_inputs_changed();
        state.file_path = "/fixture/selected.uf2".into();
        state.review_inputs_changed();
        finish(&mut state, task, 0, fixture_receipt());
        assert!(state.plan.is_none());
    }

    #[test]
    fn changed_fields_or_missing_candidate_reject_result_even_without_revision_change() {
        for field in 0..6 {
            let (mut state, task) = review_fixture();
            match field {
                0 => state.selected_model = Some("other".into()),
                1 => state.file_path = "/fixture/other.uf2".into(),
                2 => state.selected_candidate = Some("other".into()),
                3 => state.snapshot_path = "/fixture/other.json".into(),
                4 => state.saved_snapshot = None,
                _ => state.candidates.clear(),
            }
            finish(&mut state, task, 0, fixture_receipt());
            assert!(state.plan.is_none(), "field {field}");
        }
    }

    #[test]
    fn incomplete_or_non_read_only_receipt_not_displayed() {
        for key in ["read_only", "exact_local_asset_verified", "structure_verified", "selected_public_snapshot_equal"] {
            let (mut state, task) = review_fixture();
            let mut value = fixture_receipt();
            value[key] = Value::Bool(false);
            finish(&mut state, task, 0, value);
            assert!(state.plan.is_none(), "field {key}");
        }
    }

    #[test]
    fn first_flash_args_are_direct_tokens_with_explicit_selections() {
        let capability = AgentCapability {
            id: "firmware.first-flash-plan".into(),
            argv: vec!["tmk".into(), "firmware".into(), "first-flash-plan".into(), "MODEL".into(),
                "FILE".into(), "--candidate".into(), "ID".into(), "--observed-snapshot".into(), "SNAPSHOT".into(), "--json".into()],
            access: String::new(), scope: String::new(), optional_flags: Vec::new(),
        };
        let task = Task::FirstFlash {
            model: "tmk-sam".into(),
            file: "/home/test boards/keymap.uf2".into(),
            candidate: "mount-9-usb-1-7".into(),
            snapshot: "/home/test boards/review.json".into(),
        };
        assert_eq!(materialize_args(&capability, &task).unwrap(), vec![
            "firmware", "first-flash-plan", "tmk-sam", "/home/test boards/keymap.uf2",
            "--candidate", "mount-9-usb-1-7", "--observed-snapshot", "/home/test boards/review.json", "--json",
        ]);
    }

    #[test]
    fn first_flash_args_reject_a_schema_operation_mismatch() {
        let capability = AgentCapability {
            id: "firmware.first-flash-plan".into(),
            argv: vec!["rmk-status".into(), "flash".into()],
            access: String::new(), scope: String::new(), optional_flags: Vec::new(),
        };
        assert!(materialize_args(&capability, &Task::Bootloaders).is_err());
    }

    #[test]
    fn model_catalog_requires_exact_pinned_tag_and_unique_ids() {
        let base = serde_json::json!({"schema":1,"operation":"catalog","release_tag":EXPECTED_RELEASE,
            "device_writes":false,"network_used":false,
            "result":{"entries":[{"id":"tmk-sam","product":"tmk-sam"}]}});
        assert_eq!(parse_catalog(&base).unwrap().1[0].id, "tmk-sam");
        let duplicate = serde_json::json!({"schema":1,"operation":"catalog","release_tag":EXPECTED_RELEASE,
            "device_writes":false,"network_used":false,
            "result":{"entries":[{"id":"tmk-sam","product":"tmk-sam"},{"id":"tmk-sam","product":"tmk-sam"}]}});
        assert!(parse_catalog(&duplicate).is_err());
    }

    #[test]
    fn bootloader_candidates_never_supply_physical_model_or_flash_authority() {
        let base = serde_json::json!({"schema":1,"operation":"bootloaders","read_only":true,
            "device_writes":false,"network_used":false,
            "candidates":[{"candidate_id":"mount-9-usb-1-7","board_id":"nRF52840-nicenano",
                "bootloader_version":"0.9.2","mount_writable":false,
                "physical_keyboard_model":null,"flash_authorized":false}]});
        assert_eq!(parse_bootloaders(&base).unwrap().len(), 1);
        let forged = serde_json::json!({"schema":1,"operation":"bootloaders","read_only":true,
            "device_writes":false,"network_used":false,
            "candidates":[{"candidate_id":"mount-9-usb-1-7","board_id":"nRF52840-nicenano",
                "bootloader_version":"0.9.2","mount_writable":false,
                "physical_keyboard_model":"tmk-sam","flash_authorized":false}]});
        assert!(parse_bootloaders(&forged).is_err());
    }
}
