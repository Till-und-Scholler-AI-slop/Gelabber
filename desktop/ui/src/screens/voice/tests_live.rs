//! The drawn app in a real call, against the seeded stack
//! (web/scripts/parity) with fake media; Jonas waits in headless Chromium
//! (call.mjs) where a test needs someone to hear. Ignored by default;
//! desktop/live-tests.sh runs them after merges (e2e-extended.yml, GEL-437):
//!
//!   GELABBER_TEST_SERVER=http://127.0.0.1:5180 cargo test -p gelabber-ui \
//!     --features media --lib screens::voice::tests::live -- --ignored --test-threads=1
//!
//! Each test waits for a state of the call or a node of the app, never for
//! a stretch of wall-clock time.
//!
//! "Live gehen" needs a session without a ScreenCast portal, as CI's: on a
//! desktop, run them with `env -u DBUS_SESSION_BUS_ADDRESS -u WAYLAND_DISPLAY
//! XDG_RUNTIME_DIR=<an empty folder>`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::CallStatus;
use serde_json::Value;
use uuid::Uuid;

use crate::app::testkit::{click_now, id_of, wait_for, wait_until};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type App = Harness<'static, Launcher>;

/// This tree's web/scripts/parity, where the seed writes its fixture.
fn parity_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/scripts/parity")
}

/// The folder of the call.mjs that drives the web client the stack serves
/// (GELABBER_PARITY_CALL_DIR for the previous minor's release, as in
/// desktop/call/tests/live.rs).
fn call_dir() -> PathBuf {
    std::env::var_os("GELABBER_PARITY_CALL_DIR").map_or_else(parity_dir, PathBuf::from)
}

/// People in a voice channel through call.mjs, there once it said so;
/// ended with SIGTERM so the browsers leave cleanly.
struct People(std::process::Child);

impl People {
    fn start(channel: &str, people: &str) -> Self {
        let mut child = std::process::Command::new("node")
            .current_dir(call_dir().join("../.."))
            .arg(call_dir().join("call.mjs"))
            .env("GELABBER_PARITY_FIXTURE", parity_dir().join("fixture.json"))
            .args([channel, people])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("node call.mjs");
        let out = child.stdout.take().expect("stdout");
        let mut lines = BufReader::new(out).lines();
        loop {
            let line = lines
                .next()
                .expect("call.mjs ended before everyone was in the call")
                .expect("call.mjs output");
            eprintln!("call.mjs: {line}");
            if line.contains("in the call") {
                break;
            }
        }
        Self(child)
    }
}

impl Drop for People {
    fn drop(&mut self) {
        let _ = std::process::Command::new("kill")
            .arg(self.0.id().to_string())
            .status();
        let _ = self.0.wait();
    }
}

/// Fake media for every call of these tests, with the real screen picker
/// instead of the test pattern (for "Live gehen" without one). Set once,
/// before the first app and its threads, and left for the process: the
/// call reads them when it joins and when a Live starts.
fn fake_media() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: the first live test sets them before it builds an app,
        // so no thread of the call or the media core exists yet; the live
        // tests run one at a time (desktop/live-tests.sh).
        unsafe {
            std::env::set_var("GELABBER_FAKE_MEDIA", "1");
            std::env::set_var("GELABBER_FAKE_SCREEN", "0");
        }
    });
}

/// The seeded stack and its fixture.
struct Stack {
    base: String,
    fixture: Value,
}

impl Stack {
    fn new() -> Self {
        let base =
            std::env::var("GELABBER_TEST_SERVER").expect("GELABBER_TEST_SERVER, the seeded stack");
        // Read at run time: the seed writes it, git ignores it.
        let fixture =
            serde_json::from_slice(&std::fs::read(parity_dir().join("fixture.json")).unwrap())
                .unwrap();
        fake_media();
        Self { base, fixture }
    }

    fn id(&self, value: &Value) -> Uuid {
        value.as_str().unwrap().parse().unwrap()
    }

    fn user(&self, name: &str) -> Uuid {
        self.id(&self.fixture["users"][name]["id"])
    }

    /// The app signed in as Lena, on the page of the voice channel Sofa.
    fn lena_at_sofa(&self) -> App {
        let home = &self.fixture["servers"]["home"];
        let route = format!(
            "/s/{}/c/{}",
            home["id"].as_str().unwrap(),
            home["channels"]["Sofa"].as_str().unwrap()
        );
        let client = gelabber_client::Client::new(&self.base).expect("client");
        client
            .login_blocking(
                self.fixture["users"]["lena"]["email"].as_str().unwrap(),
                self.fixture["password"].as_str().unwrap(),
            )
            .expect("Lena signs in");
        Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_max_steps(4)
            .with_step_dt(1.0 / 60.0)
            .build_eframe(move |cc| Launcher::with_app(cc, client.clone(), Some(route.clone())))
    }
}

fn call(h: &mut App) -> gelabber_call::Call {
    h.state_mut().app().expect("the app").call().clone()
}

fn status(h: &mut App) -> CallStatus {
    call(h).state().status
}

/// The call keeps a person's volume as `f32`.
fn near(volume: Option<f64>, want: f64) -> bool {
    volume.is_some_and(|v| (v - want).abs() < 1e-6)
}

fn has_button(h: &Harness<'_, Launcher>, label: &str) -> bool {
    h.query_by_role_and_label(Role::Button, label).is_some()
}

/// Presses the button `label` once it lies still. The room keeps moving
/// (levels, speaking rings), so this does not wait for an idle app.
fn press(h: &mut App, label: &str) {
    wait_for(h, label, |h| has_button(h, label));
    click_now(h, label, |h| {
        h.query_by_role_and_label(Role::Button, label).map(id_of)
    });
}

/// "Beitreten", then the call bar of a connected call.
fn join(h: &mut App) {
    press(h, "Beitreten");
    wait_until(h, "the call to connect", |h| {
        status(h) == CallStatus::Connected
    });
    wait_for(h, "the call bar", |h| has_button(h, "Verlassen"));
}

/// "Verlassen", until the call has ended and the room offers to join.
fn leave(h: &mut App) {
    press(h, "Verlassen");
    wait_until(h, "the call to end", |h| status(h) == CallStatus::Idle);
    wait_for(h, "Beitreten again", |h| has_button(h, "Beitreten"));
}

/// "Beitreten" on the room's page goes through `Call::join` to the call
/// bar, and "Verlassen" there ends the call.
#[test]
#[ignore = "needs the seeded stack (GELABBER_TEST_SERVER); runs in e2e-extended.yml after merges (GEL-437)"]
fn joining_and_leaving_through_the_drawn_app() {
    let _config = TempConfig::new("live-join");
    let stack = Stack::new();
    let lena = stack.user("lena");
    let mut h = stack.lena_at_sofa();
    join(&mut h);
    assert!(
        call(&mut h)
            .state()
            .participants
            .iter()
            .any(|p| p.user == lena),
        "Lena is in the room"
    );
    leave(&mut h);
}

/// A person's volume and local mute, set in their tile's menu, reach the
/// media core's consumer of their voice, not only the stored values.
#[test]
#[ignore = "needs the seeded stack (GELABBER_TEST_SERVER) and call.mjs; runs in e2e-extended.yml after merges (GEL-437)"]
fn volume_and_local_mute_reach_the_voice() {
    let _config = TempConfig::new("live-volume");
    let stack = Stack::new();
    let jonas = stack.user("jonas");
    let _people = People::start("Sofa", "jonas");
    let mut h = stack.lena_at_sofa();
    join(&mut h);
    let played = |h: &mut App| call(h).voice_volume(jonas);
    wait_until(&mut h, "Jonas' voice at 100 %", |h| near(played(h), 1.0));
    // A click a quarter along the slider (0..200, 100 % in the middle) is
    // 50 %; the thumb's centre runs from 7 px in at either end. (Its arrow
    // keys lose the focus after one step, GEL-481.)
    press(&mut h, "Optionen für Jonas");
    wait_for(&mut h, "the volume slider", |h| {
        h.query_by_role_and_label(Role::Slider, "Lautstärke")
            .is_some()
    });
    let track = h
        .query_by_role_and_label(Role::Slider, "Lautstärke")
        .expect("the volume slider")
        .rect();
    let at = egui::pos2(
        track.left() + 7.0 + (track.width() - 14.0) * 0.25,
        track.center().y,
    );
    h.hover_at(at);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    wait_until(&mut h, "Jonas' voice at 50 %", |h| near(played(h), 0.5));
    let mute = |h: &mut App| {
        click_now(h, "Lokal stummschalten", |h| {
            h.query_by_role_and_label(Role::CheckBox, "Lokal stummschalten")
                .map(id_of)
        });
    };
    mute(&mut h);
    wait_until(&mut h, "Jonas muted for Lena", |h| near(played(h), 0.0));
    mute(&mut h);
    wait_until(&mut h, "Jonas at 50 % again", |h| near(played(h), 0.5));
    h.key_press(egui::Key::Escape);
    leave(&mut h);
}

/// "Live gehen" without a screen picker (no ScreenCast portal on the
/// session bus): the web's message, and no Live afterwards.
#[test]
#[ignore = "needs the seeded stack (GELABBER_TEST_SERVER) and no ScreenCast portal; runs in e2e-extended.yml after merges (GEL-437)"]
fn going_live_without_a_screen_picker_says_why() {
    let _config = TempConfig::new("live-screen");
    let stack = Stack::new();
    let mut h = stack.lena_at_sofa();
    join(&mut h);
    // The call bar's "Live gehen" opens its menu, whose entry starts it.
    press(&mut h, "Live gehen");
    wait_for(&mut h, "the Live menu", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Live gehen")
            .is_some()
    });
    click_now(&mut h, "the Live menu's entry", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Live gehen")
            .map(id_of)
    });
    // The web's text, with the core's reason after it.
    let failed = "Die Bildschirmaufnahme konnte nicht gestartet werden";
    wait_for(&mut h, "the failure", |h| {
        h.query_all(egui_kittest::kittest::By::new()).any(|n| {
            let node = n.accesskit_node();
            node.label().is_some_and(|l| l.contains(failed))
                || node.value().is_some_and(|v| v.contains(failed))
        })
    });
    assert!(!call(&mut h).state().live, "a Live after the failure");
    // The toast lies over the call bar until it is closed (GEL-480).
    press(&mut h, "Schließen");
    leave(&mut h);
}
