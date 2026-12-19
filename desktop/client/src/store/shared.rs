//! What a conversation shares (GEL-148): the pages of one of its lists read
//! so far, newest first.

use std::sync::Arc;

use uuid::Uuid;

use super::State;
use crate::models::{Message, Shared, SharedKind, SharedPage};

/// Which pages a read of a list asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedRead {
    /// Those shown, or the first: they replace what was read before.
    Shown,
    /// The page after the last entry.
    Next,
}

#[derive(Debug, Default)]
pub struct SharedList {
    /// Newest first; a message's entries follow each other.
    pub entries: Arc<Vec<Shared>>,
    /// The read on its way.
    pub loading: Option<SharedRead>,
    /// The last read failed: which one to try again.
    pub failed: Option<SharedRead>,
    /// Pages read; none before the first answer.
    pages: usize,
    /// Where the next page starts, while there is one.
    before: Option<String>,
    /// The number of the last read: an earlier one's answer is dropped.
    round: u64,
}

/// What a read asks the server for: its number, the pages and where they
/// start.
pub(crate) struct SharedAsk {
    pub round: u64,
    pub pages: usize,
    pub before: Option<String>,
}

impl SharedList {
    /// A first page has answered.
    pub fn loaded(&self) -> bool {
        self.pages > 0
    }

    /// A page without an entry can have one after it.
    pub fn has_more(&self) -> bool {
        self.before.is_some()
    }

    fn holds(&self, message: Uuid) -> bool {
        self.entries.iter().any(|entry| entry.message() == message)
    }
}

/// Whether a list of `kind` may show something of `message`.
fn shares(message: &Message, kind: SharedKind) -> bool {
    match kind {
        SharedKind::Media | SharedKind::Files => !message.attachments.is_empty(),
        SharedKind::Links => {
            let content = message.content.to_ascii_lowercase();
            content.contains("http://") || content.contains("https://")
        }
    }
}

impl State {
    /// Starts `read`. The next page waits for the read on its way.
    pub(crate) fn begin_shared(
        &mut self,
        channel: Uuid,
        kind: SharedKind,
        read: SharedRead,
    ) -> Option<SharedAsk> {
        let list = match read {
            SharedRead::Shown => self.shared.entry((channel, kind)).or_default(),
            SharedRead::Next => self
                .shared
                .get_mut(&(channel, kind))
                .filter(|list| list.loading.is_none() && list.has_more())?,
        };
        // Counted for all lists: one closed and opened again starts anew.
        self.shared_reads += 1;
        list.round = self.shared_reads;
        list.loading = Some(read);
        list.failed = None;
        let (pages, before) = match read {
            SharedRead::Shown => (list.pages.max(1), None),
            SharedRead::Next => (1, list.before.clone()),
        };
        Some(SharedAsk {
            round: list.round,
            pages,
            before,
        })
    }

    /// The pages read `round` brought; `None` when it failed.
    pub(crate) fn answer_shared(
        &mut self,
        channel: Uuid,
        kind: SharedKind,
        round: u64,
        pages: Option<Vec<SharedPage>>,
    ) {
        let Some(list) = self
            .shared
            .get_mut(&(channel, kind))
            .filter(|list| list.round == round)
        else {
            return;
        };
        let read = list.loading.take();
        let Some(pages) = pages else {
            list.failed = read;
            return;
        };
        if read == Some(SharedRead::Shown) {
            list.pages = 0;
            list.entries = Arc::default();
        }
        for page in pages {
            list.pages += 1;
            list.before = page.before;
            Arc::make_mut(&mut list.entries).extend(page.entries);
        }
    }

    /// The lists of the conversation on screen that a change of the message
    /// `id` may have changed; `message` is what it says now.
    pub(crate) fn shared_touched(
        &self,
        channel: Uuid,
        id: Uuid,
        message: Option<&Message>,
    ) -> Vec<SharedKind> {
        self.shared_shown(channel)
            .filter(|(kind, list)| list.holds(id) || message.is_some_and(|m| shares(m, *kind)))
            .map(|(kind, _)| kind)
            .collect()
    }

    /// The open lists of `channel` while it is on screen.
    pub(crate) fn shared_shown(
        &self,
        channel: Uuid,
    ) -> impl Iterator<Item = (SharedKind, &SharedList)> {
        let shown = self.view.channel == Some(channel);
        self.shared
            .iter()
            .filter(move |((of, _), _)| shown && *of == channel)
            .map(|((_, kind), list)| (*kind, list))
    }
}
