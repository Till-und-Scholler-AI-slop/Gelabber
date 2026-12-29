//! Moving channels and categories in the channel list, for everyone
//! (GEL-174) or, among the pinned channels, for the user alone (GEL-182; the
//! web's `components/useChannelMoves.ts`): by dragging a row, with
//! Strg/⌘+Umschalt+↑/↓ on a focused one, and from its menu.

use std::ops::Range;

use egui::{Context, Id, Rect, Response, Ui, Vec2, pos2};
use gelabber_client::rank::Direction;
use gelabber_client::{ListMove, ListRow, ListSlot, ServerDetail, SlotKind};
use gelabber_i18n::{servers, shell};
use uuid::Uuid;

use super::arranging;
use super::channel_sidebar::{Listed, listed};
use super::collapsed;
use super::personal_list::{self, Personal, PinMove};
use crate::app::AppCtx;
use crate::theme::Theme;

/// The list's name for [`arranging`].
const LIST: &str = "channels";

/// How long a channel is held over a folded category until it opens, in
/// seconds.
const OPEN_AFTER: f64 = 0.5;

/// A row the mouse carries.
#[derive(Clone, Debug)]
pub(super) struct Drag {
    pub row: ListRow,
    /// The row's corner, seen from the pointer.
    pub grab: Vec2,
    /// The folded category it is held over, and since when.
    held: Option<(Uuid, f64)>,
    /// The categories that opened on the way.
    opened: Vec<Uuid>,
    /// Where it would go, over the list only.
    drop: Option<Drop>,
    /// The slot the others make room before; `None` in its own place.
    gap: Option<usize>,
}

/// The list as it is drawn.
pub(super) struct View<'a> {
    pub server: &'a ServerDetail,
    pub personal: &'a Personal,
    pub slots: Vec<ListSlot>,
    /// How many of the `slots` at the top belong to the pinned channels.
    pub pins: usize,
    /// Where each row stands, with room for the carried one.
    pub tops: Vec<f32>,
    /// The carried row, with the people in it or the channels of it.
    pub block: Range<usize>,
}

/// A move in the order for everyone, or among the pinned channels.
#[derive(Clone, Copy, Debug)]
pub(super) enum Made {
    Shared(ListMove),
    Pin(PinMove),
}

/// How far down the list the row goes, and its move.
#[derive(Clone, Copy, Debug)]
pub(super) struct Drop {
    top: f32,
    pub made: Made,
}

impl<'a> View<'a> {
    pub fn new(
        server: &'a ServerDetail,
        personal: &'a Personal,
        slots: Vec<ListSlot>,
        pins: usize,
        carried: Option<&Drag>,
    ) -> Self {
        let own = |slot: &ListSlot| matches!((slot.kind, carried), (SlotKind::Row(row), Some(drag)) if row == drag.row);
        let block = slots.iter().position(own).map_or(0..0, |at| {
            let whole = matches!(slots[at].kind, SlotKind::Row(ListRow::Category(_)));
            let inside = slots[at + 1..].iter().take_while(|slot| match slot.kind {
                SlotKind::People => true,
                SlotKind::Row(ListRow::Channel(_)) | SlotKind::Empty => whole,
                SlotKind::Row(ListRow::Category(_)) | SlotKind::Heading => false,
            });
            at..at + 1 + inside.count()
        });
        let gap = carried.and_then(|drag| drag.gap).unwrap_or(block.start);
        let heights = heights(&slots);
        let tops = arranging::tops(&heights, block.clone(), gap.min(slots.len()));
        Self {
            server,
            personal,
            slots,
            pins,
            tops,
            block,
        }
    }

    /// `y` as if no row was carried; `None` in the room for the carried one.
    fn under(&self, y: f32) -> Option<f32> {
        let heights = heights(&self.slots);
        let (row, within) = arranging::row_at(&heights, &self.tops, self.block.clone(), y)?;
        let end = self.slots.last().map_or(0.0, |slot| slot.end);
        Some(self.slots.get(row).map_or(end, |slot| slot.start) + within)
    }

    /// The folded category at `y`, for a channel held over it.
    fn folded_at(&self, ctx: &Context, row: ListRow, y: f32) -> Option<Uuid> {
        let slot = self.slots.iter().find(|s| y >= s.start && y < s.end)?;
        let (ListRow::Channel(channel), SlotKind::Row(ListRow::Category(id))) = (row, slot.kind)
        else {
            return None;
        };
        let folded = collapsed::of(ctx, self.personal.account, self.server.server.id);
        (!self.personal.pinned.contains(&channel) && folded.contains(&id)).then_some(id)
    }

    /// The nearest place to `y` for `row`; `None` where that is its own. The
    /// pinned channels keep to themselves: they go nowhere else, and nothing
    /// else goes there.
    fn drop_at(&self, row: ListRow, y: f32) -> Option<Drop> {
        let (pins, shared) = self.slots.split_at(self.pins);
        let over_pins = pins.last().is_some_and(|slot| y < slot.end);
        match (self.personal.pinned.contains(&row.id()), over_pins) {
            (true, true) => pin_drop(pins, row.id(), y),
            (false, false) => {
                let unseen = &self.personal.unseen;
                let drop = self.server.drop_at(shared, row, y, unseen)?;
                Some(Drop {
                    top: drop.top,
                    made: Made::Shared(drop.made),
                })
            }
            _ => None,
        }
    }
}

fn heights(slots: &[ListSlot]) -> Vec<f32> {
    slots.iter().map(|slot| slot.end - slot.start).collect()
}

/// [`View::drop_at`] in the gaps between the pinned channels.
fn pin_drop(pins: &[ListSlot], id: Uuid, y: f32) -> Option<Drop> {
    let mut channels: Vec<(Uuid, egui::Rangef)> = Vec::new();
    for slot in pins {
        match slot.kind {
            SlotKind::Row(row) => {
                channels.push((row.id(), egui::Rangef::new(slot.start, slot.end)));
            }
            SlotKind::People => {
                if let Some((_, range)) = channels.last_mut() {
                    range.max = slot.end;
                }
            }
            SlotKind::Heading | SlotKind::Empty => {}
        }
    }
    let (_, own) = channels.iter().find(|(other, _)| *other == id)?;
    let first = channels.first().map(|(_, range)| (None, range.min));
    let below = channels.iter().map(|(id, range)| (Some(*id), range.max));
    let (after, top) = first
        .into_iter()
        .chain(below)
        .min_by(|a, b| (a.1 - y).abs().total_cmp(&(b.1 - y).abs()))?;
    // The gaps above and below it are its own.
    (!own.contains(y) && top != own.min && top != own.max).then_some(Drop {
        top,
        made: Made::Pin(PinMove { id, after }),
    })
}

fn drag_id() -> Id {
    Id::unique("channel-drag")
}

/// The row let go in this frame, and its move: the others have closed up by
/// the time the row is asked.
fn dropped_id() -> Id {
    Id::unique("channel-dropped")
}

/// People came into a room of the list or left it: see
/// [`arranging::came_or_went`].
pub(super) fn came_or_went(ctx: &Context, rows: u64) {
    arranging::came_or_went(ctx, LIST, rows);
}

/// How long a row takes to its place: see [`arranging::glide`].
pub(super) fn glide(ctx: &Context, carried: bool) -> f32 {
    arranging::glide(ctx, LIST, carried)
}

/// Folds or opens the category in the account's list.
fn fold(ctx: &Context, account: Uuid, server: &ServerDetail, category: Uuid, folded: bool) {
    let id = server.server.id;
    if collapsed::of(ctx, account, id).contains(&category) != folded {
        let existing = server.categories.iter().map(|c| c.id);
        collapsed::toggle(ctx, account, id, category, existing);
    }
}

/// The row the mouse carries since the last frame. Once it is let go or put
/// back, the categories that opened on the way fold again; the one it goes
/// into opens with the move.
pub(super) fn carried(ui: &Ui, account: Uuid, server: &ServerDetail) -> Option<Drag> {
    ui.data_mut(|d| d.remove::<(ListRow, Made)>(dropped_id()));
    let drag: Drag = ui.data(|d| d.get_temp(drag_id()))?;
    let Some(end) = arranging::carry_over(ui) else {
        return Some(drag);
    };
    ui.data_mut(|d| {
        d.remove::<Drag>(drag_id());
        if let (arranging::End::LetGo, Some(drop)) = (end, drag.drop) {
            d.insert_temp(dropped_id(), (drag.row, drop.made));
        }
    });
    for category in drag.opened {
        fold(ui.ctx(), account, server, category, true);
    }
    None
}

/// Lets the mouse carry `row` over the list, whose visible part is `list`
/// and whose content starts at `top`. The answer is the move once it was let
/// go. A folded category opens while a channel is held over it, and the list
/// scrolls while the row is held at its edge.
pub(super) fn drag(
    ui: &Ui,
    response: &Response,
    row: ListRow,
    view: &View,
    list: Rect,
    top: f32,
) -> Option<Made> {
    if !response.dragged_by(egui::PointerButton::Primary) {
        let let_go: Option<(ListRow, Made)> = ui.data(|d| d.get_temp(dropped_id()));
        return let_go.filter(|(of, _)| *of == row).map(|(_, made)| made);
    }
    let pointer = ui.ctx().pointer_latest_pos()?;
    let last: Option<Drag> = ui.data(|d| d.get_temp(drag_id()));
    let mut drag = last.filter(|last| last.row == row).unwrap_or_else(|| {
        let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
        Drag {
            row,
            grab: response.rect.min - origin,
            held: None,
            opened: Vec::new(),
            drop: None,
            gap: None,
        }
    });
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    let inside = list.contains(pointer);
    if !inside {
        (drag.drop, drag.gap, drag.held) = (None, None, None);
    } else if let Some(y) = view.under(pointer.y - top) {
        // In the room it has it still goes there.
        drag.drop = view.drop_at(row, y);
        let over = view.folded_at(ui.ctx(), row, y);
        // Over a folded category the room stays where it was: the category
        // would slip away under the pointer.
        if over.is_none() {
            let at = |drop: Drop| {
                let from = |slot: &ListSlot| slot.start >= drop.top - 0.5;
                view.slots.iter().position(from).unwrap_or(view.slots.len())
            };
            drag.gap = drag.drop.map(at);
        }
        let now = ui.input(|i| i.time);
        drag.held = over.map(|id| {
            let since = drag.held.filter(|(held, _)| *held == id);
            since.unwrap_or((id, now))
        });
        open_held(ui, &mut drag, view, now);
    }
    ui.data_mut(|d| d.insert_temp(drag_id(), drag));
    if inside {
        arranging::scroll_at_edge(ui, list);
    }
    None
}

/// Opens the folded category the row is held over, once it is time.
fn open_held(ui: &Ui, drag: &mut Drag, view: &View, now: f64) {
    let Some((id, since)) = drag.held else { return };
    let left = since + OPEN_AFTER - now;
    if left > 0.0 {
        let left = std::time::Duration::from_secs_f64(left);
        ui.ctx().request_repaint_after(left);
        return;
    }
    fold(ui.ctx(), view.personal.account, view.server, id, false);
    drag.opened.push(id);
    drag.held = None;
}

/// Where the list shows `row`: its place, of how many, and under which
/// heading, `None` above the first.
fn standing(
    server: &ServerDetail,
    row: ListRow,
    unseen: &[Uuid],
) -> Option<(usize, usize, Option<String>)> {
    if let ListRow::Category(id) = row {
        let at = server.categories.iter().position(|c| c.id == id)?;
        return Some((at + 1, server.categories.len(), None));
    }
    let mut heading = None;
    let mut ids: Vec<Uuid> = Vec::new();
    for item in listed(server) {
        let next = match item {
            Listed::Channel(channel) if unseen.contains(&channel.id) => continue,
            Listed::Channel(channel) => {
                ids.push(channel.id);
                continue;
            }
            Listed::Empty(_) => continue,
            Listed::Section => servers::voice_heading().to_owned(),
            Listed::Category(category) => category.name().to_owned(),
        };
        if ids.contains(&row.id()) {
            break;
        }
        heading = Some(next);
        ids.clear();
    }
    let at = ids.iter().position(|id| *id == row.id())?;
    Some((at + 1, ids.len(), heading))
}

/// Makes a move that a drop picked and says where the row stands then.
pub(super) fn go(ctx: &Context, app: &AppCtx, server: Uuid, personal: &Personal, made: Made) {
    match made {
        Made::Shared(made) => go_for_everyone(ctx, app, server, personal, |_| Some(made)),
        Made::Pin(made) => {
            personal_list::change(ctx, personal.account, server, |o| made.make(&mut o.pinned));
            let mut pinned = personal.pinned.clone();
            made.make(&mut pinned);
            say_pin(ctx, &pinned, made.id);
        }
    }
}

/// Pins the channel below those pinned already, or unpins it.
pub(super) fn toggle_pin(ctx: &Context, app: &AppCtx, server: Uuid, id: Uuid) {
    let detail = app.client.with_state(|s| s.detail(server).cloned());
    let Some(detail) = detail else { return };
    let personal = Personal::of(ctx, app, &detail);
    let pin = !personal.pinned.contains(&id);
    personal_list::change(ctx, personal.account, server, |options| {
        options.pinned.retain(|other| *other != id);
        if pin {
            options.pinned.push(id);
        }
    });
    if pin {
        say_pin(ctx, &[&personal.pinned[..], &[id]].concat(), id);
    } else {
        arranging::moved(ctx, LIST, id, String::new());
    }
}

fn say_pin(ctx: &Context, pinned: &[Uuid], id: Uuid) {
    let at = pinned.iter().position(|other| *other == id);
    let position = at.map_or(pinned.len(), |at| at + 1);
    let text = shell::channels_position_in(position, pinned.len(), shell::channels_pinned());
    arranging::moved(ctx, LIST, id, text);
}

/// Makes the move that `next` picks. A folded category that a channel goes
/// into opens.
fn go_for_everyone(
    ctx: &Context,
    app: &AppCtx,
    server: Uuid,
    personal: &Personal,
    next: impl FnOnce(&ServerDetail) -> Option<ListMove>,
) {
    let category_of = |detail: &ServerDetail, id: Uuid| {
        let mut channels = detail.channels.iter();
        channels.find(|c| c.id == id).and_then(|c| c.category_id)
    };
    let mut from = None;
    let made = app.client.move_in_list(server, |detail| {
        let made = next(detail)?;
        if let ListMove::Channel { id, .. } = made {
            from = category_of(detail, id);
        }
        Some(made)
    });
    let Some((made, after)) = made else { return };
    let row = match made {
        ListMove::Channel { id, .. } => ListRow::Channel(id),
        ListMove::Category { id, .. } => ListRow::Category(id),
    };
    let Some((position, count, heading)) = standing(&after, row, &personal.unseen) else {
        return;
    };
    let mut text = match (row, &heading) {
        (ListRow::Category(_), _) => shell::rail_position(position, count),
        (_, Some(heading)) => shell::channels_position_in(position, count, heading),
        (_, None) => shell::channels_position_loose(position, count),
    };
    if let ListMove::Channel { id, to } = made {
        let limited = |c: &&gelabber_client::Category| Some(c.id) == to.category && c.limited;
        if from != to.category && after.categories.iter().any(|c| limited(&c)) {
            text = format!("{text}. {}", shell::channels_access_stays());
        }
        let kind = after.channels.iter().find(|c| c.id == id).map(|c| c.kind);
        if let Some(into) = kind.and_then(|kind| after.category_showing(kind, to)) {
            fold(ctx, personal.account, &after, into, false);
        }
    }
    arranging::moved(ctx, LIST, row.id(), text);
}

/// Moves `row` one step, a pinned channel among the pinned ones.
pub(super) fn step(ctx: &Context, app: &AppCtx, server: Uuid, row: ListRow, direction: Direction) {
    let detail = app.client.with_state(|s| s.detail(server).cloned());
    let Some(detail) = detail else { return };
    let personal = Personal::of(ctx, app, &detail);
    if !personal.pinned.contains(&row.id()) {
        go_for_everyone(ctx, app, server, &personal, |detail| {
            detail.stepped(row, direction, &personal.unseen)
        });
    } else if let Some(made) = PinMove::step(&personal.pinned, row.id(), direction) {
        go(ctx, app, server, &personal, Made::Pin(made));
    }
}

/// The row moved in the last frame, to scroll to.
pub(super) fn follow(ui: &Ui) -> Option<Uuid> {
    arranging::follow(ui, LIST)
}

pub(super) fn announce(ui: &Ui, list: Rect) {
    arranging::announce(ui, LIST, list);
}

/// The rows' places without a carried one, from each row's part and height.
pub(super) fn slots(rows: impl Iterator<Item = (SlotKind, f32)>) -> Vec<ListSlot> {
    let mut start = 0.0;
    let place = rows.map(|(kind, height)| {
        let slot = ListSlot {
            kind,
            start,
            end: start + height,
        };
        start = slot.end;
        slot
    });
    place.collect()
}

/// The copy of the carried row under the pointer: what it is called, on the
/// list's own ground.
pub(super) fn carried_copy(ui: &mut Ui, theme: &Theme, drag: &Drag, size: Vec2, name: &str) {
    let Some((over, place)) = arranging::carried_ui(ui, drag.grab, size) else {
        return;
    };
    let painter = over.painter();
    for color in [theme.c.panel, theme.c.selected] {
        super::common::fill(painter, place, theme.radius.sm, color);
    }
    let max = place.width() - 20.0;
    let label = super::common::line(&over, name, crate::text::BODY, theme.c.text, max);
    label.paint(
        painter,
        pos2(place.left() + 10.0, place.center().y - label.height() / 2.0),
    );
}
