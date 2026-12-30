//! Deleting an own message with "Rückgängig" (GEL-913): it goes out of
//! sight at once, and the request leaves when the way back ends.

use std::time::Duration;

use uuid::Uuid;

use crate::Client;
use crate::store::{Notice, Undo};

/// How long a deleted message can be brought back.
pub(crate) const UNDO_TIME: Duration = Duration::from_secs(5);

/// What the app waits at most, as it ends, for deletes still to leave.
const LAST_CALL: Duration = Duration::from_secs(2);

impl Client {
    /// For tests: [`UNDO_TIME`] of the deletes from now on.
    pub fn set_undo_time(&self, time: Duration) {
        *self.inner.undo_time.lock() = time;
    }

    /// Takes the message out of sight and shows `text` with "Rückgängig"
    /// ([`Self::undo_delete`]). Afterwards it is deleted under the op key
    /// `delete:<id>`; a refusal brings it back and is a toast.
    pub fn delete_with_undo(&self, id: Uuid, text: String) {
        if !self.write(|s| s.withhold(id)) {
            return self.delete_message(id);
        }
        let undo = Undo::Deleted(id);
        self.notify(Notice::Undoable { text, undo });
        let (time, epoch, weak) = (*self.inner.undo_time.lock(), self.epoch(), self.weak());
        self.runtime().spawn(async move {
            tokio::time::sleep(time).await;
            if let Some(this) = Self::from_weak(&weak) {
                this.send_delete(epoch, id).await;
            }
        });
    }

    pub fn undo_delete(&self, id: Uuid) {
        self.write(|s| {
            if s.can_undo_delete(id) {
                s.give_back(id);
            }
        });
    }

    async fn send_delete(&self, epoch: u64, id: Uuid) {
        let Some(Some(channel)) = self.write_in(epoch, |s| s.send_delete(id)) else {
            return;
        };
        let op = format!("delete:{id}");
        let http = self.http().clone();
        if self
            .op_in(epoch, &op, http.delete_message(id))
            .await
            .is_some()
        {
            self.write_in(epoch, |s| s.apply_delete(channel, id));
        } else {
            self.write_in(epoch, |s| s.give_back(id));
            self.write_failed(&op, id, Some(channel), epoch).await;
        }
    }

    /// Sends the deletes that still wait, without their way back.
    pub(crate) async fn send_deletes(&self) {
        let epoch = self.epoch();
        let ids: Vec<Uuid> = self.with_state(|s| s.undoable_deletes().collect());
        let mut sent = tokio::task::JoinSet::new();
        for id in ids {
            let this = self.clone();
            sent.spawn_on(
                async move { this.send_delete(epoch, id).await },
                self.runtime().handle(),
            );
        }
        sent.join_all().await;
    }

    /// The app ends or another account takes over: deletes that still wait
    /// leave now. Blocks for [`LAST_CALL`] at most, and only if there are any.
    pub fn finish_deletes(&self) {
        if self.with_state(|s| s.undoable_deletes().next().is_none()) {
            return;
        }
        let sent =
            self.block_on(async { tokio::time::timeout(LAST_CALL, self.send_deletes()).await });
        if sent.is_err() {
            tracing::warn!("deletes still waiting at the end");
        }
    }
}
