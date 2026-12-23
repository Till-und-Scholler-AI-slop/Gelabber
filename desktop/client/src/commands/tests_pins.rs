use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;

const CHANNEL: Uuid = Uuid::from_u128(5);
const MESSAGE: Uuid = Uuid::from_u128(9);

fn client(url: &str) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, CHANNEL);
    client
}

fn reads(seen: &parking_lot::Mutex<Vec<String>>) -> usize {
    let read = format!("GET /api/channels/{CHANNEL}/pins HTTP/1.1");
    seen.lock().iter().filter(|line| **line == read).count()
}

fn loaded(client: &Client) -> bool {
    let key = format!("pins:{CHANNEL}");
    client.with_state(|s| s.op(&key) == Some(&OpState::Done))
}

/// The live frame, an edit or a delete of a pinned message read the list
/// of the open conversation again; nothing else does.
#[test]
fn what_changes_a_pin_reads_the_open_list_again() {
    let (url, seen) = routes(|_| {
        let message = serde_json::json!({
            "id": MESSAGE, "channel_id": CHANNEL,
            "author": {"id": Uuid::from_u128(2), "name": "Ada"},
            "content": "Regeln", "created_at": "2026-12-19T12:00:00Z",
            "revision": 1, "created_order": 1,
        });
        let pin = serde_json::json!({"message": message, "pinned_at": "2026-12-19T13:00:00Z"});
        let pins = serde_json::json!({"pins": [pin], "unseen": true});
        ("200 OK", pins.to_string())
    });
    let client = client(&url);
    let frame = |c| {
        let (s, m) = (Uuid::from_u128(7), MESSAGE);
        GatewayEvent::Frame(ServerFrame::Pin { s, c, m, on: true })
    };
    client.on_gateway(frame(CHANNEL));
    wait("the list", || loaded(&client));
    assert!(client.with_state(|s| s.pins[&CHANNEL].unseen && s.pins[&CHANNEL].holds(MESSAGE)));

    let event = |t, message: u128| {
        GatewayEvent::Event(EventFrame {
            t,
            s: Uuid::from_u128(7),
            c: Some(CHANNEL),
            n: 1,
            ep: None,
            i: Some(Uuid::from_u128(message)),
            d: None,
            r: None,
            personal: crate::Personal::No,
        })
    };
    // Another conversation's pins are read when it opens.
    client.on_gateway(frame(Uuid::from_u128(6)));
    client.on_gateway(event(EventKind::D, 8));
    assert_eq!(reads(&seen), 1);
    client.on_gateway(event(EventKind::D, 9));
    wait("the list again", || reads(&seen) == 2 && loaded(&client));
}

/// A read that left before a newer one and answers after it does not bring
/// the old list back.
#[test]
fn an_earlier_read_answered_late_is_dropped() {
    let mut state = State::default();
    state.pin_reads.insert(CHANNEL, 2);
    state.show_pins(CHANNEL, 2, Pins::default());
    let late = Pins {
        unseen: true,
        ..Pins::default()
    };
    state.show_pins(CHANNEL, 1, late);
    assert!(!state.pins[&CHANNEL].unseen);
}

/// The 51st pin says why, and the list is read again.
#[test]
fn a_refused_pin_says_why() {
    let (url, seen) = routes(|line| match line.starts_with("PUT") {
        true => ("409 Conflict", r#"{"error":"pins_full"}"#.into()),
        false => ("200 OK", r#"{"pins":[],"unseen":false}"#.into()),
    });
    let client = client(&url);
    client.set_pin(CHANNEL, MESSAGE, true);
    wait("the list", || reads(&seen) == 1 && loaded(&client));
    let notices = client.take_notices();
    let [Notice::Failed { failed, error, .. }] = notices.as_slice() else {
        panic!("{notices:?}");
    };
    assert_eq!(*failed, gelabber_i18n::chat::pins_not_pinned());
    assert_eq!(
        crate::error_message(error.code()),
        gelabber_i18n::chat::error_pins_full()
    );
}
