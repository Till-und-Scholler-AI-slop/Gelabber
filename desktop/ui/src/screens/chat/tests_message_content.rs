//! "Link-Vorschauen anzeigen" and "Reaktionen anzeigen" (GEL-244) in a
//! conversation, against the stand-in API.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, launcher, wait_for, wait_for_label, wait_until_idle,
    workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness<'a> = egui_kittest::Harness<'a, Launcher>;

const PAGE: &str = "https://a.example/artikel";
const PICTURE: &str = "https://pics.example/katze.png";

fn message(n: u64, content: &str) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000001{n:02}"),
        "channel_id": ALLGEMEIN,
        "author": {"id": LENA, "name": "Lena", "avatar_url": null},
        "content": content,
        "created_at": format!("2026-11-05T16:{n:02}:00Z"),
        "edited_at": null,
        "revision": 0,
        "created_order": n,
    })
}

fn history() -> Value {
    let mut page = message(1, PAGE);
    page["previews"] = json!([{"url": PAGE, "title": "Ein Artikel"}]);
    let mut picture = message(2, PICTURE);
    picture["previews"] = json!([{
        "url": PICTURE, "kind": "image",
        "image": {"url": "/api/previews/x/y", "width": 120, "height": 80},
    }]);
    let mut last = message(3, "Schluss.");
    last["reactions"] = json!([{"emoji": "🎉", "user_ids": [LENA]}]);
    json!({"messages": [page, picture, last], "has_more": false})
}

fn has(harness: &Harness<'_>, role: Role, label: &str) -> bool {
    harness
        .query_all_by_role_and_label(role, label)
        .next()
        .is_some()
}

fn reactions(harness: &Harness<'_>) -> usize {
    let chips = harness.query_all_by_label_contains("🎉");
    chips.count()
}

/// Another device switches both off: the open conversation follows. The
/// links stay, also where the picture had stood for one.
#[test]
fn switched_off_elsewhere_the_open_conversation_follows() {
    let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
    let _config = TempConfig::new("message-content");
    let off = Arc::new(Mutex::new(false));
    let server = off.clone();
    let api = FakeApi::with_gateway(true, move |method, path, _| {
        if path == "/me/display-settings" {
            let on = !*server.lock();
            return Some(Reply::json(
                json!({"autoplay_gifs": true, "link_previews": on, "reactions": on}),
            ));
        }
        if path == format!("/channels/{ALLGEMEIN}/messages") && method == "GET" {
            return Some(Reply::json(history()));
        }
        workspace(method, path)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Schluss.");
    wait_until_idle(&mut harness);
    let card = "katze.png vergrößern";
    wait_for(&mut harness, "the picture", |h| {
        has(h, Role::Button, card) || has(h, Role::Link, PICTURE)
    });
    assert!(harness.query_by_label_contains("Ein Artikel").is_some());
    assert!(reactions(&harness) > 0);

    *off.lock() = true;
    api.gateway.push(json!({"op": "ds"}));
    wait_for(&mut harness, "no reactions", |h| reactions(h) == 0);
    assert!(harness.query_by_label_contains("Ein Artikel").is_none());
    assert!(!has(&harness, Role::Button, card));
    for link in [PAGE, PICTURE] {
        assert!(has(&harness, Role::Link, link), "{link}");
    }
}
