//! One person or picture in a room (voice/Participant.tsx, VoiceTile.tsx,
//! room.css): the card with the avatar, the free seat, the chip in the
//! row of people without a camera, the person in Fokus's and Kino's row,
//! and a camera or Live on the stage with its name pill, Live badge and
//! hover actions.

use egui::{Color32, Id, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_call::Call;
use gelabber_i18n::voice as texts;
use uuid::Uuid;

use super::look::{self, MARK_ON_PICTURE, VIDEO_BG, pill};
use super::session::{Person, Picture, Room};
use super::stage::{self, Kind};
use super::video::{self, Fit};
use super::zoom::Zoom;
use super::{levels, live_sound, picture_hint, picture_stats, volume, window, zoom};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::prefs;
use crate::screens::shell::common::{self, line};
use crate::screens::shell::person_menu;
use crate::task::{Pending, poll};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{Popover, framed, snap};

/// The participant menu of `user` is open, anchored at this rect.
fn menu_id() -> Id {
    Id::unique("gelabber-voice-participant-menu")
}

pub fn open_menu(ctx: &egui::Context, user: Uuid, anchor: Rect) {
    ctx.data_mut(|d| d.insert_temp(menu_id(), Some((user, anchor))));
}

fn menu_open(ctx: &egui::Context, user: Uuid) -> bool {
    ctx.data(|d| d.get_temp::<Option<(Uuid, Rect)>>(menu_id()))
        .flatten()
        .is_some_and(|(u, _)| u == user)
}

/// The participant menu (`ParticipantMenu`): the name, the volume and
/// whether their camera shows; for a moderator who ranks above the person also
/// "Für alle stummschalten", "Für alle taub schalten", "Verschieben nach …"
/// with its channels, and "Trennen" (GEL-145); then the person menu
/// (GEL-313) under a rule. Width 288, padding 12,
/// under the "…" at its end.
pub fn participant_menu(ui: &mut Ui, app: &mut AppCtx, room: &Room) {
    let Some((user, anchor)) = ui
        .ctx()
        .data(|d| d.get_temp::<Option<(Uuid, Rect)>>(menu_id()))
        .flatten()
    else {
        return;
    };
    let Some(person) = room.person(user).cloned() else {
        close_menu(ui.ctx());
        return;
    };
    let destinations = move_destinations(ui.ctx(), app, room, user);
    // The person menu's entries below the card's own (GEL-313).
    let who = person_menu::Person::new(user, person.account.clone(), person_menu::Surface::Voice)
        .in_server(Some(room.server));
    let person_entries = person_menu::entries(ui.ctx(), app, &who);
    let call = app.call.clone();
    let shown = Popover::new(("voice-participant", user), anchor)
        .align_end()
        .min_width(288.0)
        .show(ui.ctx(), |ui| {
            let theme = Theme::of(ui.ctx());
            ui.set_width(288.0 - 18.0);
            ui.add_space(3.0);
            let inner = 288.0 - 2.0 - 24.0;
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
                ui.cursor().min + vec2(3.0, 0.0),
                vec2(inner, 800.0),
            )));
            let name = Block::wrapped(
                &child,
                &person.name,
                text::UI.weight(600.0),
                theme.c.text,
                inner,
            );
            let (r, _) = child.allocate_exact_size(vec2(inner, name.height()), Sense::hover());
            name.paint(child.painter(), r.min);
            child.add_space(10.0);
            volume::control(&mut child, &call, user);
            child.add_space(8.0);
            // A row of the menu: out to its edges, the label in line.
            let left = child.cursor().min.x - 12.0;
            let hidden = volume::level(child.ctx(), user).camera_hidden;
            let camera = super::chips::ghost_row(
                &mut child,
                if hidden {
                    texts::participant_show_camera()
                } else {
                    texts::participant_hide_camera()
                },
                left,
                inner + 24.0,
            );
            let mut chosen = camera.clicked().then_some(MenuChoice::HideCamera(!hidden));
            if person.moderate {
                let picked =
                    moderation_rows(&mut child, &person, destinations.as_deref(), left, inner);
                chosen = chosen.or(picked);
            }
            let picked = person_rows(&mut child, &person_entries, left, inner);
            chosen = chosen.or(picked);
            let used = child.min_rect();
            ui.allocate_exact_size(vec2(288.0 - 18.0, used.height() + 3.0), Sense::hover());
            chosen
        });
    let server = room.server;
    let close = match shown {
        None => true,
        Some(None) => false,
        Some(Some(MenuChoice::Person(act))) => {
            person_menu::run(ui.ctx(), app, &who, act);
            true
        }
        Some(Some(MenuChoice::HideCamera(hidden))) => {
            let ctx = ui.ctx();
            let level = volume::Level {
                camera_hidden: hidden,
                ..volume::level(ctx, user)
            };
            levels::set(ctx, &call, user, level);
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
            toggle_move_list(ui.ctx(), app, server, user);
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
        close_menu(ui.ctx());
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
    /// Hides their camera here or shows it again (GEL-180).
    HideCamera(bool),
    /// An entry of the person menu (GEL-313).
    Person(person_menu::Act),
    Mute(bool),
    Deafen(bool),
    /// Opens or closes the list of "Verschieben nach …".
    MoveList,
    Move(Uuid),
    Disconnect,
}

/// The moderator's rows (GEL-145) under a rule: mute and deafen for
/// everyone or their lifting, "Verschieben nach …" with the channels
/// (`None` while closed, empty while they load), "Trennen".
fn moderation_rows(
    ui: &mut Ui,
    person: &Person,
    destinations: Option<&[Destination]>,
    left: f32,
    inner: f32,
) -> Option<MenuChoice> {
    let theme = Theme::of(ui.ctx());
    let width = inner + 24.0;
    ui.add_space(4.0);
    let y = ui.cursor().min.y;
    crate::widgets::rule_h(ui.painter(), theme.c.border, left..=left + width, y);
    ui.add_space(5.0);
    let mut chosen = None;
    // The channels stand in from the rows they belong to.
    let mut row = |ui: &mut Ui, label: &str, choice: MenuChoice, indent: f32| {
        if super::chips::ghost_row(ui, label, left + indent, width - indent).clicked() {
            chosen = Some(choice);
        }
    };
    if person.moderator_muted {
        row(
            ui,
            texts::participant_unmute_everyone(),
            MenuChoice::Mute(false),
            0.0,
        );
    } else {
        row(
            ui,
            texts::participant_mute_everyone(),
            MenuChoice::Mute(true),
            0.0,
        );
    }
    if person.moderator_deafened {
        row(
            ui,
            texts::participant_undeafen_everyone(),
            MenuChoice::Deafen(false),
            0.0,
        );
    } else {
        row(
            ui,
            texts::participant_deafen_everyone(),
            MenuChoice::Deafen(true),
            0.0,
        );
    }
    row(ui, texts::participant_move_to(), MenuChoice::MoveList, 0.0);
    match destinations {
        None => {}
        Some([Destination::Loading]) => note_row(ui, texts::participant_move_loading(), left),
        Some([]) => note_row(ui, texts::participant_move_none(), left),
        Some(list) => {
            for destination in list {
                if let Destination::Channel(id, name) = destination {
                    row(ui, name, MenuChoice::Move(*id), 12.0);
                }
            }
        }
    }
    row(
        ui,
        texts::participant_disconnect(),
        MenuChoice::Disconnect,
        0.0,
    );
    chosen
}

/// The person menu's entries (GEL-313) under a rule, a rule for each of
/// its separators.
fn person_rows(
    ui: &mut Ui,
    entries: &[person_menu::Entry],
    left: f32,
    inner: f32,
) -> Option<MenuChoice> {
    let theme = Theme::of(ui.ctx());
    let width = inner + 24.0;
    let rule = |ui: &mut Ui| {
        ui.add_space(4.0);
        let y = ui.cursor().min.y;
        crate::widgets::rule_h(ui.painter(), theme.c.border, left..=left + width, y);
        ui.add_space(5.0);
    };
    if !entries.is_empty() {
        rule(ui);
    }
    let mut chosen = None;
    for entry in entries {
        match entry {
            person_menu::Entry::Separator => rule(ui),
            person_menu::Entry::Act(act) => {
                if super::chips::ghost_row(ui, act.label(), left, width).clicked() {
                    chosen = Some(MenuChoice::Person(*act));
                }
            }
        }
    }
    chosen
}

/// A line of the menu that is no button: 32 high, the label muted.
fn note_row(ui: &mut Ui, label: &str, left: f32) {
    let theme = Theme::of(ui.ctx());
    let top = ui.cursor().min.y;
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 32.0), Sense::hover());
    let block = Block::single(ui, label, text::UI, theme.c.muted);
    common::paint_mid(ui.painter(), &block, left + 24.0, top + 16.0);
    let read = ui.interact(rect, Id::unique(("voice-menu-note", label)), Sense::hover());
    crate::widgets::announce(&read, egui::Role::Label, label);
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

/// The avatar as the "Profil von …" button (`.voice-room-avatar`).
fn avatar_button(ui: &mut Ui, app: &AppCtx, rect: Rect, id: Id, server: Uuid, p: &Person) {
    let hit = ui.interact(
        rect,
        id,
        if p.member {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if p.member && hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    hit.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            p.member,
            texts::participant_profile_label(&p.name),
        )
    });
    if hit.clicked() {
        open_profile(ui.ctx(), app, server, p);
    }
}

/// The "…" button (`IconButton xs`): 28×28, radius 5.
#[allow(clippy::too_many_arguments)]
fn more_button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    name: &str,
    visible: f32,
    on_picture: bool,
) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let label = texts::participant_options_label(name);
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let response = response.on_hover_text(&label);
    if visible <= 0.0 {
        return response;
    }
    let hovered = response.hovered();
    let (fill, fg) = if on_picture {
        (pill(if hovered { 0.82 } else { 0.62 }), Color32::WHITE)
    } else if hovered {
        (c.hover, c.text)
    } else {
        (Color32::TRANSPARENT, c.muted)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, corner(theme.radius.sm), fill.gamma_multiply(visible));
    icons::paint_centered(painter, Icon::More, rect, 16.0, fg.gamma_multiply(visible));
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// The marks in a card's corner: volume chip, local mute, then the voice
/// state icons, `speaker` with the green speaker (cards only); `mark` is
/// the colour of the closed mic and headset (pink on pictures).
#[allow(clippy::too_many_arguments)]
fn marks(
    ui: &Ui,
    painter: &Painter,
    x: f32,
    center_y: f32,
    p: &Person,
    color: Color32,
    mark: Color32,
    speaker: bool,
) -> f32 {
    let theme = Theme::of(ui.ctx());
    let mut x = x;
    let start = x;
    if !p.me {
        let lv = volume::level(ui.ctx(), p.id);
        if let Some(w) = volume::chip(ui, painter, x, center_y, lv) {
            x += w + 4.0;
        }
        if lv.muted {
            x += volume::muted_mark(painter, x, center_y, color) + 4.0;
        }
    }
    if speaker {
        look::state_icons(
            painter,
            &theme,
            pos2(x, center_y - 7.0),
            14.0,
            p,
            Some(theme.c.online),
            mark,
        );
        x += 30.0 + 4.0;
    } else if p.mic_off() || p.headset_off() {
        x = look::state_icons(
            painter,
            &theme,
            pos2(x, center_y - 7.0),
            14.0,
            p,
            None,
            mark,
        ) + 4.0;
    }
    (x - start - 4.0).max(0.0)
}

/// Whether `p` has marks on a picture or chip (`:has(...)`).
fn has_marks(ctx: &egui::Context, p: &Person) -> bool {
    let lv = volume::level(ctx, p.id);
    p.mic_off()
        || p.headset_off()
        || (!p.me && (lv.muted || (lv.volume - 1.0).abs() > f64::EPSILON))
}

/// A person card (`.voice-room-participant`, not staged): 16:10, the 64px
/// avatar with its connection dot, the name and the status line, the
/// marks top left, "…" top right on hover.
pub fn card(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Uuid, p: &Person) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let shown = snap(ui.ctx(), rect);
    let painter = ui.painter().clone();
    let id = Id::unique(("voice-card", p.id));
    let hover = ui.rect_contains_pointer(shown);
    let body = ui.interact(shown, id, Sense::click());
    // Who speaks is the avatar's ring and the status line; the border stays.
    painter.rect(
        shown,
        corner(theme.radius.lg),
        c.surface,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let inner_w = shown.width() - 2.0 - 24.0;
    let name_text = if p.me {
        texts::people_you(&p.name)
    } else {
        p.name.clone()
    };
    let name = Block::wrapped(ui, &name_text, text::UI.weight(600.0), c.text, inner_w);
    let status_color = if p.speaking { c.online_text } else { c.muted };
    let status = Block::wrapped(ui, &p.status(), text::META, status_color, inner_w);
    let content = 64.0 + 2.0 + 6.0 + name.height() + status.height();
    let inner_top = rect.top() + 1.0 + 14.0;
    let inner_h = rect.height() - 2.0 - 26.0;
    let top = inner_top + (inner_h - content) / 2.0;
    let cx = rect.center().x;
    let avatar = Rect::from_min_size(pos2(cx - 32.0, top), Vec2::splat(64.0));
    look::avatar(
        ui,
        app.images,
        avatar,
        Some(p.id),
        &p.account,
        p.avatar.as_deref(),
        20.0,
        c.surface,
        p.frame,
        p.speaking,
    );
    // The connection dot: 15px at 2 % from the corner, 2px surface ring.
    let dot = Rect::from_min_max(
        avatar.max - Vec2::splat(64.0 * 0.02 + 15.0),
        avatar.max - Vec2::splat(64.0 * 0.02),
    );
    painter.circle_filled(dot.center(), 7.5, c.surface);
    painter.circle_filled(dot.center(), 5.5, c.online);
    let ty = avatar.bottom() + 2.0 + 6.0;
    name.paint(&painter, pos2(cx - name.width() / 2.0, ty));
    status.paint(
        &painter,
        pos2(cx - status.width() / 2.0, ty + name.height()),
    );
    marks(
        ui,
        &painter,
        shown.left() + 1.0 + 8.0,
        shown.top() + 1.0 + 8.0 + 7.0,
        p,
        c.muted,
        c.muted,
        true,
    );
    avatar_button(ui, app, avatar, id.with("avatar"), server, p);
    if p.member && !p.me {
        let open = menu_open(ui.ctx(), p.id);
        let more = Rect::from_min_size(
            pos2(shown.right() - 1.0 - 6.0 - 28.0, shown.top() + 1.0 + 6.0),
            Vec2::splat(28.0),
        );
        let t = ui.ctx().animate_bool_with_time(
            id.with("more"),
            hover || open,
            crate::theme::motion::time(ui.ctx(), crate::theme::motion::FAST),
        );
        if more_button(ui, more, id.with("more-button"), &p.name, t, false).clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
        if body.secondary_clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
    }
}

/// A free seat (`.voice-room-seat`): a dashed 64px circle and "Beitreten".
/// Circle and label sit centred between a top padding of 14 and a bottom
/// one of 12. The whole seat is a way in for the pointer and lights up
/// under it; returns whether it was clicked. It takes no focus and has no
/// name: the keyboard and screen readers keep the one "Beitreten" button,
/// which up to four of the same name would only repeat.
pub fn seat(ui: &Ui, rect: Rect, id: Id) -> bool {
    let (diameter, top, bottom) = (64.0, 14.0, 12.0);
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let response = ui.interact(rect, id, Sense::CLICK);
    let hovered = response.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (ink, ring) = if hovered {
        (c.text, c.accent)
    } else {
        (c.subtle, c.border_strong)
    };
    let label = Block::single(ui, texts::room_join(), text::META, ink);
    let content = diameter + 6.0 + 2.0 + label.height();
    let y = rect.top() + top + (rect.height() - top - bottom - content) / 2.0;
    let r = diameter / 2.0;
    let center = pos2(rect.center().x, y + r);
    look::dashed_circle(ui.painter(), center, r, 1.5, ring);
    label.paint(
        ui.painter(),
        pos2(
            rect.center().x - label.width() / 2.0,
            y + diameter + 6.0 + 2.0,
        ),
    );
    response.clicked()
}

/// A chip's name, and under it that the person's camera is hidden here:
/// the only state a chip says in words (GEL-180).
fn chip_text(ui: &Ui, p: &Person) -> (Block, Option<Block>) {
    let c = Theme::of(ui.ctx()).c;
    let name = if p.me {
        texts::people_you(&p.name)
    } else {
        p.name.clone()
    };
    (
        Block::single(ui, &name, text::UI.weight(600.0), c.text),
        p.camera_hidden
            .then(|| Block::single(ui, &p.status(), text::META, c.muted)),
    )
}

/// The width of a chip in the row of people without a camera.
pub fn chip_width(ui: &Ui, p: &Person, open: bool) -> f32 {
    let (name, status) = chip_text(ui, p);
    let text_w = name.width().max(status.map_or(0.0, |s| s.width()));
    let marks_w = marks_width(ui, p);
    let base = 1.0 + 5.0 + 32.0 + 10.0 + text_w + 10.0 + marks_w + 14.0 + 1.0;
    if p.member && !p.me {
        // "…" pulls back 8px past the end; shut, its 1px border still
        // keeps 2px of it, after a gap the -10px margin takes back.
        base + if open { 10.0 + 28.0 - 8.0 } else { 2.0 - 8.0 }
    } else {
        base
    }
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

/// A chip (`.voice-stage-people > .voice-room-participant`): 44 high,
/// round, a 32px avatar, the name, its marks, "…" opening on hover.
pub fn chip(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Uuid, p: &Person) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let shown = snap(ui.ctx(), rect);
    let painter = ui.painter().clone();
    let id = Id::unique(("voice-chip", p.id));
    let body = ui.interact(shown, id, Sense::click());
    painter.rect(
        shown,
        corner(theme.radius.full),
        c.surface,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let cy = shown.center().y;
    let avatar = Rect::from_min_size(pos2(shown.left() + 1.0 + 5.0, cy - 16.0), Vec2::splat(32.0));
    look::avatar(
        ui,
        app.images,
        avatar,
        Some(p.id),
        &p.account,
        p.avatar.as_deref(),
        13.0,
        c.surface,
        p.frame,
        p.speaking,
    );
    avatar_button(ui, app, avatar, id.with("avatar"), server, p);
    let (name, status) = chip_text(ui, p);
    let x = avatar.right() + 10.0;
    let mut text_w = name.width();
    if let Some(status) = status {
        let top = cy - (name.height() + status.height()) / 2.0;
        name.paint(&painter, pos2(x, top));
        status.paint(&painter, pos2(x, top + name.height()));
        text_w = text_w.max(status.width());
        let at = Rect::from_min_size(pos2(x, top + name.height()), status.size());
        ui.interact(at, id.with("status"), Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, p.status()));
    } else {
        common::paint_mid(&painter, &name, x, cy);
    }
    let mx = x + text_w + 10.0;
    if has_marks(ui.ctx(), p) {
        marks(ui, &painter, mx, cy, p, c.muted, c.muted, false);
    }
    if p.member && !p.me {
        let open = menu_open(ui.ctx(), p.id);
        let hover = ui.rect_contains_pointer(shown) || open;
        let more = Rect::from_min_size(
            pos2(shown.right() - 1.0 - 14.0 + 8.0 - 28.0, cy - 14.0),
            Vec2::splat(28.0),
        );
        let t = if hover { 1.0 } else { 0.0 };
        if more_button(ui, more, id.with("more-button"), &p.name, t, false).clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
        if body.secondary_clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
    }
}

/// A person in Fokus's or Kino's row: a 40px avatar and the name on a
/// surface card (Kino: the panel at 92 % with a shadow). In Fokus the
/// avatar sits at the start, the name and one status line beside it: live,
/// else watching the Live in front (`watching`), else the camera hidden
/// here, else the state.
#[allow(clippy::too_many_arguments)]
pub fn strip_person(
    ui: &mut Ui,
    app: &mut AppCtx,
    rect: Rect,
    server: Uuid,
    p: &Person,
    kino: bool,
    opacity: f32,
    watching: bool,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    let id = Id::unique(("voice-strip-person", p.id));
    let body = ui.interact(rect, id, Sense::click());
    if opacity <= 0.0 {
        return;
    }
    let fill = if kino {
        let shadow = egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha((0.45 * 255.0 * opacity) as u8),
        };
        painter.add(shadow.as_shape(rect, corner(theme.radius.md)));
        c.panel.gamma_multiply(0.92)
    } else {
        c.surface
    };
    painter.rect_filled(rect, corner(theme.radius.md), fill.gamma_multiply(opacity));
    let name = if p.me { None } else { Some(p.name.as_str()) };
    let style = text::META.weight(600.0);
    let block = match name {
        Some(n) => line(ui, n, style, c.text, rect.width() - 16.0),
        None => text::Rich::new(style)
            .push(&p.name, style, c.text)
            .push(
                &format!(" {}", texts::participant_self()),
                style.weight(400.0),
                c.text.gamma_multiply(0.75),
            )
            .layout(ui),
    };
    let avatar = if kino {
        let content = 40.0 + 6.0 + block.height();
        let top = rect.top() + (rect.height() - content) / 2.0;
        Rect::from_min_size(pos2(rect.center().x - 20.0, top), Vec2::splat(40.0))
    } else {
        Rect::from_min_size(
            pos2(rect.left() + 14.0, rect.center().y - 20.0),
            Vec2::splat(40.0),
        )
    };
    look::avatar(
        ui,
        app.images,
        avatar,
        Some(p.id),
        &p.account,
        p.avatar.as_deref(),
        15.0,
        fill,
        p.frame,
        p.speaking,
    );
    if kino {
        block.paint(
            &painter,
            pos2(rect.center().x - block.width() / 2.0, avatar.bottom() + 6.0),
        );
    } else {
        strip_text(ui, &painter, rect, avatar, p, watching, opacity);
    }
    avatar_button(ui, app, avatar, id.with("avatar"), server, p);
    if has_marks(ui.ctx(), p) {
        marks(
            ui,
            &painter,
            rect.left() + 6.0,
            rect.top() + 6.0 + 7.0,
            p,
            c.muted,
            MARK_ON_PICTURE,
            false,
        );
    }
    if p.member && !p.me {
        let more = Rect::from_min_size(
            pos2(rect.right() - 4.0 - 28.0, rect.top() + 4.0),
            Vec2::splat(28.0),
        );
        let open = menu_open(ui.ctx(), p.id);
        let t = if ui.rect_contains_pointer(rect) || open {
            opacity
        } else {
            0.0
        };
        if more_button(ui, more, id.with("more-button"), &p.name, t, false).clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
        if body.secondary_clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
    }
}

/// Fokus's row beside the avatar: the name (meta 600, "(du)" at 400 and
/// 75 %), under it one status line (meta) with its 12px icon: "Du bist
/// live" / "Ist live" in the Live text colour, else "Schaut zu" or "Kamera
/// ausgeblendet" muted, else the state, green while speaking.
fn strip_text(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    avatar: Rect,
    p: &Person,
    watching: bool,
    opacity: f32,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let x = avatar.right() + 10.0;
    let max = (rect.right() - 14.0 - x).max(1.0);
    let styled = crate::name::Name::new(ui, &p.name_style, text::META.weight(600.0));
    let style = styled.text_style();
    let name = if p.me {
        text::Rich::new(style)
            .push(&p.name, style, c.text.gamma_multiply(opacity))
            .push(
                &format!(" {}", texts::participant_self()),
                style.weight(400.0),
                c.text.gamma_multiply(0.75 * opacity),
            )
            .layout(ui)
    } else {
        styled.line(ui, &p.name, c.text.gamma_multiply(opacity), max)
    };
    let (icon, words, color) = if p.live {
        (
            Some(Icon::Live),
            if p.me {
                texts::live_you_are_live()
            } else {
                texts::strip_is_live()
            },
            c.live_text,
        )
    } else if watching {
        (Some(Icon::Eye), texts::strip_watching(), c.muted)
    } else if p.camera_hidden {
        (None, texts::room_camera_hidden(), c.muted)
    } else if p.speaking {
        (None, p.state(), c.online_text)
    } else {
        (None, p.state(), c.muted)
    };
    let color = color.gamma_multiply(opacity);
    let icon_w = if icon.is_some() { 12.0 + 4.0 } else { 0.0 };
    let status = line(ui, words, text::META, color, (max - icon_w).max(1.0));
    let top = rect.center().y - (name.height() + status.height()) / 2.0;
    name.paint(painter, pos2(x, top));
    let cy = top + name.height() + status.height() / 2.0;
    if let Some(icon) = icon {
        icons::paint(painter, icon, pos2(x, cy - 6.0), 12.0, color);
    }
    common::paint_mid(painter, &status, x + icon_w, cy);
    let line_rect = Rect::from_min_size(
        pos2(x, cy - status.height() / 2.0),
        vec2(icon_w + status.width(), status.height()),
    );
    ui.interact(
        line_rect,
        Id::unique(("voice-strip-status", p.id)),
        Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words));
}

/// How far a seat's cushion reaches past the avatar on it.
const CUSHION: f32 = 7.0;

/// A row of the room view's list (`.voice-seat-list`): the avatar at 36px,
/// the name and the state beside it, then the marks and "…" at the end.
pub fn seat_row(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Uuid, p: &Person) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let shown = snap(ui.ctx(), rect);
    let painter = ui.painter().clone();
    let id = Id::unique(("voice-seat-row", p.id));
    let body = ui.interact(shown, id, Sense::click());
    let cy = shown.center().y;
    let avatar = Rect::from_min_size(
        pos2(shown.left() + 4.0, cy - ROW_AVATAR / 2.0),
        Vec2::splat(ROW_AVATAR),
    );
    look::avatar(
        ui,
        app.images,
        avatar,
        Some(p.id),
        &p.account,
        p.avatar.as_deref(),
        14.0,
        c.bg,
        p.frame,
        p.speaking,
    );
    avatar_button(ui, app, avatar, room_avatar_id(p.id), server, p);
    let more = Rect::from_min_size(
        pos2(shown.right() - 8.0 - 28.0, cy - 14.0),
        Vec2::splat(28.0),
    );
    let marks_w = marks_width(ui, p);
    let marks_x = more.left() - 12.0 - marks_w;
    let x = avatar.right() + 12.0;
    let name = if p.me {
        texts::people_you(&p.name)
    } else {
        p.name.clone()
    };
    let text_w = (marks_x - 12.0 - x).max(0.0);
    let name = crate::name::Name::new(ui, &p.name_style, text::UI.weight(600.0))
        .line(ui, &name, c.text, text_w);
    let color = if p.speaking { c.online_text } else { c.muted };
    let state = p.status();
    let status = line(ui, &state, text::META, color, text_w);
    let top = cy - (name.height() + status.height()) / 2.0;
    name.paint(&painter, pos2(x, top));
    let at = pos2(x, top + name.height());
    status.paint(&painter, at);
    ui.interact(
        Rect::from_min_size(at, status.size()),
        id.with("status"),
        Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &state));
    if has_marks(ui.ctx(), p) {
        marks(ui, &painter, marks_x, cy, p, c.muted, c.muted, false);
    }
    if p.member && !p.me {
        let lit = menu_open(ui.ctx(), p.id) || ui.rect_contains_pointer(shown);
        let visible = if lit { 1.0 } else { 0.0 };
        if more_button(ui, more, id.with("more-button"), &p.name, visible, false).clicked()
            || body.secondary_clicked()
        {
            open_menu(ui.ctx(), p.id, more);
        }
    }
}

/// The avatar in a row of the room view's list.
pub const ROW_AVATAR: f32 = 36.0;

/// Someone's avatar in the room view, where the focus goes after they took
/// a seat.
pub fn room_avatar_id(user: Uuid) -> Id {
    Id::unique(("voice-room-avatar", user))
}

/// A person on the people stage (`Participant fill`, a call of two or more
/// without pictures): radius 10, the avatar a third of the tile's height
/// with a 3px ring 2px out while speaking, the name 16/600 and the state
/// 13px under it, the voice mark in the top left corner (10px in, 16px;
/// speaking the green speaker), "…" top right on hover. Under 180px high
/// the name is 12px, the state line goes and the mark is 13px at 7px.
/// `on_seat`: on a seat of the room view (`.voice-seats`, GEL-205), without
/// the tile's card, the avatar on a cushion and the name 13px.
pub fn person_tile(
    ui: &mut Ui,
    app: &mut AppCtx,
    rect: Rect,
    server: Uuid,
    p: &Person,
    on_seat: bool,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let shown = snap(ui.ctx(), rect);
    let painter = ui.painter().clone();
    let id = Id::unique(("voice-person-tile", p.id));
    let hover = ui.rect_contains_pointer(shown);
    let body = ui.interact(shown, id, Sense::click());
    if !on_seat {
        painter.rect(
            shown,
            corner(10.0),
            c.surface,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
    }
    let (diameter, small) = if on_seat {
        (stage::seat_avatar(shown.height()), true)
    } else {
        stage::person_tile(shown.height())
    };
    // The text column: 90 % of the padding box (padding 12, border 1).
    let pad = if on_seat { 6.0 } else { 1.0 + 12.0 };
    let inner_w = shown.width() - 2.0 * pad;
    let text_w = if on_seat { inner_w } else { inner_w * 0.9 };
    let name_text = if p.me {
        texts::people_you(&p.name)
    } else {
        p.name.clone()
    };
    let name_size = match (on_seat, small) {
        (true, _) => 13.0,
        (false, true) => 12.0,
        (false, false) => 16.0,
    };
    let name_style = TextStyle::new(name_size, 600.0, 1.3);
    let name =
        crate::name::Name::new(ui, &p.name_style, name_style).line(ui, &name_text, c.text, text_w);
    let status = (!small).then(|| {
        let color = if p.speaking { c.online_text } else { c.muted };
        line(
            ui,
            &p.status(),
            TextStyle::new(13.0, 400.0, 1.3),
            color,
            text_w,
        )
    });
    // `gap: 4px` (0 small) and the text's `margin-top: 10px` (8 small).
    let gap = match (on_seat, small) {
        (true, _) => 12.0,
        (false, true) => 8.0,
        (false, false) => 4.0 + 10.0,
    };
    let content = diameter + gap + name.height() + status.as_ref().map_or(0.0, |s| s.height());
    let inner_top = shown.top() + pad;
    let inner_h = shown.height() - 2.0 * pad;
    let top = (inner_top + (inner_h - content) / 2.0).round();
    let cx = shown.center().x;
    let avatar = Rect::from_min_size(pos2(cx - diameter / 2.0, top), Vec2::splat(diameter));
    let clip = ui.painter().with_clip_rect(if on_seat {
        painter.clip_rect()
    } else {
        shown.shrink(1.0)
    });
    if on_seat {
        painter.circle_filled(avatar.center(), diameter / 2.0 + CUSHION, c.selected);
    }
    if p.speaking {
        // `outline: 3px solid var(--lr-online); outline-offset: 2px`.
        clip.circle_stroke(
            avatar.center(),
            diameter / 2.0 + 2.0 + 1.5,
            Stroke::new(3.0, c.speaking),
        );
    }
    let frame = p.frame.filter(|_| !p.speaking);
    framed(ui, avatar, frame, c.surface, || {
        common::avatar(
            ui,
            app.images,
            avatar,
            Some(p.id),
            &p.account,
            p.avatar.as_deref(),
            (diameter * 0.38).round(),
            1.0,
            c.surface,
        );
    });
    let ty = avatar.bottom() + gap;
    let name_at = pos2(cx - name.width() / 2.0, ty);
    name.paint(&clip, name_at);
    if let Some(status) = &status {
        status.paint(&clip, pos2(cx - status.width() / 2.0, ty + name.height()));
    }
    // The state is said to a screen reader, on a small tile too, where it
    // is not drawn (`.is-small .voice-room-participant-status`).
    let status_rect = match &status {
        Some(s) => Rect::from_min_size(pos2(cx - s.width() / 2.0, ty + name.height()), s.size()),
        None => Rect::from_min_size(pos2(name_at.x, ty + name.height()), vec2(name.width(), 1.0)),
    };
    let status_text = p.status();
    ui.interact(status_rect, id.with("status"), Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &status_text));
    // The marks: a changed volume, the local mute, then the voice state.
    let (inset, icon) = if small { (7.0, 13.0) } else { (10.0, 16.0) };
    let cy = shown.top() + 1.0 + inset + icon / 2.0;
    let mut x = shown.left() + 1.0 + inset;
    if !p.me {
        let lv = volume::level(ui.ctx(), p.id);
        if let Some(w) = volume::chip(ui, &painter, x, cy, lv) {
            x += w + 4.0;
        }
        if lv.muted {
            x += volume::muted_mark(&painter, x, cy, c.muted) + 4.0;
        }
    }
    look::state_icons(
        &painter,
        &theme,
        pos2(x, cy - icon / 2.0),
        icon,
        p,
        p.speaking.then_some(c.online_text),
        c.muted,
    );
    let avatar_id = if on_seat {
        room_avatar_id(p.id)
    } else {
        id.with("avatar")
    };
    avatar_button(ui, app, avatar, avatar_id, server, p);
    // The name is the profile's button too (`.voice-room-profile-name`).
    if p.member {
        let hit = ui.interact(
            Rect::from_min_size(name_at, name.size()),
            id.with("name"),
            Sense::click(),
        );
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name_text));
        if hit.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if hit.clicked() {
            open_profile(ui.ctx(), app, server, p);
        }
    }
    if p.member && !p.me {
        let open = menu_open(ui.ctx(), p.id);
        let more = Rect::from_min_size(
            pos2(shown.right() - 1.0 - 6.0 - 28.0, shown.top() + 1.0 + 6.0),
            Vec2::splat(28.0),
        );
        let t = ui.ctx().animate_bool_with_time(
            id.with("more"),
            hover || open,
            crate::theme::motion::time(ui.ctx(), crate::theme::motion::FAST),
        );
        if more_button(ui, more, id.with("more-button"), &p.name, t, false).clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
        if body.secondary_clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
    }
}

/// What the own Live's tile says about its sound (`sourceProps` of the
/// desktop app); nothing while none is asked for.
pub fn live_sound_notice(sound: &gelabber_call::LiveSound) -> Option<String> {
    use gelabber_call::LiveSound;
    match sound {
        LiveSound::Off => None,
        LiveSound::Sharing => Some(texts::room_sound_sharing().into()),
        LiveSound::Silent(app) => Some(texts::room_sound_silent(app)),
        LiveSound::Unavailable(_) => Some(texts::room_sound_not_captured().into()),
        LiveSound::Ended => Some(texts::room_sound_ended().into()),
    }
}

/// A dark note over the picture's lower part (`.voice-fullscreen-error`).
fn tile_note(ui: &Ui, painter: &Painter, rect: Rect, text_s: &str, pad: Vec2, fill: Color32) {
    let width = rect.width() - 24.0;
    let block = Block::wrapped(
        ui,
        text_s,
        text::UI.line_height(1.4),
        Color32::WHITE,
        width - 2.0 * pad.x,
    );
    let h = block.height() + 2.0 * pad.y;
    let note = Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.bottom() - 28.0 - h),
        vec2(width, h),
    );
    painter.rect_filled(note, corner(6.0), fill);
    block.paint(painter, note.min + pad);
    ui.interact(
        note,
        Id::unique(("gelabber-tile-note", text_s)),
        Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text_s));
}

/// Where a picture sits on the stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Raster.
    Grid,
    /// Raster while the stage has the whole screen: nothing to pin there.
    FullGrid,
    /// Fokus's (or Kino's) picture in front.
    Focus,
    /// Fokus's row.
    Strip,
    /// Kino's front picture.
    KinoFocus,
    /// Kino's small pictures.
    KinoStrip,
    /// The floating view (floating.rs): a small picture off the stage, at
    /// the stage's frame rate, without the stage's pin and large view.
    Float,
}

impl Place {
    fn strip(self) -> bool {
        matches!(self, Self::Strip | Self::KinoStrip)
    }

    /// The labels and buttons of a small picture.
    fn small(self) -> bool {
        self.strip() || self == Self::Float
    }
}

/// What a picture's actions asked for.
#[derive(Default)]
pub struct PictureOut {
    pub select: bool,
    pub pin: bool,
    pub fullscreen: bool,
    pub watch: Option<bool>,
    /// "Bildqualität" chosen (GEL-32): sharp, smooth, or as sent (`None`).
    pub view_mode: Option<Option<bool>>,
}

/// A camera or Live on the stage (`VoiceTile` in `.voice-stage-item`).
/// `watchers`, on a Live of the channel's stage, is how many watch it: its
/// caption is then the LIVE badge, the name and that count, which opens
/// the list of watchers, and it has no Live tag.
#[allow(clippy::too_many_arguments)]
pub fn picture(
    ui: &mut Ui,
    app: &mut AppCtx,
    rect: Rect,
    pic: &Picture,
    person: Option<&Person>,
    place: Place,
    pinned: bool,
    awake: bool,
    opacity: f32,
    watchers: Option<usize>,
) -> PictureOut {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut out = PictureOut::default();
    let id = Id::unique(("voice-picture", pic.id.user, pic.id.kind == Kind::Live));
    let radius = match place {
        Place::KinoFocus => 0.0,
        Place::Strip | Place::KinoStrip | Place::Float => theme.radius.md,
        _ => theme.radius.lg,
    };
    let painter = ui.painter().clone();
    let in_window = pic.key.is_some_and(|k| window::is_open(ui.ctx(), k));
    // Someone else's watched Live in front can be zoomed (GEL-218); in a
    // window of its own it has a zoom of its own.
    let zoomable = pic.can_zoom() && matches!(place, Place::Focus | Place::KinoFocus) && !in_window;
    let mut zoomed = if zoomable {
        zoom::held(ui.ctx(), pic.id)
    } else {
        Zoom::WHOLE
    };
    let body = ui.interact(rect, id, zoom::sense(zoomed));
    let hover = ui.rect_contains_pointer(rect);
    if opacity <= 0.0 {
        return out;
    }
    if place == Place::KinoStrip {
        let shadow = egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha((0.45 * 255.0 * opacity) as u8),
        };
        painter.add(shadow.as_shape(rect, corner(radius)));
    }
    painter.rect_filled(rect, corner(radius), VIDEO_BG);
    let live = pic.id.kind == Kind::Live;
    let fit = if live || matches!(place, Place::Focus | Place::KinoFocus) {
        Fit::Contain
    } else {
        Fit::Cover
    };
    // Someone else's Live is watched by choice; until then, "Zuschauen".
    let needs_watch = live && !pic.own && !pic.watching;
    if in_window && let Some(key) = pic.key {
        window::retitle(ui.ctx(), key, &pic.label);
    }
    // The large view over the stage has the picture to itself: one ask
    // and one GPU copy, not a second at the tile's size under it. The
    // floating view shows off the stage, where no large view draws.
    let in_large_view = place != Place::Float && super::page::large_view(ui.ctx()) == Some(pic.id);
    let frame = pic
        .key
        .filter(|_| !in_window && !in_large_view)
        .and_then(|k| app.call.frame(k));
    let wait_id = id.with("waiting");
    if in_window {
        // The picture plays in its own window; the tile says so.
        let color = Color32::from_white_alpha((0.72 * 255.0) as u8);
        let words = Block::single(ui, texts::tile_in_window(), text::META, color);
        let label = texts::tile_close_window();
        let bw = Block::single(ui, label, text::UI.weight(600.0), Color32::WHITE).width() + 26.0;
        let total = words.height() + 8.0 + 32.0;
        let top = rect.center().y - total / 2.0;
        let at = pos2(rect.center().x - words.width() / 2.0, top);
        words.paint(&painter, at);
        ui.interact(
            Rect::from_min_size(at, words.size()),
            id.with("in-window"),
            Sense::hover(),
        )
        .widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, true, texts::tile_in_window())
        });
        let button = Rect::from_min_size(
            pos2(rect.center().x - bw / 2.0, top + words.height() + 8.0),
            vec2(bw, 32.0),
        );
        if ui
            .put(button, crate::widgets::Button::new(label).small())
            .clicked()
            && let Some(key) = pic.key
        {
            window::close(ui.ctx(), key);
        }
    }
    match (&frame, needs_watch || in_window || in_large_view) {
        (Some(frame), false) => {
            ui.ctx().data_mut(|d| d.remove::<f64>(wait_id));
            let fit = if zoomable {
                let whole = video::drawn_rect(rect, frame, Fit::Contain);
                zoomed = zoom::interact(ui, &body, whole, zoomed, &pic.label);
                Fit::Zoomed(zoomed)
            } else {
                fit
            };
            if let Some(key) = pic.key {
                let fps = if place.strip() { 15 } else { 30 };
                video::request_fit(ui, app.call, key, rect, Some(frame), fit, fps);
            }
            if !pic.own {
                video::received(ui, rect);
            }
            video::paint(
                ui,
                id.with("video"),
                rect,
                frame.clone(),
                fit,
                pic.mirror,
                radius,
            );
        }
        (_, true) if in_window || in_large_view => {}
        (_, true) => {
            let label = Block::single(
                ui,
                texts::watch_watch(),
                text::UI.weight(600.0),
                c.accent_ink,
            );
            let button = Rect::from_center_size(
                rect.center(),
                vec2(label.width() + 28.0, label.height() + 18.0),
            );
            let response = ui.interact(button, id.with("watch"), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, texts::watch_watch())
            });
            theme
                .accent_fill()
                .paint(&painter, button, corner(theme.radius.sm), Stroke::NONE);
            label.paint(&painter, pos2(button.left() + 14.0, button.top() + 9.0));
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                out.watch = Some(true);
            }
        }
        (None, false) => {
            if let Some(key) = pic.key {
                video::request(ui, app.call, key, rect, 30);
            }
            // A Live is watched again; nothing re-asks for a camera, so its
            // tile offers no "Neu laden".
            let reload = !matches!(pic.id.kind, Kind::Camera);
            if placeholder(
                ui,
                &painter,
                rect,
                wait_id,
                &pic.label,
                pic.key.is_some(),
                reload,
            ) {
                ui.ctx().data_mut(|d| d.remove::<f64>(wait_id));
                if let Some(key) = pic.key {
                    video::forget(ui.ctx(), app.call, key);
                }
                if live && !pic.own {
                    app.call.watch(pic.id.user, false);
                    app.call.watch(pic.id.user, true);
                }
            }
        }
    }
    let kino_focus = place == Place::KinoFocus;
    let mut corner_y = rect.top() + if kino_focus { 68.0 } else { 8.0 };
    if zoomable {
        if frame.is_some() {
            zoom::focus_ring(ui, &body, radius);
            if place == Place::Focus || awake {
                zoom::cursor(ui, &body, zoomed);
            }
            let at = if place == Place::KinoFocus {
                // Under Kino's way out and the name beside it.
                rect.min + vec2(16.0, 68.0)
            } else {
                zoom::label_place(rect)
            };
            zoom::label(ui, &body, at, &mut zoomed);
            if zoomed.zoomed() {
                corner_y = at.y + zoom::LABEL_HEIGHT + 6.0;
            }
        }
        zoom::hold(ui.ctx(), pic.id, zoomed);
    }
    // The speaking ring lies over the picture, under the labels.
    if pic.speaking {
        look::picture_speaking_edge(ui, &painter, rect, radius);
    }
    let strip = place.small();
    let float = place == Place::Float;
    // The Live badge, top left; beside it, on the own Live, what becomes of
    // its sound (`.voice-video-tags`). With the caption's badge only the
    // sound stays, in the badge's place.
    if live && !kino_focus {
        let style = TextStyle::new(11.0, 600.0, 1.3);
        let label = Block::single(ui, texts::live_badge(), style, c.on_live);
        let inset = if strip { 6.0 } else { 8.0 };
        let mut badge = Rect::from_min_size(
            rect.min + vec2(inset, inset),
            vec2(label.width() + 12.0, label.height() + 4.0),
        );
        // On the stage the caption has the badge, in the floating view
        // its bar.
        if watchers.is_none() && !float {
            painter.rect_filled(badge, corner(theme.radius.xs), c.live);
            label.paint(&painter, badge.min + vec2(6.0, 2.0));
            corner_y = badge.bottom() + 6.0;
        } else {
            badge.max.x = badge.min.x - 4.0;
        }
        // A tag beside the badge: an icon, its word where there is room, and
        // the full sentence for screen readers and on hover.
        let mut left = badge.right() + 4.0;
        let mut tag = |ui: &mut Ui, icon: Icon, color: Color32, word: &str, notice: &str| {
            let room = rect.right() - inset - left - 28.0;
            let word = (!strip).then(|| line(ui, word, style, c.text, room.max(1.0)));
            let word_w = word.as_ref().map_or(0.0, |w| 4.0 + w.width());
            let chip = Rect::from_min_size(
                pos2(left, badge.top()),
                vec2(6.0 + 12.0 + word_w + 6.0, badge.height()),
            );
            painter.rect_filled(chip, corner(theme.radius.xs), c.bg.gamma_multiply(0.82));
            let at = pos2(chip.left() + 6.0, chip.center().y - 6.0);
            icons::paint(&painter, icon, at, 12.0, color);
            if let Some(word) = word {
                word.paint(&painter, pos2(chip.left() + 22.0, badge.top() + 2.0));
            }
            ui.interact(chip, id.with(("live-tag", icon as usize)), Sense::hover())
                .on_hover_text(notice)
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, notice));
            left = chip.right() + 4.0;
            corner_y = chip.bottom() + 6.0;
        };
        let sound = (pic.own && !strip).then(|| app.call.with_state(|s| s.live_sound.clone()));
        if let Some(sound) = sound
            && let Some(notice) = live_sound_notice(&sound)
        {
            if matches!(sound, gelabber_call::LiveSound::Sharing) {
                tag(ui, Icon::Speaker, c.text, texts::tile_with_sound(), &notice);
            } else {
                // Sound that should go out and does not: noticed, no alarm.
                let word = texts::tile_without_sound();
                tag(ui, Icon::SpeakerOff, c.warning, word, &notice);
            }
        }
        // Who has not joined sees a picture of it (GEL-222).
        if pic.own && !float && prefs::get(ui.ctx()).live_preview {
            let words = texts::live_preview_visible();
            tag(ui, Icon::Eye, c.text, words, words);
        }
    }
    // The name pill, bottom left; a Live's caption on the channel's stage.
    // The floating view's bar says whose Live it is.
    if !kino_focus && !float {
        match watchers.filter(|_| live) {
            Some(count) => live_caption(ui, &painter, rect, pic, person, strip, Some(count)),
            None => name_pill(ui, &painter, rect, pic, person, strip, live),
        }
    }
    if pic.key.is_some_and(|k| window::failed(ui.ctx(), k)) {
        tile_note(
            ui,
            &painter,
            rect,
            window::failed_text(),
            vec2(10.0, 10.0),
            Color32::from_rgba_unmultiplied(22, 25, 27, 242),
        );
    }
    // "…" for someone else's camera.
    if !live
        && !kino_focus
        && let Some(p) = person.filter(|p| p.member && !p.me)
    {
        let inset = if strip { 4.0 } else { 10.0 };
        let more = Rect::from_min_size(
            rect.max - vec2(inset + 28.0, inset + 28.0),
            Vec2::splat(28.0),
        );
        let open = menu_open(ui.ctx(), p.id);
        let t = if hover || open { 1.0 } else { 0.0 };
        if more_button(ui, more, id.with("more"), &p.name, t, true).clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
        if body.secondary_clicked() {
            open_menu(ui.ctx(), p.id, more);
        }
    }
    // Hover actions, top right.
    let show_actions = hover || (kino_focus && awake);
    let actions_t = ui.ctx().animate_bool_with_time(
        id.with("actions"),
        show_actions,
        crate::theme::motion::time(ui.ctx(), crate::theme::motion::FAST),
    );
    let (size, gap, top, right) = match place {
        Place::KinoFocus => (34.0, 6.0, 12.0, 16.0),
        Place::Strip | Place::KinoStrip | Place::Float => (32.0, 2.0, 4.0, 4.0),
        _ => (32.0, 6.0, 10.0, 10.0),
    };
    let mut buttons: Vec<(Icon, &str, bool, u8)> = Vec::new();
    // `PictureMenu`: on a small picture only a watched Live has one.
    if pic.watched_live() || (frame.is_some() && !place.small()) {
        let open = view_open(ui.ctx()) == Some((pic.id, false));
        buttons.push((Icon::Gear, view_name(pic), open, 5));
    }
    if live && pic.watching {
        buttons.push((Icon::EyeOff, texts::tile_stop_watching(), false, 0));
    }
    // `LiveSoundAction`: this Live's sound; a small picture on the stage has
    // it in its menu only.
    let sound = live_sound::Sound::of(ui.ctx(), pic.id.user);
    if live && !pic.own && pic.watching && !place.strip() {
        buttons.push((sound.icon(), texts::live_sound_off(), sound.off(), 3));
    }
    // The pin and the large view are the stage's.
    if !matches!(place, Place::KinoFocus | Place::Float | Place::FullGrid) {
        buttons.push((Icon::Pin, texts::tile_pin(), pinned, 1));
    }
    if !float {
        buttons.push((Icon::Expand, texts::tile_fullscreen(), false, 2));
    }
    // "Weitere Aktionen": someone else's video, which can have a window;
    // the floating view offers the web's actions only.
    if !pic.own && pic.key.is_some() && !float {
        buttons.push((Icon::More, texts::tile_more_actions(), false, 4));
    }
    let mut x = rect.right() - right;
    // In the floating view along the bottom, away from the bar's
    // "Ausblenden" (`.live-float .voice-video-actions`).
    let y = if float {
        rect.bottom() - top - size
    } else {
        rect.top() + top
    };
    for (icon, label, pressed, action) in buttons.iter().rev() {
        let r = Rect::from_min_size(pos2(x - size, y), Vec2::splat(size));
        x -= size + gap;
        let response = ui.interact(r, id.with(("action", *action)), Sense::click());
        response.widget_info(|| match action {
            3 => egui::WidgetInfo::selected(egui::Role::Button, true, *pressed, *label),
            _ => egui::WidgetInfo::labeled(egui::Role::Button, true, *label),
        });
        let tip = match action {
            2 => texts::tile_fullscreen_title(),
            3 => sound.title(),
            _ => label,
        };
        let response = response.on_hover_text(tip);
        if actions_t > 0.0 {
            let alpha = if kino_focus {
                0.72
            } else if response.hovered() || *pressed {
                0.82
            } else {
                0.62
            };
            let rr = if kino_focus {
                theme.radius.md
            } else {
                theme.radius.sm
            };
            painter.rect_filled(
                r,
                corner(rr),
                pill(alpha).gamma_multiply(actions_t * opacity),
            );
            let fg = if *pressed { c.accent } else { Color32::WHITE };
            icons::paint_centered(
                &painter,
                *icon,
                r,
                16.0,
                fg.gamma_multiply(actions_t * opacity),
            );
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        if response.clicked() {
            match action {
                0 => out.watch = Some(false),
                1 => out.pin = true,
                3 => sound.toggle(ui.ctx(), app.call),
                4 => {
                    let open = more_open(ui.ctx()) == Some(pic.id);
                    set_more_open(ui.ctx(), (!open).then_some((pic.id, r)));
                }
                5 => toggle_view(ui.ctx(), pic.id, false),
                _ => out.fullscreen = true,
            }
        }
        if *action == 4 {
            tile_menu(ui, pic, r);
        }
        if *action == 5 {
            out.view_mode = view_menu(ui, app.call, pic, r, false).or(out.view_mode);
        }
    }
    let large = rect.width() >= picture_stats::LARGE || matches!(place, Place::Focus);
    if let Some(key) = pic.key.filter(|_| frame.is_some() && !place.small())
        && (large || kino_focus)
        && let Some(line) = picture_stats::Line::of(ui, app.call, key)
    {
        let left = rect.left() + if kino_focus { 16.0 } else { 8.0 };
        let buttons_bottom = rect.top() + top + size;
        if left + line.size().x + 8.0 > x && corner_y < buttons_bottom {
            corner_y = buttons_bottom + 8.0;
        }
        line.paint(ui, key, pos2(left, corner_y), opacity);
    }
    if !in_large_view {
        // Above the name, and in Kino above the small pictures.
        let (side, bottom) = match place {
            Place::KinoFocus => (16.0, stage::KINO_ABOVE_STRIP),
            Place::Strip | Place::KinoStrip => (6.0, 28.0),
            _ => (8.0, 44.0),
        };
        let area = Rect::from_min_max(rect.min + vec2(side, 0.0), rect.max - vec2(side, bottom));
        let owner = person.map_or(texts::people_someone(), |p| &p.name);
        picture_hint::show(ui, app.call, pic, owner, area);
    }
    // A press on the floating picture goes back to the call; no double
    // click to the large view there, as the first press leaves the view.
    if body.double_clicked() && !float {
        out.fullscreen = true;
    } else if body.clicked() {
        out.select = true;
    }
    if place == Place::Strip && hover {
        // `brightness(1.08)` on a selectable picture.
        painter.rect_filled(rect, corner(radius), Color32::from_white_alpha(5));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    out
}

fn more_id() -> Id {
    Id::unique("gelabber-voice-tile-menu")
}

fn more_open(ctx: &egui::Context) -> Option<stage::PicId> {
    ctx.data(|d| d.get_temp::<Option<(stage::PicId, Rect)>>(more_id()))
        .flatten()
        .map(|(id, _)| id)
}

fn set_more_open(ctx: &egui::Context, open: Option<(stage::PicId, Rect)>) {
    ctx.data_mut(|d| d.insert_temp(more_id(), open));
}

fn view_id() -> Id {
    Id::unique("gelabber-voice-view-menu")
}

pub(super) fn view_name(pic: &Picture) -> &'static str {
    if pic.watched_live() {
        texts::view_label()
    } else {
        texts::view_options()
    }
}

/// Whose picture's menu is open, and whether from the watch strip.
fn view_open(ctx: &egui::Context) -> Option<(stage::PicId, bool)> {
    ctx.data(|d| d.get_temp::<Option<(stage::PicId, bool)>>(view_id()))
        .flatten()
}

/// Opens or closes the menu of `pic`.
pub(super) fn toggle_view(ctx: &egui::Context, pic: stage::PicId, strip: bool) {
    let open = view_open(ctx) == Some((pic, strip));
    ctx.data_mut(|d| d.insert_temp(view_id(), (!open).then_some((pic, strip))));
}

pub(super) fn menu_title(ui: &mut Ui, label: &str, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    ui.add_space(8.0);
    let top = ui.cursor().min;
    crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
    let title = Block::single(ui, label, text::META.weight(600.0), c.muted);
    let (row, heading) =
        ui.allocate_exact_size(vec2(width, 11.0 + title.height() + 4.0), Sense::hover());
    heading.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, label));
    title.paint(ui.painter(), pos2(row.left() + 6.0, row.top() + 11.0));
}

/// The choices of `PictureMenu`: as sent, sharp text, smooth.
fn view_choices() -> [(Option<bool>, &'static str, &'static str); 3] {
    [
        (None, texts::view_auto(), texts::view_auto_hint()),
        (Some(true), texts::view_sharp(), texts::view_sharp_hint()),
        (Some(false), texts::view_smooth(), texts::view_smooth_hint()),
    ]
}

/// `PictureMenu`: on someone else's Live its sound (GEL-215), then
/// "Bildqualität" (GEL-32), "Wie gesendet", "Text scharf" or "Flüssig", each
/// with its hint, the chosen one checked; on every picture "Technische
/// Angaben".
/// Under the gear on the tile, over the button in the watch strip; returns
/// the choice once made.
pub(super) fn view_menu(
    ui: &mut Ui,
    call: &Call,
    pic: &Picture,
    anchor: Rect,
    strip: bool,
) -> Option<Option<bool>> {
    let ctx = ui.ctx().clone();
    if view_open(&ctx) != Some((pic.id, strip)) {
        return None;
    }
    // `.voice-share-menu`: 320 wide, the popover's padding and border inside.
    const WIDTH: f32 = 320.0;
    let popover = Popover::new(("voice-view-menu", pic.id.user, strip), anchor)
        .align_end()
        .scrolls()
        .min_width(WIDTH);
    let popover = if strip { popover.above() } else { popover };
    let shown = popover.show(&ctx, |ui| {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let width = WIDTH - 18.0;
        // `.voice-menu-item`: 8 by 10 padding, a 17px icon, a 10px gap.
        let text_x = 10.0 + 17.0 + 10.0;
        // `.voice-menu`: 2px between the entries.
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut chosen = None;
        if !pic.watched_live() {
            picture_stats::switch(ui, width, 0.0);
            return chosen;
        }
        live_sound::settings(ui, call, pic.id.user, width);
        menu_title(ui, texts::view_quality(), width);
        for (i, (mode, name, hint)) in view_choices().into_iter().enumerate() {
            let hint = Block::wrapped(ui, hint, text::META, c.muted, width - text_x - 10.0);
            let height = 8.0 + text::UI.line_px() + 2.0 + hint.height() + 8.0;
            let (row, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
            let checked = pic.view_mode == mode;
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::MenuItemRadio, true, checked, name)
            });
            if i == 0 {
                crate::widgets::popover::focus_first(&response);
            }
            if response.hovered() {
                ui.painter()
                    .rect_filled(row, corner(theme.radius.sm), c.hover);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            common::focus_visible(ui, &response, row, theme.radius.sm);
            let line_y = row.top() + 8.0 + text::UI.line_px() / 2.0;
            if checked {
                icons::paint(
                    ui.painter(),
                    Icon::Check,
                    pos2(row.left() + 10.0, line_y - 8.5),
                    17.0,
                    c.muted,
                );
            }
            let block = Block::single(ui, name, text::UI, c.text);
            common::paint_mid(ui.painter(), &block, row.left() + text_x, line_y);
            hint.paint(
                ui.painter(),
                pos2(
                    row.left() + text_x,
                    row.top() + 8.0 + text::UI.line_px() + 2.0,
                ),
            );
            if response.clicked() {
                chosen = Some(mode);
            }
            if i < 2 {
                ui.add_space(2.0);
            }
        }
        ui.add_space(4.0);
        let top = ui.cursor().min;
        crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
        ui.add_space(1.0 + 4.0);
        picture_stats::switch(ui, width, text_x - 10.0);
        chosen
    });
    match shown {
        Some(Some(mode)) => {
            ctx.data_mut(|d| d.insert_temp::<Option<(stage::PicId, bool)>>(view_id(), None));
            Some(mode)
        }
        Some(None) => None,
        None => {
            ctx.data_mut(|d| d.insert_temp::<Option<(stage::PicId, bool)>>(view_id(), None));
            None
        }
    }
}

/// `TileMenu` with `OwnWindow`: "Eigenes Fenster" or "Fenster schließen",
/// under the "…" at its end.
fn tile_menu(ui: &mut Ui, pic: &Picture, anchor: Rect) {
    let ctx = ui.ctx().clone();
    if more_open(&ctx) != Some(pic.id) {
        return;
    }
    let Some(key) = pic.key else { return };
    let open = window::is_open(&ctx, key);
    let label = if open {
        texts::tile_close_window()
    } else {
        texts::tile_own_window()
    };
    let shown = Popover::new(
        ("voice-tile-menu", pic.id.user, pic.id.kind == Kind::Live),
        anchor,
    )
    .align_end()
    .show(&ctx, |ui| {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let width = 180.0 - 18.0;
        let block = Block::single(ui, label, text::UI, c.text);
        let (rect, response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::MenuItemCheckBox, true, open, label)
        });
        crate::widgets::popover::focus_first(&response);
        if response.hovered() {
            ui.painter()
                .rect_filled(rect, corner(theme.radius.sm), c.hover);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        common::paint_mid(ui.painter(), &block, rect.left() + 10.0, rect.center().y);
        response.clicked()
    });
    match shown {
        Some(true) => {
            window::toggle(&ctx, key, &pic.label);
            set_more_open(&ctx, None);
        }
        Some(false) => {}
        None => set_more_open(&ctx, None),
    }
}

/// No picture yet: the label, then a spinner and "Video wird geladen …",
/// after 8 s "Kein Bild empfangen".
/// Returns true when "Neu laden" was pressed.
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
    let color = Color32::from_white_alpha((0.72 * 255.0) as u8);
    let style = text::UI;
    if !expected || waited < stage::FRAME_LOADING {
        let block = line(ui, label, style, color, rect.width() - 24.0);
        common::paint_mid(
            painter,
            &block,
            rect.center().x - block.width() / 2.0,
            rect.center().y,
        );
        if expected {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        return false;
    }
    let still = crate::theme::motion::reduced(ui.ctx());
    let text = if waited < stage::FRAME_STALLED {
        if still {
            let left = stage::FRAME_STALLED - waited;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(left));
        } else {
            ui.ctx().request_repaint();
        }
        texts::tile_loading()
    } else {
        texts::tile_no_picture()
    };
    let block = Block::single(ui, text, style, color);
    let stalled = waited >= stage::FRAME_STALLED;
    // A spinner above the words while loading, "Neu laden" under them after.
    let total = 16.0 + 8.0 + block.height();
    let top = rect.center().y - total / 2.0;
    if stalled && !reload {
        let at = rect.center() - block.size() / 2.0;
        block.paint(painter, at);
        return false;
    }
    if stalled {
        let words = rect.center().y - (block.height() + 8.0 + 32.0) / 2.0;
        block.paint(painter, pos2(rect.center().x - block.width() / 2.0, words));
        let label = Block::single(
            ui,
            texts::tile_reload(),
            text::UI.weight(600.0),
            Color32::WHITE,
        );
        let w = label.width() + 24.0 + 2.0;
        let button = Rect::from_min_size(
            pos2(rect.center().x - w / 2.0, words + block.height() + 8.0),
            vec2(w, 32.0),
        );
        return ui
            .put(
                button,
                crate::widgets::Button::new(texts::tile_reload()).small(),
            )
            .clicked();
    }
    {
        let center = pos2(rect.center().x, top + 8.0);
        painter.circle_stroke(center, 7.0, Stroke::new(2.0, Color32::from_white_alpha(64)));
        let turn = if still { 0.0 } else { now as f32 / 0.9 };
        let a = turn.fract() * std::f32::consts::TAU;
        let points: Vec<egui::Pos2> = (0..=8)
            .map(|k| {
                let t = a + k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                center + vec2(t.cos(), t.sin()) * 7.0
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.0, Color32::WHITE)));
    }
    block.paint(
        painter,
        pos2(rect.center().x - block.width() / 2.0, top + 24.0),
    );
    false
}

/// The label on a picture: marks, the name and " (du)" (400, 75 %) on a
/// dark pill; smaller in the rows.
fn name_pill(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    pic: &Picture,
    person: Option<&Person>,
    strip: bool,
    live: bool,
) {
    let theme = Theme::of(ui.ctx());
    let (style, pad_x, pad_y, inset, gap, radius) = if strip {
        (
            TextStyle::new(11.0, 600.0, 1.3),
            6.0,
            1.0,
            6.0,
            4.0,
            theme.radius.xs,
        )
    } else {
        (
            text::UI.weight(600.0),
            10.0,
            0.0,
            10.0,
            6.0,
            theme.radius.sm,
        )
    };
    let max_w = if strip {
        rect.width() - 12.0
    } else if live {
        rect.width() - 20.0
    } else {
        rect.width() - 58.0
    };
    let marks_w = match person {
        Some(p) if !live && has_marks(ui.ctx(), p) => marks_width(ui, p) + gap,
        _ => 0.0,
    };
    let label = if live || !pic.own {
        line(
            ui,
            &pic.label,
            style,
            Color32::WHITE,
            max_w - 2.0 * pad_x - marks_w,
        )
    } else {
        let own = format!(" {}", texts::participant_self());
        let name = pic.label.trim_end_matches(own.as_str());
        text::Rich::new(style)
            .push(name, style, Color32::WHITE)
            .push(&own, style.weight(400.0), Color32::from_white_alpha(191))
            .layout(ui)
    };
    let h = if strip {
        label.height() + 2.0 * pad_y
    } else {
        28.0
    };
    let w = (label.width() + marks_w + 2.0 * pad_x).min(max_w);
    let pill_rect = Rect::from_min_size(
        pos2(rect.left() + inset, rect.bottom() - inset - h),
        vec2(w, h),
    );
    painter.rect_filled(pill_rect, corner(radius), pill(0.62));
    let cy = pill_rect.center().y;
    let mut x = pill_rect.left() + pad_x;
    if marks_w > 0.0
        && let Some(p) = person
    {
        marks(
            ui,
            painter,
            x,
            cy,
            p,
            Color32::WHITE,
            MARK_ON_PICTURE,
            false,
        );
        x += marks_w;
    }
    common::paint_mid(painter, &label, x, cy);
}

/// A Live's caption on the channel's stage (`.voice-live-caption`): the
/// LIVE badge (10px caps on the Live colour), the owner's name ("(du)" for
/// the own) and, after a divider, the eye and how many watch it. The count
/// is a button that opens the list of watchers. Gap 8 and padding 0 8 on a
/// 28px pill, 10px in; in the rows the caps pill, gap 5, 6px in.
fn live_caption(
    ui: &mut Ui,
    painter: &Painter,
    rect: Rect,
    pic: &Picture,
    person: Option<&Person>,
    strip: bool,
    count: Option<usize>,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let (style, pad_x, pad_y, inset, gap, radius) = if strip {
        (
            text::CAPS.tracking(0.0),
            6.0,
            1.0,
            6.0,
            5.0,
            theme.radius.xs,
        )
    } else {
        (text::UI.weight(600.0), 8.0, 0.0, 10.0, 8.0, theme.radius.sm)
    };
    let name = match person {
        Some(p) if p.me => texts::people_you(&p.name),
        Some(p) => p.name.clone(),
        None => texts::people_member().to_owned(),
    };
    let badge_style = TextStyle::new(10.0, 600.0, 1.3);
    let badge = Block::single(
        ui,
        &texts::live_badge().to_uppercase(),
        badge_style,
        c.on_live,
    );
    let number = Block::single(
        ui,
        &gelabber_i18n::intl::count(count.unwrap_or(0) as u64),
        style,
        Color32::WHITE,
    );
    let (eye, count_pad, count_h) = if strip {
        (14.0, 5.0, 14.0)
    } else {
        (14.0, 8.0, 18.0)
    };
    // Without a count (the floating view): the badge and the name.
    let count_w = match count {
        Some(_) => gap + 1.0 + count_pad + eye + 5.0 + number.width(),
        None => 0.0,
    };
    let badge_w = badge.width() + 10.0;
    let max_w = rect.width() - 2.0 * inset;
    let name_max = (max_w - 2.0 * pad_x - badge_w - count_w - gap).max(1.0);
    let label = line(ui, &name, style, Color32::WHITE, name_max);
    let h = if strip {
        label.height().max(badge.height() + 2.0) + 2.0 * pad_y
    } else {
        28.0
    };
    let w = (2.0 * pad_x + badge_w + gap + label.width() + count_w).min(max_w);
    let pill_rect = Rect::from_min_size(
        pos2(rect.left() + inset, rect.bottom() - inset - h),
        vec2(w, h),
    );
    painter.rect_filled(pill_rect, corner(radius), pill(0.62));
    let cy = pill_rect.center().y;
    let mut x = pill_rect.left() + pad_x;
    let badge_rect = Rect::from_min_size(
        pos2(x, cy - (badge.height() + 2.0) / 2.0),
        vec2(badge_w, badge.height() + 2.0),
    );
    painter.rect_filled(badge_rect, corner(theme.radius.xs), c.live);
    badge.paint(painter, badge_rect.min + vec2(5.0, 1.0));
    x = badge_rect.right() + gap;
    common::paint_mid(painter, &label, x, cy);
    let Some(count) = count else { return };
    x += label.width() + gap;
    // The count: a divider, the eye and the number; a press lists them.
    let button = Rect::from_min_size(pos2(x, cy - count_h / 2.0), vec2(count_w - gap, count_h));
    let owner = pic.id.user;
    let response = ui.interact(
        button,
        Id::unique(("voice-live-count", owner)),
        Sense::click(),
    );
    let text_s = super::watchers::count_label(count);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text_s));
    let open = super::watchers::is_open(ui.ctx(), owner);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    painter.vline(
        button.left() + 0.5,
        button.y_range(),
        Stroke::new(1.0, Color32::from_white_alpha((0.3 * 255.0) as u8)),
    );
    let eye_x = button.left() + 1.0 + count_pad;
    icons::paint(
        painter,
        Icon::Eye,
        pos2(eye_x, cy - eye / 2.0),
        eye,
        if response.hovered() || open {
            c.live_text
        } else {
            Color32::WHITE
        },
    );
    common::paint_mid(painter, &number, eye_x + eye + 5.0, cy);
    if response.clicked() {
        super::watchers::toggle(ui.ctx(), owner, button);
    } else {
        super::watchers::caption_drawn(ui.ctx(), owner, button);
    }
}
