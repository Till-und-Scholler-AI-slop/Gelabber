//! Videos play in their row (GEL-271): a call with fake speakers and fake
//! decoders plays the fixtures of desktop/call/tests/fixtures/video, which
//! the stand-in API serves. The row's states as the accessibility tree
//! has them, and what play, the keys, the speed, the volume, scrolling,
//! another channel and full screen do.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use gelabber_call::fakes::{FakeSpeakers, FakeVideoDecoders};
use gelabber_call::{Call, Poster, VideoPhase};
use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, SPIELE, click_role, click_role_now, eventually,
    focused_label, launcher, wait_for, wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;

type App = egui_kittest::Harness<'static, crate::setup::Launcher>;

const CLIP: Uuid = Uuid::from_u128(0xd1);
const NAME: &str = "Urlaub.mp4";
const ROW: &str = "Urlaub.mp4 2,3 MB";
const PLAY: &str = "Abspielen";
const PAUSE: &str = "Pausieren";
const OPEN: &str = "Öffnen";
const NOTE: &str = "Dieses Video kann hier nicht abgespielt werden.";
const SPEED: &str = "Wiedergabegeschwindigkeit: 1×";
const FULL: &str = "Vollbild";
const LEAVE_FULL: &str = "Vollbild beenden";
const MUTE: &str = "Stummschalten";
const UNMUTE: &str = "Stummschaltung aufheben";
const VIDEO: &[u8] = include_bytes!("../../../../call/tests/fixtures/video/h264-aac.mp4");

/// A message of Lena's with one file.
fn message(id: u128, attachments: Value, content: &str) -> Value {
    json!({
        "id": Uuid::from_u128(id), "channel_id": ALLGEMEIN,
        "author": {"id": LENA, "name": "Lena", "avatar_url": null},
        "content": content, "created_at": "2026-12-01T10:00:00Z", "edited_at": null,
        "revision": 1, "created_order": id as i64, "attachments": attachments,
        "reactions": [], "mentions": [], "mention_everyone": false, "previews": [],
    })
}

fn clip(spoiler: bool) -> Value {
    json!({"id": CLIP, "filename": NAME, "content_type": "video/mp4",
           "size": 2_400_000, "spoiler": spoiler})
}

/// Lena's video, the last of `before` messages of text.
fn history(before: usize, spoiler: bool) -> Value {
    let mut messages: Vec<Value> = (0..before)
        .map(|n| message(100 + n as u128, json!([]), &format!("Zeile {n}")))
        .collect();
    messages.push(message(900, json!([clip(spoiler)]), ""));
    Value::Array(messages)
}

/// What the stand-in API saw of the video, and the hold on its bytes.
#[derive(Default)]
struct Served {
    asked: AtomicUsize,
    held: Mutex<bool>,
    released: Condvar,
}

impl Served {
    fn hold(&self) {
        *self.held.lock() = true;
    }

    fn release(&self) {
        *self.held.lock() = false;
        self.released.notify_all();
    }
}

struct Bench {
    app: App,
    call: Call,
    speakers: Arc<FakeSpeakers>,
    decoders: Arc<FakeVideoDecoders>,
    served: Arc<Served>,
    _api: FakeApi,
    config: TempConfig,
}

/// How the call's devices are set before the conversation opens.
#[derive(Clone, Copy, PartialEq)]
enum Devices {
    Fakes,
    NoH264,
    NoMediaCore,
}

impl Bench {
    fn open(name: &str, messages: Value) -> Self {
        Self::with(name, messages, Devices::Fakes, false)
    }

    /// #allgemein with `messages`, opened once the call has its stand-in
    /// devices: its rows ask for nothing before. `draws`: on a GPU, which
    /// also draws the videos' pictures.
    fn with(name: &str, messages: Value, devices: Devices, draws: bool) -> Self {
        let config = TempConfig::new(name);
        let served = Arc::new(Served::default());
        let kept = served.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
                return Some(Reply::json(
                    json!({"messages": messages, "has_more": false}),
                ));
            }
            if path == format!("/attachments/{CLIP}") {
                kept.asked.fetch_add(1, Ordering::SeqCst);
                let mut held = kept.held.lock();
                while *held {
                    kept.released.wait(&mut held);
                }
                return Some(Reply::file(VIDEO));
            }
            let mut reply = workspace(method, path)?;
            let permissions = reply.body.get_mut("permissions");
            if let Some(list) = permissions.and_then(Value::as_array_mut) {
                list.push(json!("send_messages"));
            }
            Some(reply)
        });
        let mut app = if draws {
            drawing_launcher(&api, "/settings")
        } else {
            launcher(&api, "/settings")
        };
        wait_until_idle(&mut app);
        let call = app.state_mut().app().expect("app").call().clone();
        let speakers = Arc::<FakeSpeakers>::default();
        let decoders = Arc::<FakeVideoDecoders>::default();
        match devices {
            Devices::Fakes => {}
            Devices::NoH264 => decoders.without_h264(),
            Devices::NoMediaCore => decoders.without_media_core(),
        }
        call.set_video_devices(speakers.clone(), Arc::clone(&decoders));
        let mut bench = Self {
            app,
            call,
            speakers,
            decoders,
            served,
            _api: api,
            config,
        };
        bench.go(ALLGEMEIN);
        bench
    }

    fn go(&mut self, channel: &str) {
        let route = format!("/s/{HOME}/c/{channel}");
        self.app.state_mut().app().expect("app").navigate(&route);
        wait_for_label(
            &mut self.app,
            &format!("Nachricht an #{}", channel_name(channel)),
        );
    }

    fn has(&self, role: Role, label: &str) -> bool {
        self.app
            .query_all_by_role_and_label(role, label)
            .next()
            .is_some()
    }

    fn phase(&self) -> VideoPhase {
        self.call.video(CLIP).phase
    }

    /// The first picture is in, before any play.
    fn wait_poster(&mut self) {
        let call = self.call.clone();
        wait_for(&mut self.app, "the first picture", |_| {
            matches!(call.video_poster(CLIP), Poster::Picture { .. })
        });
    }

    /// Clicks the button in the middle of the box, and waits for the sound.
    fn play(&mut self) {
        self.wait_poster();
        click_role(&mut self.app, Role::Button, PLAY);
        self.wait_playing();
    }

    fn wait_playing(&mut self) {
        let speakers = self.speakers.clone();
        wait_for(&mut self.app, "the sound", |h| {
            speakers.is_playing() && h.query_by_role_and_label(Role::Button, PAUSE).is_some()
        });
    }

    /// The speakers have sounded for `millis`, and the slider says so.
    fn hear(&mut self, millis: u64, place: &str) {
        self.speakers.heard(millis);
        self.wait_place(place);
    }

    fn wait_place(&mut self, place: &str) {
        wait_for(&mut self.app, &format!("the place {place}"), |h| {
            h.query_all_by_role_and_label(Role::Slider, "Position")
                .any(|n| n.accesskit_node().value().as_deref() == Some(place))
        });
    }

    fn click(&mut self, label: &str) {
        click_role_now(&mut self.app, Role::Button, label);
    }

    fn pause(&mut self) {
        self.click(PAUSE);
        let speakers = self.speakers.clone();
        wait_for(&mut self.app, "the silence", |_| !speakers.is_playing());
    }
}

/// [`launcher`] on a GPU of its own: the app's video pictures go through
/// wgpu, which the shared lazy renderer gives the app only once it draws.
fn drawing_launcher(api: &FakeApi, route: &str) -> App {
    let client = gelabber_client::Client::new(&api.origin).expect("client");
    api.watch();
    let route = route.to_owned();
    egui_kittest::Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_max_steps(4)
        .with_step_dt(1.0 / 60.0)
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(
            crate::app::testkit::gpu(),
        ))
        .build_eframe(move |cc| {
            crate::setup::Launcher::with_app(cc, client.clone(), Some(route.clone()))
        })
}

fn channel_name(channel: &str) -> &'static str {
    if channel == SPIELE {
        "spiele"
    } else {
        "allgemein"
    }
}

/// Not begun: a 16:9 box as wide as the web's, its first picture loaded
/// while it is on screen, and a play button; under it the name as the
/// download and "Öffnen". Nothing plays by itself.
#[test]
fn a_video_waits_with_its_first_picture_and_a_play_button() {
    let mut bench = Bench::open("video-idle", history(0, false));
    bench.wait_poster();
    let button = bench.app.get_by_role_and_label(Role::Button, PLAY);
    assert_eq!(button.accesskit_node().description().as_deref(), Some(NAME));
    let size = button.rect().size();
    assert_eq!((size.x, size.y), (418.0, 234.0), "inside the 420 x 236 box");
    assert!(bench.has(Role::Link, NAME));
    assert!(bench.has(Role::Button, OPEN));
    assert!(!bench.has(Role::Slider, "Position"));
    assert!(
        bench.served.asked.load(Ordering::SeqCst) > 0,
        "the first picture"
    );
    wait_until_idle(&mut bench.app);
    assert_eq!(bench.phase(), VideoPhase::Idle);
    assert!(bench.speakers.streams().is_empty());
    assert_eq!(bench.decoders.running(), 0);
}

/// Play fetches the file first: the box says how far that is.
#[test]
fn a_video_coming_in_says_so() {
    let mut bench = Bench::open("video-loading", history(0, false));
    bench.wait_poster();
    bench.served.hold();
    click_role(&mut bench.app, Role::Button, PLAY);
    wait_for_label(&mut bench.app, "Wird geladen …");
    assert!(matches!(bench.phase(), VideoPhase::Downloading(_)));
    assert!(bench.has(Role::Button, PAUSE), "a click stops it");
    bench.served.release();
    bench.wait_playing();
    assert!(bench.app.query_by_label("Wird geladen …").is_none());
}

/// Playing, the picture is the video's and every control has its name;
/// paused, it waits where it was and decodes nothing.
#[test]
fn a_playing_video_has_its_controls_and_a_paused_one_waits() {
    let mut bench = Bench::open("video-controls", history(0, false));
    bench.play();
    bench.hear(1_000, "0:01");
    for (role, label) in [
        (Role::Video, NAME),
        (Role::Button, PAUSE),
        (Role::Slider, "Position"),
        (Role::Button, MUTE),
        (Role::Slider, "Lautstärke"),
        (Role::Button, SPEED),
        (Role::Button, FULL),
        (Role::Link, NAME),
        (Role::Button, OPEN),
    ] {
        assert!(bench.has(role, label), "{role:?} {label}");
    }
    // The slider reads the sound; the pictures catch up on their own thread.
    let micros = || {
        let shown = bench.call.video(CLIP).picture?;
        Some(gelabber_call::fakes::picture_micros(&shown))
    };
    eventually("the picture at 0:01", || micros() >= Some(800_000));
    let micros = micros().expect("a picture");
    assert!(micros <= 1_000_000, "{micros}");

    bench.pause();
    assert_eq!(bench.phase(), VideoPhase::Paused);
    wait_for_label(&mut bench.app, PLAY);
    bench.wait_place("0:01");
    bench.decoders.wait_running(0);
}

/// Played, the video's picture is drawn in its box, contained: the fake
/// decoder's grey 4:3 picture between black bars.
#[test]
fn a_click_on_play_draws_the_videos_picture() {
    let mut bench = Bench::with("video-drawn", history(0, false), Devices::Fakes, true);
    bench.play();
    bench.hear(500, "0:00");
    let video = bench.app.get_by_role_and_label(Role::Video, NAME).rect();
    let image = bench.app.render().expect("render");
    let at = |x: f32, y: f32| image.get_pixel(x as u32, y as u32).0;
    let [r, g, b, _] = at(video.center().x, video.center().y - 30.0);
    assert!(
        (100..170).contains(&r) && r.abs_diff(g) < 8 && r.abs_diff(b) < 8,
        "grey in the middle: {r} {g} {b}"
    );
    let [r, g, b, _] = at(video.left() + 10.0, video.center().y - 30.0);
    assert!(r < 10 && g < 10 && b < 10, "black beside: {r} {g} {b}");
}

/// Space and the arrows are the player's only while it has the focus.
#[test]
fn space_and_the_arrows_work_only_with_the_focus() {
    let mut bench = Bench::open("video-keys", history(0, false));
    bench.play();
    bench.hear(1_000, "0:01");
    bench.pause();
    for key in [egui::Key::Space, egui::Key::ArrowLeft] {
        bench.app.key_press(key);
        bench.app.run_steps(3);
    }
    assert_eq!(bench.phase(), VideoPhase::Paused);
    bench.wait_place("0:01");

    bench.app.get_by_role_and_label(Role::Video, NAME).focus();
    bench.app.run_steps(2);
    bench.app.key_press(egui::Key::ArrowLeft);
    bench.wait_place("0:00");
    assert_eq!(bench.phase(), VideoPhase::Paused, "paused, it waits there");
    assert_eq!(focused_label(&bench.app).as_deref(), Some(NAME));
    bench.app.key_press(egui::Key::Space);
    bench.wait_playing();
    bench.app.key_press(egui::Key::Space);
    let speakers = bench.speakers.clone();
    wait_for(&mut bench.app, "the silence", |_| !speakers.is_playing());
}

/// The speed's menu offers the web's steps; the choice plays the sound at
/// another rate from the same place, and stays on this device.
#[test]
fn the_speed_menu_sets_every_videos_speed_and_keeps_it() {
    let mut bench = Bench::open("video-speed", history(0, false));
    bench.play();
    let rate = bench.speakers.streams()[0].rate;
    bench.click(SPEED);
    wait_for_label(&mut bench.app, "1,5×");
    let items: Vec<(String, bool)> = bench
        .app
        .query_all_by_role(Role::MenuItemRadio)
        .map(|n| {
            let node = n.accesskit_node();
            (
                node.label().unwrap_or_default(),
                node.toggled() == Some(egui::accesskit::Toggled::True),
            )
        })
        .collect();
    let steps = ["0,5×", "0,75×", "1×", "1,25×", "1,5×", "2×"];
    assert_eq!(
        items,
        steps.map(|s| (s.to_owned(), s == "1×")).to_vec(),
        "1× is chosen"
    );
    let streams = bench.speakers.streams().len();
    click_role_now(&mut bench.app, Role::MenuItemRadio, "1,5×");
    let speakers = bench.speakers.clone();
    wait_for(&mut bench.app, "the sound at 1.5×", |_| {
        speakers.streams().len() > streams
    });
    assert_eq!(
        bench.speakers.streams().last().map(|s| s.rate),
        Some(rate * 3 / 2)
    );
    wait_for_label(&mut bench.app, "Wiedergabegeschwindigkeit: 1,5×");
    assert!(bench.app.query_by_role(Role::MenuItemRadio).is_none());
    assert_eq!(prefs::get(&bench.app.ctx).video_speed, 1.5);
    let stored = bench.config.dir.join("settings.json");
    eventually("the stored speed", || {
        std::fs::read_to_string(&stored).is_ok_and(|text| text.contains("\"videoSpeed\": 1.5"))
    });
}

/// The loudest sample.
fn peak(samples: &[i16]) -> i32 {
    samples
        .iter()
        .map(|s| i32::from(*s).abs())
        .max()
        .unwrap_or(0)
}

/// Mute silences the sound and the slider sets its loudness, for every
/// video and on this device; a new start plays at what was chosen.
#[test]
fn mute_and_volume_reach_the_sound_and_stay() {
    let mut bench = Bench::open("video-volume", history(0, false));
    bench.speakers.hold();
    bench.play();
    // Past the encoder's start.
    bench.speakers.read(9_600);
    let full = peak(&bench.speakers.read(4_800));
    assert!(full > 1_000, "{full}");
    bench.click(MUTE);
    wait_for_label(&mut bench.app, UNMUTE);
    assert_eq!(peak(&bench.speakers.read(4_800)), 0);
    bench.click(UNMUTE);
    wait_for_label(&mut bench.app, MUTE);
    bench
        .app
        .get_by_role_and_label(Role::Slider, "Lautstärke")
        .focus();
    bench.app.run_steps(2);
    for _ in 0..5 {
        bench.app.key_press(egui::Key::ArrowLeft);
        bench.app.run_steps(1);
    }
    wait_for(&mut bench.app, "half the volume", |h| {
        h.get_by_role_and_label(Role::Slider, "Lautstärke")
            .accesskit_node()
            .numeric_value()
            == Some(50.0)
    });
    let half = peak(&bench.speakers.read(4_800));
    assert!(
        (full * 4 / 10..full * 6 / 10).contains(&half),
        "{full} {half}"
    );
    let kept = prefs::get(&bench.app.ctx);
    assert_eq!((kept.video_volume, kept.video_muted), (0.5, false));
}

/// A video whose row leaves the screen pauses where it is and stops
/// decoding.
#[test]
fn a_video_scrolled_out_of_view_pauses() {
    let mut bench = Bench::open("video-scroll", history(30, false));
    bench.play();
    bench.hear(1_000, "0:01");
    let over = bench
        .app
        .get_by_role_and_label(Role::Video, NAME)
        .rect()
        .center();
    bench.app.event(egui::Event::PointerMoved(over));
    for _ in 0..40 {
        if bench
            .app
            .query_by_role_and_label(Role::Video, NAME)
            .is_none()
        {
            break;
        }
        bench.app.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 200.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        bench.app.run_steps(4);
    }
    let speakers = bench.speakers.clone();
    wait_for(&mut bench.app, "the silence", |_| !speakers.is_playing());
    let video = bench.call.video(CLIP);
    assert_eq!((video.phase, video.millis), (VideoPhase::Paused, 1_000));
    bench.decoders.wait_running(0);
}

/// Another channel pauses the video; back, it waits where it was.
#[test]
fn another_channel_pauses_the_video_and_keeps_its_place() {
    let mut bench = Bench::open("video-channel", history(0, false));
    bench.play();
    bench.hear(1_000, "0:01");
    bench.go(SPIELE);
    let speakers = bench.speakers.clone();
    wait_for(&mut bench.app, "the silence", |_| !speakers.is_playing());
    let video = bench.call.video(CLIP);
    assert_eq!((video.phase, video.millis), (VideoPhase::Paused, 1_000));
    bench.go(ALLGEMEIN);
    bench.wait_place("0:01");
    assert!(bench.has(Role::Button, PLAY));
}

/// Full screen shows the video over the window with the same controls; it
/// plays on into it and out of it, and Escape leaves.
#[test]
fn full_screen_plays_on_and_escape_leaves_it() {
    let mut bench = Bench::open("video-full", history(0, false));
    bench.play();
    bench.click(FULL);
    wait_for_label(&mut bench.app, LEAVE_FULL);
    let window = bench.app.ctx.content_rect();
    assert!(
        bench
            .app
            .query_all_by_role_and_label(Role::Video, NAME)
            .any(|n| n.rect() == window),
        "over the whole window"
    );
    assert_eq!(focused_label(&bench.app).as_deref(), Some(NAME));
    assert!(bench.has(Role::Button, SPEED));
    assert_eq!(bench.phase(), VideoPhase::Playing);
    bench.hear(1_000, "0:01");
    bench.app.key_press(egui::Key::Escape);
    wait_for(&mut bench.app, "the row again", |h| {
        h.query_by_label(LEAVE_FULL).is_none() && h.query_by_label(FULL).is_some()
    });
    assert_eq!(bench.phase(), VideoPhase::Playing);
    assert!(bench.speakers.is_playing());
    bench.app.run_steps(3);
    assert_eq!(
        focused_label(&bench.app).as_deref(),
        Some(FULL),
        "back on the button that opened it"
    );
}

/// Another page leaves a video's full screen and pauses it there.
#[test]
fn another_channel_leaves_full_screen() {
    let mut bench = Bench::open("video-full-away", history(0, false));
    bench.play();
    bench.click(FULL);
    wait_for_label(&mut bench.app, LEAVE_FULL);
    bench.hear(1_000, "0:01");
    bench.go(SPIELE);
    wait_for(&mut bench.app, "the page without full screen", |h| {
        h.query_by_label(LEAVE_FULL).is_none()
    });
    assert_eq!(bench.call.video(CLIP).phase, VideoPhase::Paused);
}

/// A spoiler shows nothing of its video, not even its first picture, until
/// its click.
#[test]
fn a_covered_spoiler_loads_no_picture() {
    let mut bench = Bench::open("video-spoiler", history(0, true));
    wait_until_idle(&mut bench.app);
    assert!(!bench.has(Role::Button, PLAY));
    assert_eq!(bench.served.asked.load(Ordering::SeqCst), 0);
    click_role(&mut bench.app, Role::Button, "Spoiler anzeigen");
    bench.wait_poster();
    assert!(bench.has(Role::Button, PLAY));
}

/// No decoder here for the video's codec: the row stays a download with
/// "Öffnen" and says that it does not play here.
#[test]
fn an_unplayable_video_keeps_open_and_says_so() {
    let mut bench = Bench::with(
        "video-unplayable",
        history(0, false),
        Devices::NoH264,
        false,
    );
    wait_for_label(&mut bench.app, NOTE);
    assert!(bench.has(Role::Link, ROW));
    assert!(bench.has(Role::Button, OPEN));
    assert!(!bench.has(Role::Button, PLAY));
    assert!(matches!(
        bench.call.video_poster(CLIP),
        Poster::Unplayable(gelabber_call::Unplayable::Codec)
    ));
}

/// A build without the media core plays no video: a plain download with
/// "Öffnen", asking for nothing.
#[test]
fn without_the_media_core_a_video_is_a_download() {
    let mut bench = Bench::with(
        "video-no-core",
        history(0, false),
        Devices::NoMediaCore,
        false,
    );
    wait_for_label(&mut bench.app, ROW);
    wait_until_idle(&mut bench.app);
    assert!(bench.has(Role::Button, OPEN));
    assert!(!bench.has(Role::Button, PLAY));
    assert!(bench.app.query_by_label(NOTE).is_none());
    assert_eq!(bench.served.asked.load(Ordering::SeqCst), 0);
}
