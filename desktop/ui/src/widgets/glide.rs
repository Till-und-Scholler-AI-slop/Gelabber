//! A list whose rows glide to their new place when others come, go or
//! change groups.

use std::hash::Hash;

use egui::{Id, Rect, Ui, UiBuilder, Vec2, pos2, vec2};

use super::motion::moved_rect;
use crate::theme::motion;

/// One list, for the pass that draws it.
pub struct Glide {
    id: Id,
    top: f32,
    /// Something in the list moves the rows itself (a fold): they follow
    /// it at once.
    follow: bool,
}

impl Glide {
    /// The list that starts at `ui`'s cursor. While `follow`, rows take
    /// their place without a glide.
    pub fn new(ui: &Ui, id: Id, follow: bool) -> Self {
        Self {
            id,
            top: ui.cursor().top(),
            follow,
        }
    }

    /// Draws the row `key` where it is on its way and allocates its place.
    /// The key also names its widgets, so the focus stays with the row.
    pub fn row<R>(
        &self,
        ui: &mut Ui,
        key: impl Hash + std::fmt::Debug,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        let id = self.id.with(key);
        let start = ui.cursor().min;
        let shift = self.shift(ui, id, start.y - self.top);
        let width = ui.available_width();
        let mut row = ui.new_child(
            UiBuilder::new()
                .scope_id(id)
                .max_rect(Rect::from_min_size(
                    pos2(start.x, start.y + shift),
                    vec2(width, f32::INFINITY),
                ))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let out = content(&mut row);
        let height = row.min_rect().height();
        ui.advance_cursor_after_rect(Rect::from_min_size(start, vec2(width, height)));
        out
    }

    /// How far the row still is from its place `at`.
    fn shift(&self, ui: &Ui, id: Id, at: f32) -> f32 {
        let seconds = if self.follow { 0.0 } else { motion::SMALL };
        let place = Rect::from_min_size(pos2(0.0, at), Vec2::ZERO);
        moved_rect(ui.ctx(), id, place, seconds).top() - at
    }
}

#[cfg(test)]
mod tests {
    use egui::{Id, Sense, vec2};
    use egui_kittest::Harness;

    use super::Glide;

    /// Two rows, 40 high; the second is alone when `alone`.
    fn list(reduced: bool) -> Harness<'static, (bool, f32)> {
        let mut h = Harness::builder().with_step_dt(0.05).build_ui_state(
            move |ui, (alone, seen): &mut (bool, f32)| {
                crate::platform::motion::set_system(ui.ctx(), Some(reduced));
                let glide = Glide::new(ui, Id::unique("list"), false);
                let row =
                    |ui: &mut egui::Ui| ui.allocate_exact_size(vec2(80.0, 40.0), Sense::hover()).0;
                let top = ui.cursor().top();
                if !*alone {
                    glide.row(ui, "first", row);
                }
                *seen = glide.row(ui, "second", row).top() - top;
            },
            (false, 0.0),
        );
        h.run_steps(3);
        h
    }

    #[test]
    fn a_row_glides_into_the_place_of_one_that_left() {
        let mut h = list(false);
        let start = h.state().1;
        assert!(start >= 40.0);
        h.state_mut().0 = true;
        h.step();
        h.step();
        let middle = h.state().1;
        assert!(0.0 < middle && middle < start, "{middle} on its way");
        h.run_steps(5);
        assert_eq!(h.state().1, 0.0);
    }

    #[test]
    fn with_reduced_motion_it_is_there_at_once() {
        let mut h = list(true);
        h.state_mut().0 = true;
        h.step();
        assert_eq!(h.state().1, 0.0);
    }
}
