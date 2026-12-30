//! Native mediasoup resource/authority boundaries over the public v4 protocol.
//! Real decoded A/V and loss/keyframe recovery are covered by the browser suite.
use crate::support::authority;
use crate::support::control;
use control::{Peer, produce, serve};
use futures_util::{SinkExt, StreamExt};
use gelabber_media::ws::MAX_FRAME;
use gelabber_shared::ticket::{self, TicketClaim};
use serde_json::{Value, json};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;
/// A member who may speak and show a camera but not go live.
fn claim(user: Uuid, server: Uuid, channel: Uuid) -> TicketClaim {
    TicketClaim {
        u: user,
        s: server,
        c: channel,
        g: false,
        a: true,
        v: true,
        h: true,
    }
}
async fn member(
    state: &gelabber_media::AppState,
    user: Uuid,
    server: Uuid,
    channel: Uuid,
) -> (String, authority::TestAuthority) {
    ticketed(state, claim(user, server, channel)).await
}
/// A member whose ticket carries `go_live`, so it may share a screen.
async fn streamer(
    state: &gelabber_media::AppState,
    user: Uuid,
    server: Uuid,
    channel: Uuid,
) -> (String, authority::TestAuthority) {
    let claim = TicketClaim {
        g: true,
        ..claim(user, server, channel)
    };
    ticketed(state, claim).await
}
async fn ticketed(
    state: &gelabber_media::AppState,
    claim: TicketClaim,
) -> (String, authority::TestAuthority) {
    let code = ticket::generate();
    let lease = authority::mint(&state.redis, &code, claim).await;
    (code, lease)
}
/// The request was refused with `code`: `forbidden` for what belongs to
/// another peer or does not match, `bad_request` for what cannot be.
fn denied(value: &Value, code: &str) {
    assert_eq!(
        value["op"], "err",
        "unauthorized operation accepted: {value}"
    );
    assert_eq!(value["e"], code, "{value}");
}
/// A frame of [`MAX_FRAME`] bytes is read; one byte more ends the socket
/// before it is decoded.
#[tokio::test]
async fn an_oversized_frame_ends_the_socket() {
    let (addr, _state) = serve().await;
    // Valid but for its length: blanks may follow the frame.
    let join = r#"{"op":"j","tk":"abcdefghjkmn"}"#;
    for (len, answered) in [(MAX_FRAME, true), (MAX_FRAME + 1, false)] {
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/media/ws"))
            .await
            .unwrap();
        let frame = join.to_owned() + &" ".repeat(len - join.len());
        ws.send(Message::Text(frame.into())).await.unwrap();
        let next = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("an answer or the end of the socket");
        assert_eq!(
            matches!(next, Some(Ok(Message::Text(_)))),
            answered,
            "{next:?}"
        );
    }
}
#[tokio::test]
async fn sdk_empty_video_cname_does_not_poison_transport_for_later_audio() {
    let (addr, state) = serve().await;
    let server = Uuid::new_v4();
    let channel = Uuid::new_v4();
    let owner = Uuid::new_v4();
    let (a, _la) = streamer(&state, owner, server, channel).await;
    let (b, _lb) = member(&state, Uuid::new_v4(), server, channel).await;
    let mut publisher = Peer::join(addr, &a).await;
    let mut viewer = Peer::join(addr, &b).await;
    publisher.transport("send").await;
    viewer.receive().await;
    viewer
        .ok(json!({"op":"w","u":owner,"k":"s","on":true}))
        .await;
    // Chrome's public SDK can supply an empty CNAME for RID-only simulcast.
    // Rust's public transport API generates a transport CNAME when it is absent.
    let mut screen = produce("s", Uuid::new_v4(), None);
    screen["rtp"]["rtcp"]["cname"] = json!("");
    publisher.ok(screen).await;
    let video = viewer.event("consumer").await;
    assert_eq!(video["k"], "s");
    let cname = video["rtpParameters"]["rtcp"]["cname"].as_str().unwrap();
    assert!(!cname.is_empty());
    publisher.ok(produce("a", Uuid::new_v4(), None)).await;
    let audio = viewer.event("consumer").await;
    assert_eq!(audio["k"], "a");
    assert!(
        !audio["rtpParameters"]["rtcp"]["cname"]
            .as_str()
            .unwrap()
            .is_empty()
    );
    publisher.close().await;
    viewer.close().await;
}
#[tokio::test]
async fn native_transport_ids_and_directions_are_peer_scoped() {
    let (addr, state) = serve().await;
    let server = Uuid::new_v4();
    let channel = Uuid::new_v4();
    let (a, _la) = member(&state, Uuid::new_v4(), server, channel).await;
    let (b, _lb) = member(&state, Uuid::new_v4(), server, channel).await;
    let mut a = Peer::join(addr, &a).await;
    let mut b = Peer::join(addr, &b).await;
    let transport = a.transport("send").await;
    denied(
        &b.rpc(json!({"op":"restartIce","transportId":transport}))
            .await,
        "forbidden",
    );
    denied(
        &b.rpc(json!({"op":"closeTransport","transportId":transport}))
            .await,
        "forbidden",
    );
    denied(
        &a.rpc(json!({"op":"transport","direction":"send"})).await,
        "bad_request",
    );
    let restart = a
        .ok(json!({"op":"restartIce","transportId":transport}))
        .await;
    assert!(restart["iceParameters"]["usernameFragment"].is_string());
    a.ok(json!({"op":"closeTransport","transportId":transport}))
        .await;
    let next = a.transport("send").await;
    assert_ne!(next, transport);
    a.close().await;
    b.close().await;
}
#[tokio::test]
async fn publication_identity_survives_replacement_and_late_old_cleanup() {
    let (addr, state) = serve().await;
    let (code, _lease) = member(&state, Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()).await;
    let mut peer = Peer::join(addr, &code).await;
    peer.transport("send").await;
    let epoch = Uuid::new_v4();
    let first = peer.ok(produce("a", epoch, None)).await;
    let old = first["producerId"].as_str().unwrap();
    let mut replacement = produce("a", epoch, None);
    replacement["expectedOldProducerId"] = json!(old);
    let next = peer.ok(replacement).await;
    assert_ne!(first["producerId"], next["producerId"]);
    peer.ok(json!({"op":"closeProducer","producerId":old}))
        .await;
    peer.ok(json!({"op":"pauseProducer","producerId":next["producerId"]}))
        .await;
    peer.ok(json!({"op":"resumeProducer","producerId":next["producerId"]}))
        .await;
    denied(
        &peer.rpc(produce("a", Uuid::new_v4(), None)).await,
        "forbidden",
    );
    peer.close().await;
}
#[tokio::test]
async fn screen_and_its_sound_need_the_go_live_grant() {
    let (addr, state) = serve().await;
    let (code, _lease) = member(&state, Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()).await;
    let mut peer = Peer::join(addr, &code).await;
    peer.transport("send").await;
    let epoch = Uuid::new_v4();
    let refused = peer.rpc(produce("s", epoch, None)).await;
    denied(&refused, "forbidden");
    let refused = peer.rpc(produce("sa", epoch, Some("any-parent"))).await;
    assert_eq!(refused["e"], "forbidden", "{refused}");
    // Microphone and camera follow their own grants.
    peer.ok(produce("a", Uuid::new_v4(), None)).await;
    peer.ok(produce("v", Uuid::new_v4(), None)).await;
    peer.close().await;
}
#[tokio::test]
async fn microphone_needs_the_speak_grant_and_camera_the_camera_grant() {
    let (addr, state) = serve().await;
    let (server, channel) = (Uuid::new_v4(), Uuid::new_v4());
    let listener = TicketClaim {
        a: false,
        ..claim(Uuid::new_v4(), server, channel)
    };
    let (code, _lease) = ticketed(&state, listener).await;
    let mut peer = Peer::join(addr, &code).await;
    peer.transport("send").await;
    denied(
        &peer.rpc(produce("a", Uuid::new_v4(), None)).await,
        "forbidden",
    );
    peer.ok(produce("v", Uuid::new_v4(), None)).await;
    peer.close().await;

    let camera_shy = TicketClaim {
        v: false,
        ..claim(Uuid::new_v4(), server, channel)
    };
    let (code, _lease) = ticketed(&state, camera_shy).await;
    let mut peer = Peer::join(addr, &code).await;
    peer.transport("send").await;
    denied(
        &peer.rpc(produce("v", Uuid::new_v4(), None)).await,
        "forbidden",
    );
    peer.ok(produce("a", Uuid::new_v4(), None)).await;
    peer.close().await;
}
#[tokio::test]
async fn source_audio_requires_exact_live_parent_and_capture_epoch() {
    let (addr, state) = serve().await;
    let (code, _lease) = streamer(&state, Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()).await;
    let mut peer = Peer::join(addr, &code).await;
    peer.transport("send").await;
    let epoch = Uuid::new_v4();
    denied(&peer.rpc(produce("sa", epoch, None)).await, "forbidden");
    let screen = peer.ok(produce("s", epoch, None)).await;
    let parent = screen["producerId"].as_str().unwrap();
    denied(
        &peer.rpc(produce("sa", Uuid::new_v4(), Some(parent))).await,
        "forbidden",
    );
    denied(
        &peer.rpc(produce("sa", epoch, Some("foreign-parent"))).await,
        "forbidden",
    );
    let audio = peer.ok(produce("sa", epoch, Some(parent))).await;
    peer.ok(json!({"op":"closeProducer","producerId":parent}))
        .await;
    denied(
        &peer.rpc(produce("sa", epoch, Some(parent))).await,
        "forbidden",
    );
    peer.ok(json!({"op":"closeProducer","producerId":audio["producerId"]}))
        .await;
    peer.close().await;
}
#[tokio::test]
async fn consumer_is_paused_until_exact_generation_ready_and_watch_off_stops_native_consumer() {
    let (addr, state) = serve().await;
    let server = Uuid::new_v4();
    let channel = Uuid::new_v4();
    let owner = Uuid::new_v4();
    let (a, _la) = streamer(&state, owner, server, channel).await;
    let (b, _lb) = member(&state, Uuid::new_v4(), server, channel).await;
    let mut publisher = Peer::join(addr, &a).await;
    let mut viewer = Peer::join(addr, &b).await;
    publisher.transport("send").await;
    viewer.receive().await;
    viewer
        .ok(json!({"op":"w","u":owner,"k":"s","on":true}))
        .await;
    let epoch = Uuid::new_v4();
    publisher.ok(produce("s", epoch, None)).await;
    let event = viewer.event("consumer").await;
    assert_eq!(event["owner"], owner.to_string());
    assert_eq!(event["k"], "s");
    assert_eq!(event["epoch"], epoch.to_string());
    denied(&viewer.rpc(json!({"op":"consumerReady","consumerId":event["consumerId"],"generation":Uuid::new_v4()})).await, "forbidden");
    viewer.ok(json!({"op":"consumerReady","consumerId":event["consumerId"],"generation":event["generation"]})).await;
    denied(&publisher.rpc(json!({"op":"consumerReady","consumerId":event["consumerId"],"generation":event["generation"]})).await, "forbidden");
    viewer
        .ok(json!({"op":"w","u":owner,"k":"s","on":false}))
        .await;
    let closed = viewer.event("consumerClosed").await;
    assert_eq!(closed["consumerId"], event["consumerId"]);
    denied(&viewer.rpc(json!({"op":"consumerReady","consumerId":event["consumerId"],"generation":event["generation"]})).await, "forbidden");
    viewer
        .ok(json!({"op":"w","u":owner,"k":"s","on":true}))
        .await;
    let next = viewer.event("consumer").await;
    assert_ne!(next["consumerId"], event["consumerId"]);
    assert_ne!(next["generation"], event["generation"]);
    viewer.close().await;
    publisher.close().await;
}
#[tokio::test]
async fn audio_and_camera_automatic_consumers_remain_distinct_and_audio_parent_watch_is_shared() {
    let (addr, state) = serve().await;
    let server = Uuid::new_v4();
    let channel = Uuid::new_v4();
    let owner = Uuid::new_v4();
    let (a, _la) = streamer(&state, owner, server, channel).await;
    let (b, _lb) = member(&state, Uuid::new_v4(), server, channel).await;
    let mut publisher = Peer::join(addr, &a).await;
    let mut viewer = Peer::join(addr, &b).await;
    publisher.transport("send").await;
    viewer.receive().await;
    let mic = publisher.ok(produce("a", Uuid::new_v4(), None)).await;
    let camera = publisher.ok(produce("v", Uuid::new_v4(), None)).await;
    let a = viewer.event("consumer").await;
    let v = viewer.event("consumer").await;
    assert_ne!(a["consumerId"], v["consumerId"]);
    assert!([a["producerId"].clone(), v["producerId"].clone()].contains(&mic["producerId"]));
    assert!([a["producerId"].clone(), v["producerId"].clone()].contains(&camera["producerId"]));
    let epoch = Uuid::new_v4();
    let screen = publisher.ok(produce("s", epoch, None)).await;
    let audio = publisher
        .ok(produce("sa", epoch, screen["producerId"].as_str()))
        .await;
    viewer
        .ok(json!({"op":"w","u":owner,"k":"s","on":true}))
        .await;
    let s = viewer.event("consumer").await;
    let sa = viewer.event("consumer").await;
    let pair = [s, sa];
    let audio_event = pair.iter().find(|e| e["k"] == "sa").unwrap();
    assert_eq!(audio_event["parent"], screen["producerId"]);
    assert_eq!(audio_event["producerId"], audio["producerId"]);
    viewer
        .ok(json!({"op":"w","u":owner,"k":"s","on":false}))
        .await;
    let first = viewer.event("consumerClosed").await;
    let second = viewer.event("consumerClosed").await;
    assert_ne!(first["consumerId"], second["consumerId"]);
    publisher
        .ok(json!({"op":"pauseProducer","producerId":mic["producerId"]}))
        .await;
    let state_event = viewer.event("consumerState").await;
    assert_eq!(state_event["paused"], true);
    viewer.close().await;
    publisher.close().await;
}
/// GEL-180: the kinds of the consumers announced to `viewer` so far.
async fn announced(viewer: &mut Peer) -> Vec<String> {
    // Answered after everything the service sent before it.
    viewer.ok(json!({"op":"viewMode","u":Uuid::new_v4()})).await;
    let (consumers, rest): (Vec<_>, Vec<_>) =
        viewer.events.drain(..).partition(|e| e["op"] == "consumer");
    viewer.events = rest.into();
    let mut kinds: Vec<_> = consumers
        .iter()
        .map(|e| e["k"].as_str().unwrap().to_owned())
        .collect();
    kinds.sort();
    kinds
}
#[tokio::test]
async fn a_hidden_camera_is_not_consumed_and_comes_back_when_shown() {
    let (addr, state) = serve().await;
    let server = Uuid::new_v4();
    let channel = Uuid::new_v4();
    let (owner, watcher) = (Uuid::new_v4(), Uuid::new_v4());
    let (a, _la) = streamer(&state, owner, server, channel).await;
    let (b, _lb) = member(&state, watcher, server, channel).await;
    let (c, _lc) = member(&state, Uuid::new_v4(), server, channel).await;
    let mut viewer = Peer::join(addr, &b).await;
    // Hidden before the owner is there, as a client does after its join.
    let camera = |on: bool| json!({"op":"w","u":owner,"k":"v","on":on});
    viewer.ok(camera(false)).await;
    viewer.receive().await;
    let mut other = Peer::join(addr, &c).await;
    other.receive().await;
    let mut publisher = Peer::join(addr, &a).await;
    publisher.transport("send").await;
    let first = publisher.ok(produce("v", Uuid::new_v4(), None)).await;
    // Everyone else still receives it, and the viewer the owner's sound.
    assert_eq!(other.event("consumer").await["k"], "v");
    publisher.ok(produce("a", Uuid::new_v4(), None)).await;
    assert_eq!(viewer.event("consumer").await["k"], "a");
    assert!(announced(&mut viewer).await.is_empty());
    // A Live is watched apart from the camera.
    viewer
        .ok(json!({"op":"w","u":owner,"k":"s","on":true}))
        .await;
    publisher.ok(produce("s", Uuid::new_v4(), None)).await;
    assert_eq!(viewer.event("consumer").await["k"], "s");
    assert!(announced(&mut viewer).await.is_empty());

    viewer.ok(camera(true)).await;
    let shown = viewer.event("consumer").await;
    assert_eq!(shown["producerId"], first["producerId"]);
    // Hiding a running camera stops its consumer, once.
    for _ in 0..2 {
        viewer.ok(camera(false)).await;
    }
    let closed = viewer.event("consumerClosed").await;
    assert_eq!(closed["consumerId"], shown["consumerId"]);
    denied(&viewer.rpc(json!({"op":"consumerReady","consumerId":shown["consumerId"],"generation":shown["generation"]})).await, "forbidden");
    assert!(announced(&mut viewer).await.is_empty());
    viewer.ok(camera(true)).await;
    let again = viewer.event("consumer").await;
    assert_eq!(again["producerId"], first["producerId"]);
    assert_ne!(again["consumerId"], shown["consumerId"]);
    denied(
        &viewer
            .rpc(json!({"op":"w","u":watcher,"k":"v","on":false}))
            .await,
        "forbidden",
    );
    for peer in [&mut viewer, &mut other, &mut publisher] {
        peer.close().await;
    }
}
/// GEL-180: hidden cameras have a limit of their own, a full room, and
/// take nothing from the 64 Lives one can watch.
#[tokio::test]
async fn hidden_cameras_and_watched_lives_have_separate_limits() {
    let (addr, state) = serve().await;
    let (code, _lease) = member(&state, Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()).await;
    let mut peer = Peer::join(addr, &code).await;
    let w = |kind: &str, on: bool| json!({"op":"w","u":Uuid::new_v4(),"k":kind,"on":on});
    for _ in 0..256 {
        peer.ok(w("v", false)).await;
    }
    denied(&peer.rpc(w("v", false)).await, "bad_request");
    for _ in 0..64 {
        peer.ok(w("s", true)).await;
    }
    denied(&peer.rpc(w("s", true)).await, "bad_request");
    peer.close().await;
}
#[tokio::test]
async fn malformed_rtp_cannot_reserve_a_source_or_hide_later_success() {
    let (addr, state) = serve().await;
    let (code, _lease) = member(&state, Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()).await;
    let mut peer = Peer::join(addr, &code).await;
    peer.transport("send").await;
    let mut bad = produce("v", Uuid::new_v4(), None);
    bad["rtp"] = json!({});
    denied(&peer.rpc(bad).await, "bad_request");
    peer.ok(produce("v", Uuid::new_v4(), None)).await;
    peer.close().await;
    tokio::time::timeout(Duration::from_secs(1), async {
        while state.sfu.room_count() != 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("all room resources return");
    let metrics = state.sfu.metrics_text();
    assert!(metrics.contains("gelabber_media_peers 0"), "{metrics}");
}

#[tokio::test]
async fn failed_consumer_reannounces_without_an_unrelated_publication() {
    let (addr, state) = serve().await;
    let server = Uuid::new_v4();
    let channel = Uuid::new_v4();
    let (a, _la) = member(&state, Uuid::new_v4(), server, channel).await;
    let (b, _lb) = member(&state, Uuid::new_v4(), server, channel).await;
    let mut publisher = Peer::join(addr, &a).await;
    let mut viewer = Peer::join(addr, &b).await;
    publisher.transport("send").await;
    viewer.receive().await;
    publisher.ok(produce("a", Uuid::new_v4(), None)).await;
    let old = viewer.event("consumer").await;
    viewer.ok(json!({"op":"consumerFailed","consumerId":old["consumerId"],"generation":old["generation"]})).await;
    let next = viewer.event("consumer").await;
    assert_eq!(old["producerId"], next["producerId"]);
    assert_ne!(old["consumerId"], next["consumerId"]);
    assert_ne!(old["generation"], next["generation"]);
    viewer.ok(json!({"op":"consumerReady","consumerId":next["consumerId"],"generation":next["generation"]})).await;
    viewer.close().await;
    publisher.close().await;
}

#[tokio::test]
async fn large_room_announcements_and_camera_churn_preserve_microphones() {
    // Native control/resources only: this is not decoded RTP or an A/V load benchmark.
    let (addr, state) = serve().await;
    let server = Uuid::new_v4();
    let channel = Uuid::new_v4();
    let mut leases = Vec::new();
    let mut publishers = Vec::new();
    for _ in 0..34 {
        let (code, lease) = member(&state, Uuid::new_v4(), server, channel).await;
        leases.push(lease);
        let mut peer = Peer::join(addr, &code).await;
        peer.transport("send").await;
        let mic = peer.ok(produce("a", Uuid::new_v4(), None)).await;
        let camera = peer.ok(produce("v", Uuid::new_v4(), None)).await;
        publishers.push((
            peer,
            mic["producerId"].clone(),
            camera["producerId"].clone(),
        ));
    }
    let (code, lease) = member(&state, Uuid::new_v4(), server, channel).await;
    leases.push(lease);
    let mut viewer = Peer::join(addr, &code).await;
    viewer.receive().await;
    let mut received = std::collections::HashSet::new();
    for _ in 0..68 {
        let event = viewer.event("consumer").await;
        assert!(received.insert(event["producerId"].as_str().unwrap().to_owned()));
        viewer.ok(json!({"op":"consumerReady","consumerId":event["consumerId"],"generation":event["generation"]})).await;
    }
    for (peer, mic, camera) in publishers.iter_mut().take(8) {
        peer.ok(json!({"op":"closeProducer","producerId":camera}))
            .await;
        peer.ok(produce("v", Uuid::new_v4(), None)).await;
        let closed = viewer.event("consumerClosed").await;
        assert!(closed["consumerId"].is_string());
        let opened = viewer.event("consumer").await;
        assert_eq!(opened["k"], "v");
        // The same original mic still exists and accepts native operations.
        peer.ok(json!({"op":"pauseProducer","producerId":mic}))
            .await;
        peer.ok(json!({"op":"resumeProducer","producerId":mic}))
            .await;
    }
    assert!(state.sfu.ready());
    assert!(
        state
            .sfu
            .metrics_text()
            .contains("gelabber_media_outbound_overflows_total 0")
    );
    viewer.close().await;
    for (mut peer, _, _) in publishers {
        peer.close().await;
    }
}
