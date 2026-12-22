//! Invite links. The code is the last path segment of the link the web app
//! renders (`/invite/{code}`); joining needs a session, so an anonymous
//! visitor sees the public preview, goes through login/register and lands
//! back here.
//!
//! The public preview and its pictures (GEL-123) are all an invite tells
//! without a session: name, picture, banner, description, member count and
//! when the link ends.
//! Whatever keeps a link from working (unknown, expired, used up, a blocked
//! server) gets the same `invite_invalid`, so trying codes teaches nothing;
//! only a pause of joins says so. All these routes are counted per client address.
//!
//! Any member may create an invite (that is how communities grow); listing
//! and revoking the server's invites needs `manage_server`, except that the
//! creator may always revoke their own. Every member may list their own
//! links that still work, so a dialog can offer one again instead of
//! making another.
//!
//! A link may carry custom roles (GEL-127) that whoever joins through it
//! gets with the membership. Putting one on a link takes what giving it to a
//! member takes ([`roles::require_may_give`]), and never works for a role
//! with `administrator`. Every join asks again what the link's creator may
//! give ([`give_roles`]).
//!
//! While the server asks for approval of new members
//! (`servers.join_approval`, GEL-153), a link makes nobody a member unless
//! its creator may let people in, now and not when they made it: the owner or
//! a member holding `moderate_members` ([`admits`]). Joining through any other
//! answers `join_request_required`, and `POST /api/invites/{code}/request`
//! files a request instead ([`own::file`]). The link counts as used, and gives
//! its roles, when that request is accepted ([`redeem`]).

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use chrono::{DateTime, Duration, Utc};
use gelabber_shared::ticket::ALPHABET;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgPool};
use tracing::info;
use uuid::Uuid;

use crate::auth::oidc::routes::Peer;
use crate::auth::session::CurrentUser;
use crate::directory::own::{self, OwnState, RequestBody};
use crate::directory::{RequestState, requests};
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::limits::{self, INVITE_PICTURE_PER_MIN, INVITE_PREVIEW_PER_MIN};
use crate::path::Id;
use crate::state::AppState;

use super::ServerView;
use super::access;
use super::audit::{self, Action, Changes, Entry};
use super::image::{self, ServerImage};
use super::joins::{self, JoinedVia};
use super::membership::{self, Membership};
use super::moderation;
use super::permissions::Permission;
use super::roles::{self, Role};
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
        .route("/api/invites/{code}/public/banner", get(public_banner))
        .route("/api/invites/{code}/join", post(join))
        .route("/api/invites/{code}/request", post(request))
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

/// An invite as the API answers it: the row, who made it and its roles.
#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct InviteView {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub invite: Invite,
    pub creator_name: String,
    pub creator_avatar_url: Option<String>,
    /// The roles on the link, by position; also one that a join skips now
    /// ([`give_roles`]).
    pub role_ids: Vec<Uuid>,
    /// It makes people members at once although the server asks for approval
    /// ([`admits`]): its creator may let them in now.
    #[sqlx(skip)]
    pub admits_directly: bool,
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
    /// The custom roles the link gives (GEL-127); omit for none.
    pub role_ids: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct OwnInvitesParams {
    /// `true`: the client knows links with roles.
    roles: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct InvitePreview {
    pub code: String,
    pub server: InviteServer,
    pub expires_at: Option<DateTime<Utc>>,
    /// Already a member: the client can skip straight to the server.
    pub member: bool,
    /// The link leads to a request to join instead of a membership
    /// (GEL-153); `None` when joining works, and for a member.
    pub approval: Option<Approval>,
}

/// What a request to join has to say, and the caller's own while it stands
/// in the way of a new one.
#[derive(Debug, Serialize)]
pub struct Approval {
    pub request_prompt: Option<String>,
    pub message_required: bool,
    pub request: Option<RequestState>,
    /// While `request` is `declined`: when the caller may ask again.
    pub retry_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, FromRow)]
pub struct InviteServer {
    pub id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    pub banner_url: Option<String>,
    /// `""` without one.
    pub description: String,
    pub member_count: i64,
}

/// [`InvitePreview`] for someone without a session.
#[derive(Debug, Serialize)]
pub struct PublicInvitePreview {
    pub code: String,
    pub server: PublicInviteServer,
    pub expires_at: Option<DateTime<Utc>>,
    /// The link leads to a request to join (GEL-153). What the server asks
    /// shows only with a session.
    pub needs_approval: bool,
}

/// Without the server's id, which the pictures' URLs of a session's preview
/// hold too: these go by the invite's code.
#[derive(Debug, Serialize)]
pub struct PublicInviteServer {
    pub name: String,
    pub icon_url: Option<String>,
    pub banner_url: Option<String>,
    pub description: String,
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
/// Links with roles come only with `?roles=true`: a v0.29 client would offer
/// one as an ordinary link (remove in v0.31).
async fn list_own_invites(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Query(params): Query<OwnInvitesParams>,
) -> Result<Json<Vec<InviteView>>, ApiError> {
    membership::load(&state.db, server_id, user.id).await?;
    let mut invites = usable_invites(&state.db, server_id, Some(user.id)).await?;
    if params.roles.as_deref() != Some("true") {
        invites.retain(|invite| invite.role_ids.is_empty());
    }
    Ok(Json(invites))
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
    let mut invites = sqlx::query_as::<_, InviteView>(
        "SELECT i.code, i.server_id, i.created_by, i.created_at, i.expires_at, i.max_uses, \
                i.uses, u.name AS creator_name, u.avatar_url AS creator_avatar_url, \
                ARRAY(SELECT ir.role_id FROM invite_roles ir \
                        JOIN server_roles r ON r.id = ir.role_id \
                       WHERE ir.invite_code = i.code \
                       ORDER BY r.position, r.id) AS role_ids \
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
    // The rule of `admits`, for every creator at once.
    let admitting = access::holders(db, server_id, Permission::ModerateMembers).await?;
    for view in &mut invites {
        view.admits_directly = admitting.contains(&view.invite.created_by);
    }
    Ok(invites)
}

async fn create_invite(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<CreateInviteBody>,
) -> Result<Response, ApiError> {
    // Shared: the roles checked here still exist, with these flags, when the
    // link is stored.
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::CreateInvites)?;
    let raw_roles = body.role_ids.unwrap_or_default();
    if !raw_roles.is_empty() {
        member.require(Permission::ManageServer)?;
    }

    let mut errors = FieldErrors::new();
    let max_uses = validate::max_uses(body.max_uses, &mut errors);
    let expires_in = validate::expires_in_hours(body.expires_in_hours, &mut errors);
    let role_ids = validate::role_ids(&raw_roles, "role_ids", &mut errors);
    validate::finish(errors)?;
    let max_uses = max_uses.expect("validated");
    let expires_at = expires_in
        .expect("validated")
        .map(|hours| Utc::now() + Duration::hours(hours));
    let role_ids = role_ids.expect("validated");
    roles::check_roles(&mut tx, server_id, &role_ids, "role_ids").await?;
    let mut given = roles::list(&mut *tx, server_id).await?;
    given.retain(|role| role_ids.contains(&role.id));
    if !given.is_empty() {
        require_may_attach(&member, &given.iter().collect::<Vec<_>>())?;
    }
    let role_ids: Vec<Uuid> = given.iter().map(|role| role.id).collect();

    // A primary-key collision on a 12-char code is astronomically unlikely;
    // retrying a couple of times keeps it from ever being a user-facing error.
    for _ in 0..3 {
        let code = generate_code();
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
        let Some(invite) = inserted else { continue };
        let mut entry = Entry::new(Action::InviteCreate).named(&invite.code);
        if !given.is_empty() {
            sqlx::query(
                "INSERT INTO invite_roles (invite_code, role_id) SELECT $1, unnest($2::uuid[])",
            )
            .bind(&invite.code)
            .bind(&role_ids)
            .execute(&mut *tx)
            .await?;
            let names: Vec<&str> = given.iter().map(|role| role.name.as_str()).collect();
            entry = entry.changes(Changes::default().field("roles", Vec::new(), names));
        }
        audit::record(&mut tx, server_id, user.id, entry).await?;
        tx.commit().await?;
        info!(server_id = %server_id, user_id = %user.id, roles = role_ids.len(), "invite created");
        let view = InviteView {
            invite,
            creator_name: user.name,
            creator_avatar_url: user.avatar_url,
            role_ids,
            admits_directly: member.can(Permission::ModerateMembers),
        };
        return Ok((StatusCode::CREATED, Json(view)).into_response());
    }
    Err(ApiError::Internal(
        "could not allocate a unique invite code".to_owned(),
    ))
}

/// Whether `creator` may put `roles` on a link: `403 forbidden` without
/// `manage_server`, `422 role_ids administrator` for a role with that flag,
/// which not even the owner gives by a link, then
/// [`roles::require_may_give`].
fn require_may_attach(creator: &Membership, roles: &[&Role]) -> Result<(), ApiError> {
    creator.require(Permission::ManageServer)?;
    if roles
        .iter()
        .any(|role| role.permissions.contains(Permission::Administrator))
    {
        return Err(ApiError::Validation(FieldErrors::from([(
            "role_ids",
            "administrator",
        )])));
    }
    roles::require_may_give(creator, roles)
}

/// Gives `user_id`, who just became a member, the roles on `invite`: those
/// its creator may still put on a link now ([`require_may_attach`]). The
/// others are skipped, and all of them once the creator left. Run it on the
/// transaction that inserts the membership, under the exclusive server
/// lock.
async fn give_roles(db: &mut PgConnection, invite: &Invite, user_id: Uuid) -> Result<(), ApiError> {
    let on_link: Vec<Uuid> =
        sqlx::query_scalar("SELECT role_id FROM invite_roles WHERE invite_code = $1")
            .bind(&invite.code)
            .fetch_all(&mut *db)
            .await?;
    if on_link.is_empty() {
        return Ok(());
    }
    let creator = match membership::load(&mut *db, invite.server_id, invite.created_by).await {
        Ok(creator) => creator,
        Err(ApiError::NotFound) => return Ok(()),
        Err(err) => return Err(err),
    };
    let given: Vec<Uuid> = roles::list(&mut *db, invite.server_id)
        .await?
        .iter()
        .filter(|role| on_link.contains(&role.id) && require_may_attach(&creator, &[role]).is_ok())
        .map(|role| role.id)
        .collect();
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) \
         SELECT $1, $2, unnest($3::uuid[])",
    )
    .bind(invite.server_id)
    .bind(user_id)
    .bind(&given)
    .execute(&mut *db)
    .await?;
    Ok(())
}

/// Whether joining through `invite` makes someone a member at once: the
/// server asks for no approval, or the link's creator may let people in now
/// (GEL-153). Not once they left or lost the right.
async fn admits(db: &mut PgConnection, invite: &Invite) -> Result<bool, ApiError> {
    let approval: bool = sqlx::query_scalar("SELECT join_approval FROM servers WHERE id = $1")
        .bind(invite.server_id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ApiError::NotFound)?;
    if !approval {
        return Ok(true);
    }
    match membership::load(&mut *db, invite.server_id, invite.created_by).await {
        Ok(creator) => Ok(creator.can(Permission::ModerateMembers)),
        Err(ApiError::NotFound) => Ok(false),
        Err(err) => Err(err),
    }
}

/// `user_id` just became a member through the link `code`: counts the use
/// and gives the link's roles ([`give_roles`]). Neither for a link that was
/// revoked while their request waited; one that ran out meanwhile still
/// counts. On the transaction that inserts the membership, under the
/// exclusive server lock.
pub(crate) async fn redeem(
    db: &mut PgConnection,
    code: &str,
    user_id: Uuid,
) -> Result<(), ApiError> {
    let invite: Option<Invite> = sqlx::query_as(
        "UPDATE invites SET uses = uses + 1 WHERE code = $1 \
         RETURNING code, server_id, created_by, created_at, expires_at, max_uses, uses",
    )
    .bind(code)
    .fetch_optional(&mut *db)
    .await?;
    match invite {
        Some(invite) => give_roles(db, &invite, user_id).await,
        None => Ok(()),
    }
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
/// of a link — but it also exposes nothing beyond what the server shows of itself and its size. A blocked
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
    let approval = if member {
        None
    } else {
        approval_for(&state.db, &invite, user.id).await?
    };
    let server = server_summary(&state.db, invite.server_id).await?;
    Ok(Json(InvitePreview {
        code: invite.code,
        server,
        expires_at: invite.expires_at,
        member,
        approval,
    }))
}

/// What `user_id`, who is no member, meets at a link that leads to a request;
/// `None` at one that lets them in.
async fn approval_for(
    db: &PgPool,
    invite: &Invite,
    user_id: Uuid,
) -> Result<Option<Approval>, ApiError> {
    let mut conn = db.acquire().await?;
    if admits(&mut conn, invite).await? {
        return Ok(None);
    }
    let (request_prompt, message_required) = sqlx::query_as(
        "SELECT join_request_prompt, join_message_required FROM servers WHERE id = $1",
    )
    .bind(invite.server_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(ApiError::NotFound)?;
    let (request, retry_at) = match own::state_in(&mut conn, invite.server_id, user_id).await? {
        None => (None, None),
        Some(OwnState::Pending) => (Some(RequestState::Pending), None),
        Some(OwnState::Declined { retry_at }) => (Some(RequestState::Declined), Some(retry_at)),
    };
    Ok(Some(Approval {
        request_prompt,
        message_required,
        request,
        retry_at,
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
    let needs_approval = !admits(&mut *state.db.acquire().await?, &invite).await?;
    Ok(Json(PublicInvitePreview {
        server: PublicInviteServer {
            name: server.name,
            icon_url: server
                .icon_url
                .map(|_| format!("/api/invites/{}/public/picture", invite.code)),
            banner_url: server
                .banner_url
                .map(|_| format!("/api/invites/{}/public/banner", invite.code)),
            description: server.description,
            member_count: server.member_count,
        },
        code: invite.code,
        expires_at: invite.expires_at,
        needs_approval,
    }))
}

async fn public_picture(
    State(state): State<AppState>,
    Peer(peer): Peer,
    headers: HeaderMap,
    Path(code): Path<String>,
) -> Result<Response, ApiError> {
    const BUCKET: &str = "invite_picture";
    limits::address_hit(&state, BUCKET, INVITE_PICTURE_PER_MIN, &headers, peer)?;
    let (_, server) = open_invite(&state.db, &code).await?;
    public_image(&state, ServerImage::Icon, server.icon_url).await
}

async fn public_banner(
    State(state): State<AppState>,
    Peer(peer): Peer,
    headers: HeaderMap,
    Path(code): Path<String>,
) -> Result<Response, ApiError> {
    const BUCKET: &str = "invite_banner";
    limits::address_hit(&state, BUCKET, INVITE_PICTURE_PER_MIN, &headers, peer)?;
    let (_, server) = open_invite(&state.db, &code).await?;
    public_image(&state, ServerImage::Banner, server.banner_url).await
}

/// A picture of the server for [`public_preview`], for as long as the link
/// works; every other way to it needs a session. Not stored by the browser:
/// the address stays while picture and link may go.
async fn public_image(
    state: &AppState,
    image: ServerImage,
    url: Option<String>,
) -> Result<Response, ApiError> {
    let url = url.ok_or(ApiError::NotFound)?;
    let mut picture = image::stored(state, image, &url).await?;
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
/// server back without consuming a use. Nobody joins a blocked server, and a
/// link that leads to a request ([`admits`]) answers `409
/// join_request_required`, which a v0.29 client can read.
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
    let mut waited = false;
    if !already {
        if !invite.is_usable(Utc::now()) {
            return Err(ApiError::InviteInvalid);
        }
        let safety = Safety::load(&mut *tx, invite.server_id).await?;
        safety.allow_join()?;
        if !admits(&mut tx, &invite).await? {
            return Err(ApiError::JoinRequestRequired);
        }
        safety.allow_name(&user.name)?;
        let via = JoinedVia::Invite {
            code: invite.code.clone(),
            created_by: Some(invite.created_by),
        };
        joins::insert_member(&mut tx, invite.server_id, user.id, &via).await?;
        redeem(&mut tx, &invite.code, user.id).await?;
        // In now, so a request to join is moot.
        waited = requests::drop_requests(&mut tx, invite.server_id, &[user.id]).await?;
    }
    tx.commit().await?;
    if !already {
        info!(server_id = %invite.server_id, user_id = %user.id, "member joined via invite");
        super::publish_joined(&state, invite.server_id, user.id).await;
    }
    if waited {
        requests::publish_queue(&state, invite.server_id).await;
    }

    let member: Membership = membership::load(&state.db, invite.server_id, user.id).await?;
    Ok(Json(member.into()))
}

/// `POST /api/invites/{code}/request`: asks to join through the link
/// ([`own::file`]), for one that does not let the caller in at once. Refused
/// like a join while the link does not work. One that lets people in by now
/// still takes the request; the next preview offers joining then.
async fn request(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(code): Path<String>,
    Body(body): Body<RequestBody>,
) -> Result<Response, ApiError> {
    let server_id = by_code(&state.db, &code).await?.server_id;
    let mut filing = own::begin(&state, server_id, user, body).await?;
    let invite = by_code(&mut *filing.tx, &code).await?;
    if is_blocked(&mut *filing.tx, server_id).await? {
        return Err(ApiError::InviteInvalid);
    }
    moderation::require_not_banned(&mut *filing.tx, server_id, filing.user.id).await?;
    if !invite.is_usable(Utc::now()) {
        return Err(ApiError::InviteInvalid);
    }
    own::file(&state, filing, Some(&invite)).await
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

async fn by_code<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    code: &str,
) -> Result<Invite, ApiError> {
    let code = normalise_code(code).ok_or(ApiError::NotFound)?;
    sqlx::query_as::<_, Invite>("SELECT code, server_id, created_by, created_at, expires_at, max_uses, uses FROM invites WHERE code = $1")
        .bind(code)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)
}

async fn server_summary(db: &PgPool, server_id: Uuid) -> Result<InviteServer, ApiError> {
    sqlx::query_as::<_, InviteServer>(
        "SELECT s.id, s.name, s.icon_url, s.banner_url, s.description, \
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
