//! The sound of one watched Live (GEL-215, web voice/LiveSound.tsx): its
//! volume and mute for this client only, on top of "Live-Ton", which stays
//! the level and the mute of all Lives. The speaker on the picture with its
//! slider, and the full screen's.

use std::collections::HashMap;

use egui::{Color32, Id, Rect, Ui, UiBuilder, pos2, vec2};
use gelabber_call::{Call, LiveLevel};
use gelabber_i18n::voice as texts;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::levels::{self, Kept};
use crate::icons::{self, Icon};
use crate::screens::settings::{controls, prefs};
use crate::screens::shell::common;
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

fn volume_id(owner: Option<Uuid>) -> (&'static str, Option<Uuid>) {
    ("live-sound-volume", owner)
}

/// Whether the keyboard is on the slider beside that Live's speaker.
pub fn focused(ctx: &egui::Context, owner: Uuid) -> bool {
    controls::slider_focused(ctx, volume_id(Some(owner)))
}

/// The width of the slider beside a speaker.
pub const STRIP_SLIDER: f32 = 112.0;

/// The slider of `owner`'s Live, which unfolds to the left of its speaker
/// at `button` while that is `near` the pointer or the focus, or the slider
/// is; `opacity` is the buttons' own. Returns where the two start.
pub fn beside(
    ui: &mut Ui,
    call: &Call,
    owner: Uuid,
    button: Rect,
    near: bool,
    opacity: f32,
) -> f32 {
    let ctx = ui.ctx().clone();
    let id = Id::unique(("live-sound-slider", owner));
    let pad = crate::theme::space::S2;
    let full = STRIP_SLIDER + 2.0 * pad;
    let whole = button.with_min_x(button.left() - full);
    let was = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let held = was && ui.input(|i| i.pointer.primary_down());
    let kept = near || held || focused(&ctx, owner);
    let open = opacity > 0.0 && (kept || (was && ui.rect_contains_pointer(whole)));
    let shown = crate::widgets::motion::toggled(&ctx, id, open);
    if shown > 0.0 {
        let place = button.with_min_x(button.left() - full * shown);
        let ground = place.with_max_x(button.left());
        let radius = corner(Theme::of(&ctx).radius.sm);
        let fill = super::look::pill(0.82).gamma_multiply(opacity);
        ui.painter().rect_filled(ground, radius, fill);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(whole));
        inner.set_clip_rect(ground.intersect(ui.clip_rect()));
        inner.multiply_opacity(shown * opacity);
        let at = Rect::from_center_size(ground.center(), vec2(STRIP_SLIDER, 20.0));
        slider(&mut inner, call, Some(owner), at);
    }
    ctx.data_mut(|d| d.insert_temp(id, open));
    button.left() - full * shown
}

/// The full screen's mute, `mute_width` wide, and with `has_slider` the volume
/// from `left` on: of `owner`'s Live over that picture, of all Lives over the
/// whole stage.
pub fn strip(
    ui: &mut Ui,
    call: &Call,
    owner: Option<Uuid>,
    (left, center_y): (f32, f32),
    mute_width: f32,
    has_slider: bool,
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
    if has_slider {
        let at = pos2(mute.right() + 4.0, center_y - 10.0);
        slider(
            ui,
            call,
            owner,
            Rect::from_min_size(at, vec2(STRIP_SLIDER, 20.0)),
        );
    }
}

/// The volume of `owner`'s Live, or of all Lives, over `rect`.
fn slider(ui: &mut Ui, call: &Call, owner: Option<Uuid>, rect: Rect) {
    let ctx = ui.ctx().clone();
    let prefs = prefs::get(&ctx);
    let one = owner.map(|owner| Sound::of(&ctx, owner));
    let off = one.map_or(prefs.source_audio_muted, Sound::off);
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
    let salt = volume_id(owner);
    let moved = controls::place(ui, UiBuilder::new().max_rect(rect), |ui| {
        controls::slider_named(
            ui,
            salt,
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
