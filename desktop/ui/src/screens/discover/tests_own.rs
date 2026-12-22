//! The account's own requests to join (GEL-150): the page, the ways to it,
//! the notice of a decline, and what a request has to say.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, Reply, click_role, launcher, lena, wait_for, wait_for_label, wait_for_path,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;
/// The own requests the server has.
type Own = Arc<Mutex<Vec<Value>>>;

const GARTEN: &str = "00000000-0000-4000-8000-0000000000d1";
const FILM: &str = "00000000-0000-4000-8000-0000000000d2";

fn own() -> Own {
    let row = |id, name, state, retry_at: Value| {
        json!({"server_id": id, "name": name, "icon_url": null, "state": state,
               "created_at": "2026-12-20T10:00:00Z", "retry_at": retry_at})
    };
    Arc::new(Mutex::new(vec![
        row(GARTEN, "Garten", "pending", Value::Null),
        row(FILM, "Filmclub", "declined", json!("2026-12-29T10:00:00Z")),
    ]))
}

/// A server of `version` whose directory is on with `listing`, or off
/// without one.
fn api(version: &'static str, own: &Own, listing: Option<Value>) -> FakeApi {
    let own = own.clone();
    FakeApi::with_gateway(true, move |method, path, body| match (method, path) {
        ("GET", "/auth/session") => Some(Reply::json(json!({
            "user": lena(), "csrf_token": "csrf", "operator": false, "server_version": version
        }))),
        ("GET", "/directory") => Some(Reply::json(json!({
            "enabled": listing.is_some(),
            "languages": [{"code": "de", "name": "Deutsch", "listings": 1}]
        }))),
        ("GET", "/directory/listings") => Some(Reply::json(
            json!({"listings": [listing.clone()?], "next_offset": null}),
        )),
        ("POST", p) if p.ends_with("/request") => {
            assert_eq!(body, r#"{"message":"Tomaten"}"#);
            Some(Reply::status(201, json!({"request": "pending"})))
        }
        ("GET", "/users/me/join-requests") => Some(Reply::json(json!(*own.lock()))),
        ("DELETE", p) if p.starts_with("/users/me/join-requests/") => {
            own.lock()
                .retain(|row| !p.ends_with(row["server_id"].as_str().unwrap()));
            Some(Reply::status(204, Value::Null))
        }
        _ => workspace(method, path),
    })
}

fn garten(prompt: Value, required: bool) -> Value {
    json!({
        "server_id": GARTEN, "name": "Garten", "icon_url": null, "description": "Beete.",
        "language": "de", "member_count": 3, "join_mode": "request", "member": false,
        "request": null, "retry_at": null,
        "request_prompt": prompt, "message_required": required
    })
}

fn shown(h: &Harness, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

/// "Server hinzufügen" leads there with the directory off. The page has
/// each server with its date and state; what waits can be withdrawn.
#[test]
fn own_requests_are_listed_and_withdrawn() {
    let _config = TempConfig::new("own-requests");
    let api = api("0.30.0", &own(), None);
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    click_role(&mut h, Role::Button, "Server hinzufügen");
    click_role(&mut h, Role::Link, "Deine Beitrittsanfragen");
    wait_for_path(&mut h, "/join-requests");
    wait_for_label(&mut h, "Garten");
    assert!(!shown(&h, "Server erstellen"));
    assert_eq!(
        h.query_all_by_label("Angefragt am 20. Dezember 2026")
            .count(),
        2
    );
    h.get_by_label("Nicht angenommen. Du kannst ab dem 29. Dezember 2026 wieder anfragen.");
    // Only the one that waits, and it says whose.
    let withdraw = h.get_by_role_and_label(Role::Button, "Zurückziehen");
    assert_eq!(
        withdraw.accesskit_node().description().as_deref(),
        Some("Garten")
    );
    click_role(&mut h, Role::Button, "Zurückziehen");
    wait_for(&mut h, "the row to go", |h| {
        h.query_by_label("Garten").is_none()
    });
    assert!(api.saw(&format!("DELETE /users/me/join-requests/{GARTEN}")));
    assert!(shown(&h, "Filmclub"));
}

/// Without a request "Server hinzufügen" has no way there, and the page
/// says so.
#[test]
fn without_a_request_there_is_no_way_to_them() {
    let _config = TempConfig::new("own-requests-none");
    let api = api("0.30.0", &Own::default(), None);
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    click_role(&mut h, Role::Button, "Server hinzufügen");
    wait_for(&mut h, "the read", |_| {
        api.saw("GET /users/me/join-requests")
    });
    wait_until_idle(&mut h);
    assert!(shown(&h, "Einladung annehmen") || shown(&h, "Server erstellen"));
    assert!(!shown(&h, "Deine Beitrittsanfragen"));
    let mut h = launcher(&api, "/join-requests");
    wait_for_label(&mut h, "Du hast keine Beitrittsanfragen.");
}

/// Entdecken leads to them; a v0.29 server has none, so there is neither a
/// way nor a page (remove in v0.31).
#[test]
fn discover_leads_to_the_own_requests() {
    let _config = TempConfig::new("own-requests-discover");
    let new = api("0.30.0", &own(), Some(garten(Value::Null, false)));
    let mut h = launcher(&new, "/discover");
    click_role(&mut h, Role::Button, "Deine Anfragen");
    wait_for_path(&mut h, "/join-requests");
    wait_for_label(&mut h, "Filmclub");
    // The directory's languages stay beside them and lead back.
    click_role(&mut h, Role::Button, "Deutsch");
    wait_for_path(&mut h, "/discover?lang=de");

    let old = api("0.29.4", &own(), Some(garten(Value::Null, false)));
    let mut h = launcher(&old, "/discover");
    wait_for_label(&mut h, "Mehr zu Garten");
    assert!(!shown(&h, "Deine Anfragen"));
    let mut h = launcher(&old, "/join-requests");
    wait_for_label(&mut h, "Zur Startseite");
    assert!(!old.saw("GET /users/me/join-requests"));
}

/// A decline pops up with when to ask again and leads to the own requests,
/// which it reads again where they are open.
#[test]
fn a_decline_pops_up_and_leads_to_the_own_requests() {
    let _config = TempConfig::new("own-requests-declined");
    let own = own();
    let api = api("0.30.0", &own, None);
    let decline = |server: &str, name: &str| {
        api.gateway.push(json!({
            "op": "jd", "s": server, "n": name, "u": "2026-12-29T10:00:00Z"
        }));
    };
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut h, "allgemein");
    decline(FILM, "Filmclub");
    wait_for(&mut h, "the popup", |h| {
        h.query_by_label_contains(
            "Deine Beitrittsanfrage wurde nicht angenommen. Du kannst ab dem 29. Dezember 2026 wieder anfragen.",
        )
        .is_some()
    });
    click_role(&mut h, Role::Button, "Ansehen");
    wait_for_path(&mut h, "/join-requests");
    wait_for_label(&mut h, "Garten");

    own.lock()[0]["state"] = json!("declined");
    decline(GARTEN, "Garten");
    wait_for(&mut h, "the new state", |h| {
        h.query_by_label("Zurückziehen").is_none()
    });
    assert!(
        h.query_by_label_contains("Beitrittsanfrage wurde nicht")
            .is_none()
    );
}

/// The request's field is named by the server's question, and where the
/// server requires a message nothing is sent without one.
#[test]
fn a_request_answers_the_servers_question() {
    let _config = TempConfig::new("own-requests-question");
    let question = "Was baust du an, und wie lange schon? Erzähl uns gern auch, was dich zu uns führt und wann du Zeit hast.";
    let api = api("0.30.0", &own(), Some(garten(json!(question), true)));
    let mut h = launcher(&api, "/discover");
    click_role(&mut h, Role::Button, "Beitritt anfragen");
    wait_for_label(&mut h, "Anfrage an Garten");
    // All of the question is readable, over as many lines as it takes.
    let field = h.get_by_role_and_label(Role::TextInput, question).rect();
    assert!(field.width() < 500.0);
    click_role(&mut h, Role::Button, "Anfrage senden");
    wait_until_idle(&mut h);
    let refused = h
        .get_by_role_and_label(Role::TextInput, question)
        .accesskit_node()
        .description();
    assert!(refused.is_some_and(|text| text.contains("Angabe fehlt")));
    let post = format!("POST /directory/listings/{GARTEN}/request");
    assert!(!api.saw(&post));
    h.get_by_role_and_label(Role::TextInput, question).focus();
    h.step();
    h.get_by_role_and_label(Role::TextInput, question)
        .type_text("Tomaten");
    h.step();
    click_role(&mut h, Role::Button, "Anfrage senden");
    wait_for(&mut h, "the request", |_| api.saw(&post));
    wait_for_label(&mut h, "Angefragt");
}
