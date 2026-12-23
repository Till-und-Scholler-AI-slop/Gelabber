//! The player of a video attachment in the chat (GEL-271; web
//! Attachments.tsx `AttachmentMedia`, chat.css `.lr-attachment-media`): a
//! black 16:9 box at most 420 wide and 240 high, sized before anything
//! arrives, and under it the file's name as its download, its size and
//! "Öffnen". Until it is played the box shows the video's first picture
//! and a play button; then its pictures, contained, over a bar of
//! controls. What plays is the call's ([`Call::video`]), as for audio
//! files: a row pauses its video once it is no longer drawn, and full
//! screen shows the video over the window as the picture viewer does.
//! Volume, mute and speed hold for every video and stay on this device.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_call::{Call, Frame, Poster, Unplayable, VIDEO_SPEEDS, VideoPhase, VideoPlayback};
use gelabber_client::Attachment;
use gelabber_i18n::chat as texts;
use parking_lot::Mutex;
use uuid::Uuid;

use super::attachments::{self, MediaAction};
use super::{list_keys, player};
use crate::icons::{self, Icon};
use crate::screens::settings::prefs;
use crate::screens::voice::video::{self as pictures, Fit};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::popover::{self, Popover};

/// `.lr-attachment-media`: at most 420 wide, its video at most 240 high.
const MOST_WIDTH: f32 = 420.0;
const MOST_HEIGHT: f32 = 240.0;
/// The figure's gap over its caption, a line of 12px text.
const CAPTION_GAP: f32 = 4.0;
const CAPTION: TextStyle = TextStyle::new(12.0, 400.0, 1.5);
const CAPTION_NAME: TextStyle = CAPTION.weight(600.0);
const TIME: TextStyle = TextStyle::new(12.0, 500.0, 1.5);
/// The bar of controls over the bottom of the picture.
const BAR: f32 = 40.0;
const BUTTON: f32 = 30.0;
/// The volume slider, left out of a bar narrower than [`ROOM_FOR_VOLUME`].
const VOLUME_WIDTH: f32 = 64.0;
const ROOM_FOR_VOLUME: f32 = 340.0;
/// What ← and → skip.
const STEP: u64 = 5_000;
/// How often a playing video is drawn: its pictures come at up to 30 a
/// second; a paused one is drawn when something changes.
const REDRAW: Duration = Duration::from_millis(33);
/// The play button in the middle of a video not begun.
const BIG_BUTTON: f32 = 56.0;

/// The box of a video, with its caption as large as `room`.
fn large_box(room: Vec2) -> Vec2 {
    let high = (room.y - CAPTION_GAP - CAPTION.line_px()).max(0.0);
    let w = room.x.min(high * 16.0 / 9.0);
    vec2(w, w * 9.0 / 16.0).round()
}

/// The box of a video `width` wide at most: 16:9 as a player before it
/// knows the video, so the list never jumps.
fn box_size(width: f32) -> Vec2 {
    let w = width.min(MOST_WIDTH);
    vec2(w, (w * 9.0 / 16.0).min(MOST_HEIGHT).round())
}

/// Volume, mute and speed of every video, as this device keeps them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    volume: f32,
    muted: bool,
    speed: f32,
}

/// The full screen view of a video.
#[derive(Clone)]
struct Full {
    id: Uuid,
    name: String,
}

/// What the players remember between passes.
#[derive(Default)]
struct Shown {
    /// The pass each video was last drawn in.
    drawn: HashMap<Uuid, u64>,
    /// Videos their first picture showed not to play here.
    unplayable: HashMap<Uuid, Unplayable>,
    full: Option<Full>,
    /// The settings set on the call, none before the first.
    applied: Option<Settings>,
    /// This pass's settings, read once.
    read: Option<(u64, Settings)>,
}

fn shown(ctx: &egui::Context) -> Arc<Mutex<Shown>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(egui::Id::unique("gelabber-video-players"), || {
            Arc::new(Mutex::new(Shown::default()))
        })
        .clone()
    })
}

/// This device's settings for videos, once per pass.
fn settings(ctx: &egui::Context) -> Settings {
    let pass = ctx.cumulative_pass_nr();
    let state = shown(ctx);
    if let Some((at, read)) = state.lock().read
        && at == pass
    {
        return read;
    }
    let p = prefs::get(ctx);
    let read = Settings {
        volume: p.video_volume as f32,
        muted: p.video_muted,
        speed: p.video_speed as f32,
    };
    state.lock().read = Some((pass, read));
    read
}

/// Sets this device's settings on the call where they are not set yet:
/// at the start, and after each change.
fn apply(ctx: &egui::Context, call: &Call) {
    let now = settings(ctx);
    let before = shown(ctx).lock().applied.replace(now);
    if before.map(|b| (b.volume, b.muted)) != Some((now.volume, now.muted)) {
        call.set_video_volume(now.volume, now.muted);
    }
    if before.map(|b| b.speed) != Some(now.speed) {
        call.set_video_speed(now.speed);
    }
}

/// Changes this device's settings, and the call's.
fn change(ctx: &egui::Context, call: &Call, edit: impl FnOnce(&mut prefs::Prefs)) {
    prefs::update(ctx, edit);
    shown(ctx).lock().read = None;
    apply(ctx, call);
    ctx.request_repaint();
}

/// Why the video `id` does not play here, once that is known: from its
/// first picture, or from playing it.
pub(super) fn unplayable(ctx: &egui::Context, call: &Call, id: Uuid) -> Option<Unplayable> {
    match call.video(id).phase {
        VideoPhase::Unplayable(why) => Some(why),
        _ => shown(ctx).lock().unplayable.get(&id).copied(),
    }
}

/// Whether `att` plays in its row: a sent video, in a build that plays
/// videos, not known to be unplayable. Otherwise its row is a download
/// with "Öffnen".
pub(super) fn plays(ctx: &egui::Context, call: &Call, att: &Attachment) -> bool {
    !att.id.is_nil()
        && attachments::is_video(att)
        && call.has_videos()
        && unplayable(ctx, call, att.id).is_none()
}

/// Whether a video is shown over the window: it owns the keys.
pub(super) fn full_screen_open(ctx: &egui::Context) -> bool {
    shown(ctx).lock().full.is_some()
}

/// Closes the full screen view: its page was left.
pub(super) fn leave_full_screen(ctx: &egui::Context) {
    shown(ctx).lock().full = None;
}

/// After the pages of a pass: the full screen view, then a video that
/// plays but was not drawn in this pass pauses, which stops its decoding;
/// its place and picture stay.
pub(super) fn after_pages(ctx: &egui::Context, call: &Call) {
    show_full_screen(ctx, call);
    let pass = ctx.cumulative_pass_nr();
    let gone: Vec<Uuid> = {
        let state = shown(ctx);
        let mut state = state.lock();
        let gone = state
            .drawn
            .iter()
            .filter(|(_, at)| **at != pass)
            .map(|(id, _)| *id)
            .collect();
        state.drawn.retain(|_, at| *at == pass);
        gone
    };
    for id in gone {
        if matches!(
            call.video(id).phase,
            VideoPhase::Starting | VideoPhase::Playing | VideoPhase::Downloading(_)
        ) {
            call.pause_video(id);
        }
    }
}

/// A video as its controls see it in this pass.
struct Video<'a> {
    call: &'a Call,
    id: Uuid,
    name: &'a str,
    now: VideoPlayback,
    settings: Settings,
}

impl Video<'_> {
    /// Its picture and bar show: it was begun and did not end.
    fn begun(&self) -> bool {
        matches!(
            self.now.phase,
            VideoPhase::Starting | VideoPhase::Playing | VideoPhase::Paused
        )
    }

    fn running(&self) -> bool {
        matches!(
            self.now.phase,
            VideoPhase::Starting | VideoPhase::Playing | VideoPhase::Downloading(_)
        )
    }

    fn toggle(&self) {
        if self.running() {
            self.call.pause_video(self.id);
        } else {
            self.call.play_video(self.id, self.name);
        }
    }

    fn seek(&self, millis: u64) {
        self.call.seek_video(self.id, self.name, millis);
    }

    fn length(&self) -> u64 {
        self.now.length.unwrap_or(0)
    }

    /// The picture now, else its first picture (asked for only on screen),
    /// and which of the two it is.
    fn picture(&self, ui: &Ui, rect: Rect) -> Option<(Arc<Frame>, Shows)> {
        if let Some(picture) = self.now.picture.clone().filter(|_| self.begun()) {
            return Some((picture, Shows::Now));
        }
        if !ui.is_rect_visible(rect) {
            return None;
        }
        Some((poster(ui, self.call, self.id)?, Shows::Poster))
    }
}

/// The first picture of the video `id`; one that shows it not to play here is
/// remembered.
fn poster(ui: &Ui, call: &Call, id: Uuid) -> Option<Arc<Frame>> {
    match call.video_poster(id) {
        Poster::Picture { picture, .. } => Some(picture),
        Poster::Unplayable(why) => {
            shown(ui.ctx()).lock().unplayable.insert(id, why);
            ui.ctx().request_repaint();
            None
        }
        Poster::Loading | Poster::Plain => None,
    }
}

/// The first picture of the video `id`, cut to `rect`, once it is there.
pub(super) fn paint_poster(ui: &Ui, call: &Call, id: Uuid, rect: Rect, radius: f32) {
    if let Some(picture) = poster(ui, call, id) {
        let key = egui::Id::unique(("gelabber-video-poster", id));
        pictures::paint(ui, key, rect, picture, Fit::Cover, false, radius);
    }
}

/// Which picture a video shows: each has its copy on the GPU.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Shows {
    Now,
    Poster,
}

/// A video's row: the box, then the caption.
pub(super) struct VideoRow {
    att: Attachment,
    call: Call,
    now: VideoPlayback,
    settings: Settings,
    size: Vec2,
    name: Block,
    file_size: Block,
    open: Block,
    started: bool,
}

impl VideoRow {
    /// `high`: as high as that, where the row is not one of a message.
    pub fn layout(ui: &Ui, call: &Call, att: &Attachment, width: f32, high: Option<f32>) -> Self {
        let c = Theme::of(ui.ctx()).c;
        apply(ui.ctx(), call);
        let size = high.map_or_else(|| box_size(width), |high| large_box(vec2(width, high)));
        let started = attachments::download_started(ui.ctx(), att.id);
        let file_size = if started {
            Block::single(ui, texts::attachment_download_started(), CAPTION, c.muted)
        } else {
            Block::single(ui, &attachments::format_size(att.size), CAPTION, c.muted)
        };
        let open = Block::single(
            ui,
            texts::attachment_open(),
            attachments::STATE_STYLE,
            c.accent_text,
        );
        let room = size.x - file_size.width() - open.width() - 2.0 * 8.0;
        Self {
            att: att.clone(),
            call: call.clone(),
            now: call.video(att.id),
            settings: settings(ui.ctx()),
            size,
            name: text::line(ui, &att.filename, CAPTION_NAME, c.text, room),
            file_size,
            open,
            started,
        }
    }

    pub fn width(&self) -> f32 {
        self.size.x
    }

    pub fn height(&self) -> f32 {
        self.size.y + CAPTION_GAP + self.name.height()
    }

    pub fn paint(&self, ui: &mut Ui, at: Pos2, id: egui::Id) -> Option<MediaAction> {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let video = Video {
            call: &self.call,
            id: self.att.id,
            name: &self.att.filename,
            now: self.now.clone(),
            settings: self.settings,
        };
        let rect = Rect::from_min_size(at, self.size);
        stage(ui, &video, rect, id, false);
        ui.painter().rect_stroke(
            rect,
            corner(7.0),
            egui::Stroke::new(1.0, c.border),
            egui::StrokeKind::Inside,
        );
        let mut action = None;
        let line = Rect::from_min_size(
            pos2(rect.left(), rect.bottom() + CAPTION_GAP),
            vec2(rect.width(), self.name.height()),
        );
        let mid = line.center().y;
        let name = Rect::from_min_size(
            pos2(line.left(), mid - self.name.height() / 2.0),
            self.name.size(),
        );
        let link = ui.interact(name, id.with("download"), Sense::click());
        link.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Link, true, self.att.filename.clone())
        });
        self.name.paint(ui.painter(), name.min);
        if link.hovered() {
            crate::widgets::link::underline(
                ui.painter(),
                CAPTION_NAME,
                name.top(),
                name.left(),
                name.right(),
                c.text,
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if link.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(ui.painter(), name, 3.0, &theme);
        }
        if link.clicked() && attachments::start_download(ui.ctx(), self.att.id) {
            action = Some(MediaAction::download(&self.att));
        }
        let size_at = pos2(name.right() + 8.0, mid - self.file_size.height() / 2.0);
        self.file_size.paint(ui.painter(), size_at);
        if self.started {
            let rect = Rect::from_min_size(size_at, self.file_size.size());
            attachments::status(ui, rect, texts::attachment_download_started());
        }
        let open_at = pos2(
            line.right() - self.open.width(),
            mid - self.open.height() / 2.0,
        );
        let label = texts::attachment_open();
        if attachments::text_action(ui, open_at, label, egui::Role::Button, id.with("open"))
            .clicked()
        {
            action = Some(MediaAction::OpenOutside {
                id: self.att.id,
                name: self.att.filename.clone(),
            });
        }
        let whole = rect.union(line);
        attachments::file_menu(ui, whole, &self.att).or(action)
    }
}

/// The video in `rect`: its picture on black, and the play button before
/// it was begun, its download's progress, or its controls. `full`: over the
/// whole window.
fn stage(ui: &mut Ui, video: &Video, rect: Rect, id: egui::Id, full: bool) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let radius = if full { 0.0 } else { 7.0 };
    let inner = if full { rect } else { rect.shrink(1.0) };
    if ui.is_rect_visible(rect) {
        let pass = ctx.cumulative_pass_nr();
        shown(&ctx).lock().drawn.insert(video.id, pass);
    }
    if video.now.phase == VideoPhase::Playing {
        ctx.request_repaint_after(REDRAW);
    }
    ui.painter()
        .rect_filled(rect, corner(radius), Color32::BLACK);
    if let Some((picture, shows)) = video.picture(ui, inner) {
        let key = id.with(("video-picture", shows));
        pictures::paint(
            ui,
            key,
            inner,
            picture,
            Fit::Contain,
            false,
            (radius - 1.0).max(0.0),
        );
    }
    let area_id = id.with("picture");
    if !video.begun() {
        let area = ui.interact(inner, area_id, Sense::click());
        let label = if video.running() {
            texts::audio_pause()
        } else {
            texts::audio_play()
        };
        area.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        ctx.accesskit_node_builder(area_id, |node| node.set_description(video.name));
        if area.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if let VideoPhase::Downloading(share) = video.now.phase {
            paint_loading(ui, inner, share, radius);
        } else {
            let button = Rect::from_center_size(inner.center(), Vec2::splat(BIG_BUTTON));
            let fill = if area.hovered() { 200 } else { 150 };
            ui.painter().circle_filled(
                button.center(),
                BIG_BUTTON / 2.0,
                Color32::from_black_alpha(fill),
            );
            icons::paint_centered(ui.painter(), Icon::Play, button, 26.0, Color32::WHITE);
        }
        if area.has_focus() && crate::widgets::keyboard_focus(&ctx) {
            crate::widgets::focus_ring(ui.painter(), inner, radius, &theme);
        }
        if area.clicked() {
            video.toggle();
        }
        return;
    }
    // Under the controls: a click on the picture plays or pauses it, and
    // with the focus Space does, ← and → skip 5 seconds.
    let area = ui.interact(inner, area_id, Sense::click());
    area.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Video, true, video.name));
    if area.clicked() {
        video.toggle();
    }
    if area.has_focus() {
        list_keys::takes_sideways(&ctx, area_id);
        let sideways = egui::EventFilter {
            horizontal_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(area_id, sideways));
        let (back, on) = ui.input(|i| {
            (
                i.num_presses(egui::Key::ArrowLeft) as u64,
                i.num_presses(egui::Key::ArrowRight) as u64,
            )
        });
        if back != on {
            let to = (video.now.millis + on * STEP).saturating_sub(back * STEP);
            video.seek(to.min(video.length()));
        }
        if crate::widgets::keyboard_focus(&ctx) {
            crate::widgets::focus_ring(ui.painter(), inner, radius, &theme);
        }
    }
    let bar = Rect::from_min_max(pos2(inner.left(), inner.bottom() - BAR), inner.max);
    controls(ui, video, bar, id, full, radius);
}

/// "Wird geladen … 42 %" over the picture and the share as a bar along
/// its bottom.
fn paint_loading(ui: &Ui, rect: Rect, share: Option<u8>, radius: f32) {
    let text = texts::attachment_loading(share);
    let block = Block::single(ui, &text, CAPTION, Color32::WHITE);
    let pill = Rect::from_center_size(rect.center(), block.size() + vec2(20.0, 8.0));
    ui.painter().rect_filled(
        pill,
        corner(pill.height() / 2.0),
        Color32::from_black_alpha(190),
    );
    block.paint(ui.painter(), pill.center() - block.size() / 2.0);
    attachments::status(ui, pill, &text);
    if let Some(share) = share {
        let track = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 3.0), rect.max);
        let done = track.with_max_x(track.left() + track.width() * f32::from(share) / 100.0);
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let bottom = CornerRadius {
            sw: radius as u8,
            se: radius as u8,
            ..Default::default()
        };
        painter.rect_filled(track, bottom, Color32::from_white_alpha(40));
        painter.rect_filled(done, bottom, Theme::of(ui.ctx()).c.accent);
    }
}

/// The bar: play or pause, "0:12 / 1:30", the place, the volume with its
/// slider, the speed and full screen, in that order for the keys too.
fn controls(ui: &mut Ui, video: &Video, bar: Rect, id: egui::Id, full: bool, radius: f32) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let settings = video.settings;
    let bottom = CornerRadius {
        sw: radius as u8,
        se: radius as u8,
        ..Default::default()
    };
    ui.painter()
        .rect_filled(bar, bottom, Color32::from_black_alpha(160));
    // Where each goes, from both ends to the place's slider between them.
    let mid = bar.center().y;
    let button = |x: f32| Rect::from_min_size(pos2(x, mid - BUTTON / 2.0), Vec2::splat(BUTTON));
    let play = button(bar.left() + 6.0);
    let place = texts::audio_clock(video.now.millis / 1000);
    let time = match video.now.length {
        Some(length) => texts::video_time(&place, &texts::audio_length(length)),
        None => place,
    };
    let time = Block::single(ui, &time, TIME, Color32::WHITE);
    let time_at = pos2(play.right() + 4.0, mid - time.height() / 2.0);
    let whole = button(bar.right() - 6.0 - BUTTON);
    let speed_text = Block::single(
        ui,
        &texts::attachment_speed_value(settings.speed),
        TIME,
        Color32::WHITE,
    );
    let speed = Rect::from_min_max(
        pos2(whole.left() - 4.0 - speed_text.width() - 12.0, mid - 11.0),
        pos2(whole.left() - 4.0, mid + 11.0),
    );
    // Room for the volume's knob at its end.
    let volume = (bar.width() >= ROOM_FOR_VOLUME).then(|| {
        Rect::from_min_size(
            pos2(speed.left() - 10.0 - VOLUME_WIDTH, mid - 10.0),
            vec2(VOLUME_WIDTH, 20.0),
        )
    });
    let mute = button(volume.map_or(speed.left() - 4.0, |v| v.left() - 2.0) - BUTTON);
    let track = Rect::from_min_max(
        pos2(time_at.x + time.width() + 10.0, mid - 10.0),
        pos2(mute.left() - 10.0, mid + 10.0),
    );

    let (icon, label) = if video.running() {
        (Icon::Pause, texts::audio_pause())
    } else {
        (Icon::Play, texts::audio_play())
    };
    if icon_button(ui, play, id.with("play"), icon, label) {
        video.toggle();
    }
    time.paint(ui.painter(), time_at);
    if track.width() > 20.0 {
        let seek_id = id.with("position");
        let length = video.length();
        let millis = video.now.millis.min(length);
        let (response, to) = player::seek(ui, track, seek_id, millis, length);
        if let Some(to) = to {
            video.seek(to);
        }
        space_toggles(ui, seek_id, video);
        let painter = ui.painter();
        let line = Rect::from_center_size(track.center(), vec2(track.width(), 4.0));
        let x = line.left() + line.width() * (millis as f32 / length.max(1) as f32);
        painter.rect_filled(line, corner(2.0), Color32::from_white_alpha(70));
        painter.rect_filled(line.with_max_x(x), corner(2.0), theme.c.accent);
        painter.circle_filled(pos2(x, mid), 6.0, Color32::WHITE);
        if response.has_focus() && crate::widgets::keyboard_focus(&ctx) {
            let thumb = Rect::from_center_size(pos2(x, mid), Vec2::splat(12.0));
            crate::widgets::focus_ring(painter, thumb, 6.0, &theme);
        }
    }
    let silent = settings.muted || settings.volume <= 0.0;
    let (icon, label) = if silent {
        (Icon::SpeakerOff, texts::video_unmute())
    } else {
        (Icon::Speaker, texts::video_mute())
    };
    if icon_button(ui, mute, id.with("mute"), icon, label) {
        change(&ctx, video.call, |p| {
            p.video_muted = !silent;
            if silent && p.video_volume <= 0.0 {
                p.video_volume = 1.0;
            }
        });
    }
    if let Some(rect) = volume {
        let volume_id = id.with("volume");
        let shown = if settings.muted { 0.0 } else { settings.volume };
        if let Some(to) = volume_slider(ui, rect, volume_id, shown) {
            change(&ctx, video.call, |p| {
                p.video_volume = f64::from(to);
                p.video_muted = to <= 0.0;
            });
        }
        space_toggles(ui, volume_id, video);
    }
    speed_button(ui, video, speed, &speed_text, id);
    let (icon, label) = if full {
        (Icon::Collapse, texts::video_exit_full_screen())
    } else {
        (Icon::Expand, texts::video_full_screen())
    };
    if icon_button(ui, whole, id.with("full"), icon, label) {
        shown(&ctx).lock().full = (!full).then(|| Full {
            id: video.id,
            name: video.name.to_owned(),
        });
    }
}

/// Space on the slider `id` with the focus plays or pauses, as on the
/// picture.
fn space_toggles(ui: &Ui, id: egui::Id, video: &Video) {
    if ui.memory(|m| m.has_focus(id)) && ui.input(|i| i.key_pressed(egui::Key::Space)) {
        video.toggle();
    }
}

/// A white icon on the bar, round when hovered.
fn icon_button(ui: &Ui, rect: Rect, id: egui::Id, icon: Icon, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(rect, id, Sense::click());
    player::named_button(&response, true, label);
    if response.hovered() {
        ui.painter()
            .circle_filled(rect.center(), BUTTON / 2.0, Color32::from_white_alpha(40));
    }
    icons::paint_centered(ui.painter(), icon, rect, 18.0, Color32::WHITE);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, BUTTON / 2.0, &theme);
    }
    response.clicked()
}

/// The volume, 0 to 1, as a slider over `rect`: a click or a drag sets it,
/// ← and → change it by a tenth. The volume asked for, if any.
fn volume_slider(ui: &Ui, rect: Rect, id: egui::Id, volume: f32) -> Option<f32> {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let percent = (volume * 100.0).round();
    response
        .widget_info(|| egui::WidgetInfo::slider(true, f64::from(percent), texts::video_volume()));
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
    });
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut to = None;
    if let Some(at) = response.interact_pointer_pos()
        && (response.clicked() || response.dragged_by(egui::PointerButton::Primary))
    {
        to = Some(((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
    }
    if response.has_focus() {
        list_keys::takes_sideways(ui.ctx(), id);
        let sideways = egui::EventFilter {
            horizontal_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, sideways));
        let (down, up) = ui.input(|i| {
            (
                i.num_presses(egui::Key::ArrowLeft),
                i.num_presses(egui::Key::ArrowRight),
            )
        });
        if down != up {
            let steps = up as f32 - down as f32;
            to = Some(((percent + steps * 10.0) / 100.0).clamp(0.0, 1.0));
        }
    }
    let mid = rect.center().y;
    let line = Rect::from_center_size(rect.center(), vec2(rect.width() - 8.0, 4.0));
    let x = line.left() + line.width() * volume.clamp(0.0, 1.0);
    let painter = ui.painter();
    painter.rect_filled(line, corner(2.0), Color32::from_white_alpha(70));
    painter.rect_filled(line.with_max_x(x), corner(2.0), Color32::WHITE);
    painter.circle_filled(pos2(x, mid), 5.0, Color32::WHITE);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let thumb = Rect::from_center_size(pos2(x, mid), Vec2::splat(10.0));
        crate::widgets::focus_ring(painter, thumb, 5.0, &theme);
    }
    to.filter(|to| (to - volume).abs() > f32::EPSILON)
}

/// `SpeedButton`: "1×" in `rect`, and its menu of the speeds for every
/// video.
fn speed_button(ui: &Ui, video: &Video, rect: Rect, text: &Block, id: egui::Id) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let speed = video.settings.speed;
    let button_id = id.with("speed");
    let open_id = id.with("speed-open");
    let open = ctx.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let response = ui.interact(rect, button_id, Sense::click());
    player::named_button(&response, true, &texts::attachment_speed_label(speed));
    ctx.accesskit_node_builder(button_id, |node| {
        node.set_has_popup(egui::accesskit::HasPopup::Menu);
        node.set_expanded(open);
    });
    let fill = if response.hovered() || open {
        Color32::from_white_alpha(40)
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(
        rect,
        corner(theme.radius.sm),
        fill,
        egui::Stroke::new(1.0, Color32::from_white_alpha(90)),
        egui::StrokeKind::Inside,
    );
    text.paint(ui.painter(), rect.center() - text.size() / 2.0);
    if response.has_focus() && crate::widgets::keyboard_focus(&ctx) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    let mut open = open ^ response.clicked();
    if open {
        let shown = Popover::new(("video-speed", id), rect)
            .above()
            .align_end()
            .min_width(120.0)
            .show(&ctx, |ui| {
                let mut chosen = None;
                for step in VIDEO_SPEEDS {
                    if speed_item(ui, step, step == speed) {
                        chosen = Some(step);
                    }
                }
                chosen
            });
        match shown {
            None => open = false,
            Some(Some(step)) => {
                change(&ctx, video.call, |p| p.video_speed = f64::from(step));
                open = false;
                ui.memory_mut(|m| m.request_focus(button_id));
            }
            Some(None) => {}
        }
    }
    ctx.data_mut(|d| d.insert_temp(open_id, open));
}

/// One speed in the menu, checked where it is the one; whether it was
/// chosen.
fn speed_item(ui: &mut Ui, speed: f32, checked: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let label = texts::attachment_speed_value(speed);
    let width = ui.available_width().max(104.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::MenuItemRadio, true, checked, &label)
    });
    if checked {
        popover::autofocus(&response);
    }
    popover::focus_first(&response);
    let fill = if response.hovered() {
        c.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), fill);
    if checked {
        let at = pos2(rect.left() + 8.0, rect.center().y - 8.0);
        icons::paint(ui.painter(), Icon::Check, at, 16.0, c.text);
    }
    let block = Block::single(ui, &label, text::UI, c.text);
    block.paint(
        ui.painter(),
        pos2(rect.left() + 32.0, rect.center().y - block.height() / 2.0),
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// The video shown full screen over the window, with the row's controls
/// (the picture viewer's place); Escape leaves it, and it plays on.
fn show_full_screen(ctx: &egui::Context, call: &Call) {
    let Some(full) = shown(ctx).lock().full.clone() else {
        return;
    };
    // A menu open in it takes its own Escape first.
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !popover::any_open(ctx) {
        shown(ctx).lock().full = None;
        ctx.request_repaint();
        return;
    }
    let screen = ctx.content_rect();
    let area = egui::Area::new(egui::Id::unique("gelabber-video-full-screen"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min);
    ctx.memory_mut(|m| m.set_modal_layer(area.layer()));
    crate::widgets::opener::dialog_shown(ctx, area.layer());
    let id = egui::Id::unique(("gelabber-video-full-screen", full.id));
    let first = crate::widgets::field::mounted(ctx, id.with("open"));
    area.show(ctx, |ui| {
        ui.allocate_rect(screen, Sense::hover());
        let video = Video {
            call,
            id: full.id,
            name: &full.name,
            now: call.video(full.id),
            settings: settings(ctx),
        };
        stage(ui, &video, screen, id, true);
        if first {
            // Space and the arrows work at once.
            ui.memory_mut(|m| m.request_focus(id.with("picture")));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `.lr-attachment-media`: as wide as the column up to 420, 16:9.
    #[test]
    fn the_box_is_16_by_9_up_to_420_wide() {
        assert_eq!(box_size(800.0), vec2(420.0, 236.0));
        assert_eq!(box_size(320.0), vec2(320.0, 180.0));
    }
}
