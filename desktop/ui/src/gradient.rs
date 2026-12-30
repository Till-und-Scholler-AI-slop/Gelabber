//! A theme's gradients (GEL-229; `GRADIENT_FROM` and `themeVariables` of
//! theme/model.ts): the page, the sidebars and the accent can run from their
//! colour into a second one. They are drawn as the web's `linear-gradient`:
//! a colour depends only on where a point lies along the angle through a
//! frame, so the corners of a rectangle carry it and the mesh does the rest.

use egui::epaint::{Mesh, RectShape, TessellationOptions, Tessellator};
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};
use gelabber_i18n::themes as texts;

use crate::theme::{Theme, mix};
use crate::widgets::lerp;

/// Where a gradient runs, as CSS counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Angle {
    Up,
    UpRight,
    Right,
    DownRight,
    Down,
}

impl Angle {
    pub const ALL: [Self; 5] = [
        Self::Up,
        Self::UpRight,
        Self::Right,
        Self::DownRight,
        Self::Down,
    ];

    /// As it is stored.
    pub fn degrees(self) -> u16 {
        match self {
            Self::Up => 0,
            Self::UpRight => 45,
            Self::Right => 90,
            Self::DownRight => 135,
            Self::Down => 180,
        }
    }

    pub fn from_degrees(degrees: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.degrees() == degrees)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Up => texts::gradient_angle_0(),
            Self::UpRight => texts::gradient_angle_45(),
            Self::Right => texts::gradient_angle_90(),
            Self::DownRight => texts::gradient_angle_135(),
            Self::Down => texts::gradient_angle_180(),
        }
    }
}

/// What an area's colour runs into.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    pub to: Color32,
    pub angle: Angle,
}

/// The areas of a theme with a gradient.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gradients {
    /// The page, from `background`.
    pub background: Option<Gradient>,
    /// The channel list and the member list, from `panel`.
    pub sidebar: Option<Gradient>,
    /// Fills with text or an icon on them, from `accent`.
    pub accent: Option<Gradient>,
}

/// One of the areas of [`Gradients`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Background,
    Sidebar,
    Accent,
}

impl Area {
    pub const ALL: [Self; 3] = [Self::Background, Self::Sidebar, Self::Accent];
}

impl Gradients {
    pub fn any(&self) -> bool {
        self.background.is_some() || self.sidebar.is_some() || self.accent.is_some()
    }

    pub fn map(self, f: impl Fn(Gradient) -> Gradient) -> Self {
        Self {
            background: self.background.map(&f),
            sidebar: self.sidebar.map(&f),
            accent: self.accent.map(&f),
        }
    }
}

/// The colours text on `from` is checked against: `from`, or both ends of
/// the gradient and the middle (model.ts `stops`).
pub fn stops(from: Color32, gradient: Option<Gradient>) -> Vec<Color32> {
    match gradient {
        Some(Gradient { to, .. }) => vec![from, mix(from, to, 0.5), to],
        None => vec![from],
    }
}

/// What an area is painted with: a colour, or one that runs into another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    from: Color32,
    gradient: Option<Gradient>,
}

impl From<Color32> for Fill {
    fn from(from: Color32) -> Self {
        Self {
            from,
            gradient: None,
        }
    }
}

impl Fill {
    /// Its colour, where it is the same everywhere.
    pub fn flat(self) -> Option<Color32> {
        self.gradient.is_none().then_some(self.from)
    }

    /// `from`, running into `gradient` where there is one.
    pub fn new(from: Color32, gradient: Option<Gradient>) -> Self {
        Self { from, gradient }
    }

    /// What its colour runs into.
    pub(crate) fn gradient(self) -> Option<Gradient> {
        self.gradient
    }

    /// Both colours through `f`: hover, fading.
    pub fn map(self, f: impl Fn(Color32) -> Color32) -> Self {
        Self {
            from: f(self.from),
            gradient: self.gradient.map(|g| Gradient { to: f(g.to), ..g }),
        }
    }

    /// On the way from `self` to `other`.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let end = |fill: Self| fill.gradient.map_or(fill.from, |g| g.to);
        Self {
            from: lerp(self.from, other.from, t),
            gradient: self.gradient.or(other.gradient).map(|g| Gradient {
                to: lerp(end(self), end(other), t),
                ..g
            }),
        }
    }

    /// `rect` with this fill all its own and a `stroke` inside its edge.
    pub fn paint(self, painter: &Painter, rect: Rect, radius: CornerRadius, stroke: Stroke) {
        self.paint_in(painter, rect, radius, stroke, rect);
    }

    /// `rect` as the part it is of `frame`, which the gradient spans.
    pub fn paint_in(
        self,
        painter: &Painter,
        rect: Rect,
        radius: CornerRadius,
        stroke: Stroke,
        frame: Rect,
    ) {
        let flat = RectShape::new(rect, radius, self.from, stroke, StrokeKind::Inside);
        let Some(gradient) = self.gradient else {
            painter.add(flat);
            return;
        };
        let color = |at: Pos2| lerp(self.from, gradient.to, along(gradient.angle, frame, at));
        if radius == CornerRadius::ZERO {
            let mut mesh = Mesh::default();
            for corner in [
                rect.left_top(),
                rect.right_top(),
                rect.left_bottom(),
                rect.right_bottom(),
            ] {
                mesh.colored_vertex(corner, color(corner));
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 2, 3);
            painter.add(mesh);
        } else {
            // egui's own rounded corners and soft edge, coloured point by point.
            let mut mesh = Mesh::default();
            let white = RectShape::filled(rect, radius, Color32::WHITE);
            Tessellator::new(
                painter.pixels_per_point(),
                TessellationOptions::default(),
                [1, 1],
                Vec::new(),
            )
            .tessellate_rect(&white, &mut mesh);
            for vertex in &mut mesh.vertices {
                let share = f32::from(vertex.color.a()) / 255.0;
                vertex.color = color(vertex.pos).gamma_multiply(share);
            }
            painter.add(Shape::mesh(mesh));
        }
        if stroke != Stroke::NONE {
            painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
        }
    }
}

/// How far `at` lies along the CSS gradient line of `angle` through `frame`,
/// whose ends are 0 and 1.
fn along(angle: Angle, frame: Rect, at: Pos2) -> f32 {
    let radians = f32::from(angle.degrees()).to_radians();
    let way = vec2(radians.sin(), -radians.cos());
    let length = (frame.width() * way.x).abs() + (frame.height() * way.y).abs();
    if length <= 0.0 {
        return 0.0;
    }
    ((at - frame.center()).dot(way) / length + 0.5).clamp(0.0, 1.0)
}

impl Theme {
    pub fn page_fill(&self) -> Fill {
        Fill::new(self.c.bg, self.gradients.background)
    }

    pub fn sidebar_fill(&self) -> Fill {
        Fill::new(self.c.panel, self.gradients.sidebar)
    }

    /// The fill under [`crate::theme::Colors::accent_ink`]. Marks, lines and
    /// dots stay in the plain accent.
    pub fn accent_fill(&self) -> Fill {
        Fill::new(self.c.accent, self.gradients.accent)
    }

    /// `color` at `share` over the page, as a row's background.
    pub fn page_tint(&self, color: Color32, share: f64) -> Color32 {
        if self.gradients.background.is_none() {
            return mix(self.c.bg, color, share);
        }
        Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            (share * 255.0).round() as u8,
        )
    }
}

/// `rect` as a part of the page. The gradient spans the window, so surfaces
/// side by side and over one another show one picture (the web's
/// `.app-shell` and `--lr-page`).
pub fn paint_page(painter: &Painter, rect: Rect) {
    let ctx = painter.ctx();
    Theme::of(ctx).page_fill().paint_in(
        painter,
        rect,
        CornerRadius::ZERO,
        Stroke::NONE,
        ctx.content_rect(),
    );
}

/// `rect` as a whole sidebar.
pub fn paint_sidebar(painter: &Painter, rect: Rect) {
    Theme::of(painter.ctx())
        .sidebar_fill()
        .paint(painter, rect, CornerRadius::ZERO, Stroke::NONE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    /// Where CSS puts the ends: 45° and 135° reach 0 and 1 in the corners
    /// also of a frame that is not square.
    #[test]
    fn a_gradient_runs_as_in_css() {
        let frame = Rect::from_min_max(pos2(10.0, 20.0), pos2(410.0, 120.0));
        for (angle, start, end) in [
            (Angle::Up, frame.left_bottom(), frame.right_top()),
            (Angle::UpRight, frame.left_bottom(), frame.right_top()),
            (Angle::Right, frame.left_top(), frame.right_bottom()),
            (Angle::DownRight, frame.left_top(), frame.right_bottom()),
            (Angle::Down, frame.right_top(), frame.left_bottom()),
        ] {
            let close = |at, want: f32| (along(angle, frame, at) - want).abs() < 1e-4;
            assert!(close(start, 0.0) && close(end, 1.0), "{angle:?}");
            assert!(close(frame.center(), 0.5), "{angle:?}");
        }
    }

    #[test]
    fn angles_are_stored_in_degrees() {
        for angle in Angle::ALL {
            assert_eq!(Angle::from_degrees(angle.degrees()), Some(angle));
        }
        assert_eq!(Angle::from_degrees(60), None);
    }
}
