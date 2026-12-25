//! What the two servers do differently: how one signs in, writes, reads and hears.
//!
//! Blood: everything after signing in is a command on the one WebSocket. The server sends every event of every server of a person.
//! Rust: commands are HTTP requests, events come over `/ws` for the topics a client asks for. As the web client does, everybody asks for
//! all their servers and for the room that they have open; whoever has to read a room opens it first (`open_rooms`).
use crate::net::{Reader, Writer, now_ns, socket, unix_ms};
use crate::{World, text_of};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;
use tokio::sync::{Mutex, Notify, Semaphore, oneshot};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Blood, Rust }
pub struct Side { pub kind: Kind, state: String }
impl Side {
    pub fn new(name: &str, state: &str) -> Side { Side { kind: match name { "blood" => Kind::Blood, "rust" => Kind::Rust, _ => panic!("blood or rust, not {name}") }, state: state.to_owned() } }
}

/// A server with one room to write in. `at` is its place in the list; `members` are places in `World.people`.
pub struct Group { pub at: usize, pub readers: usize, pub members: Vec<usize>, server: String, room: String, code: String }

pub struct Person {
    n: usize,
    cookie: String,
    csrf: String,
    /// The groups this person is in.
    groups: Vec<usize>,
    /// Which of them is on the screen.
    open: AtomicUsize,
    writer: Mutex<Option<Writer>>,
    asked: std::sync::Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    ids: AtomicU64,
    live: Notify,
    /// 0: none, 1: is wanted, 2: stands.
    state: AtomicU64,
    pub back_ms: AtomicU64,
    pub loaded_ms: AtomicU64,
    pub tries: AtomicU64,
}

impl Person {
    fn new(n: usize, cookie: String, csrf: String, groups: Vec<usize>) -> Person {
        Person { n, cookie, csrf, open: AtomicUsize::new(groups.first().copied().unwrap_or(0)), groups, writer: Mutex::new(None), asked: Default::default(), ids: AtomicU64::new(1 << 40), live: Notify::new(), state: AtomicU64::new(0), back_ms: AtomicU64::new(0), loaded_ms: AtomicU64::new(0), tries: AtomicU64::new(0) }
    }
    fn headers(&self) -> String { if self.csrf.is_empty() { format!("Cookie: sid={}\r\n", self.cookie) } else { format!("Cookie: gelabber_session={}; gelabber_csrf={}\r\nX-CSRF-Token: {}\r\n", self.cookie, self.csrf, self.csrf) } }
    pub async fn wait_live(&self) { while self.state.load(Relaxed) != 2 { let _ = tokio::time::timeout(Duration::from_millis(50), self.live.notified()).await; } }
    pub fn is_away(&self) -> bool { self.state.load(Relaxed) == 0 }
    pub async fn leave(&self) { self.state.store(0, Relaxed); if let Some(w) = self.writer.lock().await.as_mut() { w.close().await } }
    async fn say(&self, text: &str) -> bool { match self.writer.lock().await.as_mut() { Some(w) => w.text(text).await.is_ok(), None => false } }
    /// Blood: a command and its answer.
    async fn ask(&self, command: Value) -> Value {
        let id = self.ids.fetch_add(1, Relaxed);
        let (tx, rx) = oneshot::channel();
        self.asked.lock().unwrap().insert(id, tx);
        if !self.say(&json!({"Ask": {"id": id, "command": command}}).to_string()).await { return Value::Null }
        tokio::time::timeout(Duration::from_secs(60), rx).await.ok().and_then(|r| r.ok()).unwrap_or(Value::Null)
    }
}

/// `one("Message", "Send", …)` is `Command.Message(.Send { … })` as Blood writes it.
fn one(subject: &str, what: &str, with: Value) -> Value { json!({subject: {"0": {what: with}}}) }

async fn api(w: &World, p: &Person, method: &str, path: &str, body: Option<Value>) -> Value {
    let text = body.map(|b| b.to_string());
    match w.http.ask(method, path, &p.headers(), text.as_deref()).await {
        Ok(a) if a.status < 300 => a.json(),
        Ok(a) => { w.refuse(&format!("{method} {path}: {} {}", a.status, String::from_utf8_lossy(&a.body))); Value::Null }
        Err(e) => { w.refuse(&format!("{method} {path}: {e}")); Value::Null }
    }
}

// ---- writing

fn send_text(p: &Person, g: &Group, n: usize) -> String {
    format!("{{\"Ask\":{{\"id\":{n},\"command\":{{\"Message\":{{\"0\":{{\"Send\":{{\"key\":\"k{n}-{}\",\"room\":{},\"text\":\"{}\"}}}}}}}}}}}}", p.n, g.room, text_of(n))
}
fn post_text(n: usize) -> String { format!("{{\"content\":\"{}\",\"attachment_ids\":[],\"nonce\":\"00000000-0000-4000-8000-{n:012}\"}}", text_of(n)) }

/// Writes message `n`. Its confirmation is noted where the connection is read (Blood) or here (Rust).
pub async fn send(w: &Arc<World>, p: &Person, group: usize, n: usize) {
    let g = &w.groups.get().unwrap()[group];
    if w.side.kind == Kind::Blood { p.say(&send_text(p, g, n)).await; return }
    match w.http.ask("POST", &format!("/api/channels/{}/messages", g.room), &p.headers(), Some(&post_text(n))).await {
        Ok(a) if a.status == 201 => w.acked(n),
        Ok(a) => w.refuse(&format!("{} {}", a.status, String::from_utf8_lossy(&a.body))),
        Err(e) => w.refuse(&e.to_string()),
    }
}

pub async fn send_and_wait(w: &Arc<World>, p: &Person, group: usize, n: usize) {
    if w.side.kind == Kind::Rust { return send(w, p, group, n).await }
    let (tx, rx) = oneshot::channel();
    p.asked.lock().unwrap().insert(n as u64, tx);
    send(w, p, group, n).await;
    let _ = tokio::time::timeout(Duration::from_secs(30), rx).await;
}

// ---- hearing

fn number_after(b: &[u8], start: &[u8]) -> Option<u64> {
    let d = b.strip_prefix(start)?;
    std::str::from_utf8(&d[..d.iter().position(|c| !c.is_ascii_digit())?]).ok()?.parse().ok()
}

/// Reads until the connection ends. `ready` hears once when everything this client asked for at the start is there.
async fn listen(w: &Arc<World>, p: &Arc<Person>, r: &mut Reader, topics: usize, mut ready: Option<oneshot::Sender<()>>) {
    let mut left = topics;
    loop {
        let Ok((kind, at)) = r.next().await else { return };
        w.frames.fetch_add(1, Relaxed);
        w.bytes.fetch_add(at.len() as u64, Relaxed);
        let (came, b) = (r.came, r.bytes(at));
        match kind { 9 => { if let Some(x) = p.writer.lock().await.as_mut() { let _ = x.frame(10, b).await; } continue } 8 => return, 1 => {} _ => continue }
        if w.side.kind == Kind::Blood {
            if b.starts_with(b"{\"Event\"") { w.heard(b, came) }
            else if let Some(id) = number_after(b, b"{\"Yes\":{\"id\":") {
                if id < 1 << 40 { w.acked(id as usize) }
                let tx = p.asked.lock().unwrap().remove(&id);
                if let Some(tx) = tx { let _ = tx.send(serde_json::from_slice::<Value>(b).unwrap()["Yes"]["reply"].take()); }
            } else if let Some(id) = number_after(b, b"{\"No\":{\"id\":") {
                w.refuse(&String::from_utf8_lossy(b));
                p.asked.lock().unwrap().remove(&id);
            } else if b.starts_with(b"{\"Welcome\"") || b.starts_with(b"{\"Back\"") { if let Some(t) = ready.take() { let _ = t.send(()); } }
        } else if b.starts_with(b"{\"op\":\"e\"") { w.heard(b, came) }
        else if b.starts_with(b"{\"op\":\"h\"") { p.say("{\"op\":\"h\"}").await; }
        else if b.starts_with(b"{\"op\":\"ok\"") {
            if left == 0 { w.opened.fetch_add(1, Relaxed); continue }
            left -= 1;
            if left == 0 && let Some(t) = ready.take() { let _ = t.send(()); }
        }
        else if b.starts_with(b"{\"op\":\"err\"") || b.starts_with(b"{\"op\":\"resync\"") { w.refuse(&String::from_utf8_lossy(b)) }
    }
}

/// Opens the live connection and says what this person's client says first.
async fn open(w: &Arc<World>, p: &Person) -> std::io::Result<(Reader, usize)> {
    if w.side.kind == Kind::Blood {
        let (mut x, r) = socket(w.http.port, "/api/socket", &p.headers()).await?;
        x.text("{\"Hello\":{\"version\":1,\"after\":null}}").await?;
        *p.writer.lock().await = Some(x);
        return Ok((r, 1));
    }
    let (mut x, r) = socket(w.http.port, "/ws", &p.headers()).await?;
    for g in p.groups.iter().map(|g| &w.groups.get().unwrap()[*g]) {
        let s = &g.server;
        x.text(&format!("{{\"op\":\"s\",\"s\":\"{s}\"}}")).await?;
    }
    x.text(&room_topic("s", &w.groups.get().unwrap()[p.open.load(Relaxed)])).await?;
    x.text("{\"op\":\"f\",\"on\":true}").await?;
    *p.writer.lock().await = Some(x);
    Ok((r, p.groups.len() + 1))
}

fn room_topic(op: &str, g: &Group) -> String { format!("{{\"op\":\"{op}\",\"s\":\"{}\",\"c\":\"{}\"}}", g.server, g.room) }

/// Everybody who is in a room with so many readers has it on the screen afterwards. Blood's server sends every room anyway.
pub async fn open_rooms(w: &Arc<World>, readers: usize) {
    if w.side.kind == Kind::Blood { return }
    let all = w.groups.get().unwrap();
    for p in w.people.get().unwrap() {
        let (old, Some(new)) = (p.open.load(Relaxed), p.groups.iter().copied().find(|g| all[*g].readers == readers)) else { continue };
        if old == new || p.is_away() { continue }
        p.open.store(new, Relaxed);
        w.asked.fetch_add(1, Relaxed);
        p.say(&room_topic("u", &all[old])).await;
        p.say(&room_topic("s", &all[new])).await;
    }
    let until = now_ns() + 60_000_000_000;
    while w.opened.load(Relaxed) < w.asked.load(Relaxed) && now_ns() < until { tokio::time::sleep(Duration::from_millis(20)).await }
}

/// What a client shows after it is connected: the newest page of the open room. Rust also asks for its lists, which Blood's first text has.
async fn first_page(w: &World, p: &Person, g: &Group) {
    if w.side.kind == Kind::Blood { page(w, p, g, None).await; return }
    let detail = format!("/api/servers/{}", g.server);
    let paths = ["/api/servers", "/api/dms", "/api/messages/unread", "/api/notification-settings", "/api/notification-privacy", "/api/me/themes/v2", &detail];
    let (a, b, c, d, e, f, h, _) = tokio::join!(api(w, p, "GET", paths[0], None), api(w, p, "GET", paths[1], None), api(w, p, "GET", paths[2], None), api(w, p, "GET", paths[3], None), api(w, p, "GET", paths[4], None), api(w, p, "GET", paths[5], None), api(w, p, "GET", paths[6], None), page(w, p, g, None));
    drop((a, b, c, d, e, f, h));
}

/// Keeps a person connected until `leave`. After a break the client waits as both real ones do: not at all, then 200 ms to 2 s with
/// a random part.
pub fn stay(w: Arc<World>, p: Arc<Person>) {
    p.state.store(1, Relaxed);
    tokio::spawn(async move {
        let mut tries = 0u32;
        while p.state.load(Relaxed) != 0 {
            if tries > 0 {
                let base = (200u64 << (tries - 1).min(4)).min(2000);
                let odd = (p.n as u64 * 7919 + tries as u64 * 104_729) % 1000;
                tokio::time::sleep(Duration::from_millis(base / 2 + base * odd / 2000)).await;
            }
            tries += 1;
            p.tries.fetch_add(1, Relaxed);
            let Ok((mut r, topics)) = open(&w, &p).await else { if !w.storm.load(Relaxed) { w.broken.fetch_add(1, Relaxed); } continue };
            let (tx, rx) = oneshot::channel();
            let (w2, p2) = (w.clone(), p.clone());
            let first = tokio::spawn(async move {
                if rx.await.is_err() { return }
                p2.back_ms.store(unix_ms(), Relaxed);
                p2.state.store(2, Relaxed);
                p2.live.notify_waiters();
                if w2.storm.load(Relaxed) {
                    // The Rust web client spreads its questions over a second.
                    if w2.side.kind == Kind::Rust { tokio::time::sleep(Duration::from_millis(p2.n as u64 * 7919 % 1000)).await }
                    first_page(&w2, &p2, &w2.groups.get().unwrap()[p2.open.load(Relaxed)]).await;
                }
                p2.loaded_ms.store(unix_ms(), Relaxed);
                tokio::time::sleep(Duration::from_secs(3)).await;
            });
            let (p3, beat) = (p.clone(), if w.side.kind == Kind::Blood { "\"Beat\"" } else { "{\"op\":\"h\"}" });
            let beats = tokio::spawn(async move { loop { tokio::time::sleep(Duration::from_secs(15)).await; if !p3.say(beat).await { return } } });
            listen(&w, &p, &mut r, topics, Some(tx)).await;
            beats.abort();
            first.abort();
            *p.writer.lock().await = None;
            p.asked.lock().unwrap().clear();
            if p.state.load(Relaxed) == 2 { p.state.store(1, Relaxed); tries = 0 }
            if p.state.load(Relaxed) != 0 && !w.storm.load(Relaxed) { w.broken.fetch_add(1, Relaxed); }
        }
    });
}

// ---- reading

/// A page of 50 before a message, or the newest one: the messages, oldest first.
async fn page(w: &World, p: &Person, g: &Group, before: Option<&str>) -> Vec<Value> {
    let got = if w.side.kind == Kind::Blood {
        let room: i64 = g.room.parse().unwrap();
        let part = before.map_or(json!("Newest"), |b| json!({"Before": {"0": b.parse::<i64>().unwrap()}}));
        p.ask(one("Message", "Read", json!({"room": room, "part": part}))).await["Message"]["0"]["Page"]["messages"].take()
    } else {
        let more = before.map_or(String::new(), |b| format!("&before={b}"));
        api(w, p, "GET", &format!("/api/channels/{}/messages?limit=50{more}", g.room), None).await["messages"].take()
    };
    match got { Value::Array(v) => v, _ => { w.refuse("no page"); vec![] } }
}
fn id_of(m: &Value) -> String { m["id"].as_str().map_or_else(|| m["id"].to_string(), str::to_owned) }

/// The person who reads, connected if they are not, and the room with `readers` readers that `fill` wrote to.
async fn reader<'a>(w: &'a Arc<World>, readers: usize, k: usize) -> (Arc<Person>, &'a Group) {
    let g = w.groups.get().unwrap().iter().find(|g| g.readers == readers).unwrap();
    let p = w.people.get().unwrap()[g.members[k % g.members.len()]].clone();
    if p.is_away() { stay(w.clone(), p.clone()) }
    p.wait_live().await;
    (p, g)
}

/// Scrolls back page after page, and then jumps to old places: how long each took, in ns.
pub async fn pages(w: &Arc<World>, readers: usize, count: usize) -> (Vec<u64>, Vec<u64>) {
    let (p, g) = reader(w, readers, 0).await;
    let (mut near, mut far, mut before, mut seen) = (vec![], vec![], None, vec![]);
    for _ in 0..count {
        let t = now_ns();
        let got = page(w, &p, g, before.as_deref()).await;
        near.push(now_ns() - t);
        if got.len() != 50 { w.refuse(&format!("a page of {}", got.len())); break }
        before = Some(id_of(&got[0]));
        seen.push(id_of(&got[25]));
    }
    // Deep places: messages that a search finds from the oldest on, spread over the whole room.
    for id in deep(w, &p, g).await { seen.push(id) }
    for k in 0..count {
        let id = &seen[seen.len() - 1 - k * 7 % seen.len()];
        let t = now_ns();
        if page(w, &p, g, Some(id)).await.is_empty() { continue }
        far.push(now_ns() - t);
    }
    (near, far)
}

async fn deep(w: &World, p: &Person, g: &Group) -> Vec<String> {
    let got = if w.side.kind == Kind::Blood {
        let room: i64 = g.room.parse().unwrap();
        p.ask(one("Search", "Find", json!({"0": {"place": {"Room": {"0": room}}, "text": "quittenmus"}}))).await["Search"]["0"]["Found"]["hits"].take()
    } else { api(w, p, "GET", &format!("/api/channels/{}/messages/search?q=quittenmus&limit=25", g.room), None).await["messages"].take() };
    got.as_array().map_or(vec![], |v| v.iter().map(id_of).collect())
}

/// Searches `count` times, each by another person because Blood allows one person 60 a minute. Returns the times and the hits it counted.
pub async fn search(w: &Arc<World>, readers: usize, count: usize, words: &str) -> (Vec<u64>, Value) {
    let (mut took, mut hits, words) = (vec![], Value::Null, words.replace('+', " "));
    for k in 0..count {
        let (p, g) = reader(w, readers, k % 20).await;
        let t = now_ns();
        hits = if w.side.kind == Kind::Blood {
            let room: i64 = g.room.parse().unwrap();
            p.ask(one("Search", "Find", json!({"0": {"place": {"Room": {"0": room}}, "text": words}}))).await["Search"]["0"]["Found"]["count"].take()
        } else { api(w, &p, "GET", &format!("/api/channels/{}/messages/search?limit=25&q={}", g.room, words.replace(' ', "%20")), None).await["total"].take() };
        took.push(now_ns() - t);
        if hits.is_null() { w.refuse("a search without an answer") }
    }
    (took, hits)
}

// ---- signing in

async fn enter(w: &World, path: &str, body: Value, what: &str) -> (String, String) {
    if w.side.kind == Kind::Blood { let a = w.http.ask("POST", path, "", Some(&body.to_string())).await.unwrap().ok(what); return (a.cookie("sid").expect("a cookie"), String::new()) }
    let a = w.http.ask("GET", "/api/auth/session", "", None).await.unwrap().ok("session");
    let c = a.cookie("gelabber_csrf").unwrap();
    let a = w.http.ask("POST", path, &format!("Cookie: gelabber_csrf={c}\r\nX-CSRF-Token: {c}\r\n"), Some(&body.to_string())).await.unwrap().ok(what);
    (a.cookie("gelabber_session").unwrap(), a.cookie("gelabber_csrf").unwrap_or(c))
}

const MANY: usize = 900_000;

/// Signs the person with many servers in `count` times and loads what the app shows first.
pub async fn sign_in(w: &Arc<World>, count: usize) -> (Vec<u64>, Vec<u64>, u64) {
    let (mut door, mut first, mut size) = (vec![], vec![], 0);
    let groups: Vec<usize> = w.groups.get().unwrap().iter().filter(|g| g.readers == 5).take(40).map(|g| g.at).collect();
    for _ in 0..count {
        let t = now_ns();
        let path = if w.side.kind == Kind::Blood { "/api/sign-in" } else { "/api/auth/login" };
        let (cookie, csrf) = enter(w, path, json!({"email": format!("p{MANY}@example.org"), "password": "right horse"}), "sign in").await;
        door.push(now_ns() - t);
        let p = Arc::new(Person::new(MANY, cookie, csrf, groups.clone()));
        let t = now_ns();
        let bytes = w.bytes.load(Relaxed);
        let (mut r, topics) = open(w, &p).await.unwrap();
        let (tx, rx) = oneshot::channel();
        let (w2, p2) = (w.clone(), p.clone());
        let ears = tokio::spawn(async move { listen(&w2, &p2, &mut r, topics, Some(tx)).await });
        let g = &w.groups.get().unwrap()[groups[0]];
        if w.side.kind == Kind::Blood { rx.await.unwrap(); first_page(w, &p, g).await } else { let (a, _) = tokio::join!(rx, first_page(w, &p, g)); a.unwrap() }
        first.push(now_ns() - t);
        size = w.bytes.load(Relaxed) - bytes;
        p.leave().await;
        let _ = tokio::time::timeout(Duration::from_secs(1), ears).await;
    }
    (door, first, size)
}

// ---- making everything

async fn register(w: &World, n: usize) -> (String, String) {
    let path = if w.side.kind == Kind::Blood { "/api/register" } else { "/api/auth/register" };
    enter(w, path, json!({"email": format!("p{n}@example.org"), "password": "right horse", "name": format!("Person {n}"), "username": format!("person{n}")}), "register").await
}

/// A live connection for commands while everything is made.
async fn hand(w: &Arc<World>, p: &Arc<Person>) {
    if w.side.kind == Kind::Rust { return }
    let (mut r, _) = open(w, p).await.unwrap();
    let (tx, rx) = oneshot::channel();
    let (w, p) = (w.clone(), p.clone());
    tokio::spawn(async move { listen(&w, &p, &mut r, 1, Some(tx)).await });
    rx.await.unwrap();
}

async fn make(w: &Arc<World>, p: &Arc<Person>, at: usize, readers: usize, members: Vec<usize>) -> Group {
    let name = format!("Server {at}");
    if w.side.kind == Kind::Blood {
        let server = p.ask(one("Server", "Create", json!({"key": format!("s{at}"), "name": name}))).await["Server"]["0"]["Created"]["0"].clone();
        let made = p.ask(one("Invite", "Make", json!({"key": format!("i{at}"), "server": server, "terms": {"hours": null, "uses": null}}))).await;
        // Its rooms are in the first text of the next connection. Reading them from there is what the client does too.
        let (mut x, mut r) = socket(w.http.port, "/api/socket", &p.headers()).await.unwrap();
        x.text("{\"Hello\":{\"version\":1,\"after\":null}}").await.unwrap();
        let first: Value = loop { let (k, b) = r.next().await.unwrap(); if k == 1 { let v: Value = serde_json::from_slice(r.bytes(b)).unwrap(); if !v["Welcome"].is_null() { break v } } };
        x.close().await;
        let room = |kind: &str| first["Welcome"]["start"]["servers"]["rooms"].as_array().unwrap().iter().find(|x| x["kind"] == kind && (x["server"] == server || x["server"]["0"] == server)).unwrap_or_else(|| panic!("no {kind} room: {}", first["Welcome"]["start"]["servers"]["rooms"])) ["id"].to_string();
        return Group { at, readers, members, server: server.to_string(), room: room("Text"), code: made["Invite"]["0"]["Made"]["invite"]["code"].as_str().unwrap().to_owned() };
    }
    let s = api(w, p, "POST", "/api/servers", Some(json!({"name": name}))).await;
    let server = s["id"].as_str().unwrap().to_owned();
    let i = api(w, p, "POST", &format!("/api/servers/{server}/invites"), Some(json!({}))).await;
    let room = |kind: &str| s["channels"].as_array().unwrap().iter().find(|c| c["kind"] == kind).unwrap()["id"].as_str().unwrap().to_owned();
    Group { at, readers, members, room: room("text"), server, code: i["code"].as_str().unwrap().to_owned() }
}

async fn join(w: &World, p: &Person, code: &str) {
    if w.side.kind == Kind::Blood { p.ask(one("Invite", "Take", json!({"code": code}))).await; } else { api(w, p, "POST", &format!("/api/invites/{code}/join"), None).await; }
}

/// N people. Everybody is in one server with 5 (or all, when there are fewer), one with 50 and one with 500 people, as far as there are so many.
pub async fn seed(w: &Arc<World>, n: usize) -> Value {
    let t = now_ns();
    if w.side.kind == Kind::Blood {
        // The first person is the operator, who sets the limits as high as they go.
        let (cookie, csrf) = enter(w, "/api/register", json!({"email": "op@example.org", "password": "right horse", "name": "Op", "username": "operator1"}), "operator").await;
        let op = Arc::new(Person::new(0, cookie, csrf, vec![]));
        hand(w, &op).await;
        let values: Vec<Value> = [("MessagesPerMinute", 6000), ("ChangesPerMinute", 100_000), ("FramesPerMinute", 100_000), ("FramesBurst", 10_000), ("SignInsPerMinute", 100_000)].iter().map(|(k, v)| json!({"of": k, "value": v.to_string()})).collect();
        if op.ask(one("Operator", "Set", json!({"values": values}))).await.is_null() { panic!("the limits were not set") }
        op.leave().await;
    }
    let gate = Arc::new(Semaphore::new(6));
    let tasks: Vec<_> = (0..n).map(|k| { let (w, gate) = (w.clone(), gate.clone()); tokio::spawn(async move { let _one = gate.acquire().await; register(&w, k).await }) }).collect();
    let mut people = vec![];
    for (k, t) in tasks.into_iter().enumerate() { let (c, x) = t.await.unwrap(); people.push(Arc::new(Person::new(k, c, x, vec![]))) }
    let (registered, t2) = (now_ns() - t, now_ns());
    let mut groups = vec![];
    for readers in [500, 50, 5] {
        for first in (0..n / readers).map(|k| k * readers) { groups.push((readers, (first..first + readers).collect::<Vec<_>>())) }
    }
    if n < 50 { groups = vec![(n, (0..n).collect())] }
    let mut made = vec![];
    for (at, (readers, members)) in groups.into_iter().enumerate() {
        let owner = &people[members[0]];
        if owner.writer.lock().await.is_none() { hand(w, owner).await }
        made.push(make(w, owner, at, readers, members).await);
    }
    // Nobody but the one who joins is connected, so joining costs no events.
    for p in &people { p.leave().await; *p.writer.lock().await = None }
    let made = Arc::new(made);
    let tasks: Vec<_> = people.iter().map(|p| { let (w, gate, p, made) = (w.clone(), gate.clone(), p.clone(), made.clone()); tokio::spawn(async move {
        let _one = gate.acquire().await;
        hand(&w, &p).await;
        for g in made.iter() { if g.members.contains(&p.n) && g.members[0] != p.n { join(&w, &p, &g.code).await } }
        p.leave().await;
        *p.writer.lock().await = None;
    }) }).collect();
    for t in tasks { t.await.unwrap() }
    let out = json!({
        "people": people.iter().map(|p| json!([p.cookie, p.csrf])).collect::<Vec<_>>(),
        "groups": made.iter().map(|g| json!([g.readers, g.members[0], g.server, g.room, g.code])).collect::<Vec<_>>(),
    });
    std::fs::write(&w.side.state, out.to_string()).unwrap();
    load(w).await;
    json!({"people": n, "servers": w.groups.get().unwrap().len(), "register_s": registered as f64 / 1e9, "join_s": (now_ns() - t2) as f64 / 1e9, "refused": w.refused.load(Relaxed)})
}

/// Takes over what `seed` made.
pub async fn load(w: &Arc<World>) -> Value {
    let s: Value = serde_json::from_str(&std::fs::read_to_string(&w.side.state).unwrap()).unwrap();
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    let groups: Vec<Group> = s["groups"].as_array().unwrap().iter().enumerate().map(|(at, g)| {
        let (readers, first) = (g[0].as_u64().unwrap() as usize, g[1].as_u64().unwrap() as usize);
        Group { at, readers, members: (first..first + readers).collect(), server: text(&g[2]), room: text(&g[3]), code: text(&g[4]) }
    }).collect();
    let people: Vec<_> = s["people"].as_array().unwrap().iter().enumerate().map(|(n, p)| Arc::new(Person::new(n, text(&p[0]), text(&p[1]), groups.iter().filter(|g| g.members.contains(&n)).map(|g| g.at).collect()))).collect();
    let n = people.len();
    let _ = w.people.set(people);
    let _ = w.groups.set(groups);
    json!({"people": n})
}

/// One more person, who joins `count` of the servers with 5 people.
pub async fn join_many(w: &Arc<World>, count: usize) -> Value {
    let (cookie, csrf) = register(w, MANY).await;
    let p = Arc::new(Person::new(MANY, cookie, csrf, vec![]));
    hand(w, &p).await;
    for g in w.groups.get().unwrap().iter().filter(|g| g.readers == 5).take(count) { join(w, &p, &g.code).await }
    p.leave().await;
    json!({"joined": count})
}
