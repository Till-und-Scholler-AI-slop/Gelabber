//! The pinned messages of a conversation (GEL-116): read when it opens and
//! again on whatever may have changed them.

use uuid::Uuid;

use crate::Client;
use crate::models::Pins;
use crate::store::{Notice, State, Undo};

impl Client {
    /// `GET /api/channels/{id}/pins`. Op key `pins:{channel}`.
    pub fn load_pins(&self, channel: Uuid) {
        let read = self.write(|s| {
            let read = s.pin_reads.entry(channel).or_default();
            *read += 1;
            *read
        });
        let http = self.http().clone();
        self.run(
            format!("pins:{channel}"),
            async move { http.pins(channel).await },
            move |s, pins| s.show_pins(channel, read, pins),
        );
    }

    /// Pins the message; then `text` shows with "Rückgängig" (GEL-913).
    /// Op key `pin:{message}`.
    pub fn pin_with_undo(&self, channel: Uuid, message: Uuid, text: String) {
        self.write_pin(channel, message, true, Some(text));
    }

    /// Pins the message or takes its pin away, then reads the list again.
    /// Op key `pin:{message}` or `unpin:{message}`.
    pub fn set_pin(&self, channel: Uuid, message: Uuid, on: bool) {
        self.write_pin(channel, message, on, None);
    }

    fn write_pin(&self, channel: Uuid, message: Uuid, on: bool, text: Option<String>) {
        let op = self.begin(format!("{}:{message}", if on { "pin" } else { "unpin" }));
        let this = self.clone();
        self.spawn(async move {
            let done = this
                .op(&op, this.http().set_pin(channel, message, on))
                .await;
            if let (Some(_), Some(text)) = (done, text) {
                let undo = Undo::Pinned { channel, message };
                this.notify(Notice::Undoable { text, undo });
            }
            // Also after a failure: the list here may be what was wrong.
            this.load_pins(channel);
        });
    }

    /// The list was opened: its dot goes here at once. Not saved, the dot
    /// only comes back.
    pub fn mark_pins_seen(&self, channel: Uuid) {
        self.write(|s| {
            if let Some(pins) = s.pins.get_mut(&channel) {
                pins.unseen = false;
            }
        });
        let http = self.http().clone();
        self.run(
            format!("pins_seen:{channel}"),
            async move { http.mark_pins_seen(channel).await },
            |_, ()| {},
        );
    }
}

impl State {
    /// The answer to read number `read`, unless a later one left meanwhile.
    pub(super) fn show_pins(&mut self, channel: Uuid, read: u64, pins: Pins) {
        if self.pin_reads.get(&channel) == Some(&read) {
            self.pins.insert(channel, pins);
        }
    }
}
