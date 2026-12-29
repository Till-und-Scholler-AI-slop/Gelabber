//! The server's front door, `/s/{id}` (GEL-69, GEL-909): who is in a call
//! with the way in, what was missed, what is planned, and under that what
//! the server asks for, says and shared. Who is online stays the member
//! panel's.

mod missed;
pub(crate) mod rooms;

use std::time::Instant;

use chrono::{Local, Timelike, Utc};
use egui::{Color32, Id, Rect, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{
    Attachment, Author, ChannelKind, Client, Permission, ServerDetail, SharedFile,
};
use gelabber_i18n::{servers, shell};
use uuid::Uuid;

use super::common::{self, line, paint_mid};
use super::first_steps::FirstSteps;
use super::state::{self, SharedFiles};
use super::welcome;
use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::images::{Fit, ImageState, cover_uv};
use crate::platform::notify::rules as notify_rules;
use crate::screens::chat::{self, attachments, pictures, time};
use crate::screens::settings::prefs;
use crate::screens::voice;
use crate::task::Pending;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, corner, mix, space};
use crate::widgets::{Button, IconButton, hairline_h};

/// The page's edge, and the room between its blocks.
const PAD: f32 = space::S8;
const GAP: f32 = space::S6;
/// Below this width the edge gives way.
const NARROW: f32 = 560.0;
/// "Geteilt": 160 × 100 for pictures and files.
const TILE: Vec2 = vec2(160.0, 100.0);
const TILE_GAP_X: f32 = space::S3;
const TILE_GAP_Y: f32 = space::S4;
/// The files asked for: some are left out.
const SHARED_LIMIT: u32 = 12;
const HEADING: TextStyle = text::BODY.weight(600.0);

// ------------------------------------------------------------ pure logic

/// The part of the day the greeting names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Daytime {
    /// 05:00–10:59.
    Morning,
    /// 11:00–17:59.
    Day,
    /// 18:00–04:59.
    Evening,
}

pub fn daytime(hour: u32) -> Daytime {
    match hour {
        5..=10 => Daytime::Morning,
        11..=17 => Daytime::Day,
        _ => Daytime::Evening,
    }
}

/// "Guten Morgen, {name}" / "Guten Tag, {name}" / "Guten Abend, {name}".
pub fn greeting(name: &str, hour: u32) -> String {
    match daytime(hour) {
        Daytime::Morning => servers::overview_greeting_morning(name),
        Daytime::Day => servers::overview_greeting_day(name),
        Daytime::Evening => servers::overview_greeting_evening(name),
    }
}

// ------------------------------------------------------------------ page

pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Uuid) {
    let theme = Theme::of(ui.ctx());
    crate::gradient::paint_page(ui.painter(), rect);
    let detail = app.client.with_state(|s| s.detail(server).cloned());
    // `ServerPage`: without the server, its error in place of the page.
    if detail.is_none() && load_error(ui, app, rect, server) {
        return;
    }
    // The way to the whiteboard shows once the server is loaded.
    if bar(ui, &theme, rect, detail.is_some()) {
        crate::screens::whiteboard::open(ui.ctx(), app, server);
    }
    let Some(detail) = detail else {
        skeleton(ui, rect);
        return;
    };

    let rooms = rooms::of(app, &detail);
    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 52.0), rect.max);
    let body = super::rules::row(ui, app, server, body);
    let body = super::rules::row(ui, app, server, body);
    let mut child = ui.new_child(UiBuilder::new().max_rect(body));
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    let scroll = egui::ScrollArea::vertical()
        .id_salt(("overview-scroll", server))
        .max_height(body.height())
        .auto_shrink([false, false]);
    scroll.show(&mut child, |ui| {
        let origin = ui.max_rect().min;
        let pad = if body.width() < NARROW {
            space::S4
        } else {
            PAD
        };
        let width = (body.width() - 2.0 * pad).max(0.0);
        let left = origin.x + pad;
        let top = origin.y + PAD.min(pad);
        // What the page draws takes its places itself; only the whole counts
        // for the scrolling.
        let page = Rect::from_min_size(origin, vec2(body.width(), 0.0));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(page));
        let bottom = page_of(&mut inner, app, &detail, rooms, (left, top, width), body);
        ui.allocate_exact_size(
            vec2(body.width(), bottom + PAD - origin.y),
            egui::Sense::hover(),
        );
    });
}

/// The page from the rooms down: who is in a call comes first, then what
/// was missed, what is planned, and only then what the server itself asks
/// for. Returns the bottom.
fn page_of(
    ui: &mut Ui,
    app: &mut AppCtx,
    detail: &ServerDetail,
    mut rooms: Vec<rooms::Room>,
    (left, top, width): (f32, f32, f32),
    body: Rect,
) -> f32 {
    let theme = Theme::of(ui.ctx());
    let server = detail.server.id;
    let steps = FirstSteps::of(ui, app, detail);
    rooms.retain(|room| !steps.shows_room(room.channel));
    let busy = rooms.iter().any(|room| !room.people.is_empty());
    let free = !steps.shown();
    let mut y = top;
    if !busy {
        y = greet(ui, app, detail, (left, top, width));
        if free && !rooms.is_empty() {
            y += space::S4;
        }
    }
    let tall = (body.height() * 0.5).max(168.0);
    y = rooms::show(ui, app, server, &rooms, (left, y, width), tall, free);
    if steps.leave_the_hint() && detail.people() == 1 && detail.server.may_invite() {
        y = alone(ui, &theme, detail, left, y + space::S3, width);
    }
    y = missed::show(ui, app, detail, (left, y, width), GAP);
    y = super::events::show(ui, app, detail, (left, y, width), GAP);
    y = join_requests(ui, app, server, (left, y, width));
    y = notices(ui, app, (left, y, width));
    y = steps.show(ui, app, detail, (left, y, width), GAP);
    y = welcome::show(ui, app, detail, (left, y, width), GAP);
    y = super::rules::link(ui, detail, (left, y), GAP);
    let mut files = shared_files(ui, app, detail);
    files.retain(|f| {
        app.client
            .with_state(|s| !s.blocks_user(f.author.id) && !s.content_hidden(server, f.channel_id))
    });
    files.truncate(SHARED_SHOWN);
    if !files.is_empty() {
        y = shared(ui, app, &theme, detail, (left, y + GAP, width), &files);
    }
    y
}

/// A block's heading for screen readers, where it is painted.
fn heading_said(ui: &Ui, id: &str, words: &str, at: egui::Pos2, block: &Block) {
    let at = Rect::from_min_size(at, block.size());
    let id = Id::unique(("overview-heading", id));
    let heading = ui.interact(at, id, egui::Sense::hover());
    crate::widgets::announce(&heading, egui::Role::Heading, words);
}

/// The bar: the chat icon and "Übersicht", then on the right the search
/// field look-alike with the quick switcher's shortcut, which opens it, and
/// the way to the whiteboard. Whether that was pressed.
fn bar(ui: &mut Ui, theme: &Theme, rect: Rect, whiteboard: bool) -> bool {
    let c = theme.c;
    let painter = ui.painter().clone();
    // `.community-overview__bar`: 52 from the left, after the channel
    // list's button.
    icons::paint(
        &painter,
        Icon::Chat,
        pos2(rect.left() + 52.0, rect.top() + 16.5),
        18.0,
        c.muted,
    );
    let title = Block::single(ui, servers::overview_label(), text::TITLE_SM, c.text);
    let title_left = rect.left() + 52.0 + 18.0 + 10.0;
    paint_mid(&painter, &title, title_left, rect.top() + 25.5);
    hairline_h(
        &painter,
        theme,
        rect.left()..=rect.right(),
        rect.top() + 51.0,
    );

    // The member list's toggle at the end, as in a channel's header.
    let toggle = Rect::from_min_size(
        pos2(rect.right() - 16.0 - 32.0, rect.top() + 25.5 - 16.0),
        Vec2::splat(32.0),
    );
    chat::members_toggle(ui, toggle, Id::unique("overview-members"));
    let mut right = toggle.left() - 10.0;
    let start = title_left + title.width() + 16.0;
    let mut opened = false;
    if whiteboard {
        let label = gelabber_i18n::whiteboard::title();
        let button = || Button::new(label).small().icon(Icon::Whiteboard);
        let width = button().natural_width(ui);
        // Its label goes before the search field does.
        let named = right - width - 10.0 - start >= 140.0;
        let width = if named { width } else { 32.0 };
        let at = Rect::from_min_size(pos2(right - width, toggle.top()), vec2(width, 32.0));
        opened = if named {
            ui.put(at, button())
        } else {
            ui.add(IconButton::new(Icon::Whiteboard, label).secondary().at(at))
        }
        .clicked();
        right = at.left() - 10.0;
    }
    // `.overview-jump`: 248 × 32, the panel's fill, a hairline.
    let w = (right - start).min(248.0);
    if w < 140.0 {
        return opened;
    }
    let field = Rect::from_min_size(pos2(right - w, rect.top() + 25.5 - 16.0), vec2(w, 32.0));
    let response = common::click(ui, field, Id::unique("overview-search"));
    let label = shell::switcher_open();
    crate::widgets::announce(&response, egui::Role::Button, label);
    painter.rect(
        field,
        corner(theme.radius.sm),
        c.panel,
        Stroke::new(
            1.0,
            if response.hovered() {
                c.border_strong
            } else {
                c.border
            },
        ),
        StrokeKind::Inside,
    );
    let cy = field.center().y;
    icons::paint(
        &painter,
        Icon::Search,
        pos2(field.left() + 10.0, cy - 7.5),
        15.0,
        c.muted,
    );
    let keys = format!("{} K", shell::keys_ctrl());
    let kbd = kbd(ui, &painter, &keys, field.right() - 6.0, cy, theme);
    let words = line(
        ui,
        label,
        text::UI.weight(400.0),
        if response.hovered() { c.text } else { c.muted },
        kbd.left() - 8.0 - (field.left() + 33.0),
    );
    paint_mid(&painter, &words, field.left() + 33.0, cy);
    common::focus_visible(ui, &response, field, theme.radius.sm);
    if response.clicked() {
        super::overlays::open_switcher(ui.ctx());
    }
    opened
}

/// A `<kbd>`: 500 11px, padding 3 5, a strong hairline, radius 5, its
/// right edge at `right`.
fn kbd(ui: &Ui, painter: &egui::Painter, keys: &str, right: f32, cy: f32, theme: &Theme) -> Rect {
    let c = theme.c;
    let block = Block::single(ui, keys, text::TIME.weight(500.0), c.muted);
    let r = Rect::from_min_max(
        pos2(right - block.width() - 12.0, cy - 9.5),
        pos2(right, cy + 9.5),
    );
    painter.rect_stroke(
        r,
        corner(theme.radius.sm),
        Stroke::new(1.0, c.border_strong),
        StrokeKind::Inside,
    );
    paint_mid(painter, &block, r.left() + 6.0, cy);
    r
}

/// "Guten Abend, Rafi", while nobody is in a call; beside it the way to
/// plan something, as long as nothing is planned. Returns the bottom.
fn greet(
    ui: &mut Ui,
    app: &mut AppCtx,
    detail: &ServerDetail,
    (left, top, width): (f32, f32, f32),
) -> f32 {
    let c = Theme::of(ui.ctx()).c;
    let name = app
        .client
        .with_state(|s| s.me().map(|m| m.name.clone()))
        .unwrap_or_default();
    let words = greeting(&name, Local::now().hour());
    let plan = super::events::plan_width(ui, app, detail);
    let room = plan.map_or(width, |w| width - w - space::S3);
    let block = Block::wrapped(ui, &words, text::PAGE, c.text, room.max(120.0));
    block.paint(ui.painter(), pos2(left, top));
    heading_said(ui, "greeting", &words, pos2(left, top), &block);
    if let Some(w) = plan {
        let y = top + text::PAGE.line_px() / 2.0 - control::SM / 2.0;
        // Its label ends at the page's edge, as the lines' buttons do.
        let at = Rect::from_min_size(pos2(left + width - w, y), vec2(w, control::SM));
        super::events::plan(ui, app, detail, at.translate(vec2(space::S3, 0.0)));
    }
    top + block.height()
}

/// A line of the page that asks for something: what, and the button that
/// does it at its end. Returns the bottom and whether it was pressed.
fn asks(
    ui: &mut Ui,
    id: Id,
    words: &str,
    label: &str,
    (left, top, width): (f32, f32, f32),
) -> (f32, bool) {
    let c = Theme::of(ui.ctx()).c;
    let button = Button::new(label).small();
    let button_w = button.natural_width(ui);
    let room = (width - button_w - space::S3).max(40.0);
    let block = Block::wrapped(ui, words, text::BODY, c.text, room);
    let height = block.height().max(control::SM);
    let at = pos2(left, top + (height - block.height()) / 2.0);
    block.paint(ui.painter(), at);
    let read = ui.interact(
        Rect::from_min_size(at, block.size()),
        id,
        egui::Sense::hover(),
    );
    crate::widgets::announce(&read, egui::Role::Label, words);
    let at = Rect::from_min_size(
        pos2(left + width - button_w, top + (height - control::SM) / 2.0),
        vec2(button_w, control::SM),
    );
    let response = ui.put(at, button);
    let described = words.to_owned();
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_description(described));
    (top + height, response.clicked())
}

/// What came of the user's reports (GEL-136), each until dismissed.
fn notices(ui: &mut Ui, app: &AppCtx, (left, mut y, width): (f32, f32, f32)) -> f32 {
    let list = app.client.with_state(|s| s.report_notices.clone());
    let dismiss = gelabber_i18n::discovery::notices_dismiss();
    for notice in &list {
        let id = Id::unique(("overview-notice", notice.id));
        let place = (left, y + space::S3, width);
        let (bottom, pressed) = asks(ui, id, &notice.text(), dismiss, place);
        if pressed {
            app.client.dismiss_report_notice(notice.id);
        }
        y = bottom;
    }
    y
}

/// "1 Person möchte beitreten" with the way to the queue (GEL-146), for
/// whoever answers.
fn join_requests(
    ui: &mut Ui,
    app: &mut AppCtx,
    server: Uuid,
    (left, y, width): (f32, f32, f32),
) -> f32 {
    let open = app.client.with_state(|s| s.open_join_requests(server));
    if open == 0 {
        return y;
    }
    let words = servers::overview_join_requests_waiting(open);
    let label = servers::overview_join_requests_open();
    let id = Id::unique("overview-join-requests");
    let (bottom, pressed) = asks(ui, id, &words, label, (left, y + GAP, width));
    if pressed {
        app.nav.navigate(&notify_rules::join_requests_path(server));
    }
    bottom
}

/// `.overview-alone`: "Noch keine weiteren Mitglieder." (muted 13px) and
/// "Einladen", side by side where they fit. Returns the bottom.
fn alone(
    ui: &mut Ui,
    theme: &Theme,
    detail: &ServerDetail,
    left: f32,
    top: f32,
    width: f32,
) -> f32 {
    let words = servers::overview_alone();
    let block = Block::wrapped(ui, words, text::BODY, theme.c.muted, width);
    let button_w = Button::new(servers::overview_invite())
        .small()
        .natural_width(ui);
    let beside = block.width() + 12.0 + button_w <= width;
    let row_h = if beside {
        32.0_f32.max(block.height())
    } else {
        block.height()
    };
    let text_at = pos2(left, top + (row_h - block.height()) / 2.0);
    block.paint(ui.painter(), text_at);
    let response = ui.interact(
        Rect::from_min_size(text_at, block.size()),
        Id::unique("overview-alone"),
        egui::Sense::hover(),
    );
    crate::widgets::announce(&response, egui::Role::Label, words);
    let button = if beside {
        Rect::from_min_size(
            pos2(left + block.width() + 12.0, top + row_h / 2.0 - 16.0),
            vec2(button_w, 32.0),
        )
    } else {
        Rect::from_min_size(pos2(left, top + row_h + 8.0), vec2(button_w, 32.0))
    };
    if ui
        .put(button, Button::new(servers::overview_invite()).small())
        .clicked()
    {
        super::dialogs::open_invite(ui.ctx(), detail.server.id, &detail.server.name);
    }
    button.bottom().max(top + row_h)
}

// --------------------------------------------------------------- geteilt

/// "Geteilt": the files shown, newest first as the server sends them.
const SHARED_SHOWN: usize = 4;

fn spoilers_shown(ui: &Ui, detail: &ServerDetail) -> bool {
    let moderates = detail.server.can(Permission::ManageMessages);
    prefs::get(ui.ctx()).spoilers.shown(moderates)
}

/// The author of something in `channel` as the viewer sees them in its
/// server (GEL-91, GEL-94); the avatar's initials keep the account's name.
fn author_shown(app: &AppCtx, channel: Uuid, author: &Author) -> (String, Option<String>) {
    app.client.with_state(|s| {
        let shown = s.shown_author(channel, author);
        (shown.name.to_owned(), shown.avatar_url.map(str::to_owned))
    })
}

/// A shared picture in `rect`, cut to it (`object-fit: cover`): the
/// server's 400 thumbnail when it has one, its colour until it arrives.
fn picture(ui: &Ui, app: &AppCtx, theme: &Theme, att: &Attachment, rect: Rect, radius: f32) {
    let c = theme.c;
    let painter = ui.painter();
    let url = if att.thumbnail {
        format!("{}?size=400", pictures::original_url(att))
    } else {
        pictures::original_url(att)
    };
    match app.images.shown(ui.ctx(), &url, Fit::Inline) {
        ImageState::Ready(texture) => {
            painter.add(
                egui::epaint::RectShape::filled(rect, corner(radius), Color32::WHITE).with_texture(
                    texture.id(),
                    cover_uv(texture.resolution_vec2(), rect.size()),
                ),
            );
        }
        _ => {
            let under = pictures::placeholder(att).unwrap_or(c.panel);
            painter.rect_filled(rect, corner(radius), under);
        }
    }
    painter.rect_stroke(
        rect,
        corner(radius),
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
}

/// The server's newest shared files, fetched again once a channel of it
/// has a newer message.
fn shared_files(ui: &Ui, app: &AppCtx, detail: &ServerDetail) -> Vec<SharedFile> {
    let server = detail.server.id;
    let key = app.client.with_state(|s| {
        detail
            .channels
            .iter()
            .filter_map(|ch| s.read.get(&ch.id).and_then(|r| r.latest_order))
            .max()
    });
    state::with(ui.ctx(), |s| {
        let entry = s.shared.entry(server).or_insert_with(|| SharedFiles {
            key,
            shown: Vec::new(),
            pending: Some(fetch_shared(app, server)),
            retry_at: None,
        });
        if let Some(files) = entry.pending.as_ref().and_then(Pending::take) {
            // A failed fetch keeps what was there and asks again later.
            if let Some(files) = files {
                entry.shown = files;
                entry.retry_at = None;
            } else {
                entry.retry_at = Some(Instant::now() + missed::RETRY_AFTER);
                ui.ctx().request_repaint_after(missed::RETRY_AFTER);
            }
            entry.pending = None;
        }
        let retry = entry.retry_at.is_some_and(|at| Instant::now() >= at);
        if (entry.key != key || retry) && entry.pending.is_none() {
            entry.key = key;
            entry.retry_at = None;
            entry.pending = Some(fetch_shared(app, server));
        }
        entry.shown.clone()
    })
}

fn fetch_shared(app: &AppCtx, server: Uuid) -> Pending<Option<Vec<SharedFile>>> {
    let http = app.client.http().clone();
    Pending::spawn(app.client, async move {
        http.shared_files(server, SHARED_LIMIT).await.ok()
    })
}

/// Whether "Geteilt" names each file's channel: only where the files shown
/// come from more than one.
fn tags_channels(files: &[SharedFile]) -> bool {
    files.iter().any(|f| f.channel_id != files[0].channel_id)
}

/// "Geteilt" (GEL-75): tiles of [`TILE`] for pictures and files alike,
/// as many per row as fit (`repeat(auto-fill, 160px)`, gap 14 12), never
/// stretched; under each the sender's avatar 18, name and time. A picture
/// carries the channel top right where the files come from more than one
/// channel (`tags_channels`); a file shows its icon, name and size. A
/// click opens the channel at the message. Returns the bottom.
fn shared(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    detail: &ServerDetail,
    (left, top, width): (f32, f32, f32),
    files: &[SharedFile],
) -> f32 {
    let c = theme.c;
    let server = detail.server.id;
    let heading = Block::single(ui, servers::overview_shared(), HEADING, c.text);
    heading.paint(ui.painter(), pos2(left, top));
    heading_said(
        ui,
        "shared",
        servers::overview_shared(),
        pos2(left, top),
        &heading,
    );
    let y = top + heading.height() + space::S3;
    let chats: Vec<(Uuid, String)> = detail
        .channels
        .iter()
        .filter(|ch| missed::has_chat(ch.kind))
        .map(|ch| (ch.id, common::channel_tag(ch.kind, ch.name())))
        .collect();
    let several = tags_channels(files);
    let channel_name = |id: Uuid| {
        chats
            .iter()
            .find(|(c, _)| *c == id)
            .map(|(_, n)| n.as_str())
    };
    let cols = (((width + TILE_GAP_X) / (TILE.x + TILE_GAP_X)).floor() as usize).max(1);
    // The tile and, 7 under it, the 18-high sender line.
    let item_h = TILE.y + 7.0 + 18.0;
    let radius = theme.radius.sm;
    let now = Utc::now();
    let spoilers_shown = spoilers_shown(ui, detail);
    for (n, f) in files.iter().enumerate() {
        let covered = f.attachment.spoiler && !spoilers_shown;
        let at = pos2(
            left + (n % cols) as f32 * (TILE.x + TILE_GAP_X),
            y + (n / cols) as f32 * (item_h + TILE_GAP_Y),
        );
        let tile = Rect::from_min_size(at, TILE);
        let item = Rect::from_min_size(at, vec2(TILE.x, item_h));
        let id = Id::unique(("overview-shared", f.attachment.id));
        let response = common::click(ui, item, id);
        let hot = response.hovered();
        if attachments::is_image(&f.attachment.content_type) {
            crate::widgets::announce(
                &response,
                egui::Role::Button,
                &f.attachment
                    .description
                    .clone()
                    .filter(|_| !covered)
                    .unwrap_or_else(|| {
                        servers::overview_picture_by(&author_shown(app, f.channel_id, &f.author).0)
                    }),
            );
            if covered {
                let label = gelabber_i18n::chat::attachment_spoiler();
                let place = (tile, attachments::RADIUS);
                attachments::paint_spoiler(ui, app.images, &f.attachment, place, label);
            } else {
                picture(ui, app, theme, &f.attachment, tile, radius);
            }
            // The channel, top right, when there is more than one.
            if several && let Some(channel) = channel_name(f.channel_id) {
                let tag = line(ui, channel, text::GROUP, rooms::ON_DARK, TILE.x - 24.0);
                let t = Rect::from_min_max(
                    pos2(tile.right() - 6.0 - tag.width() - 12.0, tile.top() + 6.0),
                    pos2(tile.right() - 6.0, tile.top() + 6.0 + 20.0),
                );
                ui.painter()
                    .rect_filled(t, corner(theme.radius.sm), rooms::CHIP);
                paint_mid(ui.painter(), &tag, t.left() + 6.0, t.center().y);
            }
        } else {
            let name = if covered {
                gelabber_i18n::chat::attachment_spoiler().to_owned()
            } else {
                f.attachment.shown_name()
            };
            crate::widgets::announce(&response, egui::Role::Button, &name);
            ui.painter().rect_filled(tile, corner(radius), c.surface);
            // `.overview-shared__file`: padding 12, the icon 22 at the top,
            // name and size at the bottom.
            icons::paint(
                ui.painter(),
                Icon::File,
                pos2(tile.left() + 12.0, tile.top() + 12.0),
                22.0,
                c.accent_text,
            );
            let size = attachments::format_size(f.attachment.size);
            let meta = match channel_name(f.channel_id).filter(|_| several) {
                Some(channel) => format!("{channel}, {size}"),
                None => size,
            };
            let w = TILE.x - 24.0;
            let second = line(ui, &meta, text::META, c.muted, w);
            let first = line(ui, &name, text::UI.weight(600.0), c.text, w);
            let bottom = tile.bottom() - 12.0;
            second.paint(
                ui.painter(),
                pos2(tile.left() + 12.0, bottom - second.height()),
            );
            first.paint(
                ui.painter(),
                pos2(
                    tile.left() + 12.0,
                    bottom - second.height() - first.height(),
                ),
            );
        }
        ui.painter().rect_stroke(
            tile,
            corner(radius),
            Stroke::new(1.0, if hot { c.border_strong } else { c.border }),
            StrokeKind::Inside,
        );
        // Under it: avatar 18, the name and when.
        let cy = tile.bottom() + 7.0 + 9.0;
        let (author, picture) = author_shown(app, f.channel_id, &f.author);
        common::avatar(
            ui,
            app.images,
            Rect::from_min_size(pos2(at.x, cy - 9.0), Vec2::splat(18.0)),
            Some(f.author.id),
            f.author.shown_name(),
            picture.as_deref(),
            8.0,
            1.0,
            c.bg,
        );
        let style = text::META;
        let when = time::format_when(f.created_at, now);
        let stamp = Block::single(ui, &when, style, c.muted);
        let bot = BotLabel::of(ui, f.author.kind());
        let bot_w = bot_label::width(bot.as_ref());
        let name = line(
            ui,
            &author,
            style.weight(600.0),
            c.text,
            (TILE.x - 24.0 - 6.0 - stamp.width() - bot_w).max(16.0),
        );
        paint_mid(ui.painter(), &name, at.x + 24.0, cy);
        let end = at.x + 24.0 + name.width();
        if let Some(bot) = &bot {
            bot.paint(ui, pos2(end, cy));
        }
        paint_mid(ui.painter(), &stamp, end + bot_w + 6.0, cy);
        common::focus_visible(ui, &response, tile, radius);
        if response.clicked() {
            open_message(ui, app, server, f.channel_id, f.message_id);
        }
    }
    let rows = files.len().div_ceil(cols) as f32;
    y + rows * item_h + (rows - 1.0).max(0.0) * TILE_GAP_Y
}

/// The page with the channel's chat; a voice channel's with it open.
pub(crate) fn chat_path(client: &Client, server: Uuid, channel: Uuid) -> String {
    let voice =
        client.with_state(|s| s.channel(channel).map(|ch| ch.kind)) == Some(ChannelKind::Voice);
    if voice {
        voice::chat::path(server, channel)
    } else {
        format!("/s/{server}/c/{channel}")
    }
}

/// The channel's page at `message`; a voice channel's with its chat open.
pub(crate) fn open_message(ui: &Ui, app: &mut AppCtx, server: Uuid, channel: Uuid, message: Uuid) {
    chat::open_at(ui.ctx(), channel, message);
    app.nav.navigate(&chat_path(app.client, server, channel));
}

// ----------------------------------------------------------- the rest

fn failed_id(server: Uuid) -> Id {
    Id::unique(("gelabber-overview-failed", server))
}

/// `LoadError` "Der Server konnte nicht geladen werden." with "Erneut
/// versuchen" ("Wird geladen…" while it runs) at the page's 24px padding;
/// false while the server just loads.
pub(crate) fn load_error(ui: &mut Ui, app: &AppCtx, rect: Rect, server: Uuid) -> bool {
    let op = app
        .client
        .with_state(|s| s.op(&format!("server:{server}")).cloned());
    let ctx = ui.ctx().clone();
    let failed_before: bool = ctx.data(|d| d.get_temp(failed_id(server))).unwrap_or(false);
    let failed = matches!(op, Some(gelabber_client::OpState::Failed(_)));
    let pending = matches!(op, Some(gelabber_client::OpState::Pending));
    if failed != failed_before && !pending {
        ctx.data_mut(|d| d.insert_temp(failed_id(server), failed));
    }
    // The error stays while the retry runs, as a query keeps its error.
    if !failed && !(pending && failed_before) {
        return false;
    }
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let area = Rect::from_min_size(
        pos2(rect.left() + 24.0, rect.top() + 24.0),
        Vec2::new(rect.width() - 48.0, 200.0),
    );
    let msg = servers::load_server();
    let block = Block::wrapped(ui, msg, text::BODY, c.text, area.width() - 30.0);
    let h = 20.0 + block.height() + 12.0 + 32.0;
    let r = Rect::from_min_size(area.min, Vec2::new(area.width(), h));
    ui.painter()
        .rect_filled(r, corner(theme.radius.sm), mix(c.panel, c.danger_bg, 0.18));
    let bar = Rect::from_min_max(r.min, pos2(r.left() + 3.0, r.bottom()));
    ui.painter()
        .with_clip_rect(bar)
        .rect_filled(r, corner(theme.radius.sm), c.danger);
    let text_rect = Rect::from_min_size(pos2(r.left() + 15.0, r.top() + 10.0), block.size());
    block.paint(ui.painter(), text_rect.min);
    ui.interact(
        text_rect,
        Id::unique(("overview-load-error", server)),
        egui::Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, msg));
    let label = gelabber_i18n::common::try_again();
    let bw = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 26.0;
    let br = Rect::from_min_size(
        pos2(r.left() + 15.0, r.top() + 10.0 + block.height() + 12.0),
        Vec2::new(bw, 32.0),
    );
    let button = Button::new(label)
        .small()
        .pending(pending.then_some(gelabber_i18n::common::loading()));
    if ui.put(br, button).clicked() && !pending {
        app.client.refresh_server(server);
    }
    true
}

/// `MainSkeleton kind="overview"` while the server loads: a few quiet bars.
fn skeleton(ui: &Ui, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let k = crate::widgets::skeleton::pulse(ui);
    let left = rect.left() + 32.0;
    let bars = [
        (84.0, 260.0, 32.0),
        (124.0, 120.0, 16.0),
        (172.0, 680.0, 120.0),
    ];
    for (top, w, h) in bars {
        let bar = Rect::from_min_size(pos2(left, rect.top() + top), Vec2::new(w, h));
        ui.painter().rect_filled(
            bar,
            corner(theme.radius.sm),
            theme.c.surface.gamma_multiply(k),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(n: u128, message: u128) -> SharedFile {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(n), "filename": format!("f{n}.pdf"),
            "content_type": "application/pdf", "size": 1,
            "message_id": Uuid::from_u128(message), "channel_id": Uuid::from_u128(1),
            "author": {"id": Uuid::from_u128(7), "name": "tino", "avatar_url": null},
            "created_at": "2026-11-23T22:00:00Z",
        }))
        .expect("file")
    }

    #[test]
    fn the_greeting_follows_the_hour() {
        for (hour, part) in [
            (0, Daytime::Evening),
            (4, Daytime::Evening),
            (5, Daytime::Morning),
            (10, Daytime::Morning),
            (11, Daytime::Day),
            (17, Daytime::Day),
            (18, Daytime::Evening),
            (23, Daytime::Evening),
        ] {
            assert_eq!(daytime(hour), part, "{hour}:00");
        }
        assert_eq!(greeting("Rafi", 5), "Guten Morgen, Rafi");
        assert_eq!(greeting("Rafi", 12), "Guten Tag, Rafi");
        assert_eq!(greeting("Rafi", 22), "Guten Abend, Rafi");
    }

    #[test]
    fn shared_names_the_channels_only_where_the_files_come_from_several() {
        let mut files: Vec<SharedFile> = (1..=2).map(|n| file(n, 100 + n)).collect();
        assert!(!tags_channels(&files));
        assert!(!tags_channels(&[]));
        files[1].channel_id = Uuid::from_u128(2);
        assert!(tags_channels(&files));
    }
}
