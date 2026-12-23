//! A message in its context (messages/MessageContext.tsx): opened from a
//! search hit, a reply whose original is not loaded, a message link, or
//! "Zurück zur vorherigen Stelle". The messages around it with the found
//! one framed, read on upwards and downwards page by page (GEL-314); from a
//! search, a bar with "Zurück zu den Treffern" and "Zurück zum Chat" above,
//! otherwise the list's pills over it.

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_client::{ApiError, Client, HistoryQuery, Message, MessageContext, MessagePage};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::pane::{self, ContextScroll, ListInput, Pill, Scrolled};
use super::place::Place;
use super::row::RowAction;
use crate::task::{Pending, poll};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};

/// The bar's buttons and the state lines: the page's 16px text.
const TEXT: TextStyle = TextStyle::new(16.0, 400.0, 1.5);

/// The context answer holds at most this many rows before the target, and
/// the target with at most this many after it (backend messages/workflows.rs).
const CONTEXT_SIDE: usize = 30;

/// Whether history goes on past one end of the rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// It does; the next page is read once the reader comes near.
    More,
    /// It does, and its last page failed: read again when the reader
    /// scrolls towards it.
    Failed,
    /// The conversation's first message, or its newest, is here.
    End,
}

/// The rows of a context, oldest first and each once, and what lies past
/// either end.
#[derive(Debug, PartialEq)]
pub struct Excerpt {
    pub messages: Vec<Message>,
    pub older: Edge,
    pub newer: Edge,
}

impl Excerpt {
    /// The context answer: fewer rows than the server takes on a side
    /// means that side is complete.
    pub fn of(context: MessageContext) -> Self {
        let at = context
            .messages
            .iter()
            .position(|m| m.id == context.target_id);
        let (above, from_target) = match at {
            Some(i) => (i, context.messages.len() - i),
            None => (CONTEXT_SIDE, CONTEXT_SIDE + 1),
        };
        let edge = |more: bool| if more { Edge::More } else { Edge::End };
        Self {
            older: edge(above >= CONTEXT_SIDE),
            newer: edge(from_target > CONTEXT_SIDE),
            messages: context.messages,
        }
    }

    /// The cursor of the page above the rows (`before`, exclusive).
    pub fn older_cursor(&self) -> Option<String> {
        self.messages.first().map(Message::cursor)
    }

    /// The cursor of the page below the rows (`after`, exclusive).
    pub fn newer_cursor(&self) -> Option<String> {
        self.messages.last().map(Message::cursor)
    }

    /// An older page above the rows, or its failure.
    pub fn add_older(&mut self, page: Result<MessagePage, ApiError>) {
        match page {
            Ok(page) => {
                let rows = self.fresh(page.messages);
                self.older = if page.has_more && !rows.is_empty() {
                    Edge::More
                } else {
                    Edge::End
                };
                self.messages.splice(0..0, rows);
            }
            Err(_) => self.older = Edge::Failed,
        }
    }

    /// A newer page below the rows, or its failure.
    pub fn add_newer(&mut self, page: Result<MessagePage, ApiError>) {
        match page {
            Ok(page) => {
                let rows = self.fresh(page.messages);
                self.newer = if page.has_more && !rows.is_empty() {
                    Edge::More
                } else {
                    Edge::End
                };
                self.messages.extend(rows);
            }
            Err(_) => self.newer = Edge::Failed,
        }
    }

    /// The page's rows the excerpt does not hold yet.
    fn fresh(&self, page: Vec<Message>) -> Vec<Message> {
        let mut seen: std::collections::HashSet<Uuid> =
            self.messages.iter().map(|m| m.id).collect();
        page.into_iter().filter(|m| seen.insert(m.id)).collect()
    }
}

/// Whether the next page past an edge is read now: the reader is near it,
/// and after a failure, scrolls towards it.
fn reads_on(edge: Edge, near: bool, towards: bool) -> bool {
    near && match edge {
        Edge::More => true,
        Edge::Failed => towards,
        Edge::End => false,
    }
}

/// Where the list takes over from a context: the newest message is in it,
/// the reader scrolled, and the row on top is one the list holds.
fn joins(
    newer: Edge,
    scrolled: Option<Scrolled>,
    top: Option<(Uuid, f32)>,
    loaded: impl Fn(Uuid) -> bool,
) -> Option<(Uuid, f32)> {
    if newer != Edge::End || scrolled.is_none() {
        return None;
    }
    top.filter(|(id, _)| loaded(*id))
}

type Page = Pending<Result<MessagePage, ApiError>>;

pub struct ContextState {
    /// The message framed in the accent; `None` for a place in the list
    /// that the list no longer holds.
    pub target: Option<Uuid>,
    /// The message the context is read around.
    around: Uuid,
    /// The search query whose hit opened it; `None` for the pane's own.
    pub query: Option<String>,
    request: Option<Pending<Result<MessageContext, ApiError>>>,
    result: Option<Result<Excerpt, ApiError>>,
    older: Option<Page>,
    newer: Option<Page>,
    scroll: ContextScroll,
}

impl ContextState {
    pub fn new(target: Uuid, query: Option<String>) -> Self {
        Self {
            target: Some(target),
            around: target,
            query,
            request: None,
            result: None,
            older: None,
            newer: None,
            scroll: ContextScroll::default(),
        }
    }

    /// The context around `id`, opened with that row `offset` below its
    /// top: a place the reader goes back to.
    pub fn at(target: Option<Uuid>, id: Uuid, offset: f32) -> Self {
        Self {
            target,
            around: id,
            scroll: ContextScroll::at(id, offset),
            ..Self::new(id, None)
        }
    }

    /// Where the reader is in it, for the way back.
    pub fn place(&self) -> Place {
        let (id, offset) = self.scroll.top.unwrap_or((self.around, 0.0));
        match self.target {
            Some(target) => Place::Context { target, id, offset },
            None => Place::List { id, offset },
        }
    }

    fn load(&mut self, client: &Client, channel: Uuid) {
        let http = client.http().clone();
        let around = self.around;
        self.request = Some(Pending::spawn(client, async move {
            http.message_context(channel, around).await
        }));
    }

    /// Reads the page on the given side of the rows.
    fn read_on(&mut self, client: &Client, channel: Uuid, older: bool) {
        let Some(Ok(excerpt)) = &self.result else {
            return;
        };
        let cursor = if older {
            excerpt.older_cursor()
        } else {
            excerpt.newer_cursor()
        };
        let Some(cursor) = cursor else {
            return;
        };
        let query = if older {
            HistoryQuery::before(cursor, gelabber_client::store::PAGE_SIZE)
        } else {
            HistoryQuery::after(cursor, gelabber_client::store::PAGE_SIZE)
        };
        let http = client.http().clone();
        let page = Pending::spawn(client, async move { http.messages(channel, &query).await });
        if older {
            self.older = Some(page);
        } else {
            self.newer = Some(page);
        }
    }

    /// The answers that came in since the last frame.
    fn settle(&mut self) {
        if let Some(result) = poll(&mut self.request) {
            self.result = Some(result.map(Excerpt::of));
        }
        let older = poll(&mut self.older);
        let newer = poll(&mut self.newer);
        if let Some(Ok(excerpt)) = &mut self.result {
            if let Some(page) = older {
                excerpt.add_older(page);
            }
            if let Some(page) = newer {
                excerpt.add_newer(page);
            }
        }
    }
}

/// What the view asks for.
pub enum ContextAction {
    /// "Zurück zu den Treffern".
    Hits,
    /// "Zurück zum Chat".
    Chat,
    /// "Zu den neuesten Nachrichten".
    Latest,
    /// "Zurück zur vorherigen Stelle".
    Back,
    /// The list takes over with this row this far below its top.
    Join(Uuid, f32),
    Row(RowAction),
}

/// What the view shows for its request (`query.isPending`, `query.error`).
#[derive(Debug, PartialEq)]
pub enum Shown<'a> {
    Loading,
    /// The message is gone or hidden (`not_found`, `forbidden`).
    Missing,
    Failed,
    Messages(&'a Excerpt),
}

impl ContextState {
    pub fn shown(&self) -> Shown<'_> {
        match &self.result {
            None => Shown::Loading,
            Some(Err(e)) if e.is_gone() => Shown::Missing,
            Some(Err(_)) => Shown::Failed,
            Some(Ok(excerpt)) => Shown::Messages(excerpt),
        }
    }
}

/// A `rounded border px-3 py-2` button of the page's text colour.
fn bordered(ui: &mut Ui, at: egui::Pos2, label: &str, id: egui::Id, enabled: bool) -> (Rect, bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = Block::single(ui, label, TEXT, c.text);
    let rect = Rect::from_min_size(at, vec2(block.width() + 24.0 + 2.0, 42.0));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if response.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let alpha = if enabled { 1.0 } else { 0.5 };
    ui.painter().rect_stroke(
        rect,
        corner(4.0),
        Stroke::new(1.0, c.text.gamma_multiply(alpha)),
        StrokeKind::Inside,
    );
    block.paint_tinted(
        ui.painter(),
        pos2(rect.left() + 13.0, rect.top() + 9.0),
        (!enabled).then(|| c.text.gamma_multiply(alpha)),
    );
    (rect, response.clicked())
}

/// Draws the context into `rect` (the list's place); `back` shows
/// "Zurück zur vorherigen Stelle" over the pane's own.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    client: &Client,
    channel: Uuid,
    state: &mut ContextState,
    input: &ListInput,
    revealed: &std::collections::HashMap<Uuid, std::collections::HashSet<usize>>,
    back: bool,
) -> Vec<ContextAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    if state.result.is_none() && state.request.is_none() {
        state.load(client, channel);
    }
    state.settle();
    crate::gradient::paint_page(ui.painter(), rect);
    let mut actions = Vec::new();
    // From a search, the bar: p-3, the buttons 8 apart, a border in the
    // text colour under it. The pane's own has the pills instead.
    let mut body = rect;
    if state.query.is_some() {
        let x = rect.left() + 12.0;
        let (r, clicked) = bordered(
            ui,
            pos2(x, rect.top() + 12.0),
            texts::context_back_to_results(),
            egui::Id::unique(("gelabber-context-hits", channel)),
            true,
        );
        if clicked {
            actions.push(ContextAction::Hits);
        }
        let (_, clicked) = bordered(
            ui,
            pos2(r.right() + 8.0, rect.top() + 12.0),
            texts::pane_back_to_chat(),
            egui::Id::unique(("gelabber-context-chat", channel)),
            true,
        );
        if clicked {
            actions.push(ContextAction::Chat);
        }
        let bar_bottom = rect.top() + 12.0 + 42.0 + 12.0;
        ui.painter().rect_filled(
            Rect::from_min_size(pos2(rect.left(), bar_bottom), vec2(rect.width(), 1.0)),
            0.0,
            c.text,
        );
        body = Rect::from_min_max(pos2(rect.left(), bar_bottom + 1.0), rect.max);
    }
    let line = |ui: &Ui, text: &str| {
        let block = Block::wrapped(ui, text, TEXT, c.text, body.width() - 32.0);
        block.paint(ui.painter(), pos2(body.left() + 16.0, body.top() + 12.0));
        block.height()
    };
    let mut retry = false;
    match state.shown() {
        Shown::Loading => {
            line(ui, texts::context_loading());
        }
        Shown::Missing | Shown::Failed => {
            let text = if state.shown() == Shown::Missing {
                texts::context_missing()
            } else {
                texts::context_failed()
            };
            let h = line(ui, text);
            let (_, clicked) = bordered(
                ui,
                pos2(body.left() + 16.0, body.top() + 12.0 + h + 8.0),
                texts::list_reload(),
                egui::Id::unique(("gelabber-context-retry", channel)),
                state.request.is_none(),
            );
            retry = clicked;
        }
        Shown::Messages(_) => {}
    }
    // As `refetch`: the error stays up, its button off, until the answer.
    if retry {
        state.load(client, channel);
    }
    if let Some(Ok(excerpt)) = &state.result {
        let messages = excerpt.messages.clone();
        let (older, newer) = (excerpt.older, excerpt.newer);
        // A reply's context has the pills over its bottom (GEL-213).
        let room = if state.query.is_none() {
            pane::PILL_SPACE
        } else {
            0.0
        };
        let frame = pane::context_rows(
            ui,
            body,
            room,
            input,
            &messages,
            state.target,
            &mut state.scroll,
            revealed,
        );
        actions.extend(frame.actions.into_iter().map(ContextAction::Row));
        if state.older.is_none()
            && reads_on(
                older,
                frame.near_older,
                frame.scrolled == Some(Scrolled::Up),
            )
        {
            state.read_on(client, channel, true);
        }
        if state.newer.is_none()
            && reads_on(
                newer,
                frame.near_newer,
                frame.scrolled == Some(Scrolled::Down),
            )
        {
            state.read_on(client, channel, false);
        }
        let loaded = |id| {
            input
                .state
                .messages(input.channel)
                .is_some_and(|h| h.get(id).is_some())
        };
        if state.query.is_none()
            && let Some((id, offset)) = joins(newer, frame.scrolled, state.scroll.top, loaded)
        {
            actions.push(ContextAction::Join(id, offset));
        }
    }
    if state.query.is_none() {
        match pane::pills(ui, rect, Some(0), back) {
            Some(Pill::Latest) => actions.push(ContextAction::Latest),
            Some(Pill::Back) => actions.push(ContextAction::Back),
            None => {}
        }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(n: u128) -> Message {
        let at = chrono::DateTime::<chrono::Utc>::from_timestamp(1_760_000_000 + n as i64 * 60, 0)
            .expect("time");
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(n),
            "channel_id": Uuid::nil(),
            "author": {"id": Uuid::from_u128(1000), "name": "A", "avatar_url": null},
            "content": "x",
            "created_at": at,
            "edited_at": null,
            "revision": 0,
            "created_order": n,
        }))
        .expect("message")
    }

    /// The context answer around `target` holding rows `from..=to`.
    fn around(target: u128, from: u128, to: u128) -> Excerpt {
        let messages: Vec<Message> = (from..=to).map(message).collect();
        Excerpt::of(MessageContext {
            target_id: Uuid::from_u128(target),
            before: messages[0].cursor(),
            after: messages[messages.len() - 1].cursor(),
            messages,
        })
    }

    fn page(from: u128, to: u128, has_more: bool) -> Result<MessagePage, ApiError> {
        Ok(MessagePage {
            messages: (from..=to).map(message).collect(),
            has_more,
        })
    }

    fn ids(excerpt: &Excerpt) -> Vec<u128> {
        excerpt.messages.iter().map(|m| m.id.as_u128()).collect()
    }

    #[test]
    fn a_full_side_of_the_answer_reads_on_and_a_short_one_ends() {
        // 30 before and 30 after the target: both sides go on.
        let full = around(40, 10, 70);
        assert_eq!((full.older, full.newer), (Edge::More, Edge::More));
        // 29 before: the first message is there; 29 after: the newest is.
        let short = around(40, 11, 69);
        assert_eq!((short.older, short.newer), (Edge::End, Edge::End));
        assert_eq!(around(40, 10, 69).newer, Edge::End);
        assert_eq!(around(40, 11, 70).older, Edge::End);
    }

    #[test]
    fn pages_come_in_above_and_below_each_row_once() {
        let mut excerpt = around(40, 10, 70);
        assert_eq!(
            excerpt.older_cursor(),
            Some(message(10).cursor()),
            "the page above starts before the oldest row"
        );
        assert_eq!(excerpt.newer_cursor(), Some(message(70).cursor()));
        excerpt.add_older(page(1, 10, true));
        excerpt.add_newer(page(70, 119, true));
        assert_eq!(ids(&excerpt), (1..=119).collect::<Vec<_>>());
        assert_eq!((excerpt.older, excerpt.newer), (Edge::More, Edge::More));
        assert_eq!(excerpt.older_cursor(), Some(message(1).cursor()));
        assert_eq!(excerpt.newer_cursor(), Some(message(119).cursor()));
        // The server has no more: the ends are reached.
        excerpt.add_older(page(1, 0, false));
        excerpt.add_newer(page(120, 120, false));
        assert_eq!(ids(&excerpt), (1..=120).collect::<Vec<_>>());
        assert_eq!((excerpt.older, excerpt.newer), (Edge::End, Edge::End));
    }

    #[test]
    fn a_failed_page_is_read_again_when_the_reader_scrolls_towards_it() {
        let mut excerpt = around(40, 10, 70);
        excerpt.add_newer(Err(ApiError::network(
            gelabber_client::NetworkFault::Unreachable,
            "down",
        )));
        assert_eq!(excerpt.newer, Edge::Failed);
        assert_eq!(ids(&excerpt), (10..=70).collect::<Vec<_>>());
        assert!(!reads_on(excerpt.newer, true, false));
        assert!(reads_on(excerpt.newer, true, true));
        assert!(reads_on(Edge::More, true, false));
        assert!(!reads_on(Edge::More, false, true));
        assert!(!reads_on(Edge::End, true, true));
    }

    #[test]
    fn the_list_takes_over_at_the_newest_after_the_reader_scrolls() {
        let (listed, older) = (Uuid::from_u128(80), Uuid::from_u128(20));
        let loaded = |id| id == listed;
        let top = Some((listed, -14.0));
        let down = Some(Scrolled::Down);
        assert_eq!(joins(Edge::End, down, top, loaded), top);
        // Not while newer messages may follow, nor without the reader.
        assert_eq!(joins(Edge::More, down, top, loaded), None);
        assert_eq!(joins(Edge::Failed, down, top, loaded), None);
        assert_eq!(joins(Edge::End, None, top, loaded), None);
        // Nor on a row the list does not hold.
        assert_eq!(joins(Edge::End, down, Some((older, 0.0)), loaded), None);
    }

    #[test]
    fn the_way_back_from_a_context_keeps_what_it_framed() {
        let (target, row) = (Uuid::from_u128(40), Uuid::from_u128(35));
        let mut view = ContextState::new(target, None);
        // Not placed yet: the found message itself.
        assert_eq!(
            view.place(),
            Place::Context {
                target,
                id: target,
                offset: 0.0
            }
        );
        view.scroll.top = Some((row, -20.0));
        assert_eq!(
            view.place(),
            Place::Context {
                target,
                id: row,
                offset: -20.0
            }
        );
        // A place in the list the list no longer held stays one.
        let list = ContextState::at(None, row, 12.0);
        assert_eq!(
            list.place(),
            Place::List {
                id: row,
                offset: 12.0
            }
        );
    }
}
