//! `/api/servers/{id}/events` and `/api/events/{id}`: what a server plans in
//! one of its voice channels, and who is going (GEL-280).
//!
//! An event is known to whoever sees its voice channel; to everyone else it
//! is a `404`. Planning one needs `manage_channels`; whoever planned it and
//! the holders of that flag change and cancel it. It is over at its end, or
//! [`OPEN_END`] after the start without one, and from then on it is a `404`
//! as well; [`KEPT_DAYS`] later the worker deletes it.
//!
//! Clients read the list again on the server event `{"k": "ev"}`, which
//! names no event: it reaches members who do not see the channel, too.
//! Whoever is going hears of the start, of a moved start and of a cancelled
//! event through their own `ev` frame and a push. The worker
//! ([`start_due`]) claims an event before anything goes out, so its start is
//! announced at most once, also across restarts and API processes.

use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, put};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection};
use tracing::warn;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::{EventNews, EventNotice, UserFrame};
use crate::gateway::{EventKind, publish_server};
use crate::i18n::{ChannelName, Locale};
use crate::json::Body;
use crate::messages::{self, Author};
use crate::path::Id;
use crate::push;
use crate::state::{AppState, Worker};

use super::channel::{self, ChannelKind};
use super::membership::{self, Membership};
use super::permissions::Permission;
use super::validate;

pub const TITLE_MAX: usize = 100;
pub const DESCRIPTION_MAX: usize = 1000;
/// Events of one server that are not over.
pub const MAX: i64 = 100;
/// How long an event without an end lasts, as `over!` has it.
pub const OPEN_END: TimeDelta = TimeDelta::hours(2);
/// How far ahead the list goes. Who may change a later event finds it there
/// all the same.
const LISTED_DAYS: i32 = 30;
/// How long an event stays after it was over.
const KEPT_DAYS: i32 = 30;
const MAX_AHEAD: TimeDelta = TimeDelta::days(366);
const MAX_LENGTH: TimeDelta = TimeDelta::days(14);
/// What the allowed times give way by: the clients check them against their
/// own clock and before the request travels.
const SLACK: TimeDelta = TimeDelta::minutes(1);
/// The first people going, whom the list shows.
const FACES: i64 = 5;

pub(crate) const TICK: Duration = Duration::from_secs(5);
/// Events one pass announces.
const PASS: i64 = 64;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/events", get(list).post(create))
        .route("/api/events/{id}", put(update).delete(cancel))
        .route("/api/events/{id}/going", put(go).delete(stay))
}

/// SQL: when event `e` is over.
macro_rules! over {
    () => {
        "COALESCE(e.ends_at, e.starts_at + interval '2 hours')"
    };
}

/// The select list and joins of an [`EventRow`] as `$1` reads it.
macro_rules! select_events {
    () => {
        "SELECT e.id, e.server_id, e.channel_id, e.title, e.description, e.starts_at, e.ends_at, \
             e.created_by, u.name AS creator_name, u.avatar_url AS creator_avatar, \
             EXISTS (SELECT 1 FROM server_event_going g \
                     WHERE g.event_id = e.id AND g.user_id = $1) AS going, \
             (SELECT count(*) FROM server_event_going g WHERE g.event_id = e.id) AS going_count, \
             COALESCE((SELECT jsonb_agg(jsonb_build_object( \
                           'id', p.id, 'name', p.name, 'avatar_url', p.avatar_url) \
                           ORDER BY p.created_at, p.id) \
                       FROM (SELECT gu.id, gu.name, gu.avatar_url, g.created_at \
                             FROM server_event_going g JOIN users gu ON gu.id = g.user_id \
                             WHERE g.event_id = e.id \
                             ORDER BY g.created_at, gu.id LIMIT $2) p), '[]') AS people \
         FROM server_events e LEFT JOIN users u ON u.id = e.created_by "
    };
}

#[derive(FromRow)]
struct EventRow {
    id: Uuid,
    server_id: Uuid,
    channel_id: Uuid,
    title: String,
    description: String,
    starts_at: DateTime<Utc>,
    ends_at: Option<DateTime<Utc>>,
    created_by: Option<Uuid>,
    creator_name: Option<String>,
    creator_avatar: Option<String>,
    going: bool,
    going_count: i64,
    people: sqlx::types::Json<Vec<Author>>,
}

#[derive(Serialize)]
struct ServerEvent {
    id: Uuid,
    server_id: Uuid,
    channel_id: Uuid,
    title: String,
    /// `""` without one.
    description: String,
    starts_at: DateTime<Utc>,
    ends_at: Option<DateTime<Utc>>,
    /// None once that account is deleted.
    creator: Option<Author>,
    /// The caller may change and cancel it.
    editable: bool,
    /// The caller is going.
    going: bool,
    going_count: i64,
    /// The first [`FACES`] of them.
    people: Vec<Author>,
}

#[derive(Serialize)]
struct Events {
    events: Vec<ServerEvent>,
}

impl EventRow {
    fn seen_by(self, member: &Membership) -> ServerEvent {
        ServerEvent {
            editable: may_change(member, self.created_by),
            creator: self
                .created_by
                .zip(self.creator_name)
                .map(|(id, name)| Author {
                    id,
                    name,
                    avatar_url: self.creator_avatar,
                    deleted: false,
                    bot: false,
                    webhook: false,
                }),
            id: self.id,
            server_id: self.server_id,
            channel_id: self.channel_id,
            title: self.title,
            description: self.description,
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            going: self.going,
            going_count: self.going_count,
            people: self.people.0,
        }
    }
}

fn may_change(member: &Membership, created_by: Option<Uuid>) -> bool {
    created_by == Some(member.user_id) || member.can(Permission::ManageChannels)
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Events>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    let rows: Vec<EventRow> = sqlx::query_as(concat!(
        select_events!(),
        "WHERE e.server_id = $3 AND ",
        over!(),
        " > now() \
           AND ($4 OR e.created_by = $1 OR e.starts_at <= now() + make_interval(days => $5)) \
           AND channel_visible_to(e.channel_id, $1) \
         ORDER BY e.starts_at, e.id"
    ))
    .bind(user.id)
    .bind(FACES)
    .bind(server_id)
    .bind(member.can(Permission::ManageChannels))
    .bind(LISTED_DAYS)
    .fetch_all(&state.db)
    .await?;
    let events = rows.into_iter().map(|row| row.seen_by(&member)).collect();
    Ok(Json(Events { events }))
}

/// The event as its caller, who sees its channel, reads it.
async fn read(state: &AppState, id: Uuid, member: &Membership) -> Result<ServerEvent, ApiError> {
    let row: EventRow = sqlx::query_as(concat!(select_events!(), "WHERE e.id = $3"))
        .bind(member.user_id)
        .bind(FACES)
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(row.seen_by(member))
}

/// What a write needs to know of an event.
#[derive(FromRow)]
struct Planned {
    channel_id: Uuid,
    created_by: Option<Uuid>,
    starts_at: DateTime<Utc>,
}

/// The event, locked, and the caller's membership; `404` when it is over or
/// they do not see its channel.
async fn planned(
    db: &mut PgConnection,
    id: Uuid,
    user: Uuid,
) -> Result<(Membership, Planned), ApiError> {
    let event: Planned = sqlx::query_as(concat!(
        "SELECT e.channel_id, e.created_by, e.starts_at FROM server_events e \
         WHERE e.id = $1 AND ",
        over!(),
        " > now() FOR NO KEY UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ApiError::NotFound)?;
    let (member, _) = channel::channel_for_conn(db, event.channel_id, user).await?;
    Ok((member, event))
}

/// [`planned`] for whoever may change it.
async fn changeable(
    db: &mut PgConnection,
    id: Uuid,
    user: Uuid,
) -> Result<(Membership, Planned), ApiError> {
    let (member, event) = planned(db, id, user).await?;
    if !may_change(&member, event.created_by) {
        member.require(Permission::ManageChannels)?;
    }
    Ok((member, event))
}

/// The whole event, for `POST` and `PUT` alike.
#[derive(Deserialize)]
struct EventBody {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    channel_id: String,
    starts_at: DateTime<Utc>,
    #[serde(default)]
    ends_at: Option<DateTime<Utc>>,
}

#[derive(Debug, PartialEq)]
struct Plan {
    title: String,
    description: String,
    channel_id: Uuid,
    starts_at: DateTime<Utc>,
    ends_at: Option<DateTime<Utc>>,
}

impl EventBody {
    /// `before`: the start of the event as it stands. One that began
    /// already keeps its start, so only a new one is held to the times.
    fn check(self, before: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Result<Plan, ApiError> {
        let mut errors = FieldErrors::new();
        let title = validate::line("title", &self.title, TITLE_MAX, &mut errors);
        if title.as_deref() == Some("") {
            errors.insert("title", "required");
        }
        let description = messages::validate::text(
            "description",
            &self.description,
            DESCRIPTION_MAX,
            &mut errors,
        );
        let channel_id = self.channel_id.parse().ok();
        if channel_id.is_none() {
            errors.insert("channel_id", "invalid");
        }
        if before != Some(self.starts_at) {
            if self.starts_at < now - SLACK {
                errors.insert("starts_at", "too_soon");
            } else if self.starts_at > now + MAX_AHEAD + SLACK {
                errors.insert("starts_at", "too_late");
            }
        }
        if let Some(ends_at) = self.ends_at {
            if ends_at <= self.starts_at || ends_at <= now {
                errors.insert("ends_at", "too_soon");
            } else if ends_at > self.starts_at + MAX_LENGTH {
                errors.insert("ends_at", "too_late");
            }
        }
        validate::finish(errors)?;
        Ok(Plan {
            title: title.expect("validated"),
            description: description.expect("validated"),
            channel_id: channel_id.expect("validated"),
            starts_at: self.starts_at,
            ends_at: self.ends_at,
        })
    }
}

/// `422 channel_id: invalid` unless it is a voice channel of the server that
/// the member sees.
async fn check_channel(
    db: &mut PgConnection,
    member: &Membership,
    channel_id: Uuid,
) -> Result<(), ApiError> {
    let fits = match channel::channel_for_conn(db, channel_id, member.user_id).await {
        Ok((there, channel)) => {
            there.server.id == member.server.id && channel.kind == ChannelKind::Voice
        }
        Err(ApiError::NotFound) => false,
        Err(err) => return Err(err),
    };
    if fits {
        return Ok(());
    }
    Err(ApiError::Validation(FieldErrors::from([(
        "channel_id",
        "invalid",
    )])))
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<EventBody>,
) -> Result<Response, ApiError> {
    membership::load(&state.db, server_id, user.id)
        .await?
        .require(Permission::ManageChannels)?;
    let plan = body.check(None, Utc::now())?;
    // Two at once take turns at the limit.
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    check_channel(&mut tx, &member, plan.channel_id).await?;
    let planned: i64 = sqlx::query_scalar(concat!(
        "SELECT count(*) FROM server_events e WHERE e.server_id = $1 AND ",
        over!(),
        " > now()"
    ))
    .bind(server_id)
    .fetch_one(&mut *tx)
    .await?;
    if planned >= MAX {
        return Err(ApiError::EventsFull);
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO server_events \
             (server_id, channel_id, title, description, starts_at, ends_at, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(server_id)
    .bind(plan.channel_id)
    .bind(&plan.title)
    .bind(&plan.description)
    .bind(plan.starts_at)
    .bind(plan.ends_at)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    publish_list(&state, server_id).await;
    let event = read(&state, id, &member).await?;
    Ok((StatusCode::CREATED, Json(event)).into_response())
}

/// `PUT`: the event as the body has it. A moved start is news to those
/// going, and is announced again when it comes.
async fn update(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(id): Id,
    Body(body): Body<EventBody>,
) -> Result<Json<ServerEvent>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (member, event) = changeable(&mut tx, id, user.id).await?;
    let plan = body.check(Some(event.starts_at), Utc::now())?;
    if plan.channel_id != event.channel_id {
        check_channel(&mut tx, &member, plan.channel_id).await?;
    }
    sqlx::query(
        "UPDATE server_events SET channel_id = $2, title = $3, description = $4, ends_at = $6, \
             notified_at = CASE WHEN starts_at = $5 THEN notified_at END, starts_at = $5 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(plan.channel_id)
    .bind(&plan.title)
    .bind(&plan.description)
    .bind(plan.starts_at)
    .bind(plan.ends_at)
    .execute(&mut *tx)
    .await?;
    let news = if plan.starts_at == event.starts_at {
        None
    } else {
        Some(News::of(&mut tx, id, Some(user.id)).await?)
    };
    tx.commit().await?;
    publish_list(&state, member.server.id).await;
    if let Some(news) = news {
        news.tell(&state, EventNews::Moved).await;
    }
    Ok(Json(read(&state, id, &member).await?))
}

async fn cancel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(id): Id,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.begin().await?;
    let (member, _) = changeable(&mut tx, id, user.id).await?;
    let news = News::of(&mut tx, id, Some(user.id)).await?;
    sqlx::query("DELETE FROM server_events WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    publish_list(&state, member.server.id).await;
    news.tell(&state, EventNews::Cancelled).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT …/going`: the caller is going.
async fn go(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(id): Id,
) -> Result<Json<ServerEvent>, ApiError> {
    mark(&state, id, user.id, true).await
}

/// `DELETE …/going`: they are not after all.
async fn stay(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(id): Id,
) -> Result<Json<ServerEvent>, ApiError> {
    mark(&state, id, user.id, false).await
}

async fn mark(
    state: &AppState,
    id: Uuid,
    user: Uuid,
    going: bool,
) -> Result<Json<ServerEvent>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (member, _) = planned(&mut tx, id, user).await?;
    let query = if going {
        "INSERT INTO server_event_going (event_id, server_id, user_id) VALUES ($1, $2, $3) \
         ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM server_event_going WHERE event_id = $1 AND server_id = $2 AND user_id = $3"
    };
    let changed = sqlx::query(query)
        .bind(id)
        .bind(member.server.id)
        .bind(user)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        > 0;
    tx.commit().await?;
    if changed {
        publish_list(state, member.server.id).await;
    }
    Ok(Json(read(state, id, &member).await?))
}

/// Every client of the server that shows events reads them again. Only to
/// sockets that know events (`crate::knows`).
async fn publish_list(state: &AppState, server_id: Uuid) {
    let delta = serde_json::json!({ "k": "ev" });
    if let Err(err) = publish_server(state, server_id, EventKind::E, None, Some(delta)).await {
        warn!(error = err.code(), %server_id, "events change not published");
    }
}

/// What those going to an event are told of it, read while it is there.
pub struct News {
    event: Uuid,
    about: About,
    to: Vec<Recipient>,
}

#[derive(FromRow)]
struct About {
    server_id: Uuid,
    server_name: String,
    channel_id: Uuid,
    #[sqlx(flatten)]
    voice: ChannelName,
    title: String,
    starts_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct Recipient {
    user_id: Uuid,
    locale: Locale,
    quiet: bool,
}

impl News {
    /// Everyone going who still sees the voice channel, but `besides`, who
    /// did it. Quiet, as a mention there would be: in Do not disturb, with
    /// the channel, its category or the server muted, and at the level
    /// "nothing".
    async fn of(
        db: &mut PgConnection,
        event: Uuid,
        besides: Option<Uuid>,
    ) -> Result<Self, ApiError> {
        let about: About = sqlx::query_as(
            "SELECT e.server_id, s.name AS server_name, e.channel_id, c.name, c.starter_key, \
                 e.title, e.starts_at \
             FROM server_events e JOIN servers s ON s.id = e.server_id \
             JOIN channels c ON c.id = e.channel_id WHERE e.id = $1",
        )
        .bind(event)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ApiError::NotFound)?;
        let to = sqlx::query_as(concat!(
            "SELECT g.user_id, u.locale, (",
            crate::dnd_active!(),
            " OR (ss.muted IS TRUE AND (ss.muted_until IS NULL OR ss.muted_until > now())) \
              OR (cs.muted IS TRUE AND (cs.muted_until IS NULL OR cs.muted_until > now())) \
              OR COALESCE(cs.level, gs.level, ss.level, 'all') = 'none' OR ",
            crate::category_mutes!(),
            ") AS quiet \
             FROM server_events e JOIN server_event_going g ON g.event_id = e.id \
             JOIN users u ON u.id = g.user_id \
             JOIN servers s ON s.id = e.server_id JOIN channels ch ON ch.id = e.channel_id \
             LEFT JOIN notification_settings ss ON ss.user_id = u.id \
               AND ss.scope_kind = 'server' AND ss.scope_id = s.id \
             LEFT JOIN notification_settings cs ON cs.user_id = u.id \
               AND cs.scope_kind = 'channel' AND cs.scope_id = ch.id \
             LEFT JOIN notification_settings gs ON gs.user_id = u.id \
               AND gs.scope_kind = 'category' AND gs.scope_id = ch.category_id \
             WHERE e.id = $1 AND g.user_id IS DISTINCT FROM $2 AND s.blocked_at IS NULL \
               AND u.deactivated_at IS NULL AND u.disabled_at IS NULL \
               AND channel_visible_to(ch.id, g.user_id) \
             ORDER BY g.created_at, g.user_id"
        ))
        .bind(event)
        .bind(besides)
        .fetch_all(&mut *db)
        .await?;
        Ok(Self { event, about, to })
    }

    /// The events that go with their voice channel `channel_id`.
    pub async fn of_channel(
        db: &mut PgConnection,
        channel_id: Uuid,
        besides: Uuid,
    ) -> Result<Vec<Self>, ApiError> {
        let events: Vec<Uuid> = sqlx::query_scalar(concat!(
            "SELECT e.id FROM server_events e WHERE e.channel_id = $1 AND ",
            over!(),
            " > now() ORDER BY e.starts_at, e.id"
        ))
        .bind(channel_id)
        .fetch_all(&mut *db)
        .await?;
        let mut news = Vec::with_capacity(events.len());
        for event in events {
            news.push(Self::of(db, event, Some(besides)).await?);
        }
        Ok(news)
    }

    pub async fn tell(self, state: &AppState, news: EventNews) {
        let at = Utc::now();
        let id = Uuid::new_v4();
        let about = &self.about;
        let notices: Vec<(Uuid, EventNotice)> = self
            .to
            .iter()
            .map(|to| {
                let notice = EventNotice {
                    id,
                    k: news,
                    event: self.event,
                    server: about.server_id,
                    channel: about.channel_id,
                    title: about.title.clone(),
                    server_name: about.server_name.clone(),
                    voice: about.voice.shown(to.locale).to_owned(),
                    starts_at: about.starts_at,
                    at,
                    q: to.quiet,
                };
                (to.user_id, notice)
            })
            .collect();
        futures_util::stream::iter(&notices)
            .for_each_concurrent(8, |(user, notice)| {
                crate::dms::publish(state, *user, UserFrame::ServerEvent { n: notice.clone() })
            })
            .await;
        push::events::announce(
            state,
            notices
                .into_iter()
                .filter(|(_, notice)| !notice.q)
                .collect(),
        );
    }
}

pub fn start(state: AppState) {
    let Some(every) = state.workers.events else {
        return;
    };
    if state.event_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            match pass(&state).await {
                Ok(()) => state.worker_passes.finished(Worker::Events),
                Err(err) => warn!(error = ?err, "events pass failed"),
            }
        }
    });
}

async fn pass(state: &AppState) -> Result<(), ApiError> {
    start_due(state).await?;
    delete_old(state).await
}

/// Announces up to [`PASS`] events that began, the earliest first. The
/// claim comes first: a process that dies in between leaves an event
/// unannounced, never announced twice. One that was over before any process
/// saw it start is not announced.
pub async fn start_due(state: &AppState) -> Result<(), ApiError> {
    let due: Vec<Uuid> = sqlx::query_scalar(concat!(
        "UPDATE server_events SET notified_at = now() WHERE id IN \
             (SELECT e.id FROM server_events e \
              WHERE e.starts_at <= now() AND e.notified_at IS NULL AND ",
        over!(),
        " > now() ORDER BY e.starts_at LIMIT $1 FOR UPDATE SKIP LOCKED) \
         RETURNING id"
    ))
    .bind(PASS)
    .fetch_all(&state.db)
    .await?;
    for event in due {
        let mut db = state.db.acquire().await?;
        match News::of(&mut db, event, None).await {
            Ok(news) => {
                drop(db);
                news.tell(state, EventNews::Started).await;
            }
            // Cancelled since the claim.
            Err(ApiError::NotFound) => {}
            Err(err) => warn!(error = ?err, %event, "start of an event not announced"),
        }
    }
    Ok(())
}

/// Deletes the events that were over [`KEPT_DAYS`] ago, with who was going.
pub async fn delete_old(state: &AppState) -> Result<(), ApiError> {
    sqlx::query(concat!(
        "DELETE FROM server_events e \
         WHERE e.starts_at < now() - make_interval(days => $1) AND ",
        over!(),
        " < now() - make_interval(days => $1)"
    ))
    .bind(KEPT_DAYS)
    .execute(&state.db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(starts_at: DateTime<Utc>, ends_at: Option<DateTime<Utc>>) -> EventBody {
        EventBody {
            title: " Game night ".into(),
            description: "Bring\r\nsnacks ".into(),
            channel_id: Uuid::nil().to_string(),
            starts_at,
            ends_at,
        }
    }

    fn codes(
        body: EventBody,
        before: Option<DateTime<Utc>>,
        now: DateTime<Utc>,
    ) -> Vec<(&'static str, &'static str)> {
        match body.check(before, now) {
            Ok(_) => Vec::new(),
            Err(ApiError::Validation(fields)) => fields.into_iter().collect(),
            Err(other) => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_text_is_trimmed_and_has_its_limits() {
        let now = Utc::now();
        let plan = body(now, None).check(None, now).unwrap();
        assert_eq!(plan.title, "Game night");
        assert_eq!(plan.description, "Bring\nsnacks");
        let blank = EventBody {
            title: "  ".into(),
            description: "x".repeat(DESCRIPTION_MAX + 1),
            channel_id: "lounge".into(),
            ..body(now, None)
        };
        assert_eq!(
            codes(blank, None, now),
            [
                ("channel_id", "invalid"),
                ("description", "too_long"),
                ("title", "required")
            ]
        );
        let long = EventBody {
            title: "x".repeat(TITLE_MAX + 1),
            ..body(now, None)
        };
        assert_eq!(codes(long, None, now), [("title", "too_long")]);
    }

    #[test]
    fn a_start_is_ahead_and_at_most_a_year() {
        let now = Utc::now();
        let start = |ahead: TimeDelta| codes(body(now + ahead, None), None, now);
        assert_eq!(start(TimeDelta::minutes(-5)), [("starts_at", "too_soon")]);
        assert_eq!(start(TimeDelta::zero()), []);
        assert_eq!(start(TimeDelta::days(366)), []);
        assert_eq!(start(TimeDelta::days(367)), [("starts_at", "too_late")]);
        // One that runs keeps its start, but does not move to another past one.
        let begun = now - TimeDelta::hours(1);
        assert_eq!(codes(body(begun, None), Some(begun), now), []);
        assert_eq!(
            codes(body(begun - TimeDelta::hours(1), None), Some(begun), now),
            [("starts_at", "too_soon")]
        );
    }

    #[test]
    fn an_end_comes_after_the_start_and_after_now() {
        let now = Utc::now();
        let hour = TimeDelta::hours(1);
        let end = |ends_at| codes(body(now + hour, Some(ends_at)), None, now);
        assert_eq!(end(now + hour), [("ends_at", "too_soon")]);
        assert_eq!(end(now + hour * 2), []);
        assert_eq!(end(now + hour * 2 + MAX_LENGTH), [("ends_at", "too_late")]);
        let begun = now - hour * 2;
        assert_eq!(
            codes(body(begun, Some(now - hour)), Some(begun), now),
            [("ends_at", "too_soon")]
        );
    }
}
