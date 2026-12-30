//! Drawing pieces the voice parts share: the speaking ring and its glow
//! (index.css `.gel-avatar.is-speaking`), avatars with it, the mute marks
//! (components/VoiceStateIcons.tsx), dashed seats and the overlay pills
//! on pictures.

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::{CircleShape, Shadow};
use egui::{Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2};
use uuid::Uuid;

use super::session::Person;
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::shell::common;
use crate::theme::{Theme, corner};
use crate::widgets::{AvatarFrame, framed, motion};

/// Video background and the pills over pictures (theme-independent).
pub const VIDEO_BG: Color32 = Color32::from_rgb(0x0b, 0x0d, 0x0e);
/// `rgba(10,12,13,.62)` and its hover `.82`.
pub fn pill(alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(10, 12, 13, (alpha * 255.0).round() as u8)
}
/// The mute marks drawn on pictures.
pub const MARK_ON_PICTURE: Color32 = Color32::from_rgb(0xf3, 0x9b, 0x98);

/// Of someone who is being rung: .45 → 1 → .45 over 1.2s, still with less
/// motion.
pub fn waiting_opacity(ui: &Ui) -> f32 {
    if crate::theme::motion::reduced(ui.ctx()) {
        return 0.45;
    }
    let phase = (ui.input(|i| i.time) as f32 / 1.2).fract();
    let x = 1.0 - (phase * 2.0 - 1.0).abs();
    motion::keep_moving(ui.ctx());
    0.45 + 0.55 * x * x * (3.0 - 2.0 * x)
}

/// How loud a voice looks that no level is known of, and every one with less
/// motion.
const STEADY: f32 = 0.6;
/// How fast a look follows its voice, in seconds: up with a syllable, down
/// slower, so it does not flicker.
const ATTACK: f32 = 0.05;
const RELEASE: f32 = 0.3;

fn levels_id() -> egui::Id {
    egui::Id::unique("voice-levels")
}

/// Keeps the levels of the voices in the call for [`loudness`]; once a
/// frame.
pub fn hear(ctx: &egui::Context, levels: HashMap<Uuid, f32>) {
    ctx.data_mut(|d| d.insert_temp(levels_id(), Arc::new(levels)));
}

/// An RMS level as an ear judges it: a whisper 0, a laugh 1.
fn heard(level: f32) -> f32 {
    ((20.0 * level.max(1e-6).log10() + 50.0) / 35.0).clamp(0.0, 1.0)
}

/// `shown`, `seconds` later, for a voice that is `now` loud.
fn follow(shown: f32, now: f32, seconds: f32) -> f32 {
    let pace = if now > shown { ATTACK } else { RELEASE };
    now + (shown - now) * (-seconds / pace).exp()
}

/// How loud `user` is while they speak, 0 to 1. Steady without a level: an
/// older server's call, or a picture of the call.
pub fn loudness(ctx: &egui::Context, user: Option<Uuid>) -> f32 {
    let levels: Option<Arc<HashMap<Uuid, f32>>> = ctx.data(|d| d.get_temp(levels_id()));
    let level = user.and_then(|user| levels?.get(&user).copied());
    let Some(level) = level.filter(|level| *level > 0.0) else {
        return STEADY;
    };
    if crate::theme::motion::reduced(ctx) {
        return STEADY;
    }
    let id = egui::Id::unique(("voice-loudness", user));
    let now = ctx.input(|i| i.time);
    let last: Option<(f32, f64)> = ctx.data(|d| d.get_temp(id));
    let (shown, at) = last.unwrap_or((STEADY, now));
    let shown = follow(shown, heard(level), (now - at) as f32);
    ctx.data_mut(|d| d.insert_temp(id, (shown, now)));
    motion::keep_moving(ctx);
    shown
}

/// Someone's speaking ring: how much of it shows, and how loud they are.
#[derive(Clone, Copy, Debug)]
pub struct Voice {
    pub share: f32,
    pub loudness: f32,
}

impl Voice {
    pub const SILENT: Self = Self {
        share: 0.0,
        loudness: 0.0,
    };

    /// How bright the glow is.
    fn glow(self) -> f32 {
        0.3 + 0.7 * self.loudness
    }

    /// How much of a light behind them shows.
    pub fn light(self) -> f32 {
        self.share * self.glow()
    }
}

/// How `user` speaks: the ring is on at once with their voice, held through
/// a pause between two words, then fades. `key` is what it is drawn on.
pub fn speaking(
    ui: &Ui,
    key: impl std::hash::Hash + std::fmt::Debug,
    user: Option<Uuid>,
    now: bool,
) -> Voice {
    let share = motion::held(ui.ctx(), ("speaking", key), now);
    let loudness = if share > 0.0 {
        loudness(ui.ctx(), user)
    } else {
        0.0
    };
    Voice { share, loudness }
}

/// The ring and glow around a speaking avatar circle (or pill) in `rect`: a 2px
/// ring, then a 4px ring at 30 % and an 8px blur spread 4 at 45 %, both as
/// bright as the voice is loud. Drawn before the avatar, which covers their
/// inner edges.
pub fn speaking_ring(ui: &Ui, painter: &Painter, rect: Rect, own_ring: bool, voice: Voice) {
    let share = voice.share;
    if share <= 0.0 {
        return;
    }
    let theme = Theme::of(ui.ctx());
    let speaking = theme.c.speaking.gamma_multiply(share);
    let r = rect.height() / 2.0;
    let opacity = voice.glow();
    // CSS blurs with a Gaussian of σ = blur / 2; egui's blur is a linear
    // ramp, which spreads as far at about 14px for the web's 8px.
    let glow = Shadow {
        offset: [0, 0],
        blur: 14,
        spread: 4,
        color: speaking.gamma_multiply(0.45 * opacity),
    };
    painter.add(glow.as_shape(rect, corner(r)));
    // A circle's stroke lies outside its radius. Both rings start a pixel
    // under the avatar: from its very edge they would leave a dark seam.
    let ring = |width: f32, color: Color32| {
        let stroke = Stroke::new(width, color);
        if rect.width() > rect.height() {
            painter.rect_stroke(
                rect.shrink(1.0),
                corner(r - 1.0),
                stroke,
                StrokeKind::Outside,
            );
        } else {
            painter.add(CircleShape::stroke(rect.center(), r - 1.0, stroke));
        }
    };
    ring(5.0, speaking.gamma_multiply(0.30 * opacity));
    if own_ring {
        ring(3.0, speaking);
    }
}

/// The edge of a speaking picture (`.voice-video-tile.is-speaking`): an
/// inset 22px glow spread 6 at 50 %, as bright as the voice is loud, under a
/// 3px inset ring.
/// No avatar shows on a picture, so this edge is its speaking cue.
pub fn picture_speaking_edge(ui: &Ui, painter: &Painter, rect: Rect, radius: f32, voice: Voice) {
    let share = voice.share;
    if share <= 0.0 {
        return;
    }
    let speaking = Theme::of(ui.ctx()).c.speaking.gamma_multiply(share);
    let t = voice.glow();
    for i in 0..6 {
        let a = 0.5 * t * (1.0 - i as f32 / 6.0) * 0.35;
        painter.rect_stroke(
            rect.shrink(3.0 + i as f32 * 3.0),
            corner((radius - 3.0 - i as f32 * 3.0).max(0.0)),
            Stroke::new(3.0, speaking.gamma_multiply(a)),
            StrokeKind::Inside,
        );
    }
    painter.rect_stroke(
        rect,
        corner(radius),
        Stroke::new(3.0, speaking),
        StrokeKind::Inside,
    );
}

/// An avatar circle: picture or initials (`font` px) on the person's
/// tint, with the speaking ring when `speaking`, which takes the place of
/// their own `frame` (GEL-335).
#[allow(clippy::too_many_arguments)]
pub fn avatar(
    ui: &Ui,
    images: &Images,
    rect: Rect,
    id: Option<Uuid>,
    name: &str,
    url: Option<&str>,
    font: f32,
    under: Color32,
    frame: Option<AvatarFrame>,
    speaking: bool,
) {
    let painter = ui.painter().clone();
    let ring = self::speaking(ui, (id, name), id, speaking);
    speaking_ring(ui, &painter, rect, true, ring);
    framed(ui, rect, frame.filter(|_| ring.share <= 0.0), under, || {
        common::avatar(ui, images, rect, id, name, url, font, 1.0, under);
    });
}

/// The voice state from `min` (`VoiceStateIcons`), `size` square with 2
/// between: the closed microphone, then the closed headset. A moderator's mute or
/// deafen (GEL-145) is marked in the danger colour, the person's own in
/// `mark`.
pub fn state_icons(
    painter: &Painter,
    theme: &Theme,
    min: Pos2,
    size: f32,
    p: &Person,
    mark: Color32,
) {
    let held = |by_moderator: bool| if by_moderator { theme.c.danger } else { mark };
    // A mark that comes or goes crosses over with what was in its place.
    let share = |mark: &str, on: bool| motion::toggled(painter.ctx(), (mark, p.id), on);
    let (mic, headset) = (
        share("mic-off", p.mic_off()),
        share("headset-off", p.headset_off()),
    );
    let mut x = min.x;
    for (icon, by_moderator, share) in [
        (Icon::MicOff, p.moderator_muted, mic),
        (Icon::HeadsetOff, p.moderator_deafened, headset),
    ] {
        if share > 0.0 {
            let color = held(by_moderator).gamma_multiply(share);
            icons::paint(painter, icon, pos2(x, min.y), size, color);
            x += size + 2.0;
        }
    }
}

/// A dashed circle (`border: 1.5px dashed`), as Chromium dashes a round
/// border: dashes about twice the width long, evenly spread.
pub fn dashed_circle(painter: &Painter, center: Pos2, radius: f32, width: f32, color: Color32) {
    let r = radius - width / 2.0;
    let length = std::f32::consts::TAU * r;
    let dash = width * 2.0;
    let count = ((length / (dash * 2.0)).round() as usize).max(4);
    let step = std::f32::consts::TAU / count as f32;
    let on = step * 0.5;
    for i in 0..count {
        let start = i as f32 * step - std::f32::consts::FRAC_PI_2;
        let points: Vec<Pos2> = (0..=6)
            .map(|k| {
                let a = start + on * k as f32 / 6.0;
                center + Vec2::new(a.cos(), a.sin()) * r
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(width, color)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GEL-909: the ring is as bright as the voice is loud, up with a
    /// syllable, down slower.
    #[test]
    fn the_look_follows_the_voice() {
        assert_eq!((heard(0.0), heard(1.0)), (0.0, 1.0));
        assert!(heard(0.01) < heard(0.05) && heard(0.05) < heard(0.2));
        let frame = 1.0 / 60.0;
        let up = follow(0.0, 1.0, frame);
        let down = 1.0 - follow(1.0, 0.0, frame);
        assert!(up > 0.2 && down < 0.1, "{up} {down}");
        let again = follow(0.4, 1.0, 0.0);
        assert!(
            (again - 0.4).abs() < 1e-6,
            "asked twice in a frame: {again}"
        );
    }

    /// Without a level, and with less motion, it stands still and asks for no
    /// further frame.
    #[test]
    fn a_voice_without_a_level_looks_steady() {
        let ctx = egui::Context::default();
        let user = Uuid::from_u128(1);
        assert_eq!(loudness(&ctx, Some(user)), STEADY);
        hear(&ctx, HashMap::from([(user, 0.0)]));
        assert_eq!(loudness(&ctx, Some(user)), STEADY);
        assert_eq!(loudness(&ctx, None), STEADY);
    }
}
