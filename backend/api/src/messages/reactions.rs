//! Idempotent reactions use the same channel write lock/revision/outbox as edits.
//! A vote that changes nothing keeps the revision; reactions raise no `c`
//! events. In a server, members with `manage_messages` remove other people's
//! reactions too (GEL-149), on routes of their own.
//!
//! A server's own emoji reacts as `<:name:id>` (GEL-349, [`key_for`]).
//!
//! A reaction that appears openly may notify the message's author (GEL-231,
//! [`notify`]): by the author's `reaction_notices`, at most once per message
//! in [`NOTICE_WINDOW`].
use std::{borrow::Cow, collections::HashMap, sync::OnceLock, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, State, rejection::PathRejection},
    routing::{delete, put},
};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use uuid::Uuid;

use super::{
    Message, MessageRow, MessagingChannel, forwards, lock_access, message_for, persist_event,
    tokens::{Token, token_at},
};
use crate::{
    AppState,
    auth::session::CurrentUser,
    error::{ApiError, FieldErrors},
    gateway::{
        EventKind, delivery,
        protocol::{ReactionNotice, UserFrame},
    },
    i18n::{Locale, TimeFormat},
    knows::Knows,
    servers::{
        audit::{self, Action, Entry},
        emoji,
        permissions::Permission,
    },
};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Reaction {
    pub emoji: String,
    pub user_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
struct EmojiData {
    emoji: Vec<EmojiEntry>,
}
#[derive(Deserialize)]
struct EmojiEntry {
    emoji: String,
}

/// The fully-qualified form of `value` when it is exactly one standard
/// emoji (Unicode 18), with or without its variation selectors: the form
/// stored for it (reactions, the status emoji); `None` for anything else.
pub(crate) fn canonical(value: &str) -> Option<&'static str> {
    static EMOJI: OnceLock<HashMap<String, String>> = OnceLock::new();
    if value.len() > 128 {
        return None;
    }
    let emoji = EMOJI.get_or_init(|| {
        let data: EmojiData =
            serde_json::from_str(include_str!("../../../shared/data/emoji-18.0.json"))
                .expect("checked-in Unicode data");
        let mut map = HashMap::new();
        for entry in data.emoji {
            map.insert(entry.emoji.replace('\u{fe0f}', ""), entry.emoji.clone());
            map.insert(entry.emoji.clone(), entry.emoji);
        }
        map
    });
    emoji.get(value).map(String::as_str)
}

/// What a request reacts with, not yet looked up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked<'a> {
    Unicode(&'static str),
    Server { name: &'a str, id: Uuid },
}

fn asked(value: &str) -> Result<Asked<'_>, ApiError> {
    if let Some(emoji) = canonical(value) {
        return Ok(Asked::Unicode(emoji));
    }
    match token_at(value) {
        Some((Token::Emoji { name, id }, len)) if len == value.len() => {
            Ok(Asked::Server { name, id })
        }
        _ => Err(invalid()),
    }
}

fn invalid() -> ApiError {
    ApiError::Validation(FieldErrors::from([("emoji", "invalid")]))
}

/// The text a reaction on `message` is stored under. A server emoji keeps the
/// text its first reaction there got, so that a rename makes no second one.
/// To `add` one, the emoji must be of the message's server. Under the
/// server's lock.
async fn key_for(
    tx: &mut PgConnection,
    message: Uuid,
    access: &MessagingChannel,
    asked: Asked<'_>,
    add: bool,
) -> Result<String, ApiError> {
    let (name, id) = match asked {
        Asked::Unicode(emoji) => return Ok(emoji.to_owned()),
        Asked::Server { name, id } => (name, id),
    };
    let given: Option<String> = sqlx::query_scalar(
        "SELECT emoji FROM message_reactions \
         WHERE message_id=$1 AND emoji LIKE '<:%' AND right(emoji, 37) = $2 || '>' LIMIT 1",
    )
    .bind(message)
    .bind(id.to_string())
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(given) = given {
        return Ok(given);
    }
    let MessagingChannel::Server { member, .. } = access else {
        return Err(invalid());
    };
    match emoji::name_of(tx, member.server.id, id).await? {
        Some(current) => Ok(format!("<:{current}:{id}>")),
        None if add => Err(invalid()),
        // Deleted meanwhile, and its reactions with it.
        None => Ok(format!("<:{name}:{id}>")),
    }
}

fn in_words(emoji: &str) -> Cow<'_, str> {
    match token_at(emoji) {
        Some((Token::Emoji { name, .. }, _)) => format!(":{name}:").into(),
        _ => emoji.into(),
    }
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/messages/{id}/reactions/{emoji}",
            put(add).delete(remove),
        )
        .route(
            "/api/messages/{id}/reactions/{emoji}/users/{user_id}",
            delete(remove_one),
        )
        .route(
            "/api/messages/{id}/reactions/{emoji}/all",
            delete(remove_all),
        )
}

async fn add(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    path: Result<Path<(Uuid, String)>, PathRejection>,
) -> Result<Json<Message>, ApiError> {
    let Path((id, emoji)) = path.map_err(|_| ApiError::NotFound)?;
    let message = mutate(&state, id, user.id, &emoji, true).await?;
    Ok(told(message, knows))
}
async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    path: Result<Path<(Uuid, String)>, PathRejection>,
) -> Result<Json<Message>, ApiError> {
    let Path((id, emoji)) = path.map_err(|_| ApiError::NotFound)?;
    let message = mutate(&state, id, user.id, &emoji, false).await?;
    Ok(told(message, knows))
}

async fn remove_one(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    path: Result<Path<(Uuid, String, Uuid)>, PathRejection>,
) -> Result<Json<Message>, ApiError> {
    let Path((id, emoji, of)) = path.map_err(|_| ApiError::NotFound)?;
    let message = moderate(&state, id, user.id, &emoji, Some(of)).await?;
    Ok(told(message, knows))
}
async fn remove_all(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    path: Result<Path<(Uuid, String)>, PathRejection>,
) -> Result<Json<Message>, ApiError> {
    let Path((id, emoji)) = path.map_err(|_| ApiError::NotFound)?;
    let message = moderate(&state, id, user.id, &emoji, None).await?;
    Ok(told(message, knows))
}

/// The answer with the message as the caller's client is told it
/// ([`forwards::tell`]).
fn told(mut message: Message, knows: Knows) -> Json<Message> {
    forwards::tell([&mut message], knows);
    Json(message)
}

async fn mutate(
    state: &AppState,
    id: Uuid,
    user: Uuid,
    emoji: &str,
    add: bool,
) -> Result<Message, ApiError> {
    let (_, initial) = message_for(&state.db, id, user).await?;
    let asked = asked(emoji)?;
    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, initial.channel_id, user).await?;
    let hidden = if add {
        may_react(&mut tx, &access, &initial, user).await?
    } else {
        false
    };
    let current = current(&mut tx, id, user, initial, &access).await?;
    let emoji = key_for(&mut tx, id, &access, asked, add).await?;
    if add {
        // The channel lock serializes the limit check with every reaction write.
        // Existing emoji and idempotent retries remain valid at the limit.
        // Only what the caller sees counts: hidden reactions of someone the
        // caller blocks must not use up the caller's slots (#619).
        let emojis: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT emoji FROM message_reactions \
             WHERE message_id=$1 AND (NOT sender_only OR user_id=$2)",
        )
        .bind(id)
        .bind(user)
        .fetch_all(&mut *tx)
        .await?;
        if emojis.len() >= 20 && !emojis.contains(&emoji) {
            return Err(ApiError::Validation(FieldErrors::from([(
                "emoji", "limit",
            )])));
        }
    }
    // A reaction given hidden and later given openly becomes open.
    let written: Option<bool> = if add {
        sqlx::query_scalar(
            "INSERT INTO message_reactions(message_id,user_id,emoji,sender_only) VALUES($1,$2,$3,$4) \
             ON CONFLICT (message_id,user_id,emoji) DO UPDATE SET sender_only=false \
             WHERE message_reactions.sender_only AND NOT EXCLUDED.sender_only \
             RETURNING sender_only",
        )
        .bind(id)
        .bind(user)
        .bind(&emoji)
        .bind(hidden)
        .fetch_optional(&mut *tx)
        .await?
    } else {
        sqlx::query_scalar(
            "DELETE FROM message_reactions WHERE message_id=$1 AND user_id=$2 AND emoji=$3 \
             RETURNING sender_only",
        )
        .bind(id)
        .bind(user)
        .bind(&emoji)
        .fetch_optional(&mut *tx)
        .await?
    };
    if let (true, MessagingChannel::Server { member, .. }) = (add, &access) {
        crate::servers::membership::touch(&mut tx, member.server.id, user).await?;
    }
    // Only the open change of an open reaction goes out.
    let announce = written == Some(false);
    let message = settle(
        state,
        tx,
        &access,
        current,
        user,
        written.is_some(),
        announce,
    )
    .await?;
    if add
        && announce
        && let Err(error) = notify(state, &message, user, &emoji).await
    {
        tracing::debug!(error = error.code(), "reaction notice not sent");
    }
    Ok(message)
}

/// Whether `user` may react to `message`, or vote in its poll, in the locked
/// transaction; `true` when only they will read it. The one blocked reacts
/// on as before (#619): on the peer's messages the reaction is stored for
/// them alone, like a sender-only message. The blocker gets `blocked` from
/// the precheck.
pub(super) async fn may_react(
    tx: &mut PgConnection,
    access: &MessagingChannel,
    message: &Message,
    user: Uuid,
) -> Result<bool, ApiError> {
    access.require_react()?;
    // A reaction answers too: not before a message request is accepted,
    // and not by someone who blocks the peer (#565).
    let MessagingChannel::Dm { .. } = access else {
        return Ok(false);
    };
    let hidden = crate::blocks::in_dm(&mut *tx, message.channel_id, user).await?
        == crate::blocks::Block::Theirs
        && !message.sender_only;
    let draft = crate::dms::request::Draft {
        content: "",
        files: false,
        gif: false,
        poll: false,
    };
    crate::dms::request::precheck_in(tx, message.channel_id, user, &draft).await?;
    Ok(hidden)
}

/// A message's author hears of reactions to it at most once in this long;
/// the next notice counts the reactions in between.
const NOTICE_WINDOW: Duration = Duration::from_secs(10 * 60);

/// What [`notify`] needs to know of the author and the reactor, read when
/// the author wants to hear of the reaction at all.
#[derive(sqlx::FromRow)]
struct Heard {
    bot: bool,
    locale: Locale,
    time_format: TimeFormat,
    server: Option<Uuid>,
    /// The message is in a post (GEL-272): only sockets that know forums
    /// hear of it. remove in v0.33.
    in_post: bool,
    name: String,
    avatar_url: Option<String>,
    others: i64,
}

/// Tells the author of `message` that `reactor` just added `emoji` to it,
/// on their sockets (`rx`) and by push. Not about their own reaction, not
/// to an account deleted or disabled, not from someone they block, not
/// where they no longer see the channel, muted it, its category or its
/// server, or set it to "nothing", and only where their `reaction_notices` asks for it: in
/// DMs and groups by default. The first reaction in [`NOTICE_WINDOW`]
/// tells at once, the rest of the window stays quiet.
async fn notify(
    state: &AppState,
    message: &Message,
    reactor: Uuid,
    emoji: &str,
) -> Result<(), ApiError> {
    let author = message.author.id;
    let heard: Option<Heard> = sqlx::query_as(concat!(
        "SELECT a.locale, a.time_format, c.server_id AS server, c.kind='post' AS in_post,
                r.name, r.avatar_url, r.kind='bot' AS bot,
                (SELECT count(DISTINCT o.user_id) FROM message_reactions o
                 WHERE o.message_id=$1 AND NOT o.sender_only
                   AND o.user_id<>a.id AND o.user_id<>r.id
                   AND NOT EXISTS (SELECT 1 FROM user_blocks b
                                   WHERE b.blocker_id=a.id AND b.blocked_id=o.user_id)
                ) AS others
         FROM messages m
         JOIN channels c ON c.id=m.channel_id
         JOIN users a ON a.id=m.author_id
         JOIN users r ON r.id=$2
         -- A post has its forum's settings.
         LEFT JOIN channels f ON f.id=c.parent_id
         LEFT JOIN notification_settings cs ON cs.user_id=a.id
           AND cs.scope_kind='channel' AND cs.scope_id=COALESCE(f.id, c.id)
         LEFT JOIN notification_settings gs ON gs.user_id=a.id
           AND gs.scope_kind='category' AND gs.scope_id=COALESCE(f.category_id, c.category_id)
         LEFT JOIN notification_settings ss ON ss.user_id=a.id
           AND ss.scope_kind='server' AND ss.scope_id=c.server_id
         WHERE m.id=$1 AND a.id<>r.id
           AND a.deleted_at IS NULL AND a.disabled_at IS NULL AND a.deactivated_at IS NULL
           AND (a.reaction_notices='all'
                OR (a.reaction_notices='dms' AND c.kind IN ('dm','group')))
           AND NOT EXISTS (SELECT 1 FROM user_blocks b
                           WHERE b.blocker_id=a.id AND b.blocked_id=r.id)
           AND CASE WHEN c.kind IN ('dm','group') THEN EXISTS (
                    SELECT 1 FROM channel_members cm
                    WHERE cm.channel_id=c.id AND cm.user_id=a.id
                      -- A group's member reads from when they joined.
                      AND (c.kind='dm' OR m.created_at>=cm.joined_at))
               ELSE EXISTS (
                    SELECT 1 FROM server_members sm
                    JOIN servers s ON s.id=sm.server_id AND s.blocked_at IS NULL
                    WHERE sm.server_id=c.server_id AND sm.user_id=a.id)
                    AND channel_visible_to(c.id, a.id)
               END
           AND COALESCE(cs.level, gs.level, ss.level, 'all')<>'none'
           AND NOT (cs.muted IS TRUE AND (cs.muted_until IS NULL OR cs.muted_until>now()))
           AND NOT (ss.muted IS TRUE AND (ss.muted_until IS NULL OR ss.muted_until>now()))
           AND NOT ",
        crate::category_mutes!()
    ))
    .bind(message.id)
    .bind(reactor)
    .fetch_optional(&state.db)
    .await?;
    let Some(heard) = heard else {
        return Ok(());
    };
    if state
        .limiter
        .hit("push-reaction", &message.id.to_string(), 1, NOTICE_WINDOW)
        .is_err()
    {
        return Ok(());
    }
    let notice = ReactionNotice {
        message: message.id,
        channel: message.channel_id,
        server: heard.server,
        emoji: in_words(emoji).into_owned(),
        from: super::Author {
            id: reactor,
            name: heard.name,
            avatar_url: heard.avatar_url,
            deleted: false,
            bot: heard.bot,
            webhook: false,
        },
        others: heard.others,
        excerpt: crate::push::excerpt(
            state,
            message,
            heard.server,
            author,
            heard.locale,
            heard.time_format,
        )
        .await?,
        at: chrono::Utc::now(),
    };
    let frame = UserFrame::Reaction(notice.clone());
    let published = if heard.in_post {
        state.gateway.publish_post_user(author, &frame).await
    } else {
        state.gateway.publish_user(author, &frame).await
    };
    if let Err(error) = published {
        tracing::debug!(error = error.code(), "reaction notice not announced");
    }
    crate::push::reaction::announce(state, author, notice);
    Ok(())
}

/// A moderator takes `emoji` off message `id` in a server: the reaction of
/// `of`, or everyone's. Hidden reactions (#619) exist only in DMs.
async fn moderate(
    state: &AppState,
    id: Uuid,
    moderator: Uuid,
    emoji: &str,
    of: Option<Uuid>,
) -> Result<Message, ApiError> {
    let (_, initial) = message_for(&state.db, id, moderator).await?;
    let asked = asked(emoji)?;
    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, initial.channel_id, moderator).await?;
    let MessagingChannel::Server { member, .. } = &access else {
        return Err(ApiError::Forbidden(
            "You can only remove your own reactions.",
        ));
    };
    member.require(Permission::ManageMessages)?;
    let current = current(&mut tx, id, moderator, initial, &access).await?;
    let emoji = key_for(&mut tx, id, &access, asked, false).await?;
    let removed: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM message_reactions WHERE message_id=$1 AND emoji=$2 \
         AND ($3::uuid IS NULL OR user_id=$3) RETURNING user_id",
    )
    .bind(id)
    .bind(&emoji)
    .bind(of)
    .fetch_all(&mut *tx)
    .await?;
    let changed = !removed.is_empty();
    if changed {
        let entry = match of {
            Some(of) => Entry::new(Action::MessageReactionRemove).user(of),
            None => Entry::new(Action::MessageReactionClear),
        };
        audit::record(
            &mut tx,
            member.server.id,
            moderator,
            entry.target(id, &in_words(&emoji)),
        )
        .await?;
    }
    settle(state, tx, &access, current, moderator, changed, changed).await
}

/// Message `id` as `caller` reads it in the locked transaction, its
/// attachments taken from `initial`.
pub(super) async fn current(
    tx: &mut PgConnection,
    id: Uuid,
    caller: Uuid,
    initial: Message,
    access: &MessagingChannel,
) -> Result<Message, ApiError> {
    let row = sqlx::query_as::<_, MessageRow>(super::MESSAGE_BY_ID_SQL)
        .bind(id)
        .bind(caller)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    let mut current = Message::from(row);
    current.attachments = initial.attachments;
    let reader = Some(access.reader(caller));
    super::replies::for_messages(&mut *tx, std::slice::from_mut(&mut current), reader).await?;
    Ok(current)
}

/// Sends the event of an `announce`d change, commits and answers `caller`
/// with the message as they see it.
pub(super) async fn settle(
    state: &AppState,
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    access: &MessagingChannel,
    mut current: Message,
    caller: Uuid,
    changed: bool,
    announce: bool,
) -> Result<Message, ApiError> {
    if announce {
        persist_event(
            &mut tx,
            access.event_server_id(),
            EventKind::E,
            &mut current,
            Some(access.reader(caller)),
        )
        .await?;
    }
    if changed {
        // The answer shows the caller's own hidden reactions too.
        populate_for(&mut tx, &mut current, Some(caller)).await?;
    }
    if !announce {
        // Unchanged, the reply is still the full message: a client applying
        // it must not lose the link previews.
        crate::previews::for_messages(&mut *tx, std::slice::from_mut(&mut current)).await?;
    }
    tx.commit().await?;
    if announce {
        delivery::wake(state);
    }
    Ok(current)
}

/// The reactions everyone sees, for an event: without hidden ones (#619).
pub(super) async fn populate(db: &mut PgConnection, message: &mut Message) -> Result<(), ApiError> {
    populate_for(db, message, None).await
}

/// The reactions `viewer` sees: the open ones and their own hidden ones.
pub(super) async fn populate_for(
    db: &mut PgConnection,
    message: &mut Message,
    viewer: Option<Uuid>,
) -> Result<(), ApiError> {
    let rows: Vec<(String, Vec<Uuid>)> = sqlx::query_as("SELECT emoji,array_agg(user_id ORDER BY user_id) FROM message_reactions WHERE message_id=$1 AND (NOT sender_only OR user_id=$2) GROUP BY emoji ORDER BY emoji")
        .bind(message.id).bind(viewer).fetch_all(db).await?;
    message.reactions = rows
        .into_iter()
        .map(|(emoji, user_ids)| Reaction { emoji, user_ids })
        .collect();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{asked, canonical, in_words};
    #[test]
    fn canonical_unicode_sequences_and_variants() {
        assert_eq!(canonical("❤"), Some("❤️"));
        assert_eq!(canonical("👍🏽"), Some("👍🏽"));
        assert_eq!(canonical("👩‍💻"), Some("👩‍💻"));
        assert!(canonical("x").is_none());
        assert!(canonical("😀😀").is_none());
        assert!(canonical(&"x".repeat(129)).is_none());
    }
    #[test]
    fn a_servers_emoji_is_one_whole_token() {
        let token = "<:party:0190f7a2-0000-7000-8000-00000000000a>";
        assert!(asked(token).is_ok());
        assert!(asked(&format!("{token}{token}")).is_err());
        assert!(asked(&token.replace("<:", "<@")).is_err());
        assert_eq!(in_words(token), ":party:");
        assert_eq!(in_words("👍"), "👍");
    }
}
