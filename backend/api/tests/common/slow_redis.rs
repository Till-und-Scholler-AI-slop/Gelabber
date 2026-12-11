//! A proxy in front of the test Redis that can delay what one API process
//! sends to it: a Redis round trip that is slow at the wrong moment.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub struct SlowRedis {
    /// `REDIS_URL` for the process whose writes are delayed.
    pub url: String,
    lag_ms: Arc<AtomicU64>,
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
        let lag = lag_ms.clone();
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                let server = TcpStream::connect(&target).await.expect("connect Redis");
                tokio::spawn(forward(client, server, lag.clone()));
            }
        });
        Self {
            url: url.into(),
            lag_ms,
        }
    }

    /// From now on, each command the process sends reaches Redis `lag` late.
    pub fn delay(&self, lag: Duration) {
        self.lag_ms.store(lag.as_millis() as u64, Ordering::Relaxed);
    }
}

async fn forward(client: TcpStream, server: TcpStream, lag_ms: Arc<AtomicU64>) {
    let (mut from_client, mut to_client) = client.into_split();
    let (mut from_server, mut to_server) = server.into_split();
    tokio::spawn(async move {
        let _ = tokio::io::copy(&mut from_server, &mut to_client).await;
    });
    let mut buf = vec![0; 64 * 1024];
    while let Ok(n @ 1..) = from_client.read(&mut buf).await {
        let lag = lag_ms.load(Ordering::Relaxed);
        if lag > 0 {
            tokio::time::sleep(Duration::from_millis(lag)).await;
        }
        if to_server.write_all(&buf[..n]).await.is_err() {
            break;
        }
    }
}
