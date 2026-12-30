//! "Rollen" and the role picker of the member rows, against the stand-in
//! API.

use std::sync::Arc;

use egui_kittest::Harness;
use uuid::Uuid;

use super::testing::{Held, JONAS, KAI, Log, MIA, at, logged, with_members, with_roles};
use crate::Launcher;
use crate::app::testkit::{click, click_node, click_now, click_role, id_of};
use crate::platform::paths::testing::TempConfig;

/// The first switch `label` of the role panel; its row and the switch in it
/// carry the same name.
fn flag<'h>(h: &'h Harness<'_, Launcher>, label: &'h str) -> Option<egui_kittest::Node<'h>> {
    use egui_kittest::kittest::Queryable;
    h.query_all_by_role_and_label(egui::accesskit::Role::Switch, label)
        .next()
}

/// Brings the switch `label` into view.
fn show_flag(h: &mut Harness<'_, Launcher>, label: &str) {
    flag(h, label).expect(label).scroll_to_me();
    h.run_steps(4);
}

/// Flips the switch `label`.
fn flip(h: &mut Harness<'_, Launcher>, label: &str) {
    show_flag(h, label);
    click_node(h, label, |h| flag(h, label).map(id_of));
}

/// The panel shows the role `name`; a group of rights can be called alike.
fn title(h: &Harness<'_, Launcher>, name: &str) {
    use egui_kittest::kittest::Queryable;
    let mut headings = h.query_all_by_role_and_label(egui::accesskit::Role::Heading, name);
    let id = egui::Id::unique("gelabber-role-title").accesskit_id();
    assert!(headings.any(|n| id_of(n) == id), "{name}");
}

/// A tab of the role's panel.
fn tab(h: &mut Harness<'_, Launcher>, label: &str) {
    click_role(h, egui::accesskit::Role::Tab, label);
    h.run_steps(4);
}

/// The Rollen list (Inhaber, the custom roles, Alle Mitglieder), the
/// first custom role's panel, a switch that saves, and a delete.
#[test]
fn the_roles_editor_saves_and_deletes() {
    use crate::app::testkit::{FakeApi, MODERATION, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("roles-editor");
    let log = Log::default();
    let api = FakeApi::start(true, with_roles(log.clone()));
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    for name in ["Inhaber", "Moderation", "Stammgäste", "Alle Mitglieder"] {
        harness.get_by_role_and_label(A11y::Button, name);
    }
    title(&harness, "Moderation");
    flip(&mut harness, "Server verwalten");
    let path = format!("/roles/{MODERATION}");
    wait_for(&mut harness, "the switch saved", |_| {
        !logged(&log, "PATCH", &path).is_empty()
    });
    let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PATCH", &path)[0]).unwrap();
    assert_eq!(
        sent,
        serde_json::json!({"permissions": [
            "manage_server", "moderate_members", "manage_messages", "mention_everyone"
        ]})
    );
    // What can be done to the whole role is in its menu.
    click_role(&mut harness, A11y::Button, "Weitere Aktionen für die Rolle");
    click_role(&mut harness, A11y::Button, "Rolle löschen");
    click_role(&mut harness, A11y::Button, "Löschen");
    wait_for(&mut harness, "the delete", |_| {
        !logged(&log, "DELETE", &path).is_empty()
    });
    // The owner's panel has nothing to change.
    click_role(&mut harness, A11y::Button, "Inhaber");
    wait_for_label(&mut harness, "Hat immer alle Rechte.");
    assert!(harness.query_all_by_role(A11y::Switch).next().is_none());
    assert!(harness.query_all_by_role(A11y::Tab).next().is_none());
}

/// GEL-82: a role's colour turns into a gradient that starts with the
/// palette's next colour, whose swatches then pick another; an icon
/// comes from the emoji picker and goes with "Symbol entfernen". Each
/// change sends the role's whole look.
#[test]
fn a_role_takes_a_gradient_and_an_icon() {
    use crate::app::testkit::{
        FakeApi, HOME, MODERATION, click_last, launcher, wait_for, wait_for_label,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("roles-look");
    let log = Log::default();
    let roles_api = with_roles(log.clone());
    let path = format!("/roles/{MODERATION}");
    // The stand-in keeps Moderation's look as the server does: `""`
    // clears, and the server's detail has it from then on.
    let kept = Arc::new(parking_lot::Mutex::new(serde_json::Map::new()));
    let api = FakeApi::start(true, {
        let path = path.clone();
        move |method, at, body| {
            let mut reply = roles_api(method, at, body)?;
            if (method, at) == ("PATCH", path.as_str()) {
                let sent: serde_json::Value = serde_json::from_str(body).ok()?;
                for (key, value) in sent.as_object()? {
                    let value = match value.as_str() {
                        Some("") => serde_json::Value::Null,
                        _ => value.clone(),
                    };
                    kept.lock().insert(key.clone(), value);
                }
                reply.body.as_object_mut()?.extend(kept.lock().clone());
            } else if (method, at) == ("GET", &format!("/servers/{HOME}")) {
                let role = reply.body["roles"][0].as_object_mut()?;
                role.extend(kept.lock().clone());
            }
            Some(reply)
        }
    });
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    tab(&mut harness, "Aussehen");
    let sent = |n: usize| -> Option<serde_json::Value> {
        let all = logged(&log, "PATCH", &path);
        all.get(n).map(|body| serde_json::from_str(body).unwrap())
    };
    let look = |color2: &str, icon: &str| serde_json::json!({"color": "blue", "color2": color2, "icon": icon});
    let violets = |h: &egui_kittest::Harness<'_, _>| {
        h.query_all_by_role_and_label(A11y::RadioButton, "Violett")
            .count()
    };
    assert_eq!(violets(&harness), 1, "one colour: its swatches alone");
    click_role(&mut harness, A11y::RadioButton, "Verlauf");
    wait_for(&mut harness, "the gradient sent", |_| sent(0).is_some());
    assert_eq!(sent(0), Some(look("green", "")));
    wait_for(&mut harness, "the second colour's swatches", |h| {
        violets(h) == 2
    });
    // The second colour's swatches come after the first colour's.
    click_last(&mut harness, A11y::RadioButton, "Violett");
    wait_for(&mut harness, "the second colour sent", |_| {
        sent(1).is_some()
    });
    assert_eq!(sent(1), Some(look("violet", "")));

    click_role(&mut harness, A11y::Button, "Symbol wählen");
    wait_for(&mut harness, "the picker", |h| {
        h.query_by_role_and_label(A11y::Button, "grinsendes Gesicht")
            .is_some()
    });
    click_role(&mut harness, A11y::Button, "grinsendes Gesicht");
    wait_for(&mut harness, "the icon sent", |_| sent(2).is_some());
    assert_eq!(sent(2), Some(look("violet", "😀")));
    click_role(&mut harness, A11y::Button, "Symbol entfernen");
    wait_for(&mut harness, "the icon gone", |_| sent(3).is_some());
    assert_eq!(sent(3), Some(look("violet", "")));

    click_role(&mut harness, A11y::RadioButton, "Einfarbig");
    wait_for(&mut harness, "one colour sent", |_| sent(4).is_some());
    assert_eq!(sent(4), Some(look("", "")));
    wait_for(&mut harness, "the second colour gone", |h| violets(h) == 1);
}

/// "Administrator" shows on every panel but "Alle Mitglieder". Switching it on asks first: cancelled it stays off,
/// confirmed it saves with the role's own flags, and it is the only right
/// left to switch (GEL-319).
#[test]
fn the_owner_switches_administrator_on_after_asking() {
    use crate::app::testkit::{
        FakeApi, MODERATION, click_last, launcher, wait_for, wait_for_label,
    };
    use egui::accesskit::{Role as A11y, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("roles-administrator");
    let log = Log::default();
    let roles_api = with_roles(log.clone());
    // The server of this version: no notice about its age covers the page.
    let api = FakeApi::start(true, move |method, path, body| {
        if (method, path) == ("GET", "/auth/session") {
            return Some(crate::app::testkit::Reply::json(serde_json::json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                "operator": false, "server_version": env!("CARGO_PKG_VERSION")
            })));
        }
        roles_api(method, path, body)
    });
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    let switch = |h: &Harness<'_, Launcher>, label: &str| {
        let node = flag(h, label).expect(label).accesskit_node();
        (node.toggled(), node.is_disabled())
    };
    // Moderation's panel has it, off; "Alle Mitglieder"'s does not.
    assert_eq!(
        switch(&harness, "Administrator"),
        (Some(Toggled::False), false)
    );
    click_role(&mut harness, A11y::Button, "Alle Mitglieder");
    wait_for(&mut harness, "the base panel", |h| {
        flag(h, "Administrator").is_none()
    });
    assert!(flag(&harness, "Server verwalten").is_some());

    click_role(&mut harness, A11y::Button, "Moderation");
    let title = "„Moderation“ zum Administrator machen?";
    let ask = |h: &mut Harness<'_, Launcher>| {
        flip(h, "Administrator");
        wait_for_label(h, title);
    };
    wait_for(&mut harness, "the role's panel", |h| {
        flag(h, "Administrator").is_some()
    });
    ask(&mut harness);
    click_last(&mut harness, A11y::Button, "Abbrechen");
    wait_for(&mut harness, "the question gone", |h| {
        h.query_by_label(title).is_none()
    });
    let path = format!("/roles/{MODERATION}");
    assert!(logged(&log, "PATCH", &path).is_empty(), "nothing sent");
    assert_eq!(switch(&harness, "Administrator").0, Some(Toggled::False));

    ask(&mut harness);
    click_last(&mut harness, A11y::Button, "Administrator geben");
    wait_for(&mut harness, "the switch saved", |_| {
        !logged(&log, "PATCH", &path).is_empty()
    });
    let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PATCH", &path)[0]).unwrap();
    assert_eq!(
        sent,
        serde_json::json!({"permissions": [
            "administrator", "moderate_members", "manage_messages", "mention_everyone"
        ]})
    );
    wait_for(&mut harness, "the other rights to go", |h| {
        flag(h, "Server verwalten").is_none()
    });
    assert_eq!(
        switch(&harness, "Administrator"),
        (Some(Toggled::True), false)
    );
}

/// "Rückgängig" shows next to "Gespeichert." after a switch, and a
/// click on it sends the switch back; then it is gone (GEL-325).
#[test]
fn undo_beside_saved_sends_the_switch_back() {
    use crate::app::testkit::{FakeApi, MODERATION, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("roles-undo");
    let log = Log::default();
    let api = FakeApi::start(true, with_roles(log.clone()));
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    flip(&mut harness, "Kanäle verwalten");
    let path = format!("/roles/{MODERATION}");
    wait_for_label(&mut harness, "Rückgängig");
    click_role(&mut harness, A11y::Button, "Rückgängig");
    wait_for(&mut harness, "the switch sent back", |_| {
        logged(&log, "PATCH", &path).len() == 2
    });
    let back: serde_json::Value = serde_json::from_str(&logged(&log, "PATCH", &path)[1]).unwrap();
    assert_eq!(
        back,
        serde_json::json!({"permissions": [
            "moderate_members", "manage_messages", "mention_everyone"
        ]})
    );
    crate::app::testkit::wait_until_idle(&mut harness);
    wait_for_label(&mut harness, "Gespeichert.");
    assert!(harness.query_by_label("Rückgängig").is_none());
}

/// Two quick switches on one role: each write settles from its own
/// answer, so the second one's failure is said and not "Gespeichert.".
/// The second is refused by what it asks for (manage_channels) and
/// answered only after the first: the two requests are on their way at
/// once and could reach the stand-in in either order (GEL-408).
#[test]
fn a_failed_second_switch_is_not_saved() {
    use crate::app::testkit::wait_for_label;
    use crate::app::testkit::{FakeApi, MODERATION, Reply, launcher, wait_for};
    let _config = TempConfig::new("roles-second-fails");
    use std::sync::atomic::{AtomicBool, Ordering};
    let log = Log::default();
    let inner = with_roles(log.clone());
    let failed = log.clone();
    let release = Arc::new(AtomicBool::new(false));
    let held = release.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        if method == "PATCH" && path.starts_with("/roles/") && body.contains("manage_channels") {
            failed
                .lock()
                .push((method.into(), path.into(), body.into()));
            while !held.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            return Some(Reply::error(403, "forbidden"));
        }
        inner(method, path, body)
    });
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    show_flag(&mut harness, "Kanäle verwalten");
    click_node(&mut harness, "Server verwalten", |h| {
        flag(h, "Server verwalten").map(id_of)
    });
    // The second while the first is on its way.
    click_now(&mut harness, "Kanäle verwalten", |h| {
        flag(h, "Kanäle verwalten").map(id_of)
    });
    let path = format!("/roles/{MODERATION}");
    wait_for(&mut harness, "both writes", |_| {
        logged(&log, "PATCH", &path).len() == 2
    });
    // The first answered, the second held: then the refusal. (This shows
    // the stand-in answered the first; the client may take it after the
    // refusal, an order the panel's own tests in roles.rs cover too.)
    wait_for(&mut harness, "the first answer", |_| api.answering() == 1);
    release.store(true, Ordering::SeqCst);
    wait_for_label(&mut harness, "Nicht gespeichert – erneut versuchen");
    // Both answers taken, in whichever order the client did.
    crate::app::testkit::wait_until_idle(&mut harness);
    // The newer write sends the whole list, the older change too: what
    // the panel's order tests in roles.rs take for granted.
    let refused = logged(&log, "PATCH", &path)
        .into_iter()
        .find(|body| body.contains("manage_channels"))
        .expect("the second write");
    assert!(refused.contains("manage_server"), "{refused}");
    // The refused switch shows the server's value again.
    use egui_kittest::kittest::NodeT;
    let channels = flag(&harness, "Kanäle verwalten").and_then(|n| n.accesskit_node().toggled());
    assert_eq!(channels, Some(egui::accesskit::Toggled::False));
}

/// The same two switches with the answers the other way round: the
/// second is refused while the first is still on its way. The first's
/// success then says nothing of the second: "Nicht gespeichert" stays
/// and the refused switch shows the server's value (GEL-408).
#[test]
fn a_refused_second_switch_is_not_saved_by_the_first_answer() {
    use crate::app::testkit::wait_for_label;
    use crate::app::testkit::{FakeApi, Reply, launcher, wait_for};
    use egui_kittest::kittest::{NodeT, Queryable};
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("roles-refused-first");
    let log = Log::default();
    let inner = with_roles(log.clone());
    let release = Arc::new(AtomicBool::new(false));
    let held = release.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        if method == "PATCH" && path.starts_with("/roles/") {
            if body.contains("manage_channels") {
                return Some(Reply::error(403, "forbidden"));
            }
            while !held.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        inner(method, path, body)
    });
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    show_flag(&mut harness, "Kanäle verwalten");
    click_node(&mut harness, "Server verwalten", |h| {
        flag(h, "Server verwalten").map(id_of)
    });
    click_now(&mut harness, "Kanäle verwalten", |h| {
        flag(h, "Kanäle verwalten").map(id_of)
    });
    // The refusal answered and shown, the first held: then the first.
    wait_for_label(&mut harness, "Nicht gespeichert – erneut versuchen");
    wait_for(&mut harness, "the first held", |_| api.answering() == 1);
    release.store(true, Ordering::SeqCst);
    crate::app::testkit::wait_until_idle(&mut harness);
    assert!(
        harness
            .query_by_label("Nicht gespeichert – erneut versuchen")
            .is_some()
    );
    assert!(harness.query_by_label("Gespeichert.").is_none());
    // The refused switch shows the server's value again; the stand-in
    // has no gateway to bring the first write's role.
    let channels = flag(&harness, "Kanäle verwalten").and_then(|n| n.accesskit_node().toggled());
    assert_eq!(channels, Some(egui::accesskit::Toggled::False));
}

/// The owner moves a role up in the list: the whole new order goes
/// to the server, highest first (GEL-317).
#[test]
fn the_owner_moves_a_role_up() {
    use crate::app::testkit::{
        FakeApi, HOME, MODERATION, STAMMGAESTE, launcher, wait_for, wait_for_label,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("role-order");
    let log = Log::default();
    let api = FakeApi::start(true, with_roles(log.clone()));
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    harness
        .get_by_role_and_label(A11y::Button, "Stammgäste")
        .hover();
    harness.run_steps(4);
    click_role(&mut harness, A11y::Button, "„Stammgäste“ nach oben");
    let path = format!("/servers/{HOME}/roles/order");
    wait_for(&mut harness, "the order sent", |_| {
        !logged(&log, "PUT", &path).is_empty()
    });
    let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PUT", &path)[0]).unwrap();
    assert_eq!(
        sent,
        serde_json::json!({"role_ids": [STAMMGAESTE, MODERATION]})
    );
}

/// A role dragged over another takes its place, on the screen while it is
/// held and at the server once it is let go.
#[test]
fn a_dragged_role_takes_the_place_it_is_dropped_on() {
    use crate::app::testkit::{
        FakeApi, HOME, MODERATION, STAMMGAESTE, launcher, wait_for, wait_for_label, wait_until_idle,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("role-drag");
    let log = Log::default();
    let api = FakeApi::start(true, with_roles(log.clone()));
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    wait_until_idle(&mut harness);
    let place =
        |h: &Harness<'_, Launcher>, name: &str| h.get_by_role_and_label(A11y::Button, name).rect();
    let (above, below) = (place(&harness, "Moderation"), place(&harness, "Stammgäste"));
    let press = |h: &mut Harness<'_, Launcher>, pos, pressed| {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    };
    let from = below.left_center() + egui::vec2(60.0, 0.0);
    let to = above.left_center() + egui::vec2(60.0, 0.0);
    harness.hover_at(from);
    harness.step();
    press(&mut harness, from, true);
    for t in [0.3, 0.6, 1.0] {
        harness.hover_at(from.lerp(to, t));
        harness.step();
    }
    harness.run_steps(30);
    assert_eq!(place(&harness, "Moderation").top(), below.top());
    let path = format!("/servers/{HOME}/roles/order");
    assert!(logged(&log, "PUT", &path).is_empty(), "still held");
    press(&mut harness, to, false);
    wait_for(&mut harness, "the order sent", |_| {
        !logged(&log, "PUT", &path).is_empty()
    });
    let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PUT", &path)[0]).unwrap();
    assert_eq!(
        sent,
        serde_json::json!({"role_ids": [STAMMGAESTE, MODERATION]})
    );
}

/// The role the page opens with stays open when another becomes the first.
#[test]
fn the_shown_role_stays_when_the_order_changes() {
    use crate::app::testkit::{FakeApi, launcher, wait_for_label, wait_until_idle};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("role-stays");
    let api = FakeApi::start(true, with_roles(Log::default()));
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    title(&harness, "Moderation");
    harness
        .get_by_role_and_label(A11y::Button, "Stammgäste")
        .hover();
    harness.run_steps(4);
    click_role(&mut harness, A11y::Button, "„Stammgäste“ nach oben");
    wait_until_idle(&mut harness);
    title(&harness, "Moderation");
}

/// What a role adds is said in words that lead to the switch.
#[test]
fn the_words_of_a_role_lead_to_their_switches() {
    use crate::app::testkit::{
        FakeApi, focused_label, launcher, wait_for, wait_for_label, wait_until_idle,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("role-words");
    let api = FakeApi::start(true, with_roles(Log::default()));
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Kann zusätzlich:");
    click_role(&mut harness, A11y::Link, "Mitglieder moderieren");
    wait_for(&mut harness, "the switch's focus", |h| {
        focused_label(h).as_deref() == Some("Mitglieder moderieren")
    });
    // The list scrolls there.
    wait_until_idle(&mut harness);
    let window = harness.ctx.content_rect();
    let switch = harness.get_by(|n| n.is_focused()).rect();
    assert!(window.contains_rect(switch), "{switch:?}");
    // The list beside it did not move.
    harness.get_by_role_and_label(A11y::Button, "Neue Rolle");
}

/// Lena moderates Jonas's server through Moderation, which also
/// manages it: she reaches only what ranks below Moderation. Kai holds
/// Moderation too, Mia no role (GEL-317).
#[test]
fn a_moderator_reaches_only_what_ranks_below() {
    use crate::app::testkit::{FakeApi, HOME, MODERATION, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;
    let _config = TempConfig::new("role-ranks");
    let inner = with_roles(Log::default());
    let rights = json!([
        "manage_server",
        "moderate_members",
        "manage_messages",
        "mention_everyone"
    ]);
    let api = FakeApi::start(true, move |method, path, body| {
        let mut reply = inner(method, path, body)?;
        let server = if path == "/servers" {
            &mut reply.body[0]
        } else if path == format!("/servers/{HOME}") {
            &mut reply.body
        } else {
            return Some(reply);
        };
        server["owner_id"] = json!(JONAS);
        server["role"] = json!("member");
        server["permissions"] = rights.clone();
        if let Some(roles) = server["roles"].as_array_mut() {
            roles[0]["permissions"] = rights.clone();
        }
        if let Some(members) = server["members"].as_array_mut() {
            let lena = members[0].clone();
            members.clear();
            for (id, name, role, ids) in [
                (
                    crate::app::testkit::LENA,
                    "Lena",
                    "member",
                    json!([MODERATION]),
                ),
                (JONAS, "Jonas", "owner", json!([])),
                (
                    "00000000-0000-4000-8000-000000000043",
                    "Kai",
                    "member",
                    json!([MODERATION]),
                ),
                (
                    "00000000-0000-4000-8000-000000000044",
                    "Mia",
                    "member",
                    json!([]),
                ),
            ] {
                let mut m = lena.clone();
                m["user_id"] = json!(id);
                m["name"] = json!(name);
                m["role"] = json!(role);
                m["role_ids"] = ids;
                members.push(m);
            }
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &at("mitglieder"));
    wait_for_label(&mut harness, "Aktionen für Mia");
    for (name, below) in [
        ("Jonas", false),
        ("Kai", false),
        ("Lena", false),
        ("Mia", true),
    ] {
        click(&mut harness, &format!("Aktionen für {name}"));
        wait_for_label(&mut harness, &format!("Nachrichten von {name}"));
        for action in ["Auszeit …", "Vom Server entfernen", "Sperren"] {
            let offered = harness
                .query_by_role_and_label(A11y::Button, action)
                .is_some();
            assert_eq!(offered, below, "{action}: {name}");
        }
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the menu to close", |h| {
            h.query_by_label(&format!("Nachrichten von {name}"))
                .is_none()
        });
    }
    click_role(&mut harness, A11y::Link, "Rollen");
    harness.run_steps(4);
    // No row Lena may move: Stammgäste is last, and over it is her own.
    assert!(harness.query_by_label("„Stammgäste“ nach oben").is_none());
    click_role(&mut harness, A11y::Button, "Moderation");
    wait_for_label(&mut harness, "Nur höhere Rollen können sie ändern.");
    // Pressing "Rolle löschen" says why instead of asking.
    click_role(&mut harness, A11y::Button, "Weitere Aktionen für die Rolle");
    click_role(&mut harness, A11y::Button, "Rolle löschen");
    wait_for(&mut harness, "the reason, again at the foot", |h| {
        h.query_all_by_label("Nur höhere Rollen können sie ändern.")
            .count()
            == 2
    });
    assert!(harness.query_by_label("Löschen").is_none());
    click_role(&mut harness, A11y::Button, "Stammgäste");
    let why = |h: &Harness<'_, Launcher>, label: &str| {
        flag(h, label).and_then(|n| n.accesskit_node().description())
    };
    wait_for(&mut harness, "the notes", |h| {
        why(h, "Kanäle verwalten").as_deref() == Some("Hast du selbst nicht")
    });
    let disabled = |h: &Harness<'_, Launcher>, label: &str| {
        flag(h, label).expect(label).accesskit_node().is_disabled()
    };
    assert!(disabled(&harness, "Kanäle verwalten"), "not held");
    assert!(!disabled(&harness, "Mitglieder moderieren"), "held");
    // Only the owner switches "Administrator" (GEL-319).
    assert!(disabled(&harness, "Administrator"), "the owner's alone");
    assert_eq!(
        why(&harness, "Administrator").as_deref(),
        Some("Nur der Inhaber")
    );
}

/// The "+" on a member row lists the roles; a checkbox saves the
/// member's roles at once and the list stays open.
#[test]
fn the_role_picker_saves_a_members_roles() {
    use crate::app::testkit::{FakeApi, HOME, STAMMGAESTE, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("role-picker");
    let log = Log::default();
    let api = FakeApi::start(true, with_roles(log.clone()));
    let mut harness = launcher(&api, &at("mitglieder"));
    wait_for_label(&mut harness, "Rollen für Jonas");
    click(&mut harness, "Rollen für Jonas");
    wait_for_label(&mut harness, "Rollen verwalten");
    click_role(&mut harness, A11y::CheckBox, "Stammgäste");
    let path = format!("/servers/{HOME}/members/{JONAS}/roles");
    wait_for(&mut harness, "the roles saved", |_| {
        !logged(&log, "PUT", &path).is_empty()
    });
    let sent: serde_json::Value = serde_json::from_str(&logged(&log, "PUT", &path)[0]).unwrap();
    assert_eq!(sent, serde_json::json!({"role_ids": [STAMMGAESTE]}));
    harness.run_steps(4);
    click(&mut harness, "Rollen verwalten");
    harness.run_steps(4);
    assert!(harness.query_by_label("Rollen verwalten").is_none());
}

/// The custom role's Mitglieder tab (GEL-88): the members it offers
/// are chosen together and added in one write; a holder's remove sends
/// one write of its own.
#[test]
fn the_members_tab_adds_several_at_once_and_removes_one() {
    use crate::app::testkit::{FakeApi, MODERATION, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("role-members");
    let log = Log::default();
    let api = FakeApi::start(true, with_members(log.clone(), Held::default(), |_| {}));
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    click_role(&mut harness, A11y::Tab, "Mitglieder (0)");
    wait_for_label(&mut harness, "Noch niemand.");
    click_role(&mut harness, A11y::Button, "Mitglieder hinzufügen");
    // The owner is never offered; the search narrows the list.
    wait_for(&mut harness, "the members offered", |h| {
        h.query_by_role_and_label(A11y::CheckBox, "Kai").is_some()
    });
    assert!(
        harness
            .query_by_role_and_label(A11y::CheckBox, "Lena")
            .is_none()
    );
    // The list's own search, not the member list's (GEL-166) of the
    // same name.
    let own =
        crate::widgets::field::field_id(("role-add-search", MODERATION.parse::<Uuid>().unwrap()))
            .accesskit_id();
    let search = |h: &Harness<'_, Launcher>| {
        h.query_all_by_label("Mitglieder suchen")
            .map(id_of)
            .find(|id| *id == own)
    };
    click_node(&mut harness, "the search", search);
    harness
        .query_all_by_label("Mitglieder suchen")
        .find(|n| id_of(*n) == own)
        .expect("the search")
        .type_text("a");
    harness.run_steps(2);
    // Jonas, Kai and Mia hold an "a"; nobody holds an "x".
    click_role(&mut harness, A11y::CheckBox, "Jonas");
    click_role(&mut harness, A11y::CheckBox, "Mia");
    click_role(&mut harness, A11y::Button, "2 hinzufügen");
    let path = format!("/roles/{MODERATION}/members");
    wait_for(&mut harness, "the write", |_| {
        !logged(&log, "POST", &path).is_empty()
    });
    let sent: serde_json::Value = serde_json::from_str(&logged(&log, "POST", &path)[0]).unwrap();
    assert_eq!(sent, serde_json::json!({"add": [JONAS, MIA], "remove": []}));
    wait_for_label(&mut harness, "Mitglieder (2)");
    click_role(&mut harness, A11y::Button, "Mia entfernen");
    wait_for(&mut harness, "the removal", |_| {
        logged(&log, "POST", &path).len() == 2
    });
    let sent: serde_json::Value = serde_json::from_str(&logged(&log, "POST", &path)[1]).unwrap();
    assert_eq!(sent, serde_json::json!({"add": [], "remove": [MIA]}));
    wait_for_label(&mut harness, "Mitglieder (1)");
    assert!(harness.query_by_label("Jonas entfernen").is_some());
    assert!(harness.query_by_label("Mia entfernen").is_none());
}

/// Lena manages Jonas's server through Moderation, which ranks over
/// Stammgäste and Gäste. She does not outrank Moderation: its tab is
/// off. Stammgäste alone gives her `manage_server`: she can take it
/// from Kai, not from herself. Gäste carries a flag she lacks: she
/// cannot give it, but can take it (GEL-88).
#[test]
fn the_members_tab_follows_the_ranks_and_the_flags_held() {
    use crate::app::testkit::{
        FakeApi, LENA, MODERATION, STAMMGAESTE, launcher, wait_for, wait_for_label,
    };
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;
    let _config = TempConfig::new("role-members-locks");
    const GAESTE: &str = "00000000-0000-4000-8000-0000000000d3";
    let held = Held::default();
    {
        let mut held = held.lock();
        held.insert(LENA.into(), vec![MODERATION.into(), STAMMGAESTE.into()]);
        held.insert(KAI.into(), vec![MODERATION.into(), STAMMGAESTE.into()]);
        held.insert(MIA.into(), vec![GAESTE.into()]);
    }
    let api = FakeApi::start(
        true,
        with_members(Log::default(), held, |server| {
            let rights = json!(["manage_server", "moderate_members"]);
            server["owner_id"] = json!(JONAS);
            server["role"] = json!("member");
            server["permissions"] = rights;
            if let Some(roles) = server["roles"].as_array_mut() {
                roles[0]["permissions"] = json!(["moderate_members"]);
                roles[1]["permissions"] = json!(["manage_server"]);
                let mut guests = roles[1].clone();
                guests["id"] = json!(GAESTE);
                guests["name"] = json!("Gäste");
                guests["position"] = json!(2);
                guests["permissions"] = json!(["send_files"]);
                roles.push(guests);
            }
            if let Some(members) = server["members"].as_array_mut() {
                for m in members {
                    m["role"] = json!(if m["user_id"] == JONAS {
                        "owner"
                    } else {
                        "member"
                    });
                }
            }
        }),
    );
    let mut harness = launcher(&api, &at("rollen"));
    wait_for_label(&mut harness, "Neue Rolle");
    let disabled = |h: &Harness<'_, Launcher>, label: &str| {
        h.query_by_role_and_label(A11y::Button, label)
            .unwrap_or_else(|| panic!("{label}"))
            .accesskit_node()
            .is_disabled()
    };
    click_role(&mut harness, A11y::Tab, "Mitglieder (2)");
    wait_for_label(&mut harness, "Kai entfernen");
    assert!(disabled(&harness, "Mitglieder hinzufügen"), "Moderation");
    assert!(disabled(&harness, "Kai entfernen"), "Moderation");
    click_role(&mut harness, A11y::Button, "Stammgäste");
    // Kai holds Moderation too: his remove is on only on Stammgäste.
    wait_for(&mut harness, "Stammgäste's members", |h| {
        !disabled(h, "Kai entfernen")
    });
    assert!(!disabled(&harness, "Mitglieder hinzufügen"), "Stammgäste");
    assert!(
        disabled(&harness, "Lena entfernen"),
        "her own manage_server"
    );
    click_role(&mut harness, A11y::Button, "Gäste");
    wait_for_label(&mut harness, "Mia entfernen");
    assert!(
        disabled(&harness, "Mitglieder hinzufügen"),
        "a flag she lacks"
    );
    assert!(harness.query_by_label("Hast du selbst nicht").is_some());
    assert!(
        !disabled(&harness, "Mia entfernen"),
        "taking it needs no flag"
    );
}

/// From 8 roles on, the picker has a search: it narrows the roles by
/// name, ignoring case, and says when none is left (GEL-88).
#[test]
fn the_role_picker_searches_from_eight_roles() {
    use crate::app::testkit::{FakeApi, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;
    let _config = TempConfig::new("role-picker-search");
    let api = FakeApi::start(
        true,
        with_members(Log::default(), Held::default(), |server| {
            if let Some(roles) = server["roles"].as_array_mut() {
                let template = roles[1].clone();
                for n in 0..6 {
                    let mut role = template.clone();
                    role["id"] = json!(format!("00000000-0000-4000-8000-0000000000e{n}"));
                    role["name"] = json!(format!("Team {n}"));
                    role["position"] = json!(2 + n);
                    roles.push(role);
                }
            }
        }),
    );
    let mut harness = launcher(&api, &at("mitglieder"));
    wait_for_label(&mut harness, "Rollen für Jonas");
    click(&mut harness, "Rollen für Jonas");
    wait_for_label(&mut harness, "Rollen verwalten");
    let search = |h: &Harness<'_, Launcher>| {
        h.query_all_by_label("Rollen suchen")
            .find(|n| n.accesskit_node().role() == A11y::TextInput)
            .map(id_of)
    };
    // The picker's boxes; the rows' own select their member (GEL-121).
    let roles = |h: &Harness<'_, Launcher>| {
        h.query_all_by_role(A11y::CheckBox)
            .filter(|n| {
                !n.accesskit_node()
                    .label()
                    .is_some_and(|l| l.ends_with(" auswählen"))
            })
            .count()
    };
    assert_eq!(roles(&harness), 8);
    click_node(&mut harness, "the search", search);
    let typed = |h: &mut Harness<'_, Launcher>, text: &str| {
        h.query_all_by_label("Rollen suchen")
            .find(|n| n.accesskit_node().role() == A11y::TextInput)
            .expect("the search")
            .type_text(text);
        h.run_steps(2);
    };
    typed(&mut harness, "STAMM");
    wait_for(&mut harness, "one role left", |h| roles(h) == 1);
    assert!(
        harness
            .query_by_role_and_label(A11y::CheckBox, "Stammgäste")
            .is_some()
    );
    typed(&mut harness, "x");
    wait_for_label(&mut harness, "Keine Rolle gefunden.");
    assert_eq!(roles(&harness), 0);
}
