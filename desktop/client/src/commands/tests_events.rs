use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;
use crate::store::View;
use serde_json::{Value, json};

const SERVER: Uuid = Uuid::from_u128(7);
const EVENT: Uuid = Uuid::from_u128(9);

fn event(title: &str, going: bool) -> Value {
    json!({
        "id": EVENT, "server_id": SERVER, "channel_id": Uuid::from_u128(5),
        "title": title, "description": "", "starts_at": "2026-12-24T19:00:00Z", "ends_at": null,
        "creator": null, "editable": true, "going": going, "going_count": u8::from(going),
        "people": [],
    })
}

fn listed(line: &str) -> (&'static str, String) {
    if line.starts_with("GET") {
        (
            "200 OK",
            json!({"events": [event("Filmabend", true)]}).to_string(),
        )
    } else {
        ("200 OK", event("Filmabend", true).to_string())
    }
}

/// Signed in, with the server's overview on screen.
fn client(url: &str) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, Uuid::from_u128(5));
    client.write(|s| {
        s.view = View {
            server: Some(SERVER),
            channel: None,
        }
    });
    client
}

fn settled(client: &Client) {
    wait("every request", || !client.busy());
}

fn titles(client: &Client) -> Option<Vec<String>> {
    client.with_state(|s| {
        let events = s.events.get(&SERVER)?;
        Some(events.iter().map(|event| event.title.clone()).collect())
    })
}

fn plan() -> EventPlan {
    EventPlan {
        title: "Filmabend".into(),
        description: String::new(),
        channel_id: Uuid::from_u128(5),
        starts_at: "2026-12-24T19:00:00Z".parse().unwrap(),
        ends_at: None,
    }
}

/// The overview's events are read again when they or who sees them may have
/// changed, and not on a new profile, a join or another server's change.
#[test]
fn a_change_of_the_server_reads_its_events_again() {
    let (url, seen) = routes(listed);
    let client = client(&url);
    let reads = || {
        let line = format!("GET /api/servers/{SERVER}/events HTTP/1.1");
        seen.lock().iter().filter(|seen| **seen == line).count()
    };
    let hear = |mut event: Value| {
        event["n"] = json!(1);
        client.on_gateway(GatewayEvent::Event(serde_json::from_value(event).unwrap()));
        settled(&client);
    };
    hear(json!({"t": "e", "s": SERVER, "d": {"k": "ev"}}));
    assert_eq!(titles(&client), Some(vec!["Filmabend".into()]));
    assert_eq!(reads(), 1);
    hear(json!({"t": "e", "s": SERVER, "d": {"k": "o", "owner_id": EVENT}}));
    assert_eq!(reads(), 2);
    hear(json!({"t": "e", "s": SERVER, "d": {"k": "m"}}));
    hear(json!({"t": "e", "s": Uuid::from_u128(8), "d": {"k": "ev"}}));
    assert_eq!(reads(), 2);
}

/// A v0.31 server has no such route: nothing of events shows.
#[test]
fn a_server_without_events_leaves_none() {
    let (url, _) = routes(|_| ("404 Not Found", r#"{"error":"not_found"}"#.into()));
    let client = client(&url);
    client.load_events(SERVER);
    settled(&client);
    assert_eq!(titles(&client), None);
    assert!(client.take_notices().is_empty());
}

/// The mark shows at once; refused, what the server has shows again and a
/// notice says why.
#[test]
fn a_going_mark_shows_at_once_and_goes_when_refused() {
    let (url, seen) = routes(|line| match line.starts_with("GET") {
        true => (
            "200 OK",
            json!({"events": [event("Filmabend", false)]}).to_string(),
        ),
        false => (
            "500 Internal Server Error",
            r#"{"error":"internal"}"#.into(),
        ),
    });
    let client = client(&url);
    client.load_events(SERVER);
    settled(&client);
    let going = |client: &Client| {
        client.with_state(|s| (s.events[&SERVER][0].going, s.events[&SERVER][0].going_count))
    };
    client.set_going(SERVER, EVENT, true);
    assert_eq!(going(&client), (true, 1));
    settled(&client);
    assert_eq!(going(&client), (false, 0));
    assert!(matches!(client.take_notices()[..], [Notice::Failed { .. }]));
    let line = format!("PUT /api/events/{EVENT}/going HTTP/1.1");
    assert!(seen.lock().contains(&line));
}

/// A new one, a change and a cancellation go to their routes, and the
/// dialog reads from the op how each ended.
#[test]
fn an_event_is_created_changed_and_cancelled() {
    let (url, seen) = routes(|line| match line.starts_with("DELETE") {
        true => ("204 No Content", String::new()),
        false => listed(line),
    });
    let client = client(&url);
    client.save_event(SERVER, None, plan());
    assert_eq!(
        client.with_state(|s| s.op(SAVE_EVENT).cloned()),
        Some(OpState::Pending)
    );
    settled(&client);
    assert_eq!(
        client.with_state(|s| s.op(SAVE_EVENT).cloned()),
        Some(OpState::Done)
    );
    assert_eq!(titles(&client), Some(vec!["Filmabend".into()]));
    client.save_event(SERVER, Some(EVENT), plan());
    settled(&client);
    client.cancel_event(SERVER, EVENT);
    settled(&client);
    let changes: Vec<String> = seen
        .lock()
        .iter()
        .filter(|line| !line.starts_with("GET"))
        .cloned()
        .collect();
    assert_eq!(
        changes,
        [
            format!("POST /api/servers/{SERVER}/events HTTP/1.1"),
            format!("PUT /api/events/{EVENT} HTTP/1.1"),
            format!("DELETE /api/events/{EVENT} HTTP/1.1"),
        ]
    );
}

/// The server's frame arrives as a notice, once; news this app does not
/// know is no frame at all.
#[test]
fn a_frame_brings_news_of_an_event() {
    let (url, _) = routes(listed);
    let client = client(&url);
    let frame = |news: &str| {
        serde_json::from_value(json!({"op": "ev", "n": {
            "id": Uuid::from_u128(1), "k": news, "event": EVENT, "server": SERVER,
            "channel": Uuid::from_u128(5), "title": "Filmabend", "server_name": "Runde",
            "voice": "Sofa", "starts_at": "2026-12-24T19:00:00Z", "at": "2026-12-24T19:00:02Z",
        }}))
    };
    client.on_gateway(GatewayEvent::Frame(frame("started").unwrap()));
    let mut handled = 0;
    let notices = client.with_state(|s| s.event_notices.since(&mut handled));
    let [notice] = notices.as_slice() else {
        panic!("{notices:?}");
    };
    assert_eq!(
        (notice.k, notice.event, notice.q),
        (EventNews::Started, EVENT, false)
    );
    assert!(client.with_state(|s| s.event_notices.since(&mut handled).is_empty()));
    assert!(frame("newer").is_err());
}
