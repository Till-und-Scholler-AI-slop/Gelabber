//! The server's overview in the running app, against the stand-in API.

use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, launcher, painted_texts, wait_for, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const RELAY: &str = "00000000-0000-4000-8000-00000000007b";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";

fn unread(channel: &str, count: u64) -> Value {
    json!({
        "channel_id": channel, "server_id": HOME, "read_message_id": null,
        "read_at": null, "read_order": null,
        "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
        "suppress_everyone": false, "content_hidden": false, "unread_count": count, "mention_count": 0
    })
}

fn relay() -> Value {
    json!({"id": RELAY, "name": "Relay", "avatar_url": null, "bot": true})
}

fn message(n: u64, channel: &str, author: &Value, content: &str) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000002e{n}"),
        "channel_id": channel, "author": author, "content": content,
        "created_at": "2026-11-05T16:21:00Z", "edited_at": null,
        "revision": 0, "created_order": n,
    })
}

/// GEL-292: a bot's name has its label on a card, on the one line of a busy
/// channel and under a shared file; a person's has none.
#[test]
fn a_bots_name_is_labelled_wherever_it_shows() {
    let _config = TempConfig::new("overview-bot");
    let api = FakeApi::start(true, |method, path, _| {
        let messages = |list: Value| Reply::json(json!({"messages": list, "has_more": false}));
        let jonas = json!({"id": JONAS, "name": "Jonas", "avatar_url": null});
        Some(match (method, path) {
            ("GET", "/messages/unread") => {
                Reply::json(json!([unread(ALLGEMEIN, 2), unread(LOUNGE, 12)]))
            }
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => messages(json!([
                message(4, ALLGEMEIN, &jonas, "Baut es?"),
                message(5, ALLGEMEIN, &relay(), "Gebaut"),
            ])),
            ("GET", p) if p == format!("/channels/{LOUNGE}/messages") => {
                messages(json!([message(3, LOUNGE, &relay(), "Ausgeliefert")]))
            }
            ("GET", p) if p == format!("/servers/{HOME}/attachments") => Reply::json(json!([{
                "id": "00000000-0000-4000-8000-0000000003f1",
                "filename": "bericht.pdf", "content_type": "application/pdf", "size": 2048,
                "message_id": "00000000-0000-4000-8000-0000000002e1",
                "channel_id": ALLGEMEIN, "author": relay(),
                "created_at": "2026-11-05T16:21:00Z",
            }])),
            _ => return workspace(method, path),
        })
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    wait_for(&mut harness, "the cards and the file", |h| {
        let texts = painted_texts(h);
        let shows = |said: &str| texts.iter().any(|(text, _)| text.contains(said));
        ["Baut es?", "Gebaut", "Ausgeliefert", "bericht.pdf"]
            .into_iter()
            .all(shows)
    });
    wait_until_idle(&mut harness);
    let texts = painted_texts(&harness);
    let of = |said: &str| -> Vec<egui::Rect> {
        let found = texts.iter().filter(|(text, _)| text == said);
        found.map(|(_, rect)| *rect).collect()
    };
    let (names, labels) = (of("Relay"), of("Bot"));
    assert_eq!(names.len(), 3, "{texts:?}");
    assert_eq!(labels.len(), 3, "{texts:?}");
    for name in names {
        let beside = labels.iter().any(|label| {
            (label.center().y - name.center().y).abs() < 4.0
                && (0.0..24.0).contains(&(label.left() - name.right()))
        });
        assert!(beside, "{name:?} {labels:?}");
    }
}
