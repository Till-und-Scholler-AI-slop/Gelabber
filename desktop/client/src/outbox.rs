//! Sends that wait for the connection (GEL-306). A send the missing
//! connection stopped is queued; the queue goes out one send at a time,
//! each conversation's in their order, when the gateway is connected again
//! and on a backoff timer while anything waits, so a setup where only the
//! socket is blocked still sends. The app keeps every unsent row across a
//! restart ([`State::outbox`], [`Client::restore_outbox`]).

use std::time::Duration;

use uuid::Uuid;

use crate::Client;
use crate::store::{PendingMessage, SendStatus, State, StoredSend};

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
    /// Failed for good, uncertain or gone: the next one may go.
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
}

impl Client {
    /// Whether the server drops a repeated nonce (v0.18 on), so a send
    /// whose answer was lost can go again without showing up twice.
    /// Servers before v0.18 do not (remove in v0.19).
    pub(crate) fn server_dedupes(&self) -> bool {
        self.http()
            .server_version()
            .is_some_and(|v| crate::version::at_least(&v, 0, 18))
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
        let dedupe = self.server_dedupes();
        let queued = self.write(|s| {
            if s.me().map(|u| u.id) != Some(user) {
                return false;
            }
            for row in stored {
                let history = s.channel_mut(row.channel_id);
                if history.pending.iter().all(|p| p.nonce != row.nonce) {
                    history.pending.push(PendingMessage::restored(row, dedupe));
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
    use crate::store::{OutgoingFile, SendError, Session, View};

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

    /// A fake API whose `POST`s under `/api/channels/` answer `status`:
    /// 201 with the message (nonce echoed), or the error that status
    /// stands for. The session answer names `version`.
    struct Api {
        url: String,
        status: Arc<Mutex<u16>>,
        attempts: Arc<Mutex<Vec<Attempt>>>,
    }

    impl Api {
        fn start(version: Option<&'static str>, status: u16) -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let status = Arc::new(Mutex::new(status));
            let attempts = Arc::new(Mutex::new(Vec::new()));
            let (answer, log) = (status.clone(), attempts.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { return };
                    let (answer, log) = (answer.clone(), log.clone());
                    std::thread::spawn(move || serve(&mut stream, version, &answer, &log));
                }
            });
            Self {
                url,
                status,
                attempts,
            }
        }

        fn answer(&self, status: u16) {
            *self.status.lock() = status;
        }

        /// The messages' `POST`s so far.
        fn binds(&self) -> Vec<Attempt> {
            self.attempts
                .lock()
                .iter()
                .filter(|a| a.path.ends_with("/messages"))
                .cloned()
                .collect()
        }
    }

    fn serve(
        stream: &mut std::net::TcpStream,
        version: Option<&str>,
        answer: &Mutex<u16>,
        log: &Mutex<Vec<Attempt>>,
    ) {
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
            while data.len() < end + 4 + length {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    return;
                }
                data.extend_from_slice(&buf[..n]);
            }
            break (head, data[end + 4..end + 4 + length].to_vec());
        };
        let line = head.lines().next().unwrap_or("");
        let path = line.split(' ').nth(1).unwrap_or("").to_owned();
        let (status, body) = if line.starts_with("GET /api/auth/session ") {
            let session = serde_json::json!({
                "user": null, "csrf_token": "t", "server_version": version,
            });
            (200, session.to_string())
        } else if line.starts_with("POST /api/channels/") {
            let sent: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let nonce = sent["nonce"].as_str().and_then(|n| n.parse().ok());
            let content = sent["content"].as_str().map(str::to_owned);
            let status = *answer.lock();
            log.lock().push(Attempt {
                path: path.clone(),
                nonce,
                content: content.clone(),
                status,
            });
            let body = match status {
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
                    "id": ME, "email": "ich@example.test", "name": "Ich",
                    "created_at": "2026-10-01T00:00:00Z", "locale": "de",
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
        let api = Api::start(Some("0.18.0"), 503);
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
        let api = Api::start(Some("0.18.0"), 503);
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

    /// A bind whose answer was lost is sent again only to a server that
    /// drops a repeated nonce; before v0.18 it stays "Status unklar".
    #[test]
    fn a_lost_answer_is_sent_again_only_where_the_server_drops_repeats() {
        for version in [Some("0.17.2"), None] {
            let api = Api::start(version, 503);
            let client = signed_in(&api.url);
            client.send_message(DM, "eins", None);
            wait("eins is uncertain", || {
                pending(&client)
                    .iter()
                    .any(|p| matches!(p.status, SendStatus::Uncertain(_)))
            });
            api.answer(201);
            client.on_gateway(GatewayEvent::Ready);
            settle(&client);
            assert_eq!(api.binds().len(), 1, "{version:?}: {:?}", api.binds());
            assert!(matches!(
                pending(&client)[0].status,
                SendStatus::Uncertain(_)
            ));
        }
    }

    /// A send the server refused keeps its error and is not sent again.
    #[test]
    fn a_refused_send_is_not_sent_again() {
        let api = Api::start(Some("0.18.0"), 403);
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
        let api = Api::start(Some("0.18.0"), 503);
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
        let api = Api::start(Some("0.18.0"), 503);
        let before = signed_in(&api.url);
        before.send_message(DM, "Hallo", None);
        let file = OutgoingFile {
            filename: "liste.txt".into(),
            content_type: "text/plain".into(),
            data: Arc::new(b"Milch".to_vec()),
            description: None,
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
        let tried = api.attempts.lock().len();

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
        assert_eq!(api.attempts.lock().len(), tried + 1);
    }
}
