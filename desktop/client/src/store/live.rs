use super::State;
use crate::models::{SigFrame, SigKind, Timestamp, TrackKind, VoiceEntry};
use std::collections::HashMap;
use uuid::Uuid;

/// Once per person and voice channel until they have been off Live there
/// this long (`LIVE_NOTICE_COOLDOWN_MS`), as the server held its notice.
pub const LIVE_NOTICE_COOLDOWN_MS: i64 = 10 * 60_000;
/// A Live a roster showed only this recently is still new to its start
/// event (`LIVE_ROSTER_GRACE_MS`): they come in either order.
pub const LIVE_ROSTER_GRACE_MS: i64 = 5_000;
/// Starts kept for the consumers that have not seen them yet.
const LIVE_STARTED_MAX: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    live: bool,
    /// When an end took the Live away; its cooldown runs from there.
    ended_at: Option<i64>,
    /// Live only as far as a roster says, since then.
    roster_at: Option<i64>,
}

/// `createLiveStarts`: which start events begin a Live worth a notice on
/// this device. Not one it already knows of (from an event or a roster),
/// not one back within the cooldown after its end (a reconnect), and never
/// one it only ever saw in a roster.
#[derive(Clone, Debug, Default)]
pub struct LiveStarts {
    /// (server, voice channel, person) → what is known.
    seats: HashMap<(Uuid, Uuid, Uuid), Seen>,
}

impl LiveStarts {
    /// A start event (`p` of a screen); true when it is news.
    pub fn start(&mut self, server: Uuid, channel: Uuid, user: Uuid, now: i64) -> bool {
        let key = (server, channel, user);
        let seen = self.seats.get(&key).copied();
        let known = seen.is_some_and(|s| {
            s.live
                && s.roster_at
                    .is_none_or(|at| now - at >= LIVE_ROSTER_GRACE_MS)
        });
        let recent = seen
            .and_then(|s| s.ended_at)
            .is_some_and(|ended| now - ended < LIVE_NOTICE_COOLDOWN_MS);
        self.seats.insert(
            key,
            Seen {
                live: true,
                ended_at: seen.and_then(|s| s.ended_at),
                roster_at: None,
            },
        );
        !known && !recent
    }

    /// An end event: `u` of a screen, or `l` out of the channel.
    pub fn end(&mut self, server: Uuid, channel: Uuid, user: Uuid, now: i64) {
        let key = (server, channel, user);
        if self.seats.get(&key).is_some_and(|s| s.live) {
            self.seats.insert(
                key,
                Seen {
                    live: false,
                    ended_at: Some(now),
                    roster_at: None,
                },
            );
        }
    }

    /// A roster (`r`): on subscribe, after a reconnect, or as it changes.
    pub fn roster(&mut self, server: Uuid, entries: &[VoiceEntry], now: i64) {
        let live: Vec<(Uuid, Uuid, Uuid)> = entries
            .iter()
            .filter(|e| e.s)
            .map(|e| (server, e.c, e.u))
            .collect();
        self.seats.retain(|key, seen| {
            if key.0 != server || (seen.live && live.contains(key)) {
                return true;
            }
            // Gone without an end event (missed while offline): when it
            // ended is unknown, so it starts no cooldown.
            seen.live = false;
            seen.roster_at = None;
            seen.ended_at
                .is_some_and(|ended| now - ended < LIVE_NOTICE_COOLDOWN_MS)
        });
        for key in live {
            let seen = self.seats.get(&key).copied();
            if !seen.is_some_and(|s| s.live) {
                self.seats.insert(
                    key,
                    Seen {
                        live: true,
                        ended_at: seen.and_then(|s| s.ended_at),
                        roster_at: Some(now),
                    },
                );
            }
        }
    }
}

/// A Live that began now: the UI and the system notifications decide
/// whether and how to announce it (`liveNoticeDecision`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveStart {
    pub seq: u64,
    pub server: Uuid,
    pub channel: Uuid,
    pub user: Uuid,
    /// When the frame came, by the local clock (ms).
    pub heard_ms: i64,
    /// And by the server's.
    pub at: Timestamp,
}

impl State {
    /// Whether a Live on `server` is announced (`liveNoticeServers`): on the
    /// open or last server and on the call's. The app subscribes every
    /// listed server for the rail's markers (GEL-173) and so hears all
    /// their Lives; a notice stays where it was before that.
    pub fn announces_lives(&self, server: Uuid) -> bool {
        self.view.server.or(self.last_server) == Some(server)
            || (self.voice_self.server == Some(server) && self.voice_self.channel.is_some())
    }

    /// A gateway voice frame for the Live notices (`createLiveNotices`):
    /// rosters and ends update what is known, a new start on a server whose
    /// Lives are announced is queued.
    pub fn live_event(&mut self, sig: &SigFrame, now_ms: i64, at: Timestamp) {
        if sig.t == SigKind::R {
            let snap = sig.snap.as_deref().unwrap_or_default();
            self.live_starts.roster(sig.s, snap, now_ms);
            return;
        }
        let (Some(user), Some(channel)) = (sig.u, sig.c) else {
            return;
        };
        if self.me().map(|m| m.id) == Some(user) {
            return;
        }
        let screen = sig.k == Some(TrackKind::S);
        if sig.t == SigKind::L || (sig.t == SigKind::U && screen) {
            self.live_starts.end(sig.s, channel, user, now_ms);
            return;
        }
        // A replay describes who is there already; it starts nothing.
        if sig.t != SigKind::P || !screen || sig.replay {
            return;
        }
        if !self.live_starts.start(sig.s, channel, user, now_ms) {
            return;
        }
        // Heard for the rail's marker only: known from here on, and quiet.
        if !self.announces_lives(sig.s) {
            return;
        }
        let seq = self.live_started.last().map_or(1, |l| l.seq + 1);
        self.live_started.push(LiveStart {
            seq,
            server: sig.s,
            channel,
            user,
            heard_ms: now_ms,
            at,
        });
        let over = self.live_started.len().saturating_sub(LIVE_STARTED_MAX);
        self.live_started.drain(..over);
    }
}
