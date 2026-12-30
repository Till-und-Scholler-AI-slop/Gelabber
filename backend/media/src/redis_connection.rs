//! One reconnecting connection per media engine; no TCP handshake per RPC.
use redis::aio::ConnectionManager;
use tokio::sync::OnceCell;

pub struct CachedRedis {
    client: redis::Client,
    manager: OnceCell<ConnectionManager>,
}
impl CachedRedis {
    pub fn new(client: redis::Client) -> Self {
        Self {
            client,
            manager: OnceCell::new(),
        }
    }
    pub async fn connection(&self) -> redis::RedisResult<ConnectionManager> {
        self.manager
            .get_or_try_init(|| self.client.get_connection_manager())
            .await
            .cloned()
    }
}
