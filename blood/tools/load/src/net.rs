//! As little HTTP and WebSocket as the two servers need, so that the load costs little. Everything goes to 127.0.0.1, or to the container that LOAD_HOST names.
use serde_json::Value;
use std::io::{Error, Result};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

pub fn now_ns() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64 + 1
}
pub fn unix_ms() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 }

/// Where the server is, asked for once.
pub fn server(port: u16) -> std::net::SocketAddr {
    static AT: OnceLock<std::net::IpAddr> = OnceLock::new();
    let ip = AT.get_or_init(|| { let h = std::env::var("LOAD_HOST").unwrap_or("127.0.0.1".into()); std::net::ToSocketAddrs::to_socket_addrs(&(h.as_str(), port)).unwrap().find(|a| a.is_ipv4()).unwrap().ip() });
    (*ip, port).into()
}

pub struct Answer { pub status: u16, pub head: String, pub body: Vec<u8> }
impl Answer {
    pub fn json(&self) -> Value { serde_json::from_slice(&self.body).unwrap_or(Value::Null) }
    pub fn ok(self, what: &str) -> Answer {
        if self.status >= 300 { panic!("{what}: {} {}", self.status, String::from_utf8_lossy(&self.body[..self.body.len().min(500)])) }
        self
    }
    pub fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().filter_map(|l| l.split_once(": ")).filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
            .find_map(|(_, v)| v.split(';').next()?.strip_prefix(name)?.strip_prefix('=').map(str::to_owned)).filter(|v| !v.is_empty())
    }
}

/// Connections that stay open and are used again, as a proxy in front of a server does it.
pub struct Http { pub port: u16, idle: Mutex<Vec<TcpStream>> }

impl Http {
    pub fn new(port: u16) -> Http { Http { port, idle: Mutex::new(vec![]) } }

    pub async fn ask(&self, method: &str, path: &str, headers: &str, body: Option<&str>) -> Result<Answer> {
        let kept = self.idle.lock().unwrap().pop();
        let old = kept.is_some();
        let s = match kept { Some(s) => s, None => self.open().await? };
        let head = format!("{method} {path} HTTP/1.1\r\nHost: localhost:{}\r\n{headers}", self.port);
        let text = match body { Some(b) => format!("{head}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{b}", b.len()), None if method == "GET" => format!("{head}\r\n"), None => format!("{head}Content-Length: 0\r\n\r\n") };
        match self.talk(s, &text).await {
            // The server may have closed a kept connection a moment ago. Nothing of an answer came, so it did nothing.
            Err(e) if old && e.kind() == std::io::ErrorKind::UnexpectedEof => { let s = self.open().await?; self.talk(s, &text).await }
            r => r,
        }
    }
    pub fn forget(&self) { self.idle.lock().unwrap().clear() }

    async fn open(&self) -> Result<TcpStream> { let s = TcpStream::connect(server(self.port)).await?; s.set_nodelay(true)?; Ok(s) }

    async fn talk(&self, mut s: TcpStream, text: &str) -> Result<Answer> {
        let eof = || Error::from(std::io::ErrorKind::UnexpectedEof);
        s.write_all(text.as_bytes()).await.map_err(|_| eof())?;
        let mut b = Vec::with_capacity(4096);
        let end = loop {
            if let Some(i) = memchr::memmem::find(&b, b"\r\n\r\n") { break i + 4 }
            if s.read_buf(&mut b).await.map_err(|_| eof())? == 0 { return Err(eof()) }
        };
        let head = String::from_utf8_lossy(&b[..end]).into_owned();
        let status = head.get(9..12).and_then(|x| x.parse().ok()).unwrap_or(0);
        let field = |n: &str| head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.trim().to_owned());
        b.drain(..end);
        let body = if let Some(n) = field("content-length").and_then(|x| x.parse::<usize>().ok()) {
            while b.len() < n { if s.read_buf(&mut b).await? == 0 { return Err(Error::other("cut off")) } }
            b
        } else if field("transfer-encoding").is_some() {
            let (mut out, mut at) = (vec![], 0);
            loop {
                let nl = loop { if let Some(i) = memchr::memmem::find(&b[at..], b"\r\n") { break at + i } if s.read_buf(&mut b).await? == 0 { return Err(Error::other("cut off")) } };
                let n = usize::from_str_radix(std::str::from_utf8(&b[at..nl]).unwrap_or("").trim(), 16).map_err(Error::other)?;
                while b.len() < nl + 2 + n + 2 { if s.read_buf(&mut b).await? == 0 { return Err(Error::other("cut off")) } }
                out.extend_from_slice(&b[nl + 2..nl + 2 + n]);
                at = nl + 4 + n;
                if n == 0 { break out }
            }
        } else { b };
        if !field("connection").is_some_and(|c| c.eq_ignore_ascii_case("close")) { self.idle.lock().unwrap().push(s) }
        Ok(Answer { status, head, body })
    }
}

pub struct Writer(OwnedWriteHalf);
pub struct Reader { s: OwnedReadHalf, b: Vec<u8>, at: usize, pub came: u64 }

pub async fn socket(port: u16, path: &str, headers: &str) -> Result<(Writer, Reader)> {
    let mut s = TcpStream::connect(server(port)).await?;
    s.set_nodelay(true)?;
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{headers}\r\n").as_bytes()).await?;
    let mut b = Vec::with_capacity(16384);
    let end = loop {
        if let Some(i) = memchr::memmem::find(&b, b"\r\n\r\n") { break i + 4 }
        if s.read_buf(&mut b).await? == 0 { return Err(Error::other("closed before an answer")) }
    };
    if !b.starts_with(b"HTTP/1.1 101") { return Err(Error::other(String::from_utf8_lossy(&b[..b.len().min(200)]).into_owned())) }
    let (r, w) = s.into_split();
    Ok((Writer(w), Reader { s: r, b, at: end, came: now_ns() }))
}

impl Writer {
    pub async fn frame(&mut self, kind: u8, body: &[u8]) -> Result<()> {
        let mut f = Vec::with_capacity(body.len() + 14);
        f.push(0x80 | kind);
        match body.len() { n if n < 126 => f.push(0x80 | n as u8), n if n < 65536 => { f.push(0x80 | 126); f.extend((n as u16).to_be_bytes()) } n => { f.push(0x80 | 127); f.extend((n as u64).to_be_bytes()) } }
        // A mask of zeros is allowed and leaves the text as it is. Both servers still have to undo it.
        f.extend([0; 4]);
        f.extend_from_slice(body);
        self.0.write_all(&f).await
    }
    pub async fn text(&mut self, t: &str) -> Result<()> { self.frame(1, t.as_bytes()).await }
    pub async fn close(&mut self) { let _ = self.frame(8, &[3, 232]).await; let _ = self.0.shutdown().await; }
}

impl Reader {
    /// The next frame: its kind and where it stands in `bytes`. `came` is when its last byte was read.
    pub async fn next(&mut self) -> Result<(u8, std::ops::Range<usize>)> {
        loop {
            let b = &self.b[self.at..];
            if b.len() >= 2 {
                let (skip, n) = match b[1] & 127 { 126 if b.len() >= 4 => (4, u16::from_be_bytes([b[2], b[3]]) as usize), 127 if b.len() >= 10 => (10, u64::from_be_bytes(b[2..10].try_into().unwrap()) as usize), 126 | 127 => (0, usize::MAX), n => (2, n as usize) };
                if n != usize::MAX && b.len() >= skip + n {
                    let (kind, from) = (b[0] & 15, self.at + skip);
                    self.at = from + n;
                    return Ok((kind, from..from + n));
                }
            }
            if self.at > 0 { self.b.drain(..self.at); self.at = 0 }
            if self.b.capacity() - self.b.len() < 4096 { self.b.reserve(16384) }
            if self.s.read_buf(&mut self.b).await? == 0 { return Err(Error::other("closed")) }
            self.came = now_ns();
        }
    }
    pub fn bytes(&self, r: std::ops::Range<usize>) -> &[u8] { &self.b[r] }
}
