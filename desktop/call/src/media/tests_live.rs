//! Another source and another quality in a running Live (GEL-212), on a seat
//! whose media server only answers: it hears every request, no media flows.

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

use super::tests::{offline, session, sig};
use super::*;
use crate::Call;
use crate::live_preview::LivePreview;
use crate::synth::Cue;

/// The requests the media server got, without the transport's own.
type Asked = Arc<Mutex<Vec<String>>>;

pub(super) fn router_capabilities() -> Value {
    json!({
        "codecs": [
            { "kind": "audio", "mimeType": "audio/opus", "preferredPayloadType": 100,
              "clockRate": 48000, "channels": 2, "parameters": {}, "rtcpFeedback": [] },
            { "kind": "video", "mimeType": "video/VP8", "preferredPayloadType": 101,
              "clockRate": 90000, "parameters": {},
              "rtcpFeedback": [{ "type": "nack", "parameter": "" },
                               { "type": "goog-remb", "parameter": "" }] },
            { "kind": "video", "mimeType": "video/rtx", "preferredPayloadType": 102,
              "clockRate": 90000, "parameters": { "apt": 101 }, "rtcpFeedback": [] },
        ],
        "headerExtensions": [
            { "kind": "audio", "uri": "urn:ietf:params:rtp-hdrext:sdes:mid",
              "preferredId": 1, "preferredEncrypt": false, "direction": "sendrecv" },
            { "kind": "video", "uri": "urn:ietf:params:rtp-hdrext:sdes:mid",
              "preferredId": 1, "preferredEncrypt": false, "direction": "sendrecv" },
            { "kind": "video", "uri": "urn:ietf:params:rtp-hdrext:sdes:rtp-stream-id",
              "preferredId": 2, "preferredEncrypt": false, "direction": "recvonly" },
        ],
    })
}

/// The media server's answer to `op`.
pub(super) fn answer(op: &str) -> Value {
    if op != "transport" {
        return json!({});
    }
    let fingerprint = ["AB"; 32].join(":");
    json!({
        "id": "send",
        "iceParameters": { "usernameFragment": "ufrag", "password": "a-password-of-22-or-more",
                           "iceLite": true },
        "iceCandidates": [{ "foundation": "1", "priority": 1, "ip": "127.0.0.1",
                            "address": "127.0.0.1", "protocol": "udp", "port": 9,
                            "type": "host" }],
        "dtlsParameters": { "role": "auto", "fingerprints": [
            { "algorithm": "sha-256", "value": fingerprint },
        ]},
    })
}

async fn media_server() -> (String, Asked) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let url = format!("ws://{}", listener.local_addr().expect("its address"));
    let asked = Asked::default();
    let log = asked.clone();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("the client");
        let mut socket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("a media socket");
        let mut producers = 0;
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else {
                continue;
            };
            let request: Value = serde_json::from_str(&text).expect("JSON");
            let op = request["op"].as_str().expect("op").to_owned();
            let data = match op.as_str() {
                "produce" => {
                    producers += 1;
                    json!({ "producerId": format!("producer-{producers}") })
                }
                other => answer(other),
            };
            if !matches!(op.as_str(), "transport" | "connect") {
                log.lock().push(op);
            }
            let answer = json!({ "op": "result", "id": request["id"], "data": data });
            if socket
                .send(Message::Text(answer.to_string().into()))
                .await
                .is_err()
            {
                return;
            }
        }
    });
    (url, asked)
}

/// A seat of `session` on `sock`, without its transports.
pub(super) fn seat(
    session: &Arc<Session>,
    device: core::Device,
    sock: Arc<MediaSocket>,
) -> Arc<Seat> {
    Arc::new(Seat {
        session: Arc::downgrade(session),
        generation: 1,
        sock,
        rtp: device.rtp_capabilities().expect("capabilities"),
        device,
        can_audio: true,
        can_video: true,
        hardware: logic::HardwareVideo::default(),
        ice_servers: json!([]),
        send: tokio::sync::Mutex::new(None),
        send_tp: Mutex::new(None),
        recv: Mutex::new(None),
        pause_lock: tokio::sync::Mutex::new(()),
        watch_queue: Mutex::default(),
        watch_lock: tokio::sync::Mutex::new(()),
        hidden_cameras: Mutex::default(),
        screen_mode_lock: tokio::sync::Mutex::new(()),
        producers: Mutex::default(),
        consumers: Mutex::default(),
        removed: Mutex::default(),
        pending: Mutex::default(),
        queued: Mutex::default(),
        consume_lock: tokio::sync::Mutex::new(()),
        consumer_requests: tokio::sync::Semaphore::new(CONSUMER_REQUESTS),
        codecs: Mutex::new(None),
        states: Mutex::default(),
        closed: AtomicBool::new(false),
        heard: Mutex::default(),
        runtime: tokio::runtime::Handle::current(),
    })
}

/// A call with a seat and a running Live of the fake screen.
struct Live {
    call: Call,
    session: Arc<Session>,
    seat: Arc<Seat>,
    asked: Asked,
}

impl Live {
    async fn start() -> Self {
        let call = offline();
        let engine = call
            .inner
            .media
            .engine_made_by(|| core::Engine::new(core::Audio::Dummy))
            .expect("an engine");
        let session = session(&call);
        let (url, asked) = media_server().await;
        let (events, _) = mpsc::unbounded_channel();
        let sock = MediaSocket::connect(&url, events).await.expect("a socket");
        let device = core::Device::new(&engine).expect("a device");
        device.load(&router_capabilities()).expect("capabilities");
        let seat = seat(&session, device, sock);
        session.st.lock().seat = Some(seat.clone());
        call.inner.write(|s| s.live = true);
        session.start_screen(false).await;
        let live = Self {
            call,
            session,
            seat,
            asked,
        };
        assert_eq!(live.heard(), ["produce"]);
        assert_eq!(live.call.inner.player.played(), [Cue::LiveStart]);
        live
    }

    /// What the media server was asked since the last look.
    fn heard(&self) -> Vec<String> {
        std::mem::take(&mut self.asked.lock())
    }

    fn source(&self) -> Option<core::Source> {
        Some(self.session.st.lock().screen.as_ref()?.source.clone())
    }

    /// The Live's producer, its epoch and its layers' parameters.
    fn sent(&self) -> Option<(String, Uuid, Vec<Value>)> {
        let producers = self.seat.producers.lock();
        let held = producers.get(&Kind::S)?;
        let parameters = held.producer.lock().parameters().expect("parameters");
        let layers = parameters["encodings"].as_array().expect("layers").clone();
        Some((held.id.clone(), held.epoch, layers))
    }

    /// Whether the producer sends the source that is the Live's now.
    fn sends_its_source(&self) -> bool {
        let source = self.source().expect("a source");
        let producers = self.seat.producers.lock();
        producers[&Kind::S].producer.lock().sends(&source)
    }

    fn set_profile(&self, profile: &str) {
        let mut settings = self.call.settings();
        settings.screen_profile = profile.into();
        self.call.set_settings(settings);
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.session.stop();
    }
}

pub(super) fn run<F: Future<Output = ()>>(test: F) {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(test);
}

pub(super) async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[test]
fn another_source_keeps_the_producer_and_makes_no_sound() {
    run(async {
        let live = Live::start().await;
        let (old, before) = (live.source().unwrap(), live.sent().unwrap());

        live.session.switch_screen().await;

        let now = live.sent().unwrap();
        assert_eq!((&now.0, now.1), (&before.0, before.1), "the same producer");
        assert!(!live.source().unwrap().same(&old), "the new source");
        assert!(live.sends_its_source());
        assert_eq!(live.heard(), [""; 0], "the server heard of nothing");
        assert_eq!(live.call.inner.player.played(), [Cue::LiveStart]);
        assert!(live.call.inner.notices.lock().is_empty());
        assert!(live.call.state().live);
    });
}

#[test]
fn a_choice_that_comes_after_the_live_ended_is_thrown_away() {
    run(async {
        let live = Live::start().await;
        tokio::join!(live.session.switch_screen(), async {
            until("the picker is open", || {
                live.session.st.lock().source_turn > 0
            })
            .await;
            live.session.stop_video(Kind::S).await;
        });
        assert!(live.source().is_none());
        assert!(live.sent().is_none());
        assert_eq!(live.heard(), ["closeProducer"]);
        assert!(!live.call.state().live);
        assert!(live.call.inner.notices.lock().is_empty());
    });
}

/// Without a seat (it is being built again) the source changes all the
/// same, and the next seat sends the one that is current then.
#[test]
fn a_switch_during_a_reconnect_waits_for_the_next_seat() {
    run(async {
        let live = Live::start().await;
        let old = live.session.st.lock().screen.clone().unwrap();
        live.session.st.lock().seat = None;
        live.session.switch_screen().await;
        assert!(!live.source().unwrap().same(&old.source));
        assert!(!live.sends_its_source(), "nothing to send it on");
        // A publication that began before the switch sends what runs now.
        live.session.st.lock().seat = Some(live.seat.clone());
        live.seat.publish(Kind::S, &old, false).await.expect("sent");
        assert!(live.sends_its_source());
        assert_eq!(live.heard(), [""; 0]);
    });
}

#[test]
fn a_running_live_takes_another_resolution_and_frame_rate_at_once() {
    run(async {
        let live = Live::start().await;
        let source = live.source().unwrap();
        let full = |live: &Live| {
            let (_, _, layers) = live.sent().unwrap();
            let top = layers.last().unwrap();
            (
                top["scaleResolutionDownBy"].as_f64().unwrap(),
                top["maxFramerate"].as_f64().unwrap(),
            )
        };
        assert_eq!(full(&live), (1.0, 30.0));
        let frames = || source.state().unwrap()["frames"].as_u64().unwrap();

        live.set_profile("720p15");
        until("720p at 15 FPS", || full(&live) == (1.5, 15.0)).await;
        // The capture itself slows down: 30 pictures took one second.
        let (start, before) = (Instant::now(), frames());
        until("30 pictures", || frames() >= before + 30).await;
        assert!(start.elapsed() > Duration::from_millis(1500));
        live.set_profile("1080p60");
        until("1080p at 60 FPS", || full(&live) == (1.0, 60.0)).await;

        assert!(live.source().unwrap().same(&source), "no second picker");
        assert!(!live.call.state().live_quality_waits);
        assert_eq!(live.heard(), [""; 0]);
    });
}

/// GEL-230: whose sound the Live sends, with the windows' applications as the
/// system would name them.
#[test]
fn another_source_decides_again_unless_an_application_was_chosen() {
    run(async {
        let live = Live::start().await;
        let app = || live.call.state().live_app;
        let game = LiveApp::Window(Device {
            id: "game.exe".into(),
            label: "Spiel".into(),
        });
        live.call.inner.write(|s| s.live_app = game.clone());
        assert_eq!(live.call.inner.live_app(), "game.exe");
        // The fake screen is nobody's window.
        live.session.switch_screen().await;
        assert_eq!(app(), LiveApp::Saved);
        assert_eq!(live.call.inner.live_app(), "");

        live.call.choose_live_app("spotify.exe");
        live.session.switch_screen().await;
        assert_eq!(live.call.inner.live_app(), "spotify.exe");
        assert_eq!(live.call.settings().source_audio_app, "");

        live.session.stop_video(Kind::S).await;
        assert_eq!(app(), LiveApp::Saved, "until the Live ends");
    });
}

/// An application chosen in the settings counts for the running Live too,
/// over the window's.
#[test]
fn the_settings_choose_for_a_running_live() {
    run(async {
        let live = Live::start().await;
        let choose = |app: &str| {
            let mut settings = live.call.settings();
            settings.source_audio_app = app.into();
            live.call.set_settings(settings);
        };
        choose("spotify.exe");
        until("the choice counts", || {
            live.call.state().live_app == LiveApp::Chosen("spotify.exe".into())
        })
        .await;
        live.session.stop_video(Kind::S).await;

        // Without a Live it is only saved; the next window decides.
        choose("firefox.exe");
        live.session.start_screen(false).await;
        assert_eq!(live.call.state().live_app, LiveApp::Saved);
        assert_eq!(live.call.inner.live_app(), "firefox.exe");
    });
}

/// A Live of the fake screen while the media seat is still being made.
async fn unsent_live() -> (Call, Arc<Session>) {
    let call = offline();
    call.inner
        .media
        .engine_made_by(|| core::Engine::new(core::Audio::Dummy))
        .expect("an engine");
    let session = session(&call);
    call.inner.write(|s| s.live = true);
    session.start_screen(false).await;
    assert!(session.st.lock().screen.is_some());
    (call, session)
}

/// GEL-222: the preview picture is of the source the Live shows now, large
/// also while no tile shows the Live.
#[test]
fn the_preview_picture_is_of_the_source_that_runs() {
    run(async {
        let (call, session) = unsent_live().await;
        call.release_video(VideoKey::live(session.me));
        let size = async |source| {
            let jpeg = LivePreview::picture_of(&call.inner, source).await?;
            let picture = image::load_from_memory(&jpeg).expect("a JPEG");
            Some((picture.width(), picture.height()))
        };
        assert_eq!(size(1).await, Some((640, 360)));

        session.switch_screen().await;
        let old = tokio::time::timeout(Duration::from_millis(500), size(1)).await;
        assert!(old.is_err(), "the source before gives no picture");
        assert_eq!(size(2).await, Some((640, 360)));
        session.stop();
    });
}

/// GEL-222: the server takes a picture only of a Live it knows.
#[test]
fn the_preview_waits_until_the_live_is_announced() {
    run(async {
        let (call, session) = unsent_live().await;
        let announced = || call.inner.live_preview.is_announced();
        let heard = || {
            let live = Some(gelabber_client::TrackKind::S);
            session.on_sig(&sig(&session, SigKind::P, session.me, live));
        };
        assert!(!announced());
        heard();
        assert!(announced());
        // A new socket: the server lost the Live until it is told again.
        session.on_ready();
        assert!(!announced());
        heard();
        assert!(announced());

        session.stop_video(Kind::S).await;
        assert!(!announced());
        heard();
        assert!(!announced(), "an echo that came late");
        session.stop();
    });
}
