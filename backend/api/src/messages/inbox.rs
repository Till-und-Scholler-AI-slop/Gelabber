//! `GET /api/me/mentions` (GEL-221): the inbox of the messages of the last
//! 30 days that mention the caller, across all their servers, DMs and
//! groups, newest first.
//!
//! A message counts as it does for the unread mention count
//! ([`super::workflows::UNREAD`]): it mentions the caller by name, role,
//! reply or `@here`, or it says `@everyone`, and under the server's switch
//! that ignores crowds (GEL-207) only when it names them personally. It
//! must be one they read now, written since they joined and not by them or
//! by someone they block. A muted conversation still lists its mentions;
//! hiding those is the client's choice.

use std::collections::HashMap;

use axum::Router;
use axum::extract::{Query, State};
use axum::response::Json;
use axum::routing::get;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use super::replies::Reader;
use super::{Message, MessageRow, replies, validate};
use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::i18n::Starter;
use crate::knows::Knows;
use crate::previews;
use crate::servers::channel::ChannelKind;
use crate::servers::membership;
use crate::state::AppState;

/// Mentions per page, by default and at most.
const LIMIT_DEFAULT: i64 = 30;
const LIMIT_MAX: i64 = 50;

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/api/me/mentions", get(mentions))
}

/// Where a mention was written: `server_*` and `channel_name` are none for
/// a DM; a group has the name it has, if any.
#[derive(Debug, Serialize, FromRow)]
struct Place {
    server_id: Option<Uuid>,
    server_name: Option<String>,
    channel_name: Option<String>,
    /// The forum of a post (GEL-272), whose title is `channel_name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    forum_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    forum_id: Option<Uuid>,
    /// Set while the channel has its starter name (`Channel::starter_key`).
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_starter_key: Option<Starter>,
    #[sqlx(try_from = "String")]
    channel_kind: ChannelKind,
    /// When the caller joined the group: quotes of anything older stay
    /// unavailable. None elsewhere.
    #[serde(skip)]
    joined_group_at: Option<DateTime<Utc>>,
}

#[derive(Debug, FromRow)]
struct MentionRow {
    #[sqlx(flatten)]
    message: MessageRow,
    #[sqlx(flatten)]
    place: Place,
}

#[derive(Debug, Serialize)]
struct Mention {
    /// As the channel's history shows it to the caller.
    message: Message,
    #[serde(flatten)]
    place: Place,
}

#[derive(Debug, Serialize)]
struct MentionPage {
    /// Newest first, by `message.created_order`, which orders across
    /// channels.
    mentions: Vec<Mention>,
    /// Older mentions of the 30 days follow: the next page asks for those
    /// before the last one's `created_order`.
    has_more: bool,
}

#[derive(Debug, Deserialize)]
struct Params {
    /// Read as text, so a malformed number is a field error like a
    /// negative one, not the extractor's plain `400`.
    before: Option<String>,
    limit: Option<String>,
}

/// The conditions both halves of [`MENTIONS`] share: a message of
/// someone else, not hidden from the caller (#619), written since they
/// joined, within the 30 days and before the page's cursor.
macro_rules! listed {
    () => {
        "m.author_id<>$1 AND NOT m.sender_only AND m.created_at>=v.joined_at \
         AND m.created_at>now()-interval '30 days' \
         AND ($2::bigint IS NULL OR m.created_order<$2) \
         AND NOT EXISTS (SELECT 1 FROM user_blocks b WHERE b.blocker_id=$1 AND b.blocked_id=m.author_id)"
    };
}

// The readable conversations are `UNREAD`'s. A message that names the
// caller is found through `messages_mentions_gin`, whatever channel it is
// in; one that reaches them only as `@everyone` through each channel's
// mentioning rows. The two halves never hold the same message, and each
// is cut at the page size before they are merged.
const MENTIONS: &str = concat!(
    "WITH visible_channels AS (
    SELECT c.id AS channel_id, c.server_id, s.name AS server_name, c.name AS channel_name,
      c.starter_key AS channel_starter_key,
      c.kind AS channel_kind, sm.joined_at, ns.suppress_everyone IS TRUE AS suppress_everyone,
      NULL::timestamptz AS joined_group_at
    FROM channels c JOIN server_members sm ON sm.server_id=c.server_id AND sm.user_id=$1
    JOIN servers s ON s.id=c.server_id AND s.blocked_at IS NULL
    LEFT JOIN notification_settings ns ON ns.user_id=$1 AND ns.scope_kind='server' AND ns.scope_id=c.server_id
    WHERE c.parent_id IS NULL AND (c.kind IN ('text','voice') OR (c.kind IN ('forum','media') AND $4))
      AND channel_visible_to(c.id, $1)
), visible AS (
    SELECT v.*, NULL::text AS forum_name, NULL::uuid AS forum_id FROM visible_channels v WHERE v.channel_kind NOT IN ('forum','media')
    UNION ALL
    -- A post is seen by whoever sees its forum; the 30 days leave out the
    -- quiet ones.
    SELECT p.channel_id, v.server_id, v.server_name, c.name, NULL, c.kind, v.joined_at,
      v.suppress_everyone, NULL, v.channel_name, v.channel_id
    FROM visible_channels v JOIN posts p ON p.forum_id=v.channel_id
      AND p.last_activity_at>now()-interval '30 days'
    JOIN channels c ON c.id=p.channel_id
    WHERE v.channel_kind IN ('forum','media')
    UNION ALL
    SELECT c.id, NULL, NULL, CASE WHEN c.kind='group' THEN NULLIF(c.name, '') END, NULL, c.kind,
      cm.joined_at, false, CASE WHEN c.kind='group' THEN cm.joined_at END, NULL, NULL
    FROM channels c JOIN channel_members cm ON cm.channel_id=c.id AND cm.user_id=$1
    WHERE (c.kind='dm' AND (c.dm_request_by IS NULL OR c.dm_request_by=$1))
       OR c.kind='group'
), hits AS (
    (SELECT m.id, m.channel_id, m.created_order FROM messages m
      JOIN visible v ON v.channel_id=m.channel_id
      WHERE m.mentions @> ARRAY[$1::uuid] AND m.mentions<>'{}'
        AND (NOT v.suppress_everyone OR names_personally(m.content, m.mention_roles, m.reply_to, $1))
        AND ",
    listed!(),
    "
      ORDER BY m.created_order DESC LIMIT $3)
    UNION ALL
    (SELECT e.id, e.channel_id, e.created_order FROM visible v CROSS JOIN LATERAL (
      SELECT m.id, m.channel_id, m.created_order FROM messages m
      WHERE m.channel_id=v.channel_id AND (m.mentions_everyone OR m.mentions<>'{}')
        AND m.mentions_everyone AND NOT m.mentions @> ARRAY[$1::uuid] AND ",
    listed!(),
    "
      ORDER BY m.created_order DESC LIMIT $3) e
      WHERE NOT v.suppress_everyone)
) SELECT ",
    message_columns!("1"),
    ", v.server_id, v.server_name, v.channel_name, v.channel_starter_key, v.channel_kind, v.joined_group_at, v.forum_name,
      v.forum_id
  FROM hits h JOIN messages m ON m.id=h.id JOIN users u ON u.id=m.author_id
  JOIN visible v ON v.channel_id=h.channel_id
  ORDER BY h.created_order DESC LIMIT $3"
);

async fn mentions(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    Query(params): Query<Params>,
) -> Result<Json<MentionPage>, ApiError> {
    let mut errors = FieldErrors::new();
    let before = match params.before.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => match raw.parse::<i64>() {
            Ok(order) if order > 0 => Some(order),
            _ => {
                errors.insert("before", "invalid");
                None
            }
        },
    };
    let limit = match params.limit.as_deref().map(str::trim) {
        None | Some("") => LIMIT_DEFAULT,
        Some(raw) => match raw.parse::<i64>() {
            Ok(n) if (1..=LIMIT_MAX).contains(&n) => n,
            _ => {
                errors.insert("limit", "invalid");
                LIMIT_DEFAULT
            }
        },
    };
    validate::finish(errors)?;

    let mut rows: Vec<MentionRow> = sqlx::query_as(MENTIONS)
        .bind(user.id)
        .bind(before)
        .bind(limit + 1)
        .bind(knows.forums)
        .fetch_all(&state.db)
        .await?;
    let has_more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);

    let (mut messages, places): (Vec<Message>, Vec<Place>) = rows
        .into_iter()
        .map(|row| (Message::from(row.message), row.place))
        .unzip();
    crate::attachments::for_messages(&state.db, &mut messages).await?;
    previews::for_messages(&state.db, &mut messages).await?;
    // A quote reads as the channel's history shows it, whose start differs
    // by server (GEL-607) and by group; a DM shows its whole history.
    replies::for_messages(&state.db, &mut messages, None).await?;
    super::forwards::tell(&mut messages, knows);
    let mut servers: Vec<Uuid> = places.iter().filter_map(|p| p.server_id).collect();
    servers.sort_unstable();
    servers.dedup();
    let from: HashMap<Uuid, _> = membership::revisions(&state.db, user.id, &servers)
        .await?
        .into_iter()
        .map(|(server, revision)| (server, membership::revision_history_from(revision)))
        .collect();
    let mentions = messages
        .into_iter()
        .zip(places)
        .map(|(mut message, place)| {
            if let Some(reply) = &mut message.reply {
                reply.read_by(Reader {
                    id: user.id,
                    from: place.joined_group_at.or_else(|| {
                        place
                            .server_id
                            .and_then(|s| from.get(&s).copied().flatten())
                    }),
                });
            }
            Mention { message, place }
        })
        .collect();
    Ok(Json(MentionPage { mentions, has_more }))
}
