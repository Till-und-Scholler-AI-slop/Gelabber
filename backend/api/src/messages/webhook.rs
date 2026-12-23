//! A webhook's message (GEL-337): written by the webhook's own account, which
//! is no member of the server, so none of a member's rights apply. From there
//! on it reaches clients, sockets and pushes like any other message.

use axum::http::HeaderMap;
use uuid::Uuid;

use super::{MESSAGE_BY_ID_SQL, Message, MessageRow, mentions, persist_event};
use crate::error::ApiError;
use crate::gateway::{EventKind, delivery};
use crate::previews::{self, urls::preview_urls};
use crate::servers::membership;
use crate::servers::safety::Safety;
use crate::state::AppState;

/// The webhook a message comes from, once its token was checked.
pub(crate) struct Sender<'a> {
    pub id: Uuid,
    /// The token's hash as it was checked.
    pub token_hash: &'a [u8],
    pub server: Uuid,
    pub channel: Uuid,
    pub allow_mentions: bool,
}

/// Writes `content` as `sender`, under `name` instead of the webhook's own if
/// one is given, and tells everyone. `404` once the webhook is deleted or has
/// another token.
pub(crate) async fn write(
    state: &AppState,
    sender: &Sender<'_>,
    name: Option<&str>,
    content: &str,
    headers: &HeaderMap,
) -> Result<Message, ApiError> {
    Safety::load(&state.db, sender.server)
        .await?
        .allow_mentions(mentions::parse(content).named, false)?;
    let mentioned = mentions::resolve_webhook(
        state,
        sender.server,
        sender.channel,
        sender.id,
        content,
        sender.allow_mentions,
    )
    .await?;

    // Whoever deletes the webhook or replaces its token holds the server's
    // row exclusively: from their commit on nothing is written.
    let mut tx = membership::lock_server(&state.db, sender.server, false).await?;
    let live: Option<Uuid> = sqlx::query_scalar(
        "SELECT w.id FROM webhooks w JOIN channels c ON c.id = w.channel_id \
         JOIN servers s ON s.id = c.server_id AND s.blocked_at IS NULL \
         WHERE w.id = $1 AND w.token_hash = $2",
    )
    .bind(sender.id)
    .bind(sender.token_hash)
    .fetch_optional(&mut *tx)
    .await?;
    if live.is_none() {
        return Err(ApiError::NotFound);
    }
    delivery::lock_channel(&mut tx, sender.channel).await?;
    let id: Uuid = sqlx::query_scalar(concat!(
        "INSERT INTO messages (channel_id, author_id, content, webhook_name, mentions, \
             mentions_everyone, here_users, hidden_mentions, mention_roles, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, ",
        sent_now!(),
        ") RETURNING id",
    ))
    .bind(sender.channel)
    .bind(sender.id)
    .bind(content)
    .bind(name)
    .bind(&mentioned.users)
    .bind(mentioned.everyone)
    .bind(&mentioned.here_users)
    .bind(&mentioned.hidden)
    .bind(&mentioned.roles)
    .fetch_one(&mut *tx)
    .await?;
    let row = sqlx::query_as::<_, MessageRow>(MESSAGE_BY_ID_SQL)
        .bind(id)
        .bind(None::<Uuid>)
        .fetch_one(&mut *tx)
        .await?;
    let mut message = Message::from(row);
    persist_event(&mut tx, sender.server, EventKind::C, &mut message, None).await?;
    tx.commit().await?;
    delivery::wake(state);
    crate::push::announce(state, &message, Some(sender.server), false);
    previews::enqueue(
        state,
        sender.id,
        previews::Job {
            message_id: message.id,
            channel_id: sender.channel,
            server_id: sender.server,
            urls: preview_urls(content),
            own_host: previews::request_host(headers),
        },
    );
    Ok(message)
}
