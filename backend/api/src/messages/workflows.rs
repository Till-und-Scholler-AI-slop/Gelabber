//! Private account read positions and the context around a message.

use std::collections::HashMap;

use axum::{
    Router,
    extract::{Query, State},
    response::Json,
    routing::{get, put},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{Connection, FromRow};
use uuid::Uuid;

use super::{Message, MessageRow, messaging_channel, written_from};
use crate::{
    attachments,
    auth::session::{CurrentSession, CurrentUser},
    error::{ApiError, FieldErrors},
    forums::posts::QUIET_DAYS,
    gateway::{
        delivery,
        protocol::{ReadSync, UserFrame},
    },
    json::Body,
    limits,
    path::{Id, Ids},
    push,
    servers::{channel, membership},
    state::AppState,
};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/messages/unread", get(unread))
        .route("/api/channels/{id}/read", put(mark_read))
        .route("/api/servers/{id}/read", put(mark_server_read))
        .route("/api/categories/{id}/read", put(mark_category_read))
        .route("/api/forums/{id}/read", put(mark_forum_read))
        .route("/api/messages/read-all", put(mark_all_read))
        .route("/api/channels/{id}/unread", put(mark_unread))
        .route("/api/messages/read-restore", put(restore_read))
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
    /// Effective notification level: the channel's, else its category's
    /// (GEL-171), else its server's, else the server's default level
    /// (GEL-203), else (a DM) `all`
    /// (`notifications/settings.rs`).
    pub(crate) level: String,
    /// A mute of the channel, its category or its server holds now.
    pub(crate) muted: bool,
    /// When the mute ends; none while muted means until turned back on.
    pub(crate) muted_until: Option<DateTime<Utc>>,
    /// The server's setting ignores `@everyone` and `@here` (GEL-207): a
    /// message counts as a mention only by `<@id>`, a role the user holds or
    /// a reply to them (`names_personally`). False for a DM.
    pub(crate) suppress_everyone: bool,
    /// The person has not confirmed the content notice of the channel or of
    /// its server (GEL-264): no preview shows what is written there.
    pub(crate) content_hidden: bool,
    /// The forum of a post (GEL-272); level and mute are the forum's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) forum_id: Option<Uuid>,
    /// A post's title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) title: Option<String>,
    /// The user follows this post: every unread reply counts as a mention.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) following: bool,
}

/// Whether message `m` counts as unread for `$1` besides who wrote it: a
/// call's line (GEL-322) only for someone it rang who did not answer.
macro_rules! counts_for {
    () => {
        "(m.system->>'kind' IS DISTINCT FROM 'call' OR m.system->'params'->'missed' ? $1::text)"
    };
}

/// Followed posts among an account's conversations: the ones with the latest
/// activity.
const FOLLOWED_MAX: i64 = 200;

// One statement takes a consistent snapshot of membership, cursors and rows.
// The chats of voice channels count like text channels (GEL-211). The forums
// (GEL-272) are there for their settings, and of the posts those the account
// follows ([`FOLLOWED_MAX`], `$4`) and any asked for by its id (`$2`, `$3`).
// Nothing of the server `$6`.
pub(crate) const UNREAD: &str = concat!(
    "WITH visible AS (
    SELECT c.id AS channel_id, c.id AS settings_id, c.server_id, c.category_id, sm.joined_at,
      NULL::uuid AS forum_id, NULL::text AS title, false AS following
    FROM channels c JOIN server_members sm ON sm.server_id=c.server_id AND sm.user_id=$1
    -- A blocked server's channels count as gone.
    JOIN servers sb ON sb.id=c.server_id AND sb.blocked_at IS NULL
    WHERE c.parent_id IS NULL AND c.kind IN ('text','voice','forum','media')
      AND ($2::uuid IS NULL OR c.id=$2) AND ($3::uuid[] IS NULL OR c.id=ANY($3))
      AND ($6::uuid IS NULL OR c.server_id<>$6)
      AND channel_visible_to(c.id, $1)
    UNION ALL
    SELECT c.id, f.id, c.server_id, f.category_id, sm.joined_at, f.id, c.name, pf.following IS TRUE
    FROM (SELECT $2::uuid AS id UNION SELECT unnest($3::uuid[]) UNION
          (SELECT p.channel_id FROM post_follows pf JOIN posts p ON p.channel_id=pf.post_id
           WHERE $2::uuid IS NULL AND $3::uuid[] IS NULL
             AND pf.user_id=$1 AND pf.following AND p.last_activity_at>now()-make_interval(days=>$5)
           ORDER BY p.last_activity_at DESC LIMIT $4)) asked
    JOIN channels c ON c.id=asked.id AND c.kind='post'
    JOIN channels f ON f.id=c.parent_id
    JOIN server_members sm ON sm.server_id=c.server_id AND sm.user_id=$1
    JOIN servers sb ON sb.id=c.server_id AND sb.blocked_at IS NULL
    LEFT JOIN post_follows pf ON pf.post_id=c.id AND pf.user_id=$1
    -- By the asked id, so that only the posts asked for are checked: a plan
    -- may read every post of the account's servers before this join.
    WHERE ($6::uuid IS NULL OR c.server_id<>$6) AND channel_visible_to(asked.id, $1)
    UNION ALL
    SELECT c.id, c.id, c.server_id, c.category_id, cm.joined_at, NULL, NULL, false
    FROM channels c JOIN channel_members cm ON cm.channel_id=c.id AND cm.user_id=$1
    -- A message request to the caller is counted in its own tab (#563),
    -- but its read position is kept like any other (GEL-318): asked for
    -- by its id ($2), it is there.
    WHERE ((c.kind='dm' AND (c.dm_request_by IS NULL OR c.dm_request_by=$1 OR c.id=$2))
       OR c.kind='group')
      AND ($2::uuid IS NULL OR c.id=$2) AND ($3::uuid[] IS NULL OR c.id=ANY($3))
), mutes AS (
    SELECT v.channel_id,
      cs.level AS channel_level, gs.level AS category_level, ss.level AS server_level,
      (cs.muted AND (cs.muted_until IS NULL OR cs.muted_until>now())) IS TRUE AS channel_muted,
      ",
    crate::category_mutes!(),
    " AS category_muted,
      (ss.muted AND (ss.muted_until IS NULL OR ss.muted_until>now())) IS TRUE AS server_muted,
      cs.muted_until AS channel_until, gs.muted_until AS category_until, ss.muted_until AS server_until,
      sd.default_notify_level AS server_default,
      ss.suppress_everyone IS TRUE AS suppress_everyone
    FROM visible v
    LEFT JOIN servers sd ON sd.id=v.server_id
    LEFT JOIN notification_settings cs ON cs.user_id=$1 AND cs.scope_kind='channel' AND cs.scope_id=v.settings_id
    LEFT JOIN notification_settings gs ON gs.user_id=$1 AND gs.scope_kind='category' AND gs.scope_id=v.category_id
    LEFT JOIN notification_settings ss ON ss.user_id=$1 AND ss.scope_kind='server' AND ss.scope_id=v.server_id
) SELECT v.channel_id, v.server_id, r.message_id AS read_message_id, r.message_at AS read_at,
    r.created_order AS read_order, v.joined_at AS membership_at,
    -- A sender-only message (#619) is its author's alone, here and below.
    (SELECT max(m.created_order) FROM messages m WHERE m.channel_id=v.channel_id
      AND (NOT m.sender_only OR m.author_id=$1)) AS latest_order,
    -- Without a read position since joining, everything since joining is
    -- unread: that range is walked by time, so a quiet channel costs one
    -- index probe instead of its whole history (issue #277). With one, by
    -- order from it.
    -- Three spellings keep the planner on those indexes, whatever it takes
    -- the channel's size for: it plans `LIMIT (SELECT n)` for a part of the
    -- rows, so reading them all to sort them looks dear; `ANY(ARRAY[…])`
    -- with the channel first in the ORDER BY rules out the time index of
    -- the whole instance, which a quiet channel would walk in vain.
    CASE WHEN r.created_order IS NULL OR r.message_at<v.joined_at THEN
      (SELECT count(*) FROM (SELECT 1 FROM messages m WHERE m.channel_id=ANY(ARRAY[v.channel_id]) AND m.author_id<>$1
        AND NOT m.sender_only AND ",
    counts_for!(),
    " AND m.created_at>=v.joined_at AND (r.created_order IS NULL OR m.created_order>r.created_order)
        ORDER BY m.channel_id, m.created_at DESC LIMIT (SELECT 100)) bounded)
    ELSE
      (SELECT count(*) FROM (SELECT 1 FROM messages m WHERE m.channel_id=v.channel_id AND m.author_id<>$1
        AND NOT m.sender_only AND ",
    counts_for!(),
    " AND m.created_at>=v.joined_at AND m.created_order>r.created_order
        ORDER BY m.created_order DESC LIMIT (SELECT 100)) bounded)
    END AS unread_count,
    -- In a followed post every message of a person counts as an answer to the
    -- user would,
    -- up to the same bound as above. Elsewhere, under a server setting that
    -- ignores crowds (GEL-207), the same bounded scan finds the rows; only
    -- those that name the user personally count.
    CASE WHEN v.following THEN
      (SELECT count(*) FROM (SELECT 1 FROM messages m WHERE m.channel_id=v.channel_id AND m.author_id<>$1 AND m.system IS NULL
        AND NOT EXISTS (SELECT 1 FROM user_blocks b WHERE b.blocker_id=$1 AND b.blocked_id=m.author_id)
        AND m.created_at>=v.joined_at AND (r.created_order IS NULL OR m.created_order>r.created_order)
        ORDER BY m.created_order DESC LIMIT (SELECT 100)) bounded)
    WHEN r.created_order IS NULL OR r.message_at<v.joined_at THEN
      (SELECT count(*) FROM (SELECT m.mentions, m.mentions_everyone, m.content, m.mention_roles, m.reply_to FROM messages m
        WHERE m.channel_id=ANY(ARRAY[v.channel_id]) AND (m.mentions_everyone OR m.mentions<>'{}') AND m.author_id<>$1
        AND NOT m.sender_only
        AND NOT EXISTS (SELECT 1 FROM user_blocks b WHERE b.blocker_id=$1 AND b.blocked_id=m.author_id)
        AND m.created_at>=v.joined_at AND (r.created_order IS NULL OR m.created_order>r.created_order)
        ORDER BY m.channel_id, m.created_at DESC LIMIT (SELECT 1000)) recent
        WHERE ($1=ANY(recent.mentions) OR recent.mentions_everyone) AND (NOT n.suppress_everyone
          OR ($1=ANY(recent.mentions) AND names_personally(recent.content, recent.mention_roles, recent.reply_to, $1))))
    ELSE
      (SELECT count(*) FROM (SELECT m.mentions, m.mentions_everyone, m.content, m.mention_roles, m.reply_to FROM messages m
        WHERE m.channel_id=v.channel_id AND (m.mentions_everyone OR m.mentions<>'{}') AND m.author_id<>$1
        AND NOT m.sender_only
        AND NOT EXISTS (SELECT 1 FROM user_blocks b WHERE b.blocker_id=$1 AND b.blocked_id=m.author_id)
        AND m.created_at>=v.joined_at AND m.created_order>r.created_order
        ORDER BY m.created_order DESC LIMIT (SELECT 1000)) recent
        WHERE ($1=ANY(recent.mentions) OR recent.mentions_everyone) AND (NOT n.suppress_everyone
          OR ($1=ANY(recent.mentions) AND names_personally(recent.content, recent.mention_roles, recent.reply_to, $1))))
    END AS mention_count,
    COALESCE(n.channel_level, n.category_level, n.server_level, n.server_default, 'all') AS level,
    (n.channel_muted OR n.category_muted OR n.server_muted) AS muted,
    CASE WHEN (n.channel_muted AND n.channel_until IS NULL) OR (n.category_muted AND n.category_until IS NULL)
        OR (n.server_muted AND n.server_until IS NULL)
      THEN NULL
      ELSE GREATEST(CASE WHEN n.channel_muted THEN n.channel_until END,
                    CASE WHEN n.category_muted THEN n.category_until END,
                    CASE WHEN n.server_muted THEN n.server_until END)
    END AS muted_until,
    n.suppress_everyone, v.forum_id, v.title, v.following,
    content_hidden_from(v.channel_id, $1) AS content_hidden
  FROM visible v JOIN mutes n ON n.channel_id=v.channel_id
  LEFT JOIN channel_read_state r ON r.user_id=$1 AND r.channel_id=v.channel_id
    AND r.membership_at=v.joined_at"
);

/// Whose [`UNREAD`] rows, of which conversations, without those of which
/// server.
fn read_states<'q>(
    user: Uuid,
    channel: Option<Uuid>,
    channels: Option<&'q [Uuid]>,
    except_server: Option<Uuid>,
) -> sqlx::query::QueryAs<'q, sqlx::Postgres, ReadState, sqlx::postgres::PgArguments> {
    sqlx::query_as(UNREAD)
        .bind(user)
        .bind(channel)
        .bind(channels)
        .bind(FOLLOWED_MAX)
        .bind(QUIET_DAYS as i32)
        .bind(except_server)
}

/// Most conversations one read names; a client with more reads them all.
const UNREAD_CHANNELS_MAX: usize = 50;

#[derive(Deserialize)]
struct UnreadParams {
    /// Only the rows of these conversations, ids separated by commas. One the
    /// caller cannot see, or that does not exist, has no row in the answer.
    channels: Option<String>,
    /// Not the rows of this server: a client that gets all its events reads
    /// the others alone.
    except_server: Option<Uuid>,
}

impl UnreadParams {
    fn channels(&self) -> Result<Option<Vec<Uuid>>, ApiError> {
        let Some(raw) = &self.channels else {
            return Ok(None);
        };
        let invalid = |code| {
            let mut fields = FieldErrors::new();
            fields.insert("channels", code);
            ApiError::Validation(fields)
        };
        let ids: Vec<&str> = raw.split(',').take(UNREAD_CHANNELS_MAX + 1).collect();
        if ids.len() > UNREAD_CHANNELS_MAX {
            return Err(invalid("too_many"));
        }
        ids.into_iter()
            .map(|id| Uuid::parse_str(id).map_err(|_| invalid("invalid")))
            .collect::<Result<_, _>>()
            .map(Some)
    }
}

async fn unread(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Query(params): Query<UnreadParams>,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let channels = params.channels()?;
    Ok(Json(
        read_states(user.id, None, channels.as_deref(), params.except_server)
            .fetch_all(&state.db)
            .await?,
    ))
}

/// The unread messages of `user` in each of `channels`.
pub(crate) async fn unread_counts(
    db: &sqlx::PgPool,
    user: Uuid,
    channels: &[Uuid],
) -> Result<HashMap<Uuid, i64>, ApiError> {
    if channels.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(read_states(user, None, Some(channels), None)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|row| (row.channel_id, row.unread_count))
        .collect())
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
    Ok(Json(
        read(&state, &session, channel_id, body.message_id).await?,
    ))
}

/// Reads `channel_id` up to its newest message, as "Als gelesen markieren"
/// does: closing a DM (GEL-282).
pub(crate) async fn read_latest(
    state: &AppState,
    session: &CurrentSession,
    channel_id: Uuid,
) -> Result<(), ApiError> {
    read(state, session, channel_id, None).await.map(drop)
}

/// Moves the read position of `channel_id` forward to `message_id`, or the
/// newest message, and tells the account's other sockets.
async fn read(
    state: &AppState,
    session: &CurrentSession,
    channel_id: Uuid,
    message_id: Option<Uuid>,
) -> Result<ReadState, ApiError> {
    let user = &session.user;
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    let mut conn = state.db.acquire().await?;
    let mut tx = conn.begin().await?;
    if let super::MessagingChannel::Server { member, .. } = &access {
        // Not the channel lock: writers draw `created_order` under it and hold
        // it until they commit, so nothing uncommitted lies below a message
        // that is visible here. The upsert's row lock orders the account's
        // own reads.
        membership::lock_server_conn(&mut tx, member.server.id, false).await?;
    } else {
        // A deleted DM goes channel first, then memberships: without this
        // lock that deadlocks with the membership held below.
        delivery::lock_channel(&mut tx, channel_id).await?;
    }
    let channel = crate::servers::channel::get(&mut *tx, channel_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let joined_at: DateTime<Utc> = if channel.kind.is_conversation() {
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
    let newest: Option<(Uuid, DateTime<Utc>, i64)> = match message_id {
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
        let row = read_states(user.id, Some(channel_id), None, None)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::NotFound)?;
        tx.commit().await?;
        return Ok(row);
    };
    let moved = sqlx::query("INSERT INTO channel_read_state (user_id,channel_id,membership_at,message_at,message_id,created_order)
        VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (user_id,channel_id) DO UPDATE
        SET membership_at=EXCLUDED.membership_at,message_at=EXCLUDED.message_at,message_id=EXCLUDED.message_id,created_order=EXCLUDED.created_order
        WHERE channel_read_state.membership_at<>EXCLUDED.membership_at
           OR channel_read_state.created_order<EXCLUDED.created_order")
        .bind(user.id).bind(channel_id).bind(joined_at).bind(at).bind(message_id).bind(created_order).execute(&mut *tx).await
        // A post is deleted without the server's row ([`raced`]).
        .map_err(|err| match raced(&err) {
            true => ApiError::NotFound,
            false => err.into(),
        })?
        .rows_affected() > 0;
    let mut row = read_states(user.id, Some(channel_id), None, None)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    // A message committed while the counts ran may reach the account's
    // devices first. "Nothing unread" would then close its notification, so
    // it is counted before anyone hears that.
    for _ in 1..READ_ATTEMPTS {
        if row.unread_count > 0 || !written_since(&mut conn, user.id, &row).await? {
            break;
        }
        match read_states(user.id, Some(channel_id), None, None)
            .fetch_optional(&mut *conn)
            .await?
        {
            Some(counted) => row = counted,
            None => break,
        }
    }
    drop(conn);
    if moved {
        announce_read(state, session, std::slice::from_ref(&row), false).await;
    }
    Ok(row)
}

/// Whether someone else wrote in the conversation after `row` was counted.
/// The order keeps the planner on the index both conditions bound.
async fn written_since(
    db: &mut sqlx::PgConnection,
    user: Uuid,
    row: &ReadState,
) -> sqlx::Result<bool> {
    let newer: Option<i64> = sqlx::query_scalar(
        "SELECT created_order FROM messages WHERE channel_id=$1 AND created_order>$2 \
           AND author_id<>$3 AND NOT sender_only ORDER BY created_order DESC LIMIT 1",
    )
    .bind(row.channel_id)
    .bind(row.latest_order.unwrap_or(0))
    .bind(user)
    .fetch_optional(db)
    .await?;
    Ok(newer.is_some())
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
    let sync = |row: &ReadState| ReadSync {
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
    };
    // Clients count only the posts the account follows (GEL-272).
    let told: Vec<ReadSync> = rows
        .iter()
        .filter(|r| r.following || r.forum_id.is_none())
        .map(sync)
        .collect();
    if told.is_empty() {
        return;
    }
    let frame = UserFrame::Read { d: told };
    if let Err(error) = state.gateway.publish_user(user, &frame).await {
        tracing::debug!(error = error.code(), "read position not announced");
    }
}

/// The conversations a bulk read covers.
#[derive(Clone, Copy)]
enum Scope {
    /// Every one, or only the DMs and groups.
    All {
        servers: bool,
    },
    Server(Uuid),
    Category {
        server: Uuid,
        category: Uuid,
    },
    /// The followed posts of one forum (GEL-272).
    Forum {
        server: Uuid,
        forum: Uuid,
    },
}

impl Scope {
    /// The one server it is in.
    fn server(self) -> Option<Uuid> {
        match self {
            Self::All { .. } => None,
            Self::Server(server) | Self::Category { server, .. } | Self::Forum { server, .. } => {
                Some(server)
            }
        }
    }
}

/// Every visible conversation of `scope` read up to its newest message, in
/// one statement; of a forum's posts the followed ones, as only those count
/// as unread. Forward only, like `mark_read`: a cursor that is already
/// further (a newer mark that won the race) stays. Returns the conversations
/// whose cursor moved.
async fn read_up_to_latest(
    tx: &mut sqlx::PgConnection,
    user: Uuid,
    scope: Scope,
) -> sqlx::Result<Vec<Uuid>> {
    let (server, category, forum, dms, servers) = match scope {
        Scope::All { servers } => (None, None, None, true, servers),
        Scope::Server(server) => (Some(server), None, None, false, true),
        Scope::Category { server, category } => (Some(server), Some(category), None, false, true),
        Scope::Forum { server, forum } => (Some(server), None, Some(forum), false, true),
    };
    lock_memberships(tx, user, server, dms, servers).await?;
    sqlx::query_scalar(
        "WITH visible AS (
            SELECT c.id AS channel_id, sm.joined_at
            FROM channels c JOIN server_members sm ON sm.server_id=c.server_id AND sm.user_id=$1
            JOIN servers sb ON sb.id=c.server_id AND sb.blocked_at IS NULL
            WHERE c.parent_id IS NULL AND c.kind IN ('text','voice') AND $4 AND $6::uuid IS NULL
              AND ($2::uuid IS NULL OR c.server_id=$2)
              AND ($5::uuid IS NULL OR c.category_id=$5) AND channel_visible_to(c.id, $1)
            UNION ALL
            SELECT c.id, sm.joined_at
            FROM post_follows pf JOIN channels c ON c.id=pf.post_id JOIN channels f ON f.id=c.parent_id
            JOIN server_members sm ON sm.server_id=c.server_id AND sm.user_id=$1
            JOIN servers sb ON sb.id=c.server_id AND sb.blocked_at IS NULL
            WHERE pf.user_id=$1 AND pf.following AND $4 AND ($6 IS NULL OR f.id=$6)
              AND ($2 IS NULL OR c.server_id=$2)
              AND ($5 IS NULL OR f.category_id=$5) AND channel_visible_to(c.id, $1)
            UNION ALL
            SELECT c.id, cm.joined_at
            FROM channels c JOIN channel_members cm ON cm.channel_id=c.id AND cm.user_id=$1
            WHERE c.kind IN ('dm','group') AND $3 AND $2::uuid IS NULL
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
    .bind(category)
    .bind(forum)
    .fetch_all(&mut *tx)
    .await
}

/// As for a single read: holding the memberships keeps a leave or kick
/// from landing between them and the write, so no position is written for a
/// conversation just left. Membership first, then read state, the same order
/// a leave takes. `server` narrows the servers to one and leaves out the DMs
/// and groups.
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
         WHERE cm.user_id=$1 AND c.kind IN ('dm','group') AND $2 ORDER BY cm.channel_id \
         FOR SHARE OF cm",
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
            WHERE c.kind IN ('text','voice','post') AND c.id=ANY($2) AND channel_visible_to(c.id, $1)
            UNION ALL
            SELECT c.id, cm.joined_at
            FROM channels c JOIN channel_members cm ON cm.channel_id=c.id AND cm.user_id=$1
            WHERE c.kind IN ('dm','group') AND c.id=ANY($2)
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
        // `moved` holds a group only where the client may hear of it.
        read_states(user, None, Some(&moved), None)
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
    limits::account_hit(state, "read_bulk", user, 20, limits::MINUTE)
}

/// "Als gelesen markieren" on a server (issue #245): its text channels, the
/// chats of its voice channels and the posts the member follows.
async fn mark_server_read(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(server_id): Id,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let user = &session.user;
    membership::load(&state.db, server_id, user.id).await?;
    bulk_read_limit(&state, user.id)?;
    read_scope(&state, &session, Scope::Server(server_id)).await
}

/// "Als gelesen markieren" on a forum: the posts the member follows.
async fn mark_forum_read(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(forum): Id,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let user = &session.user;
    let (member, channel) = channel::channel_for(&state.db, forum, user.id).await?;
    if !channel.kind.holds_posts() {
        return Err(ApiError::NotFound);
    }
    bulk_read_limit(&state, user.id)?;
    let server = member.server.id;
    read_scope(&state, &session, Scope::Forum { server, forum }).await
}

/// "Als gelesen markieren" on a category (GEL-171): its channels the member
/// sees.
async fn mark_category_read(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(category_id): Id,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let user = &session.user;
    let (member, _) = channel::visible_category(&state.db, category_id, user.id).await?;
    bulk_read_limit(&state, user.id)?;
    let server = member.server.id;
    let scope = Scope::Category {
        server,
        category: category_id,
    };
    read_scope(&state, &session, scope).await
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

/// Everything read, or only the direct messages, groups among them.
async fn mark_all_read(
    State(state): State<AppState>,
    session: CurrentSession,
    Body(body): Body<ReadAllBody>,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let user = &session.user;
    bulk_read_limit(&state, user.id)?;
    let scope = Scope::All {
        servers: body.scope == ReadScope::All,
    };
    read_scope(&state, &session, scope).await
}

/// Reads everything in `scope`, again when it met a delete.
async fn read_scope(
    state: &AppState,
    session: &CurrentSession,
    scope: Scope,
) -> Result<Json<Vec<ReadState>>, ApiError> {
    let mut attempt = 1;
    loop {
        let mut tx = state.db.begin().await?;
        if let Some(server) = scope.server() {
            membership::lock_server_conn(&mut tx, server, false).await?;
        }
        match read_up_to_latest(&mut tx, session.user.id, scope).await {
            Ok(moved) => return finish_bulk_read(state, tx, session, moved, false).await,
            Err(err) if attempt < READ_ATTEMPTS && raced(&err) => {
                tracing::debug!(attempt, error = %err, "bulk read raced a delete, again");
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
    let server = messaging_channel(&state.db, channel_id, user.id)
        .await?
        .server_id();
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
    let moved = set_positions(&mut tx, user.id, &[channel_id], &[Some(order - 1)])
        .await
        .map_err(|err| match raced(&err) {
            true => ApiError::NotFound,
            false => err.into(),
        })?;
    let row = read_states(user.id, Some(channel_id), None, None)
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
            Err(err) if attempt < READ_ATTEMPTS && raced(&err) => {
                tracing::debug!(attempt, error = %err, "read restore raced a delete, again");
                attempt += 1;
            }
            Err(err) => return Err(err.into()),
        }
    }
}

/// A post is deleted without the server's row, and reading everything does
/// not hold that row either: a channel deleted while the upsert runs fails
/// its foreign key (or meets the delete's cascade in a deadlock). A fresh
/// attempt no longer sees it.
const READ_ATTEMPTS: u32 = 3;

fn raced(err: &sqlx::Error) -> bool {
    // 23503 foreign_key_violation, 40P01 deadlock_detected.
    matches!(err, sqlx::Error::Database(db) if matches!(db.code().as_deref(), Some("23503" | "40P01")))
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
    // The subqueries bound the index of the channel; joined to `target`, the
    // comparison is only a filter and can walk every channel's messages.
    let rows: Vec<MessageRow> = sqlx::query_as(concat!(
        "WITH target AS (SELECT m.created_at,m.id FROM messages m WHERE m.channel_id=$1 AND m.id=$2
            AND (NOT m.sender_only OR m.author_id=$3) AND ",
        written_from!("4"),
        "),
        selected AS (
          (SELECT m.id FROM messages m WHERE m.channel_id=$1
             AND (m.created_at,m.id)<((SELECT created_at FROM target),(SELECT id FROM target)) AND (NOT m.sender_only OR m.author_id=$3)
             AND ",
        written_from!("4"),
        "
           ORDER BY m.created_at DESC,m.id DESC LIMIT 30)
          UNION ALL
          (SELECT m.id FROM messages m WHERE m.channel_id=$1
             AND (m.created_at,m.id)>=((SELECT created_at FROM target),(SELECT id FROM target)) AND (NOT m.sender_only OR m.author_id=$3)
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

#[cfg(test)]
mod tests {
    use sqlx::{AssertSqlSafe, PgPool};

    use super::*;

    /// The counts stop at 100, so what the snapshot reads must not grow with
    /// what was written: not with a busy channel, not with other channels'
    /// messages for a quiet one, and not with a forum's posts when one is
    /// followed. In pages, whichever plan a pooled connection holds: 170 and
    /// 730 when written, and from 2,800 to 26,000 for each way it went wrong.
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn an_unread_snapshot_reads_no_more_than_it_counts(db: PgPool) {
        let reader = Uuid::from_u128(2);
        sqlx::raw_sql(
            "INSERT INTO users (id, email, name, username)
               SELECT lpad(to_hex(n), 32, '0')::uuid, n || '@test.example', 'U' || n, 'user' || n
               FROM generate_series(1, 20) n;
             INSERT INTO servers (id, name, owner_id)
               SELECT id, 'S', id FROM users WHERE username = 'user1';
             INSERT INTO server_members (server_id, user_id, joined_at)
               SELECT s.id, u.id, now() - interval '1 day' FROM servers s, users u;
             INSERT INTO channels (server_id, name, kind)
               SELECT id, unnest(ARRAY['busy', 'quiet']), 'text' FROM servers;
             INSERT INTO channels (server_id, name, kind) SELECT id, 'forum', 'forum' FROM servers;
             INSERT INTO channels (server_id, name, kind, parent_id)
               SELECT server_id, 'post ' || n, 'post', id FROM channels, generate_series(1, 300) n
               WHERE kind = 'forum';
             INSERT INTO posts (channel_id, forum_id, author_id, created_at, last_activity_at)
               SELECT c.id, c.parent_id, s.owner_id, now(), now()
               FROM channels c JOIN servers s ON s.id = c.server_id WHERE c.kind = 'post';
             INSERT INTO post_follows (post_id, server_id, user_id, following)
               SELECT id, server_id, '00000000-0000-0000-0000-000000000002', true
               FROM channels WHERE name = 'post 7';
             INSERT INTO messages (channel_id, author_id, content, created_at)
               SELECT c.id, lpad(to_hex(1 + n % 20), 32, '0')::uuid, repeat('word ', 40),
                 now() - CASE c.name WHEN 'busy' THEN interval '1 hour' ELSE interval '2 days' END
                   + n * interval '1 millisecond'
               FROM channels c, generate_series(1, CASE c.name WHEN 'busy' THEN 20000 ELSE 200 END) n
               WHERE c.kind = 'text';
             INSERT INTO servers (name, owner_id)
               SELECT 'other', id FROM users, generate_series(1, 20);
             INSERT INTO channels (server_id, name, kind)
               SELECT id, 'text', 'text' FROM servers WHERE name = 'other';
             ANALYZE;",
        )
        .execute(&db)
        .await
        .unwrap();
        let mut conn = db.acquire().await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "PREPARE snapshot (uuid, uuid, uuid[], bigint, int, uuid) AS {UNREAD}"
        )))
        .execute(&mut *conn)
        .await
        .unwrap();
        for mode in ["force_custom_plan", "force_generic_plan"] {
            sqlx::raw_sql(AssertSqlSafe(format!("SET plan_cache_mode = {mode}")))
                .execute(&mut *conn)
                .await
                .unwrap();
            let call =
                format!("snapshot ('{reader}', NULL, NULL, {FOLLOWED_MAX}, {QUIET_DAYS}, NULL)");
            let counts: Vec<ReadState> = sqlx::query_as(AssertSqlSafe(format!("EXECUTE {call}")))
                .persistent(false)
                .fetch_all(&mut *conn)
                .await
                .unwrap();
            let mut counts: Vec<i64> = counts.iter().map(|row| row.unread_count).collect();
            counts.sort_unstable();
            assert_eq!(counts, [0, 0, 0, 100], "only the busy channel has news");
            let plan: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
                "EXPLAIN (ANALYZE, BUFFERS) EXECUTE {call}"
            )))
            .persistent(false)
            .fetch_all(&mut *conn)
            .await
            .unwrap();
            // The first line about buffers is the whole statement's.
            let pages: u64 = plan
                .iter()
                .find_map(|line| line.trim().strip_prefix("Buffers: shared "))
                .expect("the pages of the statement")
                .split(' ')
                .filter_map(|part| part.strip_prefix("hit=").or(part.strip_prefix("read=")))
                .map(|pages| pages.parse::<u64>().unwrap())
                .sum();
            assert!(pages < 1500, "{mode}: {pages} pages\n{}", plan.join("\n"));
        }
    }
}
