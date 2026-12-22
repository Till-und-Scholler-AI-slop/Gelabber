//! Moving channels and categories in the channel list (GEL-174).

use super::tests::{routes, signed_in, wait};
use super::*;
use crate::list_moves::testing::{id, listed, server_of};
use crate::rank::Direction;
use crate::{ListRow, MOVE_IN_LIST, ServerDetail};

const SERVER: Uuid = Uuid::from_u128(1);
const LINE: &str = "t u | X: a | Y:";

fn client(url: &str, detail: ServerDetail) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.write(|s| {
        s.servers = vec![detail.server.clone()];
        s.server_details.insert(SERVER, detail);
    });
    client
}

fn shown(client: &Client) -> String {
    client.with_state(|s| listed(s.detail(SERVER).unwrap()))
}

fn down(client: &Client, row: ListRow) -> bool {
    client
        .move_in_list(SERVER, |detail| detail.stepped(row, Direction::Down, &[]))
        .is_some()
}

fn failed(client: &Client) -> bool {
    let op = format!("{MOVE_IN_LIST}:{SERVER}");
    client.with_state(|s| matches!(s.op(&op), Some(OpState::Failed(_))))
}

fn sent(seen: &parking_lot::Mutex<Vec<String>>, method: &str) -> Vec<String> {
    let seen = seen.lock();
    let lines = seen.iter().filter(|line| line.starts_with(method));
    lines
        .map(|line| line.split(' ').nth(1).unwrap().to_owned())
        .collect()
}

/// Moves in a row are shown at once and written one after another. A read
/// that answers meanwhile holds an order from between: it is not shown, and
/// the server is read once more after the last.
#[test]
fn moves_in_a_row_are_written_one_after_another() {
    let (url, seen) = routes(|line| {
        if line.starts_with("GET ") {
            let between = server_of("u | X: a t | Y:");
            return ("200 OK", serde_json::to_string(&between).unwrap());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        ("204 No Content", String::new())
    });
    let client = client(&url, server_of(LINE));
    for _ in 0..3 {
        assert!(down(&client, ListRow::Channel(id("t"))));
    }
    assert!(down(&client, ListRow::Category(id("X"))));
    assert_eq!(shown(&client), "u | Y: | X: a t");
    client.refresh_server(SERVER);
    wait("the read", || !sent(&seen, "GET").is_empty());
    assert_eq!(shown(&client), "u | Y: | X: a t");
    wait("the writes", || !client.busy());
    let channel = format!("/api/channels/{}/position", id("t"));
    let category = format!("/api/categories/{}/position", id("X"));
    assert_eq!(
        sent(&seen, "PUT"),
        [channel.clone(), channel.clone(), channel, category]
    );
    assert_eq!(sent(&seen, "GET").len(), 2);
    assert_eq!(shown(&client), "u | X: a t | Y:");
}

#[test]
fn a_refused_move_goes_back() {
    let (url, _) = routes(|line| {
        if line.starts_with("PUT ") {
            ("403 Forbidden", r#"{"error":"forbidden"}"#.to_owned())
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = client(&url, server_of(LINE));
    assert!(down(&client, ListRow::Channel(id("t"))));
    assert_eq!(shown(&client), "u t | X: a | Y:");
    wait("the refusal", || failed(&client));
    assert_eq!(shown(&client), LINE);
    assert_eq!(
        crate::store::failure_text(&format!("{MOVE_IN_LIST}:{SERVER}")),
        Some("Nicht verschoben.")
    );
}

#[test]
fn nothing_moves_past_the_end_or_on_an_old_server() {
    let mut detail = server_of(LINE);
    let client = client("http://127.0.0.1:9", detail.clone());
    assert!(!down(&client, ListRow::Category(id("Y"))));
    // A v0.30 server sends no `rail_folder` (remove in v0.32).
    detail.server.rail_folder = None;
    client.write(|s| s.server_details.insert(SERVER, detail));
    assert!(!down(&client, ListRow::Channel(id("t"))));
    assert_eq!(shown(&client), LINE);
}
