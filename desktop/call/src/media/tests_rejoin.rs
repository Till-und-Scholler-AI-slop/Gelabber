//! Joining a channel again (GEL-222), on a stand-in API that signs in, has a
//! gateway and never answers for a media ticket: the calls stay connecting.

use futures_util::SinkExt;
use gelabber_client::{GatewayStatus, Session as SignIn};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message;

use super::*;
use crate::Call;

const ADA: Uuid = Uuid::from_u128(2);
const BEN: Uuid = Uuid::from_u128(3);
const SERVER: Uuid = Uuid::from_u128(7);
const LOUNGE: Uuid = Uuid::from_u128(5);
const OFFICE: Uuid = Uuid::from_u128(6);

async fn api() -> (String, broadcast::Sender<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let url = format!("http://{}", listener.local_addr().expect("its address"));
    let (frames, _) = broadcast::channel(16);
    let gateway = frames.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(answer(stream, gateway.subscribe()));
        }
    });
    (url, frames)
}

async fn answer(mut stream: tokio::net::TcpStream, mut frames: broadcast::Receiver<String>) {
    let mut head = [0; 4096];
    let n = stream.peek(&mut head).await.unwrap_or(0);
    let line = String::from_utf8_lossy(&head[..n]).into_owned();
    if line.starts_with("GET /ws") {
        let mut socket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("a gateway socket");
        while let Ok(frame) = frames.recv().await {
            if socket.send(Message::text(frame)).await.is_err() {
                return;
            }
        }
        return;
    }
    let _ = stream.read(&mut head).await;
    if line.contains("/media-ticket") {
        std::future::pending::<()>().await;
    }
    let (status, body) = if line.starts_with("GET /api/auth/session ") {
        let user = json!({
            "id": Uuid::from_u128(1), "email": "ich@example.test", "name": "Ich",
            "username": "ich", "username_chosen": true,
            "created_at": "2026-10-01T00:00:00Z", "locale": "de", "time_format": "auto",
        });
        (
            "200 OK",
            json!({ "user": user, "csrf_token": "t", "operator": false }),
        )
    } else {
        ("404 Not Found", json!({ "error": "not_found" }))
    };
    let body = body.to_string();
    let length = body.len();
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\
         Connection: close\r\n\r\n{body}"
    );
    let _ = stream.write_all(reply.as_bytes()).await;
}

struct Viewer {
    call: Call,
    frames: broadcast::Sender<String>,
}

impl Viewer {
    async fn signed_in() -> Self {
        let (url, frames) = api().await;
        let call = Call::new(Client::new(&url).expect("client"));
        call.inner
            .media
            .engine_made_by(|| core::Engine::new(core::Audio::Dummy))
            .expect("an engine");
        let viewer = Self { call, frames };
        viewer.sign_in().await;
        viewer
    }

    async fn sign_in(&self) {
        self.call.client().restore_session();
        let open = || {
            let client = self.call.client();
            client.with_state(|s| s.gateway == GatewayStatus::Open)
        };
        until("the gateway is open", open).await;
    }

    /// The roster has these Lives in the lounge, each begun at that time.
    async fn lives(&self, lives: &[(Uuid, u64)]) {
        let snap: Vec<Value> = lives
            .iter()
            .map(|(u, since)| json!({ "u": u, "c": LOUNGE, "s": true, "ls": since }))
            .collect();
        let frame = json!({ "op": "sig", "t": "r", "s": SERVER, "snap": snap });
        self.frames.send(frame.to_string()).expect("a socket");
        let known = || {
            self.call.client().with_state(|s| {
                let since = |owner| s.live_since(SERVER, LOUNGE, owner);
                lives.iter().all(|(u, at)| since(*u) == Some(*at))
            })
        };
        until("the roster", known).await;
    }

    fn join(&self, channel: Uuid) {
        self.call.join(SERVER, channel);
    }

    fn watching(&self) -> HashSet<Uuid> {
        let session = self.call.inner.media.current().expect("a call");
        let st = session.st.lock();
        st.watching.clone()
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn run<F: Future<Output = ()>>(test: F) {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(test);
}

#[test]
fn the_lives_that_still_run_are_watched_again() {
    run(async {
        let viewer = Viewer::signed_in().await;
        viewer.lives(&[(ADA, 100), (BEN, 200)]).await;
        viewer.join(LOUNGE);
        assert!(viewer.watching().is_empty(), "the first join asks");
        viewer.call.watch(ADA, true);
        viewer.call.watch(BEN, true);
        viewer.call.leave();

        // Ben's ended meanwhile, and he is live anew.
        viewer.lives(&[(ADA, 100), (BEN, 300)]).await;
        viewer.join(LOUNGE);
        assert_eq!(viewer.watching(), [ADA].into());

        // Another channel in between: that is the one left last.
        viewer.join(OFFICE);
        assert!(viewer.watching().is_empty());
        viewer.join(LOUNGE);
        assert!(viewer.watching().is_empty());
    });
}

#[test]
fn another_sign_in_watches_nothing_again() {
    run(async {
        let viewer = Viewer::signed_in().await;
        viewer.lives(&[(ADA, 100)]).await;
        viewer.join(LOUNGE);
        viewer.call.watch(ADA, true);
        viewer.call.leave();
        viewer.call.client().logout();
        let out = || {
            let client = viewer.call.client();
            client.with_state(|s| matches!(s.session, SignIn::Anonymous))
        };
        until("signed out", out).await;

        viewer.sign_in().await;
        viewer.lives(&[(ADA, 100)]).await;
        viewer.join(LOUNGE);
        assert!(viewer.watching().is_empty());
    });
}
