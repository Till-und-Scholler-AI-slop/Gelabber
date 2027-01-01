use super::*;
use super::{
    rpc::{gateway_transport_options, note_consumer_failure},
    stop::stop_batch,
};
use gelabber_shared::ticket::{TicketAuthorization, TicketClaim};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn first_engine(sfu: &Sfu) -> Arc<Engine> {
    sfu.engines.lock().unwrap()[0].clone()
}

fn receiver(codecs: Value) -> RtpCapabilities {
    serde_json::from_value(json!({ "codecs": codecs, "headerExtensions": [] })).unwrap()
}

#[test]
fn av1_and_vp9_come_as_one_stream() {
    let sent = |mime: &str, layers: usize| -> RtpParameters {
        let encodings: Vec<Value> = (0..layers)
            .map(|layer| json!({ "ssrc": 1000 + layer, "rid": format!("r{layer}") }))
            .collect();
        serde_json::from_value(json!({
            "codecs": [{"mimeType": mime, "payloadType": 45, "clockRate": 90000}],
            "encodings": encodings,
            "headerExtensions": [],
            "rtcp": { "reducedSize": true },
        }))
        .unwrap()
    };
    for mime in ["video/AV1", "video/VP9"] {
        assert!(validate_parameters(SourceKind::Camera, &sent(mime, 1)).is_ok());
        assert!(matches!(
            validate_parameters(SourceKind::Screen, &sent(mime, 2)),
            Err(SfuError::UnsupportedCodec)
        ));
    }
    for mime in ["video/VP8", "video/H264"] {
        assert!(validate_parameters(SourceKind::Camera, &sent(mime, 2)).is_ok());
        assert!(validate_parameters(SourceKind::Camera, &sent(mime, 3)).is_ok());
        assert!(matches!(
            validate_parameters(SourceKind::Camera, &sent(mime, 4)),
            Err(SfuError::BadAnnounce)
        ));
    }
}

#[test]
fn video_codecs_are_those_every_receiver_decodes() {
    let h264 = |profile: &str, mode: u8| {
        json!({"kind":"video","mimeType":"video/H264","clockRate":90000,"preferredPayloadType":102,
            "parameters":{"profile-level-id":profile,"packetization-mode":mode}})
    };
    let vp8 =
        json!({"kind":"video","mimeType":"video/VP8","clockRate":90000,"preferredPayloadType":96});
    let av1 =
        json!({"kind":"video","mimeType":"video/AV1","clockRate":90000,"preferredPayloadType":45});
    let opus = json!({"kind":"audio","mimeType":"audio/opus","clockRate":48000,"channels":2,"preferredPayloadType":111});
    let none: [RtpCapabilities; 0] = [];
    assert_eq!(
        common_video_codecs(none.iter()),
        ["video/vp8", "video/vp9", "video/h264", "video/av1"]
    );
    let chrome = receiver(json!([opus, vp8, h264("42e01f", 1), av1]));
    let desktop = receiver(json!([opus, vp8, h264("42e01f", 1)]));
    assert_eq!(
        common_video_codecs([&chrome].into_iter()),
        ["video/vp8", "video/h264", "video/av1"]
    );
    assert_eq!(
        common_video_codecs([&chrome, &desktop].into_iter()),
        ["video/vp8", "video/h264"]
    );
    // Firefox without its H264 plugin; decoders of plain Baseline, High
    // or mode 0 only.
    let firefox = receiver(json!([opus, vp8, av1]));
    let high_only = receiver(json!([
        opus,
        vp8,
        h264("42001f", 1),
        h264("640032", 1),
        h264("42e01f", 0)
    ]));
    assert_eq!(
        common_video_codecs([&chrome, &firefox].into_iter()),
        ["video/vp8", "video/av1"]
    );
    assert_eq!(common_video_codecs([&high_only].into_iter()), ["video/vp8"]);
    // A room starts with the set of no receivers: peers that state no
    // capabilities (old clients, tests) are never sent a codecs frame.
    assert!(RoomData::default().update_video_codecs(None).is_none());
}

#[test]
fn consumer_failures_stop_retrying_per_producer() {
    let mut failed = HashMap::new();
    let live = |id: &str| id != "gone";
    failed.insert("gone".to_owned(), 3);
    for _ in 1..CONSUMER_FAILURE_LIMIT {
        assert!(note_consumer_failure(&mut failed, live, "a".to_owned()));
    }
    assert!(!note_consumer_failure(&mut failed, live, "a".to_owned()));
    assert!(!failed.contains_key("gone"));
    // Another producer, e.g. the same source republished, has its own budget.
    assert!(note_consumer_failure(&mut failed, live, "b".to_owned()));
    assert!(!note_consumer_failure(&mut failed, live, "a".to_owned()));
    assert_eq!(failed["a"], CONSUMER_FAILURE_LIMIT + 1);
}

#[tokio::test]
async fn stop_batch_deadline_includes_queued_unpaused_resources() {
    let started = Arc::new(AtomicUsize::new(0));
    let paused = Arc::new(AtomicUsize::new(0));
    let jobs = (0..=STOP_CONCURRENCY).map(|index| {
        let started = started.clone();
        let paused = paused.clone();
        async move {
            started.fetch_add(1, Ordering::SeqCst);
            if index < STOP_CONCURRENCY {
                std::future::pending::<()>().await;
            }
            paused.fetch_add(1, Ordering::SeqCst);
        }
    });
    assert!(stop_batch(jobs).await.is_err());
    assert_eq!(started.load(Ordering::SeqCst), STOP_CONCURRENCY);
    assert_eq!(paused.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn stop_batch_waits_for_concurrent_pause_acknowledgements() {
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let paused = Arc::new(AtomicUsize::new(0));
    let jobs = (0..2).map(|_| {
        let barrier = barrier.clone();
        let paused = paused.clone();
        async move {
            barrier.wait().await;
            paused.fetch_add(1, Ordering::SeqCst);
        }
    });
    assert!(stop_batch(jobs).await.is_ok());
    assert_eq!(paused.load(Ordering::SeqCst), 2);
}

async fn router_and_transport(engine: &Arc<Engine>) -> (Router, WebRtcTransport) {
    let router = engine
        .native(engine.worker().unwrap(), |worker| async move {
            worker
                .create_router(RouterOptions::new(router_codecs().unwrap()))
                .await
        })
        .await
        .unwrap();
    let mut options = WebRtcTransportOptions::new_with_server(engine.server().unwrap());
    options.app_data = AppData::new(AtomicU64::new(0));
    let transport = engine
        .native(router.clone(), move |router| async move {
            router.create_webrtc_transport(options).await
        })
        .await
        .unwrap();
    (router, transport)
}

/// A member allowed everything, whose authority keys are not in Redis.
fn test_peer(channel: Uuid, out: mpsc::Sender<ServerFrame>) -> Arc<Peer> {
    Arc::new(Peer {
        id: PeerId(Uuid::new_v4()),
        authority: AuthorizedTicketClaim {
            claim: TicketClaim {
                u: Uuid::new_v4(),
                s: Uuid::new_v4(),
                c: channel,
                g: false,
                a: true,
                v: true,
                h: true,
            },
            auth: TicketAuthorization {
                session: Uuid::new_v4().simple().to_string().repeat(2),
                expires_at: 9_007_199_254_740_991,
                member: Uuid::new_v4(),
                channel: Uuid::new_v4(),
            },
        },
        grant: Grant::new(),
        out,
        rpc_gate: Mutex::new(()),
        line: Arc::default(),
        attach_scheduled: AtomicBool::new(false),
        attach_dirty: AtomicBool::new(false),
        retry_scheduled: AtomicBool::new(false),
        attach_failures: AtomicUsize::new(0),
    })
}

fn publication(
    owner: &Arc<Peer>,
    engine: &Engine,
    producer: Producer,
    transport: &WebRtcTransport,
    kind: SourceKind,
) -> Arc<Publication> {
    Arc::new(Publication {
        producer: NativeProducer::new(producer, transport.clone(), engine.lost.clone()),
        peer: owner.clone(),
        kind,
        epoch: Uuid::new_v4(),
        parent: None,
        grant: Grant::new(),
        gate: Mutex::new(()),
        packet_samples: StdMutex::new(HashMap::new()),
        full_layer: Default::default(),
        sharp: AtomicBool::new(false),
    })
}

async fn stopping_fixture() -> (
    Arc<Sfu>,
    Arc<Peer>,
    Arc<Publication>,
    mpsc::Receiver<ServerFrame>,
) {
    let config = Config::from_source(|key| match key {
        "REDIS_URL" => Some(std::env::var(key).expect("isolated REDIS_URL required")),
        "MEDIA_ICE_BIND" => Some("127.0.0.1:0".into()),
        _ => None,
    })
    .unwrap();
    let sfu = Sfu::with_redis(
        &config,
        redis::Client::open(config.redis_url.as_str()).unwrap(),
    )
    .await
    .unwrap();
    let engine = first_engine(&sfu);
    let (router, transport) = router_and_transport(&engine).await;
    let rtp = serde_json::from_value(json!({
        "codecs":[{"mimeType":"audio/opus","payloadType":111,"clockRate":48000,
            "channels":2,"parameters":{},"rtcpFeedback":[]}],
        "headerExtensions":[],"encodings":[{"ssrc":1234}],
        "rtcp":{"cname":"stop-order-test","reducedSize":true}
    }))
    .unwrap();
    let producer = engine
        .native(transport.clone(), move |transport| async move {
            transport
                .produce(ProducerOptions::new(MediaKind::Audio, rtp))
                .await
        })
        .await
        .unwrap();
    assert!(!producer.paused());
    let (out, rx) = mpsc::channel(16);
    // Deliberately absent authority keys trigger the real denial path.
    // The native resources are installed directly to hold their gate before
    // starting revocation; this fixture exercises stop ordering, not join.
    let channel = Uuid::new_v4();
    let peer = test_peer(channel, out);
    let publication = publication(&peer, &engine, producer, &transport, SourceKind::Mic);
    let data = RoomData {
        peers: HashMap::from([(
            peer.id,
            PeerData {
                peer: peer.clone(),
                capabilities: None,
                transports: HashMap::from([(true, transport)]),
                publications: HashMap::from([(SourceKind::Mic, publication.clone())]),
                consumers: HashMap::new(),
                pending_consumers: HashSet::new(),
                failed_consumers: HashMap::new(),
                watches: HashMap::new(),
                hidden_cameras: HashSet::new(),
                view_modes: HashMap::new(),
                retired_producers: VecDeque::new(),
                retired_transports: VecDeque::new(),
            },
        )]),
        publications: HashMap::from([(publication.id(), publication.clone())]),
        ..RoomData::default()
    };
    let mut room = Room::new(engine.clone(), Some(router));
    *room.data.get_mut() = data;
    sfu.rooms.lock().await.insert(channel, Arc::new(room));
    engine.peers.store(1, Ordering::Relaxed);
    for counter in [
        &sfu.counters.rooms,
        &sfu.counters.peers,
        &sfu.counters.producers,
        &sfu.counters.transports,
    ] {
        counter.store(1, Ordering::Relaxed);
    }
    (sfu, peer, publication, rx)
}

/// A second member joined to the fixture's room with its authority keys in
/// Redis, a receive transport and the router's capabilities, ready to consume.
struct Viewer {
    id: PeerId,
    events: mpsc::Receiver<ServerFrame>,
    transport: WebRtcTransport,
    keys: Vec<String>,
}
impl Viewer {
    async fn join(sfu: &Arc<Sfu>, owner: &Peer, room: &Room, capacity: usize) -> Self {
        Self::join_hearing(sfu, owner, room, capacity, true).await
    }
    /// [`Self::join`] with a ticket whose `h` is `hears`.
    async fn join_hearing(
        sfu: &Arc<Sfu>,
        owner: &Peer,
        room: &Room,
        capacity: usize,
        hears: bool,
    ) -> Self {
        use gelabber_shared::ticket;
        let channel = owner.authority.claim.c;
        let mut authority = owner.authority.clone();
        authority.claim.h = hears;
        authority.claim.u = Uuid::new_v4();
        authority.auth.member = Uuid::new_v4();
        authority.auth.session = Uuid::new_v4().simple().to_string().repeat(2);
        let keys = [
            (
                ticket::member_authority_key(authority.claim.s, authority.claim.u),
                authority.auth.member.to_string(),
            ),
            (
                ticket::channel_authority_key(channel),
                authority.auth.channel.to_string(),
            ),
            (
                ticket::session_authority_key(&authority.auth.session),
                authority.claim.u.to_string(),
            ),
        ];
        let mut redis = sfu.redis.connection().await.unwrap();
        for (key, value) in &keys {
            let _: () = redis::cmd("SET")
                .arg(key)
                .arg(value)
                .arg("EX")
                .arg(30)
                .query_async(&mut redis)
                .await
                .unwrap();
        }
        let (out, events) = mpsc::channel(capacity);
        let id = sfu.join_authorized(authority, out).await.unwrap();
        let router = room.router.get().unwrap();
        let mut options = WebRtcTransportOptions::new_with_server(room.engine.server().unwrap());
        options.app_data = AppData::new(AtomicU64::new(0));
        let transport = room
            .engine
            .native(router.clone(), move |router| async move {
                router.create_webrtc_transport(options).await
            })
            .await
            .unwrap();
        {
            let mut data = room.data.lock().await;
            let peer = data.peers.get_mut(&id).unwrap();
            peer.transports.insert(false, transport.clone());
            peer.capabilities = Some(
                serde_json::from_value(serde_json::to_value(router.rtp_capabilities()).unwrap())
                    .unwrap(),
            );
        }
        sfu.counters.transports.fetch_add(1, Ordering::Relaxed);
        Self {
            id,
            events,
            transport,
            keys: keys.into_iter().map(|(key, _)| key).collect(),
        }
    }
    async fn revoke(&self, sfu: &Sfu) {
        let mut redis = sfu.redis.connection().await.unwrap();
        for key in &self.keys {
            let _: () = redis::cmd("DEL")
                .arg(key)
                .query_async(&mut redis)
                .await
                .unwrap();
        }
    }
}

/// Adds `count` audio publications of the fixture's owner to its room, each
/// on its own native producer, as a full voice room has.
async fn publish_many(owner: &Arc<Peer>, room: &Room, count: u32) -> Vec<Arc<Publication>> {
    let transport = room.data.lock().await.peers[&owner.id].transports[&true].clone();
    let mut publications = Vec::new();
    for index in 0..count {
        let rtp = serde_json::from_value(json!({
            "codecs":[{"mimeType":"audio/opus","payloadType":111,"clockRate":48000,
                "channels":2,"parameters":{},"rtcpFeedback":[]}],
            "headerExtensions":[],"encodings":[{"ssrc":10_000 + index}],
            "rtcp":{"cname":format!("attach-{index}"),"reducedSize":true}
        }))
        .unwrap();
        let producer = room
            .engine
            .native(transport.clone(), move |transport| async move {
                transport
                    .produce(ProducerOptions::new(MediaKind::Audio, rtp))
                    .await
            })
            .await
            .unwrap();
        publications.push(publication(
            owner,
            &room.engine,
            producer,
            &transport,
            SourceKind::Mic,
        ));
    }
    let mut data = room.data.lock().await;
    for publication in &publications {
        data.publications
            .insert(publication.id(), publication.clone());
    }
    publications
}

/// Adds a camera of the fixture's owner with three layers to its room.
async fn publish_camera(owner: &Arc<Peer>, room: &Room) -> Arc<Publication> {
    let transport = room.data.lock().await.peers[&owner.id].transports[&true].clone();
    let rtp = serde_json::from_value(json!({
        "codecs":[{"mimeType":"video/VP8","payloadType":96,"clockRate":90000,
            "parameters":{},"rtcpFeedback":[]}],
        "headerExtensions":[],
        "encodings":[{"ssrc":30_000,"rid":"r0"},{"ssrc":30_001,"rid":"r1"},{"ssrc":30_002,"rid":"r2"}],
        "rtcp":{"cname":"three-layers","reducedSize":true}
    }))
    .unwrap();
    let producer = room
        .engine
        .native(transport.clone(), move |transport| async move {
            transport
                .produce(ProducerOptions::new(MediaKind::Video, rtp))
                .await
        })
        .await
        .unwrap();
    let camera = publication(
        owner,
        &room.engine,
        producer,
        &transport,
        SourceKind::Camera,
    );
    room.data
        .lock()
        .await
        .publications
        .insert(camera.id(), camera.clone());
    camera
}

/// Joining a room with 40 publications: every one is consumed and announced
/// in one attach pass. Prints the pass time to compare join latency.
#[tokio::test]
async fn attach_pass_announces_every_publication_of_a_full_room() {
    const PUBLICATIONS: u32 = 40;
    let (sfu, owner, _publication, _owner_events) = stopping_fixture().await;
    let channel = owner.authority.claim.c;
    let room = sfu.room(channel).await.unwrap();
    publish_many(&owner, &room, PUBLICATIONS - 1).await;
    let mut viewer = Viewer::join(&sfu, &owner, &room, 64).await;
    let started = Instant::now();
    sfu.attach_existing(channel, viewer.id).await;
    let elapsed = started.elapsed();
    // Written past libtest's capture so the CI log keeps the number.
    let _ = std::io::Write::write_all(
        &mut std::io::stderr(),
        format!("attach pass for {PUBLICATIONS} publications took {elapsed:?}\n").as_bytes(),
    );
    let mut announced = HashSet::new();
    while let Ok(frame) = viewer.events.try_recv() {
        if let ServerFrame::Consumer { producer_id, .. } = frame {
            announced.insert(producer_id);
        }
    }
    assert_eq!(announced.len(), PUBLICATIONS as usize);
    {
        let data = room.data.lock().await;
        let peer = &data.peers[&viewer.id];
        assert_eq!(peer.consumers.len(), PUBLICATIONS as usize);
        assert!(peer.pending_consumers.is_empty());
    }
    assert_eq!(
        viewer.transport.dump().await.unwrap().consumer_ids.len(),
        PUBLICATIONS as usize
    );
    sfu.leave(viewer.id, channel).await;
    viewer.revoke(&sfu).await;
}

/// A viewer a moderator deafened (ticket `h: false`, GEL-145) may not
/// receive a microphone; one who may hear may.
#[tokio::test]
async fn a_deafened_viewer_receives_no_microphone() {
    let (sfu, owner, publication, _owner_events) = stopping_fixture().await;
    let channel = owner.authority.claim.c;
    let room = sfu.room(channel).await.unwrap();
    let hearing = Viewer::join_hearing(&sfu, &owner, &room, 16, true).await;
    let deaf = Viewer::join_hearing(&sfu, &owner, &room, 16, false).await;
    {
        let data = room.data.lock().await;
        assert!(matches!(
            attach::receives(&data.peers[&hearing.id], &publication),
            Ok(None)
        ));
        assert!(matches!(
            attach::receives(&data.peers[&deaf.id], &publication),
            Err(SfuError::Forbidden)
        ));
    }
    for viewer in [hearing, deaf] {
        sfu.leave(viewer.id, channel).await;
        viewer.revoke(&sfu).await;
    }
}

/// Authority that lapses while a pass creates its consumers: none of them
/// is announced or kept, and every native consumer is closed again.
#[tokio::test]
async fn attach_pass_announces_nothing_after_revocation() {
    const PUBLICATIONS: usize = 12;
    let (sfu, owner, publication, _owner_events) = stopping_fixture().await;
    let channel = owner.authority.claim.c;
    let room = sfu.room(channel).await.unwrap();
    let mut pubs = publish_many(&owner, &room, PUBLICATIONS as u32 - 1).await;
    pubs.push(publication);
    let mut viewer = Viewer::join(&sfu, &owner, &room, 64).await;
    let created = Arc::new(AtomicUsize::new(0));
    let client = redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap();
    let probe = (
        created.clone(),
        client,
        viewer.keys.clone(),
        room.engine.clone(),
    );
    let results = sfu
        .attach_batch(&room, viewer.id, pubs, move |transport, options| {
            let (created, client, keys, engine) = probe.clone();
            async move {
                engine
                    .native(transport, move |transport| async move {
                        let consumer = transport.consume(options).await;
                        // The last creation of the pass revokes before it
                        // returns, so the pass's single check must see the
                        // revocation.
                        if created.fetch_add(1, Ordering::SeqCst) + 1 == PUBLICATIONS {
                            let mut redis =
                                client.get_multiplexed_async_connection().await.unwrap();
                            let _: () = redis::cmd("DEL")
                                .arg(&keys)
                                .query_async(&mut redis)
                                .await
                                .unwrap();
                        }
                        consumer
                    })
                    .await
            }
        })
        .await;
    assert_eq!(created.load(Ordering::SeqCst), PUBLICATIONS);
    assert_eq!(results.len(), PUBLICATIONS);
    assert!(
        results.iter().all(|r| matches!(r, Err(SfuError::Revoked))),
        "{results:?}"
    );
    while let Ok(frame) = viewer.events.try_recv() {
        assert!(!matches!(frame, ServerFrame::Consumer { .. }));
    }
    // The authority watcher may already have removed the viewer.
    if let Some(peer) = room.data.lock().await.peers.get(&viewer.id) {
        assert!(peer.consumers.is_empty());
        assert!(peer.pending_consumers.is_empty());
    }
    tokio::time::timeout(Duration::from_secs(2), async {
        while viewer
            .transport
            .dump()
            .await
            .is_ok_and(|dump| !dump.consumer_ids.is_empty())
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("revoked consumers must be closed natively");
    sfu.leave(viewer.id, channel).await;
}

#[tokio::test]
async fn native_consume_timeout_retries_without_room_activity_and_retires_late_consumer() {
    let (sfu, owner, publication, _owner_events) = stopping_fixture().await;
    let channel = owner.authority.claim.c;
    let room = sfu.room(channel).await.unwrap();
    let mut joined = Viewer::join(&sfu, &owner, &room, 16).await;
    let (viewer, transport) = (joined.id, joined.transport.clone());
    let (complete, pending) = tokio::sync::oneshot::channel();
    let (late_created, late_ready) = tokio::sync::oneshot::channel();
    let probe = StdMutex::new(Some((pending, late_created)));
    let engine = room.engine.clone();
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        sfu.attach_batch(
            &room,
            viewer,
            vec![publication.clone()],
            move |transport, options| {
                let (pending, late_created) = probe.lock().unwrap().take().unwrap();
                let engine = engine.clone();
                async move {
                    engine
                        .native(transport, move |transport| async move {
                            pending.await.unwrap();
                            let result = transport.consume(options).await;
                            assert!(result.is_ok(), "probe must create a real late consumer");
                            late_created.send(()).unwrap();
                            result
                        })
                        .await
                }
            },
        ),
    )
    .await
    .expect("attach must release its pending reservation after timeout");
    assert!(matches!(result[..], [Err(SfuError::Unavailable)]));
    let event = tokio::time::timeout(Duration::from_secs(3), joined.events.recv())
        .await
        .unwrap()
        .unwrap();
    let ServerFrame::Consumer {
        producer_id,
        consumer_id,
        ..
    } = event
    else {
        panic!("retry did not announce a consumer");
    };
    assert_eq!(producer_id, publication.id());
    {
        let data = room.data.lock().await;
        let peer = data.peers.get(&viewer).unwrap();
        assert_eq!(peer.consumers.len(), 1);
        assert!(peer.pending_consumers.is_empty());
    }
    complete.send(()).unwrap();
    late_ready.await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let dump = transport.dump().await.unwrap();
            if dump.consumer_ids.len() == 1 && dump.consumer_ids[0].to_string() == consumer_id {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("late unannounced consumer must be closed");
    sfu.leave(viewer, channel).await;
    joined.revoke(&sfu).await;
}

async fn assert_terminal_after_native_stop(revoke: bool) {
    let (sfu, peer, publication, mut rx) = stopping_fixture().await;
    let gate = publication.gate.lock().await;
    let shutdown = if revoke {
        Sfu::watch_authority(
            Arc::downgrade(&sfu),
            peer.authority.claim.c,
            Arc::downgrade(&peer),
        );
        None
    } else {
        let engine = sfu.clone();
        Some(tokio::spawn(async move { engine.shutdown().await }))
    };
    tokio::time::timeout(Duration::from_secs(2), async {
        while peer.grant.valid() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        matches!(rx.try_recv(), Err(mpsc::error::TryRecvError::Empty)),
        "terminal event preceded the confirmed native stop"
    );
    assert!(!publication.producer.paused());
    assert!(sfu.peer_present(peer.id, peer.authority.claim.c).await);
    drop(gate);
    let expected = if revoke { "unauthorized" } else { "gone" };
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(ServerFrame::Err { e, .. }) = rx.recv().await {
                assert_eq!(e, expected);
                break;
            }
        }
    })
    .await
    .unwrap();
    assert!(publication.producer.paused());
    assert!(!sfu.peer_present(peer.id, peer.authority.claim.c).await);
    if let Some(task) = shutdown {
        task.await.unwrap();
    }
}

#[tokio::test]
async fn shutdown_terminal_event_follows_confirmed_native_stop() {
    assert_terminal_after_native_stop(false).await;
}

#[tokio::test]
async fn revocation_terminal_event_follows_confirmed_native_stop() {
    assert_terminal_after_native_stop(true).await;
}

#[tokio::test]
async fn revoked_rpc_waits_for_confirmed_native_stop() {
    let (sfu, peer, publication, _rx) = stopping_fixture().await;
    let gate = publication.gate.lock().await;
    peer.grant.stop();
    let rpc = sfu.rpc(
        peer.id,
        peer.authority.claim.c,
        ClientFrame::Capabilities {
            id: 1,
            rtp: json!({}),
        },
    );
    tokio::pin!(rpc);
    // The operation gate represents an in-flight native operation. A revoked
    // RPC must not finish while that operation still prevents confirmed stop.
    // A short window on purpose: the gate is a mutex whose waiters cannot be
    // seen, so nothing shows the RPC has reached it. A right RPC cannot end
    // while the test holds the gate; the window only gives a wrong one the
    // time to end.
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut rpc)
            .await
            .is_err()
    );
    assert!(!publication.producer.paused());
    assert!(sfu.peer_present(peer.id, peer.authority.claim.c).await);
    drop(gate);
    assert!(matches!(rpc.await, Err(SfuError::Revoked)));
    assert!(publication.producer.paused());
    assert!(!sfu.peer_present(peer.id, peer.authority.claim.c).await);
}

#[tokio::test]
async fn slow_resource_gate_closes_only_its_native_producer() {
    let (sfu, _peer, publication, _rx) = stopping_fixture().await;
    let transport = publication.producer.transport();
    // Reuse the complete parameters accepted by the native fixture. Only
    // the second source's SSRC differs; no partial SDK JSON schema here.
    let mut rtp = publication
        .producer
        .resource
        .with(|producer| producer.rtp_parameters().clone())
        .unwrap();
    rtp.encodings[0].ssrc = Some(5678);
    let engine = first_engine(&sfu);
    let other = engine
        .native(transport.clone(), move |transport| async move {
            transport
                .produce(ProducerOptions::new(MediaKind::Audio, rtp))
                .await
        })
        .await
        .unwrap();
    let _gate = publication.gate.lock().await;
    tokio::time::timeout(
        Duration::from_secs(2),
        sfu.confirmed_stop_resources(std::slice::from_ref(&publication), &[]),
    )
    .await
    .unwrap();
    assert!(publication.producer.closed());
    let dump = transport.dump().await.unwrap();
    assert!(!dump.producer_ids.contains(&publication.producer.id()));
    assert!(dump.producer_ids.contains(&other.id()));
    assert!(!other.paused());
    assert!(sfu.ready());
}

async fn pool(workers: usize) -> Arc<Sfu> {
    let workers = workers.to_string();
    let config = Config::from_source(|key| match key {
        "REDIS_URL" => Some(std::env::var(key).expect("isolated REDIS_URL required")),
        "MEDIA_ICE_BIND" => Some("127.0.0.1:0".into()),
        "MEDIA_WORKERS" => Some(workers.clone()),
        _ => None,
    })
    .unwrap();
    Sfu::with_redis(
        &config,
        redis::Client::open(config.redis_url.as_str()).unwrap(),
    )
    .await
    .unwrap()
}

/// A room with one peer and a receive transport on `engine`, counted like a join.
async fn seat(
    sfu: &Arc<Sfu>,
    engine: &Arc<Engine>,
) -> (Uuid, Arc<Peer>, mpsc::Receiver<ServerFrame>) {
    let (router, transport) = router_and_transport(engine).await;
    let channel = Uuid::new_v4();
    let (out, rx) = mpsc::channel(16);
    let peer = test_peer(channel, out);
    let mut room = Room::new(engine.clone(), Some(router));
    room.data.get_mut().peers.insert(
        peer.id,
        PeerData {
            peer: peer.clone(),
            capabilities: None,
            transports: HashMap::from([(false, transport)]),
            publications: HashMap::new(),
            consumers: HashMap::new(),
            pending_consumers: HashSet::new(),
            failed_consumers: HashMap::new(),
            watches: HashMap::new(),
            hidden_cameras: HashSet::new(),
            view_modes: HashMap::new(),
            retired_producers: VecDeque::new(),
            retired_transports: VecDeque::new(),
        },
    );
    sfu.rooms.lock().await.insert(channel, Arc::new(room));
    for counter in [
        &sfu.counters.rooms,
        &sfu.counters.peers,
        &sfu.counters.transports,
    ] {
        counter.fetch_add(1, Ordering::Relaxed);
    }
    engine.peers.fetch_add(1, Ordering::Relaxed);
    (channel, peer, rx)
}

#[tokio::test]
async fn new_rooms_go_to_the_least_loaded_live_worker() {
    let sfu = pool(3).await;
    let engines = sfu.engines.lock().unwrap().clone();
    assert_eq!(sfu.workers(), WorkerStatus { live: 3, total: 3 });
    // Each worker has its own WebRtcServer and so its own UDP port.
    let mut ports = HashSet::new();
    for engine in &engines {
        let (channel, _, _) = seat(&sfu, engine).await;
        let room = sfu.rooms.lock().await.remove(&channel).unwrap();
        let data = room.data.lock().await;
        let transport = data.peers.values().next().unwrap().transports[&false].clone();
        ports.insert(transport.ice_candidates()[0].port);
        drop(data);
        let mut data = room.data.lock().await;
        data.peers.clear();
        for counter in [
            &sfu.counters.rooms,
            &sfu.counters.peers,
            &sfu.counters.transports,
        ] {
            counter.fetch_sub(1, Ordering::Relaxed);
        }
        engine.peers.fetch_sub(1, Ordering::Relaxed);
    }
    assert_eq!(ports.len(), 3);
    assert_eq!(sfu.pick_engine().unwrap().slot, 0);
    let (_a, _pa, _ra) = seat(&sfu, &engines[0]).await;
    assert_eq!(sfu.pick_engine().unwrap().slot, 1);
    let (_b, _pb, _rb) = seat(&sfu, &engines[1]).await;
    let (_c, _pc, _rc) = seat(&sfu, &engines[1]).await;
    assert_eq!(sfu.pick_engine().unwrap().slot, 2);
    engines[2].lost.store(true, Ordering::SeqCst);
    assert_eq!(sfu.pick_engine().unwrap().slot, 0);
    assert_eq!(sfu.workers(), WorkerStatus { live: 2, total: 3 });
    assert!(sfu.ready());
    let metrics = sfu.metrics_text();
    assert!(metrics.contains("gelabber_media_workers 3\n"), "{metrics}");
    assert!(
        metrics.contains("gelabber_media_workers_live 2\n"),
        "{metrics}"
    );
    assert!(
        metrics.contains("gelabber_media_worker_peers{worker=\"1\"} 2\n"),
        "{metrics}"
    );
}

#[tokio::test]
async fn lost_worker_closes_only_its_rooms_and_is_replaced() {
    let sfu = pool(2).await;
    let engines = sfu.engines.lock().unwrap().clone();
    let (lost_channel, lost_peer, mut lost_rx) = seat(&sfu, &engines[0]).await;
    let (kept_channel, kept_peer, mut kept_rx) = seat(&sfu, &engines[1]).await;
    sfu.engine_lost(&engines[0], "test: worker lost").await;

    let frame = lost_rx.try_recv().expect("peer of the lost worker is told");
    assert!(
        matches!(&frame, ServerFrame::Err { e, .. } if e == "gone"),
        "{frame:?}"
    );
    assert!(!lost_peer.grant.valid());
    assert!(!sfu.peer_present(lost_peer.id, lost_channel).await);
    assert!(sfu.room(lost_channel).await.is_err());

    assert!(
        kept_rx.try_recv().is_err(),
        "other worker's peers are untouched"
    );
    assert!(kept_peer.grant.valid());
    assert!(sfu.peer_present(kept_peer.id, kept_channel).await);
    assert!(engines[1].alive());
    assert!(sfu.ready());
    assert_eq!(sfu.room_count(), 1);
    assert_eq!(sfu.counters.peers.load(Ordering::Relaxed), 1);
    assert_eq!(sfu.counters.transports.load(Ordering::Relaxed), 1);
    assert_eq!(sfu.workers(), WorkerStatus { live: 1, total: 2 });
    // New rooms avoid the lost worker until its slot is replaced.
    assert_eq!(sfu.pick_engine().unwrap().slot, 1);

    tokio::time::timeout(Duration::from_secs(10), async {
        while sfu.workers().live < 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("lost slot gets a new worker");
    let replaced = first_engine(&sfu);
    assert!(!Arc::ptr_eq(&replaced, &engines[0]));
    assert!(replaced.alive());
    assert_eq!(sfu.counters.worker_failures.load(Ordering::Relaxed), 1);
    assert_eq!(sfu.counters.worker_restarts.load(Ordering::Relaxed), 1);
    assert_eq!(sfu.pick_engine().unwrap().slot, 0);
}

/// Two free consecutive UDP ports on loopback, for workers on fixed ports.
/// They lie between 30001 and 32767: above the 20000..=30000 that every
/// worker on port 0 binds from (`Sfu::with_redis`, the other media tests,
/// in parallel processes), and below Linux's ephemeral range that every `:0`
/// bind draws from (`ip_local_port_range`, 32768 to 60999 by default, as on
/// the Ubuntu runners and in the toolchain image, which shares the host's
/// network). Between this check and the workers' bind, and while a lost
/// worker's port waits for its replacement, only another fixed bind to the
/// same port could take them.
fn free_udp_pair() -> u16 {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos()
        ^ std::process::id();
    for attempt in 0..50u32 {
        let port = 30_001 + ((seed.wrapping_add(attempt.wrapping_mul(7919))) % 2_766) as u16;
        let first = std::net::UdpSocket::bind(("127.0.0.1", port));
        let second = std::net::UdpSocket::bind(("127.0.0.1", port + 1));
        if first.is_ok() && second.is_ok() {
            return port;
        }
    }
    panic!("no free UDP port pair between the test workers' and the ephemeral range");
}

#[tokio::test]
async fn a_lost_but_responsive_worker_frees_its_port_for_the_replacement() {
    let port = free_udp_pair();
    let (bind, max) = (format!("127.0.0.1:{port}"), (port + 1).to_string());
    let config = Config::from_source(|key| match key {
        "REDIS_URL" => Some(std::env::var(key).expect("isolated REDIS_URL required")),
        "MEDIA_ICE_BIND" => Some(bind.clone()),
        "MEDIA_ICE_PORT_MAX" => Some(max.clone()),
        "MEDIA_WORKERS" => Some("2".into()),
        _ => None,
    })
    .unwrap();
    let sfu = Sfu::with_redis(
        &config,
        redis::Client::open(config.redis_url.as_str()).unwrap(),
    )
    .await
    .unwrap();
    let lost = first_engine(&sfu);
    // A worker that only missed the heartbeat still holds its UDP port.
    sfu.engine_lost(&lost, "test: heartbeat missed").await;
    drop(lost);
    tokio::time::timeout(Duration::from_secs(5), async {
        while sfu.workers().live < 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the replacement binds the same port");
}

#[tokio::test]
async fn worker_exit_seen_by_a_heartbeat_tick_first_still_closes_its_rooms() {
    let sfu = pool(2).await;
    let engines = sfu.engines.lock().unwrap().clone();
    let (channel, peer, mut rx) = seat(&sfu, &engines[0]).await;
    // `on_dead`'s order: `lost` first, the notification afterwards. A tick
    // in between must not end the supervisor without handling the loss:
    // before the notification, only a tick can tell the peer `gone`.
    engines[0].lost.store(true, Ordering::SeqCst);
    let frame = tokio::time::timeout(HEARTBEAT_INTERVAL * 5, rx.recv())
        .await
        .expect("a heartbeat tick handles the loss")
        .unwrap();
    assert!(
        matches!(&frame, ServerFrame::Err { e, .. } if e == "gone"),
        "{frame:?}"
    );
    assert!(!sfu.peer_present(peer.id, channel).await);
    // The tick ended the supervisor: nobody waits on the exit any more, so
    // the notification stays stored instead of being handled a second time.
    engines[0].exited.notify_one();
    assert!(
        futures_util::FutureExt::now_or_never(engines[0].exited.notified()).is_some(),
        "the supervisor still waits on the exit"
    );
    // `engine_lost` counts the failure before it tells the peers `gone`.
    assert_eq!(sfu.counters.worker_failures.load(Ordering::Relaxed), 1);
    assert!(engines[0].down_for() > Duration::ZERO);
    let metrics = sfu.metrics_text();
    assert!(
        metrics.contains("gelabber_media_worker_down_seconds{worker=\"1\"} 0\n"),
        "{metrics}"
    );
}

#[tokio::test]
async fn rpc_on_a_lost_workers_room_answers_gone() {
    let sfu = pool(2).await;
    let engine = first_engine(&sfu);
    let (channel, peer, _rx) = seat(&sfu, &engine).await;
    engine.lost.store(true, Ordering::SeqCst);
    let rpc = sfu
        .rpc(
            peer.id,
            channel,
            ClientFrame::Capabilities {
                id: 1,
                rtp: json!({}),
            },
        )
        .await;
    assert!(matches!(rpc, Err(SfuError::Gone)), "{rpc:?}");
    assert!(!sfu.peer_present(peer.id, channel).await);
}

/// A peer an RPC finds removed or revoked after its first check is gone, not
/// unauthorized, once its worker is lost or the pool drains.
#[tokio::test]
async fn an_rpc_that_loses_its_peer_to_a_lost_worker_or_drain_answers_gone() {
    let sfu = pool(2).await;
    let engine = first_engine(&sfu);
    let (channel, _peer, _rx) = seat(&sfu, &engine).await;
    let room = sfu.room(channel).await.unwrap();
    let settle = |result: Result<Value, SfuError>| sfu.settle(&room, result);
    assert!(matches!(
        settle(Err(SfuError::Revoked)),
        Err(SfuError::Revoked)
    ));
    engine.lost.store(true, Ordering::SeqCst);
    assert!(matches!(
        settle(Err(SfuError::Revoked)),
        Err(SfuError::Gone)
    ));
    assert!(matches!(
        settle(Err(SfuError::Forbidden)),
        Err(SfuError::Forbidden)
    ));
    assert!(settle(Ok(json!({}))).is_ok());
    engine.lost.store(false, Ordering::SeqCst);
    sfu.draining.store(true, Ordering::SeqCst);
    assert!(matches!(
        settle(Err(SfuError::Revoked)),
        Err(SfuError::Gone)
    ));
}

#[tokio::test]
async fn a_join_on_a_draining_pool_answers_gone() {
    let sfu = pool(1).await;
    let engine = first_engine(&sfu);
    let (_channel, peer, _rx) = seat(&sfu, &engine).await;
    sfu.draining.store(true, Ordering::SeqCst);
    let (out, _rx) = mpsc::channel(16);
    let joined = sfu.join_authorized(peer.authority.clone(), out).await;
    assert!(matches!(joined, Err(SfuError::Gone)), "{joined:?}");
}

#[tokio::test]
async fn authority_watch_on_a_draining_pool_sends_gone() {
    let sfu = pool(1).await;
    let engine = first_engine(&sfu);
    let (channel, peer, mut rx) = seat(&sfu, &engine).await;
    // Draining, but shutdown has not reached this peer yet.
    sfu.draining.store(true, Ordering::SeqCst);
    Sfu::watch_authority(Arc::downgrade(&sfu), channel, Arc::downgrade(&peer));
    let frame = tokio::time::timeout(Duration::from_secs(3), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(&frame, ServerFrame::Err { e, .. } if e == "gone"),
        "{frame:?}"
    );
    assert!(!sfu.peer_present(peer.id, channel).await);
}

#[test]
fn fail_closed_terminates_child_process_with_exit_one() {
    const CHILD: &str = "GELABBER_TEST_FAIL_CLOSED_CHILD";
    if std::env::var_os(CHILD).is_some() {
        fail_closed("test child executes the real termination function");
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("sfu::tests::fail_closed_terminates_child_process_with_exit_one")
        .env(CHILD, "1")
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(1));
}

/// The process ends while threads still leave OpenSSL, as it does after a
/// test or `fail_closed` while a worker thread finishes. OpenSSL's exit
/// handler then must not free the state those threads free themselves
/// (GEL-712: "double free or corruption", SIGABRT).
#[test]
fn exit_while_threads_leave_openssl_ends_the_process_cleanly() {
    const CHILD: &str = "GELABBER_TEST_OPENSSL_EXIT_CHILD";
    const THREADS: usize = 64;
    unsafe extern "C" {
        /// OpenSSL keeps the error queue per thread and frees it when the
        /// thread ends.
        fn ERR_clear_error();
    }
    if std::env::var_os(CHILD).is_some() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let bind = "127.0.0.1:0".parse().unwrap();
        let engine = runtime
            .block_on(Engine::start(
                &WorkerManager::new(),
                0,
                listen_info(bind, None, 0),
            ))
            .unwrap();
        let start = Arc::new(std::sync::Barrier::new(THREADS + 1));
        for _ in 0..THREADS {
            let start = start.clone();
            std::thread::spawn(move || {
                // SAFETY: takes no arguments; initialises this thread's state.
                unsafe { ERR_clear_error() };
                start.wait();
            });
        }
        start.wait();
        std::mem::forget(engine);
        std::process::exit(0);
    }
    for _ in 0..20 {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("sfu::tests::exit_while_threads_leave_openssl_ends_the_process_cleanly")
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{:?}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// A viewer starts on the top simulcast layer, and mediasoup's bandwidth
/// estimate steps down from there.
#[tokio::test]
async fn video_consumers_start_on_the_highest_layer() {
    let (sfu, owner, _publication, _owner_events) = stopping_fixture().await;
    let channel = owner.authority.claim.c;
    let room = sfu.room(channel).await.unwrap();
    let publication = publish_camera(&owner, &room).await;
    let viewer = Viewer::join(&sfu, &owner, &room, 64).await;
    sfu.attach_existing(channel, viewer.id).await;
    let subscription = {
        let data = room.data.lock().await;
        data.peers[&viewer.id]
            .consumers
            .values()
            .find(|s| Arc::ptr_eq(&s.publication, &publication))
            .cloned()
            .expect("the video publication is consumed")
    };
    let layers = subscription
        .consumer
        .resource
        .with(|c| c.preferred_layers())
        .flatten()
        .expect("a simulcast consumer has preferred layers");
    assert_eq!(layers.spatial_layer, 2);
    sfu.leave(viewer.id, channel).await;
    viewer.revoke(&sfu).await;
}

/// GEL-460: a viewer of a three-layer camera and of the owner's microphone,
/// both consumed and still paused, and no RTP anywhere: no consumer can get a
/// layer.
struct LayerFixture {
    sfu: Arc<Sfu>,
    room: Arc<Room>,
    viewer: Viewer,
    viewer_peer: Arc<Peer>,
    channel: Uuid,
    video: Arc<Subscription>,
    audio: Arc<Subscription>,
    owner_events: mpsc::Receiver<ServerFrame>,
}
async fn layer_fixture() -> LayerFixture {
    let (sfu, owner, mic, owner_events) = stopping_fixture().await;
    let channel = owner.authority.claim.c;
    let room = sfu.room(channel).await.unwrap();
    let camera = publish_camera(&owner, &room).await;
    let viewer = Viewer::join(&sfu, &owner, &room, 64).await;
    sfu.attach_existing(channel, viewer.id).await;
    let (viewer_peer, video, audio) = {
        let data = room.data.lock().await;
        let consumed = |publication: &Arc<Publication>| {
            data.peers[&viewer.id]
                .consumers
                .values()
                .find(|s| Arc::ptr_eq(&s.publication, publication))
                .cloned()
                .expect("the publication is consumed")
        };
        (
            data.peers[&viewer.id].peer.clone(),
            consumed(&camera),
            consumed(&mic),
        )
    };
    LayerFixture {
        sfu,
        room,
        viewer,
        viewer_peer,
        channel,
        video,
        audio,
        owner_events,
    }
}
impl LayerFixture {
    async fn ready(&self, sub: &Arc<Subscription>) {
        self.send(ClientFrame::ConsumerReady {
            id: 1,
            consumer_id: sub.consumer.id().to_string(),
            generation: sub.generation,
        })
        .await
        .expect("consumerReady resumes the consumer");
    }
    async fn send(&self, frame: ClientFrame) -> Result<Value, SfuError> {
        self.sfu
            .dispatch(
                self.room.clone(),
                self.viewer_peer.clone(),
                self.viewer.id,
                self.channel,
                frame,
            )
            .await
    }
    async fn prefer(&self, sub: &Arc<Subscription>, layer: Option<u8>) -> Result<Value, SfuError> {
        let frame = ClientFrame::PreferLayer {
            id: 1,
            consumer_id: sub.consumer.id().to_string(),
            generation: sub.generation,
            layer,
        };
        let (room, peer) = (self.room.clone(), self.viewer_peer.clone());
        self.sfu
            .dispatch(room, peer, self.viewer.id, self.channel, frame)
            .await
    }
    async fn leave(self) {
        self.sfu.leave(self.viewer.id, self.channel).await;
        self.viewer.revoke(&self.sfu).await;
    }
}

#[tokio::test]
async fn a_layered_consumer_without_a_layer_awaits_one_and_a_nudge_keeps_its_priority() {
    use super::layers::AwaitsLayer;
    let f = layer_fixture().await;
    // The SFU's own rounds stay out of the way here.
    f.sfu.nudge_every_ms.store(3_600_000, Ordering::Relaxed);
    assert!(f.video.consumer.layered());
    assert!(!f.audio.consumer.layered());
    // Paused until the viewer is ready: nothing to wait for.
    assert!(f.video.consumer.settled());
    f.ready(&f.video).await;
    f.ready(&f.audio).await;
    // Resumed, and no layer without RTP.
    assert!(!f.video.consumer.settled());
    // An audio consumer has no layers to wait for.
    assert!(f.audio.consumer.settled());
    // A nudge puts the priority back where it was.
    f.video.consumer.set_priority(3).await.unwrap();
    f.video.consumer.nudge().await.unwrap();
    assert_eq!(f.video.consumer.priority(), Some(3));
    // Paused again, nothing to wait for.
    f.video.consumer.pause().await.unwrap();
    assert!(f.video.consumer.settled());
    f.video.consumer.resume().await.unwrap();
    assert!(!f.video.consumer.settled());
    // Its native handle gone, before the close is confirmed: nothing to ask.
    f.video.consumer.resource.close();
    assert!(f.video.consumer.settled());
    f.leave().await;
}

/// GEL-1033: a viewer whose page is hidden pauses the cameras, never sound.
#[tokio::test]
async fn a_viewer_pauses_a_camera_until_it_is_ready_for_it_again() {
    let f = layer_fixture().await;
    f.ready(&f.video).await;
    f.ready(&f.audio).await;
    let pause = |sub: &Arc<Subscription>, generation| ClientFrame::PauseConsumer {
        id: 1,
        consumer_id: sub.consumer.id().to_string(),
        generation,
    };
    let refused = f.send(pause(&f.video, Uuid::new_v4())).await;
    assert!(matches!(refused, Err(SfuError::Forbidden)));
    assert!(!f.video.consumer.paused());
    // Twice, as after a lost answer.
    for _ in 0..2 {
        f.send(pause(&f.video, f.video.generation)).await.unwrap();
        assert!(f.video.consumer.paused());
    }
    let refused = f.send(pause(&f.audio, f.audio.generation)).await;
    assert!(matches!(refused, Err(SfuError::Forbidden)));
    assert!(!f.audio.consumer.paused());
    // Back, on a line whose estimate is held at what it was.
    let line = &f.viewer_peer.line;
    assert!(!line.held());
    f.ready(&f.video).await;
    assert!(!f.video.consumer.paused());
    assert!(line.held());
    f.leave().await;
}

#[tokio::test]
async fn consumer_ready_asks_for_rounds_until_a_layer_or_the_last_round() {
    let f = layer_fixture().await;
    // A tick that passes at once: the wait ends when its rounds are used up.
    f.sfu.nudge_every_ms.store(0, Ordering::Relaxed);
    let ended = f.video.layer_wait_ended.notified();
    f.ready(&f.video).await;
    tokio::time::timeout(Duration::from_secs(30), ended)
        .await
        .expect("the wait for a layer ends");
    assert_eq!(
        f.video.layer_nudges.load(Ordering::Relaxed),
        layers::NUDGE_ROUNDS
    );
    assert_eq!(f.video.consumer.priority(), Some(1));
    assert!(!f.video.awaiting_layer.load(Ordering::SeqCst));
    // No wait for a consumer without layers.
    f.ready(&f.audio).await;
    assert!(!f.audio.awaiting_layer.load(Ordering::SeqCst));
    assert_eq!(f.audio.layer_nudges.load(Ordering::Relaxed), 0);
    f.leave().await;
}

/// GEL-1035: a viewer that shows a camera small gets a lower layer of it.
#[tokio::test]
async fn a_viewer_takes_a_lower_layer_of_a_camera_and_the_highest_again() {
    let f = layer_fixture().await;
    let preferred = || {
        let layers = f.video.consumer.resource.with(|c| c.preferred_layers());
        layers.flatten().map(|l| l.spatial_layer)
    };
    f.prefer(&f.video, Some(1)).await.unwrap();
    assert_eq!(preferred(), Some(1));
    f.prefer(&f.video, None).await.unwrap();
    assert_eq!(preferred(), Some(2));
    let refused = f.prefer(&f.audio, Some(1)).await;
    assert!(matches!(refused, Err(SfuError::Forbidden)));
    f.leave().await;
}

/// GEL-1033: with the first camera the estimate falls, so the later ones say
/// nothing about the line; neither does another transport.
#[tokio::test]
async fn the_first_camera_to_rest_tells_what_the_line_carried() {
    let f = layer_fixture().await;
    let line = &f.viewer_peer.line;
    let pause = || ClientFrame::PauseConsumer {
        id: 1,
        consumer_id: f.video.consumer.id().to_string(),
        generation: f.video.generation,
    };
    line.carries(20_000_000);
    f.send(pause()).await.unwrap();
    assert_eq!(line.rested(), Some(20_000_000));
    f.ready(&f.video).await;

    line.carries(1_000_000);
    f.audio.unseen.store(true, Ordering::SeqCst);
    f.send(pause()).await.unwrap();
    assert_eq!(line.rested(), Some(20_000_000));

    let transport = f.video.consumer.transport();
    estimate::steady_estimate(&f.room.engine, transport, line, Arc::default()).await;
    assert_eq!(line.rested(), None);
    f.leave().await;
}

/// GEL-1065: another camera took its full layer just now, so this one waits
/// for its turn.
#[tokio::test]
async fn a_camera_gets_its_full_layer_back_when_it_is_its_turn() {
    let f = layer_fixture().await;
    let preferred = || {
        let layers = f.video.consumer.resource.with(|c| c.preferred_layers());
        layers.flatten().map(|l| l.spatial_layer)
    };
    let turn_over = async || {
        let over = async {
            while f.video.waits_for_turn.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            // The turn holds the gate until the layer is set.
            drop(f.video.gate.lock().await);
        };
        tokio::time::timeout(Duration::from_secs(30), over)
            .await
            .expect("the turn comes");
    };
    let another = || {
        f.viewer_peer.line.forget();
        assert!(f.viewer_peer.line.turn(Instant::now()).is_zero());
    };
    let pause = || ClientFrame::PauseConsumer {
        id: 1,
        consumer_id: f.video.consumer.id().to_string(),
        generation: f.video.generation,
    };
    f.ready(&f.video).await;

    // Shown large again.
    f.prefer(&f.video, Some(1)).await.unwrap();
    another();
    f.prefer(&f.video, None).await.unwrap();
    assert_eq!(preferred(), Some(1));
    turn_over().await;
    assert_eq!(preferred(), Some(2));

    // Back from a hidden page: there at once, in half its size.
    f.send(pause()).await.unwrap();
    another();
    f.ready(&f.video).await;
    assert!(!f.video.consumer.paused());
    assert_eq!(preferred(), Some(1));
    turn_over().await;
    assert_eq!(preferred(), Some(2));

    // Small, or hidden, again before its turn.
    f.prefer(&f.video, Some(1)).await.unwrap();
    another();
    f.prefer(&f.video, None).await.unwrap();
    f.prefer(&f.video, Some(1)).await.unwrap();
    turn_over().await;
    assert_eq!(preferred(), Some(1));
    another();
    f.prefer(&f.video, None).await.unwrap();
    f.send(pause()).await.unwrap();
    turn_over().await;
    assert_eq!(preferred(), Some(1));
    // Nothing is lost: it gets the full layer once it is back.
    f.ready(&f.video).await;
    turn_over().await;
    assert_eq!(preferred(), Some(2));

    // Its turn came before the half size was set: the full layer stays.
    rest::lower_until_turn(&f.room.engine, &f.video)
        .await
        .unwrap();
    assert_eq!(preferred(), Some(2));
    f.leave().await;
}

/// GEL-1078: the full layer costs its sender most of the upload.
#[tokio::test]
async fn a_sender_hears_when_no_viewer_takes_its_full_layer_and_when_one_does() {
    let mut f = layer_fixture().await;
    let camera = f.video.publication.id();
    let start = Instant::now();
    let told = |f: &mut LayerFixture| {
        let mut heard = None;
        while let Ok(frame) = f.owner_events.try_recv() {
            if let ServerFrame::FullLayer {
                producer_id,
                wanted,
            } = frame
            {
                assert_eq!(producer_id, camera);
                assert_eq!(heard.replace(wanted), None);
            }
        }
        heard
    };
    let swept = async |f: &mut LayerFixture, after: u64| {
        let now = start + Duration::from_secs(after);
        f.sfu.sweep_full_layers(&f.room, now).await;
        told(f)
    };
    let pause = |f: &LayerFixture| ClientFrame::PauseConsumer {
        id: 1,
        consumer_id: f.video.consumer.id().to_string(),
        generation: f.video.generation,
    };
    // A viewer that never says what it needs gets everything.
    f.ready(&f.video).await;
    assert_eq!(swept(&mut f, 0).await, None);
    assert_eq!(swept(&mut f, 100).await, None);

    // Small tile, then large again.
    f.prefer(&f.video, Some(1)).await.unwrap();
    assert_eq!(swept(&mut f, 200).await, None);
    assert_eq!(swept(&mut f, 240).await, Some(false));
    f.prefer(&f.video, None).await.unwrap();
    assert_eq!(told(&mut f), Some(true));
    // Its line may not carry it any more (GEL-1084).
    let watched = async {
        while !f.video.publication.full_layer.is_watched() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), watched)
        .await
        .expect("the layer is watched");

    // Its page hidden, then back.
    f.send(pause(&f)).await.unwrap();
    assert_eq!(swept(&mut f, 300).await, None);
    assert_eq!(swept(&mut f, 340).await, Some(false));
    f.ready(&f.video).await;
    assert_eq!(told(&mut f), Some(true));

    // Nobody else in the call, then somebody.
    f.sfu.leave(f.viewer.id, f.channel).await;
    assert_eq!(swept(&mut f, 400).await, None);
    assert_eq!(swept(&mut f, 440).await, Some(false));
    let owner = f.video.publication.peer.clone();
    let next = Viewer::join(&f.sfu, &owner, &f.room, 64).await;
    f.sfu.attach_existing(f.channel, next.id).await;
    assert_eq!(told(&mut f), Some(true));
    f.sfu.leave(next.id, f.channel).await;
    next.revoke(&f.sfu).await;
    f.viewer.revoke(&f.sfu).await;
}

/// GEL-1084: the sender's line got slower, its full layer dried up.
#[tokio::test]
async fn viewers_get_half_of_a_camera_while_its_full_layer_is_dry() {
    let f = layer_fixture().await;
    let camera = f.video.publication.clone();
    let preferred = || {
        let layers = f.video.consumer.resource.with(|c| c.preferred_layers());
        layers.flatten().map(|l| l.spatial_layer)
    };
    f.ready(&f.video).await;
    f.prefer(&f.video, None).await.unwrap();
    assert_eq!(preferred(), Some(2));
    assert_eq!(camera.packets(&f.room.engine).await, Some((0, 0)));

    f.room.full_layer_dry(&camera, true).await;
    assert_eq!(preferred(), Some(1));
    // Asked for again, or smaller, meanwhile.
    f.viewer_peer.line.forget();
    f.prefer(&f.video, None).await.unwrap();
    assert_eq!(preferred(), Some(1));
    f.prefer(&f.video, Some(0)).await.unwrap();
    f.room.full_layer_dry(&camera, true).await;
    assert_eq!(preferred(), Some(0));
    f.viewer_peer.line.forget();
    f.prefer(&f.video, None).await.unwrap();
    assert_eq!(preferred(), Some(1));

    f.viewer_peer.line.forget();
    f.room.full_layer_dry(&camera, false).await;
    assert_eq!(preferred(), Some(2));
    f.leave().await;
}

/// GEL-489's layer probe on a real viewer transport of a real worker.
#[tokio::test]
async fn a_layer_probe_caps_a_real_viewer_transport_and_lifts_the_cap() {
    use super::recover::{ProbeEnd, Probed, ViewerTransport, probe};
    /// The viewer transport with the estimate a connected browser gives it,
    /// recording whether the worker accepted each cap.
    struct Connected<'a>(&'a ViewerTransport, StdMutex<Vec<(u64, bool)>>);
    impl Probed for Connected<'_> {
        async fn estimate(&self) -> Option<u64> {
            Some(891_517)
        }
        async fn cap(&self, bitrate: u64) -> Result<(), SfuError> {
            let result = self.0.cap(bitrate).await;
            self.1.lock().unwrap().push((bitrate, result.is_ok()));
            result
        }
        fn closed(&self) -> bool {
            self.0.closed()
        }
    }
    let f = layer_fixture().await;
    let transport = f.video.consumer.transport().clone();
    let viewer = ViewerTransport {
        engine: f.room.engine.clone(),
        transport: transport.downgrade(),
    };
    let pause = || tokio::time::sleep(Duration::from_millis(10));
    // No browser connected: mediasoup has no estimate, nothing is capped.
    assert_eq!(viewer.estimate().await, None);
    assert_eq!(probe(&viewer, pause, pause).await, ProbeEnd::NoEstimate);
    // Both requests reach the worker and are accepted; the last one, 0,
    // lifts the cap (`TRANSPORT_SET_MAX_OUTGOING_BITRATE`). An unconnected
    // transport reports no maximum in its stats, so this is what shows it.
    let connected = Connected(&viewer, StdMutex::default());
    assert_eq!(probe(&connected, pause, pause).await, ProbeEnd::Lifted(0));
    assert_eq!(*connected.1.lock().unwrap(), [(891_517, true), (0, true)]);
    // Its viewer gone, the transport closes with its last owner (the probe
    // holds it weakly): no lift to retry.
    f.leave().await;
    drop(transport);
    assert!(viewer.closed());
    let gone = Connected(&viewer, StdMutex::default());
    assert_eq!(probe(&gone, pause, pause).await, ProbeEnd::Closed);
    assert_eq!(*gone.1.lock().unwrap(), [(891_517, false)]);
}

#[tokio::test]
async fn gateway_transports_start_with_a_high_outgoing_estimate() {
    let (sfu, _owner, _publication, _owner_events) = stopping_fixture().await;
    let options = gateway_transport_options(first_engine(&sfu).server().unwrap());
    assert_eq!(options.initial_available_outgoing_bitrate, 8_000_000);
    assert!(!options.enable_tcp);
    assert!(options.prefer_udp);
}

#[tokio::test]
async fn screen_mode_marks_only_the_senders_own_screen() {
    let (sfu, peer, mic, _rx) = stopping_fixture().await;
    let channel = peer.authority.claim.c;
    let room = sfu.room(channel).await.unwrap();
    // Straight to the handler: this fixture has no authority keys in Redis.
    let rpc =
        |frame: ClientFrame| sfu.dispatch(room.clone(), peer.clone(), peer.id, channel, frame);
    let screen_mode = |producer_id: String| ClientFrame::ScreenMode {
        id: 1,
        producer_id,
        sharp: true,
    };
    // A microphone has no text to keep sharp.
    assert!(matches!(
        rpc(screen_mode(mic.id())).await,
        Err(SfuError::Forbidden)
    ));
    assert!(matches!(
        rpc(screen_mode("unknown".into())).await,
        Err(SfuError::Forbidden)
    ));
    let transport = mic.producer.transport().clone();
    let mut rtp = mic
        .producer
        .resource
        .with(|producer| producer.rtp_parameters().clone())
        .unwrap();
    rtp.encodings[0].ssrc = Some(5678);
    let producer = room
        .engine
        .native(transport.clone(), move |transport| async move {
            transport
                .produce(ProducerOptions::new(MediaKind::Audio, rtp))
                .await
        })
        .await
        .unwrap();
    let screen = publication(
        &peer,
        &room.engine,
        producer,
        &transport,
        SourceKind::Screen,
    );
    room.data
        .lock()
        .await
        .publications
        .insert(screen.id(), screen.clone());
    rpc(screen_mode(screen.id())).await.unwrap();
    assert!(screen.sharp.load(Ordering::Relaxed));
    rpc(ClientFrame::ScreenMode {
        id: 2,
        producer_id: screen.id(),
        sharp: false,
    })
    .await
    .unwrap();
    assert!(!screen.sharp.load(Ordering::Relaxed));

    // A viewer's own choice wins over the sender's; the fixture's peer stands
    // in for a viewer of its own Live here.
    let sender = peer.authority.claim.u;
    let wants = |sharp: Option<bool>| {
        let room = room.clone();
        let (peer, screen) = (peer.clone(), screen.clone());
        async move {
            let mut data = room.data.lock().await;
            let p = data.peers.get_mut(&peer.id).unwrap();
            match sharp {
                Some(sharp) => p.view_modes.insert(sender, sharp),
                None => p.view_modes.remove(&sender),
            };
            super::sharp::wants_sharp(p, &screen)
        }
    };
    assert!(!wants(None).await);
    assert!(wants(Some(true)).await);
    screen.sharp.store(true, Ordering::Relaxed);
    assert!(!wants(Some(false)).await);
    assert!(wants(None).await);
}

#[tokio::test]
async fn view_mode_is_kept_per_sender_and_never_for_oneself() {
    let (sfu, peer, _mic, _rx) = stopping_fixture().await;
    let channel = peer.authority.claim.c;
    let room = sfu.room(channel).await.unwrap();
    let rpc =
        |frame: ClientFrame| sfu.dispatch(room.clone(), peer.clone(), peer.id, channel, frame);
    let view_mode = |u: Uuid, sharp: Option<bool>| ClientFrame::ViewMode { id: 1, u, sharp };
    let modes = || async { room.data.lock().await.peers[&peer.id].view_modes.clone() };
    for u in [peer.authority.claim.u, Uuid::nil()] {
        assert!(matches!(
            rpc(view_mode(u, Some(true))).await,
            Err(SfuError::Forbidden)
        ));
    }
    let sender = Uuid::new_v4();
    rpc(view_mode(sender, Some(true))).await.unwrap();
    assert_eq!(modes().await.get(&sender), Some(&true));
    rpc(view_mode(sender, Some(false))).await.unwrap();
    assert_eq!(modes().await.get(&sender), Some(&false));
    rpc(view_mode(sender, None)).await.unwrap();
    assert!(modes().await.is_empty());
    for _ in 0..WATCH_LIMIT {
        rpc(view_mode(Uuid::new_v4(), Some(true))).await.unwrap();
    }
    assert!(matches!(
        rpc(view_mode(Uuid::new_v4(), Some(true))).await,
        Err(SfuError::BadAnnounce)
    ));
}
