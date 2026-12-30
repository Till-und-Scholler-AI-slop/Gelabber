//! What a conversation shares (GEL-148), against a stand-in API.

use egui::Key;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

use super::small_row::testing;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, click_role, focused_label, launcher, query, wait_for,
    wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const MIA: &str = "00000000-0000-4000-8000-00000000007d";
const TROLL: &str = "00000000-0000-4000-8000-00000000007e";
/// Mia in the DM: longer than a narrow header has room for.
const PEER: &str = "Mia aus dem Nachbardorf an der Elbe";
const DM: &str = "00000000-0000-4000-8000-0000000000d9";

fn id(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000001{n:02}")
}

/// What message `n` shared: its sender, its time and `more`.
fn entry(channel: &str, author: (&str, &str), n: u8, more: Value) -> Value {
    let mut entry = json!({
        "message_id": id(n), "channel_id": channel,
        "author": {"id": author.0, "name": author.1, "avatar_url": null},
        "created_at": format!("2026-11-05T16:{n:02}:00Z"),
    });
    let fields = entry.as_object_mut().expect("an object");
    fields.extend(more.as_object().expect("an object").clone());
    entry
}

fn file(n: u8, name: &str, content_type: &str, spoiler: bool) -> Value {
    json!({"id": id(n), "filename": name, "content_type": content_type, "size": 2048,
           "spoiler": spoiler})
}

/// Media: Mia's two pictures of one message, her spoiler, her video, and a
/// picture of someone blocked. Files: a page without an entry, then one.
/// Links: one with a title and one that is a spoiler.
fn shared(channel: &str, list: &str, query: &str) -> Value {
    const M: (&str, &str) = (MIA, "Mia");
    let png = |n, name, spoiler| file(n, name, "image/png", spoiler);
    if list == "links" {
        return json!({"links": [
            entry(channel, M, 5, json!({"url": "https://example.org/rezept", "title": "Omas Rezept"})),
            entry(channel, M, 4, json!({"url": "https://example.org/ende", "spoiler": true})),
        ]});
    }
    if query.contains("kind=media") {
        return json!({"files": [
            entry(channel, M, 5, png(51, "Strand.png", false)),
            entry(channel, M, 5, png(52, "Meer.png", false)),
            entry(channel, M, 4, png(53, "Ende.png", true)),
            entry(channel, (TROLL, "Troll"), 3, png(54, "Gemein.png", false)),
            entry(channel, M, 2, file(55, "Urlaub.mp4", "video/mp4", false)),
        ]});
    }
    if query.contains("before=") {
        return json!({"files": [entry(channel, M, 1, file(56, "Plan.pdf", "application/pdf", false))]});
    }
    json!({"files": [], "before": "1|a"})
}

fn picture() -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 6, image::Rgba([90, 140, 160, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("png");
    png.into_inner()
}

fn message(channel: &str, n: u8) -> Value {
    json!({
        "id": id(n), "channel_id": channel,
        "author": {"id": MIA, "name": "Mia", "avatar_url": null},
        "content": format!("Nachricht {n}"), "attachments": [],
        "created_at": format!("2026-11-05T16:{n:02}:00Z"), "edited_at": null,
        "revision": 0, "created_order": n,
    })
}

fn answer(method: &str, path: &str) -> Option<Reply> {
    let dm = json!({
        "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
        "peer": {"id": MIA, "name": PEER, "avatar_url": null},
    });
    let body = match path {
        "/users/me/blocks" => json!([{
            "id": TROLL, "name": "Troll", "avatar_url": null,
            "created_at": "2026-11-01T00:00:00Z",
        }]),
        "/dms" => json!([dm]),
        _ if path.starts_with("/attachments/") => return Some(Reply::file(picture())),
        _ if path == format!("/dms/{DM}") => dm,
        _ => {
            let of = path.strip_prefix("/channels/");
            let Some((channel, list)) = of.and_then(|rest| rest.split_once('/')) else {
                return workspace(method, path);
            };
            match list {
                "messages" => {
                    json!({"messages": (1..6).map(|n| message(channel, n)).collect::<Vec<_>>(),
                                     "has_more": false})
                }
                "pins" => json!({"unseen": false, "pins": [
                    {"message": message(channel, 2), "pinned_at": "2026-12-19T08:00:00Z"},
                ]}),
                "attachments" | "links" => shared(channel, list, &query()),
                _ => return workspace(method, path),
            }
        }
    };
    Some(Reply::json(body))
}

fn open(route: &str) -> (FakeApi, Harness) {
    let api = FakeApi::with_gateway(true, move |method, path, _| answer(method, path));
    let mut harness = launcher(&api, route);
    wait_for_label(&mut harness, "Nachricht 5");
    wait_until_idle(&mut harness);
    (api, harness)
}

/// #allgemein with its pictures and videos listed.
fn open_details() -> (FakeApi, Harness) {
    let (api, mut harness) = open(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
    click_role(&mut harness, Role::Button, "Nachschlagen");
    click_role(&mut harness, Role::Tab, "Medien");
    wait_for_label(&mut harness, "Urlaub.mp4 2 KB");
    wait_until_idle(&mut harness);
    (api, harness)
}

fn selected(harness: &Harness) -> Vec<String> {
    harness
        .query_all_by_role(Role::Tab)
        .filter(|tab| tab.accesskit_node().toggled() == Some(Toggled::True))
        .filter_map(|tab| tab.accesskit_node().label())
        .collect()
}

fn wait_to_close(harness: &mut Harness) {
    wait_for(harness, "the history", |h| {
        h.query_by_role_and_label(Role::Tab, "Medien").is_none()
    });
}

/// The arrows go through the lists and round; a first page without an entry
/// is followed by the next. "Alles" has some of each. Esc closes, the focus
/// on the button.
#[test]
fn the_tabs_lead_to_each_list() {
    let _config = TempConfig::new("details-tabs");
    let (_api, mut harness) = open_details();
    assert_eq!(selected(&harness), ["Medien"]);
    let next = |harness: &mut Harness, tab: &str, entry: &str| {
        wait_until_idle(harness);
        harness.key_press(Key::ArrowRight);
        wait_for_label(harness, entry);
        assert_eq!(selected(harness), [tab]);
        assert_eq!(focused_label(harness).as_deref(), Some(tab));
    };
    next(&mut harness, "Dateien", "Plan.pdf 2 KB");
    next(&mut harness, "Links", "Omas Rezept");
    let pin = "Zur Nachricht von Mia: Nachricht 2";
    next(&mut harness, "Alles", pin);
    for part in ["Angepinnt", "Medien", "Dateien", "Links"] {
        harness.get_by_role_and_label(Role::Heading, part);
    }
    next(&mut harness, "Angepinnt", pin);
    next(&mut harness, "Medien", "Urlaub.mp4 2 KB");
    wait_until_idle(&mut harness);
    harness.key_press(Key::ArrowLeft);
    wait_for_label(&mut harness, pin);

    harness.key_press(Key::Escape);
    wait_to_close(&mut harness);
    assert_eq!(focused_label(&harness).as_deref(), Some("Nachschlagen"));
}

fn highlighted(harness: &egui_kittest::Harness<'_, Launcher>) -> Option<String> {
    let chat = super::chat_state(&harness.ctx);
    let chat = chat.lock();
    let message = chat.panes.values().find_map(|p| p.highlight);
    message.map(|(message, _)| message.to_string())
}

/// The chat goes to the message of a pressed entry and the list stays
/// beside it. A picture opens in the viewer, with the others of its message.
#[test]
fn an_entry_leads_to_its_message() {
    let _config = TempConfig::new("details-jump");
    let (_api, mut harness) = open_details();
    click_role(&mut harness, Role::Tab, "Dateien");
    testing::press(&mut harness, "Zur Nachricht von Mia: Plan.pdf");
    wait_for(&mut harness, "the message", |h| {
        highlighted(h) == Some(id(1))
    });
    assert_eq!(selected(&harness), ["Dateien"]);

    click_role(&mut harness, Role::Tab, "Medien");
    wait_for_label(&mut harness, "Meer.png vergrößern");
    click(&mut harness, "Meer.png vergrößern");
    wait_for(&mut harness, "the viewer", |h| {
        let chat = super::chat_state(&h.ctx);
        let chat = chat.lock();
        let view = chat.panes.values().find_map(|p| p.lightbox.as_ref());
        view.is_some_and(|view| {
            let names: Vec<&str> = view.items.iter().map(|p| p.name.as_str()).collect();
            let from = view.from.as_ref().map(|from| from.message.to_string());
            names == ["Strand.png", "Meer.png"] && view.index == 1 && from == Some(id(5))
        })
    });
}

/// Nothing of a spoiler is said before its click.
#[test]
fn spoilers_are_covered_until_clicked() {
    let _config = TempConfig::new("details-spoiler");
    let (_api, mut harness) = open_details();
    let cover = "Spoiler anzeigen";
    assert!(harness.query_by_label_contains("Ende.png").is_none());
    click(&mut harness, cover);
    wait_for(&mut harness, "the picture", |h| {
        h.query_by_label_contains("Ende.png").is_some()
    });

    click_role(&mut harness, Role::Tab, "Links");
    wait_for_label(&mut harness, cover);
    assert!(harness.query_by_label_contains("/ende").is_none());
    click(&mut harness, cover);
    wait_for_label(&mut harness, "https://example.org/ende");
}

/// What a blocked person shared stays folded on a server, as in the chat;
/// a DM folds nothing.
#[test]
fn a_blocked_persons_entries_are_folded() {
    let _config = TempConfig::new("details-blocked");
    let (_api, mut harness) = open_details();
    assert!(harness.query_by_label_contains("Gemein.png").is_none());
    click(&mut harness, "Anzeigen");
    wait_for(&mut harness, "the picture", |h| {
        h.query_by_label_contains("Gemein.png").is_some()
    });

    let (_api, mut harness) = open(&format!("/d/{DM}"));
    click_role(&mut harness, Role::Button, "Nachschlagen");
    click_role(&mut harness, Role::Tab, "Medien");
    wait_for(&mut harness, "the picture", |h| {
        h.query_by_label_contains("Gemein.png").is_some()
    });
}

/// In a DM the name opens its menu and the avatar the profile.
#[test]
fn a_dms_name_opens_its_menu() {
    let _config = TempConfig::new("details-dm");
    let profile = format!("GET /users/{MIA}");
    let avatar = &format!("Offline {PEER}");
    let (api, mut harness) = open(&format!("/d/{DM}"));
    click_role(&mut harness, Role::Button, PEER);
    wait_for_label(&mut harness, "Unterhaltung schließen");
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the menu to close", |h| {
        h.query_by_label("Unterhaltung schließen").is_none()
    });
    assert!(!api.saw(&profile));
    click(&mut harness, avatar);
    wait_for(&mut harness, "the profile", |_| api.saw(&profile));
}

/// In a narrow window the name is cut: no part of the header lies over
/// another, and the look-up opens in the chat's place, with the way back.
#[test]
fn a_narrow_header_keeps_the_details_in_reach() {
    let _config = TempConfig::new("details-narrow");
    let (_api, mut harness) = open(&format!("/d/{DM}"));
    // The page 356 wide: up to 800 the conversation list folds to the rail
    // (GEL-259).
    harness.set_size(egui::vec2(420.0, 600.0));
    wait_until_idle(&mut harness);
    let parts = [PEER, "Nachschlagen"].map(|label| {
        let mut parts = harness.query_all_by_label(label).map(|part| part.rect());
        parts
            .rfind(|part| part.top() < 48.0 && part.left() > 64.0)
            .expect(label)
    });
    for pair in parts.windows(2) {
        assert!(pair[0].right() <= pair[1].left(), "{pair:?}");
    }
    click_role(&mut harness, Role::Button, "Nachschlagen");
    wait_for(&mut harness, "the look-up alone", |h| {
        h.query_by_role_and_label(Role::Tab, "Medien").is_some()
            && h.query_by_role(Role::MultilineTextInput).is_none()
    });
    click_role(&mut harness, Role::Button, "Zurück");
    wait_to_close(&mut harness);
}

/// Tab goes on to what is below the end of the list's view, and from a
/// message to its file.
#[test]
fn the_keyboard_reaches_every_entry() {
    let _config = TempConfig::new("details-keyboard");
    let (_api, mut harness) = open_details();
    harness.set_size(egui::vec2(1280.0, 380.0));
    click_role(&mut harness, Role::Tab, "Medien");
    let press_until = |harness: &mut Harness, words: &str| {
        for _ in 0..12 {
            if focused_label(harness).is_some_and(|label| label.contains(words)) {
                return;
            }
            harness.key_press(Key::Tab);
            wait_until_idle(harness);
        }
        panic!("Tab never reached {words}");
    };
    press_until(&mut harness, "Strand.png");
    let video = "Urlaub.mp4 2 KB";
    press_until(&mut harness, video);
    assert!(harness.get_by_label(video).rect().bottom() <= 380.0);

    click_role(&mut harness, Role::Tab, "Dateien");
    press_until(&mut harness, "Zur Nachricht von Mia: Plan.pdf");
    harness.key_press(Key::Tab);
    wait_until_idle(&mut harness);
    let plan = "Plan.pdf 2 KB";
    assert_eq!(focused_label(&harness).as_deref(), Some(plan));
}
