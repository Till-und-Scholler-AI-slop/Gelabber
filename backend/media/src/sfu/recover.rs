//! GEL-489: a viewer stepped down by download loss gets its top layer back.
//!
//! mediasoup (0.33.2) moves a viewer to a smaller simulcast layer when its
//! download loses packets, and its estimate for the viewer's transport then
//! stays below the next layer for good. Two caps hold it (`BWE/`), read from
//! the source and measured (GEL-489's scenario):
//!
//! - The loss-based controller stays in its loss-limited state, where its
//!   estimate grows to at most 1.5 times the acknowledged bitrate
//!   (`LossBasedController.cpp`, `bitrateRampupUpperBoundFactor`). It leaves
//!   that state only once its estimate reaches the delay-based one, which
//!   is capped at 1.5 times the acknowledged bitrate plus 10 kbit/s
//!   (`AimdRateControl.cpp`). An SFU sends no more than the layer it
//!   forwards, so the acknowledged bitrate does not grow, and the two never
//!   meet.
//! - Nothing probes for more. The sender sends about two thirds of the
//!   estimate, above the 65 % under which it counts as not filling the link
//!   and gets a probe every 5 s (`AlrDetector.cpp`, `ProbeController.cpp`).
//!   The desired bitrate does not grow either, which would ask for a probe
//!   too. A probe from the loss-limited state is capped at 1.5 times the
//!   estimate (`lossLimitedProbeScale`) and does not lift the loss-based
//!   cap.
//!
//! Layer 1 of a busy screen costs about 0.5 Mbit/s and its top layer about
//! 2.8. In a recorded run the estimate stood at 0.89 Mbit/s from the step
//! down to the end of the scenario's 60 s window, with almost no probes.
//!
//! So the SFU probes such a transport itself, with what mediasoup's API
//! offers. It caps the transport's maximum outgoing bitrate at its current
//! estimate: the loss-based controller is no longer below the maximum, so it
//! leaves its loss-limited state without lowering the estimate. A second
//! later it lifts the cap again, and the higher maximum makes mediasoup probe
//! up to twice the desired bitrate (`ProbeController::SetBitrates`). A link
//! that carries more raises the estimate with that probe, and mediasoup
//! moves the viewer up; one that does not leaves the estimate where it was.
//!
//! A transport gets such a probe only while one of its consumers forwards a
//! lower spatial layer than it could, its producer sending a higher one: 5 s
//! after it stepped down, then after 10, 20, 40 s and so on, at most every
//! two minutes, until it has stayed on its top layer for 30 s.
use super::*;
use mediasoup::consumer::ConsumerType;

/// How often the SFU looks at the viewer transports.
const TICK: Duration = Duration::from_secs(1);
/// How long a transport stays below before its first probe.
const FIRST_WAIT: Duration = Duration::from_secs(5);
/// The wait after the first probe; each probe doubles it.
const FIRST_BACKOFF: Duration = Duration::from_secs(10);
const MAX_BACKOFF: Duration = Duration::from_secs(120);
/// On its top layers this long, a transport starts over at `FIRST_BACKOFF`.
const STEADY: Duration = Duration::from_secs(30);
/// How long the cap holds: long enough for several rounds of the browser's
/// transport-cc feedback, each of which updates the loss-based controller.
const HOLD: Duration = Duration::from_secs(1);

/// Whether a consumer forwards a lower spatial layer than it could: below its
/// preferred one, and for simulcast with a higher stream of its producer
/// active (`producer_scores` holds one score per stream). A consumer without
/// a layer yet is GEL-460's case (layers.rs), not this one.
pub(super) fn below_top(
    current: Option<u8>,
    preferred: Option<u8>,
    producer_scores: &[u8],
    simulcast: bool,
) -> bool {
    let (Some(current), Some(preferred)) = (current, preferred) else {
        return false;
    };
    if current >= preferred {
        return false;
    }
    !simulcast
        || producer_scores.iter().enumerate().any(|(stream, score)| {
            stream > usize::from(current) && stream <= usize::from(preferred) && *score > 0
        })
}

/// When one viewer transport gets a probe.
#[derive(Debug)]
pub(super) struct Recovery {
    below_since: Option<Instant>,
    up_since: Option<Instant>,
    next_at: Option<Instant>,
    backoff: Duration,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            below_since: None,
            up_since: None,
            next_at: None,
            backoff: FIRST_BACKOFF,
        }
    }
}
impl Recovery {
    /// Records whether the transport has a consumer below its top layer now;
    /// returns whether it gets a probe.
    pub(super) fn observe(&mut self, below: bool, now: Instant) -> bool {
        if !below {
            self.below_since = None;
            let up = *self.up_since.get_or_insert(now);
            if now.duration_since(up) >= STEADY {
                self.backoff = FIRST_BACKOFF;
                self.next_at = None;
            }
            return false;
        }
        self.up_since = None;
        let since = *self.below_since.get_or_insert(now);
        // A new step down waits FIRST_WAIT, and never less than the backoff.
        let due = self
            .next_at
            .map_or(since + FIRST_WAIT, |next| next.max(since + FIRST_WAIT));
        if now < due {
            return false;
        }
        self.next_at = Some(now + self.backoff);
        self.backoff = (self.backoff * 2).min(MAX_BACKOFF);
        true
    }
}

/// What a probe needs of a viewer transport.
pub(super) trait Probed {
    /// mediasoup's current estimate for it, in bit/s.
    fn estimate(&self) -> impl Future<Output = Option<u64>> + Send;
    /// Sets its maximum outgoing bitrate; 0 lifts it.
    fn cap(&self, bitrate: u64) -> impl Future<Output = Result<(), SfuError>> + Send;
    fn closed(&self) -> bool;
}

/// How a probe ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum ProbeEnd {
    /// Capped and lifted again, after this many failed lifts.
    Lifted(u32),
    /// No estimate to cap at: nothing was changed.
    NoEstimate,
    /// The transport closed before the cap could be lifted.
    Closed,
}

/// Caps `transport` at its estimate, waits `hold`, and lifts the cap again;
/// a failed lift is asked again after each `retry` until it succeeds or the
/// transport closes, since a cap left in place would keep the viewer down
/// for good. A cap whose request failed is lifted all the same: it may have
/// reached the worker.
pub(super) async fn probe<F: Future<Output = ()>>(
    transport: &impl Probed,
    hold: F,
    mut retry: impl FnMut() -> F,
) -> ProbeEnd {
    let Some(estimate) = transport.estimate().await.filter(|e| *e > 0) else {
        return ProbeEnd::NoEstimate;
    };
    let _ = transport.cap(estimate).await;
    hold.await;
    let mut failed = 0;
    loop {
        if transport.closed() {
            return ProbeEnd::Closed;
        }
        if transport.cap(0).await.is_ok() {
            return ProbeEnd::Lifted(failed);
        }
        failed += 1;
        retry().await;
    }
}

/// A viewer transport as `probe` sees it, through its engine's command slots
/// and deadline. It holds the transport weakly: one whose viewer left closes
/// with its last owner, as without a probe, and needs no lift.
struct Viewer {
    engine: Arc<Engine>,
    transport: mediasoup::webrtc_transport::WeakWebRtcTransport,
}
impl Probed for Viewer {
    async fn estimate(&self) -> Option<u64> {
        let t = self.transport.upgrade()?;
        self.engine
            .native(t, |t| async move { t.get_stats().await })
            .await
            .ok()?
            .first()?
            .available_outgoing_bitrate
    }
    async fn cap(&self, bitrate: u64) -> Result<(), SfuError> {
        let t = self.transport.upgrade().ok_or(SfuError::Unavailable)?;
        self.engine
            .native(t, move |t| async move {
                t.set_max_outgoing_bitrate(bitrate).await
            })
            .await
    }
    fn closed(&self) -> bool {
        self.transport.upgrade().is_none_or(|t| t.closed())
    }
}

impl Sfu {
    /// Probes viewer transports kept below their top layer, see the module
    /// docs.
    pub(super) fn recover_layers(weak: Weak<Self>) {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(TICK);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut transports: HashMap<TransportId, Recovery> = HashMap::new();
            let probing: Arc<StdMutex<HashSet<TransportId>>> = Arc::default();
            loop {
                interval.tick().await;
                let Some(sfu) = weak.upgrade() else { break };
                let rooms: Vec<_> = sfu.rooms.lock().await.values().cloned().collect();
                drop(sfu);
                let mut viewers: HashMap<TransportId, (Arc<Engine>, WebRtcTransport, bool)> =
                    HashMap::new();
                for room in rooms {
                    let data = room.data.lock().await;
                    for s in data.peers.values().flat_map(|p| p.consumers.values()) {
                        if !s.valid() || s.consumer.paused() || s.consumer.producer_paused() {
                            continue;
                        }
                        let below = s
                            .consumer
                            .resource
                            .with(|c| {
                                let layered = match c.r#type() {
                                    ConsumerType::Simulcast => Some(true),
                                    ConsumerType::Svc => Some(false),
                                    _ => None,
                                };
                                layered.is_some_and(|simulcast| {
                                    below_top(
                                        c.current_layers().map(|l| l.spatial_layer),
                                        c.preferred_layers().map(|l| l.spatial_layer),
                                        &c.score().producer_scores,
                                        simulcast,
                                    )
                                })
                            })
                            .unwrap_or(false);
                        let transport = s.consumer.transport();
                        viewers
                            .entry(transport.id())
                            .or_insert_with(|| (room.engine.clone(), transport.clone(), false))
                            .2 |= below;
                    }
                }
                transports.retain(|id, _| viewers.contains_key(id));
                let now = Instant::now();
                for (id, (engine, transport, below)) in viewers {
                    let due = transports.entry(id).or_default().observe(below, now);
                    if !due || transport.closed() || !probing.lock().unwrap().insert(id) {
                        continue;
                    }
                    let probing = probing.clone();
                    let transport = transport.downgrade();
                    tokio::spawn(async move {
                        let viewer = Viewer { engine, transport };
                        let end = probe(&viewer, tokio::time::sleep(HOLD), || {
                            tokio::time::sleep(TICK)
                        })
                        .await;
                        match end {
                            ProbeEnd::Lifted(0) | ProbeEnd::NoEstimate | ProbeEnd::Closed => {}
                            ProbeEnd::Lifted(failed) => {
                                warn!(transport = %id, failed, "layer probe: the cap was lifted late");
                            }
                        }
                        tracing::debug!(transport = %id, ?end, "layer probe");
                        probing.lock().unwrap().remove(&id);
                    });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_consumer_is_below_its_top_only_with_a_higher_stream_to_go_to() {
        // Layer 1 of three, all three streams active.
        assert!(below_top(Some(1), Some(2), &[10, 10, 10], true));
        assert!(below_top(Some(0), Some(2), &[10, 10, 10], true));
        // The top stream is not sent (the publisher's upload), the middle is.
        assert!(!below_top(Some(1), Some(2), &[10, 10, 0], true));
        assert!(below_top(Some(0), Some(2), &[10, 10, 0], true));
        // On its top layer, or above a lower preference.
        assert!(!below_top(Some(2), Some(2), &[10, 10, 10], true));
        assert!(!below_top(Some(2), Some(1), &[10, 10, 10], true));
        // No layer yet, or no preference: not this module's case.
        assert!(!below_top(None, Some(2), &[10, 10, 10], true));
        assert!(!below_top(Some(0), None, &[10, 10, 10], true));
        // SVC has one stream for all its layers.
        assert!(below_top(Some(0), Some(2), &[10], false));
        assert!(!below_top(Some(2), Some(2), &[10], false));
    }

    #[test]
    fn a_transport_below_its_top_is_probed_after_a_wait_then_ever_more_rarely() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut r = Recovery::default();
        let probes: Vec<u64> = (0..=400).filter(|s| r.observe(true, at(*s))).collect();
        assert_eq!(probes, [5, 15, 35, 75, 155, 275, 395]);
    }

    #[test]
    fn a_transport_on_its_top_layers_is_never_probed() {
        let start = Instant::now();
        let mut r = Recovery::default();
        assert!((0..=120).all(|s| !r.observe(false, start + Duration::from_secs(s))));
    }

    #[test]
    fn a_short_time_on_top_keeps_the_backoff_and_a_steady_one_resets_it() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut r = Recovery::default();
        assert!(!r.observe(true, at(0)));
        assert!(r.observe(true, at(5)));
        assert!(r.observe(true, at(15)));
        // Up for 10 s, down again: the next probe waits for its backoff (20 s
        // after the last one), not only FIRST_WAIT.
        assert!(!r.observe(false, at(16)));
        assert!(!r.observe(false, at(26)));
        let next: Vec<u64> = (27..=60).filter(|s| r.observe(true, at(*s))).collect();
        assert_eq!(next, [35]);
        // Up for 30 s: it starts over, FIRST_WAIT after the next step down.
        assert!(!r.observe(false, at(61)));
        assert!(!r.observe(false, at(91)));
        let next: Vec<u64> = (92..=120).filter(|s| r.observe(true, at(*s))).collect();
        assert_eq!(next, [97, 107]);
    }

    /// Records the caps it is given; the first `refuse` lifts fail.
    #[derive(Default)]
    struct Fake {
        estimate: Option<u64>,
        caps: StdMutex<Vec<u64>>,
        refuse: StdMutex<u32>,
        closed: AtomicBool,
    }
    impl Probed for Fake {
        async fn estimate(&self) -> Option<u64> {
            self.estimate
        }
        async fn cap(&self, bitrate: u64) -> Result<(), SfuError> {
            self.caps.lock().unwrap().push(bitrate);
            let mut refuse = self.refuse.lock().unwrap();
            if bitrate == 0 && *refuse > 0 {
                *refuse -= 1;
                return Err(SfuError::Unavailable);
            }
            Ok(())
        }
        fn closed(&self) -> bool {
            self.closed.load(Ordering::SeqCst)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_probe_caps_the_transport_at_its_estimate_and_lifts_it_after_the_hold() {
        let fake = Fake {
            estimate: Some(891_517),
            ..Fake::default()
        };
        let started = tokio::time::Instant::now();
        let end = probe(&fake, tokio::time::sleep(HOLD), || tokio::time::sleep(TICK)).await;
        assert_eq!(end, ProbeEnd::Lifted(0));
        assert_eq!(*fake.caps.lock().unwrap(), [891_517, 0]);
        assert_eq!(started.elapsed(), HOLD);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_lift_is_asked_again_until_it_succeeds() {
        let fake = Fake {
            estimate: Some(500_000),
            refuse: StdMutex::new(2),
            ..Fake::default()
        };
        let end = probe(&fake, tokio::time::sleep(HOLD), || tokio::time::sleep(TICK)).await;
        assert_eq!(end, ProbeEnd::Lifted(2));
        assert_eq!(*fake.caps.lock().unwrap(), [500_000, 0, 0, 0]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_closed_transport_ends_the_retries() {
        let fake = Fake {
            estimate: Some(500_000),
            refuse: StdMutex::new(u32::MAX),
            ..Fake::default()
        };
        let mut retries = 0;
        let end = probe(&fake, tokio::time::sleep(HOLD), || {
            retries += 1;
            if retries == 3 {
                fake.closed.store(true, Ordering::SeqCst);
            }
            tokio::time::sleep(TICK)
        })
        .await;
        assert_eq!(end, ProbeEnd::Closed);
        assert_eq!(*fake.caps.lock().unwrap(), [500_000, 0, 0, 0]);
    }

    #[tokio::test(start_paused = true)]
    async fn without_an_estimate_nothing_is_capped() {
        for estimate in [None, Some(0)] {
            let fake = Fake {
                estimate,
                ..Fake::default()
            };
            let end = probe(&fake, tokio::time::sleep(HOLD), || tokio::time::sleep(TICK)).await;
            assert_eq!(end, ProbeEnd::NoEstimate);
            assert!(fake.caps.lock().unwrap().is_empty());
        }
    }
}
