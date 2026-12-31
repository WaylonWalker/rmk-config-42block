use crate::bench;
use eframe::egui::{self, RichText};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    Offline,
    ConnectUsb,
    ReadOnly,
    Reading,
    Refresh,
    Relock,
    DefaultLayout,
    UnsupportedKey,
    Ready,
}

impl Access {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Offline => "Connect the keyboard before editing.",
            Self::ConnectUsb => "Connect the keyboard over USB to set up editing.",
            Self::ReadOnly => "USB is connected. This owner can only read the keymap.",
            Self::Reading => "Reading the layout and security state…",
            Self::Refresh => "Read a fresh layout from the guarded USB owner.",
            Self::Relock => {
                "Wait for the current unlock attempt to end. If the board stays unlocked, reconnect the guarded USB session, then re-read the layout."
            }
            Self::DefaultLayout => "Switch to the default physical layout to edit a key.",
            Self::UnsupportedKey => {
                "Choose an ordinary single key. The owner also checks for protected keys when you check a change."
            }
            Self::Ready => {
                "Choose a replacement, check the change, then confirm with the physical keys shown."
            }
        }
    }
}

pub(crate) enum Next {
    Devices,
    StartGuarded,
    Refresh,
    DefaultLayout,
}

pub(crate) fn guide(
    ctx: &egui::Context,
    access: Access,
    profile: Option<&str>,
    can_start_guarded:bool,
) -> (bool, Option<Next>) {
    let mut close = false;
    let mut next = None;
    let response = egui::Modal::new(egui::Id::new("edit-access")).show(ctx, |ui| {
        let width = (ctx.screen_rect().width() - 80.).clamp(260., 580.);
        ui.set_width(width);
        ui.set_max_width(width);
        ui.label(RichText::new("Edit access").font(bench::display(24.)).color(bench::INK));
        ui.label(RichText::new(access.message()).color(bench::LIME));
        ui.add_space(6.);
        egui::ScrollArea::vertical()
            .max_height((ctx.screen_rect().height() - 155.).max(105.))
            .show(ui, |ui| {
                if matches!(access, Access::Offline | Access::ConnectUsb | Access::ReadOnly) {
                    if can_start_guarded {
                        step(ui,"Edit this exact USB keyboard","Start a temporary guarded edit session for the already selected device. No enrollment, no other owner stops, no firmware flash.");
                    } else {
                        step(ui,"Connect your keyboard over USB","Inspect the exact USB device first. Close a separate configurator only if it is using this same device.");
                        if profile.is_some(){ui.label("The existing enrolled owner stays read-only; the temporary editor cannot take over a running or enrolled identity.");}
                    }
                    ui.add_space(8.);
                }
                step(ui, "Check the proposed change", "Select a key, choose Edit this key, pick a replacement, then choose Check change.");
                step(ui, "Confirm on the keyboard", "Review the change, choose Confirm & hold keys, then hold the two highlighted physical keys together. Workbench verifies the change and the keyboard lock.");

            });
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            close = bench::ghost(ui, "Close", true);
            let offer = match access {
                Access::ReadOnly if can_start_guarded => Some(("Start guarded edit session", Next::StartGuarded)),
                Access::Offline | Access::ConnectUsb | Access::ReadOnly => Some(("Open Devices", Next::Devices)),
                Access::Refresh | Access::Relock => Some(("Re-read layout", Next::Refresh)),
                Access::DefaultLayout => Some(("Use default layout", Next::DefaultLayout)),
                _ => None,
            };
            if let Some((label, action)) = offer && bench::primary(ui, label, true) {
                next = Some(action);
                close = true;
            }
        });
    });
    (close || response.should_close(), next)
}

fn step(ui: &mut egui::Ui, label: &str, description: &str) {
    ui.label(
        RichText::new(label)
            .font(bench::display(14.))
            .color(bench::INK),
    );
    ui.label(RichText::new(description).color(bench::DIM));
    ui.add_space(4.);
}

