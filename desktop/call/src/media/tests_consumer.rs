//! Consumers on a stand-in for the media server that lets the test act while
//! `consumerReady` waits for its answer (GEL-822, GEL-1008).

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;

use super::tests::{offline, session};
use super::tests_live::{answer, router_capabilities, seat, until};
use super::*;
use crate::Call;

/// A `consumerReady` or `consumerFailed` as the media server got it.
#[derive(Clone, Debug)]
struct Asked {
    op: String,
    consumer: String,
    generation: String,
    id: Value,
}

/// A media server that keeps `consumerReady` and `consumerFailed` waiting
/// until the test answers them through `answers`.
async fn media_server(
    asked: Arc<Mutex<Vec<Asked>>>,
    mut answers: mpsc::UnboundedReceiver<Value>,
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
        loop {
            let reply = tokio::select! {
                Some(reply) = answers.recv() => reply,
                message = socket.next() => {
                    let Some(Ok(message)) = message else { return };
                    let Message::Text(text) = message else { continue };
                    let request: Value = serde_json::from_str(&text).expect("JSON");
                    let op = request["op"].as_str().expect("op");
                    if op.starts_with("consumer") {
                        let text = |field: &str| request[field].as_str().expect(field).to_owned();
                        asked.lock().push(Asked {
                            op: op.to_owned(),
                            consumer: text("consumerId"),
                            generation: text("generation"),
                            id: request["id"].clone(),
                        });
                        continue;
                    }
                    json!({ "op": "result", "id": request["id"], "data": answer(op) })
                }
            };
            if socket.send(Message::text(reply.to_string())).await.is_err() {
                return;
            }
        }
    });
    url
}

/// A seat in a call, ready to receive.
struct Room {
    seat: Arc<Seat>,
    session: Arc<Session>,
    asked: Arc<Mutex<Vec<Asked>>>,
    answers: mpsc::UnboundedSender<Value>,
    _call: Call,
}

impl Room {
    async fn enter() -> Self {
        let call = offline();
        let engine = call
            .inner
            .media
            .engine_made_by(|| core::Engine::new(core::Audio::Dummy))
            .expect("an engine");
        let session = session(&call);
        let asked = Arc::default();
        let (answers, waiting) = mpsc::unbounded_channel();
        let (events, _) = mpsc::unbounded_channel();
        let sock = MediaSocket::connect(&media_server(Arc::clone(&asked), waiting).await, events)
            .await
            .expect("a socket");
        let device = core::Device::new(&engine).expect("a device");
        device.load(&router_capabilities()).expect("capabilities");
        let seat = seat(&session, device, sock);
        session.st.lock().seat = Some(seat.clone());
        let recv = seat.make_transport(core::Direction::Recv).await;
        *seat.recv.lock() = Some(recv.expect("a transport"));
        Self {
            seat,
            session,
            asked,
            answers,
            _call: call,
        }
    }

    /// The server announces the voice `n`, sent as `kind`.
    fn announce_as(&self, n: usize, generation: &str, kind: &str) {
        self.seat.clone().handle_event(json!({
            "op": "consumer", "consumerId": voice(n), "generation": generation,
            "producerId": format!("theirs-{n}"), "owner": Uuid::from_u128(n as u128 + 2),
            "k": "a", "kind": kind, "paused": false,
            "rtpParameters": {
                "mid": format!("{generation}{n}"),
                "codecs": [{ "mimeType": "audio/opus", "payloadType": 100, "clockRate": 48000,
                             "channels": 2, "parameters": {}, "rtcpFeedback": [] }],
                "headerExtensions": [],
                "encodings": [{ "ssrc": 1111 + n }],
                "rtcp": { "cname": format!("theirs-{n}"), "reducedSize": true },
            },
        }));
    }

    fn announce(&self, n: usize) {
        self.announce_as(n, "1", "audio");
    }

    fn event(&self, op: &str, n: usize, paused: bool) {
        self.seat.clone().handle_event(json!({
            "op": op, "consumerId": voice(n), "generation": "1", "paused": paused,
        }));
    }

    /// Waits until the server got `count` requests in all.
    async fn asked(&self, count: usize) -> Vec<Asked> {
        until(&format!("{count} requests"), || {
            self.asked.lock().len() >= count
        })
        .await;
        self.asked.lock().clone()
    }

    /// How many requests the server got, with all sent so far.
    async fn sent(&self) -> usize {
        let passed = self.seat.sock.request("capabilities", json!({})).await;
        passed.expect("an answer after all before it");
        self.asked.lock().len()
    }

    fn accept(&self, asked: &Asked) {
        self.reply(json!({ "op": "result", "id": asked.id, "data": {} }));
    }

    fn refuse(&self, asked: &Asked, code: &str) {
        self.reply(json!({ "op": "err", "id": asked.id, "e": code }));
    }

    fn reply(&self, reply: Value) {
        self.answers.send(reply).expect("the server");
    }

    /// Waits until nothing is left to do for any announced consumer.
    async fn settled(&self) {
        until("every consumer is settled", || {
            self.seat.pending.lock().is_empty()
        })
        .await;
    }

    /// The consumers this client holds, with their generation, sorted.
    fn held(&self) -> Vec<(String, String)> {
        let consumers = self.seat.consumers.lock();
        let mut held: Vec<_> = consumers
            .iter()
            .map(|(id, r)| (id.clone(), r.generation.clone()))
            .collect();
        held.sort();
        held
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        self.session.stop();
    }
}

fn voice(n: usize) -> String {
    format!("voice-{n:02}")
}

/// Someone mutes before their sound has been made here; `unmutes`: and
/// unmutes before the server answered `consumerReady`. Whether they stay
/// paused.
async fn paused_after(unmutes: bool) -> bool {
    let room = Room::enter().await;
    // Held, so that the consumer is not made before the mute is in.
    let turn = room.seat.consume_lock.lock().await;
    room.announce(0);
    room.event("consumerState", 0, true);
    drop(turn);
    let asked = room.asked(1).await;
    if unmutes {
        room.event("consumerState", 0, false);
    }
    room.accept(&asked[0]);
    room.settled().await;
    room.seat.consumers.lock()[&voice(0)].paused
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_newest_state_of_a_voice_counts_while_it_is_connected() {
    assert!(paused_after(false).await, "muted before it was made");
    assert!(!paused_after(true).await, "unmuted after it was made");
}

/// A room of 40: nobody's voice waits for the answer about another's, and
/// at most 32 requests are open, which leaves room for the microphone's.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn voices_are_connected_side_by_side() {
    let room = Room::enter().await;
    (0..40).for_each(|n| room.announce(n));
    let first = room.asked(CONSUMER_REQUESTS).await;
    until("every voice is made", || room.held().len() == 40).await;
    assert_eq!(room.sent().await, 32, "no answer, no further request");

    room.accept(&first[7]);
    room.asked(33).await;
    for n in (0..40).filter(|n| *n != 7) {
        let asked = room.asked(n + 1).await;
        room.accept(&asked[n]);
    }
    room.settled().await;
    let mut asked: Vec<_> = room
        .asked(40)
        .await
        .into_iter()
        .map(|a| a.consumer)
        .collect();
    asked.sort();
    assert_eq!(asked, (0..40).map(voice).collect::<Vec<_>>(), "each once");
    assert_eq!(room.held().len(), 40);
}

/// Announcements this client cannot use are reported within the same limit
/// and hold up no voice.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_voice_that_fails_holds_up_nobody() {
    let room = Room::enter().await;
    room.announce_as(0, "1", "video");
    room.announce(1);
    room.announce(2);
    let asked = room.asked(3).await;
    let about = |n: usize| asked.iter().find(|a| a.consumer == voice(n)).unwrap();
    assert_eq!(about(0).op, "consumerFailed");
    room.refuse(about(1), "unavailable");
    let failed = room.asked(4).await;
    assert_eq!(
        (failed[3].op.as_str(), &failed[3].consumer),
        ("consumerFailed", &voice(1))
    );
    for answered in [about(0), about(2), &failed[3]] {
        room.accept(answered);
    }
    room.settled().await;
    assert_eq!(room.held(), [(voice(2), "1".to_owned())]);
}

/// Someone leaves while their voice is connected and comes back: the late
/// refusal of the first consumer leaves the second alone.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_late_refusal_leaves_the_newer_consumer_alone() {
    let room = Room::enter().await;
    room.announce(0);
    let old = room.asked(1).await;
    room.event("consumerClosed", 0, false);
    assert_eq!(room.held(), []);
    room.announce_as(0, "2", "audio");
    let new = room.asked(2).await;
    assert_eq!(new[1].generation, "2");
    room.refuse(&old[0], "unavailable");
    room.accept(&new[1]);
    room.settled().await;
    assert_eq!(room.held(), [(voice(0), "2".to_owned())]);
    assert_eq!(room.sent().await, 2, "no failure reported");
}

/// Someone leaves while their request waits for its turn: it is not sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_voice_that_left_while_waiting_is_not_asked_for() {
    let room = Room::enter().await;
    (0..33).for_each(|n| room.announce(n));
    let asked = room.asked(CONSUMER_REQUESTS).await;
    until("every voice is made", || room.held().len() == 33).await;
    let waits = (0..33)
        .find(|n| asked.iter().all(|a| a.consumer != voice(*n)))
        .expect("one waits");
    room.event("consumerClosed", waits, false);
    asked.iter().for_each(|a| room.accept(a));
    room.settled().await;
    assert_eq!(room.sent().await, 32);
    assert_eq!(room.held().len(), 32);
}

/// The connection drops halfway: nothing is left and nothing more is sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_connection_leaves_no_voice_behind() {
    let room = Room::enter().await;
    (0..40).for_each(|n| room.announce(n));
    room.asked(CONSUMER_REQUESTS).await;
    until("every voice is made", || room.held().len() == 40).await;
    room.seat.close(false);
    room.settled().await;
    assert_eq!(room.held(), []);
    assert_eq!(room.asked.lock().len(), 32);
}

/// Set in the child process, which quits in a call.
const QUITS: &str = "GELABBER_TEST_QUITS_IN_A_CALL";

/// Keeps a child that quits alive once every library's destructors ran, until
/// the threads it left behind are done: registered before any library
/// registers its own, so it runs after them.
#[cfg(target_os = "linux")]
#[used]
#[unsafe(link_section = ".preinit_array")]
static LINGER: extern "C" fn() = {
    use std::sync::atomic::AtomicUsize;

    unsafe extern "C" {
        fn atexit(handler: extern "C" fn()) -> std::ffi::c_int;
    }
    /// The threads before the program's own: more than one in an emulator.
    static AT_START: AtomicUsize = AtomicUsize::new(0);
    fn threads() -> usize {
        std::fs::read_dir("/proc/self/task").map_or(0, Iterator::count)
    }
    extern "C" fn linger() {
        if std::env::var_os(QUITS).is_none() {
            return;
        }
        let start = std::time::Instant::now();
        while threads() > AT_START.load(Ordering::Relaxed) {
            if start.elapsed() > Duration::from_secs(10) {
                eprintln!("threads are left");
                std::process::abort();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    extern "C" fn register() {
        // The environment cannot be read this early.
        AT_START.store(threads(), Ordering::Relaxed);
        // SAFETY: a plain handler that lives as long as the process.
        unsafe { atexit(linger) };
    }
    register
};

/// Runs `test` (of this module) in a child process, which has to end
/// cleanly; true in that child, where the body runs.
fn in_child(test: &str) -> bool {
    if std::env::var_os(QUITS).is_some() {
        return true;
    }
    let module = module_path!().split_once("::").expect("a module").1;
    let out = std::process::Command::new(std::env::current_exe().expect("this test"))
        .args(["--exact", &format!("{module}::{test}"), "--nocapture"])
        .env(QUITS, "1")
        .output()
        .expect("the test binary runs again");
    let said = String::from_utf8_lossy(&out.stdout);
    eprintln!("{said}{}", String::from_utf8_lossy(&out.stderr));
    assert!(said.contains("1 passed"), "the child ran no {test}");
    assert!(out.status.success(), "quitting: {}", out.status);
    false
}

/// Quits as the app does: the call goes, its runtime is not waited for, and
/// `main` returns.
fn quit_with(voices: usize, connected: usize) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("a runtime");
    let room = runtime.block_on(async {
        let room = Room::enter().await;
        (0..voices).for_each(|n| room.announce(n));
        until("the voices are made", || room.held().len() >= connected).await;
        room
    });
    drop(room);
    runtime.shutdown_background();
}

/// The consumers are closed on a thread of their own, which the end of the
/// process does not wait for.
#[test]
fn quitting_in_a_call_ends_cleanly() {
    if in_child("quitting_in_a_call_ends_cleanly") {
        quit_with(30, 30);
    }
}

#[test]
fn quitting_while_voices_connect_ends_cleanly() {
    if in_child("quitting_while_voices_connect_ends_cleanly") {
        quit_with(30, 5);
    }
}
