//! Server tags (GEL-98): after a person's name in the member list, their
//! messages and their profile card, and the listing a click opens.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use egui::accesskit::Role;
use egui::{Key, vec2};
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click_last, click_node, click_role, id_of, launcher, press_at,
    wait_for, wait_for_label, wait_until, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::route::Route;
use crate::screens::shell::overlays::person_card::testing::whole;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;
/// Writes with their bodies.
type Sent = Arc<Mutex<Vec<String>>>;

const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const FILMCLUB: &str = "00000000-0000-4000-8000-0000000000d1";
const ROW: &str = "Profil von Jonas, Server-Tag FILM";
const TAG: &str = "Server-Tag FILM: Server ansehen";
const CARD: &str = "Server im Verzeichnis";

fn tag() -> Value {
    json!({"server_id": FILMCLUB, "text": "FILM", "emoji": "🎬"})
}

fn filmclub(join_mode: &str) -> Reply {
    Reply::json(json!({
        "server_id": FILMCLUB, "name": "Filmclub", "icon_url": null,
        "description": "Jeden Freitag ein Film.", "language": "de", "topic": "art",
        "message_required": false, "member_count": 48,
        "join_mode": join_mode, "member": false, "request": null, "retry_at": null
    }))
}

/// Wohnzimmer with Jonas, who wears Filmclub's tag and wrote in
/// #allgemein; `listing` answers for Filmclub's listing.
fn api(sent: &Sent, listing: impl Fn() -> Reply + Send + Sync + 'static) -> FakeApi {
    let sent = sent.clone();
    FakeApi::start(true, move |method, path, body| {
        if method == "POST" {
            sent.lock().push(format!("{path} {body}"));
        }
        match (method, path) {
            ("GET", "/directory") => Some(Reply::json(json!({"enabled": true, "languages": [
                {"code": "de", "name": "Deutsch", "listings": 1}
            ], "topics": []}))),
            ("GET", p) if p == format!("/directory/listings/{FILMCLUB}") => Some(listing()),
            ("POST", p) if p == format!("/directory/listings/{FILMCLUB}/join") => {
                let mut server = workspace("GET", "/servers")?.body[0].clone();
                server["id"] = json!(FILMCLUB);
                server["name"] = json!("Filmclub");
                Some(Reply::json(server))
            }
            ("POST", p) if p == format!("/directory/listings/{FILMCLUB}/request") => {
                Some(Reply::status(201, json!({"request": "pending"})))
            }
            ("GET", p) if p == format!("/servers/{HOME}") => {
                let mut detail = workspace(method, path)?.body;
                detail["members"].as_array_mut()?.push(json!({
                    "user_id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
                    "avatar_url": null, "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                    "accent_color": null, "avatar_decoration": null, "role": "member",
                    "role_ids": [], "tag": tag()
                }));
                Some(Reply::json(detail))
            }
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                Some(Reply::json(json!({"has_more": false, "messages": [{
                    "id": "00000000-0000-4000-8000-000000000101", "channel_id": ALLGEMEIN,
                    "author": {"id": JONAS, "name": "Jonas", "avatar_url": null},
                    "content": "Heute Abend?", "created_at": "2026-11-05T16:01:00Z",
                    "edited_at": null, "revision": 0, "created_order": 1
                }]})))
            }
            _ => workspace(method, path),
        }
    })
}

fn open_channel(api: &FakeApi) -> Harness {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, TAG);
    wait_for_label(&mut harness, ROW);
    wait_until_idle(&mut harness);
    harness
}

/// The tag after the author's name in the message list.
fn click_tag(harness: &mut Harness) {
    click_node(harness, TAG, |h| {
        h.query_all_by_label(TAG).next().map(id_of)
    });
}

fn shows(harness: &egui_kittest::Harness<'_, crate::Launcher>, label: &str) -> bool {
    harness.query_by_label(label).is_some()
}

/// A click on a message's tag shows the server as Entdecken does; joining
/// it closes the card and opens the server.
#[test]
fn a_messages_tag_opens_the_listing_to_join() {
    let _config = TempConfig::new("server-tag-message");
    let sent = Sent::default();
    let api = api(&sent, || filmclub("open"));
    let mut harness = open_channel(&api);
    click_tag(&mut harness);
    wait_for_label(&mut harness, "Filmclub");
    assert!(shows(&harness, CARD));
    click_role(&mut harness, Role::Button, "Beitreten");
    let target = Route::Server(FILMCLUB.parse().expect("id"));
    wait_until(&mut harness, "the server", |h| {
        *h.state_mut().app().expect("app").nav().route() == target
    });
    wait_until_idle(&mut harness);
    assert!(!shows(&harness, CARD));
    assert_eq!(
        *sent.lock(),
        [format!("/directory/listings/{FILMCLUB}/join ")]
    );
}

/// The member list's tag is part of the row, whose name says it: a click on
/// the tag opens the listing, one on the name the profile. There the tag is
/// a button, and the listing takes the profile's place.
#[test]
fn a_members_tag_opens_the_listing_and_the_name_the_profile() {
    let _config = TempConfig::new("server-tag-member");
    let api = api(&Sent::default(), || filmclub("open"));
    let mut harness = open_channel(&api);
    let row = harness.get_by_label(ROW).rect();
    // The padding 6, the avatar 32, the gap 10, then the name.
    let name = row.left_center() + vec2(6.0 + 32.0 + 10.0, 0.0);
    press_at(&mut harness, name + vec2(60.0, 0.0));
    wait_for_label(&mut harness, "Filmclub");
    assert!(shows(&harness, CARD));
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the card to close", |h| !shows(h, CARD));

    press_at(&mut harness, name + vec2(10.0, 0.0));
    wait_for_label(&mut harness, "@jonas");
    assert!(!shows(&harness, CARD));
    // The message has the tag too; the whole profile's comes last.
    whole(&mut harness);
    wait_for(&mut harness, "the profile's tag", |h| {
        h.query_all_by_label(TAG).count() == 2
    });
    click_node(&mut harness, TAG, |h| {
        h.query_all_by_label(TAG).last().map(id_of)
    });
    wait_for_label(&mut harness, "Filmclub");
    assert!(shows(&harness, CARD));
}

/// Whether the request dialog is open.
fn asks(h: &egui_kittest::Harness<'_, crate::Launcher>) -> bool {
    h.query_by_role_and_label(Role::Heading, "Beitritt anfragen")
        .is_some()
}

/// Escape closes the request dialog and leaves the card, whose button says
/// "Angefragt" once a request is sent.
#[test]
fn a_request_is_sent_from_the_card() {
    let _config = TempConfig::new("server-tag-request");
    let sent = Sent::default();
    let api = api(&sent, || filmclub("request"));
    let mut harness = open_channel(&api);
    click_tag(&mut harness);
    wait_for_label(&mut harness, "Beitritt anfragen");
    click_role(&mut harness, Role::Button, "Beitritt anfragen");
    wait_for(&mut harness, "the dialog", asks);
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the dialog to close", |h| !asks(h));
    assert!(shows(&harness, CARD));
    assert!(sent.lock().is_empty());

    click_role(&mut harness, Role::Button, "Beitritt anfragen");
    wait_for(&mut harness, "the dialog", asks);
    click_role(&mut harness, Role::Button, "Anfrage senden");
    wait_for_label(&mut harness, "Angefragt");
    assert!(shows(&harness, CARD));
    // The "…" over the dialog, as on Entdecken.
    click_role(&mut harness, Role::Button, "Mehr zu Filmclub");
    wait_for(&mut harness, "the menu", |h| {
        h.query_by_role_and_label(Role::MenuItem, "Anfrage zurückziehen")
            .is_some()
    });
    assert_eq!(
        *sent.lock(),
        [format!(
            r#"/directory/listings/{FILMCLUB}/request {{"message":""}}"#
        )]
    );
}

/// Taken out of the directory, or the viewer is banned: the card says that
/// the server is not available.
#[test]
fn a_listing_the_viewer_may_not_see_is_not_available() {
    let _config = TempConfig::new("server-tag-gone");
    let api = api(&Sent::default(), || Reply::error(404, "not_found"));
    let mut harness = open_channel(&api);
    click_tag(&mut harness);
    wait_for_label(&mut harness, "Dieser Server ist nicht verfügbar.");
    assert!(!shows(&harness, "Filmclub"));
}

/// Another failure can be tried again.
#[test]
fn a_listing_that_did_not_load_is_read_again() {
    let _config = TempConfig::new("server-tag-retry");
    let reads = AtomicUsize::new(0);
    let api = api(&Sent::default(), move || {
        match reads.fetch_add(1, Ordering::SeqCst) {
            0 => Reply::error(500, "internal"),
            _ => filmclub("open"),
        }
    });
    let mut harness = open_channel(&api);
    click_tag(&mut harness);
    wait_for_label(&mut harness, "Eintrag nicht geladen.");
    click_last(&mut harness, Role::Button, "Erneut versuchen");
    wait_for_label(&mut harness, "Filmclub");
}
