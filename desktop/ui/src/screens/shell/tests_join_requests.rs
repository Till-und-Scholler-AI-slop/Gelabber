//! Requests to join a server, for those who answer them (GEL-146): the
//! number on the server's tile, in its menu and on its overview, and the
//! queue in the server settings.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, Reply, click_last, click_role, launcher, lena, member_workspace, query,
    wait_for, wait_for_label, wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type Harness<'a> = egui_kittest::Harness<'a, crate::Launcher>;
/// Writes with their bodies.
type Sent = Arc<Mutex<Vec<(String, Value)>>>;

const KAI: &str = "00000000-0000-4000-8000-000000000044";
const MIA: &str = "00000000-0000-4000-8000-000000000045";
const NOAH: &str = "00000000-0000-4000-8000-000000000046";
const DM: &str = "00000000-0000-4000-8000-0000000000d1";

fn settings() -> String {
    format!("/s/{HOME}/settings#server-settings-beitrittsanfragen")
}

fn count(n: u32) -> Value {
    json!({"op": "jq", "s": HOME, "n": n})
}

fn request(user: &str, name: &str, message: &str) -> Value {
    json!({"user_id": user, "name": name, "avatar_url": null, "message": message,
           "created_at": "2026-11-11T08:00:00Z"})
}

fn decided(id: u32, user: &str, name: &str, decision: &str, by: Value) -> Value {
    json!({"id": id, "user": {"id": user, "name": name, "avatar_url": null},
           "decision": decision, "by": by, "decided_at": "2026-12-20T10:00:00Z"})
}

/// Wohnzimmer, whose directory is switched off, with the requests of Kai
/// and Mia; Noah asks once "Alle ablehnen" went through. The server names
/// `version`.
fn api(version: &'static str, sent: &Sent) -> FakeApi {
    let sent = sent.clone();
    let queue = Mutex::new(vec![
        request(KAI, "Kai", "Darf ich mitmachen?"),
        request(MIA, "Mia", ""),
    ]);
    FakeApi::with_gateway(true, move |method, path, body| {
        let requests = format!("/servers/{HOME}/join-requests");
        if method == "POST" {
            let body = serde_json::from_str(body).unwrap_or_default();
            sent.lock().push((path.to_owned(), body));
        }
        match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": version
            }))),
            ("GET", "/directory") => Some(Reply::json(json!({"enabled": false, "languages": []}))),
            ("GET", p) if p == requests => Some(Reply::json(json!(*queue.lock()))),
            ("POST", p) if p == format!("{requests}/decline-all") => {
                *queue.lock() = vec![request(NOAH, "Noah", "")];
                Some(Reply::json(json!({"declined": 2})))
            }
            ("GET", p) if p == format!("{requests}/history") => {
                let lena = json!({"id": lena()["id"], "name": "Lena", "avatar_url": null});
                Some(Reply::json(if query() == "before=7" {
                    json!({"entries": [decided(6, MIA, "Mia", "accepted", Value::Null)],
                           "next": null})
                } else {
                    json!({"entries": [decided(7, KAI, "Kai", "declined", lena)], "next": 7})
                }))
            }
            ("GET", p) if p == format!("/users/{KAI}") => Some(Reply::json(json!({
                "id": KAI, "name": "Kai", "username": "kai", "deactivated": false,
                "avatar_url": null, "created_at": "2025-03-04T12:00:00Z", "bio": null,
                "pronouns": null, "status_text": null, "accent_color": null,
                "banner_color": null, "banner_url": null, "avatar_decoration": null,
                "can_message": true, "can_friend": true, "operator": false, "mutual_servers": {"items": [], "more": 0},
                "mutual_friends": {"items": [], "more": 0}
            }))),
            ("POST", "/dms") => Some(Reply::json(json!({
                "id": DM, "kind": "dm", "created_at": "2026-12-16T10:00:00Z",
                "peer": {"id": KAI, "name": "Kai", "username": "kai", "avatar_url": null}
            }))),
            _ => workspace(method, path),
        }
    })
}

/// What a screen reader hears after the server's tile.
fn tile(h: &Harness<'_>) -> String {
    h.query_all_by_role_and_label(Role::Link, "Wohnzimmer")
        .find(|n| n.rect().left() < 64.0)
        .and_then(|n| n.accesskit_node().description())
        .unwrap_or_default()
}

fn shown(h: &Harness<'_>, label: &str) -> bool {
    h.query_by_role_and_label(Role::Button, label).is_some()
}

/// The number comes with the connection, without the settings opened; the
/// tile, the overview and the menu say it, and lead to the queue. Once
/// nothing waits they are gone.
#[test]
fn whoever_answers_requests_sees_how_many_wait() {
    let _config = TempConfig::new("join-requests-count");
    let api = api("0.30.0", &Sent::default());
    api.gateway.push(count(2));
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "2 Personen möchten beitreten");
    assert!(tile(&h).contains("2 offene Beitrittsanfragen"));
    assert!(!api.saw(&format!("GET /servers/{HOME}/join-requests")));
    click_role(&mut h, Role::DisclosureTriangle, "Wohnzimmer");
    wait_for_label(&mut h, "Beitrittsanfragen (2)");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);

    api.gateway.push(count(0));
    // The rail reads the number before the page does: one that changes in
    // between leaves the card a frame before it leaves the tile (GEL-724).
    wait_for(&mut h, "the card and the tile's number to go", |h| {
        h.query_by_label("Beitrittsanfragen").is_none() && !tile(h).contains("Beitrittsanfrage")
    });
    click_role(&mut h, Role::DisclosureTriangle, "Wohnzimmer");
    wait_for_label(&mut h, "Servereinstellungen");
    assert!(h.query_by_label_contains("Beitrittsanfragen").is_none());
    h.key_press(egui::Key::Escape);
    h.run_steps(4);

    api.gateway.push(count(1));
    wait_for_label(&mut h, "1 Person möchte beitreten");
    click_role(&mut h, Role::Button, "Ansehen");
    wait_for_path(&mut h, &format!("/s/{HOME}/settings"));
    wait_for(&mut h, "the queue", |h| shown(h, "Alle ablehnen"));
}

/// A member who may not answer is told nothing, whatever a frame said.
#[test]
fn a_member_sees_no_requests() {
    let _config = TempConfig::new("join-requests-member");
    let api = FakeApi::with_gateway(true, |method, path, _| member_workspace(method, path));
    api.gateway.push(count(2));
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "allgemein");
    wait_until_idle(&mut h);
    assert!(h.query_by_label("Beitrittsanfragen").is_none());
    assert!(!tile(&h).contains("Beitrittsanfrage"));
}

/// A link to the queue scrolls there also while the settings are open, as
/// often as it is followed.
#[test]
fn a_link_to_the_queue_scrolls_there_on_the_open_page() {
    let _config = TempConfig::new("join-requests-link");
    let api = api("0.30.0", &Sent::default());
    api.gateway.push(count(2));
    let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
    let top = |h: &Harness<'_>| {
        h.query_by_role_and_label(Role::Heading, "Beitrittsanfragen")
            .map(|n| n.rect().top())
    };
    wait_for(&mut h, "the page", |h| top(h).is_some());
    wait_until_idle(&mut h);
    for _ in 0..2 {
        click_role(&mut h, Role::Link, "Allgemein");
        wait_until_idle(&mut h);
        let before = top(&h).unwrap();
        click_role(&mut h, Role::DisclosureTriangle, "Wohnzimmer");
        click_role(&mut h, Role::Button, "Beitrittsanfragen (2)");
        wait_for(&mut h, "the queue", |h| top(h).unwrap() < before - 100.0);
        wait_until_idle(&mut h);
    }
}

/// Lena's listed server: her settings show the listing form above the
/// queue. The form's answer waits for `listing`.
fn owners_api(listing: Arc<Mutex<()>>) -> FakeApi {
    FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
        ("GET", "/directory") => Some(Reply::json(json!({
            "enabled": true, "languages": [{"code": "de", "name": "Deutsch", "listings": 1}]
        }))),
        ("GET", p) if p == format!("/servers/{HOME}/listing") => {
            drop(listing.lock());
            Some(Reply::json(json!({
                "listed": true, "description": "Wir bauen Modelle.", "language": "de",
                "join_mode": "request", "delisted": false,
                "listed_at": "2026-11-11T10:00:00Z", "tag": null, "tag_emoji": null
            })))
        }
        ("GET", p) if p == format!("/servers/{HOME}/join-requests") => {
            Some(Reply::json(json!([request(KAI, "Kai", "")])))
        }
        _ => workspace(method, path),
    })
}

/// Whether Kai's request can be answered without scrolling.
fn answerable(h: &Harness<'_>) -> bool {
    h.query_by_role_and_label(Role::Button, "Annehmen")
        .is_some_and(|n| n.rect().top() > 101.0 && n.rect().bottom() < 800.0)
}

const FORM: &str = "Im Verzeichnis zeigen";

/// The owner of a listed server sees the requests, not the form above them.
#[test]
fn a_link_to_the_queue_goes_past_the_owners_form() {
    let _config = TempConfig::new("join-requests-owner");
    let api = owners_api(Arc::default());
    api.gateway.push(count(1));
    let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
    wait_for(&mut h, "the form", |h| h.query_by_label(FORM).is_some());
    wait_until_idle(&mut h);
    for _ in 0..2 {
        assert!(!answerable(&h));
        click_role(&mut h, Role::DisclosureTriangle, "Wohnzimmer");
        click_role(&mut h, Role::Button, "Beitrittsanfragen (1)");
        wait_for(&mut h, "the queue", answerable);
        wait_until_idle(&mut h);
        assert!(answerable(&h));
        // The reader goes on by themselves.
        click_role(&mut h, Role::Link, "Allgemein");
        wait_for(&mut h, "the page's top", |h| !answerable(h));
        wait_until_idle(&mut h);
    }
}

/// A link to the queue keeps the page that is open and what is typed there.
#[test]
fn a_link_to_the_queue_keeps_what_is_typed_on_the_page() {
    let _config = TempConfig::new("join-requests-draft");
    let api = owners_api(Arc::default());
    api.gateway.push(count(1));
    let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
    let name = |h: &Harness<'_>| {
        h.query_by_role_and_label(Role::TextInput, "Servername")
            .and_then(|n| n.accesskit_node().value())
    };
    click_role(&mut h, Role::TextInput, "Servername");
    h.event(egui::Event::Text(" am See".into()));
    wait_for(&mut h, "the text", |h| {
        name(h).is_some_and(|name| name.contains(" am See"))
    });
    let typed = name(&h);
    click_role(&mut h, Role::DisclosureTriangle, "Wohnzimmer");
    click_role(&mut h, Role::Button, "Beitrittsanfragen (1)");
    wait_for(&mut h, "the queue", answerable);
    assert!(h.query_by_label("Änderungen verwerfen?").is_none());
    click_role(&mut h, Role::Link, "Allgemein");
    wait_until_idle(&mut h);
    assert_eq!(name(&h), typed);
}

/// Opened from a notification, the page stays with the requests while the
/// form above them comes in.
#[test]
fn the_queue_stays_in_view_while_the_form_loads() {
    let _config = TempConfig::new("join-requests-late");
    let listing = Arc::new(Mutex::new(()));
    let held = listing.lock();
    let api = owners_api(listing.clone());
    let mut h = launcher(&api, &settings());
    wait_for(&mut h, "the queue", answerable);
    assert!(h.query_by_label(FORM).is_none());
    drop(held);
    wait_for(&mut h, "the form", |h| h.query_by_label(FORM).is_some());
    wait_until_idle(&mut h);
    assert!(answerable(&h));
}

/// A request opens the person's profile and the conversation with them.
#[test]
fn a_request_leads_to_the_person() {
    let _config = TempConfig::new("join-requests-person");
    let sent = Sent::default();
    let api = api("0.30.0", &sent);
    let mut h = launcher(&api, &settings());
    click_role(&mut h, Role::Button, "Kai Darf ich mitmachen?");
    wait_for_label(&mut h, "Konto erstellt");
    h.key_press(egui::Key::Escape);
    wait_for(&mut h, "the profile to close", |h| {
        h.query_by_label("Konto erstellt").is_none()
    });
    let ask = h
        .query_all_by_role_and_label(Role::Button, "Rückfrage stellen")
        .find(|n| n.accesskit_node().description().as_deref() == Some("Kai"))
        .expect("Kai's button");
    ask.click();
    wait_for_path(&mut h, &format!("/d/{DM}"));
    assert_eq!(*sent.lock(), [("/dms".to_owned(), json!({"user_id": KAI}))]);
}

/// "Alle ablehnen" names how many and declines those on screen; one that
/// came in while it asked stays.
#[test]
fn decline_all_answers_the_requests_on_screen() {
    let _config = TempConfig::new("join-requests-all");
    let sent = Sent::default();
    let api = api("0.30.0", &sent);
    let mut h = launcher(&api, &settings());
    click_role(&mut h, Role::Button, "Alle ablehnen");
    wait_for_label(&mut h, "2 Anfragen ablehnen?");
    assert!(sent.lock().is_empty());
    click_last(&mut h, Role::Button, "Alle ablehnen");
    wait_for(&mut h, "Noah alone", |h| {
        shown(h, "Noah") && !shown(h, "Mia")
    });
    assert_eq!(
        *sent.lock(),
        [(
            format!("/servers/{HOME}/join-requests/decline-all"),
            json!({"user_ids": [KAI, MIA]})
        )]
    );
}

/// "Verlauf" says who decided, and reads older entries on request.
#[test]
fn the_history_names_who_decided() {
    let _config = TempConfig::new("join-requests-history");
    let api = api("0.30.0", &Sent::default());
    let mut h = launcher(&api, &settings());
    // The roles' colours have a "Verlauf", too.
    click_last(&mut h, Role::RadioButton, "Verlauf");
    wait_for(&mut h, "Kai's entry", |h| {
        h.query_by_label_contains("Kai: Abgelehnt von Lena · ")
            .is_some()
    });
    assert!(h.query_by_label("Annehmen").is_none());
    click_role(&mut h, Role::Button, "Mehr laden");
    wait_for(&mut h, "Mia's entry", |h| {
        h.query_by_label_contains("Mia: Angenommen · ").is_some()
    });
    assert!(h.query_by_label_contains("Kai: Abgelehnt").is_some());
    assert!(!shown(&h, "Mehr laden"));
}

/// A v0.29 server knows neither the history nor "Alle ablehnen" nor a
/// question: only what it can do is offered. Remove in v0.31.
#[test]
fn an_older_server_is_asked_for_nothing_it_does_not_know() {
    let _config = TempConfig::new("join-requests-old");
    let api = api("0.29.0", &Sent::default());
    let mut h = launcher(&api, &settings());
    wait_for(&mut h, "the queue", |h| {
        h.query_all_by_label("Annehmen").count() == 2
    });
    assert!(!shown(&h, "Alle ablehnen"));
    assert!(!shown(&h, "Rückfrage stellen"));
    assert!(
        h.query_by_role_and_label(Role::RadioButton, "Offen")
            .is_none()
    );
    assert!(!shown(&h, "Kai Darf ich mitmachen?"));
}
