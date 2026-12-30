//! "Signaltöne": the sounds of a call and how loud they are, on a page under
//! Benachrichtigungen (GEL-911). The sound of a message is chosen there,
//! with the kinds of message.

use std::time::Duration;

use egui::{Rect, Role, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use gelabber_call::SoundGroup;
use gelabber_i18n::{settings as texts, voice_settings as voice_texts};

use super::controls::{self, Slide};
use super::prefs;
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::theme::space;
use crate::widgets::{IconButton, Switch};

#[derive(Clone, Default)]
pub struct State {
    playing: Option<Playing>,
}

/// The sounds of a group, one after another.
#[derive(Clone, Copy)]
struct Playing {
    group: SoundGroup,
    /// How many were heard, and when the last one began.
    heard: usize,
    since: f64,
}

/// From one sound's start to the next one's.
const APART: f64 = 0.7;

pub fn area(ui: &mut Ui, app: &AppCtx, s: &mut State) {
    let ctx = ui.ctx().clone();
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    s.play_on(&ctx, app);
    let name = texts::media_output_call_sounds();
    controls::switch_row(ui, "call-sounds", name, &mut p.call_sounds, false);
    let off = !p.call_sounds;
    let shown = texts::percent((p.call_sound_volume * 100.0).round() as i64);
    let slide = Slide {
        shown: &shown,
        range: (0.0, 1.0, 0.05),
        mark: None,
        disabled: off,
    };
    let name = texts::media_output_call_sound_volume();
    let volume = &mut p.call_sound_volume;
    controls::slider_row(ui, "call-sound-volume", name, volume, &slide);
    let silent = p.call_sound_volume == 0.0 || p.output_volume == 0.0;
    for group in SoundGroup::ALL {
        let mut on = p.call_sound_groups.hears(group);
        if group_row(ui, group, &mut on, off, silent) {
            s.playing = Some(Playing {
                group,
                heard: 0,
                since: f64::NEG_INFINITY,
            });
            s.play_on(&ctx, app);
        }
        p.call_sound_groups.set(group, on);
    }
    if p != before {
        prefs::update(&ctx, |x| *x = p);
    }
}

impl State {
    /// The next sound of the group, once it is its turn.
    fn play_on(&mut self, ctx: &egui::Context, app: &AppCtx) {
        let Some(playing) = &mut self.playing else {
            return;
        };
        let Some(next) = playing.group.sounds().nth(playing.heard) else {
            self.playing = None;
            return;
        };
        let now = ctx.input(|i| i.time);
        if now - playing.since >= APART {
            app.call.preview_sound(next);
            playing.heard += 1;
            playing.since = now;
        }
        let left = (playing.since + APART - now).max(0.0);
        ctx.request_repaint_after(Duration::from_secs_f64(left));
    }
}

/// A group of sounds: its switch, and before it the small button that plays
/// them whatever the switches say. True when that was pressed.
fn group_row(ui: &mut Ui, group: SoundGroup, on: &mut bool, off: bool, silent: bool) -> bool {
    const PLAY: f32 = crate::theme::control::XS;
    let label = group_label(group);
    let size = vec2(PLAY + space::S3 + 38.0, PLAY);
    controls::setting_row(ui, label, size, |ui| {
        let at = ui.max_rect();
        let name = voice_texts::call_sounds_play(label);
        let button = Rect::from_min_size(at.min, vec2(PLAY, PLAY));
        let play = IconButton::new(Icon::Play, &name)
            .icon_size(icons::SM)
            .disabled(silent)
            .at(button);
        let builder = UiBuilder::new()
            .max_rect(button)
            .id_salt(("play", group.key()));
        let pressed = controls::place(ui, builder, |ui| ui.add(play)).clicked();
        let switch = Rect::from_min_size(
            pos2(at.right() - 38.0, at.center().y - 11.0),
            vec2(38.0, 22.0),
        );
        let builder = UiBuilder::new().max_rect(switch).id_salt(group.key());
        let switch = controls::place(ui, builder, |ui| ui.add(Switch::new(on).disabled(off)));
        switch.widget_info(|| WidgetInfo::selected(Role::Switch, !off, *on, label));
        pressed
    })
}

fn group_label(group: SoundGroup) -> &'static str {
    match group {
        SoundGroup::Presence => voice_texts::call_sounds_presence(),
        SoundGroup::Controls => voice_texts::call_sounds_controls(),
        SoundGroup::OtherMute => voice_texts::call_sounds_other_mute(),
        SoundGroup::Live => voice_texts::call_sounds_live(),
        SoundGroup::Viewers => voice_texts::call_sounds_viewers(),
        SoundGroup::Ptt => voice_texts::call_sounds_ptt(),
    }
}
