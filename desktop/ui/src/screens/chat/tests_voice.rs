//! Voice messages and audio files in the chat (GEL-309): recorded in the
//! composer, sent, played. The microphone and the speakers are stand-ins.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use gelabber_call::fakes::{FakeMicrophone, FakeSpeakers};
use gelabber_call::{Call, CallState, CallStatus, RecorderState};
use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};
use uuid::Uuid;

use super::composer::Replying;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_role, click_role_now, focused_label,
    launcher, wait_for, wait_for_label, wait_until, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type App = egui_kittest::Harness<'static, crate::setup::Launcher>;

const FIELD: &str = "Nachricht an #allgemein";
const RECORD: &str = "Sprachnachricht aufnehmen";
const DISCARD: &str = "Verwerfen";
const SEND: &str = "Senden";
const PLAY: &str = "Abspielen";
const PAUSE: &str = "Pausieren";

const VOICE: Uuid = Uuid::from_u128(0xa1);
const SONG: Uuid = Uuid::from_u128(0xa2);
const BROKEN: Uuid = Uuid::from_u128(0xa3);

#[derive(Default)]
struct Sent {
    presigned: Mutex<Vec<Value>>,
    messages: Mutex<Vec<Value>>,
    /// Uploads wait for [`Self::release`].
    held: Mutex<bool>,
    released: Condvar,
    /// A right Lena no longer has.
    lost: Mutex<Option<&'static str>>,
}

impl Sent {
    fn release(&self) {
        *self.held.lock() = false;
        self.released.notify_all();
    }
}

struct Bench {
    app: App,
    call: Call,
    microphone: Arc<FakeMicrophone>,
    speakers: Arc<FakeSpeakers>,
    sent: Arc<Sent>,
    _api: FakeApi,
    _config: TempConfig,
}

/// A message of Lena's with one file.
fn message(id: u128, file: Value) -> Value {
    json!({
        "id": Uuid::from_u128(id), "channel_id": ALLGEMEIN,
        "author": {"id": LENA, "name": "Lena", "avatar_url": null},
        "content": "", "created_at": "2026-12-01T10:00:00Z", "edited_at": null,
        "revision": 1, "created_order": id as i64, "attachments": [file], "reactions": [],
        "mentions": [], "mention_everyone": false, "previews": [],
    })
}

/// A voice message of 4 seconds and a song, both the test tone.
fn history() -> Value {
    let bars: Vec<u8> = (0..100u32).map(|i| (i * 37 % 200) as u8 + 30).collect();
    let voice = gelabber_client::Voice::new(4_000, &bars);
    json!([
        message(
            1,
            json!({"id": VOICE, "filename": "Sprachnachricht.ogg",
                          "content_type": "audio/ogg", "size": 24_000, "voice": voice})
        ),
        message(
            2,
            json!({"id": SONG, "filename": "Nachtfahrt.mp3",
                          "content_type": "audio/mpeg", "size": 3_400_000})
        ),
    ])
}

impl Bench {
    /// #allgemein with `messages`, where Lena writes and sends files.
    fn open(name: &str, messages: Value) -> Self {
        Self::with(name, messages, true)
    }

    fn with(name: &str, messages: Value, files: bool) -> Self {
        let config = TempConfig::new(name);
        let sent = Arc::new(Sent::default());
        let kept = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            let body = || serde_json::from_str::<Value>(body).unwrap_or_default();
            if method == "PUT" && path.starts_with("/upload/") {
                let mut held = kept.held.lock();
                while *held {
                    kept.released.wait(&mut held);
                }
                return Some(Reply::json(Value::Null));
            }
            if method == "POST" && path == format!("/channels/{ALLGEMEIN}/attachments") {
                let asked = body();
                kept.presigned.lock().push(asked.clone());
                let id = Uuid::new_v4();
                return Some(Reply::json(json!({
                    "id": id, "upload_url": format!("/upload/{id}"), "headers": {},
                    "expires_in": 900,
                    "attachment": {"id": id, "filename": asked["filename"],
                                   "content_type": asked["content_type"], "size": asked["size"],
                                   "voice": asked["voice"]},
                })));
            }
            if method == "POST" && path == format!("/channels/{ALLGEMEIN}/messages") {
                kept.messages.lock().push(body());
                return Some(Reply::error(403, "forbidden"));
            }
            if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
                return Some(Reply::json(
                    json!({"messages": messages, "has_more": false}),
                ));
            }
            if path == format!("/attachments/{VOICE}") {
                return Some(Reply::file(*include_bytes!(
                    "../../../../call/tests/audio/opus.ogg"
                )));
            }
            if path == format!("/attachments/{BROKEN}") {
                return Some(Reply::file(*b"no sound"));
            }
            if path == format!("/attachments/{SONG}") {
                return Some(Reply::file(*include_bytes!(
                    "../../../../call/tests/audio/tone.mp3"
                )));
            }
            let mut reply = workspace(method, path)?;
            let permissions = reply.body.get_mut("permissions");
            if let Some(list) = permissions.and_then(Value::as_array_mut) {
                list.push(json!("send_messages"));
                if files {
                    list.push(json!("send_files"));
                }
                let lost = *kept.lost.lock();
                list.retain(|right| right.as_str() != lost);
            }
            Some(reply)
        });
        let mut app = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut app, FIELD);
        let call = app.state_mut().app().expect("app").call().clone();
        let (microphone, speakers) = (Arc::default(), Arc::default());
        call.set_voice_devices(Arc::clone(&microphone), Arc::clone(&speakers));
        wait_until_idle(&mut app);
        Self {
            app,
            call,
            microphone,
            speakers,
            sent,
            _api: api,
            _config: config,
        }
    }

    fn composer<R>(&self, f: impl FnOnce(&mut super::ComposerState) -> R) -> R {
        let state = super::chat_state(&self.app.ctx);
        let mut chat = state.lock();
        let channel = ALLGEMEIN.parse().expect("an id");
        f(chat.composers.entry(channel).or_default())
    }

    /// Presses the microphone button and says something for `millis`.
    fn record(&mut self, millis: usize) {
        click(&mut self.app, RECORD);
        self.microphone.wait_open(true);
        self.microphone.speak(0.5, millis);
        self.app.run_steps(2);
    }

    fn has(&self, label: &str) -> bool {
        self.app.query_by_label(label).is_some()
    }

    fn in_call(&self) -> CallState {
        CallState {
            status: CallStatus::Connected,
            server: Some(HOME.parse().expect("an id")),
            channel: Some(Uuid::from_u128(0xb1)),
            ..CallState::default()
        }
    }

    /// Starts the file whose button is the `n`th, and waits for its sound.
    fn play(&mut self, n: usize) {
        let streams = self.speakers.streams().len();
        let button = {
            let mut buttons = self.app.query_all_by_role_and_label(Role::Button, PLAY);
            buttons.nth(n).expect("a button").rect()
        };
        crate::app::testkit::press_at(&mut self.app, button.center());
        let speakers = self.speakers.clone();
        wait_for(&mut self.app, "the sound", |_| {
            speakers.streams().len() > streams && speakers.is_playing()
        });
        self.app.run_steps(2);
    }

    fn slider(&self) -> egui_kittest::Node<'_> {
        self.app
            .query_all_by_role_and_label(Role::Slider, "Position")
            .next()
            .expect("a slider")
    }

    fn place(&self) -> String {
        self.slider().accesskit_node().value().unwrap_or_default()
    }
}

/// The bar takes the keyboard: Enter sends. The message has the recording,
/// its length and picture, and the reply; the field is back for typing.
#[test]
fn a_voice_message_is_recorded_and_sent_with_the_reply() {
    let mut bench = Bench::open("voice-send", json!([]));
    let reply = Uuid::from_u128(9);
    bench.composer(|c| {
        c.reply = Some(Replying {
            id: reply,
            author_id: Uuid::from_u128(0x7c),
            author_name: "Jonas".into(),
            notify: false,
        });
    });
    bench.record(1_500);
    assert!(!bench.has(FIELD), "the bar stands in its place");
    assert!(bench.has("Aufnahme läuft"));
    bench.app.get_by_role_and_label(Role::Timer, "0:01");
    assert_eq!(focused_label(&bench.app).as_deref(), Some(SEND));
    bench.app.key_press(egui::Key::Enter);
    let sent = bench.sent.clone();
    wait_for(&mut bench.app, "the message", |_| {
        !sent.messages.lock().is_empty()
    });
    assert!(!bench.microphone.is_open());
    let file = sent.presigned.lock()[0].clone();
    assert_eq!(file["filename"], "Sprachnachricht.ogg");
    assert_eq!(file["content_type"], "audio/ogg");
    let voice: gelabber_client::Voice = serde_json::from_value(file["voice"].clone()).unwrap();
    assert_eq!(voice.duration_ms, 1_500);
    assert_eq!(voice.waveform(), [255; 100]);
    let message = sent.messages.lock()[0].clone();
    assert_eq!(message["content"], "");
    assert_eq!(message["reply_to"], json!(reply));
    assert_eq!(message["attachment_ids"].as_array().map(Vec::len), Some(1));
    assert_eq!(focused_label(&bench.app).as_deref(), Some(FIELD));
    bench.composer(|c| assert_eq!(c.reply, None));
}

/// The composer cannot hold a recording: "Abbrechen" leaves it in its row,
/// to be sent again or dropped. There is no text to change.
#[test]
fn a_cancelled_voice_message_waits_in_its_row() {
    let mut bench = Bench::open("voice-unsent", json!([]));
    *bench.sent.held.lock() = true;
    bench.record(2_000);
    click_role_now(&mut bench.app, Role::Button, SEND);
    click_role_now(&mut bench.app, Role::Button, "Abbrechen");
    wait_for_label(&mut bench.app, "Lena, Nicht gesendet");
    bench.sent.release();
    assert!(bench.has("Sprachnachricht (0:02)"));
    assert!(bench.has("Erneut senden"));
    assert!(!bench.has("Bearbeiten"));
    bench.composer(|c| assert!(c.files.is_empty()));
    click_role(&mut bench.app, Role::Button, DISCARD);
    wait_for(&mut bench.app, "the row to go", |h| {
        h.query_by_label("Lena, Nicht gesendet").is_none()
    });
}

#[test]
fn escape_drops_the_recording_and_frees_the_microphone() {
    let mut bench = Bench::open("voice-escape", json!([]));
    bench.record(500);
    bench.app.key_press(egui::Key::Escape);
    bench.app.run_steps(3);
    bench.microphone.wait_open(false);
    assert_eq!(focused_label(&bench.app).as_deref(), Some(FIELD));
    assert!(bench.has(RECORD), "ready for the next one");
    assert!(bench.sent.presigned.lock().is_empty());
}

#[test]
fn leaving_the_conversation_drops_the_recording() {
    let mut bench = Bench::open("voice-leave", json!([]));
    bench.record(500);
    bench
        .app
        .state_mut()
        .app()
        .expect("app")
        .navigate("/settings");
    bench.app.run_steps(3);
    bench.microphone.wait_open(false);
    assert_eq!(bench.call.recorder(), RecorderState::Idle);
}

/// Without the bar nothing could stop the recording.
#[test]
fn a_right_lost_meanwhile_drops_the_recording() {
    for right in ["send_files", "send_messages"] {
        let mut bench = Bench::open(&format!("voice-lost-{right}"), json!([]));
        bench.record(500);
        *bench.sent.lost.lock() = Some(right);
        let app = bench.app.state_mut().app().expect("app");
        app.client().refresh_server(HOME.parse().expect("an id"));
        wait_for(&mut bench.app, "the bar to go", |h| {
            h.query_by_label(DISCARD).is_none()
        });
        assert_eq!(bench.call.recorder(), RecorderState::Idle, "{right}");
        bench.microphone.wait_open(false);
        assert!(!bench.has(RECORD));
        assert!(bench.sent.presigned.lock().is_empty());
    }
}

/// The call needs the microphone: what was recorded waits in the bar, which
/// says why, and a new one waits for the call's end.
#[test]
fn a_call_ends_the_recording_and_keeps_the_next_one_away() {
    let mut bench = Bench::open("voice-call", json!([]));
    let why = "Im Anruf gehen keine Sprachnachrichten.";
    bench.record(700);
    bench.call.count_joins_only();
    bench
        .call
        .join(HOME.parse().unwrap(), Uuid::from_u128(0xb1));
    bench.call.set_state(bench.in_call());
    wait_for_label(&mut bench.app, why);
    bench.microphone.wait_open(false);
    click_role(&mut bench.app, Role::Button, DISCARD);
    wait_for_label(&mut bench.app, RECORD);
    let button = bench.app.get_by_label(RECORD);
    let node = button.accesskit_node();
    assert!(node.is_disabled());
    assert_eq!(node.description().as_deref(), Some(why));
}

/// A voice message stands alone: no button beside a text, a file or a GIF,
/// and none where files cannot be sent.
#[test]
fn the_microphone_stands_beside_an_empty_field_only() {
    let mut bench = Bench::open("voice-button", json!([]));
    assert!(bench.has(RECORD));
    bench.composer(|c| c.draft = "Hallo".into());
    bench.app.run_steps(2);
    assert!(!bench.has(RECORD));
    bench.composer(|c| c.draft.clear());
    bench.app.run_steps(2);
    assert!(bench.has(RECORD));
    drop(bench);

    let bench = Bench::with("voice-no-files", json!([]), false);
    assert!(!bench.has(RECORD));
}

/// The picture is a slider; the row says where it stands while it plays and
/// its length otherwise. The name of the file is not shown.
#[test]
fn a_voice_message_plays_pauses_and_seeks() {
    let mut bench = Bench::open("voice-play", history());
    assert!(bench.has("Sprachnachricht (0:04)"));
    assert!(
        bench
            .app
            .query_by_label_contains("Sprachnachricht.ogg")
            .is_none()
    );
    bench.play(0);
    bench.speakers.heard(2_000);
    wait_for_label(&mut bench.app, PAUSE);
    wait_until_place(&mut bench, "0:02");

    let slider = bench.slider();
    slider.focus();
    bench.app.run_steps(2);
    let before = bench.speakers.streams().len();
    bench.app.key_press(egui::Key::Home);
    bench.app.run_steps(2);
    assert_eq!(bench.place(), "0:00");
    assert_eq!(
        focused_label(&bench.app).as_deref(),
        Some("Position"),
        "the list leaves the slider its keys"
    );
    let speakers = bench.speakers.clone();
    wait_for(&mut bench.app, "the sound from there", |_| {
        speakers.streams().len() > before
    });

    click(&mut bench.app, PAUSE);
    wait_for(&mut bench.app, "the silence", |_| !speakers.is_playing());
    let slider = bench.slider().rect();
    crate::app::testkit::press_at(&mut bench.app, slider.center());
    wait_until_place(&mut bench, "0:02");
    assert!(!bench.speakers.is_playing(), "paused, it waits there");
}

/// ← goes back in the voice message and leaves the focus on its slider.
#[test]
fn the_arrows_seek_in_a_voice_message_and_keep_the_focus() {
    let mut bench = Bench::open("voice-arrows", history());
    bench.play(0);
    bench.speakers.heard(2_000);
    wait_until_place(&mut bench, "0:02");
    click(&mut bench.app, PAUSE);
    bench.slider().focus();
    bench.app.run_steps(2);
    bench.app.key_press(egui::Key::ArrowLeft);
    wait_until_place(&mut bench, "0:00");
    bench.app.run_steps(2);
    assert_eq!(focused_label(&bench.app).as_deref(), Some("Position"));
}

fn wait_until_place(bench: &mut Bench, place: &str) {
    let what = format!("the place {place}");
    wait_until(&mut bench.app, &what, |app| {
        app.query_all_by_role_and_label(Role::Slider, "Position")
            .any(|n| n.accesskit_node().value().as_deref() == Some(place))
    });
}

/// Another audio file keeps its row, gains the button, and its bar once it
/// was begun. One thing plays at a time, and nothing after leaving.
#[test]
fn a_song_pauses_the_voice_message_and_leaving_stops_it() {
    let mut bench = Bench::open("voice-song", history());
    assert!(
        bench
            .app
            .query_by_label_contains("Nachtfahrt.mp3")
            .is_some()
    );
    let sliders = |bench: &Bench| {
        bench
            .app
            .query_all_by_role_and_label(Role::Slider, "Position")
            .count()
    };
    assert_eq!(sliders(&bench), 1, "only the voice message's");
    bench.play(0);
    bench.speakers.heard(1_000);
    wait_until_place(&mut bench, "0:01");
    // The voice message's button says "Pausieren" now.
    bench.play(0);
    assert_eq!(sliders(&bench), 2);
    assert_eq!(
        bench.call.playback(VOICE).map(|p| p.phase),
        Some(gelabber_call::PlaybackPhase::Paused)
    );
    bench
        .app
        .state_mut()
        .app()
        .expect("app")
        .navigate("/settings");
    bench.app.run_steps(3);
    let speakers = bench.speakers.clone();
    wait_for(&mut bench.app, "the silence", |_| !speakers.is_playing());
    assert_eq!(bench.call.playback(SONG), None);
}

/// What cannot be read stays a file to download, named as elsewhere.
#[test]
fn a_file_that_does_not_play_is_a_download() {
    let mut history = history();
    history[0]["attachments"][0]["id"] = json!(BROKEN);
    let mut bench = Bench::open("voice-unreadable", history);
    let button = bench
        .app
        .query_all_by_role_and_label(Role::Button, PLAY)
        .next()
        .expect("a button")
        .rect();
    crate::app::testkit::press_at(&mut bench.app, button.center());
    wait_for(&mut bench.app, "the download", |h| {
        h.query_by_role_and_label(Role::Link, "Sprachnachricht (0:04) 23 KB")
            .is_some()
    });
}
