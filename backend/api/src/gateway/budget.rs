//! Per-socket budget for the frames a client sends (GEL-55).
//!
//! Every frame but a heartbeat or a cursor costs the socket a session and
//! access check in the gateway pool, and typing and voice signal frames are
//! sent on to every subscriber, each of which checks its access to receive
//! them. Token buckets bound that per socket, before any database or Redis
//! work:
//!
//! - a frame that runs such a check needs a token of the frame budget, and so
//!   does a subscribe that replays events. An unsubscribe, and a subscribe
//!   that shares the check of the one before it, need a sixteenth: changing
//!   servers sends one per channel (GEL-1110). Without its token the socket
//!   holds the frame and reads nothing more until the budget refills, so a
//!   fast client is slowed down by TCP backpressure and loses nothing;
//! - a voice signal frame also needs a signal token and waits the same way:
//!   it changes a seat's state (mute, deafen, publish), so dropping one would
//!   leave the server's view different from the client's;
//! - a presence frame (`p`) also needs a presence token and waits too. One
//!   that flips the user between idle and online is announced to every
//!   member of every server the user is in, and the client's last status
//!   has to arrive. A client makes the user idle only with a `p` (the
//!   server's own idle timer takes minutes), so this bounds the flips back
//!   to online as well;
//! - a typing frame over the typing budget is dropped. Typing is best effort
//!   and repeated every few seconds while someone types; a missed stop ends
//!   with the typing TTL;
//! - a cursor on the whiteboard (GEL-284) has a budget of its own and costs
//!   no frame token: pointing must not hold up the chat. Over it the frame
//!   costs a frame token like any other, and is dropped.
//!
//! Nothing is sent back and the socket stays open: a close would only make
//! the client reconnect and subscribe to everything again.

use std::time::{Duration, Instant};

use crate::limits::{FrameRate, Limits, WS_CURSOR};

/// What a frame needs from the budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    Frame,
    Typing,
    Signal,
    Presence,
    Cursor,
    /// Runs no session or access check of its own: an unsubscribe, or a
    /// subscribe that shares the check of the one before it.
    Light,
}

/// What a [`Class::Light`] frame costs of a frame token. Changing between
/// servers of 300 channels every second stays within the budget for eight
/// changes (GEL-1110): each takes 300 unsubscribes, and 300 subscribes of
/// which every sixteenth runs a check.
const LIGHT: f64 = 1.0 / 16.0;

/// What [`FrameBudget::admit`] decided for a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Admit {
    Handle,
    /// A typing or cursor frame over its budget, which `bucket` names.
    Drop {
        bucket: &'static str,
    },
    /// Hold the frame for this long, then ask again. `bucket` names the
    /// budget that ran out, as in `gelabber_rate_limited_total`.
    Wait {
        wait: Duration,
        bucket: &'static str,
    },
}

pub(super) const FRAMES_BUCKET: &str = "ws_frames";
pub(super) const TYPING_BUCKET: &str = "ws_typing";
pub(super) const SIG_BUCKET: &str = "ws_sig";
pub(super) const PRESENCE_BUCKET: &str = "ws_presence";
pub(super) const CURSOR_BUCKET: &str = "ws_cursor";

struct Bucket {
    tokens: f64,
    burst: f64,
    /// Tokens per second; `0` turns the bucket off.
    rate: f64,
    at: Instant,
}

impl Bucket {
    fn new(limit: FrameRate, now: Instant) -> Self {
        let burst = f64::from(limit.burst.max(1));
        Self {
            tokens: burst,
            burst,
            rate: f64::from(limit.per_min) / 60.0,
            at: now,
        }
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.rate).min(self.burst);
        self.at = now;
    }

    /// How long until one token is there; zero when it is.
    fn wait(&mut self, now: Instant) -> Duration {
        self.wait_for(1.0, now)
    }

    fn wait_for(&mut self, cost: f64, now: Instant) -> Duration {
        if self.rate == 0.0 {
            return Duration::ZERO;
        }
        self.refill(now);
        if self.tokens >= cost {
            Duration::ZERO
        } else {
            Duration::from_secs_f64((cost - self.tokens) / self.rate)
        }
    }

    /// Takes the token [`Self::wait`] found.
    fn take(&mut self) {
        self.spend(1.0);
    }

    fn spend(&mut self, cost: f64) {
        if self.rate > 0.0 {
            self.tokens -= cost;
        }
    }
}

pub(super) struct FrameBudget {
    frames: Bucket,
    typing: Bucket,
    signal: Bucket,
    presence: Bucket,
    cursor: Bucket,
}

impl FrameBudget {
    pub(super) fn new(limits: &Limits, now: Instant) -> Self {
        Self {
            frames: Bucket::new(limits.ws_frames, now),
            typing: Bucket::new(limits.ws_typing, now),
            signal: Bucket::new(limits.ws_sig, now),
            presence: Bucket::new(limits.ws_presence, now),
            cursor: Bucket::new(WS_CURSOR, now),
        }
    }

    /// The class's own budget that a frame waits for, besides the frame
    /// budget.
    fn own(&mut self, class: Class) -> Option<(&mut Bucket, &'static str)> {
        match class {
            Class::Signal => Some((&mut self.signal, SIG_BUCKET)),
            Class::Presence => Some((&mut self.presence, PRESENCE_BUCKET)),
            Class::Frame | Class::Typing | Class::Cursor | Class::Light => None,
        }
    }

    /// The rest of a frame token for each of `count` subscribes that came in
    /// as [`Class::Light`] and turned out to replay events: reading and
    /// sending those is work. The next frame waits for what is missing.
    pub(super) fn charge_replays(&mut self, count: usize) {
        self.frames.spend(count as f64 * (1.0 - LIGHT));
    }

    /// Spends the tokens a frame of `class` needs, or says why not.
    pub(super) fn admit(&mut self, class: Class, now: Instant) -> Admit {
        if class == Class::Cursor && self.cursor.wait(now).is_zero() {
            self.cursor.take();
            return Admit::Handle;
        }
        let cost = if class == Class::Light { LIGHT } else { 1.0 };
        let frames = self.frames.wait_for(cost, now);
        if let Some((own, bucket)) = self.own(class) {
            let wait = own.wait(now);
            if !wait.is_zero() {
                return Admit::Wait {
                    wait: wait.max(frames),
                    bucket,
                };
            }
        }
        if !frames.is_zero() {
            return Admit::Wait {
                wait: frames,
                bucket: FRAMES_BUCKET,
            };
        }
        self.frames.spend(cost);
        if let Some((own, _)) = self.own(class) {
            own.take();
        }
        // The frame token stays spent: a typing flood is read no faster
        // than any other.
        match class {
            Class::Typing if !self.typing.wait(now).is_zero() => Admit::Drop {
                bucket: TYPING_BUCKET,
            },
            Class::Typing => {
                self.typing.take();
                Admit::Handle
            }
            Class::Cursor => Admit::Drop {
                bucket: CURSOR_BUCKET,
            },
            _ => Admit::Handle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(frames: (u32, u32), typing: (u32, u32), sig: (u32, u32)) -> Limits {
        let rate = |(per_min, burst)| FrameRate { per_min, burst };
        Limits {
            ws_frames: rate(frames),
            ws_typing: rate(typing),
            ws_sig: rate(sig),
            ws_presence: rate(sig),
            ..Limits::default()
        }
    }

    #[test]
    fn frames_past_the_burst_wait_for_the_refill() {
        let now = Instant::now();
        // Burst 2, one per second.
        let mut budget = FrameBudget::new(&limits((60, 2), (60, 5), (60, 5)), now);
        assert_eq!(budget.admit(Class::Frame, now), Admit::Handle);
        assert_eq!(budget.admit(Class::Frame, now), Admit::Handle);
        let Admit::Wait { wait, bucket } = budget.admit(Class::Frame, now) else {
            panic!("third frame of the burst");
        };
        assert_eq!(bucket, FRAMES_BUCKET);
        assert!(
            wait > Duration::from_millis(990) && wait <= Duration::from_secs(1),
            "{wait:?}"
        );
        let later = now + Duration::from_millis(500);
        assert!(matches!(
            budget.admit(Class::Frame, later),
            Admit::Wait { .. }
        ));
        assert_eq!(
            budget.admit(Class::Frame, now + Duration::from_secs(1)),
            Admit::Handle
        );
    }

    #[test]
    fn typing_over_its_budget_is_dropped_and_still_costs_a_frame() {
        let now = Instant::now();
        let mut budget = FrameBudget::new(&limits((60, 3), (60, 1), (60, 5)), now);
        assert_eq!(budget.admit(Class::Typing, now), Admit::Handle);
        assert_eq!(
            budget.admit(Class::Typing, now),
            Admit::Drop {
                bucket: TYPING_BUCKET
            }
        );
        assert_eq!(budget.admit(Class::Frame, now), Admit::Handle);
        assert!(matches!(
            budget.admit(Class::Typing, now),
            Admit::Wait {
                bucket: FRAMES_BUCKET,
                ..
            }
        ));
    }

    #[test]
    fn signal_frames_wait_for_their_own_budget() {
        let now = Instant::now();
        let mut budget = FrameBudget::new(&limits((60, 10), (60, 5), (30, 1)), now);
        assert_eq!(budget.admit(Class::Signal, now), Admit::Handle);
        let Admit::Wait { wait, bucket } = budget.admit(Class::Signal, now) else {
            panic!("second signal frame");
        };
        assert_eq!(bucket, SIG_BUCKET);
        assert!(wait > Duration::from_millis(1990), "{wait:?}");
        // Other frames do not wait for the signal budget.
        assert_eq!(budget.admit(Class::Frame, now), Admit::Handle);
        assert_eq!(
            budget.admit(Class::Signal, now + Duration::from_secs(2)),
            Admit::Handle
        );
    }

    #[test]
    fn presence_frames_wait_for_their_own_budget() {
        let now = Instant::now();
        let mut budget = FrameBudget::new(&limits((60, 10), (60, 5), (60, 5)), now);
        budget.presence = Bucket::new(
            FrameRate {
                per_min: 30,
                burst: 1,
            },
            now,
        );
        assert_eq!(budget.admit(Class::Presence, now), Admit::Handle);
        let Admit::Wait { wait, bucket } = budget.admit(Class::Presence, now) else {
            panic!("second presence frame");
        };
        assert_eq!(bucket, PRESENCE_BUCKET);
        assert!(wait > Duration::from_millis(1990), "{wait:?}");
        // The signal budget is a different one.
        assert_eq!(budget.admit(Class::Signal, now), Admit::Handle);
        assert_eq!(
            budget.admit(Class::Presence, now + Duration::from_secs(2)),
            Admit::Handle
        );
    }

    #[test]
    fn cursors_leave_the_frame_budget_alone_until_they_flood() {
        let now = Instant::now();
        let mut budget = FrameBudget::new(&limits((60, 2), (60, 5), (60, 5)), now);
        for _ in 0..WS_CURSOR.burst {
            assert_eq!(budget.admit(Class::Cursor, now), Admit::Handle);
        }
        let over = Admit::Drop {
            bucket: CURSOR_BUCKET,
        };
        assert_eq!(budget.admit(Class::Cursor, now), over);
        assert_eq!(budget.admit(Class::Frame, now), Admit::Handle);
        assert!(matches!(
            budget.admit(Class::Cursor, now),
            Admit::Wait {
                bucket: FRAMES_BUCKET,
                ..
            }
        ));
        let later = now + Duration::from_millis(100);
        assert_eq!(budget.admit(Class::Cursor, later), Admit::Handle);
    }

    #[test]
    fn light_frames_cost_a_sixteenth_and_still_run_out() {
        let now = Instant::now();
        let mut budget = FrameBudget::new(&limits((60, 2), (60, 5), (60, 5)), now);
        for _ in 0..32 {
            assert_eq!(budget.admit(Class::Light, now), Admit::Handle);
        }
        assert!(matches!(
            budget.admit(Class::Light, now),
            Admit::Wait {
                bucket: FRAMES_BUCKET,
                ..
            }
        ));
    }

    #[test]
    fn a_light_subscribe_that_replays_costs_a_whole_token() {
        let now = Instant::now();
        let mut budget = FrameBudget::new(&limits((60, 2), (60, 5), (60, 5)), now);
        for _ in 0..3 {
            assert_eq!(budget.admit(Class::Light, now), Admit::Handle);
        }
        budget.charge_replays(3);
        // Three tokens of two are spent, and one comes back a second.
        let second = now + Duration::from_secs(1);
        assert!(matches!(
            budget.admit(Class::Light, second),
            Admit::Wait { .. }
        ));
        let third = now + Duration::from_secs(2);
        assert_eq!(budget.admit(Class::Frame, third), Admit::Handle);
    }

    #[test]
    fn a_rate_of_zero_turns_a_budget_off() {
        let now = Instant::now();
        let mut budget = FrameBudget::new(&limits((0, 1), (0, 1), (0, 1)), now);
        for class in [Class::Frame, Class::Typing, Class::Signal, Class::Presence] {
            for _ in 0..100 {
                assert_eq!(budget.admit(class, now), Admit::Handle);
            }
        }
    }
}
