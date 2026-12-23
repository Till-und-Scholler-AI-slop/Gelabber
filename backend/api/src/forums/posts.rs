//! The posts of a forum: listing them, opening one, its title, tags and
//! state, and who follows it. Replies are messages of the post's channel
//! ([`crate::messages`]), which calls back here ([`insert`], [`replied`],
//! [`announce`]).

use std::collections::{BTreeMap, HashSet};

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, put};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgPool};
use tracing::{info, warn};
use uuid::Uuid;

use super::forum;
use crate::attachments::{self, Attachment};
use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::{PostMention, UserFrame};
use crate::json::Body;
use crate::knows::Knows;
use crate::messages::replies::Reader;
use crate::messages::validate::Cursor;
use crate::messages::{
    self, Author, CreateBody, Message, MessagingChannel, Sending, lock_access, mentions,
    messaging_channel, pins, replies, validate,
};
use crate::path::Id;
use crate::previews;
use crate::servers::audit::{self, Action, Entry};
use crate::servers::channel::{self, Channel, ChannelKind};
use crate::state::AppState;

/// Characters of a title.
pub const TITLE_MAX: usize = 100;
/// Characters of the first message a card shows.
const EXCERPT_MAX: usize = 280;
/// Replies are counted up to here; a card shows more as "999+".
const REPLIES_MAX: i64 = 1000;
/// A followed post without a reply for this long is no longer among the
/// account's conversations (`GET /api/messages/unread`), until someone
/// replies again.
pub(crate) const QUIET_DAYS: i64 = 30;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/channels/{id}/posts", get(list).post(create))
        .route("/api/posts/{id}", get(read).patch(update).delete(remove))
        .route("/api/posts/{id}/follow", put(follow).delete(unfollow))
}

/// A post as the forum lists it, for one reader.
#[derive(Debug, Serialize)]
pub(crate) struct Card {
    id: Uuid,
    server_id: Uuid,
    forum_id: Uuid,
    /// Empty for a media channel's post without one.
    title: String,
    author: Author,
    created_at: DateTime<Utc>,
    /// When the newest message was sent, the first one included.
    last_activity_at: DateTime<Utc>,
    /// None once the first message was deleted.
    first_message_id: Option<Uuid>,
    /// The start of the first message on one line, spoilers hidden. None
    /// also for a reader who reads nothing from before they joined.
    excerpt: Option<String>,
    /// Attachments and GIF of the first message.
    files: i64,
    /// The attachments of the first message, in a media channel (GEL-276):
    /// its tile shows the first one. Without any the post is not listed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    media: Vec<Attachment>,
    tag_ids: Vec<Uuid>,
    /// At most [`REPLIES_MAX`].
    reply_count: i64,
    pinned: bool,
    closed: bool,
    following: bool,
    /// Of a followed post; 0 for every other.
    unread_count: i64,
}

impl Card {
    pub(crate) fn title(&self) -> &str {
        &self.title
    }
}

#[derive(Debug, FromRow)]
struct CardRow {
    id: Uuid,
    server_id: Uuid,
    forum_id: Uuid,
    title: String,
    author_id: Uuid,
    author_name: String,
    author_avatar_url: Option<String>,
    author_deleted: bool,
    author_bot: bool,
    created_at: DateTime<Utc>,
    last_activity_at: DateTime<Utc>,
    first_message_id: Option<Uuid>,
    content: Option<String>,
    files: i64,
    in_gallery: bool,
    tag_ids: Vec<Uuid>,
    reply_count: i64,
    pinned: bool,
    closed: bool,
    following: bool,
}

impl CardRow {
    /// Whether the first message is from before the reader's history starts.
    fn hidden(&self, from: Option<DateTime<Utc>>) -> bool {
        from.is_some_and(|from| self.created_at < from)
    }

    /// `from`: when the reader's history starts.
    fn card(self, from: Option<DateTime<Utc>>, unread_count: i64, media: Vec<Attachment>) -> Card {
        let hidden = self.hidden(from);
        Card {
            id: self.id,
            server_id: self.server_id,
            forum_id: self.forum_id,
            title: self.title,
            author: Author {
                id: self.author_id,
                name: self.author_name,
                avatar_url: self.author_avatar_url,
                deleted: self.author_deleted,
                bot: self.author_bot,
                // A webhook opens no post.
                webhook: false,
            },
            created_at: self.created_at,
            last_activity_at: self.last_activity_at,
            first_message_id: self.first_message_id.filter(|_| !hidden),
            excerpt: self
                .content
                .filter(|_| !hidden)
                .map(|content| replies::excerpt_of(&content, EXCERPT_MAX)),
            files: if hidden { 0 } else { self.files },
            media,
            tag_ids: self.tag_ids,
            reply_count: self.reply_count,
            pinned: self.pinned,
            closed: self.closed,
            following: self.following,
            unread_count,
        }
    }
}

/// SQL: the [`CardRow`]s of `posts p` for the reader `$1`; `$2` is
/// [`REPLIES_MAX`].
macro_rules! cards {
    () => {
        "SELECT p.channel_id AS id, c.server_id, p.forum_id, c.name AS title, \
             p.author_id, u.name AS author_name, u.avatar_url AS author_avatar_url, \
             u.deleted_at IS NOT NULL AS author_deleted, u.kind = 'bot' AS author_bot, \
             p.created_at, p.last_activity_at, \
             p.first_message_id, m.content, \
             (SELECT count(*) FROM attachments a WHERE a.message_id = p.first_message_id) \
                 + (m.gif IS NOT NULL)::int AS files, \
             (SELECT f.kind = 'media' FROM channels f WHERE f.id = p.forum_id) AS in_gallery, \
             ARRAY(SELECT t.id FROM post_tags pt JOIN forum_tags t ON t.id = pt.tag_id \
                   WHERE pt.post_id = p.channel_id ORDER BY t.position, t.id) AS tag_ids, \
             (SELECT count(*) FROM (SELECT 1 FROM messages r \
                 WHERE r.channel_id = p.channel_id \
                   AND r.id IS DISTINCT FROM p.first_message_id LIMIT $2) counted) AS reply_count, \
             p.pinned_at IS NOT NULL AS pinned, p.closed_at IS NOT NULL AS closed, \
             COALESCE((SELECT f.following FROM post_follows f \
                        WHERE f.post_id = p.channel_id AND f.user_id = $1), false) AS following \
         FROM posts p JOIN channels c ON c.id = p.channel_id \
         JOIN users u ON u.id = p.author_id \
         LEFT JOIN messages m ON m.id = p.first_message_id "
    };
}

/// Condition: the post has one of the tags `$4`, or `$4` names none.
macro_rules! tagged {
    () => {
        " AND (cardinality($4::uuid[]) = 0 OR EXISTS (SELECT 1 FROM post_tags pt \
               WHERE pt.post_id = p.channel_id AND pt.tag_id = ANY($4))) "
    };
}

/// Condition: the forum `$3` lists the post: a media channel only one whose
/// first message still has an attachment.
macro_rules! listed {
    () => {
        " AND ((SELECT f.kind FROM channels f WHERE f.id = $3) <> 'media' \
               OR EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = p.first_message_id)) "
    };
}

/// A page of the forum `$3` in the order of one of its two times, behind the
/// cursor `$5`, `$6`, without the pinned posts: those lead the list.
macro_rules! page {
    ($at:literal) => {
        concat!(
            cards!(),
            "WHERE p.forum_id = $3 AND p.pinned_at IS NULL",
            tagged!(),
            listed!(),
            "AND ($5::timestamptz IS NULL OR (p.",
            $at,
            ", p.channel_id) < ($5, $6)) AND ($7::timestamptz IS NULL OR p.created_at >= $7) \
             ORDER BY p.",
            $at,
            " DESC, p.channel_id DESC LIMIT $8"
        )
    };
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Sort {
    #[default]
    Activity,
    Newest,
}

#[derive(Debug, Deserialize)]
struct ListParams {
    #[serde(default)]
    sort: Sort,
    /// Tag ids, separated by commas: posts with any of them.
    tags: Option<String>,
    /// `next` of the page before.
    before: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Page {
    /// On the first page only: the pinned posts, the last one pinned first.
    pinned: Vec<Card>,
    posts: Vec<Card>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<String>,
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(forum_id): Id,
    knows: Knows,
    Query(params): Query<ListParams>,
) -> Result<Json<Page>, ApiError> {
    knows.require_forums()?;
    let access = forum(&state.db, forum_id, user.id).await?;
    let mut errors = FieldErrors::new();
    let before = match validate::cursor(params.before.as_deref(), "before", &mut errors) {
        Some(Cursor::Bound { at, id }) => Some((at, id)),
        Some(_) => {
            errors.insert("before", "invalid");
            None
        }
        None => None,
    };
    let limit = validate::limit(params.limit, &mut errors);
    let tags: Vec<Uuid> = params
        .tags
        .iter()
        .flat_map(|raw| raw.split(','))
        .filter(|raw| !raw.is_empty())
        .filter_map(|raw| {
            let id = raw.parse().ok();
            if id.is_none() {
                errors.insert("tags", "invalid");
            }
            id
        })
        .collect();
    validate::finish(errors)?;
    let limit = limit.expect("validated");
    let from = access.history_from();

    let pinned: Vec<CardRow> = if before.is_some() {
        Vec::new()
    } else {
        sqlx::query_as(concat!(
            cards!(),
            "WHERE p.forum_id = $3 AND p.pinned_at IS NOT NULL",
            tagged!(),
            listed!(),
            "AND ($5::timestamptz IS NULL OR p.created_at >= $5) \
             ORDER BY p.pinned_at DESC, p.channel_id"
        ))
        .bind(user.id)
        .bind(REPLIES_MAX)
        .bind(forum_id)
        .bind(&tags)
        .bind(from)
        .fetch_all(&state.db)
        .await?
    };
    let mut posts: Vec<CardRow> = sqlx::query_as(match params.sort {
        Sort::Activity => page!("last_activity_at"),
        Sort::Newest => page!("created_at"),
    })
    .bind(user.id)
    .bind(REPLIES_MAX)
    .bind(forum_id)
    .bind(&tags)
    .bind(before.map(|(at, _)| at))
    .bind(before.map(|(_, id)| id))
    .bind(from)
    .bind(limit + 1)
    .fetch_all(&state.db)
    .await?;
    let more = posts.len() as i64 > limit;
    posts.truncate(limit as usize);
    let next = posts.last().filter(|_| more).map(|last| {
        let at = match params.sort {
            Sort::Activity => last.last_activity_at,
            Sort::Newest => last.created_at,
        };
        validate::bound(at, last.id)
    });
    let pins = pinned.len();
    let rows = pinned.into_iter().chain(posts).collect();
    let mut cards = with_unread(&state.db, access.reader(user.id), rows).await?;
    let posts = cards.split_off(pins);
    Ok(Json(Page {
        pinned: cards,
        posts,
        next,
    }))
}

async fn with_unread(
    db: &PgPool,
    reader: Reader,
    rows: Vec<CardRow>,
) -> Result<Vec<Card>, ApiError> {
    let followed: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.following)
        .map(|row| row.id)
        .collect();
    let unread = messages::unread_counts(db, reader.id, &followed).await?;
    let shown: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.in_gallery && !row.hidden(reader.from))
        .filter_map(|row| row.first_message_id)
        .collect();
    let mut media = attachments::by_message(db, &shown).await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let count = unread.get(&row.id).copied().unwrap_or_default();
            let media = row.first_message_id.and_then(|id| media.remove(&id));
            let media = media.unwrap_or_default();
            row.card(reader.from, count, media)
        })
        .collect())
}

/// The posts `ids` in this order, as `reader` sees them.
pub(crate) async fn cards(
    db: &PgPool,
    reader: Reader,
    ids: &[Uuid],
) -> Result<Vec<Card>, ApiError> {
    let rows: Vec<CardRow> = sqlx::query_as(concat!(
        cards!(),
        "WHERE p.channel_id = ANY($3) ORDER BY array_position($3, p.channel_id)"
    ))
    .bind(reader.id)
    .bind(REPLIES_MAX)
    .bind(ids)
    .fetch_all(db)
    .await?;
    with_unread(db, reader, rows).await
}

async fn card(db: &PgPool, post_id: Uuid, reader: Reader) -> Result<Card, ApiError> {
    cards(db, reader, &[post_id])
        .await?
        .pop()
        .ok_or(ApiError::NotFound)
}

/// The post `id` as `user` reaches it; `404` for any other channel.
async fn post(db: &PgPool, id: Uuid, user: Uuid) -> Result<MessagingChannel, ApiError> {
    let access = messaging_channel(db, id, user).await?;
    if access.post().is_none() {
        return Err(ApiError::NotFound);
    }
    Ok(access)
}

async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(post_id): Id,
    knows: Knows,
) -> Result<Json<Card>, ApiError> {
    knows.require_forums()?;
    let access = post(&state.db, post_id, user.id).await?;
    Ok(Json(
        card(&state.db, post_id, access.reader(user.id)).await?,
    ))
}

/// The title of a post in a channel of kind `of`: a media channel's may be
/// left out.
fn title(raw: &str, of: ChannelKind, errors: &mut FieldErrors) -> Option<String> {
    if of == ChannelKind::Media && raw.trim().is_empty() {
        return Some(String::new());
    }
    crate::servers::validate::one_line("title", raw, TITLE_MAX, errors)
}

#[derive(Debug, Deserialize)]
struct NewPostBody {
    #[serde(default)]
    title: String,
    #[serde(default)]
    tag_ids: Vec<Uuid>,
    /// The first message, as in [`CreateBody`]. Its files are uploaded to
    /// the forum.
    #[serde(default)]
    content: String,
    #[serde(default)]
    attachment_ids: Vec<Uuid>,
    #[serde(default)]
    attachment_descriptions: BTreeMap<Uuid, Option<String>>,
    #[serde(default)]
    attachment_spoilers: BTreeMap<Uuid, bool>,
    #[serde(default)]
    nonce: Option<Uuid>,
}

#[derive(Debug, Serialize)]
struct Created {
    #[serde(flatten)]
    card: Card,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dropped_mentions: Vec<mentions::Dropped>,
}

/// What a new post has beside its first message, checked.
#[derive(Debug)]
pub(crate) struct NewPost {
    title: String,
    tag_ids: Vec<Uuid>,
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(forum_id): Id,
    knows: Knows,
    headers: HeaderMap,
    Body(body): Body<NewPostBody>,
) -> Result<Response, ApiError> {
    knows.require_forums()?;
    let access = forum(&state.db, forum_id, user.id).await?;
    access.require_post()?;
    let MessagingChannel::Server { channel, .. } = &access else {
        return Err(ApiError::NotFound);
    };
    let mut errors = FieldErrors::new();
    let title = title(&body.title, channel.kind, &mut errors);
    if channel.kind == ChannelKind::Media && body.attachment_ids.is_empty() {
        errors.insert("attachment_ids", "required");
    }
    validate::finish(errors)?;
    let new = NewPost {
        title: title.expect("validated"),
        tag_ids: body.tag_ids,
    };
    check_tags(channel, &new.tag_ids)?;
    // A create repeated by a client that could not tell whether the first
    // one arrived answers with that post, as a message's does (GEL-306).
    let db = state.db.clone();
    let again = async || match body.nonce {
        Some(nonce) => sent_before(&db, forum_id, user.id, nonce).await,
        None => Ok(None),
    };
    let reader = access.reader(user.id);
    if let Some(id) = again().await? {
        return Ok(Json(card(&db, id, reader).await?).into_response());
    }
    let message = CreateBody {
        content: body.content,
        attachment_ids: body.attachment_ids,
        attachment_descriptions: body.attachment_descriptions,
        attachment_spoilers: body.attachment_spoilers,
        gif: None,
        poll: None,
        forward_of: None,
        reply_to: None,
        reply_mention: None,
        nonce: body.nonce,
    };
    let own_host = previews::request_host(&headers);
    let sent = messages::send_message(
        state,
        user.clone(),
        forum_id,
        access,
        own_host,
        message,
        Sending::Post(&new),
    )
    .await;
    let written = match sent {
        Ok(written) => written,
        Err(err) => {
            return match again().await? {
                Some(id) => Ok(Json(card(&db, id, reader).await?).into_response()),
                None => Err(err),
            };
        }
    };
    let card = card(&db, written.message.channel_id, reader).await?;
    let created = Created {
        card,
        dropped_mentions: written.dropped_mentions,
    };
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

/// The post of `forum_id` that `author` opened with `nonce`. The same
/// attempt sent anywhere else is no repeat of it: `nonce` is `taken`.
async fn sent_before(
    db: &PgPool,
    forum_id: Uuid,
    author: Uuid,
    nonce: Uuid,
) -> Result<Option<Uuid>, ApiError> {
    let sent: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT m.channel_id, p.forum_id FROM messages m \
         LEFT JOIN posts p ON p.first_message_id = m.id \
         WHERE m.author_id = $1 AND m.client_nonce = $2",
    )
    .bind(author)
    .bind(nonce)
    .fetch_optional(db)
    .await?;
    match sent {
        None => Ok(None),
        Some((post, Some(forum))) if forum == forum_id => Ok(Some(post)),
        Some(_) => Err(ApiError::Validation(FieldErrors::from([(
            "nonce", "taken",
        )]))),
    }
}

/// Tags of this forum only, and at least one where it asks for one.
fn check_tags(forum: &Channel, tag_ids: &[Uuid]) -> Result<(), ApiError> {
    let fail = |code| Err(ApiError::Validation(FieldErrors::from([("tag_ids", code)])));
    if tag_ids
        .iter()
        .any(|id| !forum.tags.iter().any(|tag| tag.id == *id))
    {
        return fail("invalid");
    }
    if tag_ids.is_empty() && forum.require_tag && !forum.tags.is_empty() {
        return fail("required");
    }
    Ok(())
}

/// The rows of a new post in `forum`, whose lock the caller holds, before
/// its first message is written. Returns the post's channel.
pub(crate) async fn insert_channel(
    tx: &mut PgConnection,
    forum: &Channel,
    new: &NewPost,
) -> Result<Uuid, ApiError> {
    check_tags(forum, &new.tag_ids)?;
    Ok(sqlx::query_scalar(
        "INSERT INTO channels (server_id, parent_id, name, kind) \
         VALUES ($1, $2, $3, 'post') RETURNING id",
    )
    .bind(forum.server_id)
    .bind(forum.id)
    .bind(&new.title)
    .fetch_one(&mut *tx)
    .await?)
}

/// The rest of them, with the first message there.
pub(crate) async fn insert(
    tx: &mut PgConnection,
    new: &NewPost,
    first: &Message,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO posts (channel_id, forum_id, author_id, first_message_id, created_at, \
                            last_activity_at) \
         SELECT c.id, c.parent_id, $2, $3, $4, $4 FROM channels c WHERE c.id = $1",
    )
    .bind(first.channel_id)
    .bind(first.author.id)
    .bind(first.id)
    .bind(first.created_at)
    .execute(&mut *tx)
    .await?;
    set_tags(tx, first.channel_id, &new.tag_ids).await?;
    start_following(tx, first.channel_id, first.author.id, false).await?;
    Ok(())
}

/// A tag deleted since it was checked is left out.
async fn set_tags(tx: &mut PgConnection, post: Uuid, tag_ids: &[Uuid]) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM post_tags WHERE post_id = $1 AND tag_id <> ALL($2)")
        .bind(post)
        .bind(tag_ids)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO post_tags (post_id, tag_id) \
         SELECT $1, t.id FROM (SELECT id FROM forum_tags WHERE id = ANY($2) ORDER BY id \
                               FOR KEY SHARE) t \
         ON CONFLICT DO NOTHING",
    )
    .bind(post)
    .bind(tag_ids)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// `user` follows the post from here on: what was written before does not
/// count as unread. `asked` also follows again after having stopped. Returns
/// whether they did not follow it before.
async fn start_following(
    tx: &mut PgConnection,
    post: Uuid,
    user: Uuid,
    asked: bool,
) -> Result<bool, ApiError> {
    let started = sqlx::query(
        "INSERT INTO post_follows AS f (post_id, user_id, server_id, following) \
         SELECT c.id, $2, c.server_id, true FROM channels c WHERE c.id = $1 \
         ON CONFLICT (post_id, user_id) DO UPDATE SET following = true \
             WHERE $3 AND NOT f.following",
    )
    .bind(post)
    .bind(user)
    .bind(asked)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    if started {
        sqlx::query(
            "INSERT INTO channel_read_state \
                 (user_id, channel_id, membership_at, message_at, message_id, created_order) \
             SELECT $2, c.id, sm.joined_at, m.created_at, m.id, m.created_order \
             FROM channels c \
             JOIN server_members sm ON sm.server_id = c.server_id AND sm.user_id = $2 \
             CROSS JOIN LATERAL (SELECT created_at, id, created_order FROM messages \
                 WHERE channel_id = c.id ORDER BY created_order DESC LIMIT 1) m \
             WHERE c.id = $1 \
             ON CONFLICT (user_id, channel_id) DO UPDATE \
             SET membership_at = EXCLUDED.membership_at, message_at = EXCLUDED.message_at, \
                 message_id = EXCLUDED.message_id, created_order = EXCLUDED.created_order \
             WHERE channel_read_state.membership_at <> EXCLUDED.membership_at \
                OR channel_read_state.created_order < EXCLUDED.created_order",
        )
        .bind(post)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    }
    Ok(started)
}

/// Whose list of followed posts a new message changed.
#[derive(Debug, Default)]
pub(crate) struct Follows {
    users: Vec<Uuid>,
    /// The post was quiet for [`QUIET_DAYS`]: `users` are all its followers,
    /// and their clients did not have its topic when the message went out.
    woken: bool,
}

impl Follows {
    /// One person, such as the author of a new post.
    pub(crate) fn only(user: Uuid) -> Self {
        Self {
            users: vec![user],
            woken: false,
        }
    }
}

/// `409 post_closed` for a post that takes no replies.
pub(crate) async fn require_open(db: &PgPool, post: Uuid) -> Result<(), ApiError> {
    let closed: Option<bool> =
        sqlx::query_scalar("SELECT closed_at IS NOT NULL FROM posts WHERE channel_id = $1")
            .bind(post)
            .fetch_optional(db)
            .await?;
    match closed {
        Some(true) => Err(ApiError::PostClosed),
        _ => Ok(()),
    }
}

/// `reply` was written to a post, whose lock the caller holds: it moves up,
/// and its author follows it unless they once stopped.
pub(crate) async fn replied(tx: &mut PgConnection, reply: &Message) -> Result<Follows, ApiError> {
    let post = reply.channel_id;
    let before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT last_activity_at FROM posts WHERE channel_id = $1 AND closed_at IS NULL \
         FOR NO KEY UPDATE",
    )
    .bind(post)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::PostClosed)?;
    sqlx::query("UPDATE posts SET last_activity_at = $2 WHERE channel_id = $1")
        .bind(post)
        .bind(reply.created_at)
        .execute(&mut *tx)
        .await?;
    let author = reply.author.id;
    let started = start_following(tx, post, author, false).await?;
    if reply.created_at - before > TimeDelta::days(QUIET_DAYS) {
        let users =
            sqlx::query_scalar("SELECT user_id FROM post_follows WHERE post_id = $1 AND following")
                .bind(post)
                .fetch_all(&mut *tx)
                .await?;
        return Ok(Follows { users, woken: true });
    }
    Ok(if started {
        Follows::only(author)
    } else {
        Follows::default()
    })
}

/// A line the server wrote at `at`: it counts as activity and changes
/// nothing about who follows. Nothing for a channel that is no post.
pub(crate) async fn line_added(
    tx: &mut PgConnection,
    channel: Uuid,
    at: DateTime<Utc>,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE posts SET last_activity_at = $2 WHERE channel_id = $1")
        .bind(channel)
        .bind(at)
        .execute(tx)
        .await?;
    Ok(())
}

/// [`changed`] for a caller that knows only the channel, which may be no
/// post. Best effort, after the commit.
pub(crate) async fn changed_in(state: &AppState, channel: Uuid) {
    let post: Result<Option<(Uuid, Uuid)>, _> = sqlx::query_as(
        "SELECT c.server_id, p.forum_id FROM posts p JOIN channels c ON c.id = p.channel_id \
         WHERE p.channel_id = $1",
    )
    .bind(channel)
    .fetch_optional(&state.db)
    .await;
    match post {
        Ok(Some((server, forum))) => publish(state, server, forum, channel, false).await,
        Ok(None) => {}
        Err(err) => warn!(error = %err, %channel, "post change not announced"),
    }
}

/// Has the accounts read again which posts they follow. Best effort, after
/// the commit.
pub(crate) async fn follows_changed(state: &AppState, follows: &Follows) {
    for user in &follows.users {
        publish_user(state, *user, &UserFrame::FollowedPosts).await;
    }
}

async fn publish_user(state: &AppState, user: Uuid, frame: &UserFrame) {
    if let Err(err) = state.gateway.publish_post_user(user, frame).await {
        warn!(error = err.code(), "post frame not published");
    }
}

/// Where a post is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PostRef<'a> {
    pub(crate) server: Uuid,
    pub(crate) forum: Uuid,
    pub(crate) id: Uuid,
    pub(crate) title: &'a str,
}

impl<'a> PostRef<'a> {
    /// The post a message sent with `access` is in, `channel` the one it was
    /// written to: the new one, or the one it answers in.
    pub(crate) fn of(
        sending: Sending<'a>,
        access: &'a MessagingChannel,
        channel: Uuid,
    ) -> Option<Self> {
        match (sending, access) {
            (
                Sending::Post(new),
                MessagingChannel::Server {
                    member,
                    channel: forum,
                },
            ) => Some(Self {
                server: member.server.id,
                forum: forum.id,
                id: channel,
                title: &new.title,
            }),
            _ => access.post(),
        }
    }
}

/// Tells whoever has the forum or the post open that the post or a message
/// of it was written, edited or deleted.
pub(crate) async fn changed(state: &AppState, post: &PostRef<'_>) {
    publish(state, post.server, post.forum, post.id, false).await;
}

pub(crate) async fn publish(state: &AppState, server: Uuid, forum: Uuid, post: Uuid, gone: bool) {
    if let Err(err) = state.gateway.publish_post(server, forum, post, gone).await {
        warn!(error = err.code(), %post, "post change not announced");
    }
}

/// Tells those whose clients are not subscribed to the post: whom `message`
/// names in person, among `reached`, without following it, and the followers
/// of a post it woke. Best effort, after the commit.
pub(crate) async fn announce_mentions(
    state: &AppState,
    post: &PostRef<'_>,
    message: &Message,
    reached: &[Uuid],
    follows: &Follows,
) {
    if let Err(err) = mention_strangers(state, post, message, reached, follows).await {
        warn!(error = err.code(), post = %post.id, "mentions in a post not announced");
    }
}

async fn mention_strangers(
    state: &AppState,
    post: &PostRef<'_>,
    message: &Message,
    reached: &[Uuid],
    follows: &Follows,
) -> Result<(), ApiError> {
    let named: HashSet<Uuid> = mentions::parse(&message.content)
        .users
        .into_iter()
        .chain(
            message
                .reply
                .as_ref()
                .and_then(|reply| reply.author.as_ref())
                .map(|author| author.id),
        )
        .collect();
    let named: Vec<Uuid> = reached
        .iter()
        .filter(|id| named.contains(id) && !message.hidden_mentions.contains(id))
        .copied()
        .collect();
    if named.is_empty() && !follows.woken {
        return Ok(());
    }
    let strangers: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT id, id = ANY($5) AND names_personally($6, $7, $8, id) FROM ( \
             SELECT id FROM unnest($2::uuid[]) AS n(id) WHERE NOT EXISTS ( \
                 SELECT 1 FROM post_follows f \
                 WHERE f.post_id = $1 AND f.user_id = n.id AND f.following) \
             UNION \
             SELECT f.user_id FROM post_follows f \
             WHERE $3 AND f.post_id = $1 AND f.following AND f.user_id <> $4 \
               AND channel_visible_to($1, f.user_id) \
               AND NOT EXISTS (SELECT 1 FROM user_blocks b \
                                WHERE b.blocker_id = f.user_id AND b.blocked_id = $4) \
         ) AS strangers(id)",
    )
    .bind(post.id)
    .bind(&named)
    .bind(follows.woken)
    .bind(message.author.id)
    .bind(&message.mentions)
    .bind(&message.content)
    .bind(&message.mention_roles)
    .bind(message.reply.as_ref().map(|reply| reply.id))
    .fetch_all(&state.db)
    .await?;
    if strangers.is_empty() {
        return Ok(());
    }
    // What it answers may be from before a reader joined.
    let shown = Message {
        reply: None,
        nonce: None,
        ..message.clone()
    };
    let shown = serde_json::to_value(shown).map_err(|err| ApiError::Internal(err.to_string()))?;
    for (user, personal) in strangers {
        let frame = UserFrame::MentionedInPost(Box::new(PostMention {
            s: post.server,
            c: post.forum,
            t: post.title.to_owned(),
            d: shown.clone(),
            p: personal,
        }));
        publish_user(state, user, &frame).await;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct UpdateBody {
    /// Its author's alone.
    #[serde(default)]
    title: Option<String>,
    /// Its author's, or who manages messages.
    #[serde(default)]
    tag_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pinned: Option<bool>,
    #[serde(default)]
    closed: Option<bool>,
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(post_id): Id,
    knows: Knows,
    Body(body): Body<UpdateBody>,
) -> Result<Json<Card>, ApiError> {
    knows.require_forums()?;
    let access = post(&state.db, post_id, user.id).await?;
    let place = access.post().ok_or(ApiError::NotFound)?;
    let mut errors = FieldErrors::new();
    let title = match &body.title {
        Some(raw) => {
            let forum = channel::get(&state.db, place.forum)
                .await?
                .ok_or(ApiError::NotFound)?;
            title(raw, forum.kind, &mut errors)
        }
        None => None,
    };
    validate::finish(errors)?;

    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, post_id, user.id).await?;
    let place = access.post().ok_or(ApiError::NotFound)?;
    let author: Uuid = sqlx::query_scalar("SELECT author_id FROM posts WHERE channel_id = $1")
        .bind(post_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    if let Some(title) = &title {
        if author != user.id {
            return Err(ApiError::Forbidden("Only its author renames a post."));
        }
        access.require_send()?;
        sqlx::query("UPDATE channels SET name = $2, updated_at = now() WHERE id = $1")
            .bind(post_id)
            .bind(title)
            .execute(&mut *tx)
            .await?;
    }
    // Before the tags: who deletes one locks the forum first, too.
    if let Some(pinned) = body.pinned {
        access.require_pin()?;
        pin(&mut tx, place.forum, post_id, pinned).await?;
    }
    if let Some(tag_ids) = &body.tag_ids {
        if author == user.id {
            access.require_send()?;
        } else {
            access.require_manage_messages()?;
        }
        let forum = channel::get(&mut *tx, place.forum)
            .await?
            .ok_or(ApiError::NotFound)?;
        check_tags(&forum, tag_ids)?;
        set_tags(&mut tx, post_id, tag_ids).await?;
    }
    if let Some(closed) = body.closed {
        access.require_manage_messages()?;
        sqlx::query(
            "UPDATE posts SET closed_at = CASE WHEN $2 THEN COALESCE(closed_at, now()) END \
             WHERE channel_id = $1",
        )
        .bind(post_id)
        .bind(closed)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    changed(&state, &place).await;
    Ok(Json(
        card(&state.db, post_id, access.reader(user.id)).await?,
    ))
}

/// The forum's row is locked for the count of its pinned posts.
async fn pin(tx: &mut PgConnection, forum: Uuid, post: Uuid, pinned: bool) -> Result<(), ApiError> {
    if pinned {
        sqlx::query("SELECT 1 FROM channels WHERE id = $1 FOR NO KEY UPDATE")
            .bind(forum)
            .execute(&mut *tx)
            .await?;
        let others: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM posts \
             WHERE forum_id = $1 AND pinned_at IS NOT NULL AND channel_id <> $2",
        )
        .bind(forum)
        .bind(post)
        .fetch_one(&mut *tx)
        .await?;
        if others >= pins::MAX {
            return Err(ApiError::PinsFull);
        }
    }
    sqlx::query(
        "UPDATE posts SET pinned_at = CASE WHEN $2 THEN COALESCE(pinned_at, now()) END \
         WHERE channel_id = $1",
    )
    .bind(post)
    .bind(pinned)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// `DELETE /api/posts/{id}`: the post with every reply, for who manages
/// messages. Its author deletes their first message like any other.
async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(post_id): Id,
    knows: Knows,
) -> Result<StatusCode, ApiError> {
    knows.require_forums()?;
    post(&state.db, post_id, user.id)
        .await?
        .require_manage_messages()?;
    let mut tx = state.db.begin().await?;
    // The lock every write to the post takes: none is under way now, and the
    // next one finds the post gone.
    let access = lock_access(&mut tx, post_id, user.id).await?;
    access.require_manage_messages()?;
    let place = access.post().ok_or(ApiError::NotFound)?;
    let author: Uuid = sqlx::query_scalar("SELECT author_id FROM posts WHERE channel_id = $1")
        .bind(post_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    let removed = delete_posts(&mut tx, &[post_id]).await?;
    audit::record(
        &mut tx,
        place.server,
        user.id,
        Entry::new(Action::PostDelete)
            .user(author)
            .target(post_id, place.title),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %place.server, forum_id = %place.forum, %post_id, "post deleted");
    announce_removed(&state, &removed).await;
    Ok(StatusCode::NO_CONTENT)
}

/// A post whose channel is gone.
#[derive(Debug, FromRow)]
pub(crate) struct Removed {
    id: Uuid,
    server_id: Uuid,
    forum_id: Uuid,
    followers: Vec<Uuid>,
}

async fn delete_posts(conn: &mut PgConnection, posts: &[Uuid]) -> Result<Vec<Removed>, ApiError> {
    let removed = sqlx::query_as(
        "SELECT c.id, c.server_id, p.forum_id, \
             ARRAY(SELECT f.user_id FROM post_follows f \
                    WHERE f.post_id = c.id AND f.following) AS followers \
         FROM posts p JOIN channels c ON c.id = p.channel_id WHERE c.id = ANY($1)",
    )
    .bind(posts)
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM channels WHERE id = ANY($1)")
        .bind(posts)
        .execute(&mut *conn)
        .await?;
    // As for a deleted channel: a row delivered later would bring back the
    // realtime keys that `announce_removed` drops.
    sqlx::query("DELETE FROM gateway_outbox WHERE channel_id = ANY($1)")
        .bind(posts)
        .execute(&mut *conn)
        .await?;
    Ok(removed)
}

/// Deletes the posts `author` opened that no message is left in: those of a
/// deleted account, or with `banned` those in this server from this time on.
/// Call [`announce_removed`] after the commit.
pub(crate) async fn remove_empty(
    conn: &mut PgConnection,
    author: Uuid,
    banned: Option<(Uuid, DateTime<Utc>)>,
) -> Result<Vec<Removed>, ApiError> {
    // Waits for replies being written, which the second statement then sees.
    let mine: Vec<Uuid> = sqlx::query_scalar(
        "SELECT c.id FROM posts p JOIN channels c ON c.id = p.channel_id \
         WHERE p.author_id = $1 AND ($2::uuid IS NULL OR c.server_id = $2) \
           AND ($3::timestamptz IS NULL OR p.created_at >= $3) \
         ORDER BY c.id FOR UPDATE OF c",
    )
    .bind(author)
    .bind(banned.map(|(server, _)| server))
    .bind(banned.map(|(_, since)| since))
    .fetch_all(&mut *conn)
    .await?;
    let empty: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM unnest($1::uuid[]) AS mine(id) \
         WHERE NOT EXISTS (SELECT 1 FROM messages m WHERE m.channel_id = mine.id)",
    )
    .bind(&mine)
    .fetch_all(&mut *conn)
    .await?;
    delete_posts(conn, &empty).await
}

/// Takes deleted posts out of every open client.
pub(crate) async fn announce_removed(state: &AppState, posts: &[Removed]) {
    let ids: Vec<Uuid> = posts.iter().map(|post| post.id).collect();
    state.gateway.drop_channel_logs(&ids).await;
    for post in posts {
        publish(state, post.server_id, post.forum_id, post.id, true).await;
        state
            .gateway
            .announce_recheck(crate::gateway::Recheck::Channel(post.id))
            .await;
        for user in &post.followers {
            publish_user(state, *user, &UserFrame::FollowedPosts).await;
        }
    }
}

async fn follow(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(post_id): Id,
    knows: Knows,
) -> Result<StatusCode, ApiError> {
    set_following(&state, knows, post_id, user.id, true).await
}

async fn unfollow(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(post_id): Id,
    knows: Knows,
) -> Result<StatusCode, ApiError> {
    set_following(&state, knows, post_id, user.id, false).await
}

async fn set_following(
    state: &AppState,
    knows: Knows,
    post_id: Uuid,
    user: Uuid,
    on: bool,
) -> Result<StatusCode, ApiError> {
    knows.require_forums()?;
    post(&state.db, post_id, user).await?;
    let mut tx = state.db.begin().await?;
    lock_access(&mut tx, post_id, user).await?;
    let changed = if on {
        start_following(&mut tx, post_id, user, true).await?
    } else {
        // Without a row they never followed it, and a later reply may still
        // make them.
        sqlx::query(
            "UPDATE post_follows SET following = false \
             WHERE post_id = $1 AND user_id = $2 AND following",
        )
        .bind(post_id)
        .bind(user)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            > 0
    };
    tx.commit().await?;
    if changed {
        follows_changed(state, &Follows::only(user)).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_one_line_of_1_to_100_characters() {
        let code = |raw: &str| {
            let mut errors = FieldErrors::new();
            title(raw, ChannelKind::Forum, &mut errors);
            errors.get("title").copied()
        };
        assert_eq!(code(" Wie läuft es? "), None);
        assert_eq!(code(&"ä".repeat(TITLE_MAX)), None);
        assert_eq!(code("  "), Some("required"));
        assert_eq!(code(&"a".repeat(TITLE_MAX + 1)), Some("too_long"));
        assert_eq!(code("a\nb"), Some("invalid"));
    }

    #[test]
    fn a_media_channels_post_may_go_without_a_title() {
        let mut errors = FieldErrors::new();
        let blank = title("  ", ChannelKind::Media, &mut errors);
        assert_eq!(blank.as_deref(), Some(""));
        title(&"a".repeat(TITLE_MAX + 1), ChannelKind::Media, &mut errors);
        assert_eq!(errors.get("title"), Some(&"too_long"));
    }
}
