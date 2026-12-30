//! One participant's playback volume, local mute and hidden camera
//! (GEL-180), for this client only (components/UserVolumeControl.tsx, voice/userVolume.ts), and the
//! playback slider's mapping (voice/settings.ts): 100 % in the middle.

use std::collections::HashMap;

use egui::{Color32, Ui, vec2};
use gelabber_call::Call;
use gelabber_i18n::voice as texts;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::levels::{self, Kept};
use crate::text::{self, Block};
use crate::theme::Theme;

/// `MAX_PLAYBACK_VOLUME`.
pub const MAX_PLAYBACK: f64 = 4.0;

/// `playbackSliderPosition` (0..200).
pub fn position(volume: f64) -> f64 {
    let v = volume.clamp(0.0, MAX_PLAYBACK);
    if v <= 1.0 {
        (v * 100.0).round()
    } else {
        (100.0 + (v - 1.0) / (MAX_PLAYBACK - 1.0) * 100.0).round()
    }
}

/// `playbackSliderVolume`.
pub fn volume(position: f64) -> f64 {
    let p = position.clamp(0.0, 200.0);
    let v = if p <= 100.0 {
        p / 100.0
    } else {
        1.0 + (p - 100.0) / 100.0 * (MAX_PLAYBACK - 1.0)
    };
    (v * 100.0).round() / 100.0
}

/// A person's level on this client.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub volume: f64,
    pub muted: bool,
    pub camera_hidden: bool,
}

impl Default for Level {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
            camera_hidden: false,
        }
    }
}

impl Kept for Level {
    const FILE: &'static str = "user-volumes.json";

    fn read(entry: &Map<String, Value>) -> Self {
        Self {
            volume: levels::saved_volume(entry, MAX_PLAYBACK),
            muted: levels::saved_flag(entry, "muted"),
            camera_hidden: levels::saved_flag(entry, "cameraHidden"),
        }
    }

    /// `cameraHidden` only while it is, as the web.
    fn entry(&self) -> Value {
        let mut entry = json!({ "volume": self.volume, "muted": self.muted });
        if self.camera_hidden {
            entry["cameraHidden"] = json!(true);
        }
        entry
    }

    fn apply(call: &Call, levels: HashMap<Uuid, Self>) {
        let volumes = levels.into_iter().map(|(user, l)| {
            let volume = gelabber_call::UserVolume {
                volume: l.volume,
                muted: l.muted,
                camera_hidden: l.camera_hidden,
            };
            (user, volume)
        });
        call.set_volumes(volumes.collect());
    }
}

pub fn level(ctx: &egui::Context, user: Uuid) -> Level {
    levels::level(ctx, user)
}

/// The volume chip on a card (`VolumeChip`): `{pct} %` while not 100 %
/// and not muted; returns its width, painted with its left at `x`.
pub fn chip(ui: &Ui, painter: &egui::Painter, x: f32, center_y: f32, lv: Level) -> Option<f32> {
    if lv.muted || (lv.volume - 1.0).abs() < f64::EPSILON {
        return None;
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let label = Block::single(
        ui,
        &texts::percent(&((lv.volume * 100.0).round() as i64).to_string()),
        text::META.weight(600.0),
        c.accent_text,
    );
    let rect = egui::Rect::from_min_size(
        egui::pos2(x, center_y - (label.height() + 2.0) / 2.0),
        vec2(label.width() + 12.0, label.height() + 2.0),
    );
    painter.rect_filled(rect, crate::theme::corner(theme.radius.full), c.selected);
    label.paint(painter, egui::pos2(x + 6.0, rect.top() + 1.0));
    Some(rect.width())
}

/// The locally muted mark (`SpeakerOffIcon 16`).
pub fn muted_mark(painter: &egui::Painter, x: f32, center_y: f32, color: Color32) -> f32 {
    crate::icons::paint(
        painter,
        crate::icons::Icon::SpeakerOff,
        egui::pos2(x, center_y - 8.0),
        16.0,
        color,
    );
    16.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_scale_keeps_100_in_the_middle() {
        assert_eq!(position(1.0), 100.0);
        assert_eq!(position(4.0), 200.0);
        assert_eq!(position(0.5), 50.0);
        assert_eq!(volume(100.0), 1.0);
        assert_eq!(volume(150.0), 2.5);
        assert_eq!(volume(200.0), 4.0);
    }

    #[test]
    fn saved_levels_are_sanitized() {
        let [jonas, mira, tom, ada] = [1, 2, 3, 4].map(Uuid::from_u128);
        let saved = json!({
            jonas.to_string(): { "volume": 9.0 },
            mira.to_string(): { "volume": 1.0, "muted": true },
            tom.to_string(): { "volume": 1.0, "muted": false, "cameraHidden": "yes" },
            ada.to_string(): { "volume": 1.0, "muted": false, "cameraHidden": true },
            "nobody": { "volume": 0.5 },
        });
        let levels = levels::parse::<Level>(&saved);
        assert_eq!(levels.len(), 3);
        assert_eq!(
            levels[&jonas],
            Level {
                volume: 4.0,
                ..Level::default()
            }
        );
        assert_eq!(
            levels[&mira],
            Level {
                muted: true,
                ..Level::default()
            }
        );
        // A hidden camera is kept like a volume, and written as it was read.
        let hidden = Level {
            camera_hidden: true,
            ..Level::default()
        };
        assert_eq!(levels[&ada], hidden);
        assert_eq!(hidden.entry(), saved[&ada.to_string()]);
        assert!(levels[&mira].entry().get("cameraHidden").is_none());
    }
}
