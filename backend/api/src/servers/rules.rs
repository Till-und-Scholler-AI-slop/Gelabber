//! The rules of a server (GEL-160). Whoever holds `manage_server` writes
//! them with `PATCH /api/servers/{id}`; every member reads them with the
//! server's detail, nobody else does. The text follows a message's rules,
//! like the [`welcome`](super::welcome) text.
//!
//! While accepting them is required, a member who has not accepted holds
//! none of [`Permissions::TIMEOUT`](super::permissions::Permissions::TIMEOUT)
//! ([`Membership::needs_rules`]). Whoever joined before that counts as having
//! accepted ([`super::joins::insert_member`]), and the owner is never asked.
//! A changed text asks nobody again: the owner does, by raising the version.
//! A call that runs goes on ([`in_call`]).

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::post;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgExecutor};
use tracing::{info, warn};
use uuid::Uuid;

use super::access;
use super::audit::{self, Action, Entry};
use super::membership::{self, Membership};
use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::UserFrame;
use crate::json::Body;
use crate::path::Id;
use crate::state::AppState;

pub const TEXT_MAX: usize = 4000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/rules/accept", post(accept))
        .route("/api/servers/{id}/rules/ask-again", post(ask_again))
}

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Rules {
    pub text: String,
    /// Members must accept them before they take part.
    pub required: bool,
    /// What a member accepts; [`ask_again`] raises it.
    pub version: i32,
}

pub async fn load(db: impl PgExecutor<'_>, server_id: Uuid) -> Result<Option<Rules>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT rules_text AS text, rules_required AS required, rules_version AS version \
         FROM servers WHERE id = $1 AND rules_text IS NOT NULL",
    )
    .bind(server_id)
    .fetch_optional(db)
    .await?)
}

/// The text and whether accepting it is required after an edit that gives a
/// new `text` (empty for none), a new `required` or both. New rules are
/// required unless the edit says otherwise; without a text nothing is.
pub fn edited(
    before: Option<&Rules>,
    text: Option<String>,
    required: Option<bool>,
) -> (Option<String>, bool) {
    let text = match text {
        Some(text) => (!text.is_empty()).then_some(text),
        None => before.map(|rules| rules.text.clone()),
    };
    let required =
        text.is_some() && required.unwrap_or_else(|| before.is_none_or(|rules| rules.required));
    (text, required)
}

pub async fn store(
    db: &mut PgConnection,
    server_id: Uuid,
    text: Option<&str>,
    required: bool,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE servers SET rules_text = $2, rules_required = $3 WHERE id = $1")
        .bind(server_id)
        .bind(text)
        .bind(required)
        .execute(db)
        .await?;
    Ok(())
}

/// The membership as a call in `channel` reads it: whoever sits there
/// already stays and may do there what they could, whatever rules they still
/// have to accept.
pub async fn in_call(
    state: &AppState,
    member: Membership,
    channel: Uuid,
) -> Result<Membership, ApiError> {
    if !member.needs_rules {
        return Ok(member);
    }
    let seats = state
        .gateway
        .voice_channels_of(member.server.id, member.user_id)
        .await?;
    Ok(if seats.contains(&channel) {
        member.in_call()
    } else {
        member
    })
}

#[derive(Debug, Deserialize)]
struct AcceptBody {
    /// The version the member read.
    version: i32,
}

/// Accepts the rules for the caller. `422 {"version": "outdated"}` when the
/// owner asked again since. Nothing changes for a caller who has none to
/// accept.
async fn accept(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<AcceptBody>,
) -> Result<StatusCode, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    if !member.needs_rules {
        return Ok(StatusCode::NO_CONTENT);
    }
    let accepted = sqlx::query(
        "UPDATE server_members m \
         SET rules_accepted_version = s.rules_version, rules_accepted_at = now() \
         FROM servers s \
         WHERE s.id = m.server_id AND s.rules_version = $3 \
           AND m.server_id = $1 AND m.user_id = $2",
    )
    .bind(server_id)
    .bind(user.id)
    .bind(body.version)
    .execute(&mut *tx)
    .await?;
    if accepted.rows_affected() == 0 {
        return Err(ApiError::Validation(FieldErrors::from([(
            "version", "outdated",
        )])));
    }
    tx.commit().await?;
    info!(%server_id, user_id = %user.id, version = body.version, "server rules accepted");
    // The account's other devices let it write at once.
    let frame = UserFrame::RulesAccepted { s: server_id };
    if let Err(err) = state.gateway.publish_user(user.id, &frame).await {
        warn!(error = err.code(), %server_id, "accepted rules not announced");
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Owner only: every other member has to accept the rules again, from their
/// next message, reaction or join on.
async fn ask_again(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Rules>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require_owner()?;
    let rules: Option<Rules> = sqlx::query_as(
        "UPDATE servers SET rules_version = rules_version + 1 \
         WHERE id = $1 AND rules_required \
         RETURNING rules_text AS text, rules_required AS required, rules_version AS version",
    )
    .bind(server_id)
    .fetch_optional(&mut *tx)
    .await?;
    let rules = rules.ok_or_else(|| {
        ApiError::BadRequest("Members of this server do not have to accept rules.".into())
    })?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerRulesAskAgain),
    )
    .await?;
    tx.commit().await?;
    info!(%server_id, version = rules.version, "members asked to accept the rules again");
    access::publish_changed(&state, server_id).await;
    Ok(Json(rules))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_decides_the_text_and_whether_accepting_is_required() {
        let rules = |required| Rules {
            text: "Alt".into(),
            required,
            version: 0,
        };
        let text = |raw: &str| Some(raw.to_owned());
        assert_eq!(edited(None, text("Neu"), None), (text("Neu"), true));
        assert_eq!(edited(None, text("Neu"), Some(false)), (text("Neu"), false));
        assert_eq!(edited(None, None, Some(false)), (None, false));
        for required in [true, false] {
            let before = rules(required);
            assert_eq!(
                edited(Some(&before), text("Neu"), None),
                (text("Neu"), required),
                "a new text leaves the switch"
            );
            assert_eq!(
                edited(Some(&before), None, Some(!required)),
                (text("Alt"), !required)
            );
            assert_eq!(edited(Some(&before), text(""), Some(true)), (None, false));
        }
    }
}
