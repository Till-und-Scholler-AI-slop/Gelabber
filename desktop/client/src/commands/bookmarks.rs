//! The messages the account saved for later (GEL-120): which ones, read
//! again on every `bm` frame, the list of them while it is open, and the
//! changes to one.

use uuid::Uuid;

use crate::Client;
use crate::models::{Bookmark, SavedRow, Timestamp};
use crate::store::{OpState, SavedView, State};

/// What [`Client::change_bookmark`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookmarkChange {
    Save,
    /// Sets or moves the reminder, and saves the message if it is not yet.
    Remind(Timestamp),
    /// Ends the reminder; the bookmark stays.
    Done,
    Remove,
}

impl BookmarkChange {
    /// The op key of this change to `message`.
    pub fn op(self, message: Uuid) -> String {
        let kind = match self {
            Self::Save => "bookmark",
            Self::Remind(_) => "reminder",
            Self::Done => "reminder_done",
            Self::Remove => "unbookmark",
        };
        format!("{kind}:{message}")
    }
}

/// One answer: the list carries every bookmark too.
enum Read {
    Marks(Vec<Bookmark>),
    List(Vec<SavedRow>),
}

impl Client {
    /// Reads which messages are saved, and the list as well while it is
    /// open. Op key `bookmarks`.
    pub fn load_bookmarks(&self) {
        if !self.http().can_bookmark() {
            return;
        }
        let (read, open) = self.write(|s| {
            s.bookmark_reads_sent += 1;
            (s.bookmark_reads_sent, s.saved != SavedView::Closed)
        });
        let http = self.http().clone();
        self.run(
            "bookmarks",
            async move {
                Ok(if open {
                    Read::List(http.saved_messages().await?.bookmarks)
                } else {
                    Read::Marks(http.bookmarks().await?.marks)
                })
            },
            move |s, answer| s.show_bookmarks(read, answer),
        );
    }

    pub fn open_saved(&self) {
        self.write(|s| s.saved = SavedView::Loading);
        self.load_bookmarks();
    }

    pub fn close_saved(&self) {
        self.write(|s| s.saved = SavedView::Closed);
    }

    /// Changes the bookmark of `message`, then reads them again. Op key
    /// [`BookmarkChange::op`].
    pub fn change_bookmark(&self, message: Uuid, change: BookmarkChange) {
        let key = change.op(message);
        // Already pending when this returns, for the dialog that waits.
        let (epoch, saved) = self.write(|s| {
            s.ops.insert(key.clone(), OpState::Pending);
            (s.epoch, s.bookmark(message).is_some())
        });
        let this = self.clone();
        self.spawn(async move {
            let http = this.http().clone();
            let work = async move {
                match change {
                    BookmarkChange::Save => http.save_bookmark(message, None).await.map(Some),
                    BookmarkChange::Remind(at) if saved => {
                        http.set_reminder(message, Some(at)).await.map(Some)
                    }
                    BookmarkChange::Remind(at) => {
                        http.save_bookmark(message, Some(at)).await.map(Some)
                    }
                    BookmarkChange::Done => http.set_reminder(message, None).await.map(Some),
                    BookmarkChange::Remove => http.remove_bookmark(message).await.map(|()| None),
                }
            };
            if let Some(now) = this.op_in(epoch, &key, work).await {
                this.write_in(epoch, |s| s.settle_bookmark(message, now));
            }
            // Also after a failure: what shows here may be what was wrong.
            this.load_bookmarks();
        });
    }
}

impl State {
    pub fn bookmark(&self, message: Uuid) -> Option<&Bookmark> {
        self.bookmarks.as_ref()?.get(&message)
    }

    /// How many reminders are due and not done.
    pub fn reminders_due(&self) -> usize {
        let marks = self.bookmarks.iter().flat_map(|marks| marks.values());
        marks.filter(|mark| mark.due).count()
    }

    /// The answer to read number `read`, unless a later one or a change
    /// here was written meanwhile.
    fn show_bookmarks(&mut self, read: u64, answer: Read) {
        if read <= self.bookmark_read_written {
            return;
        }
        self.bookmark_read_written = read;
        let marks = match answer {
            Read::Marks(marks) => marks,
            Read::List(rows) => {
                let marks = rows.iter().map(|row| row.bookmark).collect();
                if self.saved != SavedView::Closed {
                    self.saved = SavedView::Shown(rows);
                }
                marks
            }
        };
        self.bookmarks = Some(marks.into_iter().map(|m| (m.message_id, m)).collect());
    }

    /// What the server answered to a change, before they are read again:
    /// reads sent before do not know it.
    fn settle_bookmark(&mut self, message: Uuid, now: Option<Bookmark>) {
        self.bookmark_read_written = self.bookmark_reads_sent;
        if let Some(marks) = &mut self.bookmarks {
            match now {
                Some(mark) => marks.insert(message, mark),
                None => marks.remove(&message),
            };
        }
        if let SavedView::Shown(rows) = &mut self.saved {
            rows.retain_mut(|row| {
                if row.bookmark.message_id != message {
                    return true;
                }
                if let Some(mark) = now {
                    row.bookmark = mark;
                }
                now.is_some()
            });
        }
    }
}
