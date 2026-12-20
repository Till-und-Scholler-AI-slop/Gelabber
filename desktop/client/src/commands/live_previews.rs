use std::time::Instant;

use uuid::Uuid;

use crate::Client;
use crate::store::{LiveKey, LivePicture};

impl Client {
    /// The preview picture of `user`'s Live in `channel` (GEL-222), for a
    /// place that shows it or is about to, on every frame: only that asks
    /// the server, once, and again when a newer picture is announced. Until
    /// then the one before stays.
    pub fn live_preview(&self, server: Uuid, channel: Uuid, user: Uuid) -> Option<LivePicture> {
        let key = (server, channel, user);
        let (picture, due) = self.with_state(|s| {
            (
                s.live_picture(server, channel, user).cloned(),
                s.live_preview_due(key),
            )
        });
        if due {
            self.load_live_preview(key);
        }
        picture
    }

    fn load_live_preview(&self, key: LiveKey) {
        let epoch = self.epoch();
        let Some(live) = self.write(|s| s.ask_live_preview(key)) else {
            return;
        };
        let this = self.clone();
        self.spawn(async move {
            let (_, channel, user) = key;
            let answer = this.http().live_preview(channel, user).await;
            this.write_in(epoch, |s| {
                s.live_preview_answered(key, live, answer, Instant::now());
            });
        });
    }
}
