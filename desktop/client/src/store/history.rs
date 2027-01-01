use super::{PendingMessage, TOMBSTONES};
use crate::http::ApiError;
use crate::models::{Message, MessagePage, Reply, Timestamp, cursor};
use gelabber_i18n::shell;
use uuid::Uuid;

/// How many edits are kept for pages on their way.
const EDITS: usize = 64;

/// One conversation's loaded history.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelMessages {
    /// Oldest → newest, by `(created_at, id)`.
    pub messages: Vec<Message>,
    /// Older messages exist on the server.
    pub has_more: bool,
    /// Where the oldest page began: older ones come before it, also once
    /// its messages were deleted.
    pub(super) start: Option<(Timestamp, Uuid)>,
    /// A page was asked for: what comes live from then on is kept, also when
    /// that fails, for another one may be on its way.
    pub(crate) asked: bool,
    pub loaded: bool,
    pub loading: bool,
    pub loading_older: bool,
    pub error: Option<ApiError>,
    pub pending: Vec<PendingMessage>,
    /// Missed events (gap): fetch again when opened.
    pub stale: bool,
    /// The newest row that joins the older ones, once events were missed:
    /// rows after it came live, with messages missing in between.
    pub(super) joined: Option<(Timestamp, Uuid)>,
    /// Rows up to it were here when events were missed, and no page read
    /// since says what became of them.
    pub(super) unsure: Option<(Timestamp, Uuid)>,
    /// The newest message held when events were last missed: one up to it
    /// that a page read since then lacks was deleted.
    pub(super) heard: Option<(Timestamp, Uuid)>,
    /// The newest row before those the server answered me with, until their
    /// own events come: what was missed in between is not known yet.
    pub(super) answered: Option<(Timestamp, Uuid)>,
    /// How often events were missed, for a page asked for before that.
    pub(crate) gaps: u64,
    /// The last read mark was not saved ("Lesestatus nicht gespeichert.").
    pub read_failed: bool,
    /// Set while the rows end before the newest message.
    pub apart: Option<Apart>,
    /// The newest deleted ids, oldest first; never shown again.
    pub(super) deleted: std::collections::VecDeque<Uuid>,
    /// Messages as their last edits made them, the newest edit last: a page
    /// on its way may have been read before.
    pub(super) edited: std::collections::VecDeque<Message>,
    /// Deleted here, out of sight until the server knows of it.
    pub(super) withheld: Vec<Withheld>,
}

/// What follows rows that end before the newest message: a conversation
/// with many unread messages opens at the first of them (GEL-1048).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Apart {
    /// The server's order of the newest message when the rows were asked
    /// for. Up to it, paging brings the messages.
    pub newest: i64,
    /// Where the last page ended: the next one follows it, also once its
    /// messages were deleted.
    pub end: (Timestamp, Uuid),
    /// What came live after it, oldest first.
    pub ahead: Vec<Message>,
    pub loading: bool,
    /// The last page towards the newest message, or that one itself, was
    /// not loaded.
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Withheld {
    message: Message,
    /// Its delete has not left yet: "Rückgängig" still helps.
    undoable: bool,
}

impl ChannelMessages {
    pub fn get(&self, id: Uuid) -> Option<&Message> {
        self.messages.iter().find(|m| m.id == id)
    }

    /// The rows that end with the newest message: none of those held while
    /// they are [`Self::apart`].
    pub fn latest(&self) -> &[Message] {
        self.apart
            .as_ref()
            .map_or(&self.messages, |apart| &apart.ahead)
    }

    /// Whether `id` was deleted here while the app ran.
    pub fn was_deleted(&self, id: Uuid) -> bool {
        self.deleted.contains(&id)
    }

    /// Takes a message out of sight until [`Self::give_back`] or
    /// [`Self::remove`]. Whether it was here.
    pub(super) fn withhold(&mut self, id: Uuid) -> bool {
        let Some(at) = self.messages.iter().position(|m| m.id == id) else {
            return false;
        };
        self.withheld.push(Withheld {
            message: self.messages.remove(at),
            undoable: true,
        });
        true
    }

    pub(super) fn give_back(&mut self, id: Uuid) -> bool {
        let Some(at) = self.withheld.iter().position(|w| w.message.id == id) else {
            return false;
        };
        let message = self.withheld.remove(at).message;
        // The list went elsewhere meanwhile: paging brings it.
        if !self.is_below(&message) {
            self.upsert(message);
        }
        true
    }

    /// Whether `message` is older than the rows while more messages lie
    /// between: as a row it would hide them.
    pub(super) fn is_below(&self, message: &Message) -> bool {
        self.loaded
            && self.has_more
            && self.get(message.id).is_none()
            && self
                .start()
                .is_some_and(|start| message.order_key() < start)
    }

    /// The withheld messages whose delete has not left yet.
    pub(super) fn undoable(&self) -> impl Iterator<Item = Uuid> + '_ {
        let undoable = self.withheld.iter().filter(|w| w.undoable);
        undoable.map(|w| w.message.id)
    }

    /// The delete of `id` leaves now, unless it was taken back.
    pub(super) fn send_delete(&mut self, id: Uuid) -> bool {
        let held = self.withheld.iter_mut().find(|w| w.message.id == id);
        held.is_some_and(|w| std::mem::take(&mut w.undoable))
    }

    /// Clears the pending row that `message` is.
    pub(super) fn confirm(&mut self, message: &Message) {
        if let Some(nonce) = message.nonce {
            self.pending.retain(|p| p.nonce != nonce);
        }
    }

    /// Inserts or updates by id; a stale copy never replaces a newer one.
    /// Clears the pending row its nonce names.
    pub fn upsert(&mut self, message: Message) {
        self.confirm(&message);
        if self.deleted.contains(&message.id) {
            return;
        }
        if let Some(held) = self
            .withheld
            .iter_mut()
            .find(|w| w.message.id == message.id)
        {
            held.message.update(message);
            return;
        }
        if let Some(existing) = self.messages.iter_mut().find(|m| m.id == message.id) {
            existing.update(message);
            let updated = existing.clone();
            self.refresh_replies(&updated);
            return;
        }
        if let Some(apart) = &mut self.apart
            && message.order_key() > apart.end
        {
            if let Some(held) = apart.ahead.iter_mut().find(|m| m.id == message.id) {
                held.update(message);
                let updated = held.clone();
                self.refresh_replies(&updated);
            } else if message.created_order > apart.newest {
                insert(&mut apart.ahead, message);
            }
            return;
        }
        insert(&mut self.messages, message);
    }

    /// An edit came live: a page read before it does not undo it.
    pub(super) fn note_edit(&mut self, message: &Message) {
        self.edited.retain(|m| m.id != message.id);
        self.edited.push_back(message.clone());
        if self.edited.len() > EDITS {
            self.edited.pop_front();
        }
    }

    /// Every message held, also what is not among the rows yet.
    pub(super) fn held_mut(&mut self) -> impl Iterator<Item = &mut Message> {
        let ahead = self.apart.iter_mut().flat_map(|apart| &mut apart.ahead);
        self.messages.iter_mut().chain(ahead)
    }

    pub fn remove(&mut self, id: Uuid) -> bool {
        if !self.deleted.contains(&id) {
            self.deleted.push_back(id);
            if self.deleted.len() > TOMBSTONES {
                self.deleted.pop_front();
            }
        }
        self.withheld.retain(|w| w.message.id != id);
        let before = self.messages.len();
        self.messages.retain(|m| m.id != id);
        if let Some(apart) = &mut self.apart {
            apart.ahead.retain(|m| m.id != id);
        }
        for message in self.held_mut() {
            if let Some(reply) = &mut message.reply
                && reply.id == id
            {
                *reply = Reply {
                    id,
                    deleted: true,
                    author: None,
                    excerpt: None,
                    has_attachment: false,
                    voice_ms: None,
                    has_gif: false,
                    has_poll: false,
                    joined: false,
                };
            }
        }
        before != self.messages.len()
    }

    /// Rows that quote an edited message show its new text.
    fn refresh_replies(&mut self, original: &Message) {
        for message in self.held_mut() {
            if let Some(reply) = &mut message.reply
                && reply.id == original.id
                && !reply.deleted
            {
                reply.excerpt = Some(if original.is_plain() {
                    plain_excerpt(&original.content)
                } else {
                    excerpt(&original.content)
                });
                reply.has_attachment = !original.attachments.is_empty();
                reply.has_gif = original.gif.is_some();
                reply.has_poll = original.poll.is_some();
            }
        }
    }

    /// The first page (or a refetch after a gap) replaces what was loaded.
    /// Rows newer than the page came live while it was requested and stay;
    /// before the first load, every row held came that way.
    pub fn replace(&mut self, page: MessagePage) {
        self.replace_after(page, None);
    }

    /// [`Self::replace`]; what is held up to `before` came before the page
    /// was read, so rows it lacks were deleted.
    fn replace_after(&mut self, mut page: MessagePage, before: Option<(Timestamp, Uuid)>) {
        self.start = page.messages.first().map(Message::order_key);
        let newest = page.messages.last().map(Message::order_key);
        self.bring_up(&mut page.messages);
        let held = std::mem::replace(&mut self.messages, page.messages);
        for message in held {
            let live = Some(message.order_key()) > newest.max(before);
            if live || self.get(message.id).is_some() {
                self.upsert(message);
            }
        }
        self.has_more = page.has_more;
        self.loaded = true;
        self.loading = false;
        self.stale = false;
        self.error = None;
    }

    /// Brings a page up to what came live: without what was deleted, and
    /// with the newest edits.
    fn bring_up(&mut self, page: &mut Vec<Message>) {
        for message in page.iter_mut() {
            if let Some(edited) = self.edited.iter().find(|m| m.id == message.id) {
                message.update(edited.clone());
            }
        }
        page.retain(|m| {
            if let Some(held) = self.withheld.iter_mut().find(|w| w.message.id == m.id) {
                held.message.update(m.clone());
                return false;
            }
            !self.deleted.contains(&m.id)
        });
    }

    /// Rows from the middle of the conversation take the place of those
    /// held; `newest` as [`Apart::newest`] says.
    pub(crate) fn set_apart(&mut self, mut page: MessagePage, newest: i64) {
        let end = page.messages.last().map(Message::order_key);
        self.start = page.messages.first().map(Message::order_key);
        self.bring_up(&mut page.messages);
        let held = std::mem::replace(&mut self.messages, page.messages);
        let held = self.apart.take().map_or(held, |apart| apart.ahead);
        self.apart = Some(Apart {
            newest,
            end: end.unwrap_or_default(),
            ahead: held
                .into_iter()
                .filter(|m| m.created_order > newest)
                .collect(),
            ..Apart::default()
        });
        self.unsure = None;
        self.has_more = page.has_more;
        self.loaded = true;
        self.loading_older = false;
        self.stale = false;
        self.error = None;
    }

    /// Whether a page after `from` joins the rows [`Self::apart`].
    pub(crate) fn reaches(&self, from: (Timestamp, Uuid)) -> bool {
        let start = self.start().is_some_and(|start| start.0 <= from.0);
        start && self.apart.as_ref().is_some_and(|a| from <= a.end)
    }

    /// The page after `from`, read since events were last missed: rows in
    /// its range that it lacks were deleted meanwhile. The last one joins
    /// the rows with what came live.
    pub(crate) fn take_newer(&mut self, mut page: MessagePage, from: (Timestamp, Uuid)) {
        let Some(apart) = &mut self.apart else {
            return;
        };
        apart.loading = false;
        // As in `prepend`: nothing in it could be read.
        apart.failed = page.messages.is_empty() && page.has_more;
        if apart.failed {
            return;
        }
        let end = page.messages.last().map(Message::order_key);
        self.bring_up(&mut page.messages);
        if let Some(apart) = &mut self.apart {
            apart.end = apart.end.max(end.unwrap_or(from));
        }
        self.messages.retain(|m| {
            let key = m.order_key();
            key <= from
                || page.has_more && Some(key) > end
                || page.messages.iter().any(|p| p.id == m.id)
        });
        let ahead = (!page.has_more).then(|| self.apart.take().unwrap_or_default().ahead);
        let live = ahead.into_iter().flatten();
        let live = live.filter(|m| Some(m.order_key()) > end.max(self.heard));
        let live: Vec<Message> = live.collect();
        if !page.has_more {
            self.joined = None;
        }
        for message in page.messages.into_iter().chain(live) {
            // Past the rows, not among what waits.
            let apart = self.apart.take();
            self.upsert(message);
            self.apart = apart;
        }
    }

    /// Lets go of rows that are [`Self::apart`]: the conversation loads as
    /// if for the first time. What came live stays: a page on its way may
    /// have been read before it.
    pub(crate) fn forget_apart(&mut self) {
        if let Some(apart) = self.apart.take() {
            self.messages = apart.ahead;
            self.has_more = false;
            self.loaded = false;
            self.loading_older = false;
            self.stale = false;
            self.error = None;
        }
    }

    /// An older page goes in front; duplicates are skipped.
    pub fn prepend(&mut self, mut page: MessagePage) {
        self.loading_older = false;
        // Nothing in it could be read: the cursor would not move and the
        // pane would ask for the same page again. The error row stops it.
        if page.messages.is_empty() && page.has_more {
            self.error = Some(ApiError::Decode(shell::error_unreadable_page().into()));
            return;
        }
        self.has_more = page.has_more;
        if let Some(first) = page.messages.first() {
            self.start = Some(first.order_key());
        }
        self.bring_up(&mut page.messages);
        for message in page.messages {
            if self.get(message.id).is_none() {
                self.upsert(message);
            }
        }
    }

    /// Events were missed: what comes live from now on does not join the
    /// rows held.
    pub(super) fn missed(&mut self) {
        self.gaps += 1;
        self.heard = self.newest();
        self.unsure = self.heard;
        if self.joined.is_none() {
            // No row: earlier than any message.
            self.joined = Some(self.answered.or(self.newest()).unwrap_or_default());
        }
        self.answered = None;
    }

    /// A message of mine comes with the answer, ahead of its event.
    pub(super) fn note_answer(&mut self, message: &Message) {
        let newest = self.newest();
        if Some(message.order_key()) > newest {
            self.answered.get_or_insert(newest.unwrap_or_default());
        }
    }

    /// An event brings `message`; all before it came too.
    pub(super) fn note_event(&mut self, message: &Message) {
        if Some(message.order_key()) >= self.newest() {
            self.answered = None;
        }
    }

    fn newest(&self) -> Option<(Timestamp, Uuid)> {
        let live = self.latest().last().map(Message::order_key);
        live.max(self.messages.last().map(Message::order_key))
    }

    /// The newest page, read since events were last missed: rows in its
    /// range that it lacks were deleted meanwhile. When it does not reach
    /// the rows held before events were missed, it replaces them: nobody
    /// would see the hole between.
    pub fn merge_latest(&mut self, mut page: MessagePage) {
        if let Some(apart) = self.apart.take() {
            // The rows go; what came live is newer than the page or in it.
            self.messages = apart.ahead;
            self.loaded = false;
        }
        let first = page.messages.first().map(Message::order_key);
        let last = page.messages.last().map(Message::order_key);
        let held = self.messages.first().map(Message::order_key);
        if self.loaded && self.joined.is_none() && last.is_some() && last.max(self.heard) < held {
            // A later answer came first: with this one, nobody would see
            // the hole between.
            return;
        }
        let joined = self.joined.take().or_else(|| self.newest());
        let overlaps = self.loaded && first.is_some() && first <= joined;
        if !overlaps {
            self.replace_after(page, self.heard);
            self.unsure = None;
            return;
        }
        let start = page.messages[0].order_key();
        self.bring_up(&mut page.messages);
        if self.start().is_none_or(|held| start <= held) {
            self.start = Some(start);
            self.has_more = page.has_more;
        }
        // Rows before the page are older ones, if there are any. Rows past
        // its end came live after it was read, except those from before the
        // missed events.
        self.messages.retain(|m| {
            let key = m.order_key();
            page.has_more && key < start
                || Some(key) > self.heard.max(last)
                || page.messages.iter().any(|p| p.id == m.id)
        });
        for message in page.messages {
            self.upsert(message);
        }
        self.unsure = self.unsure.map(|unsure| unsure.min(start));
        self.stale = false;
        self.error = None;
    }

    /// The rows were all read again since events were missed `gaps` times.
    pub(crate) fn rechecked(&mut self, gaps: u64) {
        if self.gaps == gaps {
            self.unsure = None;
        }
    }

    pub(crate) fn unsure(&self) -> Option<(Timestamp, Uuid)> {
        self.unsure
    }

    /// Where to read the rows up to [`Self::unsure`] again from.
    pub(crate) fn recheck(&self) -> Option<(Timestamp, Uuid)> {
        let first = self.messages.first()?.order_key();
        let start = self.start()?;
        (Some(first) < self.unsure).then_some((start.0, Uuid::nil()))
    }

    /// The page after `from`, for the rows up to `asked`: what those from
    /// before missed events are now. Where the next page follows, while one
    /// is needed.
    pub(crate) fn take_recheck(
        &mut self,
        mut page: MessagePage,
        from: (Timestamp, Uuid),
        asked: (Timestamp, Uuid),
    ) -> Option<(Timestamp, Uuid)> {
        let unsure = self.unsure?;
        if self.start().is_none_or(|start| from.0 < start.0) {
            // Other rows took their place.
            return self.recheck();
        }
        let end = page.messages.last().map(Message::order_key);
        let end = end.filter(|end| page.has_more && *end < asked);
        let upto = end.unwrap_or(asked);
        self.bring_up(&mut page.messages);
        self.messages.retain(|m| {
            let key = m.order_key();
            let covered = key > from && key <= upto;
            !covered || page.messages.iter().any(|p| p.id == m.id)
        });
        for message in page.messages {
            if message.order_key() <= upto {
                self.upsert(message);
            }
        }
        if upto >= unsure {
            self.unsure = None;
        }
        self.unsure.map(|_| upto)
    }

    /// Where the next older page ends; another one once that was loaded.
    pub fn start(&self) -> Option<(Timestamp, Uuid)> {
        let first = self.messages.first().map(Message::order_key);
        first.into_iter().chain(self.start).min()
    }

    pub fn oldest_cursor(&self) -> Option<String> {
        self.start().map(cursor)
    }
}

fn insert(rows: &mut Vec<Message>, message: Message) {
    let key = message.order_key();
    let at = rows.partition_point(|m| m.order_key() < key);
    rows.insert(at, message);
}

/// The server's reply excerpt (`messages/replies.rs`): one line, spoilers
/// masked, at most 100 characters plus `…`, no cut mention token.
pub fn excerpt(content: &str) -> String {
    cut(&fold(&mask_spoilers(content)))
}

/// [`excerpt`] of text without formatting (a poll's question, a line of
/// the server's): only the cut is the same.
pub fn plain_excerpt(content: &str) -> String {
    cut(&fold(content))
}

/// Each `||…||` as `▒▒▒`; a `||` in a code block is code.
fn mask_spoilers(content: &str) -> String {
    const FENCE: &str = "```";
    let mut out = String::with_capacity(content.len());
    let mut open = None;
    let mut rest = content;
    while let Some(next) = rest.chars().next() {
        let code = rest
            .strip_prefix(FENCE)
            .and_then(|inside| inside.find(FENCE))
            .map(|end| end + 2 * FENCE.len());
        let taken = if rest.starts_with("||") {
            if let Some(from) = open.take() {
                out.truncate(from);
                out.push_str("▒▒▒");
                rest = &rest[2..];
                continue;
            }
            open = Some(out.len());
            2
        } else {
            code.unwrap_or(next.len_utf8())
        };
        out.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    out
}

fn fold(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(line: &str) -> String {
    let mut chars = line.chars();
    let mut out: String = chars.by_ref().take(100).collect();
    if chars.next().is_some() {
        if let Some(start) = out.rfind("<@")
            && !out[start..].contains('>')
        {
            out.truncate(start);
        }
        out.push('…');
    }
    out
}
