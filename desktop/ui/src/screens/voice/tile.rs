//! A picture on the stage, a camera or a Live, with its caption, its
//! buttons and its menu; and the menu of a person in the call, which their
//! place and their camera share.

use egui::{Color32, Id, Painter, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use gelabber_call::Call;
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::look::{self, MARK_ON_PICTURE, VIDEO_BG, pill};
use super::session::{Person, Picture, Room};
use super::stage::{self, Kind};
use super::video::{self, Fit};
use super::zoom::Zoom;
use super::{levels, live_sound, menu, mixer, picture_hint, picture_stats, volume, window, zoom};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::{controls, prefs};
use crate::screens::shell::common::{self, line};
use crate::screens::shell::person_menu;
use crate::task::{Pending, poll};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::Popover;

/// The participant menu of `user` is open, anchored at this rect.
fn menu_id() -> Id {
    Id::unique("gelabber-voice-participant-menu")
}

/// Its level: [`MAIN`] or [`MODERATE`].
fn level_id() -> Id {
    Id::unique("gelabber-voice-participant-menu-level")
}

const MAIN: usize = 0;
const MODERATE: usize = 1;

pub fn open_menu(ctx: &egui::Context, user: Uuid, anchor: Rect) {
    ctx.data_mut(|d| {
        d.insert_temp(menu_id(), Some((user, anchor)));
        d.insert_temp(level_id(), MAIN);
    });
}

fn menu_open(ctx: &egui::Context, user: Uuid) -> bool {
    ctx.data(|d| d.get_temp::<Option<(Uuid, Rect)>>(menu_id()))
        .flatten()
        .is_some_and(|(u, _)| u == user)
}

/// The menu of a person in the call: how loud they are here, their profile
/// and a message to them, their camera while it runs, and for a moderator
/// who ranks above them "Moderieren", a level of its own.
pub fn participant_menu(ui: &mut Ui, app: &mut AppCtx, room: &Room) {
    let ctx = ui.ctx().clone();
    let Some((user, anchor)) = ctx
        .data(|d| d.get_temp::<Option<(Uuid, Rect)>>(menu_id()))
        .flatten()
    else {
        return;
    };
    let Some(person) = room.person(user).cloned() else {
        close_menu(&ctx);
        return;
    };
    let level = ctx.data(|d| d.get_temp(level_id())).unwrap_or(MAIN);
    let destinations = move_destinations(&ctx, app, room, user);
    let who = person_menu::Person::new(user, person.account.clone(), person_menu::Surface::Voice)
        .in_server(Some(room.server));
    let acts: Vec<person_menu::Act> = person_menu::entries(&ctx, app, &who)
        .into_iter()
        .filter_map(|entry| match entry {
            person_menu::Entry::Act(act) => Some(act),
            person_menu::Entry::Separator => None,
        })
        .collect();
    let call = app.call.clone();
    let picture = room.cameras.iter().find(|p| p.id.user == user).cloned();
    let shown = Popover::new(("voice-participant", user), anchor)
        .align_end()
        .min_width(menu::WIDTH)
        .max_width(menu::WIDTH)
        .show(&ctx, |ui| {
            menu::levels(ui, "participant", level, |ui| {
                if level == MODERATE {
                    return moderation_rows(ui, &person, destinations.as_deref(), &acts);
                }
                mixer::person(ui, &call, user, &person.name, None);
                menu::rule(ui);
                person_rows(ui, &call, &person, picture.as_ref(), &acts)
            })
        });
    let server = room.server;
    let close = match shown {
        None => true,
        Some(None) => false,
        Some(Some(MenuChoice::Level(level))) => {
            ctx.data_mut(|d| {
                d.insert_temp(level_id(), level);
                d.insert_temp(move_id(), None::<MoveSlot>);
            });
            false
        }
        Some(Some(MenuChoice::Person(act))) => {
            person_menu::run(&ctx, app, &who, act);
            true
        }
        Some(Some(MenuChoice::HideCamera(hidden))) => {
            let level = volume::Level {
                camera_hidden: hidden,
                ..volume::level(&ctx, user)
            };
            levels::set(&ctx, &call, user, level);
            true
        }
        Some(Some(MenuChoice::Window)) => {
            if let Some(picture) = &picture {
                act(&ctx, &call, picture, Act::Window);
            }
            true
        }
        Some(Some(MenuChoice::Mute(on))) => {
            app.client.voice_mute(server, user, on);
            true
        }
        Some(Some(MenuChoice::Deafen(on))) => {
            app.client.voice_deafen(server, user, on);
            true
        }
        Some(Some(MenuChoice::MoveList)) => {
            toggle_move_list(&ctx, app, server, user);
            false
        }
        Some(Some(MenuChoice::Move(channel))) => {
            app.client.voice_move(server, user, channel);
            true
        }
        Some(Some(MenuChoice::Disconnect)) => {
            app.client.voice_disconnect(server, user);
            true
        }
    };
    if close {
        close_menu(&ctx);
    }
}

fn close_menu(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.insert_temp(menu_id(), None::<(Uuid, Rect)>);
        d.insert_temp(move_id(), None::<MoveSlot>);
    });
}

/// What a press in the participant menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuChoice {
    /// Another level of the menu.
    Level(usize),
    /// Hides their camera here or shows it again (GEL-180).
    HideCamera(bool),
    /// Their camera in a window of its own, or back from it.
    Window,
    /// An entry of the person menu (GEL-313).
    Person(person_menu::Act),
    Mute(bool),
    Deafen(bool),
    /// Opens or closes the list of "Verschieben nach …".
    MoveList,
    Move(Uuid),
    Disconnect,
}

/// What a moderator does to a person's account in this server.
fn moderates(act: person_menu::Act) -> bool {
    use person_menu::Act::*;
    matches!(act, Timeout | LiftTimeout | ResetNickname | Kick | Ban)
}

/// Profile, message, what there is to do with their camera, and the way to
/// "Moderieren". Friendship, blocking and reports are in the profile.
fn person_rows(
    ui: &mut Ui,
    call: &Call,
    person: &Person,
    picture: Option<&Picture>,
    acts: &[person_menu::Act],
) -> Option<MenuChoice> {
    use person_menu::Act::{Message, Profile};
    let mut chosen = None;
    for (act, icon) in [(Profile, Icon::User), (Message, Icon::Chat)] {
        if acts.contains(&act) && menu::action(ui, icon, act.label(), false) {
            chosen = Some(MenuChoice::Person(act));
        }
    }
    // A hidden camera has no picture, so the way back asks the call.
    let sends = call.with_state(|s| {
        s.participants
            .iter()
            .any(|p| p.user == person.id && p.camera.is_some())
    });
    let hidden = volume::level(ui.ctx(), person.id).camera_hidden;
    if sends || hidden || picture.is_some() {
        let (icon, label) = match hidden {
            true => (Icon::Camera, texts::participant_show_camera()),
            false => (Icon::CameraOff, texts::participant_hide_camera()),
        };
        if menu::action(ui, icon, label, false) {
            chosen = Some(MenuChoice::HideCamera(!hidden));
        }
    }
    if let Some(key) = picture.and_then(|p| p.key)
        && menu::action(ui, Icon::External, window_label(ui.ctx(), key), false)
    {
        chosen = Some(MenuChoice::Window);
    }
    if (person.moderate || acts.iter().copied().any(moderates))
        && menu::onwards(ui, Icon::Shield, texts::participant_moderate())
    {
        chosen = Some(MenuChoice::Level(MODERATE));
    }
    chosen
}

/// "Moderieren": in the call (GEL-145) mute and deafen for everyone or
/// their lifting, "Verschieben nach …" with the channels (`None` while
/// closed, empty while they load) and "Trennen"; then in the server.
fn moderation_rows(
    ui: &mut Ui,
    person: &Person,
    destinations: Option<&[Destination]>,
    acts: &[person_menu::Act],
) -> Option<MenuChoice> {
    let mut chosen =
        menu::back(ui, texts::participant_moderate()).then_some(MenuChoice::Level(MAIN));
    let mut row = |ui: &mut Ui, icon: Icon, label: &str, danger: bool, choice: MenuChoice| {
        if menu::action(ui, icon, label, danger) {
            chosen = Some(choice);
        }
    };
    if person.moderate {
        let (icon, label) = match person.moderator_muted {
            true => (Icon::Mic, texts::participant_unmute_everyone()),
            false => (Icon::MicOff, texts::participant_mute_everyone()),
        };
        row(
            ui,
            icon,
            label,
            false,
            MenuChoice::Mute(!person.moderator_muted),
        );
        let (icon, label) = match person.moderator_deafened {
            true => (Icon::Headset, texts::participant_undeafen_everyone()),
            false => (Icon::HeadsetOff, texts::participant_deafen_everyone()),
        };
        let deafen = MenuChoice::Deafen(!person.moderator_deafened);
        row(ui, icon, label, false, deafen);
        let label = texts::participant_move_to();
        row(ui, Icon::ArrowRight, label, false, MenuChoice::MoveList);
        match destinations {
            None => {}
            Some([Destination::Loading]) => {
                menu::note(ui, texts::participant_move_loading(), egui::Role::Status);
            }
            Some([]) => menu::note(ui, texts::participant_move_none(), egui::Role::Status),
            Some(list) => {
                for destination in list {
                    if let Destination::Channel(id, name) = destination {
                        row(ui, Icon::Speaker, name, false, MenuChoice::Move(*id));
                    }
                }
            }
        }
        let label = texts::participant_disconnect();
        row(ui, Icon::HangUp, label, false, MenuChoice::Disconnect);
    }
    let mut first = person.moderate;
    for act in acts.iter().copied().filter(|act| moderates(*act)) {
        if std::mem::take(&mut first) {
            menu::rule(ui);
        }
        let choice = MenuChoice::Person(act);
        row(ui, act.icon(), act.label(), act.danger(), choice);
    }
    chosen
}

fn window_label(ctx: &egui::Context, key: gelabber_call::VideoKey) -> &'static str {
    if window::is_open(ctx, key) {
        texts::tile_close_window()
    } else {
        texts::tile_own_window()
    }
}

/// A channel "Verschieben nach …" offers, or the list still loading.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Destination {
    Loading,
    Channel(Uuid, String),
}

/// The open list of "Verschieben nach …" of the menu's person: the
/// channels the server names, without the room they are in; one the
/// client does not know is left out.
struct MoveList {
    user: Uuid,
    loading: Option<Pending<Result<Vec<Uuid>, gelabber_client::ApiError>>>,
    channels: Option<Vec<Uuid>>,
}

type MoveSlot = std::sync::Arc<parking_lot::Mutex<MoveList>>;

fn move_id() -> Id {
    Id::unique("gelabber-voice-move-list")
}

fn toggle_move_list(ctx: &egui::Context, app: &AppCtx, server: Uuid, user: Uuid) {
    let open = ctx
        .data(|d| d.get_temp::<Option<MoveSlot>>(move_id()))
        .flatten()
        .is_some_and(|slot| slot.lock().user == user);
    if open {
        ctx.data_mut(|d| d.insert_temp(move_id(), None::<MoveSlot>));
        return;
    }
    let http = app.client.http().clone();
    let loading = Pending::spawn(app.client, async move {
        http.voice_destinations(server, user).await
    });
    let slot: MoveSlot = std::sync::Arc::new(parking_lot::Mutex::new(MoveList {
        user,
        loading: Some(loading),
        channels: None,
    }));
    ctx.data_mut(|d| d.insert_temp(move_id(), Some(slot)));
}

/// The rows of the open list for `user`, `None` while it is closed; a
/// list that could not be read says why in a toast and offers nothing.
fn move_destinations(
    ctx: &egui::Context,
    app: &mut AppCtx,
    room: &Room,
    user: Uuid,
) -> Option<Vec<Destination>> {
    let slot = ctx
        .data(|d| d.get_temp::<Option<MoveSlot>>(move_id()))
        .flatten()?;
    let mut list = slot.lock();
    if list.user != user {
        return None;
    }
    match poll(&mut list.loading) {
        Some(Ok(channels)) => list.channels = Some(channels),
        Some(Err(error)) => {
            app.toasts.api_error(&error);
            list.channels = Some(Vec::new());
        }
        None => {}
    }
    let Some(channels) = &list.channels else {
        return Some(vec![Destination::Loading]);
    };
    Some(app.client.with_state(|s| {
        channels
            .iter()
            .filter(|id| **id != room.channel)
            .filter_map(|id| Some(Destination::Channel(*id, s.channel(*id)?.name().to_owned())))
            .collect()
    }))
}

/// `MemberProfileDialog` of `p`, when there is a member to show; the user's
/// profile in a conversation's call (GEL-322).
fn open_profile(ctx: &egui::Context, app: &AppCtx, server: Uuid, p: &Person) {
    if p.member {
        person_menu::open_profile(ctx, app, Some(server), p.id);
    }
}

/// Someone's circle on the stage, where the focus goes after they took a
/// seat.
pub fn avatar_id(user: Uuid) -> Id {
    Id::unique(("voice-room-avatar", user))
}

/// The avatar as the "Profil von …" button.
pub fn avatar_button(
    ui: &mut Ui,
    app: &AppCtx,
    rect: Rect,
    id: Id,
    server: Uuid,
    p: &Person,
) -> Response {
    let sense = if p.member {
        Sense::click()
    } else {
        Sense::hover()
    };
    let hit = ui.interact(rect, id, sense);
    if p.member && hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let said = texts::participant_profile_label(&p.name);
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, p.member, &said));
    common::focus_visible(ui, &hit, rect, rect.width() / 2.0);
    if hit.clicked() {
        open_profile(ui.ctx(), app, server, p);
    }
    hit
}

/// The "…" of someone's `place`, there while the pointer or the keyboard is
/// on it; `asked`, a right click on the place or the face, opens the menu too.
pub fn person_more(ui: &mut Ui, p: &Person, rect: Rect, place: Rect, asked: bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let label = texts::participant_options_label(&p.name);
    let id = Id::unique(("stage-place-more", p.id));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let response = response.on_hover_text(&label);
    let seen = ui.rect_contains_pointer(place) || response.has_focus() || menu_open(ui.ctx(), p.id);
    let shown = crate::widgets::motion::toggled(ui.ctx(), id, seen);
    if shown > 0.0 {
        let fill = if response.hovered() {
            c.hover
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter();
        painter.rect_filled(rect, corner(theme.radius.sm), fill.gamma_multiply(shown));
        let ink = if response.hovered() { c.text } else { c.muted };
        icons::paint_centered(
            painter,
            Icon::More,
            rect,
            icons::MD,
            ink.gamma_multiply(shown),
        );
        common::focus_visible(ui, &response, rect, theme.radius.sm);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() || asked {
        open_menu(ui.ctx(), p.id, rect);
    }
}

/// The marks before the name on a picture: a changed volume, that this
/// device plays nothing of them, a closed microphone and headset.
fn marks(ui: &Ui, painter: &Painter, x: f32, center_y: f32, p: &Person) {
    let theme = Theme::of(ui.ctx());
    let mut x = x;
    if !p.me {
        let level = volume::level(ui.ctx(), p.id);
        if let Some(w) = volume::chip(ui, painter, x, center_y, level) {
            x += w + 4.0;
        }
        if level.muted {
            x += volume::muted_mark(painter, x, center_y, Color32::WHITE) + 4.0;
        }
    }
    if p.mic_off() || p.headset_off() {
        let at = pos2(x, center_y - 7.0);
        look::state_icons(painter, &theme, at, icons::SM, p, MARK_ON_PICTURE);
    }
}

/// Whether `p` has marks on a picture or chip (`:has(...)`).
fn has_marks(ctx: &egui::Context, p: &Person) -> bool {
    let lv = volume::level(ctx, p.id);
    p.mic_off()
        || p.headset_off()
        || (!p.me && (lv.muted || (lv.volume - 1.0).abs() > f64::EPSILON))
}

fn marks_width(ui: &Ui, p: &Person) -> f32 {
    let lv = volume::level(ui.ctx(), p.id);
    let mut parts = Vec::new();
    if !p.me && !lv.muted && (lv.volume - 1.0).abs() > f64::EPSILON {
        let label = Block::single(
            ui,
            &texts::percent(&((lv.volume * 100.0).round() as i64).to_string()),
            text::META.weight(600.0),
            Color32::WHITE,
        );
        parts.push(label.width() + 12.0);
    }
    if !p.me && lv.muted {
        parts.push(16.0);
    }
    let states = usize::from(p.mic_off()) + usize::from(p.headset_off());
    if states > 0 {
        parts.push(16.0 * states as f32 - 2.0);
    }
    if parts.is_empty() {
        0.0
    } else {
        parts.iter().sum::<f32>() + 4.0 * (parts.len() - 1) as f32
    }
}

/// What the own Live's tile says about its sound (the web's
/// `sourceProps`); nothing while none is asked for.
pub fn live_sound_notice(sound: &gelabber_call::LiveSound) -> Option<String> {
    use gelabber_call::LiveSound;
    match sound {
        LiveSound::Off => None,
        LiveSound::Sharing => Some(texts::room_sound_sharing().into()),
        LiveSound::Silent(app) => Some(texts::room_sound_silent(app)),
        LiveSound::Unavailable(_) | LiveSound::Ended => {
            Some(texts::room_sound_not_captured().into())
        }
    }
}

/// A dark note over the picture's lower part.
fn tile_note(ui: &Ui, painter: &Painter, rect: Rect, text_s: &str, fill: Color32) {
    let pad = Vec2::splat(10.0);
    let width = rect.width() - 24.0;
    let words = width - 2.0 * pad.x;
    let block = Block::wrapped(ui, text_s, text::UI, Color32::WHITE, words);
    let h = block.height() + 2.0 * pad.y;
    let min = pos2(rect.left() + 12.0, rect.bottom() - 28.0 - h);
    let note = Rect::from_min_size(min, vec2(width, h));
    let radius = Theme::of(ui.ctx()).radius.sm;
    painter.rect_filled(note, corner(radius), fill);
    block.paint(painter, note.min + pad);
    let id = Id::unique(("gelabber-tile-note", text_s));
    let said = ui.interact(note, id, Sense::hover());
    crate::widgets::announce(&said, egui::Role::Label, text_s);
}

/// What gives way on a bad connection: as its owner set it, the frame rate
/// (sharp text) or the size (smooth).
fn view_choices() -> [(Option<bool>, &'static str); 3] {
    [
        (None, texts::view_auto()),
        (Some(true), texts::view_sharp()),
        (Some(false), texts::view_smooth()),
    ]
}

/// Where a picture is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Large, on the stage's wall: someone's Live can be zoomed there.
    Wall,
    /// Beside the wall, in the row or in someone's place.
    Stage,
    /// The floating view (floating.rs), off the stage.
    Float,
}

/// How a picture is drawn in this frame.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    pub place: Place,
    /// Where it is now, on its way or not.
    pub rect: Rect,
    /// Where it stays: the stream is asked for at this size once, not at
    /// every step of the way.
    pub target: Rect,
    pub radius: f32,
}

impl Shown {
    /// No room for more than the name, one button and a click.
    fn small(&self) -> bool {
        self.place != Place::Wall && self.target.width() < 240.0
    }
}

/// What a press on a picture or in its menu asked for.
#[derive(Default)]
pub struct PictureOut {
    /// The picture itself was pressed.
    pub pressed: bool,
    pub fullscreen: bool,
    pub act: Option<Act>,
}

/// What the picture's buttons and its menu do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Watch(bool),
    /// "Bildqualität" (GEL-32): sharp, smooth, or as sent (`None`).
    Quality(Option<bool>),
    Window,
    EndLive,
}

/// Does what `act` says for `pic`.
pub fn act(ctx: &egui::Context, call: &Call, pic: &Picture, act: Act) {
    match act {
        Act::Watch(on) => call.watch(pic.id.user, on),
        Act::Quality(mode) => call.set_view_mode(pic.id.user, mode),
        Act::Window => {
            if let Some(key) = pic.key {
                window::toggle(ctx, key, &pic.label);
            }
        }
        Act::EndLive => call.stop_live(),
    }
}

/// The picture's key on the graphics card and among the widgets: one for
/// the stage, the full screen and everything in between, so that it stays
/// the same picture wherever it goes.
pub fn picture_id(pic: stage::PicId) -> Id {
    Id::unique(("voice-picture", pic.user, pic.kind == Kind::Live))
}

/// A camera or a Live. `watchers`: how many watch the Live, where its
/// caption counts them.
pub fn picture(
    ui: &mut Ui,
    app: &mut AppCtx,
    pic: &Picture,
    person: Option<&Person>,
    shown: Shown,
    watchers: Option<usize>,
) -> PictureOut {
    let mut out = PictureOut::default();
    let id = picture_id(pic.id);
    let Shown {
        place,
        rect,
        target,
        radius,
    } = shown;
    let small = shown.small();
    let float = place == Place::Float;
    let live = pic.id.kind == Kind::Live;
    let painter = ui.painter().clone();
    let in_window = pic.key.is_some_and(|k| window::is_open(ui.ctx(), k));
    // In a window of its own it has a zoom of its own.
    let zoomable = pic.can_zoom() && place == Place::Wall && !in_window;
    let mut zoomed = if zoomable {
        zoom::held(ui.ctx(), pic.id)
    } else {
        Zoom::WHOLE
    };
    let body = ui.interact(rect, id, zoom::sense(zoomed));
    painter.rect_filled(rect, corner(radius), VIDEO_BG);
    let fit = if live || place == Place::Wall {
        Fit::Contain
    } else {
        Fit::Cover
    };
    // Someone else's Live is watched by choice.
    let needs_watch = live && !pic.own && !pic.watching;
    if in_window && let Some(key) = pic.key {
        window::retitle(ui.ctx(), key, &pic.label);
    }
    // The full screen has the picture to itself: one ask and one GPU copy,
    // not a second at the tile's size under it.
    let in_large_view = !float && super::fullscreen::picture(ui.ctx()) == Some(pic.id);
    let elsewhere = in_window || in_large_view;
    let frame = pic
        .key
        .filter(|_| !elsewhere)
        .and_then(|k| app.call.frame(k));
    let wait_id = id.with("waiting");
    let mut said: &str = &pic.label;
    let watch = texts::watch_live_of(person.map_or(texts::people_someone(), |p| &p.name));
    match &frame {
        _ if in_window => in_own_window(ui, &painter, pic, rect, small),
        _ if in_large_view => {}
        _ if needs_watch => {
            said = &watch;
            to_watch(ui, &painter, rect, small, body.hovered());
        }
        Some(frame) => {
            ui.ctx().data_mut(|d| d.remove::<f64>(wait_id));
            let fit = if zoomable {
                let whole = video::drawn_rect(rect, frame, Fit::Contain);
                zoomed = zoom::interact(ui, &body, whole, zoomed, &pic.label);
                Fit::Zoomed(zoomed)
            } else {
                fit
            };
            if let Some(key) = pic.key {
                let fps = if small && !float { 15 } else { 30 };
                video::request_fit(ui, app.call, key, target, Some(frame), fit, fps);
            }
            if !pic.own {
                video::received(ui, rect);
            }
            let id = id.with("video");
            video::paint(ui, id, rect, frame.clone(), fit, pic.mirror, radius);
        }
        None => {
            if let Some(key) = pic.key {
                video::request(ui, app.call, key, target, 30);
            }
            // Nothing asks again for a camera, so its picture offers no
            // "Neu laden"; a Live is watched again.
            if placeholder(
                ui,
                &painter,
                rect,
                wait_id,
                &pic.label,
                pic.key.is_some(),
                live,
            ) {
                ui.ctx().data_mut(|d| d.remove::<f64>(wait_id));
                if let Some(key) = pic.key {
                    video::forget(ui.ctx(), app.call, key);
                }
                if !pic.own {
                    app.call.watch(pic.id.user, false);
                    app.call.watch(pic.id.user, true);
                }
            }
        }
    }
    if !zoomable {
        body.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, said));
    }
    let mut corner_y = rect.top() + EDGE;
    if zoomable && frame.is_some() {
        zoom::cursor(ui, &body, zoomed);
        let at = zoom::label_place(rect);
        zoom::label(ui, &body, at, &mut zoomed);
        if zoomed.zoomed() {
            corner_y = at.y + zoom::LABEL_HEIGHT + 6.0;
        }
    }
    if zoomable {
        zoom::hold(ui.ctx(), pic.id, zoomed);
    }
    // The ring of the voice lies over the picture, under the labels.
    let edge = look::speaking(ui, ("picture", pic.id), Some(pic.id.user), pic.speaking);
    look::picture_speaking_edge(ui, &painter, rect, radius, edge);
    zoom::focus_ring(ui, &body, radius);
    if live && pic.own && !float {
        let bottom = own_tags(ui, app, &painter, id, rect, small);
        corner_y = corner_y.max(bottom);
    }
    // The floating view's bar says whose Live it is.
    if live && !float {
        live_caption(ui, &painter, rect, pic, person, small, watchers);
    } else if !live {
        name_pill(ui, &painter, rect, pic, person, small);
    }
    if pic.key.is_some_and(|k| window::failed(ui.ctx(), k)) {
        let fill = Color32::from_rgba_unmultiplied(22, 25, 27, 242);
        tile_note(ui, &painter, rect, texts::window_failed(), fill);
    }
    let buttons = Buttons {
        end: live && pic.own && small,
        sound: pic.watched_live() && (float || !small),
        full: !float && !small && !needs_watch,
        // A Live that nobody watches here has nothing to set.
        more: if live {
            !needs_watch && !(pic.own && small)
        } else {
            !small || !pic.own
        },
    };
    let left = buttons.show(ui, app, pic, person, &body, rect, &mut out);
    if let Some(key) = pic.key.filter(|_| frame.is_some())
        && place == Place::Wall
        && let Some(line) = picture_stats::Line::of(ui, app.call, key)
    {
        if rect.left() + EDGE + line.size().x + EDGE > left {
            corner_y = corner_y.max(rect.top() + EDGE + BUTTON + EDGE);
        }
        line.paint(ui, key, pos2(rect.left() + EDGE, corner_y), 1.0);
    }
    if !in_large_view {
        // Above the caption.
        let bottom = if small { 32.0 } else { 44.0 };
        let area = Rect::from_min_max(rect.min + vec2(EDGE, 0.0), rect.max - vec2(EDGE, bottom));
        let owner = person.map_or(texts::people_someone(), |p| &p.name);
        picture_hint::show(ui, app.call, pic, owner, area);
    }
    if body.clicked() {
        out.pressed = true;
        if needs_watch {
            out.act = Some(Act::Watch(true));
        }
    }
    if place == Place::Stage && body.hovered() {
        painter.rect_filled(rect, corner(radius), Color32::from_white_alpha(5));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    out
}

/// From a picture's edge to its caption and its buttons, which are this
/// large, and the space between two of them.
const EDGE: f32 = 8.0;
const BUTTON: f32 = 32.0;
const BUTTON_GAP: f32 = 4.0;
/// From this width on a picture has room for its sound's slider.
const SLIDER_FROM: f32 = 340.0;

/// The last `frame` of a picture that ended, while it fades out.
pub fn leaving(
    ui: &Ui,
    pic: stage::PicId,
    frame: &std::sync::Arc<gelabber_call::Frame>,
    rect: Rect,
    radius: f32,
    fit: Fit,
    mirror: bool,
) {
    ui.painter().rect_filled(rect, corner(radius), VIDEO_BG);
    let id = picture_id(pic).with("video");
    video::paint(ui, id, rect, frame.clone(), fit, mirror, radius);
}

/// Someone's Live as who has not joined sees it: its preview picture, where
/// there is one, whose it is, and the way in where `join` names it. True
/// once pressed.
pub fn outside_live(
    ui: &mut Ui,
    preview: Option<&egui::TextureHandle>,
    pic: &Picture,
    person: Option<&Person>,
    shown: Shown,
    join: Option<&str>,
) -> bool {
    let Shown { rect, radius, .. } = shown;
    let small = shown.small();
    let sense = if join.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let body = ui.interact(rect, picture_id(pic.id), sense);
    let painter = ui.painter().clone();
    painter.rect_filled(rect, corner(radius), VIDEO_BG);
    if let Some(texture) = preview {
        super::live_preview::cover(&painter, rect, radius, texture);
        painter.rect_filled(rect, corner(radius), Color32::from_black_alpha(96));
    }
    live_caption(ui, &painter, rect, pic, person, small, None);
    let Some(words) = join else {
        crate::widgets::announce(&body, egui::Role::Image, &pic.label);
        return false;
    };
    watch_sign(ui, &painter, rect, words, small, body.hovered());
    let name = person.map_or(texts::people_someone(), |p| &p.name);
    let said = texts::place_state(words, &texts::room_live_tile(name));
    body.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
    common::focus_visible(ui, &body, rect, radius);
    if body.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    body.clicked()
}

/// The buttons at a picture's top right, there while the pointer or the
/// keyboard is on it: its sound, the full screen, and "…" with the rest.
struct Buttons {
    end: bool,
    sound: bool,
    full: bool,
    more: bool,
}

impl Buttons {
    /// Returns where the leftmost one starts.
    #[allow(clippy::too_many_arguments)]
    fn show(
        &self,
        ui: &mut Ui,
        app: &AppCtx,
        pic: &Picture,
        person: Option<&Person>,
        body: &Response,
        rect: Rect,
        out: &mut PictureOut,
    ) -> f32 {
        let c = Theme::of(ui.ctx()).c;
        let id = body.id;
        let camera = pic.id.kind == Kind::Camera;
        let other = person.filter(|p| camera && p.member && !p.me);
        let menu = picture_menu_open(ui.ctx()) == Some((pic.id, false))
            || other.is_some_and(|p| menu_open(ui.ctx(), p.id));
        let sound = live_sound::Sound::of(ui.ctx(), pic.id.user);
        let options = other.map(|p| texts::participant_options_label(&p.name));
        let more = options.as_deref().unwrap_or(texts::tile_more_actions());
        // From the right.
        let list = [
            self.more.then_some((Icon::More, more, more, menu)),
            self.full.then_some((
                Icon::Expand,
                texts::tile_fullscreen(),
                texts::tile_fullscreen_title(),
                false,
            )),
            self.sound.then_some((
                sound.icon(),
                texts::live_sound_off(),
                sound.title(),
                sound.off(),
            )),
            self.end
                .then_some((Icon::Stop, texts::live_end(), texts::live_end(), false)),
        ];
        let size = if rect.width() < 240.0 { 24.0 } else { BUTTON };
        let edge = if rect.width() < 240.0 { 4.0 } else { EDGE };
        let ids: Vec<Id> = (0..list.len()).map(|i| id.with(("action", i))).collect();
        let focused = ui.memory(|m| m.focused());
        let seen = ui.rect_contains_pointer(rect)
            || menu
            || focused.is_some_and(|f| f == id || ids.contains(&f))
            || live_sound::focused(ui.ctx(), pic.id.user);
        let shown = crate::widgets::motion::toggled(ui.ctx(), id.with("actions"), seen);
        let mut x = rect.right() - edge;
        for (i, button) in list.into_iter().enumerate() {
            let Some((icon, name, tip, on)) = button else {
                continue;
            };
            let at = Rect::from_min_size(pos2(x - size, rect.top() + edge), Vec2::splat(size));
            x = at.left() - BUTTON_GAP;
            let response = ui.interact(at, ids[i], Sense::click());
            response.widget_info(|| {
                if i == 2 {
                    egui::WidgetInfo::selected(egui::Role::Button, true, on, name)
                } else {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, name)
                }
            });
            let response = response.on_hover_text(tip);
            if i == 2 && rect.width() >= SLIDER_FROM {
                let near = response.hovered() || response.has_focus();
                x = live_sound::beside(ui, app.call, pic.id.user, at, near, shown) - BUTTON_GAP;
            }
            // The own Live is a small preview: ending it is always at hand.
            let shown = if i == 3 { 1.0 } else { shown };
            if shown > 0.0 {
                let alpha = if response.hovered() || on { 0.82 } else { 0.62 };
                let radius = Theme::of(ui.ctx()).radius.sm;
                let painter = ui.painter();
                painter.rect_filled(at, corner(radius), pill(alpha).gamma_multiply(shown));
                let ink = match icon {
                    Icon::Stop => c.live,
                    _ if on && i == 2 => c.accent,
                    _ => Color32::WHITE,
                };
                icons::paint_centered(painter, icon, at, icons::MD, ink.gamma_multiply(shown));
                common::focus_visible(ui, &response, at, radius);
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let open = i == 0 && (response.clicked() || body.secondary_clicked());
            match (i, other) {
                (0, Some(p)) if open => open_menu(ui.ctx(), p.id, at),
                (0, Some(_)) => {}
                (0, None) => {
                    if open {
                        toggle_picture_menu(ui.ctx(), pic.id, false);
                    }
                    out.act = picture_menu(ui, pic, at, false).or(out.act);
                }
                (1, _) if response.clicked() => out.fullscreen = true,
                (2, _) if response.clicked() => sound.toggle(ui.ctx(), app.call),
                (3, _) if response.clicked() => out.act = Some(Act::EndLive),
                _ => {}
            }
        }
        x
    }
}

/// "Zuschauen" on a Live that does not play here. The whole picture is the
/// button; this only says so.
fn to_watch(ui: &Ui, painter: &Painter, rect: Rect, small: bool, hovered: bool) {
    watch_sign(ui, painter, rect, texts::watch_watch(), small, hovered);
}

/// The words of [`to_watch`] in the middle of `rect`, or only the eye where
/// they have no room.
pub fn watch_sign(ui: &Ui, painter: &Painter, rect: Rect, words: &str, small: bool, hovered: bool) {
    let theme = Theme::of(ui.ctx());
    if small {
        let at = Rect::from_center_size(rect.center() - vec2(0.0, 8.0), Vec2::splat(BUTTON));
        let fill = pill(if hovered { 0.82 } else { 0.62 });
        painter.circle_filled(at.center(), BUTTON / 2.0, fill);
        icons::paint_centered(painter, Icon::Eye, at, icons::MD, Color32::WHITE);
        return;
    }
    let ink = theme.c.accent_ink;
    let label = Block::single(ui, words, text::UI.weight(600.0), ink);
    let size = vec2(14.0 + icons::MD + 8.0 + label.width() + 14.0, 36.0);
    let button = Rect::from_center_size(rect.center(), size);
    let rest = theme.accent_fill();
    let fill = if hovered {
        rest.map(|c| crate::theme::brightness(c, 1.07))
    } else {
        rest
    };
    fill.paint(painter, button, corner(theme.radius.sm), Stroke::NONE);
    let y = button.center().y;
    let x = button.left() + 14.0;
    icons::paint(
        painter,
        Icon::Eye,
        pos2(x, y - icons::MD / 2.0),
        icons::MD,
        ink,
    );
    common::paint_mid(painter, &label, x + icons::MD + 8.0, y);
}

/// The picture plays in a window of its own; the tile says so.
fn in_own_window(ui: &mut Ui, painter: &Painter, pic: &Picture, rect: Rect, small: bool) {
    let color = Color32::from_white_alpha(184);
    let words = line(
        ui,
        texts::tile_in_window(),
        text::META,
        color,
        rect.width() - 2.0 * EDGE,
    );
    let button = if small { 0.0 } else { 8.0 + BUTTON };
    let top = rect.center().y - (words.height() + button) / 2.0;
    let at = pos2(rect.center().x - words.width() / 2.0, top);
    words.paint(painter, at);
    let id = picture_id(pic.id).with("in-window");
    let said = ui.interact(Rect::from_min_size(at, words.size()), id, Sense::hover());
    crate::widgets::announce(&said, egui::Role::Label, texts::tile_in_window());
    if small {
        return;
    }
    let close = crate::widgets::Button::new(texts::tile_close_window()).small();
    let width = close.natural_width(ui);
    let at = pos2(rect.center().x - width / 2.0, top + words.height() + 8.0);
    let at = Rect::from_min_size(at, vec2(width, BUTTON));
    if ui.put(at, close).clicked()
        && let Some(key) = pic.key
    {
        window::close(ui.ctx(), key);
    }
}

/// On the own Live, top left: what becomes of its sound, and that who has
/// not joined sees a picture of it (GEL-222). Returns where they end.
fn own_tags(ui: &mut Ui, app: &AppCtx, painter: &Painter, id: Id, rect: Rect, small: bool) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut tags = Vec::new();
    let sound = app.call.with_state(|s| s.live_sound.clone());
    if let Some(notice) = live_sound_notice(&sound) {
        tags.push(if matches!(sound, gelabber_call::LiveSound::Sharing) {
            (Icon::Speaker, c.text, texts::tile_with_sound(), notice)
        } else {
            // Sound that should go out and does not: noticed, no alarm.
            let word = texts::tile_without_sound();
            (Icon::SpeakerOff, c.warning, word, notice)
        });
    }
    if prefs::get(ui.ctx()).live_preview {
        let words = texts::live_preview_visible();
        tags.push((Icon::Eye, c.text, words, words.to_owned()));
    }
    let edge = if small { 4.0 } else { EDGE };
    let mut left = rect.left() + edge;
    let mut bottom = rect.top();
    for (icon, color, word, notice) in tags {
        let room = rect.right() - left - 140.0;
        // On the small preview only the icons.
        let word = (!small).then(|| line(ui, word, text::META, c.text, room.max(1.0)));
        let word_w = word.as_ref().map_or(0.0, |word| 4.0 + word.width());
        let size = vec2(6.0 + 12.0 + word_w + 6.0, text::META.line_px() + 4.0);
        let chip = Rect::from_min_size(pos2(left, rect.top() + edge), size);
        painter.rect_filled(chip, corner(theme.radius.xs), c.bg.gamma_multiply(0.82));
        let at = pos2(chip.left() + 6.0, chip.center().y - 6.0);
        icons::paint(painter, icon, at, 12.0, color);
        if let Some(word) = word {
            word.paint(painter, pos2(chip.left() + 22.0, chip.top() + 2.0));
        }
        ui.interact(chip, id.with(("live-tag", icon as usize)), Sense::hover())
            .on_hover_text(&notice)
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &notice));
        left = chip.right() + 4.0;
        bottom = chip.bottom() + 6.0;
    }
    bottom
}

fn picture_menu_id() -> Id {
    Id::unique("gelabber-voice-picture-menu")
}

/// Whose picture's menu is open, and whether from the full screen's bar.
fn picture_menu_open(ctx: &egui::Context) -> Option<(stage::PicId, bool)> {
    ctx.data(|d| d.get_temp::<Option<(stage::PicId, bool)>>(picture_menu_id()))
        .flatten()
}

/// Opens or closes the menu of `pic`.
pub(super) fn toggle_picture_menu(ctx: &egui::Context, pic: stage::PicId, bar: bool) {
    let open = picture_menu_open(ctx) == Some((pic, bar));
    ctx.data_mut(|d| d.insert_temp(picture_menu_id(), (!open).then_some((pic, bar))));
}

/// So wide the answers to "Bei schlechter Verbindung" stand in one row.
const PICTURE_MENU: f32 = 320.0;

/// The "…" of a picture: on someone's Live what gives way on a bad
/// connection (GEL-32), on every picture a window of its own, and last what
/// ends it here. Over the button in the full screen's `bar`, else under it.
pub(super) fn picture_menu(ui: &mut Ui, pic: &Picture, anchor: Rect, bar: bool) -> Option<Act> {
    let ctx = ui.ctx().clone();
    if picture_menu_open(&ctx) != Some((pic.id, bar)) {
        return None;
    }
    let popover = Popover::new(("voice-picture-menu", pic.id.user, bar), anchor)
        .align_end()
        .min_width(PICTURE_MENU)
        .max_width(PICTURE_MENU);
    let popover = if bar { popover.above() } else { popover };
    let shown = popover.show(&ctx, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut chosen = None;
        if pic.watched_live() {
            chosen = weak_connection(ui, pic);
            menu::rule(ui);
        }
        if let Some(key) = pic.key.filter(|_| !pic.own)
            && menu::action(ui, Icon::External, window_label(ui.ctx(), key), false)
        {
            chosen = Some(Act::Window);
        }
        if pic.watched_live() && menu::action(ui, Icon::EyeOff, texts::tile_stop_watching(), false)
        {
            chosen = Some(Act::Watch(false));
        }
        if pic.own
            && pic.id.kind == Kind::Live
            && menu::action(ui, Icon::Stop, texts::live_end(), true)
        {
            chosen = Some(Act::EndLive);
        }
        chosen
    });
    let chosen = shown.flatten();
    if shown.is_none() || chosen.is_some() {
        ctx.data_mut(|d| {
            d.insert_temp::<Option<(stage::PicId, bool)>>(picture_menu_id(), None);
        });
    }
    chosen
}

/// "Bei schlechter Verbindung" and its three answers beside each other.
fn weak_connection(ui: &mut Ui, pic: &Picture) -> Option<Act> {
    let c = Theme::of(ui.ctx()).c;
    let title = Block::single(ui, texts::view_quality(), text::META, c.muted);
    let size = vec2(ui.available_width(), title.height() + 2.0 * space::S1);
    let (row, heading) = ui.allocate_exact_size(size, Sense::hover());
    title.paint(ui.painter(), row.min + vec2(space::S2, space::S1));
    crate::widgets::announce(&heading, egui::Role::Label, texts::view_quality());
    let choices = view_choices();
    let names = choices.map(|(_, name)| name);
    let now = choices.iter().position(|(mode, _)| *mode == pic.view_mode);
    let id = ("voice-view-mode", pic.id.user);
    let row = ui.horizontal(|ui| {
        ui.add_space(space::S2);
        controls::chips(ui, id, &names, now.unwrap_or(0), control::SM)
    });
    row.inner.map(|i| Act::Quality(choices[i].0))
}

/// No picture yet: the name, then a spinner and "Video wird geladen …",
/// after 8 s "Kein Bild empfangen". True once "Neu laden" was pressed.
fn placeholder(
    ui: &mut Ui,
    painter: &Painter,
    rect: Rect,
    wait_id: Id,
    label: &str,
    expected: bool,
    reload: bool,
) -> bool {
    let now = ui.input(|i| i.time);
    let since: f64 = ui
        .ctx()
        .data_mut(|d| *d.get_temp_mut_or_insert_with(wait_id, || now));
    let waited = now - since;
    let color = Color32::from_white_alpha(184);
    let room = rect.width() - 2.0 * EDGE;
    let middle = rect.center();
    let centred = |block: &Block, top: f32| {
        block.paint(painter, pos2(middle.x - block.width() / 2.0, top));
    };
    if !expected || waited < stage::FRAME_LOADING {
        let block = line(ui, label, text::UI, color, room);
        centred(&block, middle.y - block.height() / 2.0);
        if expected {
            let soon = std::time::Duration::from_millis(100);
            ui.ctx().request_repaint_after(soon);
        }
        return false;
    }
    if waited >= stage::FRAME_STALLED {
        let block = line(ui, texts::tile_no_picture(), text::UI, color, room);
        if !reload {
            centred(&block, middle.y - block.height() / 2.0);
            return false;
        }
        let top = middle.y - (block.height() + 8.0 + BUTTON) / 2.0;
        centred(&block, top);
        let button = crate::widgets::Button::new(texts::tile_reload()).small();
        let width = button.natural_width(ui);
        let at = pos2(middle.x - width / 2.0, top + block.height() + 8.0);
        let at = Rect::from_min_size(at, vec2(width, BUTTON));
        return ui.put(at, button).clicked();
    }
    let still = crate::theme::motion::reduced(ui.ctx());
    if still {
        let left = std::time::Duration::from_secs_f64(stage::FRAME_STALLED - waited);
        ui.ctx().request_repaint_after(left);
    } else {
        crate::widgets::motion::keep_moving(ui.ctx());
    }
    let block = line(ui, texts::tile_loading(), text::UI, color, room);
    let top = middle.y - (icons::MD + 8.0 + block.height()) / 2.0;
    let center = pos2(middle.x, top + 8.0);
    let dim = Color32::from_white_alpha(64);
    painter.circle_stroke(center, 7.0, Stroke::new(2.0, dim));
    let turn = if still { 0.0 } else { now as f32 / 0.9 };
    let start = turn.fract() * std::f32::consts::TAU;
    let arc = (0..=8).map(|k| {
        let angle = start + k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
        center + Vec2::angled(angle) * 7.0
    });
    let ink = Stroke::new(2.0, Color32::WHITE);
    painter.add(egui::Shape::line(arc.collect(), ink));
    centred(&block, top + icons::MD + 8.0);
    false
}

/// The dark pill of a caption `width` wide at the picture's bottom left.
fn caption(ui: &Ui, painter: &Painter, rect: Rect, width: f32, small: bool) -> Rect {
    let theme = Theme::of(ui.ctx());
    let (edge, height) = if small { (4.0, 24.0) } else { (EDGE, 28.0) };
    let min = pos2(rect.left() + edge, rect.bottom() - edge - height);
    let at = Rect::from_min_size(min, vec2(width, height));
    painter.rect_filled(at, corner(theme.radius.sm), pill(0.62));
    at
}

fn caption_style(small: bool) -> TextStyle {
    if small {
        text::META.weight(600.0)
    } else {
        text::UI.weight(600.0)
    }
}

/// The name on a camera, after the marks of a closed microphone or headset.
fn name_pill(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    pic: &Picture,
    person: Option<&Person>,
    small: bool,
) {
    let pad = 8.0;
    let marks_w = person
        .filter(|p| has_marks(ui.ctx(), p))
        .map_or(0.0, |p| marks_width(ui, p) + 6.0);
    let room = rect.width() - 2.0 * EDGE - 2.0 * pad - marks_w;
    let white = Color32::WHITE;
    let name = line(ui, &pic.label, caption_style(small), white, room.max(1.0));
    let at = caption(ui, painter, rect, 2.0 * pad + marks_w + name.width(), small);
    let y = at.center().y;
    if let Some(p) = person.filter(|_| marks_w > 0.0) {
        marks(ui, painter, at.left() + pad, y, p);
    }
    common::paint_mid(painter, &name, at.left() + pad + marks_w, y);
    if let Some(p) = person {
        let id = picture_id(pic.id).with("name");
        let said = ui.interact(at, id, Sense::hover());
        let words = texts::place_state(&pic.label, &p.status());
        crate::widgets::announce(&said, egui::Role::Label, &words);
    }
}

/// A Live's caption: LIVE, whose it is and how many watch it. The count is
/// a button that opens the list of watchers; a small picture has it only on
/// the own Live, in place of the name.
fn live_caption(
    ui: &mut Ui,
    painter: &Painter,
    rect: Rect,
    pic: &Picture,
    person: Option<&Person>,
    small: bool,
    count: Option<usize>,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let white = Color32::WHITE;
    let (pad, gap) = (6.0, 6.0);
    let style = caption_style(small);
    let badge = Block::single(ui, "LIVE", text::CAPS, c.on_live);
    let badge_w = badge.width() + 10.0;
    let count = count.filter(|_| !small || pic.own);
    let number = count.map(|n| {
        let number = gelabber_i18n::intl::count(n as u64);
        (n, Block::single(ui, &number, style, white))
    });
    // The eye and the number, as wide as a finger at least.
    let count_w = |number: &Block| (8.0 + 14.0 + 4.0 + number.width() + 4.0).max(24.0);
    let counted = number.as_ref().map_or(0.0, |(_, number)| count_w(number));
    let name = match person {
        Some(p) if p.me => texts::people_you(&p.name),
        Some(p) => p.name.clone(),
        None => texts::people_member().to_owned(),
    };
    let named = !(small && pic.own);
    let room = rect.width() - 2.0 * EDGE - 2.0 * pad - badge_w - gap - counted;
    let name = named.then(|| line(ui, &name, style, white, room.max(1.0)));
    let name_w = name.as_ref().map_or(0.0, |name| gap + name.width());
    let width = 2.0 * pad + badge_w + name_w + counted;
    let at = caption(ui, painter, rect, width, small);
    let y = at.center().y;
    let tag = Rect::from_min_size(
        pos2(at.left() + pad, y - (badge.height() + 2.0) / 2.0),
        vec2(badge_w, badge.height() + 2.0),
    );
    painter.rect_filled(tag, corner(theme.radius.xs), c.live);
    badge.paint(painter, tag.min + vec2(5.0, 1.0));
    if let Some(name) = &name {
        common::paint_mid(painter, name, tag.right() + gap, y);
    }
    let Some((n, number)) = number else { return };
    let button = Rect::from_min_max(pos2(at.right() - pad - counted, at.top()), at.max);
    let owner = pic.id.user;
    let id = Id::unique(("voice-live-count", owner));
    let response = ui.interact(button, id, Sense::click());
    let said = super::watchers::count_label(n);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
    let lit = response.hovered() || super::watchers::is_open(ui.ctx(), owner);
    let ink = if lit { c.live_text } else { white };
    let eye = pos2(button.left() + 8.0, y - 7.0);
    icons::paint(painter, Icon::Eye, eye, icons::SM, ink);
    common::paint_mid(painter, &number, eye.x + icons::SM + 4.0, y);
    common::focus_visible(ui, &response, button, theme.radius.sm);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        super::watchers::toggle(ui.ctx(), owner, button);
    } else {
        super::watchers::caption_drawn(ui.ctx(), owner, button);
    }
}
