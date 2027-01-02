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

/// Only show the next necessary action. The transaction editor itself owns
/// review and physical confirmations, so this access screen does not repeat
/// future instructions or imply authorization before a guarded session.
pub(crate) fn guide(
    ctx: &egui::Context,
    access: Access,
    target:Option<&str>,
    notice:Option<&str>,
    opening:bool,
    can_start_guarded:bool,
    takeover_message:Option<&str>,
    can_takeover:bool,
) -> (bool, Option<Next>) {
    let mut close=false;
    let mut next=None;
    let response=egui::Modal::new(egui::Id::new("edit-access"))
        .frame(egui::Frame::new().fill(bench::plate_color()).stroke(egui::Stroke::new(1.,bench::etch_color()))
            .corner_radius(12).inner_margin(egui::Margin::same(18)))
        .show(ctx,|ui|{
            let width=(ctx.screen_rect().width()-54.).clamp(240.,420.);
            ui.set_width(width);ui.set_max_width(width);
            ui.horizontal(|ui|{
                if let Some(key)=target{ui.label(RichText::new(format!("Edit {key}")).font(bench::display(24.)).color(bench::ink()));}
                else{ui.label(RichText::new("Edit keyboard").font(bench::display(24.)).color(bench::ink()));}
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{close=bench::close_icon(ui,"Cancel edit");});
            });
            ui.add_space(8.);
            if let Some(message)=notice{ui.label(message);return}
            let checking=takeover_message.is_some_and(|m|m.starts_with("Checking whether"));
            let (copy,offer,waiting)=match access{
                Access::ReadOnly if can_start_guarded=>("Open Edit for this keyboard. No keys will change yet.",Some(("Open Edit",Next::StartGuarded)),false),
                Access::ReadOnly if can_takeover=>("Open Edit for this keyboard. Its read-only connection pauses until you close Edit.",Some(("Open Edit",Next::TakeControl)),false),
                Access::ReadOnly if checking=>("Checking this keyboard…",None,true),
                Access::ReadOnly if takeover_message.is_some()=>("This connection is not ready for Edit. Check it again.",Some(("Check again",Next::CheckTakeControl)),false),
                Access::ReadOnly=>("Choose this keyboard's USB connection to edit it.",Some(("Choose keyboard",Next::Devices)),false),
                Access::ConnectUsb=>("Plug in this keyboard with a USB data cable.",Some(("Choose keyboard",Next::Devices)),false),
                Access::Offline=>("Reconnect this keyboard to edit.",Some(("Choose keyboard",Next::Devices)),false),
                Access::Reading=>("Reading the selected keyboard…",None,true),
                Access::Refresh=>("Read the layout again before editing.",Some(("Re-read layout",Next::Refresh)),false),
                Access::Relock=>("Wait for the current unlock to finish, then re-read.",Some(("Re-read layout",Next::Refresh)),false),
                Access::DefaultLayout=>("Edit keys in the default layout.",Some(("Use default layout",Next::DefaultLayout)),false),
                Access::UnsupportedKey=>("This binding cannot be edited in the ordinary key editor.",None,false),
                Access::Ready=>("Click a key to edit it.",None,false),
            };
            ui.horizontal(|ui|{if waiting{ui.spinner();}ui.label(RichText::new(copy).color(bench::ink()));});
            if let Some(message)=takeover_message.filter(|_|!checking&&!can_takeover&&!can_start_guarded){
                ui.collapsing("Connection details",|ui|{ui.label(RichText::new(message).small().color(bench::dim()));});
            }
            ui.add_space(12.);
            ui.horizontal_wrapped(|ui|{
                if let Some((label,action))=offer{if bench::primary(ui,label,true){next=Some(action);close=true;}}
                if opening||waiting{if bench::ghost(ui,"Cancel",true){close=true;}}
            });
    });
    (close||response.should_close(),next)
}
