//! Favourite GIFs and a GIF sent with text (GEL-351), in the running app
//! against the stand-in API.

use std::sync::Arc;

use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_last, click_role, launcher, wait_for,
    wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

const PICK: &str = "GIF senden";
const FULL: &str = "Du hast schon 100 GIF-Favoriten. Entferne zuerst einen.";

/// Klipy's GIF `name`, as a search answers it (with Klipy's token) or as a
/// message and the favourites keep it.
fn gif(name: &str, token: &str) -> Value {
    json!({
        "provider": "klipy", "slug": format!("{name}{token}"), "title": name,
        "width": 200, "height": 150,
        "url": format!("https://static.klipy.com/{name}.gif"), "still": null
    })
}

/// What the stand-in keeps: the favourites, newest first, and the messages
/// it was sent.
#[derive(Clone, Default)]
struct Kept {
    favourites: Arc<Mutex<Vec<Value>>>,
    sent: Arc<Mutex<Vec<Value>>>,
}

/// A server with GIFs, its status answer `status`, holding `kept` with room
/// for `max` favourites; #allgemein starts with the GIF "Katze" of Jonas.
fn gif_api(status: Value, max: usize, kept: &Kept) -> FakeApi {
    let kept = kept.clone();
    FakeApi::start(true, move |method, path, body| {
        let favourites = &kept.favourites;
        let slug = path.strip_prefix("/gifs/favourites/");
        match (method, path) {
            ("GET", "/gifs") => Some(Reply::json(status.clone())),
            ("GET", "/gifs/trending") => Some(Reply::json(
                json!({"gifs": [gif("Hund", "--a1"), gif("Katze", "--b2")], "next_page": null}),
            )),
            ("GET", "/gifs/search") => Some(Reply::json(
                json!({"gifs": [gif("Applaus", "--c3")], "next_page": null}),
            )),
            ("GET", "/gifs/favourites") => {
                Some(Reply::json(json!({"gifs": *favourites.lock(), "max": max})))
            }
            ("PUT", _) if slug.is_some() => {
                let name = slug?.split("--").next()?;
                favourites.lock().insert(0, gif(name, ""));
                Some(Reply::json(gif(name, "")))
            }
            ("DELETE", _) if slug.is_some() => {
                favourites.lock().retain(|g| g["slug"].as_str() != slug);
                Some(Reply::status(204, Value::Null))
            }
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let mut first = message("Jonas", "00000000-0000-4000-8000-00000000007c", 1);
                first["gif"] = gif("Katze", "");
                Some(Reply::json(json!({"messages": [first], "has_more": false})))
            }
            ("POST", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let sent: Value = serde_json::from_str(body).ok()?;
                let mut saved = message("Lena", LENA, 2 + kept.sent.lock().len());
                saved["content"] = sent["content"].clone();
                saved["nonce"] = sent["nonce"].clone();
                saved["gif"] = gif("Hund", "");
                kept.sent.lock().push(sent);
                Some(Reply::status(201, saved))
            }
            _ => {
                // Lena may write.
                let mut reply = workspace(method, path)?;
                let list = reply.body.get_mut("permissions");
                if let Some(list) = list.and_then(Value::as_array_mut) {
                    list.push(json!("send_messages"));
                }
                Some(reply)
            }
        }
    })
}

fn message(author: &str, author_id: &str, n: usize) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000001{n:02}"),
        "channel_id": ALLGEMEIN,
        "author": {"id": author_id, "name": author, "avatar_url": null},
        "content": "",
        "created_at": format!("2026-11-05T16:{n:02}:00Z"),
        "edited_at": null,
        "revision": 0,
        "created_order": n,
    })
}

/// What a server of this version answers.
fn now() -> Value {
    json!({"enabled": true, "provider": "klipy", "favourites": true})
}

fn open(api: &FakeApi) -> Harness<'static, Launcher> {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, PICK);
    wait_for_label(&mut harness, "GIF: Katze, Animation");
    wait_until_idle(&mut harness);
    harness
}

fn write(harness: &mut Harness<'_, Launcher>, text: &str) {
    harness.event(egui::Event::Text(text.into()));
    harness.run_steps(2);
}

fn open_picker(harness: &mut Harness<'_, Launcher>) {
    click_role(harness, Role::Button, PICK);
    wait_for_label(harness, "GIF: Hund");
}

/// The place of the one node labelled `label`, its upper edge.
fn top(harness: &Harness<'_, Launcher>, label: &str) -> f32 {
    harness.get_by_label(label).rect().top()
}

/// The stars with this name and whether each is set.
fn stars(harness: &Harness<'_, Launcher>, name: &str) -> Vec<bool> {
    harness
        .query_all_by_label(&format!("GIF: {name}, Favorit"))
        .map(|n| n.accesskit_node().toggled() == Some(Toggled::True))
        .collect()
}

#[test]
fn a_gif_waits_for_its_text_and_both_go_as_one_message() {
    let _config = TempConfig::new("gif-with-text");
    let kept = Kept::default();
    let api = gif_api(now(), 100, &kept);
    let mut harness = open(&api);
    // Its `:name:` goes as an emoji, as in any message (GEL-344).
    write(&mut harness, "Schau mal :smile:");
    open_picker(&mut harness);
    click(&mut harness, "GIF: Hund");
    wait_for_label(&mut harness, "GIF: Hund entfernen");
    // Taken off again, the text alone stays.
    click(&mut harness, "GIF: Hund entfernen");
    wait_for(&mut harness, "the chip to go", |h| {
        h.query_by_label("GIF: Hund entfernen").is_none()
    });
    assert!(kept.sent.lock().is_empty());
    open_picker(&mut harness);
    click(&mut harness, "GIF: Hund");
    wait_for_label(&mut harness, "GIF: Hund entfernen");
    wait_until_idle(&mut harness);
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the message", |h| {
        h.query_by_label("GIF: Hund, Animation").is_some() && !kept.sent.lock().is_empty()
    });
    wait_until_idle(&mut harness);
    let sent = kept.sent.lock();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["content"], "Schau mal 😄");
    assert_eq!(sent[0]["gif"], json!({"slug": "Hund--a1", "query": ""}));
    assert!(harness.query_by_label("GIF: Hund entfernen").is_none());
    // The text stands above its GIF.
    let text = harness.get_by_label("Schau mal 😄").rect();
    assert!(text.bottom() <= top(&harness, "GIF: Hund, Animation"));
}

#[test]
fn an_empty_composer_sends_a_gif_at_once() {
    let _config = TempConfig::new("gif-alone");
    let kept = Kept::default();
    let api = gif_api(now(), 100, &kept);
    let mut harness = open(&api);
    open_picker(&mut harness);
    click(&mut harness, "GIF: Hund");
    wait_for(&mut harness, "the message", |_| {
        !kept.sent.lock().is_empty()
    });
    assert_eq!(kept.sent.lock()[0]["content"], "");
}

#[test]
fn a_starred_gif_leads_the_picker_until_its_star_is_taken() {
    let _config = TempConfig::new("gif-star");
    let kept = Kept::default();
    let api = gif_api(now(), 100, &kept);
    let mut harness = open(&api);
    open_picker(&mut harness);
    assert!(harness.query_by_label("Favoriten").is_none());
    assert!(top(&harness, "Themen") < top(&harness, "Angesagt"));
    click(&mut harness, "GIF: Hund, Favorit");
    wait_for_label(&mut harness, "Favoriten");
    wait_until_idle(&mut harness);
    assert!(top(&harness, "Favoriten") < top(&harness, "Themen"));
    assert!(api.saw("PUT /gifs/favourites/Hund--a1"));
    // Both its tiles say so; nothing was sent.
    assert_eq!(stars(&harness, "Hund"), [true, true]);
    assert!(kept.sent.lock().is_empty());
    click_last(&mut harness, Role::Button, "GIF: Hund, Favorit");
    wait_for(&mut harness, "the favourites to go", |h| {
        h.query_by_label("Favoriten").is_none()
    });
    wait_until_idle(&mut harness);
    assert!(api.saw("DELETE /gifs/favourites/Hund"));
    assert!(kept.favourites.lock().is_empty());
}

#[test]
fn a_gif_in_a_message_can_be_starred() {
    let _config = TempConfig::new("gif-star-message");
    let kept = Kept::default();
    let api = gif_api(now(), 100, &kept);
    let mut harness = open(&api);
    assert_eq!(stars(&harness, "Katze"), [false]);
    click(&mut harness, "GIF: Katze, Favorit");
    wait_for(&mut harness, "the star", |h| stars(h, "Katze") == [true]);
    wait_until_idle(&mut harness);
    assert_eq!(*kept.favourites.lock(), [gif("Katze", "")]);
    assert_eq!(stars(&harness, "Katze"), [true]);
}

#[test]
fn a_full_list_says_so_and_drops_nothing() {
    let _config = TempConfig::new("gif-star-full");
    let kept = Kept::default();
    kept.favourites.lock().push(gif("Alt", ""));
    let api = gif_api(now(), 1, &kept);
    let mut harness = open(&api);
    let star = harness.get_by_label("GIF: Katze, Favorit");
    assert!(star.accesskit_node().is_disabled());
    assert_eq!(star.accesskit_node().description().as_deref(), Some(FULL));
    click(&mut harness, "GIF: Katze, Favorit");
    wait_until_idle(&mut harness);
    assert_eq!(*kept.favourites.lock(), [gif("Alt", "")]);
    assert!(!api.asked_starting("PUT /api/gifs/favourites"));
}

#[test]
fn a_topic_runs_its_search() {
    let _config = TempConfig::new("gif-topic");
    let api = gif_api(now(), 100, &Kept::default());
    let mut harness = open(&api);
    open_picker(&mut harness);
    click_role(&mut harness, Role::Button, "Danke");
    wait_for_label(&mut harness, "GIF: Applaus");
    assert!(api.asked("GET /api/gifs/search?q=Danke"));
    assert!(harness.query_by_label("Themen").is_none());
}

/// Remove in v0.24, with `GifStatus::favourites`.
#[test]
fn a_server_before_favourites_gets_the_gif_alone_and_no_stars() {
    let _config = TempConfig::new("gif-v0-22");
    let kept = Kept::default();
    let api = gif_api(json!({"enabled": true, "provider": "klipy"}), 100, &kept);
    let mut harness = open(&api);
    assert!(stars(&harness, "Katze").is_empty());
    write(&mut harness, "Schau mal");
    open_picker(&mut harness);
    assert!(stars(&harness, "Hund").is_empty());
    click(&mut harness, "GIF: Hund");
    wait_for(&mut harness, "the message", |_| {
        !kept.sent.lock().is_empty()
    });
    wait_until_idle(&mut harness);
    assert_eq!(kept.sent.lock()[0]["content"], "");
    assert!(!api.asked_starting("GET /api/gifs/favourites"));
    // The text waits in the composer.
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the text", |_| kept.sent.lock().len() == 2);
    assert_eq!(kept.sent.lock()[1]["content"], "Schau mal");
}
