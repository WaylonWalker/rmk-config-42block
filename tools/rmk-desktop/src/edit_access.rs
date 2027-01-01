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
    Refresh,
    DefaultLayout,
}

pub(crate) fn guide(
    ctx: &egui::Context,
    access: Access,
    profile: Option<&str>,
) -> (bool, Option<Next>) {
    let mut close = false;
    let mut next = None;
    let response = egui::Modal::new(egui::Id::new("edit-access")).show(ctx, |ui| {
        let width = (ctx.screen_rect().width() - 80.).clamp(260., 580.);
        ui.set_width(width);
        ui.set_max_width(width);
        ui.label(RichText::new("Edit access").font(bench::display(24.)).color(bench::ink()));
        ui.label(RichText::new(access.message()).color(bench::accent()));
        ui.add_space(6.);
        egui::ScrollArea::vertical()
            .max_height((ctx.screen_rect().height() - 155.).max(105.))
            .show(ui, |ui| {
                if matches!(access, Access::Offline | Access::ConnectUsb | Access::ReadOnly) {
                    step(ui, "Use a spare keyboard over USB", "Verify its exact USB product and Rynk serial. Close other direct sessions for this board.");
                    if let Some(profile) = profile {
                        ui.label("If this board’s enrolled owner is running, stop that profile temporarily.");
                        command(ui, &format!("tmk-rmk-owner stop --profile {profile}"), "Copy stop command");
                    } else {
                        ui.label("If an owner is already running for this board, stop that exact owner before starting the edit session.");
                    }
                    step(ui, "Start a guarded session", "Use matching source builds of rmk-status and rmk-desktop. Replace both identity placeholders before running the owner command.");
                    ui.collapsing("Terminal commands", |ui| {
                        command(ui, concat!(
                            "rmk-status --serve --socket \"$XDG_RUNTIME_DIR/tmk-rmk/edit.sock\" \\\n",
                            "  --allow-key-edits --exact-device --transport usb \\\n",
                            "  --device 'EXACT_PRODUCT' --bound-edit-serial 'rynk:EXACT_SERIAL'"
                        ), "Copy owner command");
                        ui.label("With the owner running, open Workbench in a second terminal.");
                        command(ui, "rmk-desktop --socket \"$XDG_RUNTIME_DIR/tmk-rmk/edit.sock\"", "Copy Workbench command");
                    });
                    ui.add_space(8.);
                }
                step(ui, "Check the proposed change", "Select a key, choose Edit this key, pick a replacement, then choose Check change.");
                step(ui, "Confirm on the keyboard", "Review the change, choose Confirm & hold keys, then hold the two highlighted physical keys together. Workbench verifies the change and the keyboard lock.");
                if let Some(profile) = profile.filter(|_| matches!(access, Access::Offline | Access::ConnectUsb | Access::ReadOnly)) {
                    ui.collapsing("Return to your normal owner", |ui| {
                        ui.label("Close the edit window and stop the manual owner. Restart the enrolled profile if you want to restore automatic USB and Bluetooth switching.");
                        command(ui, &format!("tmk-rmk-owner start --profile {profile}"), "Copy restart command");
                    });
                }
            });
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            close = bench::ghost(ui, "Close", true);
            let offer = match access {
                Access::Offline | Access::ConnectUsb => Some(("Open Devices", Next::Devices)),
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
            .color(bench::ink()),
    );
    ui.label(RichText::new(description).color(bench::dim()));
    ui.add_space(4.);
}

fn command(ui: &mut egui::Ui, command: &str, copy: &str) {
    ui.add(egui::Label::new(RichText::new(command).font(bench::mono(11.))).wrap());
    if bench::ghost(ui, copy, true) {
        ui.ctx().copy_text(command.to_owned());
    }
}
