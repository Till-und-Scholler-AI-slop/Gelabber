//! The header search's hits over the list (messages/MessageSearch.tsx,
//! chat.css `.lr-search-*`): after 250ms of typing, newest first, 25 a
//! page with "Ältere Treffer" for the next; a hit opens in its context. A
//! switch above them leads from the whole server or all DMs to the open
//! conversation alone and back (GEL-137).

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use egui::{Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_client::{ApiError, Client, MessagePage, SearchScope};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::content::{self, Mentions, RoleTag};
use super::mentions;
use super::own_emoji::OwnEmoji;
use super::{pane, time};
use crate::screens::settings::{controls, prefs};
use crate::screens::shell::common::line;
use crate::task::{Pending, poll};
use crate::text::{Block, Rich, TextStyle};
use crate::theme::{Theme, corner};

const DEBOUNCE: f64 = 0.25;
/// `limit: "25"` (messages/search.ts).
const PAGE: u32 = 25;
/// `.ui-chip` (`--lr-control-sm`).
const SWITCH: f32 = 32.0;

type Request = Option<Pending<Result<MessagePage, ApiError>>>;

#[derive(Default)]
pub struct SearchState {
    pub text: String,
    changed_at: f64,
    query: String,
    /// Where `query` was asked for.
    scope: Option<SearchScope>,
    /// What a shortcut asked for, until the field is left empty: the whole
    /// server or all DMs, or the conversation alone. Else the choice this
    /// device remembers.
    asked_wide: Option<bool>,
    /// The server has no search beyond a channel (before v0.24, remove in
    /// v0.25).
    channel_only: bool,
    /// Runs of blocked hits opened with "Anzeigen", by their first.
    unfolded: HashSet<Uuid>,
    /// The query of the shown hits, whose words they mark (typing on keeps
    /// the last hits until the new ones are there).
    shown: String,
    request: Request,
    /// The first page's answer, or its error.
    result: Option<Result<(), String>>,
    /// Loaded pages, newest first; each page oldest → newest.
    pages: Vec<MessagePage>,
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
        if self.text.trim().is_empty() && !(self.query.is_empty() && self.pages.is_empty()) {
            *self = Self {
                text: std::mem::take(&mut self.text),
                asked_wide: self.asked_wide,
                channel_only: self.channel_only,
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

    /// Whether the hits replace the list (typing paused with text).
    pub fn active(&mut self, now: f64) -> bool {
        !self.text.trim().is_empty()
            && (now - self.changed_at >= DEBOUNCE || !self.query.is_empty())
    }

    /// `getNextPageParam`: `<created_at>|<id>` of the oldest hit of the
    /// last page, while the server has more.
    pub fn next_cursor(&self) -> Option<String> {
        let last = self.pages.last()?;
        let oldest = last.messages.first()?;
        last.has_more.then(|| oldest.cursor())
    }

    /// The button under the hits: its label and whether it can be pressed,
    /// `None` without a next page.
    pub fn more_button(&self) -> Option<(&'static str, bool)> {
        self.next_cursor()?;
        Some(if self.more.is_some() {
            (texts::search_loading_more(), false)
        } else {
            (texts::search_older(), true)
        })
    }

    fn fetch(&self, client: &Client, before: Option<String>) -> Request {
        let scope = self.scope?;
        let http = client.http().clone();
        let q = self.query.clone();
        Some(Pending::spawn(client, async move {
            http.search_messages(scope, &q, before, Some(PAGE)).await
        }))
    }
}

pub enum SearchAction {
    Close,
    Open { channel: Uuid, message: Uuid },
}

/// The conversation the search belongs to.
pub struct Place {
    pub channel: Uuid,
    /// The whole of its server, or all DMs; `None` where the search stays in
    /// the conversation.
    pub all: Option<SearchScope>,
    /// Fold the hits of people the user blocks, as the list does (#565).
    pub fold: bool,
}

/// `channelTag`, or the DM's person: where a hit is.
fn place_name(client: &Client, channels: &mentions::Channels, channel: Uuid) -> Option<String> {
    match channels.get(&channel) {
        Some(tag) if tag.voice => Some(tag.name.clone()),
        Some(tag) => Some(format!("#{}", tag.name)),
        None => client.with_state(|s| Some(s.dm(channel)?.peer.shown_name().to_owned())),
    }
}

/// The switch between `all` and the open conversation: where it ends and,
/// pressed, whether the search covers `all` now.
fn scope_switch(
    ui: &mut Ui,
    at: egui::Pos2,
    (channel, all): (Uuid, SearchScope),
    wide: bool,
) -> (f32, Option<bool>) {
    let labels = if all == SearchScope::Dms {
        [texts::search_all_dms(), texts::search_this_conversation()]
    } else {
        [texts::search_this_server(), texts::search_this_channel()]
    };
    let selected = usize::from(!wide);
    let width = controls::chips_width(ui, &labels, selected);
    let rect = Rect::from_min_size(at, vec2(width, SWITCH));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    let id = ("gelabber-search-scope", channel);
    let chosen = controls::chips(&mut child, id, &labels, selected, SWITCH, None);
    (rect.right(), chosen.map(|i| i == 0))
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
) -> Option<SearchAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let t = ui.input(|i| i.time);
    let channel = place.channel;
    let all = place.all.filter(|_| !state.channel_only);
    let remembered = !prefs::get(ui.ctx()).search_conversation_only;
    let wide = all.is_some() && state.asked_wide.unwrap_or(remembered);
    let scope = all
        .filter(|_| wide)
        .unwrap_or(SearchScope::Channel(channel));
    let wanted = state.text.trim().to_owned();
    if t - state.changed_at < DEBOUNCE {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(DEBOUNCE));
    } else if wanted != state.query || state.scope != Some(scope) {
        // Typing on keeps the last hits until the new ones are there.
        state.query = wanted;
        state.scope = Some(scope);
        state.more = None;
        state.more_failed = false;
        state.request = state.fetch(client, None);
    }
    if let Some(result) = poll(&mut state.request) {
        match result {
            Ok(page) => {
                state.pages = vec![page];
                state.shown = state.query.clone();
                state.result = Some(Ok(()));
                state.scroll = 0.0;
                state.unfolded.clear();
            }
            // A server before v0.24 has only the channel's search: the next
            // frame asks for that (remove in v0.25).
            Err(e) if e.code() == "not_found" && wide => {
                state.channel_only = true;
                ui.ctx().request_repaint();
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
                state.pages.push(page);
                state.more_failed = false;
            }
            Err(_) => state.more_failed = true,
        }
    }
    ui.painter().rect_filled(rect, 0.0, c.bg);
    let mut action = None;
    // Summary line: padding 10 20 0.
    let left = rect.left() + 20.0;
    let mut mid = rect.top() + 10.0 + 13.0;
    let mut switch_right = None;
    if let Some(all) = all {
        mid = rect.top() + 10.0 + SWITCH / 2.0;
        let at = pos2(left, rect.top() + 10.0);
        let (right, chosen) = scope_switch(ui, at, (channel, all), wide);
        switch_right = Some(right);
        if let Some(wide) = chosen {
            state.asked_wide = None;
            prefs::update(ui.ctx(), |p| p.search_conversation_only = !wide);
        }
    } else {
        let style = TextStyle::new(12.0, 400.0, 1.5);
        let summary = Block::single(ui, texts::search_summary(), style, c.muted);
        summary.paint(ui.painter(), pos2(left, rect.top() + 10.0 + 4.0));
    }
    let back = Block::single(
        ui,
        texts::pane_back_to_chat(),
        TextStyle::new(12.0, 600.0, 1.5),
        c.muted,
    );
    let back_left = rect.right() - 20.0 - back.width() - 16.0;
    // Where both have no room in one line, as in a voice channel's chat, it
    // wraps under the switch.
    if switch_right.is_some_and(|right| right + 8.0 > back_left) {
        mid += SWITCH / 2.0 + 8.0 + 13.0;
    }
    let back_rect =
        Rect::from_min_size(pos2(back_left, mid - 13.0), vec2(back.width() + 16.0, 26.0));
    let resp = ui.interact(
        back_rect,
        egui::Id::unique(("gelabber-search-back", channel)),
        Sense::click(),
    );
    if resp.hovered() {
        ui.painter().rect_filled(back_rect, corner(7.0), c.hover);
    }
    back.paint_tinted(
        ui.painter(),
        pos2(back_rect.left() + 8.0, back_rect.top() + 4.0),
        resp.hovered().then_some(c.text),
    );
    if resp.clicked() {
        action = Some(SearchAction::Close);
    }
    let body = Rect::from_min_max(
        pos2(
            rect.left() + 12.0,
            switch_right.map_or(back_rect.bottom(), |_| {
                back_rect.bottom().max(rect.top() + 10.0 + SWITCH)
            }) + 10.0,
        ),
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
    let hits: Vec<&gelabber_client::Message> = state
        .pages
        .iter()
        .flat_map(|page| page.messages.iter().rev())
        .collect();
    if matches!(state.result, Some(Ok(()))) && hits.is_empty() {
        state_line(ui, &mut y, texts::search_none());
    }
    let width = body.width() - 24.0;
    let terms = search_terms(&state.shown);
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
        // `p:first-child`: the name, where the hit is and the time, 8 apart
        // on the name's baseline; the time keeps its room.
        let style = TextStyle::new(13.0, 400.0, 1.5);
        let when = Rich::new(style)
            .push(
                &time::format_when(m.created_at, now),
                TextStyle::new(11.0, 400.0, 1.5),
                c.muted,
            )
            .layout(ui);
        let room = width - when.width() - 8.0;
        let name = line(
            ui,
            m.author.shown_name(),
            style.weight(700.0),
            c.text,
            if all.is_some() { room * 0.6 } else { room },
        );
        let conversation = all.and_then(|_| place_name(client, channels, m.channel_id));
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
        };
        let laid = content::layout_hit(ui, &content::blocks_of(m), width, &mentions, &terms);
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
            let voice = m.voice().map(gelabber_client::Voice::name);
            let text = if text.is_empty() {
                voice.as_deref().unwrap_or_else(|| texts::notify_file())
            } else {
                &text
            };
            let author = m.author.shown_name();
            let label = match &conversation {
                Some(place) => texts::search_hit_label_in(author, place, text),
                None => texts::search_hit_label(author, text),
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
            let mut end = x + name.width() + 8.0;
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

// messages/searchTerms.ts: the server searches with
// `websearch_to_tsquery('simple', q)`: whole words in any case, `"…"` for a
// phrase, `-word` to leave out, `or` between alternatives. A word is a run
// of letters and digits.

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

/// `searchTerms`: the words of `q` a hit can contain, lower-cased.
pub fn search_terms(q: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for token in q.replace('"', " ").split_whitespace() {
        if token.starts_with('-') || token.eq_ignore_ascii_case("or") {
            continue;
        }
        for (_, word) in words(token) {
            let word = word.to_lowercase();
            if !terms.contains(&word) {
                terms.push(word);
            }
        }
    }
    terms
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
    fn search_terms_and_marks() {
        assert_eq!(search_terms("Snacks"), ["snacks"]);
        assert_eq!(
            search_terms("\"Film oder\" -Spiel or Chips"),
            ["film", "oder", "chips"]
        );
        assert!(search_terms("  ").is_empty());
        let terms = vec!["snacks".to_owned()];
        assert_eq!(
            mark_matches("Bringst du die Snacks mit? snacksalat", &terms),
            [
                ("Bringst du die ", false),
                ("Snacks", true),
                (" mit? snacksalat", false)
            ]
        );
        let terms = vec!["äpfel".to_owned()];
        assert_eq!(
            mark_matches("Äpfel und äpfel", &terms),
            [("Äpfel", true), (" und ", false), ("äpfel", true)]
        );
        assert_eq!(mark_matches("nichts", &[]), [("nichts", false)]);
    }

    fn page(ids: &[u128], has_more: bool) -> MessagePage {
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
        serde_json::from_value(serde_json::json!({"messages": messages, "has_more": has_more}))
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
    }

    #[test]
    fn an_emptied_field_forgets_the_hits() {
        let mut s = SearchState {
            text: "Snacks".into(),
            query: "Snacks".into(),
            shown: "Snacks".into(),
            pages: vec![page(&[30], false)],
            result: Some(Ok(())),
            ..SearchState::default()
        };
        s.settle();
        assert_eq!(s.query, "Snacks");
        s.text.clear();
        s.settle();
        assert!(s.query.is_empty() && s.pages.is_empty() && s.result.is_none());
        // The same words again: a new request, not the old hits.
        s.text = "Snacks".into();
        assert!(s.active(10.0));
    }

    #[test]
    fn the_hits_scroll_no_further_than_the_last() {
        let client = Client::new("http://127.0.0.1:9").expect("client");
        let state = std::cell::RefCell::new(SearchState {
            text: "Snacks".into(),
            query: "Snacks".into(),
            scope: Some(SearchScope::Channel(Uuid::nil())),
            shown: "Snacks".into(),
            pages: vec![page(&(1..=12).collect::<Vec<_>>(), false)],
            result: Some(Ok(())),
            changed_at: -10.0,
            ..SearchState::default()
        });
        let names = HashMap::new();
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
                        all: None,
                        fold: false,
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
            query: "Snacks".into(),
            scope: Some(SearchScope::Channel(Uuid::nil())),
            pages: vec![page(&[30], true)],
            ..SearchState::default()
        };
        s.more = s.fetch(&client, s.next_cursor());
        assert_eq!(s.more_button(), Some(("Lädt…", false)));
    }
}
