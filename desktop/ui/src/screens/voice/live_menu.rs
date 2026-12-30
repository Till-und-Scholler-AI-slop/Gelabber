//! Going live, and what the angle of the Live button sets. The source is
//! chosen in the system's own picker, which is the only way to it on
//! Windows and Wayland.

use egui::Ui;
use gelabber_call::{Call, LiveSeat, VideoKey};
use gelabber_i18n::{settings as settings_texts, voice as texts};

use super::{menu, picture_stats};
use crate::icons::Icon;
use crate::screens::settings::prefs::{self, Prefs};
use crate::theme::space;
use crate::widgets::Button;

/// The menu's levels.
pub const MAIN: usize = 0;
const QUALITY: usize = 1;

/// Why going live is not on offer now, if it is not: the right is missing,
/// or it came after the seat was taken (GEL-234).
pub fn unavailable(can_live: bool, seat: LiveSeat) -> Option<&'static str> {
    if !can_live {
        return Some(texts::live_not_allowed());
    }
    match seat {
        LiveSeat::Ready => None,
        LiveSeat::Outdated => Some(texts::live_rejoin_needed()),
        LiveSeat::Renewing => Some(texts::live_rejoining()),
    }
}

/// `sharesSourceAudio` in the desktop app, whose capture leaves itself out.
fn with_sound(p: &Prefs) -> bool {
    p.source_audio_share != "off"
}

/// Opens the system's picker.
pub fn start(ctx: &egui::Context, call: &Call) {
    call.start_live(with_sound(&prefs::get(ctx)));
}

/// What a press in the menu asks of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Close,
    Level(usize),
}

/// The own Live while its source runs: its picture, and how many watch it.
pub type Own = Option<(VideoKey, usize)>;

/// The menu on `level`, also inside "…".
pub fn show(ui: &mut Ui, call: &Call, level: usize, can_live: bool, own: Own) -> Option<Next> {
    let ctx = ui.ctx().clone();
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    let next = if level == QUALITY {
        let back = menu::back(ui, settings_texts::media_quality_label());
        quality(ui, call, &mut p, own);
        back.then_some(Next::Level(MAIN))
    } else {
        rows(ui, call, &mut p, can_live, own.is_some())
    };
    if p != before {
        prefs::update(&ctx, |q| *q = p);
    }
    next
}

fn rows(ui: &mut Ui, call: &Call, p: &mut Prefs, can_live: bool, running: bool) -> Option<Next> {
    let (live, seat) = call.with_state(|s| (s.live, s.live_seat));
    let mut next = None;
    if !live && let Some(why) = unavailable(can_live, seat) {
        menu::note(ui, why, egui::Role::Status);
        if can_live && seat == LiveSeat::Outdated {
            let again = Button::new(texts::live_rejoin()).small().primary();
            ui.horizontal(|ui| {
                ui.add_space(space::S2);
                if ui.add(again).clicked() {
                    call.renew_live_seat();
                }
            });
            ui.add_space(space::S2);
        }
        return None;
    }
    if live && running && menu::action(ui, Icon::Screen, texts::live_switch_source(), false) {
        call.switch_live_source();
        next = Some(Next::Close);
    }
    let sound = with_sound(p);
    if menu::switch(ui, Some(Icon::Speaker), texts::live_share_sound(), sound) {
        p.source_audio_share = if sound { "off" } else { "on" }.into();
    }
    if menu::onwards(ui, Icon::Gear, settings_texts::media_quality_label()) {
        next = Some(Next::Level(QUALITY));
    }
    next
}

/// Resolution, frame rate and "Text scharf halten".
fn quality(ui: &mut Ui, call: &Call, p: &mut Prefs, own: Own) {
    ui.add_space(space::S1);
    let pad = egui::Margin::symmetric(space::S2 as i8, 0);
    egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        crate::screens::settings::media::live_quality(ui, call, p);
        if let Some((key, watchers)) = own {
            ui.add_space(space::S2);
            let width = ui.available_width();
            picture_stats::sending(ui, call, key, watchers, width);
        }
    });
    ui.add_space(space::S1);
    let sharp = p.screen_mode == "sharp";
    if menu::switch(ui, None, texts::live_keep_sharp(), sharp) {
        p.screen_mode = if sharp { "smooth" } else { "sharp" }.into();
    }
}
