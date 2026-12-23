//! Voice through the platform audio device module: a PulseAudio
//! (pipewire-pulse) monitor source as the microphone, the web client's three
//! processing modes, Opus through mediasoup 0.36, and playout of the consumer
//! on a null sink.
//!
//! Needs the session from desktop/native/scripts/fake-desktop-session.sh,
//! which plays white noise into the microphone for ten minutes. Skipped
//! unless GELABBER_TEST_AUDIO=1 so a developer machine's real devices stay
//! alone.
//!
//! The session's sound cards are null sinks on the system clock. What the
//! source-audio mix does with a card whose clock is off is simulated, in a
//! test of its own that needs no session.

mod common;

use common::{Server, blocking, run_host_test, wait_for};
use gelabber_media_core::{
    Audio, Consumer, Device, Direction, Engine, OutputSound, Producer, ProgramStream,
    ProgramVolumes, Source, Transport,
};
use mediasoup::prelude::Transport as _;
use mediasoup::prelude::*;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

async fn produce(send: &Transport, source: &Source, options: Value) -> Producer {
    let (send, source) = (send.clone(), source.clone());
    blocking(move || send.produce(&source, &options))
        .await
        .unwrap()
}

/// Plays `producer` here, once the server's half is resumed; that half ends
/// the sound when it is dropped.
async fn consume(
    device: &Device,
    server_recv: &WebRtcTransport,
    recv: &Transport,
    producer: &mediasoup::prelude::Producer,
) -> (mediasoup::prelude::Consumer, Consumer) {
    let caps: RtpCapabilities = serde_json::from_value(device.rtp_capabilities().unwrap()).unwrap();
    let mut options = ConsumerOptions::new(producer.id(), caps);
    options.paused = true;
    let server_consumer = server_recv.consume(options).await.unwrap();
    let announcement = json!({
        "id": server_consumer.id(),
        "producerId": producer.id(),
        "kind": "audio",
        "rtpParameters": server_consumer.rtp_parameters(),
    });
    let recv = recv.clone();
    let consumer = blocking(move || recv.consume(&announcement)).await.unwrap();
    server_consumer.resume().await.unwrap();
    (server_consumer, consumer)
}

/// Polls the microphone meters until `ready` accepts a window that was
/// measured after this call (the meters keep their last values while capture
/// processing is idle).
async fn levels_when(engine: &Engine, what: &str, ready: impl Fn(&Value) -> bool) -> Value {
    let blocks = |l: &Value| l["blocks"].as_u64().unwrap_or(0);
    let start = Instant::now();
    let mut levels = engine.audio_levels().unwrap();
    // One meter window is 8 blocks of 10 ms; skip the one in progress.
    let fresh_after = blocks(&levels) + 16;
    let accept = |l: &Value| blocks(l) >= fresh_after && ready(l);
    while !accept(&levels) && start.elapsed() < Duration::from_secs(15) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        levels = engine.audio_levels().unwrap();
    }
    eprintln!("{what}: {levels}");
    assert!(
        blocks(&levels) >= fresh_after,
        "{what}: capture processing stalled: {levels}"
    );
    assert!(ready(&levels), "{what}: {levels}");
    levels
}

fn level(levels: &Value, key: &str) -> f64 {
    levels[key].as_f64().unwrap_or(0.0)
}

/// `kCeiling` of desktop/native/src/playout_limiter.h.
const PLAYOUT_CEILING: f64 = 0.966;

/// Polls the playout limiter's levels until `ready` accepts a 100 ms window
/// that started after this call.
async fn playout_when(engine: &Engine, what: &str, ready: impl Fn(&Value) -> bool) -> Value {
    let windows = |l: &Value| l["playout"]["windows"].as_u64().unwrap_or(0);
    let start = Instant::now();
    let mut levels = engine.audio_levels().unwrap();
    // Skip the window in progress.
    let fresh_after = windows(&levels) + 2;
    let accept = |l: &Value| windows(l) >= fresh_after && ready(&l["playout"]);
    while !accept(&levels) && start.elapsed() < Duration::from_secs(15) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        levels = engine.audio_levels().unwrap();
    }
    let playout = levels["playout"].clone();
    eprintln!("{what}: {playout}");
    assert!(
        windows(&levels) >= fresh_after,
        "{what}: playout stalled: {playout}"
    );
    assert!(ready(&playout), "{what}: {playout}");
    playout
}

/// Volume above 100 % (#223): the consumer's stream plays at 1 and the rest
/// is the master gain after the mix, where the limiter keeps the boosted
/// noise below full scale instead of clipping it.
async fn volume_above_one(engine: &Engine, consumer: &Consumer) {
    let peak = |p: &Value| level(p, "peak");
    consumer.set_volume(1.0).unwrap();
    let unity = playout_when(engine, "playout at volume 1", |p| {
        p["gain"] == 1.0 && peak(p) > 0.0
    })
    .await;
    assert_eq!(unity["reduction"], 1.0, "volume 1 is left alone: {unity}");

    consumer.set_volume(2.0).unwrap();
    let boosted = playout_when(engine, "playout at volume 2", |p| {
        p["gain"] == 2.0 && peak(p) > 0.0
    })
    .await;
    assert!(
        peak(&boosted) <= PLAYOUT_CEILING + 1e-3,
        "volume 2 stays below the ceiling: {boosted}"
    );
    // Twice as loud, or as loud as the limiter lets it be.
    assert!(
        peak(&boosted) >= (peak(&unity) * 1.4).min(PLAYOUT_CEILING * 0.8),
        "volume 2 is louder: {unity} then {boosted}"
    );

    // Up to 400 %, still below the ceiling; more is clamped.
    consumer.set_volume(9.0).unwrap();
    let highest = playout_when(engine, "playout at volume 4", |p| {
        p["gain"] == 4.0 && peak(p) > 0.0
    })
    .await;
    assert!(
        peak(&highest) <= PLAYOUT_CEILING + 1e-3,
        "volume 4 stays below the ceiling: {highest}"
    );

    consumer.set_volume(0.5).unwrap();
    playout_when(engine, "playout at volume 0.5", |p| p["gain"] == 1.0).await;
}

/// How long the session's noise still plays, where the session says when it
/// ends (GELABBER_TEST_NOISE_ENDS, seconds since the epoch).
fn noise_left() -> Option<Duration> {
    let ends = std::env::var("GELABBER_TEST_NOISE_ENDS")
        .ok()?
        .parse()
        .ok()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(Duration::from_secs(ends).saturating_sub(now))
}

/// The file the program `name` runs (pw-play is a link to pw-cat).
fn program_of(name: &str) -> std::path::PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").expect("PATH"))
        .find_map(|dir| std::fs::canonicalize(dir.join(name)).ok())
        .unwrap_or_else(|| panic!("{name} on PATH"))
}

/// Its file name, which is what the sound server knows the program by.
fn binary_of(name: &str) -> String {
    let program = program_of(name);
    program.file_name().unwrap().to_str().unwrap().to_owned()
}

/// pactl in the test session.
async fn pactl(args: &[&str]) -> String {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    blocking(move || {
        let output = std::process::Command::new("pactl")
            .env("LC_ALL", "C")
            .args(&args)
            .output()
            .expect("pactl");
        assert!(
            output.status.success(),
            "pactl {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    })
    .await
}

/// Indices of the playback streams ("sink inputs") of the applications
/// called `name`, once there are `count` of them.
async fn sink_inputs_of(name: &str, count: usize) -> Vec<String> {
    let wanted = format!("application.name = \"{name}\"");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        let (mut index, mut found) = (None, Vec::new());
        for line in pactl(&["list", "sink-inputs"]).await.lines() {
            if let Some(number) = line.strip_prefix("Sink Input #") {
                index = Some(number.trim().to_owned());
            } else if line.contains(&wanted) {
                found.push(index.clone().expect("sink input before its properties"));
            }
        }
        if found.len() >= count {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("no {count} sink input(s) of {name}");
}

/// Index of the playback stream of the application `name`, once it plays.
async fn sink_input_of(name: &str) -> String {
    sink_inputs_of(name, 1).await.remove(0)
}

/// Waits for the playback stream ("sink input") of a virtual device: one
/// that carries what the core tells such a stream by.
async fn playback_of_a_virtual_device() {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if pactl(&["list", "sink-inputs"])
            .await
            .lines()
            .any(|line| line.trim_start().starts_with("node.link-group = "))
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("no sink input with a node.link-group: the loopback has no playback stream");
}

/// For `sh -c`: paplay, or the copy of it `$1`, as the application `$0` with
/// the session's noise file, read as raw stereo.
const NOISE_PLAYER: &str = r#""${1:-paplay}" --playback --raw --rate=48000 --channels=2 \
    --format=s16le --device=gelabber-speakers --client-name="$0" "$XDG_RUNTIME_DIR/noise.wav""#;

/// A sound player that ends with the test.
struct Player(std::process::Child);

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts the noise player as the application `name`. Its shell is gone
/// before it plays, so it is no process of this test.
fn start_player(name: &str) -> DetachedPlayer {
    start_player_of(name, None)
}

/// The same from `program`, a copy of paplay under another file name: to
/// the sound server another binary.
fn start_player_of(name: &str, program: Option<&std::path::Path>) -> DetachedPlayer {
    let mut shell = std::process::Command::new("sh");
    shell.args([
        "-c",
        &format!("{NOISE_PLAYER} >/dev/null 2>&1 & echo $!"),
        name,
    ]);
    if let Some(program) = program {
        shell.arg(program);
    }
    let started = shell.output().expect("paplay");
    DetachedPlayer(String::from_utf8_lossy(&started.stdout).trim().to_owned())
}

/// The pid of a player from [`start_player`]. It ends with this, also where
/// a test fails: the next one would hear it. Until then it has to play.
struct DetachedPlayer(String);

impl Drop for DetachedPlayer {
    fn drop(&mut self) {
        let ended = std::process::Command::new("kill").arg(&self.0).status();
        if !std::thread::panicking() {
            assert!(ended.expect("kill").success(), "{} was running", self.0);
        }
    }
}

/// The application list in a fixed order.
fn by_id(apps: &Value) -> Vec<Value> {
    let mut apps = apps.as_array().expect("application list").clone();
    apps.sort_by_key(|app| app["id"].as_str().unwrap_or_default().to_owned());
    apps
}

/// Playback streams an application-sound source captures once it settled.
async fn captured_streams(source: &Source, expected: u64) -> u64 {
    let streams = || source.state().unwrap()["streams"].as_u64().unwrap_or(0);
    let start = Instant::now();
    while streams() < expected && start.elapsed() < Duration::from_secs(10) {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // A stream too many shows up with the others, in the first listing.
    tokio::time::sleep(Duration::from_secs(1)).await;
    streams()
}

/// The tests on the session's devices run one after the other, also under
/// `cargo test`.
static SESSION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn voice_modes_reach_a_consumer() {
    let _session = SESSION.lock().await;
    if std::env::var_os("GELABBER_TEST_AUDIO").is_none() {
        eprintln!("skipped: set GELABBER_TEST_AUDIO=1 inside fake-desktop-session.sh");
        return;
    }
    if std::env::var_os("GELABBER_MEDIA_LOG").is_some() {
        gelabber_media_core::set_log_level(gelabber_media_core::LogLevel::Info);
    }
    let mic_id = std::env::var("GELABBER_TEST_MIC").expect("GELABBER_TEST_MIC");
    let speakers_id = std::env::var("GELABBER_TEST_SPEAKERS").expect("GELABBER_TEST_SPEAKERS");
    // The session's noise is the microphone and one of the applications
    // from the first step to the last, and it plays once through. A run that
    // starts late in it would fail at whatever step the silence reaches.
    if let Some(left) = noise_left() {
        assert!(
            left >= Duration::from_secs(120),
            "the session's noise ends in {} s, before this test would: start a new session, \
             with the test built beforehand (cargo test --no-run)",
            left.as_secs()
        );
    }

    let server = Server::start().await;
    voice_modes(&server, &mic_id, &speakers_id).await;
    server.close().await;
}

/// A voice message's microphone: what the sink gets while capture runs, and
/// nothing once it is removed.
async fn capture_sink(engine: &Engine) {
    let (blocks, received) = mpsc::channel();
    engine
        .set_capture_sink(Some(Box::new(move |samples: &[f32]| {
            let _ = blocks.send(samples.to_vec());
        })))
        .unwrap();
    let received = blocking(move || {
        let loudest = (0..50)
            .map(|_| {
                let block = received.recv_timeout(Duration::from_secs(5)).unwrap();
                assert_eq!(block.len(), 480, "10 ms of mono at 48 kHz");
                block.iter().fold(0.0f32, |most, s| most.max(s.abs()))
            })
            .fold(0.0, f32::max);
        assert!(loudest > 0.001 && loudest <= 1.0, "loudest {loudest}");
        received
    })
    .await;
    engine.set_capture_sink(None).unwrap();
    // The sink and its sender are gone, so this ends after what came so far.
    received.iter().for_each(drop);
}

/// The microphone test's recording: each block before and after the
/// processing, beside a capture sink, and the gain only in the second.
async fn test_sink(engine: &Engine) {
    engine
        .configure_audio(&json!({"inputGain": 0.0}))
        .expect("the gain");
    let (blocks, received) = mpsc::channel();
    engine
        .set_test_sink(Some(Box::new(move |raw: &[f32], processed: &[f32]| {
            let loudest = |block: &[f32]| block.iter().fold(0.0f32, |most, s| most.max(s.abs()));
            assert_eq!((raw.len(), processed.len()), (480, 480));
            let _ = blocks.send((loudest(raw), loudest(processed)));
        })))
        .unwrap();
    let received = blocking(move || {
        let start = Instant::now();
        loop {
            let (raw, processed) = received.recv_timeout(Duration::from_secs(5)).unwrap();
            // The gain takes effect within the first blocks.
            if raw > 0.001 && processed == 0.0 {
                break received;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "raw {raw}, processed {processed}"
            );
        }
    })
    .await;
    engine.set_test_sink(None).unwrap();
    received.iter().for_each(drop);
    engine
        .configure_audio(&json!({"inputGain": 1.0}))
        .expect("the gain");
}

/// The call of the test above, dropped on return.
async fn voice_modes(server: &Server, mic_id: &str, speakers_id: &str) {
    let engine = Engine::new(Audio::Default).unwrap();

    let devices = engine.audio_devices().unwrap();
    eprintln!("audio devices: {devices}");
    let has = |list: &str, id: &str| {
        devices[list]
            .as_array()
            .is_some_and(|items| items.iter().any(|d| d["id"] == id))
    };
    assert!(has("inputs", mic_id), "microphone {mic_id} listed");
    assert!(has("outputs", speakers_id), "speakers {speakers_id} listed");
    assert!(has("inputs", ""), "system default input listed");
    engine
        .configure_audio(&json!({"input": mic_id, "output": speakers_id}))
        .unwrap();
    let selected = engine.audio_devices().unwrap();
    assert_eq!(selected["input"], mic_id);
    assert_eq!(selected["output"], speakers_id);
    assert!(
        engine
            .configure_audio(&json!({"input": "no-such-device"}))
            .is_err()
    );

    // The microphone test: capture without a call. It keeps running below,
    // so the producers join capture that is already on.
    engine
        .monitor_audio(Some(&json!({"processingMode": "browser"})))
        .unwrap();
    levels_when(&engine, "microphone test", |_| true).await;
    capture_sink(&engine).await;
    test_sink(&engine).await;

    let device = Device::new(&engine).unwrap();
    device
        .load(&serde_json::to_value(server.router.rtp_capabilities()).unwrap())
        .unwrap();
    let server_producers = Arc::new(Mutex::new(Vec::new()));
    let (server_send, send_params) = server.transport().await;
    let (send, send_events) = Transport::new(&device, Direction::Send, &send_params).unwrap();
    server.serve(
        send.clone(),
        server_send.clone(),
        send_events,
        server_producers.clone(),
    );
    let (server_recv, recv_params) = server.transport().await;
    let (recv, recv_events) = Transport::new(&device, Direction::Recv, &recv_params).unwrap();
    server.serve(
        recv.clone(),
        server_recv.clone(),
        recv_events,
        Arc::new(Mutex::new(Vec::new())),
    );

    // "browser" without noise suppression or AGC: the noise passes as is.
    let plain = Source::microphone(
        &engine,
        &json!({"processingMode": "browser", "noiseSuppression": false,
                "autoGainControl": false, "echoCancellation": false}),
    )
    .unwrap();
    let browser_producer =
        produce(&send, &plain, json!({"codecOptions": {"opusDtx": false}})).await;
    let server_producer = server_producers.lock().unwrap().last().cloned().unwrap();
    assert_eq!(server_producer.kind(), MediaKind::Audio);
    wait_for("Opus at the server", Duration::from_secs(20), || {
        let producer = server_producer.clone();
        async move {
            let stats = producer.get_stats().await.unwrap_or_default();
            stats.iter().any(|s| s.byte_count > 0)
        }
    })
    .await;

    let (_server_consumer, consumer) =
        consume(&device, &server_recv, &recv, &server_producer).await;
    let playing = &consumer;
    wait_for("remote audio played out", Duration::from_secs(20), || {
        let consumer = playing;
        async move {
            let stats = consumer.stats().unwrap();
            stats["samplesPlayed"].as_u64().unwrap_or(0) > 48_000
                && stats["audioLevel"].as_u64().unwrap_or(0) > 0
        }
    })
    .await;
    let played = consumer.stats().unwrap();
    eprintln!(
        "consumer: audioLevel {} samplesPlayed {}",
        played["audioLevel"], played["samplesPlayed"]
    );
    volume_above_one(&engine, &consumer).await;

    let browser = levels_when(&engine, "browser mode", |l| level(l, "input") >= 10.0).await;
    assert_eq!(browser["denoised"], false);
    assert!(level(&browser, "processed") >= level(&browser, "input") * 0.7);

    engine.configure_audio(&json!({"inputGain": 2.0})).unwrap();
    levels_when(&engine, "browser mode, gain 2", |l| {
        level(l, "input") >= 10.0 && level(l, "processed") >= level(l, "input") * 1.6
    })
    .await;
    engine.configure_audio(&json!({"inputGain": 1.0})).unwrap();

    // Each new mode is produced before the old producer closes, so capture
    // keeps running (as when the client swaps tracks). The test microphone
    // (a remapped null-sink monitor) records only zeros after a quick
    // capture restart.

    // "enhanced": RNNoise takes the noise out (AGC off, so the levels
    // compare RNNoise alone).
    let enhanced = Source::microphone(
        &engine,
        &json!({"processingMode": "enhanced", "autoGainControl": false,
                "echoCancellation": false}),
    )
    .unwrap();
    let enhanced_producer =
        produce(&send, &enhanced, json!({"codecOptions": {"opusDtx": true}})).await;
    let denoised = levels_when(&engine, "enhanced mode", |l| {
        l["denoised"] == true && level(l, "input") >= 10.0
    })
    .await;
    assert!(
        level(&denoised, "processed") * 3.0 <= level(&denoised, "input"),
        "RNNoise suppresses white noise: {denoised}"
    );
    drop(browser_producer);

    // "enhanced" as configured by default, with AGC ahead of RNNoise: the
    // raised noise floor is still taken out.
    let leveled = Source::microphone(
        &engine,
        &json!({"processingMode": "enhanced", "echoCancellation": false}),
    )
    .unwrap();
    let leveled_producer =
        produce(&send, &leveled, json!({"codecOptions": {"opusDtx": true}})).await;
    drop(enhanced_producer);
    let agc = levels_when(&engine, "enhanced mode with AGC", |l| {
        l["denoised"] == true && level(l, "input") >= 10.0
    })
    .await;
    assert!(
        level(&agc, "processed") * 3.0 <= level(&agc, "input"),
        "RNNoise suppresses white noise behind AGC: {agc}"
    );

    // "strong" (GEL-28): DeepFilterNet3 replaces RNNoise's output once it
    // is built, RNNoise keeps running beside it, and the noise is taken out.
    let strong = Source::microphone(
        &engine,
        &json!({"processingMode": "strong", "autoGainControl": false,
                "echoCancellation": false}),
    )
    .unwrap();
    let strong_producer = produce(&send, &strong, json!({"codecOptions": {"opusDtx": true}})).await;
    drop(leveled_producer);
    let filtered = levels_when(&engine, "strong mode", |l| {
        l["filter"] == "strong" && l["denoised"] == true && level(l, "input") >= 10.0
    })
    .await;
    assert_eq!(filtered["strongFilter"]["state"], "active", "{filtered}");
    assert!(
        level(&filtered, "processed") * 3.0 <= level(&filtered, "input"),
        "DeepFilterNet3 suppresses white noise: {filtered}"
    );
    let busy = levels_when(&engine, "strong mode, a second measured", |l| {
        l["strongFilter"]["msPerBlock"].as_f64().unwrap_or(0.0) > 0.0
    })
    .await;
    eprintln!(
        "DeepFilterNet3: {} ms per 10 ms block",
        busy["strongFilter"]["msPerBlock"]
    );

    // "original": stereo Opus, no processing.
    let original = Source::microphone(
        &engine,
        &json!({"processingMode": "original", "echoCancellation": false}),
    )
    .unwrap();
    let original_producer = produce(
        &send,
        &original,
        json!({"codecOptions": {"opusStereo": true, "opusDtx": false}}),
    )
    .await;
    drop(strong_producer);
    eprintln!(
        "original rtpParameters: {}",
        original_producer.rtp_parameters().unwrap()["codecs"]
    );
    levels_when(&engine, "original mode", |l| {
        l["denoised"] == false
            && level(l, "input") >= 10.0
            && level(l, "processed") >= level(l, "input") * 0.7
    })
    .await;

    // Source audio. The noise player (pw-play, another process) is an
    // application. This process is not, although it is playing the consumer
    // out through the device module all along, and neither is a player it
    // started, which stands for the app's webview helpers.
    let samples_played = || {
        consumer.stats().unwrap()["samplesPlayed"]
            .as_u64()
            .unwrap_or(0)
    };
    let played_before = samples_played();
    let helper = Player(
        std::process::Command::new("sh")
            .args([
                "-c",
                &format!("exec {NOISE_PLAYER}"),
                "gelabber-test-helper",
            ])
            .spawn()
            .expect("paplay"),
    );
    sink_input_of("gelabber-test-helper").await;
    let apps = engine.audio_apps().unwrap();
    eprintln!("audio apps: {apps}");
    let listed = apps.as_array().expect("application list");
    assert_eq!(listed.len(), 1, "the noise player and nothing else: {apps}");
    let player = &listed[0];
    assert_eq!(player["name"], "pw-play", "{apps}");
    assert_eq!(player["streams"], 1, "{apps}");
    // The id is the binary, whatever the application calls itself.
    let player_id = player["id"].as_str().expect("application id").to_owned();
    assert_eq!(player_id, binary_of("pw-play"), "{apps}");

    // "" is every application: the noise player's stream alone.
    let everything = Source::app_audio(&engine, &json!({"app": ""})).unwrap();
    assert_eq!(
        captured_streams(&everything, 1).await,
        1,
        "the noise player and not this process: {}",
        everything.state().unwrap()
    );
    assert!(
        samples_played() > played_before,
        "this process played sound in the meantime"
    );
    drop(everything);
    drop(helper);

    // The call played out through a virtual device: a sink whose sound a
    // loopback plays on to the speakers, the way an echo canceller, an
    // equaliser or a combined sink is built. The loopback's playback stream
    // carries the call and is the sound server's, not this process's. It is
    // no application: neither listed nor captured.
    let virtual_sink = pactl(&[
        "load-module",
        "module-null-sink",
        "sink_name=gelabber-virtual",
        "sink_properties=device.description=Gelabber-Virtual",
    ])
    .await;
    let loopback = pactl(&[
        "load-module",
        "module-loopback",
        "source=gelabber-virtual.monitor",
        "sink=gelabber-speakers",
    ])
    .await;
    playback_of_a_virtual_device().await;
    engine
        .configure_audio(&json!({"output": "Gelabber-Virtual"}))
        .unwrap();
    let played_before = samples_played();
    let everything = Source::app_audio(&engine, &json!({"app": ""})).unwrap();
    assert_eq!(
        captured_streams(&everything, 1).await,
        1,
        "the noise player and not the virtual device's output: {}",
        everything.state().unwrap()
    );
    assert!(
        samples_played() > played_before,
        "this process played sound through the virtual device in the meantime"
    );
    let apps = engine.audio_apps().unwrap();
    assert_eq!(
        by_id(&apps),
        std::slice::from_ref(player),
        "the noise player and no virtual device"
    );
    drop(everything);
    engine
        .configure_audio(&json!({"output": speakers_id}))
        .unwrap();
    for module in [loopback, virtual_sink] {
        pactl(&["unload-module", module.trim()]).await;
    }

    // The same player on its own (its shell is gone before it plays) is an
    // application. It is chosen by its name here: the id up to 0.5.2, which
    // a client may have stored. Its sound goes on a track of its own next
    // to the microphone.
    let player = start_player("gelabber-test-player");
    let player_stream = sink_input_of("gelabber-test-player").await;
    let app_audio = Source::app_audio(&engine, &json!({"app": "gelabber-test-player"})).unwrap();
    assert_eq!(captured_streams(&app_audio, 1).await, 1);
    let app_producer = produce(
        &send,
        &app_audio,
        json!({"codecOptions": {"opusStereo": true, "opusDtx": false}}),
    )
    .await;
    let server_app = server_producers.lock().unwrap().last().cloned().unwrap();
    assert_ne!(server_app.id(), server_producer.id());
    let (_server_app_consumer, app_consumer) =
        consume(&device, &server_recv, &recv, &server_app).await;
    let hearing = &app_consumer;
    wait_for(
        "application sound played out",
        Duration::from_secs(20),
        || {
            let consumer = hearing;
            async move {
                let stats = consumer.stats().unwrap();
                stats["samplesPlayed"].as_u64().unwrap_or(0) > 48_000
                    && stats["audioLevel"].as_u64().unwrap_or(0) > 0
            }
        },
    )
    .await;
    eprintln!(
        "application sound: {} / consumer {}",
        app_audio.state().unwrap(),
        app_consumer.stats().unwrap()["audioLevel"]
    );

    // The player changes to an output with another channel layout. Its ports
    // are replaced and the links to the capture stream go with them; the
    // session manager does not put them back.
    pactl(&[
        "load-module",
        "module-null-sink",
        "sink_name=gelabber-surround",
        "channels=6",
        "channel_map=front-left,front-right,front-center,lfe,rear-left,rear-right",
    ])
    .await;
    pactl(&["move-sink-input", &player_stream, "gelabber-surround"]).await;
    // Longer than a level from before the change lasts.
    tokio::time::sleep(Duration::from_secs(2)).await;
    wait_for(
        "application sound after the player changed outputs",
        Duration::from_secs(10),
        || {
            let consumer = hearing;
            async move {
                consumer.stats().unwrap()["audioLevel"]
                    .as_u64()
                    .unwrap_or(0)
                    > 0
            }
        },
    )
    .await;
    eprintln!(
        "after the player changed outputs: {} / consumer {}",
        app_audio.state().unwrap(),
        app_consumer.stats().unwrap()["audioLevel"]
    );
    assert_eq!(app_audio.state().unwrap()["streams"], 1);
    drop(app_consumer);
    drop(app_producer);
    drop(app_audio);
    drop(player);

    // Two applications that run one binary, as on a shared Electron or Wine.
    // The binary's entry is both; each is listed by the name it gave itself
    // as well.
    let pair = ["gelabber-test-one", "gelabber-test-two"];
    let [one, two] = pair.map(start_player);
    for name in pair {
        sink_input_of(name).await;
    }
    let shared = binary_of("paplay");
    let apps = engine.audio_apps().unwrap();
    eprintln!("audio apps, two on one binary: {apps}");
    assert_eq!(
        by_id(&apps),
        by_id(&json!([
            {"id": pair[0], "name": pair[0], "streams": 1},
            {"id": pair[1], "name": pair[1], "streams": 1},
            {"id": shared, "name": shared, "streams": 2},
            {"id": player_id, "name": "pw-play", "streams": 1},
        ]))
    );

    // An application chosen by its id. Up to 0.5.2 this process was listed as
    // well, under the name libwebrtc gives its playout. One of the two by
    // its name, both by their binary.
    for (app, expected) in [
        (player_id.as_str(), 1),
        ("WEBRTC VoiceEngine", 0),
        (pair[1], 1),
        (shared.as_str(), 2),
    ] {
        let chosen = Source::app_audio(&engine, &json!({"app": app})).unwrap();
        assert_eq!(
            captured_streams(&chosen, expected).await,
            expected,
            "streams captured for {app:?}"
        );
    }

    // One of the two alone is the binary's entry, under its name.
    drop(two);
    let alone = by_id(&json!([
        {"id": shared, "name": pair[0], "streams": 1},
        {"id": player_id, "name": "pw-play", "streams": 1},
    ]));
    let (listing, alone) = (&engine, &alone);
    wait_for(
        "one application left on the binary",
        Duration::from_secs(10),
        || async move { by_id(&listing.audio_apps().unwrap()) == *alone },
    )
    .await;
    drop(one);

    // Two programs on different binaries that call themselves the same, as
    // programs with an Electron of their own all play as "Chromium". Each
    // binary's entry says which it is, and the name is an entry too: it
    // chooses both, as it did when it was the id (up to 0.5.2).
    let same = "gelabber-test-same";
    let twin = "gelabber-test-twin";
    let twin_program =
        std::path::Path::new(&std::env::var_os("XDG_RUNTIME_DIR").expect("XDG_RUNTIME_DIR"))
            .join(twin);
    std::fs::copy(program_of("paplay"), &twin_program).expect("a copy of paplay");
    let same_players = [
        start_player(same),
        start_player_of(same, Some(&twin_program)),
    ];
    sink_inputs_of(same, 2).await;
    let told_apart = by_id(&json!([
        {"id": same, "name": same, "streams": 2},
        {"id": twin, "name": format!("{same} ({twin})"), "streams": 1},
        {"id": shared, "name": format!("{same} ({shared})"), "streams": 1},
        {"id": player_id, "name": "pw-play", "streams": 1},
    ]));
    let (listing, told_apart) = (&engine, &told_apart);
    wait_for(
        "two binaries under one name, told apart",
        Duration::from_secs(10),
        || async move {
            let apps = listing.audio_apps().unwrap();
            eprintln!("audio apps, one name on two binaries: {apps}");
            by_id(&apps) == *told_apart
        },
    )
    .await;
    for (app, expected) in [(same, 2), (twin, 1), (shared.as_str(), 1)] {
        let chosen = Source::app_audio(&engine, &json!({"app": app})).unwrap();
        assert_eq!(
            captured_streams(&chosen, expected).await,
            expected,
            "streams captured for {app:?}"
        );
    }
    // With a second program on the first binary, that binary's entry goes by
    // its id, and the name's entry is the one a binary already has for each
    // of its names. The other binary still says which it is.
    let other = "gelabber-test-other";
    let other_player = start_player(other);
    sink_input_of(other).await;
    let told_apart = by_id(&json!([
        {"id": other, "name": other, "streams": 1},
        {"id": same, "name": same, "streams": 2},
        {"id": twin, "name": format!("{same} ({twin})"), "streams": 1},
        {"id": shared, "name": shared, "streams": 2},
        {"id": player_id, "name": "pw-play", "streams": 1},
    ]));
    let (listing, told_apart) = (&engine, &told_apart);
    wait_for(
        "a name of one binary's programs that another binary carries too",
        Duration::from_secs(10),
        || async move {
            let apps = listing.audio_apps().unwrap();
            eprintln!("audio apps, a shared binary's name on another binary: {apps}");
            by_id(&apps) == *told_apart
        },
    )
    .await;
    drop((same_players, other_player));

    // Ending the test leaves the call's capture running.
    engine.monitor_audio(None).unwrap();
    levels_when(&engine, "after the microphone test", |l| {
        level(l, "input") >= 10.0
    })
    .await;

    // Another microphone while the call sends (#296): capture restarts on it
    // and the selection follows. Last, because the test microphone records
    // only zeros after the restart, so only capture processing is checked.
    for input in ["", mic_id] {
        engine.configure_audio(&json!({"input": input})).unwrap();
        assert_eq!(engine.audio_devices().unwrap()["input"], input);
        levels_when(
            &engine,
            &format!("capture after switching to {input:?}"),
            |_| true,
        )
        .await;
    }
    drop(original_producer);
}

/// GEL-494: a sound of the app's own in a call leaves through the call's
/// output, and the echo canceller knows it. The microphone here hears the
/// speakers and nothing else, so what it records before the processing is
/// the output, and what is left after the echo cancellation is what the
/// others would hear of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sound_in_the_calls_output_is_no_echo() {
    let _session = SESSION.lock().await;
    if std::env::var_os("GELABBER_TEST_AUDIO").is_none() {
        eprintln!("skipped: set GELABBER_TEST_AUDIO=1 inside fake-desktop-session.sh");
        return;
    }
    let speakers_id = std::env::var("GELABBER_TEST_SPEAKERS").expect("GELABBER_TEST_SPEAKERS");
    let echo = pactl(&[
        "load-module",
        "module-remap-source",
        "master=gelabber-speakers.monitor",
        "source_name=gelabber-echo",
        "source_properties=device.description=Gelabber-Echo",
    ])
    .await;
    let server = Server::start().await;
    sound_in_a_call(&server, &speakers_id).await;
    server.close().await;
    pactl(&["unload-module", echo.trim()]).await;
}

/// White noise (uniform, `peak` at most) at 24 kHz.
fn noise(peak: f32, seconds: f32) -> Vec<f32> {
    let mut state = 1u64;
    (0..(24_000.0 * seconds) as usize)
        .map(|_| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((state >> 40) as f32 / (1u32 << 23) as f32 - 1.0) * peak
        })
        .collect()
}

/// The microphone's RMS before and after the processing, over a second from
/// when it first hears something and the canceller had a second to adapt.
async fn heard_and_sent(engine: &Engine) -> (f64, f64) {
    let (blocks, received) = mpsc::channel();
    engine
        .set_test_sink(Some(Box::new(move |raw: &[f32], processed: &[f32]| {
            let energy = |block: &[f32]| block.iter().map(|s| f64::from(s * s)).sum::<f64>();
            let _ = blocks.send((energy(raw), energy(processed)));
        })))
        .unwrap();
    let measured = blocking(move || {
        let next = || received.recv_timeout(Duration::from_secs(10)).unwrap();
        let start = Instant::now();
        while next().0 < 0.1 {
            assert!(start.elapsed() < Duration::from_secs(10), "nothing heard");
        }
        (0..100).for_each(|_| {
            next();
        });
        let (raw, processed) = (0..100)
            .map(|_| next())
            .fold((0.0, 0.0), |sum, block| (sum.0 + block.0, sum.1 + block.1));
        let rms = |energy: f64| (energy / 48_000.0).sqrt();
        (rms(raw), rms(processed))
    })
    .await;
    engine.set_test_sink(None).unwrap();
    measured
}

/// The call of the test above, dropped on return.
async fn sound_in_a_call(server: &Server, speakers_id: &str) {
    let engine = Engine::new(Audio::Default).unwrap();
    engine
        .configure_audio(&json!({"input": "Gelabber-Echo", "output": speakers_id}))
        .unwrap();
    let play = |samples: &[f32]| OutputSound::play(&engine, samples, 24_000);
    assert!(play(&noise(0.2, 1.0)).is_err(), "no output runs yet");

    let device = Device::new(&engine).unwrap();
    device
        .load(&serde_json::to_value(server.router.rtp_capabilities()).unwrap())
        .unwrap();
    let producers = Arc::new(Mutex::new(Vec::new()));
    let (server_send, send_params) = server.transport().await;
    let (send, events) = Transport::new(&device, Direction::Send, &send_params).unwrap();
    server.serve(send.clone(), server_send.clone(), events, producers.clone());
    let (server_recv, recv_params) = server.transport().await;
    let (recv, events) = Transport::new(&device, Direction::Recv, &recv_params).unwrap();
    server.serve(recv.clone(), server_recv.clone(), events, Arc::default());
    let microphone = Source::microphone(
        &engine,
        &json!({"processingMode": "original", "echoCancellation": true}),
    )
    .unwrap();
    let _producer = produce(
        &send,
        &microphone,
        json!({"codecOptions": {"opusDtx": false}}),
    )
    .await;
    let server_producer = producers.lock().unwrap().last().cloned().unwrap();
    let (_server_consumer, consumer) =
        consume(&device, &server_recv, &recv, &server_producer).await;
    // Only the sound, not what the microphone makes of it.
    consumer.set_volume(0.0).unwrap();
    playout_when(&engine, "the output runs", |p| level(p, "peak") == 0.0).await;

    let sound = play(&noise(0.2, 4.0)).expect("the output runs");
    let (heard, sent) = heard_and_sent(&engine).await;
    eprintln!("sound in the call's output: heard {heard:.4}, sent {sent:.4}");
    assert!(heard > 0.05, "the sound is in the output: {heard}");
    assert!(sent * 10.0 < heard, "and no echo: {heard}, {sent}");
    drop(sound);

    // The same microphone with a sound the call does not know.
    let outside = Player(
        std::process::Command::new("sh")
            .args(["-c", &format!("exec {NOISE_PLAYER}"), "gelabber-outside"])
            .spawn()
            .expect("paplay"),
    );
    let (heard, sent) = heard_and_sent(&engine).await;
    eprintln!("sound of another player: heard {heard:.4}, sent {sent:.4}");
    assert!(sent * 2.0 > heard, "that is an echo: {heard}, {sent}");
    drop(outside);

    // A volume above 1 is a gain on the whole mix, but not on the sound.
    // What the microphone heard of the other player has to be through first.
    microphone.set_enabled(false).unwrap();
    consumer.set_volume(4.0).unwrap();
    playout_when(&engine, "silence at a volume of 4", |p| {
        p["gain"] == 4.0 && level(p, "peak") < 0.01
    })
    .await;
    let sound = play(&noise(0.2, 4.0)).expect("the output runs");
    let loud = playout_when(&engine, "a sound beside a volume of 4", |p| {
        p["gain"] == 4.0 && level(p, "peak") > 0.1
    })
    .await;
    assert!(level(&loud, "peak") < 0.4, "at its own level: {loud}");
    drop(sound);

    // Nobody is left to hear: the output ends after the sound, not before.
    let samples = noise(0.2, 1.0);
    let sound = play(&samples).expect("the output runs");
    blocking(move || drop(consumer)).await;
    assert!(sound.position() < samples.len() as u64, "still playing");
    let playing = &sound;
    wait_for("the sound's end", Duration::from_secs(10), || async move {
        playing.position() > 24_000
    })
    .await;
    drop(sound);
    assert!(play(&samples).is_err(), "the output has stopped");
}

/// GEL-194: a test call whose voices have places. A second client talks, so
/// that the listener's microphone, which hears the speakers and nothing else,
/// has only their echo to send.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn voices_play_from_their_side_and_are_no_echo() {
    let _session = SESSION.lock().await;
    if std::env::var_os("GELABBER_TEST_AUDIO").is_none() {
        eprintln!("skipped: set GELABBER_TEST_AUDIO=1 inside fake-desktop-session.sh");
        return;
    }
    let mic_id = std::env::var("GELABBER_TEST_MIC").expect("GELABBER_TEST_MIC");
    let speakers_id = std::env::var("GELABBER_TEST_SPEAKERS").expect("GELABBER_TEST_SPEAKERS");
    let echo = pactl(&[
        "load-module",
        "module-remap-source",
        "master=gelabber-speakers.monitor",
        "source_name=gelabber-echo",
        "source_properties=device.description=Gelabber-Echo",
    ])
    .await;
    let server = Server::start().await;
    voices_with_places(&server, &mic_id, &speakers_id).await;
    server.close().await;
    pactl(&["unload-module", echo.trim()]).await;
}

/// The RMS of both sides of what the speakers play, over half a second.
async fn sides() -> (f64, f64) {
    let pcm = blocking(|| {
        use std::io::Read;
        let mut recorder = Player(
            std::process::Command::new("parec")
                .args(["--raw", "--format=s16le", "--rate=48000", "--channels=2"])
                .arg("--device=gelabber-speakers.monitor")
                .stdout(std::process::Stdio::piped())
                .spawn()
                .expect("parec"),
        );
        // The first half second may still be from before this call.
        let mut pcm = vec![0; 2 * 48_000 * 2];
        let mut out = recorder.0.stdout.take().unwrap();
        out.read_exact(&mut pcm).unwrap();
        pcm.split_off(48_000 * 2)
    })
    .await;
    let frames = pcm.as_chunks::<4>().0;
    let rms = |side: usize| {
        let level = |frame: &[u8; 4]| {
            f64::from(i16::from_le_bytes([frame[2 * side], frame[2 * side + 1]])) / 32768.0
        };
        let energy: f64 = frames.iter().map(|frame| level(frame).powi(2)).sum();
        (energy / frames.len() as f64).sqrt()
    };
    (rms(0), rms(1))
}

/// Measures [`sides`] until something plays with the right side `balance`
/// times as loud as the left one.
async fn balance_when(what: &str, balance: f64) -> (f64, f64) {
    let start = Instant::now();
    loop {
        let (left, right) = sides().await;
        eprintln!("{what}: left {left:.4}, right {right:.4}");
        if left > 0.01 && (right / left / balance - 1.0).abs() < 0.05 {
            return (left, right);
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "{what}: left {left}, right {right} instead of a balance of {balance}"
        );
    }
}

/// The call of the test above, dropped on return.
async fn voices_with_places(server: &Server, mic_id: &str, speakers_id: &str) {
    let talker = Engine::new(Audio::Default).unwrap();
    talker
        .configure_audio(&json!({"input": mic_id, "output": speakers_id}))
        .unwrap();
    let device = Device::new(&talker).unwrap();
    device
        .load(&serde_json::to_value(server.router.rtp_capabilities()).unwrap())
        .unwrap();
    let producers = Arc::new(Mutex::new(Vec::new()));
    let (server_send, params) = server.transport().await;
    let (send, events) = Transport::new(&device, Direction::Send, &params).unwrap();
    server.serve(send.clone(), server_send.clone(), events, producers.clone());
    let talking = Source::microphone(
        &talker,
        &json!({"processingMode": "original", "echoCancellation": false}),
    )
    .unwrap();
    let _producer = produce(&send, &talking, json!({"codecOptions": {"opusDtx": false}})).await;
    let server_producer = producers.lock().unwrap().last().cloned().unwrap();

    let engine = Engine::new(Audio::Default).unwrap();
    engine
        .configure_audio(&json!({"input": "Gelabber-Echo", "output": speakers_id}))
        .unwrap();
    let device = Device::new(&engine).unwrap();
    device
        .load(&serde_json::to_value(server.router.rtp_capabilities()).unwrap())
        .unwrap();
    let (server_recv, params) = server.transport().await;
    let (recv, events) = Transport::new(&device, Direction::Recv, &params).unwrap();
    server.serve(recv.clone(), server_recv.clone(), events, Arc::default());
    let (_server_one, one) = consume(&device, &server_recv, &recv, &server_producer).await;
    let (_server_two, two) = consume(&device, &server_recv, &recv, &server_producer).await;

    // Without places, both sides are the same.
    two.set_volume(0.0).unwrap();
    let (centre, _) = balance_when("a voice in the centre", 1.0).await;

    // A fade turns down one stream alone (GEL-215), also one above 100 %,
    // whose gain all of them share.
    one.set_fade(0.25).unwrap();
    let (faded, _) = balance_when("a voice turned down", 1.0).await;
    assert!(
        (faded / centre / 0.25 - 1.0).abs() < 0.1,
        "a quarter of it: {centre}, {faded}"
    );
    one.set_fade(1.0).unwrap();
    two.set_volume(2.0).unwrap();
    two.set_fade(0.0).unwrap();
    let (beside, _) = balance_when("a voice beside one turned off", 1.0).await;
    assert!(
        (beside / centre - 1.0).abs() < 0.1,
        "which leaves the other one alone: {centre}, {beside}"
    );
    two.set_volume(0.0).unwrap();
    two.set_fade(1.0).unwrap();

    engine.configure_audio(&json!({"spatial": true})).unwrap();
    one.set_pan(-0.6).unwrap();
    two.set_pan(0.6).unwrap();
    let (left, _) = balance_when("a voice on the left", 0.325).await;
    assert!(
        (left / centre - 1.0).abs() < 0.1,
        "its side keeps the voice's level: {centre}, {left}"
    );
    one.set_volume(0.0).unwrap();
    two.set_volume(1.0).unwrap();
    balance_when("another one on the right", 1.0 / 0.325).await;
    two.set_pan(0.3).unwrap();
    balance_when("which moves towards the centre", 1.0 / 0.6128).await;

    // The app's own sounds have no place.
    two.set_volume(0.0).unwrap();
    let sound = OutputSound::play(&engine, &noise(0.2, 8.0), 24_000).expect("the output runs");
    balance_when("a sound of the app's own", 1.0).await;
    drop(sound);

    // The microphone hears both voices from their sides, and sends neither.
    one.set_volume(1.0).unwrap();
    two.set_volume(0.5).unwrap();
    let microphone = Source::microphone(
        &engine,
        &json!({"processingMode": "original", "echoCancellation": true}),
    )
    .unwrap();
    let (server_send, params) = server.transport().await;
    let (send, events) = Transport::new(&device, Direction::Send, &params).unwrap();
    server.serve(send.clone(), server_send.clone(), events, Arc::default());
    let _sending = produce(
        &send,
        &microphone,
        json!({"codecOptions": {"opusDtx": false}}),
    )
    .await;
    let (heard, sent) = heard_and_sent(&engine).await;
    eprintln!("voices from their sides: heard {heard:.4}, sent {sent:.4}");
    assert!(heard > 0.02, "the microphone hears them: {heard}");
    assert!(sent * 10.0 < heard, "and sends no echo: {heard}, {sent}");

    // Switched off again, everyone is back in the centre.
    engine.configure_audio(&json!({"spatial": false})).unwrap();
    one.set_pan(0.0).unwrap();
    two.set_pan(0.0).unwrap();
    balance_when("back in the centre", 1.0).await;
}

/// The stream of the application called `name`, once `ready` accepts it.
async fn program_when(
    programs: &ProgramVolumes,
    name: &str,
    ready: impl Fn(&ProgramStream) -> bool,
) -> ProgramStream {
    let start = Instant::now();
    loop {
        let listed = programs.list().expect("PipeWire answers");
        let found = listed
            .iter()
            .find(|s| s.apps.iter().any(|app| app == name) && ready(s));
        if let Some(stream) = found {
            return stream.clone();
        }
        assert!(start.elapsed() < Duration::from_secs(10), "{listed:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Sets a program's volumes until `there` accepts what the session says: as
/// the call does, again after a second in which they did not arrive. That
/// happened once in CI, cause unknown: what the session says then goes to
/// the log.
async fn set_volumes(
    programs: &ProgramVolumes,
    id: &str,
    volumes: &[f32],
    there: impl Fn(&[f32]) -> bool,
) {
    for _ in 0..10 {
        assert!(programs.set(id, volumes), "{id} plays");
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            if programs.volumes(id).is_some_and(|now| there(&now)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        eprintln!(
            "{volumes:?} for {id} did not arrive, it has {:?}:\n{}",
            programs.volumes(id),
            pactl(&["list", "sink-inputs"]).await
        );
    }
    panic!("{volumes:?} for {id} never arrived");
}

/// GEL-263: another program's volume goes where it is set, exactly, and the
/// session keeps it for the program's next stream, which is what
/// "Andere Programme leiser stellen" undoes after a program was closed. What
/// this process started is not among the programs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_programs_volume_is_set_and_kept_for_its_next_stream() {
    let _session = SESSION.lock().await;
    if std::env::var_os("GELABBER_TEST_AUDIO").is_none() {
        eprintln!("skipped: set GELABBER_TEST_AUDIO=1 inside fake-desktop-session.sh");
        return;
    }
    let own = Player(
        std::process::Command::new("sh")
            .args(["-c", &format!("exec {NOISE_PLAYER}"), "gelabber-own"])
            .spawn()
            .expect("paplay"),
    );
    sink_input_of("gelabber-own").await;
    let player = start_player("gelabber-game");
    let programs = ProgramVolumes::open().expect("PipeWire");
    let game = program_when(&programs, "gelabber-game", |_| true).await;
    assert_eq!(game.apps[0], binary_of("paplay"), "{game:?}");
    // WirePlumber's own name for what it keeps, not the binary's.
    assert_eq!(game.kept_as, "application.name:gelabber-game", "{game:?}");
    let listed = programs.list().unwrap();
    assert!(
        !listed
            .iter()
            .any(|s| s.apps.contains(&"gelabber-own".into())),
        "{listed:?}"
    );
    drop(own);

    let lowered: Vec<f32> = game.volumes.iter().map(|v| v * 0.25).collect();
    let near = |volumes: &[f32]| {
        volumes.len() == lowered.len()
            && volumes
                .iter()
                .zip(&lowered)
                .all(|(a, b)| (a - b).abs() <= b * 5e-4)
    };
    set_volumes(&programs, &game.id, &lowered, near).await;
    drop(player);
    let start = Instant::now();
    while programs.volumes(&game.id).is_some() {
        assert!(start.elapsed() < Duration::from_secs(10), "still playing");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!programs.set(&game.id, &game.volumes), "it is gone");

    let player = start_player("gelabber-game");
    let again = program_when(&programs, "gelabber-game", |s| near(&s.volumes)).await;
    assert_ne!(again.id, game.id);
    assert_eq!(again.kept_as, game.kept_as);
    set_volumes(&programs, &again.id, &game.volumes, |now| {
        now == game.volumes
    })
    .await;
    drop(player);
}

/// GEL-263: a game on the speakers reaches the others while the echo
/// canceller knows the call's playout only, and hardly with "Echo-
/// Unterdrückung für den ganzen Systemton". The call's own voices leave as
/// little either way, also with a sound card whose clock is off. Generated
/// signals through the engine's echo canceller; no sound card.
#[test]
fn another_programs_echo_goes_only_with_the_system_sound_as_reference() {
    let reduction = |options: Value| {
        let levels = gelabber_media_core::measure_echo(&options).unwrap();
        let reduction = level(&levels, "heardDb") - level(&levels, "sentDb");
        eprintln!("echo reduced by {reduction:.1} dB: {options} {levels}");
        reduction
    };
    let game = |system_echo: bool| {
        reduction(json!({"systemEcho": system_echo, "voices": false, "driftPpm": 100}))
    };
    let (playout, system) = (game(false), game(true));
    assert!(playout < 3.0, "the playout says nothing about a game");
    assert!(system > 12.0, "the system's sound does");
    let voices = |system_echo: bool| {
        reduction(json!({"systemEcho": system_echo, "program": false, "driftPpm": 100}))
    };
    let (playout, system) = (voices(false), voices(true));
    assert!(playout > 30.0 && system > playout - 5.0);
}

/// The echo canceller's reference (GEL-263) on a made-up output device:
/// desktop/native/tests/system_echo_test.cc holds which sound it is as the
/// switch, echo cancellation, the microphone and the output change, and that
/// it goes on through pauses, late packets and a clock that is off, on every
/// platform.
#[test]
fn the_echo_reference_follows_the_output_and_falls_back_to_the_playout() {
    run_host_test("system_echo_test", "the echo canceller's reference");
}

/// Source audio against sound cards whose clocks are off the system clock,
/// which a real card's always is and the session's null sinks never are.
/// desktop/native/tests/app_audio_mix_test.cc runs the mix's buffering and
/// pacing against simulated cards.
#[test]
fn the_source_audio_mix_follows_a_sound_card_whose_clock_is_off() {
    if !cfg!(target_os = "linux") {
        eprintln!("skipped: the mix belongs to the PipeWire capture");
        return;
    }
    run_host_test("app_audio_mix_test", "the mix against simulated cards");
}

/// The camera's background slot (GEL-184): desktop/native/tests/
/// background_filter_test.cc pushes pictures through it with a fake effect.
/// Without an effect they pass unchanged, with one only finished pictures
/// come out, and none any more once the effect failed or was too slow.
#[test]
fn the_background_slot_never_delivers_an_unfinished_picture() {
    run_host_test("background_filter_test", "the camera's background slot");
}

/// Application sound read from PipeWire's buffers (GEL-47): desktop/native/
/// tests/pipewire_chunk_test.cc checks that a chunk's offset and size never
/// lead past the mapped memory.
#[test]
fn application_sound_is_read_inside_pipewires_buffer() {
    if !cfg!(target_os = "linux") {
        eprintln!("skipped: the buffers belong to the PipeWire capture");
        return;
    }
    run_host_test("pipewire_chunk_test", "reading PipeWire's buffers");
}

/// Whose window was picked for a Live (GEL-230): desktop/native/tests/
/// window_program_test.cc matches titles with made-up windows and programs,
/// on every platform. Nothing is named unless one program is meant.
#[test]
fn a_picked_window_names_its_program_only_without_doubt() {
    run_host_test("window_program_test", "the program of a picked window");
}

/// Playback above 100 % on generated mixes: desktop/native/tests/
/// playout_limiter_test.cc runs the playout limiter without a sound card,
/// on every platform.
#[test]
fn the_playout_limiter_keeps_a_boost_below_full_scale() {
    run_host_test("playout_limiter_test", "the playout limiter");
}

/// A voice between left and right (GEL-194) on generated blocks:
/// desktop/native/tests/voice_pan_test.cc runs the gains, the glide to a new
/// place and the untouched centre without a sound card, on every platform.
#[test]
fn a_voice_glides_to_its_place_without_a_jump() {
    run_host_test("voice_pan_test", "a voice's place");
}

/// A Live turned down while someone speaks (GEL-215) on generated blocks:
/// desktop/native/tests/voice_fade_test.cc runs the untouched full gain and
/// the ramp to a new one without a sound card, on every platform.
#[test]
fn a_stream_fades_without_a_jump() {
    run_host_test("voice_fade_test", "a stream's fade");
}

/// Input sensitivity (GEL-27) on generated blocks: desktop/native/tests/
/// input_gate_test.cc runs the gate without a sound card, on every platform,
/// with the same cases as the web client's inputGate.test.mjs.
#[test]
fn the_input_gate_sends_silence_below_its_threshold() {
    run_host_test("input_gate_test", "the input gate");
}

/// The capture's level in dB (GEL-169): desktop/native/tests/
/// signal_level_test.cc holds a sine, a faint signal, zeros, an offset and a
/// converter's last bit against the floor of a microphone that sends no
/// sound, on every platform.
#[test]
fn the_capture_level_tells_a_faint_signal_from_no_signal() {
    run_host_test("signal_level_test", "the capture's level in dB");
}

/// The strong filter's slot (GEL-28): desktop/native/tests/
/// strong_filter_test.cc loads, runs, warms up and drops a fake filter and
/// falls back when it fails or is too slow, on every platform.
#[test]
fn the_strong_filter_loads_off_the_audio_thread_and_falls_back() {
    run_host_test("strong_filter_test", "the strong filter's slot");
}

/// Switching the microphone or the speakers while they run (#296):
/// desktop/native/tests/audio_device_switch_test.cc runs the switch against
/// a fake device module that refuses devices, on every platform.
#[test]
fn a_failed_device_switch_keeps_the_previous_device() {
    run_host_test("audio_device_switch_test", "device switching with rollback");
}

/// A raw microphone unplugged during a call (GEL-741):
/// desktop/native/tests/raw_fallback_test.cc holds that the one that takes
/// its place opens without raw mode when it has none, on every platform. The
/// Windows capture that asks it is covered by the `core-windows` build only.
#[test]
fn an_unplugged_raw_microphone_gives_way_to_one_without_raw_mode() {
    run_host_test("raw_fallback_test", "the raw microphone's fallback");
}

/// A device with a long name whose last character the module cuts in two
/// (GEL-492): desktop/native/tests/audio_device_list_test.cc lists devices
/// from a fake module and checks that every name and id is valid UTF-8,
/// which the JSON of `gm_audio_devices` carries unchanged, and finds its
/// device. It runs with PulseAudio's listing (the default device listed with
/// its `default: ` prefix); Windows is covered by the `core-windows` build.
#[test]
fn a_device_with_a_long_name_is_listed_and_found_by_its_id() {
    run_host_test("audio_device_list_test", "the device listing");
}
