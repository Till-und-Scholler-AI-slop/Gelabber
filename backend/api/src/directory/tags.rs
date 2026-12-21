//! Server tags (GEL-98): the two to four characters, with an emoji if the
//! owner likes, that a listed server gives itself ([`super::settings`]) and
//! that its members may wear next to their name.
//!
//! Nobody wears a tag without choosing it (`PUT /api/me/server-tag`), and
//! the choice names a server they belong to: `users.shown_tag_server_id`
//! references the membership and goes with it. Whether the tag shows is
//! decided on every read, by [`worn_tag!`](crate::worn_tag): the directory
//! is on, and the server is listed, neither delisted nor blocked, and has a
//! tag. So a private server is never named, also not to its own members, and
//! a server listed again shows its tag again. Whoever reads a person's card
//! reduced ([`card_whole!`](crate::card_whole)) does not get their tag.
//!
//! Open clients learn of a change through the ordinary profile change
//! (`profile::publish_changed`). Triggers queue whom it concerns in
//! `server_tag_changes` (migration 0128), and the worker here announces
//! them, so no request waits for a big server's members.

use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use tracing::warn;
use uuid::Uuid;

use super::require_enabled;
use crate::auth::session::CurrentUser;
use crate::auth::user::User;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::state::{AppState, Worker};

/// How often the worker looks for changed tags to announce.
pub(crate) const TICK: Duration = Duration::from_secs(2);
/// People announced per step; the next step takes the rest.
const BATCH: i64 = 200;
/// People announced at once.
const PARALLEL: usize = 8;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/me/server-tag", get(read).put(choose))
}

/// A tag as everyone who may see it gets it. Two servers may have the same
/// one; `server_id` leads to the listing that tells them apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerTag {
    pub server_id: Uuid,
    pub text: String,
    /// One standard emoji in front of the text.
    pub emoji: Option<String>,
}

/// SQL: the [`ServerTag`] user `u` wears, as JSON, or NULL. `$directory` is
/// the parameter that carries `AppState::directory`. The one rule for every
/// answer and event that shows a tag; it needs no look at the membership,
/// which the foreign key of the choice holds.
#[macro_export]
macro_rules! worn_tag {
    ($directory:literal) => {
        concat!(
            "(SELECT jsonb_build_object( \
                         'server_id', l.server_id, 'text', l.tag, 'emoji', l.tag_emoji) \
              FROM server_listings l JOIN servers s ON s.id = l.server_id \
              WHERE ",
            $directory,
            "::boolean AND l.server_id = u.shown_tag_server_id AND l.tag IS NOT NULL AND ",
            $crate::listing_shown!(),
            ")"
        )
    };
}

/// The tag `user_id` wears.
pub async fn worn(state: &AppState, user_id: Uuid) -> Result<Option<ServerTag>, ApiError> {
    let tag: Option<sqlx::types::Json<ServerTag>> = sqlx::query_scalar(concat!(
        "SELECT ",
        crate::worn_tag!("$2"),
        " FROM users u WHERE u.id = $1"
    ))
    .bind(user_id)
    .bind(state.directory)
    .fetch_optional(&state.db)
    .await?
    .flatten();
    Ok(tag.map(|tag| tag.0))
}

/// A tag the account may wear, with the server it belongs to.
#[derive(Debug, Serialize, FromRow)]
pub struct Choice {
    pub server_id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    pub text: String,
    pub emoji: Option<String>,
}

/// `GET` and `PUT /api/me/server-tag`. Private to the account.
#[derive(Debug, Serialize)]
pub struct Choices {
    /// Whose tag the account chose. Not among `tags` while that server's tag
    /// does not show: then nobody sees it.
    pub server_id: Option<Uuid>,
    /// The tags of the account's servers that show, by server name.
    pub tags: Vec<Choice>,
}

async fn load(state: &AppState, user_id: Uuid) -> Result<Choices, ApiError> {
    let server_id = sqlx::query_scalar("SELECT shown_tag_server_id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?
        .flatten();
    let tags = sqlx::query_as(concat!(
        "SELECT s.id AS server_id, s.name, s.icon_url, l.tag AS text, l.tag_emoji AS emoji \
         FROM server_members m JOIN servers s ON s.id = m.server_id \
         JOIN server_listings l ON l.server_id = s.id \
         WHERE m.user_id = $1 AND l.tag IS NOT NULL AND ",
        crate::listing_shown!(),
        " ORDER BY lower(s.name), s.id"
    ))
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Choices { server_id, tags })
}

async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Choices>, ApiError> {
    require_enabled(&state)?;
    Ok(Json(load(&state, user.id).await?))
}

/// `server_id: null` wears none.
#[derive(Debug, Deserialize)]
pub struct ChooseBody {
    #[serde(default)]
    server_id: Option<String>,
}

/// Wears the tag of `server_id`, or none. `unavailable` for a server the
/// account is not in or whose tag does not show, whichever it is.
async fn choose(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<ChooseBody>,
) -> Result<Json<Choices>, ApiError> {
    require_enabled(&state)?;
    let refused = || ApiError::Validation(FieldErrors::from([("server_id", "unavailable")]));
    let server_id = body
        .server_id
        .map(|raw| Uuid::parse_str(&raw).map_err(|_| refused()))
        .transpose()?;
    let chosen = sqlx::query(concat!(
        "UPDATE users SET shown_tag_server_id = $2 \
         WHERE id = $1 AND ($2::uuid IS NULL OR EXISTS ( \
             SELECT 1 FROM server_members m JOIN servers s ON s.id = m.server_id \
             JOIN server_listings l ON l.server_id = s.id \
             WHERE m.user_id = $1 AND m.server_id = $2 AND l.tag IS NOT NULL AND ",
        crate::listing_shown!(),
        "))"
    ))
    .bind(user.id)
    .bind(server_id)
    .execute(&state.db)
    .await
    .map_err(|err| match &err {
        // The membership ended after the check above.
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => refused(),
        _ => err.into(),
    })?
    .rows_affected();
    if chosen == 0 {
        return Err(refused());
    }
    Ok(Json(load(&state, user.id).await?))
}

/// Announces a batch of people whose tag changed or went, each once and as
/// it is now. The rows stay locked until that is done, so a step that dies
/// leaves them to the next one, here or in another API process.
pub async fn announce(state: &AppState) -> Result<usize, ApiError> {
    let mut tx = state.db.begin().await?;
    let queued: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM server_tag_changes WHERE id IN ( \
             SELECT id FROM server_tag_changes ORDER BY id LIMIT $1 FOR UPDATE SKIP LOCKED) \
         RETURNING user_id",
    )
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;
    if !queued.is_empty() {
        let people: Vec<User> = sqlx::query_as(concat!(
            "SELECT ",
            crate::user_columns!(),
            " FROM users u WHERE u.id = ANY($1) AND u.deleted_at IS NULL"
        ))
        .bind(&queued)
        .fetch_all(&mut *tx)
        .await?;
        futures_util::stream::iter(&people)
            .for_each_concurrent(PARALLEL, |user| {
                crate::profile::publish_changed(state, user)
            })
            .await;
    }
    tx.commit().await?;
    Ok(queued.len())
}

pub fn start(state: AppState) {
    let Some(every) = state.workers.server_tags else {
        return;
    };
    if state.server_tag_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            loop {
                match announce(&state).await {
                    Ok(n) if n as i64 >= BATCH => {}
                    Ok(_) => {
                        state.worker_passes.finished(Worker::ServerTags);
                        break;
                    }
                    Err(err) => {
                        warn!(error = err.code(), "changed server tags not announced");
                        break;
                    }
                }
            }
        }
    });
}
