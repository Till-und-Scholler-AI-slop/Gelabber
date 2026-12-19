use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;
use crate::store::SavedView;
use serde_json::{Value, json};

const CHANNEL: Uuid = Uuid::from_u128(5);
const MESSAGE: Uuid = Uuid::from_u128(9);

fn mark(remind_at: Option<&str>, due: bool) -> Value {
    json!({"message_id": MESSAGE, "remind_at": remind_at, "due": due})
}

fn saved(content: &str) -> Value {
    json!({
        "message": {
            "id": MESSAGE, "channel_id": CHANNEL,
            "author": {"id": Uuid::from_u128(2), "name": "Ada"},
            "content": content, "created_at": "2026-12-19T12:00:00Z",
            "revision": 1, "created_order": 1,
        },
        "server_id": null, "server_name": null, "channel_name": null, "channel_kind": "dm",
        "peer": {"id": Uuid::from_u128(2), "name": "Ada"},
    })
}

fn list(rows: &[Value]) -> String {
    json!({ "bookmarks": rows }).to_string()
}

fn row(saved: Value) -> Value {
    let mut row = mark(None, false);
    row["created_at"] = json!("2026-12-19T13:00:00Z");
    row["saved"] = saved;
    row
}

/// Signed in at a server that keeps bookmarks.
fn client(url: &str) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, CHANNEL);
    client
        .http()
        .note_server(&json!({"server_version": "0.24.0", "bookmarks": true}));
    client
}

fn settled(client: &Client) {
    wait("every request", || !client.busy());
}

/// A due reminder comes as a notice, once, and the marks are read again; a
/// frame without one only reads them.
#[test]
fn a_frame_reads_the_bookmarks_again_and_may_bring_a_reminder() {
    let (url, seen) = routes(|_| {
        let marks = json!({"marks": [mark(Some("2026-12-19T14:00:00Z"), true)]});
        ("200 OK", marks.to_string())
    });
    let client = client(&url);
    let frame = |text: &str| GatewayEvent::Frame(serde_json::from_str(text).unwrap());
    client.on_gateway(frame(r#"{"op":"bm"}"#));
    settled(&client);
    assert_eq!(client.with_state(|s| s.reminders_due()), 1);
    client.on_gateway(frame(
        r#"{"op":"bm","n":{"id":"00000000-0000-0000-0000-000000000001","message":"00000000-0000-0000-0000-000000000009","channel":"00000000-0000-0000-0000-000000000005","from":{"id":"00000000-0000-0000-0000-000000000002","name":"Ada","avatar_url":null},"excerpt":"Hallo","at":"2026-12-19T14:00:00Z"}}"#,
    ));
    settled(&client);
    let mut handled = 0;
    let notices = client.with_state(|s| s.reminders_arrived.since(&mut handled));
    let [notice] = notices.as_slice() else {
        panic!("{notices:?}");
    };
    assert_eq!((notice.message, notice.server), (MESSAGE, None));
    assert!(client.with_state(|s| s.reminders_arrived.since(&mut handled).is_empty()));
    assert_eq!(
        seen.lock().as_slice(),
        ["GET /api/me/bookmarks/marks HTTP/1.1"; 2]
    );
}

/// A server before v0.24 is not asked, so nothing of them shows.
#[test]
fn a_server_without_bookmarks_is_not_asked() {
    let (url, seen) = routes(|_| ("404 Not Found", r#"{"error":"not_found"}"#.into()));
    let client = client(&url);
    client
        .http()
        .note_server(&json!({"server_version": "0.23.0"}));
    client.load_bookmarks();
    settled(&client);
    assert!(seen.lock().is_empty());
    assert_eq!(client.with_state(|s| s.bookmarks.clone()), None);
}

/// The messages themselves are read while the list is open, and dropped
/// when it closes: the account may no longer read them by the next time.
#[test]
fn the_list_is_kept_only_while_it_is_open() {
    let (url, _) = routes(|line| match line.contains("/marks") {
        true => ("200 OK", json!({"marks": [mark(None, false)]}).to_string()),
        false => ("200 OK", list(&[row(saved("Hallo"))])),
    });
    let client = client(&url);
    client.open_saved();
    settled(&client);
    let SavedView::Shown(rows) = client.with_state(|s| s.saved.clone()) else {
        panic!("not shown");
    };
    assert_eq!(rows[0].saved.as_ref().unwrap().message.content, "Hallo");
    assert!(client.with_state(|s| s.bookmark(MESSAGE).is_some()));
    client.close_saved();
    client.load_bookmarks();
    settled(&client);
    assert_eq!(client.with_state(|s| s.saved.clone()), SavedView::Closed);
    client.open_saved();
    assert_eq!(client.with_state(|s| s.saved.clone()), SavedView::Loading);
}

/// A message out of reach keeps its row, so that it can be removed.
#[test]
fn a_row_without_its_message_reads() {
    let rows: SavedMessages = serde_json::from_str(&list(&[row(Value::Null)])).unwrap();
    assert_eq!(rows.bookmarks[0].bookmark.message_id, MESSAGE);
    assert_eq!(rows.bookmarks[0].saved, None);
}

/// "Remind me" saves a message that is not, and moves the reminder of one
/// that is.
#[test]
fn a_reminder_saves_the_message_or_moves_its_time() {
    let (url, seen) = routes(|line| match line.starts_with("GET") {
        true => {
            let marks = json!({"marks": [mark(Some("2026-12-20T08:00:00Z"), false)]});
            ("200 OK", marks.to_string())
        }
        false => (
            "200 OK",
            mark(Some("2026-12-20T08:00:00Z"), false).to_string(),
        ),
    });
    let client = client(&url);
    let at = "2026-12-20T08:00:00Z".parse().unwrap();
    for _ in 0..2 {
        client.change_bookmark(MESSAGE, BookmarkChange::Remind(at));
        settled(&client);
    }
    let changes: Vec<_> = seen
        .lock()
        .iter()
        .filter(|line| !line.starts_with("GET"))
        .cloned()
        .collect();
    assert_eq!(
        changes,
        [
            format!("PUT /api/me/bookmarks/{MESSAGE} HTTP/1.1"),
            format!("PATCH /api/me/bookmarks/{MESSAGE} HTTP/1.1"),
        ]
    );
}

/// The 501st says to remove some first; a reminder's dialog shows its own
/// failure.
#[test]
fn a_refused_bookmark_says_why() {
    let (url, _) = routes(|line| match line.starts_with("PUT") {
        true => ("409 Conflict", r#"{"error":"bookmarks_full"}"#.into()),
        false => ("200 OK", r#"{"marks":[]}"#.into()),
    });
    let client = client(&url);
    client.change_bookmark(MESSAGE, BookmarkChange::Save);
    settled(&client);
    let notices = client.take_notices();
    let [Notice::Failed { failed, error, .. }] = notices.as_slice() else {
        panic!("{notices:?}");
    };
    assert_eq!(*failed, gelabber_i18n::chat::bookmarks_not_saved());
    assert_eq!(
        crate::error_message(error.code()),
        gelabber_i18n::chat::error_bookmarks_full()
    );
    let remind = BookmarkChange::Remind("2026-12-20T08:00:00Z".parse().unwrap());
    client.change_bookmark(MESSAGE, remind);
    settled(&client);
    assert!(client.take_notices().is_empty());
    assert!(client.with_state(|s| matches!(s.op(&remind.op(MESSAGE)), Some(OpState::Failed(_)))));
}
