//! PostgreSQL full-text search in one conversation, and in all of a server
//! or all of the caller's DMs (GEL-137).

use axum::{
    Router,
    extract::{Query, State},
    response::Json,
    routing::get,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    Bound, Message, MessagePage, MessageRow, messaging_channel, readable_by,
    replies::{self, Reader},
    resolve_bound,
    validate::{self, Cursor},
    written_from,
};
use crate::{
    attachments,
    auth::session::CurrentUser,
    error::{ApiError, FieldErrors},
    path::Id,
    previews,
    servers::membership,
    state::AppState,
};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/channels/{id}/messages/search", get(in_channel))
        .route("/api/servers/{id}/messages/search", get(in_server))
        .route("/api/dms/messages/search", get(in_dms))
}

#[derive(Deserialize)]
struct SearchParams {
    // Optional so that a missing `q` is a field error, not axum's plain 400.
    q: Option<String>,
    before: Option<String>,
    limit: Option<i64>,
}

struct Search {
    q: String,
    before: Option<Cursor>,
    limit: i64,
}

impl SearchParams {
    fn checked(self) -> Result<Search, ApiError> {
        let mut fields = FieldErrors::new();
        let q = self.q.as_deref().unwrap_or_default().trim();
        if q.is_empty() {
            fields.insert("q", "required");
        } else if q.chars().count() > 200 {
            fields.insert("q", "too_long");
        } else if q.chars().any(char::is_control) {
            // Postgres refuses NUL in text, which would answer 500.
            fields.insert("q", "invalid");
        }
        let limit = validate::limit(self.limit, &mut fields);
        let before = validate::cursor(self.before.as_deref(), "before", &mut fields);
        validate::finish(fields)?;
        Ok(Search {
            q: q.to_owned(),
            before,
            limit: limit.expect("validated limit"),
        })
    }
}

/// SQL condition: message `m` has the words of query `$q` in the text the
/// viewer `$viewer` reads. An author who edited a message for themselves
/// (GEL-21) finds their own text, not the one others read.
macro_rules! text_matches {
    ($q:literal, $viewer:literal) => {
        concat!(
            "((",
            shared_text_matches!($q, $viewer),
            ") OR (",
            own_text_matches!($q, $viewer),
            "))"
        )
    };
}
macro_rules! shared_text_matches {
    ($q:literal, $viewer:literal) => {
        concat!(
            "to_tsvector('simple',m.content) @@ websearch_to_tsquery('simple',$",
            $q,
            ") AND (m.sender_only_content IS NULL OR m.author_id<>$",
            $viewer,
            ")"
        )
    };
}
macro_rules! own_text_matches {
    ($q:literal, $viewer:literal) => {
        concat!(
            "m.sender_only_content IS NOT NULL AND m.author_id=$",
            $viewer,
            " AND to_tsvector('simple',m.sender_only_content) @@ websearch_to_tsquery('simple',$",
            $q,
            ")"
        )
    };
}

async fn in_channel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Query(params): Query<SearchParams>,
) -> Result<Json<MessagePage>, ApiError> {
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    let search = params.checked()?;
    let bound = before(&state.db, &[channel_id], search.before).await?;
    let rows: Vec<MessageRow> = sqlx::query_as(concat!(
        "SELECT ",
        message_columns!("6"),
        " FROM messages m JOIN users u ON u.id=m.author_id
        WHERE m.channel_id=$1
          AND ",
        text_matches!("2", "6"),
        " AND ($3::timestamptz IS NULL OR (m.created_at,m.id)<($3,$4))
          AND ",
        readable_by!("6"),
        " AND ",
        written_from!("7"),
        "
        ORDER BY m.created_at DESC,m.id DESC LIMIT $5"
    ))
    .bind(channel_id)
    .bind(&search.q)
    .bind(bound.map(|b| b.0))
    .bind(bound.map(|b| b.1))
    .bind(search.limit + 1)
    .bind(user.id)
    .bind(access.history_from())
    .fetch_all(&state.db)
    .await?;
    page(&state.db, rows, search.limit, access.reader(user.id)).await
}

/// Every channel of the server the caller sees, the chats of its voice
/// channels included.
async fn in_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Query(params): Query<SearchParams>,
) -> Result<Json<MessagePage>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    let channels: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM channels WHERE server_id=$1 AND channel_visible_to(id,$2)",
    )
    .bind(server_id)
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let reader = Reader {
        id: user.id,
        from: member.history_from(),
    };
    across(&state.db, &channels, params.checked()?, reader).await
}

/// The caller's DMs as their list shows them: a request someone sent them is
/// not among them until they accept it.
async fn in_dms(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Query(params): Query<SearchParams>,
) -> Result<Json<MessagePage>, ApiError> {
    let channels: Vec<Uuid> = sqlx::query_scalar(
        "SELECT c.id FROM channels c JOIN channel_members me ON me.channel_id=c.id
         WHERE me.user_id=$1 AND c.kind='dm' AND (c.dm_request_by IS NULL OR c.dm_request_by=$1)",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let reader = Reader {
        id: user.id,
        from: None,
    };
    across(&state.db, &channels, params.checked()?, reader).await
}

/// `$1` the channels, `$2` the query, `$3` and `$4` the cursor, `$5` how many
/// rows, `$6` the reader, `$7` where their history starts.
///
/// Among the newest 5000 messages of the instance only. A word that is in
/// many messages fills the page from these without collecting every message
/// it is in.
const RECENT: &str = concat!(
    "SELECT ",
    message_columns!("6"),
    " FROM (SELECT * FROM messages
            WHERE (created_at,id)<(COALESCE($3,'infinity'::timestamptz),COALESCE($4,'ffffffff-ffff-ffff-ffff-ffffffffffff'::uuid))
            ORDER BY created_at DESC,id DESC LIMIT 5000) m
      JOIN users u ON u.id=m.author_id
      WHERE m.channel_id=ANY($1) AND ",
    text_matches!("2", "6"),
    " AND ",
    readable_by!("6"),
    " AND ",
    written_from!("7"),
    " ORDER BY m.created_at DESC,m.id DESC LIMIT $5"
);

/// The parameters of [`RECENT`], over all messages.
///
/// Each half of `text_matches` goes through its own index, and the materialized
/// list keeps the planner from walking the messages back in time instead:
/// for a word that was common only long ago that takes seconds.
const INDEXED: &str = concat!(
    "WITH found AS MATERIALIZED (
       SELECT m.id,m.created_at FROM messages m WHERE m.channel_id=ANY($1) AND ",
    shared_text_matches!("2", "6"),
    " AND ($3::timestamptz IS NULL OR (m.created_at,m.id)<($3,$4)) AND ",
    readable_by!("6"),
    " AND ",
    written_from!("7"),
    " UNION ALL
       SELECT m.id,m.created_at FROM messages m WHERE m.channel_id=ANY($1) AND ",
    own_text_matches!("2", "6"),
    " AND ($3::timestamptz IS NULL OR (m.created_at,m.id)<($3,$4)) AND ",
    written_from!("7"),
    "), newest AS (SELECT id FROM found ORDER BY created_at DESC,id DESC LIMIT $5)
     SELECT ",
    message_columns!("6"),
    " FROM newest JOIN messages m ON m.id=newest.id JOIN users u ON u.id=m.author_id
      ORDER BY m.created_at DESC,m.id DESC"
);

/// The newest hits in `channels`, all of which `reader` reads.
async fn across(
    db: &PgPool,
    channels: &[Uuid],
    search: Search,
    reader: Reader,
) -> Result<Json<MessagePage>, ApiError> {
    let bound = before(db, channels, search.before).await?;
    let mut rows = Vec::new();
    for sql in [RECENT, INDEXED] {
        rows = sqlx::query_as::<_, MessageRow>(sql)
            .bind(channels)
            .bind(&search.q)
            .bind(bound.map(|b| b.0))
            .bind(bound.map(|b| b.1))
            .bind(search.limit + 1)
            .bind(reader.id)
            .bind(reader.from)
            .fetch_all(db)
            .await?;
        if rows.len() as i64 > search.limit {
            break;
        }
    }
    page(db, rows, search.limit, reader).await
}

async fn before(
    db: &PgPool,
    channels: &[Uuid],
    cursor: Option<Cursor>,
) -> Result<Option<(DateTime<Utc>, Uuid)>, ApiError> {
    match cursor {
        Some(cursor) => Ok(Some(
            resolve_bound(db, channels, cursor, Bound::Before, "before").await?,
        )),
        None => Ok(None),
    }
}

/// `rows` newest first, one more than `limit` when there are older hits.
async fn page(
    db: &PgPool,
    rows: Vec<MessageRow>,
    limit: i64,
    reader: Reader,
) -> Result<Json<MessagePage>, ApiError> {
    let has_more = rows.len() as i64 > limit;
    let mut messages: Vec<Message> = rows
        .into_iter()
        .take(limit as usize)
        .map(Message::from)
        .collect();
    messages.reverse();
    attachments::for_messages(db, &mut messages).await?;
    replies::for_messages(db, &mut messages, Some(reader)).await?;
    previews::for_messages(db, &mut messages).await?;
    Ok(Json(MessagePage { messages, has_more }))
}
