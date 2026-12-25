//! People at a running server, today's Rust one or the Blood one: `load blood|rust PORT STATE`.
//! `run.py` starts the servers and writes one command per line; each is answered with one line of JSON.
//! Everything but `side.rs` is the same for both servers.
mod net;
mod side;

use net::{Http, now_ns};
use serde_json::{Value, json};
use side::{Group, Person, Side};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};

/// One message on its way: when it left, when its author had the answer, how many readers have it and when the last one got it.
#[derive(Default)]
pub struct Slot { sent: AtomicU64, acked: AtomicU64, got: AtomicU32, last: AtomicU64 }

pub struct World {
    pub side: Side,
    pub http: Http,
    pub slots: Vec<Slot>,
    pub used: AtomicU64,
    pub people: OnceLock<Vec<Arc<Person>>>,
    pub groups: OnceLock<Vec<Group>>,
    /// Connections that broke while nobody restarted the server.
    pub broken: AtomicU64,
    pub refused: AtomicU64,
    pub frames: AtomicU64,
    pub bytes: AtomicU64,
    pub storm: AtomicBool,
    /// Rooms that people opened later, and those of them that the Rust server confirmed.
    pub asked: AtomicU64,
    pub opened: AtomicU64,
}

impl World {
    /// A frame came in. Finds the number of our message in it without reading the JSON, so that a reader costs little.
    pub fn heard(&self, frame: &[u8], at: u64) {
        let Some(i) = memchr::memmem::find(frame, b"zq") else { return };
        let Some(n) = frame.get(i + 2..i + 10).and_then(|d| std::str::from_utf8(d).ok()).and_then(|d| d.parse::<usize>().ok()) else { return };
        let s = &self.slots[n];
        s.last.fetch_max(at, Relaxed);
        s.got.fetch_add(1, Relaxed);
    }
    pub fn acked(&self, n: usize) { self.slots[n].acked.store(now_ns(), Relaxed) }
    pub fn refuse(&self, why: &str) {
        if self.refused.fetch_add(1, Relaxed) < 5 { eprintln!("refused: {}", &why[..why.floor_char_boundary(300)]) }
    }
    fn people(&self) -> &[Arc<Person>] { self.people.get().map_or(&[], |p| p) }
    fn of(&self, readers: usize) -> Vec<&Group> { self.groups.get().unwrap().iter().filter(|g| g.readers == readers).collect() }
}

const WORDS: [&str; 40] = ["heute", "Abend", "spielen", "wir", "noch", "eine", "Runde", "und", "danach", "schauen", "ob", "der", "Server", "wieder", "läuft", "weil", "gestern", "das", "Treffen", "ausfiel", "ich", "bringe", "Kuchen", "mit", "wer", "hat", "Zeit", "am", "Wochenende", "für", "den", "Umzug", "nach", "Köln", "bitte", "melden", "danke", "euch", "allen", "schon"];

/// The same text for the same number on both servers: 5 to 24 words, about 90 letters. Every tenth has the word `laterne`, every
/// ten thousandth `quittenmus`.
pub fn text_of(n: usize) -> String {
    let mut x = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; x };
    let mut s = format!("zq{n:08}");
    for _ in 0..5 + next() % 20 { s.push(' '); s.push_str(WORDS[(next() % 40) as usize]) }
    if n % 10 == 3 { s.push_str(" laterne") }
    if n % 10_000 == 77 { s.push_str(" quittenmus") }
    s
}

fn spread(mut ns: Vec<u64>) -> Value {
    if ns.is_empty() { return Value::Null }
    ns.sort_unstable();
    let at = |q: f64| (ns[((ns.len() as f64 * q).ceil() as usize).clamp(1, ns.len()) - 1] as f64 / 1e4).round() / 100.0;
    json!({"n": ns.len(), "p50": at(0.5), "p95": at(0.95), "p99": at(0.99), "max": at(1.0)})
}

fn cpu_s() -> f64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    let s = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    s(u.ru_utime) + s(u.ru_stime)
}

/// Everybody opens a room with so many readers, and what the last measurement left unfinished ends.
async fn open(w: &Arc<World>, readers: usize) -> Value {
    side::open_rooms(w, readers).await;
    let begin = now_ns();
    loop {
        let seen = w.frames.load(Relaxed);
        tokio::time::sleep(Duration::from_millis(500)).await;
        if w.frames.load(Relaxed) - seen < 100 || now_ns() - begin > 60_000_000_000 { break }
    }
    json!({"waited_s": (now_ns() - begin) as f64 / 1e9})
}

/// `rate` messages a second for `secs` seconds into the rooms with `readers` readers, sent whether or not the earlier ones arrived.
async fn steady(w: &Arc<World>, readers: usize, rate: f64, secs: f64) -> Value {
    let groups: Vec<(usize, Vec<usize>)> = w.of(readers).iter().map(|g| (g.at, g.members.clone())).collect();
    if groups.is_empty() { return json!({"error": "no such rooms"}) }
    let count = (rate * secs) as usize;
    let first = w.used.fetch_add(count as u64, Relaxed) as usize;
    if first + count > w.slots.len() { return json!({"error": "no numbers left"}) }
    let (cpu, begin, refused) = (cpu_s(), now_ns(), w.refused.load(Relaxed));
    let mut lag = 0;
    for i in 0..count {
        let due = begin + (i as f64 / rate * 1e9) as u64;
        while now_ns() < due { tokio::time::sleep(Duration::from_nanos(due - now_ns().min(due))).await }
        let (g, members) = &groups[i % groups.len()];
        let who = w.people()[members[(i / groups.len()) % members.len()]].clone();
        let at = now_ns();
        lag = lag.max(at - due);
        w.slots[first + i].sent.store(at, Relaxed);
        let (w, g) = (w.clone(), *g);
        tokio::spawn(async move { side::send(&w, &who, g, first + i).await });
    }
    let sent_all = now_ns();
    // What has not arrived 10 s after the last one was sent is lost, or the server is far behind.
    let mine = &w.slots[first..first + count];
    let left = || mine.iter().filter(|s| s.acked.load(Relaxed) == 0 || (s.got.load(Relaxed) as usize) < readers).count();
    while left() > 0 && now_ns() - sent_all < 10_000_000_000 { tokio::time::sleep(Duration::from_millis(5)).await }
    let end = mine.iter().map(|s| s.last.load(Relaxed)).max().unwrap_or(begin).max(begin + 1);
    let took = |f: fn(&Slot) -> &AtomicU64| mine.iter().filter(|s| f(s).load(Relaxed) > 0).map(|s| f(s).load(Relaxed) - s.sent.load(Relaxed)).collect::<Vec<_>>();
    let quarter = count / 4;
    let median = |part: &[Slot]| { let mut v: Vec<u64> = part.iter().map(|s| s.last.load(Relaxed).saturating_sub(s.sent.load(Relaxed))).collect(); v.sort_unstable(); v.get(v.len() / 2).map_or(0.0, |x| *x as f64 / 1e6) };
    json!({
        "readers": readers, "rate": rate, "sent": count, "confirmed": took(|s| &s.acked).len(),
        "delivered": mine.iter().map(|s| s.got.load(Relaxed) as u64).sum::<u64>(), "expected": count * readers, "unfinished": left(),
        "refused": w.refused.load(Relaxed) - refused, "ack_ms": spread(took(|s| &s.acked)), "last_ms": spread(took(|s| &s.last)),
        "first_quarter_ms": median(&mine[..quarter.max(1)]), "last_quarter_ms": median(&mine[count - quarter.max(1)..]),
        "done_per_s": (count as f64 / ((end - begin) as f64 / 1e9) * 10.0).round() / 10.0,
        "own_lag_ms": lag as f64 / 1e6, "own_cpu_s": cpu_s() - cpu,
    })
}

/// `writers` people write `count` messages into the first room with `readers` readers, each the next one after its answer.
async fn fill(w: &Arc<World>, readers: usize, count: usize, writers: usize) -> Value {
    let Some((g, members)) = w.of(readers).first().map(|g| (g.at, g.members.clone())) else { return json!({"error": "no such rooms"}) };
    let first = w.used.fetch_add(count as u64, Relaxed) as usize;
    if first + count > w.slots.len() { return json!({"error": "no numbers left"}) }
    // On both servers the writers are connected and hear what is written.
    for m in &members[..writers.min(members.len())] { let p = &w.people()[*m]; if p.is_away() { side::stay(w.clone(), p.clone()) } p.wait_live().await }
    let (next, begin) = (Arc::new(AtomicU64::new(0)), now_ns());
    let tasks: Vec<_> = (0..writers).map(|k| {
        let (w, next, who) = (w.clone(), next.clone(), w.people()[members[k % members.len()]].clone());
        tokio::spawn(async move {
            loop {
                let i = next.fetch_add(1, Relaxed) as usize;
                if i >= count { return }
                w.slots[first + i].sent.store(now_ns(), Relaxed);
                side::send_and_wait(&w, &who, g, first + i).await;
            }
        })
    }).collect();
    for t in tasks { t.await.unwrap() }
    let s = (now_ns() - begin) as f64 / 1e9;
    let mine = &w.slots[first..first + count];
    let confirmed = mine.iter().filter(|s| s.acked.load(Relaxed) > 0).count();
    json!({"confirmed": confirmed, "seconds": s, "per_s": confirmed as f64 / s, "ack_ms": spread(mine.iter().filter(|s| s.acked.load(Relaxed) > 0).map(|s| s.acked.load(Relaxed) - s.sent.load(Relaxed)).collect())})
}

async fn connect(w: &Arc<World>, n: usize) -> Value {
    let begin = now_ns();
    let gate = Arc::new(tokio::sync::Semaphore::new(16));
    let mut tasks = vec![];
    for p in w.people().iter().take(n).cloned() {
        let (w, gate) = (w.clone(), gate.clone());
        tasks.push(tokio::spawn(async move { let _one = gate.acquire().await; side::stay(w, p.clone()); p.wait_live().await }));
    }
    let mut live = 0;
    for t in tasks { if tokio::time::timeout(Duration::from_secs(60), t).await.is_ok_and(|x| x.is_ok()) { live += 1 } }
    json!({"connected": live, "ms": (now_ns() - begin) / 1_000_000})
}

/// After `storm` every connection that breaks comes back by itself. Answers when all are back, in milliseconds since 1970.
async fn wait_back(w: &Arc<World>, n: usize) -> Value {
    let begin = now_ns();
    let back = |f: fn(&Person) -> &AtomicU64| w.people().iter().take(n).map(|p| f(p).load(Relaxed)).filter(|x| *x > 0).collect::<Vec<u64>>();
    while back(|p| &p.loaded_ms).len() < n && now_ns() - begin < 120_000_000_000 { tokio::time::sleep(Duration::from_millis(5)).await }
    w.storm.store(false, Relaxed);
    let (mut live, mut loaded) = (back(|p| &p.back_ms), back(|p| &p.loaded_ms));
    live.sort_unstable(); loaded.sort_unstable();
    let tries: u64 = w.people().iter().take(n).map(|p| p.tries.load(Relaxed)).sum();
    json!({"back": live.len(), "loaded": loaded.len(), "first_back": live.first(), "half_back": live.get(live.len() / 2), "last_back": live.last(), "last_loaded": loaded.last(), "attempts": tries})
}

async fn run(w: &Arc<World>, line: &str) -> Value {
    let a: Vec<&str> = line.split_whitespace().collect();
    let n = |i: usize| a.get(i).and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
    let f = |i: usize| a.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
    let (broken, frames, bytes) = (w.broken.load(Relaxed), w.frames.load(Relaxed), w.bytes.load(Relaxed));
    let mut got = match a[0] {
        "seed" => side::seed(w, n(1)).await,
        "load" => side::load(w).await,
        "connect" => connect(w, n(1)).await,
        "leave" => { for p in w.people() { p.leave().await } tokio::time::sleep(Duration::from_millis(500)).await; json!({}) }
        "idle" => { let cpu = cpu_s(); tokio::time::sleep(Duration::from_secs_f64(f(1))).await; json!({"own_cpu_s": cpu_s() - cpu}) }
        "open" => open(w, n(1)).await,
        "steady" => steady(w, n(1), f(2), f(3)).await,
        "fill" => fill(w, n(1), n(2), n(3)).await,
        "pages" => { let (near, far) = side::pages(w, n(1), n(2)).await; json!({"next_page_ms": spread(near), "jump_ms": spread(far)}) }
        "search" => { let mut m = BTreeMap::new(); for word in &a[3..] { let (t, hits) = side::search(w, n(1), n(2), word).await; m.insert(word.to_string(), json!({"ms": spread(t), "hits": hits})); } json!(m) }
        "many" => side::join_many(w, n(1)).await,
        "signin" => { let (door, page, size) = side::sign_in(w, n(1)).await; json!({"sign_in_ms": spread(door), "first_page_ms": spread(page), "bytes": size}) }
        "storm" => { for p in w.people() { p.back_ms.store(0, Relaxed); p.loaded_ms.store(0, Relaxed); p.tries.store(0, Relaxed) } w.storm.store(true, Relaxed); json!({}) }
        "back" => wait_back(w, n(1)).await,
        _ => json!({"error": "unknown command"}),
    };
    got["broken"] = json!(w.broken.load(Relaxed) - broken);
    got["frames"] = json!(w.frames.load(Relaxed) - frames);
    got["frame_bytes"] = json!(w.bytes.load(Relaxed) - bytes);
    got
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let [_, side, port, state] = &a[..] else { panic!("usage: load blood|rust PORT STATE") };
    let threads = std::env::var("LOAD_THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(8);
    tokio::runtime::Builder::new_multi_thread().worker_threads(threads).enable_all().build().unwrap().block_on(async {
        let port: u16 = port.parse().unwrap();
        let w = Arc::new(World {
            side: Side::new(side, state), http: Http::new(port), slots: (0..2_000_000).map(|_| Slot::default()).collect(), used: AtomicU64::new(0),
            people: OnceLock::new(), groups: OnceLock::new(), broken: AtomicU64::new(0), refused: AtomicU64::new(0), frames: AtomicU64::new(0), bytes: AtomicU64::new(0), storm: AtomicBool::new(false), asked: AtomicU64::new(0), opened: AtomicU64::new(0),
        });
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.trim().is_empty() { continue }
            println!("{}", run(&w, &line).await);
        }
    });
}
