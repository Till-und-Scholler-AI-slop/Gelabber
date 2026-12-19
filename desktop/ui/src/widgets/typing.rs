//! The typing dots (components/TypingDots.tsx, typingDots.css): three 4px
//! circles 3px apart, in the typist's style (GEL-81).

use egui::{Color32, Pos2, Ui, Vec2, pos2};
use gelabber_client::TypingStyle;

/// What the three dots take.
pub const TYPING_DOTS: Vec2 = Vec2::new(18.0, 4.0);

/// Paints the dots from `left`, the middle of their left edge. With "Reduce
/// motion" every style stands still at full opacity.
pub fn typing_dots(ui: &Ui, left: Pos2, style: TypingStyle, color: Color32) {
    let reduced = crate::screens::settings::prefs::get(ui.ctx()).reduced_motion;
    let style = if reduced { TypingStyle::Still } else { style };
    let t = ui.input(|i| i.time);
    for i in 0..3_u8 {
        let (alpha, up) = match style {
            TypingStyle::Dots => {
                // 1.2s: 0.35 → 1 and 2px up at 30%, staggered by 0.15s.
                let phase = ((t - f64::from(i) * 0.15) / 1.2).rem_euclid(1.0) as f32;
                let k = if phase < 0.3 {
                    phase / 0.3
                } else if phase < 0.6 {
                    1.0 - (phase - 0.3) / 0.3
                } else {
                    0.0
                };
                (0.35 + 0.65 * k, 2.0 * k)
            }
            TypingStyle::Pulse => {
                // 1.6s: 0.3 → 1 at half, all three together.
                let turn = (t / 1.6).rem_euclid(1.0) as f32 * std::f32::consts::TAU;
                (0.3 + 0.7 * (1.0 - turn.cos()) / 2.0, 0.0)
            }
            TypingStyle::Still => (1.0, 0.0),
        };
        ui.painter().circle_filled(
            pos2(left.x + 2.0 + 7.0 * f32::from(i), left.y - up),
            2.0,
            color.gamma_multiply(alpha),
        );
    }
    if style != TypingStyle::Still {
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::settings::prefs;

    /// The circles drawn at `time`: their middle and how opaque they are.
    fn drawn(ctx: &egui::Context, style: TypingStyle, time: f64) -> Vec<(Pos2, u8)> {
        let input = egui::RawInput {
            time: Some(time),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            typing_dots(ui, pos2(10.0, 10.0), style, Color32::WHITE);
        });
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle) => Some((circle.center, circle.fill.a())),
                _ => None,
            })
            .collect()
    }

    /// GEL-81: each style moves in its own way, "still" not at all.
    #[test]
    fn the_styles_move_in_their_own_way() {
        let _config = TempConfig::new("typing-dots");
        let ctx = egui::Context::default();
        let at_rest = [(12.0, 255), (19.0, 255), (26.0, 255)].map(|(x, a)| (pos2(x, 10.0), a));
        let dots = drawn(&ctx, TypingStyle::Dots, 12.2);
        assert_eq!(dots.len(), 3);
        assert!(dots[0].0.y < dots[1].0.y, "one after the other: {dots:?}");
        let pulse = [12.8, 13.6].map(|time| drawn(&ctx, TypingStyle::Pulse, time));
        for frame in &pulse {
            assert!(
                frame
                    .iter()
                    .all(|dot| dot.1 == frame[0].1 && dot.0.y == 10.0)
            );
        }
        assert_ne!(pulse[0], pulse[1]);
        for time in [14.1, 14.4] {
            assert_eq!(drawn(&ctx, TypingStyle::Still, time), at_rest);
        }
    }

    /// GEL-81: with "Reduce motion" every style stands still at full opacity.
    #[test]
    fn reduced_motion_draws_every_style_still() {
        let _config = TempConfig::new("typing-dots-reduced");
        let ctx = egui::Context::default();
        prefs::update(&ctx, |p| p.reduced_motion = true);
        let still = drawn(&ctx, TypingStyle::Still, 20.0);
        assert_eq!(still.len(), 3);
        assert!(still.iter().all(|dot| dot.1 == 255), "{still:?}");
        for (i, style) in [TypingStyle::Dots, TypingStyle::Pulse]
            .into_iter()
            .enumerate()
        {
            for step in 0..4 {
                let time = 21.0 + i as f64 + f64::from(step) * 0.2;
                assert_eq!(drawn(&ctx, style, time), still, "{style:?} at {time}");
            }
        }
    }
}
