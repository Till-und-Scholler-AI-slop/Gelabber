//! The header's search over a whole server and all DMs (GEL-137), its
//! filters, its count and its order (GEL-141).

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, SPIELE, click, click_role, launcher, member_workspace,
    query, wait_for, wait_for_label, wait_for_path, workspace,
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
    Some(Reply::json(json!({
        "messages": hits, "has_more": has_more, "total": hits.len(), "matched": ["snacks"],
    })))
}

/// As a server before v0.24 answers (remove in v0.25).
fn older_page(hits: &[Value]) -> Option<Reply> {
    Some(Reply::json(json!({"messages": hits, "has_more": false})))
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
    search_for(harness, keys, "Snacks");
}

fn search_for(harness: &mut Harness<'_, Launcher>, keys: Option<Modifiers>, text: &str) {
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
        .type_text(text);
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
        "Zur Nachricht von Jonas in @Jonas: Snacks von Jonas",
    );
    assert!(!api.saw("GET /dms/messages/search"));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    let mia = "Zur Nachricht von Mia in @Mia: Snacks von Mia";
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
            return older_page(&[hit(2, ALLGEMEIN, JONAS, "Snacks hier")]);
        }
        workspace(method, path)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search(&mut harness, None);
    wait_for_label(&mut harness, "Zur Nachricht von Jonas: Snacks hier");
    assert!(api.saw(&format!("GET /servers/{HOME}/messages/search")));
    assert!(harness.query_by_label("Dieser Server").is_none());
}

/// What the field holds.
fn typed(harness: &Harness<'_, Launcher>) -> String {
    harness
        .get_by_role_and_label(Role::TextInput, "Suchen")
        .accesskit_node()
        .value()
        .unwrap_or_default()
}

/// The server's search, answering a filter's search with a message without
/// words, and the oldest first in two pages.
fn filtering_api() -> FakeApi {
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(1200, 900, image::Rgba([200, 90, 40, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("png");
    FakeApi::start(true, move |method, path, _| {
        if path.starts_with(&format!("/attachments/{}", hit_id(41))) {
            return Some(Reply::file(png.clone()));
        }
        if path != format!("/servers/{HOME}/messages/search") {
            return member_workspace(method, path);
        }
        let query = query();
        let mut files = hit(4, SPIELE, JONAS, "");
        files["attachments"] = json!([
            {"id": hit_id(41), "filename": "pizza.png", "content_type": "image/png",
             "size": 2048, "width": 1200, "height": 900},
            {"id": hit_id(42), "filename": "notizen.txt", "content_type": "text/plain",
             "size": 4096},
        ]);
        let (early, late) = (
            hit(1, ALLGEMEIN, JONAS, "Snacks zuerst"),
            hit(2, ALLGEMEIN, JONAS, "Snacks danach"),
        );
        if query.contains("has=image") {
            page(&[files], false)
        } else if query.contains("after=") {
            page(&[late], false)
        } else if query.contains("sort=oldest") {
            let mut first = json!({"messages": [early], "has_more": true, "matched": ["snacks"]});
            first["total"] = json!(1001);
            Some(Reply::json(first))
        } else {
            page(&[early, late], false)
        }
    })
}

#[test]
fn a_filter_alone_finds_messages_with_their_files() {
    let _config = TempConfig::new("search-filter-alone");
    let api = filtering_api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search_for(&mut harness, None, "has:image");
    wait_for_label(&mut harness, "1 Treffer");
    assert!(api.asked(&format!(
        "GET /api/servers/{HOME}/messages/search?has=image&sort=newest&limit=25"
    )));
    wait_for_label(&mut harness, "pizza.png vergrößern");
    // A row to download, not the chat's preview to fold out.
    assert!(
        harness
            .query_by_role_and_label(Role::Link, "notizen.txt 4 KB")
            .is_some()
    );
    click_role(&mut harness, Role::Link, "pizza.png vergrößern");
    wait_for_label(&mut harness, "Schließen");
    // The hit leads to its message, which may be in another channel.
    assert!(harness.query_by_label("Zur Nachricht springen").is_none());
}

#[test]
fn the_keyboard_takes_a_person_and_the_row_drops_them() {
    let _config = TempConfig::new("search-filter-person");
    let api = filtering_api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search_for(&mut harness, None, "vo");
    wait_for(&mut harness, "the filter", |h| {
        h.query_by_role_and_label(Role::ListBoxOption, "Von")
            .is_some()
    });
    // A word is a word: only an arrow key takes the suggestion.
    harness.key_press(Key::ArrowDown);
    harness.step();
    harness.key_press(Key::Enter);
    harness.step();
    assert_eq!(typed(&harness), "from:");
    harness
        .get_by_role_and_label(Role::TextInput, "Suchen")
        .type_text("le");
    wait_for(&mut harness, "the person", |h| {
        h.query_by_role_and_label(Role::ListBoxOption, "Lena")
            .is_some()
    });
    harness.key_press(Key::Enter);
    harness.step();
    assert_eq!(typed(&harness), "from:lena ");
    wait_for_label(&mut harness, "2 Treffer");
    assert!(api.asked(&format!(
        "GET /api/servers/{HOME}/messages/search?author={LENA}&sort=newest&limit=25"
    )));
    assert!(harness.query_by_label("Von: Lena").is_some());
    harness
        .get_by_role_and_label(Role::TextInput, "Suchen")
        .type_text("snack");
    click(&mut harness, "Filter „Von“ entfernen");
    wait_for(&mut harness, "the words alone", |h| typed(h) == "snack");
}

#[test]
fn a_day_is_picked_in_the_calendar() {
    let _config = TempConfig::new("search-filter-day");
    let api = filtering_api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search(&mut harness, None);
    wait_for_label(&mut harness, "2 Treffer");
    click(&mut harness, "Datum");
    wait_for_label(&mut harness, "Übernehmen");
    click_role(&mut harness, Role::RadioButton, "Nach");
    wait_for(&mut harness, "the other filter", |h| {
        typed(h) == "Snacks after:"
    });
    let yesterday = chrono::Local::now().date_naive() - chrono::Days::new(1);
    click(&mut harness, "Gestern");
    wait_for(&mut harness, "the day", |h| {
        typed(h) == format!("Snacks after:{yesterday} ")
    });
    let today = super::calendar::instant(yesterday + chrono::Days::new(1), "00:00").unwrap();
    let since = today
        .with_timezone(&chrono::Utc)
        .format("%Y-%m-%dT%H%%3A%M%%3A%SZ");
    let request = format!(
        "GET /api/servers/{HOME}/messages/search?q=Snacks&since={since}&sort=newest&limit=25"
    );
    wait_for(&mut harness, "the search", |_| api.asked(&request));
    // Esc closes the calendar for the range's other end and keeps the text.
    click_role(
        &mut harness,
        Role::Button,
        &format!("Datum: Nach {}", yesterday.format("%d.%m.%Y")),
    );
    wait_for_label(&mut harness, "Übernehmen");
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "no calendar", |h| {
        h.query_by_label("Übernehmen").is_none()
    });
    assert_eq!(typed(&harness), format!("Snacks after:{yesterday} before:"));
}

#[test]
fn the_oldest_hits_come_first_when_asked_for() {
    let _config = TempConfig::new("search-oldest");
    let api = filtering_api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search(&mut harness, None);
    wait_for_label(&mut harness, "2 Treffer");
    click_role(&mut harness, Role::RadioButton, "Älteste");
    wait_for_label(&mut harness, "1000+ Treffer");
    click(&mut harness, "Neuere Treffer");
    let late = "Zur Nachricht von Jonas in #allgemein: Snacks danach";
    wait_for_label(&mut harness, late);
    let top = |label| harness.get_by_label(label).rect().top();
    assert!(top("Zur Nachricht von Jonas in #allgemein: Snacks zuerst") < top(late));
}

/// A v0.23 server knows no filters: they are words there, as they were
/// (remove in v0.25).
#[test]
fn an_older_server_takes_filters_as_words() {
    let _config = TempConfig::new("search-older-filters");
    let api = FakeApi::start(true, |method, path, _| {
        if path != format!("/channels/{ALLGEMEIN}/messages/search") {
            return workspace(method, path);
        }
        if query().starts_with("q=") {
            return older_page(&[hit(2, ALLGEMEIN, JONAS, "has:image Snacks")]);
        }
        Some(Reply::status(
            422,
            json!({"error": "validation_failed", "message": "", "fields": {"q": "required"}}),
        ))
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search_for(&mut harness, None, "has:image");
    wait_for_label(&mut harness, "Zur Nachricht von Jonas: has:image Snacks");
    assert!(harness.query_by_label("Von").is_none());
    assert!(harness.query_by_label("Älteste").is_none());
}

/// A hit covers a spoiler's files as the chat does, and its own name says no
/// more (GEL-112).
#[test]
fn a_hits_spoilers_stay_covered() {
    let _config = TempConfig::new("search-spoilers");
    let api = FakeApi::start(true, |method, path, _| {
        if path != format!("/servers/{HOME}/messages/search") {
            return member_workspace(method, path);
        }
        let mut files = hit(4, SPIELE, JONAS, "");
        files["attachments"] = json!([
            {"id": hit_id(41), "filename": "finale.png", "content_type": "image/png",
             "size": 2048, "width": 1200, "height": 900, "spoiler": true},
            {"id": hit_id(42), "filename": "ende.txt", "content_type": "text/plain",
             "size": 4096, "spoiler": true},
        ]);
        page(&[files], false)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search_for(&mut harness, None, "has:image");
    wait_for_label(&mut harness, "Zur Nachricht von Jonas in #spiele: Spoiler");
    let covers = |h: &Harness<'_, Launcher>| h.query_all_by_label("Spoiler anzeigen").count();
    assert_eq!(covers(&harness), 2);
    for name in ["finale", "ende.txt"] {
        assert!(harness.query_by_label_contains(name).is_none(), "{name}");
    }
    let picture = harness
        .query_all_by_label("Spoiler anzeigen")
        .map(|cover| cover.rect())
        .next()
        .expect("the picture's cover");
    assert!(picture.width() <= 160.0, "{picture:?}");
    for left in [1, 0] {
        let cover = harness
            .query_all_by_label("Spoiler anzeigen")
            .next()
            .expect("a cover");
        cover.click();
        wait_for(&mut harness, "the file", |h| covers(h) == left);
    }
    assert!(
        harness
            .query_by_role_and_label(Role::Link, "ende.txt 4 KB")
            .is_some()
    );
}
