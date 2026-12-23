//! Forum channels (GEL-272). A forum holds posts instead of messages; its
//! topic is the guideline people read before they post ([`posts`]), and its
//! tags sort the posts ([`tags`]). A post is a channel of its own under the
//! forum (`channels.parent_id`), so its messages, files, reactions, pins and
//! read position go through the routes of every channel, and its events
//! through its own gateway topic.
//!
//! A media channel (GEL-276, [`ChannelKind::Media`]) is a forum in all of
//! this: each of its posts starts with a file, and it lists those that still
//! have one.
//!
//! [`ChannelKind::Media`]: crate::servers::channel::ChannelKind::Media
//!
//! Who sees a post and who writes in it is the forum's setting. Every route
//! here is a `404` for a client that does not know forums
//! ([`crate::knows`], remove in v0.33).

pub mod posts;
pub mod tags;

use axum::Router;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::ApiError;
use crate::messages::{MessagingChannel, messaging_channel};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().merge(posts::router()).merge(tags::router())
}

/// The forum or media channel `id` as `user` reaches it; `404` for any other channel.
async fn forum(db: &PgPool, id: Uuid, user: Uuid) -> Result<MessagingChannel, ApiError> {
    let access = messaging_channel(db, id, user).await?;
    match &access {
        MessagingChannel::Server { channel, .. } if channel.kind.holds_posts() => Ok(access),
        _ => Err(ApiError::NotFound),
    }
}
