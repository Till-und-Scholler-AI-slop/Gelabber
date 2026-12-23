//! Sends that wait for the connection (GEL-306). A send the missing
//! connection stopped is queued; the queue goes out one send at a time,
//! each conversation's in their order, when the gateway is connected again
//! and on a backoff timer while anything waits, so a setup where only the
//! socket is blocked still sends. The app keeps every unsent row across a
//! restart ([`State::outbox`], [`Client::restore_outbox`]).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use uuid::Uuid;

use crate::Client;
use crate::store::{PendingMessage, SendError, SendStatus, State, StoredSend};

/// The backoff timer's first wait; it doubles up to [`RETRY_MAX`], and a
/// send that goes through starts it over.
const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(60);

/// How a delivery ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    Sent,
    /// The connection is missing: it waits, and the queue behind it too.
    Queued,
    /// Failed for good or gone: the next one may go.
    Stopped,
}

#[derive(Default)]
pub(crate) struct Outbox {
    /// A flush is going through the queue.
    running: bool,
    /// Asked for again while running: one more round after this one.
    rerun: bool,
    /// The backoff timer is set.
    timer: bool,
    /// The timer's next wait; `None`: [`RETRY_FIRST`].
    wait: Option<Duration>,
    /// Wakes the delivery that uploads a row's files, by nonce.
    uploads: HashMap<Uuid, Arc<Notify>>,
}

impl Client {
    /// A delivery begins to upload the files of `nonce`: what
    /// [`Self::stop_upload`] wakes it with.
    pub(crate) fn upload_started(&self, nonce: Uuid) -> Arc<Notify> {
        let stop = Arc::new(Notify::new());
        self.inner.outbox.lock().uploads.insert(nonce, stop.clone());
        stop
    }

    pub(crate) fn upload_ended(&self, nonce: Uuid, stop: &Arc<Notify>) {
        let mut outbox = self.inner.outbox.lock();
        // A stopped row sent again has a delivery of its own by now.
        if outbox
            .uploads
            .get(&nonce)
            .is_some_and(|s| Arc::ptr_eq(s, stop))
        {
            outbox.uploads.remove(&nonce);
        }
    }

    /// "Abbrechen" while files go up or wait to: the row stays, stopped,
    /// and nothing of it is sent; the request is dropped at once. Answers
    /// the row; `None` when it is not uploading (any more).
    pub fn stop_upload(&self, channel: Uuid, nonce: Uuid) -> Option<PendingMessage> {
        let stopped = self.write(|s| {
            let row = s
                .channel_mut(channel)
                .pending
                .iter_mut()
                .find(|p| p.nonce == nonce && p.uploading())?;
            row.status = SendStatus::Failed(SendError::Stopped);
            Some(row.clone())
        })?;
        self.wake_upload(nonce);
        Some(stopped)
    }

    /// Ends the delivery that uploads the files of `nonce`.
    pub(crate) fn wake_upload(&self, nonce: Uuid) {
        if let Some(stop) = self.inner.outbox.lock().uploads.remove(&nonce) {
            stop.notify_one();
        }
    }

    /// Sends the queued rows one after another. One the connection stops
    /// again ends the round: the rest stay queued for the next.
    pub(crate) fn flush_outbox(&self) {
        {
            let mut outbox = self.inner.outbox.lock();
            if outbox.running {
                outbox.rerun = true;
                return;
            }
            outbox.running = true;
        }
        let this = self.clone();
        self.spawn(async move {
            loop {
                while let Some(next) = this.write(State::take_queued) {
                    let delivery = this.deliver(next).await;
                    this.write(|s| s.flushing = None);
                    if delivery == Delivery::Queued {
                        break;
                    }
                }
                let mut outbox = this.inner.outbox.lock();
                if !std::mem::take(&mut outbox.rerun) {
                    outbox.running = false;
                    return;
                }
            }
        });
    }

    /// Flushes again after the backoff's wait, unless a timer is set.
    pub(crate) fn schedule_outbox_retry(&self) {
        let wait = {
            let mut outbox = self.inner.outbox.lock();
            if std::mem::replace(&mut outbox.timer, true) {
                return;
            }
            let wait = outbox.wait.unwrap_or(RETRY_FIRST);
            outbox.wait = Some((wait * 2).min(RETRY_MAX));
            wait
        };
        let weak = self.weak();
        self.runtime().spawn(async move {
            tokio::time::sleep(wait).await;
            let Some(client) = Client::from_weak(&weak) else {
                return;
            };
            client.inner.outbox.lock().timer = false;
            if client.with_state(State::has_queued) {
                client.flush_outbox();
            }
        });
    }

    /// A send went through: the next wait is the first again.
    pub(crate) fn outbox_sent(&self) {
        self.inner.outbox.lock().wait = None;
    }

    /// "Abbrechen": takes back a send that waits for the connection, so
    /// nothing is sent. One already on its way goes.
    pub fn cancel_queued(&self, channel: Uuid, nonce: Uuid) {
        let this = self.clone();
        self.spawn(async move {
            this.write(|s| {
                s.channel_mut(channel)
                    .pending
                    .retain(|p| p.nonce != nonce || p.status != SendStatus::Queued);
            });
        });
    }

    /// Puts back the unsent rows [`State::outbox`] gave for `user` before
    /// a restart, while `user` is the one signed in; queued ones go out.
    /// Rows already there stay as they are.
    pub fn restore_outbox(&self, user: Uuid, stored: Vec<StoredSend>) {
        let queued = self.write(|s| {
            if s.me().map(|u| u.id) != Some(user) {
                return false;
            }
            for row in stored {
                let history = s.channel_mut(row.channel_id);
                if history.pending.iter().all(|p| p.nonce != row.nonce) {
                    history.pending.push(PendingMessage::restored(row));
                }
            }
            s.has_queued()
        });
        if queued {
            self.flush_outbox();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::sync::Arc;
    use std::time::Instant;

    use parking_lot::Mutex;

    use super::*;
    use crate::GatewayEvent;
    use crate::gateway::GatewayStatus;
    use crate::models::{ReplyAuthor, ReplyTo};
    use crate::store::{OutgoingFile, SendError, Session, UploadState, View};

    const ME: Uuid = Uuid::from_u128(1);
    const DM: Uuid = Uuid::from_u128(5);

    /// One `POST` under `/api/channels/`: what was sent and how it was
    /// answered.
    #[derive(Clone, Debug)]
    struct Attempt {
        path: String,
        nonce: Option<Uuid>,
        content: Option<String>,
        status: u16,
    }

    /// What becomes of an attachment's bytes.
    #[derive(Clone, Copy, PartialEq)]
    enum Upload {
        Taken,
        /// The connection ends without an answer.
        Breaks,
        /// Half of them are read, the rest once the test releases it.
        Stalls,
    }

    /// One `PUT` of an attachment, read to its end.
    #[derive(Clone)]
    struct Put {
        name: String,
        head: String,
        body: Vec<u8>,
    }

    #[derive(Default)]
    struct Answers {
        version: Option<&'static str>,
        status: Mutex<u16>,
        attempts: Mutex<Vec<Attempt>>,
        /// By file name; any other is taken.
        uploads: Mutex<HashMap<String, Upload>>,
        puts: Mutex<Vec<Put>>,
        released: Mutex<bool>,
        /// Requests the app hung up on.
        dropped: Mutex<usize>,
    }

    /// A fake API whose `POST`s under `/api/channels/` answer `status`:
    /// 201 with the message (nonce echoed) or an upload address, or the
    /// error that status stands for. The session answer names `version`.
    struct Api {
        url: String,
        answers: Arc<Answers>,
    }

    impl Api {
        fn start(version: Option<&'static str>, status: u16) -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let answers = Arc::new(Answers {
                version,
                status: Mutex::new(status),
                ..Default::default()
            });
            let (shared, origin) = (answers.clone(), url.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { return };
                    let (answers, origin) = (shared.clone(), origin.clone());
                    std::thread::spawn(move || serve(&mut stream, &origin, &answers));
                }
            });
            Self { url, answers }
        }

        fn answer(&self, status: u16) {
            *self.answers.status.lock() = status;
        }

        fn upload(&self, name: &str, answer: Upload) {
            self.answers.uploads.lock().insert(name.into(), answer);
        }

        fn puts(&self, name: &str) -> Vec<Put> {
            let puts = self.answers.puts.lock();
            puts.iter().filter(|p| p.name == name).cloned().collect()
        }

        /// The messages' `POST`s so far.
        fn binds(&self) -> Vec<Attempt> {
            self.answers
                .attempts
                .lock()
                .iter()
                .filter(|a| a.path.ends_with("/messages"))
                .cloned()
                .collect()
        }
    }

    fn serve(stream: &mut std::net::TcpStream, origin: &str, answers: &Answers) {
        let mut data = Vec::new();
        let mut buf = [0u8; 8192];
        let (head, body) = loop {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                return;
            }
            data.extend_from_slice(&buf[..n]);
            let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&data[..end]).into_owned();
            let length = head
                .lines()
                .find_map(|l| {
                    let (name, value) = l.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            let upload = head
                .strip_prefix("PUT /upload/")
                .and_then(|l| l.split(' ').next())
                .map(|name| {
                    let uploads = answers.uploads.lock();
                    let answer = uploads.get(name).copied().unwrap_or(Upload::Taken);
                    (name.to_owned(), answer)
                });
            while data.len() < end + 4 + length {
                if matches!(upload, Some((_, Upload::Stalls))) && data.len() >= end + 4 + length / 2
                {
                    wait("the rest is read", || *answers.released.lock());
                }
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    *answers.dropped.lock() += 1;
                    return;
                }
                data.extend_from_slice(&buf[..n]);
            }
            let body = data[end + 4..].to_vec();
            let Some((name, answer)) = upload else {
                break (head, body);
            };
            answers.puts.lock().push(Put { name, head, body });
            if answer == Upload::Taken {
                let _ = stream
                    .write_all(b"HTTP/1.1 200 X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
            return;
        };
        let line = head.lines().next().unwrap_or("");
        let path = line.split(' ').nth(1).unwrap_or("").to_owned();
        let (status, body) = if line.starts_with("GET /api/auth/session ") {
            let session = serde_json::json!({
                "user": null, "csrf_token": "t", "server_version": answers.version,
            });
            (200, session.to_string())
        } else if line.starts_with("POST /api/channels/") {
            let sent: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let nonce = sent["nonce"].as_str().and_then(|n| n.parse().ok());
            let content = sent["content"].as_str().map(str::to_owned);
            let status = *answers.status.lock();
            answers.attempts.lock().push(Attempt {
                path: path.clone(),
                nonce,
                content: content.clone(),
                status,
            });
            let body = match status {
                201 if path.ends_with("/attachments") => {
                    let id = Uuid::new_v4();
                    let name = sent["filename"].as_str().unwrap_or_default();
                    serde_json::json!({
                        "id": id,
                        "upload_url": format!("{origin}/upload/{name}"),
                        "headers": {
                            "content-type": sent["content_type"],
                            "content-length": sent["size"].to_string(),
                        },
                        "expires_in": 900,
                        "attachment": {
                            "id": id, "filename": name,
                            "content_type": sent["content_type"], "size": sent["size"],
                        },
                    })
                }
                201 => serde_json::json!({
                    "id": Uuid::new_v4(), "channel_id": DM,
                    "author": {"id": ME, "name": "Ich"},
                    "content": content, "created_at": "2026-12-12T10:00:00Z",
                    "revision": 1, "created_order": 1, "nonce": nonce,
                }),
                403 => serde_json::json!({"error": "forbidden", "message": "Verboten"}),
                _ => serde_json::json!({"error": "internal", "message": "Bad gateway"}),
            };
            (status, body.to_string())
        } else {
            (500, String::new())
        };
        let _ = stream.write_all(
            format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        );
    }

    /// Signed in with the DM's history loaded.
    fn signed_in(url: &str) -> Client {
        let client = Client::new(url).unwrap();
        client.write(|s| {
            s.session = Session::Authenticated(Box::new(
                serde_json::from_value(serde_json::json!({
                    "id": ME, "email": "ich@example.test", "name": "Ich", "username": "ich", "username_chosen": true,
                    "created_at": "2026-10-01T00:00:00Z", "locale": "de", "time_format": "auto",
                }))
                .unwrap(),
            ));
            s.view = View {
                server: None,
                channel: Some(DM),
            };
            s.channel_mut(DM).loaded = true;
        });
        client
    }

    fn wait(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn pending(client: &Client) -> Vec<PendingMessage> {
        client.with_state(|s| s.channels[&DM].pending.clone())
    }

    fn statuses(client: &Client) -> Vec<(String, SendStatus)> {
        pending(client)
            .into_iter()
            .map(|p| (p.content, p.status))
            .collect()
    }

    fn sent(api: &Api) -> Vec<(Option<String>, Option<Uuid>)> {
        api.binds()
            .into_iter()
            .filter(|a| a.status == 201)
            .map(|a| (a.content, a.nonce))
            .collect()
    }

    /// Waits until every task, the gateway's recovery included, is done.
    fn settle(client: &Client) {
        wait("the client settles", || {
            !client.busy() && client.scheduled() == 0
        });
    }

    /// GEL-306: sends the missing connection stopped wait for it and go,
    /// in order and with their nonces, once the gateway is connected again.
    #[test]
    fn sends_without_connection_go_in_order_once_the_gateway_is_back() {
        let api = Api::start(Some("0.19.0"), 503);
        let client = signed_in(&api.url);
        client.send_message(DM, "eins", None);
        wait("eins waits", || {
            statuses(&client) == [("eins".into(), SendStatus::Queued)]
        });
        client.send_message(DM, "zwei", None);
        wait("zwei waits behind it", || {
            statuses(&client)
                == [
                    ("eins".into(), SendStatus::Queued),
                    ("zwei".into(), SendStatus::Queued),
                ]
        });
        let nonces: Vec<Uuid> = pending(&client).iter().map(|p| p.nonce).collect();
        assert!(
            api.binds()
                .iter()
                .all(|a| a.content.as_deref() == Some("eins") && a.nonce == Some(nonces[0])),
            "{:?}",
            api.binds()
        );
        api.answer(201);
        client.on_gateway(GatewayEvent::Ready);
        wait("both went", || pending(&client).is_empty());
        assert_eq!(
            sent(&api),
            [
                (Some("eins".into()), Some(nonces[0])),
                (Some("zwei".into()), Some(nonces[1])),
            ]
        );
        assert_eq!(client.with_state(|s| s.channels[&DM].messages.len()), 2);
    }

    /// A new send while others wait for the connection goes behind them,
    /// also when the connection is back before the gateway says so.
    #[test]
    fn a_new_send_does_not_overtake_the_waiting_ones() {
        let api = Api::start(Some("0.19.0"), 503);
        let client = signed_in(&api.url);
        client.send_message(DM, "eins", None);
        wait("eins waits", || {
            statuses(&client) == [("eins".into(), SendStatus::Queued)]
        });
        api.answer(201);
        client.send_message(DM, "zwei", None);
        wait("both went", || pending(&client).is_empty());
        let contents: Vec<Option<String>> = sent(&api).into_iter().map(|(c, _)| c).collect();
        assert_eq!(contents, [Some("eins".into()), Some("zwei".into())]);
    }

    /// A bind whose answer was lost goes again with its nonce, also while
    /// the server named no version: every server this app meets drops a
    /// repeated nonce.
    #[test]
    fn a_lost_answer_is_sent_again_with_its_nonce() {
        let api = Api::start(None, 503);
        let client = signed_in(&api.url);
        client.send_message(DM, "eins", None);
        wait("eins waits", || {
            statuses(&client) == [("eins".into(), SendStatus::Queued)]
        });
        let nonce = pending(&client)[0].nonce;
        api.answer(201);
        client.on_gateway(GatewayEvent::Ready);
        wait("eins went", || pending(&client).is_empty());
        assert_eq!(sent(&api), [(Some("eins".into()), Some(nonce))]);
    }

    /// A send the server refused keeps its error and is not sent again.
    #[test]
    fn a_refused_send_is_not_sent_again() {
        let api = Api::start(Some("0.19.0"), 403);
        let client = signed_in(&api.url);
        client.send_message(DM, "eins", None);
        wait("eins failed", || {
            pending(&client)
                .iter()
                .any(|p| matches!(p.status, SendStatus::Failed(_)))
        });
        api.answer(201);
        client.on_gateway(GatewayEvent::Ready);
        settle(&client);
        assert_eq!(api.binds().len(), 1, "{:?}", api.binds());
        assert!(matches!(
            &pending(&client)[0].status,
            SendStatus::Failed(SendError::Request { error, .. }) if error.code() == "forbidden"
        ));
    }

    /// "Abbrechen" takes a waiting send back: nothing goes later.
    #[test]
    fn a_cancelled_send_is_never_sent() {
        let api = Api::start(Some("0.19.0"), 503);
        let client = signed_in(&api.url);
        client.send_message(DM, "eins", None);
        wait("eins waits", || {
            statuses(&client) == [("eins".into(), SendStatus::Queued)]
        });
        let nonce = pending(&client)[0].nonce;
        client.cancel_queued(DM, nonce);
        wait("eins is gone", || pending(&client).is_empty());
        api.answer(201);
        client.on_gateway(GatewayEvent::Ready);
        settle(&client);
        assert!(sent(&api).is_empty(), "{:?}", api.binds());
    }

    /// After a restart the kept text goes with its nonce; one with files
    /// comes back failed, naming them, and is not sent. Another account
    /// gets nothing.
    #[test]
    fn a_kept_text_goes_after_a_restart_and_lost_files_are_named() {
        let api = Api::start(Some("0.19.0"), 503);
        let before = signed_in(&api.url);
        before.send_message(DM, "Hallo", None);
        let file = OutgoingFile {
            filename: "liste.txt".into(),
            content_type: "text/plain".into(),
            data: Arc::new(b"Milch".to_vec()),
            description: None,
            voice: None,
            spoiler: false,
        };
        before.send_files(DM, "mit Datei", vec![file], None);
        wait("both wait", || {
            pending(&before)
                .iter()
                .filter(|p| p.status == SendStatus::Queued)
                .count()
                == 2
        });
        let nonce = pending(&before)
            .iter()
            .find(|p| p.content == "Hallo")
            .unwrap()
            .nonce;
        let kept = serde_json::to_string(&before.with_state(State::outbox)).unwrap();
        drop(before);
        let tried = api.answers.attempts.lock().len();

        api.answer(201);
        let after = signed_in(&api.url);
        let kept: Vec<StoredSend> = serde_json::from_str(&kept).unwrap();
        after.restore_outbox(Uuid::from_u128(2), kept.clone());
        assert!(pending(&after).is_empty(), "another account's");
        after.restore_outbox(ME, kept);
        wait("the text went", || !sent(&api).is_empty());
        settle(&after);
        assert_eq!(sent(&api), [(Some("Hallo".into()), Some(nonce))]);
        assert_eq!(
            statuses(&after),
            [(
                "mit Datei".into(),
                SendStatus::Failed(SendError::FilesLost(vec!["liste.txt".into()]))
            )]
        );
        // Only the text's bind went after the restart.
        assert_eq!(api.answers.attempts.lock().len(), tried + 1);
    }

    fn file(name: &str, size: usize) -> OutgoingFile {
        OutgoingFile {
            filename: name.into(),
            content_type: "application/octet-stream".into(),
            data: Arc::new((0..size).map(|i| (i % 251) as u8).collect()),
            description: None,
            voice: None,
            spoiler: false,
        }
    }

    fn failed(client: &Client) -> bool {
        pending(client).iter().any(PendingMessage::stopped)
    }

    /// The row waits after its upload broke off `puts` times.
    fn waits_after(client: &Client, api: &Api, name: &str, puts: usize) {
        wait(&format!("it waits after {puts}"), || {
            api.puts(name).len() >= puts && pending(client)[0].status == SendStatus::Queued
        });
    }

    /// GEL-307: an upload that breaks off goes again by itself, twice,
    /// without the files that arrived; then the user sends it again, with
    /// the same nonce and as many tries.
    #[test]
    fn a_broken_upload_goes_again_twice_by_itself() {
        let api = Api::start(Some("0.23.0"), 201);
        api.upload("b.bin", Upload::Breaks);
        let client = signed_in(&api.url);
        client.write(|s| s.gateway = GatewayStatus::Open);
        client.send_files(DM, "zwei", vec![file("a.bin", 10), file("b.bin", 10)], None);
        waits_after(&client, &api, "b.bin", 1);
        let nonce = pending(&client)[0].nonce;
        // The second by the timer, the third as when the gateway is ready.
        waits_after(&client, &api, "b.bin", 2);
        client.flush_outbox();
        wait("it gives up", || failed(&client));
        assert_eq!(api.puts("b.bin").len(), 3);
        assert!(matches!(
            &pending(&client)[0].status,
            SendStatus::Failed(SendError::Request { error, .. })
                if crate::store::connection_lost(error)
        ));
        assert!(api.binds().is_empty(), "{:?}", api.binds());

        client.retry_send(DM, nonce);
        waits_after(&client, &api, "b.bin", 4);
        api.upload("b.bin", Upload::Taken);
        client.flush_outbox();
        wait("it went", || pending(&client).is_empty());
        assert_eq!(sent(&api), [(Some("zwei".into()), Some(nonce))]);
        assert_eq!(api.puts("a.bin").len(), 1);
    }

    /// GEL-306: breaks while the gateway is not open, and an upload the
    /// server could not prepare, wait without a limit.
    #[test]
    fn breaks_without_a_connection_do_not_count() {
        let api = Api::start(Some("0.23.0"), 201);
        api.upload("a.bin", Upload::Breaks);
        let client = signed_in(&api.url);
        client.write(|s| s.gateway = GatewayStatus::Reconnecting);
        client.send_files(DM, "", vec![file("a.bin", 10)], None);
        for puts in 1..=4 {
            waits_after(&client, &api, "a.bin", puts);
            client.flush_outbox();
        }
        waits_after(&client, &api, "a.bin", 5);

        client.write(|s| s.gateway = GatewayStatus::Open);
        api.answer(503);
        for _ in 0..4 {
            let asked = api.answers.attempts.lock().len();
            client.flush_outbox();
            wait("it asked again and waits", || {
                api.answers.attempts.lock().len() > asked
                    && pending(&client)[0].status == SendStatus::Queued
            });
        }
        assert!(!failed(&client));
    }

    /// GEL-307: "Abbrechen" ends the request at once. The row keeps what
    /// was written, nothing of it is sent until the user says so.
    #[test]
    fn a_stopped_upload_is_dropped_and_kept() {
        let api = Api::start(Some("0.23.0"), 201);
        api.upload("film.bin", Upload::Stalls);
        let client = signed_in(&api.url);
        // Far more than the sockets between them hold.
        let files = vec![OutgoingFile {
            data: Arc::new(vec![7; 32 * 1024 * 1024]),
            ..file("film.bin", 0)
        }];
        let reply = ReplyTo {
            id: Uuid::from_u128(50),
            mention: false,
            author: ReplyAuthor {
                name: "Jonas".into(),
                ..Default::default()
            },
        };
        client.send_files(DM, "Schau", files.clone(), Some(reply.clone()));
        wait("half of it is up", || {
            pending(&client).first().is_some_and(
                |p| matches!(p.upload_state(0), UploadState::Uploading { percent } if percent >= 50),
            )
        });
        assert!(matches!(
            pending(&client)[0].upload_state(0),
            UploadState::Uploading { percent } if percent < 100
        ));
        let nonce = pending(&client)[0].nonce;
        let stopped = client.stop_upload(DM, nonce).expect("uploading");
        assert_eq!(
            (&stopped.content, &stopped.files, &stopped.reply),
            (&"Schau".to_owned(), &files, &Some(reply))
        );
        assert!(client.stop_upload(DM, nonce).is_none(), "stopped already");
        settle(&client);
        *api.answers.released.lock() = true;
        wait("the app hung up", || *api.answers.dropped.lock() == 1);
        client.on_gateway(GatewayEvent::Ready);
        settle(&client);
        assert!(api.binds().is_empty(), "{:?}", api.binds());
        assert_eq!(pending(&client), [stopped]);

        api.upload("film.bin", Upload::Taken);
        client.retry_send(DM, nonce);
        wait("it went", || pending(&client).is_empty());
        assert_eq!(sent(&api), [(Some("Schau".into()), Some(nonce))]);
    }

    /// Stopped while it waits for the next try, it does not go either.
    #[test]
    fn a_stopped_upload_that_waited_stays() {
        let api = Api::start(Some("0.23.0"), 201);
        api.upload("a.bin", Upload::Breaks);
        let client = signed_in(&api.url);
        client.send_files(DM, "", vec![file("a.bin", 10)], None);
        waits_after(&client, &api, "a.bin", 1);
        let nonce = pending(&client)[0].nonce;
        assert!(client.stop_upload(DM, nonce).is_some());
        api.upload("a.bin", Upload::Taken);
        client.on_gateway(GatewayEvent::Ready);
        settle(&client);
        assert_eq!(api.puts("a.bin").len(), 1);
        assert!(api.binds().is_empty());
    }

    /// The last file arrived as "Abbrechen" came: the delivery finds the
    /// row stopped, or taken back and gone, and sends no message.
    #[test]
    fn a_delivery_whose_row_is_stopped_sends_nothing() {
        let api = Api::start(Some("0.23.0"), 201);
        let client = signed_in(&api.url);
        let on_its_way = PendingMessage {
            files: vec![file("a.bin", 10)],
            uploaded: vec![Uuid::from_u128(9)],
            ..PendingMessage::new(DM, "eins".into(), chrono::Utc::now())
        };
        let deliver = || {
            let delivery = client.deliver(on_its_way.clone());
            assert_eq!(client.runtime().block_on(delivery), Delivery::Stopped);
            assert!(api.binds().is_empty(), "{:?}", api.binds());
        };
        deliver();
        let stopped = PendingMessage {
            status: SendStatus::Failed(SendError::Stopped),
            ..on_its_way.clone()
        };
        client.write(|s| s.channel_mut(DM).pending.push(stopped.clone()));
        deliver();
        assert_eq!(pending(&client), [stopped]);
    }

    /// A signed upload address takes the bytes only with their length:
    /// storage refuses a chunked body.
    #[test]
    fn an_upload_goes_out_whole_with_its_length() {
        let api = Api::start(Some("0.23.0"), 201);
        let client = signed_in(&api.url);
        let sent = file("a.bin", 300_000);
        client.send_files(DM, "", vec![sent.clone()], None);
        wait("it went", || !api.binds().is_empty());
        let puts = api.puts("a.bin");
        assert_eq!(puts.len(), 1);
        let head = puts[0].head.to_lowercase();
        assert_eq!(head.matches("content-length:").count(), 1, "{head}");
        assert!(head.contains("content-length: 300000"), "{head}");
        assert!(!head.contains("transfer-encoding"), "{head}");
        assert!(puts[0].body == *sent.data, "the bytes differ");
    }
}
