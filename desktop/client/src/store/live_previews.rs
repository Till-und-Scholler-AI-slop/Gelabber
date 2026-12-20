//! The preview pictures of other people's running Lives (GEL-222): in
//! memory only, each for as long as its Live runs and at most
//! [`PREVIEW_KEPT`].

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::State;
use crate::http::ApiError;
use crate::models::Permission;

/// As long as the server keeps a picture without a newer one.
pub const PREVIEW_KEPT: Duration = Duration::from_secs(120);

/// A server, a voice channel of it and who is live there.
pub(crate) type LiveKey = (Uuid, Uuid, Uuid);

#[derive(Clone, Debug)]
pub struct LivePicture {
    /// The Live it shows: a later one of the same person has another.
    pub live: u64,
    /// Another one for every picture.
    pub serial: u64,
    pub jpeg: Arc<Vec<u8>>,
    until: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct LivePreviews {
    /// `lp` of the last `ok`. A v0.25 server takes no pictures (remove in
    /// v0.27).
    offered: bool,
    /// The last `Live::id` or `LivePicture::serial` given.
    count: u64,
    /// The Lives whose picture was about to be shown.
    lives: HashMap<LiveKey, Live>,
}

#[derive(Debug, Default)]
struct Live {
    id: u64,
    /// The newest picture's number, from `lp`.
    heard: u64,
    /// `heard` as the last request went out.
    asked: Option<u64>,
    loading: bool,
    picture: Option<LivePicture>,
}

impl LivePreviews {
    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }
}

impl State {
    /// Whether the server takes and shows preview pictures of Lives.
    pub fn live_previews_offered(&self) -> bool {
        self.live_previews.offered
    }

    pub(crate) fn offer_live_previews(&mut self, offered: bool) {
        self.live_previews.offered = offered;
        if !offered {
            self.live_previews.lives.clear();
        }
    }

    /// Seeing a picture needs what joining does, as the server checks; the
    /// own Live has its local one.
    fn may_see_live_preview(&self, (server, channel, user): LiveKey) -> bool {
        self.live_previews.offered
            && !self.previewing(server)
            && self.me().is_some_and(|me| me.id != user)
            && self.is_live(server, channel, user)
            && self
                .server(server)
                .is_some_and(|s| s.can(Permission::JoinVoice))
            && self
                .detail(server)
                .is_some_and(|d| d.channels.iter().any(|c| c.id == channel))
    }

    /// The picture of a Live, if one is here and may be seen.
    pub fn live_picture(&self, server: Uuid, channel: Uuid, user: Uuid) -> Option<&LivePicture> {
        let key = (server, channel, user);
        let live = self.live_previews.lives.get(&key)?;
        live.picture
            .as_ref()
            .filter(|_| self.may_see_live_preview(key))
    }

    /// Whether a picture about to be shown has to be asked for first: not
    /// asked yet, or a newer one was announced since.
    pub(crate) fn live_preview_due(&self, key: LiveKey) -> bool {
        self.may_see_live_preview(key)
            && self
                .live_previews
                .lives
                .get(&key)
                .is_none_or(|live| !live.loading && live.asked.is_none_or(|n| n < live.heard))
    }

    /// Notes a request; its answer names the Live returned here.
    pub(crate) fn ask_live_preview(&mut self, key: LiveKey) -> Option<u64> {
        if !self.live_preview_due(key) {
            return None;
        }
        let id = self.live_previews.next();
        let live = self.live_previews.lives.entry(key).or_insert(Live {
            id,
            ..Live::default()
        });
        live.loading = true;
        live.asked = Some(live.heard);
        Some(live.id)
    }

    /// An answer that comes after its Live ended, or after the picture was
    /// taken back, belongs to nothing any more.
    pub(crate) fn live_preview_answered(
        &mut self,
        key: LiveKey,
        id: u64,
        answer: Result<Vec<u8>, ApiError>,
        now: Instant,
    ) {
        let serial = self.live_previews.next();
        let Some(live) = self.live_previews.lives.get_mut(&key) else {
            return;
        };
        if live.id != id {
            return;
        }
        live.loading = false;
        match answer {
            Ok(jpeg) => {
                live.picture = Some(LivePicture {
                    live: id,
                    serial,
                    jpeg: Arc::new(jpeg),
                    until: now + PREVIEW_KEPT,
                });
            }
            Err(error) if error.status() == Some(404) => live.picture = None,
            Err(error) => tracing::debug!(%error, "the preview picture of a Live"),
        }
    }

    /// `lp`: a newer picture, or none any more without `n`.
    pub(crate) fn apply_live_preview(&mut self, key: LiveKey, n: Option<u64>) {
        let id = self.live_previews.next();
        let Some(live) = self.live_previews.lives.get_mut(&key) else {
            return;
        };
        match n {
            Some(n) => live.heard = live.heard.max(n),
            None => {
                *live = Live {
                    id,
                    heard: live.heard,
                    asked: Some(live.heard),
                    ..Live::default()
                };
            }
        }
    }

    pub(super) fn live_ended(&mut self, (server, channel, user): LiveKey) {
        self.live_previews.lives.remove(&(server, channel, user));
        if let Some(since) = self.live_since.get_mut(&server) {
            since.remove(&(channel, user));
        }
    }

    /// A roster replaced what was known of `server`'s Lives, `before` being
    /// when they had begun.
    pub(super) fn lives_told(&mut self, server: Uuid, before: &HashMap<(Uuid, Uuid), u64>) {
        let mut lives = std::mem::take(&mut self.live_previews.lives);
        lives.retain(|(s, channel, user), _| {
            let same = match (
                before.get(&(*channel, *user)),
                self.live_since(*s, *channel, *user),
            ) {
                (Some(before), Some(now)) => *before == now,
                _ => true,
            };
            *s != server || (same && self.is_live(*s, *channel, *user))
        });
        self.live_previews.lives = lives;
    }

    /// A new socket missed what the last one was not told: every picture is
    /// asked for again. Whether a Live whose start is unknown still is the
    /// same one cannot be told.
    pub(crate) fn live_previews_missed(&mut self) {
        let mut lives = std::mem::take(&mut self.live_previews.lives);
        lives.retain(|(s, channel, user), live| {
            live.asked = None;
            self.live_since(*s, *channel, *user).is_some()
        });
        self.live_previews.lives = lives;
    }

    pub(crate) fn live_pictures_old(&self, now: Instant) -> bool {
        let pictures = self.live_previews.lives.values();
        pictures.flat_map(|l| &l.picture).any(|p| p.until <= now)
    }

    pub(crate) fn drop_old_live_pictures(&mut self, now: Instant) {
        for live in self.live_previews.lives.values_mut() {
            live.picture.take_if(|p| p.until <= now);
        }
    }
}
