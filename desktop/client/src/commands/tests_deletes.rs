use std::time::Duration;

use super::tests::{routes, signed_in, wait};
use super::*;
use crate::Arc;
use crate::store::Undo;

const CHANNEL: Uuid = Uuid::from_u128(5);
const MESSAGE: Uuid = Uuid::from_u128(9);

/// A client that shows [`MESSAGE`], and the requests it sends.
fn client(answer: &'static str) -> (Client, Arc<parking_lot::Mutex<Vec<String>>>) {
    let (url, seen) = routes(move |_| (answer, r#"{"error":"forbidden"}"#.into()));
    let client = Client::new(&url).unwrap();
    signed_in(&client, CHANNEL);
    let message = serde_json::json!({
        "id": MESSAGE, "channel_id": CHANNEL,
        "author": {"id": Uuid::from_u128(1), "name": "Ich"},
        "content": "Hallo", "created_at": "2026-12-19T12:00:00Z",
        "revision": 1, "created_order": 1,
    });
    let message = serde_json::from_value(message).unwrap();
    client.write(|s| s.channel_mut(CHANNEL).upsert(message));
    (client, seen)
}

fn shown(client: &Client) -> bool {
    client.with_state(|s| !s.messages(CHANNEL).unwrap().messages.is_empty())
}

fn deletes(seen: &parking_lot::Mutex<Vec<String>>) -> usize {
    let seen = seen.lock();
    seen.iter().filter(|l| l.starts_with("DELETE")).count()
}

#[test]
fn a_delete_taken_back_never_leaves() {
    let (client, seen) = client("204 No Content");
    client.set_undo_time(Duration::from_secs(60));
    client.delete_with_undo(MESSAGE, "Gelöscht".into());
    assert!(!shown(&client));
    let notices = client.take_notices();
    let [Notice::Undoable { undo, .. }] = notices.as_slice() else {
        panic!("{notices:?}");
    };
    assert_eq!(*undo, Undo::Deleted(MESSAGE));
    client.undo_delete(MESSAGE);
    assert!(shown(&client));
    client.finish_deletes();
    assert_eq!(deletes(&seen), 0);
}

#[test]
fn a_refused_delete_brings_the_message_back() {
    let (client, seen) = client("403 Forbidden");
    client.set_undo_time(Duration::ZERO);
    client.delete_with_undo(MESSAGE, "Gelöscht".into());
    wait("the message again", || {
        deletes(&seen) == 1 && shown(&client)
    });
    wait("why", || {
        let notices = client.take_notices();
        notices.iter().any(|n| matches!(n, Notice::Failed { .. }))
    });
}
