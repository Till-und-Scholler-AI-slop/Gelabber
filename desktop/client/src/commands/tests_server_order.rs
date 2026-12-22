//! The account's own order of its servers (GEL-189).

use super::tests::{routes, signed_in, wait};
use super::*;
use crate::ORDER_SERVERS;
use crate::gateway::GatewayEvent;

const A: Uuid = Uuid::from_u128(0xa);
const B: Uuid = Uuid::from_u128(0xb);
const C: Uuid = Uuid::from_u128(0xc);

/// The list as the server keeps it all along: A, B, C.
fn list() -> serde_json::Value {
    [A, B, C]
        .map(|id| {
            serde_json::json!({
                "id": id, "name": "S", "owner_id": Uuid::from_u128(9),
                "icon_url": null, "created_at": "2026-12-01T00:00:00Z", "role": "member",
                "default_notify_level": "all", "afk_timeout_s": 900,
                "permissions": [], "blocked": false, "member_permissions": [],
                "rail_position": null,
            })
        })
        .to_vec()
        .into()
}

fn client(url: &str) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.write(|s| s.servers = serde_json::from_value(list()).unwrap());
    client
}

fn shown(client: &Client) -> Vec<Uuid> {
    client.with_state(|s| s.servers.iter().map(|v| v.id).collect())
}

fn sent(seen: &parking_lot::Mutex<Vec<String>>, line: &str) -> usize {
    seen.lock().iter().filter(|l| l.starts_with(line)).count()
}

const WRITE: &str = "PUT /api/users/me/server-order ";
const READ: &str = "GET /api/servers ";

/// Three moves before the first answer: the last order shows all the while,
/// also over a read of the list, and is written after the first as one.
#[test]
fn moves_made_while_one_is_written_go_after_it_as_one() {
    let (url, seen) = routes(|line| {
        if line.starts_with(READ) {
            return ("200 OK", list().to_string());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        ("204 No Content", String::new())
    });
    let client = client(&url);
    assert!(client.move_server(A, 1));
    assert!(client.move_server(A, 2));
    assert!(client.move_server(C, 0));
    assert_eq!(shown(&client), [C, B, A]);
    client.write(|s| {
        s.server_list_reads_sent += 1;
        let read = s.server_list_reads_sent;
        s.show_servers(read, serde_json::from_value(list()).unwrap());
    });
    assert_eq!(shown(&client), [C, B, A]);
    wait("the writes", || !client.busy());
    assert_eq!(sent(&seen, WRITE), 2);
    // The list is read once they are through.
    assert_eq!(sent(&seen, READ), 1);
    assert!(client.with_state(|s| s.server_order.is_none()));
}

#[test]
fn a_refused_order_goes_back() {
    let (url, _) = routes(|line| {
        if line.starts_with(WRITE) {
            ("403 Forbidden", r#"{"error":"forbidden"}"#.to_owned())
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = client(&url);
    assert!(client.move_server(C, 0));
    assert_eq!(shown(&client), [C, A, B]);
    wait("the refusal", || {
        client.with_state(|s| matches!(s.op(ORDER_SERVERS), Some(OpState::Failed(_))))
    });
    assert_eq!(shown(&client), [A, B, C]);
    assert_eq!(
        crate::store::failure_text(ORDER_SERVERS),
        Some("Reihenfolge nicht gespeichert.")
    );
}

#[test]
fn a_server_goes_nowhere_past_the_ends_or_without_an_order() {
    let client = client("http://127.0.0.1:9");
    assert!(!client.move_server(C, 3));
    assert!(!client.move_server(C, 2));
    assert!(!client.move_server(Uuid::from_u128(1), 0));
    // A v0.30 server sends no `rail_position` (remove in v0.32).
    client.write(|s| s.servers.iter_mut().for_each(|v| v.rail_position = None));
    assert!(!client.move_server(C, 0));
    assert_eq!(shown(&client), [A, B, C]);
}

/// Another device of the account changed the order.
#[test]
fn the_order_frame_reads_the_list_again() {
    let (url, seen) = routes(|_| ("200 OK", list().to_string()));
    let client = client(&url);
    client.write(|s| s.sort_servers(&[C, B, A]));
    client.on_gateway(GatewayEvent::Frame(ServerFrame::ServerOrder));
    wait("the list", || shown(&client) == [A, B, C]);
    assert_eq!(sent(&seen, READ), 1);
}
