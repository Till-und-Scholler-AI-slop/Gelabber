//! Drawing pieces the voice parts share: the speaking ring and its glow
//! (index.css `.gel-avatar.is-speaking`), avatars with it, the mute marks
//! (components/VoiceStateIcons.tsx), dashed seats and the overlay pills
//! on pictures.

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

/// `lr-speaking-glow`: opacity .45 → 1 → .45 over 1.2s, ease-in-out.
pub fn glow_opacity(ui: &Ui) -> f32 {
    let reduced = crate::theme::motion::reduced(ui.ctx());
    if reduced {
        return 0.45;
    }
    let t = ui.input(|i| i.time) as f32;
    let phase = (t / 1.2).fract();
    // Half a cycle up, half down, each eased.
    let x = if phase < 0.5 {
        phase * 2.0
    } else {
        2.0 - phase * 2.0
    };
    let eased = x * x * (3.0 - 2.0 * x);
    motion::keep_moving(ui.ctx());
    0.45 + 0.55 * eased
}

/// How much of someone's speaking ring shows: on at once with their voice,
/// held through a pause between two words, then fading.
pub fn speaking(ui: &Ui, person: impl std::hash::Hash + std::fmt::Debug, now: bool) -> f32 {
    motion::held(ui.ctx(), ("speaking", person), now)
}

/// The ring and glow around a speaking avatar circle (or pill) in `rect`: a 2px
/// ring, then a 4px ring at 30 % and an 8px blur spread 4 at 45 %, both
/// breathing. Drawn before the avatar, which covers their inner edges.
/// `share` of [`speaking`] of it shows.
pub fn speaking_ring(ui: &Ui, painter: &Painter, rect: Rect, own_ring: bool, share: f32) {
    if share <= 0.0 {
        return;
    }
    let theme = Theme::of(ui.ctx());
    let speaking = theme.c.speaking.gamma_multiply(share);
    let r = rect.height() / 2.0;
    let opacity = glow_opacity(ui);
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
/// inset 22px glow spread 6 at 50 %, breathing, under a 3px inset ring.
/// No avatar shows on a picture, so this edge is its speaking cue.
pub fn picture_speaking_edge(ui: &Ui, painter: &Painter, rect: Rect, radius: f32, share: f32) {
    if share <= 0.0 {
        return;
    }
    let speaking = Theme::of(ui.ctx()).c.speaking.gamma_multiply(share);
    let t = glow_opacity(ui);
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
    let ring = self::speaking(ui, (id, name), speaking);
    speaking_ring(ui, &painter, rect, true, ring);
    framed(ui, rect, frame.filter(|_| ring <= 0.0), under, || {
        common::avatar(ui, images, rect, id, name, url, font, 1.0, under);
    });
}

/// The voice state from `min` (`VoiceStateIcons`), `size` square with 2
/// between: the closed microphone, else the `speaker` colour's speaker
/// where one is shown, then the closed headset. A moderator's mute or
/// deafen (GEL-145) is marked in the danger colour, the person's own in
/// `mark`.
pub fn state_icons(
    painter: &Painter,
    theme: &Theme,
    min: Pos2,
    size: f32,
    p: &Person,
    speaker: Option<Color32>,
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
    let mut paint = |marks: [Option<(Icon, Color32, f32)>; 2]| {
        let marks = marks.into_iter().flatten().filter(|m| m.2 > 0.0);
        let at = if x > min.x { x + 2.0 } else { x };
        for (icon, color, share) in marks {
            let color = color.gamma_multiply(share);
            icons::paint(painter, icon, pos2(at, min.y), size, color);
            x = at + size;
        }
    };
    paint([
        Some((Icon::MicOff, held(p.moderator_muted), mic)),
        speaker.map(|color| (Icon::Speaker, color, 1.0 - mic)),
    ]);
    let headset = (Icon::HeadsetOff, held(p.moderator_deafened), headset);
    paint([Some(headset), None]);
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
