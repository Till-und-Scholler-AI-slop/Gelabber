//! GEL-1033: cameras that rest, because their viewer cannot see them, come
//! back at once. What mediasoup believes of the viewer's line must allow it:
//! `Line` in estimate.rs remembers that from before the first one rested.
use super::*;

/// How long after the hold a camera must have come that the line carries.
const SETTLE: Duration = Duration::from_secs(1);
/// Why a camera rests.
type Reason = fn(&Subscription) -> &AtomicBool;

/// Notes that a camera rests, before it does.
pub(super) async fn rest(room: &Room, sub: &Arc<Subscription>, why: Reason) {
    if why(sub).load(Ordering::SeqCst) {
        return;
    }
    let first = {
        let data = room.data.lock().await;
        data.peers
            .get(&sub.peer.id)
            .is_none_or(|p| !p.consumers.values().any(|s| s.rests()))
    };
    if first {
        sub.peer.line.rest();
    }
    why(sub).store(true, Ordering::SeqCst);
}

/// Prepares the viewer's line for a camera that is about to come back.
pub(super) async fn wake(room: &Arc<Room>, sub: &Arc<Subscription>, why: Reason) {
    if !why(sub).swap(false, Ordering::SeqCst) {
        return;
    }
    let line = sub.peer.line.clone();
    let transport = sub.consumer.transport();
    let Some(held) = line.hold(&room.engine, transport).await else {
        return;
    };
    let (room, viewer) = (Arc::downgrade(room), sub.peer.id);
    tokio::spawn(async move {
        held.await;
        tokio::time::sleep(SETTLE).await;
        if let Some(room) = room.upgrade()
            && falls_short(&room, viewer).await
        {
            line.doubt();
        }
    });
}

/// Whether the viewer gets less of a camera than it asked for.
async fn falls_short(room: &Room, viewer: PeerId) -> bool {
    let data = room.data.lock().await;
    data.peers.get(&viewer).is_some_and(|p| {
        p.consumers.values().any(|s| {
            let layers = s
                .consumer
                .resource
                .with(|c| Some((c.current_layers()?, c.preferred_layers()?)));
            matches!(layers, Some(Some((now, asked))) if now.spatial_layer < asked.spatial_layer)
        })
    })
}

impl Subscription {
    fn rests(&self) -> bool {
        self.unseen.load(Ordering::SeqCst)
    }
}
