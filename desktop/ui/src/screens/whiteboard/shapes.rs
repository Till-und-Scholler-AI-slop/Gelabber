//! The board's shapes (ui-whiteboard §1): how large each is, what the
//! eraser touches, and how it is drawn.

use std::sync::Arc;

use egui::emath::TSTransform;
use egui::text::LayoutJob;
use egui::{
    Color32, Context, CornerRadius, Galley, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};
use gelabber_client::{BoardColor, BoardShape, RoleColor};

use super::view::View;
use crate::text::TextStyle;
use crate::theme::{Theme, corner};
use crate::widgets::snap;

/// A note's box (§1.1).
pub const NOTE_WIDTH: f32 = 200.0;
pub const NOTE_TEXT: Vec2 = vec2(14.0, 8.0);
pub const NOTE_TEXT_WIDTH: f32 = NOTE_WIDTH - 14.0 - 10.0;
pub const NOTE_RADIUS: f32 = 6.0;
const NOTE_BAR: f32 = 4.0;
// Every client breaks a note in the same lines.
pub const NOTE_FONT: TextStyle = crate::text::BODY.line_height(20.0 / 14.0);
/// Two points of a stroke closer than this on the screen are drawn as one.
const DRAWN_GAP: f32 = 0.75;

pub fn color(theme: &Theme, color: BoardColor) -> Color32 {
    let role = |color| theme.role_color(color).unwrap_or(theme.c.text);
    match color {
        BoardColor::Text => theme.c.text,
        BoardColor::Accent => theme.c.accent,
        BoardColor::Red => role(RoleColor::Red),
        BoardColor::Amber => role(RoleColor::Amber),
        BoardColor::Green => role(RoleColor::Green),
        BoardColor::Blue => role(RoleColor::Blue),
        BoardColor::Violet => role(RoleColor::Violet),
    }
}

fn place(x: i32, y: i32) -> Pos2 {
    pos2(x as f32, y as f32)
}

/// The lines a shape is drawn with, and their stroke; `None` for a note.
fn lines(shape: &BoardShape) -> Option<(Vec<Vec<Pos2>>, f32)> {
    match *shape {
        BoardShape::Pen {
            size, ref points, ..
        } => {
            let line = points.iter().map(|&[x, y]| place(x, y)).collect();
            Some((vec![line], size.stroke()))
        }
        BoardShape::Rect {
            size, x, y, w, h, ..
        } => {
            let (a, c) = (place(x, y), place(x + w, y + h));
            let edge = vec![a, pos2(c.x, a.y), c, pos2(a.x, c.y), a];
            Some((vec![edge], size.stroke()))
        }
        BoardShape::Arrow {
            size, x, y, x2, y2, ..
        } => {
            let (from, tip) = (place(x, y), place(x2, y2));
            let length = 10.0 + 2.0 * size.stroke();
            let back = (from - tip).angle();
            let turn = std::f32::consts::FRAC_PI_6;
            let side = |turn| tip + length * Vec2::angled(back + turn);
            let head = vec![side(turn), tip, side(-turn)];
            Some((vec![vec![from, tip], head], size.stroke()))
        }
        BoardShape::Note { .. } => None,
    }
}

/// A note's text as its box breaks it.
#[derive(Clone, Debug)]
pub struct NoteText {
    lines: String,
    rows: usize,
}

impl NoteText {
    pub fn of(ui: &Ui, shape: &BoardShape) -> Option<Self> {
        let BoardShape::Note { text, .. } = shape else {
            return None;
        };
        let job = note_job(text, 1.0, Color32::WHITE, NOTE_TEXT_WIDTH);
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let lines: Vec<String> = galley.rows.iter().map(|row| row.text()).collect();
        Some(Self {
            lines: lines.join("\n"),
            rows: galley.rows.len().max(1),
        })
    }
}

/// The box around what is drawn of a shape.
pub fn bounds(shape: &BoardShape, text: Option<&NoteText>) -> Rect {
    if let BoardShape::Note { x, y, .. } = *shape {
        let rows = text.map_or(1, |text| text.rows) as f32;
        let height = 2.0 * NOTE_TEXT.y + rows * NOTE_FONT.line_px();
        return Rect::from_min_size(place(x, y), vec2(NOTE_WIDTH, height));
    }
    let Some((lines, stroke)) = lines(shape) else {
        return Rect::NOTHING;
    };
    let points: Vec<Pos2> = lines.into_iter().flatten().collect();
    Rect::from_points(&points).expand(stroke / 2.0)
}

/// Whether the eraser, `radius` wide to every side, touches what is drawn
/// of a shape in `bounds` on its way from `from` to `to`.
pub fn touches(shape: &BoardShape, bounds: Rect, way: [Pos2; 2], radius: f32) -> bool {
    let [from, to] = way;
    if !Rect::from_two_pos(from, to)
        .expand(radius)
        .intersects(bounds)
    {
        return false;
    }
    let Some((lines, stroke)) = lines(shape) else {
        let corners = [
            bounds.left_top(),
            bounds.right_top(),
            bounds.right_bottom(),
            bounds.left_bottom(),
            bounds.left_top(),
        ];
        return bounds.contains(from)
            || bounds.contains(to)
            || corners.array_windows().any(|e| between(*e, way) <= radius);
    };
    let reach = radius + stroke / 2.0;
    lines.iter().any(|line| match line[..] {
        [dot] => to_line(dot, way) <= reach,
        _ => line
            .array_windows()
            .any(|part| between(*part, way) <= reach),
    })
}

fn to_line(at: Pos2, [a, b]: [Pos2; 2]) -> f32 {
    let way = b - a;
    let length = way.length_sq();
    let along = if length == 0.0 {
        0.0
    } else {
        ((at - a).dot(way) / length).clamp(0.0, 1.0)
    };
    (at - a - along * way).length()
}

/// The distance of two lines, 0 where they cross.
fn between(one: [Pos2; 2], other: [Pos2; 2]) -> f32 {
    let side = |[a, b]: [Pos2; 2], at: Pos2| (b - a).rot90().dot(at - a);
    let apart = |line: [Pos2; 2], ends: [Pos2; 2]| side(line, ends[0]) * side(line, ends[1]) < 0.0;
    if apart(one, other) && apart(other, one) {
        return 0.0;
    }
    to_line(one[0], other)
        .min(to_line(one[1], other))
        .min(to_line(other[0], one))
        .min(to_line(other[1], one))
}

/// Draws `shape` where `view` has it in `area`.
pub fn paint(
    painter: &Painter,
    theme: &Theme,
    view: View,
    area: Rect,
    shape: &BoardShape,
    text: Option<&NoteText>,
) {
    let ink = color(theme, shape.color());
    let Some((lines, stroke)) = lines(shape) else {
        let rect = view.rect_to_screen(area, bounds(shape, text));
        painter.add(note_box(painter.ctx(), theme, rect, view.scale, ink));
        if let Some(text) = text {
            paint_note_text(painter, theme, rect, view.scale, text);
        }
        return;
    };
    let width = stroke * view.scale;
    for line in lines {
        let mut points: Vec<Pos2> = Vec::with_capacity(line.len());
        let last = line.len() - 1;
        for (i, at) in line.into_iter().enumerate() {
            let at = view.to_screen(area, at);
            let near = |p: &Pos2| p.distance_sq(at) < DRAWN_GAP * DRAWN_GAP;
            if i == last || !points.last().is_some_and(near) {
                points.push(at);
            }
        }
        paint_line(painter, points, Stroke::new(width, ink));
    }
}

/// A line with round ends and corners, which egui's own lines do not have.
fn paint_line(painter: &Painter, points: Vec<Pos2>, stroke: Stroke) {
    // Too thin for them to show.
    if stroke.width < 1.5 && points.len() > 1 {
        painter.add(Shape::line(points, stroke));
        return;
    }
    let mut from = 0;
    for (n, at) in points.iter().enumerate() {
        let end = n == 0 || n + 1 == points.len();
        let turns = || {
            let (before, after) = (*at - points[n - 1], points[n + 1] - *at);
            before.normalized().dot(after.normalized()) < 0.9
        };
        if end || turns() {
            painter.circle_filled(*at, stroke.width / 2.0, stroke.color);
            if n > from {
                painter.add(Shape::line(points[from..=n].to_vec(), stroke));
            }
            from = n;
        }
    }
}

/// A note's box, a bar in its colour along the left edge.
pub fn note_box(ctx: &Context, theme: &Theme, rect: Rect, scale: f32, ink: Color32) -> Shape {
    let rect = snap(ctx, rect);
    let radius = corner(NOTE_RADIUS * scale);
    let mut paper = rect;
    paper.min.x += NOTE_BAR * scale;
    let right = CornerRadius {
        nw: 0,
        sw: 0,
        ..radius
    };
    let border = Stroke::new(scale.max(0.5), theme.c.border_strong);
    Shape::Vec(vec![
        Shape::rect_filled(rect, radius, ink),
        Shape::rect_filled(paper, right, theme.c.elevated),
        Shape::rect_stroke(rect, radius, border, StrokeKind::Inside),
    ])
}

/// A note's text at `scale`, with the letters' shapes of 100 %, so that it
/// breaks at the same places.
pub fn note_job(text: &str, scale: f32, ink: Color32, wrap: f32) -> LayoutJob {
    let mut format = NOTE_FONT.size(NOTE_FONT.size * scale).format(ink);
    format.coords = NOTE_FONT.coords();
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap.max_width = wrap;
    job
}

/// The text is laid out at the next power of two over the zoom and scaled
/// down, so that zooming does not fill the font's texture with sizes.
fn paint_note_text(painter: &Painter, theme: &Theme, rect: Rect, scale: f32, text: &NoteText) {
    let ctx = painter.ctx();
    let size = 2_f32.powf(scale.log2().ceil());
    let job = note_job(&text.lines, size, theme.c.text, f32::INFINITY);
    let galley: Arc<Galley> = ctx.fonts_mut(|f| f.layout_job(job));
    let baseline = galley
        .rows
        .first()
        .and_then(|row| Some(row.pos.y + row.glyphs.first()?.pos.y))
        .unwrap_or_default();
    let ppp = ctx.pixels_per_point();
    let round = |v: f32| (v * ppp).round() / ppp;
    let at = rect.min + vec2(NOTE_TEXT.x, NOTE_TEXT.y + NOTE_FONT.baseline()) * scale;
    let mut shape = Shape::galley(pos2(0.0, -baseline), galley, theme.c.text);
    shape.transform(TSTransform::new(
        vec2(round(at.x), round(at.y)),
        scale / size,
    ));
    painter.add(shape);
}

#[cfg(test)]
mod tests {
    use gelabber_client::BoardSize;

    use super::*;

    const RED: BoardColor = BoardColor::Red;

    fn hit(shape: &BoardShape, at: Pos2) -> bool {
        touches(shape, bounds(shape, None), [at, at], 4.0)
    }

    #[test]
    fn the_eraser_touches_what_is_drawn() {
        let rect = BoardShape::Rect {
            color: RED,
            size: BoardSize::S,
            x: 0,
            y: 0,
            w: 100,
            h: 80,
        };
        assert!(hit(&rect, pos2(103.0, 40.0)));
        assert!(!hit(&rect, pos2(50.0, 40.0)), "a rectangle is empty");
        let note = BoardShape::Note {
            color: RED,
            x: 0,
            y: 0,
            text: "Hallo".into(),
        };
        assert!(hit(&note, pos2(50.0, 18.0)), "a note is not");
        let dot = BoardShape::Pen {
            color: RED,
            size: BoardSize::L,
            points: vec![[0, 0]],
        };
        assert!(hit(&dot, pos2(9.0, 0.0)));
        assert!(!hit(&dot, pos2(11.0, 0.0)));
        // A fast drag crosses the line between two frames.
        let line = BoardShape::Pen {
            color: RED,
            size: BoardSize::S,
            points: vec![[0, 0], [100, 0]],
        };
        let way = [pos2(50.0, -200.0), pos2(50.0, 200.0)];
        assert!(touches(&line, bounds(&line, None), way, 4.0));
    }
}
