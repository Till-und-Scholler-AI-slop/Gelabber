//! Raum (GEL-205): the table the people of a call without pictures sit
//! around, and its free seats; a press on one moves there. The people are
//! the stage's own places ([`super::place`]), which glide to their seats.

use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2};
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::session::Room;
use super::{look, stage, tile};
use crate::app::AppCtx;
use crate::screens::shell::common;

use crate::theme::{Theme, corner};

/// A free seat's cushion, of the avatar's size.
const FREE_CUSHION: f32 = 0.75;

/// The free seat `seat` of `channel`'s room view.
pub(super) fn free_seat_id(channel: Uuid, seat: usize) -> Id {
    Id::unique(("voice-room-seat", channel, seat))
}

/// The circle of whoever sits on the seat at `rect`, over their name.
pub fn circle(rect: Rect) -> Rect {
    let size = stage::seat_avatar(rect.height());
    let top = rect.center().y - (size + stage::NAME) / 2.0;
    let left = rect.center().x - size / 2.0;
    Rect::from_min_size(pos2(left.round(), top.round()), Vec2::splat(size))
}

/// The table in `stage`; its seats follow with [`free_seat`] and the people
/// on theirs. `seats` holds the index of who sits there among the room's
/// occupants.
pub fn table(
    ui: &mut Ui,
    room: &Room,
    seats: &[Option<usize>],
    stage: Rect,
    rects: &stage::RoomRects,
) {
    let id = Id::unique(("voice-room-seats", room.channel));
    let list = ui.interact(stage, id, Sense::hover());
    crate::widgets::announce(&list, egui::Role::List, texts::room_seats());
    let c = Theme::of(ui.ctx()).c;
    let table = rects.table.on(stage.min);
    ui.painter().rect(
        table,
        corner(table.height() / 2.0),
        c.surface,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    follow_focus(ui.ctx(), room, seats);
}

/// A free seat over `rect`: a press takes it.
pub fn free_seat(ui: &Ui, app: &AppCtx, room: &Room, seat: usize, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let center = circle(rect).center();
    let cushion = stage::seat_avatar(rect.height()) * FREE_CUSHION;
    let name = texts::room_take_seat(seat + 1);
    let response = common::click(ui, rect, free_seat_id(room.channel, seat));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let (ring, fill) = if response.hovered() {
        (c.accent, c.selected)
    } else {
        (c.border_strong, Color32::TRANSPARENT)
    };
    ui.painter().circle_filled(center, cushion / 2.0, fill);
    look::dashed_circle(ui.painter(), center, cushion / 2.0, 1.5, ring);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.lg, &theme);
    }
    if response.clicked() {
        app.client.take_seat(room.server, room.channel, seat as u8);
        if response.has_focus() {
            ui.data_mut(|d| d.insert_temp(wanted_id(), (room.channel, seat)));
        }
    }
    response.on_hover_text(name);
}

/// The seat the keyboard asked for.
fn wanted_id() -> Id {
    Id::unique("voice-room-seat-wanted")
}

/// A seat's button goes once someone sits there, and the focus with it: it
/// moves on to the own seat.
fn follow_focus(ctx: &egui::Context, room: &Room, seats: &[Option<usize>]) {
    let wanted: Option<(Uuid, usize)> = ctx.data(|d| d.get_temp(wanted_id()));
    let Some((channel, seat)) = wanted else {
        return;
    };
    let free = channel == room.channel && seats.get(seat).is_some_and(Option::is_none);
    if free {
        return;
    }
    ctx.data_mut(|d| d.remove::<(Uuid, usize)>(wanted_id()));
    let button = free_seat_id(channel, seat);
    if let Some(me) = room.me
        && ctx.memory(|m| m.focused().is_none_or(|f| f == button))
    {
        ctx.memory_mut(|m| m.request_focus(tile::avatar_id(me)));
    }
}
