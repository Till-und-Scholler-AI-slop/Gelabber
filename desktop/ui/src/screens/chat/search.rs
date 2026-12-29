//! The header search's hits over the list (messages/MessageSearch.tsx,
//! chat.css `.lr-search-*`): after 250ms of typing, newest first, 25 a
//! page with "Ältere Treffer" for the next; a hit opens in its context. A
//! switch above them leads from the whole server or all DMs to the open
//! conversation alone and back (GEL-137). Under it are the filters of the
//! search (messages/SearchFilterRow.tsx), how many hits it has and their
//! order (GEL-141).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use egui::{Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_client::{
    ApiError, Client, HitPlace, Message, PostCard, SearchPage, SearchScope, State,
};
use gelabber_i18n::{chat as texts, forums, intl};
use uuid::Uuid;

use super::attachments::{self, MediaAction};
use super::content::{self, Mentions, RoleTag};
use super::mentions::{self, Member};
use super::own_emoji::OwnEmoji;
use super::search_filters::{self as filters, Filter, Key, Search};
use super::search_suggest::{self, Suggest};
use super::{calendar, header, pane, time};
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::platform::notify::rules::preview_text;
use crate::screens::settings::{controls, prefs};
use crate::screens::shell::common::{channel_tag, line};
use crate::task::{Pending, poll};
use crate::text::{Block, Rich, TextStyle};
use crate::theme::{Theme, corner};

const DEBOUNCE: f64 = 0.25;
/// `limit: "25"` (messages/search.ts).
const PAGE: u32 = 25;
/// `.ui-chip` (`--lr-control-sm`).
const SWITCH: f32 = 32.0;
/// `TOTAL_MAX` (messages/search.ts).
const TOTAL_MAX: u32 = 1000;
/// `.lr-search-files .lr-message-gif`.
const GIF_HEIGHT: f32 = 100.0;

type Request = Option<Pending<Result<SearchPage, ApiError>>>;

#[derive(Default)]
pub struct SearchState {
    /// The field's text: the filters are in it.
    pub text: String,
    pub suggest: Suggest,
    changed_at: f64,
    open_focus: bool,
    /// What `text` looks for now, and what the hits were asked for.
    wanted: Search,
    asked: Search,
    /// Where and in which order `asked` was asked for.
    scope: Option<SearchScope>,
    asked_oldest: bool,
    oldest_first: bool,
    /// What a shortcut asked for, until the field is left empty: the whole
    /// server or all DMs, or the conversation alone. Else the choice this
    /// device remembers.
    asked_wide: Option<bool>,
    /// Runs of blocked hits opened with "Anzeigen", by their first.
    unfolded: HashSet<Uuid>,
    request: Request,
    /// The first page's answer, or its error.
    result: Option<Result<(), String>>,
    /// Loaded pages, in the order of `pages_oldest`; each page oldest →
    /// newest.
    pages: Vec<SearchPage>,
    pages_oldest: bool,
    /// The words the hits mark, lower-cased.
    marks: Vec<String>,
    /// The next page on its way (`isFetchingNextPage`).
    more: Request,
    /// The next page failed (`isFetchNextPageError`).
    more_failed: bool,
    scroll: f32,
    /// How far the hits scroll: their height past the body's.
    max_scroll: f32,
}

impl SearchState {
    pub fn changed(&mut self, now: f64) {
        self.changed_at = now;
    }

    /// An emptied field forgets the hits: the same words typed again later
    /// ask the server again.
    pub fn settle(&mut self) {
        if self.text.trim().is_empty() && (self.asked.looks_for() || !self.pages.is_empty()) {
            *self = Self {
                text: std::mem::take(&mut self.text),
                suggest: std::mem::take(&mut self.suggest),
                asked_wide: self.asked_wide,
                ..Self::default()
            };
        }
    }

    /// The scope a shortcut asked for in this frame, if one did; `focused`
    /// is the field's.
    pub fn ask(&mut self, wide: Option<bool>, focused: bool) {
        if wide.is_some() {
            self.asked_wide = wide;
        } else if self.text.is_empty() && !focused {
            self.asked_wide = None;
        }
    }

    /// Reads the field's text, which can name these people.
    pub fn read(&mut self, people: &[Member]) {
        self.wanted = Search::read(&self.text, people);
    }

    /// Whether the hits replace the list (typing paused with something to
    /// look for).
    pub fn active(&self, now: f64) -> bool {
        !self.text.trim().is_empty()
            && if now - self.changed_at >= DEBOUNCE {
                self.wanted.looks_for()
            } else {
                self.asked.looks_for()
            }
    }

    /// `getNextPageParam`: `<created_at>|<id>` of the last page's last hit,
    /// while the server has more.
    pub fn next_cursor(&self) -> Option<String> {
        let page = self.pages.last()?;
        let last = if self.pages_oldest {
            page.messages.last()?
        } else {
            page.messages.first()?
        };
        page.has_more.then(|| last.cursor())
    }

    fn hits(&self) -> Vec<&Message> {
        let mut hits: Vec<&Message> = Vec::new();
        for page in &self.pages {
            if self.pages_oldest {
                hits.extend(&page.messages);
            } else {
                hits.extend(page.messages.iter().rev());
            }
        }
        hits
    }

    /// Writes the field from the row above the hits.
    fn write(&mut self, ui: &Ui, channel: Uuid, text: String) {
        let field = header::search_id(channel);
        search_suggest::write(ui.ctx(), field, &mut self.text, text);
        self.changed(ui.input(|i| i.time));
    }

    /// Searches the whole server for `text`, whatever this device remembers.
    pub fn open(&mut self, ui: &Ui, channel: Uuid, text: String) {
        self.write(ui, channel, text);
        self.asked_wide = Some(true);
        self.open_focus = true;
    }

    /// The field opened with a text takes the focus, once the dialog that
    /// asked for it is gone: until then nothing under it can have it.
    pub fn focus_opened(&mut self, ctx: &egui::Context, channel: Uuid) {
        if self.open_focus && !crate::widgets::modal::any_open(ctx) {
            self.open_focus = false;
            ctx.memory_mut(|m| m.request_focus(header::search_id(channel)));
        }
    }

    /// The button under the hits: its label and whether it can be pressed,
    /// `None` without a next page.
    pub fn more_button(&self) -> Option<(&'static str, bool)> {
        self.next_cursor()?;
        // While the first page of another search is out, the hits shown are
        // not its own: a next page from their end would leave out hits.
        let own = self.request.is_none();
        Some(if self.more.is_some() {
            (texts::search_loading_more(), false)
        } else if self.pages_oldest {
            (texts::search_newer(), own)
        } else {
            (texts::search_older(), own)
        })
    }

    fn fetch(&self, client: &Client, cursor: Option<String>) -> Request {
        let scope = self.scope?;
        let http = client.http().clone();
        let search = self.asked.query(self.asked_oldest);
        Some(Pending::spawn(client, async move {
            http.search_messages(scope, &search, cursor, Some(PAGE))
                .await
        }))
    }
}

pub enum SearchAction {
    Close,
    /// A post found by its title (GEL-272).
    OpenPost(Uuid),
    Open {
        channel: Uuid,
        message: Uuid,
    },
    /// A press on a hit's file.
    Media(MediaAction),
}

/// What the search calls the place it is in.
#[derive(Clone, Copy, PartialEq)]
pub enum Here {
    Conversation,
    /// Every hit is in one of its posts (GEL-272).
    Forum,
    /// The gallery of a media channel.
    Media,
    Post,
}

/// The conversation the search belongs to.
pub struct Place {
    pub channel: Uuid,
    pub here: Here,
    /// The whole of its server, or all DMs; `None` where the search stays in
    /// the conversation.
    pub all: Option<SearchScope>,
    /// Fold the hits of people the user blocks, as the list does (#565).
    pub fold: bool,
    /// Spoilers need no click here (`Spoilers::shown`, GEL-112).
    pub spoilers_shown: bool,
}

/// Where a hit is: `channelTag`, "Hilfe › Mein Mikrofon knackt" of a post,
/// or `@` and the DM's person. `hidden`: behind a content notice, so of a
/// post only its forum.
fn place_name(
    client: &Client,
    channels: &mentions::Channels,
    posts: &HashMap<Uuid, HitPlace>,
    channel: Uuid,
    hidden: bool,
) -> Option<String> {
    if let Some(post) = posts.get(&channel) {
        let forum = channels.get(&post.forum_id)?;
        let title = if hidden { "" } else { &post.title };
        return Some(forums::place(&forum.name, title));
    }
    match channels.get(&channel) {
        Some(tag) => Some(channel_tag(tag.kind, &tag.name)),
        None => client.with_state(|s| match s.group(channel) {
            // A group goes by its name (GEL-311).
            Some(group) => Some(s.group_label(group)),
            None => Some(format!("@{}", s.dm(channel)?.peer.shown_name())),
        }),
    }
}

/// The switch between `all` and the open conversation: where it ends and,
/// pressed, whether the search covers `all` now.
fn scope_switch(
    ui: &mut Ui,
    at: egui::Pos2,
    (place, all): (&Place, SearchScope),
    wide: bool,
) -> (f32, Option<bool>) {
    let labels = if all == SearchScope::Dms {
        [texts::search_all_dms(), texts::search_this_conversation()]
    } else {
        let here = match place.here {
            Here::Conversation => texts::search_this_channel(),
            Here::Forum => forums::list_here(),
            Here::Media => forums::list_here_channel(),
            Here::Post => forums::post_here(),
        };
        [texts::search_this_server(), here]
    };
    let selected = usize::from(!wide);
    let width = controls::chips_width(ui, &labels, selected);
    let rect = Rect::from_min_size(at, vec2(width, SWITCH));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let id = ("gelabber-search-scope", place.channel);
    let chosen = controls::chips(&mut child, id, &labels, selected, SWITCH, None);
    (rect.right(), chosen.map(|i| i == 0))
}

/// A day as the filter row says it: "Nach 28.03.2026".
fn day_label(key: Key, day: chrono::NaiveDate) -> String {
    let day = calendar::date_fields(day);
    let day = intl::format_date(&day, intl::DateStyle::Medium);
    format!("{} {day}", key.label())
}

/// The search's filters from `at` on, in rows up to `right`
/// (`.lr-search-filters`): a press sets or changes one, its cross drops it.
/// Returns where the rows end, and the field's new text.
fn filter_row(
    ui: &Ui,
    at: egui::Pos2,
    right: f32,
    text: &str,
    people: &[Member],
    channel: Uuid,
) -> (f32, Option<String>) {
    const HEIGHT: f32 = 28.0;
    const GAP: f32 = 6.0;
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let (mut from, mut mentioned) = (String::new(), String::new());
    let (mut kinds, mut days, mut dates) = (Vec::new(), Vec::new(), Vec::new());
    for filter in filters::filters_in(text, people) {
        match filter {
            Filter::From(person) => from = person.name,
            Filter::Mentions(person) => mentioned = person.name,
            Filter::Has(has) => kinds.push(has.label()),
            Filter::Date(key, day) => {
                days.push(day_label(key, day));
                dates.push(key);
            }
        }
    }
    // The other end of a range, once it has one.
    let asks = if dates.contains(&Key::After) {
        Key::Before
    } else if dates.contains(&Key::Before) {
        Key::After
    } else {
        Key::During
    };
    let chips: [(&str, &[Key], Key, String); 4] = [
        (Key::From.label(), &[Key::From], Key::From, from),
        (
            Key::Mentions.label(),
            &[Key::Mentions],
            Key::Mentions,
            mentioned,
        ),
        (Key::Has.label(), &[Key::Has], Key::Has, kinds.join(", ")),
        (
            texts::search_filter_date(),
            &Key::DATES,
            asks,
            days.join(", "),
        ),
    ];
    let style = TextStyle::new(12.0, 400.0, 1.5);
    let (mut x, mut y) = (at.x, at.y);
    let mut then = None;
    for (n, (name, keys, asks, value)) in chips.into_iter().enumerate() {
        let set = !value.is_empty();
        let label = if set {
            format!("{name}: {value}")
        } else {
            name.to_owned()
        };
        let cross = if set { HEIGHT } else { 0.0 };
        let words = line(ui, &label, style, c.text, right - at.x - 18.0 - cross);
        let width = words.width() + 18.0 + cross;
        if x > at.x && x + width > right {
            x = at.x;
            y += HEIGHT + GAP;
        }
        let rect = Rect::from_min_size(pos2(x, y), vec2(width, HEIGHT));
        let (fill, border) = if set {
            (c.selected, c.accent)
        } else {
            (egui::Color32::TRANSPARENT, c.border_strong)
        };
        let round = theme.radius.sm;
        let stroke = Stroke::new(1.0, border);
        ui.painter()
            .rect(rect, corner(round), fill, stroke, StrokeKind::Inside);
        let id = egui::Id::unique(("gelabber-search-filter", channel, n));
        let button = |rect: Rect, id: egui::Id, label: &str| {
            let response = ui.interact(rect, id, Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect.shrink(1.0), corner(round - 1.0), c.hover);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                crate::widgets::focus_ring_edge(ui.painter(), rect, round, &theme);
            }
            response.clicked()
        };
        let (main, end) = rect.split_left_right_at_x(rect.right() - cross);
        if button(main, id, &label) {
            then = Some(filters::put(text, asks, ""));
        }
        words.paint(ui.painter(), pos2(x + 9.0, y + 5.0));
        if set {
            if button(end, id.with("drop"), &texts::search_filter_remove(name)) {
                then = Some(filters::drop_filters(text, keys));
            }
            icons::paint_centered(ui.painter(), Icon::Close, end, 12.0, c.text);
        }
        x += width + GAP;
    }
    (y + HEIGHT, then)
}

/// "Zurück zum Chat" at the end of an overlay's summary line.
pub(super) fn back_label(ui: &Ui) -> Block {
    back_label_of(ui, texts::pane_back_to_chat())
}

fn back_label_of(ui: &Ui, label: &str) -> Block {
    let c = Theme::of(ui.ctx()).c;
    Block::single(ui, label, TextStyle::new(12.0, 600.0, 1.5), c.muted)
}

/// The button of [`back_label`], from `at`, the middle of its left side.
pub(super) fn back_button(ui: &Ui, back: &Block, at: egui::Pos2, id: egui::Id) -> egui::Response {
    back_button_of(ui, texts::pane_back_to_chat(), back, at, id)
}

fn back_button_of(
    ui: &Ui,
    label: &str,
    back: &Block,
    at: egui::Pos2,
    id: egui::Id,
) -> egui::Response {
    let c = Theme::of(ui.ctx()).c;
    let rect = Rect::from_min_size(at - vec2(0.0, 13.0), vec2(back.width() + 16.0, 26.0));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() {
        ui.painter().rect_filled(rect, corner(7.0), c.hover);
    }
    back.paint_tinted(
        ui.painter(),
        rect.min + vec2(8.0, 4.0),
        response.hovered().then_some(c.text),
    );
    response
}

/// `.lr-button-secondary`: 13px, padding 5 12, the panel fill; disabled
/// like the shared button, a readable subtle label.
fn secondary(ui: &mut Ui, at: egui::Pos2, label: &str, enabled: bool, id: egui::Id) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let style = TextStyle::new(13.0, 400.0, 1.5);
    let block = Block::single(ui, label, style, c.text);
    let rect = Rect::from_min_size(at, vec2(block.width() + 26.0, block.height() + 12.0));
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if !enabled && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
    }
    let fill = if enabled && response.hovered() {
        c.hover
    } else {
        c.panel
    };
    ui.painter().rect(
        rect,
        corner(theme.radius.md),
        fill,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    block.paint_tinted(
        ui.painter(),
        pos2(rect.left() + 13.0, rect.top() + 6.0),
        (!enabled).then_some(c.subtle),
    );
    enabled && response.clicked()
}

/// A post found by its title.
struct FoundPost {
    id: Uuid,
    name: String,
    at: DateTime<Utc>,
}

impl FoundPost {
    /// None while its forum's content notice is not confirmed: that a title
    /// has the words says what it is.
    fn of(s: &State, card: &PostCard) -> Option<Self> {
        (!s.content_hidden(card.server_id, card.forum_id)).then(|| Self {
            id: card.id,
            name: s.post_title(card),
            at: card.last_activity_at,
        })
    }
}

/// The posts found by their title from `y` on, over the messages (web
/// forums/PostHits.tsx); the one pressed.
fn post_hits(ui: &mut Ui, y: &mut f32, posts: &[FoundPost], now: DateTime<Utc>) -> Option<Uuid> {
    const ROW: f32 = 40.0;
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let body = ui.max_rect();
    let left = body.left() + 12.0;
    let heading = Block::single(ui, forums::list_posts(), crate::text::UI, c.muted);
    let at = Rect::from_min_size(pos2(left, *y + 6.0), heading.size());
    heading.paint(ui.painter(), at.min);
    let id = egui::Id::unique("gelabber-post-hits");
    let read = ui.interact(at, id, Sense::hover());
    crate::widgets::announce(&read, egui::Role::Heading, forums::list_posts());
    *y = at.bottom() + 4.0;
    let mut opened = None;
    for post in posts {
        let row = Rect::from_min_size(pos2(body.left(), *y), vec2(body.width(), ROW));
        *y += ROW;
        if row.bottom() < body.top() || row.top() > body.bottom() {
            continue;
        }
        let response = ui
            .interact(row.intersect(body), id.with(post.id), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        crate::widgets::announce(&response, egui::Role::Button, &post.name);
        if response.hovered() {
            ui.painter().rect_filled(row, corner(7.0), c.hover);
        }
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), row, 7.0, &theme);
        }
        let mid = row.center().y;
        icons::paint(
            ui.painter(),
            Icon::Forum,
            pos2(left, mid - 8.0),
            16.0,
            c.muted,
        );
        let when = time::format_from_now(post.at, now);
        let when = Block::single(ui, &when, TextStyle::new(11.0, 400.0, 1.5), c.muted);
        let when_left = row.right() - 12.0 - when.width();
        when.paint(ui.painter(), pos2(when_left, mid - when.height() / 2.0));
        let style = TextStyle::new(14.0, 700.0, 1.5);
        let room = when_left - left - 32.0;
        let title = line(ui, &post.name, style, c.text, room);
        title.paint(ui.painter(), pos2(left + 24.0, mid - title.height() / 2.0));
        if response.clicked() {
            opened = Some(post.id);
        }
    }
    *y += 12.0;
    opened
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    client: &Client,
    place: &Place,
    state: &mut SearchState,
    // Who mentions name: by token key, and the server's roles (GEL-107);
    // the channels the reader knows and the server's own emoji.
    (names, roles, channels, own): (
        &HashMap<String, String>,
        &HashMap<Uuid, RoleTag>,
        &mentions::Channels,
        OwnEmoji,
    ),
    me: Uuid,
    now: DateTime<Utc>,
    // Whom a filter can name, and what draws a hit's files.
    (people, images, call): (&[Member], &Images, &gelabber_call::Call),
) -> Option<SearchAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let t = ui.input(|i| i.time);
    let channel = place.channel;
    let all = place.all;
    let remembered = !prefs::get(ui.ctx()).search_conversation_only;
    let wide = all.is_some() && state.asked_wide.unwrap_or(remembered);
    let scope = all
        .filter(|_| wide)
        .unwrap_or(SearchScope::Channel(channel));
    let oldest = state.oldest_first;
    if t - state.changed_at < DEBOUNCE {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(DEBOUNCE));
    } else if state.wanted != state.asked
        || state.scope != Some(scope)
        || state.asked_oldest != oldest
    {
        // Typing on keeps the last hits until the new ones are there.
        state.asked = state.wanted.clone();
        state.scope = Some(scope);
        state.asked_oldest = oldest;
        state.more = None;
        state.more_failed = false;
        state.request = state.fetch(client, None);
    }
    if let Some(result) = poll(&mut state.request) {
        match result {
            Ok(page) => {
                state.marks.clone_from(&page.matched);
                state.pages = vec![page];
                state.pages_oldest = state.asked_oldest;
                state.result = Some(Ok(()));
                state.scroll = 0.0;
                state.unfolded.clear();
            }
            Err(e) => {
                state.pages.clear();
                state.result = Some(Err(crate::rules::failure_message(
                    &crate::rules::Failure::from_api(&e),
                    chrono::Utc::now(),
                )));
            }
        }
    }
    if let Some(result) = poll(&mut state.more) {
        match result {
            Ok(page) => {
                state.marks.extend_from_slice(&page.matched);
                state.pages.push(page);
                state.more_failed = false;
            }
            Err(_) => state.more_failed = true,
        }
    }
    crate::gradient::paint_page(ui.painter(), rect);
    let mut action = None;
    // Summary line: padding 10 20 0.
    let left = rect.left() + 20.0;
    let mut mid = rect.top() + 10.0 + 13.0;
    let mut switch_right = None;
    if let Some(all) = all {
        mid = rect.top() + 10.0 + SWITCH / 2.0;
        let at = pos2(left, rect.top() + 10.0);
        let (right, chosen) = scope_switch(ui, at, (place, all), wide);
        switch_right = Some(right);
        if let Some(wide) = chosen {
            state.asked_wide = None;
            prefs::update(ui.ctx(), |p| p.search_conversation_only = !wide);
        }
    }
    let back_to = match place.here {
        Here::Forum | Here::Media => forums::list_back(),
        Here::Conversation | Here::Post => texts::pane_back_to_chat(),
    };
    let back = back_label_of(ui, back_to);
    let back_left = rect.right() - 20.0 - back.width() - 16.0;
    if switch_right.is_some_and(|right| right + 8.0 > back_left) {
        mid += SWITCH / 2.0 + 8.0 + 13.0;
    }
    let id = egui::Id::unique(("gelabber-search-back", channel));
    let resp = back_button_of(ui, back_to, &back, pos2(back_left, mid), id);
    let back_rect = resp.rect;
    if resp.clicked() {
        action = Some(SearchAction::Close);
    }
    let filters_top = switch_right.map_or(back_rect.bottom(), |_| {
        back_rect.bottom().max(rect.top() + 10.0 + SWITCH)
    });
    let at = pos2(left, filters_top + 8.0);
    let (bottom, then) = filter_row(ui, at, rect.right() - 20.0, &state.text, people, channel);
    if let Some(text) = then {
        state.write(ui, channel, text);
    }
    let head = bottom + 10.0 + SWITCH;
    count_and_order(
        ui,
        state,
        channel,
        (left, rect.right() - 20.0, head - SWITCH),
    );
    let body = Rect::from_min_max(
        pos2(rect.left() + 12.0, head + 10.0),
        pos2(rect.right() - 12.0, rect.bottom()),
    );
    let line_style = TextStyle::new(14.0, 400.0, 1.5);
    if ui.rect_contains_pointer(body) {
        state.scroll = (state.scroll - ui.input(|i| i.smooth_scroll_delta.y)).max(0.0);
    }
    // Held to last frame's end, so the wheel stops at the last hit.
    state.scroll = state.scroll.min(state.max_scroll);
    let clip = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
    let mut y = body.top() - state.scroll;
    // `<p>` lines: padding 6 8.
    let state_line = |ui: &Ui, y: &mut f32, text: &str| {
        let block = Block::single(ui, text, line_style, c.muted);
        block.paint(&clip, pos2(body.left() + 8.0, *y + 6.0));
        *y += 6.0 + block.height() + 6.0;
    };
    let failed = matches!(state.result, Some(Err(_))) || state.more_failed;
    if state.result.is_none() {
        state_line(ui, &mut y, texts::search_running());
    }
    if failed {
        state_line(ui, &mut y, texts::search_failed());
        let retry = secondary(
            ui,
            pos2(body.left() + 8.0, y - 6.0),
            texts::list_reload(),
            true,
            egui::Id::unique(("gelabber-search-retry", channel)),
        );
        y += 32.0;
        if retry {
            if state.more_failed {
                state.more_failed = false;
                state.more = state.fetch(client, state.next_cursor());
            } else {
                state.request = state.fetch(client, None);
            }
        }
    }
    let hits = state.hits();
    let found = state.pages.first().map_or(&[][..], |page| &page.posts);
    let found: Vec<FoundPost> =
        client.with_state(|s| found.iter().filter_map(|c| FoundPost::of(s, c)).collect());
    if !found.is_empty() {
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(body));
        inner.set_clip_rect(body.intersect(ui.clip_rect()));
        let opened = post_hits(&mut inner, &mut y, &found, now);
        action = opened.map(SearchAction::OpenPost).or(action);
    }
    if matches!(state.result, Some(Ok(()))) && hits.is_empty() && found.is_empty() {
        state_line(ui, &mut y, texts::search_none());
    }
    let width = body.width() - 24.0;
    let folds = if place.fold {
        let rows: Vec<(Uuid, bool)> = client.with_state(|s| {
            hits.iter()
                .map(|m| (m.id, s.blocks_user(m.author.id)))
                .collect()
        });
        pane::folds(rows.into_iter(), &state.unfolded)
    } else {
        vec![None; hits.len()]
    };
    let places: HashMap<Uuid, HitPlace> = state
        .pages
        .iter()
        .flat_map(|page| &page.places)
        .map(|(post, place)| (*post, place.clone()))
        .collect();
    let names_place = all.is_some() || matches!(place.here, Here::Forum | Here::Media);
    let mut unfold = None;
    for (m, fold) in hits.into_iter().zip(folds) {
        match fold {
            Some(pane::Fold::First(count)) => {
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(body));
                inner.set_clip_rect(body.intersect(ui.clip_rect()));
                let at = pos2(body.left() + 12.0, y + 4.0);
                if pane::paint_fold(&mut inner, at, count).clicked() {
                    unfold = Some(m.id);
                }
                y += pane::FOLD + 8.0;
                continue;
            }
            Some(pane::Fold::Hidden) => continue,
            None => {}
        }
        // Behind a content notice not confirmed yet (GEL-264): only where
        // it is.
        let listed = places
            .get(&m.channel_id)
            .map_or(m.channel_id, |place| place.forum_id);
        let hidden = matches!(all, Some(SearchScope::Server(server))
            if client.with_state(|s| s.content_hidden(server, listed)));
        let conversation = names_place
            .then(|| place_name(client, channels, &places, m.channel_id, hidden))
            .flatten();
        let style = TextStyle::new(13.0, 400.0, 1.5);
        if hidden {
            let place = conversation.unwrap_or_default();
            let at = pos2(body.left(), y);
            let when = time::format_when(m.created_at, now);
            let (height, open) = hidden_hit(ui, body, at, m.id, (&place, &when));
            if open {
                action = Some(SearchAction::Open {
                    channel: m.channel_id,
                    message: m.id,
                });
            }
            y += height;
            continue;
        }
        let when = Rich::new(style)
            .push(
                &time::format_when(m.created_at, now),
                TextStyle::new(11.0, 400.0, 1.5),
                c.muted,
            )
            .layout(ui);
        let bot = BotLabel::of(ui, m.author.kind());
        let bot_w = bot_label::width(bot.as_ref());
        let room = width - when.width() - 8.0 - bot_w;
        let name = line(
            ui,
            m.author.shown_name(),
            style.weight(700.0),
            c.text,
            if names_place { room * 0.6 } else { room },
        );
        let tag = conversation
            .as_deref()
            .map(|place| line(ui, place, style, c.muted, room - name.width() - 8.0));
        // The message's markdown, as MessageContent draws it here.
        let mentions = Mentions {
            names,
            roles,
            channels,
            me: Some(me),
            everyone: m.mention_everyone,
            mentions: &m.mentions,
            mention_roles: &m.mention_roles,
            replied: m
                .reply
                .as_ref()
                .and_then(|r| r.author.as_ref())
                .map(|a| a.id),
            own: Some(own),
            spoilers_shown: place.spoilers_shown,
        };
        let laid = content::layout_hit(ui, &content::blocks_of(m), width, &mentions, &state.marks);
        let open = Block::single(
            ui,
            texts::search_open_in_context(),
            TextStyle::new(12.0, 400.0, 1.5),
            c.muted,
        );
        // Padding 10, the head line, the text after its top margin,
        // the link's line after the text's bottom margin and its own 4.
        let text_top = 10.0 + name.height() + laid.margin_top;
        let open_top = text_top + laid.height + laid.margin_bottom + 4.0;
        let h = open_top + open.height() + 10.0;
        let hit = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), h));
        if hit.bottom() > body.top() && hit.top() < body.bottom() {
            let resp = ui.interact(
                hit.intersect(body),
                egui::Id::unique(("gelabber-search-hit", m.id)),
                Sense::click(),
            );
            let text = super::poll::one_line(m, names, channels);
            let text = if text.is_empty() {
                preview_text("", &m.attachments, m.gif.is_some())
            } else {
                text
            };
            let author = &bot_label::spoken(m.author.shown_name(), m.author.kind());
            let label = match &conversation {
                Some(place) => texts::search_hit_label_in(author, place, &text),
                None => texts::search_hit_label(author, &text),
            };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            // The hit's text lies over it (selectable), so its hover is
            // the pointer's place, and a click on the text opens it too.
            let hot = ui.rect_contains_pointer(hit.intersect(body));
            if hot {
                clip.rect_filled(hit, corner(7.0), c.hover);
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let x = hit.left() + 12.0;
            name.paint(&clip, pos2(x, y + 10.0));
            if let Some(bot) = &bot {
                let mid = y + 10.0 + name.height() / 2.0;
                bot.paint_on(&clip, pos2(x + name.width(), mid));
            }
            let mut end = x + name.width() + bot_w + 8.0;
            if let Some(tag) = &tag {
                tag.paint(&clip, pos2(end, y + 10.0));
                end += tag.width() + 8.0;
            }
            when.paint(&clip, pos2(end, y + 10.0));
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(body));
            inner.set_clip_rect(body.intersect(ui.clip_rect()));
            let painted = laid.paint(
                &mut inner,
                pos2(x, y + text_top),
                egui::Id::unique(("gelabber-search-text", m.id)),
                false,
                None,
            );
            open.paint_tinted(&clip, pos2(x, y + open_top), hot.then_some(c.accent_text));
            if resp.clicked() || painted.text.is_some_and(|t| t.clicked()) {
                action = Some(SearchAction::Open {
                    channel: m.channel_id,
                    message: m.id,
                });
            }
        }
        y += h;
        let around = attachments::Around {
            spoilers_shown: place.spoilers_shown,
            small: true,
            ..Default::default()
        };
        let files = attachments::layout(ui, images, call, &m.attachments, width, around);
        let gif = m.gif.as_ref().map(|gif| {
            let size = attachments::gif_box(gif);
            (gif, size * 1f32.min(GIF_HEIGHT / size.y))
        });
        let height =
            files.as_ref().map_or(0.0, |files| files.height) + gif.map_or(0.0, |(_, size)| size.y);
        if height == 0.0 {
            continue;
        }
        if y + height > body.top() && y < body.bottom() {
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(body));
            inner.set_clip_rect(body.intersect(ui.clip_rect()));
            let at = pos2(body.left() + 12.0, y);
            let id = egui::Id::unique(("gelabber-search-files", m.id));
            let pressed = match (&files, gif) {
                (Some(files), _) => files.paint(&mut inner, images, at, id, &mut None),
                (None, Some((gif, size))) => {
                    let still = gif.still.as_deref().unwrap_or(&gif.url);
                    let still = client.http().gif_media_url(still);
                    let rect = Rect::from_min_size(at, size);
                    attachments::paint_gif(&mut inner, images, gif, &still, m.id, rect, id);
                    None
                }
                (None, None) => None,
            };
            // The viewer names no message to go to: the hit does that.
            action = pressed.map(SearchAction::Media).or(action);
        }
        y += height + 10.0;
    }
    state.unfolded.extend(unfold);
    if let Some((label, enabled)) = state.more_button() {
        let at = pos2(body.left(), y + 8.0);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        let id = egui::Id::unique(("gelabber-search-more", channel));
        if secondary(&mut child, at, label, enabled, id) {
            state.more = state.fetch(client, state.next_cursor());
        }
        // The button (13px line, padding 6) under its 8px gap, and 8 below.
        y += 8.0 + 19.5 + 12.0 + 8.0;
    }
    let content = y + state.scroll - body.top();
    let max_scroll = (content - body.height()).max(0.0);
    if max_scroll != state.max_scroll {
        state.max_scroll = max_scroll;
        ui.ctx().request_repaint();
    }
    action
}

/// A hit that says only where it is, `(place, when)`, at `at` in `body`;
/// its height, and whether it was pressed.
fn hidden_hit(
    ui: &mut Ui,
    body: Rect,
    at: egui::Pos2,
    message: Uuid,
    (place, when): (&str, &str),
) -> (f32, bool) {
    let c = Theme::of(ui.ctx()).c;
    let width = body.width() - 24.0;
    let style = TextStyle::new(13.0, 400.0, 1.5);
    let stamp = Block::single(ui, when, TextStyle::new(11.0, 400.0, 1.5), c.muted);
    let room = width - stamp.width() - 8.0;
    let name = line(ui, place, style.weight(700.0), c.text, room);
    let hidden = gelabber_i18n::servers::content_notice_hidden();
    let words = Block::wrapped(ui, hidden, style, c.muted, width);
    let height = 10.0 + name.height() + 4.0 + words.height() + 10.0;
    let rect = Rect::from_min_size(at, vec2(body.width(), height)).intersect(body);
    let id = egui::Id::unique(("gelabber-search-hit", message));
    let response = ui.interact(rect, id, Sense::click());
    let label = format!("{place}, {when}: {hidden}");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let clip = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
    if response.hovered() {
        clip.rect_filled(rect, corner(7.0), c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let x = at.x + 12.0;
    name.paint(&clip, pos2(x, at.y + 10.0));
    stamp.paint(&clip, pos2(x + name.width() + 8.0, at.y + 10.0));
    words.paint(&clip, pos2(x, at.y + 10.0 + name.height() + 4.0));
    (height, response.clicked())
}

/// How many hits there are and the switch of their order, in the line from
/// `left` to `right` at `top`.
fn count_and_order(
    ui: &mut Ui,
    state: &mut SearchState,
    channel: Uuid,
    (left, right, top): (f32, f32, f32),
) {
    if let Some(total) = state.pages.first().and_then(|page| page.total) {
        let n = if total > TOTAL_MAX {
            format!("{TOTAL_MAX}+")
        } else {
            total.to_string()
        };
        let text = texts::search_results(total, &n);
        let style = TextStyle::new(12.0, 400.0, 1.5);
        let count = Block::single(ui, &text, style, Theme::of(ui.ctx()).c.muted);
        let at = Rect::from_min_size(
            pos2(left, top + (SWITCH - count.height()) / 2.0),
            count.size(),
        );
        count.paint(ui.painter(), at.min);
        let id = egui::Id::unique(("gelabber-search-count", channel));
        let response = ui.interact(at, id, Sense::hover());
        crate::widgets::announce(&response, egui::Role::Status, &text);
    }
    let labels = [texts::search_newest(), texts::search_oldest()];
    let selected = usize::from(state.oldest_first);
    let width = controls::chips_width(ui, &labels, selected);
    let rect = Rect::from_min_size(pos2(right - width, top), vec2(width, SWITCH));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let id = ("gelabber-search-order", channel);
    if let Some(chosen) = controls::chips(&mut child, id, &labels, selected, SWITCH, None) {
        state.oldest_first = chosen == 1;
    }
}

// messages/searchTerms.ts. A word is a run of letters and digits.

fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.char_indices()
        .filter(|&(i, c)| {
            c.is_alphanumeric()
                && !text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric)
        })
        .map(move |(start, _)| {
            let len = text[start..]
                .find(|c: char| !c.is_alphanumeric())
                .unwrap_or(text.len() - start);
            (start, &text[start..start + len])
        })
}

/// `markMatches`: `text` in runs, `true` where one of `terms` stands as a
/// whole word.
pub fn mark_matches<'t>(text: &'t str, terms: &[String]) -> Vec<(&'t str, bool)> {
    let mut runs = Vec::new();
    let mut at = 0;
    for (start, word) in words(text) {
        if !terms.contains(&word.to_lowercase()) {
            continue;
        }
        if start > at {
            runs.push((&text[at..start], false));
        }
        runs.push((word, true));
        at = start + word.len();
    }
    if at < text.len() {
        runs.push((&text[at..], false));
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_whole_words_in_any_case() {
        // The word forms the server names, whole and in any case.
        let terms = vec!["snack".to_owned(), "snacks".to_owned()];
        assert_eq!(
            mark_matches("Bringst du die Snacks mit? Snack, snacksalat", &terms),
            [
                ("Bringst du die ", false),
                ("Snacks", true),
                (" mit? ", false),
                ("Snack", true),
                (", snacksalat", false)
            ]
        );
        let terms = vec!["äpfel".to_owned()];
        assert_eq!(
            mark_matches("Äpfel und äpfel", &terms),
            [("Äpfel", true), (" und ", false), ("äpfel", true)]
        );
        assert_eq!(mark_matches("nichts", &[]), [("nichts", false)]);
    }

    fn page(ids: &[u128], has_more: bool) -> SearchPage {
        let messages: Vec<serde_json::Value> = ids
            .iter()
            .map(|n| {
                serde_json::json!({
                    "id": Uuid::from_u128(*n),
                    "channel_id": Uuid::nil(),
                    "author": {"id": Uuid::nil(), "name": "A", "avatar_url": null},
                    "content": "Snacks",
                    "created_at": format!("2026-11-05T16:{:02}:00Z", *n),
                    "edited_at": null,
                    "revision": 0,
                    "created_order": *n,
                })
            })
            .collect();
        serde_json::from_value(
            serde_json::json!({"messages": messages, "has_more": has_more, "matched": []}),
        )
        .unwrap()
    }

    #[test]
    fn older_hits_page_from_the_oldest_hit() {
        let mut s = SearchState::default();
        assert_eq!(s.more_button(), None);
        s.pages = vec![page(&[30, 31, 32], true)];
        assert_eq!(
            s.next_cursor().as_deref(),
            Some("2026-11-05T16:30:00Z|00000000-0000-0000-0000-00000000001e")
        );
        assert_eq!(s.more_button(), Some(("Ältere Treffer", true)));
        // The next page from its own oldest; the last one ends the paging.
        s.pages.push(page(&[10, 11], true));
        assert!(
            s.next_cursor()
                .unwrap()
                .starts_with("2026-11-05T16:10:00Z|")
        );
        s.pages.push(page(&[5], false));
        assert_eq!(s.next_cursor(), None);
        assert_eq!(s.more_button(), None);
        // Oldest first, the newest hit of the page is its last.
        s.pages = vec![page(&[5, 6], true)];
        s.pages_oldest = true;
        assert!(
            s.next_cursor()
                .unwrap()
                .starts_with("2026-11-05T16:06:00Z|")
        );
        assert_eq!(s.more_button(), Some(("Neuere Treffer", true)));
    }

    #[test]
    fn an_emptied_field_forgets_the_hits() {
        let mut s = SearchState {
            text: "Snacks".into(),
            asked: Search::read("Snacks", &[]),
            pages: vec![page(&[30], false)],
            result: Some(Ok(())),
            ..SearchState::default()
        };
        s.settle();
        assert_eq!(s.pages.len(), 1);
        s.text.clear();
        s.settle();
        assert!(s.pages.is_empty() && s.result.is_none());
        // The same words again: a new request, not the old hits.
        s.text = "Snacks".into();
        s.read(&[]);
        assert!(s.active(10.0));
    }

    #[test]
    fn the_hits_scroll_no_further_than_the_last() {
        let client = Client::new("http://127.0.0.1:9").expect("client");
        let state = std::cell::RefCell::new(SearchState {
            text: "Snacks".into(),
            wanted: Search::read("Snacks", &[]),
            asked: Search::read("Snacks", &[]),
            scope: Some(SearchScope::Channel(Uuid::nil())),
            pages: vec![page(&(1..=12).collect::<Vec<_>>(), false)],
            result: Some(Ok(())),
            changed_at: -10.0,
            ..SearchState::default()
        });
        let names = HashMap::new();
        let images = Images::new(client.clone());
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(600.0, 400.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                let rect = ui.max_rect();
                let _ = show(
                    ui,
                    rect,
                    &client,
                    &Place {
                        channel: Uuid::nil(),
                        here: Here::Conversation,
                        all: None,
                        fold: false,
                        spoilers_shown: false,
                    },
                    &mut state.borrow_mut(),
                    (
                        &names,
                        crate::screens::chat::content::no_roles(),
                        crate::screens::chat::content::no_channels(),
                        crate::screens::chat::own_emoji::tests::none(),
                    ),
                    Uuid::nil(),
                    Utc::now(),
                    (&[], &images, crate::screens::chat::player::tests::no_call()),
                );
            });
        harness.run_steps(2);
        harness.event(egui::Event::PointerMoved(pos2(300.0, 200.0)));
        for _ in 0..40 {
            harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -300.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run_steps(30);
        let s = state.borrow();
        assert!(s.max_scroll > 0.0);
        assert!(s.scroll <= s.max_scroll, "{} > {}", s.scroll, s.max_scroll);
        drop(s);
        // Hits are still on screen, not blank space past them.
        use egui_kittest::kittest::Queryable as _;
        assert!(
            harness
                .query_all_by_label_contains("Zur Nachricht von A")
                .next()
                .is_some()
        );
    }

    #[test]
    fn a_running_page_shows_loading() {
        let client = Client::new("http://127.0.0.1:9").expect("client");
        let mut s = SearchState {
            asked: Search::read("Snacks", &[]),
            scope: Some(SearchScope::Channel(Uuid::nil())),
            pages: vec![page(&[30], true)],
            ..SearchState::default()
        };
        s.more = s.fetch(&client, s.next_cursor());
        assert_eq!(s.more_button(), Some(("Lädt…", false)));
    }

    /// The hits of the search before stay until the new ones come; their end
    /// is no place to go on from in the new search.
    #[test]
    fn no_next_page_while_another_search_is_out() {
        let client = Client::new("http://127.0.0.1:9").expect("client");
        let mut s = SearchState {
            asked: Search::read("Brot", &[]),
            scope: Some(SearchScope::Channel(Uuid::nil())),
            pages: vec![page(&[30], true)],
            ..SearchState::default()
        };
        assert_eq!(s.more_button(), Some(("Ältere Treffer", true)));
        s.request = s.fetch(&client, None);
        assert_eq!(s.more_button(), Some(("Ältere Treffer", false)));
    }
}
