//! Moving channels and categories in the channel list (GEL-174; the web's
//! `components/useChannelMoves.ts`): by dragging a row, with
//! Strg/⌘+Umschalt+↑/↓ on a focused one, and from its menu.

use egui::{Context, Id, Rect, Response, Ui, Vec2, pos2};
use gelabber_client::rank::Direction;
use gelabber_client::{Client, ListDrop, ListMove, ListRow, ListSlot, ServerDetail, SlotKind};
use gelabber_i18n::{servers, shell};
use uuid::Uuid;

use super::arranging;
use super::channel_sidebar::{Listed, listed};
use super::collapsed;
use crate::theme::{Theme, corner};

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
}

fn drag_id() -> Id {
    Id::unique("channel-drag")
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
    let drag: Drag = ui.data(|d| d.get_temp(drag_id()))?;
    if !arranging::carry_over(ui) {
        return Some(drag);
    }
    ui.data_mut(|d| d.remove::<Drag>(drag_id()));
    for category in drag.opened {
        fold(ui.ctx(), account, server, category, true);
    }
    None
}

/// Lets the mouse carry `row` over the list, whose visible part is `list`
/// and whose content starts at `top`. The answer is where it was let go.
pub(super) fn drag(
    ui: &Ui,
    response: &Response,
    row: ListRow,
    server: &ServerDetail,
    slots: &[ListSlot],
    list: Rect,
    top: f32,
) -> Option<ListDrop> {
    let pointer = ui.ctx().pointer_latest_pos()?;
    if response.dragged_by(egui::PointerButton::Primary) {
        let last: Option<Drag> = ui.data(|d| d.get_temp(drag_id()));
        if last.is_none_or(|last| last.row != row) {
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
            let drag = Drag {
                row,
                grab: response.rect.min - origin,
                held: None,
                opened: Vec::new(),
            };
            ui.data_mut(|d| d.insert_temp(drag_id(), drag));
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        return None;
    }
    // After Esc the button is still down.
    let let_go = response.drag_stopped_by(egui::PointerButton::Primary);
    (let_go && list.contains(pointer))
        .then(|| server.drop_at(slots, row, pointer.y - top))
        .flatten()
}

/// Where the carried row would go, as a line between two rows. A folded
/// category opens while a channel is held over it, and the list scrolls
/// while the row is held at its edge.
pub(super) fn mark(
    ui: &Ui,
    theme: &Theme,
    account: Uuid,
    server: &ServerDetail,
    slots: &[ListSlot],
    list: Rect,
    area: Rect,
) {
    let Some(mut drag): Option<Drag> = ui.data(|d| d.get_temp(drag_id())) else {
        return;
    };
    let pointer = ui.ctx().pointer_latest_pos();
    let Some(at) = pointer.filter(|at| list.contains(*at)) else {
        return;
    };
    let y = at.y - area.top();
    if let Some(drop) = server.drop_at(slots, drag.row, y) {
        let line = Rect::from_x_y_ranges(
            area.left() + 10.0..=area.right() - 10.0,
            area.top() + drop.top - 2.0..=area.top() + drop.top + 1.0,
        );
        // Over the carried copy, which is as wide as the list.
        let painter = ui
            .painter()
            .clone()
            .with_layer_id(arranging::carried_layer());
        painter.rect_filled(line, corner(2.0), theme.c.accent);
    }
    let folded = collapsed::of(ui.ctx(), account, server.server.id);
    let over = slots.iter().find(|slot| y >= slot.start && y < slot.end);
    let over = over.and_then(|slot| match (drag.row, slot.kind) {
        (ListRow::Channel(_), SlotKind::Row(ListRow::Category(id))) => Some(id),
        _ => None,
    });
    let now = ui.input(|i| i.time);
    drag.held = over.filter(|id| folded.contains(id)).map(|id| {
        let since = drag.held.filter(|(held, _)| *held == id);
        since.unwrap_or((id, now))
    });
    if let Some((id, since)) = drag.held {
        let left = since + OPEN_AFTER - now;
        if left <= 0.0 {
            fold(ui.ctx(), account, server, id, false);
            drag.opened.push(id);
            drag.held = None;
        } else {
            let left = std::time::Duration::from_secs_f64(left);
            ui.ctx().request_repaint_after(left);
        }
    }
    ui.data_mut(|d| d.insert_temp(drag_id(), drag));
    arranging::scroll_at_edge(ui, list);
}

/// Where the list shows `row`: its place, of how many, and under which
/// heading, `None` above the first.
fn standing(server: &ServerDetail, row: ListRow) -> Option<(usize, usize, Option<String>)> {
    if let ListRow::Category(id) = row {
        let at = server.categories.iter().position(|c| c.id == id)?;
        return Some((at + 1, server.categories.len(), None));
    }
    let mut heading = None;
    let mut ids: Vec<Uuid> = Vec::new();
    for item in listed(server) {
        let next = match item {
            Listed::Channel(channel) => {
                ids.push(channel.id);
                continue;
            }
            Listed::Empty => continue,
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

/// Makes the move that `next` picks and says where the row stands then. A
/// folded category that a channel goes into opens.
pub(super) fn go(
    ctx: &Context,
    client: &Client,
    server: Uuid,
    next: impl FnOnce(&ServerDetail) -> Option<ListMove>,
) {
    let category_of = |detail: &ServerDetail, id: Uuid| {
        let mut channels = detail.channels.iter();
        channels.find(|c| c.id == id).and_then(|c| c.category_id)
    };
    let mut from = None;
    let made = client.move_in_list(server, |detail| {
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
    let Some((position, count, heading)) = standing(&after, row) else {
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
        let account = client.with_state(|s| s.me().map(|me| me.id));
        let kind = after.channels.iter().find(|c| c.id == id).map(|c| c.kind);
        if let Some(into) = kind.and_then(|kind| after.category_showing(kind, to)) {
            fold(ctx, account.unwrap_or_default(), &after, into, false);
        }
    }
    arranging::moved(ctx, LIST, row.id(), text);
}

/// Moves `row` one step.
pub(super) fn step(
    ctx: &Context,
    client: &Client,
    server: Uuid,
    row: ListRow,
    direction: Direction,
) {
    go(ctx, client, server, |detail| detail.stepped(row, direction));
}

/// The row moved in the last frame, to scroll to.
pub(super) fn follow(ui: &Ui) -> Option<Uuid> {
    arranging::follow(ui, LIST)
}

pub(super) fn announce(ui: &Ui, list: Rect) {
    arranging::announce(ui, LIST, list);
}

/// The rows' heights, for the drops: `slot` gives each row's part and
/// height.
pub(super) fn slots<T>(rows: &[T], slot: impl Fn(&T) -> (SlotKind, f32)) -> Vec<ListSlot> {
    let mut start = 0.0;
    let place = rows.iter().map(|row| {
        let (kind, height) = slot(row);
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
        super::common::fill(painter, place, theme.radius.md, color);
    }
    let max = place.width() - 20.0;
    let label = super::common::line(&over, name, crate::text::BODY, theme.c.text, max);
    label.paint(
        painter,
        pos2(place.left() + 10.0, place.center().y - label.height() / 2.0),
    );
}
