//! The inbox (GEL-221): all that is the account's own over every server and
//! DM, in four tabs of one window. Its recent mentions (`GET /me/mentions`),
//! its unread conversations, what it saved for later (saved.rs) and what
//! it scheduled (scheduled.rs). Every row leads where it points.

use std::collections::{HashMap, HashSet};

use egui::{Id, Key, Modifiers, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{
    ChannelKind, InboxMention, Message, ReadTarget, ServerEmoji, State, Timestamp,
};
use gelabber_i18n::{chat as chat_texts, forums, notifications, shell};
use uuid::Uuid;

use super::{saved, scheduled};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::chat::content::{self, RoleTag};
use crate::screens::chat::lookup;
use crate::screens::chat::mentions::{self, Channels};
use crate::screens::chat::own_emoji::OwnEmoji;
use crate::screens::chat::small_row::{self, Look, Pressed, Reading, Rows, Stop};
use crate::screens::settings::prefs;
use crate::screens::shell::{channel_sidebar, common};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::tabs::tabs;
use crate::widgets::{Avatar, AvatarSize, Button, Modal, ModalWidth, mention_badge, scroll};

/// What the open inbox shows: its tab, and on "Ungelesen" the one server
/// it is filtered to, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxView {
    Mentions,
    Unread { server: Option<Uuid> },
    Saved,
    Scheduled,
}

impl InboxView {
    /// In the order of the tabs.
    const ALL: [Self; 4] = [
        Self::Mentions,
        Self::Unread { server: None },
        Self::Saved,
        Self::Scheduled,
    ];

    fn tab(self) -> usize {
        match self {
            Self::Mentions => 0,
            Self::Unread { .. } => 1,
            Self::Saved => 2,
            Self::Scheduled => 3,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Mentions => shell::inbox_tab_mentions(),
            Self::Unread { .. } => shell::inbox_tab_unread(),
            Self::Saved => chat_texts::bookmarks_title(),
            Self::Scheduled => shell::inbox_tab_scheduled(),
        }
    }
}

pub struct Inbox {
    pub view: InboxView,
    /// What its tab shows was asked for since it opened.
    fetched: bool,
    /// The servers asked for, whose members and channels the rows name.
    servers: HashSet<Uuid>,
    saved: saved::Tab,
    scheduled: scheduled::Tab,
    /// The rows as last drawn, and the one the arrows are on.
    order: Vec<Stop>,
    at: Option<Uuid>,
    follow: bool,
}

impl Inbox {
    pub fn new(view: InboxView) -> Self {
        Self {
            view,
            fetched: false,
            servers: HashSet::new(),
            saved: saved::Tab::default(),
            scheduled: scheduled::Tab::default(),
            order: Vec::new(),
            at: None,
            follow: false,
        }
    }

    /// Asks for what the tab shows, and forgets the last one's rows.
    fn settle(&mut self, app: &AppCtx) {
        if std::mem::replace(&mut self.fetched, true) {
            return;
        }
        (self.order, self.at) = (Vec::new(), None);
        match self.view {
            InboxView::Mentions => app.client.load_mentions(),
            InboxView::Unread { .. } => {}
            InboxView::Saved => app.client.open_saved(),
            InboxView::Scheduled => self.scheduled.open(app),
        }
    }

    /// Reads the servers whose names are missing, each once.
    fn name(&mut self, app: &AppCtx, servers: impl IntoIterator<Item = Uuid>) {
        for server in servers {
            let missing = app.client.with_state(|s| s.detail(server).is_none());
            if missing && self.servers.insert(server) {
                app.client.refresh_server(server);
            }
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

// -------------------------------------------------------------- messages

/// A message in one of the lists.
pub(super) struct Entry {
    pub message: Message,
    server: Option<Uuid>,
    place: String,
    /// Behind a content notice not confirmed yet (GEL-264).
    hidden: bool,
    pub path: String,
}

/// Where a message of the lists is.
pub(super) struct Spot<'a> {
    pub server: Option<(Uuid, &'a str)>,
    pub kind: ChannelKind,
    pub channel: &'a str,
    /// The forum a post is in.
    pub forum: Option<(Uuid, &'a str)>,
}

impl Entry {
    pub fn new(s: &State, message: &Message, spot: &Spot, path: String) -> Self {
        let server = spot.server.map(|(id, _)| id);
        let listed = spot.forum.map_or(message.channel_id, |(id, _)| id);
        let hidden = server.is_some_and(|server| s.content_hidden(server, listed));
        let place = match spot.server {
            Some((_, server)) => {
                let name = match (spot.forum, spot.kind) {
                    (Some((_, forum)), _) => {
                        forums::place(forum, if hidden { "" } else { spot.channel })
                    }
                    (_, ChannelKind::Voice) => chat_texts::toast_voice_chat(spot.channel),
                    _ => format!("#{}", spot.channel),
                };
                format!("{name}, {server}")
            }
            None => match (s.group(message.channel_id), spot.channel) {
                (Some(group), _) => s.group_label(group),
                (None, name) if spot.kind == ChannelKind::Group && !name.is_empty() => {
                    name.to_owned()
                }
                (None, _) if spot.kind == ChannelKind::Group => {
                    chat_texts::schedule_group().to_owned()
                }
                _ => shell::switcher_dm_detail().to_owned(),
            },
        };
        Self {
            message: message.clone(),
            server,
            place,
            hidden,
            path,
        }
    }
}

/// Whom and what the messages of one place name.
#[derive(Default)]
struct People {
    names: HashMap<String, String>,
    roles: HashMap<Uuid, RoleTag>,
    emoji: Vec<ServerEmoji>,
}

impl People {
    fn of(s: &State, server: Option<Uuid>, channel: Uuid) -> Self {
        let mut people = Self::default();
        if let Some(detail) = server.and_then(|id| s.detail(id)) {
            people.names = mentions::server_names(detail);
            people.roles = content::role_tags(detail);
            people.emoji = detail.emoji.clone();
        }
        let me = s.me().map(|me| (me.id, me.name.clone()));
        let there = s.conversation_people(channel).unwrap_or_default();
        for (id, name) in there.into_iter().chain(me) {
            people.names.entry(id.to_string()).or_insert(name);
        }
        people
    }
}

/// What the lists' messages name, read once a frame.
pub(super) struct Names {
    /// By server, or by the DM.
    people: HashMap<Uuid, People>,
    channels: Channels,
    me: Uuid,
}

impl Names {
    pub fn of<'a>(s: &State, entries: impl IntoIterator<Item = &'a Entry>) -> Self {
        let mut people = HashMap::new();
        for entry in entries {
            let channel = entry.message.channel_id;
            people
                .entry(entry.server.unwrap_or(channel))
                .or_insert_with(|| People::of(s, entry.server, channel));
        }
        Self {
            people,
            channels: mentions::known_channels(s),
            me: s.me().map(|me| me.id).unwrap_or_default(),
        }
    }

    /// Draws `entry` as a row; `look` for what goes with it.
    pub fn row(
        &self,
        ui: &mut Ui,
        app: &AppCtx,
        rows: &mut Rows,
        entry: &Entry,
        look: Look,
    ) -> Pressed {
        let key = entry.server.unwrap_or(entry.message.channel_id);
        let Some(people) = self.people.get(&key) else {
            return Pressed::default();
        };
        let reading = Reading {
            names: &people.names,
            roles: &people.roles,
            channels: &self.channels,
            own: Some(OwnEmoji {
                list: &people.emoji,
                images: app.images,
            }),
            me: self.me,
            now: app.client.http().server_now(),
            spoilers_shown: prefs::get(ui.ctx()).spoilers.shown(false),
            images: app.images,
            call: app.call,
            http: app.client.http(),
        };
        let look = Look {
            place: Some(&entry.place),
            hidden: entry.hidden,
            ..look
        };
        let pressed = small_row::show(ui, rows, &entry.message, &reading, &look);
        // A picture here leads to its message, as the rest of the row.
        if pressed.media.is_some() {
            rows.pressed = Some(Stop {
                list: Uuid::nil(),
                channel: entry.message.channel_id,
                message: entry.message.id,
            });
        }
        pressed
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

/// The loaded mentions, whoever the account blocks left out.
fn mention_entries(s: &State) -> Vec<Entry> {
    let listed = s.mentions.entries.iter();
    listed
        .filter(|m| !s.blocks_user(m.message.author.id))
        .map(|m| {
            let spot = Spot {
                server: m.server_id.zip(m.server_name.as_deref()),
                kind: m.channel_kind,
                channel: m.channel_name(),
                forum: m.forum_id.zip(m.forum_name.as_deref()),
            };
            Entry::new(s, &m.message, &spot, mention_path(m))
        })
        .collect()
}

// ------------------------------------------------------------------ show

/// How far above the list's end the next page is asked for.
const MORE_AHEAD: f32 = 240.0;
/// The tabs and the list under them, as long as the window has the room:
/// the same for every tab.
const TALLEST: f32 = 460.0;
/// The window's title and edges, and what stays free around it.
const AROUND: f32 = 126.0;

pub(super) enum Act {
    Open(String),
    MarkRead(Uuid),
    MarkAll(Option<(Uuid, String)>),
    View(InboxView),
    Retry,
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, inbox: &mut Inbox) -> bool {
    let ctx = ui.ctx().clone();
    inbox.settle(app);
    let asking = inbox.saved.asking() || inbox.scheduled.asking();
    let dirty = inbox.scheduled.dirty();
    // An open editor's Esc is its own: the inbox would close with it.
    let held = inbox.scheduled.take_escape(&ctx);
    let mut act = None;
    let output = Modal::new("inbox", shell::inbox_title())
        .width(ModalWidth::Large)
        .tabs()
        .dirty(dirty)
        .covered(asking)
        .show(
            &ctx,
            |ui| {
                if let Some(escape) = held {
                    ui.input_mut(|i| i.events.push(escape));
                }
                body(ui, app, inbox, &mut act);
            },
            None,
        );
    inbox.saved.ask(ui, app);
    inbox.scheduled.ask(ui, app);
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
        Some(Act::View(view)) => {
            inbox.fetched = inbox.view.tab() == view.tab();
            inbox.view = view;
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

/// The tabs, and the chosen one's list in the rest of the height.
fn body(ui: &mut Ui, app: &mut AppCtx, inbox: &mut Inbox, act: &mut Option<Act>) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let height = (ui.ctx().content_rect().height() - AROUND).min(TALLEST);
    let size = vec2(ui.available_width(), height);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut top = ui.new_child(egui::UiBuilder::new().max_rect(area));
    let labels = InboxView::ALL.map(InboxView::label);
    let tab = inbox.view.tab();
    if let Some(chosen) = tabs(&mut top, "inbox", &labels, tab).filter(|n| *n != tab) {
        *act = Some(Act::View(InboxView::ALL[chosen]));
    }
    // The rows' own padding stands out, so that they line up with the title.
    let list = area
        .with_min_y(area.top() + control::MD + 1.0)
        .expand2(vec2(space::S3, 0.0));
    let id = Id::unique(("gelabber-inbox", tab));
    keys(ui, id, inbox);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    let scrolled = egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .max_height(list.height());
    let elevated = Theme::of(ui.ctx()).c.elevated;
    scroll::soft(&mut child, scrolled, elevated, 0.0, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.add_space(space::S2);
        let follow = std::mem::take(&mut inbox.follow);
        let mut rows = Rows::new(id, Uuid::nil(), inbox.at, follow).on(elevated);
        match inbox.view {
            InboxView::Mentions => mentions_tab(ui, app, inbox, &mut rows, act),
            InboxView::Unread { server } => unread_tab(ui, app, inbox, server, &mut rows, act),
            InboxView::Saved => {
                let wanted = inbox.saved.show(ui, app, &mut rows, act);
                inbox.name(app, wanted);
            }
            InboxView::Scheduled => inbox.scheduled.show(ui, app, &mut rows, act),
        }
        ui.add_space(space::S2);
        inbox.order = rows.order;
    });
}

/// The arrows go from row to row.
fn keys(ui: &Ui, list: Id, inbox: &mut Inbox) {
    let Some(focused) = ui.memory(|m| m.focused()) else {
        return;
    };
    let order = &inbox.order;
    let row = |stop: &Stop| Rows::id(list, stop.message) == focused;
    let Some(at) = order.iter().position(row) else {
        inbox.at = None;
        return;
    };
    let take = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let next = match (take(Key::ArrowDown), take(Key::ArrowUp)) {
        (true, _) => (at + 1).min(order.len() - 1),
        (_, true) => at.saturating_sub(1),
        _ => return,
    };
    let message = order[next].message;
    (inbox.at, inbox.follow) = (Some(message), true);
    ui.memory_mut(|m| m.request_focus(Rows::id(list, message)));
    crate::widgets::set_keyboard_focus(ui.ctx(), true);
}

fn mentions_tab(
    ui: &mut Ui,
    app: &mut AppCtx,
    inbox: &mut Inbox,
    rows: &mut Rows,
    act: &mut Option<Act>,
) {
    use gelabber_client::store::MentionRead;
    let (entries, names, loaded, loading, failed, has_more) = app.client.with_state(|s| {
        let entries = mention_entries(s);
        let names = Names::of(s, &entries);
        let m = &s.mentions;
        (entries, names, m.loaded, m.loading, m.failed, m.has_more)
    });
    if failed == Some(MentionRead::First) || (!loaded && failed.is_some()) {
        if lookup::reload(ui, shell::inbox_mentions_failed()) {
            *act = Some(Act::Retry);
        }
        return;
    }
    if !loaded {
        lookup::loading(ui, Id::unique("inbox-mentions"));
        return;
    }
    if entries.is_empty() && !has_more {
        lookup::note(ui, shell::inbox_mentions_empty());
        return;
    }
    inbox.name(app, entries.iter().filter_map(|entry| entry.server));
    for entry in &entries {
        names.row(ui, app, rows, entry, Look::default());
    }
    open_pressed(rows, &entries, act);
    if failed.is_some() {
        if lookup::reload(ui, shell::inbox_mentions_failed()) {
            *act = Some(Act::Retry);
        }
    } else if loading == Some(MentionRead::Older) {
        lookup::loading(ui, Id::unique("inbox-older"));
    } else if has_more
        && loading.is_none()
        && ui.cursor().top() < ui.clip_rect().bottom() + MORE_AHEAD
    {
        // Near the end, the next page.
        app.client.load_older_mentions();
    }
}

/// Goes to the message whose row was pressed.
pub(super) fn open_pressed<'a>(
    rows: &Rows,
    entries: impl IntoIterator<Item = &'a Entry>,
    act: &mut Option<Act>,
) {
    if let Some(stop) = rows.pressed
        && let Some(entry) = entries.into_iter().find(|e| e.message.id == stop.message)
    {
        *act = Some(Act::Open(entry.path.clone()));
    }
}

fn unread_tab(
    ui: &mut Ui,
    app: &mut AppCtx,
    inbox: &mut Inbox,
    server: Option<Uuid>,
    rows: &mut Rows,
    act: &mut Option<Act>,
) {
    let c = Theme::of(ui.ctx()).c;
    let now = app.client.http().server_now();
    let (groups, missing, filter) = app.client.with_state(|s| {
        let (groups, missing) = unread_groups(s, now, server);
        let filter = server.map(|id| {
            let name = s.server(id).map(|v| v.name.clone()).unwrap_or_default();
            (id, name)
        });
        (groups, missing, filter)
    });
    inbox.name(app, missing);
    if filter.is_some() || !groups.is_empty() {
        unread_bar(ui, filter, !groups.is_empty(), act);
    }
    if groups.is_empty() {
        lookup::note(ui, shell::inbox_unread_empty());
        return;
    }
    let width = ui.available_width();
    for group in &groups {
        // The one server the list is filtered to is named above it.
        if server.is_none() {
            let heading = match &group.server {
                Some((_, name)) => name.as_str(),
                None => shell::rail_dms(),
            };
            let style = text::GROUP;
            let block = common::line(ui, heading, style, c.muted, width - 2.0 * space::S3);
            let size = vec2(width, block.height() + space::S3 + space::S1);
            let (head, response) = ui.allocate_exact_size(size, Sense::hover());
            block.paint(ui.painter(), head.min + vec2(space::S3, space::S3));
            crate::widgets::announce(&response, egui::Role::Heading, heading);
        }
        for row in &group.rows {
            unread_row(ui, app, row, rows, act);
        }
    }
    if let Some(stop) = rows.pressed
        && let Some(row) = groups
            .iter()
            .flat_map(|g| &g.rows)
            .find(|r| r.channel == stop.channel)
    {
        *act = Some(Act::Open(unread_path(row)));
    }
}

/// The server the list is filtered to, which goes with a press, and "Alles
/// als gelesen markieren" while something is unread.
fn unread_bar(ui: &mut Ui, filter: Option<(Uuid, String)>, any: bool, act: &mut Option<Act>) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let size = vec2(ui.available_width(), control::SM);
    let (bar, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut right = bar.right() - space::S1;
    if any {
        let all = Button::new(shell::mark_everything_read()).small().ghost();
        let width = all.natural_width(ui);
        let min = pos2(right - width, bar.top());
        if ui
            .put(Rect::from_min_size(min, vec2(width, control::SM)), all)
            .clicked()
        {
            *act = Some(Act::MarkAll(filter.clone()));
        }
        right = min.x - space::S2;
    }
    let Some((_, name)) = &filter else {
        return;
    };
    let words = shell::inbox_only(name);
    let left = bar.left() + space::S3;
    let block = common::line(ui, &words, text::UI, c.text, right - left - 40.0);
    let chip = Rect::from_min_size(
        pos2(left, bar.top() + 2.0),
        vec2(space::S2 + block.width() + 24.0, control::XS),
    );
    let response = ui
        .interact(chip, Id::unique("gelabber-inbox-filter"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let label = format!("{words}, {}", shell::inbox_remove_filter());
    crate::widgets::announce(&response, egui::Role::Button, &label);
    let ground = if response.hovered() {
        c.hover
    } else {
        c.selected
    };
    common::fill(ui.painter(), chip, theme.radius.sm, ground);
    common::focus_visible(ui, &response, chip, theme.radius.sm);
    common::paint_mid(
        ui.painter(),
        &block,
        chip.left() + space::S2,
        chip.center().y,
    );
    let cross = Rect::from_center_size(
        pos2(chip.right() - 13.0, chip.center().y),
        Vec2::splat(14.0),
    );
    icons::paint_centered(ui.painter(), Icon::Close, cross, 14.0, c.muted);
    if response.clicked() {
        *act = Some(Act::View(InboxView::Unread { server: None }));
    }
}

/// One unread conversation: its picture or sign, its name and how much of
/// it is new.
fn unread_row(ui: &mut Ui, app: &AppCtx, row: &UnreadRow, rows: &mut Rows, act: &mut Option<Act>) {
    const SIGN: f32 = 24.0;
    let c = Theme::of(ui.ctx()).c;
    let name = row.name_label();
    let count = shell::inbox_unread_count(row.unread.max(0) as u64);
    let label = if row.mentions > 0 {
        let mentions = shell::rail_mentions(row.mentions as u64);
        format!("{name}, {count}, {mentions}")
    } else {
        format!("{name}, {count}")
    };
    let stop = Stop {
        list: Uuid::nil(),
        channel: row.channel,
        message: row.channel,
    };
    let Some(plate) = small_row::plate(ui, rows, stop, SIGN, &label) else {
        return;
    };
    let at = plate.at;
    let painter = ui.painter().clone();
    let sign = Rect::from_min_size(at.min, Vec2::splat(SIGN));
    let icon = match row.place {
        Place::Dm => None,
        Place::Text(_) => Some(Icon::Hash),
        Place::Voice(_) => Some(Icon::Speaker),
        Place::Post(_) => Some(Icon::Forum),
    };
    match icon {
        Some(icon) => icons::paint_centered(&painter, icon, sign, icons::SM, c.muted),
        None => Avatar::new(row.person, &row.name)
            .image(row.avatar.as_deref(), app.images)
            .size(AvatarSize::Sm)
            .paint(ui, sign),
    }
    let mid = at.center().y;
    let mut right = at.right();
    if row.mentions > 0 {
        let shown = row.mentions.min(u32::MAX as i64) as u32;
        right = mention_badge(&painter, ui, pos2(right, mid + 9.0), shown, None).left();
    } else {
        let shown = if row.unread > 99 {
            "99+".to_owned()
        } else {
            row.unread.to_string()
        };
        let block = Block::single(ui, &shown, text::META, c.muted);
        right -= block.width();
        common::paint_mid(&painter, &block, right, mid);
    }
    let x = sign.right() + space::S2;
    // The sign before a channel's name is its "#".
    let title = common::line(ui, &row.name, text::UI, c.text, right - space::S2 - x);
    common::paint_mid(&painter, &title, x, mid);
    let mark = shell::inbox_mark_read(&name);
    if plate
        .actions(ui, rows, &[(Icon::CheckCheck, &mark)], false)
        .is_some()
    {
        *act = Some(Act::MarkRead(row.channel));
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
    use crate::screens::chat::small_row::testing;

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
        assert_eq!(
            rows,
            [
                "Zur Nachricht von Jonas in #allgemein, Wohnzimmer: @Lena Nachricht 9",
                "Zur Nachricht von Jonas in Direktnachricht: @Lena Nachricht 3"
            ]
        );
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

    /// The tab one is on says so, and has not the accent's fill of a button
    /// to press.
    #[test]
    fn the_chosen_tab_is_no_button_to_press() {
        let _config = TempConfig::new("inbox-tab-fill");
        let api = api();
        let mut h = launcher(&api, "/d");
        wait_for_label(&mut h, "Posteingang");
        click_role(&mut h, Role::Button, "Posteingang");
        wait_for_label(&mut h, "Erwähnungen");
        h.run_steps(4);
        let tab = h.get_by_role_and_label(Role::Tab, "Erwähnungen");
        let on = Some(egui::accesskit::Toggled::True);
        assert_eq!(tab.accesskit_node().toggled(), on);
        let tab = tab.rect();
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
        testing::press(&mut h, "Nachricht 9");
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
        testing::act(&mut h, "#spiele, 4", "#spiele als gelesen markieren");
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
        wait_for_label(&mut h, "Nur Wohnzimmer, Filter entfernen");
        wait_for_label(&mut h, "#kino, 6 ungelesene Nachrichten");
        assert!(in_inbox(&h, "Jonas, 2 ungelesene Nachrichten").is_none());
        click_role(&mut h, Role::Button, "Alles als gelesen markieren");
        wait_for(&mut h, "the server marked", |_| {
            api.saw(&format!("PUT /servers/{HOME}/read"))
        });
        assert!(!api.saw("PUT /messages/read-all"));
        click(&mut h, "Nur Wohnzimmer, Filter entfernen");
        wait_for(&mut h, "the DMs back", |h| {
            in_inbox(h, "Jonas, 2 ungelesene Nachrichten").is_some()
        });
        assert!(h.query_by_label_contains("Nur Wohnzimmer").is_none());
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

    /// The four lists share one window whose size never changes: from tab to
    /// tab nothing moves, also in the smallest window, which holds it whole.
    #[test]
    fn the_tabs_change_nothing_around_them() {
        let _config = TempConfig::new("inbox-tabs");
        let api = api();
        let mut h = launcher(&api, "/d");
        wait_for_label(&mut h, "Posteingang");
        for size in [egui::vec2(1280.0, 720.0), egui::vec2(480.0, 360.0)] {
            h.set_size(size);
            open_inbox(&h, InboxView::Mentions);
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut before = None;
            for tab in ["Erwähnungen", "Ungelesen", "Gespeichert", "Geplant"] {
                click_role(&mut h, Role::Tab, tab);
                crate::app::testkit::wait_until_idle(&mut h);
                let close = h.get_by_role_and_label(Role::Button, "Schließen").rect();
                let tab = h.get_by_role_and_label(Role::Tab, tab).rect();
                assert!(window.contains_rect(close) && window.contains_rect(tab));
                assert_eq!(*before.get_or_insert(close), close);
            }
        }
    }

    fn open_inbox(h: &Harness<'_>, view: InboxView) {
        super::super::open_inbox(&h.ctx, view);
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
