//! What a new seat asks the media server for (GEL-819), on a stand-in for the
//! API and the media server that lets the test act while a request waits.

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::Message;

use super::tests::session;
use super::tests_live::{answer, router_capabilities};
use super::*;
use crate::Call;

/// A `w`'s user and whether it was watched, as the media server heard it.
type Watched = (Uuid, bool);

/// Answers one request to the API, if it asks for `path`.
async fn answer_api(listener: &tokio::net::TcpListener, path: &str, body: Value) {
    let (stream, _) = listener.accept().await.expect("a request to the API");
    let mut stream = tokio::io::BufReader::new(stream);
    let mut line = String::new();
    stream.read_line(&mut line).await.expect("a request line");
    assert!(line.contains(path), "{line}");
    while line.trim() != "" {
        line.clear();
        stream.read_line(&mut line).await.expect("a header");
    }
    let body = body.to_string();
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(reply.as_bytes()).await.expect("answered");
}

/// Hands out a CSRF token and a media ticket, then takes the media socket:
/// each `w` goes to `heard`, and is answered once `heard` has returned.
async fn serve(listener: tokio::net::TcpListener, mut heard: impl FnMut(Watched)) {
    answer_api(&listener, "/auth/session", json!({ "csrf_token": "c" })).await;
    let ticket = json!({
        "ticket": "t", "expires_in": 60, "media_path": "/media/ws", "ice_servers": [],
    });
    answer_api(&listener, "/media-ticket", ticket).await;

    let (stream, _) = listener.accept().await.expect("the media socket");
    let mut socket = tokio_tungstenite::accept_async(stream)
        .await
        .expect("a media socket");
    while let Some(Ok(message)) = socket.next().await {
        let Message::Text(text) = message else {
            continue;
        };
        let request: Value = serde_json::from_str(&text).expect("JSON");
        let data = match request["op"].as_str().expect("op") {
            "j" => json!({ "routerRtpCapabilities": router_capabilities() }),
            "produce" => json!({ "producerId": "microphone" }),
            "w" => {
                let user = request["u"].as_str().expect("u").parse().expect("a user");
                heard((user, request["on"].as_bool().expect("on")));
                json!({})
            }
            other => answer(other),
        };
        let result = json!({ "op": "result", "id": request["id"], "data": data });
        if socket
            .send(Message::text(result.to_string()))
            .await
            .is_err()
        {
            return;
        }
    }
}

/// On one thread, so that what the viewer does while the first `w` waits for
/// its answer goes out before the seat hears that answer.
#[test]
fn a_live_unwatched_while_the_seat_asks_for_the_lives_stays_unwatched() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let call = Call::new(Client::new(&url).expect("client"));
        call.inner
            .media
            .engine_made_by(|| core::Engine::new(core::Audio::Dummy))
            .expect("an engine");
        let session = session(&call);
        let lives = [Uuid::from_u128(2), Uuid::from_u128(3)];
        {
            let mut st = session.st.lock();
            // As in a reconnect: the gateway has yet to say who is in the
            // room, so no gateway seat is no reason to end the call.
            st.awaiting_join = true;
            st.watching.extend(lives);
        }

        let (tell, mut heard) = mpsc::unbounded_channel();
        let viewer = call.inner.clone();
        let mut first = true;
        tokio::spawn(serve(listener, move |(user, on)| {
            if std::mem::take(&mut first) {
                let other = lives.into_iter().find(|live| *live != user);
                watch(&viewer, other.expect("two Lives"), false);
            }
            let _ = tell.send((user, on));
        }));
        session.run_seat().await;

        // On for both, off for the one the viewer left.
        let mut server = HashMap::new();
        for _ in 0..3 {
            let next = tokio::time::timeout(Duration::from_secs(10), heard.recv());
            let (user, on) = next.await.expect("three requests").expect("a request");
            server.insert(user, on);
        }
        let on = server.iter().filter(|(_, on)| **on).map(|(user, _)| *user);
        let watching = session.st.lock().watching.clone();
        assert_eq!(watching.len(), 1);
        assert_eq!(on.collect::<HashSet<Uuid>>(), watching);
        session.stop();
    });
}
