//! The header's search over a whole server and all DMs (GEL-137).

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, SPIELE, click, click_role, launcher, wait_for, wait_for_label,
    wait_for_path, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

const JONAS: u8 = 0x7c;
const BLOCKED: u8 = 0x7d;
const MIA: u8 = 0x7e;
const DM_JONAS: &str = "00000000-0000-4000-8000-0000000000f1";
const DM_MIA: &str = "00000000-0000-4000-8000-0000000000f2";

fn person(n: u8) -> Value {
    let name = match n {
        JONAS => "Jonas",
        MIA => "Mia",
        _ => "Troll",
    };
    json!({"id": format!("00000000-0000-4000-8000-0000000000{n:02x}"), "name": name,
           "avatar_url": null})
}

fn hit_id(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000001{n:02}")
}

/// A hit sent at 16:`n`.
fn hit(n: u8, channel: &str, author: u8, content: &str) -> Value {
    json!({
        "id": hit_id(n), "channel_id": channel, "author": person(author),
        "content": content, "created_at": format!("2026-11-05T16:{n:02}:00Z"),
        "edited_at": null, "revision": 0, "created_order": n,
    })
}

fn page(hits: &[Value], has_more: bool) -> Option<Reply> {
    Some(Reply::json(json!({"messages": hits, "has_more": has_more})))
}

/// Hits of the server, of all DMs and of the open conversation.
fn api() -> FakeApi {
    FakeApi::start(true, |method, path, _| {
        let dm = |id: &str, peer: u8| {
            json!({"id": id, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                   "peer": person(peer)})
        };
        match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([dm(DM_JONAS, JONAS), dm(DM_MIA, MIA)]))),
            ("GET", p) if p == format!("/dms/{DM_JONAS}") => Some(Reply::json(dm(DM_JONAS, JONAS))),
            ("GET", p) if p == format!("/dms/{DM_MIA}") => Some(Reply::json(dm(DM_MIA, MIA))),
            ("GET", "/users/me/blocks") => {
                let mut row = person(BLOCKED);
                row["created_at"] = json!("2026-01-01T00:00:00Z");
                Some(Reply::json(json!([row])))
            }
            ("GET", p) if p == format!("/servers/{HOME}/messages/search") => page(
                &[
                    hit(1, SPIELE, BLOCKED, "Snacks vom Troll"),
                    hit(2, ALLGEMEIN, JONAS, "Snacks hier"),
                    hit(3, SPIELE, JONAS, "Snacks dort"),
                ],
                false,
            ),
            ("GET", "/dms/messages/search") => {
                page(&[hit(4, DM_MIA, MIA, "Snacks von Mia")], false)
            }
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages/search") => {
                page(&[hit(2, ALLGEMEIN, JONAS, "Snacks hier")], false)
            }
            ("GET", p) if p == format!("/channels/{DM_JONAS}/messages/search") => {
                page(&[hit(5, DM_JONAS, JONAS, "Snacks von Jonas")], false)
            }
            _ => workspace(method, path),
        }
    })
}

/// Types `Snacks` into the search, opened by `keys` with F or by focus.
fn search(harness: &mut Harness<'_, Launcher>, keys: Option<Modifiers>) {
    let field = |h: &Harness<'_, Launcher>| {
        h.query_by_role_and_label(Role::TextInput, "Suchen")
            .is_some()
    };
    wait_for(harness, "the search field", field);
    match keys {
        Some(keys) => harness.key_press_modifiers(keys, Key::F),
        None => harness
            .get_by_role_and_label(Role::TextInput, "Suchen")
            .focus(),
    }
    harness.step();
    harness
        .get_by_role_and_label(Role::TextInput, "Suchen")
        .type_text("Snacks");
}

const HERE: &str = "Zur Nachricht von Jonas in #allgemein: Snacks hier";
const THERE: &str = "Zur Nachricht von Jonas in #spiele: Snacks dort";

#[test]
fn a_search_covers_the_server_and_a_hit_opens_its_channel_there() {
    let _config = TempConfig::new("search-server");
    let api = api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search(&mut harness, None);
    wait_for_label(&mut harness, THERE);
    assert!(harness.query_by_label(HERE).is_some());
    click_role(&mut harness, Role::Button, THERE);
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{SPIELE}"));
    let context = format!("GET /channels/{SPIELE}/messages/{}/context", hit_id(3));
    wait_for(&mut harness, "the hit in its channel", |_| {
        api.saw(&context)
    });
}

#[test]
fn hits_by_blocked_people_are_folded_until_asked_for() {
    let _config = TempConfig::new("search-blocked");
    let api = api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search(&mut harness, None);
    wait_for_label(&mut harness, "Anzeigen");
    let troll = "Zur Nachricht von Troll in #spiele: Snacks vom Troll";
    assert!(harness.query_by_label(THERE).is_some());
    assert!(harness.query_by_label(troll).is_none());
    click(&mut harness, "Anzeigen");
    wait_for_label(&mut harness, troll);
}

#[test]
fn the_switch_narrows_the_search_and_the_device_remembers_it() {
    let _config = TempConfig::new("search-switch");
    let api = api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search(&mut harness, None);
    wait_for_label(&mut harness, THERE);
    click_role(&mut harness, Role::RadioButton, "Dieser Kanal");
    wait_for(&mut harness, "the channel's hits", |h| {
        h.query_by_label(THERE).is_none() && h.query_by_label(HERE).is_some()
    });
    assert!(crate::screens::settings::prefs::get(&harness.ctx).search_conversation_only);
    // With Strg+Umschalt+F the whole server again, without changing that.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    wait_for_label(&mut harness, THERE);
    assert!(crate::screens::settings::prefs::get(&harness.ctx).search_conversation_only);
}

#[test]
fn a_dm_searches_all_dms_or_itself() {
    let _config = TempConfig::new("search-dms");
    let api = api();
    let mut harness = launcher(&api, &format!("/d/{DM_JONAS}"));
    search(&mut harness, Some(Modifiers::COMMAND));
    wait_for_label(
        &mut harness,
        "Zur Nachricht von Jonas in Jonas: Snacks von Jonas",
    );
    assert!(!api.saw("GET /dms/messages/search"));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    let mia = "Zur Nachricht von Mia in Mia: Snacks von Mia";
    wait_for_label(&mut harness, mia);
    click_role(&mut harness, Role::Button, mia);
    wait_for_path(&mut harness, &format!("/d/{DM_MIA}"));
}

/// A v0.23 server answers the wide search with 404 (remove in v0.25).
#[test]
fn an_older_server_searches_the_channel() {
    let _config = TempConfig::new("search-older-server");
    let api = FakeApi::start(true, |method, path, _| {
        if path == format!("/channels/{ALLGEMEIN}/messages/search") {
            return page(&[hit(2, ALLGEMEIN, JONAS, "Snacks hier")], false);
        }
        workspace(method, path)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search(&mut harness, None);
    wait_for_label(&mut harness, "Zur Nachricht von Jonas: Snacks hier");
    assert!(api.saw(&format!("GET /servers/{HOME}/messages/search")));
    assert!(harness.query_by_label("Dieser Server").is_none());
}
