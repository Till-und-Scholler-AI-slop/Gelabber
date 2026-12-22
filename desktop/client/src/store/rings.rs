//! Rings into a voice channel (GEL-202): someone in the call asks this
//! account to come.

use std::time::{Duration, Instant};

use uuid::Uuid;

use super::State;
use crate::models::{Author, RingNotice};

/// How long a ring's notice stays; `EVERY` in
/// backend/api/src/servers/ring.rs.
pub const RING_FOR: Duration = Duration::from_secs(120);

/// A ring that waits for an answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub id: Uuid,
    pub server: Uuid,
    pub channel: Uuid,
    pub from: Author,
    /// [`RingNotice::q`].
    pub quiet: bool,
    /// Its notice goes then.
    pub until: Instant,
}

/// A ring with the names its notice says.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenRing {
    pub ring: Ring,
    pub server_name: String,
    pub channel_name: String,
    /// Whoever rings as the server shows them (GEL-94).
    pub avatar_url: Option<String>,
}

impl State {
    /// One per voice channel: whoever rings last stands for it. None into
    /// the channel the account sits in by now.
    pub fn ring_arrived(&mut self, server: Uuid, channel: Uuid, notice: RingNotice, now: Instant) {
        self.rings
            .retain(|ring| ring.channel != channel && ring.until > now);
        if self.seated_in(server, channel) {
            return;
        }
        self.rings.push(Ring {
            id: notice.id,
            server,
            channel,
            from: notice.u,
            quiet: notice.q,
            until: now + RING_FOR,
        });
    }

    pub fn ring_over(&mut self, channel: Uuid) {
        self.rings.retain(|ring| ring.channel != channel);
    }

    /// Drops the rings into channels the account sits in by now. Answers
    /// those this app joined, which it tells the other devices.
    pub(crate) fn settle_rings(&mut self) -> Vec<Uuid> {
        let rings = std::mem::take(&mut self.rings);
        let (over, open) = rings
            .into_iter()
            .partition(|ring| self.seated_in(ring.server, ring.channel));
        self.rings = open;
        over.into_iter()
            .map(|ring: Ring| ring.channel)
            .filter(|channel| self.voice_self.channel == Some(*channel))
            .collect()
    }

    /// The rings to show at `now`, the latest last; one whose server is not
    /// read yet waits for its names.
    pub fn open_rings(&self, now: Instant) -> Vec<OpenRing> {
        let named = |ring: &Ring| {
            let detail = self.raw_detail(ring.server)?;
            let channel = detail.channels.iter().find(|c| c.id == ring.channel)?;
            Some(OpenRing {
                ring: ring.clone(),
                server_name: detail.server.name.clone(),
                channel_name: channel.name().to_owned(),
                avatar_url: self
                    .shown(
                        Some(ring.server),
                        ring.from.id,
                        &ring.from.name,
                        ring.from.avatar_url.as_deref(),
                    )
                    .avatar_url
                    .map(str::to_owned),
            })
        };
        self.rings
            .iter()
            .filter(|ring| ring.until > now)
            .filter_map(named)
            .collect()
    }

    /// Whether the account sits in that voice channel, here or on another
    /// device.
    fn seated_in(&self, server: Uuid, channel: Uuid) -> bool {
        self.voice_self.channel == Some(channel)
            || self
                .me()
                .and_then(|me| self.voice.get(&server)?.get(&me.id))
                .is_some_and(|seat| seat.channel_id == channel)
    }
}
