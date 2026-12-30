//! One participant's playback volume, local mute and hidden camera
//! (GEL-180), for this client only (components/UserVolumeControl.tsx, voice/userVolume.ts), and the
//! playback slider's mapping (voice/settings.ts): 100 % in the middle.

use std::collections::HashMap;

use egui::{Color32, Id, Sense, Ui, UiBuilder, vec2};
use gelabber_call::Call;
use gelabber_i18n::voice as texts;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::levels::{self, Kept};
use crate::icons::Icon;
use crate::screens::settings::controls;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, space};
use crate::widgets::{Checkbox, IconButton};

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

/// The same in one line, for the small card: mute, the slider and the
/// percentage.
pub fn line(ui: &mut Ui, call: &Call, user: Uuid) {
    let c = Theme::of(ui.ctx()).c;
    let before = level(ui.ctx(), user);
    let mut now = before;
    let size = vec2(ui.available_width(), control::SM);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let icon = if now.muted {
        Icon::SpeakerOff
    } else {
        Icon::Speaker
    };
    let mute = IconButton::new(icon, texts::user_volume_mute_locally())
        .at(egui::Rect::from_min_size(
            row.min,
            vec2(row.height(), row.height()),
        ))
        .id(Id::unique(("user-volume-line-mute", user)))
        .pressed(now.muted);
    if ui.add(mute).clicked() {
        now.muted = !now.muted;
    }
    let percent = |volume: f64| {
        let volume = (volume * 100.0).round() as i64;
        Block::single(
            ui,
            &texts::percent(&volume.to_string()),
            text::META,
            c.muted,
        )
    };
    let shown = percent(now.volume);
    // The widest number keeps the slider's end where it is.
    let slider = egui::Rect::from_min_max(
        egui::pos2(row.left() + row.height() + space::S2, row.center().y - 10.0),
        egui::pos2(
            row.right() - percent(MAX_PLAYBACK).width() - space::S2,
            row.center().y + 10.0,
        ),
    );
    shown.paint(
        ui.painter(),
        egui::pos2(
            row.right() - shown.width(),
            row.center().y - shown.height() / 2.0,
        ),
    );
    let mut at = position(now.volume);
    let moved = controls::place(ui, UiBuilder::new().max_rect(slider), |ui| {
        controls::slider_named(
            ui,
            ("user-volume-line", user),
            texts::user_volume_volume(),
            &mut at,
            (0.0, 200.0, 1.0),
            now.muted,
        )
    });
    if moved {
        now.volume = volume(at);
    }
    if now != before {
        levels::set(ui.ctx(), call, user, now);
    }
}

/// `UserVolumeControl`: "Lautstärke" and the percentage, the slider,
/// "Lokal stummschalten" with "Zurücksetzen", and the hint. Grid gap 10.
pub fn control(ui: &mut Ui, call: &Call, user: Uuid) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut lv = level(ui.ctx(), user);
    let before = lv;
    let width = ui.available_width();
    let body = TextStyle::new(14.0, 400.0, 1.5);
    // Row: label and value.
    let (row, _) = ui.allocate_exact_size(vec2(width, 21.0), Sense::hover());
    Block::single(ui, texts::user_volume_volume(), body, c.text).paint(ui.painter(), row.min);
    let pct = texts::percent(&((lv.volume * 100.0).round() as i64).to_string());
    let value = Block::single(ui, &pct, body, c.muted);
    value.paint(
        ui.painter(),
        egui::pos2(row.right() - value.width(), row.top()),
    );
    ui.add_space(10.0);
    let mut pos = position(lv.volume);
    let slider = egui::Rect::from_min_size(ui.cursor().min, vec2(width, 20.0));
    let changed = controls::place(ui, UiBuilder::new().max_rect(slider), |ui| {
        controls::slider_named(
            ui,
            ("user-volume", user),
            texts::user_volume_volume(),
            &mut pos,
            (0.0, 200.0, 1.0),
            lv.muted,
        )
    });
    ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    if changed {
        lv.volume = volume(pos);
    }
    ui.add_space(10.0);
    // Row: local mute and reset.
    let (row, _) = ui.allocate_exact_size(vec2(width, 21.0), Sense::hover());
    let check = egui::Rect::from_min_size(
        egui::pos2(row.left(), row.center().y - 10.0),
        vec2(20.0, 20.0),
    );
    ui.put(
        check,
        Checkbox::new(&mut lv.muted).label(texts::user_volume_mute_locally()),
    );
    let label = Block::single(ui, texts::user_volume_mute_locally(), body, c.text);
    label.paint(ui.painter(), egui::pos2(row.left() + 28.0, row.top()));
    let mute_hit = ui.interact(
        egui::Rect::from_min_size(row.min + vec2(28.0, 0.0), vec2(label.width(), 21.0)),
        Id::unique(("user-volume-mute", user)),
        Sense::click(),
    );
    if mute_hit.clicked() {
        lv.muted = !lv.muted;
    }
    let changed_level = lv != Level::default();
    let reset_color = if changed_level {
        c.accent_text
    } else {
        c.muted
    };
    let reset = Block::single(
        ui,
        texts::user_volume_reset(),
        text::UI.weight(400.0),
        reset_color,
    );
    let reset_rect = egui::Rect::from_min_size(
        egui::pos2(row.right() - reset.width(), row.top()),
        vec2(reset.width(), 21.0),
    );
    reset.paint(
        ui.painter(),
        egui::pos2(reset_rect.left(), row.center().y - reset.height() / 2.0),
    );
    let reset_hit = ui.interact(
        reset_rect,
        Id::unique(("user-volume-reset", user)),
        if changed_level {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    reset_hit.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            changed_level,
            texts::user_volume_reset(),
        )
    });
    if reset_hit.clicked() {
        lv = Level::default();
    }
    ui.add_space(10.0);
    let hint = Block::wrapped(ui, texts::user_volume_hint(), text::META, c.muted, width);
    let (r, _) = ui.allocate_exact_size(vec2(width, hint.height()), Sense::hover());
    hint.paint(ui.painter(), r.min);
    if lv != before {
        levels::set(ui.ctx(), call, user, lv);
    }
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
