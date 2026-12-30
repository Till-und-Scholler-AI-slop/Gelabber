//! kittest tests of Entdecken against the stand-in API (DiscoverPage.test.tsx,
//! ServerRail.test.tsx): the rail's tile and the route only while the
//! directory is on, the row buttons, the language filter, the search in
//! the address, joining, and the request and report dialogs.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{FakeApi, HOME, Reply, launcher, wait_for, wait_for_label, workspace};
use crate::app::testkit::{click_node, click_role, id_of, wait_until, wait_until_idle};
use crate::platform::paths::testing::TempConfig;
use crate::route::{DiscoverSearch, Route};

type Harness = egui_kittest::Harness<'static, crate::Launcher>;

const FILMCLUB: &str = "00000000-0000-4000-8000-0000000000d1";
const RUST: &str = "00000000-0000-4000-8000-0000000000d2";
const KELLER: &str = "00000000-0000-4000-8000-0000000000d3";
const SPIELE: &str = "00000000-0000-4000-8000-0000000000d4";
const CHOR: &str = "00000000-0000-4000-8000-0000000000d5";

fn listing(
    id: &str,
    name: &str,
    language: &str,
    mode: &str,
    member: bool,
    request: Value,
) -> Value {
    json!({
        "server_id": id, "name": name, "icon_url": null,
        "description": format!("Über {name}."), "language": language,
        "topic": "other", "message_required": false, "member_count": 3, "join_mode": mode, "member": member, "request": request,
        "retry_at": if request == json!("declined") { json!("2026-11-18T10:00:00Z") } else { Value::Null },
    })
}

/// One row per button state: member, open, request, pending, declined.
fn rows() -> Vec<Value> {
    vec![
        listing(HOME, "Wohnzimmer", "de", "request", true, Value::Null),
        listing(FILMCLUB, "Filmclub", "de", "open", false, Value::Null),
        listing(RUST, "Rust Study Hall", "en", "open", false, Value::Null),
        listing(
            KELLER,
            "Modellbau-Keller",
            "de",
            "request",
            false,
            Value::Null,
        ),
        listing(
            SPIELE,
            "Spieleabend",
            "de",
            "request",
            false,
            json!("pending"),
        ),
        listing(CHOR, "Chor", "de", "request", false, json!("declined")),
    ]
}

/// Requests with their bodies, for the writes.
type Sent = Arc<Mutex<Vec<(String, String)>>>;

fn api(enabled: bool, sent: Sent) -> FakeApi {
    FakeApi::start(true, move |method, path, body| {
        answer(enabled, &sent, method, path, body)
    })
}

/// What [`api`] answers.
fn answer(enabled: bool, sent: &Sent, method: &str, path: &str, body: &str) -> Option<Reply> {
    match (method, path) {
        ("GET", "/directory") if enabled => Some(Reply::json(json!({
            "enabled": true,
            "languages": [
                {"code": "de", "name": "Deutsch", "listings": 5},
                {"code": "en", "name": "English", "listings": 1},
                {"code": "es", "name": "Español", "listings": 0}
            ],
            "topics": []
        }))),
        ("GET", "/directory") => Some(Reply::json(
            json!({"enabled": false, "languages": [], "topics": []}),
        )),
        ("GET", "/directory/listings") if enabled => Some(Reply::json(
            json!({"listings": rows(), "next_offset": null}),
        )),
        ("POST", p) if p == format!("/directory/listings/{FILMCLUB}/join") => {
            sent.lock()
                .push((format!("{method} {path}"), body.to_owned()));
            let mut server = workspace("GET", "/servers")?.body[0].clone();
            server["id"] = json!(FILMCLUB);
            server["name"] = json!("Filmclub");
            server["role"] = json!("member");
            Some(Reply::json(server))
        }
        ("POST", p) if p.ends_with("/request") => {
            sent.lock()
                .push((format!("{method} {path}"), body.to_owned()));
            Some(Reply::status(201, json!({"request": "pending"})))
        }
        ("DELETE", p) if p.starts_with("/users/me/join-requests/") => {
            sent.lock()
                .push((format!("{method} {path}"), body.to_owned()));
            Some(Reply::status(204, Value::Null))
        }
        ("POST", p) if p.ends_with("/reports") => {
            sent.lock()
                .push((format!("{method} {path}"), body.to_owned()));
            Some(Reply::status(
                201,
                json!({"id": "00000000-0000-4000-8000-0000000000e1",
                           "created_at": "2026-11-11T10:00:00Z"}),
            ))
        }
        _ => workspace(method, path),
    }
}

fn route(harness: &mut Harness) -> Route {
    harness
        .state_mut()
        .app()
        .expect("app")
        .nav()
        .route()
        .clone()
}

fn button<'a>(harness: &'a Harness, label: &'a str) -> egui_kittest::Node<'a> {
    harness.get_by_role_and_label(Role::Button, label)
}

fn sent_to(sent: &Sent, line: &str) -> Option<String> {
    sent.lock()
        .iter()
        .find(|(l, _)| l == line)
        .map(|(_, b)| b.clone())
}

/// Each row's button says what the caller can do; the pending and the
/// declined one cannot be pressed, and the declined one says from when.
#[test]
fn the_rows_offer_what_the_caller_can_do() {
    let _config = TempConfig::new("discover-states");
    let api = api(true, Arc::default());
    let mut harness = launcher(&api, "/discover");
    wait_for_label(&mut harness, "Mehr zu Wohnzimmer");
    for (name, label) in [
        ("Wohnzimmer", "Öffnen"),
        ("Modellbau-Keller", "Beitritt anfragen"),
        ("Spieleabend", "Angefragt"),
        ("Chor", "Nicht angenommen"),
    ] {
        assert!(harness.query_by_label(&format!("Mehr zu {name}")).is_some());
        assert!(harness.query_by_label(label).is_some(), "{label}");
    }
    assert_eq!(harness.query_all_by_label("Beitreten").count(), 2);
    assert!(button(&harness, "Angefragt").accesskit_node().is_disabled());
    let declined = button(&harness, "Nicht angenommen");
    assert!(declined.accesskit_node().is_disabled());
    assert!(
        declined
            .accesskit_node()
            .description()
            .is_some_and(|d| d.starts_with("Du kannst ab dem ") && d.ends_with("wieder anfragen."))
    );
    // The menu lists only the languages with listings; without topics
    // there is no menu of them.
    assert!(harness.query_by_label("Alle Kategorien").is_none());
    click_role(&mut harness, Role::Button, "Alle Sprachen");
    wait_for_label(&mut harness, "English");
    assert!(harness.query_by_label("Español").is_none());
    // The rail's tile is there and marks the page.
    harness.get_by_role_and_label(Role::Link, "Entdecken");
}

/// Off, the rail has no tile and `/discover` is not found.
#[test]
fn off_there_is_no_tile_and_no_page() {
    let _config = TempConfig::new("discover-off");
    let api = api(false, Arc::default());
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut harness, "Server hinzufügen");
    wait_for(&mut harness, "the status", |_| api.saw("GET /directory"));
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("Entdecken").is_none());
    let mut harness = launcher(&api, "/discover");
    wait_for_label(&mut harness, "Zur Startseite");
    assert!(!api.saw("GET /directory/listings"));
}

/// A failed status read hides the tile, but not for good: on the way to
/// /discover it is read again (`ensureQueryData`), and with the answer the
/// page and the tile are there.
#[test]
fn a_failed_status_is_read_again() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let _config = TempConfig::new("discover-status-failed");
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    let sent: Sent = Arc::default();
    let api = FakeApi::start(true, move |method, path, body| {
        if (method, path) == ("GET", "/directory") && count.fetch_add(1, Ordering::SeqCst) == 0 {
            return Some(Reply::error(500, "internal"));
        }
        answer(true, &sent, method, path, body)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut harness, "Server hinzufügen");
    wait_for(&mut harness, "the status", |_| api.saw("GET /directory"));
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("Entdecken").is_none());
    harness
        .state_mut()
        .app()
        .expect("app")
        .navigate("/discover");
    wait_for_label(&mut harness, "Filmclub");
    // The rail's tile is back.
    harness.get_by_role_and_label(Role::Link, "Entdecken");
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

/// A language writes `?lang=` and a typed search `?q=` once typing
/// pauses; the rail's tile goes back to the whole directory.
#[test]
fn the_filter_and_the_search_live_in_the_address() {
    let _config = TempConfig::new("discover-filter");
    let api = api(true, Arc::default());
    let mut harness = launcher(&api, "/discover");
    wait_for_label(&mut harness, "Alle Sprachen");
    click_role(&mut harness, Role::Button, "Alle Sprachen");
    click_role(&mut harness, Role::MenuItem, "English");
    wait_until_idle(&mut harness);
    assert_eq!(
        route(&mut harness),
        Route::Discover(DiscoverSearch::new(None, Some("en"), None))
    );
    let field = harness
        .query_all_by_label("Server suchen")
        .find(|n| n.accesskit_node().role() == Role::TextInput)
        .expect("the search");
    field.focus();
    harness.step();
    harness
        .query_all_by_label("Server suchen")
        .find(|n| n.accesskit_node().role() == Role::TextInput)
        .expect("the search")
        .type_text("rust");
    let expected = Route::Discover(DiscoverSearch::new(Some("rust"), Some("en"), None));
    wait_until(&mut harness, "the route", |h| route(h) == expected);
    click_role(&mut harness, Role::Link, "Entdecken");
    wait_until_idle(&mut harness);
    assert_eq!(
        route(&mut harness),
        Route::Discover(DiscoverSearch::default())
    );
}

/// "Beitreten" joins and opens the server.
#[test]
fn joining_opens_the_server() {
    let _config = TempConfig::new("discover-join");
    let sent: Sent = Arc::default();
    let api = api(true, Arc::clone(&sent));
    let mut harness = launcher(&api, "/discover");
    wait_for_label(&mut harness, "Mehr zu Filmclub");
    click_node(&mut harness, "Beitreten", |h| {
        h.query_all_by_label("Beitreten").next().map(id_of)
    });
    let target = Route::Server(FILMCLUB.parse().expect("id"));
    wait_until(&mut harness, "the route", |h| route(h) == target);
    assert!(sent_to(&sent, &format!("POST /directory/listings/{FILMCLUB}/join")).is_some());
}

/// "Beitritt anfragen" sends the message and the row says "Angefragt";
/// the menu then offers to withdraw it.
#[test]
fn a_request_is_sent_and_can_be_withdrawn() {
    let _config = TempConfig::new("discover-request");
    let sent: Sent = Arc::default();
    let api = api(true, Arc::clone(&sent));
    let mut harness = launcher(&api, "/discover");
    wait_for_label(&mut harness, "Beitritt anfragen");
    click_role(&mut harness, Role::Button, "Beitritt anfragen");
    wait_for(&mut harness, "the dialog", |h| {
        h.query_by_role_and_label(Role::Heading, "Beitritt anfragen")
            .is_some()
    });
    harness
        .query_all_by_label("Nachricht (optional)")
        .find(|n| n.accesskit_node().role() == Role::TextInput)
        .expect("the message")
        .type_text("Hallo!");
    harness.step();
    click_role(&mut harness, Role::Button, "Anfrage senden");
    let line = format!("POST /directory/listings/{KELLER}/request");
    wait_for(&mut harness, "the request", |_| {
        sent_to(&sent, &line).is_some()
    });
    assert_eq!(
        sent_to(&sent, &line).as_deref(),
        Some(r#"{"message":"Hallo!"}"#)
    );
    wait_for(&mut harness, "the dialog to close", |h| {
        h.query_by_role_and_label(Role::Heading, "Beitritt anfragen")
            .is_none()
    });
    assert_eq!(harness.query_all_by_label("Angefragt").count(), 2);
    click_role(&mut harness, Role::Button, "Mehr zu Modellbau-Keller");
    wait_for(&mut harness, "the menu", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Anfrage zurückziehen")
            .is_some()
    });
    click_role(&mut harness, Role::MenuItem, "Anfrage zurückziehen");
    let line = format!("DELETE /users/me/join-requests/{KELLER}");
    wait_for(&mut harness, "the withdrawal", |_| {
        sent_to(&sent, &line).is_some()
    });
    wait_for_label(&mut harness, "Beitritt anfragen");
}

/// "Melden": a reason is needed, "Sonstiges" needs details, then the
/// report goes to the operator.
#[test]
fn a_report_needs_a_reason_and_for_other_details() {
    let _config = TempConfig::new("discover-report");
    let sent: Sent = Arc::default();
    let api = api(true, Arc::clone(&sent));
    let mut harness = launcher(&api, "/discover");
    wait_for_label(&mut harness, "Mehr zu Filmclub");
    click_role(&mut harness, Role::Button, "Mehr zu Filmclub");
    wait_for(&mut harness, "the menu", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Melden")
            .is_some()
    });
    // Not pending: no withdrawal.
    assert!(
        harness
            .query_by_role_and_label(Role::MenuItem, "Anfrage zurückziehen")
            .is_none()
    );
    click_role(&mut harness, Role::MenuItem, "Melden");
    wait_for_label(&mut harness, "Was ist passiert?");
    // Nothing to send without a reason.
    let waits = |h: &Harness| {
        h.get_by_role_and_label(Role::Button, "Melden")
            .accesskit_node()
            .is_disabled()
    };
    assert!(waits(&harness));
    click_role(&mut harness, Role::RadioButton, "Sonstiges");
    wait_until_idle(&mut harness);
    assert!(!waits(&harness));
    click_role(&mut harness, Role::Button, "Melden");
    wait_until_idle(&mut harness);
    let details = harness
        .query_all_by_label("Was ist passiert? (nötig)")
        .find(|n| n.accesskit_node().role() == Role::MultilineTextInput)
        .expect("details");
    assert_eq!(
        details.accesskit_node().description().as_deref(),
        Some("Beschreib kurz, worum es geht.")
    );
    details.focus();
    harness.step();
    harness
        .query_all_by_label("Was ist passiert? (nötig)")
        .find(|n| n.accesskit_node().role() == Role::MultilineTextInput)
        .expect("details")
        .type_text("Werbung");
    harness.step();
    click_role(&mut harness, Role::Button, "Melden");
    let line = format!("POST /servers/{FILMCLUB}/reports");
    wait_for(&mut harness, "the report", |_| {
        sent_to(&sent, &line).is_some()
    });
    assert_eq!(
        sent_to(&sent, &line).as_deref(),
        Some(r#"{"reason":"other","details":"Werbung"}"#)
    );
    wait_for_label(&mut harness, "Danke, die Meldung ist beim Betreiber.");
}

/// GEL-168: a topic filters next to the language and is part of the
/// address; the rows name theirs. Only topics with listings are offered.
#[test]
fn a_topic_filters_next_to_the_language() {
    let _config = TempConfig::new("discover-topic");
    let api = FakeApi::start(true, move |method, path, body| match path {
        "/directory" => {
            let mut reply = answer(true, &Sent::default(), method, path, body)?;
            reply.body["topics"] = json!([
                {"key": "gaming", "listings": 0},
                {"key": "music", "listings": 1},
                {"key": "other", "listings": 5}
            ]);
            Some(reply)
        }
        "/directory/listings" => {
            let mut chor = listing(CHOR, "Chor", "de", "open", false, Value::Null);
            chor["topic"] = json!("music");
            Some(Reply::json(
                json!({"listings": [chor], "next_offset": null}),
            ))
        }
        _ => answer(true, &Sent::default(), method, path, body),
    });
    let mut harness = launcher(&api, "/discover?lang=de");
    wait_for_label(&mut harness, "Alle Kategorien");
    wait_until(&mut harness, "the row's meta line", |h| {
        h.output().shapes.iter().any(|s| match &s.shape {
            egui::Shape::Text(t) => t.galley.text() == "Deutsch, Musik, 3 Mitglieder",
            _ => false,
        })
    });
    click_role(&mut harness, Role::Button, "Alle Kategorien");
    wait_for_label(&mut harness, "Musik");
    assert!(harness.query_by_label("Gaming").is_none());
    click_role(&mut harness, Role::MenuItem, "Musik");
    wait_until_idle(&mut harness);
    assert_eq!(
        route(&mut harness),
        Route::Discover(DiscoverSearch::new(None, Some("de"), Some("music")))
    );
    assert!(api.asked("GET /api/directory/listings?language=de&topic=music"));
}

/// A listing's tile is the server's picture.
#[test]
fn a_listing_shows_the_servers_picture() {
    const ICON: &str = "/api/server-icons/x/1.png";
    let _config = TempConfig::new("discover-icon");
    let api = FakeApi::start(true, |method, path, body| match (method, path) {
        ("GET", "/server-icons/x/1.png") => Some(Reply::file(crate::images::tests::png(64, 64))),
        ("GET", "/directory/listings") => {
            let mut row = listing(FILMCLUB, "Filmclub", "de", "open", false, Value::Null);
            row["icon_url"] = json!(ICON);
            Some(Reply::json(json!({"listings": [row], "next_offset": null})))
        }
        _ => answer(true, &Sent::default(), method, path, body),
    });
    let mut harness = launcher(&api, "/discover");
    wait_for(&mut harness, "the picture", |h| {
        crate::images::tests::pictured(h, ICON).is_some()
    });
}
