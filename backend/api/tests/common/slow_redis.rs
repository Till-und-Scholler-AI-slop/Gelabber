//! A proxy in front of the test Redis that can delay what one API process
//! sends to it, count its round trips and cut its connections: a Redis that
//! is slow, far away or gone at the wrong moment.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

pub struct SlowRedis {
    /// `REDIS_URL` for the process whose writes are delayed.
    pub url: String,
    lag_ms: Arc<AtomicU64>,
    round_trips: Arc<AtomicU64>,
    cut: Arc<Notify>,
}

impl SlowRedis {
    pub async fn start() -> Self {
        let mut url = url::Url::parse(&super::redis_url()).expect("REDIS_URL");
        let target = format!(
            "{}:{}",
            url.host_str().expect("REDIS_URL host"),
            url.port().unwrap_or(6379)
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind proxy");
        let port = listener.local_addr().expect("proxy addr").port();
        url.set_host(Some("127.0.0.1")).expect("proxy host");
        url.set_port(Some(port)).expect("proxy port");
        let lag_ms = Arc::new(AtomicU64::new(0));
        let round_trips = Arc::new(AtomicU64::new(0));
        let cut = Arc::new(Notify::new());
        let (lag, trips, cuts) = (lag_ms.clone(), round_trips.clone(), cut.clone());
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let server = TcpStream::connect(&target).await.expect("connect Redis");
                let (lag, trips, cuts) = (lag.clone(), trips.clone(), cuts.clone());
                tokio::spawn(async move {
                    tokio::select! {
                        () = forward(client, server, lag, trips) => {}
                        () = cuts.notified() => {}
                    }
                });
            }
        });
        Self {
            url: url.into(),
            lag_ms,
            round_trips,
            cut,
        }
    }

    /// Times the process sent something after Redis had answered it.
    pub fn round_trips(&self) -> u64 {
        self.round_trips.load(Ordering::Relaxed)
    }

    /// Ends every open connection; new ones work.
    pub fn cut(&self) {
        self.cut.notify_waiters();
    }

    /// From now on, each command the process sends reaches Redis `lag` late.
    pub fn delay(&self, lag: Duration) {
        self.lag_ms.store(lag.as_millis() as u64, Ordering::Relaxed);
    }
}

async fn forward(
    client: TcpStream,
    server: TcpStream,
    lag_ms: Arc<AtomicU64>,
    round_trips: Arc<AtomicU64>,
) {
    let (mut from_client, mut to_client) = client.into_split();
    let (mut from_server, mut to_server) = server.into_split();
    let answered = AtomicBool::new(true);
    let answers = async {
        let mut buf = vec![0; 64 * 1024];
        while let Ok(n @ 1..) = from_server.read(&mut buf).await {
            answered.store(true, Ordering::Relaxed);
            if to_client.write_all(&buf[..n]).await.is_err() {
                break;
            }
        }
    };
    let commands = async {
        let mut buf = vec![0; 64 * 1024];
        while let Ok(n @ 1..) = from_client.read(&mut buf).await {
            if answered.swap(false, Ordering::Relaxed) {
                round_trips.fetch_add(1, Ordering::Relaxed);
            }
            let lag = lag_ms.load(Ordering::Relaxed);
            if lag > 0 {
                tokio::time::sleep(Duration::from_millis(lag)).await;
            }
            if to_server.write_all(&buf[..n]).await.is_err() {
                break;
            }
        }
    };
    tokio::join!(answers, commands);
}
