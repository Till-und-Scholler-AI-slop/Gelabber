//! The search of the look-up column (messages/MessageSearch.tsx): asked
//! 250ms after the last key, newest first, 25 a page with "Ältere Treffer"
//! for the next. It covers the whole server or all DMs, or the open
//! conversation alone (GEL-137); its words and marks are in the field over
//! it (`search_field.rs`).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use egui::{Sense, Ui, pos2, vec2};
use gelabber_client::{
    ApiError, Client, HitPlace, Message, PostCard, SearchPage, SearchScope, State,
};
use gelabber_i18n::{chat as texts, forums};
use uuid::Uuid;

use super::attachments::MediaAction;
use super::mentions::{self, Member};
use super::search_field::Picking;
use super::search_filters::{self as filters, Filter, Has, Key, Search};
use super::small_row::{self, Look, Reading, Rows};
use super::{lookup, pane, time};
use crate::icons::{self, Icon};
use crate::screens::shell::common::{channel_tag, line};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::Button;

const DEBOUNCE: f64 = 0.25;
/// `limit: "25"` (messages/search.ts).
const PAGE: u32 = 25;
/// The server counts no further.
const TOTAL_MAX: u32 = 1000;
/// A tab that leaves hits out reads on until it has this many.
const ENOUGH: usize = 8;

type Request = Option<Pending<Result<SearchPage, ApiError>>>;

/// What a tab leaves of the hits: pictures and videos, or other files, or
/// messages with a link. The server is asked for the kind they have in
/// common.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kinds {
    #[default]
    All,
    Media,
    Files,
    Links,
}

impl Kinds {
    fn asked(self) -> Option<Has> {
        match self {
            Self::All => None,
            Self::Media | Self::Files => Some(Has::File),
            Self::Links => Some(Has::Link),
        }
    }

    fn keeps(self, message: &Message) -> bool {
        let media = |file: &gelabber_client::Attachment| {
            file.content_type.starts_with("image/") || file.content_type.starts_with("video/")
        };
        match self {
            Self::All | Self::Links => true,
            Self::Media => message.attachments.iter().any(media),
            Self::Files => message.attachments.iter().any(|file| !media(file)),
        }
    }
}

#[derive(Default)]
pub struct SearchState {
    /// The words, or while a filter is picked what is typed for it.
    pub text: String,
    /// The filters set, as marks in the field.
    pub marks: Vec<Filter>,
    pub picking: Option<Picking>,
    /// The field is to take the keyboard.
    pub focus: bool,
    changed_at: f64,
    kinds: Kinds,
    /// What is looked for now, and what the hits were asked for.
    wanted: Search,
    asked: Search,
    /// Where and in which order `asked` was asked for.
    scope: Option<SearchScope>,
    asked_oldest: bool,
    pub oldest_first: bool,
    /// What a shortcut asked for: the whole server or all DMs, or the
    /// conversation alone. Else the choice this device remembers.
    pub asked_wide: Option<bool>,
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
    matched: Vec<String>,
    /// The next page on its way (`isFetchingNextPage`).
    more: Request,
    /// The next page failed (`isFetchNextPageError`).
    more_failed: bool,
}

impl SearchState {
    /// The words looked for: beside a filter being picked, those before it.
    fn words(&self) -> &str {
        self.picking.as_ref().map_or(&self.text, |p| &p.words)
    }

    /// Whether the field has anything to look for in it.
    pub fn in_use(&self) -> bool {
        !self.words().trim().is_empty() || !self.marks.is_empty()
    }

    /// The field was typed in: finished filters become marks, and one being
    /// typed is picked from the list under the field.
    pub fn typed(&mut self, people: &[Member], now: f64) {
        self.changed_at = now;
        if let Some(picking) = &self.picking {
            let ended = self.text.ends_with(char::is_whitespace);
            let value = ended.then(|| filters::value_of(picking.key, &self.text, people));
            if let Some(filter) = value.flatten() {
                self.pick(filter, now);
            }
        } else if let Some((key, value)) = filters::take(&mut self.text, &mut self.marks, people) {
            self.ask_for(key);
            self.text = value;
        }
    }

    /// Lets the reader pick what `key` says.
    pub fn ask_for(&mut self, key: Key) {
        let words = match self.picking.take() {
            Some(before) => before.words,
            None => std::mem::take(&mut self.text),
        };
        self.text.clear();
        self.picking = Some(Picking::new(key, words));
    }

    /// Sets the filter that was picked.
    pub fn pick(&mut self, filter: Filter, now: f64) {
        filters::set(&mut self.marks, filter);
        self.drop_picking();
        self.changed_at = now - DEBOUNCE;
    }

    pub fn drop_picking(&mut self) {
        if let Some(picking) = self.picking.take() {
            self.text = picking.words;
        }
    }

    /// Takes a mark out of the field.
    pub fn unmark(&mut self, at: usize, now: f64) {
        if at < self.marks.len() {
            self.marks.remove(at);
        }
        self.changed_at = now - DEBOUNCE;
    }

    pub fn clear(&mut self) {
        *self = Self {
            asked_wide: self.asked_wide,
            oldest_first: self.oldest_first,
            ..Self::default()
        };
    }

    /// An emptied field forgets the hits: the same words typed again later
    /// ask the server again. Else what is looked for now, of these `kinds`.
    pub fn settle(&mut self, people: &[Member], kinds: Kinds) {
        if !self.in_use() {
            if self.asked.looks_for() || !self.pages.is_empty() {
                let (text, picking) = (std::mem::take(&mut self.text), self.picking.take());
                self.clear();
                (self.text, self.picking) = (text, picking);
            }
            self.wanted = Search::default();
            return;
        }
        self.kinds = kinds;
        self.wanted = Search::with(self.words(), &self.marks, people).holding(kinds.asked());
    }

    /// What is looked for, for a list that is all here.
    pub fn wanted(&self) -> &Search {
        &self.wanted
    }

    /// Whether the hits replace the lists (typing paused with something to
    /// look for).
    pub fn active(&self, now: f64) -> bool {
        self.in_use()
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
        hits.retain(|hit| self.kinds.keeps(hit));
        hits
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

    /// Asks the server once typing pauses, and takes its answers.
    fn update(&mut self, ui: &Ui, client: &Client, scope: SearchScope) {
        let t = ui.input(|i| i.time);
        let oldest = self.oldest_first;
        if t - self.changed_at < DEBOUNCE {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(DEBOUNCE));
        } else if self.wanted != self.asked
            || self.scope != Some(scope)
            || self.asked_oldest != oldest
        {
            // Typing on keeps the last hits until the new ones are there.
            self.asked = self.wanted.clone();
            self.scope = Some(scope);
            self.asked_oldest = oldest;
            self.more = None;
            self.more_failed = false;
            self.request = self.fetch(client, None);
        }
        match poll(&mut self.request) {
            Some(Ok(page)) => {
                self.matched.clone_from(&page.matched);
                self.pages = vec![page];
                self.pages_oldest = self.asked_oldest;
                self.result = Some(Ok(()));
                self.unfolded.clear();
            }
            Some(Err(e)) => {
                self.pages.clear();
                self.result = Some(Err(crate::rules::failure_message(
                    &crate::rules::Failure::from_api(&e),
                    chrono::Utc::now(),
                )));
            }
            None => {}
        }
        match poll(&mut self.more) {
            Some(Ok(page)) => {
                self.matched.extend_from_slice(&page.matched);
                self.pages.push(page);
                self.more_failed = false;
            }
            Some(Err(_)) => self.more_failed = true,
            None => {}
        }
    }
}

/// What the search calls the place it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    Conversation,
    /// Every hit is in one of its posts (GEL-272).
    Forum,
    /// The gallery of a media channel.
    Media,
    Post,
}

impl Here {
    pub fn holds_posts(self) -> bool {
        matches!(self, Self::Forum | Self::Media)
    }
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
}

impl Place {
    /// The names of `all` and of the open conversation.
    pub fn scopes(&self) -> Option<[&'static str; 2]> {
        let all = self.all?;
        Some(if all == SearchScope::Dms {
            [texts::search_all_dms(), texts::search_this_conversation()]
        } else {
            let here = match self.here {
                Here::Conversation => texts::search_this_channel(),
                Here::Forum => forums::list_here(),
                Here::Media => forums::list_here_channel(),
                Here::Post => forums::post_here(),
            };
            [texts::search_this_server(), here]
        })
    }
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

/// A post found by its title, over the messages (web forums/PostHits.tsx);
/// whether it was pressed.
fn post_hit(ui: &mut Ui, post: &FoundPost, now: DateTime<Utc>) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    let id = egui::Id::unique("gelabber-post-hits").with(post.id);
    let seen = row.intersect(ui.clip_rect());
    let response = ui
        .interact(seen, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    crate::widgets::announce(&response, egui::Role::Button, &post.name);
    let plate = row.shrink2(vec2(space::S1, 0.0));
    if response.hovered() {
        ui.painter()
            .rect_filled(plate, corner(theme.radius.sm), c.hover);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_inset(ui.painter(), plate, theme.radius.sm, &theme);
    }
    let (left, mid) = (row.left() + space::S3, row.center().y);
    let icon = pos2(left + 4.0, mid - 8.0);
    icons::paint(ui.painter(), Icon::Forum, icon, 16.0, c.muted);
    let when = time::show_from_now(ui.ctx(), post.at, now);
    let when = Block::single(ui, &when, text::TIME, c.muted);
    let when_left = row.right() - space::S3 - when.width();
    when.paint(ui.painter(), pos2(when_left, mid - when.height() / 2.0));
    let left = left + 24.0 + space::S2;
    let style = text::UI.weight(600.0);
    let title = line(ui, &post.name, style, c.text, when_left - left - space::S2);
    title.paint(ui.painter(), pos2(left, mid - title.height() / 2.0));
    response.clicked()
}

/// What was pressed in the hits besides one of them.
#[derive(Default)]
pub struct Pressed {
    /// A post found by its title (GEL-272).
    pub post: Option<Uuid>,
    pub media: Option<MediaAction>,
}

/// The hits at the cursor, as rows of `rows`; `wide` over all of `place`.
pub fn results(
    ui: &mut Ui,
    rows: &mut Rows,
    client: &Client,
    place: &Place,
    state: &mut SearchState,
    reading: &Reading,
    wide: bool,
) -> Pressed {
    let c = Theme::of(ui.ctx()).c;
    let mut pressed = Pressed::default();
    let scope = place
        .all
        .filter(|_| wide)
        .unwrap_or(SearchScope::Channel(place.channel));
    state.update(ui, client, scope);
    let id = egui::Id::unique(("gelabber-search", place.channel));
    if state.result.is_none() {
        lookup::loading(ui, id.with("loading"));
        return pressed;
    }
    if matches!(state.result, Some(Err(_))) {
        if lookup::reload(ui, texts::search_failed()) {
            state.request = state.fetch(client, None);
        }
        return pressed;
    }
    let found = state.pages.first().map_or(&[][..], |page| &page.posts);
    let found: Vec<FoundPost> = if state.kinds == Kinds::All {
        client.with_state(|s| found.iter().filter_map(|c| FoundPost::of(s, c)).collect())
    } else {
        Vec::new()
    };
    let hits: Vec<Message> = state.hits().into_iter().cloned().collect();
    // A tab that leaves hits out cannot say how many there are.
    let total = state.pages.first().and_then(|page| page.total);
    if let Some(total) = total.filter(|n| *n > 0 && matches!(state.kinds, Kinds::All)) {
        let n = if total > TOTAL_MAX {
            format!("{TOTAL_MAX}+")
        } else {
            total.to_string()
        };
        let label = texts::search_results(total, &n);
        let count = Block::single(ui, &label, text::META, c.muted);
        let size = vec2(ui.available_width(), count.height() + space::S1);
        let (at, _) = ui.allocate_exact_size(size, Sense::hover());
        count.paint(ui.painter(), at.min + vec2(space::S3, 0.0));
        let response = ui.interact(at, id.with("count"), Sense::hover());
        crate::widgets::announce(&response, egui::Role::Status, &label);
    }
    for post in &found {
        if post_hit(ui, post, reading.now) {
            pressed.post = Some(post.id);
        }
    }
    let reads_on = hits.len() < ENOUGH && state.kinds != Kinds::All && !state.more_failed;
    if hits.is_empty() && found.is_empty() && (state.next_cursor().is_none() || !reads_on) {
        lookup::note(ui, texts::search_none());
    }
    let folds = if place.fold {
        let blocked: Vec<(Uuid, bool)> = client.with_state(|s| {
            let rows = hits.iter();
            rows.map(|m| (m.id, s.blocks_user(m.author.id))).collect()
        });
        pane::folds(blocked.into_iter(), &state.unfolded)
    } else {
        vec![None; hits.len()]
    };
    let places: HashMap<Uuid, HitPlace> = state
        .pages
        .iter()
        .flat_map(|page| &page.places)
        .map(|(post, place)| (*post, place.clone()))
        .collect();
    let names_place = wide || place.here.holds_posts();
    for (m, fold) in hits.iter().zip(folds) {
        if lookup::folded(ui, fold, m.id, &mut state.unfolded) {
            continue;
        }
        // Behind a content notice not confirmed yet (GEL-264): only where
        // it is.
        let listed = places
            .get(&m.channel_id)
            .map_or(m.channel_id, |place| place.forum_id);
        let hidden = matches!(place.all, Some(SearchScope::Server(server))
            if client.with_state(|s| s.content_hidden(server, listed)));
        let of = (names_place || hidden)
            .then(|| place_name(client, reading.channels, &places, m.channel_id, hidden))
            .flatten();
        let look = Look {
            place: of.as_deref(),
            hidden,
            marks: &state.matched,
            ..Look::default()
        };
        let row = small_row::show(ui, rows, m, reading, &look);
        pressed.media = row.media.or(pressed.media);
    }
    if state.more_failed && lookup::reload(ui, texts::search_failed()) {
        state.more_failed = false;
        state.more = state.fetch(client, state.next_cursor());
    }
    if let Some((label, enabled)) = state.more_button().filter(|_| !state.more_failed) {
        ui.add_space(space::S2);
        let more = ui
            .horizontal(|ui| {
                ui.add_space(space::S3);
                ui.add(Button::new(label).small().disabled(!enabled))
            })
            .inner;
        if more.clicked() || (reads_on && enabled) {
            state.more = state.fetch(client, state.next_cursor());
        }
    }
    pressed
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
        s.settle(&[], Kinds::All);
        assert_eq!(s.pages.len(), 1);
        s.text.clear();
        s.settle(&[], Kinds::All);
        assert!(s.pages.is_empty() && s.result.is_none());
        // The same words again: a new request, not the old hits.
        s.text = "Snacks".into();
        s.settle(&[], Kinds::All);
        assert!(s.active(10.0));
    }

    fn jonas() -> Member {
        Member::person(Uuid::from_u128(7), "Jonas").with_face(mentions::Face {
            username: Some("jonas".into()),
            avatar: None,
            nickname: None,
            account: None,
            bot: false,
        })
    }

    #[test]
    fn a_typed_filter_becomes_a_mark_and_the_words_stay() {
        let people = [jonas()];
        let labels =
            |s: &SearchState| -> Vec<String> { s.marks.iter().map(Filter::label).collect() };
        // Written in one go.
        let mut s = SearchState {
            text: "from:jonas Snacks".into(),
            ..SearchState::default()
        };
        s.typed(&people, 0.0);
        assert_eq!(
            (labels(&s), s.text.trim()),
            (vec!["Von Jonas".into()], "Snacks")
        );
        // Typed key by key: the value is picked from the list or typed on.
        s.text.push_str("has:");
        s.typed(&people, 0.0);
        assert!(s.picking.is_some() && s.text.is_empty());
        s.text = "image ".into();
        s.typed(&people, 0.0);
        assert!(s.picking.is_none());
        assert_eq!(labels(&s), ["Von Jonas", "Enthält Bild"]);
        assert_eq!(s.text.trim(), "Snacks");
        // One person at a time, and given up it leaves the words.
        s.ask_for(Key::From);
        s.drop_picking();
        assert_eq!(s.text.trim(), "Snacks");
        s.pick(Filter::From(jonas()), 0.0);
        assert_eq!(labels(&s), ["Enthält Bild", "Von Jonas"]);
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
        assert_eq!(s.more_button(), Some(("Wird geladen …", false)));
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
