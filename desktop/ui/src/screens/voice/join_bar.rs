//! The foot of a voice channel's page before joining, where the call bar is
//! afterwards: "Beitreten", the microphone and headset to join with, and the
//! call's settings.

use egui::{Color32, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_i18n::voice as texts;

use super::session::{self, Room};
use super::{call_bar, chips, quick};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::shell::common;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{IconButton, rule_h};

pub use crate::theme::layout::DOCK_HEIGHT as HEIGHT;

const BUTTON: f32 = 44.0;
/// The buttons beside "Beitreten" on a page this narrow.
const SMALL_BUTTON: f32 = 36.0;
const NARROW: f32 = 320.0;
const EDGE: f32 = 8.0;
const GAP: f32 = 4.0;

/// Draws the bar into `rect`.
pub fn show(ui: &mut Ui, app: &mut AppCtx, room: &Room, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.painter().rect_filled(rect, 0.0, c.panel);
    rule_h(ui.painter(), c.border, rect.x_range(), rect.top());
    let cy = rect.center().y;
    if !room.allowed {
        reason(ui, room, rect);
        return;
    }
    let label = if room.elsewhere {
        texts::room_switch_here()
    } else {
        texts::room_join()
    };
    let size = if rect.width() < NARROW {
        SMALL_BUTTON
    } else {
        BUTTON
    };
    let beside = 2.0 * GAP + 3.0 * (size + GAP) - GAP;
    let join = chips::join_width(ui, label, rect.width() - 2.0 * EDGE - beside);
    let left = rect.center().x - (join + beside) / 2.0;
    let at = Rect::from_min_size(pos2(left.round(), cy - BUTTON / 2.0), vec2(join, BUTTON));
    let id = Id::unique(("voice-join", room.channel));
    let join = chips::join_button(ui, &theme, at, label, id);
    if let Some(name) = room.elsewhere_name.as_deref().filter(|_| room.elsewhere) {
        Tooltip::new(&texts::room_switch_note(name)).on_hover(&join, Side::Above);
    }
    if join.clicked() {
        session::join(ui.ctx(), app, room.server, room.channel);
    }
    let x = toggles(ui, app, join.rect.right() + 2.0 * GAP, cy, size);
    let gear = Rect::from_min_size(pos2(x, cy - size / 2.0), Vec2::splat(size));
    let label = gelabber_i18n::voice_settings::quick_call_settings();
    let button = IconButton::new(Icon::Gear, label).icon_size(icons::LG);
    let response = ui.put(gear, button.at(gear));
    quick::button(ui, app, response, gear, quick::Panel::Call);
}

/// Why there is no way in.
fn reason(ui: &mut Ui, room: &Room, rect: Rect) {
    let c = Theme::of(ui.ctx()).c;
    let why = if room.preview {
        texts::room_preview()
    } else if room.full {
        gelabber_i18n::auth::error_channel_full()
    } else {
        texts::room_no_permission()
    };
    let room_for = rect.width() - 32.0;
    let why = Block::wrapped(ui, why, text::UI, c.muted, room_for);
    let at = Rect::from_center_size(rect.center(), why.size());
    why.paint(ui.painter(), at.min);
    let id = Id::unique(("voice-no-join", room.channel));
    let said = ui.interact(at, id, Sense::hover());
    crate::widgets::announce(&said, egui::Role::Label, &why.visible_text());
}

/// The microphone and headset a join starts with, beside "Beitreten"
/// (GEL-114, `JoinAudioToggles`): as this device keeps them; in a call
/// elsewhere that call's, which a switch keeps, except the AFK channel's
/// mute (GEL-198). The call bar's names, icons and rule; closed reads as
/// there. Returns where the row goes on.
fn toggles(ui: &mut Ui, app: &mut AppCtx, mut x: f32, cy: f32, size: f32) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let in_call = app.call.with_state(session::joined).is_some();
    let (mic_off, deafened) = if in_call {
        let headset_closed = app.call.with_state(|s| s.headset_closed());
        (app.call.start_muted(), headset_closed)
    } else {
        let p = crate::screens::settings::prefs::get(ui.ctx());
        (p.join_muted || p.join_deafened, p.join_deafened)
    };
    for (key, icon, name, off) in [
        (
            call_bar::CallKey::Mute,
            if mic_off { Icon::MicOff } else { Icon::Mic },
            texts::controls_mute(),
            mic_off,
        ),
        (
            call_bar::CallKey::Deafen,
            if deafened {
                Icon::HeadsetOff
            } else {
                Icon::Headset
            },
            texts::controls_deafen(),
            deafened,
        ),
    ] {
        let mute = key == call_bar::CallKey::Mute;
        let r = Rect::from_min_size(pos2(x, cy - size / 2.0), Vec2::splat(size));
        x += size + GAP;
        let response = common::click(ui, r, Id::unique(("voice-join-toggle", mute)));
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, off, name));
        // Only the words: the shortcuts work in a call.
        let (title, _) = call_bar::call_tip(ui.ctx(), key, off);
        Tooltip::new(title).on_hover_or_focus(&response, Side::Above);
        let (fill, fg) = if off {
            (mix(c.surface, c.danger_bg, 0.16), c.danger)
        } else if response.hovered() {
            (c.hover, c.text)
        } else {
            (Color32::TRANSPARENT, c.text)
        };
        let radius = corner(theme.radius.sm);
        ui.painter().rect_filled(r, radius, fill);
        icons::paint_centered(ui.painter(), icon, r, icons::LG, fg);
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(ui.painter(), r, theme.radius.sm, &theme);
        }
        if response.clicked() {
            match (in_call, mute) {
                (true, true) => app.call.toggle_start_mute(),
                (true, false) => app.call.toggle_deafen(),
                (false, _) => crate::screens::settings::prefs::update(ui.ctx(), |p| {
                    (p.join_muted, p.join_deafened) =
                        toggled_start(p.join_muted, p.join_deafened, mute);
                }),
            }
        }
    }
    x
}

/// The kept start after a press outside a call, by the call bar's rule:
/// opening the microphone while deafened turns the headset on too; the
/// headset leaves the microphone choice as it is.
fn toggled_start(muted: bool, deafened: bool, mute: bool) -> (bool, bool) {
    if mute {
        let muted = !(muted || deafened);
        (muted, deafened && muted)
    } else {
        (muted, !deafened)
    }
}
