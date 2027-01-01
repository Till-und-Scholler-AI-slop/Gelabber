//! GEL-1078: a camera's full layer that no viewer takes is not sent.
//!
//! Viewers with small tiles take half of a camera (GEL-1035) and hidden pages
//! none of it (GEL-1033). Once nobody has wanted the full layer for a while,
//! its sender is told and stops it, provided its line carries it at all; the
//! first viewer to want it brings it back at once. A viewer that cannot say what it needs wants it all the time, and
//! a sender that does not know the frame goes on as before. The word that the
//! layer is spared holds for a while only (`SPARED_MS` in the web client), so
//! it is repeated: a sender that hears no more of it sends everything again.
use super::*;
use mediasoup::producer::ProducerType;

/// How long nobody must have wanted the layer before the sender hears of it.
/// It counts its frames until it hears it again and then leaves the layer out,
/// so after half a minute: it needs seconds to be back at its full bitrate.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often the sender hears again that nobody wants it.
const REPEAT: Duration = Duration::from_secs(20);
const SWEEP: Duration = Duration::from_secs(5);

/// Whether anybody wants a publication's full layer. `tell` runs under the
/// lock, so that the sender hears of changes in their order.
#[derive(Default)]
pub(super) struct FullLayer {
    demand: StdMutex<Demand>,
    /// It dried up, so viewers get the layer below (dry.rs).
    pub(super) dry: AtomicBool,
    /// Its packets are counted now.
    pub(super) watched: AtomicBool,
}
#[derive(Default)]
struct Demand {
    unwanted: Option<Instant>,
    /// When the sender last heard that it may leave the layer out.
    spared: Option<Instant>,
}
impl FullLayer {
    #[cfg(test)]
    pub(super) fn is_watched(&self) -> bool {
        self.watched.load(Ordering::SeqCst)
    }
    /// The sender was told that it may leave the layer out.
    pub(super) fn is_spared(&self) -> bool {
        self.demand.lock().unwrap().spared.is_some()
    }
    /// A viewer wants it; tells a sender that left it out.
    fn ask(&self, tell: impl FnOnce()) {
        let mut demand = self.demand.lock().unwrap();
        demand.unwanted = None;
        if demand.spared.take().is_some() {
            tell();
        }
    }
    /// No viewer wants it at `now`; tells the sender once that has lasted.
    fn spare(&self, now: Instant, tell: impl FnOnce()) {
        let mut demand = self.demand.lock().unwrap();
        let since = *demand.unwanted.get_or_insert(now);
        if now.duration_since(since) >= PATIENCE
            && demand
                .spared
                .is_none_or(|told| now.duration_since(told) >= REPEAT)
        {
            demand.spared = Some(now);
            tell();
        }
    }
}

impl Subscription {
    pub(super) fn wants_full_layer(&self) -> bool {
        !self.unseen.load(Ordering::SeqCst) && self.layer.load(Ordering::SeqCst) == rest::FULL_LAYER
    }
}

impl Sfu {
    /// A viewer is about to take a camera's full layer.
    pub(super) fn ask_full_layer(self: &Arc<Self>, camera: &Arc<Publication>) {
        camera.full_layer.ask(|| {
            self.tell_full_layer(camera, true);
            self.watch_full_layer(camera);
        });
    }
    fn tell_full_layer(self: &Arc<Self>, camera: &Arc<Publication>, wanted: bool) {
        self.emit(
            &camera.peer,
            ServerFrame::FullLayer {
                producer_id: camera.id(),
                wanted,
            },
        );
    }
    /// Looks at every camera of a room, as of `now`.
    pub(super) async fn sweep_full_layers(self: &Arc<Self>, room: &Room, now: Instant) {
        let data = room.data.lock().await;
        let wanted: HashSet<ProducerId> = data
            .peers
            .values()
            .flat_map(|p| p.consumers.values())
            .filter(|s| s.wants_full_layer())
            .map(|s| s.publication.producer.id())
            .collect();
        for camera in data.publications.values() {
            if camera.kind != SourceKind::Camera || !camera.valid() || !camera.simulcast() {
                continue;
            }
            if wanted.contains(&camera.producer.id()) {
                self.ask_full_layer(camera);
            } else {
                camera
                    .full_layer
                    .spare(now, || self.tell_full_layer(camera, false));
            }
        }
    }
    pub(super) fn spare_full_layers(weak: Weak<Self>) {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(SWEEP);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                let Some(sfu) = weak.upgrade() else { break };
                let rooms: Vec<_> = sfu.rooms.lock().await.values().cloned().collect();
                for room in rooms {
                    sfu.sweep_full_layers(&room, Instant::now()).await;
                }
            }
        });
    }
}

impl Publication {
    fn simulcast(&self) -> bool {
        self.producer
            .resource
            .with(|p| p.r#type() == ProducerType::Simulcast)
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sender_hears_of_it_after_a_while_again_and_again_until_a_viewer_asks() {
        let layer = FullLayer::default();
        let start = Instant::now();
        let spared = |secs: u64| {
            let mut told = false;
            layer.spare(start + Duration::from_secs(secs), || told = true);
            told
        };
        let asked = || {
            let mut told = false;
            layer.ask(|| told = true);
            told
        };
        assert_eq!(
            [0, 5, 10, 15, 30].map(spared),
            [false, false, true, false, true]
        );
        assert!(asked());
        // It has the layer on already.
        assert!(!asked());
        // The wait starts over.
        assert_eq!([35, 40, 45].map(spared), [false, false, true]);
    }
}
