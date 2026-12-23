//! Polls (GEL-90): a message whose `content` is the question, with two to
//! ten answers people vote for until it ends.
//!
//! Voting follows the rules of reacting ([`reactions::may_react`]): the same
//! right, and in a DM a vote by the one blocked is read by them alone. Every
//! vote goes out as an edit event that carries counts, never who voted; the
//! voter's own sockets read their choice in it as `mine`
//! ([`crate::gateway::protocol::POLL_VOTER`]). Who voted for an answer is a
//! request of its own ([`voters`]).
//!
//! A poll ends at `ends_at`, or before when its author or a member with
//! `manage_messages` ends it. Votes are refused from `ends_at` on, whether or
//! not the worker that ends due polls has come by.

use std::{collections::HashMap, sync::atomic::Ordering, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, State, rejection::PathRejection},
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgExecutor};
use tracing::{info, warn};
use uuid::Uuid;

use super::{
    Author, MESSAGE_BY_ID_SQL, Message, MessageRow, MessagingChannel, lock_access, message_for,
    persist_event,
    reactions::{current, may_react, settle},
    replies::Reader,
    system::SystemMessage,
};
use crate::{
    AppState,
    auth::session::CurrentUser,
    blocks::Block,
    error::{ApiError, FieldErrors},
    gateway::{EventKind, delivery},
    path::Id,
    state::Worker,
};

pub const QUESTION_MAX: usize = 300;
pub const ANSWER_MAX: usize = 55;
pub const ANSWERS_MIN: usize = 2;
pub const ANSWERS_MAX: usize = 10;
pub const DURATION_HOURS: [i32; 4] = [1, 24, 72, 168];

pub(crate) const TICK: Duration = Duration::from_secs(5);
/// Polls ended per pass; the next pass takes the rest.
const PASS: i64 = 100;

/// SQL: the poll of message `m` as JSON ([`Poll`]), NULL without one, as the
/// viewer bound at `$n` reads it. For a NULL viewer (what everyone reads) it
/// has no `mine`.
macro_rules! poll_json {
    ($n:literal) => {
        concat!(
            "(SELECT jsonb_build_object( \
                'multiple', p.multiple, 'ends_at', p.ends_at, 'ended_at', p.ended_at, \
                'answers', (SELECT jsonb_agg(jsonb_build_object('text', a.text, 'votes', \
                        (SELECT count(*) FROM poll_votes v \
                         WHERE v.message_id = p.message_id AND v.idx = a.idx \
                           AND (NOT v.sender_only OR v.user_id = $",
            $n,
            "))) ORDER BY a.idx) \
                    FROM poll_answers a WHERE a.message_id = p.message_id), \
                'voters', (SELECT count(DISTINCT v.user_id) FROM poll_votes v \
                    WHERE v.message_id = p.message_id \
                      AND (NOT v.sender_only OR v.user_id = $",
            $n,
            ")), \
                'mine', CASE WHEN $",
            $n,
            " IS NOT NULL THEN COALESCE( \
                    (SELECT jsonb_agg(v.idx ORDER BY v.idx) FROM poll_votes v \
                     WHERE v.message_id = p.message_id AND v.user_id = $",
            $n,
            "), '[]'::jsonb) END) \
             FROM polls p WHERE p.message_id = m.id)"
        )
    };
}
pub(crate) use poll_json;

/// A message's poll. The question is the message's `content`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Poll {
    pub answers: Vec<Answer>,
    pub multiple: bool,
    /// How many people voted: what an answer's share is taken of.
    pub voters: i64,
    pub ends_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    /// The answers the reader voted for, by index. Left out where the
    /// message goes to everyone: a client keeps the ones it knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mine: Option<Vec<i16>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub votes: i64,
}

impl Poll {
    /// The answers with the most votes: several on a tie, none without votes.
    fn winners(&self) -> Vec<String> {
        let most = self.answers.iter().map(|answer| answer.votes).max();
        self.answers
            .iter()
            .filter(|answer| answer.votes > 0 && Some(answer.votes) == most)
            .map(|answer| answer.text.clone())
            .collect()
    }
}

/// The poll of a new message, as its author sends it.
#[derive(Debug, Deserialize)]
pub struct PollBody {
    pub question: String,
    pub answers: Vec<String>,
    #[serde(default)]
    pub multiple: bool,
    pub duration_hours: i32,
}

/// A checked [`PollBody`].
pub(super) struct NewPoll {
    pub question: String,
    answers: Vec<String>,
    multiple: bool,
    duration_hours: i32,
}

/// One line of plain text: whitespace folded. `Err` names what is wrong.
fn line(raw: &str, max: usize) -> Result<String, &'static str> {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        Err("required")
    } else if text.chars().count() > max {
        Err("too_long")
    } else if text.chars().any(char::is_control) {
        Err("invalid")
    } else {
        Ok(text)
    }
}

pub(super) fn validate(body: &PollBody) -> Result<NewPoll, ApiError> {
    let mut errors = FieldErrors::new();
    let question = line(&body.question, QUESTION_MAX)
        .map_err(|code| errors.insert("question", code))
        .unwrap_or_default();
    let answers = if (ANSWERS_MIN..=ANSWERS_MAX).contains(&body.answers.len()) {
        body.answers
            .iter()
            .map(|answer| line(answer, ANSWER_MAX))
            .collect::<Result<_, _>>()
    } else {
        Err("count")
    };
    let answers = answers
        .map_err(|code| errors.insert("answers", code))
        .unwrap_or_default();
    if !DURATION_HOURS.contains(&body.duration_hours) {
        errors.insert("duration_hours", "invalid");
    }
    super::validate::finish(errors)?;
    Ok(NewPoll {
        question,
        answers,
        multiple: body.multiple,
        duration_hours: body.duration_hours,
    })
}

/// Stores the poll of `message`, just inserted with the question as its
/// `content`, and returns it as its author reads it.
pub(super) async fn insert(
    tx: &mut PgConnection,
    message: Uuid,
    author: Uuid,
    poll: &NewPoll,
) -> Result<Option<Poll>, ApiError> {
    sqlx::query(
        "INSERT INTO polls (message_id, multiple, ends_at) \
         SELECT id, $2, created_at + make_interval(hours => $3) FROM messages WHERE id = $1",
    )
    .bind(message)
    .bind(poll.multiple)
    .bind(poll.duration_hours)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO poll_answers (message_id, idx, text) \
         SELECT $1, (n - 1)::smallint, text FROM unnest($2::text[]) WITH ORDINALITY AS a (text, n)",
    )
    .bind(message)
    .bind(&poll.answers)
    .execute(&mut *tx)
    .await?;
    read(tx, message, Some(author)).await
}

/// The poll of `message` as `viewer` reads it, or everyone without one.
pub(super) async fn read(
    db: impl PgExecutor<'_>,
    message: Uuid,
    viewer: Option<Uuid>,
) -> Result<Option<Poll>, ApiError> {
    let poll: Option<sqlx::types::Json<Poll>> = sqlx::query_scalar(concat!(
        "SELECT ",
        poll_json!("2"),
        " FROM messages m WHERE m.id = $1"
    ))
    .bind(message)
    .bind(viewer)
    .fetch_one(db)
    .await?;
    Ok(poll.map(|poll| poll.0))
}

/// What `user` voted for in each poll among `messages`, for events replayed
/// to them: those carry the choice of whoever acted last.
pub(crate) async fn own_votes(
    db: impl PgExecutor<'_>,
    messages: &[Uuid],
    user: Uuid,
) -> Result<HashMap<Uuid, Vec<i16>>, ApiError> {
    let rows: Vec<(Uuid, Vec<i16>)> = sqlx::query_as(
        "SELECT message_id, array_agg(idx ORDER BY idx) FROM poll_votes \
         WHERE user_id = $1 AND message_id = ANY($2) GROUP BY message_id",
    )
    .bind(user)
    .bind(messages)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/messages/{id}/poll/votes/{idx}",
            get(voters).put(add_vote).delete(remove_vote),
        )
        .route("/api/messages/{id}/poll/end", post(end))
}

type Answered = Result<Path<(Uuid, i16)>, PathRejection>;

async fn add_vote(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    path: Answered,
) -> Result<Json<Message>, ApiError> {
    let Path((id, idx)) = path.map_err(|_| ApiError::NotFound)?;
    vote(&state, id, user.id, idx, true).await.map(Json)
}

async fn remove_vote(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    path: Answered,
) -> Result<Json<Message>, ApiError> {
    let Path((id, idx)) = path.map_err(|_| ApiError::NotFound)?;
    vote(&state, id, user.id, idx, false).await.map(Json)
}

/// `404` when `message` has no poll with an answer `idx`.
fn require_answer(message: &Message, idx: i16) -> Result<(), ApiError> {
    message
        .poll
        .as_ref()
        .and_then(|poll| poll.answers.get(usize::try_from(idx).ok()?))
        .map(|_| ())
        .ok_or(ApiError::NotFound)
}

async fn vote(
    state: &AppState,
    id: Uuid,
    user: Uuid,
    idx: i16,
    add: bool,
) -> Result<Message, ApiError> {
    let (_, initial) = message_for(&state.db, id, user).await?;
    require_answer(&initial, idx)?;
    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, initial.channel_id, user).await?;
    let hidden = if add {
        may_react(&mut tx, &access, &initial, user).await?
    } else {
        false
    };
    // The clock, not the transaction's start: it may have waited for the lock.
    let (multiple, open): (bool, bool) = sqlx::query_as(
        "SELECT multiple, ended_at IS NULL AND ends_at > clock_timestamp() \
         FROM polls WHERE message_id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if !open {
        return Err(ApiError::Validation(FieldErrors::from([("poll", "ended")])));
    }
    // With a single choice a vote takes the place of the one before. Of
    // each row written or deleted: whether only the voter reads it.
    let mut written: Vec<bool> = Vec::new();
    if !add || !multiple {
        written = sqlx::query_scalar(
            "DELETE FROM poll_votes WHERE message_id = $1 AND user_id = $2 AND (idx = $3) <> $4 \
             RETURNING sender_only",
        )
        .bind(id)
        .bind(user)
        .bind(idx)
        .bind(add)
        .fetch_all(&mut *tx)
        .await?;
    }
    if add {
        // A vote cast hidden and later openly becomes open, as a reaction does.
        let vote: Option<bool> = sqlx::query_scalar(
            "INSERT INTO poll_votes (message_id, idx, user_id, sender_only) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (message_id, idx, user_id) DO UPDATE SET sender_only = false \
             WHERE poll_votes.sender_only AND NOT EXCLUDED.sender_only \
             RETURNING sender_only",
        )
        .bind(id)
        .bind(idx)
        .bind(user)
        .bind(hidden)
        .fetch_optional(&mut *tx)
        .await?;
        written.extend(vote);
        if let MessagingChannel::Server { member, .. } = &access {
            crate::servers::membership::touch(&mut tx, member.server.id, user).await?;
        }
    }
    let message = current(&mut tx, id, user, initial, &access).await?;
    let announce = written.contains(&false);
    settle(
        state,
        tx,
        &access,
        message,
        user,
        !written.is_empty(),
        announce,
    )
    .await
}

#[derive(Serialize)]
struct Voters {
    /// Who voted for the answer, first vote first.
    voters: Vec<Author>,
}

/// `GET …/poll/votes/{idx}`: whoever reads the message sees its voters.
async fn voters(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    path: Answered,
) -> Result<Json<Voters>, ApiError> {
    let Path((id, idx)) = path.map_err(|_| ApiError::NotFound)?;
    let (_, message) = message_for(&state.db, id, user.id).await?;
    require_answer(&message, idx)?;
    let rows: Vec<(Uuid, String, Option<String>, bool)> = sqlx::query_as(
        "SELECT u.id, u.name, u.avatar_url, u.deleted_at IS NOT NULL \
         FROM poll_votes v JOIN users u ON u.id = v.user_id \
         WHERE v.message_id = $1 AND v.idx = $2 AND (NOT v.sender_only OR v.user_id = $3) \
         ORDER BY v.created_at, u.id",
    )
    .bind(id)
    .bind(idx)
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Voters {
        voters: rows
            .into_iter()
            .map(|(id, name, avatar_url, deleted)| Author {
                id,
                name,
                avatar_url,
                deleted,
                // Bots do not vote (`bots::ROUTES`).
                bot: false,
                webhook: false,
            })
            .collect(),
    }))
}

/// `POST …/poll/end`: its author or a member with `manage_messages` ends the
/// poll early. One that has ended answers as it is.
async fn end(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(id): Id,
) -> Result<Json<Message>, ApiError> {
    let (_, initial) = message_for(&state.db, id, user.id).await?;
    if initial.poll.is_none() {
        return Err(ApiError::NotFound);
    }
    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, initial.channel_id, user.id).await?;
    if initial.author.id != user.id {
        match &access {
            MessagingChannel::Server { .. } => access.require_manage_messages()?,
            MessagingChannel::Dm { .. } | MessagingChannel::Group { .. } => {
                return Err(ApiError::Forbidden("You can only end your own polls."));
            }
        }
    }
    // Whoever blocks the peer writes nothing into the DM, this line neither.
    if let MessagingChannel::Dm { .. } = &access
        && crate::blocks::in_dm(&mut *tx, initial.channel_id, user.id).await? == Block::Mine
    {
        return Err(ApiError::Blocked);
    }
    let reader = access.reader(user.id);
    let closed = close(&mut tx, access.event_server_id(), id, Some(reader)).await?;
    let message = current(&mut tx, id, user.id, initial, &access).await?;
    tx.commit().await?;
    if closed {
        info!(message_id = %id, by = %user.id, "poll ended early");
        delivery::wake(&state);
        crate::forums::posts::changed_in(&state, message.channel_id).await;
    }
    Ok(Json(message))
}

/// Ends the poll of message `id` under the channel lock held by `tx`, unless
/// it has ended or is gone (`false`): the poll goes out again as ended, and
/// its line follows, by the poll's author and as a reply to it. `reader` is
/// whoever ended it.
async fn close(
    tx: &mut PgConnection,
    server: Uuid,
    id: Uuid,
    reader: Option<Reader>,
) -> Result<bool, ApiError> {
    let ended = sqlx::query(
        "UPDATE polls SET ended_at = LEAST(ends_at, clock_timestamp()) \
         WHERE message_id = $1 AND ended_at IS NULL",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    if !ended {
        return Ok(false);
    }
    let mut message = stored(tx, id, reader.map(|reader| reader.id)).await?;
    persist_event(tx, server, EventKind::E, &mut message, reader).await?;

    let result = read(&mut *tx, id, None).await?.ok_or(ApiError::NotFound)?;
    let line = SystemMessage::PollEnded {
        winners: result.winners(),
        question: message.content,
    };
    // Only a DM has blocks: one who is blocked there reaches the other side
    // with nothing new, this line neither (#619).
    let hidden = message.sender_only
        || crate::blocks::in_dm(&mut *tx, message.channel_id, message.author.id).await?
            == Block::Theirs;
    let line_id: Uuid = sqlx::query_scalar(concat!(
        "INSERT INTO messages (channel_id, author_id, content, reply_to, sender_only, system, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, ",
        sent_now!(),
        ") RETURNING id",
    ))
    .bind(message.channel_id)
    .bind(message.author.id)
    .bind(line.plain())
    .bind(id)
    .bind(hidden)
    .bind(sqlx::types::Json(&line))
    .fetch_one(&mut *tx)
    .await?;
    crate::dms::reopen(
        &mut *tx,
        message.channel_id,
        hidden.then_some(message.author.id),
    )
    .await?;
    let mut line = stored(tx, line_id, None).await?;
    persist_event(tx, server, EventKind::C, &mut line, None).await?;
    crate::forums::posts::line_added(tx, line.channel_id, line.created_at).await?;
    Ok(true)
}

/// Message `id`, which has no files, as `viewer` reads it, or everyone.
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

pub fn start(state: AppState) {
    let Some(every) = state.workers.polls else {
        return;
    };
    if state.poll_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if state.db.is_closed() {
                break;
            }
            match end_due(&state).await {
                Ok(_) => state.worker_passes.finished(Worker::Polls),
                Err(err) => warn!(error = err.code(), "looking for due polls failed"),
            }
        }
    });
}

/// Ends the polls whose time is up, oldest first; returns how many. One that
/// fails is logged and due again on the next pass. With several API
/// processes each poll ends once: [`close`] checks under the lock.
pub async fn end_due(state: &AppState) -> Result<usize, ApiError> {
    let due: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT p.message_id, c.id, COALESCE(c.server_id, c.id) FROM polls p \
         JOIN messages m ON m.id = p.message_id JOIN channels c ON c.id = m.channel_id \
         WHERE p.ended_at IS NULL AND p.ends_at <= now() ORDER BY p.ends_at LIMIT $1",
    )
    .bind(PASS)
    .fetch_all(&state.db)
    .await?;
    let mut ended = 0;
    for (id, channel, server) in due {
        match end_one(state, id, channel, server).await {
            Ok(true) => ended += 1,
            Ok(false) => {}
            Err(err) => warn!(message_id = %id, error = err.code(), "poll not ended"),
        }
    }
    if ended > 0 {
        info!(ended, "polls ended");
        delivery::wake(state);
    }
    Ok(ended)
}

async fn end_one(
    state: &AppState,
    id: Uuid,
    channel: Uuid,
    server: Uuid,
) -> Result<bool, ApiError> {
    let mut tx = state.db.begin().await?;
    delivery::lock_channel(&mut tx, channel).await?;
    let closed = close(&mut tx, server, id, None).await?;
    tx.commit().await?;
    if closed {
        crate::forums::posts::changed_in(state, channel).await;
    }
    Ok(closed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(question: &str, answers: &[&str], duration_hours: i32) -> PollBody {
        PollBody {
            question: question.into(),
            answers: answers.iter().map(|&answer| answer.into()).collect(),
            multiple: false,
            duration_hours,
        }
    }

    fn codes(body: PollBody) -> Vec<(&'static str, &'static str)> {
        match validate(&body) {
            Err(ApiError::Validation(fields)) => fields.into_iter().collect(),
            Err(other) => panic!("{other:?}"),
            Ok(_) => Vec::new(),
        }
    }

    #[test]
    fn a_poll_keeps_to_its_limits() {
        let question = "ä".repeat(QUESTION_MAX);
        let answer = "ä".repeat(ANSWER_MAX);
        assert_eq!(codes(body(&question, &[&answer, "b"], 1)), []);
        assert_eq!(codes(body("a", &["b"; ANSWERS_MAX], 168)), []);
        for (over, want) in [
            (body(" \n ", &["a", "b"], 24), ("question", "required")),
            (
                body(&format!("{question}ä"), &["a", "b"], 24),
                ("question", "too_long"),
            ),
            (body("a\0", &["a", "b"], 24), ("question", "invalid")),
            (body("a", &["b"], 24), ("answers", "count")),
            (body("a", &["b"; ANSWERS_MAX + 1], 24), ("answers", "count")),
            (body("a", &["b", " "], 24), ("answers", "required")),
            (
                body("a", &["b", &format!("{answer}ä")], 24),
                ("answers", "too_long"),
            ),
            (body("a", &["b", "c"], 2), ("duration_hours", "invalid")),
        ] {
            assert_eq!(codes(over), [want]);
        }
    }

    #[test]
    fn a_question_is_one_line() {
        let poll = validate(&body(" When\n do we  play? ", &["a\nb", "c"], 24)).unwrap();
        assert_eq!(poll.question, "When do we play?");
        assert_eq!(poll.answers, ["a b", "c"]);
    }

    #[test]
    fn every_answer_of_a_tie_wins_and_none_without_votes() {
        let poll = |votes: &[i64]| Poll {
            answers: votes
                .iter()
                .enumerate()
                .map(|(at, &votes)| Answer {
                    text: at.to_string(),
                    votes,
                })
                .collect(),
            multiple: false,
            voters: votes.iter().sum(),
            ends_at: Utc::now(),
            ended_at: None,
            mine: None,
        };
        assert_eq!(poll(&[1, 3, 2]).winners(), ["1"]);
        assert_eq!(poll(&[2, 0, 2]).winners(), ["0", "2"]);
        assert!(poll(&[0, 0]).winners().is_empty());
    }
}
