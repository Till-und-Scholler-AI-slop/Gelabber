//! The inbox (GEL-221): the account's recent mentions across servers and
//! DMs from `GET /me/mentions`, and its unread conversations from the
//! read state, each opening where it points. The web client offers the
//! same panel.

use std::collections::HashMap;

use egui::{Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{AuthorKind, ChannelKind, InboxMention, ReadTarget, State, Timestamp};
use gelabber_i18n::{common as common_texts, forums, notifications, shell};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::screens::chat::{mentions, poll, time};
use crate::screens::shell::{channel_sidebar, common};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{
    Avatar, AvatarSize, Button, IconButton, Modal, ModalWidth, float, mention_badge,
};

/// What the open inbox shows: its tab, and on "Ungelesen" the one server
/// it is filtered to, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxView {
    Mentions,
    Unread { server: Option<Uuid> },
}

pub struct Inbox {
    pub view: InboxView,
    /// The mentions were asked for since it opened.
    fetched: bool,
    /// The details of servers with unread channels were asked for.
    details_asked: bool,
}

impl Inbox {
    pub fn new(view: InboxView) -> Self {
        Self {
            view,
            fetched: false,
            details_asked: false,
        }
    }
}

// ---------------------------------------------------------------- unread

/// Where an unread conversation is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Dm,
    Text(Uuid),
    /// A voice channel's chat (GEL-211).
    Voice(Uuid),
    /// A followed post of a forum (GEL-272).
    Post(Uuid),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UnreadRow {
    pub channel: Uuid,
    pub place: Place,
    pub name: String,
    pub avatar: Option<String>,
    /// A DM's other person, whose tint its initials sit on; `None` for a
    /// group, which goes by its name.
    pub person: Option<Uuid>,
    pub unread: i64,
    pub mentions: i64,
}

/// One heading's conversations: the DMs (`server` is `None`) or a server's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UnreadGroup {
    pub server: Option<(Uuid, String)>,
    pub rows: Vec<UnreadRow>,
}

/// The conversations with unread messages, muted ones left out: the DMs
/// first in their list's order, then each server in the rail's order with
/// its channels in the sidebar's, a forum's followed posts in its place.
/// `only` keeps one server (and no DMs).
/// Also the servers whose details are missing, whose channels cannot be
/// named yet.
pub(crate) fn unread_groups(
    s: &State,
    now: Timestamp,
    only: Option<Uuid>,
) -> (Vec<UnreadGroup>, Vec<Uuid>) {
    let row_of = |channel: Uuid| {
        s.read
            .get(&channel)
            .filter(|r| r.unread_count > 0 && !r.is_muted(now))
            .map(|r| {
                let mentions = if r.level == gelabber_client::NotificationLevel::None {
                    0
                } else {
                    r.mention_count.max(0)
                };
                (r.unread_count, mentions)
            })
    };
    let mut groups = Vec::new();
    if only.is_none() {
        let rows: Vec<UnreadRow> = s
            .dms
            .iter()
            .filter_map(|dm| {
                let (unread, mentions) = row_of(dm.id())?;
                let (name, avatar) = s.conversation_face(dm.id())?;
                Some(UnreadRow {
                    channel: dm.id(),
                    place: Place::Dm,
                    name,
                    avatar,
                    person: s.dm(dm.id()).map(|dm| dm.peer.id),
                    unread,
                    mentions,
                })
            })
            .collect();
        if !rows.is_empty() {
            groups.push(UnreadGroup { server: None, rows });
        }
    }
    let posts = s.followed_posts();
    let mut missing = Vec::new();
    for server in s.servers.iter().filter(|v| only.is_none_or(|o| o == v.id)) {
        let Some(detail) = s.detail(server.id) else {
            if s.read.values().any(|r| r.server_id == Some(server.id)) {
                missing.push(server.id);
            }
            continue;
        };
        let row = |channel: Uuid, place: Place, name: String| {
            let (unread, mentions) = row_of(channel)?;
            Some(UnreadRow {
                channel,
                place,
                name,
                avatar: None,
                person: None,
                unread,
                mentions,
            })
        };
        let mut rows: Vec<UnreadRow> = Vec::new();
        for id in channel_sidebar::channel_order(detail) {
            let Some(ch) = detail.channels.iter().find(|c| c.id == id) else {
                continue;
            };
            let place = match ch.kind {
                ChannelKind::Voice => Place::Voice(server.id),
                kind if kind.holds_posts() => {
                    let of_forum = posts.iter().filter(|(_, post)| post.forum == id);
                    rows.extend(of_forum.filter_map(|(id, post)| {
                        let name = forums::place(ch.name(), &post.title);
                        row(*id, Place::Post(server.id), name)
                    }));
                    continue;
                }
                _ => Place::Text(server.id),
            };
            rows.extend(row(id, place, ch.name().to_owned()));
        }
        if !rows.is_empty() {
            groups.push(UnreadGroup {
                server: Some((server.id, server.name.clone())),
                rows,
            });
        }
    }
    (groups, missing)
}

fn unread_path(row: &UnreadRow) -> String {
    match row.place {
        Place::Dm => format!("/d/{}", row.channel),
        Place::Text(server) | Place::Post(server) => format!("/s/{server}/c/{}", row.channel),
        Place::Voice(server) => crate::screens::voice::chat::path(server, row.channel),
    }
}

// -------------------------------------------------------------- mentions

/// Where a mention opens: its conversation at the message (`?m=`), a
/// voice channel's with its chat open.
pub(crate) fn mention_path(m: &InboxMention) -> String {
    let (channel, id) = (m.message.channel_id, m.message.id);
    match (m.channel_kind, m.server_id) {
        (ChannelKind::Voice, Some(server)) => {
            format!("/s/{server}/c/{channel}?m={id}#chat")
        }
        (_, Some(server)) => format!("/s/{server}/c/{channel}?m={id}"),
        _ => format!("/d/{channel}?m={id}"),
    }
}

struct Writer {
    id: Uuid,
    name: String,
    kind: AuthorKind,
    avatar: Option<String>,
}

struct MentionRow {
    path: String,
    /// None before a content notice not confirmed yet (GEL-264).
    author: Option<Writer>,
    place: String,
    when: String,
    text: String,
}

/// The loaded mentions as rows, whoever the account blocks left out.
fn mention_rows(s: &State, now: Timestamp) -> Vec<MentionRow> {
    let me = s.me().map(|m| (m.id, m.name.clone()));
    let channels = mentions::known_channels(s);
    s.mentions
        .entries
        .iter()
        .filter(|m| !s.blocks_user(m.message.author.id))
        .map(|m| {
            let message = &m.message;
            let listed = m.forum_id.unwrap_or(message.channel_id);
            // Behind a content notice not confirmed yet (GEL-264): only
            // where it is.
            let hidden = m
                .server_id
                .is_some_and(|server| s.content_hidden(server, listed));
            let dm = s.conversation_face(message.channel_id);
            let place = match (m.server_name.as_deref(), m.channel_kind) {
                (Some(server), ChannelKind::Voice) => format!(
                    "{server} · {}",
                    gelabber_i18n::chat::toast_voice_chat(m.channel_name())
                ),
                (Some(server), _) => match &m.forum_name {
                    Some(forum) if hidden => format!("{server} · {forum}"),
                    Some(forum) => {
                        format!("{server} · {}", forums::place(forum, m.channel_name()))
                    }
                    None => format!("{server} · #{}", m.channel_name()),
                },
                (None, _) => format!(
                    "{} · {}",
                    shell::switcher_dm_detail(),
                    dm.as_ref()
                        .map_or(message.author.name.as_str(), |(name, _)| name.as_str())
                ),
            };
            let mut names: HashMap<String, String> = m
                .server_id
                .and_then(|server| s.detail(server))
                .map(mentions::server_names)
                .unwrap_or_default();
            if let Some((id, name)) = &me {
                names.entry(id.to_string()).or_insert_with(|| name.clone());
            }
            for (id, name) in s
                .conversation_people(message.channel_id)
                .unwrap_or_default()
            {
                names.insert(id.to_string(), name);
            }
            if hidden {
                return MentionRow {
                    path: mention_path(m),
                    author: None,
                    place,
                    when: time::format_when(message.created_at, now),
                    text: gelabber_i18n::servers::content_notice_hidden().to_owned(),
                };
            }
            let readable = poll::one_line(message, &names, &channels);
            let text = crate::platform::notify::rules::preview_text(
                &readable,
                &message.attachments,
                message.gif.is_some(),
            );
            MentionRow {
                path: mention_path(m),
                author: Some(Writer {
                    id: message.author.id,
                    name: message.author.name.clone(),
                    kind: message.author.kind(),
                    avatar: message.author.avatar_url.clone(),
                }),
                place,
                when: time::format_when(message.created_at, now),
                text,
            }
        })
        .collect()
}

// ------------------------------------------------------------------ show

/// How far above the list's end the next page is asked for.
const MORE_AHEAD: f32 = 240.0;

enum Act {
    Open(String),
    MarkRead(Uuid),
    MarkAll(Option<(Uuid, String)>),
    Tab(InboxView),
    Saved,
    Retry,
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, inbox: &mut Inbox) -> bool {
    let ctx = ui.ctx().clone();
    let view = inbox.view;
    if !inbox.fetched {
        inbox.fetched = true;
        app.client.load_mentions();
    }
    let now = app.client.http().server_now();
    let mut act = None;
    let title = shell::inbox_title();
    let output = Modal::new("inbox", title).width(ModalWidth::Wide).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            tabs(ui, app, view, &mut act);
            ui.add_space(16.0);
            match view {
                InboxView::Mentions => mentions_tab(ui, app, now, &mut act),
                InboxView::Unread { server } => unread_tab(ui, app, inbox, server, now, &mut act),
            }
        },
        None,
    );
    match act {
        Some(Act::Open(path)) => {
            app.nav.navigate(&path);
            return false;
        }
        Some(Act::MarkRead(channel)) => app.client.mark_conversation_read(channel),
        Some(Act::MarkAll(None)) => super::notify::mark_everything_read(app.client),
        Some(Act::MarkAll(Some((server, name)))) => app.client.mark_read_with_undo(
            ReadTarget::Server(server),
            notifications::done_marked_read(&name),
        ),
        Some(Act::Tab(view)) => {
            if view == InboxView::Mentions && inbox.view != view {
                app.client.load_mentions();
            }
            inbox.view = view;
        }
        Some(Act::Saved) => {
            super::open_saved(&ctx, app.client);
            return false;
        }
        Some(Act::Retry) => {
            let failed = app.client.with_state(|s| s.mentions.failed);
            if failed == Some(gelabber_client::store::MentionRead::Older) {
                app.client.load_older_mentions();
            } else {
                app.client.load_mentions();
            }
        }
        None => {}
    }
    !output.close_requested
}

/// "Erwähnungen" and "Ungelesen", and beside them the way to what you saved
/// (GEL-120), which has a dialog of its own.
fn tabs(ui: &mut Ui, app: &AppCtx, view: InboxView, act: &mut Option<Act>) {
    let saved = app
        .client
        .with_state(|s| s.bookmarks.is_some().then(|| s.reminders_due() as u64));
    let saved = saved.map(|due| match due {
        0 => gelabber_i18n::chat::bookmarks_title().to_owned(),
        due => gelabber_i18n::chat::bookmarks_title_due(due),
    });
    let names = [shell::inbox_tab_mentions(), shell::inbox_tab_unread()];
    let at = usize::from(matches!(view, InboxView::Unread { .. }));
    let size = vec2(ui.available_width(), 32.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut strip = rect;
    let button = saved
        .as_deref()
        .map(|label| Button::new(label).small().ghost());
    if let Some(button) = button {
        let width = button.natural_width(ui);
        let place = Rect::from_min_max(pos2(rect.right() - width, rect.top()), rect.max);
        strip.max.x = place.left() - 8.0;
        if ui.put(place, button).clicked() {
            *act = Some(Act::Saved);
        }
    }
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(strip));
    if let Some(i) = float::strip(&mut ui, "inbox-tab", &names, Some(at)).filter(|i| *i != at) {
        *act = Some(Act::Tab(match i {
            0 => InboxView::Mentions,
            _ => InboxView::Unread { server: None },
        }));
    }
}

/// A muted line where a list is empty or loads.
fn note(ui: &mut Ui, words: &str) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let block = Block::wrapped(ui, words, text::BODY, c.muted, width);
    let (rect, response) = ui.allocate_exact_size(vec2(width, block.height()), Sense::hover());
    block.paint(ui.painter(), rect.min);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words));
}

fn mentions_tab(ui: &mut Ui, app: &mut AppCtx, now: Timestamp, act: &mut Option<Act>) {
    let (rows, loaded, loading, failed, has_more) = app.client.with_state(|s| {
        (
            mention_rows(s, now),
            s.mentions.loaded,
            s.mentions.loading,
            s.mentions.failed,
            s.mentions.has_more,
        )
    });
    use gelabber_client::store::MentionRead;
    if failed == Some(MentionRead::First) || (!loaded && failed.is_some()) {
        note(ui, shell::inbox_mentions_failed());
        ui.add_space(12.0);
        if ui
            .add(Button::new(common_texts::try_again()).small())
            .clicked()
        {
            *act = Some(Act::Retry);
        }
        return;
    }
    if !loaded {
        note(ui, common_texts::loading());
        return;
    }
    if rows.is_empty() && !has_more {
        note(ui, shell::inbox_mentions_empty());
        return;
    }
    let mut last_top = None;
    for row in &rows {
        last_top = Some(mention_row(ui, app, row, act));
    }
    match failed {
        Some(_) => {
            ui.add_space(12.0);
            note(ui, shell::inbox_mentions_failed());
            ui.add_space(8.0);
            if ui
                .add(Button::new(common_texts::try_again()).small())
                .clicked()
            {
                *act = Some(Act::Retry);
            }
        }
        None if loading == Some(MentionRead::Older) => {
            ui.add_space(12.0);
            note(ui, common_texts::loading());
        }
        None => {
            // Near the end, the next page.
            let near = last_top.is_none_or(|top| top < ui.clip_rect().bottom() + MORE_AHEAD);
            if near && has_more && loading.is_none() {
                app.client.load_older_mentions();
            }
        }
    }
}

/// Message lines shown at most.
const TEXT_ROWS: usize = 3;

/// One mention: avatar, author and time, where it was written, and a few
/// lines of the message. Returns its top.
fn mention_row(ui: &mut Ui, app: &AppCtx, row: &MentionRow, act: &mut Option<Act>) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let writer = row.author.as_ref();
    let left = 12.0 + writer.map_or(0.0, |_| 36.0 + 12.0);
    let inner = width - left - 12.0;
    let head = writer.map_or(&row.place, |writer| &writer.name);
    let author = common::line(ui, head, text::UI.weight(700.0), c.text, inner * 0.6);
    let bot = writer.and_then(|writer| BotLabel::of(ui, writer.kind));
    let author_w = author.width() + bot_label::width(bot.as_ref());
    let when = common::line(ui, &row.when, text::META, c.muted, inner - author_w - 8.0);
    let place = writer.map(|_| common::line(ui, &row.place, text::META, c.muted, inner));
    let place_h = place.as_ref().map_or(0.0, |place| 2.0 + place.height());
    let mut job = text::job(&row.text, text::BODY, c.text, Some(inner));
    job.wrap.max_rows = TEXT_ROWS;
    let body = Block::new(ui, job, text::BODY);
    let h = 10.0 + author.height() + place_h + 4.0 + body.height() + 10.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    let label = match writer {
        Some(writer) => {
            let who = bot_label::spoken(&writer.name, writer.kind);
            format!("{who}, {}, {}: {}", row.when, row.place, row.text)
        }
        None => format!("{}, {}: {}", row.place, row.when, row.text),
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if response.hovered() {
            common::fill(painter, rect, theme.radius.sm, c.hover);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        common::focus_visible(ui, &response, rect, theme.radius.sm);
        if let Some(writer) = writer {
            Avatar::new(Some(writer.id), &writer.name)
                .image(writer.avatar.as_deref(), app.images)
                .size(AvatarSize::Md)
                .paint(
                    ui,
                    Rect::from_min_size(rect.min + vec2(12.0, 10.0), Vec2::splat(36.0)),
                );
        }
        let x = rect.left() + left;
        let mut y = rect.top() + 10.0;
        author.paint(painter, pos2(x, y));
        if let Some(bot) = &bot {
            bot.paint(ui, pos2(x + author.width(), y + author.height() / 2.0));
        }
        when.paint(
            painter,
            pos2(x + author_w + 8.0, y + author.height() - when.height()),
        );
        y += author.height();
        if let Some(place) = &place {
            place.paint(painter, pos2(x, y + 2.0));
        }
        y += place_h + 4.0;
        body.paint(painter, pos2(x, y));
    }
    if response.clicked() {
        *act = Some(Act::Open(row.path.clone()));
    }
    rect.top()
}

fn unread_tab(
    ui: &mut Ui,
    app: &mut AppCtx,
    inbox: &mut Inbox,
    server: Option<Uuid>,
    now: Timestamp,
    act: &mut Option<Act>,
) {
    let theme = Theme::of(ui.ctx());
    let (groups, missing, filter, any) = app.client.with_state(|s| {
        let (groups, missing) = unread_groups(s, now, server);
        let filter = server.map(|id| {
            let name = s.server(id).map(|v| v.name.clone()).unwrap_or_default();
            (id, name)
        });
        let any = s
            .read
            .values()
            .any(|r| r.unread_count > 0 && server.is_none_or(|id| r.server_id == Some(id)));
        (groups, missing, filter, any)
    });
    if !inbox.details_asked {
        inbox.details_asked = true;
        for id in missing {
            app.client.refresh_server(id);
        }
    }
    // The filter's chip on the left, "Alles als gelesen markieren" on the
    // right.
    let width = ui.available_width();
    let (bar, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    if let Some((_, name)) = &filter {
        let words = shell::inbox_only(name);
        let block = common::line(ui, &words, text::UI, theme.c.text, width * 0.5);
        let chip = Rect::from_min_size(bar.min, vec2(12.0 + block.width() + 4.0 + 28.0, 32.0));
        common::fill(ui.painter(), chip, theme.radius.sm, theme.c.surface);
        common::paint_mid(ui.painter(), &block, chip.left() + 12.0, chip.center().y);
        let chip_label = ui.interact(
            chip,
            egui::Id::unique("gelabber-inbox-filter"),
            Sense::hover(),
        );
        chip_label.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &words));
        let close = Rect::from_min_size(
            pos2(chip.right() - 30.0, chip.top() + 2.0),
            Vec2::splat(28.0),
        );
        if ui
            .add(
                IconButton::new(Icon::Close, shell::inbox_remove_filter())
                    .size(28.0)
                    .icon_size(14.0)
                    .at(close),
            )
            .clicked()
        {
            *act = Some(Act::Tab(InboxView::Unread { server: None }));
        }
    }
    let all = Button::new(shell::mark_everything_read())
        .small()
        .ghost()
        .disabled(!any);
    let all_w = all.natural_width(ui);
    let at = Rect::from_min_size(pos2(bar.right() - all_w, bar.top()), vec2(all_w, 32.0));
    if ui.put(at, all).clicked() {
        *act = Some(Act::MarkAll(filter.clone()));
    }
    ui.add_space(12.0);
    if groups.is_empty() {
        note(ui, shell::inbox_unread_empty());
        return;
    }
    for (i, group) in groups.iter().enumerate() {
        if i > 0 {
            ui.add_space(16.0);
        }
        let heading = match &group.server {
            Some((_, name)) => name.as_str(),
            None => shell::rail_dms(),
        };
        let block = Block::single(ui, heading, text::GROUP, theme.c.muted);
        let (head, response) =
            ui.allocate_exact_size(vec2(width, block.height() + 6.0), Sense::hover());
        block.paint(ui.painter(), head.min);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, heading));
        for row in &group.rows {
            unread_row(ui, app, row, act);
        }
    }
}

/// One unread conversation: its picture or sign, name and count, the
/// mentions' badge and "Als gelesen markieren".
fn unread_row(ui: &mut Ui, app: &AppCtx, row: &UnreadRow, act: &mut Option<Act>) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let h = 52.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let name = row.name_label();
    let mark_name = shell::inbox_mark_read(&name);
    let mark = Button::new(shell::row_menu_mark_read())
        .name(&mark_name)
        .small()
        .ghost();
    let mark_w = mark.natural_width(ui);
    let mark_rect = Rect::from_min_size(
        pos2(rect.right() - mark_w, rect.center().y - 16.0),
        vec2(mark_w, 32.0),
    );
    let mut right = mark_rect.left() - 8.0;
    let count = shell::inbox_unread_count(row.unread.max(0) as u64);
    let label = if row.mentions > 0 {
        format!(
            "{name}, {count}, {}",
            shell::rail_mentions(row.mentions as u64)
        )
    } else {
        format!("{name}, {count}")
    };
    let open_rect = Rect::from_min_max(rect.min, pos2(right, rect.max.y));
    let response = ui.interact(
        open_rect,
        egui::Id::unique(("gelabber-inbox-unread", row.channel)),
        Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let painter = ui.painter().clone();
    if response.hovered() {
        common::fill(&painter, rect, theme.radius.sm, c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    common::focus_visible(ui, &response, open_rect, theme.radius.sm);
    let sign = Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.center().y - 16.0),
        Vec2::splat(32.0),
    );
    match row.place {
        Place::Dm => Avatar::new(row.person, &row.name)
            .image(row.avatar.as_deref(), app.images)
            .size(AvatarSize::Sm)
            .paint(ui, sign),
        Place::Text(_) => icons::paint_centered(&painter, Icon::Hash, sign, 18.0, c.muted),
        Place::Voice(_) => icons::paint_centered(&painter, Icon::Speaker, sign, 18.0, c.muted),
        Place::Post(_) => icons::paint_centered(&painter, Icon::Forum, sign, 18.0, c.muted),
    }
    if row.mentions > 0 {
        let badge = mention_badge(
            &painter,
            ui,
            pos2(right, rect.center().y + 9.0),
            row.mentions.min(u32::MAX as i64) as u32,
            None,
        );
        right = badge.left() - 8.0;
    }
    let x = sign.right() + 12.0;
    let title = common::line(ui, &name, text::UI.weight(600.0), c.text, right - x);
    let detail = common::line(ui, &count, text::META, c.muted, right - x);
    common::paint_mid(&painter, &title, x, rect.center().y - 9.0);
    common::paint_mid(&painter, &detail, x, rect.center().y + 10.0);
    if ui.put(mark_rect, mark).clicked() {
        *act = Some(Act::MarkRead(row.channel));
    }
    if response.clicked() {
        *act = Some(Act::Open(unread_path(row)));
    }
}

impl UnreadRow {
    /// "#name" for a text channel, the name alone otherwise.
    fn name_label(&self) -> String {
        match self.place {
            Place::Text(_) => format!("#{}", self.name),
            _ => self.name.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use serde_json::{Value, json};

    use super::*;
    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, Reply, click, click_role, launcher, query, wait_for,
        wait_for_label, wait_for_path, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    type Harness<'a> = egui_kittest::Harness<'a, crate::Launcher>;

    const SPIELE: &str = crate::app::testkit::SPIELE;
    const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
    const VOICE: &str = "00000000-0000-4000-8000-0000000000c2";
    const KINO: &str = "00000000-0000-4000-8000-0000000000c5";
    const JONAS_DM: &str = "00000000-0000-4000-8000-0000000000e1";
    const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
    const MIA: &str = "00000000-0000-4000-8000-00000000007d";

    fn read_row(channel: &str, server: Option<&str>, unread: i64, mentions: i64) -> Value {
        json!({
            "channel_id": channel, "server_id": server, "read_message_id": null,
            "read_at": null, "read_order": 0, "membership_at": "2026-01-01T00:00:00Z",
            "suppress_everyone": false, "content_hidden": false,
            "latest_order": unread, "unread_count": unread, "mention_count": mentions,
        })
    }

    fn jonas_dm() -> Value {
        json!({"id": JONAS_DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
               "peer": {"id": JONAS, "name": "Jonas", "avatar_url": null}})
    }

    /// Message `n` mentioning Lena, by `author`, in `channel`.
    fn mention(n: i64, author: (&str, &str), channel: &str, kind: &str) -> Value {
        let dm = kind == "dm";
        json!({
            "message": {
                "id": format!("00000000-0000-4000-8000-{n:012}"), "channel_id": channel,
                "author": {"id": author.0, "name": author.1, "avatar_url": null},
                "content": format!("<@{}> Nachricht {n}", crate::app::testkit::LENA),
                "created_at": "2026-12-17T10:00:00Z", "revision": 0, "created_order": n,
                "mentions": [crate::app::testkit::LENA],
            },
            "server_id": (!dm).then_some(HOME),
            "server_name": (!dm).then_some("Wohnzimmer"),
            "channel_name": (!dm).then_some(if kind == "voice" { "Wohnzimmer" } else { "allgemein" }),
            "channel_kind": kind,
        })
    }

    /// Wohnzimmer with a fifth chat, #kino; Jonas's DM; the mentions in
    /// two pages; Mia is blocked.
    fn api() -> FakeApi {
        api_with(0)
    }

    /// With `more` unread channels beyond the usual five.
    fn api_with(more: usize) -> FakeApi {
        let extra = |n: usize| format!("00000000-0000-4000-8000-0000000009{n:02}");
        FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([jonas_dm()]))),
            ("GET", "/users/me/blocks") => Some(Reply::json(json!([
                {"id": MIA, "name": "Mia", "avatar_url": null, "created_at": "2026-01-01T00:00:00Z"}
            ]))),
            ("GET", "/messages/unread") => {
                let mut rows = json!([
                    read_row(JONAS_DM, None, 2, 0),
                    read_row(ALLGEMEIN, Some(HOME), 3, 1),
                    read_row(SPIELE, Some(HOME), 4, 0),
                    read_row(MUSIK, Some(HOME), 5, 0),
                    read_row(VOICE, Some(HOME), 1, 0),
                    read_row(KINO, Some(HOME), 6, 0),
                ]);
                let list = rows.as_array_mut()?;
                list.extend((0..more).map(|n| read_row(&extra(n), Some(HOME), 1, 0)));
                Some(Reply::json(rows))
            }
            ("GET", "/notification-settings") => Some(Reply::json(json!([]))),
            ("GET", "/me/mentions") => {
                let q = query();
                let page = if q.contains("before=8") {
                    json!({"mentions": [mention(3, (JONAS, "Jonas"), JONAS_DM, "dm")],
                           "has_more": false})
                } else {
                    json!({"mentions": [
                        mention(9, (JONAS, "Jonas"), ALLGEMEIN, "text"),
                        mention(8, (MIA, "Mia"), ALLGEMEIN, "text"),
                    ], "has_more": true})
                };
                Some(Reply::json(page))
            }
            ("PUT", p) if p.ends_with("/read") => Some(Reply::json(json!([]))),
            ("GET", p) if p == format!("/servers/{HOME}") => {
                let mut reply = workspace(method, path)?;
                reply.body["channels"].as_array_mut()?.push(json!({
                    "id": KINO, "server_id": HOME,
                    "category_id": "00000000-0000-4000-8000-0000000000b3",
                    "name": "kino", "kind": "text", "created_at": "2026-01-01T00:00:00Z",
                    "limited": false, "role_ids": []
                }));
                for n in 0..more {
                    reply.body["channels"].as_array_mut()?.push(json!({
                        "id": extra(n), "server_id": HOME, "category_id": null,
                        "name": format!("extra-{n}"), "kind": "text",
                        "created_at": "2026-01-01T00:00:00Z", "limited": false, "role_ids": []
                    }));
                }
                Some(reply)
            }
            _ => workspace(method, path),
        })
    }

    fn mention_label(h: &Harness<'_>, text: &str) -> Option<String> {
        h.query_all_by_role(Role::Button)
            .filter_map(|n| n.accesskit_node().label())
            .find(|l| l.contains(text))
    }

    /// The node labelled `label` in the inbox, not on the rail (an unread
    /// DM's avatar there has the same name).
    fn in_inbox(h: &Harness<'_>, label: &str) -> Option<egui::accesskit::NodeId> {
        h.query_all_by_label(label)
            .find(|n| n.rect().left() > 64.0)
            .map(crate::app::testkit::id_of)
    }

    fn mention_requests(api: &FakeApi) -> usize {
        api.seen
            .lock()
            .iter()
            .filter(|r| *r == "GET /me/mentions")
            .count()
    }

    /// The rail's button opens the inbox on the mentions, newest first,
    /// with where each was written; Mia, who is blocked, is left out, and
    /// the next page is asked for before the last entry. Strg+I closes it
    /// and opens it again, which reads the mentions anew.
    #[test]
    fn the_rail_button_and_ctrl_i_open_the_mentions() {
        let _config = TempConfig::new("inbox-mentions");
        let api = api();
        let mut h = launcher(&api, "/d");
        let client = h.state_mut().app().expect("the app").client().clone();
        wait_for(&mut h, "the blocks", |_| {
            client.with_state(|s| s.blocks.is_some())
        });
        wait_for_label(&mut h, "Posteingang");
        click_role(&mut h, Role::Button, "Posteingang");
        wait_for(&mut h, "the older page", |h| {
            mention_label(h, "Nachricht 3").is_some()
        });
        assert!(api.asked("GET /api/me/mentions?limit=30"));
        assert!(api.asked("GET /api/me/mentions?before=8&limit=30"));
        let rows: Vec<String> = h
            .query_all_by_role(Role::Button)
            .filter_map(|n| n.accesskit_node().label())
            .filter(|l| l.contains("@Lena Nachricht"))
            .collect();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert!(rows[0].starts_with("Jonas,") && rows[0].contains("Wohnzimmer · #allgemein"));
        assert!(rows[1].contains("Direktnachricht · Jonas"), "{rows:?}");
        assert!(mention_label(&h, "Nachricht 8").is_none(), "Mia is blocked");

        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
        wait_for(&mut h, "the inbox to close", |h| {
            h.query_by_label("Erwähnungen").is_none()
        });
        let before = mention_requests(&api);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
        wait_for_label(&mut h, "Erwähnungen");
        wait_for(&mut h, "the mentions read anew", |_| {
            mention_requests(&api) > before
        });
    }

    /// The tab one is on is filled as a chosen row is, never in the accent
    /// of a button to press.
    #[test]
    fn the_chosen_tab_is_filled_like_a_chosen_row() {
        let _config = TempConfig::new("inbox-tab-fill");
        let api = api();
        let mut h = launcher(&api, "/d");
        wait_for_label(&mut h, "Posteingang");
        click_role(&mut h, Role::Button, "Posteingang");
        wait_for_label(&mut h, "Erwähnungen");
        h.run_steps(4);
        let tab = h
            .get_by_role_and_label(Role::RadioButton, "Erwähnungen")
            .rect();
        let fills: Vec<egui::Color32> = h
            .output()
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(r) if (r.rect.center() - tab.center()).length() < 1.0 => {
                    Some(r.fill)
                }
                _ => None,
            })
            .collect();
        // The colours of what floats, as a menu draws its rows.
        let c = crate::theme::on_page(&h.ctx, || Theme::of(&h.ctx).c);
        assert!(fills.contains(&c.selected), "{fills:?}");
        assert!(!fills.contains(&c.accent), "{fills:?}");
    }

    /// A mention opens its conversation at the message, which the chat
    /// then looks up, and the inbox closes.
    #[test]
    fn a_mention_opens_its_message() {
        let _config = TempConfig::new("inbox-open-mention");
        let api = api();
        let mut h = launcher(&api, "/d");
        wait_for_label(&mut h, "Posteingang");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
        wait_for(&mut h, "the mention", |h| {
            mention_label(h, "Nachricht 9").is_some()
        });
        let label = mention_label(&h, "Nachricht 9").expect("the row");
        assert!(
            label.ends_with("Wohnzimmer · #allgemein: @Lena Nachricht 9"),
            "{label}"
        );
        click_role(&mut h, Role::Button, &label);
        wait_for_path(&mut h, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        let message = "00000000-0000-4000-8000-000000000009";
        wait_for(&mut h, "the message looked up", |_| {
            api.asked_starting(&format!(
                "GET /api/channels/{ALLGEMEIN}/messages/{message}/context"
            ))
        });
        assert!(
            h.query_by_label("Erwähnungen").is_none(),
            "the inbox closed"
        );
    }

    /// "Ungelesen": the DMs first, then Wohnzimmer's channels in the
    /// sidebar's order with their counts; "Als gelesen markieren" marks one.
    #[test]
    fn the_unread_tab_lists_and_marks_conversations() {
        let _config = TempConfig::new("inbox-unread");
        let api = api();
        let mut h = launcher(&api, "/d");
        wait_for_label(&mut h, "Posteingang");
        click_role(&mut h, Role::Button, "Posteingang");
        click(&mut h, "Ungelesen");
        wait_for_label(&mut h, "#kino, 6 ungelesene Nachrichten");
        let headings: Vec<String> = h
            .query_all_by_role(Role::Heading)
            .filter_map(|n| n.accesskit_node().label())
            .filter(|l| l != "Posteingang")
            .collect();
        assert_eq!(headings, ["Direktnachrichten", "Wohnzimmer"]);
        assert!(
            h.query_by_label("#allgemein, 3 ungelesene Nachrichten, 1 Erwähnung")
                .is_some()
        );
        assert!(in_inbox(&h, "Jonas, 2 ungelesene Nachrichten").is_some());
        click(&mut h, "#spiele als gelesen markieren");
        wait_for(&mut h, "the mark", |_| {
            api.saw(&format!("PUT /channels/{SPIELE}/read"))
        });
        crate::app::testkit::click_node(&mut h, "Jonas's row", |h| {
            in_inbox(h, "Jonas, 2 ungelesene Nachrichten")
        });
        wait_for_path(&mut h, &format!("/d/{JONAS_DM}"));
    }

    /// The overview's "1 weiterer Kanal" opens "Ungelesen" with only
    /// Wohnzimmer: no DMs, and "Alles als gelesen markieren" marks the
    /// server alone. Without the filter the DMs are back.
    #[test]
    fn more_channels_open_the_unread_of_their_server() {
        let _config = TempConfig::new("inbox-more-channels");
        let api = api_with(2);
        let mut h = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut h, "1 weiterer Kanal");
        click(&mut h, "1 weiterer Kanal");
        wait_for_label(&mut h, "Nur Wohnzimmer");
        wait_for_label(&mut h, "#kino, 6 ungelesene Nachrichten");
        assert!(in_inbox(&h, "Jonas, 2 ungelesene Nachrichten").is_none());
        click_role(&mut h, Role::Button, "Alles als gelesen markieren");
        wait_for(&mut h, "the server marked", |_| {
            api.saw(&format!("PUT /servers/{HOME}/read"))
        });
        assert!(!api.saw("PUT /messages/read-all"));
        click(&mut h, "Filter entfernen");
        wait_for(&mut h, "the DMs back", |h| {
            in_inbox(h, "Jonas, 2 ungelesene Nachrichten").is_some()
        });
        assert!(h.query_by_label("Nur Wohnzimmer").is_none());
    }

    /// A group's heading and its rows' names, unread and mentions.
    type Outline = (Option<String>, Vec<(String, i64, i64)>);

    fn state_of(value: Value) -> State {
        let mut s = State::default();
        s.dms = serde_json::from_value(value["dms"].clone()).unwrap();
        s.servers = serde_json::from_value(value["servers"].clone()).unwrap();
        for detail in value["details"].as_array().unwrap() {
            let detail: gelabber_client::ServerDetail =
                serde_json::from_value(detail.clone()).unwrap();
            s.server_details.insert(detail.server.id, detail);
        }
        s.apply_read_states(serde_json::from_value(value["read"].clone()).unwrap());
        s
    }

    /// The grouping: DMs first, servers in the rail's order and their
    /// channels in the sidebar's, muted ones and read ones left out, a
    /// filter keeping one server; a server without its details is named
    /// to be read.
    #[test]
    fn unread_groups_follow_the_rail_and_leave_out_muted() {
        let reply = workspace("GET", &format!("/servers/{HOME}")).unwrap();
        let other = "00000000-0000-4000-8000-0000000000a9";
        let mut servers = workspace("GET", "/servers").unwrap().body;
        servers.as_array_mut().unwrap().insert(
            0,
            json!({"id": other, "name": "Spielplatz", "owner_id": JONAS,
                "icon_url": null, "created_at": "2026-01-01T00:00:00Z", "role": "member",
                "default_notify_level": "all", "afk_timeout_s": 900,
                "description": "", "join_approval": false, "join_message_required": false,
                "role_choice": false, "needs_rules": false,
                "adult": false, "adult_notice": false, "channel_notices": [],
                "permissions": [], "blocked": false, "member_permissions": []}),
        );
        let mut muted = read_row(SPIELE, Some(HOME), 4, 2);
        muted["muted"] = json!(true);
        let s = state_of(json!({
            "dms": [jonas_dm()],
            "servers": servers,
            "details": [reply.body],
            "read": [
                read_row(MUSIK, Some(HOME), 5, 0),
                read_row(ALLGEMEIN, Some(HOME), 3, 1),
                muted,
                read_row(VOICE, Some(HOME), 0, 0),
                read_row(JONAS_DM, None, 2, 0),
                read_row("00000000-0000-4000-8000-0000000000f1", Some(other), 1, 0),
            ],
        }));
        let now = chrono::Utc::now();
        let (groups, missing) = unread_groups(&s, now, None);
        let outline: Vec<Outline> = groups
            .iter()
            .map(|g| {
                (
                    g.server.as_ref().map(|(_, n)| n.clone()),
                    g.rows
                        .iter()
                        .map(|r| (r.name_label(), r.unread, r.mentions))
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            outline,
            [
                (None, vec![("Jonas".into(), 2, 0)]),
                (
                    Some("Wohnzimmer".into()),
                    vec![("#allgemein".into(), 3, 1), ("#musik".into(), 5, 0)]
                ),
            ]
        );
        assert_eq!(missing, [other.parse::<Uuid>().unwrap()]);
        let home: Uuid = HOME.parse().unwrap();
        let (only, _) = unread_groups(&s, now, Some(home));
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].server.as_ref().map(|(id, _)| *id), Some(home));
    }

    /// A mention opens at its message: a voice channel's with its chat.
    #[test]
    fn a_mention_leads_to_its_message() {
        let path = |kind| {
            let m: InboxMention =
                serde_json::from_value(mention(9, (JONAS, "Jonas"), ALLGEMEIN, kind)).unwrap();
            mention_path(&m)
        };
        let m = "00000000-0000-4000-8000-000000000009";
        assert_eq!(path("text"), format!("/s/{HOME}/c/{ALLGEMEIN}?m={m}"));
        assert_eq!(path("voice"), format!("/s/{HOME}/c/{ALLGEMEIN}?m={m}#chat"));
        assert_eq!(path("dm"), format!("/d/{ALLGEMEIN}?m={m}"));
    }
}
