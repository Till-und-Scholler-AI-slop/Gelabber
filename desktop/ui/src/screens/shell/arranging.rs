//! What arranging a list by hand shares between the rail (GEL-189) and the
//! channel list (GEL-174): the key, the scroll at the list's edges, the
//! carried copy, and what a screen reader hears. `list` names the list.

use std::ops::Range;

use egui::{Context, Id, Key, Modifiers, Rect, Sense, Ui, Vec2};
use gelabber_client::rank::Direction;
use uuid::Uuid;

use crate::screens::settings::prefs::{self, Density};
use crate::theme::motion;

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

/// How a row stops being carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    LetGo,
    /// With Esc, which does nothing else then.
    PutBack,
}

/// Whether the row that is being carried was let go or put back.
pub(super) fn carry_over(ui: &Ui) -> Option<End> {
    ui.input_mut(|i| {
        if !i.pointer.any_down() {
            return Some(End::LetGo);
        }
        let back = i.consume_key(Modifiers::NONE, Key::Escape);
        back.then_some(End::PutBack)
    })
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

/// Where rows of these `heights` start while those of `block` are carried:
/// the others close up behind them and make room for them before `gap`.
pub(super) fn tops(heights: &[f32], block: Range<usize>, gap: usize) -> Vec<f32> {
    let gap = if block.contains(&gap) { block.end } else { gap };
    let mut tops = vec![0.0; heights.len()];
    let mut top = 0.0;
    let mut place = |i: usize| {
        tops[i] = top;
        top += heights[i];
    };
    for i in 0..=heights.len() {
        if i == gap {
            block.clone().for_each(&mut place);
        }
        if i < heights.len() && !block.contains(&i) {
            place(i);
        }
    }
    tops
}

/// The row under `y` where they start at `tops`, and how far down it `y`
/// is; under the last one the row after it. None in the room that the
/// carried `block` has: it goes where it is.
pub(super) fn row_at(
    heights: &[f32],
    tops: &[f32],
    block: Range<usize>,
    y: f32,
) -> Option<(usize, f32)> {
    let end = tops.iter().zip(heights).map(|(top, height)| top + height);
    if y >= end.fold(0.0, f32::max) {
        return Some((heights.len(), 0.0));
    }
    let y = y.max(0.0);
    let row = (0..heights.len()).find(|i| y >= tops[*i] && y < tops[*i] + heights[*i])?;
    (!block.contains(&row)).then(|| (row, y - tops[row]))
}

/// How long a row of `list` takes to its place: it glides while one is
/// `carried`, and until all lie still after it was let go or moved.
/// Otherwise the rows stand where they are.
pub(super) fn glide(ctx: &Context, list: &str, carried: bool) -> f32 {
    let id = glide_id(list);
    let now = ctx.input(|i| i.time);
    let (was, since): (bool, f64) = ctx
        .data(|d| d.get_temp(id))
        .unwrap_or((false, f64::NEG_INFINITY));
    let since = if carried || was { now } else { since };
    ctx.data_mut(|d| d.insert_temp(id, (carried, since)));
    if now - since < f64::from(2.0 * motion::SMALL) {
        motion::SMALL
    } else {
        0.0
    }
}

/// The rows of `list` are `rows` (a hash of them) now: when others came or
/// went since the last frame, those that stay glide to their new places.
/// Another density moves all of them at once.
pub(super) fn came_or_went(ctx: &Context, list: &str, rows: u64) {
    let id = Id::unique(("arranging-rows", list));
    let frame = ctx.cumulative_frame_nr();
    let density = prefs::get(ctx).density;
    let last: Option<(u64, Density, u64)> = ctx.data(|d| d.get_temp(id));
    ctx.data_mut(|d| d.insert_temp(id, (rows, density, frame)));
    let Some((was, spaced, at)) = last else {
        return;
    };
    if spaced != density {
        ctx.data_mut(|d| d.remove::<(bool, f64)>(glide_id(list)));
    } else if was != rows && at + 1 >= frame {
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| d.insert_temp(glide_id(list), (false, now)));
    }
}

fn glide_id(list: &str) -> Id {
    Id::unique(("arranging-glide", list))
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
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        d.insert_temp(glide_id(list), (false, now));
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

#[cfg(test)]
mod tests {
    use super::{row_at, tops};

    /// GEL-909: the rows around a carried one make room where it would go
    /// and close up where it was; the pointer in that room changes nothing.
    #[test]
    fn rows_make_room_for_the_carried_one() {
        let heights = [10.0, 20.0, 30.0, 40.0];
        // In its own place, before and after itself.
        for gap in [1, 2] {
            assert_eq!(tops(&heights, 1..2, gap), [0.0, 10.0, 30.0, 60.0]);
        }
        let last = tops(&heights, 1..2, 4);
        assert_eq!(last, [0.0, 80.0, 10.0, 40.0]);
        assert_eq!(tops(&heights, 2..4, 0), [70.0, 80.0, 0.0, 30.0]);

        let at = |y| row_at(&heights, &last, 1..2, y);
        assert_eq!(at(-5.0), Some((0, 0.0)));
        assert_eq!(at(15.0), Some((2, 5.0)));
        assert_eq!(at(85.0), None);
        assert_eq!(at(100.0), Some((4, 0.0)));
    }
}
