//! The player of voice messages and other audio attachments in the chat
//! (GEL-309; web components/VoiceMessage.tsx). What plays, and where, is
//! the call's ([`gelabber_call::Call::playback`]): it has the output device,
//! and the sound goes on while the row is scrolled out of the list.

use std::time::Duration;

use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui::{pos2, vec2};
use gelabber_call::{Call, Playback, PlaybackPhase};
use gelabber_client::{Attachment, Voice};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::attachments::{self, MediaAction, Upload};
use super::list_keys;
use crate::icons::{self, Icon};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, brightness, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};

/// What ← and → skip.
const STEP: u64 = 5_000;
/// How often the place is drawn while it plays.
const REDRAW: Duration = Duration::from_millis(100);
/// `.lr-voice-message`: padding 5 and the border around 32px buttons.
pub const VOICE_HEIGHT: f32 = 44.0;
const VOICE_WIDTH: f32 = 340.0;
const TIME: TextStyle = crate::text::META;
const TIME_WIDTH: f32 = 34.0;
/// Bars drawn, whatever the number of samples.
const BARS: usize = 50;
pub const WAVE_HEIGHT: f32 = 24.0;
/// A silent part is still a mark.
const LOWEST: f32 = 2.0;

/// An audio file has room for its bar from the start.
pub const FILE_WIDTH: f32 = 300.0;
/// What the place, the bar and the length add to the file's line.
pub const SEEK_HEIGHT: f32 = 26.0;

/// What the player's controls ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioAction {
    Play,
    Pause,
    /// To a place in milliseconds, and the length where the message says it.
    Seek(u64, Option<u64>),
}

pub fn run(call: &Call, id: Uuid, action: AudioAction) {
    let path = attachments::attachment_url(id);
    match action {
        AudioAction::Play => call.play_audio(id, &path),
        AudioAction::Pause => call.pause_audio(id),
        AudioAction::Seek(millis, length) => call.seek_audio(id, &path, millis, length),
    }
}

/// Whether the file has a player here; without one it is a download.
pub fn plays(call: &Call, att: &Attachment) -> bool {
    att.content_type.starts_with("audio/") && call.can_play(att.id, att.voice.is_some())
}

/// Bars for `levels` (0..=1) over `rect`, the part up to `played` (0..=1)
/// in the accent colour.
pub fn waveform(painter: &Painter, theme: &Theme, rect: Rect, levels: &[f32], played: f32) {
    let c = theme.c;
    let unit = rect.width() / (2 * BARS - 1) as f32;
    let bars = |painter: &Painter, color: Color32| {
        for bar in 0..BARS {
            let from = bar * levels.len() / BARS;
            let to = ((bar + 1) * levels.len()).div_ceil(BARS);
            let level = levels[from..to].iter().copied().fold(0.0, f32::max);
            let height = LOWEST + level.min(1.0) * (rect.height() - LOWEST);
            let at = pos2(rect.left() + (2 * bar) as f32 * unit, rect.center().y);
            let mark = Rect::from_min_size(at - vec2(0.0, height / 2.0), vec2(unit, height));
            painter.rect_filled(mark, 0.0, color);
        }
    };
    let split = rect.left() + rect.width() * played.clamp(0.0, 1.0);
    let part = |from, to| {
        let part = Rect::from_min_max(pos2(from, rect.top()), pos2(to, rect.bottom()));
        painter.with_clip_rect(part.intersect(painter.clip_rect()))
    };
    bars(&part(split, rect.right()), mix(c.panel, c.muted, 0.6));
    if played > 0.0 {
        bars(&part(rect.left(), split), c.text);
    }
}

/// How a file that plays, or waits where it was paused, looks now.
struct Standing {
    playing: bool,
    millis: u64,
}

impl Standing {
    fn of(ui: &Ui, playback: Option<Playback>) -> Self {
        let sounding = playback.is_some_and(|p| p.phase == PlaybackPhase::Playing);
        if sounding {
            ui.ctx().request_repaint_after(REDRAW);
        }
        Self {
            playing: playback.is_some_and(|p| p.phase != PlaybackPhase::Paused),
            millis: playback.map_or(0, |p| p.millis),
        }
    }

    fn pressed(&self) -> AudioAction {
        if self.playing {
            AudioAction::Pause
        } else {
            AudioAction::Play
        }
    }

    fn icon(&self) -> (Icon, &'static str) {
        if self.playing {
            (Icon::Pause, texts::audio_pause())
        } else {
            (Icon::Play, texts::audio_play())
        }
    }
}

pub(super) fn named_button(response: &Response, enabled: bool, label: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if enabled && response.hovered() {
        response.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    Tooltip::new(label).on_hover(response, Side::Above);
}

/// The place in the file as a slider over `rect`: a click or a drag goes
/// there, ← and → skip 5 seconds. The place asked for, if any.
pub(super) fn seek(
    ui: &Ui,
    rect: Rect,
    id: egui::Id,
    millis: u64,
    length: u64,
) -> (Response, Option<u64>) {
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let shown = (millis as f64 / 1000.0).round();
    response.widget_info(|| egui::WidgetInfo::slider(true, shown, texts::audio_position()));
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value((length as f64 / 1000.0).round());
        node.set_value(texts::audio_clock(millis / 1000));
    });
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut to = None;
    if let Some(at) = response.interact_pointer_pos()
        && (response.clicked() || response.dragged_by(egui::PointerButton::Primary))
    {
        let share = ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        to = Some((f64::from(share) * length as f64) as u64);
    }
    if response.has_focus() {
        list_keys::takes_sideways(ui.ctx(), id);
        let sideways = egui::EventFilter {
            horizontal_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, sideways));
        if response.gained_focus() {
            // egui and the list read it from the next pass on.
            ui.ctx().request_repaint();
        }
        let (back, on, start, end) = ui.input(|i| {
            let presses = |key| i.num_presses(key) as u64;
            (
                presses(egui::Key::ArrowLeft),
                presses(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::Home),
                i.key_pressed(egui::Key::End),
            )
        });
        if back != on {
            to = Some((millis + on * STEP).saturating_sub(back * STEP).min(length));
        }
        if start {
            to = Some(0);
        }
        if end {
            to = Some(length);
        }
    }
    (response, to.filter(|to| *to != millis))
}

/// A voice message: play, waveform, length and the download. The file's
/// name is not shown.
pub(super) struct VoiceRow {
    att: Attachment,
    length: u64,
    name: String,
    levels: Vec<f32>,
    playback: Option<Playback>,
    upload: Option<Upload>,
    started: bool,
    width: f32,
}

impl VoiceRow {
    pub fn layout(
        ui: &Ui,
        call: &Call,
        att: &Attachment,
        voice: &Voice,
        upload: Option<Upload>,
        width: f32,
    ) -> Self {
        Self {
            att: att.clone(),
            length: voice.duration_ms.into(),
            name: voice.name(),
            levels: voice
                .waveform()
                .iter()
                .map(|level| f32::from(*level) / 255.0)
                .collect(),
            playback: call.playback(att.id),
            upload,
            started: attachments::download_started(ui.ctx(), att.id),
            width: width.min(VOICE_WIDTH),
        }
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn paint(&self, ui: &mut Ui, at: Pos2, id: egui::Id) -> Option<MediaAction> {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let mut action = None;
        let audio = |action| MediaAction::Audio(self.att.id, action);
        // My message on its way: there is nothing to play yet.
        let sent = !self.att.id.is_nil();
        let standing = Standing::of(ui, self.playback);
        let rect = Rect::from_min_size(at, vec2(self.width, VOICE_HEIGHT));
        let group = ui.interact(rect, id, Sense::hover());
        crate::widgets::announce(&group, egui::Role::Group, &self.name);
        ui.painter().rect(
            rect,
            corner(theme.radius.sm),
            c.panel,
            crate::widgets::line(ui.ctx(), c.border),
            StrokeKind::Inside,
        );
        let mid = rect.center().y;
        let button = Rect::from_min_size(pos2(rect.left() + 7.0, mid - 16.0), Vec2::splat(32.0));
        if self.play_button(ui, button, id.with("play"), &standing, sent) {
            action = Some(audio(standing.pressed()));
        }
        let mut right = rect.right() - 9.0;
        if let Some(upload) = &self.upload {
            let place = pos2(right - upload.room(), mid - upload.height() / 2.0);
            upload.paint(ui, place, rect);
            right = place.x - 10.0;
        }
        if sent {
            // Before the slider in the order of the keys: it keeps the arrow
            // keys that move between a message's controls.
            let download = Rect::from_min_size(pos2(right - 32.0, mid - 16.0), Vec2::splat(32.0));
            if self.download_button(ui, download, id.with("download")) {
                action = Some(MediaAction::download(&self.att));
            }
            right = download.left() - 10.0;
        }
        let time = if self
            .playback
            .is_some_and(|p| standing.playing || p.millis > 0)
        {
            texts::audio_clock(standing.millis / 1000)
        } else {
            texts::audio_length(self.length)
        };
        let time = Block::single(ui, &time, TIME, c.muted);
        time.paint(
            ui.painter(),
            pos2(right - time.width(), mid - time.height() / 2.0),
        );
        right -= time.width().max(TIME_WIDTH) + 10.0;
        let track = Rect::from_min_max(
            pos2(button.right() + 10.0, mid - 16.0),
            pos2(right, mid + 16.0),
        );
        if track.is_positive() {
            let wave = Rect::from_center_size(track.center(), vec2(track.width(), WAVE_HEIGHT));
            let played = standing.millis as f32 / self.length.max(1) as f32;
            waveform(ui.painter(), &theme, wave, &self.levels, played);
            if sent {
                let slider = id.with("position");
                let (response, to) = seek(ui, track, slider, standing.millis, self.length);
                if let Some(to) = to {
                    action = Some(audio(AudioAction::Seek(to, Some(self.length))));
                }
                if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                    crate::widgets::focus_ring(ui.painter(), track, 5.0, &theme);
                }
            }
        }
        attachments::file_menu(ui, rect, &self.att).or(action)
    }

    fn play_button(
        &self,
        ui: &Ui,
        rect: Rect,
        id: egui::Id,
        standing: &Standing,
        enabled: bool,
    ) -> bool {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, id, sense);
        let (icon, label) = standing.icon();
        named_button(&response, enabled, label);
        let fade = if enabled { 1.0 } else { 0.55 };
        let fill = if enabled && response.hovered() {
            theme.accent_fill().map(|c| brightness(c, 1.08))
        } else {
            theme.accent_fill()
        };
        fill.map(|c| c.gamma_multiply(fade)).paint(
            ui.painter(),
            Rect::from_center_size(rect.center(), egui::Vec2::splat(32.0)),
            corner(theme.radius.full),
            Stroke::NONE,
        );
        let ink = c.accent_ink.gamma_multiply(fade);
        icons::paint_centered(ui.painter(), icon, rect, 18.0, ink);
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(ui.painter(), rect, 16.0, &theme);
        }
        response.clicked()
    }

    fn download_button(&self, ui: &Ui, rect: Rect, id: egui::Id) -> bool {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let response = ui.interact(rect, id, Sense::click());
        let (icon, label) = if self.started {
            (Icon::Check, texts::attachment_download_started())
        } else {
            (Icon::Download, texts::attachment_download())
        };
        named_button(&response, true, label);
        if response.hovered() {
            ui.painter().circle_filled(rect.center(), 16.0, c.hover);
        }
        let color = if response.hovered() { c.text } else { c.muted };
        icons::paint_centered(ui.painter(), icon, rect, 16.0, color);
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(ui.painter(), rect, 16.0, &theme);
        }
        response.clicked() && attachments::start_download(ui.ctx(), self.att.id)
    }
}

/// The player in the row of another audio file: a button in the paperclip's
/// place and, once it was begun, its place and length under the name.
pub struct FilePlayer {
    id: Uuid,
    playback: Option<Playback>,
}

impl FilePlayer {
    /// None where the file does not play, or is still on its way.
    pub fn of(call: &Call, att: &Attachment) -> Option<Self> {
        (!att.id.is_nil() && plays(call, att)).then(|| Self {
            id: att.id,
            playback: call.playback(att.id),
        })
    }

    /// What it adds under the file's line.
    pub fn extra_height(&self) -> f32 {
        if self.playback.is_some() {
            SEEK_HEIGHT
        } else {
            0.0
        }
    }

    /// The button in `button`, the place in the last [`SEEK_HEIGHT`] of
    /// `row`.
    pub fn paint(&self, ui: &Ui, row: Rect, button: Rect, id: egui::Id) -> Option<MediaAction> {
        let mut action = None;
        let standing = Standing::of(ui, self.playback);
        if plain_button(ui, button, id.with("play"), &standing, standing.icon().1) {
            action = Some(standing.pressed());
        }
        if let Some(playback) = self.playback {
            let line = Rect::from_min_max(
                pos2(row.left() + 12.0, row.bottom() - SEEK_HEIGHT),
                pos2(row.right() - 12.0, row.bottom() - 6.0),
            );
            if let Some(to) = paint_place(ui, line, id, standing.millis, playback.length) {
                action = Some(AudioAction::Seek(to, playback.length));
            }
        }
        action.map(|action| MediaAction::Audio(self.id, action))
    }
}

/// Play or pause without a disc around it.
fn plain_button(ui: &Ui, rect: Rect, id: egui::Id, standing: &Standing, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let response = ui.interact(rect, id, Sense::click());
    named_button(&response, true, label);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), mix(c.hover, c.text, 0.06));
    }
    icons::paint_centered(ui.painter(), standing.icon().0, rect, icons::MD, c.text);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, 5.0, &theme);
    }
    response.clicked()
}

/// One of the microphone test's recordings (GEL-170), called `name`: the
/// button, then its place and `length`, in one line over `rect`.
pub fn mic_clip(ui: &Ui, call: &Call, rect: Rect, id: Uuid, name: &str, length: u64) {
    let key = egui::Id::unique(("gelabber-mic-clip", name));
    let standing = Standing::of(ui, call.playback(id));
    let button = Rect::from_min_size(rect.min, Vec2::splat(rect.height()));
    let label = format!("{}: {name}", standing.icon().1);
    if plain_button(ui, button, key.with("play"), &standing, &label) {
        if standing.playing {
            call.pause_audio(id);
        } else {
            call.play_mic_clip(id);
        }
    }
    let line = rect.with_min_x(button.right() + 8.0);
    if let Some(to) = paint_place(ui, line, key, standing.millis, Some(length)) {
        call.seek_mic_clip(id, to);
    }
    ui.ctx()
        .accesskit_node_builder(key.with("position"), |node| node.set_description(name));
}

/// "0:12", the bar and "3:40". Until the length is known there is no bar.
fn paint_place(ui: &Ui, line: Rect, id: egui::Id, millis: u64, length: Option<u64>) -> Option<u64> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mid = line.center().y;
    let place = Block::single(ui, &texts::audio_clock(millis / 1000), TIME, c.muted);
    place.paint(ui.painter(), pos2(line.left(), mid - place.height() / 2.0));
    let length = length?;
    let end = Block::single(ui, &texts::audio_length(length), TIME, c.muted);
    end.paint(
        ui.painter(),
        pos2(line.right() - end.width(), mid - end.height() / 2.0),
    );
    // As wide as the length all the way, so the bar stays where it is.
    let side = end.width().max(TIME_WIDTH) + 10.0;
    let track = Rect::from_min_max(
        pos2(line.left() + side, line.top()),
        pos2(line.right() - side, line.bottom()),
    );
    if !track.is_positive() {
        return None;
    }
    let (response, to) = seek(ui, track, id.with("position"), millis, length);
    let bar = Rect::from_center_size(track.center(), vec2(track.width(), 4.0));
    let x = track.left() + track.width() * (millis as f32 / length.max(1) as f32).min(1.0);
    let painter = ui.painter();
    painter.rect_filled(bar, corner(2.0), mix(c.panel, c.text, 0.18));
    let played = Rect::from_min_max(bar.min, pos2(x, bar.bottom()));
    painter.rect_filled(played, corner(2.0), c.text);
    painter.circle_filled(pos2(x, mid), 5.0, c.text);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let thumb = Rect::from_center_size(pos2(x, mid), Vec2::splat(10.0));
        crate::widgets::focus_ring(painter, thumb, 5.0, &theme);
    }
    to
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A call without voice messages, for rows drawn on their own.
    pub fn no_call() -> &'static Call {
        static CALL: std::sync::OnceLock<Call> = std::sync::OnceLock::new();
        CALL.get_or_init(|| {
            Call::new(gelabber_client::Client::new("http://127.0.0.1:9").expect("client"))
        })
    }
}
