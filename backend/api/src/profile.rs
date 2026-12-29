//! `/api/me`: read and edit the signed-in user's own profile (names,
//! avatar, profile card). `/api/users/{id}`: someone else's profile card,
//! with whether the viewer may write them or ask them to be friends
//! (GEL-320), what the two share (GEL-102, `crate::mutual`), the operator
//! badge (GEL-106) and what the person shows in one server (GEL-94,
//! `crate::servers::member_profile`).

use axum::Router;
use axum::extract::{Query, State};
use axum::response::Json;
use axum::routing::{get, put};
use chrono::Utc;
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::auth::user::{self, ProfilePatch, ProfileSummary, PublicProfile, Reading, User};
use crate::auth::validate;
use crate::avatars::NewImage;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::UserFrame;
use crate::i18n::{Locale, TimeFormat};
use crate::json::Body;
use crate::mutual::{self, Mutual};
use crate::operator;
use crate::path::Id;
use crate::servers::member_profile::{self, ServerProfile, Shown};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me", get(me).patch(update_me))
        .route("/api/users/{id}", get(profile_of))
        .route("/api/me/locale", put(put_locale))
}

/// Fields are optional; a missing field is left untouched. An empty string
/// clears an optional field (`avatar_url: ""` clears the avatar). The
/// status is one unit (GEL-111): a body with any of `status_text`,
/// `status_emoji` and `status_until` replaces all three
/// ([`validate::status`]).
#[derive(Debug, Default, Deserialize)]
pub struct UpdateMeBody {
    pub name: Option<String>,
    pub username: Option<String>,
    /// `true` keeps a generated username, whichever the account has by now.
    pub username_chosen: Option<bool>,
    pub avatar_url: Option<String>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub status_text: Option<String>,
    /// One standard Unicode emoji; `""` clears it.
    pub status_emoji: Option<String>,
    /// RFC 3339; `null` is "never". `Some(None)` is a `null` sent.
    #[serde(default, deserialize_with = "present")]
    pub status_until: Option<Option<String>>,
    pub accent_color: Option<String>,
    pub banner_color: Option<String>,
    /// Only `""` (remove) or the current value: banners are set by
    /// `PUT /api/me/banner`.
    pub banner_url: Option<String>,
    pub avatar_decoration: Option<String>,
    pub profile_effect: Option<String>,
    pub card_frame: Option<String>,
    pub card_tinted: Option<bool>,
    pub name_font: Option<String>,
    pub name_color: Option<String>,
}

/// A field sent, `null` included: `Some(None)` for `null`.
pub(crate) fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

async fn me(CurrentUser(user): CurrentUser) -> Json<User> {
    Json(user)
}

async fn update_me(
    State(state): State<AppState>,
    CurrentUser(current): CurrentUser,
    Body(body): Body<UpdateMeBody>,
) -> Result<Json<User>, ApiError> {
    let mut errors = FieldErrors::new();
    let status_sent =
        body.status_text.is_some() || body.status_emoji.is_some() || body.status_until.is_some();
    let status = status_sent
        .then(|| {
            validate::status(
                body.status_text.as_deref(),
                body.status_emoji.as_deref(),
                body.status_until.flatten().as_deref(),
                Utc::now(),
                &mut errors,
            )
        })
        .flatten();
    let mut patch = ProfilePatch {
        name: body
            .name
            .and_then(|raw| validate::display_name(&raw, Some(&current.name), &mut errors)),
        username: body
            .username
            .and_then(|raw| validate::username(&raw, &mut errors)),
        keep_username: body.username_chosen == Some(true),
        avatar_url: body
            .avatar_url
            .and_then(|raw| validate::avatar_url(&raw, &mut errors)),
        bio: body.bio.and_then(|raw| validate::bio(&raw, &mut errors)),
        pronouns: body
            .pronouns
            .and_then(|raw| validate::pronouns(&raw, &mut errors)),
        status,
        accent_color: body
            .accent_color
            .and_then(|raw| validate::color("accent_color", &raw, &mut errors)),
        banner_color: body
            .banner_color
            .and_then(|raw| validate::color("banner_color", &raw, &mut errors)),
        banner_url: None,
        avatar_decoration: body
            .avatar_decoration
            .and_then(|raw| validate::avatar_decoration(&raw, &mut errors)),
        profile_effect: body
            .profile_effect
            .and_then(|raw| validate::profile_effect(&raw, &mut errors)),
        card_frame: body
            .card_frame
            .and_then(|raw| validate::card_frame(&raw, &mut errors)),
        card_tinted: body.card_tinted,
        name_font: body
            .name_font
            .and_then(|raw| validate::name_font(&raw, &mut errors)),
        name_color: body
            .name_color
            .and_then(|raw| validate::name_color(&raw, &mut errors)),
    };
    // Uploads are set by `PUT /api/me/avatar` and `PUT /api/me/avatar/{file}`
    // only. A form may echo the current one back, which changes nothing; any
    // other upload path (a stale tab's earlier one, recent or already
    // deleted, or someone else's) would bypass the recent list or point the
    // profile at a missing object.
    if let Some(Some(url)) = &patch.avatar_url
        && crate::avatars::UploadedAvatar::parse(url).is_some()
    {
        if current.avatar_url.as_deref() == Some(url.as_str()) {
            patch.avatar_url = None;
        } else {
            errors.insert("avatar_url", "stale");
        }
    }
    // Same rule for banners, which have no link form at all.
    if let Some(raw) = body.banner_url {
        let value = raw.trim();
        if value.is_empty() {
            patch.banner_url = Some(None);
        } else if current.card.banner_url.as_deref() != Some(value) {
            let code = if crate::avatars::parse_banner_url(value).is_some() {
                "stale"
            } else {
                "invalid"
            };
            errors.insert("banner_url", code);
        }
    }
    validate::finish(errors)?;

    if patch == ProfilePatch::default() {
        return Ok(Json(current));
    }

    match crate::avatars::save_profile(&state, current.id, &patch, NewImage::Form).await? {
        Some(updated) => Ok(Json(updated)),
        // The row disappeared between the extractor and the update (account
        // deleted in another tab); report it as a plain re-login.
        None => Err(ApiError::Unauthenticated),
    }
}

/// `GET /api/users/{id}`: the card and what the viewer may start with
/// the person (GEL-320).
#[derive(Debug, Serialize)]
pub struct ProfileView {
    #[serde(flatten)]
    pub profile: PublicProfile,
    /// `POST /api/dms` would not refuse the viewer (`dms::can_message`).
    pub can_message: bool,
    /// A friend request by profile would not be refused
    /// (`friends::can_friend`).
    pub can_friend: bool,
    #[serde(flatten)]
    pub mutual: Mutual,
    /// The operator badge (GEL-106, `operator::preferences::shows_badge`);
    /// `false` where the viewer reads the card reduced.
    pub operator: bool,
    /// What the person shows in the server asked about, in place of the
    /// values above; `null` without one, or when either is no member of it.
    pub server_profile: Option<ServerProfile>,
}

#[derive(Debug, Deserialize)]
struct ProfileParams {
    /// The server the card opens in.
    server: Option<String>,
}

/// Visible to the person themselves, members of a shared server, DM peers,
/// friends and whoever answers their request to join a server (GEL-146);
/// anyone else gets the same `404` as for an unknown id.
async fn profile_of(
    State(state): State<AppState>,
    CurrentUser(viewer): CurrentUser,
    Id(target): Id,
    Query(params): Query<ProfileParams>,
) -> Result<Json<ProfileView>, ApiError> {
    let server: Option<Uuid> = params
        .server
        .map(|raw| raw.parse())
        .transpose()
        .map_err(|_| ApiError::BadRequest("server must be a server's id".into()))?;
    let seen = user::public_profile(&state, viewer.id, target)
        .await?
        .ok_or(ApiError::NotFound)?;
    let operator = seen.whole && operator::preferences::shows_badge(&state, target).await?;
    let mut conn = state.db.acquire().await?;
    let mutual = if seen.whole && viewer.id != target {
        mutual::between(&mut conn, viewer.id, target).await?
    } else {
        Mutual::default()
    };
    let server_profile = match server {
        Some(server) => {
            member_profile::seen(&mut conn, viewer.id, target, server, seen.whole).await?
        }
        None => None,
    };
    Ok(Json(ProfileView {
        profile: seen.profile,
        mutual,
        operator,
        server_profile,
        can_message: crate::dms::can_message(&mut conn, viewer.id, target).await?,
        can_friend: crate::friends::can_friend(&mut conn, viewer.id, target).await?,
    }))
}

/// `PUT /api/me/locale` with `{"locale":"en"}` (issue #515), the account's
/// language, for both clients, push and mail; with `{"time_format":"h12"}`
/// (GEL-260), its clock; or with both. One left out stays as it is.
#[derive(Debug, Default, Deserialize)]
pub struct LocaleBody {
    #[serde(default)]
    pub locale: Option<String>,
    #[serde(default)]
    pub time_format: Option<String>,
}

/// Saves what `body` holds and tells the account's sockets (`lc`, `tf`).
async fn put_locale(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<LocaleBody>,
) -> Result<Json<Reading>, ApiError> {
    let mut errors = FieldErrors::new();
    let locale = body.locale.as_deref().and_then(|raw| {
        Locale::parse(raw).or_else(|| {
            errors.insert("locale", "invalid");
            None
        })
    });
    let time_format = body.time_format.as_deref().and_then(|raw| {
        TimeFormat::parse(raw).or_else(|| {
            errors.insert("time_format", "invalid");
            None
        })
    });
    if body.locale.is_none() && body.time_format.is_none() {
        errors.insert("locale", "required");
    }
    validate::finish(errors)?;
    let saved = user::set_reading(&state.db, user.id, locale, time_format)
        .await?
        // The account went between the extractor and the update.
        .ok_or(ApiError::Unauthenticated)?;
    let frames = [
        locale.map(|l| UserFrame::Locale { l }),
        time_format.map(|f| UserFrame::TimeFormat { f }),
    ];
    for frame in frames.into_iter().flatten() {
        if let Err(error) = state.gateway.publish_user(user.id, &frame).await {
            tracing::debug!(error = error.code(), "locale not announced");
        }
    }
    Ok(Json(saved))
}

/// What of `user` goes out live, with the server tag they wear now. A tag
/// that cannot be read is left out until the next read or change.
pub(crate) async fn summary(state: &AppState, user: &User) -> ProfileSummary {
    let tag = crate::directory::tags::worn(state, user.id)
        .await
        .unwrap_or_else(|err| {
            tracing::warn!(
                error = err.code(),
                "server tag not read for a profile event"
            );
            None
        });
    ProfileSummary::new(user, tag)
}

/// After a committed profile change (GEL-278): the server event
/// `{"k": "m", "profile": …, "nickname": …, "server_avatar_url": …}` once in
/// every server the person is a member of, with what they show there
/// ([`Shown`]), and the user frame `pf` to everyone who shares a DM with them and, with the status's
/// end, to the person's own sockets (GEL-111). Best effort: a client that
/// misses it catches up with its next refetch.
pub(crate) async fn publish_changed(state: &AppState, user: &User) {
    let profile = summary(state, user).await;
    #[derive(sqlx::FromRow)]
    struct ShownIn {
        server_id: Uuid,
        #[sqlx(flatten)]
        shown: Shown,
    }
    let servers: Vec<ShownIn> = match sqlx::query_as(
        "SELECT server_id, nickname, avatar_url AS server_avatar_url \
         FROM server_members WHERE user_id = $1",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await
    {
        Ok(servers) => servers,
        Err(err) => {
            tracing::warn!(error = %err, "profile change: servers not read");
            Vec::new()
        }
    };
    let events = servers
        .iter()
        .map(|to| member_profile::member_event(to.server_id, &profile, &to.shown))
        .collect();
    for (server_id, err) in state.gateway.publish_all(events).await {
        tracing::warn!(error = err.code(), %server_id, "member event not published");
    }
    let peers: Vec<Uuid> = match sqlx::query_scalar(
        "SELECT DISTINCT peer.user_id FROM channel_members me \
         JOIN channels c ON c.id = me.channel_id AND c.kind IN ('dm', 'group') \
         JOIN channel_members peer ON peer.channel_id = me.channel_id AND peer.user_id <> me.user_id \
         WHERE me.user_id = $1",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await
    {
        Ok(peers) => peers,
        Err(err) => {
            tracing::warn!(error = %err, "profile change: DM peers not read");
            Vec::new()
        }
    };
    let own = UserFrame::Profile {
        p: profile.clone(),
        u: Some(user.status_until),
    };
    let frame = UserFrame::Profile {
        p: profile,
        u: None,
    };
    let frames = std::iter::once((user.id, &own)).chain(peers.iter().map(|peer| (*peer, &frame)));
    for (to, err) in state.gateway.publish_users(frames).await {
        tracing::warn!(
            error = err.code(),
            to_owner = to == user.id,
            "profile change frame not published"
        );
    }
}

/// After `a` and `b` became or stopped being friends: whoever of them shows
/// their card only to friends (GEL-102) goes to the other's sockets as `pf`,
/// which read it whole or reduced from now on. Best effort, like
/// [`publish_changed`].
pub(crate) async fn publish_friendship(state: &AppState, a: Uuid, b: Uuid) {
    let limited: Vec<User> = match sqlx::query_as(concat!(
        "SELECT ",
        crate::user_columns!(),
        " FROM users u WHERE u.id IN ($1, $2) AND u.card_friends_only AND u.deleted_at IS NULL"
    ))
    .bind(a)
    .bind(b)
    .fetch_all(&state.db)
    .await
    {
        Ok(limited) => limited,
        Err(err) => {
            tracing::warn!(error = %err, "friendship change: cards not read");
            return;
        }
    };
    for user in &limited {
        let frame = UserFrame::Profile {
            p: summary(state, user).await,
            u: None,
        };
        crate::dms::publish(state, if user.id == a { b } else { a }, frame).await;
    }
}

/// Clears statuses whose end passed (GEL-111), a batch at a time, and
/// announces each like an edit ([`publish_changed`]). They read as unset
/// since their end already; this
/// tells the open clients. A row locked by a change is skipped, and the end
/// is checked again as the row is written, so a status set again at that
/// moment stays. The rows stay locked until announced, so a change right
/// after is announced after this. With several API processes each is
/// cleared, and announced, once.
pub async fn sweep_statuses(state: &AppState) -> Result<usize, ApiError> {
    let mut tx = state.db.begin().await?;
    let ended: Vec<User> = sqlx::query_as(concat!(
        "WITH due AS ( \
             SELECT id FROM users WHERE status_until <= now() \
             ORDER BY status_until LIMIT $1 FOR NO KEY UPDATE SKIP LOCKED) \
         UPDATE users u SET status_text = NULL, status_emoji = NULL, status_until = NULL \
         FROM due WHERE u.id = due.id AND u.status_until <= now() \
         RETURNING ",
        crate::user_columns!()
    ))
    .bind(crate::presence::SWEEP_BATCH)
    .fetch_all(&mut *tx)
    .await?;
    for user in &ended {
        publish_changed(state, user).await;
    }
    tx.commit().await?;
    Ok(ended.len())
}
