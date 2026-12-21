//! The frame around someone's avatar (components/AvatarFrame.tsx and the
//! `.gel-deco-*` rules of index.css), drawn in their accent colour.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use gelabber_client::FrameStyle;

use crate::screens::settings::card::safe_color;
use crate::theme::{Theme, hex, mix};

/// Avatars smaller than this show every frame as a plain ring (GEL-335).
const SMALL: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ring,
    Glow,
    Rainbow,
    Stars,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AvatarFrame {
    kind: Kind,
    /// `None`: the theme's.
    accent: Option<Color32>,
    opacity: f32,
}

impl AvatarFrame {
    /// `None` without a frame, or with one of a newer server.
    pub fn of(decoration: Option<&str>, accent: Option<&str>) -> Option<Self> {
        let kind = match decoration? {
            "ring" => Kind::Ring,
            "glow" => Kind::Glow,
            "rainbow" => Kind::Rainbow,
            "stars" => Kind::Stars,
            _ => return None,
        };
        Some(Self {
            kind,
            accent: safe_color(accent),
            opacity: 1.0,
        })
    }

    pub fn styled(style: &FrameStyle) -> Option<Self> {
        Self::of(
            style.avatar_decoration.as_deref(),
            style.accent_color.as_deref(),
        )
    }

    /// Faded into the surface as its avatar is.
    pub fn faded(self, opacity: f32) -> Self {
        Self { opacity, ..self }
    }

    fn paint_behind(self, painter: &Painter, theme: &Theme, rect: Rect, gap: Color32) {
        let fade = |c: Color32| mix(gap, c, f64::from(self.opacity));
        let color = fade(self.accent.unwrap_or(theme.c.accent));
        let r = rect.width() / 2.0;
        let center = rect.center();
        if rect.width() < SMALL {
            painter.circle_filled(center, r + 1.5, color);
            return;
        }
        match self.kind {
            Kind::Ring => {
                painter.circle_filled(center, r + 4.0, color);
                painter.circle_filled(center, r + 2.0, gap);
            }
            Kind::Glow => {
                for i in 0..8 {
                    let t = i as f32 / 8.0;
                    let alpha = 0.55 * (1.0 - t) * 0.16;
                    painter.circle_filled(center, r + 3.0 + 10.0 * t, color.gamma_multiply(alpha));
                }
                painter.circle_filled(center, r + 2.0, color);
            }
            Kind::Rainbow => {
                painter.add(rainbow(center, r + 3.0, fade));
                painter.circle_filled(center, r + 1.5, gap);
            }
            Kind::Stars => {
                painter.circle_filled(center, r + 3.5, color);
                painter.circle_filled(center, r + 2.0, gap);
            }
        }
    }

    fn paint_over(self, painter: &Painter, theme: &Theme, rect: Rect, gap: Color32) {
        if self.kind != Kind::Stars || rect.width() < SMALL {
            return;
        }
        let color = mix(
            gap,
            self.accent.unwrap_or(theme.c.accent),
            f64::from(self.opacity),
        );
        let big = (rect.width() * 0.36).max(10.0);
        let small = (rect.width() * 0.24).max(8.0);
        // `top -14%; right -10%` and `bottom -6%; left -12%`, glyph boxes.
        let a = pos2(
            rect.right() + rect.width() * 0.10 - big * 0.42,
            rect.top() - rect.width() * 0.14 + big * 0.5,
        );
        let b = pos2(
            rect.left() - rect.width() * 0.12 + small * 0.42,
            rect.bottom() + rect.width() * 0.06 - small * 0.5,
        );
        for (at, r) in [(a, big * 0.36), (b, small * 0.36)] {
            // A thin halo in the surface colour.
            painter.add(star(at, r + 1.0, gap.gamma_multiply(0.6)));
            painter.add(star(at, r, color));
        }
    }
}

/// Paints what `avatar` paints into `rect` with `frame` around it; `gap` is
/// the surface the ring between the two shows. The presence dot comes
/// after: it is always on top.
pub fn framed(
    ui: &Ui,
    rect: Rect,
    frame: Option<AvatarFrame>,
    gap: Color32,
    avatar: impl FnOnce(),
) {
    let Some(frame) = frame else {
        avatar();
        return;
    };
    let theme = Theme::of(ui.ctx());
    frame.paint_behind(ui.painter(), &theme, rect, gap);
    avatar();
    frame.paint_over(ui.painter(), &theme, rect, gap);
}

/// The conic gradient's disc, from 12 o'clock clockwise.
fn rainbow(center: Pos2, outer: f32, fade: impl Fn(Color32) -> Color32) -> Shape {
    const STOPS: [u32; 7] = [
        0xff5f6d, 0xffc371, 0xf9f871, 0x5ee7a1, 0x4fb3ff, 0xa07cff, 0xff5f6d,
    ];
    const STEPS: usize = 72;
    let color = |t: f32| {
        let seg = (t * 6.0).min(5.999);
        let k = seg.floor() as usize;
        fade(crate::widgets::lerp(
            hex(STOPS[k]),
            hex(STOPS[k + 1]),
            seg - k as f32,
        ))
    };
    let at = |t: f32| {
        let angle = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        center + vec2(angle.cos(), angle.sin()) * outer
    };
    let mut mesh = egui::Mesh::default();
    for i in 0..STEPS {
        let (from, to) = (i as f32 / STEPS as f32, (i + 1) as f32 / STEPS as f32);
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(center, color(from));
        mesh.colored_vertex(at(from), color(from));
        mesh.colored_vertex(at(to), color(to));
        mesh.add_triangle(base, base + 1, base + 2);
    }
    Shape::mesh(mesh)
}

/// "✦": a four-pointed star, `r` from its centre to a point. Two crossed
/// convex shapes, which egui smooths.
pub fn star(center: Pos2, r: f32, color: Color32) -> Shape {
    let waist = r * 0.22;
    let upright = [
        vec2(0.0, -r),
        vec2(waist, -waist),
        vec2(waist, waist),
        vec2(0.0, r),
        vec2(-waist, waist),
        vec2(-waist, -waist),
    ];
    let beam = |points: [Vec2; 6]| {
        let points = points.map(|p| center + p).to_vec();
        Shape::convex_polygon(points, color, Stroke::NONE)
    };
    Shape::Vec(vec![beam(upright), beam(upright.map(Vec2::rot90))])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An avatar `size` wide in the frame `decoration`, as drawn.
    fn drawn(decoration: &'static str, size: f32) -> Vec<u8> {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(80.0, 80.0))
            .renderer(crate::app::testkit::gpu_renderer())
            .build_ui(move |ui| {
                crate::theme::set(ui.ctx(), Theme::dark());
                let bg = Theme::dark().c.bg;
                ui.painter().rect_filled(ui.max_rect(), 0.0, bg);
                let rect = Rect::from_center_size(pos2(40.0, 40.0), vec2(size, size));
                let frame = AvatarFrame::of(Some(decoration), Some("#ff5500"));
                framed(ui, rect, frame, bg, || {
                    ui.painter()
                        .circle_filled(rect.center(), size / 2.0, Color32::GRAY);
                });
            });
        harness.run_steps(2);
        harness.render().expect("render").into_raw()
    }

    #[test]
    fn a_small_avatar_shows_every_frame_as_the_same_ring() {
        let plain = drawn("ring", 20.0);
        assert_ne!(plain, drawn("", 20.0), "a ring");
        for decoration in ["glow", "rainbow", "stars"] {
            assert_eq!(drawn(decoration, 20.0), plain, "{decoration}");
            assert_ne!(
                drawn(decoration, 32.0),
                drawn("ring", 32.0),
                "{decoration} in full"
            );
        }
    }

    #[test]
    fn a_frame_of_a_newer_server_is_none() {
        assert_eq!(AvatarFrame::of(Some("flames"), Some("#ff5500")), None);
        assert_eq!(AvatarFrame::of(None, Some("#ff5500")), None);
    }
}
