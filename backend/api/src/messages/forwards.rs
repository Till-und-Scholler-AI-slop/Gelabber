//! Forwards (GEL-151): a message sent on into another conversation.
//!
//! `forward_of` on a create ([`super::CreateBody`]) names the original; the
//! server copies its text, GIF and attachments, so nothing is uploaded again
//! and a client cannot put words into it. The copy is a message of the one
//! who forwards: it passes every check of a message sent by hand, mentions
//! nobody (whoever the original named is not being talked to) and cannot be
//! edited.
//!
//! It remembers the original's channel, id and time. Each reader gets the
//! time, and the channel only while they see it ([`Origin`]), so a private
//! channel's name never leaves it. A forward of a forward names the first
//! original. Events in the gateway's log carry no origin at all; each socket
//! is given its own reader's ([`origins`]). A client that does not know
//! forums is never told an original in a post ([`tell`]).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgExecutor, PgPool};
use uuid::Uuid;

use super::{CreateBody, Message, MessagingChannel, message_for};
use crate::blocks::{self, Block};
use crate::error::{ApiError, FieldErrors};
use crate::gifs::Gif;
use crate::i18n::Starter;
use crate::knows::Knows;

/// What a forwarded message says about its original.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Forward {
    /// When the original was written.
    pub created_at: DateTime<Utc>,
    /// Only for a reader who sees the original's conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// Where the original is, or was: it may have been deleted since.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, FromRow)]
pub struct Origin {
    /// Neither server nor name for a direct message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<Uuid>,
    pub channel_id: Uuid,
    /// The channel's name now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_name: Option<String>,
    /// Set while the channel has its starter name (`Channel::starter_key`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_starter_key: Option<Starter>,
    pub message_id: Uuid,
    /// The forum of the post the original is in (GEL-272).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forum_name: Option<String>,
    /// Whose content notice (GEL-264) stands before the post's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forum_id: Option<Uuid>,
}

impl Origin {
    /// Whether a client that knows `knows` is told where the original is. A
    /// v0.31 client would open a post as a channel it does not have, so it
    /// reads only when the original was written. remove in v0.33
    /// (`crate::knows`).
    pub(crate) fn told_to(&self, knows: Knows) -> bool {
        knows.forums || self.forum_name.is_none()
    }
}

/// Leaves out the origins of `messages` that their client is not told
/// ([`Origin::told_to`]). remove in v0.33
pub(crate) fn tell<'a>(messages: impl IntoIterator<Item = &'a mut Message>, knows: Knows) {
    for forward in messages.into_iter().filter_map(|m| m.forward.as_mut()) {
        forward.origin = forward.origin.take().filter(|origin| origin.told_to(knows));
    }
}

/// SQL condition: the reader bound at `$n` sees channel `c` of server `s`
/// (NULL for a direct message or a group); in a group only when they read
/// the original of forward `m`, written since they joined. Nobody does for a
/// NULL reader.
macro_rules! sees_origin {
    ($n:literal) => {
        concat!(
            "CASE WHEN c.server_id IS NULL \
                  THEN EXISTS (SELECT 1 FROM channel_members cm \
                               WHERE cm.channel_id = c.id AND cm.user_id = $",
            $n,
            " AND (c.kind <> 'group' OR m.forward_created_at >= cm.joined_at)) \
                  ELSE s.blocked_at IS NULL \
                       AND EXISTS (SELECT 1 FROM server_members sm \
                                   WHERE sm.server_id = c.server_id AND sm.user_id = $",
            $n,
            ") \
                       AND channel_visible_to(c.id, $",
            $n,
            ") END"
        )
    };
}

/// SQL: the [`Forward`] of message `m` as the reader bound at `$n` gets it;
/// NULL for an ordinary message.
macro_rules! forward_json {
    ($n:literal) => {
        concat!(
            "CASE WHEN m.forward_message_id IS NOT NULL THEN jsonb_build_object(\
                 'created_at', m.forward_created_at, \
                 'origin', (SELECT jsonb_build_object('server_id', c.server_id, 'channel_id', c.id, \
                                    'channel_name', CASE WHEN c.server_id IS NOT NULL THEN c.name END, \
                                    'channel_starter_key', c.starter_key, \
                                    'forum_name', (SELECT f.name FROM channels f WHERE f.id = c.parent_id), \
                                    'forum_id', c.parent_id, \
                                    'message_id', m.forward_message_id) \
                            FROM channels c LEFT JOIN servers s ON s.id = c.server_id \
                            WHERE c.id = m.forward_channel_id AND ",
            $crate::messages::forwards::sees_origin!($n),
            ")) END"
        )
    };
}
pub(crate) use {forward_json, sees_origin};

/// The origins of the forwards among `messages` that `reader` may see, by
/// the forward's id.
pub(crate) async fn origins(
    db: impl PgExecutor<'_>,
    messages: &[Uuid],
    reader: Uuid,
) -> Result<HashMap<Uuid, Origin>, ApiError> {
    #[derive(FromRow)]
    struct Row {
        id: Uuid,
        #[sqlx(flatten)]
        origin: Origin,
    }
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT m.id, c.server_id, c.id AS channel_id, \
                CASE WHEN c.server_id IS NOT NULL THEN c.name END AS channel_name, \
                c.starter_key AS channel_starter_key, \
                (SELECT f.name FROM channels f WHERE f.id = c.parent_id) AS forum_name, \
                c.parent_id AS forum_id, \
                m.forward_message_id AS message_id \
         FROM messages m JOIN channels c ON c.id = m.forward_channel_id \
         LEFT JOIN servers s ON s.id = c.server_id \
         WHERE m.id = ANY($1) AND ",
        sees_origin!("2"),
    ))
    .bind(messages)
    .bind(reader)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id, row.origin)).collect())
}

/// What a forward copies, once [`source`] let it through.
#[derive(Debug)]
pub(super) struct Source {
    /// The message to copy, whose attachments are read when the forward is
    /// written.
    pub id: Uuid,
    pub content: String,
    pub gif: Option<Gif>,
    pub files: bool,
    /// Its author took the link previews off.
    pub suppress_embeds: bool,
    pub origin_channel: Uuid,
    pub origin_message: Uuid,
    pub origin_created_at: DateTime<Utc>,
}

fn refused(code: &'static str) -> ApiError {
    ApiError::Validation(FieldErrors::from([("forward_of", code)]))
}

/// The forward found nothing to copy: the original is gone, or `user` may
/// not read it, which answers the same.
pub(super) fn gone() -> ApiError {
    refused("invalid")
}

/// Message `id` as `user` may forward it. `body` must bring nothing of its
/// own. `not_forwardable`: a poll, whose votes belong to its channel, a line
/// the server wrote, a message only its author reads (#619), and any message
/// of a DM whose other side blocks `user`.
pub(super) async fn source(
    db: &PgPool,
    user: Uuid,
    id: Uuid,
    body: &CreateBody,
) -> Result<Source, ApiError> {
    if !body.content.trim().is_empty()
        || !body.attachment_ids.is_empty()
        || !body.attachment_descriptions.is_empty()
        || !body.attachment_spoilers.is_empty()
        || body.gif.is_some()
        || body.poll.is_some()
        || body.reply_to.is_some()
    {
        return Err(refused("exclusive"));
    }
    let (access, message) = match message_for(db, id, user).await {
        Err(ApiError::NotFound) => return Err(gone()),
        found => found?,
    };
    let blocked = match access {
        MessagingChannel::Dm { .. } => {
            blocks::in_dm(db, message.channel_id, user).await? == Block::Theirs
        }
        MessagingChannel::Server { .. } | MessagingChannel::Group { .. } => false,
    };
    if message.poll.is_some() || message.system.is_some() || message.sender_only || blocked {
        return Err(refused("not_forwardable"));
    }
    #[derive(FromRow)]
    struct Row {
        content: String,
        suppress_embeds: bool,
        origin_channel: Uuid,
        origin_message: Uuid,
        origin_created_at: DateTime<Utc>,
    }
    // The text everyone reads, also for an author who keeps their own
    // (GEL-21).
    let row: Row = sqlx::query_as(
        "SELECT content, suppress_embeds, \
                COALESCE(forward_channel_id, channel_id) AS origin_channel, \
                COALESCE(forward_message_id, id) AS origin_message, \
                COALESCE(forward_created_at, created_at) AS origin_created_at \
         FROM messages WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(gone)?;
    Ok(Source {
        id,
        content: row.content,
        gif: message.gif,
        files: !message.attachments.is_empty(),
        suppress_embeds: row.suppress_embeds,
        origin_channel: row.origin_channel,
        origin_message: row.origin_message,
        origin_created_at: row.origin_created_at,
    })
}
