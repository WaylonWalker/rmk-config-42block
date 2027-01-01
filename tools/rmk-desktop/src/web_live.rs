use crate::web_hid::{
    BatteryStatus, BleState, ChargeState, Error, SleepState, UsbState, version_mismatch_message,
    browser::{
        WebHidAdapter, begin_chooser_from_user_gesture, pause_between_samples,
        secure_context_available,
    },
};
use eframe::egui::{self, RichText};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{JsCast, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Element, Event};

#[derive(Clone)]
enum State {
    Ready,
    Connecting,
    Live(Status),
    Closing,
    Offline(String),
}

#[derive(Clone)]
struct Status {
    product: String,
    serial_suffix: String,
    layer: u8,
    battery: String,
    usb: &'static str,
    sampled_at_ms: f64,
    bluetooth_links: usize,
    suspended_links: usize,
    sleep: &'static str,
}

struct Link {
    state: RefCell<State>,
    generation: Cell<u64>,
    mounted: Cell<bool>,
    button: Element,
    announcement: Element,
    hint: Element,
    ctx: egui::Context,
}

impl Link {
    fn show(&self, state: State) {
        if !self.mounted.get() { return; }
        let (button, disabled, announcement) = match &state {
            State::Ready => ("Connect", false, ""),
            State::Connecting => ("Opening…", true, "Opening Rynk WebHID"),
            State::Live(_) => ("Disconnect", false, "Keyboard connected for live status"),
            State::Closing => ("Closing…", true, "Closing keyboard connection"),
            State::Offline(reason) => ("Connect", false, reason.as_str()),
        };
        self.button.set_text_content(Some(button));
        self.hint
            .set_text_content(Some(if matches!(state, State::Live(_)) {
                "Keyboard management · Read-only"
            } else {
                "Choose an already paired keyboard with no other configuration session open."
            }));
        if disabled {
            let _ = self.button.set_attribute("disabled", "");
        } else {
            let _ = self.button.remove_attribute("disabled");
        }
        if self.announcement.text_content().as_deref() != Some(announcement) {
            self.announcement.set_text_content(Some(announcement));
        }
        self.state.replace(state);
        self.ctx.request_repaint();
    }

    fn require_generation(&self, generation: u64) -> Result<(), Error> {
        if self.mounted.get() && self.generation.get() == generation {
            Ok(())
        } else {
            Err(Error::Stale)
        }
    }

    async fn read(self: &Rc<Self>, chooser: js_sys::Promise, generation: u64) {
        let chosen_result = JsFuture::from(chooser).await;
        if self.require_generation(generation).is_err() { return; }
        let chosen = match chosen_result {
            Ok(devices) => js_sys::Array::from(&devices),
            Err(_) => {
                self.show(State::Offline(
                    "Device selection closed or permission was denied.".into(),
                ));
                return;
            }
        };
        if chosen.length() != 1 {
            self.show(State::Offline(
                "Choose exactly one keyboard for live status.".into(),
            ));
            return;
        }
        let device = chosen.get(0);
        let session = async {
            let identity = WebHidAdapter::identity_of(&device)?;
            WebHidAdapter::connect(device, identity, || self.require_generation(generation).is_ok()).await
        }
        .await;
        let mut adapter = match session {
            Ok(adapter) => adapter,
            Err(error) => {
                if self.require_generation(generation).is_ok() {
                    self.show(State::Offline(error_message(&error)));
                }
                return;
            }
        };

        if self.require_generation(generation).is_err() {
            let _ = adapter.disconnect().await;
            return;
        }
        let lost = Rc::new(Cell::new(false));
        let signal = Rc::clone(&lost);
        let link = Rc::downgrade(self);
        let listener = adapter.on_disconnect(move || {
            if let Some(link) = link.upgrade()
                && link.generation.get() == generation
            {
                signal.set(true);
                link.generation.set(generation.wrapping_add(1));
                link.show(State::Closing);
            }
        });
        let mut failure = None;
        while self.generation.get() == generation {
            let snapshot = async {
                let (product, serial_suffix) = adapter.check_identity().await?;
                self.require_generation(generation)?;
                let layer = adapter.get_current_layer().await?;
                self.require_generation(generation)?;
                let battery = battery_label(adapter.get_battery_status().await?);
                self.require_generation(generation)?;
                let connection = adapter.get_connection_status().await?;
                let usb = match connection.usb {
                    UsbState::Disabled => "Off",
                    UsbState::Enabled => "Available",
                    UsbState::Configured => "Connected",
                    UsbState::Suspended => "Suspended",
                };
                let bluetooth_links = connection
                    .ble
                    .iter()
                    .filter(|link| link.state == BleState::Connected)
                    .count();
                self.require_generation(generation)?;
                let sleep = match adapter.get_sleep_state().await? {
                    SleepState::Active => "Active",
                    SleepState::Idle => "Idle",
                    SleepState::Sleep => "Sleep",
                    SleepState::Dormant => "Dormant",
                };
                self.require_generation(generation)?;
                let suspended_links = connection.ble.iter().filter(|link| link.suspended).count();
                Ok(Status {
                    product,
                    serial_suffix,
                    layer,
                    battery,
                    usb,
                    sampled_at_ms: js_sys::Date::now(),
                    bluetooth_links,
                    suspended_links,
                    sleep,
                })
            }
            .await;
            if self.generation.get() != generation {
                break;
            }
            match snapshot {
                Ok(status) => self.show(State::Live(status)),
                Err(error) => {
                    failure = Some(error_message(&error));
                    self.show(State::Closing);
                    break;
                }
            }
            pause_between_samples().await;
        }
        drop(listener);
        let closed = adapter.disconnect().await;
        if !self.mounted.get() { return; }
        if closed.is_err() {
            self.show(State::Offline("Previous keyboard handle may still be closing. Wait before reconnecting.".into()));
        } else if lost.get() {
            self.show(State::Offline(
                "Live status ended. Check Bluetooth and reconnect.".into(),
            ));
        } else if let Some(reason) = failure {
            // Keep the chooser disabled until the old handle has closed.
            if self.generation.get() == generation {
                self.show(State::Offline(reason));
            }
        } else if matches!(*self.state.borrow(), State::Closing) {
            self.show(State::Ready);
        }
    }
}

fn battery_label(status: BatteryStatus) -> String {
    match status {
        BatteryStatus::Available {
            level: Some(percent),
            charging: ChargeState::Charging,
        } => {
            format!("{percent}% · Charging")
        }
        BatteryStatus::Available {
            level: Some(percent),
            ..
        } => format!("{percent}%"),
        BatteryStatus::Available {
            charging: ChargeState::Charging,
            ..
        } => "Charging".into(),
        _ => "—".into(),
    }
}

fn error_message(error: &Error) -> String {
    match error {
        Error::IdentityMismatch => "The chosen device did not confirm a matching Rynk identity.".into(),
        Error::VersionMismatch { firmware } => version_mismatch_message(*firmware),
        Error::Device(_) => "The keyboard could not provide Rynk 0.4 status.".into(),
        Error::Disconnected | Error::TimedOut => {
            "Live status ended. Check Bluetooth and reconnect.".into()
        }
        _ => "The keyboard returned unexpected status. Reconnect to try again.".into(),
    }
}

pub struct LivePanel {
    link: Rc<Link>,
    click: Closure<dyn FnMut(Event)>,
}

impl LivePanel {
    pub fn mount(ctx: &egui::Context) -> Option<Self> {
        if !secure_context_available() {
            return None;
        }
        let document = web_sys::window()?.document()?;
        let button = document.get_element_by_id("tmk-live-connect")?;
        let announcement = document.get_element_by_id("tmk-live-announcement")?;
        let toolbar = document.get_element_by_id("tmk-live-toolbar")?;
        let hint = document.get_element_by_id("tmk-live-hint")?;
        let link = Rc::new(Link {
            state: RefCell::new(State::Ready),
            generation: Cell::new(0),
            mounted: Cell::new(true),
            button,
            announcement,
            hint,
            ctx: ctx.clone(),
        });
        let controlled = Rc::clone(&link);
        let click = Closure::<dyn FnMut(Event)>::new(move |_| {
            let generation = controlled.generation.get().wrapping_add(1);
            let next = controlled.state.borrow().clone();
            match next {
                State::Live(_) => {
                    controlled.generation.set(generation);
                    controlled.show(State::Closing);
                }
                State::Ready | State::Offline(_) => match begin_chooser_from_user_gesture() {
                    Ok(chooser) => {
                        controlled.generation.set(generation);
                        controlled.show(State::Connecting);
                        let link = Rc::clone(&controlled);
                        spawn_local(async move { link.read(chooser, generation).await });
                    }
                    Err(error) => controlled.show(State::Offline(error_message(&error))),
                },
                State::Connecting | State::Closing => {}
            }
        });
        link.button
            .add_event_listener_with_callback("click", click.as_ref().unchecked_ref())
            .ok()?;
        link.show(State::Ready);
        let _ = toolbar.remove_attribute("hidden");
        Some(Self { link, click })
    }

    pub fn draw(&self, ui: &mut egui::Ui) {
        let state = self.link.state.borrow();
        let status = match &*state {
            State::Ready => return,
            State::Connecting => "Opening read-only status…",
            State::Closing => "Closing live status…",
            State::Offline(reason) => reason.as_str(),
            State::Live(status) => {
                use crate::bench::{StatusIcon, status_badge};
                let age = ((js_sys::Date::now() - status.sampled_at_ms).max(0.) / 1000.) as u64;
                status_badge(
                    ui,
                    StatusIcon::Bluetooth,
                    &format!("{} · HID", status.product),
                    true,
                    &format!(
                        "Read-only WebHID management · {} · ID …{}",
                        status.product, status.serial_suffix
                    ),
                );
                status_badge(
                    ui,
                    StatusIcon::Layer,
                    &format!("L{}", status.layer),
                    true,
                    "Reported live layer. The keyboard shown below is demo data.",
                );
                status_badge(
                    ui,
                    StatusIcon::Battery,
                    &status.battery,
                    false,
                    "Reported battery",
                );
                status_badge(
                    ui,
                    StatusIcon::Usb,
                    &format!("USB {}", status.usb),
                    false,
                    "Reported USB state",
                );
                status_badge(
                    ui,
                    StatusIcon::Bluetooth,
                    &format!("BLE {}", status.bluetooth_links),
                    false,
                    &format!("Reported Bluetooth connections ({} suspended)", status.suspended_links),
                );
                let freshness = if age < 4 {
                    "Just now".into()
                } else {
                    format!("{age}s ago")
                };
                status_badge(
                    ui,
                    StatusIcon::Freshness,
                    &format!("{} · {freshness}", status.sleep),
                    false,
                    "Reported keyboard power state and time since the last complete sample",
                );
                ui.hyperlink_to(
                    "Desktop edit guide",
                    concat!("https://github.com/WaylonWalker/rmk-config-42block/blob/main/",
                        "tools/rmk-desktop/README.md#experimental-guarded-single-key-editor-linux-usb-source-build"),
                );
                return;
            }
        };
        ui.label(RichText::new(status).color(crate::bench::dim()));
        ui.separator();
    }
}

impl Drop for LivePanel {
    fn drop(&mut self) {
        self.link.mounted.set(false);
        self.link
            .generation
            .set(self.link.generation.get().wrapping_add(1));
        let _ = self
            .link
            .button
            .remove_event_listener_with_callback("click", self.click.as_ref().unchecked_ref());
    }
}
