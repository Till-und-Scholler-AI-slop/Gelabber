//! The inbox's mentions (GEL-221): the pages of `GET /me/mentions` read
//! so far, newest first.

use crate::models::{InboxMention, MentionPage};

/// Which page a read of `/me/mentions` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionRead {
    /// The newest page, which replaces what was read before.
    First,
    /// The page after the last entry.
    Older,
}

#[derive(Debug, Default)]
pub struct Mentions {
    /// Newest first.
    pub entries: Vec<InboxMention>,
    pub has_more: bool,
    /// A first page has answered.
    pub loaded: bool,
    /// The read on its way.
    pub loading: Option<MentionRead>,
    /// The last read failed: which one to try again.
    pub failed: Option<MentionRead>,
    /// Bumped by each first-page read: an answer to a read started before
    /// is older than it and dropped.
    round: u64,
}

impl Mentions {
    /// The `before` of the next page, while the server has more.
    pub fn next_before(&self) -> Option<i64> {
        self.entries
            .last()
            .filter(|_| self.has_more)
            .map(|m| m.message.created_order)
    }

    /// Starts `read`: its round and `before`. An older page waits for the
    /// read on its way and needs a next page.
    pub(crate) fn begin(&mut self, read: MentionRead) -> Option<(u64, Option<i64>)> {
        let before = match read {
            MentionRead::First => {
                self.round += 1;
                None
            }
            MentionRead::Older => {
                if self.loading.is_some() {
                    return None;
                }
                Some(self.next_before()?)
            }
        };
        self.loading = Some(read);
        self.failed = None;
        Some((self.round, before))
    }

    /// The answer to `read` of `round`; `None` when it failed.
    pub(crate) fn answer(&mut self, round: u64, read: MentionRead, page: Option<MentionPage>) {
        if round != self.round {
            return;
        }
        self.loading = None;
        let Some(page) = page else {
            self.failed = Some(read);
            return;
        };
        match read {
            MentionRead::First => {
                self.entries = page.mentions;
                self.loaded = true;
            }
            MentionRead::Older => self.entries.extend(page.mentions),
        }
        self.has_more = page.has_more;
    }
}
