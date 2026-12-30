use super::{PendingMessage, TOMBSTONES};
use crate::http::ApiError;
use crate::models::{Message, MessagePage, Reply, Timestamp};
use gelabber_i18n::shell;
use uuid::Uuid;

/// One conversation's loaded history.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelMessages {
    /// Oldest → newest, by `(created_at, id)`.
    pub messages: Vec<Message>,
    /// Older messages exist on the server.
    pub has_more: bool,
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
    /// How often events were missed, for a page asked for before that.
    pub(crate) gaps: u64,
    /// The last read mark was not saved ("Lesestatus nicht gespeichert.").
    pub read_failed: bool,
    /// The newest deleted ids, oldest first; never shown again.
    pub(super) deleted: std::collections::VecDeque<Uuid>,
    /// Deleted here, out of sight until the server knows of it.
    pub(super) withheld: Vec<Withheld>,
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
        self.upsert(message);
        true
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

    /// Inserts or updates by id; a stale copy never replaces a newer one.
    /// Clears the pending row its nonce names.
    pub fn upsert(&mut self, message: Message) {
        if let Some(nonce) = message.nonce {
            self.pending.retain(|p| p.nonce != nonce);
        }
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
        let key = message.order_key();
        let at = self.messages.partition_point(|m| m.order_key() < key);
        self.messages.insert(at, message);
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
        for message in &mut self.messages {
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
        for message in &mut self.messages {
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
    pub fn replace(&mut self, mut page: MessagePage) {
        let first_load = !self.loaded;
        for message in &page.messages {
            if let Some(held) = self
                .withheld
                .iter_mut()
                .find(|w| w.message.id == message.id)
            {
                held.message.update(message.clone());
            }
        }
        page.messages.retain(|m| {
            !self.deleted.contains(&m.id) && !self.withheld.iter().any(|w| w.message.id == m.id)
        });
        let newest = page.messages.last().map(Message::order_key);
        // With more history on the server, a row older than the page (an
        // edit of an old message) would hide everything between.
        let oldest = page
            .messages
            .first()
            .filter(|_| page.has_more)
            .map(Message::order_key);
        let held = std::mem::replace(&mut self.messages, page.messages);
        for message in held {
            let keep = if first_load {
                oldest.is_none_or(|o| message.order_key() >= o)
            } else {
                newest.is_some_and(|n| message.order_key() > n)
            };
            if keep {
                self.upsert(message);
            }
        }
        self.has_more = page.has_more;
        self.loaded = true;
        self.loading = false;
        self.stale = false;
        self.error = None;
    }

    /// An older page goes in front; duplicates are skipped.
    pub fn prepend(&mut self, page: MessagePage) {
        self.loading_older = false;
        // Nothing in it could be read: the cursor would not move and the
        // pane would ask for the same page again. The error row stops it.
        if page.messages.is_empty() && page.has_more {
            self.error = Some(ApiError::Decode(shell::error_unreadable_page().into()));
            return;
        }
        self.has_more = page.has_more;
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
        if self.joined.is_none() {
            // No row: earlier than any message.
            self.joined = Some(self.newest().unwrap_or_default());
        }
    }

    fn newest(&self) -> Option<(Timestamp, Uuid)> {
        self.messages.last().map(Message::order_key)
    }

    /// The newest page, asked for when [`Self::gaps`] was `gaps`: rows in
    /// its range that it lacks were deleted meanwhile. When it does not
    /// reach the rows held before events were missed, it replaces them:
    /// nobody would see the hole between.
    pub fn merge_latest(&mut self, page: MessagePage, gaps: u64) {
        let joined = self.joined.or_else(|| self.newest());
        let first = page.messages.first().map(Message::order_key);
        let overlaps = self.loaded && first.is_some() && first <= joined;
        // Events missed since the page was asked for may be missing in it.
        self.joined = (self.gaps != gaps).then(|| {
            let newest = page.messages.last().map(Message::order_key);
            newest.unwrap_or_default()
        });
        if !overlaps {
            self.replace(page);
            return;
        }
        let start = page.messages[0].order_key();
        let end = page.messages[page.messages.len() - 1].order_key();
        // Rows past the page's end came live after it was read.
        self.messages.retain(|m| {
            let key = m.order_key();
            key < start || key > end || page.messages.iter().any(|p| p.id == m.id)
        });
        for message in page.messages {
            self.upsert(message);
        }
        self.stale = false;
        self.error = None;
    }

    pub fn oldest_cursor(&self) -> Option<String> {
        self.messages.first().map(Message::cursor)
    }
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
