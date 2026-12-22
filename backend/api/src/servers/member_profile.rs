//! What a member shows in one server in place of their account's values: a
//! nickname (GEL-91), and a picture, a banner, an about text and pronouns
//! (GEL-94). A field that is not set shows the account's. Everything else
//! (status, colours, frame, name style) stays the account's everywhere.
//!
//! Every member sets their own, except during a timeout, under the rules of
//! the account's fields: the texts with `PATCH /api/servers/{id}/members/me`,
//! the pictures with `PUT` and `DELETE` on `…/me/avatar` and `…/me/banner`.
//! A picture is a still upload; there are no links, no animation and no
//! recent ones. A nickname also passes the server's blocked name words
//! (GEL-154), and a moderator clears someone else's under the timeout's rank
//! rules (`DELETE /api/servers/{id}/members/{user_id}/nickname`), which the
//! audit log keeps with the old nickname.
//!
//! All of it is part of the membership row, so it ends with the membership,
//! however that ends. The trigger `server_member_picture_cleanup` (migration
//! 0130) queues the object of every picture that is replaced or goes with
//! its row.
//!
//! Every change reaches the server's members as the member event
//! `{"k": "m", "profile": …, "nickname": …, "server_avatar_url": …}`, the one
//! a profile change sends ([`crate::profile::publish_changed`]). The banner
//! and the texts show only on the profile card, which clients read with
//! `GET /api/users/{id}?server={server}` ([`seen`]).

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{Json, Response};
use axum::routing::{delete, get, patch, put};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::session::{CurrentUser, PassiveUser};
use crate::auth::user::ProfileSummary;
use crate::auth::validate as profile_rules;
use crate::avatars::{self, BANNER_MAX_BYTES, ImageKind, MAX_BYTES};
use crate::error::{ApiError, FieldErrors};
use crate::gateway::{EventKind, publish_server};
use crate::json::Body;
use crate::path::{Id, Ids};
use crate::profile::present;
use crate::servers::audit::{self, Action, Changes, Entry};
use crate::servers::membership;
use crate::servers::moderation::{self, NICKNAME};
use crate::servers::permissions::Permission;
use crate::servers::safety::Safety;
use crate::servers::validate;
use crate::state::AppState;

const URL_ROOT: &str = "/api/";

pub fn router() -> Router<AppState> {
    let avatars = Router::new()
        .route(
            "/api/servers/{id}/members/me/avatar",
            put(upload_avatar).delete(remove_avatar),
        )
        .layer(DefaultBodyLimit::max(MAX_BYTES));
    let banners = Router::new()
        .route(
            "/api/servers/{id}/members/me/banner",
            put(upload_banner).delete(remove_banner),
        )
        .layer(DefaultBodyLimit::max(BANNER_MAX_BYTES));
    Router::new()
        .route("/api/servers/{id}/members/me", patch(set_texts))
        .route(
            "/api/servers/{id}/members/{user_id}/nickname",
            delete(reset_nickname),
        )
        .route(
            "/api/server-avatars/{server}/{user}/{file}",
            get(download_avatar),
        )
        .route(
            "/api/server-banners/{server}/{user}/{file}",
            get(download_banner),
        )
        .merge(avatars)
        .merge(banners)
}

/// A member's own values in one server; `None`: the account's value.
#[derive(Debug, Clone, Default, Serialize, FromRow, PartialEq, Eq)]
pub struct ServerProfile {
    pub nickname: Option<String>,
    /// `/api/server-avatars/{server}/{user}/{file}`.
    pub avatar_url: Option<String>,
    /// `/api/server-banners/{server}/{user}/{file}`.
    pub banner_url: Option<String>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
}

impl ServerProfile {
    /// As someone reads it to whom the card does not show whole: without
    /// what [`ProfileCard::reduced`](crate::auth::user::ProfileCard::reduced)
    /// leaves out. The fields kept are named here, so a new one is hidden
    /// until it is added.
    pub fn reduced(self) -> Self {
        Self {
            nickname: self.nickname,
            avatar_url: self.avatar_url,
            ..Self::default()
        }
    }
}

/// `target`'s values in `server` as `viewer` reads them: reduced unless the
/// card shows `whole`. `None` unless both are members and no operator
/// blocked the server.
pub(crate) async fn seen(
    conn: &mut PgConnection,
    viewer: Uuid,
    target: Uuid,
    server: Uuid,
    whole: bool,
) -> Result<Option<ServerProfile>, ApiError> {
    let profile: Option<ServerProfile> = sqlx::query_as(
        "SELECT m.nickname, m.avatar_url, m.banner_url, m.bio, m.pronouns \
         FROM server_members m \
         JOIN server_members v ON v.server_id = m.server_id AND v.user_id = $1 \
         JOIN servers s ON s.id = m.server_id AND s.blocked_at IS NULL \
         WHERE m.server_id = $3 AND m.user_id = $2",
    )
    .bind(viewer)
    .bind(target)
    .bind(server)
    .fetch_optional(conn)
    .await?;
    Ok(profile.map(|profile| if whole { profile } else { profile.reduced() }))
}

/// A field that is missing stays as it is; `null`, empty or blank clears it.
#[derive(Debug, Default, Deserialize)]
pub struct TextsBody {
    #[serde(default, deserialize_with = "present")]
    pub nickname: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub bio: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    pub pronouns: Option<Option<String>>,
}

/// What a write changes; `None` leaves a field, `Some(None)` clears it.
#[derive(Debug, Default)]
struct Change {
    nickname: Option<Option<String>>,
    avatar_url: Option<Option<String>>,
    banner_url: Option<Option<String>>,
    bio: Option<Option<String>>,
    pronouns: Option<Option<String>>,
}

impl Change {
    fn image(kind: ImageKind, url: Option<String>) -> Self {
        match kind {
            ImageKind::Avatar => Self {
                avatar_url: Some(url),
                ..Self::default()
            },
            ImageKind::Banner => Self {
                banner_url: Some(url),
                ..Self::default()
            },
        }
    }
}

/// Sets or clears the caller's nickname, about text and pronouns.
async fn set_texts(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<TextsBody>,
) -> Result<Json<ServerProfile>, ApiError> {
    let mut errors = FieldErrors::new();
    let change = Change {
        nickname: body
            .nickname
            .and_then(|raw| validate::nickname(raw.as_deref(), &mut errors)),
        bio: body
            .bio
            .and_then(|raw| profile_rules::bio(raw.as_deref().unwrap_or_default(), &mut errors)),
        pronouns: body.pronouns.and_then(|raw| {
            profile_rules::pronouns(raw.as_deref().unwrap_or_default(), &mut errors)
        }),
        ..Change::default()
    };
    validate::finish(errors)?;
    Ok(Json(save(&state, server_id, user.id, change, &[]).await?))
}

async fn upload_avatar(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    body: Bytes,
) -> Result<Json<ServerProfile>, ApiError> {
    upload(&state, ImageKind::Avatar, server_id, user.id, body).await
}

async fn upload_banner(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    body: Bytes,
) -> Result<Json<ServerProfile>, ApiError> {
    upload(&state, ImageKind::Banner, server_id, user.id, body).await
}

async fn remove_avatar(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<ServerProfile>, ApiError> {
    let change = Change::image(ImageKind::Avatar, None);
    Ok(Json(save(&state, server_id, user.id, change, &[]).await?))
}

async fn remove_banner(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<ServerProfile>, ApiError> {
    let change = Change::image(ImageKind::Banner, None);
    Ok(Json(save(&state, server_id, user.id, change, &[]).await?))
}

/// A picture is served at [`URL_ROOT`] and its object's key, which is how
/// the cleanup trigger names the object.
fn object_key(kind: ImageKind, server_id: Uuid, user_id: Uuid, file: Uuid) -> String {
    let folder = match kind {
        ImageKind::Avatar => "server-avatars",
        ImageKind::Banner => "server-banners",
    };
    format!("{folder}/{server_id}/{user_id}/{file}")
}

fn url_of(key: &str) -> String {
    format!("{URL_ROOT}{key}")
}

/// The object behind a picture's stored `url`.
pub(crate) fn stored_at(url: &str) -> &str {
    url.strip_prefix(URL_ROOT).unwrap_or(url)
}

async fn upload(
    state: &AppState,
    kind: ImageKind,
    server_id: Uuid,
    user_id: Uuid,
    body: Bytes,
) -> Result<Json<ServerProfile>, ApiError> {
    // Checked before the quota is charged; checked again under the lock.
    may_change(&mut *state.db.acquire().await?, server_id, user_id).await?;
    if crate::image_size::is_animation(&body) {
        return Err(ApiError::BadRequest(
            "image must be a still PNG, JPEG or WebP".into(),
        ));
    }
    let content_type = kind.checked(&body)?;
    avatars::consume_quota(state, user_id, body.len()).await?;
    let key = object_key(kind, server_id, user_id, Uuid::new_v4());
    let change = Change::image(kind, Some(url_of(&key)));
    let keys = avatars::put_pending(state, vec![(key, content_type, body.to_vec())]).await?;
    Ok(Json(save(state, server_id, user_id, change, &keys).await?))
}

/// The caller is a member of the server, which no operator blocked, and not
/// in a timeout.
async fn may_change(
    conn: &mut PgConnection,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    match membership::load(conn, server_id, user_id)
        .await?
        .timeout_until
    {
        Some(until) => Err(ApiError::TimedOut { until }),
        None => Ok(()),
    }
}

/// Writes `change` and announces it unless it changes nothing. `uploaded`
/// are the objects it shows, stored before with
/// [`put_pending`](avatars::put_pending); refused, they are discarded.
async fn save(
    state: &AppState,
    server_id: Uuid,
    user_id: Uuid,
    change: Change,
    uploaded: &[String],
) -> Result<ServerProfile, ApiError> {
    let (tx, profile) = match stage(state, server_id, user_id, change, uploaded).await {
        Ok(staged) => staged,
        Err(err) => {
            for key in uploaded {
                avatars::discard(state, key).await;
            }
            return Err(err);
        }
    };
    // A commit error is ambiguous: the object stays, and its pending cleanup
    // is still there if the commit did not happen.
    tx.commit().await?;
    Ok(profile)
}

async fn stage<'a>(
    state: &'a AppState,
    server_id: Uuid,
    user_id: Uuid,
    change: Change,
    uploaded: &[String],
) -> Result<(sqlx::Transaction<'a, sqlx::Postgres>, ServerProfile), ApiError> {
    // Shared, so a leave, kick or ban, which hold the row exclusively,
    // either comes first and this is a 404, or waits for the event.
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    may_change(&mut tx, server_id, user_id).await?;
    // The server's blocked name words (GEL-154) hold for the name it
    // shows, as for the account name at the join; clearing is always fine.
    if let Some(Some(nickname)) = &change.nickname {
        Safety::load(&mut *tx, server_id)
            .await?
            .allow_name(nickname)?;
    }
    avatars::withdraw_pending(&mut tx, uploaded).await?;
    #[derive(FromRow)]
    struct Saved {
        #[sqlx(flatten)]
        profile: ServerProfile,
        changed: bool,
    }
    let mut query = sqlx::query_as::<_, Saved>(
        "UPDATE server_members m \
         SET nickname = CASE WHEN $3 THEN $4 ELSE m.nickname END, \
             avatar_url = CASE WHEN $5 THEN $6 ELSE m.avatar_url END, \
             banner_url = CASE WHEN $7 THEN $8 ELSE m.banner_url END, \
             bio = CASE WHEN $9 THEN $10 ELSE m.bio END, \
             pronouns = CASE WHEN $11 THEN $12 ELSE m.pronouns END \
         FROM (SELECT * FROM server_members \
                WHERE server_id = $1 AND user_id = $2 FOR NO KEY UPDATE) old \
         WHERE m.server_id = old.server_id AND m.user_id = old.user_id \
         RETURNING m.nickname, m.avatar_url, m.banner_url, m.bio, m.pronouns, \
             (m.nickname, m.avatar_url, m.banner_url, m.bio, m.pronouns) IS DISTINCT FROM \
             (old.nickname, old.avatar_url, old.banner_url, old.bio, old.pronouns) AS changed",
    )
    .bind(server_id)
    .bind(user_id);
    for field in [
        change.nickname,
        change.avatar_url,
        change.banner_url,
        change.bio,
        change.pronouns,
    ] {
        query = query.bind(field.is_some()).bind(field.flatten());
    }
    let saved = query
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    if saved.changed {
        announce(state, &mut tx, server_id, user_id).await;
    }
    Ok((tx, saved.profile))
}

/// Clears another member's nickname. `204` also when they had none; only a
/// nickname actually cleared is written to the audit log and sent.
async fn reset_nickname(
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

/// What a member's name and picture are in one server, as its member list
/// and the member event carry them.
#[derive(Debug, Clone, Default, Serialize, FromRow, PartialEq, Eq)]
pub struct Shown {
    /// `None`: their account name.
    pub nickname: Option<String>,
    /// `None`: their account's picture. Named apart from the account's
    /// `avatar_url`, which v0.28 clients go on showing.
    pub server_avatar_url: Option<String>,
}

/// The member event about `user_id`, as read in `tx`: their profile and
/// what they show in the server.
#[derive(FromRow)]
struct MemberChange {
    #[sqlx(flatten)]
    profile: ProfileSummary,
    #[sqlx(flatten)]
    shown: Shown,
}

/// Sends the member's profile and what they show in the server, as read in
/// the transaction that changed it, before its commit: two changes of one
/// member are sent in the order of their row locks. Best effort, like the
/// other server events: a client that misses it has the values on its next
/// detail read.
async fn announce(state: &AppState, tx: &mut PgConnection, server_id: Uuid, user_id: Uuid) {
    let row = sqlx::query_as::<_, MemberChange>(concat!(
        "SELECT u.id AS user_id, u.name, u.username, u.avatar_url, ",
        crate::status_columns!(),
        ", u.accent_color, u.avatar_decoration, u.name_font, u.name_color, m.nickname, \
             m.avatar_url AS server_avatar_url, ",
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
        Ok(Some(row)) => publish_member(state, server_id, &row.profile, &row.shown).await,
        Ok(None) => {}
        Err(err) => warn!(error = %err, %server_id, "changed member not loaded for the event"),
    }
}

/// The server event `{"k": "m", "profile": …, "nickname": …,
/// "server_avatar_url": …}` about `profile`'s owner on the server's topic. A
/// v0.28 client reads the profile and ignores the rest.
pub(crate) async fn publish_member(
    state: &AppState,
    server_id: Uuid,
    profile: &ProfileSummary,
    shown: &Shown,
) {
    #[derive(Serialize)]
    struct Event<'a> {
        k: &'static str,
        profile: &'a ProfileSummary,
        #[serde(flatten)]
        shown: &'a Shown,
    }
    let event = Event {
        k: "m",
        profile,
        shown,
    };
    if let Err(err) = publish_server(
        state,
        server_id,
        EventKind::E,
        Some(profile.user_id),
        Some(serde_json::json!(event)),
    )
    .await
    {
        warn!(error = err.code(), %server_id, "member event not published");
    }
}

/// Any signed-in account may load a member's current picture, as the
/// account's: it travels in pushes and reports. Like that one's, no use of
/// the session (GEL-201).
async fn download_avatar(
    State(state): State<AppState>,
    PassiveUser(_): PassiveUser,
    Path(path): Path<(String, String, String)>,
) -> Result<Response, ApiError> {
    let (key, server_id, user_id) = asked(ImageKind::Avatar, &path)?;
    let current: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_members \
                        WHERE server_id = $1 AND user_id = $2 AND avatar_url = $3)",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(url_of(&key))
    .fetch_one(&state.db)
    .await?;
    serve(&state, ImageKind::Avatar, &key, current).await
}

/// A banner shows only on the card in its server: to its members, those who
/// read the card whole.
async fn download_banner(
    State(state): State<AppState>,
    CurrentUser(viewer): CurrentUser,
    Path(path): Path<(String, String, String)>,
) -> Result<Response, ApiError> {
    let (key, server_id, user_id) = asked(ImageKind::Banner, &path)?;
    let visible: bool = sqlx::query_scalar(concat!(
        "SELECT EXISTS (SELECT 1 FROM server_members m \
             JOIN users u ON u.id = m.user_id \
             JOIN server_members v ON v.server_id = m.server_id AND v.user_id = $1 \
             JOIN servers s ON s.id = m.server_id AND s.blocked_at IS NULL \
             WHERE m.server_id = $2 AND m.user_id = $3 AND m.banner_url = $4 AND ",
        crate::card_whole!("$1"),
        ")"
    ))
    .bind(viewer.id)
    .bind(server_id)
    .bind(user_id)
    .bind(url_of(&key))
    .fetch_one(&state.db)
    .await?;
    serve(&state, ImageKind::Banner, &key, visible).await
}

/// The object key, server and member a download path names.
fn asked(
    kind: ImageKind,
    (server, user, file): &(String, String, String),
) -> Result<(String, Uuid, Uuid), ApiError> {
    let id = |raw: &str| Uuid::parse_str(raw).map_err(|_| ApiError::NotFound);
    let (server, user) = (id(server)?, id(user)?);
    Ok((object_key(kind, server, user, id(file)?), server, user))
}

async fn serve(
    state: &AppState,
    kind: ImageKind,
    key: &str,
    visible: bool,
) -> Result<Response, ApiError> {
    if !visible {
        return Err(ApiError::NotFound);
    }
    let (width, height) = kind.max_size();
    avatars::stored_image(state, key, width, height).await
}
