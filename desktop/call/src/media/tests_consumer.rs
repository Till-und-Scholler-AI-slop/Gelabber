//! The state of a consumer (GEL-822), on a stand-in for the media server that
//! lets the test act while `consumerReady` waits for its answer.

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

use super::tests::{offline, session};
use super::tests_live::{answer, router_capabilities, seat};
use super::*;

/// Tells `ready` of a `consumerReady` and answers it after `go`.
async fn media_server(
    ready: mpsc::UnboundedSender<()>,
    mut go: mpsc::UnboundedReceiver<()>,
) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let url = format!("ws://{}", listener.local_addr().expect("its address"));
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("the client");
        let mut socket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("a media socket");
        while let Some(Ok(message)) = socket.next().await {
            let Message::Text(text) = message else {
                continue;
            };
            let request: Value = serde_json::from_str(&text).expect("JSON");
            let op = request["op"].as_str().expect("op");
            if op == "consumerReady" {
                let _ = ready.send(());
                go.recv().await;
            }
            let result = json!({ "op": "result", "id": request["id"], "data": answer(op) });
            if socket
                .send(Message::text(result.to_string()))
                .await
                .is_err()
            {
                return;
            }
        }
    });
    url
}

fn state(paused: bool) -> Value {
    json!({ "op": "consumerState", "consumerId": "voice", "generation": "1", "paused": paused })
}

/// Someone mutes before their sound has been made here; `unmutes`: and
/// unmutes before the server answered `consumerReady`. Whether they stay
/// paused.
async fn paused_after(unmutes: bool) -> bool {
    let call = offline();
    let engine = call
        .inner
        .media
        .engine_made_by(|| core::Engine::new(core::Audio::Dummy))
        .expect("an engine");
    let session = session(&call);
    let (ready, mut is_ready) = mpsc::unbounded_channel();
    let (go, wait) = mpsc::unbounded_channel();
    let (events, _) = mpsc::unbounded_channel();
    let sock = MediaSocket::connect(&media_server(ready, wait).await, events)
        .await
        .expect("a socket");
    let device = core::Device::new(&engine).expect("a device");
    device.load(&router_capabilities()).expect("capabilities");
    let seat = seat(&session, device, sock);
    session.st.lock().seat = Some(seat.clone());
    let recv = seat.make_transport(core::Direction::Recv).await;
    *seat.recv.lock() = Some(recv.expect("a transport"));

    // Held, so that the consumer is not made before the mute is in.
    let turn = seat.consume_lock.lock().await;
    seat.clone().handle_event(json!({
        "op": "consumer", "consumerId": "voice", "generation": "1", "producerId": "theirs",
        "owner": Uuid::from_u128(2), "k": "a", "kind": "audio", "paused": false,
        "rtpParameters": {
            "mid": "0",
            "codecs": [{ "mimeType": "audio/opus", "payloadType": 100, "clockRate": 48000,
                         "channels": 2, "parameters": {}, "rtcpFeedback": [] }],
            "headerExtensions": [],
            "encodings": [{ "ssrc": 1111 }],
            "rtcp": { "cname": "theirs", "reducedSize": true },
        },
    }));
    seat.clone().handle_event(state(true));
    drop(turn);
    let asked = tokio::time::timeout(Duration::from_secs(10), is_ready.recv());
    asked.await.expect("consumerReady").expect("the server");
    if unmutes {
        seat.clone().handle_event(state(false));
    }
    go.send(()).expect("the server");
    // Free again once the consumer is done.
    let _turn = seat.consume_lock.lock().await;
    let paused = seat.consumers.lock()["voice"].paused;
    session.stop();
    paused
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_newest_state_of_a_voice_counts_while_it_is_connected() {
    assert!(paused_after(false).await, "muted before it was made");
    assert!(!paused_after(true).await, "unmuted after it was made");
}
