use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;
use crate::store::SharedRead;

const CHANNEL: Uuid = Uuid::from_u128(5);

/// Two pages of media, the second after one without an entry, and one page
/// of links. Message 9 has a file, 8 another one, 7 an address.
fn answer(line: &str) -> (&'static str, String) {
    let author = serde_json::json!({"id": Uuid::from_u128(2), "name": "Ada"});
    let entry = |message: u128| {
        serde_json::json!({
            "id": Uuid::from_u128(message + 100), "filename": format!("{message}.png"),
            "content_type": "image/png", "size": 5,
            "message_id": Uuid::from_u128(message), "channel_id": CHANNEL,
            "author": author, "created_at": "2026-12-19T12:00:00Z",
        })
    };
    let body = if line.contains("/links") {
        serde_json::json!({"links": [{
            "url": "https://example.org/", "message_id": Uuid::from_u128(7),
            "author": author, "created_at": "2026-12-19T11:00:00Z",
        }]})
    } else if line.contains("before=1%7Ca%3Ab") {
        serde_json::json!({"files": [], "before": "2|b"})
    } else if line.contains("before=2%7Cb") {
        serde_json::json!({"files": [entry(8)]})
    } else {
        serde_json::json!({"files": [entry(9)], "before": "1|a:b"})
    };
    ("200 OK", body.to_string())
}

fn client(url: &str) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, CHANNEL);
    client
}

fn listed(client: &Client, kind: SharedKind) -> Vec<u128> {
    client.with_state(|s| {
        let entries = s.shared.get(&(CHANNEL, kind)).map(|list| &list.entries);
        let entries = entries.into_iter().flat_map(|entries| entries.iter());
        entries.map(|entry| entry.message().as_u128()).collect()
    })
}

fn read(client: &Client, kind: SharedKind, read: SharedRead) {
    client.read_shared(CHANNEL, kind, read);
    settled(client);
}

fn settled(client: &Client) {
    wait("the lists", || {
        client.with_state(|s| s.shared.values().all(|list| list.loading.is_none()))
    });
}

/// How often pages of `list` were asked for.
fn asked(seen: &parking_lot::Mutex<Vec<String>>, list: &str) -> usize {
    let path = format!("GET /api/channels/{CHANNEL}/{list}");
    seen.lock()
        .iter()
        .filter(|line| line.starts_with(&path))
        .count()
}

/// Each page is asked for with the cursor of the one before, also after a
/// page without an entry; reading again brings as much as was shown.
#[test]
fn a_shared_list_is_read_page_by_page() {
    let (url, seen) = routes(answer);
    let client = client(&url);
    let media = SharedKind::Media;
    read(&client, media, SharedRead::Shown);
    assert_eq!(listed(&client, media), [9]);
    read(&client, media, SharedRead::Next);
    assert_eq!(listed(&client, media), [9]);
    read(&client, media, SharedRead::Next);
    assert_eq!(listed(&client, media), [9, 8]);
    // That was the last one.
    client.read_shared(CHANNEL, media, SharedRead::Next);
    assert_eq!(asked(&seen, "attachments?kind=media"), 3);

    read(&client, media, SharedRead::Shown);
    assert_eq!(listed(&client, media), [9, 8]);
    assert_eq!(asked(&seen, "attachments?kind=media"), 6);
}

fn event(t: EventKind, message: u128, content: &str, files: serde_json::Value) -> GatewayEvent {
    let message = Uuid::from_u128(message);
    GatewayEvent::Event(EventFrame {
        t,
        s: Uuid::from_u128(7),
        c: Some(CHANNEL),
        n: 1,
        ep: None,
        i: Some(message),
        d: Some(serde_json::json!({
            "id": message, "channel_id": CHANNEL,
            "author": {"id": Uuid::from_u128(2), "name": "Ada"},
            "content": content, "attachments": files,
            "created_at": "2026-12-19T12:30:00Z", "revision": 1, "created_order": 1,
        })),
        r: None,
        personal: crate::Personal::No,
    })
}

/// What can change an open list reads it again; nothing else does, and
/// nothing once the details are closed.
#[test]
fn what_changes_an_open_list_reads_it_again() {
    let (url, seen) = routes(answer);
    let client = client(&url);
    read(&client, SharedKind::Media, SharedRead::Shown);
    read(&client, SharedKind::Links, SharedRead::Shown);
    let none = || serde_json::json!([]);
    let reads = || (asked(&seen, "attachments"), asked(&seen, "links"));
    let then = |event, expected: (usize, usize)| {
        client.on_gateway(event);
        wait("the reads", || reads() == expected);
        settled(&client);
    };

    then(event(EventKind::C, 20, "Nur Text", none()), (1, 1));
    then(event(EventKind::E, 20, "Immer noch", none()), (1, 1));
    then(
        event(EventKind::C, 21, "Schaut: https://example.org", none()),
        (1, 2),
    );
    // An address added to a message that is not listed.
    then(
        event(EventKind::E, 20, "Doch: https://example.org", none()),
        (1, 3),
    );
    let file = serde_json::json!([{"id": Uuid::from_u128(1), "filename": "a.png",
                                   "content_type": "image/png", "size": 1}]);
    then(event(EventKind::C, 22, "", file.clone()), (2, 3));
    // The messages listed.
    then(event(EventKind::E, 7, "Ohne Adresse", none()), (2, 4));
    then(event(EventKind::D, 9, "", none()), (3, 4));
    client.on_gateway(GatewayEvent::Gap(crate::models::Topic::channel(
        Uuid::from_u128(7),
        CHANNEL,
    )));
    // This server fails the rest of the recovery, which is then tried again.
    wait("the reads after the gap", || {
        reads().0 >= 4 && reads().1 >= 5
    });

    client.close_shared();
    client.on_gateway(event(EventKind::C, 23, "", file));
    assert!(client.with_state(|s| s.shared.is_empty()));
}

/// A failed read is not repeated by itself and keeps what is shown.
#[test]
fn a_failed_page_keeps_the_list() {
    let (url, seen) = routes(|line| match line.contains("before=") {
        true => (
            "429 Too Many Requests",
            r#"{"error":"rate_limited"}"#.into(),
        ),
        false => answer(line),
    });
    let client = client(&url);
    let media = SharedKind::Media;
    read(&client, media, SharedRead::Shown);
    read(&client, media, SharedRead::Next);
    let failed = client.with_state(|s| s.shared[&(CHANNEL, media)].failed);
    assert_eq!(failed, Some(SharedRead::Next));
    assert_eq!(listed(&client, media), [9]);
    assert_eq!(asked(&seen, "attachments"), 2);
}

/// The answer to a read of details closed meanwhile, or of an earlier read,
/// does not count.
#[test]
fn a_late_answer_is_dropped() {
    let mut state = State::default();
    let media = SharedKind::Media;
    let page = || {
        let (_, body) = answer("attachments?before=2%7Cb");
        Some(vec![serde_json::from_str(&body).unwrap()])
    };
    let begin = |state: &mut State| {
        let ask = state.begin_shared(CHANNEL, media, SharedRead::Shown);
        ask.expect("a read").round
    };
    let closed = begin(&mut state);
    state.shared.clear();
    let current = begin(&mut state);
    state.answer_shared(CHANNEL, media, closed, page());
    assert!(!state.shared[&(CHANNEL, media)].loaded());
    state.answer_shared(CHANNEL, media, current, page());
    assert_eq!(state.shared[&(CHANNEL, media)].entries.len(), 1);
}
