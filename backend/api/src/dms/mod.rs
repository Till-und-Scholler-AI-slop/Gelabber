//! `/api/dms` — 1:1 direct messages as a channel kind (issue #9).
//!
//! A DM is a `channels` row (`kind = 'dm'`) with exactly two
//! `channel_members`. Message history, send, edit, delete and the WS
//! topic are the same paths as a text channel. A group of friends
//! ([`group`], GEL-311) is listed among the DMs.
//!
//! Who may open one is the relation (#563): friends open an ordinary DM,
//! people who share a server a message request ([`request`]), anyone else
//! gets `403 dm_not_allowed` and can only send a friend request by code
//! (`crate::friends`). A pending request to join a server (GEL-146) counts
//! as a shared server for whoever answers it, who can ask the requester
//! back; not the other way round. A server whose pause of joins covers DMs (GEL-157)
//! does not count as shared: people who share only such servers get
//! `403 dms_paused`, and the sender of a request cannot write into it.
//! Someone who turned message requests off (GEL-320, `crate::privacy`)
//! gets none from a shared server: the sender hears `dm_not_allowed`, as
//! a stranger would. A DM that exists stays usable: every DM from before
//! #563 counts as accepted, removing a friend does not close one, and a
//! request stays writable when its recipient turns requests off.
//! [`Opening`] is the one decision of a new DM, which the profile's
//! `can_message` reads too.
//! Incoming requests are not in `GET /api/dms` but in
//! `GET /api/dms/requests`, answered with `accept` or `decline`.
//!
//! A block (#565, `crate::blocks`) closes every new DM path between the
//! two both ways. In a DM that exists the blocker cannot write, and the DM
//! says `blocked`; the one blocked sees nothing change and writes on, into
//! messages only they read (#619, `messages.sender_only`). The history
//! stays readable.
//!
//! Each side pins a DM to the top of their list or closes it (GEL-282),
//! the other side sees nothing of either. A closed DM keeps its history and
//! comes back with the next message the closer reads or when they open it
//! again ([`reopen`]). The account's other sockets hear of a change with
//! the `dm` frame, which makes them read the list again.
//!
//! The protocol `s` field for a DM is the channel id itself, so subscribe
//! / typing / events stay on the existing frames, and so do voice signals
//! for a call there ([`calls`], GEL-322).

use std::collections::HashMap;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{delete, get, post, put};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgExecutor, PgPool, Postgres, Transaction};
use tracing::info;
use uuid::Uuid;

use crate::auth::session::{CurrentSession, CurrentUser};
use crate::auth::user::{self, NameStyle, User};
use crate::blocks::Block;
use crate::directory::tags::ServerTag;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::{RequestEvent, RequestNotice, UserFrame};
use crate::json::Body;
use crate::messages::replies;
use crate::path::Id;
use crate::servers::channel::{Channel, ChannelKind};
use crate::state::AppState;

pub mod calls;
pub mod request;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/dms", get(list_dms).post(open_dm))
        .route("/api/dms/requests", get(list_requests))
        .route("/api/dms/groups", post(group::create))
        .route("/api/dms/{id}", get(get_dm).patch(group::rename))
        .route("/api/dms/{id}/accept", post(accept_request))
        .route("/api/dms/{id}/decline", post(decline_request))
        .route("/api/dms/{id}/pin", put(pin_dm).delete(unpin_dm))
        .route("/api/dms/{id}/close", post(close_dm))
        .route("/api/dms/{id}/call/answer", post(calls::answer))
        .route("/api/dms/{id}/members", post(group::add))
        .route("/api/dms/{id}/members/me", delete(group::leave))
}

/// An entry of the caller's list: a DM or a group. Each says which by its
/// `kind`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum Conversation {
    Dm(Box<DirectMessage>),
    Group(group::Group),
}

impl Conversation {
    fn id(&self) -> Uuid {
        match self {
            Self::Dm(dm) => dm.id,
            Self::Group(group) => group.id,
        }
    }

    fn pinned_at(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::Dm(dm) => dm.pinned_at,
            Self::Group(group) => group.pinned_at,
        }
    }

    /// When something last happened in it: its newest message, else when
    /// it began.
    fn active_at(&self) -> DateTime<Utc> {
        let (last, created_at) = match self {
            Self::Dm(dm) => (&dm.last_message, dm.created_at),
            Self::Group(group) => (&group.last_message, group.created_at),
        };
        last.as_ref().map_or(created_at, |last| last.created_at)
    }
}

/// Public DM as one of the two participants sees it. `peer` is the other
/// person — the stored channel name is empty.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DirectMessage {
    pub id: Uuid,
    pub kind: ChannelKind,
    pub created_at: DateTime<Utc>,
    pub peer: Peer,
    /// Set while the DM is a message request (#563); absent once accepted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<DmRequest>,
    /// The caller blocks the peer (#565): unblock to write.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
    /// The caller may call here (GEL-322): no request, no deleted peer and
    /// nobody they block. That the peer blocks them is not said.
    pub callable: bool,
    /// The newest message the caller can read here (GEL-279), as they read
    /// it: the list orders by it. Absent before the first one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_message: Option<LastMessage>,
    /// The caller pinned it (GEL-282): pinned DMs lead the list, the most
    /// recently pinned first. Absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<DateTime<Utc>>,
    /// When the caller closed it (GEL-282): only a DM read by id says so,
    /// the list leaves it out. `POST /api/dms` brings it back. Absent
    /// otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<DateTime<Utc>>,
}

/// A DM's newest message in the list (GEL-279).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LastMessage {
    pub id: Uuid,
    pub author_id: Uuid,
    /// One line, cut like a reply's quote ([`replies::excerpt`]): spoilers
    /// stay hidden and tokens whole. Empty for a message without text.
    pub excerpt: String,
    pub kind: LastMessageKind,
    pub created_at: DateTime<Utc>,
}

/// What a message is besides its text: each client names it in its own
/// language where there is no text.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LastMessageKind {
    Text,
    Image,
    File,
    Gif,
    Voice,
    Poll,
    Forward,
    /// A line the server wrote ([`crate::messages::system`]).
    System,
}

/// A row of `GET /api/dms/requests`: the request and what its recipient
/// needs to decide on it (GEL-318).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MessageRequest {
    #[serde(flatten)]
    pub dm: DirectMessage,
    /// The first message of the request that is still there, as the
    /// recipient reads it. Absent once every one was deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_message: Option<LastMessage>,
    /// At most [`SHARED_SERVERS_NAMED`] of the servers both are members
    /// of, by name. A server the operator blocked does not count.
    pub shared_servers: Vec<SharedServer>,
    /// How many servers both are members of, those named included.
    pub shared_server_count: usize,
}

/// How many shared servers a request names; the rest it counts.
pub const SHARED_SERVERS_NAMED: usize = 2;

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct SharedServer {
    pub id: Uuid,
    pub name: String,
}

/// A pending message request as one side sees it.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct DmRequest {
    /// The other person started it: accept or decline. Otherwise the caller
    /// is the sender, who may write `remaining` more messages.
    pub incoming: bool,
    pub remaining: i64,
}

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Peer {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// The peer deleted their account (GEL-291): `name` is empty, the DM
    /// stays readable and takes nothing new (`409 peer_deleted`). Absent
    /// otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// The peer's status text (GEL-279), not for someone the caller blocks
    /// nor when the caller reads the reduced card (`card_whole!`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub name_style: NameStyle,
    /// The emoji in front of it (GEL-111), for the same people; `null`
    /// otherwise.
    pub status_emoji: Option<String>,
    /// The frame around their avatar (GEL-335), which everyone sees.
    pub avatar_decoration: Option<String>,
    /// What the frame is drawn in; `null` too when the caller reads the
    /// reduced card.
    pub accent_color: Option<String>,
    /// The server tag they wear (GEL-98), for the same people; the messages
    /// show it.
    #[sqlx(json(nullable))]
    pub tag: Option<ServerTag>,
}

#[derive(Debug, FromRow)]
struct DmRow {
    id: Uuid,
    created_at: DateTime<Utc>,
    peer_id: Uuid,
    peer_name: String,
    peer_avatar_url: Option<String>,
    peer_deleted: bool,
    peer_status_text: Option<String>,
    #[sqlx(flatten)]
    peer_name_style: NameStyle,
    peer_status_emoji: Option<String>,
    peer_avatar_decoration: Option<String>,
    peer_accent_color: Option<String>,
    #[sqlx(json(nullable))]
    peer_tag: Option<ServerTag>,
    request_by: Option<Uuid>,
    /// Messages sent into the request, deleted ones too.
    request_sent: i16,
    blocked: bool,
    card_whole: bool,
    pinned_at: Option<DateTime<Utc>>,
    closed_at: Option<DateTime<Utc>>,
    #[sqlx(flatten)]
    last: LastRow,
}

/// [`last_message!`]: every column NULL without a message.
#[derive(Debug, FromRow)]
struct LastRow {
    last_id: Option<Uuid>,
    last_author_id: Option<Uuid>,
    last_created_at: Option<DateTime<Utc>>,
    last_content: Option<String>,
    last_system: Option<bool>,
    last_poll: Option<bool>,
    last_voice: Option<bool>,
    last_gif: Option<bool>,
    last_image: Option<bool>,
    last_file: Option<bool>,
    last_forward: Option<bool>,
}

impl LastRow {
    fn into_message(self) -> Option<LastMessage> {
        let (Some(id), Some(author_id), Some(created_at), Some(content)) = (
            self.last_id,
            self.last_author_id,
            self.last_created_at,
            self.last_content,
        ) else {
            return None;
        };
        let is = |flag: Option<bool>| flag.unwrap_or(false);
        let kind = [
            (self.last_system, LastMessageKind::System),
            (self.last_poll, LastMessageKind::Poll),
            (self.last_voice, LastMessageKind::Voice),
            (self.last_gif, LastMessageKind::Gif),
            (self.last_image, LastMessageKind::Image),
            (self.last_file, LastMessageKind::File),
            (self.last_forward, LastMessageKind::Forward),
        ]
        .into_iter()
        .find_map(|(flag, kind)| is(flag).then_some(kind))
        .unwrap_or(LastMessageKind::Text);
        let excerpt = match kind {
            LastMessageKind::Poll | LastMessageKind::System => replies::plain_excerpt(&content),
            _ => replies::excerpt(&content),
        };
        Some(LastMessage {
            id,
            author_id,
            excerpt,
            kind,
            created_at,
        })
    }
}

impl From<DmRow> for DirectMessage {
    fn from(row: DmRow) -> Self {
        Self {
            id: row.id,
            kind: ChannelKind::Dm,
            created_at: row.created_at,
            request: row.request_by.map(|by| DmRequest {
                incoming: by == row.peer_id,
                remaining: (request::MAX_MESSAGES - i64::from(row.request_sent)).max(0),
            }),
            peer: Peer {
                id: row.peer_id,
                name: row.peer_name,
                avatar_url: row.peer_avatar_url,
                deleted: row.peer_deleted,
                status_text: row
                    .peer_status_text
                    .filter(|_| !row.blocked && row.card_whole),
                name_style: row.peer_name_style,
                status_emoji: row
                    .peer_status_emoji
                    .filter(|_| !row.blocked && row.card_whole),
                avatar_decoration: row.peer_avatar_decoration,
                accent_color: row.peer_accent_color.filter(|_| row.card_whole),
                tag: row.peer_tag.filter(|_| !row.blocked && row.card_whole),
            },
            blocked: row.blocked,
            callable: row.request_by.is_none() && !row.peer_deleted && !row.blocked,
            last_message: row.last.into_message(),
            pinned_at: row.pinned_at,
            closed_at: row.closed_at,
        }
    }
}

/// `SELECT` and the columns of [`DmRow`] for DM `c` with the caller's
/// membership `me`, the peer's `p` and the peer `u`. [`last_message!`]
/// joins `last`. `$directory` is the parameter that carries
/// `AppState::directory`.
macro_rules! dm_columns {
    ($directory:literal) => {
        concat!(
            "SELECT c.id, c.created_at, \
                p.user_id AS peer_id, u.name AS peer_name, u.avatar_url AS peer_avatar_url, \
                u.deleted_at IS NOT NULL AS peer_deleted, ",
            crate::status_columns!("peer_"),
            ", ",
            crate::worn_tag!($directory),
            " AS peer_tag, u.name_font, u.name_color, \
                u.avatar_decoration AS peer_avatar_decoration, \
                u.accent_color AS peer_accent_color, \
                c.dm_request_by AS request_by, c.dm_request_sent AS request_sent, \
                EXISTS (SELECT 1 FROM user_blocks b \
                        WHERE b.blocker_id = me.user_id AND b.blocked_id = p.user_id) AS blocked, ",
            crate::card_whole!("me.user_id"),
            " AS card_whole, \
                me.pinned_at, me.closed_at, ",
            last_columns!()
        )
    };
}

/// The columns of [`LastRow`] from the message `last` joins.
macro_rules! last_columns {
    () => {
        "last.id AS last_id, last.author_id AS last_author_id, \
         last.created_at AS last_created_at, last.content AS last_content, \
         last.is_system AS last_system, last.is_poll AS last_poll, \
         last.is_voice AS last_voice, last.is_gif AS last_gif, \
         last.has_image AS last_image, last.has_file AS last_file, \
         last.is_forward AS last_forward "
    };
}

/// The newest message of DM `c` that the caller `me` reads (GEL-279), as
/// `last`.
macro_rules! last_message {
    () => {
        message_lateral!("DESC")
    };
}

/// One message of DM `c` that the caller `me` reads, as `last`: the newest
/// (`"DESC"`) or the oldest (`"ASC"`). Not one the peer keeps for
/// themselves (#619), and their own text of an edit they kept for
/// themselves (GEL-21). `$also` narrows which messages count, such as
/// those of a group since the caller joined. The index on `(channel_id,
/// created_at DESC, id DESC)` finds it from either end.
macro_rules! message_lateral {
    ($order:literal) => {
        message_lateral!($order, "")
    };
    ($order:literal, $also:literal) => {
        concat!(
            " LEFT JOIN LATERAL (\
            SELECT m.id, m.author_id, m.created_at, \
                   CASE WHEN m.author_id = me.user_id \
                        THEN COALESCE(m.sender_only_content, m.content) \
                        ELSE m.content END AS content, \
                   m.system IS NOT NULL AS is_system, \
                   EXISTS (SELECT 1 FROM polls po WHERE po.message_id = m.id) AS is_poll, \
                   EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id AND a.voice) \
                     AS is_voice, \
                   m.gif IS NOT NULL AS is_gif, \
                   EXISTS (SELECT 1 FROM attachments a \
                           WHERE a.message_id = m.id AND a.content_type LIKE 'image/%') \
                     AS has_image, \
                   EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = m.id) AS has_file, \
                   m.forward_message_id IS NOT NULL AS is_forward \
            FROM messages m \
            WHERE m.channel_id = c.id AND (NOT m.sender_only OR m.author_id = me.user_id)",
            $also,
            " ORDER BY m.created_at ",
            $order,
            ", m.id ",
            $order,
            " LIMIT 1\
         ) last ON true "
        )
    };
}

// After the SQL macros above, which it uses.
pub mod group;

#[derive(Debug, Deserialize)]
pub struct OpenDmBody {
    #[serde(default)]
    pub user_id: String,
}

/// `GET /api/dms`: pinned ones first, the most recently pinned first, then
/// by their newest message, else when they began.
async fn list_dms(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<Conversation>>, ApiError> {
    let mut list: Vec<Conversation> = load_list(&state, user.id)
        .await?
        .into_iter()
        .map(|dm| Conversation::Dm(Box::new(dm)))
        .collect();
    let groups = group::load(&state, user.id, None).await?;
    list.extend(groups.into_iter().map(Conversation::Group));
    list.sort_by(|a, b| {
        b.pinned_at()
            .cmp(&a.pinned_at())
            .then_with(|| b.active_at().cmp(&a.active_at()))
            .then_with(|| a.id().cmp(&b.id()))
    });
    Ok(Json(list))
}

async fn get_dm(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
) -> Result<Json<Conversation>, ApiError> {
    Ok(Json(load_conversation(&state, channel_id, user.id).await?))
}

/// DM or group `channel_id` as the caller sees it.
async fn load_conversation(
    state: &AppState,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<Conversation, ApiError> {
    match load_one(state, channel_id, user_id).await {
        Err(ApiError::NotFound) => Ok(Conversation::Group(
            group::load_one(state, channel_id, user_id).await?,
        )),
        dm => dm.map(|dm| Conversation::Dm(Box::new(dm))),
    }
}

/// `POST /api/dms`: the DM with `user_id`, opened if need be. An existing
/// DM is returned whatever the relation is now. A new one is an ordinary
/// DM between friends, a message request between people who share a
/// server, and refused (`403 dm_not_allowed`) otherwise.
async fn open_dm(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<OpenDmBody>,
) -> Result<Response, ApiError> {
    let mut errors = FieldErrors::new();
    let peer_id = parse_user_id(&body.user_id, &mut errors);
    crate::servers::validate::finish(errors)?;
    let peer_id = peer_id.expect("validated");
    if peer_id == user.id {
        return Err(ApiError::Validation(FieldErrors::from([(
            "user_id", "invalid",
        )])));
    }

    let peer = user::by_id(&state.db, peer_id)
        .await?
        .ok_or(ApiError::NotFound)?;

    let (mut dm, created) = open_or_create(&state, user.id, &peer).await?;
    if dm.closed_at.is_some() {
        let mut tx = state.db.begin().await?;
        crate::gateway::delivery::lock_channel(&mut tx, dm.id).await?;
        reopen(&mut tx, dm.id, Some(user.id)).await?;
        tx.commit().await?;
        dm.closed_at = None;
    }
    // Also for an empty request taken over (`take_over_empty`).
    crate::gateway::delivery::wake(&state);
    if created {
        info!(
            channel_id = %dm.id,
            user_id = %user.id,
            peer_id = %peer.id,
            request = dm.request.is_some(),
            "dm opened"
        );
        Ok((StatusCode::CREATED, Json(dm)).into_response())
    } else {
        Ok(Json(dm).into_response())
    }
}

/// `GET /api/dms/requests`: message requests to the caller that were
/// written into and are not declined, by their newest message, newest
/// first.
async fn list_requests(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<MessageRequest>>, ApiError> {
    let rows = sqlx::query_as::<_, DmRow>(concat!(
        dm_columns!("$2"),
        "FROM channel_members me \
         JOIN channels c ON c.id = me.channel_id AND c.kind = 'dm' \
         JOIN channel_members p ON p.channel_id = c.id AND p.user_id <> me.user_id \
         JOIN users u ON u.id = p.user_id",
        last_message!(),
        "WHERE me.user_id = $1 AND c.dm_request_by = p.user_id AND c.dm_declined_at IS NULL \
           AND c.dm_request_sent > 0 \
           AND NOT EXISTS (SELECT 1 FROM user_blocks b \
                           WHERE (b.blocker_id = me.user_id AND b.blocked_id = p.user_id) \
                              OR (b.blocker_id = p.user_id AND b.blocked_id = me.user_id)) \
         ORDER BY last.created_at DESC NULLS LAST, c.id"
    ))
    .bind(user.id)
    .bind(state.directory)
    .fetch_all(&state.db)
    .await?;
    let dms: Vec<DirectMessage> = rows.into_iter().map(DirectMessage::from).collect();
    if dms.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let mut firsts = first_messages(&state.db, user.id, &dms).await?;
    let mut shared = shared_servers(&state.db, user.id, &dms).await?;
    Ok(Json(
        dms.into_iter()
            .map(|dm| {
                let servers = shared.remove(&dm.peer.id).unwrap_or_default();
                MessageRequest {
                    first_message: firsts.remove(&dm.id),
                    shared_server_count: servers.len(),
                    shared_servers: servers.into_iter().take(SHARED_SERVERS_NAMED).collect(),
                    dm,
                }
            })
            .collect(),
    ))
}

#[derive(FromRow)]
struct FirstRow {
    channel_id: Uuid,
    #[sqlx(flatten)]
    last: LastRow,
}

/// The oldest message of each of `dms` that `user_id` reads, by channel.
async fn first_messages(
    db: &PgPool,
    user_id: Uuid,
    dms: &[DirectMessage],
) -> Result<HashMap<Uuid, LastMessage>, ApiError> {
    let channels: Vec<Uuid> = dms.iter().map(|dm| dm.id).collect();
    let rows = sqlx::query_as::<_, FirstRow>(concat!(
        "SELECT c.id AS channel_id, ",
        last_columns!(),
        "FROM unnest($1::uuid[]) AS c(id) CROSS JOIN (SELECT $2::uuid AS user_id) me",
        message_lateral!("ASC")
    ))
    .bind(&channels)
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| Some((row.channel_id, row.last.into_message()?)))
        .collect())
}

#[derive(FromRow)]
struct SharedRow {
    peer_id: Uuid,
    #[sqlx(flatten)]
    server: SharedServer,
}

/// The servers `user_id` shares with each peer of `dms`, by name, by peer.
/// Only servers both are members of; none the operator blocked.
async fn shared_servers(
    db: &PgPool,
    user_id: Uuid,
    dms: &[DirectMessage],
) -> Result<HashMap<Uuid, Vec<SharedServer>>, ApiError> {
    let peers: Vec<Uuid> = dms.iter().map(|dm| dm.peer.id).collect();
    let rows = sqlx::query_as::<_, SharedRow>(
        "SELECT y.user_id AS peer_id, s.id, s.name \
         FROM server_members x \
         JOIN server_members y ON y.server_id = x.server_id AND y.user_id = ANY($2) \
         JOIN servers s ON s.id = x.server_id AND s.blocked_at IS NULL \
         WHERE x.user_id = $1 \
         ORDER BY lower(s.name), s.id",
    )
    .bind(user_id)
    .bind(&peers)
    .fetch_all(db)
    .await?;
    let mut by_peer: HashMap<Uuid, Vec<SharedServer>> = HashMap::new();
    for row in rows {
        by_peer.entry(row.peer_id).or_default().push(row.server);
    }
    Ok(by_peer)
}

/// The request the caller received in DM `channel_id`, locked: `None` when
/// there is none (an ordinary DM, the caller's own request, not theirs).
async fn lock_incoming(
    tx: &mut Transaction<'_, Postgres>,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<Option<Uuid>, ApiError> {
    crate::gateway::delivery::lock_channel(&mut *tx, channel_id).await?;
    Ok(sqlx::query_scalar(
        "SELECT c.dm_request_by FROM channels c \
         JOIN channel_members me ON me.channel_id = c.id AND me.user_id = $2 \
         WHERE c.id = $1 AND c.kind = 'dm' AND c.dm_request_by IS NOT NULL \
           AND c.dm_request_by <> $2 \
         FOR UPDATE OF c",
    )
    .bind(channel_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?)
}

/// `POST /api/dms/{id}/accept`: the request becomes an ordinary DM. It does
/// not make the two friends. Also after a decline, but not across a block
/// (#565).
async fn accept_request(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
) -> Result<Json<DirectMessage>, ApiError> {
    let mut tx = state.db.begin().await?;
    let sender = lock_incoming(&mut tx, channel_id, user.id)
        .await?
        .ok_or(ApiError::NotFound)?;
    crate::blocks::between(&mut *tx, user.id, sender)
        .await?
        .refuse(ApiError::NotFound)?;
    accept_in(&mut tx, channel_id, &[user.id, sender]).await?;
    tx.commit().await?;
    crate::gateway::delivery::wake(&state);
    publish(&state, user.id, UserFrame::MessageRequests { n: None }).await;
    // The sender learns it (GEL-242).
    let notice = RequestNotice::new(
        RequestEvent::Accepted,
        crate::friends::Person::from(&user),
        Some(channel_id),
    );
    publish(
        &state,
        sender,
        UserFrame::MessageRequests { n: Some(notice) },
    )
    .await;
    crate::push::invite(
        &state,
        sender,
        &user.name,
        crate::push::Invite::MessageAccepted {
            channel: channel_id,
        },
    );
    info!(channel_id = %channel_id, user_id = %user.id, "message request accepted");
    Ok(Json(load_one(&state, channel_id, user.id).await?))
}

/// `POST /api/dms/{id}/decline`: hides the request. The sender is not told;
/// what is left of their limit is stored without a push.
async fn decline_request(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.begin().await?;
    lock_incoming(&mut tx, channel_id, user.id)
        .await?
        .ok_or(ApiError::NotFound)?;
    sqlx::query("UPDATE channels SET dm_declined_at = now() WHERE id = $1")
        .bind(channel_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    publish(&state, user.id, UserFrame::MessageRequests { n: None }).await;
    info!(channel_id = %channel_id, user_id = %user.id, "message request declined");
    Ok(StatusCode::NO_CONTENT)
}

/// Turns DM `channel_id` into an ordinary DM and tells both sides' lists
/// (`op: "dm"`). The caller holds the channel lock.
async fn accept_in(
    tx: &mut Transaction<'_, Postgres>,
    channel_id: Uuid,
    users: &[Uuid],
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE channels SET dm_request_by = NULL, dm_request_sent = 0, dm_declined_at = NULL \
         WHERE id = $1",
    )
    .bind(channel_id)
    .execute(&mut **tx)
    .await?;
    for user in users {
        crate::gateway::delivery::enqueue_dm(&mut *tx, *user, channel_id).await?;
    }
    Ok(())
}

/// Two people became friends: a pending request between them is accepted
/// with it. Returns whether there was one; the caller wakes delivery after
/// its commit.
pub(crate) async fn accept_between(
    tx: &mut Transaction<'_, Postgres>,
    a: Uuid,
    b: Uuid,
) -> Result<bool, ApiError> {
    let key = pair_key(a, b);
    let channel: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM channels WHERE kind = 'dm' AND pair_key = $1 AND dm_request_by IS NOT NULL",
    )
    .bind(&key)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(channel) = channel else {
        return Ok(false);
    };
    crate::gateway::delivery::lock_channel(&mut *tx, channel).await?;
    accept_in(tx, channel, &[a, b]).await?;
    Ok(true)
}

/// `PUT /api/dms/{id}/pin`: the DM or group leads the caller's list
/// (GEL-282). One pinned already keeps its place.
async fn pin_dm(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
) -> Result<Json<Conversation>, ApiError> {
    set_pinned(&state, channel_id, user.id, true).await
}

/// `DELETE /api/dms/{id}/pin`: the DM or group goes back among the others.
async fn unpin_dm(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
) -> Result<Json<Conversation>, ApiError> {
    set_pinned(&state, channel_id, user.id, false).await
}

async fn set_pinned(
    state: &AppState,
    channel_id: Uuid,
    user_id: Uuid,
    pinned: bool,
) -> Result<Json<Conversation>, ApiError> {
    let mut tx = state.db.begin().await?;
    let listed = lock_listed(&mut tx, channel_id, user_id).await?;
    // Past every other pin of the caller's, so a clock that stepped back
    // still puts the newest pin first.
    let changed = sqlx::query(
        "UPDATE channel_members SET pinned_at = CASE WHEN $3 THEN GREATEST(now(), \
             (SELECT max(o.pinned_at) + interval '1 microsecond' FROM channel_members o \
              WHERE o.user_id = $2)) END \
         WHERE channel_id = $1 AND user_id = $2 AND (pinned_at IS NULL) = $3",
    )
    .bind(channel_id)
    .bind(user_id)
    .bind(pinned)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    if changed {
        listed.announce(&mut tx, user_id, channel_id).await?;
    }
    tx.commit().await?;
    if changed {
        crate::gateway::delivery::wake(state);
        info!(channel_id = %channel_id, user_id = %user_id, pinned, "dm pin changed");
    }
    Ok(Json(load_conversation(state, channel_id, user_id).await?))
}

/// `POST /api/dms/{id}/close`: the DM leaves the caller's list, read up to
/// its newest message so no badge counts what is not listed (GEL-282). The
/// history, the pin and the mute stay; the peer sees nothing. A message
/// request cannot be closed (`409 message_request_open`): its recipient
/// declines it, and a group neither (`409 group_not_closable`): it is left.
async fn close_dm(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(channel_id): Id,
) -> Result<StatusCode, ApiError> {
    let user_id = session.user.id;
    let mut tx = state.db.begin().await?;
    match lock_listed(&mut tx, channel_id, user_id).await? {
        Listed::Group => return Err(ApiError::GroupNotClosable),
        Listed::Dm {
            request_by: Some(_),
        } => return Err(ApiError::MessageRequestOpen),
        Listed::Dm { request_by: None } => {}
    }
    let changed = sqlx::query(
        "UPDATE channel_members SET closed_at = now() \
         WHERE channel_id = $1 AND user_id = $2 AND closed_at IS NULL",
    )
    .bind(channel_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    if changed {
        crate::gateway::delivery::enqueue_dm(&mut tx, user_id, channel_id).await?;
    }
    tx.commit().await?;
    if changed {
        crate::gateway::delivery::wake(&state);
        info!(channel_id = %channel_id, user_id = %user_id, "dm closed");
    }
    // After the close: a message in between brings the DM back, read.
    crate::messages::read_latest(&state, &session, channel_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// An entry of the caller's list, locked ([`lock_listed`]).
enum Listed {
    /// `request_by`: who started it while it is a message request.
    Dm {
        request_by: Option<Uuid>,
    },
    Group,
}

impl Listed {
    /// Tells the caller's sockets that the entry changed: `dm` or `group`.
    async fn announce(
        &self,
        tx: &mut PgConnection,
        user_id: Uuid,
        channel_id: Uuid,
    ) -> Result<(), ApiError> {
        match self {
            Self::Dm { .. } => crate::gateway::delivery::enqueue_dm(tx, user_id, channel_id).await,
            Self::Group => crate::gateway::delivery::enqueue_group(tx, user_id, channel_id).await,
        }
    }
}

/// Takes the channel lock of DM `channel_id` in the caller's list, or of a
/// group they are in. `404` for one the caller is not in and for a request
/// sent to them, which is not in their list.
async fn lock_listed(
    tx: &mut Transaction<'_, Postgres>,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<Listed, ApiError> {
    crate::gateway::delivery::lock_channel(&mut *tx, channel_id).await?;
    let found: Option<(bool, Option<Uuid>)> = sqlx::query_as(
        "SELECT c.kind = 'group', c.dm_request_by FROM channels c \
         JOIN channel_members me ON me.channel_id = c.id AND me.user_id = $2 \
         WHERE c.id = $1 AND c.kind IN ('dm', 'group') FOR UPDATE OF me",
    )
    .bind(channel_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?;
    match found {
        None => Err(ApiError::NotFound),
        Some((true, _)) => Ok(Listed::Group),
        Some((_, Some(by))) if by != user_id => Err(ApiError::NotFound),
        Some((_, request_by)) => Ok(Listed::Dm { request_by }),
    }
}

/// A message in DM `channel_id` brings it back into the list of each member
/// who closed it and reads it (GEL-282): `reader` alone for one only they
/// read (#619), or every member. Opening the DM does the same for the one
/// who opens it. Each is told with the `dm` frame; the caller holds the
/// channel lock and wakes delivery after its commit.
pub(crate) async fn reopen(
    tx: &mut PgConnection,
    channel_id: Uuid,
    reader: Option<Uuid>,
) -> Result<(), ApiError> {
    let reopened: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE channel_members SET closed_at = NULL \
         WHERE channel_id = $1 AND closed_at IS NOT NULL AND ($2::uuid IS NULL OR user_id = $2) \
         RETURNING user_id",
    )
    .bind(channel_id)
    .bind(reader)
    .fetch_all(&mut *tx)
    .await?;
    for user in reopened {
        crate::gateway::delivery::enqueue_dm(&mut *tx, user, channel_id).await?;
    }
    Ok(())
}

/// Best effort after a commit: a socket that misses it catches up on its
/// next fetch.
pub(crate) async fn publish(state: &AppState, user: Uuid, frame: UserFrame) {
    if let Err(error) = state.gateway.publish_user(user, &frame).await {
        tracing::debug!(error = error.code(), "user frame not published");
    }
}

/// Sorted pair so A↔B is one channel regardless of who opens it.
pub fn pair_key(a: Uuid, b: Uuid) -> String {
    let (lo, hi) = if a.as_u128() <= b.as_u128() {
        (a, b)
    } else {
        (b, a)
    };
    format!("{lo}:{hi}")
}

fn parse_user_id(raw: &str, errors: &mut FieldErrors) -> Option<Uuid> {
    let value = raw.trim();
    if value.is_empty() {
        errors.insert("user_id", "required");
        return None;
    }
    match value.parse::<Uuid>() {
        Ok(id) => Some(id),
        Err(_) => {
            errors.insert("user_id", "invalid");
            None
        }
    }
}

/// How two people may start a conversation (#563).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    Friends,
    SharedServer,
    /// They share servers, but each has a pause of joins that covers DMs
    /// (GEL-157).
    PausedServer,
    Strangers,
}

/// How `a` may start a conversation with `b`. Not symmetric: `b`'s pending
/// request to join a server (GEL-146) is a shared server only for those who
/// answer it.
pub async fn relation<'e, E: PgExecutor<'e>>(
    db: E,
    a: Uuid,
    b: Uuid,
) -> Result<Relation, ApiError> {
    let (friends, shared, open): (bool, bool, bool) = sqlx::query_as(
        "WITH shared AS (SELECT x.server_id FROM server_members x \
                         JOIN server_members y ON y.server_id = x.server_id \
                         WHERE x.user_id = $1 AND y.user_id = $2 \
                         UNION SELECT join_requests_answered_by($2, $1)) \
         SELECT EXISTS (SELECT 1 FROM friendships \
                        WHERE user_low = LEAST($1, $2) AND user_high = GREATEST($1, $2)), \
                EXISTS (SELECT 1 FROM shared), \
                EXISTS (SELECT 1 FROM shared WHERE NOT EXISTS \
                        (SELECT 1 FROM server_joins_pauses p \
                         WHERE p.server_id = shared.server_id AND p.dms))",
    )
    .bind(a)
    .bind(b)
    .fetch_one(db)
    .await?;
    Ok(if friends {
        Relation::Friends
    } else if open {
        Relation::SharedServer
    } else if shared {
        Relation::PausedServer
    } else {
        Relation::Strangers
    })
}

/// What `POST /api/dms` does for two people without a DM yet: the one
/// decision of the route and of the profile's `can_message`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opening {
    /// Friends: an ordinary DM.
    Dm,
    /// A shared server, and the peer takes message requests (GEL-320).
    Request,
    /// The caller blocks the peer (#565): `403 blocked`.
    Blocked,
    /// The peer deactivated the account (GEL-287): `409 user_deactivated`.
    Deactivated,
    /// Each shared server's pause covers DMs (GEL-157): `403 dms_paused`.
    Paused,
    /// `403 dm_not_allowed`: strangers, a peer who blocks the caller (who
    /// hears what a stranger would), or a shared server while the peer
    /// takes no message requests (GEL-320), or a bot (GEL-292).
    NotAllowed,
}

impl Opening {
    /// Whether the new DM is a message request, or why there is none.
    fn request(self) -> Result<bool, ApiError> {
        match self {
            Self::Dm => Ok(false),
            Self::Request => Ok(true),
            Self::Blocked => Err(ApiError::Blocked),
            Self::Deactivated => Err(ApiError::UserDeactivated),
            Self::Paused => Err(ApiError::DmsPaused),
            Self::NotAllowed => Err(ApiError::DmNotAllowed),
        }
    }

    /// Whether a profile offers to write: a pause keeps the button and
    /// answers with its own message.
    fn offered(self) -> bool {
        match self {
            Self::Dm | Self::Request | Self::Paused => true,
            Self::Blocked | Self::Deactivated | Self::NotAllowed => false,
        }
    }
}

/// How a new DM from `me` to `peer` would open, checked in this order:
/// block, deactivation, relation, the peer's `message_requests`.
async fn opening(conn: &mut PgConnection, me: Uuid, peer: Uuid) -> Result<Opening, ApiError> {
    if crate::bots::is_bot(&mut *conn, peer).await? {
        return Ok(Opening::NotAllowed);
    }
    match crate::blocks::between(&mut *conn, me, peer).await? {
        Block::Mine => return Ok(Opening::Blocked),
        Block::Theirs => return Ok(Opening::NotAllowed),
        Block::None => {}
    }
    if crate::servers::deactivated(conn, peer).await? {
        return Ok(Opening::Deactivated);
    }
    Ok(match relation(&mut *conn, me, peer).await? {
        Relation::Friends => Opening::Dm,
        Relation::SharedServer => {
            let takes: bool =
                sqlx::query_scalar("SELECT message_requests FROM users WHERE id = $1")
                    .bind(peer)
                    .fetch_one(&mut *conn)
                    .await?;
            if takes {
                Opening::Request
            } else {
                Opening::NotAllowed
            }
        }
        Relation::PausedServer => Opening::Paused,
        Relation::Strangers => Opening::NotAllowed,
    })
}

/// `can_message` on `GET /api/users/{id}` (GEL-320): `POST /api/dms` with
/// `target` would give `viewer` a DM, or a pause's `dms_paused`, rather
/// than a refusal. A DM that exists always opens, except a request `target`
/// opened and has not written into ([`take_over_empty`]).
pub async fn can_message(
    conn: &mut PgConnection,
    viewer: Uuid,
    target: Uuid,
) -> Result<bool, ApiError> {
    if viewer == target {
        return Ok(false);
    }
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM channels WHERE kind = 'dm' AND pair_key = $1 \
           AND (dm_request_by = $2 AND dm_request_sent = 0 AND dm_declined_at IS NULL) \
               IS NOT TRUE)",
    )
    .bind(pair_key(viewer, target))
    .bind(target)
    .fetch_one(&mut *conn)
    .await?;
    Ok(exists || opening(conn, viewer, target).await?.offered())
}

async fn open_or_create(
    state: &AppState,
    user_id: Uuid,
    peer: &User,
) -> Result<(DirectMessage, bool), ApiError> {
    let key = pair_key(user_id, peer.id);
    if let Some(existing) = find_by_pair(&state.db, state.directory, user_id, &key).await? {
        if existing.request.is_some_and(|r| r.incoming) {
            return Ok((take_over_empty(state, existing, user_id).await?, false));
        }
        return Ok((existing, false));
    }

    let mut tx = state.db.begin().await?;
    // Serialise concurrent opens of the same pair on this transaction.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1), 0)")
        .bind(&key)
        .execute(&mut *tx)
        .await?;
    if let Some(existing) = find_by_pair(&mut *tx, state.directory, user_id, &key).await? {
        tx.commit().await?;
        return Ok((existing, false));
    }
    let request = opening(&mut tx, user_id, peer.id).await?.request()?;

    let channel = insert_dm(&mut tx, &key, request.then_some(user_id)).await?;
    insert_member(&mut tx, channel.id, user_id).await?;
    insert_member(&mut tx, channel.id, peer.id).await?;
    crate::gateway::delivery::lock_channel(&mut tx, channel.id).await?;
    crate::gateway::delivery::enqueue_dm(&mut tx, user_id, channel.id).await?;
    // The recipient hears of a request with its first message (`mr`).
    if !request {
        crate::gateway::delivery::enqueue_dm(&mut tx, peer.id, channel.id).await?;
    }
    let opened = find_by_pair(&mut *tx, state.directory, user_id, &key)
        .await?
        .ok_or_else(|| ApiError::Internal("the opened DM is not there".into()))?;
    tx.commit().await?;
    Ok((opened, true))
}

/// A request opened but not written into yet (the web's "Neue Nachricht"
/// opens the DM before the first message): when the other person opens the
/// DM, they start the request instead, so neither waits on an empty one.
/// They need to be allowed to start one ([`opening`]): someone asked back
/// about their request to join (GEL-146) does not get to write to the
/// moderator that way, nor anyone to a person who takes no message requests
/// (GEL-804).
async fn take_over_empty(
    state: &AppState,
    existing: DirectMessage,
    user_id: Uuid,
) -> Result<DirectMessage, ApiError> {
    let mut tx = state.db.begin().await?;
    crate::gateway::delivery::lock_channel(&mut tx, existing.id).await?;
    let taken = sqlx::query(
        "UPDATE channels SET dm_request_by = $2 \
         WHERE id = $1 AND dm_request_by IS NOT NULL AND dm_request_by <> $2 \
           AND dm_request_sent = 0 AND dm_declined_at IS NULL",
    )
    .bind(existing.id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if taken > 0 {
        opening(&mut tx, user_id, existing.peer.id)
            .await?
            .request()?;
        // The first opener's list drops it until it is written into.
        crate::gateway::delivery::enqueue_dm(&mut tx, existing.peer.id, existing.id).await?;
    }
    tx.commit().await?;
    if taken == 0 {
        return Ok(existing);
    }
    load_one(state, existing.id, user_id).await
}

async fn insert_dm<'e>(
    tx: &mut Transaction<'e, Postgres>,
    pair_key: &str,
    request_by: Option<Uuid>,
) -> Result<Channel, ApiError> {
    Ok(sqlx::query_as::<_, Channel>(concat!(
        "INSERT INTO channels AS c (name, kind, pair_key, dm_request_by) \
         VALUES ('', 'dm', $1, $2) RETURNING ",
        crate::servers::channel::channel_columns!()
    ))
    .bind(pair_key)
    .bind(request_by)
    .fetch_one(&mut **tx)
    .await?)
}

async fn insert_member<'e>(
    tx: &mut Transaction<'e, Postgres>,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    sqlx::query("INSERT INTO channel_members (channel_id, user_id) VALUES ($1, $2)")
        .bind(channel_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// The caller's DMs, pinned ones first, without those they closed and
/// requests sent to them (those are [`list_requests`]).
async fn load_list(state: &AppState, user_id: Uuid) -> Result<Vec<DirectMessage>, ApiError> {
    let rows = sqlx::query_as::<_, DmRow>(concat!(
        dm_columns!("$2"),
        "FROM channel_members me \
         JOIN channels c ON c.id = me.channel_id AND c.kind = 'dm' \
         JOIN channel_members p ON p.channel_id = c.id AND p.user_id <> me.user_id \
         JOIN users u ON u.id = p.user_id",
        last_message!(),
        "WHERE me.user_id = $1 AND (c.dm_request_by IS NULL OR c.dm_request_by = $1) \
           AND me.closed_at IS NULL \
         ORDER BY me.pinned_at DESC NULLS LAST, COALESCE(last.created_at, c.created_at) DESC, c.id"
    ))
    .bind(user_id)
    .bind(state.directory)
    .fetch_all(&state.db)
    .await?;
    Ok(rows.into_iter().map(DirectMessage::from).collect())
}

async fn load_one(
    state: &AppState,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<DirectMessage, ApiError> {
    let row = sqlx::query_as::<_, DmRow>(concat!(
        dm_columns!("$3"),
        "FROM channel_members me \
         JOIN channels c ON c.id = me.channel_id AND c.kind = 'dm' \
         JOIN channel_members p ON p.channel_id = c.id AND p.user_id <> me.user_id \
         JOIN users u ON u.id = p.user_id",
        last_message!(),
        "WHERE me.user_id = $1 AND c.id = $2"
    ))
    .bind(user_id)
    .bind(channel_id)
    .bind(state.directory)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(row.into())
}

async fn find_by_pair<'e, E>(
    db: E,
    directory: bool,
    user_id: Uuid,
    key: &str,
) -> Result<Option<DirectMessage>, ApiError>
where
    E: PgExecutor<'e>,
{
    let row = sqlx::query_as::<_, DmRow>(concat!(
        dm_columns!("$3"),
        "FROM channels c \
         JOIN channel_members me ON me.channel_id = c.id AND me.user_id = $1 \
         JOIN channel_members p ON p.channel_id = c.id AND p.user_id <> $1 \
         JOIN users u ON u.id = p.user_id",
        last_message!(),
        "WHERE c.kind = 'dm' AND c.pair_key = $2"
    ))
    .bind(user_id)
    .bind(key)
    .bind(directory)
    .fetch_optional(db)
    .await?;
    Ok(row.map(DirectMessage::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_key_is_order_independent() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        assert_eq!(pair_key(a, b), pair_key(b, a));
        assert_ne!(pair_key(a, b), pair_key(a, Uuid::from_u128(3)));
        assert!(pair_key(a, b).starts_with("00000000-0000-0000-0000-000000000001:"));
    }
}
