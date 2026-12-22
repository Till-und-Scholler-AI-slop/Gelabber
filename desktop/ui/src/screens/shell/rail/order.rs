//! Ordering the servers on the rail (GEL-189; the web's
//! `components/railOrder.ts`): by dragging a tile, with
//! Strg/⌘+Umschalt+↑/↓ on a focused one, and from its menu.

use egui::{Context, Id, Key, Modifiers, Pos2, Rect, Response, Sense, Ui, Vec2, pos2};
use gelabber_client::Client;
use gelabber_client::rank::Direction;
use gelabber_i18n::shell;
use uuid::Uuid;

use super::{LIST_PAD, ROW, TILE};
use crate::theme::{Theme, corner};

/// A tile held this close to the list's upper or lower edge scrolls it.
const EDGE: f32 = 24.0;
/// How fast, in points per second.
const EDGE_SPEED: f32 = 360.0;

/// A tile the mouse carries.
#[derive(Clone, Copy, Debug)]
pub(super) struct Drag {
    pub server: Uuid,
    /// The tile's corner, seen from the pointer.
    grab: Vec2,
    /// The row it would go before, over the list only.
    gap: Option<usize>,
}

fn drag_id() -> Id {
    Id::unique("rail-drag")
}

/// The tile the mouse carries since the last frame. Esc puts it back, and
/// does nothing else then.
pub(super) fn carried(ui: &Ui) -> Option<Drag> {
    let drag: Drag = ui.data(|d| d.get_temp(drag_id()))?;
    let over =
        ui.input_mut(|i| !i.pointer.any_down() || i.consume_key(Modifiers::NONE, Key::Escape));
    if over {
        ui.data_mut(|d| d.remove::<Drag>(drag_id()));
        return None;
    }
    Some(drag)
}

/// Whether the pointer is a finger, which scrolls the list instead of
/// moving a tile.
pub(super) fn by_finger(ui: &Ui) -> bool {
    let id = Id::unique("rail-finger");
    let (touch, pressed) = ui.input(|i| (i.any_touches(), i.pointer.any_pressed()));
    ui.data_mut(|d| {
        let finger = d.get_temp_mut_or_default::<bool>(id);
        *finger = touch || (*finger && !pressed);
        *finger
    })
}

/// The gap between rows nearest `y`; the first row starts at `top`.
fn gap_at(y: f32, top: f32, count: usize) -> usize {
    ((y - top) / ROW).round().clamp(0.0, count as f32) as usize
}

/// Where the row `from` goes when dropped in `gap`; `None` for the gaps on
/// both sides of it, where it stays.
fn place(from: usize, gap: usize) -> Option<usize> {
    if gap == from || gap == from + 1 {
        return None;
    }
    Some(if gap > from { gap - 1 } else { gap })
}

/// Lets the mouse carry the tile of row `from` over the list, whose visible
/// part is `list` and whose content starts at `top`. The answer is the
/// place it was dropped at.
pub(super) fn drag(
    ui: &Ui,
    response: &Response,
    server: Uuid,
    from: usize,
    count: usize,
    list: Rect,
    top: f32,
) -> Option<usize> {
    let pointer = ui.ctx().pointer_latest_pos();
    let rows = top + LIST_PAD - (ROW - TILE) / 2.0;
    let gap = |at: Pos2| list.contains(at).then(|| gap_at(at.y, rows, count));
    if response.dragged_by(egui::PointerButton::Primary)
        && let Some(at) = pointer
    {
        let grab = ui
            .data(|d| d.get_temp::<Drag>(drag_id()))
            .filter(|drag| drag.server == server)
            .map(|drag| drag.grab)
            .or_else(|| {
                let origin = ui.input(|i| i.pointer.press_origin())?;
                Some(response.rect.min - origin)
            })
            .unwrap_or_default();
        let drag = Drag {
            server,
            grab,
            gap: gap(at),
        };
        ui.data_mut(|d| d.insert_temp(drag_id(), drag));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        return None;
    }
    // After Esc the button is still down.
    let dropped = response.drag_stopped() && ui.input(|i| i.pointer.any_released());
    pointer
        .filter(|_| dropped)
        .and_then(gap)
        .and_then(|gap| place(from, gap))
}

/// The line where the tile of row `from` would go, and the list's scroll
/// while the tile is held at its edge.
pub(super) fn mark(ui: &Ui, theme: &Theme, from: usize, list: Rect, area: Rect) {
    let Some(drag): Option<Drag> = ui.data(|d| d.get_temp(drag_id())) else {
        return;
    };
    let Some(gap) = drag.gap else { return };
    if place(from, gap).is_some() {
        let y = area.top() + LIST_PAD - (ROW - TILE) / 2.0 + ROW * gap as f32;
        ui.painter().rect_filled(
            Rect::from_center_size(
                pos2(area.left() + 10.0 + TILE / 2.0, y),
                // Wider than the tile, whose carried copy lies over it.
                Vec2::new(TILE + 16.0, 3.0),
            ),
            corner(2.0),
            theme.c.accent,
        );
    }
    let Some(at) = ui.ctx().pointer_latest_pos() else {
        return;
    };
    let way = if at.y < list.top() + EDGE {
        1.0
    } else if at.y > list.bottom() - EDGE {
        -1.0
    } else {
        return;
    };
    let step = EDGE_SPEED * ui.input(|i| i.stable_dt).min(0.1);
    ui.scroll_with_delta_animation(
        Vec2::new(0.0, way * step),
        egui::style::ScrollAnimation::none(),
    );
    ui.ctx().request_repaint();
}

/// Where the carried tile is drawn, and what draws it over everything.
pub(super) fn carried_ui(ui: &mut Ui, drag: Drag) -> Option<(Ui, Rect)> {
    let at = ui.ctx().pointer_latest_pos()?;
    let tile = Rect::from_min_size(at + drag.grab, Vec2::splat(TILE));
    let layer = egui::LayerId::new(egui::Order::Tooltip, Id::unique("rail-carried"));
    let mut over = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(tile));
    over.set_clip_rect(ui.ctx().content_rect());
    over.set_opacity(0.8);
    Some((over, tile))
}

/// Strg/⌘+Umschalt+↑ or ↓ on the focused tile.
pub(super) fn key(ui: &Ui, response: &Response) -> Option<Direction> {
    if !response.has_focus() {
        return None;
    }
    ui.input_mut(|i| {
        // `consume_key` ignores Alt, with which the keys change channels.
        if i.modifiers.alt {
            return None;
        }
        let mut pressed = |key| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, key);
        if pressed(Key::ArrowUp) {
            Some(Direction::Up)
        } else if pressed(Key::ArrowDown) {
            Some(Direction::Down)
        } else {
            None
        }
    })
}

/// The place one step from row `index` of `count`, if there is one.
pub(in crate::screens::shell) fn step(
    index: usize,
    count: usize,
    direction: Direction,
) -> Option<usize> {
    match direction {
        Direction::Up => index.checked_sub(1),
        Direction::Down => Some(index + 1).filter(|to| *to < count),
    }
}

/// The last move: what a screen reader hears of it.
#[derive(Clone, Copy, Debug, Default)]
struct Moved {
    /// Counted, so the same place is said again for another server.
    moves: u64,
    position: usize,
}

fn moved_id() -> Id {
    Id::unique("rail-moved")
}

fn follow_id() -> Id {
    Id::unique("rail-follow")
}

/// Moves `server` to the place `to`; the list scrolls there.
pub(in crate::screens::shell) fn move_to(ctx: &Context, client: &Client, server: Uuid, to: usize) {
    if !client.move_server(server, to) {
        return;
    }
    ctx.data_mut(|d| {
        d.insert_temp(follow_id(), server);
        let moved = d.get_temp_mut_or_default::<Moved>(moved_id());
        moved.moves += 1;
        moved.position = to + 1;
    });
    ctx.request_repaint();
}

/// The server moved in the last frame, to scroll to.
pub(super) fn follow(ui: &Ui) -> Option<Uuid> {
    ui.data_mut(|d| d.remove_temp(follow_id()))
}

/// "Position 3 von 8", read out once per move.
pub(super) fn announce(ui: &Ui, list: Rect, count: usize) {
    let Some(moved): Option<Moved> = ui.data(|d| d.get_temp(moved_id())) else {
        return;
    };
    let said = ui.interact(
        Rect::from_min_size(list.min, Vec2::ZERO),
        moved_id().with(moved.moves),
        Sense::hover(),
    );
    crate::widgets::announce(
        &said,
        egui::Role::Status,
        &shell::rail_position(moved.position, count),
    );
    ui.ctx().accesskit_node_builder(said.id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });
}

#[cfg(test)]
mod tests {
    use super::{gap_at, place, step};
    use gelabber_client::rank::Direction;

    #[test]
    fn a_tile_goes_to_the_gap_nearest_the_pointer() {
        // Rows of 60 from 100 on.
        assert_eq!(gap_at(20.0, 100.0, 3), 0);
        assert_eq!(gap_at(129.0, 100.0, 3), 0);
        assert_eq!(gap_at(131.0, 100.0, 3), 1);
        assert_eq!(gap_at(900.0, 100.0, 3), 3);
        // On either side of its own row it stays.
        assert_eq!(place(1, 1), None);
        assert_eq!(place(1, 2), None);
        assert_eq!(place(1, 0), Some(0));
        assert_eq!(place(1, 3), Some(2));
    }

    #[test]
    fn a_step_ends_at_the_ends() {
        assert_eq!(step(0, 3, Direction::Up), None);
        assert_eq!(step(1, 3, Direction::Up), Some(0));
        assert_eq!(step(1, 3, Direction::Down), Some(2));
        assert_eq!(step(2, 3, Direction::Down), None);
    }
}
