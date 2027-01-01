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
            Self::Offline => "Choose your keyboard first.",
            Self::ConnectUsb => "Plug in this keyboard with a USB data cable.",
            Self::ReadOnly => "You are in Read only. Open Edit to change keys.",
            Self::Reading => "Reading your keyboard…",
            Self::Refresh => "Read the current layout before changing a key.",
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
    TakeControl,
    CheckTakeControl,
    Refresh,
    DefaultLayout,
}

pub(crate) fn guide(
    ctx: &egui::Context,
    access: Access,
    profile: Option<&str>,
    can_start_guarded:bool,
    takeover_message:Option<&str>,
    can_takeover:bool,
) -> (bool, Option<Next>) {
    let mut close = false;
    let mut next = None;
    let response = egui::Modal::new(egui::Id::new("edit-access")).show(ctx, |ui| {
        let width = (ctx.screen_rect().width() - 80.).clamp(260., 580.);
        ui.set_width(width);
        ui.set_max_width(width);
        ui.label(RichText::new("Edit").font(bench::display(24.)).color(bench::ink()));
        ui.label(RichText::new(access.message()).color(bench::accent()));
        ui.add_space(6.);
        egui::ScrollArea::vertical()
            .max_height((ctx.screen_rect().height() - 155.).max(105.))
            .show(ui, |ui| {
                if matches!(access, Access::Offline | Access::ConnectUsb | Access::ReadOnly) {
                    if can_start_guarded {
                        step(ui,"Open Edit","This switches the exact selected USB keyboard from Read only to Edit. It does not change keys yet.");
                    } else if let Some(message)=takeover_message {
                        step(ui,"Switch to Edit",message);
                        ui.label("Only this managed keyboard can switch to Edit. Closing Edit attempts to resume the existing read-only owner. Another app is never force-closed.");
                    } else {
                        step(ui,"Choose your keyboard","Open Read only or Edit from Devices. If the USB interface is busy, close the configurator using that keyboard.");
                        if profile.is_some(){ui.label("This saved keyboard is connected in Read only. The current session cannot take control; no other board will be disconnected.");}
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
                Access::ReadOnly if can_start_guarded => Some(("Edit", Next::StartGuarded)),
                Access::ReadOnly if can_takeover => Some(("Take control",Next::TakeControl)),
                Access::ReadOnly if takeover_message.is_some() => Some(("Check again",Next::CheckTakeControl)),
                Access::Offline | Access::ConnectUsb | Access::ReadOnly => Some(("Choose keyboard", Next::Devices)),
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

