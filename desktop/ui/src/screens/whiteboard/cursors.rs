//! The cursors of the others on the board, and the own one on its way to
//! them (ui-whiteboard §4).

use egui::{Id, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use gelabber_client::{BoardColor, Client};
use uuid::Uuid;

use super::shapes;
use super::view::View;
use crate::text;
use crate::theme::{Theme, corner, motion, readable_ink};

/// The least time between two places sent, in seconds.
const EVERY: f64 = 0.12;
const NAME_MAX: f32 = 160.0;

/// The own cursor, and what the others know of it.
#[derive(Default)]
pub struct Own {
    /// Not sent yet.
    place: Option<[i32; 2]>,
    sent_at: Option<f64>,
}

impl Own {
    pub fn move_to(&mut self, place: [i32; 2]) {
        self.place = Some(place);
    }

    /// The last place always goes, if not at once.
    pub fn send(&mut self, ui: &Ui, client: &Client, server: Uuid) {
        let Some([x, y]) = self.place else { return };
        let now = ui.input(|i| i.time);
        let wait = self.sent_at.map_or(0.0, |at| at + EVERY - now);
        if wait > 0.0 {
            let wait = std::time::Duration::from_secs_f64(wait);
            return ui.ctx().request_repaint_after(wait);
        }
        client.point_on_whiteboard(server, x, y);
        self.place = None;
        self.sent_at = Some(now);
    }
}

pub fn show(ui: &Ui, client: &Client, theme: &Theme, server: Uuid, view: View, area: Rect) {
    let others: Vec<_> = client.with_state(|s| {
        let Some(board) = s.whiteboard(server) else {
            return Vec::new();
        };
        let cursors = board.cursors();
        cursors
            .map(|(user, at)| {
                (
                    user,
                    pos2(at.x as f32, at.y as f32),
                    name_of(s, server, user),
                )
            })
            .collect()
    });
    let time = motion::time(ui.ctx(), EVERY as f32);
    for (user, at, name) in others {
        let id = Id::unique(("gelabber-whiteboard-cursor", user));
        let eased = |axis: &str, to| ui.ctx().animate_value_with_time(id.with(axis), to, time);
        let at = pos2(eased("x", at.x), eased("y", at.y));
        paint(
            ui,
            theme,
            view.to_screen(area, at),
            user,
            name.as_deref(),
            id,
        );
    }
}

/// The member's name as the server shows it; `None` once they left.
pub fn name_of(state: &gelabber_client::State, server: Uuid, user: Uuid) -> Option<String> {
    let members = &state.detail(server)?.members;
    let member = members.iter().find(|m| m.user_id == user)?;
    Some(state.shown_member(member).name.to_owned())
}

fn paint(ui: &Ui, theme: &Theme, tip: Pos2, user: Uuid, name: Option<&str>, id: Id) {
    let painter = ui.painter();
    let color = shapes::color(theme, BoardColor::of_user(user));
    let arrow = [
        pos2(1.0, 1.0),
        pos2(5.5, 14.5),
        pos2(8.0, 8.5),
        pos2(14.5, 6.0),
    ]
    .map(|p| tip + p.to_vec2());
    painter.add(Shape::closed_line(
        arrow.to_vec(),
        Stroke::new(2.0, theme.c.bg),
    ));
    // It is not convex: two halves, and a line over where they meet.
    let [point, left, notch, right] = arrow;
    for half in [vec![point, left, notch], vec![point, notch, right]] {
        painter.add(Shape::convex_polygon(half, color, Stroke::NONE));
    }
    painter.line_segment([point, notch], Stroke::new(1.0, color));
    let Some(name) = name else { return };
    let label = text::line(
        ui,
        name,
        text::META,
        readable_ink(&[color]),
        NAME_MAX - 16.0,
    );
    let pill = Rect::from_min_size(tip + vec2(12.0, 14.0), label.size() + vec2(16.0, 4.0));
    painter.rect_filled(pill, corner(theme.radius.full), color);
    label.paint(painter, pill.min + vec2(8.0, 2.0));
    let response = ui.interact(pill, id, egui::Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, name);
}
