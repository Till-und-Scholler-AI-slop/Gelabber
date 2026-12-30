//! The account's official messages from the operators (GEL-191): the
//! read-only conversation "{instance} (Operator)".

use crate::Client;
use crate::models::OperatorMessageArrived;

impl Client {
    /// `GET /api/me/operator-messages` into `State::operator_messages`: at
    /// the start, in every recovery after a (re)connect, and on `om`. A
    /// failed read keeps what was there; an answer older than one already
    /// written is dropped.
    pub(crate) fn load_operator_messages(&self) {
        let http = self.http().clone();
        let epoch = self.epoch();
        let read = self.write(|s| {
            s.operator_reads_sent += 1;
            s.operator_reads_sent
        });
        let this = self.clone();
        self.spawn(async move {
            if let Ok(messages) = http.operator_messages().await {
                this.write_in(epoch, |s| {
                    if read > s.operator_read_written {
                        s.operator_read_written = read;
                        s.operator_messages = Some(messages);
                    }
                });
            }
        });
    }

    /// `om`: with a new message the popup and the system notification
    /// announce it; either way the conversation is read again.
    pub(crate) fn operator_messages_changed(&self, arrived: Option<OperatorMessageArrived>) {
        if let Some(message) = arrived {
            self.write(|s| s.operator_arrived.push(message));
        }
        self.load_operator_messages();
    }

    /// Marks every official message read, here at once
    /// (`PUT /api/me/operator-messages/read`); the server's `om` tells the
    /// account's other devices. Nothing unread, nothing is sent. A failure
    /// reads them again, so what is unread shows again.
    pub fn read_operator_messages(&self) {
        let unread = self.write(|s| {
            let messages = s.operator_messages.as_mut()?;
            if messages.unread <= 0 && messages.messages.iter().all(|m| m.read) {
                return None;
            }
            messages.mark_read();
            // An answer read before the mark would bring the count back.
            s.operator_reads_sent += 1;
            s.operator_read_written = s.operator_reads_sent;
            Some(())
        });
        if unread.is_none() {
            return;
        }
        let http = self.http().clone();
        let this = self.clone();
        self.spawn(async move {
            if http.read_operator_messages().await.is_err() {
                this.load_operator_messages();
            }
        });
    }
}
