//! Rings into a voice channel (GEL-202): someone in the call asks this
//! account to come. And the calls of a conversation (GEL-322): who calls
//! this account, and how the people it calls answer.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::State;
use crate::models::{Author, CallAnswer, RingNotice};

/// How long a ring's notice stays; `EVERY` in
/// backend/api/src/servers/ring.rs.
pub const RING_FOR: Duration = Duration::from_secs(120);

/// How long a conversation's call rings; `RING` in
/// backend/api/src/dms/calls.rs.
pub const CALL_RINGS_FOR: Duration = Duration::from_secs(30);

/// Whether a call in `channel` on `server` is a conversation's (GEL-322): a
/// DM or group is a voice channel of its own, on a server of the same id.
pub fn conversation_call(server: Uuid, channel: Uuid) -> bool {
    server == channel
}

/// A ring that waits for an answer: into a voice channel, or the call of a
/// conversation ([`conversation_call`]).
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

impl Ring {
    /// A conversation's call, to answer with "Annehmen" or "Ablehnen".
    pub fn is_call(&self) -> bool {
        conversation_call(self.server, self.channel)
    }
}

/// How the others answer the call this device started (`cs`, GEL-322).
#[derive(Clone, Debug, PartialEq)]
pub struct CallAnswers {
    pub conversation: Uuid,
    /// It rings until then; who still rings after it did not answer.
    pub until: Instant,
    pub people: HashMap<Uuid, CallAnswer>,
}

/// A ring with the names its notice says.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenRing {
    pub ring: Ring,
    /// Of a conversation's call its name, both.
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
        let rings_for = if conversation_call(server, channel) {
            CALL_RINGS_FOR
        } else {
            RING_FOR
        };
        self.rings.push(Ring {
            id: notice.id,
            server,
            channel,
            from: notice.u,
            quiet: notice.q,
            until: now + rings_for,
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
            // The server ends a conversation's ring with the join.
            .filter(|ring: &Ring| !ring.is_call())
            .map(|ring| ring.channel)
            .filter(|channel| self.voice_self.channel == Some(*channel))
            .collect()
    }

    /// The rings to show at `now`, the latest last; one whose server is not
    /// read yet waits for its names. A conversation not read yet is called
    /// by whoever calls in it.
    pub fn open_rings(&self, now: Instant) -> Vec<OpenRing> {
        let named = |ring: &Ring| {
            if ring.is_call() {
                let name = self.conversation_face(ring.channel).map_or_else(
                    || self.display_name(ring.from.id, &ring.from.name).to_owned(),
                    |(name, _)| name,
                );
                return Some(OpenRing {
                    ring: ring.clone(),
                    server_name: name.clone(),
                    channel_name: name,
                    avatar_url: ring.from.avatar_url.clone(),
                });
            }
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

    /// How the others answer the call this device started in
    /// `conversation`; nothing once it is in no call there.
    pub fn call_answers(&self, conversation: Uuid) -> Option<&CallAnswers> {
        self.call_answers.as_ref().filter(|answers| {
            answers.conversation == conversation && self.voice_self.channel == Some(conversation)
        })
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
