//! Raum (GEL-205, web voice/RoomView.tsx): the people in a call without
//! pictures on seats around a table, each with the marks and the menu of
//! their tile. A press on a free seat moves there. Where the room does not
//! fit, as beside the chat, the seats are a list in their order.

use egui::{Color32, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::session::{Person, Room};
use super::{look, stage, tile};
use crate::app::AppCtx;
use crate::screens::settings::prefs;
use crate::screens::shell::common;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, motion};

/// A free seat's cushion, of the avatar's size.
const FREE_CUSHION: f32 = 0.75;
/// The list (`.voice-seat-list`).
const ROW: f32 = 48.0;
const ROW_GAP: f32 = 4.0;
const LIST_WIDTH: f32 = 480.0;

/// The free seat `seat` of `channel`'s room view.
pub(super) fn free_seat_id(channel: Uuid, seat: usize) -> Id {
    Id::unique(("voice-room-seat", channel, seat))
}

/// Draws the room into `stage`; `seats` holds the index of who sits there
/// among the room's occupants.
pub fn show(ui: &mut Ui, app: &mut AppCtx, room: &Room, seats: &[Option<usize>], stage: Rect) {
    let list = ui.interact(
        stage,
        Id::unique(("voice-room-seats", room.channel)),
        Sense::hover(),
    );
    crate::widgets::announce(&list, egui::Role::List, texts::room_seats());
    let (w, h) = (stage.width().floor() as i32, stage.height().floor() as i32);
    if let Some(rects) = stage::room_rects(seats.len(), w, h) {
        around_the_table(ui, app, room, seats, stage, &rects);
    } else {
        egui::ScrollArea::vertical()
            .id_salt(("voice-seat-list", room.channel))
            .auto_shrink([false, false])
            .show(
                &mut ui.new_child(egui::UiBuilder::new().max_rect(stage)),
                |ui| as_a_list(ui, app, room, seats),
            );
    }
    follow_focus(ui.ctx(), room, seats);
}

fn around_the_table(
    ui: &mut Ui,
    app: &mut AppCtx,
    room: &Room,
    seats: &[Option<usize>],
    stage: Rect,
    rects: &stage::RoomRects,
) {
    let c = Theme::of(ui.ctx()).c;
    let table = rects.table.on(stage.min);
    ui.painter().rect(
        table,
        corner(table.height() / 2.0),
        c.surface,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    for (seat, rect) in rects.seats.iter().enumerate() {
        let rect = rect.on(stage.min);
        match seats[seat] {
            Some(person) => {
                let p = &room.occupants[person];
                let rect = glide(ui.ctx(), p, seat, rect);
                tile::person_tile(ui, app, rect, room.server, p, true);
            }
            None => {
                let cushion = stage::seat_avatar(rect.height()) * FREE_CUSHION;
                let (response, name) = free_seat(ui, app, room, seat, rect, rect.center(), cushion);
                response.on_hover_text(name);
            }
        }
    }
}

fn as_a_list(ui: &mut Ui, app: &mut AppCtx, room: &Room, seats: &[Option<usize>]) {
    let c = Theme::of(ui.ctx()).c;
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let width = ui.available_width().min(LIST_WIDTH);
    for (seat, person) in seats.iter().enumerate() {
        let (_, rect) = ui.allocate_space(vec2(width, ROW));
        ui.add_space(ROW_GAP);
        if let Some(person) = *person {
            tile::seat_row(ui, app, rect, room.server, &room.occupants[person]);
            continue;
        }
        let at = pos2(rect.left() + 4.0 + tile::ROW_AVATAR / 2.0, rect.center().y);
        let (response, name) = free_seat(ui, app, room, seat, rect, at, tile::ROW_AVATAR);
        let ink = if response.hovered() { c.text } else { c.muted };
        let label = Block::single(ui, &name, text::UI, ink);
        let x = at.x + tile::ROW_AVATAR / 2.0 + 12.0;
        common::paint_mid(ui.painter(), &label, x, rect.center().y);
    }
}

/// A free seat over `rect`, its dashed cushion at `center`: a press takes
/// it. Returns its name too.
fn free_seat(
    ui: &Ui,
    app: &AppCtx,
    room: &Room,
    seat: usize,
    rect: Rect,
    center: Pos2,
    cushion: f32,
) -> (Response, String) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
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
    (response, name)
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
        ctx.memory_mut(|m| m.request_focus(tile::room_avatar_id(me)));
    }
}

/// Where someone was drawn last, to glide from there to another seat.
#[derive(Clone, Copy)]
struct Seen {
    seat: usize,
    at: Pos2,
    from: Pos2,
    moved: f64,
    frame: u64,
}

/// `rect` on the way from the seat the person left, unless "Bewegung
/// reduzieren" is on.
fn glide(ctx: &egui::Context, p: &Person, seat: usize, rect: Rect) -> Rect {
    let id = Id::unique(("voice-room-glide", p.id));
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let before: Option<Seen> = ctx.data(|d| d.get_temp(id));
    let mut seen = before.filter(|s| s.frame + 1 >= frame).unwrap_or(Seen {
        seat,
        at: rect.min,
        from: rect.min,
        moved: f64::NEG_INFINITY,
        frame,
    });
    if seen.seat != seat {
        (seen.seat, seen.from, seen.moved) = (seat, seen.at, now);
    }
    let t = ((now - seen.moved) / f64::from(motion::LARGE)).min(1.0) as f32;
    seen.at = if t >= 1.0 || prefs::get(ctx).reduced_motion {
        rect.min
    } else {
        ctx.request_repaint();
        rect.min + (seen.from - rect.min) * (1.0 - t).powi(3)
    };
    seen.frame = frame;
    ctx.data_mut(|d| d.insert_temp(id, seen));
    Rect::from_min_size(seen.at, rect.size())
}
