//! Multi-seat deltas observed through actual Redis Pub/Sub.
use futures_util::StreamExt;
use gelabber_api::gateway::{
    Gateway,
    protocol::{ServerFrame, SigEvent, SigKind, TrackKind},
};
use std::time::Duration;
use tokio::sync::mpsc;
use uuid::Uuid;
fn gateway() -> Gateway {
    Gateway::new(
        redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap(),
        8,
        Duration::from_secs(10),
        Duration::from_secs(2),
    )
}
/// A process whose seats run out after 300 ms: it stands for one that
/// crashed and stopped refreshing them.
fn short_lived_gateway() -> Gateway {
    gateway().with_voice_lease(Duration::from_millis(300))
}
/// Until `api` no longer sees any seat on server `s`: their lease ran out.
async fn seats_ran_out(api: &Gateway, s: Uuid) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !api.voice_snapshot(s).await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the old seat's lease runs out");
}
async fn subscriber(c: Uuid) -> redis::aio::PubSub {
    let mut sub = redis::Client::open(std::env::var("REDIS_URL").unwrap())
        .unwrap()
        .get_async_pubsub()
        .await
        .unwrap();
    sub.subscribe(format!("gb:v:{c}")).await.unwrap();
    sub
}
async fn next(sub: &mut redis::aio::PubSub) -> SigEvent {
    let msg = tokio::time::timeout(Duration::from_secs(1), sub.on_message().next())
        .await
        .unwrap()
        .unwrap();
    serde_json::from_str(&msg.get_payload::<String>().unwrap()).unwrap()
}
async fn flags(sub: &mut redis::aio::PubSub, m: bool, d: bool) {
    let one = next(sub).await;
    assert_eq!((one.t, one.on), (SigKind::M, Some(m)));
    let two = next(sub).await;
    assert_eq!((two.t, two.on), (SigKind::D, Some(d)));
}
/// A leave that keeps another seat: the flags, then the watch set (#521).
async fn left(sub: &mut redis::aio::PubSub, m: bool, d: bool) {
    flags(sub, m, d).await;
    let set = next(sub).await;
    assert_eq!((set.t, set.w), (SigKind::W, Some(Vec::new())));
}
/// Nothing more on room `c`'s channel: a marker published now comes next.
/// Redis hands a subscriber the messages in the order it ran their
/// PUBLISH, and the gateway published before its call returned.
async fn quiet(sub: &mut redis::aio::PubSub, c: Uuid) {
    let mut conn = redis::Client::open(std::env::var("REDIS_URL").unwrap())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let _: i64 = redis::cmd("PUBLISH")
        .arg(format!("gb:v:{c}"))
        .arg("marker")
        .query_async(&mut conn)
        .await
        .unwrap();
    let msg = tokio::time::timeout(Duration::from_secs(5), sub.on_message().next())
        .await
        .expect("the marker arrives")
        .unwrap();
    assert_eq!(
        msg.get_payload::<String>().unwrap(),
        "marker",
        "no false global unpublish/leave"
    );
}

#[tokio::test]
async fn mute_deafen_and_leave_deltas_match_all_active_seats() {
    let g = gateway();
    let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (tx1, _rx1) = mpsc::channel::<ServerFrame>(128);
    let (a, _) = g.attach_session(u, "a".repeat(64), tx1).await;
    let (tx2, _rx2) = mpsc::channel::<ServerFrame>(128);
    let (b, _) = g.attach_session(u, "b".repeat(64), tx2).await;
    g.join_voice(a, u, s, c).await.unwrap();
    g.join_voice(b, u, s, c).await.unwrap();
    let mut sub = subscriber(c).await;
    g.set_voice_mute(a, u, s, c, true).await.unwrap();
    let delta = next(&mut sub).await;
    assert_eq!((delta.t, delta.on), (SigKind::M, Some(false)));
    g.set_voice_deafen(a, u, s, c, true).await.unwrap();
    let delta = next(&mut sub).await;
    assert_eq!((delta.t, delta.on), (SigKind::D, Some(false)));
    let delta = next(&mut sub).await;
    assert_eq!((delta.t, delta.on), (SigKind::M, Some(false)));
    g.set_voice_mute(b, u, s, c, true).await.unwrap();
    let delta = next(&mut sub).await;
    assert_eq!((delta.t, delta.on), (SigKind::M, Some(true)));
    g.set_voice_deafen(b, u, s, c, true).await.unwrap();
    let delta = next(&mut sub).await;
    assert_eq!((delta.t, delta.on), (SigKind::D, Some(true)));
    let delta = next(&mut sub).await;
    assert_eq!((delta.t, delta.on), (SigKind::M, Some(true)));
    g.leave_voice(b, u, s, c).await.unwrap();
    left(&mut sub, true, true).await;
    let view = g.voice_snapshot(s).await.unwrap();
    assert!(view[0].m && view[0].d);
    // Idempotent join must preserve the existing muted/deafened aggregate.
    g.join_voice(a, u, s, c).await.unwrap();
    let joined = next(&mut sub).await;
    assert_eq!(joined.t, SigKind::J);
    assert_eq!((joined.m, joined.d), (Some(true), Some(true)));
    g.detach(a).await;
    g.detach(b).await;
}

#[tokio::test]
async fn a_disconnected_live_ends_only_if_it_does_not_return() {
    let old_api = short_lived_gateway();
    let api = gateway();
    let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (tx, _rx) = mpsc::channel(128);
    let (other, _) = api.attach_session(u, "a".repeat(64), tx).await;
    api.join_voice(other, u, s, c).await.unwrap();
    let (tx, _rx) = mpsc::channel(128);
    let (old, _) = old_api.attach_session(u, "b".repeat(64), tx).await;
    old_api.join_voice(old, u, s, c).await.unwrap();
    for kind in [TrackKind::S, TrackKind::Sa] {
        old_api
            .set_voice_pub(old, u, s, c, kind, true)
            .await
            .unwrap();
    }

    // GEL-493: a viewer ends its watch on the first screen unpublish,
    // even if the same Live is announced again on the very next frame.
    let mut sub = subscriber(c).await;
    old_api.detach(old).await;
    left(&mut sub, false, false).await;
    let (tx, _rx) = mpsc::channel(128);
    let (new, _) = api.attach_session(u, "b".repeat(64), tx).await;
    api.join_voice(new, u, s, c).await.unwrap();
    assert_eq!(next(&mut sub).await.t, SigKind::J);
    api.set_voice_pub(new, u, s, c, TrackKind::S, true)
        .await
        .unwrap();
    let published = next(&mut sub).await;
    assert_eq!((published.t, published.k), (SigKind::P, Some(TrackKind::S)));

    // Only the sound did not return. Its unpublish marks the end of
    // the reconnect grace, so the screen must still be there afterwards.
    let ended = next(&mut sub).await;
    assert_eq!((ended.t, ended.k), (SigKind::U, Some(TrackKind::Sa)));
    quiet(&mut sub, c).await;

    // This time the lost socket never comes back. Keep the other seat's
    // existing lease, but shorten the wait for the missing screen.
    let api = api.with_voice_lease(Duration::from_millis(300));
    api.detach(new).await;
    left(&mut sub, false, false).await;
    let ended = next(&mut sub).await;
    assert_eq!((ended.t, ended.k), (SigKind::U, Some(TrackKind::S)));
    api.detach(other).await;
}

#[tokio::test]
async fn a_live_that_reconnects_twice_within_the_grace_does_not_end() {
    let first_api = short_lived_gateway();
    let api = gateway();
    let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (tx, _rx) = mpsc::channel(128);
    let (other, _) = api.attach_session(u, "a".repeat(64), tx).await;
    api.join_voice(other, u, s, c).await.unwrap();
    let (tx, _rx) = mpsc::channel(128);
    let (first, _) = first_api.attach_session(u, "b".repeat(64), tx).await;
    first_api.join_voice(first, u, s, c).await.unwrap();
    for kind in [TrackKind::S, TrackKind::Sa] {
        first_api
            .set_voice_pub(first, u, s, c, kind, true)
            .await
            .unwrap();
    }

    let mut sub = subscriber(c).await;
    first_api.detach(first).await;
    left(&mut sub, false, false).await;
    let (tx, _rx) = mpsc::channel(128);
    let (second, _) = api.attach_session(u, "b".repeat(64), tx).await;
    api.join_voice(second, u, s, c).await.unwrap();
    assert_eq!(next(&mut sub).await.t, SigKind::J);
    api.set_voice_pub(second, u, s, c, TrackKind::S, true)
        .await
        .unwrap();
    assert_eq!(next(&mut sub).await.t, SigKind::P);

    // The second socket drops too, before the first one's grace is over.
    // The first grace must not end the screen of the second reconnect,
    // which still has its own grace. The sound only the first seat
    // published ends, and marks the end of the first grace.
    api.detach(second).await;
    left(&mut sub, false, false).await;
    let ended = next(&mut sub).await;
    assert_eq!((ended.t, ended.k), (SigKind::U, Some(TrackKind::Sa)));
    quiet(&mut sub, c).await;
    api.detach(other).await;
}

#[tokio::test]
async fn stopping_a_live_or_leaving_with_another_seat_ends_watches_immediately() {
    let api = gateway();
    let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (tx, _rx) = mpsc::channel(128);
    let (other, _) = api.attach_session(u, "a".repeat(64), tx).await;
    api.join_voice(other, u, s, c).await.unwrap();
    let (tx, _rx) = mpsc::channel(128);
    let (owner, _) = api.attach_session(u, "b".repeat(64), tx).await;
    api.join_voice(owner, u, s, c).await.unwrap();
    let mut sub = subscriber(c).await;
    for leave in [false, true] {
        api.set_voice_pub(owner, u, s, c, TrackKind::S, true)
            .await
            .unwrap();
        assert_eq!(next(&mut sub).await.t, SigKind::P);
        if leave {
            api.leave_voice(owner, u, s, c).await.unwrap();
            flags(&mut sub, false, false).await;
        } else {
            api.set_voice_pub(owner, u, s, c, TrackKind::S, false)
                .await
                .unwrap();
        }
        // A later mute must never overtake the end of the Live.
        api.set_voice_mute(other, u, s, c, false).await.unwrap();
        let ended = next(&mut sub).await;
        assert_eq!((ended.t, ended.k), (SigKind::U, Some(TrackKind::S)));
        if leave {
            assert_eq!(next(&mut sub).await.t, SigKind::W);
        }
        assert_eq!(next(&mut sub).await.t, SigKind::M);
    }
    api.detach(other).await;
    api.detach(owner).await;
}

#[tokio::test]
async fn stale_refresh_and_leave_do_not_unpublish_same_user_replacement_screen() {
    let old_api = short_lived_gateway();
    let new_api = gateway();
    let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (tx, _rx) = mpsc::channel::<ServerFrame>(128);
    let (old, _) = old_api.attach_session(u, "a".repeat(64), tx).await;
    old_api.join_voice(old, u, s, c).await.unwrap();
    old_api
        .set_voice_pub(old, u, s, c, TrackKind::S, true)
        .await
        .unwrap();
    seats_ran_out(&new_api, s).await;
    let (tx, _rx2) = mpsc::channel::<ServerFrame>(128);
    let (new, _) = new_api.attach_session(u, "b".repeat(64), tx).await;
    new_api.join_voice(new, u, s, c).await.unwrap();
    let mut sub = subscriber(c).await;
    new_api
        .set_voice_pub(new, u, s, c, TrackKind::S, true)
        .await
        .unwrap();
    let started = next(&mut sub).await;
    assert_eq!((started.t, started.k), (SigKind::P, Some(TrackKind::S)));
    old_api.refresh_voice(old).await.unwrap();
    quiet(&mut sub, c).await;
    old_api.leave_voice(old, u, s, c).await.unwrap();
    left(&mut sub, false, false).await;
    quiet(&mut sub, c).await;
    assert!(new_api.voice_snapshot(s).await.unwrap()[0].s);
    old_api.detach(old).await;
    new_api.detach(new).await;
}

#[tokio::test]
async fn unpublish_and_leave_keep_another_seats_camera_publication() {
    let g = gateway();
    let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (tx, _rx) = mpsc::channel::<ServerFrame>(128);
    let (a, _) = g.attach_session(u, "a".repeat(64), tx).await;
    let (tx, _rx2) = mpsc::channel::<ServerFrame>(128);
    let (b, _) = g.attach_session(u, "b".repeat(64), tx).await;
    g.join_voice(a, u, s, c).await.unwrap();
    g.join_voice(b, u, s, c).await.unwrap();
    g.set_voice_pub(a, u, s, c, TrackKind::V, true)
        .await
        .unwrap();
    g.set_voice_pub(b, u, s, c, TrackKind::V, true)
        .await
        .unwrap();
    let mut sub = subscriber(c).await;
    g.set_voice_pub(a, u, s, c, TrackKind::V, false)
        .await
        .unwrap();
    quiet(&mut sub, c).await;
    g.leave_voice(a, u, s, c).await.unwrap();
    left(&mut sub, false, false).await;
    quiet(&mut sub, c).await;
    g.set_voice_pub(b, u, s, c, TrackKind::V, false)
        .await
        .unwrap();
    let ended = next(&mut sub).await;
    assert_eq!((ended.t, ended.k), (SigKind::U, Some(TrackKind::V)));
    g.detach(a).await;
    g.detach(b).await;
}

/// GEL-165: whoever subscribes after a camera came on learns of it from the
/// snapshot, whichever of the person's seats publishes it.
#[tokio::test]
async fn the_snapshot_says_whose_camera_is_on() {
    let g = gateway();
    let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
    let (filming, other) = (Uuid::new_v4(), Uuid::new_v4());
    let (tx, _rx) = mpsc::channel::<ServerFrame>(128);
    let (a, _) = g.attach_session(filming, "a".repeat(64), tx.clone()).await;
    let (b, _) = g.attach_session(filming, "b".repeat(64), tx.clone()).await;
    let (o, _) = g.attach_session(other, "c".repeat(64), tx).await;
    for (id, u) in [(a, filming), (b, filming), (o, other)] {
        g.join_voice(id, u, s, c).await.unwrap();
    }
    let cameras = async || -> Vec<Uuid> {
        let rows = g.voice_snapshot(s).await.unwrap();
        assert_eq!(rows.len(), 2);
        rows.iter().filter(|row| row.v).map(|row| row.u).collect()
    };
    assert!(cameras().await.is_empty());
    g.set_voice_pub(b, filming, s, c, TrackKind::V, true)
        .await
        .unwrap();
    assert_eq!(cameras().await, [filming]);
    g.set_voice_pub(b, filming, s, c, TrackKind::V, false)
        .await
        .unwrap();
    assert!(cameras().await.is_empty());
    for id in [a, b, o] {
        g.detach(id).await;
    }
}

#[tokio::test]
async fn stale_audio_refresh_preserves_same_user_replacement_screen_audio() {
    let old_api = short_lived_gateway();
    let new_api = gateway();
    let (u, s, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    let (old_tx, _old_rx) = mpsc::channel::<ServerFrame>(128);
    let (old, _) = old_api.attach_session(u, "a".repeat(64), old_tx).await;
    old_api.join_voice(old, u, s, c).await.unwrap();
    for kind in [TrackKind::S, TrackKind::Sa] {
        old_api
            .set_voice_pub(old, u, s, c, kind, true)
            .await
            .unwrap();
    }
    seats_ran_out(&new_api, s).await;
    let (new_tx, _new_rx) = mpsc::channel::<ServerFrame>(128);
    let (new, _) = new_api.attach_session(u, "b".repeat(64), new_tx).await;
    new_api.join_voice(new, u, s, c).await.unwrap();
    let mut sub = subscriber(c).await;
    for kind in [TrackKind::S, TrackKind::Sa] {
        new_api
            .set_voice_pub(new, u, s, c, kind, true)
            .await
            .unwrap();
        let event = next(&mut sub).await;
        assert_eq!((event.t, event.k), (SigKind::P, Some(kind)));
    }
    old_api.refresh_voice(old).await.unwrap();
    quiet(&mut sub, c).await;
    old_api.leave_voice(old, u, s, c).await.unwrap();
    left(&mut sub, false, false).await;
    quiet(&mut sub, c).await;
    let (observer_tx, _observer_rx) = mpsc::channel::<ServerFrame>(128);
    let observer_user = Uuid::new_v4();
    let (observer, _) = new_api
        .attach_session(observer_user, "c".repeat(64), observer_tx)
        .await;
    let snapshot = new_api
        .join_voice(observer, observer_user, s, c)
        .await
        .unwrap()
        .snapshot;
    assert!(snapshot.iter().any(|event| event.k == Some(TrackKind::S)));
    assert!(snapshot.iter().any(|event| event.k == Some(TrackKind::Sa)));
    old_api.detach(old).await;
    new_api.detach(new).await;
    new_api.detach(observer).await;
}
