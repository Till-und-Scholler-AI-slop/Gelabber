use super::tests::{signed_in, wait};
use super::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Arc;

const A: Uuid = Uuid::from_u128(5);
const B: Uuid = Uuid::from_u128(6);
const ORIGINAL: Uuid = Uuid::from_u128(9);

/// What was posted, in order: the channel and the body.
type Posts = Arc<parking_lot::Mutex<Vec<(Uuid, Value)>>>;

/// A server that takes messages unless `refuses` says no.
fn server(refuses: impl Fn(&[(Uuid, Value)]) -> bool + Send + 'static) -> (String, Posts) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let posts = Posts::default();
    let log = posts.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let mut line = String::new();
            stream.read_line(&mut line).unwrap();
            let mut length = 0;
            loop {
                let mut header = String::new();
                stream.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some(n) = header.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            let channel = line
                .strip_prefix("POST /api/channels/")
                .and_then(|rest| rest.split_once("/messages "))
                .map(|(id, _)| id.parse::<Uuid>().unwrap());
            let (status, answer) = match channel {
                None => (200, json!({"user": null, "csrf_token": "t"})),
                Some(channel) => {
                    let body: Value = serde_json::from_slice(&body).unwrap();
                    let mut log = log.lock();
                    log.push((channel, body.clone()));
                    if refuses(&log) {
                        (403, json!({"error": "forbidden"}))
                    } else {
                        (
                            201,
                            json!({
                                "id": Uuid::new_v4(), "channel_id": channel,
                                "author": {"id": Uuid::from_u128(1), "name": "Ich"},
                                "content": body["content"].as_str().unwrap_or("Original"),
                                "created_at": format!("2026-12-19T12:00:{:02}Z", log.len()),
                                "revision": 1, "created_order": log.len(), "nonce": body["nonce"],
                            }),
                        )
                    }
                }
            };
            let answer = answer.to_string();
            let _ = stream.get_mut().write_all(
                format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .as_bytes(),
            );
        }
    });
    (url, posts)
}

fn client(url: &str) -> Client {
    let client = Client::new(url).unwrap();
    signed_in(&client, A);
    client
}

fn forwards(to: ForwardTarget) -> (Uuid, Value) {
    (
        to.channel,
        json!({"forward_of": ORIGINAL, "nonce": to.nonce}),
    )
}

/// The comment as it is posted: an ordinary message.
fn says(to: ForwardTarget, text: &str) -> (Uuid, Value) {
    let body = NewMessage {
        content: text.into(),
        nonce: Some(to.comment_nonce),
        ..NewMessage::default()
    };
    (to.channel, serde_json::to_value(body).unwrap())
}

fn state(client: &Client, op: String) -> Option<OpState> {
    client.with_state(|s| s.op(&op).cloned())
}

fn settled(client: &Client) -> bool {
    client.with_state(|s| !s.ops.values().any(|op| *op == OpState::Pending))
}

#[test]
fn each_target_gets_the_copy_and_then_the_comment() {
    let (url, posts) = server(|_| false);
    let client = client(&url);
    let (a, b) = (ForwardTarget::new(A), ForwardTarget::new(B));
    client.forward_message(ORIGINAL, vec![a, b], " Schau mal \n");
    wait("both are through", || settled(&client));
    let say = |to| says(to, "Schau mal");
    assert_eq!(*posts.lock(), [forwards(a), say(a), forwards(b), say(b)]);
    // The open conversation shows both at once.
    let shown: Vec<String> = client.with_state(|s| {
        let messages = &s.messages(A).unwrap().messages;
        messages.iter().map(|m| m.content.clone()).collect()
    });
    assert_eq!(shown, ["Original", "Schau mal"]);
}

#[test]
fn a_blank_comment_is_not_sent() {
    let (url, posts) = server(|_| false);
    let client = client(&url);
    let a = ForwardTarget::new(A);
    client.forward_message(ORIGINAL, vec![a], " \n ");
    wait("it is through", || settled(&client));
    assert_eq!(*posts.lock(), [forwards(a)]);
}

/// A failed target does not hold up the next, and a retry sends what is
/// missing with the nonces of the first try.
#[test]
fn a_retry_sends_only_what_failed() {
    // The copy to A and the comment to B, each at the first try.
    let (url, posts) = server(|posts| matches!(posts.len(), 1 | 3));
    let client = client(&url);
    let (a, b) = (ForwardTarget::new(A), ForwardTarget::new(B));
    client.forward_message(ORIGINAL, vec![a, b], "Hier");
    wait("the first try is over", || settled(&client));
    assert_eq!(*posts.lock(), [forwards(a), forwards(b), says(b, "Hier")]);
    assert!(matches!(
        state(&client, a.forward_op()),
        Some(OpState::Failed(_))
    ));
    assert_eq!(state(&client, a.comment_op()), None);
    assert_eq!(state(&client, b.forward_op()), Some(OpState::Done));
    assert!(matches!(
        state(&client, b.comment_op()),
        Some(OpState::Failed(_))
    ));
    // The dialog says why, so no toast does.
    assert_eq!(client.take_notices(), []);

    client.forward_message(ORIGINAL, vec![a, b], "Hier");
    wait("the second try is over", || settled(&client));
    assert_eq!(
        posts.lock()[3..],
        [forwards(a), says(a, "Hier"), says(b, "Hier")]
    );
    assert_eq!(state(&client, b.comment_op()), Some(OpState::Done));
}

#[test]
fn a_failed_comment_can_be_taken_back() {
    let (url, posts) = server(|posts| posts.len() == 2);
    let client = client(&url);
    let a = ForwardTarget::new(A);
    client.forward_message(ORIGINAL, vec![a], "Hier");
    wait("the first try is over", || settled(&client));
    assert_eq!(*posts.lock(), [forwards(a), says(a, "Hier")]);
    client.forward_message(ORIGINAL, vec![a], "");
    assert_eq!(state(&client, a.forward_op()), Some(OpState::Done));
    assert_eq!(state(&client, a.comment_op()), None);
}
