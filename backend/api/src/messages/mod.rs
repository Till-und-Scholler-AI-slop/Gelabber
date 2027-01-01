//! `/api/channels/{id}/messages` and `/api/messages/{id}` (issue #5 + #15).
//!
//! REST carries history and write rights. The client sends optimistic and
//! virtualises the list. A write queues its event in the outbox inside its
//! transaction ([`delivery::enqueue`]) and wakes the worker after commit; a
//! Redis failure delays delivery and does not fail the request.
//!
//! Rights: any member who sees a server channel may read its history.
//! `send_messages` is required to post or edit. The author may always
//! delete their own row; `manage_messages` deletes someone else's on a
//! server. A voice channel has a chat of its own on these routes, with the
//! rights of a text channel (GEL-211); `join_voice` is not needed for it.
//! DMs (`kind = dm`) use these same routes; both participants may write. A
//! foreign/unknown channel is a `404`.

/// SQL: the columns of [`MessageRow`] for message `m` joined with its
/// author `u`, as the viewer bound at `$n` reads them (NULL: what everyone
/// reads). Their own hidden reactions (#619) and hidden mention (GEL-43)
/// count, and an author reads their own view of a message they edited for
/// themselves under a block (GEL-21, `messages.sender_only_content` …).
macro_rules! message_columns {
    ($n:literal) => {
        concat!(
            "m.id, m.channel_id, m.author_id, COALESCE(m.webhook_name, u.name) AS author_name, \
             u.avatar_url AS author_avatar_url, u.deleted_at IS NOT NULL AS author_deleted, \
             u.kind = 'bot' AS author_bot, u.webhook AS author_webhook, \
             CASE WHEN m.author_id = $", $n, " THEN COALESCE(m.sender_only_content, m.content) \
                  ELSE m.content END AS content, \
             m.created_at, \
             CASE WHEN m.author_id = $", $n, " THEN COALESCE(m.sender_only_edited_at, m.edited_at) \
                  ELSE m.edited_at END AS edited_at, \
             CASE WHEN m.author_id = $", $n, " THEN GREATEST(m.revision, m.sender_only_revision) \
                  ELSE m.revision END AS revision, \
             m.created_order, m.gif, m.system, ", $crate::messages::polls::poll_json!($n), " AS poll, ", $crate::messages::forwards::forward_json!($n), " AS forward, \
             mentions_seen_by(m.mentions, m.hidden_mentions, $", $n, ") AS mentions, \
             m.mentions_everyone, m.mention_roles, \
             CASE WHEN m.author_id = $", $n, " THEN m.sender_only_descriptions END AS own_descriptions, \
             COALESCE(m.author_id = $", $n, " AND m.sender_only_content IS NOT NULL, false) AS own_text, \
             COALESCE((SELECT jsonb_agg(jsonb_build_object('emoji', r.emoji, 'user_ids', r.user_ids) ORDER BY r.emoji) \
                       FROM (SELECT emoji, jsonb_agg(user_id ORDER BY user_id) AS user_ids \
                             FROM message_reactions \
                             WHERE message_id = m.id AND (NOT sender_only OR user_id = $", $n, ") \
                             GROUP BY emoji) r), '[]'::jsonb) AS reactions"
        )
    };
}

/// SQL: when a message written now to channel `$1` was sent, for a caller
/// that holds the channel's lock. After its last one: the order is by
/// `(created_at, id)`, and the clock of the host may step back (GEL-676).
macro_rules! sent_now {
    () => {
        "GREATEST(clock_timestamp(), (SELECT max(created_at) + interval '1 microsecond' \
                                      FROM messages WHERE channel_id = $1))"
    };
}

pub mod bookmarks;
pub(crate) mod forwards;
mod inbox;
mod links;
pub mod mentions;
pub mod pins;
pub mod polls;
pub mod reactions;
pub mod replies;
pub mod scheduled;
mod search;
mod search_words;
pub mod system;
pub mod tokens;
pub mod validate;
pub(crate) mod webhook;
mod workflows;

pub(crate) use workflows::{read_latest, unread_counts};

use std::collections::BTreeMap;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{delete, get, patch};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgPool};
use tracing::{info, warn};
use uuid::Uuid;

use crate::attachments::{self, Attachment};
use crate::auth::session::{CurrentSession, CurrentUser};
use crate::auth::user::User;
use crate::error::{ApiError, FieldErrors};
use crate::forums::posts::{self, Follows};
use crate::gateway::protocol::{RequestEvent, RequestNotice, UserFrame};
use crate::gateway::{EventDraft, EventKind, delivery};
use crate::gifs::{self, Gif, GifPick};
use crate::json::Body;
use crate::path::Id;
use crate::previews::{self, LinkPreview, urls::preview_urls};
use crate::servers::channel::{self, ChannelKind};
use crate::servers::membership::{self, Membership};
use crate::servers::permissions::Permission;
use crate::servers::safety::{self, Safety};
use crate::servers::stats;
use crate::state::AppState;

use self::forwards::Forward;
use self::polls::Poll;
use self::replies::Reader;
use self::system::SystemMessage;
use self::validate::Cursor;

pub fn router() -> Router<AppState> {
    Router::new()
        .merge(bookmarks::router())
        .merge(links::router())
        .merge(pins::router())
        .merge(polls::router())
        .merge(reactions::router())
        .route(
            "/api/channels/{id}/messages",
            get(list_messages).post(create_message),
        )
        .route(
            "/api/messages/{id}",
            patch(update_message).delete(delete_message),
        )
        .route("/api/messages/{id}/previews", delete(suppress_previews))
        .merge(workflows::router())
        .merge(search::router())
        .merge(inbox::router())
        .merge(scheduled::router())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Author {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// The author deleted their account (GEL-291): `name` is empty and the
    /// clients show a deleted user. Absent otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// The author is a bot (GEL-292), which the clients label. Absent
    /// otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bot: bool,
    /// The author is a webhook (GEL-337), whose account is a bot too. The
    /// clients label it "Webhook" instead; `name` may be this message's own.
    /// Absent otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub webhook: bool,
}

impl Author {
    /// `shown`, the name a notification shows them under, with the label it
    /// has no other room for. In front, so that cutting a long name keeps it.
    pub fn labelled(&self, shown: String) -> String {
        if self.webhook {
            format!("Webhook {shown}")
        } else if self.bot {
            format!("Bot {shown}")
        } else {
            shown
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Message {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub author: Author,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub edited_at: Option<DateTime<Utc>>,
    pub revision: i64,
    /// Immutable INSERT order for cross-device read boundaries.
    pub created_order: i64,
    pub attachments: Vec<Attachment>,
    pub reactions: Vec<reactions::Reaction>,
    /// A GIF, with or without text, never with attachments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gif: Option<Gif>,
    /// A poll (GEL-90): `content` is its question, plain text. Never with a
    /// GIF or attachments.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poll: Option<Poll>,
    /// A line the server wrote (GEL-90, `system.rs`): clients say it in their
    /// own words instead of showing `content`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<SystemMessage>,
    /// Sent on from another conversation (GEL-151): what it says is the
    /// original's, and nobody edits it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forward: Option<Forward>,
    /// Users the message mentions, resolved when it was written (`mentions.rs`),
    /// as its reader may see them: without anyone else's hidden mention.
    pub mentions: Vec<Uuid>,
    /// Mentioned, but shown to nobody else (GEL-43): an event carries them
    /// for the gateway to hand each their own ([`persist_event`]).
    #[serde(skip)]
    pub hidden_mentions: Vec<Uuid>,
    /// `@everyone`: every member of the conversation is mentioned.
    pub mention_everyone: bool,
    /// The roles the message mentions with effect (GEL-107), in text order;
    /// their holders it reached are among `mentions`.
    pub mention_roles: Vec<Uuid>,
    /// The message this one answers (issue #251).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<replies::Reply>,
    /// Link previews (#254), filled in after sending by an edit event.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<LinkPreview>,
    /// The sender's send attempt (#355), echoed on the create response and
    /// its event only: the sending client swaps its pending row for this
    /// message in one render, whichever of the two arrives first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce: Option<Uuid>,
    /// Written into a DM whose peer blocks the author (#619): only the
    /// author reads it, and no event or push goes out for it.
    #[serde(skip)]
    pub sender_only: bool,
    /// The alt texts its author keeps for themselves (GEL-21), by
    /// attachment id; read only for the author.
    #[serde(skip)]
    pub own_descriptions: Option<BTreeMap<Uuid, Option<String>>>,
    /// `content` is its author's own text (GEL-21): only the previews of
    /// links still in it show ([`previews::as_written`]).
    #[serde(skip)]
    pub own_text: bool,
    /// On an edit's answer and event only: the people of a server channel
    /// the edit mentions by name or role for the first time (GEL-217).
    /// They hear of it as of a new message that mentions them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mentioned_now: Vec<Uuid>,
}

/// The answer to a send or an edit: the message, and the instance caps
/// it met (GEL-154), left out when none.
#[derive(Debug, Serialize)]
pub(crate) struct Written {
    #[serde(flatten)]
    pub(crate) message: Message,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) dropped_mentions: Vec<mentions::Dropped>,
}

/// What [`send_message`] writes.
#[derive(Clone, Copy)]
pub(crate) enum Sending<'a> {
    /// A message somebody just sent.
    Message,
    /// The scheduled message whose time has come (GEL-96): its row goes in
    /// the same transaction.
    Scheduled(&'a scheduled::Due),
    /// The first message of a new post of the forum it is sent to (GEL-272).
    Post(&'a posts::NewPost),
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MessagePage {
    /// Oldest → newest within this page, so the client can append/prepend
    /// without reversing.
    pub messages: Vec<Message>,
    /// More rows exist in the direction we paged: older for the default /
    /// `before` page, newer for `after`.
    pub has_more: bool,
}

#[derive(Debug, FromRow)]
struct MessageRow {
    id: Uuid,
    channel_id: Uuid,
    author_id: Uuid,
    author_name: String,
    author_avatar_url: Option<String>,
    author_deleted: bool,
    author_bot: bool,
    author_webhook: bool,
    content: String,
    created_at: DateTime<Utc>,
    edited_at: Option<DateTime<Utc>>,
    revision: i64,
    created_order: i64,
    reactions: sqlx::types::Json<Vec<reactions::Reaction>>,
    gif: Option<sqlx::types::Json<Gif>>,
    poll: Option<sqlx::types::Json<Poll>>,
    system: Option<sqlx::types::Json<SystemMessage>>,
    forward: Option<sqlx::types::Json<Forward>>,
    /// As the viewer reads them: every query selects
    /// `mentions_seen_by(m.mentions, m.hidden_mentions, <viewer>)` (GEL-43).
    mentions: Vec<Uuid>,
    mentions_everyone: bool,
    mention_roles: Vec<Uuid>,
    /// Only [`MESSAGE_BY_ID_SQL`] reads it; lists filter by viewer instead.
    #[sqlx(default)]
    sender_only: bool,
    /// Only [`MESSAGE_BY_ID_SQL`] reads it, for the events sent from it.
    #[sqlx(default)]
    hidden_mentions: Vec<Uuid>,
    own_descriptions: Option<sqlx::types::Json<BTreeMap<Uuid, Option<String>>>>,
    own_text: bool,
}

impl From<MessageRow> for Message {
    fn from(row: MessageRow) -> Self {
        Self {
            id: row.id,
            channel_id: row.channel_id,
            author: Author {
                id: row.author_id,
                name: row.author_name,
                avatar_url: row.author_avatar_url,
                deleted: row.author_deleted,
                bot: row.author_bot,
                webhook: row.author_webhook,
            },
            content: row.content,
            created_at: row.created_at,
            edited_at: row.edited_at,
            revision: row.revision,
            created_order: row.created_order,
            attachments: Vec::new(),
            reactions: row.reactions.0,
            gif: row.gif.map(|gif| gif.0),
            poll: row.poll.map(|poll| poll.0),
            system: row.system.map(|system| system.0),
            forward: row.forward.map(|forward| forward.0),
            mentions: row.mentions,
            hidden_mentions: row.hidden_mentions,
            mention_everyone: row.mentions_everyone,
            mention_roles: row.mention_roles,
            reply: None,
            previews: Vec::new(),
            nonce: None,
            sender_only: row.sender_only,
            own_descriptions: row.own_descriptions.map(|own| own.0),
            own_text: row.own_text,
            mentioned_now: Vec::new(),
        }
    }
}

impl Message {
    /// Everyone the message mentions, hidden or not: whom to notify.
    pub fn mentioned(&self) -> Vec<Uuid> {
        let mut all = self.mentions.clone();
        all.extend(
            self.hidden_mentions
                .iter()
                .filter(|id| !self.mentions.contains(id)),
        );
        all
    }

    /// Puts the reader's own alt texts (GEL-21) on the attachments.
    pub fn own_descriptions(&mut self) {
        let Some(own) = &self.own_descriptions else {
            return;
        };
        for attachment in &mut self.attachments {
            if let Some(text) = own.get(&attachment.id) {
                attachment.description = text.clone();
            }
        }
    }

    /// The attachments, as the reader sees them.
    fn attach(&mut self, attachments: Vec<Attachment>) {
        self.attachments = attachments;
        self.own_descriptions();
    }
}

#[derive(Debug, FromRow)]
struct MessageInsert {
    id: Uuid,
    channel_id: Uuid,
    content: String,
    created_at: DateTime<Utc>,
    edited_at: Option<DateTime<Utc>>,
    revision: i64,
    created_order: i64,
    gif: Option<sqlx::types::Json<Gif>>,
    mentions: Vec<Uuid>,
    hidden_mentions: Vec<Uuid>,
    mentions_everyone: bool,
    mention_roles: Vec<Uuid>,
    /// After an edit: the alt texts the author still keeps for themselves.
    #[sqlx(default)]
    own_descriptions: Option<sqlx::types::Json<BTreeMap<Uuid, Option<String>>>>,
}

impl MessageInsert {
    /// The message as its author reads it: the author is never mentioned,
    /// so without the hidden mentions.
    fn into_message(self, user: &User) -> Message {
        let hidden = self.hidden_mentions;
        let mut mentions = self.mentions;
        mentions.retain(|id| !hidden.contains(id));
        Message {
            id: self.id,
            channel_id: self.channel_id,
            author: Author {
                id: user.id,
                name: user.name.clone(),
                avatar_url: user.avatar_url.clone(),
                deleted: false,
                bot: user.bot,
                // Only `webhook::write` writes as one.
                webhook: false,
            },
            content: self.content,
            created_at: self.created_at,
            edited_at: self.edited_at,
            revision: self.revision,
            created_order: self.created_order,
            attachments: Vec::new(),
            reactions: Vec::new(),
            gif: self.gif.map(|gif| gif.0),
            poll: None,
            system: None,
            forward: None,
            mentions,
            hidden_mentions: hidden,
            mention_everyone: self.mentions_everyone,
            mention_roles: self.mention_roles,
            reply: None,
            previews: Vec::new(),
            nonce: None,
            sender_only: false,
            own_descriptions: self.own_descriptions.map(|own| own.0),
            own_text: false,
            mentioned_now: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateBody {
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub attachment_ids: Vec<Uuid>,
    /// Alt texts of pictures among `attachment_ids` (#575), by id.
    #[serde(default)]
    pub attachment_descriptions: BTreeMap<Uuid, Option<String>>,
    /// Whether a file among `attachment_ids` is a spoiler (GEL-112), by id.
    #[serde(default)]
    pub attachment_spoilers: BTreeMap<Uuid, bool>,
    /// Post this GIF, below the text if there is any. Not with files.
    #[serde(default)]
    pub gif: Option<GifPick>,
    /// Post a poll (GEL-90): nothing else beside it but `reply_to`.
    #[serde(default)]
    pub poll: Option<polls::PollBody>,
    /// Forward this message (GEL-151): nothing else beside it.
    #[serde(default)]
    pub forward_of: Option<Uuid>,
    /// Answer this message of the same channel.
    #[serde(default)]
    pub reply_to: Option<Uuid>,
    /// The reply mentions the original's author (GEL-228); left out, it
    /// does, as for clients from before.
    #[serde(default)]
    pub reply_mention: Option<bool>,
    /// The client's id for this send attempt, echoed back as `nonce`.
    #[serde(default)]
    pub nonce: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateBody {
    /// The new text; left out, the text stays (an edit of alt texts only).
    #[serde(default)]
    pub content: Option<String>,
    /// Alt texts to set or (empty, `null`) clear, by attachment id (#575).
    #[serde(default)]
    pub attachment_descriptions: BTreeMap<Uuid, Option<String>>,
    /// Attachments to mark as spoilers or not (GEL-112), by id. An id the
    /// message does not have is ignored, as in `remove_attachment_ids`.
    #[serde(default)]
    pub attachment_spoilers: BTreeMap<Uuid, bool>,
    /// Attachments to take off the message for good (GEL-108). Text, a GIF
    /// or another attachment has to remain. An id the message does not have
    /// is ignored: another device may have removed it already.
    #[serde(default)]
    pub remove_attachment_ids: Vec<Uuid>,
}

/// What an edit does to the message's attachments.
struct FileEdit {
    /// The alt texts it sets (#575), of attachments that stay.
    descriptions: Vec<(Uuid, Option<String>)>,
    /// The spoiler marks it changes (GEL-112).
    spoilers: BTreeMap<Uuid, bool>,
    /// The attachments it removes (GEL-108).
    removed: Vec<Uuid>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ListParams {
    pub before: Option<String>,
    pub after: Option<String>,
    pub limit: Option<i64>,
}

async fn list_messages(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Query(params): Query<ListParams>,
) -> Result<Json<MessagePage>, ApiError> {
    let access = messaging_channel(&state.db, channel_id, user.id).await?;

    let mut errors = FieldErrors::new();
    let before = validate::cursor(params.before.as_deref(), "before", &mut errors);
    let after = validate::cursor(params.after.as_deref(), "after", &mut errors);
    let limit = validate::limit(params.limit, &mut errors);
    validate::finish(errors)?;
    validate::both_bounds_rejected(before, after)?;
    let limit = limit.expect("validated");

    let mut page = load_page(
        &state.db,
        channel_id,
        user.id,
        access.history_from(),
        before,
        after,
        limit,
    )
    .await?;
    attachments::for_messages(&state.db, &mut page.messages).await?;
    replies::for_messages(&state.db, &mut page.messages, Some(access.reader(user.id))).await?;
    previews::for_messages(&state.db, &mut page.messages).await?;
    Ok(Json(page))
}

/// The topic of a server's text channel and its newest page of messages as
/// `viewer` reads them, for the people they name; `None` for a channel that is
/// not there, of another kind or server, or not the viewer's to read.
pub(crate) async fn newest_in_server(
    state: &AppState,
    server_id: Uuid,
    channel_id: Uuid,
    viewer: Uuid,
) -> Result<Option<(Option<String>, Vec<Message>)>, ApiError> {
    let access = match messaging_channel(&state.db, channel_id, viewer).await {
        Ok(access) => access,
        Err(ApiError::NotFound | ApiError::Forbidden(_)) => return Ok(None),
        Err(err) => return Err(err),
    };
    let MessagingChannel::Server { member, channel } = &access else {
        return Ok(None);
    };
    if member.server.id != server_id || channel.kind != ChannelKind::Text {
        return Ok(None);
    }
    let mut page = load_page(
        &state.db,
        channel_id,
        viewer,
        access.history_from(),
        None,
        None,
        validate::LIMIT_DEFAULT,
    )
    .await?;
    replies::for_messages(&state.db, &mut page.messages, Some(access.reader(viewer))).await?;
    Ok(Some((channel.topic.clone(), page.messages)))
}

async fn create_message(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    headers: HeaderMap,
    Body(body): Body<CreateBody>,
) -> Result<Response, ApiError> {
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    access.require_send()?;
    let own_host = previews::request_host(&headers);
    let created = |sent: Written| (StatusCode::CREATED, Json(sent)).into_response();
    let again = |sent: Message| Json(sent).into_response();
    let Some(nonce) = body.nonce else {
        let sent = send_message(
            state,
            user,
            channel_id,
            access,
            own_host,
            body,
            Sending::Message,
        )
        .await?;
        return Ok(created(sent));
    };
    // A send repeated by a client that could not tell whether the first
    // one arrived (GEL-306) answers with that message, before the checks
    // and side effects of a new one: its uploads are bound by now.
    let (db, author) = (state.db.clone(), access.reader(user.id));
    if let Some(sent) = sent_before(&db, channel_id, author, nonce).await? {
        return Ok(again(sent));
    }
    match send_message(
        state,
        user,
        channel_id,
        access,
        own_host,
        body,
        Sending::Message,
    )
    .await
    {
        // The same attempt, sent again while this one ran, was written
        // first; the unique index fails this insert, or its uploads are
        // bound already.
        Err(err) => match sent_before(&db, channel_id, author, nonce).await? {
            Some(sent) => Ok(again(sent)),
            None => Err(err),
        },
        Ok(sent) => Ok(created(sent)),
    }
}

/// The parts of a [`CreateBody`] that [`check_draft`] let through.
struct Checked {
    /// The text as it is stored; a poll's is its question.
    content: String,
    poll: Option<polls::NewPoll>,
    attachment_ids: Vec<Uuid>,
    descriptions: Vec<(Uuid, Option<String>)>,
    gif: Option<Gif>,
    /// What is forwarded (GEL-151): `content` and `gif` are its, and it
    /// brings its files.
    forward: Option<forwards::Source>,
}

impl Checked {
    /// What links pages: a poll's question is plain text.
    fn formatted(&self) -> &str {
        if self.poll.is_some() {
            ""
        } else {
            &self.content
        }
    }

    /// What mentions people. A forward is not addressed to those its
    /// original named.
    fn mentioning(&self) -> &str {
        if self.forward.is_some() {
            ""
        } else {
            self.formatted()
        }
    }

    fn files(&self) -> bool {
        !self.attachment_ids.is_empty() || self.forward.as_ref().is_some_and(|source| source.files)
    }

    fn draft(&self) -> crate::dms::request::Draft<'_> {
        crate::dms::request::Draft {
            content: &self.content,
            files: self.files(),
            gif: self.gif.is_some(),
            poll: self.poll.is_some(),
        }
    }
}

/// What a new message has to pass before anything is written or a limit is
/// used up, for one sent now and for one to be scheduled (GEL-96). `held`
/// is the scheduled message whose files these are, when it is being sent.
async fn check_draft(
    state: &AppState,
    user: &User,
    channel_id: Uuid,
    access: &MessagingChannel,
    body: &CreateBody,
    held: Option<Uuid>,
) -> Result<Checked, ApiError> {
    if let Some(id) = body.forward_of {
        return check_forward(state, user, channel_id, access, body, id).await;
    }
    let mut errors = FieldErrors::new();
    let content = validate::content_optional(&body.content, &mut errors);
    let attachment_ids =
        crate::attachments::validate::attachment_ids(&body.attachment_ids, &mut errors);
    let descriptions =
        crate::attachments::validate::descriptions(&body.attachment_descriptions, &mut errors);
    validate::finish(errors)?;
    let content = content.expect("validated");
    let attachment_ids = attachment_ids.expect("validated");
    let descriptions = descriptions.expect("validated");
    let poll = match &body.poll {
        Some(_) if !content.is_empty() || !attachment_ids.is_empty() || body.gif.is_some() => {
            return Err(ApiError::Validation(FieldErrors::from([(
                "poll",
                "exclusive",
            )])));
        }
        Some(poll) => Some(polls::validate(poll)?),
        None => None,
    };
    // Before anything is spent: the uploads stay, no `@everyone` is used.
    within_mention_limit(&state.db, access, &content).await?;
    let content = poll.as_ref().map_or(content, |poll| poll.question.clone());
    if descriptions
        .iter()
        .any(|(id, _)| !attachment_ids.contains(id))
    {
        return Err(ApiError::Validation(FieldErrors::from([(
            "attachment_descriptions",
            "invalid",
        )])));
    }
    if body
        .attachment_spoilers
        .keys()
        .any(|id| !attachment_ids.contains(id))
    {
        return Err(ApiError::Validation(FieldErrors::from([(
            "attachment_spoilers",
            "invalid",
        )])));
    }
    let draft = crate::dms::request::Draft {
        content: &content,
        files: !attachment_ids.is_empty(),
        gif: body.gif.is_some(),
        poll: poll.is_some(),
    };
    if let MessagingChannel::Dm { .. } = access {
        crate::dms::request::precheck(&state.db, channel_id, user.id, &draft).await?;
    }
    // Resolving asks Klipy (up to its 8 s timeout) before the channel lock
    // is taken, so a slow provider holds only this request, not the channel.
    let gif = match &body.gif {
        Some(pick) => Some(resolve_gif(state, user.id, pick, &attachment_ids).await?),
        None => None,
    };
    if content.is_empty() && attachment_ids.is_empty() && gif.is_none() {
        return Err(ApiError::Validation(FieldErrors::from([(
            "content", "required",
        )])));
    }
    if !attachment_ids.is_empty() {
        access.require_send_files()?;
    }
    // A voice message is a message of its own (GEL-309).
    if (attachment_ids.len() > 1 || !content.is_empty())
        && attachments::voice::any(&state.db, &attachment_ids).await?
    {
        return Err(voice_stands_alone());
    }

    // The store is asked before the channel lock (see `check_uploads`).
    if let Err(err) = attachments::check_uploads(
        &state.db,
        &state.store,
        state.limits.attachments,
        channel_id,
        user.id,
        &attachment_ids,
        held,
    )
    .await
    {
        discard_uploads(state, channel_id, user.id, &attachment_ids).await;
        return Err(err);
    }
    // Alt texts only for pictures, also before the mentions, so a send that
    // fails on them does not use up an `@everyone` either. The uploads are
    // fine and stay.
    if !descriptions.is_empty() {
        let pictures: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM attachments WHERE id = ANY($1) AND content_type = ANY($2)",
        )
        .bind(&attachment_ids)
        .bind(&attachments::validate::IMAGE_TYPES[..])
        .fetch_all(&state.db)
        .await?;
        if descriptions.iter().any(|(id, _)| !pictures.contains(id)) {
            return Err(ApiError::Validation(FieldErrors::from([(
                "attachment_descriptions",
                "invalid",
            )])));
        }
    }
    Ok(Checked {
        content,
        poll,
        attachment_ids,
        descriptions,
        gif,
        forward: None,
    })
}

/// [`check_draft`] for a forward (GEL-151): its text and files passed the
/// checks of a message when the original was sent.
async fn check_forward(
    state: &AppState,
    user: &User,
    channel_id: Uuid,
    access: &MessagingChannel,
    body: &CreateBody,
    id: Uuid,
) -> Result<Checked, ApiError> {
    let mut source = forwards::source(&state.db, user.id, id, body).await?;
    let checked = Checked {
        content: std::mem::take(&mut source.content),
        poll: None,
        attachment_ids: Vec::new(),
        descriptions: Vec::new(),
        gif: source.gif.take(),
        forward: Some(source),
    };
    if let MessagingChannel::Dm { .. } = access {
        crate::dms::request::precheck(&state.db, channel_id, user.id, &checked.draft()).await?;
    }
    if checked.files() {
        access.require_send_files()?;
    }
    Ok(checked)
}

/// Writes a new message and tells everyone. `own_host` is the instance's
/// host name, whose links get no preview.
pub(crate) async fn send_message(
    state: AppState,
    user: User,
    channel_id: Uuid,
    access: MessagingChannel,
    own_host: Option<String>,
    body: CreateBody,
    sending: Sending<'_>,
) -> Result<Written, ApiError> {
    let due = match sending {
        Sending::Scheduled(due) => Some(due),
        Sending::Message | Sending::Post(_) => None,
    };
    if let Some(post) = access.post() {
        posts::require_open(&state.db, post.id).await?;
    }
    let held = due.map(|due| due.id);
    let checked = check_draft(&state, &user, channel_id, &access, &body, held).await?;
    let Checked {
        content,
        poll,
        attachment_ids,
        descriptions,
        gif,
        forward,
    } = &checked;
    let reply_mention = body.reply_mention.unwrap_or(true);
    let replied = match body.reply_to {
        Some(id) if reply_mention => {
            replies::mentioned_author(&state.db, channel_id, id, access.history_from()).await?
        }
        _ => None,
    };
    // After the uploads check: a send that fails on its files does not use
    // up an `@everyone` of the limit.
    let mentioned = match mentions::resolve(
        &state,
        &access,
        user.id,
        checked.mentioning(),
        mentions::Granted::default(),
        replied,
    )
    .await
    {
        Ok(mentioned) => mentioned,
        Err(err) => {
            discard_uploads(&state, channel_id, user.id, attachment_ids).await;
            return Err(err);
        }
    };

    let mut tx = state.db.begin().await?;
    // Read before the channel lock, which everyone who writes here waits for.
    let activity = match access.server_id() {
        Some(server) => stats::due(&mut tx, server, user.id).await?,
        None => stats::Due::default(),
    };
    let access = lock_access(&mut tx, channel_id, user.id).await?;
    match sending {
        Sending::Post(_) => access.require_post()?,
        Sending::Message | Sending::Scheduled(_) => access.require_send()?,
    }
    if checked.files() {
        access.require_send_files()?;
    }
    if let Some(due) = due {
        due.claim(&mut tx).await?;
    }
    let gate = match &access {
        MessagingChannel::Dm { .. } => {
            match crate::dms::request::gate(&mut tx, channel_id, user.id, &checked.draft()).await {
                Ok(gate) => gate,
                Err(err) => {
                    tx.rollback().await?;
                    discard_uploads(&state, channel_id, user.id, attachment_ids).await;
                    return Err(err);
                }
            }
        }
        // A group has no requests, and a block there only folds messages
        // on the clients, as on a server.
        MessagingChannel::Server { .. } | MessagingChannel::Group { .. } => {
            crate::dms::request::Gate::Open
        }
    };
    let sender_only = gate == crate::dms::request::Gate::SenderOnly;
    // An answer the peer can read must not quote one they cannot (#619).
    let reply_to = match body.reply_to {
        Some(id) if !sender_only => {
            let hidden: Option<bool> =
                sqlx::query_scalar("SELECT sender_only FROM messages WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await?;
            (hidden != Some(true)).then_some(id)
        }
        other => other,
    };
    let suppress_embeds = forward
        .as_ref()
        .is_some_and(|source| source.suppress_embeds);
    // The channel the message is in: a post's own, not its forum's.
    let written_to = match (sending, &access) {
        (Sending::Post(new), MessagingChannel::Server { channel, .. }) => {
            posts::insert_channel(&mut tx, channel, new).await?
        }
        _ => channel_id,
    };
    // Before the message draws its revision: the list has the DM again when
    // the message comes.
    if let MessagingChannel::Dm { .. } = &access {
        crate::dms::reopen(&mut tx, channel_id, sender_only.then_some(user.id)).await?;
    }
    let row = sqlx::query_as::<_, MessageInsert>(
        concat!(
            "INSERT INTO messages (channel_id, author_id, content, gif, mentions, mentions_everyone, reply_to, here_users, sender_only, hidden_mentions, client_nonce, mention_roles, reply_mention, \
                  forward_channel_id, forward_message_id, forward_created_at, suppress_embeds, revision, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, nextval('gateway_revision_seq'), ", sent_now!(), ") \
             RETURNING id, channel_id, content, created_at, edited_at, revision, created_order, gif, mentions, hidden_mentions, mentions_everyone, mention_roles"
        ),
    )
    .bind(written_to)
    .bind(user.id)
    .bind(content)
    .bind(gif.as_ref().map(sqlx::types::Json))
    .bind(&mentioned.users)
    .bind(mentioned.everyone)
    .bind(reply_to)
    .bind(&mentioned.here_users)
    .bind(sender_only)
    .bind(&mentioned.hidden)
    .bind(body.nonce)
    .bind(&mentioned.roles)
    .bind(reply_to.is_some() && reply_mention)
    .bind(forward.as_ref().map(|source| source.origin_channel))
    .bind(forward.as_ref().map(|source| source.origin_message))
    .bind(forward.as_ref().map(|source| source.origin_created_at))
    .bind(suppress_embeds)
    .fetch_one(&mut *tx)
    .await?;
    let bound =
        attachments::bind_to_message(&mut tx, row.id, channel_id, user.id, attachment_ids, held)
            .await;
    let bound = match bound {
        Ok(bound) => bound,
        Err(err) => {
            tx.rollback().await?;
            discard_uploads(&state, channel_id, user.id, attachment_ids).await;
            return Err(err);
        }
    };
    // Alt texts only for pictures; a text on another file fails the send
    // but keeps the uploads, which are fine.
    let mut bound = if descriptions.is_empty() {
        bound
    } else {
        attachments::describe(&mut tx, row.id, descriptions).await?;
        with_descriptions(bound, descriptions)
    };
    if attachments::mark_spoilers(&mut tx, row.id, &body.attachment_spoilers).await? {
        for attachment in &mut bound {
            if let Some(spoiler) = body.attachment_spoilers.get(&attachment.id) {
                attachment.spoiler = *spoiler;
            }
        }
    }
    if let Some(source) = forward {
        bound = attachments::share(&mut tx, source.id, row.id, channel_id, user.id).await?;
        // Its files were removed or it was deleted since it was read.
        if source.files && bound.is_empty() {
            return Err(forwards::gone());
        }
    }
    if let Some(due) = due {
        due.remove(&mut tx).await?;
    }
    if let MessagingChannel::Server { member, channel } = &access {
        if activity.touch {
            membership::touch(&mut tx, member.server.id, user.id).await?;
        }
        // The statistics count people (GEL-292).
        if !user.bot {
            if activity.active {
                stats::active(&mut tx, member.server.id, user.id).await?;
            }
            stats::message(&mut tx, channel.parent_id.unwrap_or(channel.id)).await?;
        }
    }
    let mut message = row.into_message(&user);
    message.attachments = bound;
    message.nonce = body.nonce;
    if let Some(poll) = poll {
        message.poll = polls::insert(&mut tx, message.id, user.id, poll).await?;
    }
    if let Some(source) = forward {
        message.forward = Some(Forward {
            created_at: source.origin_created_at,
            origin: forwards::origins(&mut *tx, &[message.id], user.id)
                .await?
                .remove(&message.id),
        });
    }
    message.sender_only = sender_only;
    let follows = match sending {
        Sending::Post(new) => {
            posts::insert(&mut tx, new, &message).await?;
            Follows::only(user.id)
        }
        _ if access.post().is_some() => posts::replied(&mut tx, &message).await?,
        _ => Follows::default(),
    };
    // It has its revision, and neither reactions nor link previews yet.
    if reply_to.is_some() {
        replies::for_messages(&mut *tx, std::slice::from_mut(&mut message), None).await?;
    }
    enqueue_event(
        &mut tx,
        access.event_server_id(),
        EventKind::C,
        &mut message,
        Some(access.reader(user.id)),
    )
    .await?;
    tx.commit().await?;
    info!(channel_id = %written_to, message_id = %message.id, "message created");
    attachments::media::wake(&state, &message.attachments);
    if let (Some(_), Some(pick), Some(gifs)) = (&message.gif, &body.gif, &state.gifs) {
        // The slug as Klipy handed it out, search token included: the
        // token ties the share to the search that found it.
        gifs.shared(pick.slug.trim(), pick.query.trim(), user.id);
    }
    delivery::wake(&state);
    let server = access.server_id();
    match gate {
        crate::dms::request::Gate::Open => crate::push::announce(
            &state,
            &message,
            server,
            written_to != channel_id || access.post().is_some(),
        ),
        // Nobody else hears of it (#619).
        crate::dms::request::Gate::SenderOnly => {}
        crate::dms::request::Gate::Request {
            to,
            announce,
            silent,
        } => {
            if announce {
                crate::push::invite(
                    &state,
                    to,
                    &user.name,
                    crate::push::Invite::Message {
                        channel: channel_id,
                        message: message.id,
                    },
                );
            }
            if !silent {
                // The first message is news, as its push is (GEL-242).
                let n = announce.then(|| {
                    RequestNotice::new(
                        RequestEvent::Incoming,
                        crate::friends::Person::from(&user),
                        Some(channel_id),
                    )
                });
                crate::dms::publish(&state, to, UserFrame::MessageRequests { n }).await;
            }
        }
    }
    // Without `embed_links` the author's links stay plain (GEL-329).
    if access.embeds_links() && !suppress_embeds {
        previews::enqueue(
            &state,
            user.id,
            previews::Job {
                message_id: message.id,
                channel_id: written_to,
                server_id: access.event_server_id(),
                urls: preview_urls(checked.formatted()),
                own_host,
            },
        );
    }
    if let Some(post) = posts::PostRef::of(sending, &access, written_to) {
        posts::changed(&state, &post).await;
        posts::follows_changed(&state, &follows).await;
        posts::announce_mentions(&state, &post, &message, &message.mentions, &follows).await;
    }
    Ok(Written {
        message,
        dropped_mentions: mentioned.dropped,
    })
}

/// `422 too_many_mentions` for a server message naming more users and
/// roles than the server allows (GEL-154); DMs have no limit.
async fn within_mention_limit(
    db: &PgPool,
    access: &MessagingChannel,
    content: &str,
) -> Result<(), ApiError> {
    let MessagingChannel::Server { member, .. } = access else {
        return Ok(());
    };
    let named = mentions::parse(content).named;
    // No limit is that low: most messages need no read.
    if named <= usize::from(safety::MENTION_LIMIT_MIN) {
        return Ok(());
    }
    Safety::load(db, member.server.id)
        .await?
        .allow_mentions(named, safety::exempt(member))
}

/// A voice message takes no text and no other file (GEL-309).
fn voice_stands_alone() -> ApiError {
    ApiError::Validation(FieldErrors::from([("attachment_ids", "exclusive")]))
}

/// `attachments` with the alt texts just written.
fn with_descriptions(
    mut attachments: Vec<attachments::Attachment>,
    texts: &[(Uuid, Option<String>)],
) -> Vec<attachments::Attachment> {
    for attachment in &mut attachments {
        if let Some((_, text)) = texts.iter().find(|(id, _)| *id == attachment.id) {
            attachment.description = text.clone();
        }
    }
    attachments
}

/// An edit leaves nothing of the message: the author has to delete it.
fn nothing_left() -> ApiError {
    ApiError::Validation(FieldErrors::from([("content", "required")]))
}

/// Quarantine only this uploader's invalid objects, after any rollback; no
/// physical delete can damage a rolled-back message transaction.
async fn discard_uploads(state: &AppState, channel_id: Uuid, user_id: Uuid, ids: &[Uuid]) {
    if let Err(cleanup_error) =
        attachments::cleanup::discard_mismatches(state, channel_id, user_id, ids).await
    {
        warn!(error=?cleanup_error, "invalid upload quarantine deferred to expiry cleanup");
    }
}

async fn update_message(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(message_id): Id,
    headers: HeaderMap,
    Body(body): Body<UpdateBody>,
) -> Result<Response, ApiError> {
    let (access, current) = message_for(&state.db, message_id, user.id).await?;
    if current.author.id != user.id {
        return Err(ApiError::Forbidden("You can only edit your own messages."));
    }
    for (field, fixed) in [
        ("poll", current.poll.is_some()),
        ("system", current.system.is_some()),
        ("forward", current.forward.is_some()),
    ] {
        if fixed {
            return Err(ApiError::Validation(FieldErrors::from([(
                field,
                "not_editable",
            )])));
        }
    }
    access.require_send()?;

    let mut errors = FieldErrors::new();
    let content = match &body.content {
        Some(raw) => validate::content_optional(raw, &mut errors),
        None => Some(current.content.clone()),
    };
    let descriptions =
        crate::attachments::validate::descriptions(&body.attachment_descriptions, &mut errors);
    validate::finish(errors)?;
    let content = content.expect("validated");
    let mut descriptions = descriptions.expect("validated");
    descriptions.retain(|(id, _)| !body.remove_attachment_ids.contains(id));
    let (removed, kept): (Vec<&Attachment>, Vec<&Attachment>) = current
        .attachments
        .iter()
        .partition(|a| body.remove_attachment_ids.contains(&a.id));

    if content.is_empty() && kept.is_empty() && current.gif.is_none() {
        return Err(nothing_left());
    }
    if !content.is_empty() && kept.iter().any(|a| a.voice.is_some()) {
        return Err(voice_stands_alone());
    }
    if descriptions.iter().any(|(id, _)| {
        !current
            .attachments
            .iter()
            .any(|a| a.id == *id && crate::attachments::validate::is_image(&a.content_type))
    }) {
        return Err(ApiError::Validation(FieldErrors::from([(
            "attachment_descriptions",
            "invalid",
        )])));
    }
    let texts_change = descriptions.iter().any(|(id, text)| {
        current
            .attachments
            .iter()
            .any(|a| a.id == *id && a.description != *text)
    });

    let spoilers: BTreeMap<Uuid, bool> = kept
        .iter()
        .filter_map(|a| {
            let spoiler = *body.attachment_spoilers.get(&a.id)?;
            (spoiler != a.spoiler).then_some((a.id, spoiler))
        })
        .collect();

    if content == current.content && !texts_change && spoilers.is_empty() && removed.is_empty() {
        return Ok(Json(current).into_response());
    }
    let files = FileEdit {
        descriptions,
        spoilers,
        removed: removed.iter().map(|a| a.id).collect(),
    };
    // Attachments only, also with the text sent along unchanged, as the apps do.
    if content == current.content {
        let message = edit_files_only(
            &state,
            user.id,
            message_id,
            current.channel_id,
            current.sender_only,
            &files,
        )
        .await?;
        if let Some(post) = access.post() {
            posts::changed(&state, &post).await;
        }
        return Ok(Json(message).into_response());
    }
    // Before the mentions are resolved, which may use an `@everyone`.
    within_mention_limit(&state.db, &access, &content).await?;

    // An edit names its mentions anew. Only a mention still unread counts:
    // one added to a message the user has read stays read.
    // What everyone reads, also where the author reads their own (GEL-21).
    let (here_users, hidden, shared, reply_to, reply_mention): (
        Option<Vec<Uuid>>,
        Vec<Uuid>,
        String,
        Option<Uuid>,
        bool,
    ) = sqlx::query_as(
        "SELECT here_users, hidden_mentions, content, reply_to, reply_mention \
         FROM messages WHERE id = $1",
    )
    .bind(message_id)
    .fetch_optional(&state.db)
    .await?
    .unwrap_or_default();
    // The reply keeps mentioning the original's author (GEL-228).
    let replied = match reply_to {
        Some(id) if reply_mention => {
            replies::mentioned_author(&state.db, current.channel_id, id, access.history_from())
                .await?
        }
        _ => None,
    };
    // Whom the reply reached is not `@here`'s (`Granted::of`).
    let earlier: Vec<Uuid> = current
        .mentions
        .iter()
        .filter(|id| Some(**id) != replied)
        .copied()
        .collect();
    let granted = mentions::Granted::of(
        &shared,
        current.mention_everyone,
        &earlier,
        here_users.as_deref(),
        &hidden,
    );
    if let MessagingChannel::Dm { .. } = access {
        crate::dms::request::precheck(
            &state.db,
            current.channel_id,
            user.id,
            &crate::dms::request::Draft {
                content: &content,
                files: false,
                gif: false,
                poll: false,
            },
        )
        .await?;
    }
    let mentioned = mentions::resolve(&state, &access, user.id, &content, granted, replied).await?;
    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, current.channel_id, user.id).await?;
    access.require_send()?;
    let edit = match access {
        MessagingChannel::Dm { .. } => {
            crate::dms::request::check_edit(
                &mut tx,
                current.channel_id,
                user.id,
                &content,
                current.sender_only,
            )
            .await?
        }
        MessagingChannel::Server { .. } | MessagingChannel::Group { .. } => {
            crate::blocks::Edit::Message
        }
    };
    if edit == crate::blocks::Edit::OwnView {
        let server = access.event_server_id();
        return own_edit(
            &state,
            tx,
            server,
            user.id,
            message_id,
            Some(&content),
            &files,
        )
        .await
        .map(|message| Json(message).into_response());
    }
    // GEL-217: whom the edit mentions for the first time. Locked, so two
    // edits at once cannot both announce the same mention.
    let mentioned_now = match access {
        MessagingChannel::Server { .. } => {
            let before: Vec<Uuid> = sqlx::query_scalar(
                "SELECT announced_mentions || mentions || hidden_mentions \
                 FROM messages WHERE id = $1 FOR UPDATE",
            )
            .bind(message_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::NotFound)?;
            mentioned.named_anew(&content, &before)
        }
        // Every message of a DM or a group is meant for the others already.
        MessagingChannel::Dm { .. } | MessagingChannel::Group { .. } => Vec::new(),
    };
    // Only a new text marks the message edited; alt texts alone do not.
    // The text is everyone's now, also for an author who kept their own
    // (GEL-21), and so are the alt texts it sets. New is measured against
    // what the author read: going back to the shared text is an edit too.
    let mut row = sqlx::query_as::<_, MessageInsert>(
        "UPDATE messages SET content = $2, \
             edited_at = CASE WHEN COALESCE(sender_only_content, content) IS DISTINCT FROM $2 \
                 THEN now() ELSE edited_at END, \
             mentions = $3, mentions_everyone = $4, here_users = $5, hidden_mentions = $6, \
             mention_roles = $8, \
             announced_mentions = ARRAY(SELECT DISTINCT unnest(announced_mentions || mentions || hidden_mentions)), \
             sender_only_content = NULL, sender_only_edited_at = NULL, \
             sender_only_descriptions = NULLIF(sender_only_descriptions - $7::text[], '{}'::jsonb) \
         WHERE id = $1 \
         RETURNING id, channel_id, content, created_at, edited_at, revision, created_order, gif, mentions, hidden_mentions, mentions_everyone, \
                   mention_roles, sender_only_descriptions AS own_descriptions",
    )
    .bind(message_id)
    .bind(&content)
    .bind(&mentioned.users)
    .bind(mentioned.everyone)
    .bind(&mentioned.here_users)
    .bind(&mentioned.hidden)
    .bind(described_ids(&files.descriptions))
    .bind(&mentioned.roles)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    // Previews of links the edit removed go now; new links get theirs from
    // the worker, as on send.
    let urls = preview_urls(&row.content);
    let kept: Vec<String> = urls.iter().map(|url| url.as_str().to_owned()).collect();
    sqlx::query(
        "DELETE FROM message_previews mp USING link_previews lp \
         WHERE mp.preview_id = lp.id AND mp.message_id = $1 AND NOT (lp.url = ANY($2))",
    )
    .bind(message_id)
    .bind(&kept)
    .execute(&mut *tx)
    .await?;
    let suppressed: bool = sqlx::query_scalar("SELECT suppress_embeds FROM messages WHERE id = $1")
        .bind(message_id)
        .fetch_one(&mut *tx)
        .await?;
    attachments::describe(&mut tx, message_id, &files.descriptions).await?;
    attachments::mark_spoilers(&mut tx, message_id, &files.spoilers).await?;
    if let Some(edited_at) = remove_files(&mut tx, message_id, &files.removed).await? {
        row.edited_at = Some(edited_at);
    }
    if content.is_empty() {
        require_something_left(&mut tx, message_id).await?;
    }
    let mut message = row.into_message(&user);
    message.sender_only = current.sender_only;
    message.mentioned_now = mentioned_now;
    // Read under the lock: a concurrent alt edit may have changed others.
    message.attach(attachments::for_message(&mut *tx, message_id).await?);
    persist_event(
        &mut tx,
        access.event_server_id(),
        EventKind::E,
        &mut message,
        Some(access.reader(user.id)),
    )
    .await?;
    // The event shows open reactions; the answer the caller's hidden ones too.
    reactions::populate_for(&mut tx, &mut message, Some(user.id)).await?;
    tx.commit().await?;
    delivery::wake(&state);
    if let MessagingChannel::Server { member, .. } = &access {
        crate::push::announce_mentions(&state, &message, member.server.id);
    }
    if let Some(post) = access.post() {
        posts::changed(&state, &post).await;
        let follows = posts::Follows::default();
        posts::announce_mentions(&state, &post, &message, &message.mentioned_now, &follows).await;
    }
    if !suppressed && access.embeds_links() {
        previews::enqueue(
            &state,
            user.id,
            previews::Job {
                message_id,
                channel_id: message.channel_id,
                server_id: access.event_server_id(),
                urls,
                own_host: previews::request_host(&headers),
            },
        );
    }
    let written = Written {
        message,
        dropped_mentions: mentioned.dropped,
    };
    Ok(Json(written).into_response())
}

/// Takes `removed` off the message for everyone (GEL-108), each with the alt
/// text its author kept for themselves (GEL-21); the `attachment_cleanup`
/// trigger queues the files. It marks the message edited: returns when, or
/// `None` if none of them was there any more.
async fn remove_files(
    tx: &mut sqlx::PgConnection,
    message_id: Uuid,
    removed: &[Uuid],
) -> Result<Option<DateTime<Utc>>, ApiError> {
    if removed.is_empty() {
        return Ok(None);
    }
    let gone = sqlx::query("DELETE FROM attachments WHERE message_id = $1 AND id = ANY($2)")
        .bind(message_id)
        .bind(removed)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if gone == 0 {
        return Ok(None);
    }
    let keys: Vec<String> = removed.iter().map(Uuid::to_string).collect();
    let edited_at = sqlx::query_scalar(
        "UPDATE messages SET edited_at = now(), \
             sender_only_edited_at = CASE WHEN sender_only_edited_at IS NOT NULL THEN now() END, \
             sender_only_descriptions = NULLIF(sender_only_descriptions - $2::text[], '{}'::jsonb) \
         WHERE id = $1 RETURNING edited_at",
    )
    .bind(message_id)
    .bind(keys)
    .fetch_one(&mut *tx)
    .await?;
    Ok(Some(edited_at))
}

/// Under the channel lock, after an edit's writes: of two edits at once, one
/// emptying the text and one removing the last attachment, the second is
/// refused.
async fn require_something_left(
    tx: &mut sqlx::PgConnection,
    message_id: Uuid,
) -> Result<(), ApiError> {
    let left: bool = sqlx::query_scalar(
        "SELECT COALESCE(sender_only_content, content) <> '' OR gif IS NOT NULL \
             OR EXISTS (SELECT 1 FROM attachments WHERE message_id = m.id) \
         FROM messages m WHERE id = $1",
    )
    .bind(message_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if left { Ok(()) } else { Err(nothing_left()) }
}

/// An edit of attachments only: the text, its mentions and previews stay as
/// they are, and the message sent out is the one read under the lock, so
/// a concurrent text edit is neither reverted nor shown stale.
async fn edit_files_only(
    state: &AppState,
    user_id: Uuid,
    message_id: Uuid,
    channel_id: Uuid,
    sender_only: bool,
    files: &FileEdit,
) -> Result<Message, ApiError> {
    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, channel_id, user_id).await?;
    access.require_send()?;
    // A DM closed by a block takes no edits from the blocker, alt texts
    // included (#565); the one blocked edits as ever (#619, GEL-21).
    if let MessagingChannel::Dm { .. } = access
        && crate::blocks::in_dm(&mut *tx, channel_id, user_id)
            .await?
            .edit(sender_only)?
            == crate::blocks::Edit::OwnView
    {
        let server = access.event_server_id();
        return own_edit(state, tx, server, user_id, message_id, None, files).await;
    }
    let described = attachments::describe(&mut tx, message_id, &files.descriptions).await?;
    let marked = attachments::mark_spoilers(&mut tx, message_id, &files.spoilers).await?;
    // The texts set are everyone's now, also the author's (GEL-21).
    let own_changed = sqlx::query(
        "UPDATE messages \
         SET sender_only_descriptions = NULLIF(sender_only_descriptions - $2::text[], '{}'::jsonb) \
         WHERE id = $1 AND sender_only_descriptions ?| $2::text[]",
    )
    .bind(message_id)
    .bind(described_ids(&files.descriptions))
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    let removed = remove_files(&mut tx, message_id, &files.removed)
        .await?
        .is_some();
    if removed {
        require_something_left(&mut tx, message_id).await?;
    }
    if described || marked || removed {
        let reader = access.reader(user_id);
        let message = publish_shared(&mut tx, access.event_server_id(), reader, message_id).await?;
        tx.commit().await?;
        delivery::wake(state);
        return Ok(message);
    }
    if own_changed {
        // Only the author's view changed: nothing goes out to anyone else.
        let message = publish_own(&mut tx, access.event_server_id(), user_id, message_id).await?;
        tx.commit().await?;
        delivery::wake(state);
        return Ok(message);
    }
    // Someone else's request already made these changes.
    let mut message = read_locked(&mut tx, message_id, user_id).await?;
    tx.rollback().await?;
    let reader = Some(access.reader(user_id));
    replies::for_messages(&state.db, std::slice::from_mut(&mut message), reader).await?;
    previews::for_messages(&state.db, std::slice::from_mut(&mut message)).await?;
    Ok(message)
}

/// The message as its author `user_id` reads it, with its attachments, for
/// an edit that holds the channel lock.
async fn read_locked(
    tx: &mut sqlx::PgConnection,
    message_id: Uuid,
    user_id: Uuid,
) -> Result<Message, ApiError> {
    let row = sqlx::query_as::<_, MessageRow>(MESSAGE_BY_ID_SQL)
        .bind(message_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    let mut message = Message::from(row);
    message.attach(attachments::for_message(&mut *tx, message_id).await?);
    Ok(message)
}

/// After a change to a message's attachments: queues the edit event for
/// everyone and returns the message as `reader`, its author, reads it.
async fn publish_shared(
    tx: &mut sqlx::PgConnection,
    server: Uuid,
    reader: Reader,
    message_id: Uuid,
) -> Result<Message, ApiError> {
    let mut message = read_locked(tx, message_id, reader.id).await?;
    persist_event(tx, server, EventKind::E, &mut message, Some(reader)).await?;
    // The event shows open reactions; the answer the caller's hidden ones too.
    reactions::populate_for(tx, &mut message, Some(reader.id)).await?;
    Ok(message)
}

/// GEL-21: an edit by the one blocked of a message the blocker has seen
/// (#619), of the text (`content`) and/or attachments, under the channel
/// lock in `tx`. Texts are stored as the author's own view: the blocker keeps
/// what they saw, also after an unblock. Its event reaches the author's
/// sockets alone ([`crate::gateway::protocol::AUTHOR_ONLY`]); like a
/// sender-only message it brings no mentions, pushes or link previews.
///
/// A removed attachment (GEL-108) is gone for both, as a deleted message is
/// under a block: its file no longer exists. A spoiler mark (GEL-112) is
/// shared as well: the blocker keeps the file, only covered or not. That
/// event goes to both, each side with its own text.
async fn own_edit(
    state: &AppState,
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    server: Uuid,
    user_id: Uuid,
    message_id: Uuid,
    content: Option<&str>,
    files: &FileEdit,
) -> Result<Message, ApiError> {
    let texts: BTreeMap<Uuid, Option<String>> = files.descriptions.iter().cloned().collect();
    sqlx::query(
        "UPDATE messages SET \
             sender_only_edited_at = CASE WHEN $2::text IS NOT NULL \
                 AND COALESCE(sender_only_content, content) IS DISTINCT FROM $2 \
                 THEN now() ELSE sender_only_edited_at END, \
             sender_only_content = COALESCE($2, sender_only_content), \
             sender_only_descriptions = CASE WHEN $3::jsonb = '{}'::jsonb \
                 THEN sender_only_descriptions \
                 ELSE COALESCE(sender_only_descriptions, '{}'::jsonb) || $3::jsonb END \
         WHERE id = $1",
    )
    .bind(message_id)
    .bind(content)
    .bind(sqlx::types::Json(&texts))
    .execute(&mut *tx)
    .await?;
    let removed = remove_files(&mut tx, message_id, &files.removed)
        .await?
        .is_some();
    if removed || content == Some("") {
        require_something_left(&mut tx, message_id).await?;
    }
    let marked = attachments::mark_spoilers(&mut tx, message_id, &files.spoilers).await?;
    let message = if removed || marked {
        // DMs show their whole history.
        let reader = Reader {
            id: user_id,
            from: None,
        };
        publish_shared(&mut tx, server, reader, message_id).await?
    } else {
        publish_own(&mut tx, server, user_id, message_id).await?
    };
    tx.commit().await?;
    delivery::wake(state);
    Ok(message)
}

/// GEL-21: after a change to the author's own view of a message only, gives
/// it a revision of its own, so the author's clients take it over what they
/// hold while everyone else keeps the one they read, and queues its event
/// for the author's sockets alone. Returns the message as the author reads it.
async fn publish_own(
    tx: &mut sqlx::PgConnection,
    server: Uuid,
    user_id: Uuid,
    message_id: Uuid,
) -> Result<Message, ApiError> {
    let revision = delivery::revision(&mut *tx).await?;
    sqlx::query("UPDATE messages SET sender_only_revision = $2 WHERE id = $1")
        .bind(message_id)
        .bind(revision)
        .execute(&mut *tx)
        .await?;
    let mut message = read_locked(tx, message_id, user_id).await?;
    // Own views live in DMs, which show their whole history.
    let reader = Some(Reader {
        id: user_id,
        from: None,
    });
    replies::for_messages(&mut *tx, std::slice::from_mut(&mut message), reader).await?;
    previews::for_messages(&mut *tx, std::slice::from_mut(&mut message)).await?;
    let mut delta =
        serde_json::to_value(&message).map_err(|err| ApiError::Internal(err.to_string()))?;
    delta[crate::gateway::protocol::AUTHOR_ONLY] = serde_json::json!(true);
    delivery::enqueue(
        tx,
        revision,
        EventDraft {
            kind: EventKind::E,
            server_id: server,
            channel_id: Some(message.channel_id),
            entity_id: Some(message.id),
            delta: Some(delta),
        },
    )
    .await?;
    Ok(message)
}

/// The attachment ids of an edit's alt texts, as JSON keys.
fn described_ids(texts: &[(Uuid, Option<String>)]) -> Vec<String> {
    texts.iter().map(|(id, _)| id.to_string()).collect()
}

async fn delete_message(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(message_id): Id,
) -> Result<StatusCode, ApiError> {
    let user = &session.user;
    let (access, current) = message_for(&state.db, message_id, user.id).await?;
    if current.author.id != user.id {
        if session.bot.is_some() {
            return Err(ApiError::Forbidden("A bot deletes only its own messages."));
        }
        access.require_manage_messages()?;
    }

    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, current.channel_id, user.id).await?;
    if current.author.id != user.id {
        access.require_manage_messages()?;
    }
    let deleted = sqlx::query("DELETE FROM messages WHERE id = $1")
        .bind(message_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    // A concurrent delete won the channel lock first: the message is gone,
    // as asked, and its one delete event is already queued.
    if deleted == 0 {
        tx.rollback().await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    info!(
        channel_id = %current.channel_id,
        message_id = %message_id,
        "message deleted"
    );
    // Nobody else saw a sender-only message (#619): its author's other
    // devices drop it on their next history load.
    if current.sender_only {
        tx.commit().await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    let revision = delivery::revision(&mut tx).await?;
    delivery::enqueue(
        &mut tx,
        revision,
        EventDraft {
            kind: EventKind::D,
            server_id: access.event_server_id(),
            channel_id: Some(current.channel_id),
            entity_id: Some(message_id),
            delta: None,
        },
    )
    .await?;
    tx.commit().await?;
    delivery::wake(&state);
    crate::push::recall(&state, (&current).into(), access.server_id());
    if let Some(post) = access.post() {
        posts::changed(&state, &post).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// How many messages one transaction of [`delete_written_in_server`] deletes.
const DELETE_BATCH: i64 = 200;

/// A message [`delete_written_in_server`] deleted.
#[derive(FromRow)]
struct Deleted {
    id: Uuid,
    created_at: DateTime<Utc>,
    sender_only: bool,
    author_name: String,
    mentions_everyone: bool,
    mentioned: Vec<Uuid>,
    content: String,
    mention_roles: Vec<Uuid>,
    reply_to: Option<Uuid>,
    /// Some push of it may still be shown ([`crate::push::recall`]).
    pushed: bool,
}

/// Deletes `author`'s messages in the server's channels written from `since`
/// to `until` (a ban, GEL-118), each as [`delete_message`] does: a delete
/// event for the channel and a recall of its pushes, and the forum posts
/// `author` opened in that time that nobody else wrote in. One channel and up to
/// [`DELETE_BATCH`] messages per transaction, so no channel lock is held
/// long.
pub(crate) async fn delete_written_in_server(
    state: &AppState,
    server: Uuid,
    author: Uuid,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<(), ApiError> {
    loop {
        let mut tx = state.db.begin().await?;
        let channel: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "SELECT m.channel_id, c.parent_id FROM messages m JOIN channels c ON c.id = m.channel_id \
             WHERE c.server_id = $1 AND m.author_id = $2 \
               AND m.created_at BETWEEN $3 AND $4 LIMIT 1",
        )
        .bind(server)
        .bind(author)
        .bind(since)
        .bind(until)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((channel, forum)) = channel else {
            break;
        };
        delivery::lock_channel(&mut tx, channel).await?;
        let deleted: Vec<Deleted> = sqlx::query_as(
            "DELETE FROM messages m USING users u \
             WHERE u.id = m.author_id AND m.id IN (SELECT id FROM messages \
                 WHERE channel_id = $1 AND author_id = $2 \
                   AND created_at BETWEEN $3 AND $4 LIMIT $5) \
             RETURNING m.id, m.created_at, m.sender_only, u.name AS author_name, \
                 m.mentions_everyone, m.mentions || m.hidden_mentions AS mentioned, \
                 m.content, m.mention_roles, m.reply_to, \
                 EXISTS (SELECT 1 FROM push_receipts r WHERE r.message_id = m.id) AS pushed",
        )
        .bind(channel)
        .bind(author)
        .bind(since)
        .bind(until)
        .bind(DELETE_BATCH)
        .fetch_all(&mut *tx)
        .await?;
        for message in deleted.iter().filter(|message| !message.sender_only) {
            let revision = delivery::revision(&mut tx).await?;
            delivery::enqueue(
                &mut tx,
                revision,
                EventDraft {
                    kind: EventKind::D,
                    server_id: server,
                    channel_id: Some(channel),
                    entity_id: Some(message.id),
                    delta: None,
                },
            )
            .await?;
        }
        tx.commit().await?;
        delivery::wake(state);
        info!(%server, %channel, count = deleted.len(), "messages of a banned member deleted");
        if let Some(forum) = forum {
            posts::publish(state, server, forum, channel, false).await;
        }
        for message in deleted.into_iter().filter(|message| message.pushed) {
            let recalled = crate::push::Recalled {
                id: message.id,
                channel_id: channel,
                created_at: message.created_at,
                // A recall shows no picture, and no bot can be banned.
                author: Author {
                    id: author,
                    name: message.author_name,
                    avatar_url: None,
                    deleted: false,
                    bot: false,
                    webhook: false,
                },
                mention_everyone: message.mentions_everyone,
                mentioned: message.mentioned,
                content: message.content,
                mention_roles: message.mention_roles,
                reply_to: message.reply_to,
            };
            crate::push::recall(state, recalled, Some(server));
        }
    }
    let mut tx = state.db.begin().await?;
    let empty = posts::remove_empty(&mut tx, author, Some((server, since, until))).await?;
    tx.commit().await?;
    posts::announce_removed(state, &empty).await;
    Ok(())
}

/// Gives `message` a new revision and queues it as everyone reads it now.
async fn persist_event(
    db: &mut sqlx::PgConnection,
    server: Uuid,
    kind: EventKind,
    message: &mut Message,
    reader: Option<Reader>,
) -> Result<(), ApiError> {
    reactions::populate(db, message).await?;
    // The quote as everyone reads it; the answer's below (GEL-21).
    replies::for_messages(&mut *db, std::slice::from_mut(message), None).await?;
    previews::for_messages(&mut *db, std::slice::from_mut(message)).await?;
    message.revision = delivery::revision(db).await?;
    sqlx::query("UPDATE messages SET revision=$2 WHERE id=$1")
        .bind(message.id)
        .bind(message.revision)
        .execute(&mut *db)
        .await?;
    enqueue_event(db, server, kind, message, reader).await
}

/// Queues `message`, complete and with its revision, for the sockets.
async fn enqueue_event(
    db: &mut sqlx::PgConnection,
    server: Uuid,
    kind: EventKind,
    message: &mut Message,
    reader: Option<Reader>,
) -> Result<(), ApiError> {
    // A sender-only message (#619) is read by its author alone, in a DM,
    // which shows its whole history.
    let reader = if message.sender_only {
        Some(Reader {
            id: message.author.id,
            from: None,
        })
    } else {
        reader
    };
    let mut shared = message.clone();
    // Whether a reader sees the original's channel is theirs alone: each
    // socket is given its own ([`forwards::origins`]).
    if let Some(forward) = &mut shared.forward {
        forward.origin = None;
    }
    // The counts everyone reads; whom the event is about keeps their own view.
    if shared.poll.is_some() {
        shared.poll = polls::read(&mut *db, shared.id, None).await?;
    }
    if let (Some(reply), Some(reader)) = (&mut message.reply, reader) {
        reply.read_by(reader);
    }
    // A sender-only message (#619) reaches its author through the answer
    // and the history; an event would reach the peer's sockets too.
    if message.sender_only {
        return Ok(());
    }
    // Only a DM holds views of one's own (GEL-21): its event server is the
    // DM channel.
    let own = if server == shared.channel_id {
        shared_view(db, &mut shared).await?
    } else {
        None
    };
    let mut delta =
        serde_json::to_value(&shared).map_err(|err| ApiError::Internal(err.to_string()))?;
    if let Some(own) = own {
        delta[crate::gateway::protocol::AUTHOR_VIEW] = own;
    }
    // The quoted message's author reads their own text of it (GEL-21).
    if let Some(excerpt) = shared
        .reply
        .as_ref()
        .and_then(|reply| reply.own_excerpt.clone())
    {
        delta[crate::gateway::protocol::REPLY_AUTHOR_VIEW] = serde_json::json!(excerpt);
    }
    // The one whose request this is reads their own choice (GEL-90).
    if let (Some(mine), Some(reader)) = (
        message.poll.as_ref().and_then(|poll| poll.mine.as_ref()),
        reader,
    ) {
        delta[crate::gateway::protocol::POLL_VOTER] =
            serde_json::json!({ "user": reader.id, "mine": mine });
    }
    let message = &shared;
    // Everyone reads the message without the hidden mentions, also when it
    // was read for one of them; the gateway hands each their own (GEL-43).
    if !message.hidden_mentions.is_empty() {
        let hidden = &message.hidden_mentions;
        let shown: Vec<Uuid> = message
            .mentions
            .iter()
            .filter(|id| !hidden.contains(id))
            .copied()
            .collect();
        delta["mentions"] = serde_json::json!(shown);
        delta[crate::gateway::protocol::HIDDEN_MENTIONS] = serde_json::json!(hidden);
    }
    delivery::enqueue(
        db,
        message.revision,
        EventDraft {
            kind,
            server_id: server,
            channel_id: Some(message.channel_id),
            entity_id: Some(message.id),
            delta: Some(delta),
        },
    )
    .await
}

/// Writes `line` by `author` into `channel` of `server` (a group is its own,
/// GEL-311), whose channel lock the caller holds, and queues it for the
/// members' sockets. Like every system line it notifies nobody.
pub(crate) async fn write_line(
    db: &mut sqlx::PgConnection,
    server: Uuid,
    channel: Uuid,
    author: Uuid,
    line: &SystemMessage,
) -> Result<(), ApiError> {
    let id: Uuid = sqlx::query_scalar(concat!(
        "INSERT INTO messages (channel_id, author_id, content, system, created_at) \
         VALUES ($1, $2, $3, $4, ",
        sent_now!(),
        ") RETURNING id",
    ))
    .bind(channel)
    .bind(author)
    .bind(line.plain())
    .bind(sqlx::types::Json(line))
    .fetch_one(&mut *db)
    .await?;
    let mut message = stored(db, id, None).await?;
    persist_event(db, server, EventKind::C, &mut message, None).await
}

/// Message `id` as `viewer` reads it, or everyone, without its attachments.
async fn stored(
    tx: &mut PgConnection,
    id: Uuid,
    viewer: Option<Uuid>,
) -> Result<Message, ApiError> {
    let row = sqlx::query_as::<_, MessageRow>(MESSAGE_BY_ID_SQL)
        .bind(id)
        .bind(viewer)
        .fetch_one(&mut *tx)
        .await?;
    Ok(Message::from(row))
}

/// GEL-21: puts what everyone reads on `message` (text, edit time, alt
/// texts, link previews), whoever it was read for, and returns its author's
/// own view of them when they keep one, for the gateway to hand them
/// ([`crate::gateway::protocol::AUTHOR_VIEW`]).
async fn shared_view(
    db: &mut sqlx::PgConnection,
    message: &mut Message,
) -> Result<Option<serde_json::Value>, ApiError> {
    #[derive(FromRow)]
    struct Views {
        content: String,
        edited_at: Option<DateTime<Utc>>,
        own_content: Option<String>,
        own_edited_at: Option<DateTime<Utc>>,
        own_descriptions: Option<sqlx::types::Json<BTreeMap<Uuid, Option<String>>>>,
    }
    let views: Option<Views> = sqlx::query_as(
        "SELECT content, edited_at, sender_only_content AS own_content, \
                sender_only_edited_at AS own_edited_at, \
                sender_only_descriptions AS own_descriptions \
         FROM messages WHERE id = $1 \
           AND (sender_only_content IS NOT NULL OR sender_only_descriptions IS NOT NULL)",
    )
    .bind(message.id)
    .fetch_optional(&mut *db)
    .await?;
    let Some(views) = views else {
        return Ok(None);
    };
    let texts: Vec<(Uuid, Option<String>)> =
        sqlx::query_as("SELECT id, description FROM attachments WHERE message_id = $1")
            .bind(message.id)
            .fetch_all(&mut *db)
            .await?;
    for attachment in &mut message.attachments {
        if let Some((_, text)) = texts.iter().find(|(id, _)| *id == attachment.id) {
            attachment.description = text.clone();
        }
    }
    message.content = views.content.clone();
    message.edited_at = views.edited_at;
    message.own_descriptions = None;
    if std::mem::take(&mut message.own_text) {
        // Read for the author: their previews were cut to their text.
        previews::for_messages(&mut *db, std::slice::from_mut(message)).await?;
    }
    let mut own = message.clone();
    own.own_text = views.own_content.is_some();
    own.content = views.own_content.unwrap_or(views.content);
    own.edited_at = views.own_edited_at.or(views.edited_at);
    own.own_descriptions = views.own_descriptions.map(|texts| texts.0);
    own.own_descriptions();
    previews::as_written(&mut own);
    Ok(Some(serde_json::json!({
        "content": own.content,
        "edited_at": own.edited_at,
        "attachments": own.attachments,
        "previews": own.previews,
    })))
}

/// A picked GIF as stored: without files beside it, resolved by Klipy so its
/// URLs and size are Klipy's and not the client's. The lookup is a Klipy API
/// request, so it counts against the sender's `gif` bucket like a search,
/// on top of the `msg` bucket the gate already charged.
async fn resolve_gif(
    state: &AppState,
    user_id: Uuid,
    pick: &GifPick,
    attachment_ids: &[Uuid],
) -> Result<Gif, ApiError> {
    let fail = |code: &'static str| ApiError::Validation(FieldErrors::from([("gif", code)]));
    if !attachment_ids.is_empty() {
        return Err(fail("exclusive"));
    }
    let gifs = state.gifs.as_ref().ok_or_else(|| fail("unavailable"))?;
    let slug = pick.slug.trim();
    if !gifs::klipy::valid_slug(slug) || pick.query.chars().count() > gifs::QUERY_MAX {
        return Err(fail("invalid"));
    }
    gifs::rate_limit(state, user_id)?;
    gifs.resolve(slug, gifs::klipy::Size::Message)
        .await?
        .ok_or_else(|| fail("invalid"))
}

/// `DELETE /api/messages/{id}/previews`: the author (or, on a server,
/// `manage_messages`) removes the message's link previews; later edits do
/// not bring them back.
async fn suppress_previews(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(message_id): Id,
) -> Result<StatusCode, ApiError> {
    let (access, current) = message_for(&state.db, message_id, user.id).await?;
    if current.author.id != user.id {
        access.require_manage_messages()?;
    }
    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, current.channel_id, user.id).await?;
    if current.author.id != user.id {
        access.require_manage_messages()?;
    }
    let changed = sqlx::query(
        "UPDATE messages SET suppress_embeds = true WHERE id = $1 AND NOT suppress_embeds",
    )
    .bind(message_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    let removed = sqlx::query("DELETE FROM message_previews WHERE message_id = $1")
        .bind(message_id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        > 0;
    if !changed && !removed {
        tx.rollback().await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    if removed {
        // Read again under the lock: an edit may have landed since `current`.
        let mut message = stored(&mut tx, message_id, None).await?;
        message.attachments = attachments::for_message(&mut *tx, message_id).await?;
        persist_event(
            &mut tx,
            access.event_server_id(),
            EventKind::E,
            &mut message,
            None,
        )
        .await?;
    }
    tx.commit().await?;
    if removed {
        delivery::wake(&state);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The worker's result for one message (`previews::process`): `ids` in link
/// order replace its previews, with an edit event, unless the message was
/// deleted, edited to other links or had its previews removed meanwhile.
pub(crate) async fn attach_previews(
    state: &AppState,
    job: &previews::Job,
    ids: &[Uuid],
) -> Result<(), ApiError> {
    let mut tx = state.db.begin().await?;
    delivery::lock_channel(&mut tx, job.channel_id).await?;
    let current: Option<(String, bool)> = sqlx::query_as(
        "SELECT content, suppress_embeds FROM messages WHERE id = $1 AND channel_id = $2",
    )
    .bind(job.message_id)
    .bind(job.channel_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((content, suppressed)) = current else {
        return Ok(());
    };
    if suppressed || preview_urls(&content) != job.urls {
        return Ok(());
    }
    let existing: Vec<Uuid> = sqlx::query_scalar(
        "SELECT preview_id FROM message_previews WHERE message_id = $1 ORDER BY position",
    )
    .bind(job.message_id)
    .fetch_all(&mut *tx)
    .await?;
    if existing == ids {
        return Ok(());
    }
    sqlx::query("DELETE FROM message_previews WHERE message_id = $1")
        .bind(job.message_id)
        .execute(&mut *tx)
        .await?;
    for (position, id) in ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO message_previews (message_id, preview_id, position) VALUES ($1, $2, $3)",
        )
        .bind(job.message_id)
        .bind(id)
        .bind(position as i16)
        .execute(&mut *tx)
        .await?;
    }
    let mut message = stored(&mut tx, job.message_id, None).await?;
    message.attachments = attachments::for_message(&mut *tx, job.message_id).await?;
    persist_event(&mut tx, job.server_id, EventKind::E, &mut message, None).await?;
    tx.commit().await?;
    delivery::wake(state);
    Ok(())
}

/// A picture of `message_id` got its thumbnails (#574): the message goes
/// out again as an edit event, so clients that saw it arrive with
/// `thumbnail: false` switch from the original to the thumbnail.
pub(crate) async fn attachments_ready(state: &AppState, message_id: Uuid) -> Result<(), ApiError> {
    let mut tx = state.db.begin().await?;
    let channel: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT c.id, COALESCE(c.server_id, c.id) FROM messages m \
         JOIN channels c ON c.id = m.channel_id WHERE m.id = $1",
    )
    .bind(message_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((channel_id, server_id)) = channel else {
        return Ok(());
    };
    delivery::lock_channel(&mut tx, channel_id).await?;
    let Some(row) = sqlx::query_as::<_, MessageRow>(MESSAGE_BY_ID_SQL)
        .bind(message_id)
        .bind(None::<Uuid>)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(());
    };
    let mut message = Message::from(row);
    message.attachments = attachments::for_message(&mut *tx, message_id).await?;
    persist_event(&mut tx, server_id, EventKind::E, &mut message, None).await?;
    tx.commit().await?;
    delivery::wake(state);
    // A media channel's grid shows it without the post open (GEL-276).
    posts::changed_in(state, channel_id).await;
    Ok(())
}

/// A server's channel or a post in one of its forums (via server
/// membership), or a 1:1 DM or a group (via channel_members).
pub(crate) enum MessagingChannel {
    /// The caller is a member who sees the channel ([`Membership::sees`]).
    Server {
        member: Box<Membership>,
        channel: channel::Channel,
    },
    Dm {
        channel: channel::Channel,
    },
    /// A group (GEL-311): its members write as in a DM, and each reads what
    /// was written since they joined (`joined_at`).
    Group {
        channel: channel::Channel,
        joined_at: DateTime<Utc>,
    },
}

impl MessagingChannel {
    /// Protocol `s`: the real server, or the DM's or group's channel id.
    pub(crate) fn event_server_id(&self) -> Uuid {
        match self {
            Self::Server { member, .. } => member.server.id,
            Self::Dm { channel } | Self::Group { channel, .. } => channel.id,
        }
    }

    /// The server, `None` for a DM or a group.
    pub(crate) fn server_id(&self) -> Option<Uuid> {
        match self {
            Self::Server { member, .. } => Some(member.server.id),
            Self::Dm { .. } | Self::Group { .. } => None,
        }
    }

    /// Writing or editing a message: `send_messages`, and in a text channel
    /// its "who writes" list ([`Membership::talks_in`], GEL-92). The chat of
    /// a voice channel follows `send_messages` alone; its list is who speaks.
    /// A post follows its forum, which takes no message itself (GEL-272).
    pub(crate) fn require_send(&self) -> Result<(), ApiError> {
        match self {
            Self::Server { channel, .. } if channel.kind.holds_posts() => Err(ApiError::Forbidden(
                "A forum takes posts. Write in one of them.",
            )),
            Self::Server { member, channel } => writes(member, channel),
            Self::Dm { .. } | Self::Group { .. } => Ok(()),
        }
    }

    /// Opening a post in this forum, by the rules of [`Self::require_send`].
    pub(crate) fn require_post(&self) -> Result<(), ApiError> {
        match self {
            Self::Server { member, channel } if channel.kind.holds_posts() => {
                writes(member, channel)
            }
            _ => Err(ApiError::NotFound),
        }
    }

    /// The post this channel is (GEL-272).
    pub(crate) fn post(&self) -> Option<posts::PostRef<'_>> {
        match self {
            Self::Server { member, channel } if channel.kind == ChannelKind::Post => {
                Some(posts::PostRef {
                    server: member.server.id,
                    forum: channel.parent_id?,
                    id: channel.id,
                    title: &channel.name,
                })
            }
            _ => None,
        }
    }

    /// Reacting has its own flag (GEL-329); DMs and groups need none.
    pub(crate) fn require_react(&self) -> Result<(), ApiError> {
        match self {
            Self::Server { member, .. } => member.require(Permission::AddReactions),
            Self::Dm { .. } | Self::Group { .. } => Ok(()),
        }
    }

    /// Pinning has its own flag, which `manage_messages` includes (GEL-116);
    /// in a DM both people pin, in a group every member.
    pub(crate) fn require_pin(&self) -> Result<(), ApiError> {
        match self {
            Self::Server { member, .. } if member.can(Permission::ManageMessages) => Ok(()),
            Self::Server { member, .. } => member.require(Permission::PinMessages),
            Self::Dm { .. } | Self::Group { .. } => Ok(()),
        }
    }

    /// Whether links in the caller's messages get previews (GEL-329).
    pub(crate) fn embeds_links(&self) -> bool {
        match self {
            Self::Server { member, .. } => member.can(Permission::EmbedLinks),
            Self::Dm { .. } | Self::Group { .. } => true,
        }
    }

    /// The oldest moment the caller reads messages from
    /// ([`Membership::history_from`]); a DM shows its whole history, a group
    /// what was written since the caller joined it.
    pub(crate) fn history_from(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::Server { member, .. } => member.history_from(),
            Self::Dm { .. } => None,
            Self::Group { joined_at, .. } => Some(*joined_at),
        }
    }

    /// The caller `id` as a reader of quotes (GEL-607).
    pub(crate) fn reader(&self, id: Uuid) -> Reader {
        Reader {
            id,
            from: self.history_from(),
        }
    }

    pub(crate) fn require_send_files(&self) -> Result<(), ApiError> {
        match self {
            Self::Server { member, .. } => member.require(Permission::SendFiles),
            Self::Dm { .. } | Self::Group { .. } => Ok(()),
        }
    }

    pub(crate) fn require_manage_messages(&self) -> Result<(), ApiError> {
        match self {
            Self::Server { member, .. } => member.require(Permission::ManageMessages),
            Self::Dm { .. } | Self::Group { .. } => Err(ApiError::Forbidden(
                "You can only delete your own messages.",
            )),
        }
    }
}

pub(crate) fn writes(member: &Membership, channel: &channel::Channel) -> Result<(), ApiError> {
    member.require(Permission::SendMessages)?;
    if channel.kind != ChannelKind::Voice && !member.talks_in(channel) {
        return Err(ApiError::Forbidden(
            "Only some roles can write in this channel.",
        ));
    }
    Ok(())
}

pub(crate) async fn messaging_channel(
    db: &PgPool,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<MessagingChannel, ApiError> {
    let channel = channel::get(db, channel_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    if channel.kind.is_conversation() {
        let joined_at: DateTime<Utc> = sqlx::query_scalar(
            "SELECT joined_at FROM channel_members WHERE channel_id = $1 AND user_id = $2",
        )
        .bind(channel.id)
        .bind(user_id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)?;
        return Ok(conversation(channel, joined_at));
    }
    let server_id = channel.server_id.ok_or(ApiError::NotFound)?;
    let member = membership::load(db, server_id, user_id).await?;
    server_channel(member, channel)
}

/// A DM or a group the caller is a member of since `joined_at`.
fn conversation(channel: channel::Channel, joined_at: DateTime<Utc>) -> MessagingChannel {
    match channel.kind {
        ChannelKind::Group => MessagingChannel::Group { channel, joined_at },
        _ => MessagingChannel::Dm { channel },
    }
}

/// A server channel the caller is a member of: a `404` unless they see it.
fn server_channel(
    member: Membership,
    channel: channel::Channel,
) -> Result<MessagingChannel, ApiError> {
    if member.sees(&channel) {
        Ok(MessagingChannel::Server {
            member: Box::new(member),
            channel,
        })
    } else {
        Err(ApiError::NotFound)
    }
}

/// The writer step of every message write: share-lock the server row (kick,
/// ban and permission changes take it exclusively), take the channel lock,
/// then read access again, so it holds until commit. DM and group
/// membership is held likewise. Slow outside work belongs before this.
pub(crate) async fn lock_access(
    tx: &mut sqlx::PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<MessagingChannel, ApiError> {
    let server: Option<Uuid> = sqlx::query_scalar(
        "SELECT s.id FROM servers s JOIN channels c ON c.server_id=s.id WHERE c.id=$1 FOR SHARE OF s",
    )
    .bind(channel_id)
    .fetch_optional(&mut *tx)
    .await?;
    // A server channel's lists and its deletion need the server row
    // exclusively, so it is read before the lock, which others wait for. A
    // post's title and deletion need only the channel lock.
    let settled = match server {
        Some(_) => channel::get(&mut *tx, channel_id)
            .await?
            .filter(|channel| channel.kind != ChannelKind::Post),
        None => None,
    };
    delivery::lock_channel(&mut *tx, channel_id).await?;
    let channel = match settled {
        Some(channel) => channel,
        None => channel::get(&mut *tx, channel_id)
            .await?
            .ok_or(ApiError::NotFound)?,
    };
    if let Some(server) = channel.server_id {
        let member = membership::load(&mut *tx, server, user_id).await?;
        return server_channel(member, channel);
    }
    let joined_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT joined_at FROM channel_members WHERE channel_id=$1 AND user_id=$2 FOR SHARE",
    )
    .bind(channel.id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    Ok(conversation(channel, joined_at))
}

/// `$1` the message; `$2` the viewer ([`message_columns`]), or NULL for
/// what everyone sees.
const MESSAGE_BY_ID_SQL: &str = concat!(
    "SELECT ",
    message_columns!("2"),
    ", m.hidden_mentions, m.sender_only \
     FROM messages m JOIN users u ON u.id = m.author_id \
     WHERE m.id = $1"
);

/// SQL condition: message `m` is one the viewer (bound at `$n`) may read.
/// A sender-only message (#619) is its author's alone.
macro_rules! readable_by {
    ($n:literal) => {
        concat!("(NOT m.sender_only OR m.author_id = $", $n, ")")
    };
}
pub(crate) use readable_by;

/// SQL condition: message `m` was written at or after the moment bound at
/// `$n` (a nullable `timestamptz`, [`MessagingChannel::history_from`]):
/// what a member without `read_history` reads (GEL-329). `NULL` is every
/// message.
macro_rules! written_from {
    ($n:literal) => {
        concat!(
            "($",
            $n,
            "::timestamptz IS NULL OR m.created_at >= $",
            $n,
            ")"
        )
    };
}
pub(crate) use written_from;

/// Message `message_id` as `user_id` reads it, and the channel access it is
/// read through; `404` when the caller may not read it.
pub(crate) async fn message_for(
    db: &PgPool,
    message_id: Uuid,
    user_id: Uuid,
) -> Result<(MessagingChannel, Message), ApiError> {
    let row = sqlx::query_as::<_, MessageRow>(MESSAGE_BY_ID_SQL)
        .bind(message_id)
        .bind(user_id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)?;
    // Someone else's sender-only message does not exist for the caller.
    if row.sender_only && row.author_id != user_id {
        return Err(ApiError::NotFound);
    }
    let access = messaging_channel(db, row.channel_id, user_id).await?;
    // Nor does one from before the caller joined, without `read_history`.
    if access
        .history_from()
        .is_some_and(|from| row.created_at < from)
    {
        return Err(ApiError::NotFound);
    }
    let reader = access.reader(user_id);
    Ok((access, read_by(db, row, reader).await?))
}

/// `row` with its attachments, quote and link previews, as `reader` reads
/// them.
async fn read_by(db: &PgPool, row: MessageRow, reader: Reader) -> Result<Message, ApiError> {
    let mut message = Message::from(row);
    message.attach(attachments::for_message(db, message.id).await?);
    replies::for_messages(db, std::slice::from_mut(&mut message), Some(reader)).await?;
    previews::for_messages(db, std::slice::from_mut(&mut message)).await?;
    Ok(message)
}

/// `$1` the author, who reads it ([`message_columns`]); `$2` the nonce.
const MESSAGE_BY_NONCE_SQL: &str = concat!(
    "SELECT ",
    message_columns!("1"),
    ", m.hidden_mentions, m.sender_only \
     FROM messages m JOIN users u ON u.id = m.author_id \
     WHERE m.author_id = $1 AND m.client_nonce = $2"
);

/// The message `author` already sent with `nonce` (GEL-306), as its create
/// answer shows it. The same attempt in another channel is no repeat of
/// it: `nonce` is `taken`.
async fn sent_before(
    db: &PgPool,
    channel_id: Uuid,
    author: Reader,
    nonce: Uuid,
) -> Result<Option<Message>, ApiError> {
    let Some(row) = sqlx::query_as::<_, MessageRow>(MESSAGE_BY_NONCE_SQL)
        .bind(author.id)
        .bind(nonce)
        .fetch_optional(db)
        .await?
    else {
        return Ok(None);
    };
    if row.channel_id != channel_id {
        return Err(ApiError::Validation(FieldErrors::from([(
            "nonce", "taken",
        )])));
    }
    let mut message = read_by(db, row, author).await?;
    message.nonce = Some(nonce);
    Ok(Some(message))
}

async fn load_page(
    db: &PgPool,
    channel_id: Uuid,
    viewer: Uuid,
    from: Option<DateTime<Utc>>,
    before: Option<Cursor>,
    after: Option<Cursor>,
    limit: i64,
) -> Result<MessagePage, ApiError> {
    let take = limit + 1;
    let rows = if let Some(cursor) = before {
        let (at, id) = resolve_bound(db, &[channel_id], cursor, Bound::Before, "before").await?;
        sqlx::query_as::<_, MessageRow>(concat!(
            "SELECT ",
            message_columns!("5"),
            " FROM messages m JOIN users u ON u.id = m.author_id \
             WHERE m.channel_id = $1 AND (m.created_at, m.id) < ($2, $3) AND ",
            readable_by!("5"),
            " AND ",
            written_from!("6"),
            " ORDER BY m.created_at DESC, m.id DESC \
             LIMIT $4",
        ))
        .bind(channel_id)
        .bind(at)
        .bind(id)
        .bind(take)
        .bind(viewer)
        .bind(from)
        .fetch_all(db)
        .await?
    } else if let Some(cursor) = after {
        let (at, id) = resolve_bound(db, &[channel_id], cursor, Bound::After, "after").await?;
        let mut newer = sqlx::query_as::<_, MessageRow>(concat!(
            "SELECT ",
            message_columns!("5"),
            " FROM messages m JOIN users u ON u.id = m.author_id \
             WHERE m.channel_id = $1 AND (m.created_at, m.id) > ($2, $3) AND ",
            readable_by!("5"),
            " AND ",
            written_from!("6"),
            " ORDER BY m.created_at ASC, m.id ASC \
             LIMIT $4",
        ))
        .bind(channel_id)
        .bind(at)
        .bind(id)
        .bind(take)
        .bind(viewer)
        .bind(from)
        .fetch_all(db)
        .await?;
        // `has_more` is computed on this order; then flip to oldest → newest
        // (already newest-last).
        let has_more = newer.len() as i64 > limit;
        if has_more {
            newer.truncate(limit as usize);
        }
        return Ok(MessagePage {
            messages: newer.into_iter().map(Message::from).collect(),
            has_more,
        });
    } else {
        sqlx::query_as::<_, MessageRow>(concat!(
            "SELECT ",
            message_columns!("3"),
            " FROM messages m JOIN users u ON u.id = m.author_id \
             WHERE m.channel_id = $1 AND ",
            readable_by!("3"),
            " AND ",
            written_from!("4"),
            " ORDER BY m.created_at DESC, m.id DESC \
             LIMIT $2",
        ))
        .bind(channel_id)
        .bind(take)
        .bind(viewer)
        .bind(from)
        .fetch_all(db)
        .await?
    };

    let has_more = rows.len() as i64 > limit;
    let mut rows = rows;
    if has_more {
        rows.truncate(limit as usize);
    }
    rows.reverse();
    Ok(MessagePage {
        messages: rows.into_iter().map(Message::from).collect(),
        has_more,
    })
}

#[derive(Clone, Copy)]
pub(crate) enum Bound {
    Before,
    After,
}

/// Turns a cursor into the exclusive `(created_at, id)` pair used in SQL.
/// A `{time}|{id}` bound is used as-is — the row may already be gone.
/// A bare id that does not exist is a field error, not an empty page
/// with `has_more: false` (that would stop the history or search).
pub(crate) async fn resolve_bound(
    db: &PgPool,
    channels: &[Uuid],
    cursor: Cursor,
    bound: Bound,
    field: &'static str,
) -> Result<(DateTime<Utc>, Uuid), ApiError> {
    match cursor {
        Cursor::Bound { at, id } => Ok((at, id)),
        Cursor::Id(id) => {
            let row: Option<(DateTime<Utc>, Uuid)> = sqlx::query_as(
                "SELECT created_at, id FROM messages WHERE id = $1 AND channel_id = ANY($2)",
            )
            .bind(id)
            .bind(channels)
            .fetch_optional(db)
            .await?;
            row.ok_or_else(|| ApiError::Validation(FieldErrors::from([(field, "invalid")])))
        }
        Cursor::Time(at) => Ok(match bound {
            // Exclusive of everything at `at`: pad with nil / max id.
            Bound::Before => (at, Uuid::nil()),
            Bound::After => (at, Uuid::from_u128(u128::MAX)),
        }),
    }
}
