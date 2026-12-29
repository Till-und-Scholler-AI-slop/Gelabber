//! How a person's card is drawn (GEL-335): the effect behind it, its frame,
//! and its colours mixed with their accent colour. The web draws the same
//! (web/src/profile/cardStyle.ts, components/profileCard.css).

use egui::{Color32, Id, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_i18n::settings as texts;

use crate::theme::{NameFill, Theme, contrast, corner, mix};
use crate::widgets::avatar_frame::star;

/// An effect or a frame by the API's name, and what the editor calls it.
pub type Choice = (&'static str, fn() -> &'static str);

pub const EFFECTS: [Choice; 3] = [
    ("shimmer", texts::card_effect_shimmer),
    ("stars", texts::card_effect_stars),
    ("confetti", texts::card_effect_confetti),
];
pub const FRAMES: [Choice; 3] = [
    ("line", texts::card_frame_line),
    ("double", texts::card_frame_double),
    ("gradient", texts::card_frame_gradient),
];

/// Shares of the accent colour, in percent: at most a fifth of the card, and
/// below a twentieth nobody would see it.
const TINT_MOST: u32 = 20;
const TINT_LEAST: u32 = 5;
const BORDER_SHARE: f64 = 0.4;
const READABLE: f64 = 4.5;

/// The card's own two colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub background: Color32,
    pub border: Color32,
}

/// The card's background and border with `accent` mixed in: as much of it as
/// leaves every text colour on the card, the name's included, at 4.5:1.
/// The theme's own colours where there is no accent colour, none of it fits,
/// or the theme is a high-contrast one.
pub fn surface(theme: &Theme, accent: Option<Color32>, name: Option<NameFill>) -> Surface {
    let c = &theme.c;
    let plain = Surface {
        background: c.panel,
        border: c.border,
    };
    let accent = accent.filter(|_| !theme.definition.is_high_contrast());
    let Some(accent) = accent else { return plain };
    let mut inks = vec![c.text, c.muted, c.accent_text];
    match name {
        Some(NameFill::Solid(color)) => inks.push(color),
        Some(NameFill::Gradient(from, to)) => inks.extend([from, to]),
        None => {}
    }
    (TINT_LEAST..=TINT_MOST)
        .rev()
        .map(|share| mix(c.panel, accent, f64::from(share) / 100.0))
        .find(|background| {
            inks.iter()
                .all(|ink| contrast(*ink, *background) >= READABLE)
        })
        .map_or(plain, |background| Surface {
            background,
            border: mix(c.border, accent, BORDER_SHARE),
        })
}

/// The seconds since the card `id` opened: since it was first drawn after a
/// frame without it.
pub fn open_for(ui: &Ui, id: Id) -> f32 {
    let ctx = ui.ctx();
    let (now, frame) = (ctx.input(|i| i.time), ctx.cumulative_frame_nr());
    let opened = ctx.data_mut(|d| {
        let (opened, seen) = d.get_temp_mut_or(id, (now, frame));
        if frame > *seen + 1 {
            *opened = now;
        }
        *seen = frame;
        *opened
    });
    (now - opened) as f32
}

/// Every effect is over by then.
const EFFECT_S: f32 = 3.0;

/// A piece of an effect at rest: its centre, `x` in percent of the card's
/// width and `y` in pixels from its top, its size, when it sets off in
/// milliseconds, and how far it is turned in degrees. They rest on the
/// banner and beside the avatar, where the card has no text.
type Piece = (f32, f32, f32, f32, f32);

const STARS: [Piece; 10] = [
    (12.0, 22.0, 14.0, 0.0, 0.0),
    (30.0, 50.0, 10.0, 300.0, 0.0),
    (46.0, 18.0, 12.0, 700.0, 0.0),
    (64.0, 46.0, 16.0, 200.0, 0.0),
    (80.0, 20.0, 10.0, 900.0, 0.0),
    (92.0, 60.0, 14.0, 500.0, 0.0),
    (44.0, 114.0, 12.0, 1100.0, 0.0),
    (60.0, 124.0, 9.0, 1500.0, 0.0),
    (77.0, 112.0, 15.0, 1300.0, 0.0),
    (93.0, 124.0, 10.0, 1700.0, 0.0),
];

const CONFETTI: [Piece; 16] = [
    (6.0, 30.0, 9.0, 0.0, 20.0),
    (15.0, 44.0, 9.0, 350.0, -35.0),
    (24.0, 18.0, 9.0, 700.0, 60.0),
    (36.0, 46.0, 9.0, 150.0, 10.0),
    (44.0, 74.0, 9.0, 500.0, -50.0),
    (52.0, 26.0, 9.0, 250.0, 35.0),
    (60.0, 60.0, 9.0, 600.0, -15.0),
    (70.0, 20.0, 9.0, 50.0, 70.0),
    (78.0, 54.0, 9.0, 400.0, 25.0),
    (88.0, 30.0, 9.0, 750.0, -40.0),
    (95.0, 72.0, 9.0, 200.0, 15.0),
    (42.0, 112.0, 9.0, 550.0, -25.0),
    (54.0, 128.0, 9.0, 300.0, 50.0),
    (66.0, 110.0, 9.0, 650.0, -60.0),
    (80.0, 126.0, 9.0, 100.0, 20.0),
    (92.0, 112.0, 9.0, 450.0, -10.0),
];

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Paints `effect` into the card's inside `rect`, `at` seconds after the
/// card opened, or as the still picture it rests as (`None`). Returns
/// whether it still moves. An effect of a newer server paints nothing.
pub fn paint_effect(
    painter: &Painter,
    rect: Rect,
    effect: Option<&str>,
    color: Color32,
    at: Option<f32>,
) -> bool {
    let at = at.filter(|at| *at < EFFECT_S);
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    // Lighter and darker shades tell the pieces from a banner in the accent
    // colour.
    let light = mix(color, Color32::WHITE, 0.4);
    let shades = [light, mix(color, Color32::BLACK, 0.25), color];
    // How far a piece that sets off at `delay` is on its way of `ms`.
    let way = |delay: f32, ms: f32| at.map_or(1.0, |at| (at * 1000.0 - delay) / ms);
    let rest = |x: f32, y: f32| pos2(rect.left() + rect.width() * x / 100.0, rect.top() + y);
    match effect {
        Some("shimmer") => {
            let travel = 1.0 - ease_out(way(0.0, 2400.0));
            painter.add(shimmer(rect, light, travel));
        }
        Some("stars") => {
            for (i, (x, y, size, delay, _)) in STARS.into_iter().enumerate() {
                let t = way(delay, 900.0);
                if t <= 0.0 {
                    continue;
                }
                let (scale, opacity) = if t < 0.6 {
                    let k = ease_out(t / 0.6);
                    (1.4 * k, k)
                } else {
                    (1.4 - 0.4 * ease_out((t - 0.6) / 0.4), 1.0)
                };
                let ink = shades[i % 3].gamma_multiply(opacity);
                painter.add(star(rest(x, y), size / 2.0 * scale, ink));
            }
        }
        Some("confetti") => {
            for (i, (x, y, size, delay, turn)) in CONFETTI.into_iter().enumerate() {
                let t = way(delay, 1800.0);
                if t <= 0.0 {
                    continue;
                }
                let left = 1.0 - ease_out(t);
                let center = rest(x, y) - vec2(0.0, 160.0 * left);
                let turned = egui::emath::Rot2::from_angle((turn + 320.0 * left).to_radians());
                let half = vec2(size * 0.55, size) / 2.0;
                let corners = [
                    vec2(-half.x, -half.y),
                    vec2(half.x, -half.y),
                    vec2(half.x, half.y),
                    vec2(-half.x, half.y),
                ];
                painter.add(Shape::convex_polygon(
                    corners.map(|corner| center + turned * corner).to_vec(),
                    shades[i % 3].gamma_multiply((t / 0.15).min(1.0)),
                    Stroke::NONE,
                ));
            }
        }
        _ => return false,
    }
    at.is_some()
}

/// The banner's height, and where the text starts below it.
const BANNER: f32 = 96.0;
const HEAD: f32 = 142.0;

/// A slanted band of light over the banner and the strip beside the avatar,
/// which it fades out in. `travel`: how much of its way in from the left is
/// ahead of it.
fn shimmer(rect: Rect, color: Color32, travel: f32) -> Shape {
    const COLUMNS: u32 = 48;
    const ROWS: [f32; 11] = [
        0.0, 1.0, 2.0, 4.0, 7.0, 13.0, 40.0, 70.0, BANNER, 119.0, HEAD,
    ];
    /// The card's corners, which nothing clips.
    const ROUND: f32 = 13.0;
    let band = rect.width() * 0.45;
    let left = rect.left() + rect.width() * 0.55 - band * 2.5 * travel;
    let mut mesh = egui::Mesh::default();
    for y in ROWS {
        let off = (ROUND - y).max(0.0);
        let inset = ROUND - (ROUND * ROUND - off * off).sqrt();
        // `skewX(-20deg)` around the band's middle.
        let slant = (HEAD / 2.0 - y) * 20f32.to_radians().tan();
        let fade = 1.0 - ((y - BANNER) / (HEAD - BANNER)).max(0.0);
        for column in 0..=COLUMNS {
            let x = egui::lerp(
                rect.left() + inset..=rect.right() - inset,
                column as f32 / COLUMNS as f32,
            );
            let across = (x - slant - left) / band;
            let light = (1.0 - (2.0 * across - 1.0).abs()).max(0.0);
            mesh.colored_vertex(
                pos2(x, rect.top() + y),
                color.gamma_multiply(0.6 * light * fade),
            );
        }
    }
    let row = COLUMNS + 1;
    for y in 0..ROWS.len() as u32 - 1 {
        for x in 0..COLUMNS {
            let at = y * row + x;
            mesh.add_triangle(at, at + 1, at + row);
            mesh.add_triangle(at + 1, at + row, at + row + 1);
        }
    }
    Shape::mesh(mesh)
}

/// Whether the card has a frame of its own this app knows.
pub fn has_frame(frame: Option<&str>) -> bool {
    FRAMES.iter().any(|(name, _)| Some(*name) == frame)
}

/// Paints the card's frame along the inside of `rect`, the card without its
/// 1px border.
pub fn paint_frame(
    painter: &Painter,
    rect: Rect,
    frame: Option<&str>,
    color: Color32,
    background: Color32,
) {
    let line = |inset: f32, width: f32, color: Color32| {
        painter.rect_stroke(
            rect.shrink(inset),
            corner(f32::from(super::card::ROUND) - 1.0 - inset),
            Stroke::new(width, color),
            StrokeKind::Inside,
        );
    };
    match frame {
        Some("line") => line(0.0, 2.0, color),
        Some("double") => {
            line(1.5, 2.0, background);
            line(0.0, 1.5, color);
            line(3.5, 1.5, color);
        }
        Some("gradient") => {
            painter.add(gradient_ring(rect, 3.0, color, mix(background, color, 0.2)));
        }
        _ => {}
    }
}

/// A ring `width` wide along the inside of `rect`, from `from` at its top
/// left to `to` at its bottom right.
fn gradient_ring(rect: Rect, width: f32, from: Color32, to: Color32) -> Shape {
    const ARC: usize = 12;
    // The outline `inset` into the ring, clockwise from the top left.
    let outline = |inset: f32| -> Vec<Pos2> {
        let inner = rect.shrink(inset);
        let r = 13.0 - inset;
        let centers = [
            pos2(inner.left() + r, inner.top() + r),
            pos2(inner.right() - r, inner.top() + r),
            pos2(inner.right() - r, inner.bottom() - r),
            pos2(inner.left() + r, inner.bottom() - r),
        ];
        let mut points = Vec::with_capacity(4 * (ARC + 1));
        for (quarter, center) in centers.into_iter().enumerate() {
            for step in 0..=ARC {
                let turn = quarter as f32 + step as f32 / ARC as f32;
                let angle = std::f32::consts::PI + turn * std::f32::consts::FRAC_PI_2;
                points.push(center + vec2(angle.cos(), angle.sin()) * r);
            }
        }
        points
    };
    let reach = rect.width() + rect.height();
    let color = |p: Pos2| {
        let along = ((p.x - rect.left()) + (p.y - rect.top())) / reach;
        crate::widgets::lerp(from, to, along.clamp(0.0, 1.0))
    };
    let mut mesh = egui::Mesh::default();
    // Its two edges fade over a pixel, as egui smooths its own shapes.
    let loops = [
        (-0.5, 0.0),
        (0.5, 1.0),
        (width - 0.5, 1.0),
        (width + 0.5, 0.0),
    ];
    for (inset, opacity) in loops {
        for p in outline(inset) {
            mesh.colored_vertex(p, color(p).gamma_multiply(opacity));
        }
    }
    let points = 4 * (ARC as u32 + 1);
    for ring in 0..loops.len() as u32 - 1 {
        for i in 0..points {
            let (a, b) = (ring * points + i, ring * points + (i + 1) % points);
            mesh.add_triangle(a, b, a + points);
            mesh.add_triangle(b, a + points, b + points);
        }
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::settings::themes::presets;
    use crate::theme::hex;
    use gelabber_client::RoleColor;

    const ACCENTS: [u32; 8] = [
        0x000000, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff, 0xffee00, 0x7c6cf2, 0x808080,
    ];

    fn preset(id: &str) -> Theme {
        let found = presets().into_iter().find(|preset| preset.id == id);
        Theme::from_definition(found.expect("a preset"))
    }

    /// In every preset theme, whoever's name the card shows.
    #[test]
    fn a_tinted_card_keeps_every_text_readable() {
        for theme in presets().into_iter().map(Theme::from_definition) {
            let c = &theme.c;
            let names = RoleColor::ALL.map(|color| theme.role_name(color));
            for accent in ACCENTS.map(hex) {
                for name in names.into_iter().chain([None]) {
                    let tint = surface(&theme, Some(accent), name.map(NameFill::Solid));
                    if tint.background == c.panel {
                        continue;
                    }
                    let inks = [c.text, c.muted, c.accent_text].into_iter().chain(name);
                    for ink in inks {
                        let ratio = contrast(ink, tint.background);
                        assert!(ratio >= 4.5, "{}: {accent:?} {ratio}", theme.definition.id);
                    }
                }
            }
        }
    }

    /// A card is a share of its accent over the theme's panel.
    #[test]
    fn a_tinted_card_mixes_its_accent_into_the_panel() {
        for (id, accent, background, border) in [
            ("dark", 0xffffff, 0x3c3e3f, 0x85898b),
            ("dark", 0xff5500, 0x472717, 0x854525),
            ("light", 0xffffff, 0xf2eee8, 0xeae6e0),
            ("rose-pine", 0x7c6cf2, 0xddd6e3, 0xb7aee3),
        ] {
            assert_eq!(
                surface(&preset(id), Some(hex(accent)), None),
                Surface {
                    background: hex(background),
                    border: hex(border)
                },
                "{id} {accent:06x}"
            );
        }
    }

    /// A theme someone made, whose text barely reads as it is.
    #[test]
    fn a_card_no_tint_fits_keeps_the_themes_colours() {
        let mut theme = Theme::dark();
        theme.c.panel = hex(0x202020);
        theme.c.text = hex(0x7f7f7f);
        let plain = Surface {
            background: theme.c.panel,
            border: theme.c.border,
        };
        assert_eq!(surface(&theme, Some(Color32::WHITE), None), plain);
        assert_eq!(surface(&theme, None, None), plain);
    }
}
