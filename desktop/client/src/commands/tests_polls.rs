use std::sync::Arc;

use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;
use crate::store::Notice;

const DM: Uuid = Uuid::from_u128(5);
const POLL: Uuid = Uuid::from_u128(9);

fn poll(revision: i64, votes: [i64; 2], mine: &[usize]) -> String {
    serde_json::json!({
        "id": POLL, "channel_id": DM, "author": {"id": Uuid::from_u128(2), "name": "Ada"},
        "content": "Essen?", "created_at": "2026-12-19T12:00:00Z",
        "revision": revision, "created_order": 1,
        "poll": {
            "answers": [{"text": "Pizza", "votes": votes[0]}, {"text": "Pasta", "votes": votes[1]}],
            "multiple": false, "voters": votes[0] + votes[1],
            "ends_at": "2099-01-01T00:00:00Z", "ended_at": null, "mine": mine,
        },
    })
    .to_string()
}

fn client(url: &str) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, DM);
    client.write(|s| s.apply_message(serde_json::from_str(&poll(1, [1, 0], &[])).unwrap()));
    client
}

fn shown(client: &Client) -> (i64, Option<Vec<usize>>) {
    client.with_state(|s| {
        let poll = s.shown_poll(s.find_message(POLL).unwrap()).unwrap();
        (poll.voters, poll.mine)
    })
}

fn settled(client: &Client) -> bool {
    client.with_state(|s| s.poll_votes.is_empty())
}

#[test]
fn quick_clicks_end_in_the_last_one() {
    let server = Arc::new(parking_lot::Mutex::new(()));
    let (busy, held) = (server.clone(), server.lock());
    let (url, seen) = routes(move |line| {
        drop(busy.lock());
        let answer = if line.contains("/votes/1") {
            poll(3, [1, 1], &[1])
        } else {
            poll(2, [2, 0], &[0])
        };
        ("200 OK", answer)
    });
    let client = client(&url);
    client.toggle_poll_vote(POLL, 0);
    client.toggle_poll_vote(POLL, 1);
    // Before any answer.
    assert_eq!(shown(&client), (2, Some(vec![1])));
    drop(held);
    wait("the votes settle", || settled(&client));
    assert_eq!(shown(&client), (2, Some(vec![1])));
    let last = format!("PUT /api/messages/{POLL}/poll/votes/1 HTTP/1.1");
    assert_eq!(seen.lock().last(), Some(&last));
}

#[test]
fn a_refused_vote_goes_back_and_says_so() {
    let server = Arc::new(parking_lot::Mutex::new(()));
    let (busy, held) = (server.clone(), server.lock());
    let (url, _) = routes(move |line| {
        drop(busy.lock());
        match line.starts_with("PUT") {
            true => (
                "422 Unprocessable Entity",
                r#"{"error":"validation_failed","fields":{"poll":"ended"}}"#.into(),
            ),
            false => ("500 Internal Server Error", String::new()),
        }
    });
    let client = client(&url);
    client.toggle_poll_vote(POLL, 0);
    assert_eq!(shown(&client), (2, Some(vec![0])));
    drop(held);
    wait("the vote settles", || settled(&client));
    assert_eq!(shown(&client), (1, Some(vec![])));
    let notices = client.take_notices();
    assert!(
        matches!(notices.as_slice(), [Notice::Failed { .. }]),
        "{notices:?}"
    );
}

/// The line under an ended poll counts as unread and raises nothing else.
#[test]
fn a_line_of_the_server_raises_no_notice() {
    let (url, _) = routes(|_| ("500 Internal Server Error", String::new()));
    let client = client(&url);
    let mut line: serde_json::Value = serde_json::from_str(&poll(1, [0, 0], &[])).unwrap();
    line["id"] = Uuid::from_u128(10).to_string().into();
    line["poll"] = serde_json::Value::Null;
    line["mentions"] = serde_json::json!([Uuid::from_u128(1)]);
    line["system"] = serde_json::json!({"kind": "poll_ended", "params": {}});
    client.on_gateway(GatewayEvent::Event(EventFrame {
        t: EventKind::C,
        s: Uuid::from_u128(7),
        c: Some(DM),
        n: 1,
        ep: None,
        i: None,
        d: Some(line),
        r: None,
        personal: crate::Personal::No,
    }));
    assert!(client.with_state(|s| s.find_message(Uuid::from_u128(10)).is_some()));
    assert!(client.take_notices().is_empty());
}
