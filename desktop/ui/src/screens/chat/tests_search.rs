//! The look-up's search over a whole server and all DMs (GEL-137), its
//! filters, its count and its order (GEL-141).

use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use super::small_row::testing;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, SPIELE, click, click_role, focused_label, launcher,
    member_workspace, query, wait_for, wait_for_label, wait_for_path, wait_until_idle, workspace,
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

/// Hits of the server, of all DMs and of the open conversation.
fn api() -> FakeApi {
    FakeApi::start(true, |method, path, _| {
        let dm = |id: &str, peer: u8| {
            json!({"id": id, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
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

/// Types `Snacks` into the search, opened by `keys` with F or by its button.
fn search(harness: &mut Harness<'_, Launcher>, keys: Option<Modifiers>) {
    search_for(harness, keys, "Snacks");
}

fn search_for(harness: &mut Harness<'_, Launcher>, keys: Option<Modifiers>, text: &str) {
    wait_for_label(harness, "Nachschlagen");
    wait_until_idle(harness);
    match keys {
        Some(keys) => harness.key_press_modifiers(keys, Key::F),
        None => click(harness, "Nachschlagen"),
    }
    wait_for(harness, "the field with the keyboard", |h| {
        focused_label(h).as_deref() == Some("Suchen")
    });
    write(harness, text);
}

/// Types on where the keyboard is.
fn write(harness: &mut Harness<'_, Launcher>, text: &str) {
    harness.event(egui::Event::Text(text.into()));
    harness.step();
}

/// Chooses `option` in the small menu `name`, which shows `now`.
fn choose(harness: &mut Harness<'_, Launcher>, name: &str, now: &str, option: &str) {
    click(harness, &format!("{name}: {now}"));
    wait_for(harness, option, |h| {
        h.query_by_role_and_label(Role::MenuItemRadio, option)
            .is_some()
    });
    wait_until_idle(harness);
    click_role(harness, Role::MenuItemRadio, option);
}

/// Asks for the filter `name` in the menu "Filter".
fn filter(harness: &mut Harness<'_, Launcher>, name: &str) {
    click(harness, "Filter");
    wait_for(harness, name, |h| {
        h.query_by_role_and_label(Role::MenuItem, name).is_some()
    });
    wait_until_idle(harness);
    click_role(harness, Role::MenuItem, name);
}

fn has(harness: &Harness<'_, Launcher>, label: &str) -> bool {
    harness.query_by_label(label).is_some()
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
    testing::press(&mut harness, THERE);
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
    choose(&mut harness, "Bereich", "Dieser Server", "Dieser Kanal");
    // Every hit is here: none says where it is.
    wait_for(&mut harness, "the channel's hits", |h| {
        testing::rows(h) == ["Zur Nachricht von Jonas: Snacks hier"]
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
    wait_for_label(&mut harness, "Zur Nachricht von Jonas: Snacks von Jonas");
    assert!(!api.saw("GET /dms/messages/search"));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    let mia = "Zur Nachricht von Mia in @Mia: Snacks von Mia";
    wait_for_label(&mut harness, mia);
    testing::press(&mut harness, mia);
    wait_for_path(&mut harness, &format!("/d/{DM_MIA}"));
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
    search_for(&mut harness, None, "has:image ");
    wait_for_label(&mut harness, "1 Treffer");
    assert!(api.asked(&format!(
        "GET /api/servers/{HOME}/messages/search?has=image&sort=newest&limit=25"
    )));
    // It stands in the field as a mark, not as what was typed.
    assert!(has(&harness, "Filter „Enthält Bild“ entfernen"));
    assert_eq!(typed(&harness), "");
    wait_for_label(&mut harness, "pizza.png vergrößern");
    // A row to download, not the chat's preview to fold out.
    assert!(
        harness
            .query_by_role_and_label(Role::Link, "notizen.txt 4 KB")
            .is_some()
    );
    click_role(&mut harness, Role::Link, "pizza.png vergrößern");
    wait_for(&mut harness, "the picture", |_| {
        api.asked_starting(&format!("GET /attachments/{}", hit_id(41)))
            || api.asked_starting(&format!("GET /api/attachments/{}", hit_id(41)))
    });
}

#[test]
fn the_keyboard_picks_a_person_and_backspace_drops_them() {
    let _config = TempConfig::new("search-filter-person");
    let api = filtering_api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search_for(&mut harness, None, "snack");
    filter(&mut harness, "Von");
    wait_for(&mut harness, "the person", |h| {
        h.query_by_role_and_label(Role::ListBoxOption, "Lena")
            .is_some()
    });
    wait_for(&mut harness, "the field with the keyboard", |h| {
        focused_label(h).as_deref() == Some("Suchen")
    });
    // What was typed waits until the person is picked.
    assert_eq!(typed(&harness), "");
    write(&mut harness, "le");
    harness.key_press(Key::Enter);
    wait_for_label(&mut harness, "Filter „Von Lena“ entfernen");
    assert_eq!(typed(&harness), "snack");
    let request = format!(
        "GET /api/servers/{HOME}/messages/search?q=snack&author={LENA}&sort=newest&limit=25"
    );
    wait_for(&mut harness, "the search", |_| api.asked(&request));

    for _ in 0.."snack".len() {
        harness.key_press(Key::Backspace);
        harness.step();
    }
    assert!(has(&harness, "Filter „Von Lena“ entfernen"));
    harness.key_press(Key::Backspace);
    wait_for(&mut harness, "the mark to go", |h| {
        !has(h, "Filter „Von Lena“ entfernen")
    });
}

/// Esc gives up the filter being picked, not the search, and brings back
/// what was typed.
#[test]
fn esc_gives_up_a_filter_and_keeps_the_words() {
    let _config = TempConfig::new("search-filter-esc");
    let api = filtering_api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search_for(&mut harness, None, "snack");
    filter(&mut harness, "Enthält");
    wait_for(&mut harness, "what it can say", |h| {
        h.query_by_role_and_label(Role::ListBoxOption, "Bild")
            .is_some()
    });
    wait_until_idle(&mut harness);
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the words", |h| typed(h) == "snack");
}

#[test]
fn a_day_is_picked_in_the_calendar() {
    let _config = TempConfig::new("search-filter-day");
    let api = filtering_api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search(&mut harness, None);
    wait_for_label(&mut harness, "2 Treffer");
    filter(&mut harness, "Datum");
    wait_for_label(&mut harness, "Gestern");
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::RadioButton, "Nach");
    wait_until_idle(&mut harness);
    click(&mut harness, "Gestern");
    let yesterday = chrono::Local::now().date_naive() - chrono::Days::new(1);
    let mark = format!("Filter „Nach {}“ entfernen", yesterday.format("%d.%m.%Y"));
    wait_for_label(&mut harness, &mark);
    assert_eq!(typed(&harness), "Snacks");
    let today = super::calendar::instant(yesterday + chrono::Days::new(1), "00:00").unwrap();
    let since = today
        .with_timezone(&chrono::Utc)
        .format("%Y-%m-%dT%H%%3A%M%%3A%SZ");
    let request = format!(
        "GET /api/servers/{HOME}/messages/search?q=Snacks&since={since}&sort=newest&limit=25"
    );
    wait_for(&mut harness, "the search", |_| api.asked(&request));
    // The next day asked for is the range's other end.
    filter(&mut harness, "Datum");
    wait_for(&mut harness, "the other end", |h| {
        h.query_by_role_and_label(Role::RadioButton, "Vor")
            .is_some_and(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
    });
    assert!(has(&harness, &mark));
}

#[test]
fn the_oldest_hits_come_first_when_asked_for() {
    let _config = TempConfig::new("search-oldest");
    let api = filtering_api();
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    search(&mut harness, None);
    wait_for_label(&mut harness, "2 Treffer");
    choose(&mut harness, "Reihenfolge", "Neueste", "Älteste");
    wait_for_label(&mut harness, "1000+ Treffer");
    click(&mut harness, "Neuere Treffer");
    let late = "Zur Nachricht von Jonas in #allgemein: Snacks danach";
    wait_for_label(&mut harness, late);
    let top = |label| harness.get_by_label(label).rect().top();
    assert!(top("Zur Nachricht von Jonas in #allgemein: Snacks zuerst") < top(late));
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
    search_for(&mut harness, None, "has:image ");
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
