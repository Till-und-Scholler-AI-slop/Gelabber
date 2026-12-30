//! Screen capture through xdg-desktop-portal and PipeWire, encoded as H264,
//! sent through mediasoup 0.36 and decoded by a native consumer; then shared
//! as VP8 in two simulcast layers, the sizes the web client's ladder needs.
//!
//! Needs a Wayland session with PipeWire and a portal that answers without a
//! dialog; CI runs it in desktop/native/scripts/fake-desktop-session.sh (real
//! portal frontend, test ScreenCast backend). Skipped unless
//! GELABBER_TEST_SCREEN=1 so a developer desktop never opens a picker.
//!
//! On Windows the primary monitor through Windows.Graphics.Capture, shared
//! as the web client does it. The core captures it without the system picker
//! only with GELABBER_TEST_SCREEN_MONITOR=1 in its environment (CI's
//! Windows job); skipped without that, and where Windows cannot capture.

mod common;

use common::{Server, blocking, check_encoder, consume, layers_of, simulcast_sizes, wait_for};
use gelabber_media_core::{Audio, Direction, Engine, Source};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn screen_capture_reaches_a_consumer() {
    if std::env::var_os("GELABBER_TEST_SCREEN").is_none() {
        eprintln!("skipped: set GELABBER_TEST_SCREEN=1 inside a Wayland session with a portal");
        return;
    }
    let server = Server::start().await;
    share_a_screen(&server).await;
    server.close().await;
}

/// The call of the test above, dropped on return.
async fn share_a_screen(server: &Server) {
    let engine = Engine::new(Audio::Dummy).unwrap();
    let device = server.device(&engine);

    let screen = Source::screen(&engine, &json!({"type": "screen", "fps": 30})).unwrap();
    let start = Instant::now();
    let mut state = screen.state().unwrap();
    while state["state"] == "pending" && start.elapsed() < Duration::from_secs(30) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        state = screen.state().unwrap();
    }
    eprintln!("screen source after {:?}: {state}", start.elapsed());
    assert_eq!(state["state"], "live", "portal picked a source");
    wait_for("captured frames", Duration::from_secs(20), || {
        let screen = screen.clone();
        async move { screen.state().unwrap()["frames"].as_u64().unwrap_or(0) > 5 }
    })
    .await;

    let (send, _, server_producers) = server.connect(&device, Direction::Send).await;
    let producer = {
        let (send, screen) = (send.clone(), screen.clone());
        blocking(move || send.produce(&screen, &json!({"codec": "video/H264"})))
            .await
            .unwrap()
    };
    let server_producer = server_producers.lock().unwrap()[0].clone();
    wait_for("screen RTP at the server", Duration::from_secs(20), || {
        let producer = server_producer.clone();
        async move {
            let stats = producer.get_stats().await.unwrap_or_default();
            stats.iter().any(|s| s.byte_count > 0)
        }
    })
    .await;

    let (recv, server_recv, _) = server.connect(&device, Direction::Recv).await;
    let (_server_consumer, consumer) =
        consume(&device, &server_recv, &recv, &server_producer).await;

    let start = Instant::now();
    let mut stats = consumer.stats().unwrap();
    while stats["framesReceived"].as_u64().unwrap_or(0) <= 10
        && start.elapsed() < Duration::from_secs(20)
    {
        tokio::time::sleep(Duration::from_millis(200)).await;
        stats = consumer.stats().unwrap();
    }
    let sender = producer.stats().unwrap();
    let outbound: Vec<Value> = sender
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s["type"] == "outbound-rtp")
        .map(|s| {
            json!({
                "frameWidth": s["frameWidth"], "frameHeight": s["frameHeight"],
                "framesEncoded": s["framesEncoded"], "framesPerSecond": s["framesPerSecond"],
                "encoderImplementation": s["encoderImplementation"],
                "qualityLimitationReason": s["qualityLimitationReason"],
            })
        })
        .collect();
    eprintln!("screen sender: {}", Value::Array(outbound));
    eprintln!(
        "screen consumer: {} frames, {}x{} after {:?}; source {}",
        stats["framesReceived"],
        stats["width"],
        stats["height"],
        start.elapsed(),
        screen.state().unwrap()
    );
    assert!(
        stats["framesReceived"].as_u64().unwrap_or(0) > 10,
        "decoded screen frames"
    );
    assert!(stats["width"].as_u64().unwrap_or(0) >= 320);
    check_encoder("screen", &sender, "GELABBER_EXPECT_ENCODER");
    drop(consumer);
    drop(producer);

    // A share from the web client: VP8 with a layer at a quarter and one in
    // full. The session's monitor is 1366 wide, which no quarter comes out
    // of; libvpx would encode neither layer of it.
    let captured = screen.state().unwrap();
    let (width, height) = (
        captured["width"].as_u64().unwrap(),
        captured["height"].as_u64().unwrap(),
    );
    let shared = {
        let (send, screen) = (send.clone(), screen.clone());
        // The start bitrate carries both layers at once; the page leaves
        // that to the bandwidth estimate.
        let options = json!({
            "codec": "video/VP8",
            "encodings": [{ "scaleResolutionDownBy": 4 }, { "scaleResolutionDownBy": 1 }],
            "codecOptions": { "videoGoogleStartBitrate": 3000 },
        });
        blocking(move || send.produce(&screen, &options))
            .await
            .unwrap()
    };
    let shared_at_server = server_producers.lock().unwrap()[1].clone();
    assert_eq!(
        simulcast_sizes("screen as VP8", &shared, &shared_at_server).await,
        layers_of(width, height, 4),
        "layers of the {width}x{height} screen"
    );

    drop(shared);
    drop((send, recv));
    drop(screen);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn windows_capture_of_the_primary_monitor_reaches_mediasoup() {
    if !cfg!(windows) {
        eprintln!("skipped: Windows.Graphics.Capture is the Windows core's");
        return;
    }
    if std::env::var("GELABBER_TEST_SCREEN_MONITOR").as_deref() != Ok("1") {
        eprintln!(
            "skipped: set GELABBER_TEST_SCREEN_MONITOR=1 to capture the primary monitor without the picker"
        );
        return;
    }
    let server = Server::start().await;
    share_the_primary_monitor(&server).await;
    server.close().await;
}

/// The call of the test above, dropped on return.
async fn share_the_primary_monitor(server: &Server) {
    let engine = Engine::new(Audio::Dummy).unwrap();
    let screen = match Source::screen(&engine, &json!({"type": "screen", "fps": 30})) {
        Ok(screen) => screen,
        // GraphicsCaptureSession::IsSupported() said no: Windows before 10
        // 1903, or a session that cannot capture. CI's runner can.
        Err(error) if error.to_string().contains("not supported on this Windows") => {
            return gelabber_testing::missing(&format!("screen capture ({error})"));
        }
        Err(error) => panic!("screen source on Windows: {error}"),
    };
    let start = Instant::now();
    let mut state = screen.state().unwrap();
    while state["state"] == "pending" && start.elapsed() < Duration::from_secs(20) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        state = screen.state().unwrap();
    }
    eprintln!("screen source after {:?}: {state}", start.elapsed());
    assert_eq!(state["state"], "live", "the primary monitor is captured");
    wait_for("captured frames", Duration::from_secs(20), || {
        let screen = screen.clone();
        async move { screen.state().unwrap()["frames"].as_u64().unwrap_or(0) > 5 }
    })
    .await;
    let captured = screen.state().unwrap();
    eprintln!("screen source: {captured}");
    let (width, height) = (
        captured["width"].as_u64().unwrap(),
        captured["height"].as_u64().unwrap(),
    );
    assert!(
        width >= 320 && height >= 200,
        "a monitor of {width}x{height}"
    );
    assert!(captured.get("app").is_none(), "a screen is no program's");

    let device = server.device(&engine);
    let (send, _, server_producers) = server.connect(&device, Direction::Send).await;
    // As the web client shares a screen: VP8, a layer at a quarter and one
    // in full. The source crops to multiples of 4, so both come out.
    let shared = {
        let (send, screen) = (send.clone(), screen.clone());
        let options = json!({
            "codec": "video/VP8",
            "encodings": [{ "scaleResolutionDownBy": 4 }, { "scaleResolutionDownBy": 1 }],
            "codecOptions": { "videoGoogleStartBitrate": 3000 },
        });
        blocking(move || send.produce(&screen, &options))
            .await
            .unwrap()
    };
    let shared_at_server = server_producers.lock().unwrap()[0].clone();
    assert_eq!(
        simulcast_sizes("primary monitor as VP8", &shared, &shared_at_server).await,
        layers_of(width, height, 4),
        "layers of the {width}x{height} monitor"
    );
    let state = screen.state().unwrap();
    eprintln!("screen source at the end: {state}");
    assert_eq!(state["state"], "live", "still capturing");

    drop(shared);
    drop(send);
    drop(screen);
}
