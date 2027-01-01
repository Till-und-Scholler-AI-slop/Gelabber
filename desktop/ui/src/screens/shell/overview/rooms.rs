//! The rooms at the top of the overview: the one people talk in, with the
//! picture of who is live, everyone in it and one way in, and the others as
//! lines. With nobody in a call the free rooms stand there.

use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_call::VideoKey;
use gelabber_client::store::collation_key;
use gelabber_client::{ChannelKind, ServerDetail};
use gelabber_i18n::servers;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::images;
use crate::screens::shell::common::{self, line, paint_mid};
use crate::screens::voice::{self, live_preview};
use crate::text::{self, Block};
use crate::theme::motion::{PANEL, STAGE};
use crate::theme::{self, Theme, corner, space};
use crate::widgets::{Button, motion, row_fill};

/// The dark chips over a picture: rgba(14, 14, 16, .84).
pub(super) const CHIP: Color32 = Color32::from_rgba_premultiplied(12, 12, 13, 214);
/// Text on those chips.
pub(super) const ON_DARK: Color32 = Color32::from_rgb(0xf2, 0xf2, 0xf2);
/// From this width on, the people stand beside the picture.
const BESIDE: f32 = 560.0;
/// The column beside the picture.
const SIDE: std::ops::RangeInclusive<f32> = 188.0..=280.0;
/// A line for a room without the picture.
const ROW: f32 = 44.0;
/// A face in a line, and beside the picture.
const FACE: f32 = 24.0;
/// How far the faces of a line lie apart: each covers a part of the next.
const STEP: f32 = 18.0;
/// The faces a line shows, then "+n".
const LINE_FACES: usize = 5;
/// A face where nobody is live.
const SEAT: f32 = 64.0;
/// Free rooms on a page without a call.
const FREE: usize = 3;

/// Someone in a room.
pub(super) struct Seated {
    pub id: Uuid,
    /// As the viewer sees them in the server (GEL-91).
    pub name: String,
    /// The account's name, for the avatar's initials.
    pub account: String,
    pub avatar: Option<String>,
    pub me: bool,
    pub live: Option<Live>,
}

/// What someone shows.
pub(super) struct Live {
    pub viewers: usize,
    pub key: Option<VideoKey>,
}

/// A voice channel, with who sits there.
pub(super) struct Room {
    pub channel: Uuid,
    pub name: String,
    /// Whoever is live first, then by name as the sidebar.
    pub people: Vec<Seated>,
    /// The user's own call.
    pub mine: bool,
    /// The user is in another call: joining switches.
    pub elsewhere: bool,
    /// The user may join voice channels (`join_voice`), and there is room.
    pub allowed: bool,
}

/// The rooms' order: the user's own call first, then the fullest, then the
/// sidebar's order. `rooms` holds per room in the sidebar's order whether
/// it is the own call and how many sit there; returns their indices.
pub fn call_order(rooms: &[(bool, usize)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rooms.len()).collect();
    order.sort_by_key(|&i| (!rooms[i].0, std::cmp::Reverse(rooms[i].1), i));
    order
}

/// The server's voice channels as [`call_order`] sorts them, the free ones
/// too.
pub(super) fn of(app: &AppCtx, detail: &ServerDetail) -> Vec<Room> {
    let server = detail.server.id;
    let call = app.call.state();
    let voice_rooms = super::super::channel_sidebar::channel_order(detail)
        .into_iter()
        .filter(|id| {
            let mut channels = detail.channels.iter();
            channels.any(|c| c.id == *id && c.kind == ChannelKind::Voice)
        });
    let rooms: Vec<Room> = app.client.with_state(|s| {
        voice_rooms
            .filter_map(|channel| {
                let room = voice::session::build(s, &call, server, channel)?;
                let mut people: Vec<Seated> = room
                    .occupants
                    .iter()
                    .map(|p| {
                        let share = room.shares.iter().find(|pic| pic.id.user == p.id);
                        let own = p.me && room.here;
                        let live = p.live.then(|| Live {
                            viewers: voice::watchers::count(&room, p.id),
                            key: share
                                .and_then(|pic| pic.key)
                                .or_else(|| own.then(|| VideoKey::live(p.id))),
                        });
                        Seated {
                            id: p.id,
                            name: p.name.clone(),
                            account: p.account.clone(),
                            avatar: p.avatar.clone(),
                            me: p.me,
                            live,
                        }
                    })
                    .collect();
                people.sort_by_cached_key(|p| (p.live.is_none(), collation_key(&p.name), p.id));
                Some(Room {
                    channel,
                    name: room.channel_name.clone(),
                    people,
                    mine: room.here,
                    elsewhere: room.elsewhere,
                    allowed: room.allowed,
                })
            })
            .collect()
    });
    let keys: Vec<(bool, usize)> = rooms.iter().map(|r| (r.mine, r.people.len())).collect();
    let mut slots: Vec<Option<Room>> = rooms.into_iter().map(Some).collect();
    let order = call_order(&keys).into_iter();
    order.filter_map(|i| slots[i].take()).collect()
}

/// Draws the rooms from `top` on. The first one people sit in may take
/// `tall`; the others are lines, and so are the free ones (`free`) while
/// nobody is in a call. Returns the bottom.
pub(super) fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    rooms: &[Room],
    (left, top, width): (f32, f32, f32),
    tall: f32,
    free: bool,
) -> f32 {
    let mut busy = rooms.iter().filter(|room| !room.people.is_empty());
    let Some(first) = busy.next() else {
        let free = rooms.iter().filter(|_| free).take(FREE);
        return free.enumerate().fold(top, |y, (i, room)| {
            row(ui, app, server, room, (left, y, width), i == 0)
        });
    };
    let bottom = if width >= BESIDE {
        beside(ui, app, server, first, (left, top, width), tall)
    } else {
        stacked(ui, app, server, first, (left, top, width), tall)
    };
    busy.enumerate().fold(bottom, |y, (i, room)| {
        let y = if i == 0 { y + space::S3 } else { y };
        row(ui, app, server, room, (left, y, width), false)
    })
}

/// How large the picture is in `width` × `tall`: 16:9, or without one who
/// is there on a quieter ground.
fn picture_size(room: &Room, width: f32, tall: f32) -> Vec2 {
    let height = (width * 9.0 / 16.0).min(tall);
    if room.people.iter().any(|p| p.live.is_some()) {
        vec2(height * 16.0 / 9.0, height)
    } else {
        vec2(width, height.min(SEAT * 2.0 + space::S8 * 2.0))
    }
}

/// The picture on the left; the room's name, its people and the way in
/// beside it.
fn beside(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    room: &Room,
    (left, top, width): (f32, f32, f32),
    tall: f32,
) -> f32 {
    let c = Theme::of(ui.ctx()).c;
    let side = (width * 0.3).clamp(*SIDE.start(), *SIDE.end());
    let size = picture_size(room, width - side - space::S6, tall);
    let picture = Rect::from_min_size(pos2(left, top), size);
    ground(ui, app, server, room, picture);

    let x = picture.right() + space::S6;
    let w = (left + width - x).min(*SIDE.end());
    let y = title(ui, room, (x, top, w)) + space::S3;
    let button = Rect::from_min_size(
        pos2(x, picture.bottom() - theme::control::MD),
        vec2(w, theme::control::MD),
    );
    enter(ui, app, server, room, button, picture);
    // Whoever the picture does not show already.
    if room.people.iter().any(|p| p.live.is_some()) {
        let step = FACE + space::S2;
        let room_for = ((button.top() - space::S3 - y + space::S2) / step).max(0.0) as usize;
        let more = room.people.len() > room_for;
        let shown = if more {
            room_for.saturating_sub(1)
        } else {
            room.people.len()
        };
        for (i, person) in room.people.iter().take(shown).enumerate() {
            let at = Rect::from_min_size(pos2(x, y + i as f32 * step), Vec2::splat(FACE));
            let at = placed(ui, ("beside", room.channel, person.id), at, top);
            face(ui, app, person, at, c.bg);
            let live = person.live.is_some();
            let chip_w = if live { 44.0 } else { 0.0 };
            let name_w = x + w - at.right() - space::S2 - chip_w;
            let name = line(ui, shown_name(person), text::UI, c.text, name_w);
            let name_x = at.right() + space::S2;
            paint_mid(ui.painter(), &name, name_x, at.center().y);
            if live {
                let x = name_x + name.width() + space::S2;
                common::live_chip(ui, pos2(x, at.center().y));
            }
        }
        if more && room_for > 0 {
            let rest = servers::overview_call_more((room.people.len() - shown) as u64);
            let rest = Block::single(ui, &rest, text::META, c.muted);
            let y = y + shown as f32 * step + FACE / 2.0;
            paint_mid(ui.painter(), &rest, x, y);
        }
    }
    picture.bottom()
}

/// The picture over one line with the name, the faces and the way in.
fn stacked(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    room: &Room,
    (left, top, width): (f32, f32, f32),
    tall: f32,
) -> f32 {
    let size = picture_size(room, width, tall);
    let picture = Rect::from_min_size(pos2(left, top), vec2(width, size.y));
    ground(ui, app, server, room, picture);
    let button_w = enter_width(ui, room);
    let line = Rect::from_min_size(
        pos2(left, picture.bottom() + space::S3),
        vec2(width, theme::control::MD),
    );
    let button = Rect::from_min_max(pos2(line.right() - button_w, line.top()), line.max);
    enter(ui, app, server, room, button, picture);
    let faces_w = faces_width(room);
    let live = room.people.iter().any(|p| p.live.is_some());
    let name_w = button.left() - space::S3 - left - if live { faces_w + space::S3 } else { 0.0 };
    let c = Theme::of(ui.ctx()).c;
    let name = common::line(ui, &room.name, text::TITLE_SM, c.text, name_w.max(48.0));
    paint_mid(ui.painter(), &name, left, line.center().y);
    said(
        ui,
        room,
        Rect::from_min_size(pos2(left, line.top()), vec2(name.width(), line.height())),
    );
    let x = left + name.width() + space::S3;
    if live && x + faces_w <= button.left() {
        faces(ui, app, room, pos2(x, line.center().y), top, c.bg);
    }
    line.bottom()
}

/// The room's name and how many are there; returns the bottom.
fn title(ui: &Ui, room: &Room, (x, y, w): (f32, f32, f32)) -> f32 {
    let c = Theme::of(ui.ctx()).c;
    let name = line(ui, &room.name, text::PAGE, c.text, w);
    name.paint(ui.painter(), pos2(x, y));
    said(ui, room, Rect::from_min_size(pos2(x, y), name.size()));
    let count = servers::overview_call_people(room.people.len() as u64);
    let count = Block::single(ui, &count, text::META, c.muted);
    count.paint(ui.painter(), pos2(x, y + name.height()));
    y + name.height() + count.height()
}

fn said(ui: &Ui, room: &Room, at: Rect) {
    let id = Id::unique(("overview-room", room.channel));
    let heading = ui.interact(at, id, Sense::hover());
    crate::widgets::announce(&heading, egui::Role::Heading, &room.name);
}

/// The picture of who is live, or everyone's faces; a click leads there.
fn ground(ui: &mut Ui, app: &mut AppCtx, server: Uuid, room: &Room, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let radius = theme.radius.lg;
    let painter = ui.painter().clone();
    let shown = room
        .people
        .first()
        .zip(room.people.first().and_then(|p| p.live.as_ref()));
    let id = Id::unique(("overview-picture", room.channel));
    let response = common::click(ui, rect, id);
    let label = match shown {
        Some((who, _)) if who.me => servers::overview_own_screen().to_owned(),
        Some((who, _)) => servers::overview_watch(&who.name),
        None => servers::overview_open_room(&room.name),
    };
    crate::widgets::announce(&response, egui::Role::Button, &label);
    match shown {
        Some((who, live)) => {
            picture(ui, app, server, room, who, live, rect, id);
            on_picture(ui, who, live, rect);
        }
        None => {
            painter.rect_filled(rect, corner(radius), c.surface);
            seats(ui, app, room, rect);
        }
    }
    let edge = if response.hovered() {
        c.border_strong
    } else {
        c.border
    };
    let stroke = Stroke::new(1.0, edge);
    painter.rect_stroke(rect, corner(radius), stroke, StrokeKind::Inside);
    common::focus_visible(ui, &response, rect, radius);
    if response.clicked() {
        match shown {
            // Outside a call this joins it with the Live watched from the
            // start; in another call only the page opens.
            Some((who, _)) if !who.me && !room.mine && room.allowed => {
                grow(ui, app, server, room, rect);
                voice::hint::join_to_watch(ui.ctx(), app, server, room.channel, &[who.id]);
            }
            _ => open(app, server, room),
        }
    }
}

/// The video only where the call already has it: the own screen, or a Live
/// watched in the call this client is in. Else the Live's preview picture
/// (GEL-222) or the avatar.
#[allow(clippy::too_many_arguments)]
fn picture(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    room: &Room,
    who: &Seated,
    live: &Live,
    rect: Rect,
    id: Id,
) {
    let theme = Theme::of(ui.ctx());
    let radius = theme.radius.lg;
    let painter = ui.painter().clone();
    let frame = live
        .key
        .filter(|_| room.mine)
        .and_then(|key| app.call.frame(key).map(|f| (key, f)));
    if let Some((key, frame)) = frame {
        painter.rect_filled(rect, corner(radius), Color32::BLACK);
        let fit = voice::video::Fit::Cover;
        voice::video::request_fit(ui, app.call, key, rect, Some(&frame), fit, 15);
        if !who.me {
            voice::video::received(ui, rect);
        }
        voice::video::paint(ui, id.with("video"), rect, frame, fit, false, radius);
        return;
    }
    painter.rect_filled(rect, corner(radius), theme.c.surface);
    let preview = (!who.me && ui.is_rect_visible(rect))
        .then(|| live_preview::texture(ui.ctx(), app.client, (server, room.channel, who.id)))
        .flatten();
    match preview {
        Some(preview) => images::paint_cover(&painter, rect, corner(radius), &preview),
        None => {
            let side = (rect.height() * 0.4).min(96.0);
            let at = Rect::from_center_size(rect.center(), Vec2::splat(side));
            face(ui, app, who, at, theme.c.surface);
        }
    }
}

/// On the picture: that it is live and whose, how many watch, and what a
/// click does.
fn on_picture(ui: &Ui, who: &Seated, live: &Live, rect: Rect) {
    let painter = ui.painter();
    let round = corner(Theme::of(ui.ctx()).radius.sm);
    let inset = space::S2;
    let y = rect.top() + inset + 10.0;
    let chip = common::live_chip(ui, pos2(rect.left() + inset, y));
    let dark = |x: f32, y: f32, w: f32| Rect::from_min_size(pos2(x, y - 10.0), vec2(w, 20.0));
    let room = (rect.width() * 0.5).max(48.0);
    let name = line(ui, shown_name(who), text::GROUP, ON_DARK, room);
    let at = dark(chip.right() + 4.0, y, name.width() + 12.0);
    painter.rect_filled(at, round, CHIP);
    paint_mid(painter, &name, at.left() + 6.0, y);
    // Nobody watching yet is no news.
    if live.viewers > 0 {
        let count = Block::single(ui, &live.viewers.to_string(), text::GROUP, ON_DARK);
        let w = 6.0 + icons::SM + 4.0 + count.width() + 6.0;
        let at = dark(rect.right() - inset - w, y, w);
        painter.rect_filled(at, round, CHIP);
        let eye = pos2(at.left() + 6.0, y - icons::SM / 2.0);
        icons::paint(painter, Icon::Eye, eye, icons::SM, ON_DARK);
        paint_mid(painter, &count, eye.x + icons::SM + 4.0, y);
        let id = Id::unique(("overview-viewers", who.id));
        let words = servers::overview_viewers(live.viewers as u64);
        let mark = ui.interact(at, id, Sense::hover());
        crate::widgets::announce(&mark, egui::Role::Label, &words);
    }
    if !who.me {
        let words = Block::single(ui, servers::overview_watch_short(), text::GROUP, ON_DARK);
        let w = 8.0 + icons::SM + 6.0 + words.width() + 8.0;
        let y = rect.bottom() - inset - 13.0;
        let at = Rect::from_min_size(pos2(rect.left() + inset, y - 13.0), vec2(w, 26.0));
        painter.rect_filled(at, round, CHIP);
        let eye = pos2(at.left() + 8.0, y - icons::SM / 2.0);
        icons::paint(painter, Icon::Eye, eye, icons::SM, ON_DARK);
        paint_mid(painter, &words, eye.x + icons::SM + 6.0, y);
    }
}

/// Everyone's faces with their names, in the middle of `rect`.
fn seats(ui: &mut Ui, app: &AppCtx, room: &Room, rect: Rect) {
    let c = Theme::of(ui.ctx()).c;
    let cell = vec2(SEAT + space::S5, SEAT + 4.0 + text::META.line_px());
    let cols = (((rect.width() - space::S4) / cell.x) as usize).max(1);
    let rows = (((rect.height() - space::S4) / (cell.y + space::S2)) as usize).max(1);
    let fits = cols * rows;
    let count = room.people.len();
    let shown = if count > fits { fits - 1 } else { count };
    let cells = shown + usize::from(count > shown);
    let lines = cells.div_ceil(cols);
    let height = lines as f32 * cell.y + (lines - 1) as f32 * space::S2;
    let top = rect.center().y - height / 2.0;
    let place = |i: usize| {
        let (line, col) = (i / cols, i % cols);
        let on_line = (cells - line * cols).min(cols);
        let left = rect.center().x - on_line as f32 * cell.x / 2.0;
        let x = left + col as f32 * cell.x + (cell.x - SEAT) / 2.0;
        let y = top + line as f32 * (cell.y + space::S2);
        Rect::from_min_size(pos2(x, y), Vec2::splat(SEAT))
    };
    for (i, person) in room.people.iter().take(shown).enumerate() {
        let at = placed(ui, ("seat", room.channel, person.id), place(i), rect.top());
        face(ui, app, person, at, c.surface);
        let name = line(ui, shown_name(person), text::META, c.muted, cell.x - 4.0);
        let x = at.center().x - name.width() / 2.0;
        name.paint(ui.painter(), pos2(x, at.bottom() + 4.0));
    }
    if count > shown {
        let rest = servers::overview_call_more((count - shown) as u64);
        let rest = Block::single(ui, &rest, text::TITLE_SM, c.muted);
        let at = place(shown);
        paint_mid(
            ui.painter(),
            &rest,
            at.center().x - rest.width() / 2.0,
            at.center().y,
        );
    }
}

/// A room as a line: its name, who is there, and the way in. `main`: it is
/// the page's one way on.
fn row(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    room: &Room,
    (left, y, width): (f32, f32, f32),
    main: bool,
) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let rect = Rect::from_min_size(pos2(left, y), vec2(width, ROW));
    // The line's text stands on the page's edge, its light reaches past it.
    let lit = rect.expand2(vec2(space::S2, 0.0));
    let response = common::click(ui, lit, Id::unique(("overview-row", room.channel)));
    crate::widgets::announce(&response, egui::Role::Link, &room.name);
    let fill = row_fill(&response, false);
    common::fill(ui.painter(), lit, theme.radius.sm, fill);
    common::focus_visible(ui, &response, lit, theme.radius.sm);
    let cy = rect.center().y;
    let busy = !room.people.is_empty();
    let tone = if busy { c.online_text } else { c.muted };
    let icon = pos2(left, cy - icons::MD / 2.0);
    icons::paint(ui.painter(), Icon::Speaker, icon, icons::MD, tone);
    let button_w = enter_width(ui, room);
    let button = Rect::from_min_size(
        pos2(rect.right() - button_w, cy - theme::control::SM / 2.0),
        vec2(button_w, theme::control::SM),
    );
    let x = left + icons::MD + space::S2;
    let faces_w = if busy {
        faces_width(room) + space::S3
    } else {
        0.0
    };
    let name_w = (button.left() - space::S3 - faces_w - x).max(40.0);
    let name = line(ui, &room.name, text::BODY.weight(600.0), c.text, name_w);
    paint_mid(ui.painter(), &name, x, cy);
    if busy {
        let at = pos2(x + name.width() + space::S3, cy);
        faces(ui, app, room, at, y, c.bg.blend(fill));
    }
    let (label, joins) = way_in(room);
    let mut look = Button::new(label).small();
    if main && joins {
        look = look.primary();
    }
    let pressed = ui.put(button, look).clicked();
    if pressed && joins {
        join(ui, app, server, room);
    } else if pressed || response.clicked() {
        open(app, server, room);
    }
    rect.bottom()
}

fn faces_width(room: &Room) -> f32 {
    let shown = room.people.len().min(LINE_FACES);
    let more = if room.people.len() > shown { 28.0 } else { 0.0 };
    (shown.max(1) - 1) as f32 * STEP + FACE + more
}

/// The faces in a line, each over a part of the one before, from `at` on;
/// `top` is what scrolls with them.
fn faces(ui: &mut Ui, app: &AppCtx, room: &Room, at: egui::Pos2, top: f32, under: Color32) {
    let c = Theme::of(ui.ctx()).c;
    let shown = room.people.len().min(LINE_FACES);
    for (i, person) in room.people.iter().take(shown).enumerate() {
        let min = pos2(at.x + i as f32 * STEP, at.y - FACE / 2.0);
        let rect = Rect::from_min_size(min, Vec2::splat(FACE));
        let rect = placed(ui, ("line", room.channel, person.id), rect, top);
        let ring = FACE / 2.0 + 2.0;
        ui.painter().circle_filled(rect.center(), ring, under);
        face(ui, app, person, rect, under);
    }
    if room.people.len() > shown {
        let rest = servers::overview_call_more((room.people.len() - shown) as u64);
        let rest = Block::single(ui, &rest, text::META, c.muted);
        let x = at.x + (shown - 1) as f32 * STEP + FACE + 6.0;
        paint_mid(ui.painter(), &rest, x, at.y);
    }
}

/// Where a face is now: someone who comes or goes moves the others along.
/// `top` scrolls with the page, which is no movement.
fn placed(ui: &Ui, id: impl std::hash::Hash + std::fmt::Debug, rect: Rect, top: f32) -> Rect {
    let by = vec2(0.0, top);
    let id = Id::unique(("overview-face", id));
    motion::moved_rect(ui.ctx(), id, rect.translate(-by), PANEL).translate(by)
}

fn face(ui: &Ui, app: &AppCtx, person: &Seated, rect: Rect, under: Color32) {
    common::avatar(
        ui,
        app.images,
        rect,
        Some(person.id),
        &person.account,
        person.avatar.as_deref(),
        rect.width() * 0.38,
        1.0,
        under,
    );
    let mark = Id::unique(("overview-person", person.id));
    let mark = ui.interact(rect, mark, Sense::hover());
    crate::widgets::announce(&mark, egui::Role::Label, shown_name(person));
    let _ = mark.on_hover_text(shown_name(person));
}

fn shown_name(person: &Seated) -> &str {
    if person.me {
        servers::overview_you()
    } else {
        &person.name
    }
}

// ----------------------------------------------------------- the way in

/// What the room's button says, and whether it joins.
fn way_in(room: &Room) -> (&'static str, bool) {
    if room.mine || !room.allowed {
        (servers::overview_open(), false)
    } else if room.elsewhere {
        (gelabber_i18n::voice::room_switch_here(), true)
    } else {
        (servers::overview_join(), true)
    }
}

fn enter_width(ui: &Ui, room: &Room) -> f32 {
    Button::new(way_in(room).0).natural_width(ui)
}

/// The button of the room with the picture.
fn enter(ui: &mut Ui, app: &mut AppCtx, server: Uuid, room: &Room, rect: Rect, picture: Rect) {
    let (label, joins) = way_in(room);
    let button = Button::new(label).width(rect.width());
    let button = if joins { button.primary() } else { button };
    if !ui.put(rect, button).clicked() {
        return;
    }
    if joins {
        grow(ui, app, server, room, picture);
        join(ui, app, server, room);
    } else {
        open(app, server, room);
    }
}

fn open(app: &mut AppCtx, server: Uuid, room: &Room) {
    app.nav.navigate(&format!("/s/{server}/c/{}", room.channel));
}

/// As "Beitreten" on the voice page: the page opens and the call starts.
fn join(ui: &Ui, app: &mut AppCtx, server: Uuid, room: &Room) {
    open(app, server, room);
    voice::session::join(ui.ctx(), app, server, room.channel);
}

// --------------------------------------------------- from here to the stage

/// The Live's picture on its way from the overview to the room's stage.
#[derive(Clone)]
struct Growing {
    channel: Uuid,
    from: Rect,
    since: f64,
    picture: egui::TextureHandle,
}

fn growing_id() -> Id {
    Id::unique("gelabber-overview-growing")
}

fn grow(ui: &Ui, app: &AppCtx, server: Uuid, room: &Room, from: Rect) {
    let Some(who) = room.people.first().filter(|p| p.live.is_some()) else {
        return;
    };
    let live = (server, room.channel, who.id);
    if theme::motion::reduced(ui.ctx()) {
        return;
    }
    if let Some(picture) = live_preview::texture(ui.ctx(), app.client, live) {
        let growing = Growing {
            channel: room.channel,
            from,
            since: ui.input(|i| i.time),
            picture,
        };
        ui.data_mut(|d| d.insert_temp(growing_id(), growing));
    }
}

/// Over the page of `channel`, just joined from its picture: the picture
/// grows to `stage` and gives way to it.
pub(crate) fn growing(ui: &Ui, channel: Uuid, stage: Rect) {
    let id = growing_id();
    let Some(growing) = ui.data(|d| d.get_temp::<Growing>(id)) else {
        return;
    };
    let t = ((ui.input(|i| i.time) - growing.since) as f32 / STAGE).clamp(0.0, 1.0);
    if t >= 1.0 || growing.channel != channel {
        ui.data_mut(|d| d.remove::<Growing>(id));
        return;
    }
    let way = motion::ease_out(t);
    let between = |a: egui::Pos2, b: egui::Pos2| a + (b - a) * way;
    let rect = Rect::from_min_max(
        between(growing.from.min, stage.min),
        between(growing.from.max, stage.max),
    );
    let radius = Theme::of(ui.ctx()).radius.lg * (1.0 - way);
    let mut painter = ui.painter().with_clip_rect(stage);
    painter.multiply_opacity(((1.0 - t) * 2.5).min(1.0));
    images::paint_cover(&painter, rect, corner(radius), &growing.picture);
    ui.ctx().request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_call_comes_first_then_the_fullest_then_the_sidebar() {
        assert_eq!(call_order(&[(false, 1), (false, 3), (true, 1)]), [2, 1, 0]);
        assert_eq!(call_order(&[(false, 2), (false, 2), (false, 0)]), [0, 1, 2]);
        assert!(call_order(&[]).is_empty());
    }

    /// The picture starts where it stood on the overview.
    #[test]
    fn the_picture_grows_from_its_place_to_the_stage() {
        let from = Rect::from_min_size(pos2(20.0, 30.0), vec2(160.0, 90.0));
        let stage = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 400.0));
        let mut h = egui_kittest::Harness::builder()
            .with_size(vec2(600.0, 400.0))
            .with_step_dt(0.02)
            .build_ui(|ui| {
                crate::theme::ensure(ui.ctx());
                growing(ui, Uuid::nil(), stage);
            });
        let image = egui::ColorImage::filled([4, 4], Color32::GOLD);
        let picture = h.ctx.load_texture("the live", image, Default::default());
        let since = h.ctx.input(|i| i.time);
        let (channel, id) = (Uuid::nil(), growing_id());
        let growing = Growing {
            channel,
            from,
            since,
            picture,
        };
        h.ctx.data_mut(|d| d.insert_temp(id, growing));
        h.step();
        let at = crate::images::tests::pictured(&h, "the live").expect("the picture");
        assert!(
            at.contains_rect(from) && at.width() < stage.width(),
            "{at:?}"
        );
    }
}
