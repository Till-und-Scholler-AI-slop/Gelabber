//! GEL-84: the call bar and the call follow what the server lets the
//! signed-in account do in its voice channels, from the server list the
//! app loaded, through the call's state, to the controls.

use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{CallState, CallStatus};
use serde_json::json;
use uuid::Uuid;

use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, Reply, launcher, lena, wait_for, workspace};
use crate::platform::paths::testing::TempConfig;

const WOHNZIMMER: &str = "00000000-0000-4000-8000-0000000000c2";
const MUTE: &str = "Stummschalten";
const CAMERA: &str = "Kamera";
const MAY_NOT_SPEAK: &str = "Du darfst in diesem Server nicht sprechen.";

/// In the Wohnzimmer's call, with `flags` on a server of `version`: the
/// microphone's control is locked or not, the camera's shown or not, and
/// push-to-talk holds whatever the person chose. A server before v0.19, or
/// one that has not named its version, lets whoever may join do all three.
#[test]
fn the_call_follows_what_the_server_allows() {
    for (flags, version, speak, camera, voice_activity) in [
        (&["join_voice"][..], Some("0.19.0"), false, false, false),
        (
            &["join_voice", "speak"][..],
            Some("0.19.0"),
            true,
            false,
            false,
        ),
        (
            &["join_voice", "speak", "camera", "voice_activity"][..],
            Some("0.19.0"),
            true,
            true,
            true,
        ),
        (&["join_voice"][..], None, true, true, true),
    ] {
        let case = format!("{flags:?} on {version:?}");
        let _config = TempConfig::new("voice-rights");
        let api = FakeApi::start(true, move |method, path, _| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(json!({
                    "user": lena(), "csrf_token": "csrf", "operator": false,
                    "server_version": version
                })));
            }
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply.body.get_mut("permissions") {
                *list = json!(flags);
            }
            if let Some(servers) = reply.body.as_array_mut() {
                for server in servers {
                    server["permissions"] = json!(flags);
                }
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut harness, "the server's channels", |h| {
            h.query_all_by_label("Wohnzimmer").next().is_some()
        });
        let call = harness.state_mut().app().unwrap().call().clone();
        call.set_state(CallState {
            status: CallStatus::Connected,
            server: Some(HOME.parse().unwrap()),
            channel: Some(WOHNZIMMER.parse::<Uuid>().unwrap()),
            push_to_talk_open: true,
            ..CallState::default()
        });
        wait_for(&mut harness, "the call bar", |h| {
            h.query_by_label(MUTE).is_some()
        });
        harness.run_steps(2);

        let rights = call.with_state(|s| s.rights);
        assert_eq!(
            (rights.speak, rights.camera, rights.voice_activity),
            (speak, camera, voice_activity),
            "{case}"
        );
        let mic = harness.get_by_label(MUTE);
        assert_eq!(mic.accesskit_node().is_disabled(), !speak, "{case}");
        assert_eq!(call.with_state(|s| s.muted), !speak, "{case}");
        assert_eq!(harness.query_by_label(CAMERA).is_some(), camera, "{case}");
        // The person chose voice activity; the key is up.
        assert_eq!(
            call.with_state(|s| s.push_to_talk_open),
            voice_activity,
            "{case}"
        );
        assert!(!call.settings().push_to_talk, "{case}: the choice stays");
        let why = mic.accesskit_node().description();
        assert_eq!(why.as_deref(), (!speak).then_some(MAY_NOT_SPEAK), "{case}");
    }
}
