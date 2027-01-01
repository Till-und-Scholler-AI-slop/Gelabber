//! Which part of the board the page shows, and how large (`View` of
//! web/src/whiteboard/geometry.ts).

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use gelabber_client::BOARD_REACH;

pub const MIN_SCALE: f32 = 0.25;
pub const MAX_SCALE: f32 = 4.0;
const STEP: f32 = 0.25;
/// What "Alles zeigen" leaves free around everything, in screen px, and
/// how much of a small board at most.
const MARGIN: f32 = 48.0;
const MARGIN_SHARE: f32 = 0.08;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The board's place in the top left corner of the page's part.
    corner: Pos2,
    pub scale: f32,
}

impl View {
    /// With all of `everything` in it, at most at 100 %; an empty board
    /// with 0, 0 in its middle.
    pub fn all(everything: Option<Rect>, size: Vec2) -> Self {
        let all = everything.unwrap_or(Rect::from_min_size(Pos2::ZERO, Vec2::ZERO));
        let margin = MARGIN.min(size.min_elem() * MARGIN_SHARE);
        let room = size - Vec2::splat(2.0 * margin);
        let scale = (room.x / all.width().max(1.0))
            .min(room.y / all.height().max(1.0))
            .clamp(0.01, 1.0);
        Self {
            corner: all.center() - size / scale / 2.0,
            scale,
        }
    }

    pub fn to_board(self, area: Rect, at: Pos2) -> Pos2 {
        self.corner + (at - area.min) / self.scale
    }

    pub fn to_screen(self, area: Rect, at: Pos2) -> Pos2 {
        area.min + (at - self.corner) * self.scale
    }

    pub fn rect_to_screen(self, area: Rect, rect: Rect) -> Rect {
        Rect::from_min_size(self.to_screen(area, rect.min), rect.size() * self.scale)
    }

    /// The part of the board that shows in `area`.
    pub fn seen(self, area: Rect) -> Rect {
        Rect::from_min_size(self.corner, area.size() / self.scale)
    }

    /// Zooms and keeps the place of the board that is at `at`.
    pub fn zoom(&mut self, scale: f32, area: Rect, at: Pos2) {
        let place = self.to_board(area, at);
        self.scale = scale.clamp(MIN_SCALE, MAX_SCALE);
        self.place(place - (at - area.min) / self.scale);
    }

    pub fn pan(&mut self, by: Vec2) {
        self.place(self.corner - by / self.scale);
    }

    fn place(&mut self, corner: Pos2) {
        let reach = BOARD_REACH as f32;
        self.corner = corner.clamp(pos2(-reach, -reach), pos2(reach, reach));
    }

    /// The next quarter over or under the scale.
    pub fn step(self, up: bool) -> f32 {
        let steps = self.scale / STEP;
        let next = if up {
            (steps + 1e-3).floor() + 1.0
        } else {
            (steps - 1e-3).ceil() - 1.0
        };
        (next * STEP).clamp(MIN_SCALE, MAX_SCALE)
    }

    /// Moves just as far that `rect` of the board is in it.
    pub fn reveal(&mut self, rect: Rect, area: Rect) {
        let seen = self.seen(area);
        let shift = |from: f32, to: f32, start: f32, end: f32| {
            if from < start {
                from - start
            } else if to > end {
                (to - end).min(from - start)
            } else {
                0.0
            }
        };
        self.corner += vec2(
            shift(rect.left(), rect.right(), seen.left(), seen.right()),
            shift(rect.top(), rect.bottom(), seen.top(), seen.bottom()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        min: pos2(100.0, 50.0),
        max: pos2(900.0, 650.0),
    };

    #[test]
    fn it_opens_with_everything_in_it() {
        let empty = View::all(None, AREA.size());
        assert_eq!(empty.scale, 1.0);
        assert_eq!(empty.to_screen(AREA, Pos2::ZERO), AREA.center());
        let wide = Rect::from_min_max(pos2(-1000.0, 0.0), pos2(1000.0, 50.0));
        let view = View::all(Some(wide), AREA.size());
        assert!(view.scale < 1.0);
        assert!(view.seen(AREA).contains_rect(wide));
        let small = Rect::from_min_size(pos2(500.0, 500.0), vec2(10.0, 10.0));
        assert_eq!(View::all(Some(small), AREA.size()).scale, 1.0);
    }

    #[test]
    fn zooming_keeps_the_place_under_the_pointer() {
        let mut view = View::all(None, AREA.size());
        let at = pos2(300.0, 200.0);
        let place = view.to_board(AREA, at);
        view.zoom(100.0, AREA, at);
        assert_eq!(view.scale, MAX_SCALE);
        assert!((view.to_screen(AREA, place) - at).length() < 0.01);
    }

    #[test]
    fn the_buttons_step_by_quarters() {
        let mut view = View::all(None, AREA.size());
        assert_eq!((view.step(true), view.step(false)), (1.25, 0.75));
        view.scale = 0.6;
        assert_eq!((view.step(true), view.step(false)), (0.75, 0.5));
        view.scale = MIN_SCALE;
        assert_eq!(view.step(false), MIN_SCALE);
    }
}
