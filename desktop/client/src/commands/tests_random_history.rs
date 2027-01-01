//! Random walks through two conversations: the real client against a stand-in
//! server whose answers come late, out of order or not at all, while messages
//! come, change and go and events are missed. [`Server`] is the truth; after
//! every step the rows held are compared with it, and once all is quiet they
//! have to be the same.
//!
//! `GELABBER_WALKS=1000..2000` walks these seeds instead of the fixed ones,
//! `GELABBER_WALK_LOG=1` prints every step.

use super::tests::signed_in;
use crate::Client;
use crate::gateway::GatewayEvent;
use crate::models::{EventFrame, EventKind, ReadState, Topic};
use crate::store::SendStatus;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};
use uuid::Uuid;

const ROOMS: [Uuid; 2] = [Uuid::from_u128(5), Uuid::from_u128(6)];
const ME: Uuid = Uuid::from_u128(1);
/// Messages have the ids from here on, in their order.
const FIRST_ID: u128 = 1 << 64;
const START: i64 = 1_790_000_000;

fn id(n: i64) -> Uuid {
    Uuid::from_u128(FIRST_ID + n as u128)
}

fn number(id: Uuid) -> i64 {
    id.as_u128().wrapping_sub(FIRST_ID) as i64
}

fn at(n: i64) -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::from_timestamp(START + n, 0).unwrap()
}

/// Right after message `n`, where no message is: what joins and read marks
/// carry. Only a request for both sides of a place has such a cursor.
fn past(n: i64) -> chrono::DateTime<chrono::Utc> {
    at(n) + chrono::Duration::microseconds(1)
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn between(&mut self, from: i64, to: i64) -> i64 {
        from + self.below((to - from + 1) as usize) as i64
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

#[derive(Clone)]
struct Written {
    n: i64,
    room: usize,
    mine: bool,
    revision: i64,
    nonce: Option<String>,
    gone: bool,
}

impl Written {
    fn content(&self) -> String {
        format!("m{} v{}", self.n, self.revision)
    }

    fn json(&self, nonce: bool) -> Value {
        let mut row = json!({
            "id": id(self.n), "channel_id": ROOMS[self.room], "content": self.content(),
            "author": {
                "id": if self.mine { ME } else { Uuid::from_u128(2) },
                "name": "Jonas", "avatar_url": null,
            },
            "created_at": at(self.n), "revision": self.revision, "created_order": self.n,
            "attachments": [], "reactions": [],
        });
        if let Some(sent) = self.nonce.as_ref().filter(|_| nonce) {
            row["nonce"] = json!(sent);
        }
        row
    }
}

/// An event on its way to the client.
enum Sent {
    Event(EventFrame),
    /// Here events went missing: the client hears of the gap, of this room
    /// or of everything.
    Missed(Option<usize>),
}

/// What is true.
struct Server {
    written: Vec<Written>,
    /// The first message written while the client ran.
    live: i64,
    /// The position read in each room, and the one joined after.
    read: [Option<i64>; 2],
    joined: [i64; 2],
    events: VecDeque<Sent>,
    /// Numbers of messages whose event the client got.
    announced: HashSet<i64>,
    /// Messages the client knows to be deleted.
    buried: HashSet<i64>,
}

type Answer = (&'static str, Value);

fn refused(status: &'static str, code: &str) -> Answer {
    (status, json!({"error": code, "message": ""}))
}

impl Server {
    fn rows(&self, room: usize) -> impl DoubleEndedIterator<Item = &Written> {
        let here = move |m: &&Written| m.room == room && !m.gone;
        self.written.iter().filter(here)
    }

    fn event(&mut self, t: EventKind, n: i64) {
        let m = &self.written[n as usize];
        let frame = EventFrame {
            t,
            s: ROOMS[m.room],
            c: Some(ROOMS[m.room]),
            n: 0,
            ep: None,
            i: Some(id(n)),
            d: (t != EventKind::D).then(|| m.json(t == EventKind::C)),
            r: None,
            personal: crate::Personal::No,
        };
        self.events.push_back(Sent::Event(frame));
    }

    fn write(&mut self, room: usize, mine: bool, nonce: Option<String>) -> i64 {
        let n = self.written.len() as i64;
        self.written.push(Written {
            n,
            room,
            mine,
            revision: 1,
            nonce,
            gone: false,
        });
        self.event(EventKind::C, n);
        n
    }

    fn delete(&mut self, n: i64) {
        if !std::mem::replace(&mut self.written[n as usize].gone, true) {
            self.event(EventKind::D, n);
        }
    }

    fn read_state(&self, room: usize) -> Value {
        let read = self.read[room];
        let from = read.unwrap_or(0).max(self.joined[room]);
        let unread = self.rows(room).filter(|m| m.n > from && !m.mine).count();
        json!({
            "channel_id": ROOMS[room], "server_id": null,
            "read_message_id": read.map(id), "read_at": read.map(past), "read_order": read,
            "membership_at": past(self.joined[room]),
            "latest_order": self.rows(room).next_back().map(|m| m.n),
            "suppress_everyone": false, "content_hidden": false,
            "unread_count": unread.min(100), "mention_count": 0,
        })
    }

    fn answer(&mut self, request: &Request) -> Answer {
        let path = request.path.as_str();
        if path == "/messages/unread" {
            return ("200 OK", json!([self.read_state(0), self.read_state(1)]));
        }
        if let Some(message) = path.strip_prefix("/messages/") {
            let n = number(message.parse().unwrap());
            if self.written[n as usize].gone {
                return refused("404 Not Found", "not_found");
            }
            self.delete(n);
            return ("204 No Content", Value::Null);
        }
        let room = request.room().expect("a room");
        if path.ends_with("/read") {
            let upto = request.body["message_id"].as_str();
            let upto = upto.map(|id| number(id.parse().unwrap()));
            if upto.is_some_and(|n| self.written[n as usize].gone) {
                return refused("404 Not Found", "not_found");
            }
            let newest = self.rows(room).next_back().map(|m| m.n);
            self.read[room] = self.read[room].max(upto.or(newest));
            return ("200 OK", self.read_state(room));
        }
        if request.method == "POST" {
            let nonce = request.body["nonce"].as_str().expect("a nonce").to_owned();
            let before = |m: &&Written| m.nonce.as_ref() == Some(&nonce);
            let n = self.written.iter().find(before).map(|m| m.n);
            let n = n.unwrap_or_else(|| self.write(room, true, Some(nonce)));
            return ("201 Created", self.written[n as usize].json(true));
        }
        if let Some(target) = path.strip_suffix("/context") {
            let n = number(target.rsplit('/').next().unwrap().parse().unwrap());
            if self.written[n as usize].gone {
                return refused("404 Not Found", "not_found");
            }
            let mut rows: Vec<_> = self.rows(room).filter(|m| m.n < n).collect();
            let mut rows = rows.split_off(rows.len().saturating_sub(30));
            rows.extend(self.rows(room).filter(|m| m.n >= n).take(31));
            let rows: Vec<_> = rows.iter().map(|m| m.json(false)).collect();
            let around = json!({"target_id": id(n), "messages": rows, "before": "", "after": ""});
            return ("200 OK", around);
        }
        let limit = request.limit();
        let (rows, more): (Vec<_>, bool) = if let Some(after) = request.cursor("after") {
            let newer: Vec<_> = self.rows(room).filter(|m| key(m.n) > after).collect();
            let more = newer.len() > limit;
            (newer.into_iter().take(limit).collect(), more)
        } else {
            let before = request.cursor("before");
            let older = |m: &&Written| before.is_none_or(|before| key(m.n) < before);
            let mut older: Vec<_> = self.rows(room).filter(older).collect();
            let over = older.len().saturating_sub(limit);
            (older.split_off(over), over > 0)
        };
        let rows: Vec<_> = rows.iter().map(|m| m.json(false)).collect();
        ("200 OK", json!({"messages": rows, "has_more": more}))
    }
}

type Key = (chrono::DateTime<chrono::Utc>, Uuid);

fn key(n: i64) -> Key {
    (at(n), id(n))
}

struct Request {
    method: String,
    path: String,
    query: String,
    body: Value,
    /// What the server said to it, until that arrives.
    answer: Option<Answer>,
    reply: Sender<Answer>,
    /// It is for where the reader wants to go.
    leaves: bool,
}

impl Request {
    fn room(&self) -> Option<usize> {
        let rest = self.path.strip_prefix("/channels/")?;
        let room: Uuid = rest.split('/').next()?.parse().ok()?;
        ROOMS.iter().position(|r| *r == room)
    }

    fn param(&self, name: &str) -> Option<&str> {
        let mut params = self.query.split('&').filter_map(|p| p.split_once('='));
        params.find_map(|(key, value)| (key == name).then_some(value))
    }

    fn limit(&self) -> usize {
        self.param("limit").map_or(50, |l| l.parse().unwrap())
    }

    fn cursor(&self, side: &str) -> Option<Key> {
        let text = self.param(side)?.replace("%3A", ":").replace("%7C", "|");
        let (at, id) = text.split_once('|')?;
        Some((at.parse().unwrap(), id.parse().unwrap()))
    }

    /// One of the two requests for the messages on both sides of a place.
    fn side(&self) -> Option<Key> {
        let cursor = self.cursor("before").or_else(|| self.cursor("after"))?;
        (cursor.0.timestamp_subsec_micros() != 0).then_some(cursor)
    }

    /// Waits until the test answers it; the others are not part of the walk.
    fn held(&self) -> bool {
        match (self.method.as_str(), self.path.as_str()) {
            ("GET", "/messages/unread") => true,
            ("DELETE", path) => path.starts_with("/messages/"),
            ("PUT", path) => path.ends_with("/read"),
            (_, path) => self.room().is_some() && path.contains("/messages"),
        }
    }

    fn name(&self) -> String {
        let end = self.path.rsplit('/').next().unwrap_or_default();
        let side = |side| Some(format!("{side} {}", number(self.cursor(side)?.1) as i32));
        let what = side("before").or_else(|| side("after")).unwrap_or_default();
        format!("{} {:?} {end} {what}", self.method, self.room())
    }
}

/// One connection of the client: requests one after another.
fn connection(stream: std::net::TcpStream, open: &Mutex<Vec<Request>>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let mut out = stream.try_clone()?;
    let mut lines = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if lines.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let mut words = line.split_whitespace();
        let method = words.next().unwrap_or_default().to_owned();
        let url = words.next().unwrap_or_default().to_owned();
        let mut length = 0;
        loop {
            let mut header = String::new();
            lines.read_line(&mut header)?;
            let header = header.trim().to_ascii_lowercase();
            if let Some(n) = header.strip_prefix("content-length:") {
                length = n.trim().parse().unwrap();
            }
            if header.is_empty() {
                break;
            }
        }
        let mut body = vec![0; length];
        lines.read_exact(&mut body)?;
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        let (reply, answered) = channel();
        let request = Request {
            method,
            path: path.trim_start_matches("/api").to_owned(),
            query: query.to_owned(),
            body: serde_json::from_slice(&body).unwrap_or_default(),
            answer: None,
            reply,
            leaves: false,
        };
        let (status, body) = if request.held() {
            open.lock().push(request);
            let Ok(answer) = answered.recv() else {
                return Ok(());
            };
            answer
        } else {
            match request.path.as_str() {
                "/auth/session" => ("200 OK", json!({"user": null, "csrf_token": "t"})),
                "/servers" => ("200 OK", json!([])),
                "/dms" => ("200 OK", dms()),
                _ => refused("404 Not Found", "not_found"),
            }
        };
        let body = match status {
            "204 No Content" => String::new(),
            _ => body.to_string(),
        };
        write!(
            out,
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )?;
    }
}

fn dms() -> Value {
    let dm = |id: &Uuid| {
        json!({
            "id": id, "kind": "dm", "created_at": at(0), "callable": true,
            "peer": {"id": Uuid::from_u128(2), "name": "Jonas", "avatar_url": null},
        })
    };
    ROOMS.iter().map(dm).collect()
}

/// The list as the reader has it open (`PaneState` of the app): what it asks
/// for, and where it stands.
#[derive(Default)]
struct Pane {
    /// Everything after it was unread when the conversation opened.
    mark: Option<i64>,
    marked: bool,
    opened: bool,
    asked_unread: bool,
    /// Older pages the opening asked for.
    sought: u32,
    older_asked: Option<Key>,
    to_latest: bool,
    latest_asked: bool,
    at_end: bool,
    last_marked: Option<Uuid>,
    /// The rows in front of the reader, apart from the newest: until they
    /// leave, no answer puts others there.
    place: Vec<i64>,
    /// Requests failed or events were missed meanwhile: it may open elsewhere.
    disturbed: bool,
}

struct Walk {
    seed: u64,
    random: Random,
    client: Client,
    server: Server,
    open: Arc<Mutex<Vec<Request>>>,
    /// The client's connections, and where it opens them.
    streams: Arc<Mutex<Vec<std::net::TcpStream>>>,
    address: std::net::SocketAddr,
    room: usize,
    panes: [Pane; 2],
    /// The newest message that was on the screen, per room.
    seen: [i64; 2],
    /// Messages of mine whose delete can be taken back, or is on its way.
    withheld: HashSet<i64>,
    leaving: HashSet<i64>,
    /// What came live since the rows are apart from the newest, per room.
    came: [HashSet<i64>; 2],
    missed: bool,
    /// The reader asked for the newest messages or the first unread one, per
    /// room: the answer may take the list there, whatever they do meanwhile.
    leaves: [bool; 2],
    /// How often they asked for that.
    jumps: usize,
    log: Vec<String>,
}

impl Drop for Walk {
    /// Thousands of walks run one after another: none leaves a thread, or a
    /// port that waits for its connection to end.
    fn drop(&mut self) {
        self.open = Arc::default();
        for stream in self.streams.lock().drain(..) {
            let _ = socket2::SockRef::from(&stream).set_linger(Some(Duration::ZERO));
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        let _ = std::net::TcpStream::connect(self.address);
    }
}

impl Walk {
    fn new(seed: u64) -> Self {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9));
        let mut server = Server {
            written: vec![Written {
                n: 0,
                room: 2,
                mine: false,
                revision: 1,
                nonce: None,
                gone: true,
            }],
            live: 0,
            read: [None; 2],
            joined: [0; 2],
            events: VecDeque::new(),
            announced: HashSet::new(),
            buried: HashSet::new(),
        };
        let sizes = [160, 250, 420, 900];
        let sizes = [sizes[random.below(4)], random.between(20, 260)];
        for (room, size) in sizes.into_iter().enumerate() {
            let first = server.written.len() as i64;
            for _ in 0..size {
                let mine = random.one_in(12);
                server.write(room, mine, None);
            }
            match random.below(6) {
                // Nothing read since joining.
                0 => server.joined[room] = first + random.between(-1, size / 2),
                _ => server.read[room] = Some(first + random.between(0, size - 1)),
            }
        }
        server.events.clear();
        server.live = server.written.len() as i64;

        let open = Arc::new(Mutex::new(Vec::new()));
        let streams = Arc::new(Mutex::new(Vec::new()));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let url = format!("http://{address}");
        let requests = (Arc::downgrade(&open), streams.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let Some(open) = requests.0.upgrade() else {
                    return;
                };
                requests.1.lock().push(stream.try_clone().unwrap());
                std::thread::spawn(move || connection(stream, &open));
            }
        });
        let client = Client::new(&url).unwrap();
        client.set_undo_time(Duration::from_secs(3_600));
        signed_in(&client, Uuid::nil());
        client.write(|s| {
            s.channels.clear();
            s.bootstrapped = true;
            s.show_dms(0, serde_json::from_value(dms()).unwrap());
            for (room, id) in ROOMS.into_iter().enumerate() {
                let row: ReadState = serde_json::from_value(server.read_state(room)).unwrap();
                s.read.insert(id, row);
            }
        });
        let seen = server.read.map(|read| read.unwrap_or(0));
        let seen = [0, 1].map(|room| seen[room].max(server.joined[room]));
        Self {
            seed,
            random,
            client,
            server,
            open,
            streams,
            address,
            room: 0,
            panes: Default::default(),
            seen,
            withheld: HashSet::new(),
            leaving: HashSet::new(),
            came: Default::default(),
            missed: false,
            leaves: [false; 2],
            jumps: 0,
            log: Vec::new(),
        }
    }

    fn note(&mut self, what: impl Into<String>) {
        let what = what.into();
        if std::env::var_os("GELABBER_WALK_LOG").is_some() {
            println!("{what}");
        }
        self.log.push(what);
    }

    #[track_caller]
    fn fault(&self, what: &str) -> ! {
        let from = self.log.len().saturating_sub(60);
        panic!(
            "walk {}: {what}\nroom {}, holds {}\n{}",
            self.seed,
            self.room,
            spans(&self.held(self.room)),
            self.log[from..].join("\n")
        );
    }

    /// Until every task of the client waits for an answer held here.
    fn settle(&self) {
        let start = Instant::now();
        loop {
            let waiting = {
                let open = self.open.lock();
                let mut sides: HashMap<Key, (usize, usize)> = HashMap::new();
                for (side, request) in open.iter().filter_map(|r| Some((r.side()?, r))) {
                    let both = sides.entry(side).or_default();
                    match request.param("before") {
                        Some(_) => both.0 += 1,
                        None => both.1 += 1,
                    }
                }
                let alone = open.iter().filter(|r| r.side().is_none()).count();
                alone + sides.values().map(|(a, b)| a.min(b)).sum::<usize>()
            };
            let busy = self
                .client
                .inner
                .busy
                .load(std::sync::atomic::Ordering::Acquire);
            if busy == waiting {
                return;
            }
            if start.elapsed() > Duration::from_secs(10) {
                let open: Vec<_> = self.open.lock().iter().map(Request::name).collect();
                self.fault(&format!("{busy} tasks wait for {open:?}"));
            }
            std::thread::sleep(Duration::from_micros(50));
        }
    }

    fn held(&self, room: usize) -> Vec<i64> {
        self.client.with_state(|s| {
            let rows = s.messages(ROOMS[room]).map(|h| &h.messages);
            rows.into_iter().flatten().map(|m| number(m.id)).collect()
        })
    }

    // ------------------------------------------------------------- the list

    /// What the page does every frame: keeps the conversation open and asks
    /// for the rows it needs, until it asks for nothing new.
    fn frame(&mut self) {
        for _ in 0..40 {
            self.client.open_dm(ROOMS[self.room]);
            self.settle();
            let (open, jumps) = (self.open.lock().len(), self.jumps);
            if !self.list() {
                return;
            }
            self.settle();
            if self.jumps > jumps {
                self.leaves[self.room] = true;
                self.leave_with(open);
            }
        }
        self.fault("the list asks without end");
    }

    /// One frame of the list; whether it asked for something.
    fn list(&mut self) -> bool {
        let room = ROOMS[self.room];
        let state = self.client.state();
        let Some(h) = state.messages(room).filter(|h| h.loaded) else {
            return false;
        };
        let pane = &mut self.panes[self.room];
        if !pane.marked {
            pane.marked = true;
            let unread = state.read.get(&room).filter(|r| r.unread_count > 0);
            pane.mark = unread.map(|r| match r.last_read() {
                Some(id) => number(id),
                None => r.membership_at.timestamp() - START,
            });
        }
        let (many, error, loading) = (state.many_unread(room), h.error.is_some(), h.loading_older);
        let (apart, has_more) = (h.apart.clone(), h.has_more);
        let rows: Vec<Uuid> = h.messages.iter().map(|m| m.id).collect();
        let (busy, start) = (h.loading, h.start());
        drop(state);

        if error || loading {
            pane.older_asked = None;
        }
        pane.disturbed |= error;
        let older = |pane: &mut Pane, client: &Client| {
            pane.older_asked = start;
            client.load_older(room);
        };
        if !pane.opened {
            let first = pane.mark.map(|mark| {
                let reached = !has_more || rows.iter().any(|id| number(*id) <= mark);
                let first = rows.iter().copied().find(|id| number(*id) > mark);
                (reached, first)
            });
            match first {
                _ if error => pane.opened = true,
                Some((true, Some(_))) => pane.opened = true,
                None | Some((true, None)) if apart.is_none() => {
                    pane.opened = true;
                    pane.at_end = true;
                }
                _ if loading || busy || (start.is_some() && pane.older_asked == start) => {}
                _ if many && !pane.asked_unread => {
                    pane.asked_unread = true;
                    self.jumps += 1;
                    self.client.load_unread(room);
                    return true;
                }
                None | Some((true, None)) => {
                    pane.opened = true;
                    pane.to_latest = true;
                }
                Some((false, _)) if pane.sought == 10 => {
                    if pane.asked_unread && !pane.disturbed {
                        self.fault("it does not open at the first unread message");
                    }
                    pane.opened = true;
                }
                Some((false, _)) => {
                    pane.sought += 1;
                    older(pane, &self.client);
                    return true;
                }
            }
        }
        if pane.to_latest {
            pane.place.clear();
            pane.opened = true;
            if apart.is_none() {
                pane.to_latest = false;
                pane.latest_asked = false;
                pane.at_end = true;
            } else if !std::mem::replace(&mut pane.latest_asked, true) {
                self.jumps += 1;
                self.client.load_newest(room);
                return true;
            } else if apart.as_ref().is_some_and(|apart| apart.failed) {
                pane.to_latest = false;
                pane.latest_asked = false;
            }
        }
        if apart.is_some() {
            pane.at_end = false;
        }
        if rows.is_empty() && has_more && !loading && !error && pane.older_asked != start {
            older(pane, &self.client);
            return true;
        }
        if rows.is_empty() && apart.is_some_and(|a| !a.loading && !a.failed) && pane.opened {
            self.client.load_newer(room);
            return true;
        }
        if pane.opened && pane.at_end && !rows.is_empty() {
            let newest = rows.last().copied();
            let shown = number(newest.unwrap_or_default());
            self.seen[self.room] = self.seen[self.room].max(shown);
            if newest != pane.last_marked {
                pane.last_marked = newest;
                self.client.mark_seen(room);
                return true;
            }
        }
        false
    }

    /// The requests from `at` on are for where the reader wants to go.
    fn leave_with(&self, at: usize) {
        let mut open = self.open.lock();
        let asked = open.iter_mut().skip(at);
        asked.for_each(|r| r.leaves = r.room().is_some());
    }

    fn scroll_up(&mut self) {
        let room = ROOMS[self.room];
        self.panes[self.room].at_end = false;
        self.client.load_older(room);
    }

    fn scroll_down(&mut self) {
        let room = ROOMS[self.room];
        let apart = self
            .client
            .with_state(|s| s.messages(room).is_some_and(|h| h.apart.is_some()));
        if apart {
            self.client.load_newer(room);
        } else {
            self.panes[self.room].at_end = true;
        }
    }

    /// "Erneut laden" on whatever did not load.
    fn load_again(&mut self) -> bool {
        let room = ROOMS[self.room];
        let failed = self.client.with_state(|s| {
            s.messages(room).is_some_and(|h| {
                h.error.is_some() || h.apart.as_ref().is_some_and(|apart| apart.failed)
            })
        });
        if failed {
            self.note("again");
            self.client.reload_channel(room);
            self.settle();
        }
        failed
    }

    // ---------------------------------------------------- answers and events

    /// One event, or the news that some went missing.
    fn deliver_event(&mut self) -> bool {
        let Some(sent) = self.server.events.pop_front() else {
            return false;
        };
        match sent {
            Sent::Event(event) => {
                let n = number(event.i.unwrap());
                self.note(format!("event {:?} {n}", event.t));
                match event.t {
                    EventKind::C => self.server.announced.insert(n),
                    EventKind::D => self.server.buried.insert(n),
                    _ => false,
                };
                // As `on_gateway`, without its timer for the unread counts.
                self.client.write(|s| s.apply_event(&event));
                let room = self.server.written[n as usize].room;
                let apart = self
                    .client
                    .with_state(|s| s.messages(ROOMS[room]).is_some_and(|h| h.apart.is_some()));
                match event.t {
                    EventKind::C if apart => self.came[room].insert(n),
                    _ => self.came[room].remove(&n),
                };
            }
            Sent::Missed(room) => {
                self.note(format!("gap {room:?}"));
                self.panes.iter_mut().for_each(|p| p.disturbed = true);
                self.missed = true;
                let topic = |room: usize| Topic::channel(ROOMS[room], ROOMS[room]);
                let gap = room.map_or(GatewayEvent::Resync, |r| GatewayEvent::Gap(topic(r)));
                self.client.on_gateway(gap);
            }
        }
        true
    }

    /// The server reads, or answers what it has read: the two are steps of
    /// their own, so an answer can be old.
    fn answer(&mut self, at: usize, fails: bool) {
        let (mut request, rest) = {
            let mut open = self.open.lock();
            let request = open.remove(at);
            (request, open.len())
        };
        let name = request.name();
        if fails {
            self.note(format!("{name} fails, {rest} open"));
            self.panes.iter_mut().for_each(|p| p.disturbed = true);
            request.answer = Some(refused("500 Internal Server Error", "internal"));
        }
        let Some(answer) = request.answer.take() else {
            self.note(format!("{name} read, {rest} more open"));
            let answer = self.server.answer(&request);
            self.check_read(&name);
            request.answer = Some(answer);
            self.open.lock().insert(at, request);
            return;
        };
        self.note(format!("{name} answered {}, {rest} open", answer.0));
        if request.method == "DELETE" {
            let message = request.path.rsplit('/').next().unwrap();
            let n = number(message.parse().unwrap());
            self.withheld.remove(&n);
            self.leaving.remove(&n);
            if !answer.0.starts_with('5') {
                self.server.buried.insert(n);
            }
        }
        if let Some(room) = request.room() {
            self.came[room].clear();
        }
        // The other side of the same place goes with it.
        let mut replies = vec![(request.reply.clone(), answer)];
        if let Some(side) = request.side() {
            let others: Vec<_> = {
                let mut open = self.open.lock();
                open.extract_if(.., |r| r.side() == Some(side)).collect()
            };
            for mut other in others {
                let answer = other.answer.take();
                let answer = answer.unwrap_or_else(|| self.server.answer(&other));
                replies.push((other.reply, answer));
            }
        }
        let open = self.open.lock().len();
        for (reply, answer) in replies {
            let _ = reply.send(answer);
        }
        if request.leaves {
            // What it asks for next, when that was not enough.
            self.settle();
            self.leave_with(open);
        }
    }

    // --------------------------------------------------------------- checks

    /// The read position is never past what was on the screen.
    fn check_read(&self, name: &str) {
        for room in 0..2 {
            let Some(read) = self.server.read[room] else {
                continue;
            };
            let own = self.server.written[read as usize].mine;
            if read > self.seen[room] && !own {
                self.fault(&format!(
                    "{name}: room {room} is read up to {read}, seen up to {}",
                    self.seen[room]
                ));
            }
        }
    }

    /// What holds at any moment.
    fn check(&mut self) {
        self.check_place();
        if std::env::var_os("GELABBER_WALK_LOG").is_some() {
            let rows = spans(&self.held(self.room));
            let apart = self.client.with_state(|s| {
                let h = s.messages(ROOMS[self.room])?;
                h.apart
                    .as_ref()
                    .map(|a| (a.newest, number(a.end.1), a.ahead.len()))
            });
            println!("    {}: {rows}, apart {apart:?}", self.room);
        }
        for (room, place) in ROOMS.into_iter().enumerate() {
            self.client.with_state(|s| {
                // Before, the list shows placeholders.
                let Some(h) = s.messages(place).filter(|h| h.loaded) else {
                    return;
                };
                let rows: Vec<i64> = h.messages.iter().map(|m| number(m.id)).collect();
                if let Some(w) = rows.windows(2).find(|w| w[0] >= w[1]) {
                    self.fault(&format!("room {room}: {} before {}", w[0], w[1]));
                }
                if let Some(n) = rows.iter().find(|n| self.server.buried.contains(n)) {
                    self.fault(&format!("room {room}: {n} is deleted and shown"));
                }
                let sent = |p: &&crate::PendingMessage| {
                    let nonce = p.nonce.to_string();
                    let saved = |m: &&Written| m.nonce.as_ref() == Some(&nonce);
                    let n = self.server.written.iter().find(saved).map(|m| m.n);
                    n.is_some_and(|n| self.server.announced.contains(&n) && rows.contains(&n))
                };
                if let Some(twice) = h.pending.iter().find(sent) {
                    self.fault(&format!("room {room}: shown twice: {}", twice.content));
                }
                // A hole is an excuse only for what the client cannot know of.
                let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
                    return;
                };
                let inside = self.server.rows(room).map(|m| m.n);
                let inside = inside.filter(|n| (first..=last).contains(&n));
                let known = |n: &i64| {
                    !rows.contains(n)
                        && !self.withheld.contains(n)
                        && (self.server.announced.contains(n) || *n < self.server.live)
                };
                if let Some(n) = inside.into_iter().find(known) {
                    self.fault(&format!("room {room}: {n} is missing in between"));
                }
            });
        }
    }

    /// The list stays where its reader is.
    fn check_place(&mut self) {
        let rows = self.held(self.room);
        let apart = self.client.with_state(|s| {
            let h = s.messages(ROOMS[self.room]);
            h.is_some_and(|h| h.apart.is_some())
        });
        for (room, leaves) in self.leaves.iter_mut().enumerate() {
            let asked = |r: &Request| r.leaves && r.room() == Some(room);
            // Back before its last opening was answered, it opens again later.
            let opens = self.client.with_state(|s| {
                let h = s.messages(ROOMS[room]);
                s.view.channel != Some(ROOMS[room]) || h.is_some_and(|h| h.stale)
            });
            *leaves &= opens || self.open.lock().iter().any(asked);
        }
        let leaves = self.leaves[self.room];
        let pane = &mut self.panes[self.room];
        let place = std::mem::take(&mut pane.place);
        if apart && pane.opened && !pane.to_latest && !leaves {
            pane.place = rows.clone();
        }
        let left = |n: &i64| !self.server.written[*n as usize].gone && !self.withheld.contains(n);
        if place.iter().any(left) && !place.iter().any(|n| rows.contains(n)) {
            self.fault(&format!("the list left {}", spans(&place)));
        }
    }

    /// Everything arrives and what failed is asked for again; then the rows
    /// are the server's, without a hole.
    fn quiet(&mut self) {
        self.note("quiet");
        for turn in 0.. {
            if turn > 400 {
                self.fault("it does not come to rest");
            }
            while self.deliver_event() {}
            self.settle();
            self.frame();
            self.check();
            let open = self.open.lock().len();
            if open > 0 {
                let at = self.random.below(open);
                self.answer(at, false);
                self.settle();
                continue;
            }
            if !self.server.events.is_empty() {
                continue;
            }
            if std::mem::take(&mut self.missed) {
                // The gateway's retry, should the last round have failed.
                self.client.schedule_recovery(false);
                self.settle();
                continue;
            }
            if !self.load_again() {
                break;
            }
        }
        self.check_settled();
    }

    fn check_settled(&self) {
        let room = self.room;
        self.client.with_state(|s| {
            let Some(h) = s.messages(ROOMS[room]).filter(|h| h.loaded) else {
                self.fault("not loaded");
            };
            let truth: Vec<&Written> = self
                .server
                .rows(room)
                .filter(|m| !self.withheld.contains(&m.n))
                .collect();
            let Some(first) = h.messages.first() else {
                if !truth.is_empty() {
                    self.fault("the list is empty");
                }
                return;
            };
            let from = truth.iter().position(|m| id(m.n) == first.id);
            let Some(from) = from else {
                self.fault(&format!("{} is gone on the server", first.content));
            };
            let shown = h.messages.iter().map(|m| m.content.clone());
            let there = truth[from..].iter().map(|m| m.content());
            for (i, (shown, there)) in shown.zip(there).enumerate() {
                if shown != there {
                    self.fault(&format!("row {i} is {shown}, there is {there}"));
                }
            }
            if from > 0 && !h.has_more {
                self.fault("older messages exist and nothing says so");
            }
            let rows = h.messages.len();
            if rows > truth.len() - from {
                self.fault("rows after the newest message");
            }
            if h.apart.is_none() && rows < truth.len() - from {
                self.fault("newer messages exist and nothing says so");
            }
            if let Some(apart) = &h.apart {
                let ahead = apart.ahead.iter().map(|m| number(m.id));
                let counted: HashSet<i64> = ahead.collect();
                let came = self.came[room].difference(&self.withheld);
                let mut came = came.filter(|n| **n > apart.newest);
                let row = |n: &i64| h.messages.iter().any(|m| m.id == id(*n));
                if let Some(n) = came.find(|n| !counted.contains(n) && !row(n)) {
                    self.fault(&format!("{n} came and is not counted"));
                }
                // One deleted unheard still counts until its page is here.
                let known = |n: &&i64| self.server.buried.contains(n);
                if let Some(n) = counted.iter().find(known) {
                    self.fault(&format!("{n} is counted and not there"));
                }
            }
            if let Some(p) = h.pending.iter().find(|p| p.status == SendStatus::Sending) {
                self.fault(&format!("{} is still on its way", p.content));
            }
        });
    }

    // ---------------------------------------------------------------- steps

    fn step(&mut self) {
        let open = self.open.lock().len();
        match self.random.below(30) {
            0 => {
                self.room = 1 - self.room;
                self.panes[self.room] = Pane::default();
                // After missed events it opens anew, where that may be.
                self.leaves[self.room] = true;
                self.note(format!("go to {}", self.room));
            }
            1 | 2 => {
                self.note("up");
                self.scroll_up();
            }
            3..=5 => {
                self.note("down");
                self.scroll_down();
            }
            6 => {
                self.note("to the newest");
                self.panes[self.room].to_latest = true;
            }
            7 => {
                let many = self.client.with_state(|s| s.many_unread(ROOMS[self.room]));
                if many {
                    self.note("to the first unread");
                    let pane = &mut self.panes[self.room];
                    pane.opened = false;
                    pane.place.clear();
                    pane.at_end = false;
                    pane.to_latest = false;
                    pane.asked_unread = false;
                    pane.sought = 0;
                }
            }
            8 => {
                self.load_again();
            }
            9 | 10 => {
                let room = self.random.below(2);
                for _ in 0..self.random.between(1, 4) {
                    let n = self.server.write(room, false, None);
                    self.note(format!("new {n} in {room}"));
                }
            }
            11 => {
                if let Some(n) = self.some_row() {
                    self.server.written[n as usize].revision += 1;
                    self.server.event(EventKind::E, n);
                    self.note(format!("edit {n}"));
                }
            }
            12 => {
                if let Some(n) = self.some_row() {
                    self.note(format!("delete {n}"));
                    self.delete_other(n);
                }
            }
            13 => self.delete_many(),
            14 => self.miss(),
            15 => {
                self.note("send");
                let room = ROOMS[self.room];
                self.client.send_message(room, "Hallo", None);
                self.panes[self.room].to_latest = true;
            }
            16 => self.send_again(),
            17 => self.delete_mine(),
            18 => {
                self.note("unread counts");
                self.client.refresh_unread();
            }
            19..=22 => {
                for _ in 0..self.random.between(1, 6) {
                    self.deliver_event();
                }
            }
            _ if open > 0 => {
                let at = self.random.below(open);
                let fails = self.random.one_in(10);
                self.answer(at, fails);
            }
            _ => {}
        }
        self.settle();
        self.frame();
        self.check();
        if self.random.one_in(25) {
            self.quiet();
        }
    }

    /// A message of the room that is open, mostly one the list holds.
    fn some_row(&mut self) -> Option<i64> {
        let held = self.held(self.room);
        let held: Vec<i64> = held
            .into_iter()
            .filter(|n| !self.server.written[*n as usize].gone)
            .collect();
        if !held.is_empty() && !self.random.one_in(4) {
            return Some(held[self.random.below(held.len())]);
        }
        let all = self.server.rows(self.room).map(|m| m.n);
        let all: Vec<i64> = all.filter(|n| !self.withheld.contains(n)).collect();
        (!all.is_empty()).then(|| all[self.random.below(all.len())])
    }

    /// All of somebody's messages, or a run of them up to all the list holds.
    fn delete_many(&mut self) {
        let held = self.held(self.room);
        if held.is_empty() {
            return;
        }
        let gone: Vec<i64> = match self.random.below(3) {
            0 => held,
            1 => {
                let at = self.random.below(held.len());
                held[at..].to_vec()
            }
            _ => {
                let keep = self.random.between(2, 4);
                held.into_iter().filter(|n| n % keep != 0).collect()
            }
        };
        self.note(format!("delete {}", spans(&gone)));
        for n in gone {
            self.delete_other(n);
        }
    }

    /// Nobody else deletes what I am deleting, or what I am still sending:
    /// with that event missed, the client would believe the older answer.
    fn delete_other(&mut self, n: i64) {
        let sent = &self.server.written[n as usize];
        let pending = |nonce: &String| {
            let here = |p: &crate::PendingMessage| p.nonce.to_string() == *nonce;
            let history = |h: &crate::ChannelMessages| h.pending.iter().any(here);
            self.client.with_state(|s| {
                s.messages(ROOMS[sent.room]).is_some_and(history)
                    || self.open.lock().iter().any(|r| r.method == "POST")
            })
        };
        let sending = sent.nonce.as_ref().is_some_and(pending);
        if !sending && !self.withheld.contains(&n) {
            self.server.delete(n);
        }
    }

    /// What is on its way is lost, and what comes before the client knows.
    fn miss(&mut self) {
        let only = (!self.random.one_in(3)).then_some(self.room);
        for _ in 0..self.random.below(3) {
            match self.random.below(3) {
                0 => {
                    let many = [3, 30, 70, 130][self.random.below(4)];
                    for _ in 0..self.random.between(1, many) {
                        self.server.write(self.room, false, None);
                    }
                }
                1 => self.delete_many(),
                _ => {
                    if let Some(n) = self.some_row() {
                        self.server.written[n as usize].revision += 1;
                        self.server.event(EventKind::E, n);
                    }
                }
            }
        }
        let hit = |sent: &Sent| match (sent, only) {
            (_, None) => true,
            (Sent::Event(event), Some(room)) => event.c == Some(ROOMS[room]),
            (Sent::Missed(at), only) => *at == only,
        };
        let before = self.server.events.len();
        self.server.events.retain(|sent| !hit(sent));
        let lost = before - self.server.events.len();
        self.server.events.push_back(Sent::Missed(only));
        let newest = self.server.written.len() - 1;
        self.note(format!("{lost} events lost of {only:?}, newest {newest}"));
    }

    fn send_again(&mut self) {
        let room = ROOMS[self.room];
        let failed: Vec<Uuid> = self.client.with_state(|s| {
            let pending = s.messages(room).map(|h| &h.pending);
            let pending = pending.into_iter().flatten();
            pending.filter(|p| p.stopped()).map(|p| p.nonce).collect()
        });
        for nonce in failed {
            self.note("send again");
            self.client.retry_send(room, nonce);
            self.settle();
        }
    }

    /// My messages go at once, or after the time in which I can take it back.
    fn delete_mine(&mut self) {
        let withheld: Vec<i64> = self.withheld.difference(&self.leaving).copied().collect();
        if let Some(n) = withheld.into_iter().min() {
            if self.random.one_in(2) {
                self.withheld.remove(&n);
                self.note(format!("take back the delete of {n}"));
                self.client.undo_delete(id(n));
            } else {
                self.note(format!("the delete of {n} leaves"));
                self.leaving.insert(n);
                let client = self.client.clone();
                self.client
                    .spawn(async move { client.send_deletes().await });
            }
            return;
        }
        let mine = |n: &i64| {
            let asked = format!("/messages/{}", id(*n));
            let m = &self.server.written[*n as usize];
            m.mine && !m.gone && !self.open.lock().iter().any(|r| r.path == asked)
        };
        let mine: Vec<i64> = self.held(self.room).into_iter().filter(mine).collect();
        if mine.is_empty() {
            return;
        }
        let n = mine[self.random.below(mine.len())];
        if self.random.one_in(2) {
            self.note(format!("delete my {n}"));
            self.client.delete_message(id(n));
        } else {
            self.note(format!("delete my {n}, can be taken back"));
            self.withheld.insert(n);
            self.client.delete_with_undo(id(n), String::new());
        }
    }

    fn run(mut self, steps: usize) {
        self.frame();
        for _ in 0..steps {
            self.step();
        }
        self.quiet();
        self.reach_the_ends();
    }

    /// The reader gets to the newest message and to the first one.
    fn reach_the_ends(&mut self) {
        let room = ROOMS[self.room];
        let apart = |walk: &Self| {
            let state = walk.client.state();
            state.messages(room).is_some_and(|h| h.apart.is_some())
        };
        if self.random.one_in(2) {
            self.note("to the newest");
            self.panes[self.room].to_latest = true;
            self.quiet();
        }
        while apart(self) {
            self.note("down");
            self.scroll_down();
            self.settle();
            self.quiet();
        }
        self.scroll_down();
        self.quiet();
        while self
            .client
            .with_state(|s| s.messages(room).is_some_and(|h| h.has_more))
        {
            self.note("up");
            self.scroll_up();
            self.settle();
            self.quiet();
        }
    }
}

/// `1..=3, 5` for 1, 2, 3, 5.
fn spans(rows: &[i64]) -> String {
    let mut out: Vec<(i64, i64)> = Vec::new();
    for n in rows {
        match out.last_mut() {
            Some((_, last)) if *last + 1 == *n => *last = *n,
            _ => out.push((*n, *n)),
        }
    }
    let span = |(a, b): &(i64, i64)| match a == b {
        true => a.to_string(),
        false => format!("{a}..={b}"),
    };
    out.iter().map(span).collect::<Vec<_>>().join(", ")
}

/// Walks that each found a fault the first 40 do not: a place that an answer
/// took away, live messages that were dropped, rows not read again.
const FOUND: [u64; 6] = [415, 450, 858, 1_929, 9_182, 203_027];

#[test]
fn random_walks_hold_what_the_server_has() {
    let seeds = std::env::var("GELABBER_WALKS").ok();
    let seeds = seeds.and_then(|s| {
        let (from, to) = s.split_once("..")?;
        Some((from.parse().ok()?..to.parse().ok()?).collect())
    });
    let seeds: Vec<u64> = seeds.unwrap_or_else(|| (0..40).chain(FOUND).collect());
    for seed in seeds {
        Walk::new(seed).run(120);
    }
}
