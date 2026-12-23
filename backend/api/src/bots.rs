//! What a programme does with a bot's token (GEL-292): `Authorization: Bot
//! <token>` instead of the session cookie. `servers::bots` creates bots and
//! gives out their tokens; `docs/native/bot-api.md` says what programmes
//! can rely on.
//!
//! [`authenticate`] sits around the whole router and refuses every route
//! that is not in [`ROUTES`], so a new route is closed to bots until it is
//! added there. Which server a bot reaches needs no check of its own: it is
//! a member of its one server alone, and the handlers answer a member.

use axum::extract::{MatchedPath, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, Method};
use axum::middleware::Next;
use axum::response::Response;
use chrono::{DateTime, Duration, Utc};
use sqlx::{PgConnection, PgPool};
use tracing::warn;
use uuid::Uuid;

use crate::auth::session::{CurrentSession, Resolved};
use crate::auth::user::User;
use crate::cookies::{self, SESSION_COOKIE};
use crate::error::ApiError;
use crate::servers::membership;
use crate::state::AppState;
use crate::token;

/// Everything a bot's token opens.
const ROUTES: [(Method, &str); 12] = [
    (Method::GET, "/ws"),
    (Method::GET, "/api/servers"),
    (Method::GET, "/api/servers/{id}"),
    (Method::GET, "/api/channels/{id}/messages"),
    (Method::POST, "/api/channels/{id}/messages"),
    (Method::PATCH, "/api/messages/{id}"),
    // Its own messages alone: `messages::delete_message`.
    (Method::DELETE, "/api/messages/{id}"),
    (Method::PUT, "/api/messages/{id}/reactions/{emoji}"),
    (Method::DELETE, "/api/messages/{id}/reactions/{emoji}"),
    (Method::GET, "/api/channels/{id}/pins"),
    (Method::PUT, "/api/channels/{id}/pins/{message_id}"),
    (Method::DELETE, "/api/channels/{id}/pins/{message_id}"),
];

/// Resolves a bot's token to its session and lets it reach [`ROUTES`]. A
/// request without one passes unchanged.
pub async fn authenticate(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let Some(raw) = bot_token(request.headers()) else {
        return Ok(next.run(request).await);
    };
    if cookies::get(request.headers(), SESSION_COOKIE).is_some() {
        return Err(ApiError::BadRequest(
            "Send a bot token or a session cookie, not both.".into(),
        ));
    }
    let session = lookup(&state.db, raw)
        .await?
        .ok_or(ApiError::Unauthenticated)?;
    let open = request
        .extensions()
        .get::<MatchedPath>()
        .is_some_and(|path| {
            ROUTES
                .iter()
                .any(|(method, open)| method == request.method() && *open == path.as_str())
        });
    if !open {
        return Err(ApiError::Forbidden("Bots cannot use this route."));
    }
    request.extensions_mut().insert(Resolved(Some(session)));
    Ok(next.run(request).await)
}

/// The token of an `Authorization: Bot <token>` header. A header of another
/// scheme, such as one for a proxy in front, is not for the API.
fn bot_token(headers: &HeaderMap) -> Option<&str> {
    headers.get_all(AUTHORIZATION).iter().find_map(|value| {
        let (scheme, raw) = value.to_str().ok()?.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bot").then(|| raw.trim())
    })
}

/// The session of a request that carries a bot's token, which
/// [`authenticate`] accepted.
pub fn session(request: &Request) -> Option<&CurrentSession> {
    let Resolved(session) = request.extensions().get::<Resolved>()?;
    session.as_ref().filter(|session| session.bot.is_some())
}

/// Whether the account is a bot, which has no friends and no direct
/// messages.
pub async fn is_bot(db: &mut PgConnection, user_id: Uuid) -> Result<bool, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND kind = 'bot')")
            .bind(user_id)
            .fetch_one(db)
            .await?,
    )
}

/// How far ahead the end of a bot's session lies. Its token never runs out;
/// the gateway asks again at the end ([`current_expiry`]).
const AHEAD: Duration = Duration::days(365);

/// How exactly `bot_tokens.last_used_at` is kept, in minutes: a bot costs
/// one write in this time, not one per request.
const USED_STEP_MINUTES: i32 = 5;

#[derive(sqlx::FromRow)]
struct TokenRow {
    #[sqlx(flatten)]
    user: User,
    bot_server_id: Uuid,
    token_created_at: DateTime<Utc>,
}

/// The session behind a bot's raw token, `None` when no bot has it.
async fn lookup(db: &PgPool, raw: &str) -> Result<Option<CurrentSession>, ApiError> {
    if !token::is_valid(raw) {
        return Ok(None);
    }
    let hash = token::hash(raw);
    let row = sqlx::query_as::<_, TokenRow>(concat!(
        "SELECT ",
        crate::user_columns!(),
        ", u.bot_server_id, t.created_at AS token_created_at \
         FROM bot_tokens t JOIN users u ON u.id = t.bot_id WHERE t.token_hash = $1"
    ))
    .bind(&hash)
    .fetch_optional(db)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    used(db, &hash).await;
    Ok(Some(CurrentSession {
        id: row.user.id,
        user: row.user,
        hash,
        created_at: row.token_created_at,
        expires_at: Utc::now() + AHEAD,
        use_unrecorded: false,
        bot: Some(row.bot_server_id),
    }))
}

/// Records that the token is in use, which a failure must not end.
pub async fn used(db: &PgPool, hash: &[u8]) {
    let recorded = sqlx::query(
        "UPDATE bot_tokens SET last_used_at = now() WHERE token_hash = $1 \
             AND (last_used_at IS NULL OR last_used_at < now() - make_interval(mins => $2))",
    )
    .bind(hash)
    .bind(USED_STEP_MINUTES)
    .execute(db)
    .await;
    if let Err(err) = recorded {
        warn!(error = %err, "bot token use not recorded");
    }
}

/// When the session of a bot's token ends as of now, `None` once the token
/// is gone.
pub async fn current_expiry(
    db: &PgPool,
    hash: &[u8],
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    let live: Option<Uuid> =
        sqlx::query_scalar("SELECT bot_id FROM bot_tokens WHERE token_hash = $1")
            .bind(hash)
            .fetch_optional(db)
            .await?;
    Ok(live.map(|_| Utc::now() + AHEAD))
}

/// `CurrentSession::lock_row` of a bot: holds the token until the caller's
/// transaction ends. The lock is the server row's, shared, which whoever
/// replaces or deletes the token holds exclusively first. Locking the token
/// itself would deadlock with them: a socket's check takes the server row
/// next. The token is read after the lock, in a statement of its own, so
/// that it is read as the last holder left it.
pub async fn lock_row(
    db: &mut PgConnection,
    hash: &[u8],
    server_id: Uuid,
) -> Result<Option<Vec<u8>>, ApiError> {
    match membership::lock_server_conn(db, server_id, false).await {
        Ok(()) => {}
        Err(ApiError::NotFound) => return Ok(None),
        Err(err) => return Err(err),
    }
    Ok(
        sqlx::query_scalar("SELECT token_hash FROM bot_tokens WHERE token_hash = $1")
            .bind(hash)
            .fetch_optional(db)
            .await?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(values: &[&str]) -> HeaderMap {
        values
            .iter()
            .map(|value| (AUTHORIZATION, value.parse().unwrap()))
            .collect()
    }

    #[test]
    fn only_the_bot_scheme_carries_a_bot_token() {
        assert_eq!(bot_token(&headers(&["Bot abc"])), Some("abc"));
        assert_eq!(bot_token(&headers(&["bot abc"])), Some("abc"));
        assert_eq!(bot_token(&headers(&["Basic x", "Bot abc"])), Some("abc"));
        for other in ["Bearer abc", "Basic abc", "Bot", "Botabc", ""] {
            assert_eq!(bot_token(&headers(&[other])), None, "{other}");
        }
    }
}
