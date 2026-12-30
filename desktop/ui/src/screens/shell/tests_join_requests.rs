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
const BEN: &str = "00000000-0000-4000-8000-000000000047";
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

/// Wohnzimmer, whose directory is switched off, with the requests of Kai,
/// Mia and Ben; Noah asks once "Alle ablehnen" went through.
fn api(sent: &Sent) -> FakeApi {
    let sent = sent.clone();
    let queue = Mutex::new(vec![
        request(KAI, "Kai", "Darf ich mitmachen?"),
        request(MIA, "Mia", ""),
        request(BEN, "Ben", ""),
    ]);
    FakeApi::with_gateway(true, move |method, path, body| {
        let requests = format!("/servers/{HOME}/join-requests");
        if method == "POST" {
            let body = serde_json::from_str(body).unwrap_or_default();
            sent.lock().push((path.to_owned(), body));
        }
        match (method, path) {
            ("GET", "/directory") => Some(Reply::json(
                json!({"enabled": false, "languages": [], "topics": []}),
            )),
            ("GET", p) if p == requests => Some(Reply::json(json!(*queue.lock()))),
            ("POST", p) if p == format!("{requests}/decline-all") => {
                *queue.lock() = vec![request(NOAH, "Noah", "")];
                Some(Reply::json(json!({"declined": 3})))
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
                "id": DM, "kind": "dm", "callable": false, "created_at": "2026-12-16T10:00:00Z",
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
    let api = api(&Sent::default());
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

/// With requests waiting the settings open on them, and the list of pages
/// says how many. The way there and back keeps what is typed elsewhere.
#[test]
fn the_settings_open_on_the_requests() {
    let _config = TempConfig::new("join-requests-page");
    let api = api(&Sent::default());
    api.gateway.push(count(3));
    let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
    wait_for(&mut h, "the queue", |h| shown(h, "Alle ablehnen"));
    let page = h.get_by_role_and_label(Role::Link, "Offen");
    assert_eq!(
        page.accesskit_node().description().as_deref(),
        Some("3 offene Anfragen")
    );

    click_role(&mut h, Role::Link, "Auftritt");
    click_role(&mut h, Role::TextInput, "Servername");
    h.event(egui::Event::Text(" am See".into()));
    let name = |h: &Harness<'_>| {
        h.query_by_role_and_label(Role::TextInput, "Servername")
            .and_then(|n| n.accesskit_node().value())
    };
    wait_for(&mut h, "the text", |h| {
        name(h).is_some_and(|name| name.contains(" am See"))
    });
    let typed = name(&h);
    click_role(&mut h, Role::Link, "Offen");
    wait_for(&mut h, "the queue", |h| shown(h, "Alle ablehnen"));
    click_role(&mut h, Role::Link, "Auftritt");
    wait_until_idle(&mut h);
    assert_eq!(name(&h), typed);
}

/// A request opens the person's profile and the conversation with them.
#[test]
fn a_request_leads_to_the_person() {
    let _config = TempConfig::new("join-requests-person");
    let sent = Sent::default();
    let api = api(&sent);
    let mut h = launcher(&api, &settings());
    click_role(&mut h, Role::Button, "Kai Darf ich mitmachen?");
    // How old the account is helps to decide.
    crate::screens::shell::overlays::person_card::testing::whole(&mut h);
    wait_for_label(&mut h, "Konto erstellt");
    h.key_press(egui::Key::Escape);
    wait_for(&mut h, "the profile to close", |h| {
        h.query_by_label("Konto erstellt").is_none()
    });
    click_role(&mut h, Role::Button, "Weitere Aktionen für Kai");
    click_role(&mut h, Role::Button, "Rückfrage stellen");
    wait_for_path(&mut h, &format!("/d/{DM}"));
    assert_eq!(*sent.lock(), [("/dms".to_owned(), json!({"user_id": KAI}))]);
}

/// "Alle ablehnen" names how many and declines those on screen; one that
/// came in while it asked stays.
#[test]
fn decline_all_answers_the_requests_on_screen() {
    let _config = TempConfig::new("join-requests-all");
    let sent = Sent::default();
    let api = api(&sent);
    let mut h = launcher(&api, &settings());
    click_role(&mut h, Role::Button, "Alle ablehnen");
    wait_for_label(&mut h, "3 Anfragen ablehnen?");
    assert!(sent.lock().is_empty());
    click_last(&mut h, Role::Button, "Alle ablehnen");
    wait_for(&mut h, "Noah alone", |h| {
        shown(h, "Noah") && !shown(h, "Mia")
    });
    assert_eq!(
        *sent.lock(),
        [(
            format!("/servers/{HOME}/join-requests/decline-all"),
            json!({"user_ids": [KAI, MIA, BEN]})
        )]
    );
}

/// "Verlauf" says who decided, and reads older entries on request.
#[test]
fn the_history_names_who_decided() {
    let _config = TempConfig::new("join-requests-history");
    let api = api(&Sent::default());
    let mut h = launcher(&api, &settings());
    click_role(&mut h, Role::RadioButton, "Verlauf");
    wait_for(&mut h, "Kai's entry", |h| {
        h.query_by_label_contains("Kai: Abgelehnt von Lena, ")
            .is_some()
    });
    assert!(h.query_by_label("Annehmen").is_none());
    click_role(&mut h, Role::Button, "Mehr laden");
    wait_for(&mut h, "Mia's entry", |h| {
        h.query_by_label_contains("Mia: Angenommen, ").is_some()
    });
    assert!(h.query_by_label_contains("Kai: Abgelehnt").is_some());
    assert!(!shown(&h, "Mehr laden"));
}
