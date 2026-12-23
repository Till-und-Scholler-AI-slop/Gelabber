//! The files shared in a server, newest first (GEL-69: the overview's
//! "Geteilt"), and those of one channel or DM page by page (GEL-148: the
//! details view's "Medien" and "Dateien"). Only what the history shows the
//! caller: no sender-only message of someone else, and without
//! `read_history` nothing from before they joined (GEL-329).

use axum::extract::{Query, State};
use axum::response::Json;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use super::validate::{ATTACHMENTS_MAX, IMAGE_TYPES};
use super::{Attachment, AttachmentRow};
use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::limits;
use crate::messages::{self, Bound, messaging_channel, readable_by, validate, written_from};
use crate::path::Id;
use crate::state::AppState;

/// What the server overview asks for when it does not say.
const SERVER_DEFAULT: i64 = 12;
const SERVER_MAX: i64 = 50;
/// Entries of one page of a conversation's files or links. A page ends with
/// a whole message, so it can hold a few more.
pub(crate) const PAGE: usize = 30;

/// A sent file and the message that carries it, so that a client can name
/// who sent it, where, and open the chat at it.
#[derive(Debug, Serialize)]
pub struct SharedFile {
    #[serde(flatten)]
    pub attachment: Attachment,
    pub message_id: Uuid,
    pub channel_id: Uuid,
    pub author: messages::Author,
    /// When the message was sent.
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// SQL: the columns of [`SharedRow`] for attachment `a` of message `m` by
/// `u`, as the viewer bound at `$2` reads them: their own alt text of a
/// message they edited for themselves (GEL-21).
macro_rules! shared_columns {
    () => {
        "a.id, a.message_id, a.filename, a.content_type, a.size_bytes, a.width, \
         a.height, a.placeholder, a.placeholder_version, a.animated, a.thumb_type, \
         CASE WHEN m.author_id = $2 AND m.sender_only_descriptions ? a.id::text \
              THEN m.sender_only_descriptions ->> a.id::text \
              ELSE a.description END AS description, \
         a.spoiler, a.duration_ms, a.waveform, m.channel_id, m.author_id, \
         u.name AS author_name, u.avatar_url AS author_avatar_url, \
         u.deleted_at IS NOT NULL AS author_deleted, u.kind = 'bot' AS author_bot, \
         m.created_at AS sent_at"
    };
}

#[derive(Debug, FromRow)]
struct SharedRow {
    #[sqlx(flatten)]
    file: AttachmentRow,
    channel_id: Uuid,
    author_id: Uuid,
    author_name: String,
    author_avatar_url: Option<String>,
    author_deleted: bool,
    author_bot: bool,
    sent_at: chrono::DateTime<chrono::Utc>,
}

/// `None` for a file that was not sent, which no query here reads.
fn shared(row: SharedRow) -> Option<SharedFile> {
    Some(SharedFile {
        message_id: row.file.message_id?,
        channel_id: row.channel_id,
        author: messages::Author {
            id: row.author_id,
            name: row.author_name,
            avatar_url: row.author_avatar_url,
            deleted: row.author_deleted,
            bot: row.author_bot,
            // A webhook sends no files.
            webhook: false,
        },
        created_at: row.sent_at,
        attachment: row.file.into(),
    })
}

#[derive(Debug, Deserialize)]
pub(super) struct ServerParams {
    limit: Option<i64>,
}

/// The newest files of the server's text channels and voice channel chats
/// (GEL-512) the user may read, not of its forums' posts, newest message first; a message's own
/// files in the order they were sent. Only what each channel's history
/// already shows: no DM, no limited channel the user cannot see, no
/// sender-only message of someone else.
pub(super) async fn in_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Query(params): Query<ServerParams>,
) -> Result<Json<Vec<SharedFile>>, ApiError> {
    let member = crate::servers::membership::load(&state.db, server_id, user.id).await?;
    let limit = match params.limit {
        None => SERVER_DEFAULT,
        Some(n) if (1..=SERVER_MAX).contains(&n) => n,
        Some(_) => {
            return Err(ApiError::Validation(FieldErrors::from([(
                "limit", "invalid",
            )])));
        }
    };
    let rows = sqlx::query_as::<_, SharedRow>(concat!(
        // Each channel's messages with the newest sent files, read from
        // `attachments_sent_by_channel_idx`, then all files of those
        // messages: the work grows with the channels and `limit`, not
        // with every file the server has.
        "SELECT ",
        shared_columns!(),
        " FROM channels c \
         CROSS JOIN LATERAL ( \
             SELECT DISTINCT recent.message_id FROM ( \
                 SELECT a.message_id \
                 FROM attachments a \
                 JOIN messages m ON m.id = a.message_id \
                 WHERE a.channel_id = c.id AND a.message_id IS NOT NULL AND ",
        readable_by!("2"),
        " AND ",
        written_from!("4"),
        " ORDER BY a.created_at DESC, a.id DESC \
                 LIMIT $3 \
             ) recent \
         ) picked \
         JOIN messages m ON m.id = picked.message_id AND m.channel_id = c.id \
         JOIN attachments a ON a.message_id = m.id \
         JOIN users u ON u.id = m.author_id \
         WHERE c.server_id = $1 AND c.parent_id IS NULL AND c.kind IN ('text', 'voice') \
           AND channel_visible_to(c.id, $2) \
         ORDER BY m.created_at DESC, m.id DESC, a.created_at, a.id \
         LIMIT $3",
    ))
    .bind(server_id)
    .bind(user.id)
    .bind(limit)
    .bind(member.history_from())
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.into_iter().filter_map(shared).collect()))
}

#[derive(Debug, Deserialize)]
pub(super) struct ChannelParams {
    /// `media`: pictures and videos. `files`: every other file.
    kind: Option<String>,
    before: Option<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct SharedFiles {
    files: Vec<SharedFile>,
    /// Where the next page starts, while there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<String>,
}

pub(super) async fn in_channel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Query(params): Query<ChannelParams>,
) -> Result<Json<SharedFiles>, ApiError> {
    limits::shared_page(&state, user.id)?;
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    let mut fields = FieldErrors::new();
    let media = match params.kind.as_deref() {
        Some("media") => true,
        Some("files") => false,
        _ => {
            fields.insert("kind", "invalid");
            false
        }
    };
    let cursor = validate::cursor(params.before.as_deref(), "before", &mut fields);
    validate::finish(fields)?;
    let before = match cursor {
        Some(cursor) => Some(
            messages::resolve_bound(&state.db, &[channel_id], cursor, Bound::Before, "before")
                .await?,
        ),
        None => None,
    };
    let rows = sqlx::query_as::<_, SharedRow>(concat!(
        "SELECT ",
        shared_columns!(),
        " FROM attachments a \
         JOIN messages m ON m.id = a.message_id \
         JOIN users u ON u.id = m.author_id \
         WHERE a.channel_id = $1 AND a.message_id IS NOT NULL \
           AND (a.content_type LIKE 'video/%' OR a.content_type = ANY($4)) = $5 \
           AND ($6::timestamptz IS NULL OR (m.created_at, m.id) < ($6, $7)) AND ",
        readable_by!("2"),
        " AND ",
        written_from!("3"),
        " ORDER BY m.created_at DESC, m.id DESC, a.created_at, a.id \
         LIMIT $8",
    ))
    .bind(channel_id)
    .bind(user.id)
    .bind(access.history_from())
    .bind(&IMAGE_TYPES[..])
    .bind(media)
    .bind(before.map(|(at, _)| at))
    .bind(before.map(|(_, id)| id))
    .bind((PAGE + ATTACHMENTS_MAX) as i64)
    // Planned for this channel each time: the plan Postgres keeps for any
    // channel walks all messages, hundreds of times slower where few have files.
    .persistent(false)
    .fetch_all(&state.db)
    .await?;
    let mut files: Vec<SharedFile> = rows.into_iter().filter_map(shared).collect();
    // The rows read past the page are enough for the rest of its last
    // message and one file more.
    let before = files
        .get(PAGE - 1)
        .map(|last| (last.created_at, last.message_id))
        .and_then(|(at, id)| {
            let rest = files[PAGE..].iter().take_while(|f| f.message_id == id);
            let end = PAGE + rest.count();
            let more = end < files.len();
            files.truncate(end);
            more.then(|| validate::bound(at, id))
        });
    Ok(Json(SharedFiles { files, before }))
}
