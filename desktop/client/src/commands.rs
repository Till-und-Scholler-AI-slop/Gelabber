//! What the interface asks the client to do. Every command returns at once
//! and runs on the client runtime through [`Client::spawn`], so `busy()`
//! covers it; results land in [`State`] and trigger a repaint. Named
//! commands report progress in `State::ops` under the key they document.

mod account;
mod activity;
mod bookmarks;
mod conversations;
mod deletes;
mod directory;
mod events;
mod forums;
mod gateway;
mod groups;
mod live_previews;
mod mentions;
mod messages;
mod operator;
mod pins;
mod reports;
mod scheduled;
mod servers;
mod session;
mod shared;
mod voice;
mod whiteboard;

pub use bookmarks::BookmarkChange;
pub(crate) use deletes::UNDO_TIME;
pub use events::SAVE_EVENT;
pub use messages::{ForwardTarget, InviteSend};
pub use scheduled::ScheduledChange;
use uuid::Uuid;
pub use voice::call_answer_op;
pub use whiteboard::clear_whiteboard_op;

use crate::http::ApiError;
use crate::models::*;
use crate::store::{Notice, OpState, Session, State};
use crate::{ChoiceChanges, Client, Inner};

/// Which notification setting to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingTarget {
    Server(Uuid),
    Category(Uuid),
    /// A text channel or a DM.
    Channel(Uuid),
}

/// A named operation that [`Client::begin`] made pending, for
/// [`Client::op`] to settle.
#[must_use = "the operation stays pending until `Client::op` settles it"]
pub(crate) struct PendingOp {
    pub(crate) key: String,
    /// The account it was asked for.
    pub(crate) epoch: u64,
}

impl Client {
    // ------------------------------------------------------------ helpers

    /// Runs `work` as the named operation: `State::ops[op]` is `Pending`
    /// when this returns, then `Done` or `Failed`; `apply` gets the result on
    /// success, in the same write as `Done`, so no frame sees one without
    /// the other. Writes on the calling thread: not while holding `state()`.
    pub fn run<T, F, A>(&self, op: impl Into<String>, work: F, apply: A)
    where
        T: Send + 'static,
        F: Future<Output = Result<T, ApiError>> + Send + 'static,
        A: FnOnce(&mut State, T) + Send + 'static,
    {
        self.run_then(op.into(), work, |s, value| {
            apply(s, value);
            None
        });
    }

    /// [`Self::run`] whose `apply` may return a notice, shown once the
    /// operation went through (a confirmation with "Rückgängig").
    pub(crate) fn run_then<T, F, A>(&self, op: String, work: F, apply: A)
    where
        T: Send + 'static,
        F: Future<Output = Result<T, ApiError>> + Send + 'static,
        A: FnOnce(&mut State, T) -> Option<Notice> + Send + 'static,
    {
        let PendingOp { key: op, epoch } = self.begin(op);
        let this = self.clone();
        self.spawn(async move {
            match work.await {
                Ok(value) => {
                    let done = this.write_in(epoch, |s| {
                        s.ops.insert(op, OpState::Done);
                        apply(s, value)
                    });
                    if let Some(Some(done)) = done {
                        this.notify(done);
                    }
                }
                Err(error) => {
                    if this.epoch() == epoch {
                        this.fail_op(&op, error);
                    }
                }
            }
        });
    }

    /// Makes the named operation pending. A command does so before it
    /// spawns its task: a frame drawn before the task runs would read the
    /// end of the last try as the answer to this one (GEL-452, GEL-650,
    /// GEL-730). Writes on the calling thread: not while holding `state()`.
    pub(crate) fn begin(&self, key: impl Into<String>) -> PendingOp {
        let key = key.into();
        let epoch = self.write(|s| {
            s.ops.insert(key.clone(), OpState::Pending);
            s.epoch
        });
        PendingOp { key, epoch }
    }

    /// Runs `work` as the operation `op`. `None` also when the account
    /// changed meanwhile: `work` does not start, or its answer is dropped.
    pub(crate) async fn op<T>(
        &self,
        op: &PendingOp,
        work: impl Future<Output = Result<T, ApiError>>,
    ) -> Option<T> {
        if self.epoch() != op.epoch {
            return None;
        }
        self.settle(op.epoch, &op.key, work).await
    }

    /// An operation that a running task starts itself, for the account of
    /// `epoch`: once it signed out, `work` does not start and nothing is
    /// recorded. For one that somebody waits for since a command returned,
    /// [`Self::begin`] and [`Self::op`].
    pub(crate) async fn op_in<T>(
        &self,
        epoch: u64,
        key: &str,
        work: impl Future<Output = Result<T, ApiError>>,
    ) -> Option<T> {
        self.write_in(epoch, |s| s.ops.insert(key.to_owned(), OpState::Pending))?;
        self.settle(epoch, key, work).await
    }

    async fn settle<T>(
        &self,
        epoch: u64,
        key: &str,
        work: impl Future<Output = Result<T, ApiError>>,
    ) -> Option<T> {
        match work.await {
            Ok(value) => self
                .write_in(epoch, |s| s.ops.insert(key.to_owned(), OpState::Done))
                .map(|_| value),
            Err(error) => {
                if self.epoch() == epoch {
                    self.fail_op(key, error);
                }
                None
            }
        }
    }

    /// Records the named operation as done, as its request does; for the
    /// pages' tests, which settle writes in an order of their choosing.
    pub fn finish_op(&self, key: &str) {
        self.write(|s| s.ops.insert(key.to_owned(), OpState::Done));
    }

    /// Records the named operation as failed, as its request does: the op
    /// state, and for an optimistic write the error toast's notice, unless
    /// its form shows the error at a field.
    pub fn fail_op(&self, key: &str, error: ApiError) {
        let at_field = crate::store::form_fields(key)
            .iter()
            .any(|field| error.field(field).is_some());
        if let Some(failed) = crate::store::failure_text(key).filter(|_| !at_field) {
            self.notify(Notice::Failed {
                failed,
                gone: crate::store::gone_text(key),
                error: error.clone(),
            });
        }
        self.write(|s| {
            *s.failures.entry(key.to_owned()).or_default() += 1;
            s.ops.insert(key.to_owned(), OpState::Failed(error))
        });
    }

    /// Forgets a finished operation (a form that was closed), at once: a
    /// new try may follow. Not while holding `state()`.
    pub fn clear_op(&self, op: impl Into<String>) {
        let op = op.into();
        self.write(|s| s.ops.remove(&op));
    }

    fn sync_topics(&self) {
        if let Some(gateway) = self.gateway() {
            let topics = self.with_state(State::desired_topics);
            gateway.set_topics(topics);
        }
    }

    fn send_frame(&self, frame: ClientFrame) {
        let tap = self.inner.frame_tap.read().clone();
        if let Some(tap) = tap {
            tap(&frame);
        }
        if let Some(gateway) = self.gateway() {
            gateway.send(frame);
        }
    }

    // ------------------------------------------------------------ session

    /// `GET /public-pages.json` for the sign-in pages' legal links into
    /// `State::public_pages`. Op key `public-pages`. Asked once, as the web
    /// does (`staleTime: Infinity`, no retry): a failure publishes nothing.
    /// Not tied to the account: an answer that comes after a sign-in or
    /// sign-out still counts.
    pub fn load_public_pages(&self) {
        let this = self.clone();
        self.write(|s| s.ops.insert("public-pages".into(), OpState::Pending));
        self.spawn(async move {
            let pages = this.http().public_pages().await;
            this.write(|s| {
                s.ops.insert("public-pages".into(), OpState::Done);
                s.public_pages = Some(pages);
            });
        });
    }
}

/// How the account reads the interface, saved with `PUT /me/locale`.
#[derive(Clone, Copy)]
pub(crate) enum AccountChoice {
    Locale,
    TimeFormat,
}

impl AccountChoice {
    fn op(self) -> &'static str {
        match self {
            Self::Locale => "locale",
            Self::TimeFormat => "time-format",
        }
    }

    fn changes(self, inner: &Inner) -> &ChoiceChanges {
        match self {
            Self::Locale => &inner.locale_changes,
            Self::TimeFormat => &inner.time_format_changes,
        }
    }

    pub(crate) fn body(self, value: String) -> LocaleBody {
        match self {
            Self::Locale => LocaleBody {
                locale: Some(value),
                ..LocaleBody::default()
            },
            Self::TimeFormat => LocaleBody {
                time_format: Some(value),
                ..LocaleBody::default()
            },
        }
    }

    pub(crate) fn of(self, saved: LocaleBody) -> Option<String> {
        match self {
            Self::Locale => saved.locale,
            Self::TimeFormat => saved.time_format,
        }
    }

    /// Keeps `value` on the signed-in user, as the server confirmed or
    /// announced it.
    pub(crate) fn record(self, state: &mut State, value: String) {
        if let Session::Authenticated(user) = &mut state.session {
            match self {
                Self::Locale => user.locale = value,
                Self::TimeFormat => user.time_format = value,
            }
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_bookmarks;
#[cfg(test)]
mod tests_deletes;
#[cfg(test)]
mod tests_display;
#[cfg(test)]
mod tests_events;
#[cfg(test)]
mod tests_forums;
#[cfg(test)]
mod tests_forwards;
#[cfg(test)]
mod tests_groups;
#[cfg(test)]
mod tests_history;
#[cfg(test)]
mod tests_list_moves;
#[cfg(test)]
mod tests_live_previews;
#[cfg(test)]
mod tests_pins;
#[cfg(test)]
mod tests_polls;
#[cfg(test)]
mod tests_rail;
#[cfg(test)]
mod tests_random_history;
#[cfg(test)]
mod tests_rejoin;
#[cfg(test)]
mod tests_shared;
#[cfg(test)]
mod tests_whiteboard;
