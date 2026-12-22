//! The account's own order of its servers on the rail (GEL-189; the web's
//! `servers/order.ts`). `GET /api/servers` answers in it; a change on any of
//! the account's devices arrives as the frame `so`, which reads the list
//! again.

use uuid::Uuid;

use crate::Client;
use crate::http::{ApiError, Http};
use crate::store::State;

/// Op key of [`Client::move_server`].
pub const ORDER_SERVERS: &str = "order_servers";

impl Http {
    /// `PUT /api/users/me/server-order`: a server left out keeps its place
    /// after the listed ones.
    async fn set_server_order(&self, server_ids: &[Uuid]) -> Result<(), ApiError> {
        self.send(
            reqwest::Method::PUT,
            "/users/me/server-order",
            &serde_json::json!({ "server_ids": server_ids }),
        )
        .await
    }
}

impl State {
    /// Whether the server keeps an order: a v0.30 server does not
    /// (remove in v0.32).
    pub fn orders_servers(&self) -> bool {
        self.servers.iter().any(|s| s.rail_position.is_some())
    }

    /// Puts the list in `order`; a server it leaves out follows after.
    pub(crate) fn sort_servers(&mut self, order: &[Uuid]) {
        self.servers.sort_by_key(|s| {
            order
                .iter()
                .position(|id| *id == s.id)
                .unwrap_or(order.len())
        });
    }

    fn server_ids(&self) -> Vec<Uuid> {
        self.servers.iter().map(|s| s.id).collect()
    }
}

impl Client {
    /// Moves `server` to the place `to` in the list, shown at once; `false`
    /// where it cannot go or is already. One request at a time: moves made
    /// meanwhile go after it as one, since each write lists every server.
    /// A failure brings the last saved order back, and op [`ORDER_SERVERS`]
    /// says so.
    pub fn move_server(&self, server: Uuid, to: usize) -> bool {
        let moved = self.write(|s| {
            let from = s.servers.iter().position(|v| v.id == server)?;
            if !s.orders_servers() || to >= s.servers.len() || to == from {
                return None;
            }
            let before = s.server_ids();
            let entry = s.servers.remove(from);
            s.servers.insert(to, entry);
            let order = s.server_ids();
            let under_way = s.server_order.replace(order.clone()).is_some();
            Some((before, order, under_way, s.epoch))
        });
        let Some((mut saved, mut sending, under_way, epoch)) = moved else {
            return false;
        };
        if under_way {
            return true;
        }
        let this = self.clone();
        self.spawn(async move {
            let work = async {
                loop {
                    let answer = this.http().set_server_order(&sending).await;
                    let newer = this.write_in(epoch, |s| {
                        let newest = s.server_order.take();
                        if answer.is_ok() && newest.as_ref().is_some_and(|o| *o != sending) {
                            s.server_order.clone_from(&newest);
                            return newest;
                        }
                        if answer.is_err() {
                            s.sort_servers(&saved);
                        }
                        // A read of the list still on its way may hold the
                        // order from before.
                        s.server_list_read_written = s.server_list_reads_sent;
                        None
                    });
                    match newer.flatten() {
                        Some(order) => saved = std::mem::replace(&mut sending, order),
                        None => return answer,
                    }
                }
            };
            this.op_in(epoch, ORDER_SERVERS, work).await;
            if this.epoch() == epoch {
                this.reload_servers().await;
            }
        });
        true
    }
}
