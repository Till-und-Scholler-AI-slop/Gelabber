//! Why a Live stutters, for the hint on its picture (web
//! voice/liveCauses.ts, GEL-226). Each report of the media connection is
//! read for signs of a cause; a sign has to hold for ten seconds before the
//! hint shows, and to be gone as long before it goes.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gelabber_client::LiveLimit;
use uuid::Uuid;

use crate::CallSettings;
use crate::diagnostics::{self, Flow};
use crate::logic::{self, HardwareVideo};

/// How long a sign has to hold, or be gone, until it counts
/// (`CAUSE_HOLD_MS`).
pub const CAUSE_HOLD: Duration = Duration::from_secs(10);
/// Freezes and losses come in bursts: one counts this long (`BURST_MS`).
pub const BURST: Duration = Duration::from_secs(4);
/// How often the call hears of a change at most (`LIMIT_SEND_MS`).
pub const LIMIT_SEND: Duration = Duration::from_secs(5);
/// A sent picture with less than these shares of the chosen pixels, of the
/// chosen frame rate, is smaller, slower than chosen. An encoder rounds
/// sizes, and a film has 24 of 30 frames.
const SMALLER: f64 = 0.8;
const SLOWER: f64 = 0.75;
/// The share of lost packets a picture suffers from.
const LOSS: f64 = 0.02;

/// What a picture's hint is about, most important first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveHint {
    Encoder,
    Cpu,
    Upload,
    Download,
    OwnerCpu,
    OwnerUpload,
}

/// A sign since when it is there (or gone), and whether that counts yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sign {
    there: bool,
    since: Option<Instant>,
    counts: bool,
}

impl Sign {
    /// The sign a moment later.
    fn follow(&mut self, there: bool, now: Instant) {
        if self.there != there || self.since.is_none() {
            self.there = there;
            self.since = Some(now);
        }
        let held = self
            .since
            .is_some_and(|since| now.saturating_duration_since(since) >= CAUSE_HOLD);
        if held {
            self.counts = there;
        }
    }
}

/// What one Live showed since it runs or is watched.
#[derive(Clone, Debug, Default, PartialEq)]
struct LiveWatch {
    encoder: Sign,
    cpu: Sign,
    upload: Sign,
    download: Sign,
    /// Closed by the user, or said once: not again in this Live.
    closed: Vec<LiveHint>,
    froze_at: Option<Instant>,
    lost_at: Option<Instant>,
}

impl LiveWatch {
    /// The own Live after one more report; without one nothing is wrong.
    fn follow_own(
        &mut self,
        flows: &[Flow],
        settings: &CallSettings,
        hardware: HardwareVideo,
        now: Instant,
    ) {
        let limited = |reason: &str| {
            flows
                .iter()
                .any(|f| f.limited_by.as_deref() == Some(reason))
        };
        let largest = diagnostics::largest_running(flows);
        let failed = !settings.video.software
            && largest.is_some_and(|f| {
                f.encoder_hardware == Some(false)
                    && match f.codec.as_deref() {
                        Some("AV1") => hardware.av1,
                        Some("H264") => hardware.h264,
                        _ => false,
                    }
            });
        let said = self.encoder.counts;
        self.encoder.follow(failed, now);
        if said && !self.encoder.counts {
            self.close(LiveHint::Encoder);
        }
        self.cpu.follow(limited("cpu"), now);
        // The user's own limit is no news to them.
        let own_limit = settings.video_upload_limit > 0.0 || settings.economy_mode;
        let slow = limited("bandwidth")
            && !limited("cpu")
            && !own_limit
            && largest.is_some_and(|f| reduced(f, &settings.screen_profile));
        self.upload.follow(slow, now);
    }

    /// Someone else's Live after one more report: the own connection is the
    /// cause only when the picture froze and its packets were lost here.
    fn follow_watched(&mut self, flows: &[Flow], now: Instant) {
        if flows.iter().any(|f| f.froze) {
            self.froze_at = Some(now);
        }
        if flows.iter().any(|f| f.lost_now.is_some_and(|l| l >= LOSS)) {
            self.lost_at = Some(now);
        }
        let recent =
            |at: Option<Instant>| at.is_some_and(|at| now.saturating_duration_since(at) < BURST);
        let slow = !flows.is_empty() && recent(self.froze_at) && recent(self.lost_at);
        self.download.follow(slow, now);
    }

    fn close(&mut self, hint: LiveHint) {
        if !self.closed.contains(&hint) {
            self.closed.push(hint);
        }
    }
}

/// Whether the picture sent is really smaller or slower than `profile` makes
/// of what is captured.
fn reduced(sent: &Flow, profile: &str) -> bool {
    let chosen = logic::capture_size(true, profile);
    let area = |(w, h): (u32, u32)| f64::from(w) * f64::from(h);
    let smaller = sent.captured.is_some_and(|(w, h)| {
        let fit = (f64::from(w) / f64::from(chosen.width))
            .max(f64::from(h) / f64::from(chosen.height))
            .max(1.0);
        area((sent.width.unwrap_or(0), sent.height.unwrap_or(0)))
            < area((w, h)) / (fit * fit) * SMALLER
    });
    // A window where nothing moves has few frames to send.
    let fps = f64::from(chosen.fps).min(sent.captured_fps.unwrap_or(f64::INFINITY));
    smaller || sent.fps.is_some_and(|sent| sent < fps * SLOWER)
}

/// The Lives sent and watched in the call, by their owner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveCauses {
    lives: HashMap<Uuid, LiveWatch>,
    /// What limits the others' Lives on their side, as the gateway says.
    limits: HashMap<Uuid, LiveLimit>,
}

impl LiveCauses {
    /// One more look at the connection: the figures of the own Live while it
    /// runs, and of each watched one.
    #[cfg_attr(not(feature = "media"), allow(dead_code))]
    pub(crate) fn follow(
        &mut self,
        own: Option<(Uuid, &[Flow], &CallSettings, HardwareVideo)>,
        watched: &HashMap<Uuid, Vec<Flow>>,
        now: Instant,
    ) {
        // One nobody here sends or watches now keeps only what was closed.
        for (owner, live) in &mut self.lives {
            if own.is_none_or(|(me, ..)| me != *owner) && !watched.contains_key(owner) {
                *live = LiveWatch {
                    closed: std::mem::take(&mut live.closed),
                    ..LiveWatch::default()
                };
            }
        }
        if let Some((me, flows, settings, hardware)) = own {
            let live = self.lives.entry(me).or_default();
            live.follow_own(flows, settings, hardware, now);
        }
        for (owner, flows) in watched {
            let live = self.lives.entry(*owner).or_default();
            live.follow_watched(flows, now);
        }
    }

    /// What limits the Live of `owner` here, as the call hears it.
    pub fn limit_of(&self, owner: Uuid) -> Option<LiveLimit> {
        let live = self.lives.get(&owner)?;
        if live.cpu.counts {
            Some(LiveLimit::Cpu)
        } else {
            live.upload.counts.then_some(LiveLimit::Bw)
        }
    }

    pub fn set_owner_limit(&mut self, owner: Uuid, limit: Option<LiveLimit>) {
        match limit {
            Some(limit) => self.limits.insert(owner, limit),
            None => self.limits.remove(&owner),
        };
    }

    /// The gateway tells the limits again after a reconnect.
    pub fn forget_owner_limits(&mut self) {
        self.limits.clear();
    }

    /// The one hint on the Live of `owner`.
    pub fn hint(&self, owner: Uuid) -> Option<LiveHint> {
        let none = LiveWatch::default();
        let live = self.lives.get(&owner).unwrap_or(&none);
        let limit = self.limits.get(&owner);
        [
            (LiveHint::Encoder, live.encoder.counts),
            (LiveHint::Cpu, live.cpu.counts),
            (LiveHint::Upload, live.upload.counts),
            (LiveHint::Download, live.download.counts),
            (LiveHint::OwnerCpu, limit == Some(&LiveLimit::Cpu)),
            (LiveHint::OwnerUpload, limit == Some(&LiveLimit::Bw)),
        ]
        .into_iter()
        .find(|(hint, applies)| *applies && !live.closed.contains(hint))
        .map(|(hint, _)| hint)
    }

    /// Not again until this Live ends.
    pub fn close(&mut self, owner: Uuid, hint: LiveHint) {
        self.lives.entry(owner).or_default().close(hint);
    }

    pub fn live_ended(&mut self, owner: Uuid) {
        self.lives.remove(&owner);
        self.limits.remove(&owner);
    }

    /// Tests: `hint` applies to the Live of `owner`.
    #[cfg(any(test, feature = "testing"))]
    pub fn show(&mut self, owner: Uuid, hint: LiveHint) {
        let counts = Sign {
            there: true,
            since: None,
            counts: true,
        };
        let live = self.lives.entry(owner).or_default();
        match hint {
            LiveHint::Encoder => live.encoder = counts,
            LiveHint::Cpu => live.cpu = counts,
            LiveHint::Upload => live.upload = counts,
            LiveHint::Download => live.download = counts,
            LiveHint::OwnerCpu => self.set_owner_limit(owner, Some(LiveLimit::Cpu)),
            LiveHint::OwnerUpload => self.set_owner_limit(owner, Some(LiveLimit::Bw)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: Uuid = Uuid::from_u128(1);
    const MIA: Uuid = Uuid::from_u128(2);

    /// A Live looked at once a second.
    struct Watching {
        causes: LiveCauses,
        settings: CallSettings,
        hardware: HardwareVideo,
        now: Instant,
    }

    impl Watching {
        fn new() -> Self {
            Self {
                causes: LiveCauses::default(),
                settings: CallSettings::default(),
                hardware: HardwareVideo {
                    h264: true,
                    ..HardwareVideo::default()
                },
                now: Instant::now(),
            }
        }

        /// `flow` in every report for `seconds`; the hints seen, in order.
        fn run(&mut self, owner: Uuid, seconds: u32, flow: &Flow) -> Vec<Option<LiveHint>> {
            let mut seen = Vec::new();
            for _ in 0..seconds {
                let flows = vec![flow.clone()];
                if owner == ME {
                    let own = (ME, &flows[..], &self.settings, self.hardware);
                    self.causes.follow(Some(own), &HashMap::new(), self.now);
                } else {
                    let watched = HashMap::from([(owner, flows)]);
                    self.causes.follow(None, &watched, self.now);
                }
                self.now += Duration::from_secs(1);
                let hint = self.causes.hint(owner);
                if seen.last() != Some(&hint) {
                    seen.push(hint);
                }
            }
            seen
        }
    }

    fn sent(limited_by: Option<&str>) -> Flow {
        Flow {
            send: true,
            codec: Some("H264".into()),
            bitrate_bps: Some(3e6),
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            captured: Some((2560, 1440)),
            captured_fps: Some(30.0),
            limited_by: limited_by.map(str::to_owned),
            encoder_hardware: Some(true),
            ..Flow::default()
        }
    }

    fn received(froze: bool, lost_now: f64) -> Flow {
        Flow {
            froze,
            lost_now: Some(lost_now),
            ..Flow::default()
        }
    }

    #[test]
    fn a_cause_shows_after_ten_seconds_and_goes_as_long_after_it_ended() {
        let mut live = Watching::new();
        assert_eq!(live.run(ME, 10, &sent(Some("cpu"))), [None]);
        assert_eq!(live.run(ME, 1, &sent(Some("cpu"))), [Some(LiveHint::Cpu)]);
        assert_eq!(live.causes.limit_of(ME), Some(LiveLimit::Cpu));
        // A shorter break on either side starts the ten seconds over.
        for _ in 0..4 {
            assert_eq!(live.run(ME, 9, &sent(None)), [Some(LiveHint::Cpu)]);
            assert_eq!(live.run(ME, 1, &sent(Some("cpu"))), [Some(LiveHint::Cpu)]);
        }
        assert_eq!(live.run(ME, 11, &sent(None)), [Some(LiveHint::Cpu), None]);
        assert_eq!(live.causes.limit_of(ME), None);
    }

    #[test]
    fn the_line_is_blamed_only_for_a_picture_smaller_or_slower_than_chosen() {
        let slow = sent(Some("bandwidth"));
        let blamed =
            |flow: Flow| Watching::new().run(ME, 12, &flow) == [None, Some(LiveHint::Upload)];
        assert!(blamed(Flow {
            width: Some(1280),
            height: Some(720),
            ..slow.clone()
        }));
        assert!(blamed(Flow {
            fps: Some(12.0),
            ..slow.clone()
        }));
        // As chosen: 1440p goes out as 1080p, a film has 24 frames.
        assert!(!blamed(Flow {
            fps: Some(24.0),
            ..slow.clone()
        }));
        // A still window brings few frames, a small one few pixels.
        assert!(!blamed(Flow {
            fps: Some(4.0),
            captured_fps: Some(5.0),
            ..slow.clone()
        }));
        let small = Flow {
            width: Some(640),
            height: Some(360),
            captured: Some((640, 360)),
            ..slow
        };
        assert!(!blamed(small));
        assert!(!blamed(Flow {
            width: Some(640),
            ..sent(None)
        }));
    }

    #[test]
    fn a_limit_the_user_set_gives_no_hint() {
        let slow = Flow {
            width: Some(960),
            height: Some(540),
            ..sent(Some("bandwidth"))
        };
        let mut capped = Watching::new();
        capped.settings.video_upload_limit = 1e6;
        assert_eq!(capped.run(ME, 20, &slow), [None]);
        let mut economy = Watching::new();
        economy.settings.economy_mode = true;
        assert_eq!(economy.run(ME, 20, &slow), [None]);
    }

    #[test]
    fn a_failed_hardware_encoder_is_said_once_a_live() {
        let software = Flow {
            encoder_hardware: Some(false),
            ..sent(None)
        };
        let mut live = Watching::new();
        assert_eq!(live.run(ME, 12, &software), [None, Some(LiveHint::Encoder)]);
        assert_eq!(live.run(ME, 12, &sent(None)).last(), Some(&None));
        assert_eq!(live.run(ME, 20, &software), [None]);
        live.causes.live_ended(ME);
        assert_eq!(
            live.run(ME, 12, &software).last(),
            Some(&Some(LiveHint::Encoder))
        );
    }

    #[test]
    fn software_by_choice_or_without_such_hardware_is_no_failure() {
        let software = Flow {
            encoder_hardware: Some(false),
            ..sent(None)
        };
        let mut chosen = Watching::new();
        chosen.settings.video.software = true;
        assert_eq!(chosen.run(ME, 20, &software), [None]);
        let mut none = Watching::new();
        none.hardware = HardwareVideo::default();
        assert_eq!(none.run(ME, 20, &software), [None]);
        let vp8 = Flow {
            codec: Some("VP8".into()),
            ..software
        };
        assert_eq!(Watching::new().run(ME, 20, &vp8), [None]);
    }

    #[test]
    fn the_own_connection_is_blamed_only_for_freezes_with_loss() {
        assert_eq!(Watching::new().run(MIA, 20, &received(true, 0.0)), [None]);
        assert_eq!(Watching::new().run(MIA, 20, &received(false, 0.08)), [None]);
        let bad = received(true, 0.08);
        let mut live = Watching::new();
        assert_eq!(live.run(MIA, 12, &bad), [None, Some(LiveHint::Download)]);
        // Freezes and losses that take turns are one burst.
        let mut live = Watching::new();
        for _ in 0..6 {
            live.run(MIA, 1, &received(true, 0.0));
            live.run(MIA, 1, &received(false, 0.05));
        }
        assert_eq!(live.causes.hint(MIA), Some(LiveHint::Download));
    }

    #[test]
    fn a_closed_hint_gives_way_to_the_next_until_the_live_ends() {
        let mut live = Watching::new();
        live.causes.set_owner_limit(MIA, Some(LiveLimit::Bw));
        assert_eq!(live.causes.hint(MIA), Some(LiveHint::OwnerUpload));
        live.run(MIA, 12, &received(true, 0.08));
        assert_eq!(live.causes.hint(MIA), Some(LiveHint::Download));
        live.causes.close(MIA, LiveHint::Download);
        assert_eq!(live.causes.hint(MIA), Some(LiveHint::OwnerUpload));
        live.causes.close(MIA, LiveHint::OwnerUpload);
        assert_eq!(live.causes.hint(MIA), None);
        // Not watched for a while: what was closed stays closed.
        live.causes.follow(None, &HashMap::new(), live.now);
        assert_eq!(live.run(MIA, 20, &received(true, 0.08)), [None]);
        live.causes.live_ended(MIA);
        live.causes.set_owner_limit(MIA, Some(LiveLimit::Cpu));
        assert_eq!(live.causes.hint(MIA), Some(LiveHint::OwnerCpu));
    }
}
