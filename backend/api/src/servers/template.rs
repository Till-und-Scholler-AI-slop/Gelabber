//! Template links (GEL-142): the owner saves the server's structure
//! ([`Layout`]) under a code, and whoever opens `/template/{code}` makes a
//! server of their own from it.
//!
//! One link per server, the owner's alone to make, sync and delete. It holds
//! the structure as of the last sync, the names of limited channels
//! included, and nothing that says whose server it is. So the audit log,
//! which moderators read, leaves the code out: it would show them channels
//! they cannot see.
//!
//! A code that does not work gets the same `template_invalid` whatever the
//! reason: unknown, deleted, a blocked server, or a snapshot today's rules
//! refuse. Looking codes up is counted per account.

use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::get;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, PgExecutor};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::auth::user::User;
use crate::error::{ApiError, FieldErrors};
use crate::i18n::layouts::StarterLayout;
use crate::knows::Knows;
use crate::limits::{MINUTE, TEMPLATE_PER_MIN};
use crate::path::Id;
use crate::state::AppState;

use super::ServerRow;
use super::audit::{self, Action, Entry};
use super::invite::{generate_code, normalise_code};
use super::layout::Layout;
use super::membership;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/servers/{id}/template",
            get(own_template)
                .post(create_template)
                .put(sync_template)
                .delete(delete_template),
        )
        .route("/api/templates", get(starter_layouts))
        .route("/api/templates/{code}", get(preview))
}

/// A server's template link as its owner sees it, and in their data export.
#[derive(Debug, Serialize, FromRow)]
pub struct Template {
    pub code: String,
    pub created_at: DateTime<Utc>,
    /// The last sync.
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
struct OwnTemplate {
    template: Option<Template>,
    /// What a link made or synced now would hold.
    layout: Layout,
}

#[derive(Debug, Serialize)]
struct Preview {
    code: String,
    updated_at: DateTime<Utc>,
    layout: Layout,
}

#[derive(Debug, Serialize)]
struct StarterView {
    id: StarterLayout,
    name: &'static str,
    layout: Layout,
}

/// The server's link, if it has one.
pub async fn of_server(
    db: impl PgExecutor<'_>,
    server_id: Uuid,
) -> Result<Option<Template>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT code, created_at, updated_at FROM server_templates WHERE server_id = $1",
    )
    .bind(server_id)
    .fetch_optional(db)
    .await?)
}

/// `layout` as the client `knows` it.
fn shown(layout: Layout, knows: Knows) -> Layout {
    if knows.forums {
        layout
    } else {
        layout.without_forums()
    }
}

async fn own_template(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    knows: Knows,
) -> Result<Json<OwnTemplate>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require_owner()?;
    Ok(Json(OwnTemplate {
        template: of_server(&mut *tx, server_id).await?,
        layout: shown(Layout::of_server(&mut tx, &member.server).await?, knows),
    }))
}

/// The server's structure as a link stores it: `422 template` when it could
/// not be used, `too_many` past [`super::layout::PLACES_MAX`].
async fn snapshot(db: &mut sqlx::PgConnection, server: &ServerRow) -> Result<Value, ApiError> {
    let layout = Layout::of_server(db, server)
        .await?
        .check()
        .map_err(|code| ApiError::Validation(FieldErrors::from([("template", code)])))?;
    serde_json::to_value(layout).map_err(|err| ApiError::Internal(format!("layout: {err}")))
}

/// `201` with the new link; `200` with the one the server has, unchanged.
async fn create_template(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Response, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require_owner()?;
    if let Some(template) = of_server(&mut *tx, server_id).await? {
        return Ok(Json(template).into_response());
    }
    let snapshot = snapshot(&mut tx, &member.server).await?;
    // As for invites: a collision is astronomically unlikely.
    for _ in 0..3 {
        let created: Option<Template> = sqlx::query_as(
            "INSERT INTO server_templates (code, server_id, snapshot) VALUES ($1, $2, $3) \
             ON CONFLICT (code) DO NOTHING RETURNING code, created_at, updated_at",
        )
        .bind(generate_code())
        .bind(server_id)
        .bind(&snapshot)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(template) = created else { continue };
        audit::record(
            &mut tx,
            server_id,
            user.id,
            Entry::new(Action::ServerTemplateCreate),
        )
        .await?;
        tx.commit().await?;
        info!(server_id = %server_id, "template link created");
        return Ok((StatusCode::CREATED, Json(template)).into_response());
    }
    Err(ApiError::Internal(
        "could not allocate a unique template code".to_owned(),
    ))
}

/// The link now holds the server as it stands. `404` without one.
async fn sync_template(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Template>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require_owner()?;
    let snapshot = snapshot(&mut tx, &member.server).await?;
    let template: Template = sqlx::query_as(
        "UPDATE server_templates SET snapshot = $2, updated_at = now() WHERE server_id = $1 \
         RETURNING code, created_at, updated_at",
    )
    .bind(server_id)
    .bind(snapshot)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerTemplateSync),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, "template link synced");
    Ok(Json(template))
}

/// Servers made from it stay as they are. `204` without a link, too.
async fn delete_template(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<StatusCode, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require_owner()?;
    let deleted = sqlx::query("DELETE FROM server_templates WHERE server_id = $1")
        .bind(server_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if deleted > 0 {
        audit::record(
            &mut tx,
            server_id,
            user.id,
            Entry::new(Action::ServerTemplateDelete),
        )
        .await?;
        tx.commit().await?;
        info!(server_id = %server_id, "template link deleted");
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The starter layouts, in the caller's language.
async fn starter_layouts(CurrentUser(user): CurrentUser) -> Json<Vec<StarterView>> {
    let view = |id: StarterLayout| StarterView {
        id,
        name: id.name(user.locale),
        layout: id.layout(user.locale),
    };
    Json(StarterLayout::ALL.map(view).into())
}

async fn preview(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(code): Path<String>,
    knows: Knows,
) -> Result<Json<Preview>, ApiError> {
    let mut preview = by_code(&state, user.id, &code).await?;
    preview.layout = shown(preview.layout, knows);
    Ok(Json(preview))
}

/// What `template` of `POST /api/servers` names: a starter layout or a code.
pub(super) async fn layout(
    state: &AppState,
    user: &User,
    template: &str,
) -> Result<Layout, ApiError> {
    match StarterLayout::from_id(template) {
        Some(starter) => Ok(starter.layout(user.locale)),
        None => Ok(by_code(state, user.id, template).await?.layout),
    }
}

async fn by_code(state: &AppState, user_id: Uuid, raw: &str) -> Result<Preview, ApiError> {
    const BUCKET: &str = "template";
    state
        .limiter
        .hit(BUCKET, &user_id.to_string(), TEMPLATE_PER_MIN, MINUTE)
        .map_err(|retry_after| {
            state.metrics.rate_limited(BUCKET);
            ApiError::RateLimited { retry_after }
        })?;
    let code = normalise_code(raw).ok_or(ApiError::TemplateInvalid)?;
    let (server_id, snapshot, updated_at): (Uuid, Value, DateTime<Utc>) = sqlx::query_as(
        "SELECT t.server_id, t.snapshot, t.updated_at \
         FROM server_templates t JOIN servers s ON s.id = t.server_id \
         WHERE t.code = $1 AND s.blocked_at IS NULL",
    )
    .bind(&code)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::TemplateInvalid)?;
    let Some(layout) = Layout::parse(snapshot) else {
        warn!(%server_id, "template snapshot refused by today's rules");
        return Err(ApiError::TemplateInvalid);
    };
    Ok(Preview {
        code,
        updated_at,
        layout,
    })
}
