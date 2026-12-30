//! "Mitglieder" and "Gesperrt" against the stand-in API: what is done with
//! one member, and what a row says.

use std::sync::Arc;

use egui_kittest::Harness;

use super::state;
use super::testing::{Held, JONAS, KAI, Log, at, kai_member, with_jonas, with_members};
use crate::Launcher;
use crate::app::testkit::{click, click_node, click_role, id_of};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::controls;

/// A ban list row says when, by whom and why (GEL-118): a deleted
/// issuer reads as one, and a ban without a reason names none.
#[test]
fn a_ban_row_says_when_by_whom_and_why() {
    use crate::app::testkit::{FakeApi, HOME, LENA, Reply, launcher, wait_for_label};
    use egui_kittest::kittest::Queryable;
    use serde_json::json;
    let _config = TempConfig::new("ban-rows");
    let inner = with_jonas(Arc::default(), Arc::default());
    let api = FakeApi::start(true, move |method, path, body| {
        if method == "GET" && path == format!("/servers/{HOME}/bans") {
            return Some(Reply::json(json!([
                {
                    "user_id": JONAS, "name": "Jonas", "avatar_url": null,
                    "banned_by": LENA, "banned_by_name": "Lena",
                    "banned_at": "2026-01-02T12:00:00Z", "reason": "Spam im Chat"
                },
                {
                    "user_id": "00000000-0000-4000-8000-000000000043", "name": "Mia",
                    "avatar_url": null, "banned_by": null, "banned_by_name": null,
                    "banned_at": "2026-03-04T12:00:00Z", "reason": null
                }
            ])));
        }
        inner(method, path, body)
    });
    let mut harness = launcher(&api, &at("sperren"));
    wait_for_label(
        &mut harness,
        "2. Januar 2026, Gesperrt von Lena, Grund: Spam im Chat",
    );
    harness.get_by_label("4. März 2026, Gesperrt von einem gelöschten Konto");
}

/// The ban list is fetched after the ban, not beside it.
#[test]
fn a_ban_shows_in_the_ban_list() {
    use crate::app::testkit::{FakeApi, launcher, wait_for_label};
    use egui::accesskit::Role as A11y;
    let _config = TempConfig::new("ban-list");
    let api = FakeApi::start(true, with_jonas(Arc::default(), Arc::default()));
    let mut harness = launcher(&api, &at("sperren"));
    wait_for_label(&mut harness, "Niemand ist gesperrt.");
    click_role(&mut harness, A11y::Link, "Mitglieder");
    click(&mut harness, "Aktionen für Jonas");
    click_role(&mut harness, A11y::Button, "Sperren");
    wait_for_label(&mut harness, "Jonas sperren?");
    controls::answer_for_test(&harness.ctx, &format!("ban:{JONAS}"), true);
    wait_for_label(&mut harness, "Jonas wurde gesperrt");
    click_role(&mut harness, A11y::Link, "Gesperrt");
    wait_for_label(
        &mut harness,
        "2. Januar 2026, Gesperrt von einem gelöschten Konto",
    );
}

/// Wohnzimmer with Jonas, who a kick or a prune of two removes.
fn kickable(
    gone: Arc<std::sync::atomic::AtomicBool>,
) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static {
    use crate::app::testkit::{HOME, Reply};
    use serde_json::{Value, json};
    use std::sync::atomic::Ordering;
    let jonas = with_jonas(gone.clone(), Arc::default());
    move |method, path, body| {
        let base = format!("/servers/{HOME}");
        match method {
            "POST" if path == format!("{base}/kick") => {
                gone.store(true, Ordering::SeqCst);
                Some(Reply::json(Value::Null))
            }
            "GET" if path == format!("{base}/prune") => Some(Reply::json(json!({"count": 2}))),
            "POST" if path == format!("{base}/prune") => {
                assert_eq!(
                    serde_json::from_str::<Value>(body).unwrap(),
                    json!({"days": 30, "roles": false})
                );
                gone.store(true, Ordering::SeqCst);
                Some(Reply::json(json!({"count": 2})))
            }
            _ => jonas(method, path, body),
        }
    }
}

/// GEL-126: a kick names the member in a notice screen readers announce.
#[test]
fn a_kick_is_announced() {
    use crate::app::testkit::{FakeApi, launcher, wait_for_label};
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("kick-notice");
    let api = FakeApi::start(true, kickable(Arc::default()));
    let mut harness = launcher(&api, &at("mitglieder"));
    wait_for_label(&mut harness, "Aktionen für Jonas");
    click(&mut harness, "Aktionen für Jonas");
    click_role(
        &mut harness,
        egui::accesskit::Role::Button,
        "Vom Server entfernen",
    );
    wait_for_label(&mut harness, "Jonas vom Server entfernen?");
    controls::answer_for_test(&harness.ctx, &format!("kick:{JONAS}"), true);
    wait_for_label(&mut harness, "Jonas wurde entfernt");
    let live = harness
        .query_by_label("Jonas wurde entfernt")
        .unwrap()
        .accesskit_node()
        .live();
    assert_eq!(live, egui::accesskit::Live::Polite);
}

/// GEL-126: the prune dialog says how many it removes, asks, then says
/// how many it removed.
#[test]
fn a_prune_counts_asks_and_announces() {
    use crate::app::testkit::{FakeApi, HOME, click_role, launcher, wait_for_label};
    use egui::accesskit::Role as A11y;
    let _config = TempConfig::new("prune-dialog");
    let api = FakeApi::start(true, kickable(Arc::default()));
    let mut harness = launcher(&api, &at("mitglieder"));
    click_role(&mut harness, A11y::Button, "Weitere Aktionen");
    click_role(&mut harness, A11y::Button, "Inaktive entfernen");
    wait_for_label(&mut harness, "Das entfernt 2 Mitglieder.");
    assert!(api.asked(&format!(
        "GET /api/servers/{HOME}/prune?days=30&roles=false"
    )));
    click_role(&mut harness, A11y::Button, "Entfernen");
    wait_for_label(&mut harness, "2 Mitglieder entfernen?");
    controls::answer_for_test(&harness.ctx, "prune-members", true);
    wait_for_label(&mut harness, "2 Mitglieder entfernt");
    assert!(state(&harness.ctx).lock().prune.is_none());
}

/// GEL-842: once the removal runs, neither "Abbrechen" nor Esc closes
/// the dialog: it would go on, and nothing would say how it ended.
#[test]
fn the_prune_dialog_stays_until_the_removal_answered() {
    use crate::app::testkit::{FakeApi, HOME, click_role, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    let _config = TempConfig::new("prune-pending");
    let (answer, held) = std::sync::mpsc::channel::<()>();
    let held = parking_lot::Mutex::new(held);
    let inner = kickable(Arc::default());
    let api = FakeApi::start(true, move |method, path, body| {
        if (method, path) == ("POST", format!("/servers/{HOME}/prune").as_str()) {
            held.lock().recv().expect("the test lets it go");
        }
        inner(method, path, body)
    });
    let mut harness = launcher(&api, &at("mitglieder"));
    click_role(&mut harness, A11y::Button, "Weitere Aktionen");
    click_role(&mut harness, A11y::Button, "Inaktive entfernen");
    wait_for_label(&mut harness, "Das entfernt 2 Mitglieder.");
    click_role(&mut harness, A11y::Button, "Entfernen");
    wait_for_label(&mut harness, "2 Mitglieder entfernen?");
    controls::answer_for_test(&harness.ctx, "prune-members", true);
    wait_for(&mut harness, "the removal on its way", |_| {
        api.asked(&format!("POST /api/servers/{HOME}/prune"))
    });

    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(state(&harness.ctx).lock().prune.is_some(), "Esc");
    harness
        .get_by_role_and_label(A11y::Button, "Abbrechen")
        .click();
    harness.run_steps(3);
    assert!(state(&harness.ctx).lock().prune.is_some(), "Abbrechen");

    answer.send(()).expect("the answer waits");
    wait_for_label(&mut harness, "2 Mitglieder entfernt");
    assert!(state(&harness.ctx).lock().prune.is_none());
}

/// The ban question takes an optional reason, which goes with the ban
/// for the audit log (GEL-140), and how far back the member's messages
/// are deleted, none unless chosen (GEL-118).
#[test]
fn a_ban_sends_the_reason_typed_and_the_messages_chosen() {
    use crate::app::testkit::{FakeApi, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("ban-reason");
    let sent = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let inner = with_jonas(Arc::default(), Arc::default());
    let log = sent.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        if method == "POST" && path.ends_with("/ban") {
            log.lock().push(body.to_owned());
        }
        inner(method, path, body)
    });
    let mut harness = launcher(&api, &at("mitglieder"));
    wait_for_label(&mut harness, "Aktionen für Jonas");
    click(&mut harness, "Aktionen für Jonas");
    click_role(&mut harness, A11y::Button, "Sperren");
    wait_for_label(&mut harness, "Jonas sperren?");
    let field = |h: &Harness<'_, Launcher>| {
        h.query_all_by_label("Grund (optional)")
            .find(|n| n.accesskit_node().role() == A11y::TextInput)
            .map(id_of)
    };
    click_node(&mut harness, "the reason", field);
    harness
        .query_all_by_label("Grund (optional)")
        .find(|n| n.accesskit_node().role() == A11y::TextInput)
        .expect("the reason")
        .type_text("Spam");
    harness.run_steps(2);
    click(&mut harness, "Nachrichten löschen");
    click_role(&mut harness, A11y::ListBoxOption, "Letzte 24 Stunden");
    harness.run_steps(2);
    assert!(
        harness
            .query_by_role_and_label(A11y::ListBoxOption, "Keine")
            .is_none(),
        "the list closed"
    );
    click_role(&mut harness, A11y::Button, "Sperren");
    wait_for(&mut harness, "the ban", |_| !sent.lock().is_empty());
    let body: serde_json::Value = serde_json::from_str(&sent.lock()[0]).unwrap();
    assert_eq!(
        body,
        serde_json::json!({
            "user_id": JONAS, "reason": "Spam", "delete_messages_seconds": 86400
        })
    );
}

/// GEL-113: from Jonas's menu a timeout of the length chosen goes to
/// the server; while it runs, the menu offers to lift it.
#[test]
fn a_timeout_is_given_and_lifted_from_the_menu() {
    use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;
    let _config = TempConfig::new("timeout-menu");
    let sent = Arc::new(parking_lot::Mutex::new(Vec::<(String, String)>::new()));
    let until = Arc::new(parking_lot::Mutex::new(None::<String>));
    let inner = with_jonas(Arc::default(), Arc::default());
    let (log, end) = (sent.clone(), until.clone());
    let api = FakeApi::start(true, move |method, path, body| {
        let timeout = format!("/servers/{HOME}/members/{JONAS}/timeout");
        match (method, path) {
            ("GET", "/auth/session") => {
                return Some(Reply::json(json!({
                    "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                    "operator": false, "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            ("PUT", p) if p == timeout => {
                log.lock().push((method.to_owned(), body.to_owned()));
                let at = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
                *end.lock() = Some(at.clone());
                return Some(Reply::json(json!({"timeout_until": at})));
            }
            ("DELETE", p) if p == timeout => {
                log.lock().push((method.to_owned(), body.to_owned()));
                *end.lock() = None;
                return Some(Reply::status(204, serde_json::Value::Null));
            }
            _ => {}
        }
        let mut reply = inner(method, path, body)?;
        if let Some(members) = reply.body["members"].as_array_mut() {
            for m in members.iter_mut().filter(|m| m["user_id"] == JONAS) {
                m["timeout_until"] = json!(*end.lock());
            }
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &at("mitglieder"));
    wait_for_label(&mut harness, "Aktionen für Jonas");
    click(&mut harness, "Aktionen für Jonas");
    wait_for_label(&mut harness, "Auszeit …");
    assert!(harness.query_by_label("Auszeit aufheben").is_none());
    click_role(&mut harness, A11y::Button, "Auszeit …");
    wait_for_label(&mut harness, "Auszeit für Jonas");
    click_role(&mut harness, A11y::RadioButton, "1 Stunde");
    click_role(&mut harness, A11y::Button, "Auszeit geben");
    wait_for(&mut harness, "the timeout", |_| !sent.lock().is_empty());
    assert_eq!(sent.lock()[0].0, "PUT");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&sent.lock()[0].1).unwrap(),
        json!({"seconds": 3600})
    );
    // The detail read again has its end: the menu offers to lift it.
    let client = harness.state_mut().app().expect("app").client().clone();
    wait_for(&mut harness, "the end in the detail", |_| {
        client.with_state(|s| {
            s.detail(HOME.parse().unwrap()).is_some_and(|d| {
                d.members
                    .iter()
                    .any(|m| m.user_id.to_string() == JONAS && m.timeout_until.is_some())
            })
        })
    });
    click(&mut harness, "Aktionen für Jonas");
    wait_for_label(&mut harness, "Auszeit aufheben");
    click_role(&mut harness, A11y::Button, "Auszeit aufheben");
    wait_for(&mut harness, "the lift", |_| sent.lock().len() == 2);
    assert_eq!(sent.lock()[1].0, "DELETE");
}

/// GEL-91: Jonas's menu offers to reset the nickname he has in the
/// server, which goes to the server and leaves his account's name.
#[test]
fn a_nickname_is_reset_from_the_menu() {
    use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label};
    use egui::accesskit::Role as A11y;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;
    let _config = TempConfig::new("nickname-reset-menu");
    let sent = Arc::new(parking_lot::Mutex::new(Vec::<String>::new()));
    let inner = with_jonas(Arc::default(), Arc::default());
    let log = sent.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        if (method, path)
            == (
                "DELETE",
                &*format!("/servers/{HOME}/members/{JONAS}/nickname"),
            )
        {
            log.lock().push(path.to_owned());
            return Some(crate::app::testkit::Reply::status(
                204,
                serde_json::Value::Null,
            ));
        }
        let mut reply = inner(method, path, body)?;
        if let Some(members) = reply.body["members"].as_array_mut() {
            for m in members.iter_mut().filter(|m| m["user_id"] == JONAS) {
                m["nickname"] = json!(if log.lock().is_empty() {
                    Some("Jo")
                } else {
                    None
                });
            }
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &at("mitglieder"));
    wait_for_label(&mut harness, "Aktionen für Jonas");
    click(&mut harness, "Aktionen für Jonas");
    wait_for_label(&mut harness, "Spitznamen zurücksetzen");
    click_role(&mut harness, A11y::Button, "Spitznamen zurücksetzen");
    wait_for(&mut harness, "the reset", |_| sent.lock().len() == 1);
    let client = harness.state_mut().app().expect("app").client().clone();
    wait_for(&mut harness, "no nickname in the detail", |_| {
        client.with_state(|s| {
            s.detail(HOME.parse().unwrap()).is_some_and(|d| {
                d.members
                    .iter()
                    .any(|m| m.user_id.to_string() == JONAS && m.nickname.is_none())
            })
        })
    });
    click(&mut harness, "Aktionen für Jonas");
    wait_for_label(&mut harness, "Auszeit …");
    assert!(harness.query_by_label("Spitznamen zurücksetzen").is_none());
}

/// Wohnzimmer with Jonas and its gateway: Lena created it, Jonas came with
/// abc123, and Kai, once `kai` is set, through a join request. `asked`
/// counts the joins asked for.
fn with_joins(
    asked: Arc<std::sync::atomic::AtomicUsize>,
    kai: Arc<std::sync::atomic::AtomicBool>,
) -> crate::app::testkit::FakeApi {
    use crate::app::testkit::{FakeApi, HOME, LENA, Reply};
    use serde_json::json;
    use std::sync::atomic::Ordering;
    let inner = with_jonas(Arc::default(), Arc::default());
    FakeApi::with_gateway(true, move |method, path, body| match (method, path) {
        ("GET", p) if p == format!("/servers/{HOME}/members/joins") => {
            asked.fetch_add(1, Ordering::SeqCst);
            let mut list = vec![
                json!({"user_id": LENA, "via": "created",
                       "invite_code": null, "invited_by": null}),
                json!({"user_id": JONAS, "via": "invite", "invite_code": "abc123",
                       "invited_by": {"id": LENA, "name": "Lena"}}),
            ];
            if kai.load(Ordering::SeqCst) {
                list.push(json!({"user_id": KAI, "via": "request",
                                 "invite_code": null, "invited_by": null}));
            }
            Some(Reply::json(json!(list)))
        }
        // Fetched again after the join, Kai is listed.
        ("GET", p) if p == format!("/servers/{HOME}") => {
            let mut reply = inner(method, path, body)?;
            if kai.load(Ordering::SeqCst)
                && let Some(members) = reply.body["members"].as_array_mut()
            {
                members.push(kai_member());
            }
            Some(reply)
        }
        _ => inner(method, path, body),
    })
}

/// A moderator reads on each row's date how the member joined, and the page
/// asks again once someone joins (GEL-166).
#[test]
fn moderators_see_how_members_joined_and_follow_a_join() {
    use crate::app::testkit::{EPOCH, HOME, launcher, wait_for, wait_until_idle};
    use egui_kittest::kittest::{NodeT, Queryable};
    use std::sync::atomic::Ordering;
    let _config = TempConfig::new("member-joins");
    let asked = Arc::<std::sync::atomic::AtomicUsize>::default();
    let kai = Arc::<std::sync::atomic::AtomicBool>::default();
    let api = with_joins(asked.clone(), kai.clone());
    let mut harness = launcher(&api, &at("mitglieder"));
    // Each row's join date, with its exact time and the way for who asks.
    let dates = |h: &Harness<'_, Launcher>| -> Vec<String> {
        h.query_all(egui_kittest::kittest::By::new().label_contains("Beigetreten am"))
            .filter_map(|n| n.accesskit_node().description())
            .collect()
    };
    let says = |h: &Harness<'_, Launcher>, way: &str| {
        dates(h)
            .iter()
            .any(|d| d.contains(" um ") && d.ends_with(&format!("\n{way}")))
    };
    wait_for(&mut harness, "how Jonas joined", |h| {
        says(h, "Einladung abc123 von Lena") && says(h, "Hat den Server erstellt")
    });
    assert_eq!(dates(&harness).len(), 2);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    wait_for(&mut harness, "the server's topic", |_| {
        api.gateway.subscribed(HOME, None)
    });
    // A read of the server from before the join, answered after it, would
    // take Kai off the list again and ask once more.
    wait_until_idle(&mut harness);
    kai.store(true, Ordering::SeqCst);
    api.gateway.push(serde_json::json!({
        "op": "e", "t": "c", "s": HOME, "n": 1, "ep": EPOCH, "i": KAI,
        "d": {"k": "j", "member": kai_member()}
    }));
    wait_for(&mut harness, "how Kai joined", |h| {
        says(h, "Beitrittsanfrage")
    });
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

/// Each member has a row of its own, with a checkbox, badge and "…" in it
/// or not: the rows once ran into each other.
#[test]
fn the_rows_stand_one_under_the_other() {
    use crate::app::testkit::{FakeApi, launcher, wait_for_label};
    use egui_kittest::kittest::{NodeT, Queryable};
    let _config = TempConfig::new("member-rows");
    let members = with_members(Log::default(), Held::default(), |_| {});
    let api = FakeApi::start(true, members);
    let mut harness = launcher(&api, &at("mitglieder"));
    wait_for_label(&mut harness, "Aktionen für Mia");
    let tops: Vec<f32> = harness
        .query_all_by_label_contains("Beigetreten am")
        .map(|n| n.rect().top())
        .collect();
    assert_eq!(tops.len(), 4, "Lena, Jonas, Kai and Mia");
    for pair in tops.windows(2) {
        assert!((pair[1] - pair[0] - 56.0).abs() < 0.5, "{tops:?}");
    }
    let boxes = harness
        .query_all_by_label_contains(" auswählen")
        .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::CheckBox)
        .count();
    assert_eq!(boxes, 3, "all but the owner");
}
