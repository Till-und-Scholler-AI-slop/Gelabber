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

/// In the Wohnzimmer's call, with `flags`: the microphone's control is
/// locked or not, the camera's shown or not, and push-to-talk holds
/// whatever the person chose.
#[test]
fn the_call_follows_what_the_server_allows() {
    for (flags, speak, camera, voice_activity) in [
        (&["join_voice"][..], false, false, false),
        (&["join_voice", "speak"][..], true, false, false),
        (
            &["join_voice", "speak", "camera", "voice_activity"][..],
            true,
            true,
            true,
        ),
    ] {
        let case = format!("{flags:?}");
        let _config = TempConfig::new("voice-rights");
        let api = FakeApi::start(true, move |method, path, _| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(json!({
                    "user": lena(), "csrf_token": "csrf", "operator": false,
                    "server_version": env!("CARGO_PKG_VERSION")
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

/// GEL-92: Wohnzimmer lets only Moderation speak. Lena, a member with
/// `speak` but not Moderation, joins muted, and the microphone's control
/// is locked with the list's hint; the list opened mid-call gives the
/// microphone back (still muted) as `speak` given back does, and limited
/// again takes it away.
#[test]
fn the_call_follows_who_speaks_in_the_channel() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::app::testkit::MODERATION;

    const ONLY: &str = "Nur Moderation können hier sprechen.";
    let _config = TempConfig::new("voice-talk");
    let limited = Arc::new(AtomicBool::new(true));
    let list = limited.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        if (method, path) == ("GET", "/auth/session") {
            return Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": env!("CARGO_PKG_VERSION")
            })));
        }
        let mut reply = workspace(method, path)?;
        let servers = match reply.body.as_array_mut() {
            Some(list) => list.iter_mut().collect(),
            None => vec![&mut reply.body],
        };
        let limited = list.load(Ordering::SeqCst);
        for server in servers {
            server["role"] = json!("member");
            server["permissions"] = json!(["join_voice", "speak", "voice_activity"]);
            if let Some(members) = server.get_mut("members") {
                members[0]["role"] = json!("member");
            }
            if let Some(channels) = server.get_mut("channels").and_then(|c| c.as_array_mut()) {
                for channel in channels.iter_mut().filter(|c| c["id"] == WOHNZIMMER) {
                    channel["send_limited"] = json!(limited);
                    channel["send_role_ids"] =
                        json!(if limited { vec![MODERATION] } else { vec![] });
                }
            }
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the server's channels", |h| {
        h.query_all_by_label("Wohnzimmer").next().is_some()
    });
    let app = harness.state_mut().app().unwrap();
    let (call, client) = (app.call().clone(), app.client().clone());
    call.set_state(CallState {
        status: CallStatus::Connected,
        server: Some(HOME.parse().unwrap()),
        channel: Some(WOHNZIMMER.parse::<Uuid>().unwrap()),
        push_to_talk_open: true,
        ..CallState::default()
    });
    wait_for(&mut harness, "the locked microphone", |h| {
        h.query_by_label(MUTE)
            .is_some_and(|m| m.accesskit_node().is_disabled())
    });
    let rights = call.with_state(|s| s.rights);
    assert!(!rights.speak && rights.speak_limited);
    assert!(call.with_state(|s| s.muted));
    let why = harness.get_by_label(MUTE).accesskit_node().description();
    assert_eq!(why.as_deref(), Some(ONLY));

    // The list opened mid-call: the microphone may open, still muted.
    limited.store(false, Ordering::SeqCst);
    client.refresh_server(HOME.parse().unwrap());
    wait_for(&mut harness, "the open microphone", |h| {
        h.query_by_label(MUTE)
            .is_some_and(|m| !m.accesskit_node().is_disabled())
    });
    assert!(call.with_state(|s| s.rights.speak));
    assert!(call.with_state(|s| s.muted), "stays muted until opened");
    // Lena opens it (the call's state, as the media session would).
    let mut open = call.state();
    open.muted = false;
    call.set_state(open);
    harness.run_steps(2);
    assert!(!call.with_state(|s| s.muted));

    // Limited again: muted at once, the microphone locked.
    limited.store(true, Ordering::SeqCst);
    client.refresh_server(HOME.parse().unwrap());
    wait_for(&mut harness, "the locked microphone again", |h| {
        h.query_by_label(MUTE)
            .is_some_and(|m| m.accesskit_node().is_disabled())
    });
    assert!(call.with_state(|s| s.muted));
}

/// GEL-198: in the AFK channel the owner's microphone is locked and its
/// control says why. Beside "Hierher wechseln" for another channel stands
/// the microphone the switch brings back, and a press changes only that.
#[test]
fn the_afk_channel_locks_the_microphone_until_the_call_moves_on() {
    const SOFA: &str = "00000000-0000-4000-8000-0000000000e1";
    let _config = TempConfig::new("voice-afk");
    let api = FakeApi::start(true, move |method, path, _| {
        let mut reply = workspace(method, path)?;
        let servers = match reply.body.as_array_mut() {
            Some(list) => list.iter_mut().collect(),
            None => vec![&mut reply.body],
        };
        for server in servers {
            server["afk_channel_id"] = json!(WOHNZIMMER);
            server["afk_timeout_s"] = json!(900);
            if let Some(channels) = server.get_mut("channels").and_then(|c| c.as_array_mut()) {
                let mut sofa = channels
                    .iter()
                    .find(|c| c["id"] == WOHNZIMMER)
                    .unwrap()
                    .clone();
                sofa["id"] = json!(SOFA);
                sofa["name"] = json!("Sofa");
                channels.push(sofa);
            }
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{SOFA}"));
    wait_for(&mut harness, "the room", |h| {
        h.query_by_label("Beitreten").is_some()
    });
    let call = harness.state_mut().app().unwrap().call().clone();
    call.set_state(CallState {
        status: CallStatus::Connected,
        server: Some(HOME.parse().unwrap()),
        channel: Some(WOHNZIMMER.parse::<Uuid>().unwrap()),
        ..CallState::default()
    });
    type H<'a> = egui_kittest::Harness<'a, crate::setup::Launcher>;
    let locked = |h: &H, locked: bool| {
        let mut all = h.query_all_by_label(MUTE);
        all.find(|m| m.accesskit_node().is_disabled() == locked)
            .map(|m| {
                let node = m.accesskit_node();
                (node.toggled(), node.description())
            })
    };
    wait_for(&mut harness, "both microphones", |h| {
        locked(h, true).is_some() && locked(h, false).is_some()
    });
    let why = locked(&harness, true).unwrap().1;
    assert_eq!(why.as_deref(), Some("Im AFK-Kanal kann niemand sprechen."));
    for toggled in [
        egui::accesskit::Toggled::False,
        egui::accesskit::Toggled::True,
    ] {
        assert_eq!(locked(&harness, false).unwrap().0, Some(toggled));
        assert!(call.with_state(|s| s.muted), "muted in the AFK channel");
        harness
            .query_all_by_label(MUTE)
            .find(|m| !m.accesskit_node().is_disabled())
            .unwrap()
            .click();
        harness.run_steps(4);
    }
    assert!(!call.start_muted());
}
