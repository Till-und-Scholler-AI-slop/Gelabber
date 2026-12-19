//! What a conversation shares (GEL-148): its media, files and links, page
//! by page while its details are open.

use uuid::Uuid;

use crate::Client;
use crate::http::ApiError;
use crate::models::{EventFrame, SharedKind};
use crate::store::SharedRead;

impl Client {
    /// Reads pages of a list into `State::shared`, which has it from then
    /// on and keeps it current until [`Self::close_shared`].
    pub fn read_shared(&self, channel: Uuid, kind: SharedKind, read: SharedRead) {
        let epoch = self.epoch();
        let Some(ask) = self.write(|s| s.begin_shared(channel, kind, read)) else {
            return;
        };
        let http = self.http().clone();
        let this = self.clone();
        self.spawn(async move {
            let mut before = ask.before;
            let read = async {
                let mut pages = Vec::new();
                for _ in 0..ask.pages {
                    let page = http.shared(channel, kind, before).await?;
                    before = page.before.clone();
                    pages.push(page);
                    if before.is_none() {
                        break;
                    }
                }
                Ok::<_, ApiError>(pages)
            };
            let pages = read.await.ok();
            this.write_in(epoch, |s| s.answer_shared(channel, kind, ask.round, pages));
        });
    }

    /// The details were closed.
    pub fn close_shared(&self) {
        self.write(|s| s.shared.clear());
    }

    /// Reads the open lists `event` may have changed again.
    pub(super) fn shared_event(&self, event: &EventFrame) {
        let (Some(channel), Some(id)) = (event.c, event.i) else {
            return;
        };
        if self.with_state(|s| s.shared_shown(channel).next().is_none()) {
            return;
        }
        let message = event.message();
        for kind in self.with_state(|s| s.shared_touched(channel, id, message.as_ref())) {
            self.read_shared(channel, kind, SharedRead::Shown);
        }
    }

    /// Reads all open lists of `channel` again.
    pub(super) fn refresh_shared(&self, channel: Uuid) {
        let kinds: Vec<SharedKind> =
            self.with_state(|s| s.shared_shown(channel).map(|(kind, _)| kind).collect());
        for kind in kinds {
            self.read_shared(channel, kind, SharedRead::Shown);
        }
    }
}
