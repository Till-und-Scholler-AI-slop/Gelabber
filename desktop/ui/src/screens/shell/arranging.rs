//! What arranging a list by hand shares between the rail (GEL-189) and the
//! channel list (GEL-174): the key, the scroll at the list's edges, the
//! carried copy, and what a screen reader hears. `list` names the list.

use egui::{Context, Id, Key, Modifiers, Rect, Sense, Ui, Vec2};
use gelabber_client::rank::Direction;
use uuid::Uuid;

/// A row held this close to the list's upper or lower edge scrolls it.
const EDGE: f32 = 24.0;
/// How fast, in points per second.
const EDGE_SPEED: f32 = 360.0;

/// Whether the pointer is a finger, which scrolls the list instead of
/// moving a row.
pub(super) fn by_finger(ui: &Ui) -> bool {
    let id = Id::unique("arranging-finger");
    let (touch, pressed) = ui.input(|i| (i.any_touches(), i.pointer.any_pressed()));
    ui.data_mut(|d| {
        let finger = d.get_temp_mut_or_default::<bool>(id);
        *finger = touch || (*finger && !pressed);
        *finger
    })
}

/// Whether the row that is being carried was let go, or put back with Esc,
/// which does nothing else then.
pub(super) fn carry_over(ui: &Ui) -> bool {
    ui.input_mut(|i| !i.pointer.any_down() || i.consume_key(Modifiers::NONE, Key::Escape))
}

/// Scrolls the list while something is held at its edge.
pub(super) fn scroll_at_edge(ui: &Ui, list: Rect) {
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

/// The layer over everything that the carried row is drawn in.
pub(super) fn carried_layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Tooltip, Id::unique("arranging-carried"))
}

/// Where the carried row is drawn, and what draws it over everything. `grab`
/// is its corner, seen from the pointer.
pub(super) fn carried_ui(ui: &mut Ui, grab: Vec2, size: Vec2) -> Option<(Ui, Rect)> {
    let at = ui.ctx().pointer_latest_pos()?;
    let place = Rect::from_min_size(at + grab, size);
    let builder = egui::UiBuilder::new().layer_id(carried_layer());
    let mut over = ui.new_child(builder.max_rect(place));
    over.set_clip_rect(ui.ctx().content_rect());
    over.set_opacity(0.8);
    Some((over, place))
}

/// Strg/⌘+Umschalt+↑ or ↓, on a row with the focus.
pub(super) fn key(ui: &Ui) -> Option<Direction> {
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

/// The last move: what a screen reader hears of it.
#[derive(Clone, Debug, Default)]
struct Moved {
    /// Counted, so the same place is said again for another row.
    moves: u64,
    text: String,
}

fn moved_id(list: &str) -> Id {
    Id::unique(("arranging-moved", list))
}

fn follow_id(list: &str) -> Id {
    Id::unique(("arranging-follow", list))
}

/// Says that `row` moved, in the next frame; the list scrolls there.
pub(super) fn moved(ctx: &Context, list: &str, row: Uuid, text: String) {
    ctx.data_mut(|d| {
        d.insert_temp(follow_id(list), row);
        let moved = d.get_temp_mut_or_default::<Moved>(moved_id(list));
        moved.moves += 1;
        moved.text = text;
    });
    ctx.request_repaint();
}

/// The row moved in the last frame, to scroll to.
pub(super) fn follow(ui: &Ui, list: &str) -> Option<Uuid> {
    ui.data_mut(|d| d.remove_temp(follow_id(list)))
}

/// "Position 3 von 8", read out once per move.
pub(super) fn announce(ui: &Ui, list: &str, area: Rect) {
    let Some(moved): Option<Moved> = ui.data(|d| d.get_temp(moved_id(list))) else {
        return;
    };
    let said = ui.interact(
        Rect::from_min_size(area.min, Vec2::ZERO),
        moved_id(list).with(moved.moves),
        Sense::hover(),
    );
    crate::widgets::announce(&said, egui::Role::Status, &moved.text);
    ui.ctx().accesskit_node_builder(said.id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });
}
