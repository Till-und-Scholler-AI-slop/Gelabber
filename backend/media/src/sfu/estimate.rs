//! GEL-668: a viewer without packet loss keeps its layer when one
//! measurement of its download goes wrong.
//!
//! mediasoup (0.36) measures a viewer transport that sends less than its
//! link carries every 5 s with a burst of padding, about 15 ms long, and
//! takes the rate at which the burst arrived as the new estimate, whatever
//! the estimate was (`DelayBasedBwe::MaybeUpdateEstimate`). A burst that is
//! held up for some tens of milliseconds on its way, without a lost packet,
//! reads as a slow link: in a recorded run the estimate fell from 6.4 to
//! 2.4 Mbit/s, below the 3.0 that the top layer asked for, and the viewer
//! got a smaller picture for 1.2 s
//! (docs/v0.24-estimate-dip-measurement.md).
//!
//! So the SFU takes the first dip that follows a burst back: for `HOLD` it
//! keeps the transport's minimum outgoing bitrate at about the estimate from
//! before the dip. mediasoup leaves a layer only with the next keyframe of
//! the one it moves to, so the viewer sees no step when the dip is taken
//! back before that. A link that did get slower lowers the estimate again
//! after the hold, and a second dip within `CONFIRM` stands. A dip without
//! a burst before it stands as well: it comes from packets that were lost
//! or delayed, and taking those back made a viewer with 33 % loss step down
//! a second later.
//!
//! With `RUST_LOG=info,gelabber_media::sfu::estimate=debug` every change of
//! a viewer transport's estimate, and of a layered consumer's score and
//! layer, is one line in the log.
use super::*;
use mediasoup::consumer::ConsumerLayers;
use mediasoup::transport::{TransportTraceEventData, TransportTraceEventType};
use mediasoup::webrtc_transport::WeakWebRtcTransport;
use tracing::{debug, warn};

/// What an estimate must be, in percent of what the transport's streams ask
/// for, to carry them with room to spare: mediasoup moves a viewer up only
/// at 1.2 times the price of the layer (`BitrateAllocator.cpp`).
const ROOM_PERCENT: u64 = 120;
/// A dip this soon after a burst was sent is taken for its result, which
/// comes with the viewer's next feedback.
const RESULT: Duration = Duration::from_millis(500);
/// A dip this soon after one that was taken back is believed. Shorter than
/// the 5 s between two bursts, so that each burst may go wrong once.
const CONFIRM: Duration = Duration::from_secs(4);
/// How long a raised minimum stays. The viewer's next feedback, at most
/// 250 ms later, can bring the rest of the late burst, which reads as slow
/// again; only a feedback after the raise makes the estimate stay up by
/// itself.
const HOLD: Duration = Duration::from_millis(300);
/// What a viewer's estimate starts at.
pub(super) const INITIAL: u64 = 8_000_000;
/// How long `Line::wake` holds the estimate: a camera in full size is there
/// after some 0.3 s, and then shows by itself what the line carries.
const WAKE: Duration = Duration::from_secs(2);
/// How often the hold looks at what the viewer asked for again (GEL-1049).
const LOOK: Duration = Duration::from_millis(50);
/// The share of repeated packets, in percent of all media sent, at which a
/// line does not carry what is held. A line with 5 % loss repeats about as
/// much; one that got 11.5 Mbit/s for its 5 or 9 went past 15 within two
/// looks. At 25 the second one was noticed only after the repeats kept the
/// line full by themselves.
const OVERLOAD_PERCENT: u64 = 15;
/// The time between two turns (`Line::turn`): enough for the estimate to show
/// that the last one was too much. After 150 ms it was not always.
const TURN: Duration = Duration::from_millis(300);
/// Fewer repeated bytes over two looks say nothing: about eight packets.
const FEW: u64 = 10_000;
/// The wait before a minimum that could not be lifted is lifted again.
const RETRY: Duration = Duration::from_secs(1);

/// One viewer transport's estimates, in bit/s.
#[derive(Debug, Default)]
struct Estimates {
    last: u64,
    /// When the last packet of a burst was sent.
    probed: Option<Instant>,
    taken_back: Option<Instant>,
    /// What the line carried before its first camera rested (GEL-1033).
    rested: Option<u64>,
    /// When the hold of a woken estimate ends.
    awake: Option<Instant>,
    turns: Option<Turns>,
}
/// The turns in which a viewer's cameras take their full layer.
#[derive(Debug)]
struct Turns {
    /// When the last one begins.
    at: Instant,
    /// The cameras it still has room for.
    room: usize,
    /// The cameras of all turns so far.
    cameras: usize,
}
impl Estimates {
    /// Takes the next estimate and the bitrate the transport's streams ask
    /// for. When this one is a dip to take back, returns the estimate to
    /// raise it to: the one before, up to twice what the streams ask for,
    /// the most that mediasoup's own bursts try.
    fn observe(&mut self, estimate: u64, desired: u64, now: Instant) -> Option<u64> {
        let before = std::mem::replace(&mut self.last, estimate);
        let room = desired.saturating_mul(ROOM_PERCENT) / 100;
        if before < room || estimate >= room {
            return None;
        }
        let within = |at: Option<Instant>, time| at.is_some_and(|at| now.duration_since(at) < time);
        let held = self.awake.is_some();
        if held || !within(self.probed, RESULT) || within(self.taken_back, CONFIRM) {
            return None;
        }
        self.taken_back = Some(now);
        Some(before.min(desired.saturating_mul(2)))
    }
}

/// One viewer's receive transport, and what it is known to carry.
///
/// GEL-1033: mediasoup's estimate is no more than what recent packets prove;
/// with packet loss at most about 1.5 times what the viewer receives. So it
/// falls while cameras rest, and when they came back they stayed on the lowest
/// layer for seconds. The SFU remembers the estimate from before they rested
/// and holds it for `WAKE` when one comes back.
///
/// GEL-1049: the line may have got slower meanwhile, and mediasoup does not
/// go below the held estimate however much is lost. So the hold ends as soon
/// as the viewer asks for much of it again.
#[derive(Default)]
pub(super) struct Line(StdMutex<Estimates>);
impl Line {
    fn estimates(&self) -> std::sync::MutexGuard<'_, Estimates> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// Another transport or network: nothing is known.
    pub fn forget(&self) {
        *self.estimates() = Estimates::default();
    }
    /// How long the next camera waits for its full layer.
    ///
    /// All cameras at once can ask for several times what the line carries,
    /// before mediasoup notices, and then the sound breaks up. So the first
    /// one goes at once, and each turn after it at most doubles their number.
    pub fn turn(&self, now: Instant) -> Duration {
        let mut line = self.estimates();
        let turns = match line.turns.take().filter(|t| t.at + TURN > now) {
            None => Turns {
                at: now,
                room: 0,
                cameras: 1,
            },
            Some(t) if t.room > 0 => Turns {
                room: t.room - 1,
                ..t
            },
            Some(t) => Turns {
                at: t.at + TURN,
                room: t.cameras - 1,
                cameras: t.cameras * 2,
            },
        };
        let wait = turns.at.saturating_duration_since(now);
        line.turns = Some(turns);
        wait
    }
    /// The first camera is about to rest.
    pub fn rest(&self) {
        let mut line = self.estimates();
        line.rested = Some(line.last).filter(|last| *last > 0);
    }
    /// The line did not carry what it did before.
    pub fn doubt(&self) {
        let mut line = self.estimates();
        line.rested = line.rested.map(|rested| rested.min(line.last));
    }
    /// The line does not carry what is held: ends the hold, and holds nothing
    /// again before the next estimate.
    fn give_up(&self) {
        let mut line = self.estimates();
        line.awake = None;
        line.last = 0;
        line.rested = Some(0);
    }
    /// The estimate to hold for `WAKE`; none if that prolongs a hold, or if
    /// nothing is worth holding.
    fn wake(&self, now: Instant) -> Option<u64> {
        let mut line = self.estimates();
        let bitrate = line.rested.unwrap_or(INITIAL).max(line.last);
        if bitrate == 0 {
            return None;
        }
        let held = line.awake.replace(now + WAKE).is_some();
        (!held).then_some(bitrate)
    }
    #[cfg(test)]
    pub fn carries(&self, bitrate: u64) {
        self.estimates().last = bitrate;
    }
    #[cfg(test)]
    pub fn rested(&self) -> Option<u64> {
        self.estimates().rested
    }
    #[cfg(test)]
    pub fn held(&self) -> bool {
        self.estimates().awake.is_some()
    }
    /// How long the hold still lasts; none ends it.
    fn awake(&self, now: Instant) -> Option<Duration> {
        let mut line = self.estimates();
        line.awake = line.awake.filter(|end| *end > now);
        line.awake.map(|end| end - now)
    }
    /// A camera comes back: raises the estimate, and returns what holds it and
    /// ends with the hold; none if one runs already.
    pub async fn hold(
        self: &Arc<Self>,
        engine: &Arc<Engine>,
        transport: &WebRtcTransport,
    ) -> Option<impl Future<Output = ()> + Send + use<>> {
        let bitrate = self.wake(Instant::now())?;
        let id = transport.id();
        let viewer = ViewerTransport {
            engine: engine.clone(),
            transport: transport.downgrade(),
        };
        debug!(transport = %id, bitrate, "viewer estimate held");
        set_minimum(&viewer, bitrate).await;
        let line = self.clone();
        Some(async move {
            line.held_out(&viewer).await;
            lift(&viewer, &viewer.engine.floors, id).await;
        })
    }
    /// Returns when the hold is over, or the viewer's line overloaded by it.
    async fn held_out(&self, viewer: &impl Minimum) {
        let mut looks = [Sent::default(); 2];
        // Tokio's clock, which the tests move.
        while let Some(rest) = self.awake(tokio::time::Instant::now().into_std()) {
            tokio::time::sleep(rest.min(LOOK)).await;
            let Some(sent) = viewer.sent().await else {
                continue;
            };
            let [before, last] = looks;
            looks = [last, sent];
            if before != Sent::default() && sent.overloads_since(before) {
                debug!("viewer estimate no longer held: too much is lost");
                self.give_up();
            }
        }
    }
}

/// Follows the estimates of a viewer's receive transport and takes back its
/// dips, see the module docs. Without mediasoup's reports the transport
/// works as it would without this.
pub(super) async fn steady_estimate(
    engine: &Arc<Engine>,
    transport: &WebRtcTransport,
    line: &Arc<Line>,
    taken_back: Arc<AtomicU64>,
) {
    let id = transport.id();
    line.forget();
    let line = line.clone();
    let runtime = tokio::runtime::Handle::current();
    let (weak_engine, weak) = (Arc::downgrade(engine), transport.downgrade());
    transport
        .on_trace(Arc::new(move |event| {
            let now = Instant::now();
            let mut estimates = line.estimates();
            let info = match event {
                TransportTraceEventData::Probation { .. } => {
                    estimates.probed = Some(now);
                    return;
                }
                TransportTraceEventData::Bwe { info, .. } => info,
            };
            let (estimate, desired) = (info.available_bitrate, info.desired_bitrate);
            debug!(transport = %id, estimate, desired, "viewer estimate");
            let dip = estimates.observe(estimate, desired, now);
            drop(estimates);
            if let (Some(before), Some(engine)) = (dip, weak_engine.upgrade()) {
                debug!(transport = %id, estimate, before, "viewer estimate taken back");
                taken_back.fetch_add(1, Ordering::Relaxed);
                let transport = weak.clone();
                runtime.spawn(async move {
                    let viewer = ViewerTransport { engine, transport };
                    raise(&viewer, &viewer.engine.floors, id, before).await;
                });
            }
        }))
        .detach();
    let traced = engine
        .native(transport.clone(), |t| async move {
            t.enable_trace_event(vec![
                TransportTraceEventType::Probation,
                TransportTraceEventType::Bwe,
            ])
            .await
        })
        .await;
    if let Err(error) = traced {
        warn!(%error, "viewer estimate not followed");
    }
}

/// The media bytes a transport has sent, and those it repeated because the
/// viewer asked for them again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sent {
    media: u64,
    repeated: u64,
}
impl Sent {
    fn overloads_since(self, before: Self) -> bool {
        let media = self.media.saturating_sub(before.media);
        let repeated = self.repeated.saturating_sub(before.repeated);
        repeated >= FEW && repeated * 100 >= (media + repeated) * OVERLOAD_PERCENT
    }
}

/// A viewer transport's minimum outgoing bitrate.
trait Minimum {
    fn set(&self, bitrate: u64) -> impl Future<Output = Result<(), SfuError>> + Send;
    /// What the transport has sent; none if it does not say.
    fn sent(&self) -> impl Future<Output = Option<Sent>> + Send;
}
struct ViewerTransport {
    engine: Arc<Engine>,
    transport: WeakWebRtcTransport,
}
impl Minimum for ViewerTransport {
    /// Nothing to set, and no failure, once the transport is closed.
    async fn set(&self, bitrate: u64) -> Result<(), SfuError> {
        let Some(t) = self.transport.upgrade().filter(|t| !t.closed()) else {
            return Ok(());
        };
        self.engine
            .native(t, move |t| async move {
                t.set_min_outgoing_bitrate(bitrate).await
            })
            .await
    }
    async fn sent(&self) -> Option<Sent> {
        let t = self.transport.upgrade().filter(|t| !t.closed())?;
        let stats = self
            .engine
            .native(t, |t| async move { t.get_stats().await })
            .await
            .ok()?;
        let stats = stats.first()?;
        Some(Sent {
            media: stats.rtp_bytes_sent,
            repeated: stats.rtx_bytes_sent,
        })
    }
}

/// Keeps the estimate of transport `id` at `bitrate` or more for `HOLD`,
/// then puts its minimum back to its floor in `floors` (a sharp Live), or to
/// none. That is asked again until it succeeds, since a minimum left in place
/// would keep mediasoup from ever moving the viewer down.
async fn raise<T: Eq + std::hash::Hash>(
    minimum: &impl Minimum,
    floors: &Mutex<HashMap<T, u64>>,
    id: T,
    bitrate: u64,
) {
    set_minimum(minimum, bitrate).await;
    tokio::time::sleep(HOLD).await;
    lift(minimum, floors, id).await;
}

async fn set_minimum(minimum: &impl Minimum, bitrate: u64) {
    if let Err(error) = minimum.set(bitrate).await {
        debug!(%error, "viewer estimate: minimum not raised");
    }
}

/// Puts a minimum back to the transport's floor in `floors`, or to none.
async fn lift<T: Eq + std::hash::Hash>(
    minimum: &impl Minimum,
    floors: &Mutex<HashMap<T, u64>>,
    id: T,
) {
    loop {
        let floors = floors.lock().await;
        let Err(error) = minimum.set(floors.get(&id).copied().unwrap_or(0)).await else {
            return;
        };
        drop(floors);
        debug!(%error, "viewer estimate: minimum not lifted");
        tokio::time::sleep(RETRY).await;
    }
}

/// Logs each score of a layered consumer (10: no loss on the way to it).
pub(super) fn record_score(consumer: &NativeConsumer) {
    if !tracing::enabled!(tracing::Level::DEBUG) || !consumer.layered() {
        return;
    }
    let (id, transport) = (consumer.id(), consumer.transport().id());
    consumer.resource.with(|c| {
        c.on_score(move |score| {
            debug!(consumer = %id, %transport, score = score.score, "viewer score");
        })
        .detach()
    });
}

/// Logs the layer mediasoup now forwards to a consumer.
pub(super) fn record_layer(consumer: &NativeConsumer, layers: Option<ConsumerLayers>) {
    debug!(
        consumer = %consumer.id(),
        transport = %consumer.transport().id(),
        spatial = layers.map(|l| l.spatial_layer),
        temporal = layers.and_then(|l| l.temporal_layer),
        "viewer layer"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the top layer of the recorded run asked for.
    const DESIRED: u64 = 3_014_000;

    /// Feeds estimates, in milliseconds and bit/s, to a transport that sent
    /// its bursts at `bursts`, and returns what each one is raised to.
    fn observe(bursts: &[u64], estimates: &[(u64, u64)]) -> Vec<Option<u64>> {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut transport = Estimates::default();
        estimates
            .iter()
            .map(|(ms, estimate)| {
                transport.probed = bursts.iter().rfind(|sent| *sent <= ms).map(|ms| at(*ms));
                transport.observe(*estimate, DESIRED, at(*ms))
            })
            .collect()
    }

    /// GEL-1033.
    #[test]
    fn a_line_is_woken_with_what_it_carried_before_it_rested() {
        let start = Instant::now();
        let line = Line::default();
        let estimate = |bitrate, at| line.estimates().observe(bitrate, DESIRED, at);
        estimate(20_000_000, start);
        line.rest();
        estimate(1_100_000, start);
        assert_eq!(line.wake(start), Some(20_000_000));
        // A second camera a moment later prolongs the hold.
        let later = start + WAKE / 2;
        assert_eq!(line.wake(later), None);
        assert_eq!(line.awake(start + WAKE), Some(WAKE / 2));
        assert_eq!(line.awake(later + WAKE), None);
        // It did not carry that again.
        estimate(3_000_000, later + WAKE);
        line.doubt();
        assert_eq!(line.wake(later + WAKE), Some(3_000_000));
    }

    #[test]
    fn cameras_get_their_full_layer_in_turns_that_double_their_number() {
        let line = Line::default();
        let start = Instant::now();
        let waits = |cameras, at| -> Vec<u128> {
            let wait = |_| line.turn(at).as_millis();
            (0..cameras).map(wait).collect()
        };
        assert_eq!(waits(6, start), [0, 300, 600, 600, 900, 900]);
        // Two more find room in the last turn, the next one does not.
        assert_eq!(
            waits(3, start + Duration::from_millis(500)),
            [400, 400, 700]
        );
        // Later the first one goes at once again.
        assert_eq!(waits(2, start + Duration::from_secs(2)), [0, 300]);
    }

    #[test]
    fn a_line_nothing_is_known_of_is_woken_like_a_new_one() {
        let line = Line::default();
        line.estimates()
            .observe(20_000_000, DESIRED, Instant::now());
        line.rest();
        line.forget();
        assert_eq!(line.wake(Instant::now()), Some(INITIAL));
    }

    #[test]
    fn a_burst_that_reads_low_once_does_not_lower_the_estimate() {
        // The recorded dip.
        assert_eq!(
            observe(&[40], &[(0, 6_402_000), (100, 2_419_000), (105, 6_028_000)]),
            [None, Some(6_028_000), None]
        );
        // A little room above the streams is all there was.
        assert_eq!(
            observe(&[40], &[(0, 3_700_000), (100, 2_419_000)]),
            [None, Some(3_700_000)]
        );
    }

    #[test]
    fn a_link_that_stays_slow_moves_the_viewer_down() {
        assert_eq!(
            observe(
                &[40, 450],
                &[
                    (0, 6_402_000),
                    (100, 2_000_000),
                    (105, 6_028_000),
                    (500, 1_900_000),
                    (600, 1_950_000)
                ]
            ),
            [None, Some(6_028_000), None, None, None]
        );
    }

    #[test]
    fn a_dip_without_a_burst_is_believed() {
        // The last burst was 3 s ago: packet loss lowered the estimate.
        assert_eq!(
            observe(&[40], &[(0, 6_402_000), (3_040, 2_733_000)]),
            [None, None]
        );
        assert_eq!(
            observe(&[], &[(0, 6_402_000), (100, 2_733_000)]),
            [None, None]
        );
    }

    #[test]
    fn each_burst_may_go_wrong_once() {
        assert_eq!(
            observe(
                &[40, 5_040],
                &[
                    (0, 6_402_000),
                    (100, 2_419_000),
                    (105, 6_028_000),
                    (5_100, 2_300_000)
                ]
            ),
            [None, Some(6_028_000), None, Some(6_028_000)]
        );
    }

    #[test]
    fn an_estimate_that_still_carries_the_streams_stands() {
        assert_eq!(
            observe(&[40], &[(0, 7_552_000), (100, 3_700_000)]),
            [None, None]
        );
    }

    #[test]
    fn a_viewer_whose_link_never_carried_the_top_layer_is_left_alone() {
        assert_eq!(
            observe(&[40], &[(0, 1_200_000), (100, 900_000), (200, 1_100_000)]),
            [None, None, None]
        );
    }

    /// Records when each minimum was asked for, in milliseconds, and refuses
    /// the first `refused` lifts.
    struct Recorded {
        start: tokio::time::Instant,
        requests: StdMutex<Vec<(u128, u64)>>,
        refused: usize,
        /// The share repeated from 500 ms on, in percent of the media sent.
        repeated: u64,
    }
    impl Recorded {
        fn new(refused: usize) -> Self {
            Self {
                start: tokio::time::Instant::now(),
                requests: StdMutex::default(),
                refused,
                repeated: 0,
            }
        }
    }
    impl Minimum for Recorded {
        async fn set(&self, bitrate: u64) -> Result<(), SfuError> {
            let mut requests = self.requests.lock().unwrap();
            requests.push((self.start.elapsed().as_millis(), bitrate));
            // The first request raises the minimum.
            if (2..2 + self.refused).contains(&requests.len()) {
                return Err(SfuError::Unavailable);
            }
            Ok(())
        }
        /// Four cameras in full size: 11.5 Mbit/s.
        async fn sent(&self) -> Option<Sent> {
            let ms = self.start.elapsed().as_millis() as u64;
            Some(Sent {
                media: 100_000 + ms * 1_440,
                repeated: ms.saturating_sub(500) * 1_440 * self.repeated / 100,
            })
        }
    }

    /// How long a line that carried 25 Mbit/s before its cameras rested is
    /// held, in milliseconds, when so much has to be repeated.
    async fn held_with(repeated: u64) -> (Line, u128) {
        let line = Line::default();
        let now = tokio::time::Instant::now();
        line.estimates()
            .observe(25_000_000, DESIRED, now.into_std());
        line.rest();
        assert_eq!(line.wake(now.into_std()), Some(25_000_000));
        let viewer = Recorded {
            repeated,
            ..Recorded::new(0)
        };
        line.held_out(&viewer).await;
        (line, now.elapsed().as_millis())
    }

    /// GEL-1049.
    #[tokio::test(start_paused = true)]
    async fn the_hold_ends_when_the_line_got_too_slow_for_it() {
        // Loss begins at 500 ms.
        let (line, held) = held_with(30).await;
        assert!((500..=700).contains(&held), "held for {held} ms");
        // Another camera a moment later does not bring the hold back.
        assert_eq!(line.wake(Instant::now()), None);
        assert!(!line.held());
        // The next estimate is what the line is known to carry.
        line.estimates().observe(3_000_000, DESIRED, Instant::now());
        assert_eq!(line.wake(Instant::now()), Some(3_000_000));
    }

    #[tokio::test(start_paused = true)]
    async fn the_hold_stays_on_a_line_that_always_loses_some_packets() {
        for repeated in [0, 5, 10] {
            assert_eq!(held_with(repeated).await.1, WAKE.as_millis());
        }
    }

    #[test]
    fn a_few_repeated_packets_among_few_say_nothing() {
        let sent = |media, repeated| Sent { media, repeated };
        assert!(!sent(9_000, 6_000).overloads_since(sent(1_000, 0)));
        assert!(sent(31_000, 12_000).overloads_since(sent(1_000, 0)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_sharp_lives_floor_set_during_the_hold_stays() {
        let transport = Recorded::new(0);
        let floors = Mutex::default();
        tokio::join!(raise(&transport, &floors, 1, 6_028_000), async {
            tokio::time::sleep(HOLD / 2).await;
            floors.lock().await.insert(1, 990_000);
        });
        assert_eq!(
            *transport.requests.lock().unwrap(),
            [(0, 6_028_000), (300, 990_000)]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_lift_is_asked_again_until_it_succeeds() {
        let transport = Recorded::new(2);
        raise(&transport, &Mutex::default(), 1, 6_028_000).await;
        assert_eq!(
            *transport.requests.lock().unwrap(),
            [(0, 6_028_000), (300, 0), (1_300, 0), (2_300, 0)]
        );
    }
}
