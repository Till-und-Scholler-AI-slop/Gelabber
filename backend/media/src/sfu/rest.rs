//! GEL-1033: cameras that rest, because their viewer cannot see them, come
//! back at once. What mediasoup believes of the viewer's line must allow it:
//! `Line` in estimate.rs remembers that from before the first one rested.
//!
//! GEL-1065: several cameras that come back, or are shown large again, take
//! their full layer in turns (`Line::turn`) and half of it until then. All at
//! once broke up the sound on a line that had got slower.
use super::*;
use tracing::debug;

/// How long after the hold a camera must have come that the line carries.
const SETTLE: Duration = Duration::from_secs(1);
/// The layer of a camera's full picture; mediasoup takes the top one of a
/// camera that has fewer.
pub(super) const FULL_LAYER: u8 = 2;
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
    if sub.consumer.layered() && sub.layer.load(Ordering::SeqCst) == FULL_LAYER {
        // Without the lower layer it takes the full one at once, as before.
        let _ = sharpen(&room.engine, sub, true).await;
    }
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

/// Gives a camera the layer its viewer asks for: a lower one at once, the full
/// one in its turn.
pub(super) async fn resize(
    engine: &Arc<Engine>,
    sub: &Arc<Subscription>,
    layer: u8,
) -> Result<(), SfuError> {
    sub.layer.store(layer, Ordering::SeqCst);
    if layer == FULL_LAYER {
        return sharpen(engine, sub, false).await;
    }
    let _gate = sub.gate.lock().await;
    prefer(engine, sub, layer).await
}

/// Gives a camera its full layer in its turn; until then what it has, or
/// `lower` the one below.
async fn sharpen(
    engine: &Arc<Engine>,
    sub: &Arc<Subscription>,
    lower: bool,
) -> Result<(), SfuError> {
    if sub.waits_for_turn.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let wait = sub.peer.line.turn(Instant::now());
    if wait.is_zero() {
        return take_turn(engine, sub).await;
    }
    let (engine_later, later) = (engine.clone(), Arc::downgrade(sub));
    tokio::spawn(async move {
        tokio::time::sleep(wait).await;
        if let Some(sub) = later.upgrade()
            && let Err(error) = take_turn(&engine_later, &sub).await
        {
            debug!(%error, "camera kept from its full layer");
        }
    });
    if lower {
        lower_until_turn(engine, sub).await?;
    }
    Ok(())
}

/// The layer below the full one, unless the camera's turn came first: that one
/// would then stay at half its size.
pub(super) async fn lower_until_turn(
    engine: &Arc<Engine>,
    sub: &Arc<Subscription>,
) -> Result<(), SfuError> {
    let _gate = sub.gate.lock().await;
    if !sub.waits_for_turn.load(Ordering::SeqCst) || sub.layer.load(Ordering::SeqCst) != FULL_LAYER
    {
        return Ok(());
    }
    prefer(engine, sub, FULL_LAYER - 1).await
}

/// The full layer, unless the viewer asked for less or hid it meanwhile.
async fn take_turn(engine: &Arc<Engine>, sub: &Arc<Subscription>) -> Result<(), SfuError> {
    let _gate = sub.gate.lock().await;
    sub.waits_for_turn.store(false, Ordering::SeqCst);
    if sub.rests() || sub.layer.load(Ordering::SeqCst) != FULL_LAYER {
        return Ok(());
    }
    prefer(engine, sub, FULL_LAYER).await
}

/// A camera's full layer dried up, or comes again (dry.rs).
pub(super) async fn full_layer_changed(
    engine: &Arc<Engine>,
    sub: &Arc<Subscription>,
    dry: bool,
) -> Result<(), SfuError> {
    if !dry {
        return sharpen(engine, sub, false).await;
    }
    let _gate = sub.gate.lock().await;
    prefer(engine, sub, sub.layer.load(Ordering::SeqCst)).await
}

async fn prefer(engine: &Arc<Engine>, sub: &Arc<Subscription>, layer: u8) -> Result<(), SfuError> {
    let dry = sub.publication.full_layer.dry.load(Ordering::SeqCst);
    let layer = if dry {
        layer.min(FULL_LAYER - 1)
    } else {
        layer
    };
    // The layer before goes on until the next key frame.
    engine
        .native(sub.clone(), move |s| async move {
            s.consumer.prefer_layer(layer).await
        })
        .await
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
