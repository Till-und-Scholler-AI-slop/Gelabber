//! The whiteboard on the gateway (GEL-284): changes of a server's board and
//! the cursors on it, only for the sockets that opened it
//! ([`Gateway::open_whiteboard`]). Neither is replayed: a client that missed
//! a change sees the hole in the revisions and reads the board
//! (`servers::whiteboard`), and a cursor moves again.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tracing::warn;
use uuid::Uuid;

use super::hub::{ConnId, ConnTable, Gateway, OUTBOUND_CAPACITY, redis_err};
use super::live::mode_key;
use super::protocol::{REDIS_PREFIX, ServerFrame};
use crate::error::ApiError;
use crate::servers::membership;
use crate::servers::whiteboard::{Element, on_board, revision};

const CHANGE_PREFIX: &str = "gb:wb:";
const CURSOR_PREFIX: &str = "gb:wbc:";

/// One cursor position per person in this long, whatever sockets they have.
const CURSOR_EVERY: Duration = Duration::from_millis(100);

/// The `r` of an `err` frame about opening a board, so that nobody takes it
/// for one about the subscription of the server.
pub(super) const REFUSED: &str = "whiteboard";

/// The board of server `s` at revision `n` (`wb`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhiteboardFrame {
    pub s: Uuid,
    pub n: i64,
    #[serde(flatten)]
    pub change: WhiteboardChange,
}

/// What happened at that revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WhiteboardChange {
    /// Nothing: this socket opened the board (`true`).
    On(bool),
    /// The element is new, back or changed.
    Set(Arc<Element>),
    Del(Uuid),
    /// More went than is worth naming (`true`): read the board again.
    Reset(bool),
}

/// Where `u` points on the board of server `s` (`wbc`); without a place they
/// closed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhiteboardCursor {
    pub s: Uuid,
    pub u: Uuid,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub at: Option<Place>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub x: i32,
    pub y: i32,
}

// KEYS: the person's manual mode, their wait, the Pub/Sub channel. ARGV: the
// frame, the wait in ms, 0 for a frame that always goes. Nobody sees an
// invisible person point (#590).
const POINT: &str = r#"
if redis.call('GET', KEYS[1]) == 'v' then return 0 end
if ARGV[2] ~= '0' and not redis.call('SET', KEYS[2], '1', 'NX', 'PX', ARGV[2]) then return 0 end
return redis.call('PUBLISH', KEYS[3], ARGV[1])
"#;

fn wait_key(user: Uuid) -> String {
    format!("{REDIS_PREFIX}wb_wait:{user}")
}

impl Gateway {
    /// Opens the board of `server` on this socket for `user`, a member.
    /// Answers its revision; every later change reaches the socket.
    pub(super) async fn open_whiteboard(
        &self,
        id: ConnId,
        db: &mut sqlx::PgConnection,
        server: Uuid,
        user: Uuid,
    ) -> Result<i64, ApiError> {
        membership::lock_server_conn(db, server, false).await?;
        membership::load(&mut *db, server, user).await?;
        self.bind_server(id, db, server, user).await?;
        if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
            socket.whiteboards.insert(server);
        }
        revision(db, server).await
    }

    pub(super) async fn close_whiteboard(&self, id: ConnId, server: Uuid) {
        let user = {
            let mut sockets = self.connections.inner.sockets.write().await;
            let Some(socket) = sockets.get_mut(&id) else {
                return;
            };
            if !socket.whiteboards.remove(&server) {
                return;
            }
            socket.release(server);
            socket.user_id
        };
        self.hide_cursor(server, user).await;
    }

    /// The cursor of `user` leaves the board of `server`.
    pub(super) async fn hide_cursor(&self, server: Uuid, user: Uuid) {
        if let Err(err) = self.point(server, user, None).await {
            warn!(error = err.code(), "whiteboard cursor not hidden");
        }
    }

    /// Shows the others where the socket's user points. Nothing happens
    /// without the board open, off the board, and within [`CURSOR_EVERY`].
    pub(super) async fn move_cursor(
        &self,
        id: ConnId,
        server: Uuid,
        at: Place,
    ) -> Result<(), ApiError> {
        if !on_board(at.x) || !on_board(at.y) {
            return Ok(());
        }
        let user = {
            let sockets = self.connections.inner.sockets.read().await;
            match sockets.get(&id) {
                Some(socket) if socket.whiteboards.contains(&server) => socket.user_id,
                _ => return Ok(()),
            }
        };
        self.point(server, user, Some(at)).await
    }

    async fn point(&self, s: Uuid, u: Uuid, at: Option<Place>) -> Result<(), ApiError> {
        let frame = to_json(&WhiteboardCursor { s, u, at })?;
        let wait = at.map_or(0, |_| CURSOR_EVERY.as_millis() as u64);
        self.connections
            .with_conn(|mut conn| {
                let frame = frame.clone();
                async move {
                    redis::Script::new(POINT)
                        .key(mode_key(u))
                        .key(wait_key(u))
                        .key(format!("{CURSOR_PREFIX}{s}"))
                        .arg(frame)
                        .arg(wait)
                        .invoke_async::<()>(&mut conn)
                        .await
                }
            })
            .await
            .map_err(redis_err)
    }

    /// Tells whoever has the board open what changed. Call it after the
    /// commit. Best effort and bounded, like [`Gateway::broadcast`].
    pub async fn publish_whiteboard(&self, s: Uuid, n: i64, change: WhiteboardChange) {
        let raw = match to_json(&WhiteboardFrame { s, n, change }) {
            Ok(raw) => raw,
            Err(err) => return warn!(error = err.code(), "whiteboard change not serialized"),
        };
        let published = tokio::time::timeout(
            Duration::from_millis(500),
            self.connections.with_conn(|mut conn| {
                let raw = raw.clone();
                async move {
                    redis::cmd("PUBLISH")
                        .arg(format!("{CHANGE_PREFIX}{s}"))
                        .arg(raw)
                        .query_async::<()>(&mut conn)
                        .await
                }
            }),
        )
        .await;
        match published {
            Ok(Ok(())) => {}
            Ok(Err(err)) => warn!(error = %err, "whiteboard change not published"),
            Err(_) => warn!("whiteboard change timed out"),
        }
    }
}

fn to_json(frame: &impl Serialize) -> Result<String, ApiError> {
    serde_json::to_string(frame)
        .map_err(|err| ApiError::Internal(format!("whiteboard frame: {err}")))
}

impl ConnTable {
    /// Delivers a message of the two whiteboard channels; `false` for any
    /// other channel.
    pub(super) async fn deliver_whiteboard(&self, channel: &str, raw: &str) -> bool {
        let parsed = if channel.starts_with(CHANGE_PREFIX) {
            serde_json::from_str(raw).map(ServerFrame::Whiteboard)
        } else if channel.starts_with(CURSOR_PREFIX) {
            serde_json::from_str(raw).map(ServerFrame::WhiteboardCursor)
        } else {
            return false;
        };
        let Ok(frame) = parsed else {
            warn!(channel, "redis payload is not a whiteboard frame");
            return true;
        };
        let (server, cursor) = match &frame {
            ServerFrame::Whiteboard(frame) => (frame.s, false),
            ServerFrame::WhiteboardCursor(cursor) => (cursor.s, true),
            _ => return true,
        };
        for socket in self.inner.sockets.read().await.values() {
            // Cursors alone never fill the queue of a slow socket, which
            // would end it.
            let room = !cursor || socket.tx.capacity() > OUTBOUND_CAPACITY / 2;
            if room && socket.whiteboards.contains(&server) {
                socket.send(frame.clone());
            }
        }
        true
    }
}
