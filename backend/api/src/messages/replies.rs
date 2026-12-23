//! Replies (issue #251). A message may name an earlier message of the same
//! channel. `reply_to` is stored as sent and never checked: an id that is
//! gone, never existed or belongs to another channel is quoted as deleted,
//! because the quote only joins this channel. So a reply whose original was
//! deleted meanwhile still goes through, and the answer says nothing about
//! messages elsewhere. Payloads carry a compact preview of the original, filled in
//! after the row query like attachments, so the history SQL stays as is.
//! An original written before a reader without `read_history` joined is
//! quoted to them as unavailable (GEL-607).
//!
//! A reply mentions the original's author unless the replier switched that
//! off (GEL-228, `reply_mention`): they are stored among the mentions like a
//! named user, so badge, highlight and push follow the mention rules, and
//! no text changes, so older clients only highlight and count it.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgExecutor};
use uuid::Uuid;

use super::{Message, tokens::token_at};
use crate::{
    error::ApiError,
    previews::urls::{mask_spoilers, unmarked},
};

/// Characters of the original shown above the reply.
pub const EXCERPT_MAX: usize = 100;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReplyAuthor {
    pub id: Uuid,
    pub name: String,
    /// The author deleted their account (GEL-291): `name` is empty.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// The author is a bot (GEL-292).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bot: bool,
    /// The author is a webhook (GEL-337).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub webhook: bool,
}

/// The answered message as the reply header shows it. A deleted original
/// is only `{id, deleted: true}`, one the reader may not read
/// `{id, deleted: true, unavailable: true}`: clients before v0.19 show it
/// as deleted.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Reply {
    pub id: Uuid,
    pub deleted: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unavailable: bool,
    /// When the original was written: the gateway compares it with each
    /// reader's history cut ([`Reader::from`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<ReplyAuthor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_attachment: bool,
    /// The original is a voice message of this length (GEL-309): a client
    /// names it in place of the empty excerpt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_ms: Option<i32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_gif: bool,
    /// The original is a poll (GEL-90), `excerpt` its question.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_poll: bool,
    /// The original says that its author joined the server (GEL-138): a
    /// client says that in place of `excerpt`, their name.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub joined: bool,
    /// The excerpt of the text the original's author keeps for themselves
    /// (GEL-21), which they read instead ([`Reply::read_by`]). Never sent as
    /// is: an event carries it under
    /// [`crate::gateway::protocol::REPLY_AUTHOR_VIEW`].
    #[serde(skip)]
    pub own_excerpt: Option<String>,
}

/// Who reads a quote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reader {
    /// The original's author reads their own text of it (GEL-21).
    pub id: Uuid,
    /// Where the reader's history starts
    /// ([`crate::messages::MessagingChannel::history_from`]): an original
    /// written before is unavailable to them.
    pub from: Option<DateTime<Utc>>,
}

#[derive(Debug, FromRow)]
struct ReplyRow {
    message_id: Uuid,
    reply_to: Uuid,
    original_id: Option<Uuid>,
    original_created_at: Option<DateTime<Utc>>,
    author_id: Option<Uuid>,
    author_name: Option<String>,
    author_deleted: Option<bool>,
    author_bot: Option<bool>,
    author_webhook: Option<bool>,
    content: Option<String>,
    own_content: Option<String>,
    has_attachment: bool,
    voice_ms: Option<i32>,
    has_gif: bool,
    has_poll: bool,
    is_system: bool,
    joined: bool,
}

impl From<ReplyRow> for Reply {
    fn from(row: ReplyRow) -> Self {
        let (Some(_), Some(id), Some(name), Some(content)) =
            (row.original_id, row.author_id, row.author_name, row.content)
        else {
            return Self::deleted(row.reply_to);
        };
        Self {
            id: row.reply_to,
            deleted: false,
            unavailable: false,
            created_at: row.original_created_at,
            author: Some(ReplyAuthor {
                id,
                name,
                deleted: row.author_deleted.unwrap_or(false),
                bot: row.author_bot.unwrap_or(false),
                webhook: row.author_webhook.unwrap_or(false),
            }),
            excerpt: Some(if row.has_poll || row.is_system {
                plain_excerpt(&content)
            } else {
                excerpt(&content)
            }),
            has_attachment: row.has_attachment,
            voice_ms: row.voice_ms,
            has_gif: row.has_gif,
            has_poll: row.has_poll,
            joined: row.joined,
            own_excerpt: row.own_content.as_deref().map(excerpt),
        }
    }
}

impl Reply {
    fn deleted(id: Uuid) -> Self {
        Self {
            id,
            deleted: true,
            unavailable: false,
            created_at: None,
            author: None,
            excerpt: None,
            has_attachment: false,
            voice_ms: None,
            has_gif: false,
            has_poll: false,
            joined: false,
            own_excerpt: None,
        }
    }

    /// The quote of an original the reader may not read (GEL-607).
    pub fn unavailable(id: Uuid) -> Self {
        Self {
            unavailable: true,
            ..Self::deleted(id)
        }
    }

    /// The quote as `reader` reads it: the original's author reads their own
    /// text of it (GEL-21), everyone else the shared one, and nobody one
    /// written before their history starts.
    pub fn read_by(&mut self, reader: Reader) {
        if let (Some(from), Some(at)) = (reader.from, self.created_at)
            && at < from
        {
            *self = Self::unavailable(self.id);
        }
        if let (Some(author), Some(own)) = (&self.author, &self.own_excerpt)
            && author.id == reader.id
        {
            self.excerpt = Some(own.clone());
        }
    }
}

/// First [`EXCERPT_MAX`] characters on one line, without the marks of
/// headings and lists and with links as their text (GEL-333). Spoilers (`||text||`) stay
/// hidden, and the cut never splits a token ([`super::tokens`]), so the
/// client can still render what it shows.
pub fn excerpt(content: &str) -> String {
    excerpt_of(content, EXCERPT_MAX)
}

/// [`excerpt`] of the first `max` characters.
pub fn excerpt_of(content: &str, max: usize) -> String {
    cut(&fold(&mask_spoilers(&unmarked(content))), max)
}

/// [`excerpt`] of text without formatting: nothing in it is a mark, and only
/// the cut is the same.
pub fn plain_excerpt(content: &str) -> String {
    cut(&fold(content), EXCERPT_MAX)
}

fn fold(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(line: &str, max: usize) -> String {
    let mut chars = line.chars();
    let mut out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        if let Some(start) = out.rfind('<')
            && let Some((_, len)) = token_at(&line[start..])
            && start + len > out.len()
        {
            out.truncate(start);
        }
        out.push('…');
    }
    out
}

// The original must stay in the reply's channel; a row that says otherwise
// is answered as deleted rather than leaking another channel's text. Its
// author's own text (GEL-21) comes along for [`Reply::read_by`].
const REPLIES_SQL: &str = "SELECT m.id AS message_id, m.reply_to, o.id AS original_id, \
        o.created_at AS original_created_at, o.author_id, \
        COALESCE(o.webhook_name, u.name) AS author_name, \
        u.deleted_at IS NOT NULL AS author_deleted, u.kind = 'bot' AS author_bot, \
        u.webhook AS author_webhook, o.content, \
        o.sender_only_content AS own_content, \
        EXISTS (SELECT 1 FROM attachments a WHERE a.message_id = o.id) AS has_attachment, \
        (SELECT a.duration_ms FROM attachments a WHERE a.message_id = o.id AND a.voice LIMIT 1) \
          AS voice_ms, \
        o.gif IS NOT NULL AS has_gif, o.system IS NOT NULL AS is_system, \
        COALESCE(o.system->>'kind' = 'member_joined', false) AS joined, \
        EXISTS (SELECT 1 FROM polls p WHERE p.message_id = o.id) AS has_poll \
     FROM messages m \
     LEFT JOIN messages o ON o.id = m.reply_to AND o.channel_id = m.channel_id \
     LEFT JOIN users u ON u.id = o.author_id \
     WHERE m.id = ANY($1) AND m.reply_to IS NOT NULL";

/// Whom a reply to `reply_to` in `channel` mentions (GEL-228): the
/// original's author, if the original is there and its replier, whose
/// history starts at `from`, may read it. [`super::mentions::resolve`]
/// drops the replier themselves and anyone who no longer sees the channel.
pub async fn mentioned_author(
    db: impl PgExecutor<'_>,
    channel: Uuid,
    reply_to: Uuid,
    from: Option<DateTime<Utc>>,
) -> Result<Option<Uuid>, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT author_id FROM messages WHERE id = $1 AND channel_id = $2 \
         AND NOT sender_only AND ($3::timestamptz IS NULL OR created_at >= $3)",
    )
    .bind(reply_to)
    .bind(channel)
    .bind(from)
    .fetch_optional(db)
    .await?)
}

/// Fill `reply` on every message that answers another one, as `reader`
/// reads it (`None`: what everyone reads; [`Reply::read_by`] turns it into
/// another reader's).
pub async fn for_messages(
    db: impl PgExecutor<'_>,
    messages: &mut [Message],
    reader: Option<Reader>,
) -> Result<(), ApiError> {
    let ids: Vec<Uuid> = messages.iter().map(|m| m.id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query_as::<_, ReplyRow>(REPLIES_SQL)
        .bind(&ids)
        .fetch_all(db)
        .await?;
    let mut by_message: std::collections::HashMap<Uuid, Reply> = rows
        .into_iter()
        .map(|row| {
            let message_id = row.message_id;
            let mut reply = Reply::from(row);
            if let Some(reader) = reader {
                reply.read_by(reader);
            }
            (message_id, reply)
        })
        .collect();
    for message in messages {
        message.reply = by_message.remove(&message.id);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpt_is_one_short_line() {
        assert_eq!(excerpt("hallo\n  welt"), "hallo welt");
        assert_eq!(
            excerpt("# Plan\n- [Regeln](https://a.example/r)\n- ||geheim||"),
            "Plan Regeln ▒▒▒"
        );
        let long = "a".repeat(EXCERPT_MAX + 5);
        let cut = excerpt(&long);
        assert_eq!(cut.chars().count(), EXCERPT_MAX + 1);
        assert!(cut.ends_with('…'));
        assert_eq!(
            excerpt(&"ä".repeat(EXCERPT_MAX)).chars().count(),
            EXCERPT_MAX
        );
    }

    #[test]
    fn spoilers_stay_hidden_and_tokens_stay_whole() {
        assert_eq!(excerpt("sag ||Snape stirbt|| nicht"), "sag ▒▒▒ nicht");
        assert_eq!(excerpt("a || b"), "a || b");
        assert_eq!(excerpt("||x|| und ||y"), "▒▒▒ und ||y");
        assert_eq!(excerpt("so: ||```\na || b\n```|| c"), "so: ▒▒▒ c");
        for token in [
            "<@00000000-0000-0000-0000-000000000001>",
            "<@&00000000-0000-0000-0000-000000000001>",
            "<#00000000-0000-0000-0000-000000000001>",
            "<t:1795287600:R>",
            "<:party:00000000-0000-0000-0000-000000000001>",
        ] {
            let before = "a".repeat(EXCERPT_MAX - 10);
            let cut = excerpt(&format!("{before} {token} danach"));
            assert_eq!(cut, format!("{before} …"));
            assert_eq!(excerpt(&format!("hi {token}")), format!("hi {token}"));
        }
    }
}
