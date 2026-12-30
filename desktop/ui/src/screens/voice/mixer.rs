//! The mixer: every volume of a call in one list, each with how loud it is
//! there now. The headset's angle in the call bar opens it; the person
//! menu and the profile show their person's row ([`person`]).

use std::collections::HashMap;

use egui::{Id, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_call::{Call, CallState, LiveLevel, logic};
use gelabber_i18n::{voice as texts, voice_settings as settings_texts};
use uuid::Uuid;

use super::live_sound::Sound;
use super::{levels, look, quick, session, volume};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::controls::{self, Fader};
use crate::screens::settings::prefs;
use crate::screens::shell::common::{self, line, paint_mid};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, motion as times, space};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{float, motion, popover};

const ROW: f32 = 40.0;
const AVATAR: f32 = 24.0;
const NAME: f32 = 92.0;
const PERCENT: f32 = 44.0;
const BUTTON: f32 = 32.0;
const GAP: f32 = space::S2;
/// The panel beside a page, and from which window on: below, it takes the
/// window's width.
const WIDTH: f32 = 360.0;
const WIDE_FROM: f32 = 720.0;

/// What a slider sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Source {
    /// Everything there is to hear.
    All,
    Live(Uuid),
    Voice(Uuid),
}

/// A measured level as a meter shows it, 0 to 1.
pub fn metered(level: Option<f32>) -> f32 {
    let percent = f64::from(level.unwrap_or(0.0)) * logic::NATIVE_METER_SCALE;
    (percent / 100.0).clamp(0.0, 1.0) as f32
}

/// `level` on its way from the last one measured, and the next look at it.
pub fn follow(ctx: &egui::Context, id: Id, level: f32) -> f32 {
    ctx.request_repaint_after(logic::SPEAKING_POLL);
    // Hundredths: the noise of a quiet room draws nothing anew.
    let level = (level * 100.0).round() / 100.0;
    ctx.animate_value_with_time(id, level, times::time(ctx, times::VOICE))
}

/// How loud everyone is now.
struct Loud {
    voices: HashMap<Uuid, f32>,
    lives: HashMap<Uuid, f32>,
    me: Option<Uuid>,
}

impl Loud {
    fn of(call: &Call) -> Self {
        Self {
            voices: call.levels(),
            lives: call.live_sound_levels(),
            me: call.with_state(|s| s.participants.iter().find(|p| p.me).map(|p| p.user)),
        }
    }

    fn at(&self, source: Source) -> f32 {
        metered(match source {
            Source::Voice(user) => self.voices.get(&user).copied(),
            Source::Live(owner) => self.lives.get(&owner).copied(),
            Source::All => self
                .voices
                .iter()
                .filter(|(user, _)| Some(**user) != self.me)
                .chain(&self.lives)
                .map(|(_, level)| *level)
                .reduce(f32::max),
        })
    }
}

/// Where the slider of `source` stands (0 to 200, 100 % in the middle), its
/// percentage, and whether it is silenced for this person alone.
fn setting(ctx: &egui::Context, source: Source) -> (f64, f64, bool) {
    match source {
        Source::All => {
            let volume = prefs::get(ctx).output_volume;
            (volume::position(volume), volume, false)
        }
        Source::Live(owner) => {
            let level: LiveLevel = levels::level(ctx, owner);
            let off = Sound::of(ctx, owner).off();
            (level.volume * 100.0, level.volume, off)
        }
        Source::Voice(user) => {
            let level = volume::level(ctx, user);
            (volume::position(level.volume), level.volume, level.muted)
        }
    }
}

fn set_position(ctx: &egui::Context, call: &Call, source: Source, position: f64) {
    match source {
        Source::All => set_all(ctx, volume::volume(position)),
        Source::Live(owner) => {
            let level = LiveLevel {
                volume: position / 100.0,
                ..levels::level(ctx, owner)
            };
            levels::set(ctx, call, owner, level);
        }
        Source::Voice(user) => {
            let level = volume::Level {
                volume: volume::volume(position),
                ..volume::level(ctx, user)
            };
            levels::set(ctx, call, user, level);
        }
    }
}

/// "Alle" moves the voices and the Lives together: how much louder one is
/// than the other (Settings) stays, also over a stop at zero.
fn set_all(ctx: &egui::Context, volume: f64) {
    let id = Id::unique("gelabber-mixer-balance");
    let p = prefs::get(ctx);
    let balance = if p.output_volume > 0.0 {
        p.source_audio_volume / p.output_volume
    } else {
        ctx.data(|d| d.get_temp(id)).unwrap_or(1.0)
    };
    ctx.data_mut(|d| d.insert_temp(id, balance));
    prefs::update(ctx, |p| {
        p.output_volume = volume;
        p.source_audio_volume = (volume * balance).clamp(0.0, volume::MAX_PLAYBACK);
    });
}

fn toggle_mute(ctx: &egui::Context, call: &Call, source: Source) {
    match source {
        Source::All => {}
        Source::Live(owner) => Sound::of(ctx, owner).toggle(ctx, call),
        Source::Voice(user) => {
            let level = volume::level(ctx, user);
            let muted = !level.muted;
            levels::set(ctx, call, user, volume::Level { muted, ..level });
        }
    }
}

/// The slider of `source`, its percentage and its speaker, over `rect`;
/// `name` says whose they are.
fn fader(ui: &mut Ui, call: &Call, loud: &Loud, source: Source, name: &str, rect: Rect) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let (mut position, share, muted) = setting(&ctx, source);
    let gone = motion::toggled_in(&ctx, ("mixer-mute", source), muted, times::SMALL);
    let mid = rect.center().y;
    let speaker =
        Rect::from_center_size(pos2(rect.right() - BUTTON / 2.0, mid), Vec2::splat(BUTTON));
    let track = Rect::from_min_max(
        pos2(rect.left(), mid - 10.0),
        pos2(speaker.left() - GAP / 2.0 - PERCENT - GAP, mid + 10.0),
    );
    if gone >= 1.0 {
        let words = line(ui, texts::mixer_muted(), text::UI, c.muted, track.width());
        paint_mid(ui.painter(), &words, track.left(), mid);
    } else {
        let label = texts::mixer_volume(name);
        let shown = texts::percent(&((share * 100.0).round() as i64).to_string());
        let id = Id::unique(("gelabber-mixer-level", source));
        let level = follow(&ctx, id, loud.at(source)) * (1.0 - gone);
        position *= f64::from(1.0 - gone);
        let moved = controls::place(ui, UiBuilder::new().max_rect(track), |ui| {
            controls::fader(
                ui,
                ("mixer", source),
                (&label, &shown),
                &mut position,
                (0.0, 200.0, 1.0),
                muted,
                Fader { level, rest: 100.0 },
            )
        });
        if moved && !muted && gone <= 0.0 {
            set_position(&ctx, call, source, position);
        }
        let shown = Block::single(ui, &shown, text::META, c.muted);
        let x = speaker.left() - GAP / 2.0 - shown.width();
        let ink = c.muted.gamma_multiply(1.0 - gone);
        shown.paint_tinted(ui.painter(), pos2(x, mid - shown.height() / 2.0), Some(ink));
    }
    if source == Source::All {
        return;
    }
    let label = texts::mixer_mute(name);
    let id = Id::unique(("gelabber-mixer-mute", source));
    let response = common::click(ui, speaker, id);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, muted, &label));
    Tooltip::new(&label).on_hover_or_focus(&response, Side::Above);
    if response.hovered() {
        ui.painter()
            .rect_filled(speaker, corner(theme.radius.sm), c.hover);
    }
    let (icon, ink) = if muted {
        (Icon::SpeakerOff, c.danger)
    } else {
        (Icon::Speaker, c.muted)
    };
    icons::paint_centered(ui.painter(), icon, speaker, icons::MD, ink);
    common::focus_visible(ui, &response, speaker, theme.radius.sm);
    if response.clicked() {
        toggle_mute(&ctx, call, source);
    }
}

/// The row of one person, for their menu and their profile. `words` stand
/// before it.
pub fn person(ui: &mut Ui, call: &Call, user: Uuid, name: &str, words: Option<&str>) {
    let c = Theme::of(ui.ctx()).c;
    let size = vec2(ui.available_width(), ROW);
    let (mut rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if let Some(words) = words {
        let block = line(ui, words, text::UI, c.text, NAME);
        paint_mid(ui.painter(), &block, rect.left(), rect.center().y);
        rect.min.x += NAME + GAP;
    }
    fader(ui, call, &Loud::of(call), Source::Voice(user), name, rect);
}

/// Someone in the call.
struct InCall {
    id: Uuid,
    /// As the viewer sees them in the server (GEL-91).
    name: String,
    /// The account's name, for the initials.
    account: String,
    url: Option<String>,
    speaking: bool,
    me: bool,
}

fn people(app: &AppCtx, call: &CallState, server: Uuid, channel: Uuid) -> Vec<InCall> {
    app.client.with_state(|s| {
        let me = s.me().map(|m| m.id);
        let detail = s.detail(server);
        let mut out: Vec<InCall> = session::occupants(s, call, server, channel, true)
            .into_iter()
            .map(|(id, o)| {
                let member = detail.and_then(|d| d.members.iter().find(|m| m.user_id == id));
                let peer = s.conversation_person(channel, id);
                // Without a member list, as in a conversation's call.
                let account = match (&peer, member) {
                    (Some(p), _) => Some((p.shown_name(), p.avatar_url.as_deref())),
                    (None, Some(m)) => Some((m.name.as_str(), m.avatar_url.as_deref())),
                    (None, None) => s
                        .me()
                        .filter(|m| m.id == id && detail.is_none())
                        .map(|m| (m.name.as_str(), m.avatar_url.as_deref())),
                };
                let shown = account.map(|(name, url)| s.shown(Some(server), id, name, url));
                let someone = texts::people_someone();
                InCall {
                    id,
                    name: shown.map_or(someone, |p| p.name).to_owned(),
                    account: account.map_or(someone, |(name, _)| name).to_owned(),
                    url: shown.and_then(|p| p.avatar_url).map(str::to_owned),
                    speaking: session::speaking(call, id, o.muted, o.deafened),
                    me: Some(id) == me,
                }
            })
            .collect();
        out.sort_by_cached_key(|p| gelabber_client::store::collation_key(&p.name));
        out
    })
}

/// How wide the panel is in this window.
pub fn width(ctx: &egui::Context) -> f32 {
    let window = ctx.content_rect().width();
    if window < WIDE_FROM {
        window - 2.0 * space::S2
    } else {
        WIDTH
    }
}

/// The panel: the speaker, "Alle", the watched Lives, the others.
pub fn show(ui: &mut Ui, app: &mut AppCtx, state: &CallState) {
    let Some((server, channel)) = session::joined(state) else {
        return;
    };
    float::inset(ui, |ui| panel(ui, app, state, server, channel));
}

fn panel(ui: &mut Ui, app: &mut AppCtx, state: &CallState, server: Uuid, channel: Uuid) {
    let ctx = ui.ctx().clone();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.add_space(space::S1);
    if popover::opening(&ctx) {
        app.call.refresh_devices();
    }
    let mut output = prefs::get(&ctx).audio_output_id;
    if controls::select_named(
        ui,
        "mixer-speaker",
        Some(settings_texts::output_speaker()),
        &quick::device_options(&state.devices.outputs),
        &mut output,
    ) {
        prefs::update(&ctx, |p| p.audio_output_id.clone_from(&output));
        app.call
            .set_output(Some(output).filter(|id| !id.is_empty()));
    }
    ui.add_space(space::S1);
    let loud = Loud::of(app.call);
    let everyone = people(app, state, server, channel);
    source_row(ui, app, &loud, Source::All, texts::mixer_all(), None);
    let of = |user: Uuid| everyone.iter().find(|p| p.id == user);
    let lives = state
        .participants
        .iter()
        .filter(|p| !p.me && p.watching && p.live.is_some())
        .filter_map(|p| Some((Source::Live(p.user), of(p.user)?)));
    let voices = everyone
        .iter()
        .filter(|p| !p.me)
        .map(|p| (Source::Voice(p.id), p));
    let rows: Vec<(Source, &InCall)> = lives.chain(voices).collect();
    if !rows.is_empty() {
        float::rule(ui);
    }
    // Who comes while the panel is open opens their row; what is there as
    // it opens stands.
    let id = Id::unique("gelabber-mixer-rows");
    let known: Vec<Source> = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let opening = popover::opening(&ctx);
    for (source, person) in &rows {
        let fresh = !opening && !known.contains(source);
        let full = if fresh { 0.0 } else { ROW };
        let height = motion::list_shift(&ctx, ("mixer-row", source), full);
        let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        if height <= 0.0 {
            ctx.request_repaint();
            continue;
        }
        let name = match source {
            Source::Live(_) => texts::mixer_live(&person.name),
            _ => person.name.clone(),
        };
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(source)
                .max_rect(Rect::from_min_size(place.min, vec2(place.width(), ROW))),
        );
        child.set_clip_rect(place.expand(3.0).intersect(ui.clip_rect()));
        source_row(&mut child, app, &loud, *source, &name, Some(person));
    }
    ctx.data_mut(|d| d.insert_temp(id, rows.iter().map(|(s, _)| *s).collect::<Vec<_>>()));
}

/// A row of the panel: whose it is, then the slider.
fn source_row(
    ui: &mut Ui,
    app: &AppCtx,
    loud: &Loud,
    source: Source,
    name: &str,
    person: Option<&InCall>,
) {
    let c = Theme::of(ui.ctx()).c;
    let size = vec2(ui.available_width(), ROW);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mid = rect.center().y;
    let mut x = rect.left();
    if let Some(p) = person {
        let at = Rect::from_center_size(pos2(x + AVATAR / 2.0, mid), Vec2::splat(AVATAR));
        let speaking = p.speaking && matches!(source, Source::Voice(_));
        look::avatar(
            ui,
            app.images,
            at,
            Some(p.id),
            &p.account,
            p.url.as_deref(),
            text::TIME.size,
            c.elevated,
            None,
            speaking,
        );
        x += AVATAR + GAP;
    }
    let room = rect.left() + AVATAR + GAP + NAME - x;
    let muted = setting(ui.ctx(), source).2;
    let ink = if muted { c.muted } else { c.text };
    let words = line(ui, name, text::UI, ink, room);
    paint_mid(ui.painter(), &words, x, mid);
    let rest = rect.with_min_x(x + room + GAP);
    fader(ui, app.call, loud, source, name, rest);
}
