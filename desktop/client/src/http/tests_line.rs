//! GEL-1104: what happens to requests when the gateway finds the line dead.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use std::sync::Arc;

use super::*;

/// A server whose connections can all fall silent without a word, as those
/// of a laptop that woke in another network; later ones work.
struct Server {
    http: Http,
    /// "<method> <path> dead|alive" of each request, as it came in.
    seen: Arc<Mutex<Vec<String>>>,
    /// Connections with a lower number are silent.
    living_from: Arc<AtomicUsize>,
    opened: Arc<AtomicUsize>,
    /// Lets `/slow` answers go on.
    more: Arc<AtomicBool>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (seen, living_from, opened, more) = (
            Arc::<Mutex<Vec<String>>>::default(),
            Arc::<AtomicUsize>::default(),
            Arc::<AtomicUsize>::default(),
            Arc::<AtomicBool>::default(),
        );
        let (log, from, count, go) = (
            seen.clone(),
            living_from.clone(),
            opened.clone(),
            more.clone(),
        );
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let nr = count.fetch_add(1, Ordering::SeqCst);
                let (log, from, go) = (log.clone(), from.clone(), go.clone());
                std::thread::spawn(move || {
                    let dead = || nr < from.load(Ordering::SeqCst);
                    serve(stream, &log, &dead, &go)
                });
            }
        });
        let http = Http::new(&origin).unwrap();
        *http.csrf.write() = Some("token".into());
        Self {
            http,
            seen,
            living_from,
            opened,
            more,
        }
    }

    /// Every connection open now is dead from here on.
    fn cut(&self) {
        self.living_from
            .store(self.opened.load(Ordering::SeqCst), Ordering::SeqCst);
    }

    /// No connection ever works again.
    fn cut_for_good(&self) {
        self.living_from.store(usize::MAX, Ordering::SeqCst);
    }

    async fn saw(&self, request: &str, times: usize) {
        let until = Instant::now() + Duration::from_secs(5);
        while self.count(request) < times {
            let seen = self.seen.lock().clone();
            assert!(Instant::now() < until, "{request} x{times} in {seen:?}");
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }

    fn count(&self, request: &str) -> usize {
        self.seen.lock().iter().filter(|r| *r == request).count()
    }
}

fn serve(
    mut stream: TcpStream,
    log: &Mutex<Vec<String>>,
    dead: &dyn Fn() -> bool,
    more: &AtomicBool,
) {
    let mut read = Vec::new();
    let mut piece = [0; 65536];
    loop {
        let head = loop {
            if let Some(at) = read.windows(4).position(|w| w == b"\r\n\r\n") {
                break at + 4;
            }
            match stream.read(&mut piece) {
                Ok(n @ 1..) => read.extend_from_slice(&piece[..n]),
                _ => return,
            }
        };
        let text = String::from_utf8_lossy(&read[..head]).to_ascii_lowercase();
        let line = String::from_utf8_lossy(&read[..head]);
        let asked: Vec<&str> = line.split(' ').take(2).collect();
        let (method, path) = (asked[0].to_owned(), asked[1].to_owned());
        let length: usize = text
            .split("content-length: ")
            .nth(1)
            .and_then(|rest| rest.split("\r\n").next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        let state = if dead() { "dead" } else { "alive" };
        log.lock().push(format!("{method} {path} {state}"));
        let silent = state == "dead";
        while read.len() < head + length {
            if path == "/slow-upload" && !more.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            match stream.read(&mut piece) {
                Ok(n @ 1..) => read.extend_from_slice(&piece[..n]),
                _ => return,
            }
        }
        read.drain(..head + length);
        if silent {
            continue;
        }
        let whole =
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 4\r\n\r\n";
        if stream.write_all(whole.as_bytes()).is_err() {
            return;
        }
        if path == "/slow" {
            let _ = stream.write_all(b"nu");
            while !more.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            let _ = stream.write_all(b"ll");
        } else {
            let _ = stream.write_all(b"null");
        }
    }
}

const SOON: Duration = Duration::from_secs(5);

fn run(test: impl Future<Output = ()>) {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        tokio::time::timeout(Duration::from_secs(20), test)
            .await
            .expect("done in time")
    });
}

/// After the connections died, nothing goes out on one of them any more.
#[test]
fn a_request_after_a_lost_line_uses_a_new_connection() {
    run(async {
        let server = Server::start();
        server.http.get::<()>("/a").await.unwrap();
        server.cut();
        server.http.line_lost();
        server.http.get::<()>("/b").await.unwrap();
        let _: () = server
            .http
            .send(Method::PATCH, "/c", &serde_json::json!({}))
            .await
            .unwrap();
        assert_eq!(
            *server.seen.lock(),
            ["GET /api/a alive", "GET /api/b alive", "PATCH /api/c alive"]
        );
    });
}

/// What was asked on the dead line is asked once more: a read, a picture,
/// and a message, which its nonce keeps single.
#[test]
fn reads_and_messages_on_a_dead_line_are_asked_again() {
    run(async {
        let server = Server::start();
        server.http.get::<()>("/a").await.unwrap();
        server.cut_for_good();
        let http = &server.http;
        let message = serde_json::json!({"content": "x", "nonce": "n"});
        let asked = async {
            tokio::join!(
                http.get::<()>("/read"),
                http.bytes("/picture", Download::Image),
                http.send_once::<_, ()>("/message", &message),
            )
        };
        let lost = async {
            for request in ["GET /api/read", "GET /picture", "POST /api/message"] {
                server.saw(&format!("{request} dead"), 1).await;
            }
            server.cut();
            http.line_lost();
        };
        let ((read, picture, sent), ()) =
            tokio::time::timeout(SOON, async { tokio::join!(asked, lost) })
                .await
                .expect("long before the request's own limit");
        read.unwrap();
        assert_eq!(picture.unwrap(), b"null");
        sent.unwrap();
        for request in ["GET /api/read", "GET /picture", "POST /api/message"] {
            assert_eq!(server.count(&format!("{request} alive")), 1, "{request}");
        }
    });
}

/// Any other write may have been done already: it is never repeated.
#[test]
fn another_write_on_a_dead_line_is_not_repeated() {
    run(async {
        let server = Server::start();
        server.http.get::<()>("/a").await.unwrap();
        server.cut_for_good();
        let http = server.http.clone();
        let body = serde_json::json!({"content": "x"});
        let writes = async {
            tokio::join!(
                http.send::<_, ()>(Method::POST, "/channels/1/messages", &body),
                http.send::<_, ()>(Method::PATCH, "/b", &body),
                http.send_empty::<()>(Method::DELETE, "/c"),
            )
        };
        let check = async {
            let asked = [
                "POST /api/channels/1/messages",
                "PATCH /api/b",
                "DELETE /api/c",
            ];
            for request in asked {
                server.saw(&format!("{request} dead"), 1).await;
            }
            server.cut();
            http.line_lost();
            // A later request is through: a repeat would have been, too.
            http.get::<()>("/later").await.unwrap();
            for request in asked {
                assert_eq!(server.count(&format!("{request} alive")), 0, "{request}");
            }
        };
        tokio::select! {
            _ = writes => panic!("nobody answers them"),
            () = check => {}
        }
    });
}

/// Connections that died while nobody used them: only the first try to get
/// back into a call waits in vain, not one for each of them.
#[test]
fn a_call_that_got_no_answer_tries_again_on_a_new_connection() {
    run(async {
        let server = Server::start();
        let (a, b) = tokio::join!(server.http.get::<()>("/a"), server.http.get::<()>("/b"));
        a.and(b).unwrap();
        server.cut();
        let ticket = |timeout| server.http.post_or_line_lost::<()>("/ticket", timeout);
        let error = ticket(Duration::from_millis(200)).await.unwrap_err();
        assert_eq!(error.code(), "timeout");
        ticket(SOON).await.unwrap();
        assert_eq!(server.count("POST /api/ticket dead"), 1);
        assert_eq!(server.count("POST /api/ticket alive"), 1);
    });
}

/// A network that comes and goes: one repeat, however many changes.
#[test]
fn many_network_changes_do_not_multiply_requests() {
    run(async {
        let server = Server::start();
        server.cut_for_good();
        let http = server.http.clone();
        let check = async {
            server.saw("GET /api/read dead", 1).await;
            http.line_lost();
            server.saw("GET /api/read dead", 2).await;
            for n in 0..20 {
                http.line_lost();
                let probe = http.clone();
                let asked = tokio::spawn(async move { probe.get::<()>(&format!("/{n}")).await });
                server.saw(&format!("GET /api/{n} dead"), 1).await;
                asked.abort();
            }
            assert_eq!(server.count("GET /api/read dead"), 2);
        };
        tokio::select! {
            _ = server.http.get::<()>("/read") => panic!("nobody answers it"),
            () = check => {}
        }
    });
}

/// Only the gateway's line was dead: an upload and a download under way on
/// connections that live go on and are not started again.
#[test]
fn a_transfer_on_a_living_connection_goes_on() {
    run(async {
        let server = Server::start();
        let http = server.http.clone();
        let file = Arc::new(vec![7; 8 * 1024 * 1024]);
        let target = std::env::temp_dir().join(format!("gelabber-line-{}", std::process::id()));
        let (begun, first_piece) = tokio::sync::oneshot::channel();
        let mut begun = Some(begun);
        let transfers = async {
            let none = Default::default();
            tokio::join!(
                http.put_upload("/slow-upload", &none, file, |_| {}),
                http.download_to("/slow", &target, Download::File, |_| {
                    if let Some(begun) = begun.take() {
                        let _ = begun.send(());
                    }
                }),
            )
        };
        let lost = async {
            server.saw("PUT /slow-upload alive", 1).await;
            first_piece.await.unwrap();
            for _ in 0..3 {
                http.line_lost();
            }
            http.get::<()>("/later").await.unwrap();
            server.more.store(true, Ordering::SeqCst);
        };
        let ((up, down), ()) = tokio::join!(transfers, lost);
        up.unwrap();
        assert_eq!(down.unwrap(), 4);
        let _ = std::fs::remove_file(&target);
        assert_eq!(server.count("PUT /slow-upload alive"), 1);
        assert_eq!(server.count("GET /slow alive"), 1);
    });
}
