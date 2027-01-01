//! Lines too long for their box: they scroll to the side, fade where they
//! go on, and a thin bar says how far. For code in a message and the text
//! file under one (text_file.rs). The list keeps the wheel; a sideways
//! wheel, Umschalt with it or a pull on the bar moves the lines.

use egui::{Color32, Id, Mesh, Rect, Sense, Ui, pos2, vec2};

use crate::theme::{Theme, corner};
use crate::widgets::motion;

/// The soft edge's width.
const FADE: f32 = 24.0;
const BAR: f32 = 4.0;
/// The bar's least length, and how high a pull on it starts.
const LEAST: f32 = 28.0;
const GRIP: f32 = 10.0;

/// How far lines `width` wide have scrolled in `view`.
pub fn offset(ui: &Ui, view: Rect, width: f32, id: Id) -> f32 {
    let max = (width - view.width()).max(0.0);
    let mut offset = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0).min(max);
    if max <= 0.0 {
        return 0.0;
    }
    if ui.rect_contains_pointer(view) {
        let delta = ui.input(|i| i.smooth_scroll_delta.x);
        let next = (offset - delta).clamp(0.0, max);
        if next != offset {
            offset = next;
            ui.input_mut(|i| i.smooth_scroll_delta.x = 0.0);
        }
    }
    let grip = ui.interact(track(view), id.with("bar"), Sense::drag());
    if grip.dragged() {
        let room = view.width() - bar_length(view, width);
        offset = (offset + grip.drag_delta().x * max / room.max(1.0)).clamp(0.0, max);
    }
    ui.data_mut(|d| d.insert_temp(id, offset));
    offset
}

fn track(view: Rect) -> Rect {
    view.with_min_y(view.bottom() - GRIP)
}

fn bar_length(view: Rect, width: f32) -> f32 {
    (view.width() * view.width() / width).max(LEAST)
}

/// The soft edges and the bar over the lines, on a box in `ground`.
pub fn edges(ui: &Ui, view: Rect, width: f32, offset: f32, ground: Color32, id: Id) {
    let max = width - view.width();
    if max <= 0.0 {
        return;
    }
    let fade = |from: f32, to: f32, share: f32| {
        let solid = ground.gamma_multiply(share.clamp(0.0, 1.0));
        let mut mesh = Mesh::default();
        for (x, color) in [(from, solid), (to, Color32::TRANSPARENT)] {
            mesh.colored_vertex(pos2(x, view.top()), color);
            mesh.colored_vertex(pos2(x, view.bottom()), color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().add(mesh);
    };
    fade(view.left(), view.left() + FADE, offset / FADE);
    fade(view.right(), view.right() - FADE, (max - offset) / FADE);

    let grip = ui.ctx().read_response(id.with("bar"));
    let held = grip.as_ref().is_some_and(|g| g.dragged() || g.hovered());
    let seen = motion::toggled(
        ui.ctx(),
        id.with("seen"),
        held || ui.rect_contains_pointer(view),
    );
    if seen > 0.0 {
        let c = Theme::of(ui.ctx()).c;
        let length = bar_length(view, width);
        let left = view.left() + offset / max * (view.width() - length);
        let bar = Rect::from_min_size(pos2(left, view.bottom() - BAR), vec2(length, BAR));
        let color = if held { c.muted } else { c.border_strong };
        ui.painter()
            .rect_filled(bar, corner(BAR / 2.0), color.gamma_multiply(seen));
    }
}
