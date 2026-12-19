//! Several accounts signed in on one browser (GEL-281). The account in use
//! keeps the one session cookie every request carries ([`SESSION_COOKIE`]),
//! so sockets, images and the service worker need nothing new. The others
//! wait in their own cookies ([`PARKED`]), which no route but these reads:
//! "Add account" moves the session in use into one and leaves the browser
//! signed out for the next sign-in, a switch swaps a waiting session with
//! the one in use, and "Sign out of all accounts" ends them all.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Json, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use tracing::info;
use uuid::Uuid;

use super::session::{self, CurrentSession};
use super::{LogoutResponse, SessionResponse, csrf_cookie};
use crate::cookies::{self, SESSION_COOKIE, SetCookie};
use crate::error::ApiError;
use crate::json::Body;
use crate::operator;
use crate::state::AppState;
use crate::token;

/// The most accounts one browser keeps signed in: the one in use and the
/// ones waiting in [`PARKED`].
pub const MAX_ACCOUNTS: usize = 5;

/// The cookies of the accounts not in use, in the order the switcher lists
/// them.
pub const PARKED: [&str; MAX_ACCOUNTS - 1] = [
    "gelabber_parked_1",
    "gelabber_parked_2",
    "gelabber_parked_3",
    "gelabber_parked_4",
];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/accounts", get(list))
        .route("/api/auth/accounts/add", post(add))
        .route("/api/auth/accounts/switch", post(switch))
        .route("/api/auth/accounts/logout", post(logout_all))
}

/// One signed-in account of this browser, as the switcher shows it.
#[derive(Debug, Serialize)]
pub struct Account {
    pub id: Uuid,
    pub name: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub avatar_decoration: Option<String>,
    pub accent_color: Option<String>,
    /// The account in use.
    pub current: bool,
    /// This browser's push subscription belongs to this account's session:
    /// it gets the notifications on this device.
    pub push: bool,
}

#[derive(Debug, Serialize)]
pub struct AccountsResponse {
    /// The account in use first, then the waiting ones.
    pub accounts: Vec<Account>,
    /// [`MAX_ACCOUNTS`].
    pub max: usize,
}

/// A cookie of this browser that holds a session: the one in use (`slot`
/// `None`) or a waiting one.
struct Held {
    slot: Option<usize>,
    raw: String,
    session: Option<CurrentSession>,
}

/// The session in use and the waiting ones, looked up but not renewed:
/// reading the list is no use of an account.
async fn held(state: &AppState, headers: &HeaderMap) -> Result<Vec<Held>, ApiError> {
    let names = std::iter::once((None, SESSION_COOKIE))
        .chain(PARKED.iter().enumerate().map(|(i, name)| (Some(i), *name)));
    let mut out = Vec::new();
    for (slot, name) in names {
        let Some(raw) = cookies::get(headers, name).filter(|raw| !raw.is_empty()) else {
            continue;
        };
        let session = session::lookup(&state.db, &raw).await?;
        out.push(Held { slot, raw, session });
    }
    Ok(out)
}

fn parked_cookie(state: &AppState, slot: usize, raw: &str) -> SetCookie {
    SetCookie::new(PARKED[slot], raw, session::COOKIE_MAX_AGE.as_secs()).secure(state.cookie_secure)
}

fn cleared(state: &AppState, name: &'static str) -> (HeaderName, HeaderValue) {
    SetCookie::clear(name).secure(state.cookie_secure).header()
}

/// Waiting sessions that are gone (ended, expired) or that hold an account
/// already listed before them: the switcher shows each account once. A
/// duplicate is signed out, which happens when someone signs in to an
/// account that was already waiting here.
async fn tidy(
    state: &AppState,
    held: Vec<Held>,
) -> Result<(Vec<Held>, Vec<(HeaderName, HeaderValue)>), ApiError> {
    let mut kept: Vec<Held> = Vec::new();
    let mut headers = Vec::new();
    for entry in held {
        let Some(slot) = entry.slot else {
            if entry.session.is_some() {
                kept.push(entry);
            }
            continue;
        };
        let Some(session) = &entry.session else {
            headers.push(cleared(state, PARKED[slot]));
            continue;
        };
        let seen = kept.iter().any(|other| {
            other
                .session
                .as_ref()
                .is_some_and(|s| s.user.id == session.user.id)
        });
        if seen {
            session::revoke_current(state, Some(&entry.raw)).await?;
            headers.push(cleared(state, PARKED[slot]));
            continue;
        }
        kept.push(entry);
    }
    Ok((kept, headers))
}

/// `GET /api/auth/accounts`: the accounts signed in on this browser.
async fn list(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let (kept, cookies) = tidy(&state, held(&state, &headers).await?).await?;
    let hashes: Vec<Vec<u8>> = kept
        .iter()
        .filter_map(|held| held.session.as_ref().map(|s| s.hash.clone()))
        .collect();
    let pushed: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT DISTINCT session_hash FROM push_subscriptions WHERE session_hash = ANY($1)",
    )
    .bind(&hashes)
    .fetch_all(&state.db)
    .await?;
    let accounts = kept
        .into_iter()
        .filter_map(|held| {
            let session = held.session?;
            let user = session.user;
            Some(Account {
                id: user.id,
                name: user.name,
                username: user.username,
                avatar_url: user.avatar_url,
                avatar_decoration: user.card.avatar_decoration,
                accent_color: user.card.accent_color,
                current: held.slot.is_none(),
                push: pushed.contains(&session.hash),
            })
        })
        .collect();
    let body = Json(AccountsResponse {
        accounts,
        max: MAX_ACCOUNTS,
    });
    Ok((AppendHeaders(cookies), body).into_response())
}

/// `POST /api/auth/accounts/add`: "Add account". The session in use waits
/// in a free [`PARKED`] cookie and the browser is signed out, so the next
/// sign-in ends no session. `409 accounts_full` while [`MAX_ACCOUNTS`] are
/// signed in. Without a session in use it only signs the browser out.
async fn add(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let (kept, mut cookies) = tidy(&state, held(&state, &headers).await?).await?;
    let current = kept.iter().find(|held| held.slot.is_none());
    if let Some(current) = current {
        let taken: Vec<usize> = kept.iter().filter_map(|held| held.slot).collect();
        let free = (0..PARKED.len())
            .find(|slot| !taken.contains(slot))
            .ok_or(ApiError::AccountsFull)?;
        cookies.push(parked_cookie(&state, free, &current.raw).header());
        if let Some(session) = &current.session {
            info!(user_id = %session.user.id, "account waits for a switch");
        }
    }
    Ok(signed_out(&state, cookies))
}

#[derive(Debug, Deserialize)]
pub struct SwitchBody {
    pub user_id: Uuid,
}

/// `POST /api/auth/accounts/switch`: the waiting account `user_id` comes
/// into use and the one in use waits in its place. Answers like a sign-in.
/// `404 not_found` when no session of that account waits here (anymore).
async fn switch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Body(body): Body<SwitchBody>,
) -> Result<Response, ApiError> {
    let (kept, mut cookies) = tidy(&state, held(&state, &headers).await?).await?;
    let is_target = |held: &&Held| {
        held.session
            .as_ref()
            .is_some_and(|s| s.user.id == body.user_id)
    };
    let target = kept.iter().find(is_target).ok_or(ApiError::NotFound)?;
    let user = target
        .session
        .as_ref()
        .map(|s| s.user.clone())
        .expect("kept sessions are live");
    if let Some(slot) = target.slot {
        let current = kept.iter().find(|held| held.slot.is_none());
        cookies.push(match current {
            Some(current) => parked_cookie(&state, slot, &current.raw).header(),
            None => cleared(&state, PARKED[slot]),
        });
        cookies.push(session::cookie(&state, target.raw.clone()).header());
        info!(user_id = %user.id, "switched account");
    }
    let csrf_token = token::generate();
    cookies.push(csrf_cookie(&state, &csrf_token).header());
    let operator = operator::access::is_signed_in_operator(&state, &user).await?;
    let body = SessionResponse {
        user: Some(user),
        csrf_token,
        operator,
        server_version: crate::SERVER_VERSION,
        polls: true,
        attachment_removal: true,
        attachment_spoilers: true,
        pins: true,
        message_forwards: true,
        bookmarks: true,
        shared_lists: true,
    };
    Ok((AppendHeaders(cookies), Json(body)).into_response())
}

/// `POST /api/auth/accounts/logout`: "Sign out of all accounts" on this
/// browser. Every session of [`held`] ends, the account in use and the
/// waiting ones.
async fn logout_all(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let mut cookies = Vec::new();
    for held in held(&state, &headers).await? {
        session::revoke_current(&state, Some(&held.raw)).await?;
        if let Some(slot) = held.slot {
            cookies.push(cleared(&state, PARKED[slot]));
        }
    }
    Ok(signed_out(&state, cookies))
}

/// The browser signed out: no session cookie and a new CSRF token, with
/// `cookies` besides.
fn signed_out(state: &AppState, mut cookies: Vec<(HeaderName, HeaderValue)>) -> Response {
    let csrf_token = token::generate();
    cookies.push(cleared(state, SESSION_COOKIE));
    cookies.push(csrf_cookie(state, &csrf_token).header());
    (
        StatusCode::OK,
        AppendHeaders(cookies),
        Json(LogoutResponse { csrf_token }),
    )
        .into_response()
}
