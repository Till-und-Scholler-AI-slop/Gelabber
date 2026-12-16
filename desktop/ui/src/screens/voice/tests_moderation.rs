//! GEL-145: voice moderation in the running app against the stand-in API:
//! the participant menu's entries only for a moderator who ranks above
//! the person, their requests, and the own call under a moderator's mute,
//! deafen, disconnect and move.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{CallState, CallStatus};
use parking_lot::Mutex;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::app::testkit::{
    FakeApi, HOME, LENA, MODERATION, Reply, click_last, click_role, launcher, wait_for,
    wait_for_label, wait_until, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

/// The voice channel "Wohnzimmer" of the stand-in's server, and "Kino"
/// beside it.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const KINO: &str = "00000000-0000-4000-8000-0000000000c5";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const MIRA: &str = "00000000-0000-4000-8000-0000000000b8";
const OLE: &str = "00000000-0000-4000-8000-0000000000f1";
const MUTE: &str = "Stummschalten";
const DEAFEN: &str = "Taubschalten";
const MODERATOR_MUTED: &str = "Von einem Moderator stummgeschaltet";
const MODERATOR_DEAFENED: &str = "Von einem Moderator taub geschaltet";

/// Wohnzimmer owned by Ole, with Kino beside its voice channel, on a
/// server of `version`. Lena and Mira hold Moderation, Jonas no role; Lena
/// may moderate members. The voice routes answer and write
/// `METHOD path body` into `seen`.
fn moderated(seen: Arc<Mutex<Vec<String>>>, version: &'static str) -> FakeApi {
    FakeApi::with_gateway(true, move |method, path, body| {
        if (method, path) == ("GET", "/auth/session") {
            return Some(Reply::json(json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                "operator": false, "server_version": version
            })));
        }
        if path.starts_with(&format!("/servers/{HOME}/voice/")) {
            seen.lock().push(format!("{method} {path} {body}"));
            return Some(match (method, path.contains("/destinations")) {
                ("GET", true) => Reply::json(json!({"channel_ids": [LOUNGE, KINO]})),
                _ if path.ends_with("/mute") => {
                    Reply::json(json!({"muted": true, "deafened": false}))
                }
                _ => Reply::json(Value::Null),
            });
        }
        let mut reply = workspace(method, path)?;
        let servers = match reply.body.as_array_mut() {
            Some(list) => list.iter_mut().collect(),
            None => vec![&mut reply.body],
        };
        for server in servers {
            server["owner_id"] = json!(OLE);
            server["role"] = json!("member");
            server["permissions"] = json!(["join_voice", "speak", "moderate_members"]);
            if let Some(channels) = server.get_mut("channels").and_then(|c| c.as_array_mut()) {
                let mut kino = channels[1].clone();
                kino["id"] = json!(KINO);
                kino["name"] = json!("Kino");
                channels.push(kino);
            }
            if server.get("members").is_some() {
                let member = |id: &str, name: &str, roles: Value| {
                    json!({
                        "user_id": id, "name": name, "avatar_url": null,
                        "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null,
                        "role": "member", "role_ids": roles
                    })
                };
                server["members"] = json!([
                    member(LENA, "Lena", json!([MODERATION])),
                    member(JONAS, "Jonas", json!([])),
                    member(MIRA, "Mira", json!([MODERATION])),
                    member(OLE, "Ole", json!([])),
                ]);
            }
        }
        Some(reply)
    })
}

/// A moderator's menu on Jonas, who ranks below her: mute for everyone
/// (its request), "Verschieben nach …" lists the other channels and moves
/// there, "Trennen" disconnects. Mira ranks as high as Lena: her menu
/// has no moderation, and Lena's own tile has no menu at all.
#[test]
fn a_moderator_mutes_moves_and_disconnects_from_the_participant_menu() {
    let _config = TempConfig::new("voice-moderation-menu");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let api = moderated(seen.clone(), "0.20.0");
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    wait_for_label(&mut h, "Beitreten");
    api.gateway.push(json!({
        "op": "sig", "t": "r", "s": HOME,
        "snap": [{"u": JONAS, "c": LOUNGE}, {"u": MIRA, "c": LOUNGE}, {"u": LENA, "c": LOUNGE}]
    }));
    wait_for_label(&mut h, "Optionen für Jonas");
    assert!(
        h.query_by_label("Optionen für Lena").is_none(),
        "not on oneself"
    );

    click_role(&mut h, Role::Button, "Optionen für Mira");
    wait_for_label(&mut h, "Profil ansehen");
    for entry in ["Trennen", "Für alle stummschalten", "Verschieben nach …"] {
        assert!(
            h.query_by_label(entry).is_none(),
            "{entry} on the same rank"
        );
    }
    h.key_press(egui::Key::Escape);
    wait_for(&mut h, "Mira's menu to close", |h| {
        h.query_by_label("Profil ansehen").is_none()
    });

    let menu = |h: &mut _| {
        click_role(h, Role::Button, "Optionen für Jonas");
        wait_for_label(h, "Trennen");
    };
    menu(&mut h);
    assert!(h.query_by_label("Für alle taub schalten").is_some());
    click_role(&mut h, Role::Button, "Für alle stummschalten");
    let jonas = format!(r#""user_id":"{JONAS}""#);
    wait_until(&mut h, "the mute", |_| {
        seen.lock().iter().any(|r| {
            r.starts_with(&format!("POST /servers/{HOME}/voice/mute"))
                && r.contains(r#""muted":true"#)
                && r.contains(&jonas)
        })
    });

    menu(&mut h);
    // The room Jonas sits in is no way to go.
    let lounges = h.query_all_by_label("Wohnzimmer").count();
    click_role(&mut h, Role::Button, "Verschieben nach …");
    wait_for(&mut h, "the channels", |h| {
        h.query_all_by_label("Kino").count() > 1
    });
    assert_eq!(h.query_all_by_label("Wohnzimmer").count(), lounges);
    click_last(&mut h, Role::Button, "Kino");
    wait_until(&mut h, "the move", |_| {
        seen.lock().iter().any(|r| {
            r.starts_with(&format!("POST /servers/{HOME}/voice/move"))
                && r.contains(&format!(r#""channel_id":"{KINO}""#))
                && r.contains(&jonas)
        })
    });

    menu(&mut h);
    click_role(&mut h, Role::Button, "Trennen");
    wait_until(&mut h, "the disconnect", |_| {
        seen.lock().iter().any(|r| {
            r.starts_with(&format!("POST /servers/{HOME}/voice/disconnect")) && r.contains(&jonas)
        })
    });
}

/// A v0.19 server has no voice moderation routes: the moderator's menu on
/// Jonas shows none of its entries, which would each answer `404`.
#[test]
fn a_v0_19_server_offers_no_voice_moderation() {
    let _config = TempConfig::new("voice-moderation-v019");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let api = moderated(seen.clone(), "0.19.0");
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    wait_for_label(&mut h, "Beitreten");
    api.gateway.push(json!({
        "op": "sig", "t": "r", "s": HOME,
        "snap": [{"u": JONAS, "c": LOUNGE}, {"u": LENA, "c": LOUNGE}]
    }));
    wait_for_label(&mut h, "Optionen für Jonas");
    click_role(&mut h, Role::Button, "Optionen für Jonas");
    wait_for_label(&mut h, "Profil ansehen");
    for entry in [
        "Trennen",
        "Für alle stummschalten",
        "Für alle taub schalten",
        "Verschieben nach …",
    ] {
        assert!(h.query_by_label(entry).is_none(), "{entry} on v0.19");
    }
    assert!(seen.lock().is_empty(), "{:?}", seen.lock());
}

/// Lena in the Wohnzimmer's call: a moderator's mute locks the microphone
/// and says why, lifted it opens again; a deafen locks the headset. A
/// move joins Kino with a notice, a disconnect ends the call with one.
#[test]
fn the_own_call_follows_a_moderators_mute_deafen_move_and_disconnect() {
    let _config = TempConfig::new("voice-moderation-self");
    let api = moderated(Arc::default(), "0.20.0");
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    wait_for_label(&mut h, "Beitreten");
    let app = h.state_mut().app().expect("the app");
    let (call, client) = (app.call().clone(), app.client().clone());
    call.count_joins_only();
    let (home, lounge, kino): (Uuid, Uuid, Uuid) = (
        HOME.parse().unwrap(),
        LOUNGE.parse().unwrap(),
        KINO.parse().unwrap(),
    );
    let in_lounge = |h: &mut _| {
        client.voice_join(home, lounge);
        call.set_state(CallState {
            status: CallStatus::Connected,
            server: Some(home),
            channel: Some(lounge),
            push_to_talk_open: true,
            ..CallState::default()
        });
        wait_for(h, "the call bar", |h| h.query_by_label(MUTE).is_some());
    };
    let flag = |t: &str, on: bool| json!({"op": "sig", "t": t, "s": HOME, "c": LOUNGE, "u": LENA, "on": on});
    let locked = |h: &Harness<'_, Launcher>, label: &str| {
        h.query_by_label(label)
            .filter(|n| n.accesskit_node().is_disabled())
            .and_then(|n| n.accesskit_node().description())
    };
    in_lounge(&mut h);

    api.gateway.push(flag("sm", true));
    wait_for(&mut h, "the locked microphone", |h| {
        locked(h, MUTE).as_deref() == Some(MODERATOR_MUTED)
    });
    assert!(call.with_state(|s| s.mic_closed() && !s.muted));
    api.gateway.push(flag("sm", false));
    wait_for(&mut h, "the open microphone", |h| locked(h, MUTE).is_none());
    assert!(!call.with_state(|s| s.mic_closed()), "the own choice again");
    api.gateway.push(flag("sd", true));
    wait_for(&mut h, "the locked headset", |h| {
        locked(h, DEAFEN).as_deref() == Some(MODERATOR_DEAFENED)
    });

    api.gateway
        .push(json!({"op": "vr", "s": HOME, "c": LOUNGE, "to": KINO}));
    wait_until(&mut h, "the join in Kino", |_| {
        call.last_join() == Some((home, kino, false))
    });
    wait_for_label(&mut h, "Ein Moderator hat dich nach Kino verschoben.");

    in_lounge(&mut h);
    api.gateway
        .push(json!({"op": "vr", "s": HOME, "c": LOUNGE}));
    wait_until(&mut h, "the call to end", |_| {
        call.with_state(|s| s.channel.is_none())
    });
    wait_for_label(&mut h, "Ein Moderator hat dich von Wohnzimmer getrennt.");
    assert_eq!(call.join_attempts(), 1, "no join after a disconnect");
}
