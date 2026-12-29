//! The sound of one watched Live (GEL-215, web voice/LiveSound.tsx): its
//! volume and mute for this client only, on top of "Live-Ton", which stays
//! the level and the mute of all Lives. The speaker on the picture, "Ton" in
//! its menu and the watch strip's volume.

use std::collections::HashMap;

use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_call::{Call, LiveLevel};
use gelabber_i18n::voice as texts;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::levels::{self, Kept};
use crate::icons::{self, Icon};
use crate::screens::settings::{controls, prefs};
use crate::screens::shell::common;
use crate::text::{self, Block};
use crate::theme::{Theme, corner};

/// `MAX_LIVE_VOLUME`: a single Live goes up to 200 %.
const MAX: f64 = 2.0;

impl Kept for LiveLevel {
    const FILE: &'static str = "live-volumes.json";

    fn read(entry: &Map<String, Value>) -> Self {
        Self {
            volume: levels::saved_volume(entry, MAX),
            muted: levels::saved_flag(entry, "muted"),
        }
    }

    fn entry(&self) -> Value {
        json!({ "volume": self.volume, "muted": self.muted })
    }

    fn apply(call: &Call, levels: HashMap<Uuid, Self>) {
        call.set_live_levels(levels);
    }
}

/// How `owner`'s Live sounds here (`useLiveSound`).
#[derive(Clone, Copy)]
pub struct Sound {
    owner: Uuid,
    level: LiveLevel,
    /// "Live-Ton" is muted for all Lives.
    all_muted: bool,
}

impl Sound {
    pub fn of(ctx: &egui::Context, owner: Uuid) -> Self {
        Self {
            owner,
            level: levels::level(ctx, owner),
            all_muted: prefs::get(ctx).source_audio_muted,
        }
    }

    pub fn off(self) -> bool {
        self.level.muted || self.all_muted
    }

    pub fn icon(self) -> Icon {
        speaker(self.off())
    }

    /// What a press on the speaker does.
    pub fn title(self) -> &'static str {
        if self.all_muted {
            texts::live_sound_all_on()
        } else if self.level.muted {
            texts::live_sound_on()
        } else {
            texts::live_sound_off()
        }
    }

    /// This Live's sound off or on; with "Live-Ton" muted it comes back for
    /// all Lives, as [`Self::title`] says.
    pub fn toggle(self, ctx: &egui::Context, call: &Call) {
        if self.all_muted {
            prefs::update(ctx, |p| p.source_audio_muted = false);
        }
        let muted = !self.all_muted && !self.level.muted;
        self.set(
            ctx,
            call,
            LiveLevel {
                muted,
                ..self.level
            },
        );
    }

    fn set(self, ctx: &egui::Context, call: &Call, level: LiveLevel) {
        levels::set(ctx, call, self.owner, level);
    }
}

fn speaker(off: bool) -> Icon {
    if off { Icon::SpeakerOff } else { Icon::Speaker }
}

fn percent(volume: f64) -> String {
    texts::percent(&((volume * 100.0).round() as i64).to_string())
}

/// "Ton" in the picture's menu (`LiveSoundSettings`): the volume, "Ton aus"
/// and, while "Live-Ton" is muted for all Lives, that.
pub fn settings(ui: &mut Ui, call: &Call, owner: Uuid, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    let sound = Sound::of(ui.ctx(), owner);
    let mut level = sound.level;
    // `.voice-quick`: 6px around, 2px at the end.
    let left = ui.cursor().min.x + 6.0;
    let width = width - 12.0;
    ui.add_space(6.0);
    let top = ui.cursor().min.y;
    Block::single(
        ui,
        texts::live_sound_volume(),
        text::META.weight(600.0),
        c.muted,
    )
    .paint(ui.painter(), pos2(left, top));
    let shown = Block::single(ui, &percent(level.volume), text::META, c.text);
    shown.paint(ui.painter(), pos2(left + width - shown.width(), top));
    let slider = Rect::from_min_size(pos2(left, top + 16.8 + 6.0), vec2(width, 20.0));
    let mut pos = level.volume * 100.0;
    let moved = controls::place(ui, UiBuilder::new().max_rect(slider), |ui| {
        controls::slider_named(
            ui,
            ("live-volume", owner),
            texts::live_sound_volume(),
            &mut pos,
            (0.0, MAX * 100.0, 1.0),
            level.muted || call.with_state(|s| s.deafened),
        )
    });
    if moved {
        level.volume = pos / 100.0;
    }
    ui.allocate_exact_size(vec2(1.0, slider.bottom() - top + 6.0), Sense::hover());
    super::quick::switch_row(
        ui,
        "live-mute",
        texts::live_sound_off(),
        &mut level.muted,
        left,
        width,
    );
    if sound.all_muted {
        let note = Block::wrapped(
            ui,
            texts::live_sound_all_muted(),
            text::META,
            c.muted,
            width,
        );
        let (row, response) =
            ui.allocate_exact_size(vec2(width + 6.0, note.height() + 6.0), Sense::hover());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, true, texts::live_sound_all_muted())
        });
        note.paint(ui.painter(), pos2(left, row.top()));
    }
    ui.add_space(2.0);
    if level != sound.level {
        sound.set(ui.ctx(), call, level);
    }
}

/// The width of the strip's slider.
pub const STRIP_SLIDER: f32 = 112.0;

/// The full screen's mute, `mute_width` wide, and with `slider` the volume
/// from `left` on: of `owner`'s Live over that picture, of all Lives over the
/// whole stage.
pub fn strip(
    ui: &mut Ui,
    call: &Call,
    owner: Option<Uuid>,
    (left, center_y): (f32, f32),
    mute_width: f32,
    slider: bool,
) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let prefs = prefs::get(&ctx);
    let one = owner.map(|owner| Sound::of(&ctx, owner));
    let (off, label, title) = match one {
        Some(sound) => (sound.off(), texts::live_sound_off(), sound.title()),
        None if prefs.source_audio_muted => (
            true,
            texts::tile_mute_live_sound(),
            texts::tile_unmute_live_sound(),
        ),
        None => (
            false,
            texts::tile_mute_live_sound(),
            texts::tile_mute_live_sound(),
        ),
    };
    let mute = Rect::from_min_size(pos2(left, center_y - 18.0), vec2(mute_width, 36.0));
    let pressed = common::click(ui, mute, Id::unique("watch-strip-stream-mute"));
    pressed.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, off, label));
    let pressed = pressed.on_hover_text(title);
    let fill = if off {
        c.danger_bg.gamma_multiply(0.45)
    } else if pressed.hovered() {
        Color32::from_white_alpha(36)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(mute, corner(theme.radius.sm), fill);
    icons::paint_centered(ui.painter(), speaker(off), mute, icons::MD, Color32::WHITE);
    common::focus_visible(ui, &pressed, mute, theme.radius.sm);
    if pressed.clicked() {
        match one {
            Some(sound) => sound.toggle(&ctx, call),
            None => prefs::update(&ctx, |p| p.source_audio_muted = !off),
        }
    }
    if !slider {
        return;
    }

    let slider = Rect::from_min_size(
        pos2(mute.right() + 4.0, center_y - 10.0),
        vec2(STRIP_SLIDER, 20.0),
    );
    let (name, mut pos, max) = match one {
        Some(sound) => (
            texts::live_sound_volume_one(),
            sound.level.volume * 100.0,
            MAX * 100.0,
        ),
        None => (
            texts::tile_live_sound_volume(),
            super::volume::position(prefs.source_audio_volume),
            200.0,
        ),
    };
    let moved = controls::place(ui, UiBuilder::new().max_rect(slider), |ui| {
        controls::slider_named(
            ui,
            ("watch-strip-stream-volume", owner),
            name,
            &mut pos,
            (0.0, max, 1.0),
            off || call.with_state(|s| s.deafened),
        )
    });
    if moved {
        match one {
            Some(sound) => {
                let volume = pos / 100.0;
                sound.set(
                    &ctx,
                    call,
                    LiveLevel {
                        volume,
                        ..sound.level
                    },
                );
            }
            None => prefs::update(&ctx, |p| {
                p.source_audio_volume = super::volume::volume(pos);
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_lives_are_sanitized() {
        let [jonas, mira, tom] = [1, 2, 3].map(Uuid::from_u128);
        let saved = json!({
            jonas.to_string(): { "volume": 9.0, "muted": "yes" },
            mira.to_string(): { "muted": true },
            tom.to_string(): { "volume": 1.0, "muted": false },
            "nobody": { "volume": 0.5 },
        });
        let level = |volume, muted| LiveLevel { volume, muted };
        assert_eq!(
            levels::parse::<LiveLevel>(&saved),
            HashMap::from([(jonas, level(2.0, false)), (mira, level(1.0, true))])
        );
    }
}
