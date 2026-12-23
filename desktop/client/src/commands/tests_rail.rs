//! How the account arranges its servers (GEL-189, GEL-192).

use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;
use crate::rank::Direction;
use crate::{ARRANGE_RAIL, RailFolder, RailItem, RailLayout};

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
                "description": "", "join_approval": false, "join_message_required": false,
                "role_choice": false, "needs_rules": false,
                "permissions": [], "blocked": false, "member_permissions": [],
                "rail_folder": null,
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

/// Moves `server` by `steps`, down the rail or up it.
fn step(client: &Client, server: Uuid, steps: i32) -> bool {
    let direction = if steps > 0 {
        Direction::Down
    } else {
        Direction::Up
    };
    client
        .arrange_rail(|rail| {
            (0..steps.abs()).fold(rail.clone(), |rail, _| rail.stepped(server, direction))
        })
        .is_some()
}

fn sent(seen: &parking_lot::Mutex<Vec<String>>, line: &str) -> usize {
    seen.lock().iter().filter(|l| l.starts_with(line)).count()
}

const WRITE: &str = "PUT /api/users/me/rail ";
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
    assert!(step(&client, A, 1));
    assert!(step(&client, A, 1));
    assert!(step(&client, C, -1));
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
    assert!(client.with_state(|s| s.rail_pending.is_none()));
}

#[test]
fn a_refused_folder_goes_back() {
    let (url, _) = routes(|line| {
        if line.starts_with(WRITE) {
            ("403 Forbidden", r#"{"error":"forbidden"}"#.to_owned())
        } else {
            ("500 Internal Server Error", String::new())
        }
    });
    let client = client(&url);
    let folder = RailFolder {
        id: Uuid::from_u128(0xf),
        name: None,
        color: None,
    };
    client.arrange_rail(|rail| rail.grouped(folder.clone(), &[C, A]));
    assert_eq!(shown(&client), [B, C, A]);
    assert_eq!(
        client.with_state(|s| s.rail_layout()),
        RailLayout(vec![
            RailItem::Server(B),
            RailItem::Folder(folder, vec![C, A])
        ])
    );
    wait("the refusal", || {
        client.with_state(|s| matches!(s.op(ARRANGE_RAIL), Some(OpState::Failed(_))))
    });
    assert_eq!(
        client.with_state(|s| s.rail_layout()),
        RailLayout([A, B, C].map(RailItem::Server).to_vec())
    );
    assert_eq!(
        crate::store::failure_text(ARRANGE_RAIL),
        Some("Anordnung nicht gespeichert.")
    );
}

#[test]
fn a_server_goes_nowhere_past_the_ends_or_on_an_old_server() {
    let client = client("http://127.0.0.1:9");
    assert!(!step(&client, C, 1));
    assert!(!step(&client, Uuid::from_u128(1), -1));
    // A v0.30 server sends no `rail_folder` (remove in v0.32).
    client.write(|s| s.servers.iter_mut().for_each(|v| v.rail_folder = None));
    assert!(!step(&client, C, -1));
    assert_eq!(shown(&client), [A, B, C]);
}

/// Another device of the account changed the order.
#[test]
fn the_rail_frame_reads_the_list_again() {
    let (url, seen) = routes(|_| ("200 OK", list().to_string()));
    let client = client(&url);
    client.write(|s| s.show_rail(&RailLayout([C, B, A].map(RailItem::Server).to_vec())));
    client.on_gateway(GatewayEvent::Frame(ServerFrame::Rail));
    wait("the list", || shown(&client) == [A, B, C]);
    assert_eq!(sent(&seen, READ), 1);
}
