//! The server's shared whiteboard (GEL-284): `/api/servers/{id}/whiteboard`.
//!
//! Every member sees it. Drawing needs `send_messages`; an element belongs
//! to whoever drew it, and only they change it. `manage_server` removes
//! anyone's and clears the board.
//!
//! Every change takes the next `revision` of the board, under the lock of its
//! `server_whiteboards` row, and goes to the sockets that have the board open
//! once it is committed (`gateway::whiteboard`). Such a frame is best effort
//! and two may cross: a client sees the hole in the revisions and asks for
//! what changed `since` ([`read`]).

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, put};
use axum::{Router, extract::rejection::QueryRejection};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::audit::{self, Action, Entry};
use super::membership;
use super::permissions::Permission;
use crate::auth::session::CurrentUser;
use crate::auth::validate::has_control;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::WhiteboardChange;
use crate::json::Body;
use crate::path::{Id, Ids};
use crate::state::AppState;

pub const MAX_ELEMENTS: i64 = 5000;
pub const MAX_POINTS: usize = 1000;
pub const MAX_TEXT: usize = 500;
/// The largest coordinate, to every side of the middle.
pub const EDGE: i32 = 100_000;
/// How many changes one answer of [`read`] holds.
pub const PAGE: i64 = 250;
/// A stroke of [`MAX_POINTS`] with every coordinate at its longest.
const MAX_BYTES: usize = 32 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/whiteboard", get(read).delete(clear))
        .route(
            "/api/servers/{id}/whiteboard/elements/{element}",
            put(draw).patch(change).delete(erase),
        )
        .layer(DefaultBodyLimit::max(MAX_BYTES))
}

/// A colour of the reader's own theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Color {
    Text,
    Accent,
    Red,
    Amber,
    Green,
    Blue,
    Violet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    S,
    M,
    L,
}

/// What is drawn, `{"kind", "data"}`. The clients' side is in
/// `docs/native/ui-whiteboard.md` §1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "lowercase")]
pub enum Shape {
    Pen {
        color: Color,
        size: Size,
        /// `x0, y0, x1, y1, …`.
        points: Vec<i32>,
    },
    Note {
        color: Color,
        x: i32,
        y: i32,
        text: String,
    },
    Rect {
        color: Color,
        size: Size,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    Arrow {
        color: Color,
        size: Size,
        x: i32,
        y: i32,
        x2: i32,
        y2: i32,
    },
}

/// Whether a client's cursor or element may be there.
pub fn on_board(at: i32) -> bool {
    (-EDGE..=EDGE).contains(&at)
}

impl Shape {
    fn is_valid(&self) -> bool {
        match self {
            Self::Pen { points, .. } => {
                points.len().is_multiple_of(2)
                    && (1..=MAX_POINTS).contains(&(points.len() / 2))
                    && points.iter().copied().all(on_board)
            }
            Self::Note { x, y, text, .. } => {
                [*x, *y].into_iter().all(on_board)
                    && !text.trim().is_empty()
                    && text.chars().count() <= MAX_TEXT
                    && !has_control(text)
            }
            Self::Rect { x, y, w, h, .. } => {
                *w >= 1
                    && *h >= 1
                    && [*x, *y, x.saturating_add(*w), y.saturating_add(*h)]
                        .into_iter()
                        .all(on_board)
            }
            Self::Arrow { x, y, x2, y2, .. } => [*x, *y, *x2, *y2].into_iter().all(on_board),
        }
    }

    /// The columns `kind` and `data`.
    fn columns(&self) -> Result<(String, Value), ApiError> {
        #[derive(Deserialize)]
        struct Columns {
            kind: String,
            data: Value,
        }
        serde_json::to_value(self)
            .and_then(serde_json::from_value::<Columns>)
            .map(|columns| (columns.kind, columns.data))
            .map_err(|err| ApiError::Internal(format!("whiteboard element: {err}")))
    }
}

/// An element on the board, as clients and the other API processes read it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
pub struct Element {
    pub id: Uuid,
    pub author_id: Uuid,
    /// Its place in the pile: a higher one covers a lower one.
    pub z: i64,
    /// The revision that last changed it.
    pub revision: i64,
    pub kind: String,
    pub data: Value,
}

#[derive(Debug, Serialize, FromRow)]
struct Removed {
    id: Uuid,
    revision: i64,
}

#[derive(Debug, Serialize)]
struct Board {
    /// Whoever applied this answer knows the board up to here.
    revision: i64,
    floor: i64,
    /// Ask again with `since` = `revision`.
    more: bool,
    limit: i64,
    elements: Vec<Element>,
    removed: Vec<Removed>,
}

#[derive(Debug, Default, Deserialize)]
struct Since {
    #[serde(default)]
    since: i64,
}

#[derive(FromRow)]
struct ChangedRow {
    id: Uuid,
    author_id: Uuid,
    z: i64,
    revision: i64,
    kind: String,
    data: Option<Value>,
}

/// `GET`: what changed after `since`, the oldest change first.
async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    query: Result<Query<Since>, QueryRejection>,
) -> Result<Json<Board>, ApiError> {
    let Query(Since { since }) =
        query.map_err(|_| ApiError::BadRequest("since must be a revision".into()))?;
    membership::load(&state.db, server_id, user.id).await?;
    let mut db = state.db.acquire().await?;
    // The revision before the elements: a change in between is in the answer
    // already and comes once more, never not at all.
    let (current, floor) = position(&mut db, server_id).await?;
    let mut rows: Vec<ChangedRow> = sqlx::query_as(
        "SELECT id, author_id, z, revision, kind, data FROM whiteboard_elements \
         WHERE server_id = $1 AND revision > $2 ORDER BY revision LIMIT $3",
    )
    .bind(server_id)
    .bind(since)
    .bind(PAGE + 1)
    .fetch_all(&mut *db)
    .await?;
    let more = rows.len() as i64 > PAGE;
    rows.truncate(PAGE as usize);
    let revision = match rows.last() {
        Some(last) if more => last.revision,
        _ => current,
    };
    let mut elements = Vec::with_capacity(rows.len());
    let mut removed = Vec::new();
    for row in rows {
        match row.data {
            Some(data) => elements.push(Element {
                id: row.id,
                author_id: row.author_id,
                z: row.z,
                revision: row.revision,
                kind: row.kind,
                data,
            }),
            None => removed.push(Removed {
                id: row.id,
                revision: row.revision,
            }),
        }
    }
    Ok(Json(Board {
        revision,
        floor,
        more,
        limit: MAX_ELEMENTS,
        elements,
        removed,
    }))
}

/// The board's `revision` and `floor`; one nobody drew on has no row.
async fn position(db: &mut PgConnection, server_id: Uuid) -> Result<(i64, i64), ApiError> {
    Ok(
        sqlx::query_as("SELECT revision, floor FROM server_whiteboards WHERE server_id = $1")
            .bind(server_id)
            .fetch_optional(db)
            .await?
            .unwrap_or_default(),
    )
}

pub async fn revision(db: &mut PgConnection, server_id: Uuid) -> Result<i64, ApiError> {
    Ok(position(db, server_id).await?.0)
}

/// Takes the board's next revision and with it the lock every change holds
/// until it is committed.
async fn next_revision(db: &mut PgConnection, server_id: Uuid) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar(
        "INSERT INTO server_whiteboards AS b (server_id, revision) VALUES ($1, 1) \
         ON CONFLICT (server_id) DO UPDATE SET revision = b.revision + 1 RETURNING revision",
    )
    .bind(server_id)
    .fetch_one(db)
    .await?)
}

/// Who drew the element and whether it is on the board still.
async fn held(
    db: &mut PgConnection,
    server_id: Uuid,
    id: Uuid,
) -> Result<Option<(Uuid, bool)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT author_id, deleted_at IS NULL FROM whiteboard_elements \
         WHERE server_id = $1 AND id = $2",
    )
    .bind(server_id)
    .bind(id)
    .fetch_optional(db)
    .await?)
}

fn not_yours() -> ApiError {
    ApiError::Forbidden("Someone else drew this.")
}

/// `PUT`: a new element, or the caller's own one again, also after it was
/// removed.
async fn draw(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, id): Ids,
    Body(shape): Body<Shape>,
) -> Result<Json<Element>, ApiError> {
    write(&state, server_id, id, user.id, shape, true).await
}

/// `PATCH`: the caller's own element, `404` once it is gone.
async fn change(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, id): Ids,
    Body(shape): Body<Shape>,
) -> Result<Json<Element>, ApiError> {
    write(&state, server_id, id, user.id, shape, false).await
}

async fn write(
    state: &AppState,
    server_id: Uuid,
    id: Uuid,
    user_id: Uuid,
    shape: Shape,
    may_add: bool,
) -> Result<Json<Element>, ApiError> {
    if !shape.is_valid() {
        return Err(ApiError::Validation(FieldErrors::from([(
            "data", "invalid",
        )])));
    }
    let (kind, data) = shape.columns()?;
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    membership::load(&mut *tx, server_id, user_id)
        .await?
        .require(Permission::SendMessages)?;
    let revision = next_revision(&mut tx, server_id).await?;
    match held(&mut tx, server_id, id).await? {
        Some((author, true)) if author == user_id => {}
        Some((_, false)) | None if !may_add => return Err(ApiError::NotFound),
        Some((author, _)) if author != user_id => return Err(not_yours()),
        _ => {
            let drawn: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM whiteboard_elements \
                 WHERE server_id = $1 AND deleted_at IS NULL",
            )
            .bind(server_id)
            .fetch_one(&mut *tx)
            .await?;
            if drawn >= MAX_ELEMENTS {
                return Err(ApiError::WhiteboardFull);
            }
        }
    }
    let element: Element = sqlx::query_as(
        "INSERT INTO whiteboard_elements AS e (server_id, id, author_id, kind, data, z, revision) \
         VALUES ($1, $2, $3, $4, $5, $6, $6) \
         ON CONFLICT (server_id, id) DO UPDATE \
            SET kind = excluded.kind, data = excluded.data, revision = excluded.revision, \
                deleted_at = NULL \
         RETURNING id, author_id, z, revision, kind, data",
    )
    .bind(server_id)
    .bind(id)
    .bind(user_id)
    .bind(kind)
    .bind(data)
    .bind(revision)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    let change = WhiteboardChange::Set(Arc::new(element.clone()));
    state
        .gateway
        .publish_whiteboard(server_id, revision, change)
        .await;
    Ok(Json(element))
}

/// `DELETE`: the element is gone, `204` also when it was before.
async fn erase(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, id): Ids,
) -> Result<StatusCode, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    if !member.can(Permission::ManageServer) {
        member.require(Permission::SendMessages)?;
    }
    let revision = next_revision(&mut tx, server_id).await?;
    let Some((author, true)) = held(&mut tx, server_id, id).await? else {
        return Ok(StatusCode::NO_CONTENT);
    };
    if author != user.id && !member.can(Permission::ManageServer) {
        return Err(not_yours());
    }
    sqlx::query(
        "UPDATE whiteboard_elements SET data = NULL, deleted_at = now(), revision = $3 \
         WHERE server_id = $1 AND id = $2",
    )
    .bind(server_id)
    .bind(id)
    .bind(revision)
    .execute(&mut *tx)
    .await?;
    forget_removed(&mut tx, server_id).await?;
    tx.commit().await?;
    state
        .gateway
        .publish_whiteboard(server_id, revision, WhiteboardChange::Del(id))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes the rows of elements removed an hour ago or longer: a client away
/// for that long reads the board from the start.
async fn forget_removed(db: &mut PgConnection, server_id: Uuid) -> Result<(), ApiError> {
    sqlx::query(
        "WITH gone AS ( \
            DELETE FROM whiteboard_elements \
            WHERE server_id = $1 AND deleted_at < now() - interval '1 hour' RETURNING revision) \
         UPDATE server_whiteboards SET floor = GREATEST(floor, (SELECT max(revision) FROM gone)) \
         WHERE server_id = $1",
    )
    .bind(server_id)
    .execute(db)
    .await?;
    Ok(())
}

/// `DELETE` on the board: everything on it goes.
async fn clear(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<StatusCode, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    membership::load(&mut *tx, server_id, user.id)
        .await?
        .require(Permission::ManageServer)?;
    let revision = start_over(&mut tx, server_id).await?;
    let drawn = sqlx::query("DELETE FROM whiteboard_elements WHERE server_id = $1")
        .bind(server_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if drawn == 0 {
        return Ok(StatusCode::NO_CONTENT);
    }
    let entry = Entry::new(Action::ServerWhiteboardClear);
    audit::record(&mut tx, server_id, user.id, entry).await?;
    tx.commit().await?;
    state
        .gateway
        .publish_whiteboard(server_id, revision, WhiteboardChange::Reset(true))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

/// The next revision as the `floor`: every client reads the board again.
async fn start_over(db: &mut PgConnection, server_id: Uuid) -> Result<i64, ApiError> {
    let revision = next_revision(&mut *db, server_id).await?;
    sqlx::query("UPDATE server_whiteboards SET floor = $2 WHERE server_id = $1")
        .bind(server_id)
        .bind(revision)
        .execute(db)
        .await?;
    Ok(revision)
}

/// Deletes what `author` drew on one of the boards that hold something of
/// theirs. Answers that board with its revision, to publish once committed.
pub async fn forget_author(
    db: &mut PgConnection,
    author: Uuid,
) -> Result<Option<(Uuid, i64)>, ApiError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT server_id FROM whiteboard_elements WHERE author_id = $1 LIMIT 1",
    )
    .bind(author)
    .fetch_optional(&mut *db)
    .await?;
    let Some(server_id) = found else {
        return Ok(None);
    };
    let revision = start_over(&mut *db, server_id).await?;
    sqlx::query("DELETE FROM whiteboard_elements WHERE server_id = $1 AND author_id = $2")
        .bind(server_id)
        .bind(author)
        .execute(db)
        .await?;
    Ok(Some((server_id, revision)))
}

/// An element in its author's data export.
#[derive(Debug, Serialize, FromRow)]
pub struct Exported {
    pub server_id: Uuid,
    server_name: String,
    pub id: Uuid,
    kind: String,
    data: Value,
    created_at: DateTime<Utc>,
}

/// Up to `limit` elements of `author`, by server and id, after the one named.
pub async fn drawn_by(
    db: &sqlx::PgPool,
    author: Uuid,
    after: (Uuid, Uuid),
    limit: i64,
) -> Result<Vec<Exported>, sqlx::Error> {
    sqlx::query_as(
        "SELECT e.server_id, s.name AS server_name, e.id, e.kind, e.data, e.created_at \
         FROM whiteboard_elements e JOIN servers s ON s.id = e.server_id \
         WHERE e.author_id = $1 AND e.deleted_at IS NULL AND (e.server_id, e.id) > ($2, $3) \
         ORDER BY e.server_id, e.id LIMIT $4",
    )
    .bind(author)
    .bind(after.0)
    .bind(after.1)
    .bind(limit)
    .fetch_all(db)
    .await
}
