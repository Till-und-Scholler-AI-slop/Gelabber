//! GEL-1084: a camera whose full layer dries up goes on in half its size.
//!
//! A sender that left its full layer out (spare.rs) brings it back when a
//! viewer wants it. If its line got slower meanwhile, the browser learns that
//! only from sending the layer: it stops it again after about half a second.
//! mediasoup notices a silent layer after 1.5 s (`RtpStreamRecv.cpp`,
//! `InactivityCheckIntervalMs`), and until then the picture stands still.
//!
//! So the SFU counts the packets itself for a while after the layer came back.
//! Once the full layer is silent while the one below goes on, its viewers get
//! that one, and the full layer again when it has come steadily.
use super::*;
use tracing::debug;

const LOOK: Duration = Duration::from_millis(100);
/// A camera in a dark room sends a picture every 200 ms.
const SILENCE: Duration = Duration::from_millis(300);
/// How long a layer must have come without a gap to be given again; twice as
/// long after each time it dried up.
const STEADY: Duration = Duration::from_secs(1);
/// How long a layer that came back is watched, if it does not dry up.
const WATCH: Duration = Duration::from_secs(10);

/// Packets of the full layer and of the one below.
type Packets = (u64, u64);

/// What the packet counts of a camera say about its full layer.
struct Flow {
    dry: bool,
    last: Packets,
    /// When the full layer last came, and since when without a gap.
    came: Option<Instant>,
    since: Instant,
    /// Packets of the layer below when the full one last came.
    below: u64,
    steady: Duration,
}
impl Flow {
    fn new(now: Instant, last: Packets) -> Self {
        Self {
            dry: false,
            last,
            came: None,
            since: now,
            below: last.1,
            steady: STEADY,
        }
    }
    /// Whether that changed what viewers should get.
    fn look(&mut self, now: Instant, (full, below): Packets) -> bool {
        if full > self.last.0 {
            if self.came.is_none_or(|t| now.duration_since(t) >= SILENCE) {
                self.since = now;
            }
            (self.came, self.below) = (Some(now), below);
        }
        self.last = (full, below);
        // Before its first packet mediasoup forwards the layer below.
        let Some(came) = self.came else { return false };
        if self.dry {
            self.dry =
                now.duration_since(came) >= SILENCE || now.duration_since(self.since) < self.steady;
            return !self.dry;
        }
        // Nothing of either layer: that is the line or the camera.
        self.dry = now.duration_since(came) >= SILENCE && below > self.below;
        if self.dry {
            self.steady *= 2;
        }
        self.dry
    }
}

impl Sfu {
    /// Watches a camera whose sender was just asked for the full layer.
    pub(super) fn watch_full_layer(self: &Arc<Self>, camera: &Arc<Publication>) {
        let (sfu, channel) = (self.clone(), camera.peer.authority.claim.c);
        let camera = Arc::downgrade(camera);
        tokio::spawn(async move {
            let room = sfu.rooms.lock().await.get(&channel).cloned();
            let (Some(room), Some(held)) = (room, camera.upgrade()) else {
                return;
            };
            let (room, sfu) = (Arc::downgrade(&room), Arc::downgrade(&sfu));
            if held.full_layer.watched.swap(true, Ordering::SeqCst) {
                return;
            }
            drop(held);
            let mut flow: Option<Flow> = None;
            let mut dried = Instant::now();
            loop {
                tokio::time::sleep(LOOK).await;
                let (Some(_), Some(room), Some(camera)) =
                    (sfu.upgrade(), room.upgrade(), camera.upgrade())
                else {
                    return;
                };
                let now = Instant::now();
                let over = camera.full_layer.is_spared()
                    || flow.as_ref().is_none_or(|f| !f.dry) && now.duration_since(dried) >= WATCH;
                if over || !camera.valid() {
                    camera.full_layer.dry.store(false, Ordering::SeqCst);
                    camera.full_layer.watched.store(false, Ordering::SeqCst);
                    return;
                }
                let Some(packets) = camera.packets(&room.engine).await else {
                    continue;
                };
                let flow = flow.get_or_insert_with(|| Flow::new(now, packets));
                if flow.look(now, packets) {
                    dried = now;
                    room.full_layer_dry(&camera, flow.dry).await;
                }
            }
        });
    }
}

impl Room {
    /// Gives the viewers that want a camera's full layer the one below it, or
    /// the full one again.
    pub(super) async fn full_layer_dry(&self, camera: &Arc<Publication>, dry: bool) {
        camera.full_layer.dry.store(dry, Ordering::SeqCst);
        let viewers: Vec<_> = {
            let data = self.data.lock().await;
            data.peers
                .values()
                .flat_map(|p| p.consumers.values())
                .filter(|s| Arc::ptr_eq(&s.publication, camera) && s.wants_full_layer())
                .cloned()
                .collect()
        };
        debug!(camera = %camera.id(), dry, viewers = viewers.len(), "full layer");
        for viewer in viewers {
            if let Err(error) = rest::full_layer_changed(&self.engine, &viewer, dry).await {
                debug!(%error, "camera keeps its layer");
            }
        }
    }
}

impl Publication {
    pub(super) async fn packets(self: &Arc<Self>, engine: &Arc<Engine>) -> Option<Packets> {
        let stats = engine
            .native(
                self.clone(),
                |p| async move { p.producer.get_stats().await },
            )
            .await
            .ok()?;
        let rids: Vec<_> = self.producer.resource.with(|p| {
            let encodings = &p.rtp_parameters().encodings;
            encodings.iter().map(|e| e.rid.clone()).collect()
        })?;
        let [.., below, full] = &rids[..] else {
            return None;
        };
        let count = |rid: &Option<String>| {
            let stream = stats.iter().find(|s| rid.is_some() && s.rid == *rid);
            stream.map_or(0, |s| s.packet_count)
        };
        Some((count(full), count(below)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks every 100 ms at a camera whose layer below always comes, and the
    /// full one in the tenths of a second `full` names; the looks at which
    /// viewers get another layer.
    fn changes(tenths: u64, full: impl Fn(u64) -> bool, below: impl Fn(u64) -> bool) -> Vec<u64> {
        let start = Instant::now();
        let mut flow = Flow::new(start, (0, 0));
        let mut packets = (0, 0);
        (1..tenths)
            .filter(|t| {
                packets.0 += u64::from(full(*t));
                packets.1 += u64::from(below(*t));
                flow.look(start + LOOK * *t as u32, packets)
            })
            .collect()
    }

    #[test]
    fn a_layer_that_dries_up_is_left_until_it_comes_steadily() {
        // Nothing yet: viewers have the layer below anyway.
        assert!(changes(100, |_| false, |_| true).is_empty());
        // It comes, if only every 200 ms, and stays.
        assert!(changes(100, |t| t > 5 && t % 2 == 0, |_| true).is_empty());
        // It comes for half a second and dries up.
        assert_eq!(changes(100, |t| (5..10).contains(&t), |_| true), [12]);
        // A short second try is not enough, two seconds are; four the next time.
        let tries = |t: u64| t < 10 || (20..30).contains(&t) || (40..70).contains(&t) || t >= 100;
        assert_eq!(changes(200, tries, |_| true), [12, 60, 72, 140]);
    }

    #[test]
    fn a_line_that_carries_nothing_changes_no_layer() {
        assert!(changes(100, |t| t < 10, |t| t < 10).is_empty());
    }
}
