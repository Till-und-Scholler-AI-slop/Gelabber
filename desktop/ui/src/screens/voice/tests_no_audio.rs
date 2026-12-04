//! "Beitreten" on a machine without an audio device (GEL-505): the call is
//! refused with a message and the app keeps running. libwebrtc ended the
//! process when its audio device module could not start.
//!
//! The test runs itself again in a child process that sees no sound server
//! and no ALSA device, so it does not depend on the machine and touches no
//! other test's environment. A child that aborts fails the test.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use gelabber_call::CallStatus;

use crate::app::testkit::{FakeApi, HOME, click_role, launcher, wait_for, wait_until, workspace};
use crate::platform::paths::testing::TempConfig;

/// Set in the child process, which runs the test's body.
const CHILD: &str = "GELABBER_TEST_NO_AUDIO_DEVICE";
/// The voice channel Wohnzimmer of [`workspace`].
const VOICE: &str = "00000000-0000-4000-8000-0000000000c2";

/// Runs `test` (this module's test of that name) in a child process
/// without audio devices; true in that child, where the body runs.
fn in_child_without_audio(test: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let empty = std::env::temp_dir().join(format!("gelabber-no-audio-{}", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let module = module_path!()
        .split_once("::")
        .map_or(module_path!(), |(_, rest)| rest);
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::{test}"), "--nocapture"])
        .args(["--test-threads", "1"])
        .env(CHILD, "1")
        // The real audio device module, not the tests' dummy one.
        .env_remove("GELABBER_FAKE_MEDIA")
        // No PulseAudio or PipeWire server, no ALSA device (the issue's
        // recipe, as on a CI runner).
        .env("PULSE_SERVER", empty.join("no-pulse-server"))
        .env("PULSE_RUNTIME_PATH", &empty)
        .env("XDG_RUNTIME_DIR", &empty)
        .env("PIPEWIRE_RUNTIME_DIR", &empty)
        .env("PIPEWIRE_REMOTE", "no-pipewire")
        .env("ALSA_CONFIG_PATH", "/dev/null")
        .output()
        .expect("the test binary runs again");
    let _ = std::fs::remove_dir_all(&empty);
    let stdout = String::from_utf8_lossy(&out.stdout);
    eprintln!("{stdout}{}", String::from_utf8_lossy(&out.stderr));
    assert!(
        out.status.success(),
        "joining without an audio device ended the test process: {}",
        out.status
    );
    // A renamed or moved test would match nothing and pass empty.
    assert!(
        stdout.contains("test result: ok. 1 passed"),
        "the child ran no test named {test}"
    );
    false
}

#[test]
fn joining_without_an_audio_device_refuses_the_call_and_keeps_the_app() {
    if !in_child_without_audio("joining_without_an_audio_device_refuses_the_call_and_keeps_the_app")
    {
        return;
    }
    let _config = TempConfig::new("join-without-audio");
    let api = FakeApi::start(true, |method, path, _| workspace(method, path));
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{VOICE}"));
    click_role(&mut h, Role::Button, "Beitreten");
    let refused = gelabber_i18n::call::no_audio_device();
    wait_until(&mut h, "the call to be refused", |h| {
        let call = h.state_mut().app().expect("the app").call().clone();
        call.state().status == CallStatus::Failed(refused.into())
    });
    // The page says why, and offers to join again.
    wait_for(&mut h, "the message", |h| {
        h.query_by_label_contains("Kein Audiogerät konnte geöffnet werden")
            .is_some()
    });
    wait_for(&mut h, "Beitreten again", |h| {
        h.query_by_role_and_label(Role::Button, "Beitreten")
            .is_some()
    });
}
