//! A member's nickname in a server (GEL-91): inside the server it replaces
//! their account name. Every member sets their own
//! (`PATCH /api/servers/{id}/members/me`), except during a timeout or with
//! one of the server's blocked name words (GEL-154); a
//! moderator clears someone else's under the timeout's rank rules
//! (`DELETE /api/servers/{id}/members/{user_id}/nickname`), which the audit
//! log keeps with the old nickname. The nickname is part of the membership
//! row, so it ends with the membership.
//!
//! Every change reaches the server's members as the member event
//! `{"k": "m", "profile": …, "nickname": …}`, the one a profile change sends
//! ([`crate::profile::publish_changed`]).

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{delete, patch};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::auth::user::ProfileSummary;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::{EventKind, publish_server};
use crate::json::Body;
use crate::path::{Id, Ids};
use crate::servers::audit::{self, Action, Changes, Entry};
use crate::servers::membership;
use crate::servers::moderation::{self, NICKNAME};
use crate::servers::permissions::Permission;
use crate::servers::safety::Safety;
use crate::servers::validate;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/members/me", patch(set_own))
        .route(
            "/api/servers/{id}/members/{user_id}/nickname",
            delete(reset),
        )
}

#[derive(Debug, Default, Deserialize)]
pub struct NicknameBody {
    /// `null`, missing, empty or blank clears it.
    #[serde(default)]
    pub nickname: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct NicknameView {
    /// As saved: trimmed, `None` when cleared.
    pub nickname: Option<String>,
}

/// Sets or clears the caller's nickname. Setting the one they have changes
/// nothing and sends nothing.
async fn set_own(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<NicknameBody>,
) -> Result<Json<NicknameView>, ApiError> {
    let mut errors = FieldErrors::new();
    let nickname = validate::nickname(body.nickname.as_deref(), &mut errors);
    validate::finish(errors)?;
    let nickname = nickname.expect("validated");

    // Shared, so a leave, kick or ban, which hold the row exclusively,
    // either comes first and this is a 404, or waits for the event.
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    if let Some(until) = member.timeout_until {
        return Err(ApiError::TimedOut { until });
    }
    // The server's blocked name words (GEL-154) hold for the name it
    // shows, as for the account name at the join; clearing is always fine.
    if let Some(nickname) = nickname.as_deref() {
        Safety::load(&mut *tx, server_id)
            .await?
            .allow_name(nickname)?;
    }
    let changed = sqlx::query(
        "UPDATE server_members SET nickname = $3 \
         WHERE server_id = $1 AND user_id = $2 AND nickname IS DISTINCT FROM $3",
    )
    .bind(server_id)
    .bind(user.id)
    .bind(nickname.as_deref())
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    if changed {
        announce(&state, &mut tx, server_id, user.id).await;
    }
    tx.commit().await?;
    Ok(Json(NicknameView { nickname }))
}

/// Clears another member's nickname. `204` also when they had none; only a
/// nickname actually cleared is written to the audit log and sent.
async fn reset(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, target_id): Ids,
) -> Result<StatusCode, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    let actor = membership::load(&mut *tx, server_id, user.id).await?;
    actor.require(Permission::ModerateMembers)?;
    moderation::guard_target(&mut tx, &actor, target_id, &NICKNAME)
        .await?
        .ok_or(ApiError::NotFound)?;

    let old: Option<String> = sqlx::query_scalar(
        "SELECT nickname FROM server_members WHERE server_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(server_id)
    .bind(target_id)
    .fetch_optional(&mut *tx)
    .await?
    .flatten();
    let Some(old) = old else {
        return Ok(StatusCode::NO_CONTENT);
    };
    sqlx::query("UPDATE server_members SET nickname = NULL WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(target_id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::MemberNicknameReset)
            .user(target_id)
            .changes(Changes::default().field("nickname", Some(old.as_str()), None)),
    )
    .await?;
    announce(&state, &mut tx, server_id, target_id).await;
    tx.commit().await?;
    info!(%server_id, user_id = %target_id, "member nickname reset");
    Ok(StatusCode::NO_CONTENT)
}

/// The member event about `user_id`, as read in `tx`: its profile and its
/// nickname in the server.
#[derive(FromRow)]
struct MemberChange {
    #[sqlx(flatten)]
    profile: ProfileSummary,
    nickname: Option<String>,
}

/// Sends the member's profile and nickname, as read in the transaction
/// that changed it, before its commit: two changes of one member are sent
/// in the order of their row locks. Best effort, like the other server
/// events: a client that misses it has the nickname on its next detail
/// read.
async fn announce(state: &AppState, tx: &mut PgConnection, server_id: Uuid, user_id: Uuid) {
    let row = sqlx::query_as::<_, MemberChange>(concat!(
        "SELECT u.id AS user_id, u.name, u.username, u.avatar_url, ",
        crate::status_columns!(),
        ", u.accent_color, u.avatar_decoration, u.name_font, u.name_color, m.nickname, ",
        crate::worn_tag!("$3"),
        " AS tag \
         FROM server_members m JOIN users u ON u.id = m.user_id \
         WHERE m.server_id = $1 AND m.user_id = $2",
    ))
    .bind(server_id)
    .bind(user_id)
    .bind(state.directory)
    .fetch_optional(&mut *tx)
    .await;
    match row {
        Ok(Some(row)) => {
            publish_member(state, server_id, &row.profile, row.nickname.as_deref()).await;
        }
        Ok(None) => {}
        Err(err) => warn!(error = %err, %server_id, "changed member not loaded for the event"),
    }
}

/// The server event `{"k": "m", "profile": …, "nickname": …}` about
/// `profile`'s owner on the server's topic. A v0.28 client reads the
/// profile and ignores the nickname.
pub(crate) async fn publish_member(
    state: &AppState,
    server_id: Uuid,
    profile: &ProfileSummary,
    nickname: Option<&str>,
) {
    if let Err(err) = publish_server(
        state,
        server_id,
        EventKind::E,
        Some(profile.user_id),
        Some(serde_json::json!({ "k": "m", "profile": profile, "nickname": nickname })),
    )
    .await
    {
        warn!(error = err.code(), %server_id, "member event not published");
    }
}
