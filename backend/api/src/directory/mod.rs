//! The server directory "Entdecken" (v0.10, #520). Off unless the operator
//! sets `API_DIRECTORY`; while it is off, `GET /api/directory` says
//! `enabled: false` and the listing routes answer `404`. Signed-in only: there is no
//! anonymous route.
//!
//! An owner lists a server ([`settings`]). A listing is visible to a caller
//! while it is `listed`, the operator neither delisted
//! (`servers.delisted_at`) nor blocked (`servers.blocked_at`) the server, and
//! the caller is not banned from it (`visible_listing_where!`).
//!
//! Signed-in people search the visible listings, join an open server at
//! once, or ask to join one in request mode. A request stays `pending`
//! until the queue answers it or the caller withdraws it; a declined one
//! blocks a new request for [`DECLINE_COOLDOWN_DAYS`]. The owner and the
//! members holding `moderate_members` answer requests ([`requests`]); the
//! requester looks theirs up and withdraws them ([`own`]). The server may ask
//! them a question and require a message (`servers.join_request_prompt`,
//! `servers.join_message_required`, GEL-150).
//!
//! A listed server may have a tag its members wear ([`tags`]).
//!
//! Its members see that strangers find it: the server detail carries
//! [`shown_join_mode`] (GEL-168).

pub mod languages;
pub mod own;
pub mod requests;
pub mod settings;
pub mod tags;
pub mod topics;
pub mod validate;

use std::collections::HashMap;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing::info;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::auth::validate::finish;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::limits::{DIRECTORY_JOIN_PER_HOUR, DIRECTORY_SEARCH_PER_MIN, HOUR, MINUTE};
use crate::path::Id;
use crate::servers::ServerView;
use crate::servers::joins::{self, JoinedVia};
use crate::servers::safety::Safety;
use crate::servers::{self, membership};
use crate::state::AppState;

use self::languages::LANGUAGES;
use self::topics::TOPICS;
use self::validate::{JoinMode, OFFSET_MAX, PAGE};

/// Days a declined person waits before asking the same server again.
pub const DECLINE_COOLDOWN_DAYS: i32 = 7;
/// Most pending requests to join one person has across all servers.
pub const PENDING_PER_USER: i64 = 10;
/// Most pending requests to join one server has.
pub const PENDING_PER_SERVER: i64 = 100;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/directory", get(status))
        .merge(settings::router())
        .merge(tags::router())
        .route("/api/directory/listings", get(list_listings))
        .route("/api/directory/listings/{id}", get(listing))
        .route("/api/directory/listings/{id}/join", post(join))
        .route(
            "/api/directory/listings/{id}/request",
            post(request).delete(withdraw),
        )
        .merge(own::router())
        .merge(requests::router())
}

/// SQL: the listing `l` of server `s` is in the directory: its owner lists
/// it, and the operator neither delisted nor blocked the server.
#[macro_export]
macro_rules! listing_shown {
    () => {
        "l.listed AND s.delisted_at IS NULL AND s.blocked_at IS NULL"
    };
}

/// The visibility rule over `server_listings l` joined with `servers s`,
/// for the caller `$1`; a macro so the queries stay `&'static str`.
macro_rules! visible_listing_where {
    () => {
        concat!(
            $crate::listing_shown!(),
            " AND NOT EXISTS (SELECT 1 FROM server_bans b \
                               WHERE b.server_id = s.id AND b.user_id = $1)"
        )
    };
}

/// A server's place in the directory as the operator console shows it
/// (`ServerAdmin.directory`, a report's server): `delisted` while an
/// operator took it out, `listed` while the owner has it listed, otherwise
/// `off`. A blocked server keeps its state; the console shows the block on
/// its own.
pub fn state_of(delisted: bool, listed: bool) -> &'static str {
    if delisted {
        "delisted"
    } else if listed {
        "listed"
    } else {
        "off"
    }
}

/// `404` while the directory is off.
pub(crate) fn require_enabled(state: &AppState) -> Result<(), ApiError> {
    if state.directory {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}

#[derive(Debug, Serialize)]
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
    /// Listings of this language the caller can see.
    pub listings: i64,
}

#[derive(Debug, Serialize)]
pub struct Topic {
    pub key: &'static str,
    /// Listings on this topic the caller can see.
    pub listings: i64,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub enabled: bool,
    /// Every language a listing can declare; empty while off.
    pub languages: Vec<Language>,
    /// Every topic a listing can have (GEL-168); empty while off.
    pub topics: Vec<Topic>,
}

/// `GET /api/directory`: whether the directory is on, and the languages and
/// topics with the number of listings the caller can see in each.
async fn status(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Status>, ApiError> {
    if !state.directory {
        return Ok(Json(Status {
            enabled: false,
            languages: Vec::new(),
            topics: Vec::new(),
        }));
    }
    let counts: Vec<(String, String, i64)> = sqlx::query_as(concat!(
        "SELECT l.language, l.topic, COUNT(*) FROM server_listings l \
         JOIN servers s ON s.id = l.server_id WHERE ",
        visible_listing_where!(),
        " GROUP BY l.language, l.topic"
    ))
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    let mut by_language: HashMap<&str, i64> = HashMap::new();
    let mut by_topic: HashMap<&str, i64> = HashMap::new();
    for (language, topic, listings) in &counts {
        *by_language.entry(language).or_default() += listings;
        *by_topic.entry(topic).or_default() += listings;
    }
    let languages = LANGUAGES
        .iter()
        .map(|(code, name)| Language {
            code,
            name,
            listings: by_language.get(code).copied().unwrap_or(0),
        })
        .collect();
    let topics = TOPICS
        .iter()
        .map(|key| Topic {
            key,
            listings: by_topic.get(key).copied().unwrap_or(0),
        })
        .collect();
    Ok(Json(Status {
        enabled: true,
        languages,
        topics,
    }))
}

/// The caller's request to join a listed server, as the directory shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RequestState {
    Pending,
    /// Only while the cooldown lasts.
    Declined,
}

/// One listing of the search. Exactly what a non-member may learn about a
/// listed server, plus the caller's own state.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Listing {
    pub server_id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    pub description: String,
    pub language: String,
    /// One of [`TOPICS`].
    pub topic: String,
    pub member_count: i64,
    pub join_mode: String,
    /// What the server asks who wants to join, above the message.
    pub request_prompt: Option<String>,
    /// A request needs a message.
    pub message_required: bool,
    /// The caller is a member already.
    pub member: bool,
    /// The caller's request: `pending`, `declined` while its cooldown
    /// lasts, or `null`.
    pub request: Option<String>,
    /// While `request` is `declined`: when the caller may ask again.
    pub retry_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct ListingPage {
    pub listings: Vec<Listing>,
    /// `null` on the last page.
    pub next_offset: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct ListParams {
    // Strings, so that a bad value is a field error, not axum's plain 400.
    q: Option<String>,
    language: Option<String>,
    topic: Option<String>,
    offset: Option<String>,
}

/// SQL: the [`Listing`]s the caller `$1` can see, with
/// [`DECLINE_COOLDOWN_DAYS`] as `$2`. Ends in its `WHERE`, for an `AND`.
macro_rules! visible_listings {
    () => {
        concat!(
            "SELECT s.id AS server_id, s.name, s.icon_url, s.description, l.language, l.topic, \
                (SELECT count(*) FROM server_members m WHERE m.server_id = s.id) AS member_count, \
                l.join_mode, s.join_request_prompt AS request_prompt, \
                s.join_message_required AS message_required, \
                EXISTS (SELECT 1 FROM server_members m \
                         WHERE m.server_id = s.id AND m.user_id = $1) AS member, \
                (SELECT r.status FROM server_join_requests r \
                  WHERE r.server_id = s.id AND r.user_id = $1 \
                    AND (r.status = 'pending' \
                         OR r.decided_at > now() - make_interval(days => $2))) AS request, \
                (SELECT r.decided_at + make_interval(days => $2) FROM server_join_requests r \
                  WHERE r.server_id = s.id AND r.user_id = $1 AND r.status = 'declined' \
                    AND r.decided_at > now() - make_interval(days => $2)) AS retry_at \
             FROM server_listings l JOIN servers s ON s.id = l.server_id \
             WHERE ",
            visible_listing_where!()
        )
    };
}

/// The `dir_search` bucket. A read of the directory counts the members of
/// each listing it answers, and the gate skips GETs.
fn hit_search_limit(state: &AppState, user_id: Uuid) -> Result<(), ApiError> {
    const BUCKET: &str = "dir_search";
    state
        .limiter
        .hit(
            BUCKET,
            &user_id.to_string(),
            DIRECTORY_SEARCH_PER_MIN,
            MINUTE,
        )
        .map_err(|retry_after| {
            state.metrics.rate_limited(BUCKET);
            ApiError::RateLimited { retry_after }
        })
}

/// `GET /api/directory/listings/{id}`: one server's listing, for the card a
/// server tag opens (GEL-98). `404` when the caller cannot see it, whatever
/// the reason.
async fn listing(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Listing>, ApiError> {
    require_enabled(&state)?;
    hit_search_limit(&state, user.id)?;
    let listing = sqlx::query_as(concat!(visible_listings!(), " AND s.id = $3"))
        .bind(user.id)
        .bind(DECLINE_COOLDOWN_DAYS)
        .bind(server_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(Json(listing))
}

/// `GET /api/directory/listings?q=&language=&topic=&offset=`: the listings the
/// caller can see, biggest first, [`PAGE`] at a time. `q` matches the name
/// or the description, case-insensitively and with `%` and `_` literal.
async fn list_listings(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Query(params): Query<ListParams>,
) -> Result<Json<ListingPage>, ApiError> {
    require_enabled(&state)?;
    let mut errors = FieldErrors::new();
    let query = validate::query(params.q.as_deref(), &mut errors);
    let language = validate::language_filter(params.language.as_deref(), &mut errors);
    let topic = validate::topic_filter(params.topic.as_deref(), &mut errors);
    let offset = validate::offset(params.offset.as_deref(), &mut errors);
    finish(errors)?;
    hit_search_limit(&state, user.id)?;
    let pattern = query.map(|q| format!("%{}%", validate::like_pattern(&q)));

    // One row past the page tells whether another page follows.
    let mut listings: Vec<Listing> = sqlx::query_as(concat!(
        visible_listings!(),
        " AND ($3::text IS NULL \
               OR s.name ILIKE $3 ESCAPE '\\' OR s.description ILIKE $3 ESCAPE '\\') \
          AND ($4::text IS NULL OR l.language = $4) \
          AND ($5::text IS NULL OR l.topic = $5) \
         ORDER BY member_count DESC, l.listed_at ASC, s.id \
         LIMIT $6 OFFSET $7"
    ))
    .bind(user.id)
    .bind(DECLINE_COOLDOWN_DAYS)
    .bind(pattern)
    .bind(language)
    .bind(topic)
    .bind(PAGE + 1)
    .bind(offset)
    .fetch_all(&state.db)
    .await?;
    let more = listings.len() as i64 > PAGE;
    listings.truncate(PAGE as usize);
    let next_offset = (more && offset + PAGE <= OFFSET_MAX).then_some(offset + PAGE);
    Ok(Json(ListingPage {
        listings,
        next_offset,
    }))
}

/// A listing the caller can see, as [`visible_listing`] loads it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct VisibleListing {
    pub name: String,
    pub icon_url: Option<String>,
    pub banner_url: Option<String>,
    pub description: String,
    pub language: String,
    pub topic: String,
    pub join_mode: String,
    pub tag: Option<String>,
    pub tag_emoji: Option<String>,
    pub request_prompt: Option<String>,
    pub message_required: bool,
}

impl VisibleListing {
    pub fn join_mode(&self) -> JoinMode {
        // The column's check allows only these two.
        JoinMode::parse(&self.join_mode).unwrap_or(JoinMode::Request)
    }
}

/// Whether the owner has the server listed, also while an operator hides it.
pub(crate) async fn is_listed(
    conn: &mut sqlx::PgConnection,
    server_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_listings WHERE server_id = $1 AND listed)",
    )
    .bind(server_id)
    .fetch_one(conn)
    .await?)
}

/// How strangers get into server `server_id` through the directory, or `None`
/// while they do not find it there: the directory is off, or the listing is
/// not shown ([`listing_shown!`](crate::listing_shown)).
pub(crate) async fn shown_join_mode(
    state: &AppState,
    server_id: Uuid,
) -> Result<Option<JoinMode>, ApiError> {
    if !state.directory {
        return Ok(None);
    }
    let mode: Option<String> = sqlx::query_scalar(concat!(
        "SELECT l.join_mode FROM server_listings l JOIN servers s ON s.id = l.server_id \
         WHERE l.server_id = $1 AND ",
        crate::listing_shown!()
    ))
    .bind(server_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(mode.as_deref().and_then(JoinMode::parse))
}

/// Server `server_id`'s listing if `user_id` can see it: listed, neither
/// delisted nor blocked, and the caller not banned.
pub async fn visible_listing<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<Option<VisibleListing>, ApiError> {
    Ok(sqlx::query_as(concat!(
        "SELECT s.name, s.icon_url, s.banner_url, s.description, l.language, l.topic, \
                l.join_mode, l.tag, l.tag_emoji, s.join_request_prompt AS request_prompt, \
                s.join_message_required AS message_required \
         FROM server_listings l JOIN servers s ON s.id = l.server_id \
         WHERE l.server_id = $2 AND ",
        visible_listing_where!()
    ))
    .bind(user_id)
    .bind(server_id)
    .fetch_optional(db)
    .await?)
}

/// What a report of server `server_id` keeps of its listing, when
/// `user_id` can see one: name, icon, banner, description, language, topic,
/// join mode, tag and question as they are now, so later edits cannot hide what
/// was reported. `None` while the directory is off or the listing is not
/// visible to the caller.
pub async fn report_snapshot(
    state: &AppState,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<Option<serde_json::Value>, ApiError> {
    if !state.directory {
        return Ok(None);
    }
    let listing = visible_listing(&state.db, server_id, user_id).await?;
    Ok(listing.map(|listing| {
        serde_json::json!({
            "name": listing.name,
            "icon_url": listing.icon_url,
            "banner_url": listing.banner_url,
            "description": listing.description,
            "language": listing.language,
            "topic": listing.topic,
            "join_mode": listing.join_mode,
            "tag": listing.tag,
            "tag_emoji": listing.tag_emoji,
            "request_prompt": listing.request_prompt,
        })
    }))
}

/// The `dir_join` bucket: joins and requests to join per account and hour.
fn hit_join_limit(state: &AppState, user_id: Uuid) -> Result<(), ApiError> {
    const BUCKET: &str = "dir_join";
    state
        .limiter
        .hit(BUCKET, &user_id.to_string(), DIRECTORY_JOIN_PER_HOUR, HOUR)
        .map_err(|retry_after| {
            state.metrics.rate_limited(BUCKET);
            ApiError::RateLimited { retry_after }
        })
}

async fn is_member(
    conn: &mut sqlx::PgConnection,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_members WHERE server_id = $1 AND user_id = $2)",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?)
}

/// `POST /api/directory/listings/{id}/join`: joins an open listed server.
/// Idempotent for a member, whose repeat neither counts against nor is
/// refused by the `dir_join` limit; a server in request mode answers
/// `409 join_request_required`.
async fn join(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<ServerView>, ApiError> {
    require_enabled(&state)?;
    // A member's repeat is idempotent and spends nothing of the limit.
    let mut conn = state.db.acquire().await?;
    if !is_member(&mut conn, server_id, user.id).await? {
        hit_join_limit(&state, user.id)?;
    }
    drop(conn);
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let listing = visible_listing(&mut *tx, server_id, user.id)
        .await?
        .ok_or(ApiError::NotFound)?;
    // Waits for a deletion of the account in progress, then refuses.
    if !servers::account_alive(&mut tx, user.id).await? {
        return Err(ApiError::NotFound);
    }
    let already = is_member(&mut tx, server_id, user.id).await?;
    let mut waited = false;
    if !already {
        let safety = Safety::load(&mut *tx, server_id).await?;
        safety.allow_join()?;
        if listing.join_mode() != JoinMode::Open {
            return Err(ApiError::JoinRequestRequired);
        }
        safety.allow_name(&user.name)?;
        joins::insert_member(&mut tx, server_id, user.id, &JoinedVia::Directory).await?;
        waited = requests::drop_requests(&mut tx, server_id, &[user.id]).await?;
    }
    tx.commit().await?;
    if !already {
        info!(server_id = %server_id, user_id = %user.id, "member joined via directory");
        servers::publish_joined(&state, server_id, user.id).await;
    }
    if waited {
        requests::publish_queue(&state, server_id).await;
    }
    let member = membership::load(&state.db, server_id, user.id).await?;
    Ok(Json(member.into()))
}

#[derive(Debug, Default, Deserialize)]
pub struct RequestBody {
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RequestAnswer {
    pub request: RequestState,
}

/// `POST /api/directory/listings/{id}/request`: asks to join a listed
/// server. A pending request answers `200` unchanged, a new one `201`. One
/// without a message, where the server requires it, is the field error
/// `required`.
async fn request(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<RequestBody>,
) -> Result<Response, ApiError> {
    require_enabled(&state)?;
    let mut errors = FieldErrors::new();
    let message = validate::message(body.message.as_deref(), &mut errors);
    finish(errors)?;
    let message = message.expect("validated");
    hit_join_limit(&state, user.id)?;

    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    // Serialises one person's requests, so concurrent ones to different
    // servers cannot pass the per-person cap together.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('dir_join:' || $1::text, 0))")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    let listing = visible_listing(&mut *tx, server_id, user.id)
        .await?
        .ok_or(ApiError::NotFound)?;
    // Waits for a deletion of the account in progress, then refuses.
    if !servers::account_alive(&mut tx, user.id).await? {
        return Err(ApiError::NotFound);
    }
    if is_member(&mut tx, server_id, user.id).await? {
        return Err(ApiError::AlreadyMember);
    }
    // A moderator may still accept a request filed before the word was
    // blocked: that is their decision.
    let safety = Safety::load(&mut *tx, server_id).await?;
    safety.allow_join()?;
    safety.allow_name(&user.name)?;

    // The existing row: whether it is pending, and for a declined one the
    // seconds left of its cooldown (0 once it is over).
    let existing: Option<(bool, i64)> = sqlx::query_as(
        "SELECT status = 'pending', \
                GREATEST(0, CEIL(EXTRACT(EPOCH FROM \
                    COALESCE(decided_at, now()) + make_interval(days => $3) - now())))::bigint \
         FROM server_join_requests WHERE server_id = $1 AND user_id = $2",
    )
    .bind(server_id)
    .bind(user.id)
    .bind(DECLINE_COOLDOWN_DAYS)
    .fetch_optional(&mut *tx)
    .await?;
    match existing {
        Some((false, left)) if left > 0 => {
            return Err(ApiError::JoinRequestDeclined {
                retry_after: left as u64,
            });
        }
        Some((true, _)) => {
            tx.commit().await?;
            return Ok(Json(RequestAnswer {
                request: RequestState::Pending,
            })
            .into_response());
        }
        _ => {}
    }
    if listing.message_required && message.is_empty() {
        let mut errors = FieldErrors::new();
        errors.insert("message", "required");
        finish(errors)?;
    }

    let (mine, theirs): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM server_join_requests \
                  WHERE user_id = $2 AND status = 'pending'), \
                (SELECT count(*) FROM server_join_requests \
                  WHERE server_id = $1 AND status = 'pending')",
    )
    .bind(server_id)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    if mine >= PENDING_PER_USER || theirs >= PENDING_PER_SERVER {
        return Err(ApiError::JoinRequestsFull);
    }

    // Replaces a declined row whose cooldown is over.
    sqlx::query(
        "INSERT INTO server_join_requests (server_id, user_id, message) VALUES ($1, $2, $3) \
         ON CONFLICT (server_id, user_id) DO UPDATE SET \
             message = EXCLUDED.message, status = 'pending', created_at = now(), \
             decided_at = NULL, decided_by = NULL, announced = false",
    )
    .bind(server_id)
    .bind(user.id)
    .bind(&message)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, user_id = %user.id, "join requested");
    requests::arrived(&state, server_id).await;
    Ok((
        StatusCode::CREATED,
        Json(RequestAnswer {
            request: RequestState::Pending,
        }),
    )
        .into_response())
}

/// `DELETE /api/directory/listings/{id}/request`: [`own::withdraw`] for a
/// v0.29 client. remove in v0.31
async fn withdraw(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<StatusCode, ApiError> {
    require_enabled(&state)?;
    own::withdraw(&state, server_id, user.id).await
}
