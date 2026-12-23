use std::sync::Arc;

use serde_json::json;

use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;
use crate::whiteboard::{BoardColor, BoardShape};

const SERVER: Uuid = Uuid::from_u128(7);
const ADA: Uuid = Uuid::from_u128(2);

type Log = Arc<parking_lot::Mutex<Vec<serde_json::Value>>>;

/// Signed in with the board of [`SERVER`] open, the requests `answer`
/// gets, and the frames the client sent.
fn open(
    answer: fn(&str) -> (&'static str, String),
) -> (Client, Arc<parking_lot::Mutex<Vec<String>>>, Log) {
    let (url, seen) = routes(answer);
    let client = Client::new(&url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    let sent = Log::default();
    let log = sent.clone();
    client.set_frame_tap(Some(Arc::new(move |frame| {
        log.lock().push(serde_json::to_value(frame).unwrap());
    })));
    client.show_whiteboard(Some(SERVER));
    client.show_whiteboard(Some(SERVER));
    (client, seen, sent)
}

fn frame(client: &Client, frame: serde_json::Value) {
    client.on_gateway(GatewayEvent::Frame(serde_json::from_value(frame).unwrap()));
}

fn boards(sent: &Log) -> Vec<serde_json::Value> {
    let sent = sent.lock();
    sent.iter().filter(|f| f["op"] == "wb").cloned().collect()
}

fn element(n: u128, revision: u64) -> serde_json::Value {
    json!({
        "id": Uuid::from_u128(n), "author_id": ADA, "z": n, "revision": revision,
        "kind": "note", "data": {"color": "blue", "x": 0, "y": 0, "text": "Hallo"}
    })
}

fn board(line: &str) -> (&'static str, String) {
    let (revision, elements) = if line.contains("since=0 ") {
        (4, vec![element(1, 2)])
    } else {
        (6, vec![element(5, 5), element(6, 6)])
    };
    let page = json!({
        "revision": revision, "floor": 0, "more": false, "limit": 5000,
        "elements": elements, "removed": [],
    });
    ("200 OK", page.to_string())
}

fn shown(client: &Client) -> usize {
    client.with_state(|s| s.whiteboard(SERVER).map_or(0, |b| b.shown().len()))
}

/// The answer to `wb` starts the read, a change that stays missing is read,
/// and a new socket or a resync opens the board again.
#[test]
fn an_open_board_is_read_and_stays_open() {
    let (client, seen, sent) = open(board);
    let on = json!({"op": "wb", "s": SERVER, "on": true});
    assert_eq!(boards(&sent), std::slice::from_ref(&on));
    assert!(seen.lock().is_empty());
    let opened = |n: u64| {
        frame(
            &client,
            json!({"op": "wb", "s": SERVER, "n": n, "on": true}),
        )
    };
    opened(4);
    wait("the board", || shown(&client) == 1);
    frame(
        &client,
        json!({"op": "wb", "s": SERVER, "n": 6, "set": element(6, 6)}),
    );
    assert_eq!(shown(&client), 2);
    wait("the missing change", || shown(&client) == 3);
    let asked = |since: u64| format!("GET /api/servers/{SERVER}/whiteboard?since={since} HTTP/1.1");
    assert_eq!(*seen.lock(), [asked(0), asked(4)]);

    client.on_gateway(GatewayEvent::Resync);
    client.on_gateway(GatewayEvent::Ready);
    assert_eq!(boards(&sent), [on.clone(), on.clone(), on]);
    client.show_whiteboard(None);
    let off = json!({"op": "wb", "s": SERVER, "on": false});
    assert_eq!(boards(&sent).last(), Some(&off));
    assert!(client.with_state(|s| s.whiteboard(SERVER).is_none()));
}

/// Its `err` is about the board: the server stays subscribed and listed.
#[test]
fn a_refused_board_leaves_the_server_alone() {
    let (client, _, _) = open(board);
    let refused = |r: Option<&str>| {
        frame(
            &client,
            json!({"op": "err", "e": "not_found", "r": r, "s": SERVER}),
        );
        client.with_state(|s| s.gateway_error.is_some())
    };
    assert!(!refused(Some("whiteboard")));
    assert!(client.with_state(|s| s.whiteboard(SERVER).unwrap().failed()));
    assert!(refused(None));
}

/// What was drawn is sent after the page closed too; a refused element
/// goes again and says why.
#[test]
fn own_changes_are_sent_in_their_order() {
    let (client, seen, _) = open(|line| {
        if line.starts_with("PUT ") && line.contains("000003 ") {
            (
                "409 Conflict",
                json!({"error": "whiteboard_full"}).to_string(),
            )
        } else if line.starts_with("DELETE ") {
            ("204 No Content", String::new())
        } else {
            ("200 OK", element(2, 9).to_string())
        }
    });
    let shape = BoardShape::Note {
        color: BoardColor::Text,
        x: 1,
        y: 2,
        text: "Hallo".into(),
    };
    let id = Uuid::from_u128;
    client.put_on_whiteboard(SERVER, id(2), shape.clone(), None);
    client.put_on_whiteboard(SERVER, id(3), shape.clone(), None);
    client.take_off_whiteboard(SERVER, id(4));
    assert_eq!(shown(&client), 2);
    client.show_whiteboard(None);
    wait("the changes", || seen.lock().len() == 3 && !client.busy());
    let path = |n| {
        format!(
            "/api/servers/{SERVER}/whiteboard/elements/{} HTTP/1.1",
            id(n)
        )
    };
    let expected = [
        format!("PUT {}", path(2)),
        format!("PUT {}", path(3)),
        format!("DELETE {}", path(4)),
    ];
    assert_eq!(*seen.lock(), expected);
    let notices = client.take_notices();
    assert!(
        matches!(&notices[..], [Notice::Failed { error, .. }] if error.code() == "whiteboard_full"),
        "{notices:?}"
    );
    assert!(client.with_state(|s| s.whiteboards.is_empty()));
}

/// The own cursor from another device is none of the others', and one
/// without a place is gone.
#[test]
fn cursors_of_others_come_and_go() {
    let (client, _, _) = open(board);
    let cursors = || {
        client.with_state(|s| {
            let board = s.whiteboard(SERVER).unwrap();
            board
                .cursors()
                .map(|(u, c)| (u, c.x, c.y))
                .collect::<Vec<_>>()
        })
    };
    let me = client.with_state(|s| s.me().unwrap().id);
    for user in [me, ADA] {
        frame(
            &client,
            json!({"op": "wbc", "s": SERVER, "u": user, "x": 12, "y": -40}),
        );
    }
    assert_eq!(cursors(), [(ADA, 12, -40)]);
    let later = std::time::Instant::now() + crate::store::CURSOR_KEPT;
    assert!(client.with_state(|s| s.board_cursors_old(later)));
    frame(&client, json!({"op": "wbc", "s": SERVER, "u": ADA}));
    assert_eq!(cursors(), []);
}
