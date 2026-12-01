//! GEL-489: a viewer stepped down by download loss gets its layer back.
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
//! up to twice the transport's total desired bitrate, that of all its
//! consumers (`ProbeController::SetBitrates`). A link that carries more
//! raises the estimate with that probe, and mediasoup moves the viewer up;
//! one that does not leaves the estimate where it was.
//!
//! The cap is the estimate itself, with no margin above it. While
//! loss-limited, the controller holds its best candidate at the current
//! estimate (plus 1 bit/s), so under any higher cap its bounded estimate
//! stays below the maximum and the state does not end (`boundedBitrate <
//! maxBitrate`). An estimate that rose between the status request and the
//! cap is brought down to the cap, by as much as it rose in those few
//! milliseconds. For the second the cap holds, nothing on that transport
//! gets more than the estimate: the viewer's other consumers do not climb
//! during it, and nothing is taken from them.
//!
//! Only a viewer that loss stepped down gets such a probe: a consumer counts
//! once it forwards a lower spatial layer than at the previous look while
//! its score showed loss (`LOSS_WINDOW`; mediasoup's score falls with the
//! packets the viewer reports lost), and until it forwards that layer
//! again. That layer decides only when the consumer counts as recovered;
//! what the probe tries is mediasoup's, as above. A step down without loss
//! in the score (the allocator moving layers, a nudge, an estimate that fell
//! alone) does not count, and neither does a viewer whose link never carried
//! a higher layer. This does not keep out a link that is simply too slow:
//! congestion drops packets as well, so such a viewer counts like one behind
//! a lossy link. Those links are held back by the gate on the score, the
//! backoff after a failed probe and `MAX_PROBES` below, not by the trigger.
//! For simulcast that layer's stream must still be sent (the producer's
//! score for it). An SVC producer has one score for all its layers, so there
//! the layer the consumer forwarded before the loss is the evidence, and
//! `MAX_PROBES` ends the probes should the publisher have stopped sending it
//! since.
//!
//! The first probe comes about 5 s after the step down, then after about 10,
//! 20, 40 s and so on, at most every two minutes and at most `MAX_PROBES`
//! times, until the viewer has stayed up for 30 s. While a consumer's score
//! on the transport shows loss, a due probe waits for a clean one: the link
//! is losing packets now, and a probe's burst would only add to it. This
//! gate is a mitigation, not a known cure. On a link limited to about 1.5
//! times layer 1, one run without it froze for 6.2 s from 3.6 s after a
//! probe sent at a score of 0; the cause is unresolved, as two runs with the
//! gate froze for 4.4 and 5.6 s before any probe. With the gate, the probes
//! of three runs on rate-limited links, on one host, went out at a score of
//! 10. A probe after which a consumer of the transport steps down with loss
//! within `WATCH` made things worse: the loss goes on, or the link could not
//! take the burst. The next one then waits five minutes, doubling up to half
//! an hour. Every wait is jittered by a quarter either way, and each worker
//! starts at most `PROBES_PER_TICK` probes a second, so that viewers who lost
//! their layer at once are not probed in step; the rest come in later
//! seconds.
//!
//! `MEDIA_LAYER_PROBE=off` turns the probes off; the task then only looks.
//! `/metrics` counts the probes started, those that changed nothing, failed
//! and lifted late, and the seconds a due probe waited, by reason
//! (`ProbeCounters`).
use super::*;
use mediasoup::consumer::{ConsumerScore, ConsumerType};
use std::hash::Hash;

/// How often the SFU looks at the viewer transports.
const TICK: Duration = Duration::from_secs(1);
/// How long a transport stays below before its first probe.
const FIRST_WAIT: Duration = Duration::from_secs(5);
/// The wait after the first probe; each probe doubles it.
const FIRST_BACKOFF: Duration = Duration::from_secs(10);
const MAX_BACKOFF: Duration = Duration::from_secs(120);
/// Back on its layers this long, a transport starts over.
const STEADY: Duration = Duration::from_secs(30);
/// How long the cap holds: long enough for several rounds of the browser's
/// transport-cc feedback, each of which updates the loss-based controller.
const HOLD: Duration = Duration::from_secs(1);
/// A step down counts as caused by loss when the consumer's score is below
/// `CLEAN_SCORE` this long before or after it. The score is a weighted
/// average of one per receiver report, about one a second for video, and
/// such a report scores below 10 from about 2 % of its packets lost
/// (`RtpStreamSend::UpdateScore`).
const LOSS_WINDOW: Duration = Duration::from_secs(5);
const CLEAN_SCORE: u8 = 10;
/// A consumer of the transport that steps down with loss this soon after
/// a probe started makes it a failed probe.
const WATCH: Duration = Duration::from_secs(15);
/// The wait after a failed probe; each further one doubles it.
const FAILED_BACKOFF: Duration = Duration::from_secs(300);
const MAX_FAILED_BACKOFF: Duration = Duration::from_secs(1800);
/// Probes for one transport until it has been back up for `STEADY`.
const MAX_PROBES: u32 = 8;
/// Probes each worker starts per tick; due ones beyond it wait their turn.
/// A probe takes a command slot for its status request and for each cap,
/// out of the worker's 256 that joins need too.
const PROBES_PER_TICK: usize = 16;
/// Every wait is up to this many percent shorter or longer, at random.
const JITTER_PERCENT: u32 = 25;

/// `wait`, shorter or longer by up to `JITTER_PERCENT` as `random` (0 to 1)
/// says.
pub(super) fn jittered(wait: Duration, random: f64) -> Duration {
    let spread = f64::from(JITTER_PERCENT) / 100.0;
    wait.mul_f64(1.0 - spread + 2.0 * spread * random.clamp(0.0, 1.0))
}

/// A number from 0 to 1 for `jittered`.
fn random() -> f64 {
    Uuid::new_v4().as_u64_pair().0 as f64 / u64::MAX as f64
}

/// One consumer's layers from look to look: whether loss stepped it down,
/// and from which layer.
#[derive(Debug, Default)]
pub(super) struct LayerWatch {
    layer: Option<u8>,
    score: Option<u8>,
    lossy_at: Option<Instant>,
    down: Option<Down>,
    /// Its last step down, until a score showing loss reports it.
    step: Option<Instant>,
}
#[derive(Debug, Clone, Copy)]
struct Down {
    /// The layer it forwarded before it stepped down.
    from: u8,
    at: Instant,
    /// Its score showed loss within `LOSS_WINDOW` of a step.
    lossy: bool,
}
impl LayerWatch {
    /// One look: the spatial layer the consumer forwards and its score.
    /// Returns whether this look first sees a step down together with loss in
    /// its score, within `LOSS_WINDOW` of each other: once per such step,
    /// on the look of the step or up to `LOSS_WINDOW` later, as the score
    /// lags. A step without loss (the allocator moving layers, a nudge) is
    /// never reported.
    pub(super) fn observe(&mut self, current: Option<u8>, score: u8, now: Instant) -> bool {
        self.score = Some(score);
        if score < CLEAN_SCORE {
            self.lossy_at = Some(now);
        }
        let lossy = self
            .lossy_at
            .is_some_and(|at| now.duration_since(at) <= LOSS_WINDOW);
        let stepped = match (self.layer, current) {
            (Some(previous), Some(current)) if current < previous => Some(previous),
            _ => None,
        };
        if let Some(previous) = stepped {
            self.step = Some(now);
            let down = self.down;
            self.down = Some(Down {
                from: down.map_or(previous, |d| d.from.max(previous)),
                at: now,
                lossy: lossy || down.is_some_and(|d| d.lossy),
            });
        } else if let Some(down) = &mut self.down
            && lossy
            && now.duration_since(down.at) <= LOSS_WINDOW
        {
            // The score lags the step: its reports come once a second.
            down.lossy = true;
        }
        if let (Some(down), Some(current)) = (self.down, current)
            && current >= down.from
        {
            self.down = None;
        }
        self.layer = current;
        lossy
            && self
                .step
                .take_if(|at| now.duration_since(*at) <= LOSS_WINDOW)
                .is_some()
    }
    /// Whether its score shows loss now.
    pub(super) fn losing(&self) -> bool {
        self.score.is_some_and(|s| s < CLEAN_SCORE)
    }
    /// Whether it forwards a lower layer than it had before loss stepped it
    /// down, and (simulcast) its producer still sends a stream up to that
    /// layer: `producer_scores` holds one score per stream.
    pub(super) fn below(&self, producer_scores: &[u8], simulcast: bool) -> bool {
        let (Some(down), Some(current)) = (self.down, self.layer) else {
            return false;
        };
        if !down.lossy || current >= down.from {
            return false;
        }
        !simulcast
            || producer_scores.iter().enumerate().any(|(stream, score)| {
                stream > usize::from(current) && stream <= usize::from(down.from) && *score > 0
            })
    }
}

/// What one tick sees of one consumer.
#[derive(Debug, Clone)]
pub(super) struct Seen<E, T, C> {
    pub engine: E,
    pub transport: T,
    pub consumer: C,
    /// Simulcast (true) or SVC (false) video; `None` for one stream.
    pub layered: Option<bool>,
    /// Valid, and neither it nor its producer paused.
    pub active: bool,
    pub current: Option<u8>,
    pub score: u8,
    pub producer_scores: Vec<u8>,
}
impl<E, T, C> Seen<E, T, C> {
    /// One consumer as mediasoup reports it. `score.score` is the consumer's
    /// own stream, from the viewer's receiver reports: the loss on the way to
    /// the viewer. `producer_score` is the publisher's upload, not this.
    pub(super) fn new(
        engine: E,
        transport: T,
        consumer: C,
        r#type: ConsumerType,
        current: Option<u8>,
        score: ConsumerScore,
        active: bool,
    ) -> Self {
        Self {
            engine,
            transport,
            consumer,
            layered: match r#type {
                ConsumerType::Simulcast => Some(true),
                ConsumerType::Svc => Some(false),
                _ => None,
            },
            active,
            current,
            score: score.score,
            producer_scores: score.producer_scores,
        }
    }
}

/// What one tick sees of one viewer transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Look<E> {
    pub engine: E,
    /// One of its consumers is below the layer loss took from it.
    pub below: bool,
    /// One of its consumers stepped down with loss in its score
    /// (`LayerWatch::observe`), first seen this tick.
    pub lost_layer: bool,
    /// One of its consumers' scores shows loss now.
    pub losing: bool,
}

/// Updates each consumer's `LayerWatch` and sums them up per transport.
/// Every transport with a consumer is listed; paused consumers and those
/// with one stream (audio) never count, and a consumer not watched this
/// tick loses its watch.
pub(super) fn look<E: Copy, T: Copy + Eq + Hash, C: Copy + Eq + Hash>(
    watches: &mut HashMap<C, LayerWatch>,
    seen: impl IntoIterator<Item = Seen<E, T, C>>,
    now: Instant,
) -> HashMap<T, Look<E>> {
    let mut looks: HashMap<T, Look<E>> = HashMap::new();
    let mut watched = HashSet::new();
    for s in seen {
        let entry = looks.entry(s.transport).or_insert(Look {
            engine: s.engine,
            below: false,
            lost_layer: false,
            losing: false,
        });
        let (Some(simulcast), true) = (s.layered, s.active) else {
            continue;
        };
        watched.insert(s.consumer);
        let watch = watches.entry(s.consumer).or_default();
        entry.lost_layer |= watch.observe(s.current, s.score, now);
        entry.below |= watch.below(&s.producer_scores, simulcast);
        entry.losing |= watch.losing();
    }
    watches.retain(|c, _| watched.contains(c));
    looks
}

/// When one viewer transport gets a probe.
#[derive(Debug)]
pub(super) struct Recovery {
    below_since: Option<Instant>,
    first_wait: Duration,
    up_since: Option<Instant>,
    next_at: Option<Instant>,
    backoff: Duration,
    /// The last probe, while a step down would still be its failure.
    probed_at: Option<Instant>,
    failures: u32,
    probes: u32,
    losing: bool,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            below_since: None,
            first_wait: FIRST_WAIT,
            up_since: None,
            next_at: None,
            backoff: FIRST_BACKOFF,
            probed_at: None,
            failures: 0,
            probes: 0,
            losing: false,
        }
    }
}
impl Recovery {
    /// Records one tick's look; `random` (0 to 1) jitters a wait it sets.
    /// Returns whether that look failed the last probe.
    pub(super) fn observe<E>(&mut self, look: Look<E>, now: Instant, random: f64) -> bool {
        let mut failed = false;
        self.losing = look.losing;
        if let Some(at) = self.probed_at {
            if now.duration_since(at) > WATCH {
                self.probed_at = None;
            } else if look.lost_layer {
                self.probed_at = None;
                self.failures += 1;
                let wait = FAILED_BACKOFF
                    .saturating_mul(1 << (self.failures - 1).min(16))
                    .min(MAX_FAILED_BACKOFF);
                self.next_at = Some(at + jittered(wait, random));
                failed = true;
            }
        }
        if !look.below {
            self.below_since = None;
            let up = *self.up_since.get_or_insert(now);
            if now.duration_since(up) >= STEADY && self.probed_at.is_none() {
                *self = Self {
                    up_since: Some(up),
                    losing: look.losing,
                    ..Self::default()
                };
            }
            return failed;
        }
        self.up_since = None;
        if self.below_since.is_none() {
            self.below_since = Some(now);
            self.first_wait = jittered(FIRST_WAIT, random);
        }
        failed
    }
    /// Whether it is due for a probe, and since when. One whose link loses
    /// packets now waits: a probe would only add to the loss.
    pub(super) fn due(&self, now: Instant) -> Due {
        let Some(since) = self.below_since else {
            return Due::No;
        };
        if self.probes >= MAX_PROBES {
            return Due::Waits(Wait::MaxProbes);
        }
        // A new step down waits the first wait, and never less than the
        // backoff.
        let first = since + self.first_wait;
        let due = self.next_at.map_or(first, |next| next.max(first));
        match (now >= due, self.losing) {
            (false, _) => Due::No,
            (true, true) => Due::Waits(Wait::Losing),
            (true, false) => Due::Now(due),
        }
    }
    /// Records a probe started now.
    pub(super) fn started(&mut self, now: Instant, random: f64) {
        self.probes += 1;
        self.probed_at = Some(now);
        self.next_at = Some(now + jittered(self.backoff, random));
        self.backoff = (self.backoff * 2).min(MAX_BACKOFF);
    }
    /// Records that the probe started last changed nothing (`ProbeEnd::
    /// NoEstimate`): it does not count towards `MAX_PROBES`, and a step down
    /// after it is not its failure. Its wait stands, so that a transport
    /// without an estimate is not asked again every second.
    pub(super) fn not_started(&mut self) {
        self.probes = self.probes.saturating_sub(1);
        self.probed_at = None;
    }
}

/// `Recovery::due`'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Due {
    No,
    /// Due since then.
    Now(Instant),
    Waits(Wait),
}

/// Why a transport below its layer goes without a probe this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Wait {
    /// A consumer's score shows loss now.
    Losing,
    /// Its worker started `PROBES_PER_TICK` this tick already.
    Limit,
    /// It had its `MAX_PROBES`.
    MaxProbes,
    /// `MEDIA_LAYER_PROBE` is off.
    Off,
}
impl Wait {
    const ALL: [Wait; 4] = [Wait::Losing, Wait::Limit, Wait::MaxProbes, Wait::Off];
    fn label(self) -> &'static str {
        match self {
            Wait::Losing => "losing",
            Wait::Limit => "limit",
            Wait::MaxProbes => "max_probes",
            Wait::Off => "off",
        }
    }
}

/// One tick's choice.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan<E, T> {
    /// Transports to probe now, with their engines.
    pub probe: Vec<(E, T)>,
    /// Transports whose last probe this tick's look failed.
    pub failed: Vec<T>,
    /// One entry per transport below its layer that goes without a probe
    /// this tick although it would otherwise get one, or that had its
    /// `MAX_PROBES`.
    pub waits: Vec<Wait>,
}

/// Feeds one tick's `looks` to each transport's `Recovery` and picks the
/// transports to probe: due, not being probed, the longest due first, at
/// most `PROBES_PER_TICK` per engine. Those not picked stay due. With
/// `enabled` false (`MEDIA_LAYER_PROBE=off`) it picks none. `not_started`
/// lists the transports whose probe changed nothing since the last tick.
pub(super) fn plan<E: Copy + Eq + Hash, T: Copy + Eq + Hash>(
    recoveries: &mut HashMap<T, Recovery>,
    looks: &HashMap<T, Look<E>>,
    probing: &HashSet<T>,
    now: Instant,
    enabled: bool,
    not_started: &[T],
    mut random: impl FnMut() -> f64,
) -> Plan<E, T> {
    recoveries.retain(|id, _| looks.contains_key(id));
    for id in not_started {
        if let Some(recovery) = recoveries.get_mut(id) {
            recovery.not_started();
        }
    }
    let mut plan = Plan {
        probe: Vec::new(),
        failed: Vec::new(),
        waits: Vec::new(),
    };
    let mut due = Vec::new();
    for (id, look) in looks {
        let recovery = recoveries.entry(*id).or_default();
        if recovery.observe(*look, now, random()) {
            plan.failed.push(*id);
        }
        match recovery.due(now) {
            Due::Now(_) if !enabled => plan.waits.push(Wait::Off),
            Due::Now(since) if !probing.contains(id) => due.push((since, look.engine, *id)),
            Due::Waits(wait) => plan.waits.push(wait),
            Due::Now(_) | Due::No => {}
        }
    }
    due.sort_by_key(|(since, _, _)| *since);
    let mut started: HashMap<E, usize> = HashMap::new();
    for (_, engine, id) in due {
        let count = started.entry(engine).or_default();
        if *count == PROBES_PER_TICK {
            plan.waits.push(Wait::Limit);
            continue;
        }
        *count += 1;
        if let Some(recovery) = recoveries.get_mut(&id) {
            recovery.started(now, random());
        }
        plan.probe.push((engine, id));
    }
    plan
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

/// Caps `transport` at its estimate, waits `hold` from the cap on, and lifts
/// the cap again;
/// a failed lift is asked again after each `retry` until it succeeds or the
/// transport closes, since a cap left in place would keep the viewer down
/// for good. A cap whose request failed is lifted all the same: it may have
/// reached the worker.
pub(super) async fn probe<F: Future<Output = ()>>(
    transport: &impl Probed,
    hold: impl FnOnce() -> F,
    mut retry: impl FnMut() -> F,
) -> ProbeEnd {
    let Some(estimate) = transport.estimate().await.filter(|e| *e > 0) else {
        return ProbeEnd::NoEstimate;
    };
    let _ = transport.cap(estimate).await;
    hold().await;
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

/// Marks a transport as being probed until dropped, also when its probe
/// task panics: a mark left behind would keep it from ever being probed
/// again.
pub(super) struct Probing<T: Eq + Hash> {
    set: Arc<StdMutex<HashSet<T>>>,
    id: T,
}
impl<T: Eq + Hash + Copy> Probing<T> {
    /// `None` when `id` is being probed already.
    pub(super) fn start(set: &Arc<StdMutex<HashSet<T>>>, id: T) -> Option<Self> {
        let inserted = set
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id);
        inserted.then(|| Self {
            set: set.clone(),
            id,
        })
    }
}
impl<T: Eq + Hash> Drop for Probing<T> {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.id);
    }
}

/// A viewer transport as `probe` sees it, through its engine's command slots
/// and deadline. It holds the transport weakly: one whose viewer left closes
/// with its last owner, as without a probe, and needs no lift.
pub(super) struct ViewerTransport {
    pub engine: Arc<Engine>,
    pub transport: mediasoup::webrtc_transport::WeakWebRtcTransport,
}
impl Probed for ViewerTransport {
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

/// What the probes did, for `/metrics` (`Sfu::metrics_text`).
#[derive(Debug, Default)]
pub(super) struct ProbeCounters {
    /// Probes that capped a transport (the cap was asked for).
    started: AtomicU64,
    /// Due probes that changed nothing: no estimate to cap at.
    not_started: AtomicU64,
    /// Probes after which a consumer stepped down with loss within `WATCH`.
    failed: AtomicU64,
    /// Probes whose lift failed at first and was asked again.
    lifted_late: AtomicU64,
    /// Per `Wait`, in `Wait::ALL`'s order: one per transport and tick.
    waits: [AtomicU64; 4],
}
impl ProbeCounters {
    /// Counts one tick's failed probes and waits.
    pub(super) fn planned<E, T>(&self, plan: &Plan<E, T>) {
        self.failed
            .fetch_add(plan.failed.len() as u64, Ordering::Relaxed);
        for wait in &plan.waits {
            let i = Wait::ALL.iter().position(|w| w == wait).unwrap_or(0);
            self.waits[i].fetch_add(1, Ordering::Relaxed);
        }
    }
    /// Counts how one probe ended.
    pub(super) fn ended(&self, end: &ProbeEnd) {
        let counter = match end {
            ProbeEnd::NoEstimate => &self.not_started,
            ProbeEnd::Lifted(_) | ProbeEnd::Closed => &self.started,
        };
        counter.fetch_add(1, Ordering::Relaxed);
        if matches!(end, ProbeEnd::Lifted(failed) if *failed > 0) {
            self.lifted_late.fetch_add(1, Ordering::Relaxed);
        }
    }
    pub(super) fn metrics_text(&self) -> String {
        let mut text = String::new();
        for (name, help, counter) in [
            (
                "gelabber_media_layer_probes_started_total",
                "Layer probes (GEL-489) that capped a viewer transport at its estimate.",
                &self.started,
            ),
            (
                "gelabber_media_layer_probes_not_started_total",
                "Due layer probes that changed nothing, for want of an estimate; they do not count towards a transport's 8.",
                &self.not_started,
            ),
            (
                "gelabber_media_layer_probes_failed_total",
                "Layer probes after which a consumer of the transport stepped down with loss within 15 s.",
                &self.failed,
            ),
            (
                "gelabber_media_layer_probes_lifted_late_total",
                "Layer probes whose cap could not be lifted at first and was lifted on a retry.",
                &self.lifted_late,
            ),
        ] {
            text.push_str(&format!(
                "# HELP {name} {help}\n# TYPE {name} counter\n{name} {}\n",
                counter.load(Ordering::Relaxed)
            ));
        }
        text.push_str("# HELP gelabber_media_layer_probe_waits_total Seconds a viewer transport below its layer went without a layer probe it would otherwise get, per transport: losing (its score shows loss now), limit (its worker started 16 that second), max_probes (it had its 8), off (MEDIA_LAYER_PROBE=off).\n# TYPE gelabber_media_layer_probe_waits_total counter\n");
        for (wait, counter) in Wait::ALL.iter().zip(&self.waits) {
            text.push_str(&format!(
                "gelabber_media_layer_probe_waits_total{{reason=\"{}\"}} {}\n",
                wait.label(),
                counter.load(Ordering::Relaxed)
            ));
        }
        text
    }
}

impl Sfu {
    /// Probes viewer transports that loss kept below their layer, see the
    /// module docs. With `enabled` false (`MEDIA_LAYER_PROBE=off`) it only
    /// looks, and counts the probes it would start as waits.
    pub(super) fn recover_layers(weak: Weak<Self>, enabled: bool, counters: Arc<ProbeCounters>) {
        if !enabled {
            info!("layer probe off (MEDIA_LAYER_PROBE=off)");
        }
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(TICK);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut watches: HashMap<ConsumerId, LayerWatch> = HashMap::new();
            let mut recoveries: HashMap<TransportId, Recovery> = HashMap::new();
            let probing: Arc<StdMutex<HashSet<TransportId>>> = Arc::default();
            let (unstarted_tx, mut unstarted_rx) = mpsc::unbounded_channel();
            loop {
                interval.tick().await;
                let Some(sfu) = weak.upgrade() else { break };
                let rooms: Vec<_> = sfu.rooms.lock().await.values().cloned().collect();
                drop(sfu);
                let mut seen = Vec::new();
                let mut handles: HashMap<TransportId, (Arc<Engine>, WebRtcTransport)> =
                    HashMap::new();
                for room in rooms {
                    let data = room.data.lock().await;
                    for s in data.peers.values().flat_map(|p| p.consumers.values()) {
                        let transport = s.consumer.transport();
                        handles
                            .entry(transport.id())
                            .or_insert_with(|| (room.engine.clone(), transport.clone()));
                        let Some((r#type, current, score)) = s.consumer.resource.with(|c| {
                            (
                                c.r#type(),
                                c.current_layers().map(|l| l.spatial_layer),
                                c.score(),
                            )
                        }) else {
                            continue;
                        };
                        seen.push(Seen::new(
                            room.engine.slot,
                            transport.id(),
                            s.consumer.id(),
                            r#type,
                            current,
                            score,
                            s.valid() && !s.consumer.paused() && !s.consumer.producer_paused(),
                        ));
                    }
                }
                let mut not_started = Vec::new();
                while let Ok(id) = unstarted_rx.try_recv() {
                    not_started.push(id);
                }
                let now = Instant::now();
                let looks = look(&mut watches, seen, now);
                let plan = {
                    let probing = probing
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    plan(
                        &mut recoveries,
                        &looks,
                        &probing,
                        now,
                        enabled,
                        &not_started,
                        random,
                    )
                };
                counters.planned(&plan);
                for id in &plan.failed {
                    tracing::debug!(transport = %id, "layer probe: a consumer stepped down with loss after it");
                }
                for (_, id) in plan.probe {
                    let Some((engine, transport)) = handles.remove(&id) else {
                        continue;
                    };
                    if transport.closed() {
                        continue;
                    }
                    let Some(guard) = Probing::start(&probing, id) else {
                        continue;
                    };
                    let transport = transport.downgrade();
                    let counters = counters.clone();
                    let unstarted = unstarted_tx.clone();
                    tokio::spawn(async move {
                        let _guard = guard;
                        let viewer = ViewerTransport { engine, transport };
                        let end = probe(
                            &viewer,
                            || tokio::time::sleep(HOLD),
                            || tokio::time::sleep(TICK),
                        )
                        .await;
                        counters.ended(&end);
                        match end {
                            ProbeEnd::NoEstimate => {
                                let _ = unstarted.send(id);
                            }
                            ProbeEnd::Lifted(0) | ProbeEnd::Closed => {}
                            ProbeEnd::Lifted(failed) => {
                                warn!(transport = %id, failed, "layer probe: the cap was lifted late");
                            }
                        }
                        tracing::debug!(transport = %id, ?end, "layer probe");
                    });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(start: Instant, s: u64) -> Instant {
        start + Duration::from_secs(s)
    }

    /// A watch that saw layer 2 with a clean score, then `current` with
    /// `score` a second later.
    fn stepped(current: u8, score: u8) -> (LayerWatch, Instant) {
        let start = Instant::now();
        let mut w = LayerWatch::default();
        assert!(!w.observe(Some(2), 10, start));
        w.observe(Some(current), score, secs(start, 1));
        (w, start)
    }

    #[test]
    fn a_step_down_while_the_score_shows_loss_counts() {
        let (w, _) = stepped(1, 7);
        assert!(w.below(&[10, 10, 10], true));
        assert!(w.below(&[10], false));
    }

    #[test]
    fn a_step_down_without_loss_does_not_count() {
        // Bandwidth alone: the score stays clean around the step.
        let (mut w, start) = stepped(1, 10);
        assert!(!w.below(&[10, 10, 10], true));
        for s in 2..=20 {
            w.observe(Some(1), 10, secs(start, s));
        }
        assert!(!w.below(&[10, 10, 10], true));
    }

    #[test]
    fn a_score_that_shows_the_loss_a_little_later_counts() {
        let (mut w, start) = stepped(1, 10);
        w.observe(Some(1), 8, secs(start, 3));
        assert!(w.below(&[10, 10, 10], true));
    }

    #[test]
    fn a_score_that_shows_loss_long_after_the_step_does_not_count() {
        let (mut w, start) = stepped(1, 10);
        for s in 2..=6 {
            w.observe(Some(1), 10, secs(start, s));
        }
        w.observe(Some(1), 8, secs(start, 7));
        assert!(!w.below(&[10, 10, 10], true));
    }

    #[test]
    fn a_viewer_that_never_had_a_higher_layer_never_counts() {
        // A camera grid or a slow link: on layer 0 from the start, with loss.
        let start = Instant::now();
        let mut w = LayerWatch::default();
        for s in 0..60 {
            w.observe(Some(0), 6, secs(start, s));
        }
        assert!(!w.below(&[10, 10, 10], true));
    }

    #[test]
    fn it_counts_until_it_has_its_layer_back() {
        let (mut w, start) = stepped(0, 5);
        assert!(w.below(&[10, 10, 10], true));
        // Layer 1 is not the layer it had.
        w.observe(Some(1), 9, secs(start, 2));
        assert!(w.below(&[10, 10, 10], true));
        w.observe(Some(2), 9, secs(start, 3));
        assert!(!w.below(&[10, 10, 10], true));
        // Up again, later down without loss: not counted.
        for s in 4..12 {
            w.observe(Some(2), 10, secs(start, s));
        }
        w.observe(Some(1), 10, secs(start, 12));
        assert!(!w.below(&[10, 10, 10], true));
    }

    #[test]
    fn it_counts_only_while_the_producer_sends_a_stream_to_go_back_to() {
        let (w, _) = stepped(0, 5);
        // The top stream is not sent (the publisher's upload), the middle is.
        assert!(w.below(&[10, 10, 0], true));
        assert!(!w.below(&[10, 0, 0], true));
        let (w, _) = stepped(1, 5);
        assert!(!w.below(&[10, 10, 0], true));
    }

    #[test]
    fn a_consumer_without_a_layer_does_not_step() {
        let start = Instant::now();
        let mut w = LayerWatch::default();
        w.observe(Some(2), 10, start);
        assert!(!w.observe(None, 5, secs(start, 1)));
        assert!(!w.observe(Some(0), 5, secs(start, 2)));
        assert!(!w.below(&[10, 10, 10], true));
    }

    fn seen(transport: u32, consumer: u32, current: u8, score: u8) -> Seen<u8, u32, u32> {
        Seen {
            engine: 0,
            transport,
            consumer,
            layered: Some(true),
            active: true,
            current: Some(current),
            score,
            producer_scores: vec![10, 10, 10],
        }
    }

    #[test]
    fn one_consumer_that_loss_stepped_down_makes_its_transport_below() {
        let start = Instant::now();
        let mut watches = HashMap::new();
        let first = [seen(1, 10, 2, 10), seen(1, 11, 2, 10), seen(2, 20, 2, 10)];
        let looks = look(&mut watches, first, start);
        assert!(looks.values().all(|l| !l.below && !l.lost_layer));
        // Consumer 10 loses its layer to loss; 20 to bandwidth alone.
        let second = [seen(1, 10, 1, 6), seen(1, 11, 2, 10), seen(2, 20, 1, 10)];
        let looks = look(&mut watches, second, secs(start, 1));
        assert_eq!(
            looks[&1],
            Look {
                engine: 0,
                below: true,
                lost_layer: true,
                losing: true
            }
        );
        // A step without loss is not reported: it is no probe's failure.
        assert_eq!(
            looks[&2],
            Look {
                engine: 0,
                below: false,
                lost_layer: false,
                losing: false
            }
        );
    }

    #[test]
    fn paused_and_single_stream_consumers_are_skipped_and_their_watch_dropped() {
        let start = Instant::now();
        let mut watches = HashMap::new();
        look(&mut watches, [seen(1, 10, 2, 10)], start);
        let paused = Seen {
            active: false,
            ..seen(1, 10, 0, 3)
        };
        let audio = Seen {
            layered: None,
            current: None,
            ..seen(2, 20, 0, 3)
        };
        let looks = look(&mut watches, [paused, audio], secs(start, 1));
        assert!(looks.values().all(|l| !l.below && !l.lost_layer));
        assert!(watches.is_empty());
        // Every transport with a consumer is listed, and only those.
        let mut ids: Vec<_> = looks.keys().copied().collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 2]);
    }

    const BELOW: Look<u8> = Look {
        engine: 0,
        below: true,
        lost_layer: false,
        losing: false,
    };
    const UP: Look<u8> = Look {
        below: false,
        ..BELOW
    };
    const STEPPED: Look<u8> = Look {
        lost_layer: true,
        ..BELOW
    };
    const LOSING: Look<u8> = Look {
        losing: true,
        ..BELOW
    };

    /// The seconds from `from` to `to` at which `r`, below all along, is
    /// probed.
    fn probes(r: &mut Recovery, start: Instant, from: u64, to: u64, random: f64) -> Vec<u64> {
        (from..=to)
            .filter(|s| {
                let now = secs(start, *s);
                r.observe(BELOW, now, random);
                let due = matches!(r.due(now), Due::Now(_));
                if due {
                    r.started(now, random);
                }
                due
            })
            .collect()
    }

    #[test]
    fn a_transport_below_is_probed_after_a_wait_then_ever_more_rarely_and_at_most_max_probes_times()
    {
        let start = Instant::now();
        let mut r = Recovery::default();
        // A random 0.5 leaves every wait as it is.
        let probes = probes(&mut r, start, 0, 2000, 0.5);
        assert_eq!(probes, [5, 15, 35, 75, 155, 275, 395, 515]);
        assert_eq!(probes.len(), MAX_PROBES as usize);
        assert_eq!(r.due(secs(start, 2001)), Due::Waits(Wait::MaxProbes));
    }

    #[test]
    fn every_wait_stays_within_its_jitter() {
        let start = Instant::now();
        // The shortest waits, then the longest.
        let mut r = Recovery::default();
        assert_eq!(probes(&mut r, start, 0, 40, 0.0), [4, 12, 27]);
        let mut r = Recovery::default();
        assert_eq!(probes(&mut r, start, 0, 60, 1.0), [7, 20, 45]);
        for random in [0.0, 0.3, 0.5, 0.99, 1.0, -1.0, 2.0] {
            let wait = jittered(Duration::from_secs(100), random);
            assert!(wait >= Duration::from_secs(75) && wait <= Duration::from_secs(125));
        }
        assert!((0..1000).all(|_| (0.0..=1.0).contains(&random())));
    }

    #[test]
    fn a_transport_that_is_up_is_never_probed() {
        let start = Instant::now();
        let mut r = Recovery::default();
        for s in 0..=120 {
            r.observe(UP, secs(start, s), 0.5);
            assert_eq!(r.due(secs(start, s)), Due::No);
        }
    }

    #[test]
    fn a_transport_whose_link_loses_packets_now_waits_until_it_does_not() {
        let start = Instant::now();
        let mut r = Recovery::default();
        for s in 0..=20 {
            r.observe(LOSING, secs(start, s), 0.5);
            let due = r.due(secs(start, s));
            if s < 5 {
                assert_eq!(due, Due::No);
            } else {
                assert_eq!(due, Due::Waits(Wait::Losing));
            }
        }
        // Due since the first wait ended, so it is probed at once.
        r.observe(BELOW, secs(start, 21), 0.5);
        assert_eq!(r.due(secs(start, 21)), Due::Now(secs(start, 5)));
    }

    #[test]
    fn a_consumer_whose_score_shows_loss_makes_its_transport_losing() {
        let start = Instant::now();
        let mut watches = HashMap::new();
        let looks = look(&mut watches, [seen(1, 10, 2, 9), seen(2, 20, 2, 10)], start);
        assert!(looks[&1].losing);
        assert!(!looks[&2].losing);
    }

    #[test]
    fn a_short_time_up_keeps_the_backoff_and_a_steady_one_resets_it() {
        let start = Instant::now();
        let mut r = Recovery::default();
        assert_eq!(probes(&mut r, start, 0, 15, 0.5), [5, 15]);
        // Up for 10 s, down again: the next probe waits for its backoff (20 s
        // after the last one), not only the first wait.
        for s in 16..=26 {
            r.observe(UP, secs(start, s), 0.5);
        }
        assert_eq!(probes(&mut r, start, 27, 60, 0.5), [35]);
        // Up for 30 s: it starts over, the first wait after the next step down.
        for s in 61..=91 {
            r.observe(UP, secs(start, s), 0.5);
        }
        assert_eq!(probes(&mut r, start, 92, 120, 0.5), [97, 107]);
    }

    #[test]
    fn a_step_down_soon_after_a_probe_makes_the_next_wait_long() {
        let start = Instant::now();
        let mut r = Recovery::default();
        assert_eq!(probes(&mut r, start, 0, 5, 0.5), [5]);
        // Up after the probe, down again: the loss goes on.
        r.observe(UP, secs(start, 7), 0.5);
        assert!(r.observe(STEPPED, secs(start, 12), 0.5));
        // Five minutes after the probe; after the next failure ten, then 20.
        assert_eq!(probes(&mut r, start, 13, 305, 0.5), [305]);
        assert!(r.observe(STEPPED, secs(start, 306), 0.5));
        assert_eq!(probes(&mut r, start, 307, 905, 0.5), [905]);
        assert!(r.observe(STEPPED, secs(start, 906), 0.5));
        assert_eq!(probes(&mut r, start, 907, 2105, 0.5), [2105]);
        // At most half an hour.
        assert!(r.observe(STEPPED, secs(start, 2106), 0.5));
        assert_eq!(probes(&mut r, start, 2107, 3905, 0.5), [3905]);
    }

    #[test]
    fn a_probe_that_neither_helps_nor_fails_keeps_the_normal_backoff() {
        let start = Instant::now();
        let mut r = Recovery::default();
        assert_eq!(probes(&mut r, start, 0, 5, 0.5), [5]);
        assert!(r.observe(STEPPED, secs(start, 12), 0.5));
        assert_eq!(probes(&mut r, start, 13, 305, 0.5), [305]);
        // No step down after it: the next one 20 s later, as without failures.
        assert_eq!(probes(&mut r, start, 306, 330, 0.5), [325]);
    }

    #[test]
    fn a_step_down_long_after_a_probe_is_not_its_failure() {
        let start = Instant::now();
        let mut r = Recovery::default();
        assert_eq!(probes(&mut r, start, 0, 5, 0.5), [5]);
        for s in 6..=21 {
            r.observe(UP, secs(start, s), 0.5);
        }
        assert!(!r.observe(STEPPED, secs(start, 22), 0.5));
        assert_eq!(probes(&mut r, start, 23, 40, 0.5), [27]);
    }

    fn looks(n: u32, engine: u8) -> HashMap<u32, Look<u8>> {
        (0..n)
            .map(|id| (id + u32::from(engine) * 1000, Look { engine, ..BELOW }))
            .collect()
    }

    #[test]
    fn each_engine_starts_at_most_its_probes_per_tick_and_the_rest_come_later() {
        let start = Instant::now();
        let mut recoveries = HashMap::new();
        let mut all = looks(40, 0);
        all.extend(looks(3, 1));
        let probing = HashSet::new();
        let mut started: Vec<Vec<(u8, u32)>> = Vec::new();
        for s in 0..=8 {
            let plan = plan(
                &mut recoveries,
                &all,
                &probing,
                secs(start, s),
                true,
                &[],
                || 0.5,
            );
            started.push(plan.probe);
        }
        let per_tick: Vec<(usize, usize)> = started
            .iter()
            .map(|p| {
                let on = |e: u8| p.iter().filter(|(engine, _)| *engine == e).count();
                (on(0), on(1))
            })
            .collect();
        assert_eq!(
            per_tick,
            [
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (0, 0),
                (16, 3),
                (16, 0),
                (8, 0),
                (0, 0)
            ]
        );
        // Every transport got exactly one probe.
        let mut ids: Vec<u32> = started.iter().flatten().map(|(_, id)| *id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 43);
        assert_eq!(started.iter().map(Vec::len).sum::<usize>(), 43);
    }

    #[test]
    fn a_transport_being_probed_is_not_probed_again_and_only_listed_ones_are() {
        let start = Instant::now();
        let mut recoveries = HashMap::new();
        let mut all = looks(2, 0);
        all.insert(7, UP);
        let probing = HashSet::from([1]);
        for s in 0..5 {
            plan(
                &mut recoveries,
                &all,
                &probing,
                secs(start, s),
                true,
                &[],
                || 0.5,
            );
        }
        let now = plan(
            &mut recoveries,
            &all,
            &probing,
            secs(start, 5),
            true,
            &[],
            || 0.5,
        );
        assert_eq!(now.probe, [(0, 0)]);
        // Once its probe ended, it gets one too.
        let free = HashSet::new();
        let later = plan(
            &mut recoveries,
            &all,
            &free,
            secs(start, 6),
            true,
            &[],
            || 0.5,
        );
        assert_eq!(later.probe, [(0, 1)]);
        // A transport no longer seen loses its recovery.
        all.remove(&0);
        plan(
            &mut recoveries,
            &all,
            &free,
            secs(start, 7),
            true,
            &[],
            || 0.5,
        );
        assert!(!recoveries.contains_key(&0));
    }

    #[test]
    fn a_failed_probe_is_reported() {
        let start = Instant::now();
        let mut recoveries = HashMap::new();
        let mut all = looks(1, 0);
        let free = HashSet::new();
        for s in 0..=5 {
            plan(
                &mut recoveries,
                &all,
                &free,
                secs(start, s),
                true,
                &[],
                || 0.5,
            );
        }
        all.insert(0, STEPPED);
        let after = plan(
            &mut recoveries,
            &all,
            &free,
            secs(start, 8),
            true,
            &[],
            || 0.5,
        );
        assert_eq!(after.failed, [0]);
        assert!(after.probe.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_panicking_probe_task_leaves_its_transport_free() {
        let set: Arc<StdMutex<HashSet<u32>>> = Arc::default();
        let guard = Probing::start(&set, 7).unwrap();
        assert!(Probing::start(&set, 7).is_none());
        let task = tokio::spawn(async move {
            let _guard = guard;
            panic!("probe task");
        });
        assert!(task.await.is_err());
        assert!(set.lock().unwrap().is_empty());
        assert!(Probing::start(&set, 7).is_some());
    }

    #[test]
    fn only_a_step_down_with_loss_in_its_score_is_reported_and_once() {
        let start = Instant::now();
        let from_top = || {
            let mut w = LayerWatch::default();
            assert!(!w.observe(Some(2), 10, start));
            w
        };
        // Loss at the step.
        let mut w = from_top();
        assert!(w.observe(Some(1), 6, secs(start, 1)));
        assert!(!w.observe(Some(1), 6, secs(start, 2)));
        // The score lags the step: reported on the look that shows the loss.
        let mut w = from_top();
        assert!(!w.observe(Some(1), 10, secs(start, 1)));
        assert!(w.observe(Some(1), 8, secs(start, 3)));
        assert!(!w.observe(Some(1), 8, secs(start, 4)));
        // Loss shortly before the step.
        let mut w = from_top();
        assert!(!w.observe(Some(2), 7, secs(start, 1)));
        assert!(w.observe(Some(1), 10, secs(start, 3)));
        // No loss (the allocator moving layers, a nudge): never, and loss
        // long after the step is not that step's.
        let mut w = from_top();
        for s in 1..=6 {
            assert!(!w.observe(Some(1), 10, secs(start, s)));
        }
        assert!(!w.observe(Some(1), 5, secs(start, 7)));
    }

    /// One tick of the task's choice for transport 1's consumers.
    fn tick(
        watches: &mut HashMap<u32, LayerWatch>,
        recoveries: &mut HashMap<u32, Recovery>,
        now: Instant,
        seen: impl IntoIterator<Item = Seen<u8, u32, u32>>,
    ) -> Plan<u8, u32> {
        let looks = look(watches, seen, now);
        plan(recoveries, &looks, &HashSet::new(), now, true, &[], || 0.5)
    }

    #[test]
    fn another_consumers_step_down_without_loss_after_a_probe_is_not_its_failure() {
        let start = Instant::now();
        let (mut watches, mut recoveries) = (HashMap::new(), HashMap::new());
        // The screen (10) loses its layer to loss; the camera (11) on the
        // same transport stays.
        tick(
            &mut watches,
            &mut recoveries,
            start,
            [seen(1, 10, 2, 10), seen(1, 11, 2, 10)],
        );
        tick(
            &mut watches,
            &mut recoveries,
            secs(start, 1),
            [seen(1, 10, 1, 5), seen(1, 11, 2, 10)],
        );
        let mut probed = Vec::new();
        for s in 2..=7 {
            let plan = tick(
                &mut watches,
                &mut recoveries,
                secs(start, s),
                [seen(1, 10, 1, 10), seen(1, 11, 2, 10)],
            );
            probed.extend(plan.probe.iter().map(|_| s));
        }
        assert_eq!(probed, [6]);
        // The allocator moves the camera down, its score clean: no failure.
        let plan = tick(
            &mut watches,
            &mut recoveries,
            secs(start, 8),
            [seen(1, 10, 1, 10), seen(1, 11, 1, 10)],
        );
        assert!(plan.failed.is_empty());
        // Down again with loss within the watch: that one is.
        let plan = tick(
            &mut watches,
            &mut recoveries,
            secs(start, 9),
            [seen(1, 10, 1, 10), seen(1, 11, 0, 4)],
        );
        assert_eq!(plan.failed, [1]);
    }

    #[test]
    fn a_probe_that_changed_nothing_does_not_count_towards_max_probes() {
        let start = Instant::now();
        let mut recoveries = HashMap::new();
        let all = looks(1, 0);
        let free = HashSet::new();
        let (mut picked, mut unstarted) = (0, 0);
        let mut not_started: Vec<u32> = Vec::new();
        for s in 0..=4000 {
            let plan = plan(
                &mut recoveries,
                &all,
                &free,
                secs(start, s),
                true,
                &not_started,
                || 0.5,
            );
            not_started.clear();
            for (_, id) in plan.probe {
                picked += 1;
                // The first three found no estimate.
                if unstarted < 3 {
                    unstarted += 1;
                    not_started.push(id);
                }
            }
        }
        assert_eq!(picked, MAX_PROBES as usize + 3);
    }

    #[test]
    fn a_step_down_after_a_probe_that_changed_nothing_is_not_its_failure() {
        let start = Instant::now();
        let mut recoveries = HashMap::new();
        let mut all = looks(1, 0);
        let free = HashSet::new();
        for s in 0..=5 {
            plan(
                &mut recoveries,
                &all,
                &free,
                secs(start, s),
                true,
                &[],
                || 0.5,
            );
        }
        plan(
            &mut recoveries,
            &all,
            &free,
            secs(start, 6),
            true,
            &[0],
            || 0.5,
        );
        all.insert(0, STEPPED);
        let after = plan(
            &mut recoveries,
            &all,
            &free,
            secs(start, 8),
            true,
            &[],
            || 0.5,
        );
        assert!(after.failed.is_empty());
    }

    #[test]
    fn with_the_switch_off_nothing_is_probed_and_each_due_second_is_a_wait() {
        let start = Instant::now();
        let mut recoveries = HashMap::new();
        let all = looks(3, 0);
        let free = HashSet::new();
        let counters = ProbeCounters::default();
        for s in 0..=60 {
            let plan = plan(
                &mut recoveries,
                &all,
                &free,
                secs(start, s),
                false,
                &[],
                || 0.5,
            );
            assert!(plan.probe.is_empty(), "{s}");
            counters.planned(&plan);
        }
        // Due from 5 s on: 56 seconds, three transports.
        let text = counters.metrics_text();
        assert!(
            text.contains("gelabber_media_layer_probe_waits_total{reason=\"off\"} 168\n"),
            "{text}"
        );
        // The same transports, switched on, are probed.
        let on = plan(
            &mut recoveries,
            &all,
            &free,
            secs(start, 61),
            true,
            &[],
            || 0.5,
        );
        assert_eq!(on.probe.len(), 3);
    }

    #[test]
    fn the_metrics_count_waits_by_reason_and_how_probes_ended() {
        let start = Instant::now();
        let mut recoveries = HashMap::new();
        // 40 transports due at once on one worker, one more losing packets.
        let mut all = looks(40, 0);
        all.insert(500, LOSING);
        let free = HashSet::new();
        let counters = ProbeCounters::default();
        for s in 0..=8 {
            counters.planned(&plan(
                &mut recoveries,
                &all,
                &free,
                secs(start, s),
                true,
                &[],
                || 0.5,
            ));
        }
        for end in [
            ProbeEnd::Lifted(0),
            ProbeEnd::Lifted(2),
            ProbeEnd::Closed,
            ProbeEnd::NoEstimate,
        ] {
            counters.ended(&end);
        }
        let text = counters.metrics_text();
        for line in [
            "gelabber_media_layer_probes_started_total 3\n",
            "gelabber_media_layer_probes_not_started_total 1\n",
            "gelabber_media_layer_probes_lifted_late_total 1\n",
            "gelabber_media_layer_probes_failed_total 0\n",
            // 24 at 5 s and 8 at 6 s wait for their worker's limit.
            "gelabber_media_layer_probe_waits_total{reason=\"limit\"} 32\n",
            // Due from 5 s to 8 s.
            "gelabber_media_layer_probe_waits_total{reason=\"losing\"} 4\n",
            "gelabber_media_layer_probe_waits_total{reason=\"max_probes\"} 0\n",
            "gelabber_media_layer_probe_waits_total{reason=\"off\"} 0\n",
        ] {
            assert!(text.contains(line), "{line}{text}");
        }
    }

    #[test]
    fn the_score_read_is_the_consumers_own_not_its_producers() {
        // The viewer's download loses packets; the publisher's upload is clean.
        let score = ConsumerScore {
            score: 4,
            producer_score: 10,
            producer_scores: vec![10, 10, 10],
        };
        let screen = Seen::new(
            0u8,
            1u32,
            10u32,
            ConsumerType::Simulcast,
            Some(1),
            score.clone(),
            true,
        );
        assert_eq!((screen.score, screen.layered), (4, Some(true)));
        assert_eq!(screen.producer_scores, [10, 10, 10]);
        let start = Instant::now();
        let mut watches = HashMap::new();
        look(&mut watches, [seen(1, 10, 2, 10)], start);
        let looks = look(&mut watches, [screen], secs(start, 1));
        assert!(looks[&1].below && looks[&1].lost_layer && looks[&1].losing);
        // The other way round: loss on the upload only is not the viewer's.
        let upload = ConsumerScore {
            score: 10,
            producer_score: 4,
            producer_scores: vec![10, 4, 10],
        };
        assert_eq!(
            Seen::new(0, 1, 10, ConsumerType::Simulcast, Some(1), upload, true).score,
            10
        );
        for (r#type, layered) in [
            (ConsumerType::Svc, Some(false)),
            (ConsumerType::Simple, None),
            (ConsumerType::Pipe, None),
        ] {
            assert_eq!(
                Seen::new(0, 1, 10, r#type, None, score.clone(), true).layered,
                layered
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_hold_starts_when_the_cap_is_set() {
        // A status request that waits for its worker's command slot.
        let fake = Fake {
            estimate: Some(500_000),
            estimating: Duration::from_millis(700),
            ..Fake::default()
        };
        let end = probe(
            &fake,
            || tokio::time::sleep(HOLD),
            || tokio::time::sleep(TICK),
        )
        .await;
        assert_eq!(end, ProbeEnd::Lifted(0));
        let at = fake.capped_at.lock().unwrap().clone();
        assert_eq!(at.len(), 2);
        assert!(at[1] - at[0] >= HOLD, "held {:?}", at[1] - at[0]);
    }

    /// Records the caps it is given and when; the first `refuse` lifts
    /// fail. Its estimate takes `estimating`.
    #[derive(Default)]
    struct Fake {
        estimate: Option<u64>,
        estimating: Duration,
        caps: StdMutex<Vec<u64>>,
        capped_at: StdMutex<Vec<tokio::time::Instant>>,
        refuse: StdMutex<u32>,
        closed: AtomicBool,
    }
    impl Probed for Fake {
        async fn estimate(&self) -> Option<u64> {
            tokio::time::sleep(self.estimating).await;
            self.estimate
        }
        async fn cap(&self, bitrate: u64) -> Result<(), SfuError> {
            self.caps.lock().unwrap().push(bitrate);
            self.capped_at
                .lock()
                .unwrap()
                .push(tokio::time::Instant::now());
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
        let end = probe(
            &fake,
            || tokio::time::sleep(HOLD),
            || tokio::time::sleep(TICK),
        )
        .await;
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
        let end = probe(
            &fake,
            || tokio::time::sleep(HOLD),
            || tokio::time::sleep(TICK),
        )
        .await;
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
        let end = probe(
            &fake,
            || tokio::time::sleep(HOLD),
            || {
                retries += 1;
                if retries == 3 {
                    fake.closed.store(true, Ordering::SeqCst);
                }
                tokio::time::sleep(TICK)
            },
        )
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
            let end = probe(
                &fake,
                || tokio::time::sleep(HOLD),
                || tokio::time::sleep(TICK),
            )
            .await;
            assert_eq!(end, ProbeEnd::NoEstimate);
            assert!(fake.caps.lock().unwrap().is_empty());
        }
    }
}
