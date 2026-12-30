//! One place on the stage: the person's circle with their name under it,
//! the light that follows their voice, a sign where they cannot speak or
//! hear, and their menu. A place that waits for someone is dashed: the own
//! one before joining, and those of whoever can be fetched into the call.

use egui::epaint::Shadow;
use egui::{Color32, Id, Rect, Response, Sense, Ui, UiBuilder, Vec2, pos2};
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::session::Person;
use super::{look, tile, volume};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::shell::common;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, motion};
use crate::widgets::{self, eased};

/// How a place is lit.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    /// 0 before joining, 1 in the call.
    pub room: f32,
    /// How much someone speaks: who does not steps back.
    pub voices: f32,
}

/// How bright a circle is in the half dark, and how far it steps back while
/// someone else speaks.
const DIM: f32 = 0.55;
const BACK: f32 = 0.22;

/// Where a place is drawn in this frame, on its way or not.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub place: Rect,
    pub circle: Rect,
    /// 0 to 1: it comes in or goes.
    pub shown: f32,
    /// 0 to 1: the camera's picture has taken the circle's place.
    pub picture: f32,
    /// On a seat of the room view: the circle lies on a cushion.
    pub seat: bool,
}

/// The same `ui`, this faint.
pub(super) fn child(ui: &mut Ui, opacity: f32) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().max_rect(ui.max_rect()));
    child.multiply_opacity(opacity);
    child
}

/// The name's size goes with the circle's.
fn name_style(circle: Rect) -> TextStyle {
    if circle.height() >= 72.0 {
        text::UI.weight(600.0)
    } else {
        text::META.weight(600.0)
    }
}

/// Paints `block` in the middle under `circle`; returns its rect.
fn under(ui: &Ui, circle: Rect, block: &Block) -> Rect {
    let min = pos2(
        circle.center().x - block.width() / 2.0,
        circle.bottom() + 6.0,
    );
    block.paint(ui.painter(), min);
    Rect::from_min_size(min, block.size())
}

/// The initials in a circle this large.
fn initials(circle: Rect) -> f32 {
    (circle.height() * 0.36).round()
}

/// Someone in the channel.
pub fn person(ui: &mut Ui, app: &mut AppCtx, server: Uuid, p: &Person, at: At, light: Light) {
    let id = Id::unique(("stage-place", p.id));
    let body = ui.interact(at.place, id, Sense::CLICK);
    let name = paint(ui, app, p, at, light);
    if at.picture >= 1.0 {
        return;
    }
    let state = ui.interact(name, id.with("name"), Sense::hover());
    let said = texts::place_state(&shown_name(p), &p.status());
    widgets::announce(&state, egui::Role::Label, &said);
    let face = tile::avatar_button(ui, app, at.circle, tile::avatar_id(p.id), server, p);
    if p.member && !p.me {
        let min = pos2(at.place.right() - 28.0, at.place.top());
        let more = Rect::from_min_size(min, Vec2::splat(28.0));
        let asked = body.secondary_clicked() || face.secondary_clicked();
        tile::person_more(ui, p, more, at.place, asked);
    }
}

fn shown_name(p: &Person) -> String {
    if p.me {
        texts::people_you(&p.name)
    } else {
        p.name.clone()
    }
}

/// The circle, the light and the name, for someone who is leaving too.
/// Returns where the name is.
pub fn paint(ui: &mut Ui, app: &AppCtx, p: &Person, at: At, light: Light) -> Rect {
    let c = Theme::of(ui.ctx()).c;
    let circle = at.circle;
    let visible = at.shown * (1.0 - at.picture);
    let ui = &mut child(ui, visible);
    if at.seat && visible > 0.0 {
        let r = circle.width() / 2.0 + CUSHION;
        ui.painter().circle_filled(circle.center(), r, c.selected);
    }
    let voice = look::speaking(ui, (Some(p.id), &p.account), Some(p.id), p.speaking);
    let ink = widgets::lerp(c.muted, c.text, light.room);
    let name = crate::name::Name::new(ui, &p.name_style, name_style(circle));
    let name = name.line(ui, &shown_name(p), ink, at.place.width());
    let name = under(ui, circle, &name);
    if visible <= 0.0 {
        return name;
    }
    glow(ui, circle, voice.light());
    let dim = egui::lerp(DIM..=1.0, light.room);
    let back = 1.0 - BACK * light.voices * (1.0 - voice.share);
    look::avatar(
        &child(ui, dim * back),
        app.images,
        circle,
        Some(p.id),
        &p.account,
        p.avatar.as_deref(),
        initials(circle),
        c.bg,
        p.frame,
        p.speaking,
    );
    signs(ui, circle, p);
    if !p.me && at.place.height() > super::stage::ROW.1 {
        let level = volume::level(ui.ctx(), p.id);
        let min = at.place.min + Vec2::splat(8.0);
        volume::chip(ui, ui.painter(), min.x, min.y + 7.0, level);
    }
    name
}

/// How far a seat's cushion reaches past the circle on it.
const CUSHION: f32 = 7.0;

/// The light on whoever speaks, around the circle.
fn glow(ui: &Ui, circle: Rect, share: f32) {
    if share <= 0.0 {
        return;
    }
    let c = Theme::of(ui.ctx()).c;
    let reach = (circle.width() * 0.35).clamp(16.0, 56.0) as u8;
    let light = Shadow {
        offset: [0, 0],
        blur: reach,
        spread: reach / 3,
        color: c.accent.gamma_multiply(0.28 * share),
    };
    let round = corner(circle.width() / 2.0);
    ui.painter().add(light.as_shape(circle, round));
}

/// One sign at the circle's foot: they hear nobody, or cannot be heard; on
/// its other side, that this device plays nothing of them.
fn signs(ui: &Ui, circle: Rect, p: &Person) {
    let c = Theme::of(ui.ctx()).c;
    let sign = |right: bool, icon: Icon, ink: Color32, share: f32| {
        if share <= 0.0 {
            return;
        }
        let size = (circle.width() * 0.3).clamp(18.0, 28.0).round();
        let reach = circle.width() / 2.0 * std::f32::consts::FRAC_1_SQRT_2;
        let side = if right { reach } else { -reach };
        let at = circle.center() + egui::vec2(side, reach);
        let painter = ui.painter();
        painter.circle_filled(at, size / 2.0, c.bg.gamma_multiply(share));
        let place = Rect::from_center_size(at, Vec2::splat(size));
        let ink = ink.gamma_multiply(share);
        icons::paint_centered(painter, icon, place, (size * 0.62).round(), ink);
    };
    let on = |mark: &str, on: bool| widgets::motion::toggled(ui.ctx(), ("sign", mark, p.id), on);
    let held = |by_moderator: bool| if by_moderator { c.danger } else { c.muted };
    let deaf = on("deaf", p.headset_off());
    let mute = on("mute", p.mic_off() && !p.headset_off());
    sign(true, Icon::HeadsetOff, held(p.moderator_deafened), deaf);
    sign(true, Icon::MicOff, held(p.moderator_muted), mute);
    let off = !p.me && volume::level(ui.ctx(), p.id).muted;
    sign(false, Icon::SpeakerOff, c.muted, on("off", off));
}

/// Who a dashed place is for.
#[derive(Clone, Debug)]
pub struct Guest {
    pub id: Uuid,
    pub name: String,
    pub avatar: Option<String>,
    /// They were rung, and may be again later.
    pub asked: bool,
}

/// The dashed circle with the person's picture in the half dark.
fn waiting(ui: &mut Ui, app: &AppCtx, circle: Rect, guest: &Guest, lit: bool, pulse: f32) {
    let c = Theme::of(ui.ctx()).c;
    let inner = circle.shrink(5.0);
    let hover = eased(
        ui.ctx(),
        Id::unique(("stage-waiting", guest.id)),
        lit,
        c.border_strong,
        c.accent,
    );
    look::dashed_circle(
        ui.painter(),
        circle.center(),
        circle.width() / 2.0,
        1.5,
        widgets::lerp(hover, c.accent, pulse),
    );
    common::avatar(
        &child(ui, if lit { 0.75 } else { DIM }),
        app.images,
        inner,
        Some(guest.id),
        &guest.name,
        guest.avatar.as_deref(),
        initials(inner),
        1.0,
        c.bg,
    );
}

/// The own place before joining; true once pressed. It takes no focus and
/// has no name: the keyboard and screen readers have the one "Beitreten".
pub fn own(ui: &mut Ui, app: &AppCtx, at: At, guest: &Guest) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let id = Id::unique(("stage-place", guest.id));
    let body = ui.interact(at.place, id, Sense::CLICK);
    let ui = &mut child(ui, at.shown);
    waiting(ui, app, at.circle, guest, body.hovered(), 0.0);
    let ink = if body.hovered() { c.text } else { c.muted };
    let label = Block::single(ui, texts::place_own(), name_style(at.circle), ink);
    under(ui, at.circle, &label);
    hand(ui, &body);
    body.clicked()
}

/// "Anrufen": someone who is online and not here; true once pressed. While
/// they are asked the circle pulses.
pub fn invite(ui: &mut Ui, app: &AppCtx, at: At, guest: &Guest) -> bool {
    let asked = guest.asked;
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let id = Id::unique(("stage-invite", guest.id));
    let sense = if asked {
        Sense::hover()
    } else {
        Sense::click()
    };
    let body = ui.interact(at.place, id, sense);
    let said = if asked {
        texts::place_state(&guest.name, texts::ring_asked())
    } else {
        texts::place_fetch_name(&guest.name)
    };
    body.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !asked, &said));
    let ui = &mut child(ui, at.shown);
    let pulse = if asked {
        look::waiting_opacity(ui)
    } else {
        0.0
    };
    waiting(ui, app, at.circle, guest, body.hovered(), pulse);
    let width = at.place.width();
    let name = text::line(ui, &guest.name, text::META.weight(600.0), c.muted, width);
    let name = under(ui, at.circle, &name);
    let (word, ink) = if asked {
        (texts::ring_asked(), c.muted)
    } else {
        (texts::place_fetch(), c.text)
    };
    let word = Block::single(ui, word, text::META, ink);
    let x = at.circle.center().x - word.width() / 2.0;
    word.paint(ui.painter(), pos2(x, name.bottom()));
    focused(ui, &body, at.place, theme.radius.lg);
    if !asked {
        hand(ui, &body);
    }
    body.clicked()
}

/// "Mitglieder anrufen" after the last place; true once pressed.
pub fn plus(ui: &mut Ui, at: Rect, shown: f32) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let response = ui.interact(at, plus_id(), Sense::click());
    let label = texts::ring_open();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let ui = &mut child(ui, shown);
    let lit = response.hovered();
    let from = Color32::TRANSPARENT;
    let fill = eased(ui.ctx(), response.id.with("fill"), lit, from, c.hover);
    let r = at.width() / 2.0;
    ui.painter().circle_filled(at.center(), r, fill);
    look::dashed_circle(ui.painter(), at.center(), r, 1.5, c.border_strong);
    let ink = if lit { c.text } else { c.muted };
    icons::paint_centered(ui.painter(), Icon::Plus, at, icons::LG, ink);
    focused(ui, &response, at, r);
    hand(ui, &response);
    widgets::tooltip::Tooltip::new(label).on_hover(&response, widgets::tooltip::Side::Above);
    response.clicked()
}

pub(super) fn plus_id() -> Id {
    Id::unique("stage-plus")
}

fn focused(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() && widgets::keyboard_focus(ui.ctx()) {
        widgets::focus_ring(ui.painter(), rect, radius, &Theme::of(ui.ctx()));
    }
}

fn hand(ui: &Ui, response: &Response) {
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// How much anyone in the channel speaks, for [`Light::voices`].
pub fn voices(ui: &Ui, channel: Uuid, people: &[Person]) -> f32 {
    let someone = people.iter().any(|p| p.speaking);
    look::speaking(ui, ("anyone", channel), None, someone).share
}

/// The light in the channel: on in 200 ms as one joins, off in 150 ms.
pub fn room_light(ctx: &egui::Context, channel: Uuid, here: bool) -> f32 {
    let seconds = if here { motion::PANEL } else { motion::SMALL };
    widgets::motion::toggled_in(ctx, ("stage-light", channel), here, seconds)
}
