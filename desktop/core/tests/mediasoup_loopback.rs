//! Native core against the server's media engine (mediasoup 0.36) on loopback:
//! ICE-lite, DTLS, SRTP, encoders and decoders, with the router codecs and
//! transport options of backend/media/src/sfu/rpc.rs.
//!
//! Proves the spike: libmediasoupclient's parameters are accepted by the same
//! mediasoup version the Gelabber media gateway runs, and media flows both ways.
//!
//! Opus, VP8 and AV1 always run, AV1 as one stream (mediasoup forwards it
//! as one stream or SVC, never simulcast). H264 runs where the core has it
//! (on Windows only with Media Foundation's codecs); GELABBER_EXPECT_H264=1
//! makes a core without it fail, and so do GELABBER_EXPECT_ENCODER and
//! GELABBER_EXPECT_DECODER, which name the H264 encoder and decoder to find.
//! GELABBER_EXPECT_AV1_ENCODER and _DECODER name AV1's: libaom and dav1d,
//! or a system codec in front of them (GELABBER_AV1_ENCODER, _DECODER).
//! GELABBER_TEST_LISTEN_IP puts the server on another address of the machine
//! than 127.0.0.1 (see `listen_ip_from`).

mod common;

use common::{
    Server, blocking, check_decoder, check_encoder, encoded_sizes, h264_demanded_by,
    h264_under_test, layers_of, listen_ip, listen_ip_from, outbound_rtp, run_host_test,
    simulcast_sizes, wait_for,
};
use gelabber_media_core::{Audio, Device, Direction, Engine, Source, Transport, VideoFrame};
use mediasoup::prelude::*;
use mediasoup::producer::ProducerType;
// Trait methods (id, produce, consume); the name is taken by the native transport.
use mediasoup::prelude::Transport as _;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn native_client_round_trips_media_through_mediasoup() {
    if std::env::var_os("GELABBER_MEDIA_LOG").is_some() {
        gelabber_media_core::set_log_level(gelabber_media_core::LogLevel::Info);
    }
    let server = Server::start().await;
    round_trip(&server).await;
    server.close().await;
}

/// The call of the test above. All of it is dropped on return, which the
/// server needs to close.
async fn round_trip(server: &Server) {
    let engine = Engine::new(Audio::Dummy).unwrap();

    // Cameras: CI runners have none, so opening the default one must fail
    // cleanly; with a camera it must open and close.
    let cameras = engine.video_devices().unwrap();
    eprintln!("cameras: {cameras}");
    let camera = Source::camera(&engine, &json!({"width": 640, "height": 360}));
    match cameras.as_array().map(Vec::len) {
        Some(0) => assert!(camera.is_err(), "no camera, no source"),
        _ => eprintln!("camera: {:?}", camera.map(|c| c.state().unwrap())),
    }

    let device = Device::new(&engine).unwrap();
    let caps = serde_json::to_value(server.router.rtp_capabilities()).unwrap();
    device.load(&caps).unwrap();
    assert!(
        device
            .can_produce(gelabber_media_core::MediaKind::Audio)
            .unwrap()
    );
    assert!(
        device
            .can_produce(gelabber_media_core::MediaKind::Video)
            .unwrap()
    );
    let recv_caps = device.rtp_capabilities().unwrap();
    let recv_codecs: Vec<String> = recv_caps["codecs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["mimeType"].as_str().unwrap().to_ascii_lowercase())
        .collect();
    eprintln!("native receive codecs: {recv_codecs:?}");
    for mime in ["audio/opus", "video/vp8", "video/av1"] {
        assert!(
            recv_codecs.iter().any(|c| c == mime),
            "native can receive {mime}"
        );
    }
    eprintln!(
        "system video codecs: {}",
        gelabber_media_core::video_codecs().unwrap()
    );
    let with_h264 = h264_under_test(&recv_caps);
    if !with_h264 {
        eprintln!("no H264 in this core: Opus and VP8 only");
    }
    // The server parses this exact value in its `capabilities` handler.
    let _: RtpCapabilities = serde_json::from_value(recv_caps.clone()).unwrap();

    // Send side.
    let server_producers = Arc::new(Mutex::new(Vec::new()));
    let (server_send, send_params) = server.transport().await;
    let (send, send_events) = Transport::new(&device, Direction::Send, &send_params).unwrap();
    server.serve(
        send.clone(),
        server_send.clone(),
        send_events,
        server_producers.clone(),
    );

    let mic = Source::microphone(&engine, &json!({})).unwrap();

    let audio = {
        let (send, mic) = (send.clone(), mic.clone());
        blocking(move || {
            send.produce(
                &mic,
                &json!({"codecOptions": {"opusStereo": false, "opusDtx": true}}),
            )
        })
        .await
        .unwrap()
    };
    // Three simulcast layers like the web client (scaleResolutionDownBy 4, 2
    // and 1).
    let layers = json!([
        { "scaleResolutionDownBy": 4 },
        { "scaleResolutionDownBy": 2 },
        { "scaleResolutionDownBy": 1 },
    ]);
    // Per codec: its name, the producer's options and the test pattern's
    // size. AV1 like the web client sends it: one stream, at a size libaom
    // keeps up with on a runner, and capped so that it leaves the bandwidth
    // estimate room for the 720p layers of the others (VP9 included).
    let mut codecs = Vec::new();
    if with_h264 {
        codecs.push((
            "H264",
            json!({"codec": "video/H264", "encodings": layers, "codecOptions": {"videoGoogleStartBitrate": 5000}}),
            (1280, 720),
        ));
    }
    codecs.push((
        "VP8",
        json!({"codec": "video/VP8", "encodings": layers}),
        (1280, 720),
    ));
    // VP9 like the web client sends it: one encoding whose three spatial
    // layers are inside one stream, so the server sees an SVC producer.
    codecs.push((
        "VP9",
        json!({"codec": "video/VP9", "encodings": [{ "scalabilityMode": "L3T3_KEY" }]}),
        (1280, 720),
    ));
    codecs.push((
        "AV1",
        json!({"codec": "video/AV1", "encodings": [{ "maxBitrate": 300_000 }]}),
        (640, 360),
    ));
    // Per codec: its name and the native producer of its own test pattern.
    let mut produced = Vec::new();
    for (name, options, (width, height)) in codecs {
        let source = Source::test_pattern(&engine, width, height, 30).unwrap();
        let send = send.clone();
        let producer = blocking(move || send.produce(&source, &options))
            .await
            .unwrap();
        if name != "VP8" {
            eprintln!(
                "{name} rtpParameters: {}",
                producer.rtp_parameters().unwrap()
            );
        }
        produced.push((name, producer));
    }
    assert_eq!(server_producers.lock().unwrap().len(), 1 + produced.len());

    let server_producer = |id: String| {
        server_producers
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.id().to_string() == id)
            .cloned()
            .unwrap()
    };
    // Per codec: name, the server's producer, the native producer.
    let mut video: Vec<_> = produced
        .into_iter()
        .map(|(name, native)| (name, server_producer(native.id().to_owned()), native))
        .collect();
    let audio_server = server_producer(audio.id().to_owned());
    assert_eq!(audio_server.kind(), MediaKind::Audio);

    for (name, producer, _) in &video {
        wait_for(
            &format!("{name} RTP at the server"),
            Duration::from_secs(20),
            || {
                let producer = producer.clone();
                async move {
                    let stats = producer.get_stats().await.unwrap_or_default();
                    stats.iter().any(|s| s.byte_count > 0 && s.score > 0)
                }
            },
        )
        .await;
    }
    // The VP9 producer is SVC, not simulcast.
    for (name, producer, _) in &video {
        if *name == "VP9" {
            assert_eq!(producer.r#type(), ProducerType::Svc, "{name} is SVC");
        }
    }
    // All simulcast layers must come up (AV1 and VP9: their one stream). The
    // upper layers only start once libwebrtc's bandwidth estimate and CPU
    // budget allow them, so poll. All producers share the send transport's
    // estimate. On a busy runner it can fall to some 250 kbit/s in the first
    // seconds and then climbs 8 % a second, too slowly for every layer to
    // start in this wait. libwebrtc then holds layers back and says so, which
    // `check_held_back_layers` accepts. That every layer is sent at all is
    // `every_simulcast_layer_reaches_the_server`'s to prove, under an
    // estimate that delay cannot lower.
    for (name, producer, native) in &video {
        let expected = if matches!(*name, "AV1" | "VP9") { 1 } else { 3 };
        assert_eq!(
            producer.rtp_parameters().encodings.len(),
            expected,
            "{name}'s encodings at the server"
        );
        let start = Instant::now();
        let mut live = 0;
        while start.elapsed() < Duration::from_secs(20) {
            let stats = producer.get_stats().await.unwrap();
            live = stats.iter().filter(|s| s.byte_count > 0).count();
            if live == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        // Per stream: ssrc, rid, bytes, bit/s, score and packets lost (loss
        // is one of the signals that make the estimate fall).
        let stats = producer.get_stats().await.unwrap();
        eprintln!(
            "{name}: {live} live layer(s) after {:?}: {:?}",
            start.elapsed(),
            stats
                .iter()
                .map(|s| (
                    s.ssrc,
                    s.rid.clone(),
                    s.byte_count,
                    s.bitrate,
                    s.score,
                    s.packets_lost
                ))
                .collect::<Vec<_>>()
        );
        if live != expected {
            check_held_back_layers(name, producer, native).await;
        }
    }
    for (name, _, native) in &video {
        match *name {
            "H264" => check_encoder(name, &native.stats().unwrap(), "GELABBER_EXPECT_ENCODER"),
            "AV1" => check_encoder(
                name,
                &native.stats().unwrap(),
                "GELABBER_EXPECT_AV1_ENCODER",
            ),
            _ => {}
        }
    }

    // Receive side: the server consumes for the native client, paused until
    // the client is ready (like `consumerReady`).
    let (server_recv, recv_params) = server.transport().await;
    let (recv, recv_events) = Transport::new(&device, Direction::Recv, &recv_params).unwrap();
    server.serve(
        recv.clone(),
        server_recv.clone(),
        recv_events,
        Arc::new(Mutex::new(Vec::new())),
    );
    let client_caps: RtpCapabilities = serde_json::from_value(recv_caps).unwrap();
    let mut consumers = Vec::new();
    for (name, producer, _) in &video {
        let mut options = ConsumerOptions::new(producer.id(), client_caps.clone());
        options.paused = true;
        let server_consumer = server_recv.consume(options).await.unwrap();
        let announcement = json!({
            "id": server_consumer.id(),
            "producerId": producer.id(),
            "kind": "video",
            "rtpParameters": server_consumer.rtp_parameters(),
        });
        let native = {
            let recv = recv.clone();
            blocking(move || recv.consume(&announcement)).await.unwrap()
        };
        server_consumer.resume().await.unwrap();
        consumers.push((*name, server_consumer, native));
    }
    // Wait for decoded frames at the native sinks; on failure report both
    // ends (server consumer egress, libwebrtc inbound-rtp) for every codec
    // before failing.
    let mut missing = Vec::new();
    for (_, server_consumer, native) in &consumers {
        let mime =
            serde_json::to_value(&server_consumer.rtp_parameters().codecs[0]).unwrap()["mimeType"]
                .clone();
        let start = Instant::now();
        let mut frames = 0;
        while start.elapsed() < Duration::from_secs(20) {
            frames = native.stats().unwrap()["framesReceived"]
                .as_u64()
                .unwrap_or(0);
            if frames > 10 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let stats = native.stats().unwrap();
        eprintln!(
            "native consumer {mime}: {frames} frames, {}x{} after {:?}",
            stats["width"],
            stats["height"],
            start.elapsed()
        );
        if frames <= 10 {
            let inbound: Vec<Value> = stats["rtc"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|s| s["type"] == "inbound-rtp" || s["type"] == "transport")
                .collect();
            eprintln!(
                "{mime} native inbound-rtp/transport: {}",
                Value::Array(inbound)
            );
            let server_stats = server_consumer.get_stats().await.unwrap();
            eprintln!("{mime} server consumer stats: {server_stats:?}");
            eprintln!(
                "{mime} server consumer rtpParameters: {}",
                serde_json::to_string(server_consumer.rtp_parameters()).unwrap()
            );
            missing.push(mime);
        }
    }
    assert!(missing.is_empty(), "no decoded frames for {missing:?}");
    for (name, _, native) in &consumers {
        let stats = native.stats().unwrap();
        match *name {
            "H264" => check_decoder(name, &stats, "GELABBER_EXPECT_DECODER", "h264", true),
            // A system decoder named here is in front of dav1d; "dav1d" is
            // the one behind it.
            "AV1" => {
                let element = std::env::var("GELABBER_EXPECT_AV1_DECODER")
                    .is_ok_and(|expected| expected.starts_with("GStreamer"));
                check_decoder(name, &stats, "GELABBER_EXPECT_AV1_DECODER", "av1", element)
            }
            _ => {}
        }
    }

    // Frames for the viewer: I420 planes of the decoded size. A failed
    // assertion in the sink is caught at the FFI boundary and shows as
    // missing frames.
    #[derive(Default)]
    struct Seen {
        frames: u64,
        size: (u32, u32),
        varied: bool,
    }
    let seen = Arc::new(Mutex::new(Seen::default()));
    let sink_seen = seen.clone();
    let (_, _, viewer) = consumers
        .iter_mut()
        .find(|(name, ..)| *name == "VP8")
        .unwrap();
    viewer
        .set_video_sink(Some(Box::new(move |frame: &VideoFrame<'_>| {
            let (w, h) = (frame.width as usize, frame.height as usize);
            let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
            assert!(frame.stride_y >= w && frame.stride_u >= cw && frame.stride_v >= cw);
            // Up to the end of the last row (gm_video_frame).
            assert!(frame.y.len() >= frame.stride_y * (h - 1) + w);
            assert!(frame.u.len() >= frame.stride_u * (ch - 1) + cw);
            assert!(frame.v.len() >= frame.stride_v * (ch - 1) + cw);
            let row = &frame.y[..w];
            let mut seen = sink_seen.lock().unwrap();
            seen.frames += 1;
            seen.size = (frame.width, frame.height);
            seen.varied |= row.iter().min() != row.iter().max();
        })))
        .unwrap();
    wait_for("frames at the video sink", Duration::from_secs(10), || {
        let seen = seen.clone();
        async move { seen.lock().unwrap().frames > 10 }
    })
    .await;
    viewer.set_video_sink(None).unwrap();
    let after_removal = {
        let seen = seen.lock().unwrap();
        eprintln!(
            "video sink: {} frames, {:?}, varied {}",
            seen.frames, seen.size, seen.varied
        );
        assert!(seen.size.0 >= 320 && seen.size.1 >= 180, "{:?}", seen.size);
        assert!(seen.varied, "test pattern rows are not flat");
        seen.frames
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(seen.lock().unwrap().frames, after_removal, "sink removed");

    // Sender controls the web client uses: encodings with bitrate caps and
    // priority, replaceTrack, and track enabled.
    let (_, _, vp8) = video.iter_mut().find(|(name, ..)| *name == "VP8").unwrap();
    let params = vp8.parameters().unwrap();
    assert_eq!(
        params["encodings"].as_array().map(Vec::len),
        Some(3),
        "{params}"
    );
    vp8.set_parameters(&json!({"encodings": [
        {"maxBitrate": 150_000},
        {"maxBitrate": 500_000},
        {"maxBitrate": 1_200_000, "maxFramerate": 15, "priority": "high", "networkPriority": "high"},
    ]}))
    .unwrap();
    let params = vp8.parameters().unwrap();
    eprintln!("VP8 sender parameters: {params}");
    assert_eq!(params["encodings"][0]["maxBitrate"], 150_000);
    assert_eq!(params["encodings"][1]["maxBitrate"], 500_000);
    assert_eq!(params["encodings"][2]["maxBitrate"], 1_200_000);
    assert_eq!(params["encodings"][2]["priority"], "high");
    assert_eq!(params["encodings"][2]["networkPriority"], "high");
    assert!(
        vp8.set_parameters(&json!({"encodings": [{"priority": "urgent"}]}))
            .is_err()
    );
    let replacement = Source::test_pattern(&engine, 640, 360, 15).unwrap();
    vp8.replace_source(&replacement).unwrap();
    assert!(vp8.replace_source(&mic).is_err(), "kind mismatch refused");
    replacement.set_enabled(false).unwrap();
    replacement.set_enabled(true).unwrap();

    assert_no_tcp_candidates(server, &device, &mic).await;

    // Native objects close in dependency order.
    drop(consumers);
    drop((audio, video));
    drop((send, recv));
}

/// For a producer whose layers did not all reach the server. A layer may be
/// missing only if the sender held it back: it sent no byte of it, and a
/// layer's qualityLimitationReason names the bandwidth estimate or the CPU.
/// One layer at least must arrive. Every layer the sender did send must be at
/// the server under its rid; losing one between the native client and the
/// server is what the layer check is for.
async fn check_held_back_layers(
    name: &str,
    producer: &Producer,
    native: &gelabber_media_core::Producer,
) {
    let sender = outbound_rtp(native);
    eprintln!("{name} native outbound-rtp: {sender}");
    eprintln!(
        "{name} send bandwidth estimate (bit/s): {}",
        available_outgoing_bitrate(native)
    );
    let layers = sender.as_array().cloned().unwrap_or_default();
    let bytes_sent = |rid: &Option<String>| {
        layers
            .iter()
            .find(|layer| layer["rid"].as_str() == rid.as_deref())
            .and_then(|layer| layer["bytesSent"].as_u64())
            .unwrap_or(0)
    };
    let rids: Vec<Option<String>> = producer
        .rtp_parameters()
        .encodings
        .iter()
        .map(|encoding| encoding.rid.clone())
        .collect();
    // Packets sent just before the snapshot above may still be on their way.
    let start = Instant::now();
    let mut at_server = live_rids(producer).await;
    while start.elapsed() < Duration::from_secs(2)
        && rids
            .iter()
            .any(|rid| bytes_sent(rid) > 0 && !at_server.contains(rid))
    {
        tokio::time::sleep(Duration::from_millis(200)).await;
        at_server = live_rids(producer).await;
    }
    // libwebrtc names the limitation per stream: the lowest layer may say
    // `none` while an upper one is held back for the estimate.
    let reasons: Vec<(Option<&str>, &str)> = layers
        .iter()
        .map(|layer| {
            let reason = layer["qualityLimitationReason"].as_str();
            (layer["rid"].as_str(), reason.unwrap_or("unknown"))
        })
        .collect();
    let limited = reasons
        .iter()
        .any(|(_, reason)| matches!(*reason, "bandwidth" | "cpu"));
    let missing: Vec<_> = rids.iter().filter(|rid| !at_server.contains(rid)).collect();
    for rid in &missing {
        let sent = bytes_sent(rid);
        assert_eq!(
            sent, 0,
            "{name} layer {rid:?}: the sender sent {sent} bytes of it, the server got none"
        );
    }
    assert!(
        missing.len() < rids.len(),
        "{name} sends at least one of its layers: it held back all of {rids:?} \
         (qualityLimitationReason by rid: {reasons:?})"
    );
    assert!(
        missing.is_empty() || limited,
        "{name} sends all its layers: {missing:?} sent nothing, and no layer is limited \
         (qualityLimitationReason by rid: {reasons:?})"
    );
    eprintln!(
        "{name}: the sender holds back {missing:?} (qualityLimitationReason by rid: \
         {reasons:?}); every layer it sent reached the server"
    );
}

/// The rids of a server producer's streams that received RTP.
async fn live_rids(producer: &Producer) -> Vec<Option<String>> {
    producer
        .get_stats()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|stream| stream.byte_count > 0)
        .map(|stream| stream.rid)
        .collect()
}

/// libwebrtc's send-side bandwidth estimate, from the candidate pair in the
/// producer's stats (`availableOutgoingBitrate`), or null.
fn available_outgoing_bitrate(native: &gelabber_media_core::Producer) -> Value {
    let stats = native.stats().unwrap_or_default();
    stats
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| s["type"] == "candidate-pair" && !s["availableOutgoingBitrate"].is_null())
        .map(|s| s["availableOutgoingBitrate"].clone())
        .unwrap_or(Value::Null)
}

/// Where the send bandwidth estimate of
/// `every_simulcast_layer_reaches_the_server` starts, in kbit/s. It carries
/// all three layers of a 720p VP8 and H264 stream at once (at most 0.2, 0.7
/// and 2.5 Mbit/s each).
const FIXED_ESTIMATE_KBPS: u32 = 8000;

/// How many frames the sender encodes in its busiest layer before a layer
/// still missing at the server counts as never sent: 10 s of a 30 fps test
/// pattern. The bound runs at the speed of the call, not of a clock, so a
/// slow runner gets as many frames as a fast one.
const FRAMES_TO_WAIT: u64 = 300;

/// A native sender sends every simulcast layer it configures, and each one
/// reaches the server under its rid: what the web client's three layers
/// (`scaleResolutionDownBy` 4, 2 and 1) need from the native core.
///
/// The round trip above cannot demand this. Its upper layers start only
/// once libwebrtc's bandwidth estimate leaves room for them, and on a busy
/// runner the estimate fell to some 250 kbit/s and climbed back too slowly
/// for VP8's 720p layer (#409; GEL-77 for the test below it). Here the call
/// negotiates no bandwidth feedback (no transport-cc, no REMB): the estimate
/// starts at FIXED_ESTIMATE_KBPS and does not read delay, only reported
/// packet loss could lower it. Each producer, the second one too, meets that
/// estimate with its first frame, and libwebrtc starts every layer there.
/// What the server's feedback does to the layers stays the round trip's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_simulcast_layer_reaches_the_server() {
    if std::env::var_os("GELABBER_MEDIA_LOG").is_some() {
        gelabber_media_core::set_log_level(gelabber_media_core::LogLevel::Info);
    }
    let server = Server::start().await;
    every_layer(&server).await;
    server.close().await;
}

/// The router's RTP capabilities without what a sender estimates its
/// bandwidth from: the transport-cc and abs-send-time header extensions and
/// the transport-cc and goog-remb feedback.
fn without_bandwidth_feedback(mut capabilities: Value) -> Value {
    if let Some(extensions) = capabilities["headerExtensions"].as_array_mut() {
        extensions.retain(|extension| {
            let uri = extension["uri"].as_str().unwrap_or_default();
            !uri.contains("transport-wide-cc") && !uri.contains("abs-send-time")
        });
    }
    for codec in capabilities["codecs"].as_array_mut().into_iter().flatten() {
        if let Some(feedback) = codec["rtcpFeedback"].as_array_mut() {
            feedback
                .retain(|fb| !matches!(fb["type"].as_str(), Some("transport-cc" | "goog-remb")));
        }
    }
    capabilities
}

/// The call of the test above, dropped on return.
async fn every_layer(server: &Server) {
    let engine = Engine::new(Audio::Dummy).unwrap();
    let device = Device::new(&engine).unwrap();
    let caps = serde_json::to_value(server.router.rtp_capabilities()).unwrap();
    device.load(&without_bandwidth_feedback(caps)).unwrap();

    let server_producers = Arc::new(Mutex::new(Vec::new()));
    let (server_send, send_params) = server.transport().await;
    let (send, send_events) = Transport::new(&device, Direction::Send, &send_params).unwrap();
    server.serve(
        send.clone(),
        server_send,
        send_events,
        server_producers.clone(),
    );
    let at_server = |id: &str| {
        server_producers
            .lock()
            .unwrap()
            .iter()
            .find(|producer| producer.id().to_string() == id)
            .cloned()
            .unwrap()
    };
    // Audio first: the harness, unlike the gateway, passes an empty CNAME
    // on, which mediasoup refuses for a transport's first producer.
    let mic = Source::microphone(&engine, &json!({})).unwrap();
    let audio = {
        let (send, mic) = (send.clone(), mic.clone());
        blocking(move || send.produce(&mic, &json!({})))
            .await
            .unwrap()
    };

    let mut codecs = vec!["VP8"];
    if h264_under_test(&device.rtp_capabilities().unwrap()) {
        codecs.push("H264");
    }
    let mut video = Vec::new();
    for codec in codecs {
        let source = Source::test_pattern(&engine, 1280, 720, 30).unwrap();
        let options = json!({
            "codec": format!("video/{codec}"),
            "encodings": [
                { "scaleResolutionDownBy": 4 },
                { "scaleResolutionDownBy": 2 },
                { "scaleResolutionDownBy": 1 },
            ],
            "codecOptions": { "videoGoogleStartBitrate": FIXED_ESTIMATE_KBPS },
        });
        let native = {
            let send = send.clone();
            blocking(move || send.produce(&source, &options))
                .await
                .unwrap()
        };
        let producer = at_server(native.id());
        assert_eq!(
            producer.rtp_parameters().encodings.len(),
            3,
            "{codec}'s encodings at the server"
        );
        video.push((codec, producer, native));
    }

    // A sender whose encoder does not start, or whose transport does not
    // connect, fails here: the frame-counted wait below needs frames.
    for (codec, producer, _) in &video {
        wait_for(
            &format!("{codec} RTP at the server"),
            Duration::from_secs(20),
            || {
                let producer = producer.clone();
                async move { !live_rids(&producer).await.is_empty() }
            },
        )
        .await;
    }
    for (codec, producer, native) in &video {
        let rids: Vec<Option<String>> = producer
            .rtp_parameters()
            .encodings
            .iter()
            .map(|encoding| encoding.rid.clone())
            .collect();
        // Polls until every layer is live or the sender has encoded
        // FRAMES_TO_WAIT frames in its busiest layer.
        let (live, encoded) = loop {
            let live = live_rids(producer).await;
            let encoded = outbound_rtp(native)
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|layer| layer["framesEncoded"].as_u64())
                .max()
                .unwrap_or(0);
            if rids.iter().all(|rid| live.contains(rid)) || encoded >= FRAMES_TO_WAIT {
                break (live, encoded);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        eprintln!(
            "{codec}: layers {live:?} live of {rids:?} after {encoded} frames, send bandwidth \
             estimate {} bit/s",
            available_outgoing_bitrate(native)
        );
        let missing: Vec<_> = rids.iter().filter(|rid| !live.contains(rid)).collect();
        if !missing.is_empty() {
            eprintln!("{codec} native outbound-rtp: {}", outbound_rtp(native));
        }
        assert!(
            missing.is_empty(),
            "{codec} sends all its layers: {missing:?} never reached the server"
        );
    }

    drop(video);
    drop(audio);
    drop(send);
}

/// Simulcast from pictures whose sides do not divide by the layers' scale
/// factors: a 1366x768 screen, a window, a camera picture libwebrtc stepped
/// down, with two of the web client's layers (a quarter and the whole). libvpx
/// encodes the layers only when each has exactly the picture's aspect and
/// sends nothing otherwise, so the picture loses the columns and rows that
/// do not divide. Layers at an eighth, which no source is prepared for, get
/// there through what the encoder asks of its source.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn simulcast_layers_fit_a_picture_of_any_size() {
    if std::env::var_os("GELABBER_MEDIA_LOG").is_some() {
        gelabber_media_core::set_log_level(gelabber_media_core::LogLevel::Info);
    }
    let server = Server::start().await;
    layers_by_size(&server).await;
    server.close().await;
}

/// The call of the test above, dropped on return.
async fn layers_by_size(server: &Server) {
    let engine = Engine::new(Audio::Dummy).unwrap();
    let device = Device::new(&engine).unwrap();
    let caps = serde_json::to_value(server.router.rtp_capabilities()).unwrap();
    device.load(&caps).unwrap();

    let server_producers = Arc::new(Mutex::new(Vec::new()));
    let (server_send, send_params) = server.transport().await;
    let (send, send_events) = Transport::new(&device, Direction::Send, &send_params).unwrap();
    server.serve(
        send.clone(),
        server_send,
        send_events,
        server_producers.clone(),
    );
    // Audio first: the harness, unlike the gateway, passes an empty CNAME
    // on, which mediasoup refuses for a transport's first producer.
    let mic = Source::microphone(&engine, &json!({})).unwrap();
    let audio = {
        let (send, mic) = (send.clone(), mic.clone());
        blocking(move || send.produce(&mic, &json!({})))
            .await
            .unwrap()
    };

    // Codec, width, height and the scale factor of the small layer.
    let mut sizes = vec![
        ("VP8", 1366u32, 768u32, 4u64),
        ("VP8", 1894, 1012, 4),
        ("VP8", 480, 270, 4),
        ("VP8", 1366, 768, 8),
    ];
    // A small H264 layer whose width is not a multiple of four (250), which
    // GStreamer pads its rows to. The sides divide by 8, the alignment
    // libwebrtc asks of these layers, so the first size is the last.
    if h264_under_test(&device.rtp_capabilities().unwrap()) {
        sizes.push(("H264", 1000, 704, 4));
    }
    for (codec, width, height, factor) in sizes {
        let name = format!("{codec} {width}x{height} over {factor} and 1");
        // Ten pictures a second, so that a slow machine does not step the
        // picture down before its size is read.
        let source = Source::test_pattern(&engine, width, height, 10).unwrap();
        // With a start and a least bitrate that carry both layers: what is
        // under test is their sizes, not the bandwidth estimate. On a busy
        // runner the estimate read delays as congestion and fell to 184 kbps,
        // too slow to climb back before the wait ended (GEL-77).
        let options = json!({
            "codec": format!("video/{codec}"),
            "encodings": [{ "scaleResolutionDownBy": factor }, { "scaleResolutionDownBy": 1 }],
            "codecOptions": { "videoGoogleStartBitrate": 3000, "videoGoogleMinBitrate": 3000 },
        });
        let native = {
            let send = send.clone();
            blocking(move || send.produce(&source, &options))
                .await
                .unwrap()
        };
        let at_server = server_producers
            .lock()
            .unwrap()
            .iter()
            .find(|producer| producer.id().to_string() == native.id())
            .cloned()
            .unwrap();
        assert_eq!(
            simulcast_sizes(&name, &native, &at_server).await,
            layers_of(width.into(), height.into(), factor),
            "{name}"
        );
    }

    // A Live's other resolution and other source (GEL-212): the producer
    // sends its layers at the new size, from the source that runs.
    let name = "a running VP8 producer";
    let source = Source::test_pattern(&engine, 960, 720, 10).unwrap();
    let options = json!({
        "codec": "video/VP8",
        "encodings": [{ "scaleResolutionDownBy": 4 }, { "scaleResolutionDownBy": 1 }],
        "codecOptions": { "videoGoogleStartBitrate": 3000, "videoGoogleMinBitrate": 3000 },
    });
    let mut native = {
        let send = send.clone();
        blocking(move || send.produce(&source, &options))
            .await
            .unwrap()
    };
    let id = native.id().to_string();
    let at_server = server_producers.lock().unwrap().last().cloned().unwrap();
    assert_eq!(at_server.id().to_string(), id);
    assert_eq!(
        simulcast_sizes(name, &native, &at_server).await,
        layers_of(960, 720, 4)
    );
    native
        .set_parameters(&json!({"encodings": [
            { "scaleResolutionDownBy": 6 }, { "scaleResolutionDownBy": 1.5 },
        ]}))
        .unwrap();
    until_sizes("two thirds", &native, layers_of(640, 480, 4)).await;
    let other = Source::test_pattern(&engine, 480, 360, 10).unwrap();
    native.replace_source(&other).unwrap();
    until_sizes("another source", &native, layers_of(320, 240, 4)).await;
    assert_eq!(native.id(), id);
    assert!(!at_server.closed());

    drop(audio);
    drop(send);
}

async fn until_sizes(what: &str, native: &gelabber_media_core::Producer, wanted: Vec<(u64, u64)>) {
    let start = Instant::now();
    while encoded_sizes(native) != wanted {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{what}: {} instead of {wanted:?}",
            outbound_rtp(native)
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    eprintln!("{what}: {wanted:?} after {:?}", start.elapsed());
}

/// Application sound on Windows (WASAPI process loopback), as far as a
/// machine without sound devices takes it. The list is an array of
/// applications, without this process. A binary that plays nothing is no
/// error: the capture starts, mixes silence on the system clock and waits
/// for the binary to play (no loopback client yet). "Every application"
/// either captures or says why with Windows' reason, not with the stub's
/// "not available" of 0.6.0-alpha.1. Both captures end cleanly when dropped,
/// and the engine goes on. Nothing else in CI calls these on Windows.
#[test]
fn windows_application_sound_starts_and_ends() {
    if !cfg!(windows) {
        eprintln!("skipped: the Linux voice test (GELABBER_TEST_AUDIO) covers PipeWire");
        return;
    }
    let engine = Engine::new(Audio::Dummy).unwrap();
    let apps = engine.audio_apps().unwrap();
    eprintln!("applications playing: {apps}");
    for app in apps.as_array().expect("a list") {
        assert!(app["id"].is_string() && app["name"].is_string(), "{app}");
        assert!(app["streams"].as_u64().unwrap_or(0) > 0, "{app}");
    }

    let waiting = Source::app_audio(&engine, &json!({"app": "no-such-program.exe"}))
        .expect("a binary that plays nothing is no error");
    let first = waiting.state().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let later = waiting.state().unwrap();
    eprintln!("waiting for no-such-program.exe: {first} -> {later}");
    assert_eq!(later["state"], "live");
    assert_eq!(later["streams"], 0);
    assert!(
        later["frames"].as_u64().unwrap() >= first["frames"].as_u64().unwrap() + 20,
        "the mix goes on in 10 ms blocks"
    );
    drop(waiting);

    match Source::app_audio(&engine, &json!({"app": ""})) {
        Ok(every) => {
            std::thread::sleep(Duration::from_millis(300));
            let state = every.state().unwrap();
            eprintln!("every application: {state}");
            assert_eq!(state["state"], "live");
            assert_eq!(state["streams"], 1, "one client for all but this process");
        }
        Err(error) => {
            eprintln!("every application: {error}");
            let error = error.to_string();
            assert!(!error.contains("not available on Windows"), "{error}");
            assert!(error.contains("application sound"), "{error}");
        }
    }
    Source::test_pattern(&engine, 640, 360, 30).unwrap();
}

/// AV1 temporal units as the core's system encoders hand them on:
/// desktop/native/tests/av1_obu_test.cc runs the OBU parser without an
/// encoder, on every platform.
#[test]
fn av1_key_frames_carry_a_sequence_header() {
    run_host_test("av1_obu_test", "AV1 OBUs");
}

/// A GStreamer decoder in front of a software one that fails after it has
/// decoded (GEL-520): desktop/native/tests/decoder_restart_test.cc runs the
/// choice between a fresh start and the software decoder without
/// GStreamer, on every platform.
#[test]
fn a_decoder_that_has_decoded_starts_afresh_once() {
    run_host_test("decoder_restart_test", "decoder restarts");
}

/// "Video nur in Software kodieren" on a system whose only H264 encoder is
/// the GPU's (GEL-190): desktop/native/tests/h264_encoder_choice_test.cc runs
/// the choice without system codecs, on every platform.
#[test]
fn software_encoding_leaves_a_running_h264_video_its_encoder() {
    run_host_test("h264_encoder_choice_test", "H264 encoder choice");
}

/// A run that names the H264 encoder to find must not pass on a core without
/// H264 by skipping the H264 half.
#[test]
fn an_expected_encoder_demands_h264() {
    assert_eq!(h264_demanded_by(None, None), None);
    assert_eq!(h264_demanded_by(Some("0"), Some("")), None);
    assert_eq!(
        h264_demanded_by(Some("1"), None),
        Some("GELABBER_EXPECT_H264=1")
    );
    assert_eq!(
        h264_demanded_by(None, Some("GStreamer x264enc")),
        Some("GELABBER_EXPECT_ENCODER or _DECODER is set")
    );
}

/// The server stays on 127.0.0.1 unless GELABBER_TEST_LISTEN_IP names an
/// address; a variable left empty counts as unset.
#[test]
fn the_server_listens_on_loopback_unless_told_otherwise() {
    let loopback: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let other: std::net::IpAddr = "192.0.2.7".parse().unwrap();
    assert_eq!(listen_ip_from(None), loopback);
    assert_eq!(listen_ip_from(Some("")), loopback);
    assert_eq!(listen_ip_from(Some("192.0.2.7")), other);
}

fn local_candidates(transport: &Transport) -> Vec<Value> {
    transport
        .stats()
        .unwrap()
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s["type"] == "local-candidate")
        .collect()
}

/// The media server has no ICE-TCP, so the core gathers no TCP candidates:
/// each would be a listening socket, which is what the Windows firewall asks
/// about. libwebrtc only gets to its TCP gathering phase while ICE is still
/// unconnected, so this transport's remote candidates point at a local socket
/// that never answers.
async fn assert_no_tcp_candidates(server: &Server, device: &Device, mic: &Source) {
    let silent = std::net::UdpSocket::bind((listen_ip(), 0)).unwrap();
    let port = silent.local_addr().unwrap().port();
    let (server_transport, mut params) = server.transport().await;
    for candidate in params["iceCandidates"].as_array_mut().unwrap() {
        candidate["port"] = json!(port);
    }
    let (transport, events) = Transport::new(device, Direction::Send, &params).unwrap();
    server.serve(
        transport.clone(),
        server_transport,
        events,
        Arc::new(Mutex::new(Vec::new())),
    );
    let producer = {
        let (transport, mic) = (transport.clone(), mic.clone());
        blocking(move || transport.produce(&mic, &json!({})))
            .await
            .unwrap()
    };
    wait_for("local ICE candidates", Duration::from_secs(10), || {
        let transport = transport.clone();
        async move { !local_candidates(&transport).is_empty() }
    })
    .await;
    // The gathering phases (UDP, relay, TCP) start 50 ms apart.
    tokio::time::sleep(Duration::from_secs(1)).await;
    let candidates = local_candidates(&transport);
    eprintln!(
        "local candidates without a connection: {:?}",
        candidates
            .iter()
            .map(|c| (c["protocol"].clone(), c["candidateType"].clone()))
            .collect::<Vec<_>>()
    );
    for candidate in &candidates {
        assert_eq!(candidate["protocol"], "udp", "{candidate}");
    }
    drop(producer);
}
