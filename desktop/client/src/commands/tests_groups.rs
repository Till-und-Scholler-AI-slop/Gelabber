//! The frame `group` (GEL-311): the group is read again, and one that is
//! gone leaves the list and the page that shows it.

use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;
use crate::store::OpState;

/// The page shows this one; the other is joined from elsewhere.
const SHOWN: Uuid = Uuid::from_u128(0x51);
const JOINED: Uuid = Uuid::from_u128(0x52);

fn group(id: Uuid, name: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "kind": "group", "callable": false, "created_at": "2026-12-01T00:00:00Z", "name": name,
        "members": [
            {"id": Uuid::from_u128(1), "name": "Ich", "avatar_url": null, "joined_at": "2026-12-01T00:00:00Z"},
            {"id": Uuid::from_u128(2), "name": "Anna", "avatar_url": null, "joined_at": "2026-12-01T00:00:00Z"},
            {"id": Uuid::from_u128(3), "name": "Ben", "avatar_url": null, "joined_at": "2026-12-01T00:00:00Z"},
        ],
    })
}

fn answer(line: &str) -> (&'static str, String) {
    if line.starts_with(&format!("GET /api/dms/{JOINED} ")) {
        ("200 OK", group(JOINED, "Wanderfreunde").to_string())
    } else {
        (
            "404 Not Found",
            r#"{"error":"not_found","message":"x"}"#.to_owned(),
        )
    }
}

#[test]
fn a_group_frame_reads_the_group_and_a_gone_one_leaves_the_list_and_its_page() {
    let (url, _) = routes(answer);
    let client = Client::new(&url).unwrap();
    signed_in(&client, SHOWN);
    client.write(|s| {
        s.dms = vec![serde_json::from_value(group(SHOWN, "Alt")).unwrap()];
        s.read.insert(
            SHOWN,
            serde_json::from_value(serde_json::json!({
                "channel_id": SHOWN, "server_id": null, "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-12-01T00:00:00Z", "latest_order": 3,
                "unread_count": 3, "mention_count": 0, "suppress_everyone": false, "content_hidden": false,
            }))
            .unwrap(),
        );
    });
    let now: crate::models::Timestamp = "2026-12-21T00:00:00Z".parse().unwrap();
    // The tray and dock count it while it is not in front.
    assert_eq!(client.with_state(|s| s.outside_badge(None, now).count), 3);

    client.on_gateway(GatewayEvent::Frame(ServerFrame::Group { c: JOINED }));
    wait("the joined group is listed", || {
        client.with_state(|s| s.group(JOINED).is_some_and(|g| g.members.len() == 3))
    });

    client.on_gateway(GatewayEvent::Frame(ServerFrame::Group { c: SHOWN }));
    wait("the left group is gone", || {
        client.with_state(|s| s.group(SHOWN).is_none())
    });
    let key = format!("dm_load:{SHOWN}");
    wait("its page learns it is gone", || {
        client.with_state(|s| matches!(s.op(&key), Some(OpState::Failed(e)) if e.is_gone()))
    });
    assert!(client.with_state(|s| s.group(JOINED).is_some()));
    // Its unread messages no longer count anywhere.
    assert_eq!(client.with_state(|s| s.outside_badge(None, now).count), 0);
}
