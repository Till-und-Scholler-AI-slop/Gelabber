//! Private account read positions and scoped PostgreSQL full-text search.

use axum::{
    Router,
    extract::{Query, State},
    response::Json,
    routing::{get, put},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use super::{
    Bound, Message, MessagePage, MessageRow, messaging_channel, resolve_bound, validate,
    written_from,
};
use crate::{
    attachments,
    auth::session::{CurrentSession, CurrentUser},
    error::{ApiError, FieldErrors},
    gateway::{
        delivery,
        protocol::{ReadSync, UserFrame},
    },
    json::Body,
    path::{Id, Ids},
    push,
    servers::{channel::ChannelKind, membership},
    state::AppState,
};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/messages/unread", get(unread))
        .route("/api/channels/{id}/read", put(mark_read))
        .route("/api/servers/{id}/read", put(mark_server_read))
        .route("/api/messages/read-all", put(mark_all_read))
        .route("/api/channels/{id}/unread", put(mark_unread))
        .route("/api/messages/read-restore", put(restore_read))
        .route("/api/channels/{id}/messages/search", get(search))
        .route(
            "/api/channels/{id}/messages/{message_id}/context",
            get(context),
        )
}

#[derive(Debug, Serialize, FromRow)]
pub(crate) struct ReadState {
    pub(crate) channel_id: Uuid,
    pub(crate) server_id: Option<Uuid>,
    pub(crate) read_message_id: Option<Uuid>,
    pub(crate) read_at: Option<DateTime<Utc>>,
    /// The read position and the start of the membership it belongs to:
    /// clients order positions by these, as the server does.
    pub(crate) read_order: Option<i64>,
    pub(crate) membership_at: DateTime<Utc>,
    /// The newest message of the conversation when the counts were taken.
    pub(crate) latest_order: Option<i64>,
    pub(crate) unread_count: i64,
    /// Unread messages that mention the user (`<@id>`, `@here` when they were
    /// online, `@everyone`), among the newest 1000 unread ones that mention
    /// anybody: the scan walks `messages_channel_mentioning_idx`, which
    /// holds only those, from the end and stops there. Under
    /// [`Self::suppress_everyone`] only those that name the user personally.
    pub(crate) mention_count: i64,
    /// Effective notification level: the channel's, else its server's, else
    /// the server's default level (GEL-203), else (a DM) `all`
    /// (`notifications/settings.rs`).
    pub(crate) level: String,
    /// A mute of the channel or its server holds now.
    pub(crate) muted: bool,
    /// When the mute ends; none while muted means until turned back on.
    pub(crate) muted_until: Option<DateTime<Utc>>,
    /// The server's setting ignores `@everyone` and `@here` (GEL-207): a
    /// message counts as a mention only by `<@id>`, a role the user holds or
    /// a reply to them (`names_personally`). False for a DM.
    pub(crate) suppress_everyone: bool,
}

// One statement takes a consistent snapshot of membership, cursors and rows.
// The chats of voice channels count like text channels (GEL-211).
pub(crate) const UNREAD: &str = "WITH visible AS (
    SELECT c.id AS channel_id, c.server_id, sm.joined_at
    FROM channels c JOIN server_members sm ON sm.server_id=c.server_id AND sm.user_id=$1
    -- A blocked server's channels count as gone.
    JOIN servers sb ON sb.id=c.server_id AND sb.blocked_at IS NULL
    WHERE c.kind IN ('text','voice') AND channel_visible_to(c.id, $1)
    UNION ALL
    SELECT c.id, c.server_id, cm.joined_at
    FROM channels c JOIN channel_members cm ON cm.channel_id=c.id AND cm.user_id=$1
    -- A message request to the caller is counted in its own tab (#563).
    WHERE c.kind='dm' AND (c.dm_request_by IS NULL OR c.dm_request_by=$1)
), mutes AS (
    SELECT v.channel_id,
      cs.level AS channel_level, ss.level AS server_level,
      (cs.muted AND (cs.muted_until IS NULL OR cs.muted_until>now())) IS TRUE AS channel_muted,
      (ss.muted AND (ss.muted_until IS NULL OR ss.muted_until>now())) IS TRUE AS server_muted,
      cs.muted_until AS channel_until, ss.muted_until AS server_until,
      sd.default_notify_level AS server_default,
      ss.suppress_everyone IS TRUE AS suppress_everyone
    FROM visible v
    LEFT JOIN servers sd ON sd.id=v.server_id
    LEFT JOIN notification_settings cs ON cs.user_id=$1 AND cs.scope_kind='channel' AND cs.scope_id=v.channel_id
    LEFT JOIN notification_settings ss ON ss.user_id=$1 AND ss.scope_kind='server' AND ss.scope_id=v.server_id
) SELECT v.channel_id, v.server_id, r.message_id AS read_message_id, r.message_at AS read_at,
    r.created_order AS read_order, v.joined_at AS membership_at,
    -- A sender-only message (#619) is its author's alone, here and below.
    (SELECT max(m.created_order) FROM messages m WHERE m.channel_id=v.channel_id
      AND (NOT m.sender_only OR m.author_id=$1)) AS latest_order,
    -- Without a read position since joining, everything since joining is
    -- unread: that range is walked by time, so a quiet channel costs one
    -- index probe instead of its whole history (issue #277). With one, by
    -- order from it. The ORDER BY keeps the planner on those indexes.
    CASE WHEN r.created_order IS NULL OR r.message_at<v.joined_at THEN
      (SELECT count(*) FROM (SELECT 1 FROM messages m WHERE m.channel_id=v.channel_id AND m.author_id<>$1
        AND NOT m.sender_only AND m.created_at>=v.joined_at AND (r.created_order IS NULL OR m.created_order>r.created_order)
        ORDER BY m.created_at DESC LIMIT 100) bounded)
    ELSE
      (SELECT count(*) FROM (SELECT 1 FROM messages m WHERE m.channel_id=v.channel_id AND m.author_id<>$1
        AND NOT m.sender_only AND m.created_at>=v.joined_at AND m.created_order>r.created_order
        ORDER BY m.created_order DESC LIMIT 100) bounded)
    END AS unread_count,
    -- Under a server setting that ignores crowds (GEL-207) the same bounded
    -- scan finds the rows; only those that name the user personally count.
    CASE WHEN r.created_order IS NULL OR r.message_at<v.joined_at THEN
      (SELECT count(*) FROM (SELECT m.mentions, m.mentions_everyone, m.content, m.mention_roles, m.reply_to FROM messages m
        WHERE m.channel_id=v.channel_id AND (m.mentions_everyone OR m.mentions<>'{}') AND m.author_id<>$1
        AND NOT m.sender_only
        AND NOT EXISTS (SELECT 1 FROM user_blocks b WHERE b.blocker_id=$1 AND b.blocked_id=m.author_id)
        AND m.created_at>=v.joined_at AND (r.created_order IS NULL OR m.created_order>r.created_order)
        ORDER BY m.created_at DESC LIMIT 1000) recent
        WHERE ($1=ANY(recent.mentions) OR recent.mentions_everyone) AND (NOT n.suppress_everyone
          OR ($1=ANY(recent.mentions) AND names_personally(recent.content, recent.mention_roles, recent.reply_to, $1))))
    ELSE
      (SELECT count(*) FROM (SELECT m.mentions, m.mentions_everyone, m.content, m.mention_roles, m.reply_to FROM messages m
        WHERE m.channel_id=v.channel_id AND (m.mentions_everyone OR m.mentions<>'{}') AND m.author_id<>$1
        AND NOT m.sender_only
        AND NOT EXISTS (SELECT 1 FROM user_blocks b WHERE b.blocker_id=$1 AND b.blocked_id=m.author_id)
        AND m.created_at>=v.joined_at AND m.created_order>r.created_order
        ORDER BY m.created_order DESC LIMIT 1000) recent
        WHERE ($1=ANY(recent.mentions) OR recent.mentions_everyone) AND (NOT n.suppress_everyone
          OR ($1=ANY(recent.mentions) AND names_personally(recent.content, recent.mention_roles, recent.reply_to, $1))))
    END AS mention_count,
    COALESCE(n.channel_level, n.server_level, n.server_default, 'all') AS level,
    (n.channel_muted OR n.server_muted) AS muted,
    CASE WHEN (n.channel_muted AND n.channel_until IS NULL) OR (n.server_muted AND n.server_until IS NULL)
      THEN NULL
      ELSE GREATEST(CASE WHEN n.channel_muted THEN n.channel_until END,
                    CASE WHEN n.server_muted THEN n.server_until END)
    END AS muted_until,
    n.suppress_everyone
  FROM visible v JOIN mutes n ON n.channel_id=v.channel_id
  LEFT JOIN channel_read_state r ON r.user_id=$1 AND r.channel_id=v.channel_id
    AND r.membership_at=v.joined_at
  WHERE ($2::uuid IS NULL OR v.channel_id=$2) AND ($3::uuid[] IS NULL OR v.channel_id=ANY($3))";

async fn unread(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    Ok(Json(
        sqlx::query_as(UNREAD)
            .bind(user.id)
            .bind(None::<Uuid>)
            .bind(None::<Vec<Uuid>>)
            .fetch_all(&state.db)
            .await?,
    ))
}

#[derive(Deserialize)]
struct ReadBody {
    /// Absent: up to the newest message ("Als gelesen markieren").
    #[serde(default)]
    message_id: Option<Uuid>,
}

/// The newest message of a conversation since joining. Walking the order
/// index back from the newest finds it at once when there is one, but in a
/// channel quiet since then it would pass the whole history to find none
/// (issue #277): the time index answers first whether there is any.
const NEWEST_SINCE: &str = "SELECT id,created_at,created_order FROM messages \
    WHERE channel_id=$1 AND created_at>=$2 AND (NOT sender_only OR author_id=$3) \
      AND EXISTS (SELECT 1 FROM messages q WHERE q.channel_id=$1 AND q.created_at>=$2) \
    ORDER BY created_order DESC LIMIT 1";

async fn mark_read(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(channel_id): Id,
    Body(body): Body<ReadBody>,
) -> Result<Json<ReadState>, ApiError> {
    let user = &session.user;
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    let mut tx = state.db.begin().await?;
    if let super::MessagingChannel::Server { member, .. } = &access {
        membership::lock_server_conn(&mut tx, member.server.id, false).await?;
    }
    delivery::lock_channel(&mut tx, channel_id).await?;
    let channel = crate::servers::channel::get(&mut *tx, channel_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let joined_at: DateTime<Utc> = if channel.kind == ChannelKind::Dm {
        sqlx::query_scalar(
            "SELECT joined_at FROM channel_members WHERE channel_id=$1 AND user_id=$2 FOR SHARE",
        )
        .bind(channel_id)
        .bind(user.id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?
    } else {
        // A text channel, or a voice channel's chat.
        sqlx::query_scalar(
            "SELECT joined_at FROM server_members WHERE server_id=$1 AND user_id=$2 FOR SHARE",
        )
        .bind(channel.server_id)
        .bind(user.id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?
    };
    let newest: Option<(Uuid, DateTime<Utc>, i64)> = match body.message_id {
        Some(id) => Some(
            sqlx::query_as(
                "SELECT id,created_at,created_order FROM messages WHERE id=$1 AND channel_id=$2",
            )
            .bind(id)
            .bind(channel_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::NotFound)?,
        ),
        None => {
            sqlx::query_as(NEWEST_SINCE)
                .bind(channel_id)
                .bind(joined_at)
                .bind(user.id)
                .fetch_optional(&mut *tx)
                .await?
        }
    };
    // Nothing to read in an empty conversation.
    let Some((message_id, at, created_order)) = newest else {
        let row: ReadState = sqlx::query_as(UNREAD)
            .bind(user.id)
            .bind(channel_id)
            .bind(None::<Vec<Uuid>>)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(Json(row));
    };
    let moved = sqlx::query("INSERT INTO channel_read_state (user_id,channel_id,membership_at,message_at,message_id,created_order)
        VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (user_id,channel_id) DO UPDATE
        SET membership_at=EXCLUDED.membership_at,message_at=EXCLUDED.message_at,message_id=EXCLUDED.message_id,created_order=EXCLUDED.created_order
        WHERE channel_read_state.membership_at<>EXCLUDED.membership_at
           OR channel_read_state.created_order<EXCLUDED.created_order")
        .bind(user.id).bind(channel_id).bind(joined_at).bind(at).bind(message_id).bind(created_order).execute(&mut *tx).await?
        .rows_affected() > 0;
    let row: ReadState = sqlx::query_as(UNREAD)
        .bind(user.id)
        .bind(channel_id)
        .bind(None::<Vec<Uuid>>)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    if moved {
        announce_read(&state, &session, std::slice::from_ref(&row), false).await;
    }
    Ok(Json(row))
}

/// Tells the account's other sockets (other tabs, other devices). Best
/// effort: one that misses it catches up with its next unread snapshot.
/// `rewound`: the positions may lie behind the ones the sockets hold.
/// Otherwise they moved forward, and the account's other devices close
/// the notifications of what was read, also with the app closed (GEL-239).
async fn announce_read(
    state: &AppState,
    session: &CurrentSession,
    rows: &[ReadState],
    rewound: bool,
) {
    if rows.is_empty() {
        return;
    }
    let user = session.user.id;
    if !rewound {
        let reads = rows
            .iter()
            .filter_map(|row| {
                Some(push::Read {
                    channel: row.channel_id,
                    server: row.server_id,
                    message: row.read_message_id?,
                    at: row.read_at?,
                    order: row.read_order?,
                })
            })
            .collect();
        push::withdraw(state, user, &session.hash, reads);
    }
    let frame = UserFrame::Read {
        d: rows
            .iter()
            .map(|row| ReadSync {
                channel_id: row.channel_id,
                server_id: row.server_id,
                read_message_id: row.read_message_id,
                read_at: row.read_at,
                read_order: row.read_order,
                membership_at: row.membership_at,
                latest_order: row.latest_order,
                unread_count: row.unread_count,
                mention_count: row.mention_count,
                rewound,
            })
            .collect(),
    };
    if let Err(error) = state.gateway.publish_user(user, &frame).await {
        tracing::debug!(error = error.code(), "read position not announced");
    }
}

/// Every visible conversation of `scope` read up to its newest message, in
/// one statement. Forward only, like `mark_read`: a cursor that is already
/// further (a newer mark that won the race) stays. Returns the conversations
/// whose cursor moved.
async fn read_up_to_latest(
    tx: &mut sqlx::PgConnection,
    user: Uuid,
    server: Option<Uuid>,
    dms: bool,
    servers: bool,
) -> sqlx::Result<Vec<Uuid>> {
    lock_memberships(tx, user, server, dms, servers).await?;
    sqlx::query_scalar(
        "WITH visible AS (
            SELECT c.id AS channel_id, sm.joined_at
            FROM channels c JOIN server_members sm ON sm.server_id=c.server_id AND sm.user_id=$1
            JOIN servers sb ON sb.id=c.server_id AND sb.blocked_at IS NULL
            WHERE c.kind IN ('text','voice') AND $4 AND ($2::uuid IS NULL OR c.server_id=$2)
              AND channel_visible_to(c.id, $1)
            UNION ALL
            SELECT c.id, cm.joined_at
            FROM channels c JOIN channel_members cm ON cm.channel_id=c.id AND cm.user_id=$1
            WHERE c.kind='dm' AND $3 AND $2::uuid IS NULL
        )
        INSERT INTO channel_read_state (user_id,channel_id,membership_at,message_at,message_id,created_order)
        SELECT $1, v.channel_id, v.joined_at, l.created_at, l.id, l.created_order
        FROM visible v
        -- As `NEWEST_SINCE`, per conversation.
        CROSS JOIN LATERAL (
            SELECT m.id, m.created_at, m.created_order FROM messages m
            WHERE m.channel_id=v.channel_id AND m.created_at>=v.joined_at
              AND (NOT m.sender_only OR m.author_id=$1)
              AND EXISTS (SELECT 1 FROM messages q WHERE q.channel_id=v.channel_id AND q.created_at>=v.joined_at)
            ORDER BY m.created_order DESC LIMIT 1
        ) l
        -- One lock order for every bulk read, so two at once cannot deadlock.
        ORDER BY v.channel_id
        ON CONFLICT (user_id,channel_id) DO UPDATE
        SET membership_at=EXCLUDED.membership_at,message_at=EXCLUDED.message_at,message_id=EXCLUDED.message_id,created_order=EXCLUDED.created_order
        WHERE channel_read_state.membership_at<>EXCLUDED.membership_at
           OR channel_read_state.created_order<EXCLUDED.created_order
        RETURNING channel_id",
    )
    .bind(user)
    .bind(server)
    .bind(dms)
    .bind(servers)
    .fetch_all(&mut *tx)
    .await
}

/// As for a single read: holding the memberships keeps a leave or kick
/// from landing between them and the write, so no position is written for a
/// conversation just left. Membership first, then read state, the same order
/// a leave takes. `server` narrows the servers to one and leaves out the DMs.
async fn lock_memberships(
    tx: &mut sqlx::PgConnection,
    user: Uuid,
    server: Option<Uuid>,
    dms: bool,
    servers: bool,
) -> sqlx::Result<()> {
    sqlx::query(
        "SELECT 1 FROM server_members WHERE user_id=$1 AND $3 AND ($2::uuid IS NULL OR server_id=$2) \
         ORDER BY server_id FOR SHARE",
    )
    .bind(user)
    .bind(server)
    .bind(servers)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "SELECT 1 FROM channel_members cm JOIN channels c ON c.id=cm.channel_id \
         WHERE cm.user_id=$1 AND c.kind='dm' AND $2 ORDER BY cm.channel_id FOR SHARE OF cm",
    )
    .bind(user)
    .bind(dms && server.is_none())
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Sets each conversation's position to the newest message the user can see
/// at or before the given order, backwards too (GEL-225): none there, or no
/// order, leaves it without a position, so everything since joining is
/// unread. A conversation the user does not see is skipped. Returns the
/// conversations whose position changed. The memberships must be locked.
async fn set_positions(
    tx: &mut sqlx::PgConnection,
    user: Uuid,
    channels: &[Uuid],
    orders: &[Option<i64>],
) -> sqlx::Result<Vec<Uuid>> {
    sqlx::query_scalar(
        "WITH wanted AS (
            -- The last entry for a conversation wins.
            SELECT DISTINCT ON (w.channel_id) w.channel_id, w.read_order
            FROM unnest($2::uuid[], $3::bigint[]) WITH ORDINALITY AS w(channel_id, read_order, n)
            ORDER BY w.channel_id, w.n DESC
        ), visible AS (
            SELECT c.id AS channel_id, sm.joined_at
            FROM channels c JOIN server_members sm ON sm.server_id=c.server_id AND sm.user_id=$1
            JOIN servers sb ON sb.id=c.server_id AND sb.blocked_at IS NULL
            WHERE c.kind IN ('text','voice') AND c.id=ANY($2) AND channel_visible_to(c.id, $1)
            UNION ALL
            SELECT c.id, cm.joined_at
            FROM channels c JOIN channel_members cm ON cm.channel_id=c.id AND cm.user_id=$1
            WHERE c.kind='dm' AND c.id=ANY($2)
        ), target AS (
            SELECT v.channel_id, v.joined_at, l.id, l.created_at, l.created_order
            FROM visible v JOIN wanted w ON w.channel_id=v.channel_id
            LEFT JOIN LATERAL (
                SELECT m.id, m.created_at, m.created_order FROM messages m
                WHERE m.channel_id=v.channel_id AND m.created_order<=w.read_order
                  AND (NOT m.sender_only OR m.author_id=$1)
                ORDER BY m.created_order DESC LIMIT 1
            ) l ON true
        ), cleared AS (
            -- A position of an earlier membership already counts as none.
            DELETE FROM channel_read_state r USING target t
            WHERE r.user_id=$1 AND r.channel_id=t.channel_id AND t.id IS NULL
              AND r.membership_at=t.joined_at
            RETURNING r.channel_id
        ), placed AS (
            INSERT INTO channel_read_state (user_id,channel_id,membership_at,message_at,message_id,created_order)
            SELECT $1, t.channel_id, t.joined_at, t.created_at, t.id, t.created_order
            FROM target t WHERE t.id IS NOT NULL
            -- The lock order of every bulk read.
            ORDER BY t.channel_id
            ON CONFLICT (user_id,channel_id) DO UPDATE
            SET membership_at=EXCLUDED.membership_at,message_at=EXCLUDED.message_at,message_id=EXCLUDED.message_id,created_order=EXCLUDED.created_order
            WHERE channel_read_state.membership_at<>EXCLUDED.membership_at
               OR channel_read_state.created_order<>EXCLUDED.created_order
            RETURNING channel_id
        )
        SELECT channel_id FROM cleared UNION ALL SELECT channel_id FROM placed",
    )
    .bind(user)
    .bind(channels)
    .bind(orders)
    .fetch_all(&mut *tx)
    .await
}

async fn finish_bulk_read(
    state: &AppState,
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    session: &CurrentSession,
    moved: Vec<Uuid>,
    rewound: bool,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let user = session.user.id;
    // Only the conversations that moved: the counts of the others did not.
    let changed: Vec<ReadState> = if moved.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(UNREAD)
            .bind(user)
            .bind(None::<Uuid>)
            .bind(&moved)
            .fetch_all(&mut *tx)
            .await?
    };
    tx.commit().await?;
    announce_read(state, session, &changed, rewound).await;
    Ok(Json(changed))
}

/// Each bulk read writes every conversation in scope and tells every socket
/// of the account; a click now and then is the use, a loop is not. The
/// limiter is in memory, so with several API nodes it counts per node.
fn bulk_read_limit(state: &AppState, user: Uuid) -> Result<(), ApiError> {
    state
        .limiter
        .hit(
            "read_bulk",
            &user.to_string(),
            20,
            std::time::Duration::from_secs(60),
        )
        .map_err(|retry_after| {
            state.metrics.rate_limited("read_bulk");
            ApiError::RateLimited { retry_after }
        })
}

/// "Als gelesen markieren" on a server (issue #245): its text channels and
/// the chats of its voice channels.
async fn mark_server_read(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(server_id): Id,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let user = &session.user;
    membership::load(&state.db, server_id, user.id).await?;
    bulk_read_limit(&state, user.id)?;
    let mut tx = state.db.begin().await?;
    membership::lock_server_conn(&mut tx, server_id, false).await?;
    let moved = read_up_to_latest(&mut tx, user.id, Some(server_id), false, true).await?;
    finish_bulk_read(&state, tx, &session, moved, false).await
}

#[derive(Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
enum ReadScope {
    #[default]
    All,
    Dms,
}

#[derive(Deserialize)]
struct ReadAllBody {
    #[serde(default)]
    scope: ReadScope,
}

/// Everything read, or only the direct messages.
async fn mark_all_read(
    State(state): State<AppState>,
    session: CurrentSession,
    Body(body): Body<ReadAllBody>,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let user = &session.user;
    bulk_read_limit(&state, user.id)?;
    let mut attempt = 1;
    loop {
        let mut tx = state.db.begin().await?;
        match read_up_to_latest(&mut tx, user.id, None, true, body.scope == ReadScope::All).await {
            Ok(moved) => return finish_bulk_read(&state, tx, &session, moved, false).await,
            Err(err) if attempt < READ_ALL_ATTEMPTS && raced(&err) => {
                tracing::debug!(attempt, error = %err, "read-all raced a delete, again");
                attempt += 1;
            }
            Err(err) => return Err(err.into()),
        }
    }
}

#[derive(Deserialize)]
struct UnreadBody {
    message_id: Uuid,
}

/// "Als ungelesen markieren" (GEL-225): the position goes back to just
/// before `message_id`, so it and everything after count as unread again.
async fn mark_unread(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(channel_id): Id,
    Body(body): Body<UnreadBody>,
) -> Result<Json<ReadState>, ApiError> {
    let user = &session.user;
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    let server = match &access {
        super::MessagingChannel::Server { member, .. } => Some(member.server.id),
        super::MessagingChannel::Dm { .. } => None,
    };
    let mut tx = state.db.begin().await?;
    if let Some(server) = server {
        membership::lock_server_conn(&mut tx, server, false).await?;
    }
    lock_memberships(&mut tx, user.id, server, server.is_none(), server.is_some()).await?;
    let order: i64 = sqlx::query_scalar(
        "SELECT created_order FROM messages WHERE id=$1 AND channel_id=$2 \
           AND (NOT sender_only OR author_id=$3)",
    )
    .bind(body.message_id)
    .bind(channel_id)
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    let moved = set_positions(&mut tx, user.id, &[channel_id], &[Some(order - 1)]).await?;
    let row: ReadState = sqlx::query_as(UNREAD)
        .bind(user.id)
        .bind(channel_id)
        .bind(None::<Vec<Uuid>>)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    if !moved.is_empty() {
        announce_read(&state, &session, std::slice::from_ref(&row), true).await;
    }
    Ok(Json(row))
}

/// Most positions one restore sets: an undo of everything read covers every
/// conversation that had something unread.
const RESTORE_MAX: usize = 500;

#[derive(Deserialize)]
struct RestoreBody {
    positions: Vec<RestorePosition>,
}

#[derive(Deserialize)]
struct RestorePosition {
    channel_id: Uuid,
    /// The position to go back to; none: no position.
    read_order: Option<i64>,
}

/// "Rückgängig" after marking read (GEL-225): the positions as they were,
/// backwards. Returns the rows that changed.
async fn restore_read(
    State(state): State<AppState>,
    session: CurrentSession,
    Body(body): Body<RestoreBody>,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let user = &session.user;
    if body.positions.len() > RESTORE_MAX {
        let mut fields = FieldErrors::new();
        fields.insert("positions", "too_many");
        return Err(ApiError::Validation(fields));
    }
    if body.positions.is_empty() {
        return Ok(Json(Vec::new()));
    }
    bulk_read_limit(&state, user.id)?;
    let (channels, orders): (Vec<Uuid>, Vec<Option<i64>>) = body
        .positions
        .iter()
        .map(|p| (p.channel_id, p.read_order))
        .unzip();
    let mut attempt = 1;
    loop {
        let mut tx = state.db.begin().await?;
        let set = async {
            lock_memberships(&mut tx, user.id, None, true, true).await?;
            set_positions(&mut tx, user.id, &channels, &orders).await
        }
        .await;
        match set {
            Ok(moved) => return finish_bulk_read(&state, tx, &session, moved, true).await,
            Err(err) if attempt < READ_ALL_ATTEMPTS && raced(&err) => {
                tracing::debug!(attempt, error = %err, "read restore raced a delete, again");
                attempt += 1;
            }
            Err(err) => return Err(err.into()),
        }
    }
}

/// Unlike a single server, everything read holds no server row: a channel
/// or server deleted while the upsert runs fails its foreign key (or meets
/// the delete's cascade in a deadlock). A fresh attempt no longer sees it.
const READ_ALL_ATTEMPTS: u32 = 3;

fn raced(err: &sqlx::Error) -> bool {
    // 23503 foreign_key_violation, 40P01 deadlock_detected.
    matches!(err, sqlx::Error::Database(db) if matches!(db.code().as_deref(), Some("23503" | "40P01")))
}

#[derive(Deserialize)]
struct SearchParams {
    // Optional so that a missing `q` is a field error, not axum's plain 400.
    q: Option<String>,
    before: Option<String>,
    limit: Option<i64>,
}

async fn search(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Query(params): Query<SearchParams>,
) -> Result<Json<MessagePage>, ApiError> {
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    let mut fields = FieldErrors::new();
    let q = params.q.as_deref().unwrap_or_default().trim();
    if q.is_empty() {
        fields.insert("q", "required");
    } else if q.chars().count() > 200 {
        fields.insert("q", "too_long");
    } else if q.chars().any(char::is_control) {
        // Postgres refuses NUL in text, which would answer 500.
        fields.insert("q", "invalid");
    }
    let limit = validate::limit(params.limit, &mut fields);
    let before = validate::cursor(params.before.as_deref(), "before", &mut fields);
    validate::finish(fields)?;
    let limit = limit.expect("validated limit");
    let bound = if let Some(cursor) = before {
        Some(resolve_bound(&state.db, channel_id, cursor, Bound::Before, "before").await?)
    } else {
        None
    };
    // By the text the caller reads: an author who edited a message for
    // themselves (GEL-21) finds their own text, not the one others read.
    let rows: Vec<MessageRow> = sqlx::query_as(concat!(
        "SELECT ",
        message_columns!("6"),
        " FROM messages m JOIN users u ON u.id=m.author_id
        WHERE m.channel_id=$1
          AND ((to_tsvector('simple',m.content) @@ websearch_to_tsquery('simple',$2)
                AND (m.sender_only_content IS NULL OR m.author_id<>$6))
            OR (m.sender_only_content IS NOT NULL AND m.author_id=$6
                AND to_tsvector('simple',m.sender_only_content) @@ websearch_to_tsquery('simple',$2)))
          AND ($3::timestamptz IS NULL OR (m.created_at,m.id)<($3,$4))
          AND (NOT m.sender_only OR m.author_id=$6)
          AND ",
        written_from!("7"),
        "
        ORDER BY m.created_at DESC,m.id DESC LIMIT $5"
    ))
    .bind(channel_id)
    .bind(q)
    .bind(bound.map(|b| b.0))
    .bind(bound.map(|b| b.1))
    .bind(limit + 1)
    .bind(user.id)
    .bind(access.history_from())
    .fetch_all(&state.db)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let mut messages: Vec<Message> = rows
        .into_iter()
        .take(limit as usize)
        .map(Message::from)
        .collect();
    messages.reverse();
    attachments::for_messages(&state.db, &mut messages).await?;
    super::replies::for_messages(&state.db, &mut messages, Some(access.reader(user.id))).await?;
    crate::previews::for_messages(&state.db, &mut messages).await?;
    Ok(Json(MessagePage { messages, has_more }))
}

#[derive(Serialize)]
struct MessageContext {
    target_id: Uuid,
    messages: Vec<Message>,
    before: String,
    after: String,
}

/// One bounded snapshot, independent of how far back the target is. Composite
/// cursors retain the normal history contract even when neighbouring rows vanish.
async fn context(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(channel_id, message_id): Ids,
) -> Result<Json<MessageContext>, ApiError> {
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    // Without `read_history` the target and what is around it start at the
    // caller's join (GEL-329): an older target is not found.
    let rows: Vec<MessageRow> = sqlx::query_as(concat!(
        "WITH target AS (SELECT m.created_at,m.id FROM messages m WHERE m.channel_id=$1 AND m.id=$2
            AND (NOT m.sender_only OR m.author_id=$3) AND ",
        written_from!("4"),
        "),
        selected AS (
          (SELECT m.id FROM messages m,target t WHERE m.channel_id=$1
             AND (m.created_at,m.id)<(t.created_at,t.id) AND (NOT m.sender_only OR m.author_id=$3)
             AND ",
        written_from!("4"),
        "
           ORDER BY m.created_at DESC,m.id DESC LIMIT 30)
          UNION ALL
          (SELECT m.id FROM messages m,target t WHERE m.channel_id=$1
             AND (m.created_at,m.id)>=(t.created_at,t.id) AND (NOT m.sender_only OR m.author_id=$3)
           ORDER BY m.created_at,m.id LIMIT 31)
        ) SELECT ",
        message_columns!("3"),
        " FROM selected JOIN messages m ON m.id=selected.id JOIN users u ON u.id=m.author_id
          ORDER BY m.created_at,m.id",
    ))
    .bind(channel_id)
    .bind(message_id)
    .bind(user.id)
    .bind(access.history_from())
    .fetch_all(&state.db)
    .await?;
    let mut messages: Vec<Message> = rows.into_iter().map(Message::from).collect();
    let first = messages.first().ok_or(ApiError::NotFound)?;
    let before = format!("{}|{}", first.created_at.to_rfc3339(), first.id);
    let last = messages.last().expect("nonempty snapshot");
    let after = format!("{}|{}", last.created_at.to_rfc3339(), last.id);
    attachments::for_messages(&state.db, &mut messages).await?;
    super::replies::for_messages(&state.db, &mut messages, Some(access.reader(user.id))).await?;
    crate::previews::for_messages(&state.db, &mut messages).await?;
    Ok(Json(MessageContext {
        target_id: message_id,
        messages,
        before,
        after,
    }))
}
