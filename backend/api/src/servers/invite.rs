//! Invite links. The code is the last path segment of the link the web app
//! renders (`/invite/{code}`); joining needs a session, so an anonymous
//! visitor sees the public preview, goes through login/register and lands
//! back here.
//!
//! The public preview and its picture (GEL-123) are all an invite tells
//! without a session: name, picture, member count and when the link ends.
//! Whatever keeps a link from working (unknown, expired, used up, a blocked
//! server) gets the same `invite_invalid`, so trying codes teaches nothing;
//! only a pause of joins says so. Both routes are counted per client address.
//!
//! Any member may create an invite (that is how communities grow); listing
//! and revoking the server's invites needs `manage_server`, except that the
//! creator may always revoke their own. Every member may list their own
//! links that still work, so a dialog can offer one again instead of
//! making another.

use axum::Router;
use axum::extract::{Path, State};
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use chrono::{DateTime, Duration, Utc};
use gelabber_shared::ticket::ALPHABET;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use tracing::info;
use uuid::Uuid;

use crate::auth::oidc::routes::Peer;
use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::limits::{self, INVITE_PICTURE_PER_MIN, INVITE_PREVIEW_PER_MIN};
use crate::path::Id;
use crate::state::AppState;

use super::ServerView;
use super::audit::{self, Action, Entry};
use super::icon;
use super::joins::{self, JoinedVia};
use super::membership::{self, Membership};
use super::moderation;
use super::permissions::Permission;
use super::safety::Safety;
use super::validate;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/servers/{id}/invites",
            get(list_invites).post(create_invite),
        )
        .route("/api/servers/{id}/invites/mine", get(list_own_invites))
        .route(
            "/api/invites/{code}",
            get(preview_invite).delete(revoke_invite),
        )
        .route("/api/invites/{code}/public", get(public_preview))
        .route("/api/invites/{code}/public/picture", get(public_picture))
        .route("/api/invites/{code}/join", post(join))
}

/// Lower-case only and without 0/o, 1/l/i: links get read aloud, typed and
/// retyped from screenshots, so no character may be confusable with another.
/// 30 symbols × 12 places ≈ 5·10¹⁷ codes. Same alphabet as media tickets.
pub const CODE_LEN: usize = 12;

pub fn generate_code() -> String {
    let mut rng = rand::rng();
    (0..CODE_LEN)
        .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
        .collect()
}

/// Shape check before the database sees a code from the URL. Upper-case
/// input is accepted (someone retyped it) and folded to the stored form.
pub fn normalise_code(raw: &str) -> Option<String> {
    let code = raw.trim().to_ascii_lowercase();
    (code.len() == CODE_LEN && code.bytes().all(|b| ALPHABET.contains(&b))).then_some(code)
}

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Invite {
    pub code: String,
    pub server_id: Uuid,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub max_uses: Option<i32>,
    pub uses: i32,
}

/// An invite as the API answers it: the row and who made it.
#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct InviteView {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub invite: Invite,
    pub creator_name: String,
    pub creator_avatar_url: Option<String>,
}

impl Invite {
    fn is_usable(&self, now: DateTime<Utc>) -> bool {
        let not_expired = self.expires_at.is_none_or(|at| at > now);
        let has_uses = self.max_uses.is_none_or(|max| self.uses < max);
        not_expired && has_uses
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct CreateInviteBody {
    /// Omit for unlimited.
    pub max_uses: Option<i64>,
    /// Omit for a link that never expires.
    pub expires_in_hours: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct InvitePreview {
    pub code: String,
    pub server: InviteServer,
    pub expires_at: Option<DateTime<Utc>>,
    /// Already a member: the client can skip straight to the server.
    pub member: bool,
}

#[derive(Debug, Serialize, FromRow)]
pub struct InviteServer {
    pub id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    pub member_count: i64,
}

/// [`InvitePreview`] for someone without a session.
#[derive(Debug, Serialize)]
pub struct PublicInvitePreview {
    pub code: String,
    pub server: PublicInviteServer,
    pub expires_at: Option<DateTime<Utc>>,
}

/// Without the server's id, which `icon_url` of a session's preview holds
/// too: this one goes by the invite's code.
#[derive(Debug, Serialize)]
pub struct PublicInviteServer {
    pub name: String,
    pub icon_url: Option<String>,
    pub member_count: i64,
}

async fn list_invites(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Vec<InviteView>>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ManageServer)?;
    Ok(Json(usable_invites(&state.db, server_id, None).await?))
}

/// The caller's own links that still work, newest first. Any member: the
/// invite dialog offers one of them again instead of making a new link.
async fn list_own_invites(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Vec<InviteView>>, ApiError> {
    membership::load(&state.db, server_id, user.id).await?;
    Ok(Json(
        usable_invites(&state.db, server_id, Some(user.id)).await?,
    ))
}

/// The server's links that can still be redeemed, newest first; only those
/// of `creator` when given. The creator comes from `users`, not from the
/// members: one who left the server still has a name.
async fn usable_invites(
    db: &PgPool,
    server_id: Uuid,
    creator: Option<Uuid>,
) -> Result<Vec<InviteView>, ApiError> {
    // Same liveness rule as `Invite::is_usable`: a link nobody can redeem
    // any more (expired or used up) is not "active" and must not be copied
    // out of the settings page or offered again.
    let invites = sqlx::query_as::<_, InviteView>(
        "SELECT i.code, i.server_id, i.created_by, i.created_at, i.expires_at, i.max_uses, \
                i.uses, u.name AS creator_name, u.avatar_url AS creator_avatar_url \
         FROM invites i JOIN users u ON u.id = i.created_by \
         WHERE i.server_id = $1 \
           AND ($2::uuid IS NULL OR i.created_by = $2) \
           AND (i.expires_at IS NULL OR i.expires_at > now()) \
           AND (i.max_uses IS NULL OR i.uses < i.max_uses) \
         ORDER BY i.created_at DESC, i.code",
    )
    .bind(server_id)
    .bind(creator)
    .fetch_all(db)
    .await?;
    Ok(invites)
}

async fn create_invite(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<CreateInviteBody>,
) -> Result<Response, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::CreateInvites)?;

    let mut errors = FieldErrors::new();
    let max_uses = validate::max_uses(body.max_uses, &mut errors);
    let expires_in = validate::expires_in_hours(body.expires_in_hours, &mut errors);
    validate::finish(errors)?;
    let max_uses = max_uses.expect("validated");
    let expires_at = expires_in
        .expect("validated")
        .map(|hours| Utc::now() + Duration::hours(hours));

    // A primary-key collision on a 12-char code is astronomically unlikely;
    // retrying a couple of times keeps it from ever being a user-facing error.
    for _ in 0..3 {
        let code = generate_code();
        let mut tx = state.db.begin().await?;
        let inserted = sqlx::query_as::<_, Invite>(
            "INSERT INTO invites (code, server_id, created_by, expires_at, max_uses) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (code) DO NOTHING \
             RETURNING code, server_id, created_by, created_at, expires_at, max_uses, uses",
        )
        .bind(&code)
        .bind(server_id)
        .bind(user.id)
        .bind(expires_at)
        .bind(max_uses)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(invite) = inserted {
            audit::record(
                &mut tx,
                server_id,
                user.id,
                Entry::new(Action::InviteCreate).named(&invite.code),
            )
            .await?;
            tx.commit().await?;
            info!(server_id = %server_id, user_id = %user.id, "invite created");
            let view = InviteView {
                invite,
                creator_name: user.name,
                creator_avatar_url: user.avatar_url,
            };
            return Ok((StatusCode::CREATED, Json(view)).into_response());
        }
    }
    Err(ApiError::Internal(
        "could not allocate a unique invite code".to_owned(),
    ))
}

async fn revoke_invite(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(code): Path<String>,
) -> Result<StatusCode, ApiError> {
    let invite = by_code(&state.db, &code).await?;
    let member = membership::load(&state.db, invite.server_id, user.id).await?;
    if invite.created_by != user.id {
        member.require(Permission::ManageServer)?;
    }

    let mut tx = state.db.begin().await?;
    let deleted = sqlx::query("DELETE FROM invites WHERE code = $1")
        .bind(&invite.code)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    // A revoke that lost the race to another has nothing left to log.
    if deleted > 0 {
        audit::record(
            &mut tx,
            invite.server_id,
            user.id,
            Entry::new(Action::InviteRevoke).named(&invite.code),
        )
        .await?;
    }
    tx.commit().await?;
    info!(server_id = %invite.server_id, "invite revoked");
    Ok(StatusCode::NO_CONTENT)
}

/// What the join page shows before the button is pressed. Unlike every
/// other server read this does *not* require membership — that is the point
/// of a link — but it also exposes nothing beyond name and size. A blocked
/// server's link is dead for everyone, members included.
async fn preview_invite(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(code): Path<String>,
) -> Result<Json<InvitePreview>, ApiError> {
    let invite = by_code(&state.db, &code).await?;
    if is_blocked(&state.db, invite.server_id).await? {
        return Err(ApiError::InviteInvalid);
    }
    moderation::require_not_banned(&state.db, invite.server_id, user.id).await?;
    let member = membership::load(&state.db, invite.server_id, user.id)
        .await
        .map(|_| true)
        .or_else(|err| match err {
            ApiError::NotFound => Ok(false),
            other => Err(other),
        })?;
    // A member may still see their own server through a dead link, or
    // while joins are paused.
    if !member {
        if !invite.is_usable(Utc::now()) {
            return Err(ApiError::InviteInvalid);
        }
        Safety::load(&state.db, invite.server_id)
            .await?
            .allow_join()?;
    }
    let server = server_summary(&state.db, invite.server_id).await?;
    Ok(Json(InvitePreview {
        code: invite.code,
        server,
        expires_at: invite.expires_at,
        member,
    }))
}

/// What an invite shows before anyone signed in (GEL-123).
async fn public_preview(
    State(state): State<AppState>,
    Peer(peer): Peer,
    headers: HeaderMap,
    Path(code): Path<String>,
) -> Result<Json<PublicInvitePreview>, ApiError> {
    limits::address_hit(
        &state,
        "invite_preview",
        INVITE_PREVIEW_PER_MIN,
        &headers,
        peer,
    )?;
    let (invite, server) = open_invite(&state.db, &code).await?;
    Ok(Json(PublicInvitePreview {
        server: PublicInviteServer {
            name: server.name,
            icon_url: server
                .icon_url
                .map(|_| format!("/api/invites/{}/public/picture", invite.code)),
            member_count: server.member_count,
        },
        code: invite.code,
        expires_at: invite.expires_at,
    }))
}

/// The server's picture for [`public_preview`], for as long as the link
/// works; every other way to a server picture needs a session. Not stored
/// by the browser: the address stays while picture and link may go.
async fn public_picture(
    State(state): State<AppState>,
    Peer(peer): Peer,
    headers: HeaderMap,
    Path(code): Path<String>,
) -> Result<Response, ApiError> {
    limits::address_hit(
        &state,
        "invite_picture",
        INVITE_PICTURE_PER_MIN,
        &headers,
        peer,
    )?;
    let (_, server) = open_invite(&state.db, &code).await?;
    let url = server.icon_url.ok_or(ApiError::NotFound)?;
    let mut picture = icon::stored(&state, &url).await?;
    picture
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(picture)
}

/// The invite at `code` and its server while a stranger could join with it:
/// `invite_invalid` for every link that does not work, whatever the reason,
/// and `joins_paused` for one that will again.
async fn open_invite(db: &PgPool, code: &str) -> Result<(Invite, InviteServer), ApiError> {
    let dead = |err| match err {
        ApiError::NotFound => ApiError::InviteInvalid,
        other => other,
    };
    let invite = by_code(db, code).await.map_err(dead)?;
    if !invite.is_usable(Utc::now()) || is_blocked(db, invite.server_id).await? {
        return Err(ApiError::InviteInvalid);
    }
    Safety::load(db, invite.server_id).await?.allow_join()?;
    let server = server_summary(db, invite.server_id).await.map_err(dead)?;
    Ok((invite, server))
}

/// Adds the caller to the server. Idempotent: an existing member gets the
/// server back without consuming a use. Nobody joins a blocked server.
async fn join(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(code): Path<String>,
) -> Result<Json<ServerView>, ApiError> {
    let code = normalise_code(&code).ok_or(ApiError::NotFound)?;

    let server_id = by_code(&state.db, &code).await?.server_id;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    // Lock the row so two concurrent joins cannot both pass a `max_uses`
    // check with one slot left.
    let invite = sqlx::query_as::<_, Invite>("SELECT code, server_id, created_by, created_at, expires_at, max_uses, uses FROM invites WHERE code = $1 FOR UPDATE")
    .bind(&code)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if is_blocked(&mut *tx, invite.server_id).await? {
        return Err(ApiError::InviteInvalid);
    }

    let already: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_members WHERE server_id = $1 AND user_id = $2)",
    )
    .bind(invite.server_id)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;

    moderation::require_not_banned(&mut *tx, invite.server_id, user.id).await?;
    if !already {
        if !invite.is_usable(Utc::now()) {
            return Err(ApiError::InviteInvalid);
        }
        let safety = Safety::load(&mut *tx, invite.server_id).await?;
        safety.allow_join()?;
        safety.allow_name(&user.name)?;
        let via = JoinedVia::Invite {
            code: invite.code.clone(),
            created_by: invite.created_by,
        };
        joins::insert_member(&mut tx, invite.server_id, user.id, &via).await?;
        sqlx::query("UPDATE invites SET uses = uses + 1 WHERE code = $1")
            .bind(&invite.code)
            .execute(&mut *tx)
            .await?;
        // In now, so a request to join through the directory is moot.
        sqlx::query("DELETE FROM server_join_requests WHERE server_id = $1 AND user_id = $2")
            .bind(invite.server_id)
            .bind(user.id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if !already {
        info!(server_id = %invite.server_id, user_id = %user.id, "member joined via invite");
        super::publish_joined(&state, invite.server_id, user.id).await;
    }

    let member: Membership = membership::load(&state.db, invite.server_id, user.id).await?;
    Ok(Json(member.into()))
}

/// Whether an operator blocked the server.
async fn is_blocked<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    server_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND blocked_at IS NOT NULL)",
    )
    .bind(server_id)
    .fetch_one(db)
    .await?)
}

async fn by_code(db: &PgPool, code: &str) -> Result<Invite, ApiError> {
    let code = normalise_code(code).ok_or(ApiError::NotFound)?;
    sqlx::query_as::<_, Invite>("SELECT code, server_id, created_by, created_at, expires_at, max_uses, uses FROM invites WHERE code = $1")
        .bind(code)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)
}

async fn server_summary(db: &PgPool, server_id: Uuid) -> Result<InviteServer, ApiError> {
    sqlx::query_as::<_, InviteServer>(
        "SELECT s.id, s.name, s.icon_url, \
                (SELECT count(*) FROM server_members m WHERE m.server_id = s.id) AS member_count \
         FROM servers s WHERE s.id = $1",
    )
    .bind(server_id)
    .fetch_optional(db)
    .await?
    .ok_or(ApiError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_have_the_expected_shape() {
        let a = generate_code();
        let b = generate_code();
        assert_eq!(a.len(), CODE_LEN);
        assert_eq!(normalise_code(&a).as_deref(), Some(a.as_str()), "{a}");
        assert_ne!(a, b);
        assert_eq!(
            normalise_code(&a.to_ascii_uppercase()).as_deref(),
            Some(a.as_str()),
            "retyped in caps still resolves"
        );
        assert_eq!(normalise_code(""), None);
        assert_eq!(normalise_code("abc"), None);
        assert_eq!(
            normalise_code(&"0".repeat(CODE_LEN)),
            None,
            "0 is not in the alphabet"
        );
        assert_eq!(normalise_code(&"a".repeat(CODE_LEN + 1)), None);
    }

    #[test]
    fn usability_checks_expiry_and_uses() {
        let now = Utc::now();
        let base = Invite {
            code: "x".repeat(CODE_LEN),
            server_id: Uuid::from_u128(1),
            created_by: Uuid::from_u128(2),
            created_at: now,
            expires_at: None,
            max_uses: None,
            uses: 0,
        };
        assert!(base.is_usable(now));
        assert!(
            Invite {
                expires_at: Some(now + Duration::minutes(1)),
                ..base.clone()
            }
            .is_usable(now)
        );
        assert!(
            !Invite {
                expires_at: Some(now - Duration::minutes(1)),
                ..base.clone()
            }
            .is_usable(now)
        );
        assert!(
            Invite {
                max_uses: Some(2),
                uses: 1,
                ..base.clone()
            }
            .is_usable(now)
        );
        assert!(
            !Invite {
                max_uses: Some(2),
                uses: 2,
                ..base
            }
            .is_usable(now)
        );
    }
}
