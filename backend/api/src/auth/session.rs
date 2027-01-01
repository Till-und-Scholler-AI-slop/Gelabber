//! Cookie sessions backed by the `sessions` table, plus the request
//! extractors handlers use to find out who is calling.

use std::time::Duration;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use tracing::warn;
use uuid::Uuid;

use super::device::{Device, DeviceClient, DeviceOs};
use super::seen_devices;
use super::user::{self, User};
use crate::cookies::{self, SESSION_COOKIE};
use crate::error::ApiError;
use crate::state::AppState;
use crate::token;

/// Creates a session row and returns the raw cookie token. Only the hash is
/// stored; the raw value exists exactly once, in the `Set-Cookie` header.
/// `device` is the client that receives the cookie (`auth::device`).
pub async fn create(
    db: &PgPool,
    user_id: Uuid,
    ttl: Duration,
    device: Device,
) -> Result<String, ApiError> {
    let raw = token::generate();
    let expires_at = Utc::now()
        + chrono::Duration::from_std(ttl)
            .map_err(|err| ApiError::Internal(format!("session ttl out of range: {err}")))?;
    sqlx::query(
        "INSERT INTO sessions \
             (token_hash, user_id, expires_at, device_client, device_os, device_version) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(token::hash(&raw))
    .bind(user_id)
    .bind(expires_at)
    .bind(device.client)
    .bind(device.os)
    .bind(device.version)
    .execute(db)
    .await?;
    used(db, user_id).await;
    Ok(raw)
}

/// [`crate::account::retention::seen`] after a sign-in or a use of the
/// session, which a failure here must not fail.
pub(crate) async fn used(db: &PgPool, user_id: Uuid) {
    if let Err(err) = crate::account::retention::seen(db, user_id).await {
        warn!(error = err.code(), %user_id, "account use not recorded");
    }
}

const SESSION_ROW: &str = concat!(
    "SELECT ",
    crate::user_columns!(),
    ", s.created_at AS session_created_at, s.expires_at, \
         s.id AS session_id, \
         (u.last_seen_on < current_date OR u.retention_delete_on IS NOT NULL) AS use_unrecorded \
     FROM sessions s JOIN users u ON u.id = s.user_id \
     WHERE s.token_hash = $1 AND s.expires_at > now() AND u.disabled_at IS NULL \
         AND u.deactivated_at IS NULL AND u.deleted_at IS NULL AND u.kind = 'person'"
);

#[derive(sqlx::FromRow)]
struct SessionRow {
    #[sqlx(flatten)]
    user: User,
    session_created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    session_id: Uuid,
    use_unrecorded: bool,
}

async fn row_of<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    hash: &[u8],
) -> Result<Option<SessionRow>, ApiError> {
    Ok(sqlx::query_as::<_, SessionRow>(SESSION_ROW)
        .bind(hash)
        .fetch_optional(db)
        .await?)
}

/// Where a session used now should expire: `idle` from now, but never past
/// its absolute end (`created_at + ttl`) when there is one.
pub fn renewed_expiry(
    created_at: DateTime<Utc>,
    now: DateTime<Utc>,
    idle: Duration,
    ttl: Option<Duration>,
) -> DateTime<Utc> {
    let after = |from: DateTime<Utc>, d: Duration| {
        chrono::Duration::from_std(d)
            .ok()
            .and_then(|d| from.checked_add_signed(d))
            .unwrap_or(DateTime::<Utc>::MAX_UTC)
    };
    let idle_end = after(now, idle);
    match ttl {
        Some(ttl) => idle_end.min(after(created_at, ttl)),
        None => idle_end,
    }
}

/// How far the expiry must move before [`touch`] writes it: a twelfth of the
/// idle window, at most an hour. A busy session costs one `UPDATE` per step,
/// not one per request, and may end up to one step before `idle` is over.
fn renew_step(idle: Duration) -> chrono::Duration {
    chrono::Duration::from_std((idle / 12).min(Duration::from_secs(3600)))
        .unwrap_or(chrono::Duration::zero())
}

/// Whether a session expiring at `expires_at` is due for renewal.
pub fn needs_renewal(
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    idle: Duration,
    ttl: Option<Duration>,
) -> bool {
    renewed_expiry(created_at, Utc::now(), idle, ttl) - expires_at >= renew_step(idle)
}

/// The session cookie's `Max-Age`: 400 days, the longest a browser keeps a
/// cookie. The row alone decides whether the session is alive, and its end
/// moves with use (GEL-83), so the cookie must outlive it; a request that
/// renews the row sends the cookie again ([`refresh_cookie`]), so a session
/// in use never loses it either.
pub const COOKIE_MAX_AGE: Duration = Duration::from_secs(400 * 24 * 3600);

/// The session cookie for `raw`, as sign-in and renewal send it.
pub fn cookie(state: &AppState, raw: impl Into<String>) -> cookies::SetCookie {
    cookies::SetCookie::new(SESSION_COOKIE, raw, COOKIE_MAX_AGE.as_secs())
        .secure(state.cookie_secure)
}

/// How long a voice seat keeps its session alive past the session's end:
/// the socket that holds the seat moves the end this far ahead whenever less
/// than half of it is left ([`hold_for_seat`]). So the end waits until the
/// call is left, and comes at most this long after.
pub const SEAT_HOLD: Duration = Duration::from_secs(120);

/// A socket that holds a voice seat keeps its session from ending
/// mid-call (GEL-83): once less than half of [`SEAT_HOLD`] is left, it
/// moves the row's end to `now + SEAT_HOLD`, past the idle window and the
/// absolute end alike. Like [`touch`] it never moves an end back nor
/// revives a row that already expired or was revoked. Returns the row's
/// expiry afterwards, `None` when it is gone.
pub async fn hold_for_seat(db: &PgPool, hash: &[u8]) -> Result<Option<DateTime<Utc>>, ApiError> {
    Ok(sqlx::query_scalar(
        "UPDATE sessions SET expires_at = GREATEST(expires_at, now() + make_interval(secs => $2)) \
         WHERE token_hash = $1 AND expires_at > now() RETURNING expires_at",
    )
    .bind(hash)
    .bind(SEAT_HOLD.as_secs_f64())
    .fetch_optional(db)
    .await?)
}

/// Sliding lifetime (#195): a use of the session pushes its expiry to
/// [`renewed_expiry`]. Throttled by [`needs_renewal`]; only ever moves the
/// expiry forward, and never revives a row that has already expired or was
/// revoked meanwhile. Returns the expiry the row has afterwards, or `None`
/// when it is gone. A request whose renewal moved the row sends the cookie
/// again ([`refresh_cookie`]); the row alone decides whether the session is
/// still alive.
///
/// The same write moves `last_used_at`, so "last active" is accurate to one
/// renewal step. A row still on the `unknown` device (issued before devices
/// were recorded) takes `device`, the one of the request that renews it. A
/// known app or browser stays; only its version follows its updates. The
/// account's devices record the use as well (`seen_devices`).
pub async fn touch(
    state: &AppState,
    hash: &[u8],
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    device: Option<Device>,
) -> Result<Option<DateTime<Utc>>, ApiError> {
    if !needs_renewal(
        created_at,
        expires_at,
        state.session_idle,
        state.session_ttl,
    ) {
        return Ok(Some(expires_at));
    }
    let target = renewed_expiry(
        created_at,
        Utc::now(),
        state.session_idle,
        state.session_ttl,
    );
    // Every CASE reads the row as it was, so the client guards the rest too.
    let row: Option<(DateTime<Utc>, Uuid, DeviceClient, DeviceOs)> = sqlx::query_as(
        "UPDATE sessions SET expires_at = GREATEST(expires_at, $2), last_used_at = now(), \
             device_client = CASE WHEN device_client = 'unknown' AND $3::text IS NOT NULL \
                 THEN $3 ELSE device_client END, \
             device_os = CASE WHEN device_client = 'unknown' AND $3::text IS NOT NULL \
                 THEN $4 ELSE device_os END, \
             device_version = CASE WHEN device_client IN ('unknown', $3) \
                 THEN COALESCE($5, device_version) ELSE device_version END \
         WHERE token_hash = $1 AND expires_at > now() \
         RETURNING expires_at, user_id, device_client, device_os",
    )
    .bind(hash)
    .bind(target)
    .bind(device.as_ref().map(|device| device.client))
    .bind(device.as_ref().map(|device| device.os))
    .bind(device.and_then(|device| device.version))
    .fetch_optional(&state.db)
    .await?;
    let Some((expires_at, user_id, client, os)) = row else {
        return Ok(None);
    };
    if let Err(err) = seen_devices::used(&state.db, user_id, client, os).await {
        warn!(error = err.code(), %user_id, "device use not recorded");
    }
    Ok(Some(expires_at))
}

/// [`touch`] for the request extractors: a failed renewal must not fail a
/// request the session already authorized. The session then simply keeps
/// its current expiry until the next use. `device` is the request's.
async fn renew(state: &AppState, session: &CurrentSession, device: Device) -> DateTime<Utc> {
    match touch(
        state,
        &session.hash,
        session.created_at,
        session.expires_at,
        Some(device),
    )
    .await
    {
        Ok(Some(expires_at)) => expires_at,
        Ok(None) => session.expires_at,
        Err(err) => {
            warn!(error = err.code(), "session not renewed");
            session.expires_at
        }
    }
}

/// Brings every live session within the current settings: no later than
/// `idle` from now nor `ttl` after it began (when set). Run at startup, so
/// lowering `API_SESSION_IDLE_HOURS` or setting `API_SESSION_TTL_HOURS`
/// also shortens the sessions that exist; renewal alone never moves an
/// expiry back. A row keeps up to [`SEAT_HOLD`] from now, so a call held
/// past the end ([`hold_for_seat`]) survives the restart that ran this.
/// Returns how many rows it shortened.
pub async fn cap_to_settings(
    db: &PgPool,
    idle: Duration,
    ttl: Option<Duration>,
) -> Result<u64, ApiError> {
    // `LEAST` skips NULL: without a TTL only the idle window caps.
    let result = sqlx::query(
        "WITH capped AS ( \
             SELECT token_hash, GREATEST( \
                 LEAST(now() + make_interval(secs => $1), created_at + make_interval(secs => $2)), \
                 LEAST(expires_at, now() + make_interval(secs => $3))) AS until \
             FROM sessions WHERE expires_at > now()) \
         UPDATE sessions s SET expires_at = capped.until FROM capped \
         WHERE s.token_hash = capped.token_hash AND s.expires_at > capped.until",
    )
    .bind(idle.as_secs_f64())
    .bind(ttl.map(|ttl| ttl.as_secs_f64()))
    .bind(SEAT_HOLD.as_secs_f64())
    .execute(db)
    .await?;
    Ok(result.rows_affected())
}

/// Removes every expired row, at each sign-in (`signed_in_parts`); logout and
/// the browser's own previous session go through [`revoke_current`] instead.
/// Backed by `sessions_expires_at_idx`, so it costs the rows that expired
/// since the last sign-in; `tests/auth.rs` pins it.
pub async fn sweep_expired(db: &PgPool) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM sessions WHERE expires_at <= now()")
        .execute(db)
        .await?;
    Ok(())
}

/// The signed-in user, or `None`. Never fails on a missing cookie.
#[derive(Debug, Clone)]
pub struct MaybeUser(pub Option<User>);

impl FromRequestParts<AppState> for MaybeUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        Ok(Self(
            session_of(parts, state).await?.map(|session| session.user),
        ))
    }
}

/// The signed-in user; rejects with `401 unauthenticated` otherwise.
#[derive(Debug, Clone)]
pub struct CurrentUser(pub User);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        match MaybeUser::from_request_parts(parts, state).await?.0 {
            Some(user) => Ok(Self(user)),
            None => Err(ApiError::Unauthenticated),
        }
    }
}

/// Re-reads the user row (used after a profile update so the response
/// reflects the committed state even if a concurrent request changed it).
pub async fn reload(db: &PgPool, id: Uuid) -> Result<User, ApiError> {
    user::by_id(db, id)
        .await?
        .ok_or_else(|| ApiError::Internal(format!("user {id} vanished mid-request")))
}

/// The sessions whose hash is `$hash` and that are live, with their accounts.
macro_rules! live_sql {
    ($hash:literal) => {
        concat!(
            "SELECT s.token_hash, s.user_id FROM sessions s JOIN users u ON u.id = s.user_id \
             WHERE s.expires_at > now() AND u.disabled_at IS NULL \
                 AND u.deactivated_at IS NULL AND u.deleted_at IS NULL \
                 AND s.token_hash ",
            $hash
        )
    };
}

/// The exact session that authorized a long-lived connection or media ticket.
/// The cookie itself never leaves the extractor.
#[derive(Debug, Clone)]
pub struct CurrentSession {
    pub user: User,
    pub hash: Vec<u8>,
    pub created_at: DateTime<Utc>,
    /// The row's expiry after this request renewed it.
    pub expires_at: DateTime<Utc>,
    /// The public id clients address the session by (`/api/auth/sessions`).
    pub id: Uuid,
    /// The account's use today is not recorded yet, or a deletion is
    /// scheduled (`account::retention`): this use records it.
    pub use_unrecorded: bool,
    /// The one server of a bot (GEL-292), whose token `hash` is of. `None`
    /// for a person's session, a row of `sessions`.
    pub bot: Option<Uuid>,
}

impl CurrentSession {
    pub fn key(&self) -> String {
        fingerprint(&self.hash)
    }

    pub async fn lock_live<'a>(
        &self,
        db: &'a PgPool,
    ) -> Result<Option<sqlx::Transaction<'a, sqlx::Postgres>>, ApiError> {
        let mut tx = db.begin().await?;
        let exists = self.lock_row(&mut tx).await?;
        Ok(exists.map(|_| tx))
    }

    /// [`Self::lock_live`] for a socket's checks. Only the wait for the row
    /// lock is bounded by `lock_wait` (a logout or deletion holding the row);
    /// the wait for a pool connection is bounded by the pool's own acquire
    /// timeout. A busy pool then delays the socket's next batch, which keeps
    /// queueing, instead of ending the socket (#612).
    pub async fn lock_live_within<'a>(
        &self,
        db: &'a PgPool,
        lock_wait: Duration,
    ) -> Result<Option<sqlx::Transaction<'a, sqlx::Postgres>>, ApiError> {
        let mut tx = db.begin().await?;
        // A bot waits for its server's row, which the socket's check of any
        // member waits for without a bound.
        let exists = if self.bot.is_some() {
            self.lock_row(&mut tx).await?
        } else {
            tokio::time::timeout(lock_wait, self.lock_row(&mut tx))
                .await
                .map_err(|_| ApiError::Internal("session lock timed out".into()))??
        };
        Ok(exists.map(|_| tx))
    }

    /// The account is checked too, like in [`lookup`]: a disabled or
    /// deactivated one ends its sockets and voice leases even with session
    /// rows left (#694). Only
    /// the session row is locked: disabling and deletion lock the user row
    /// first and then delete the sessions. A socket that locks the user row
    /// later in the same transaction (`presence::restore`) can still meet
    /// them in a deadlock; disabling tries again then.
    async fn lock_row(&self, db: &mut sqlx::PgConnection) -> Result<Option<Vec<u8>>, ApiError> {
        if let Some(server_id) = self.bot {
            return crate::bots::lock_row(db, &self.hash, server_id).await;
        }
        Ok(sqlx::query_as::<_, (Vec<u8>, Uuid)>(concat!(
            live_sql!("= $1"),
            " AND s.user_id = $2 FOR SHARE OF s"
        ))
        .bind(&self.hash)
        .bind(self.user.id)
        .fetch_optional(db)
        .await?
        .map(|(hash, _)| hash))
    }
}

/// Those of the sessions `hashes` that are live, each with its account: what
/// [`CurrentSession::lock_live`] asks, without the lock. Sessions of people
/// only.
pub(crate) async fn live(
    db: &mut sqlx::PgConnection,
    hashes: &[&[u8]],
) -> Result<std::collections::HashSet<(Vec<u8>, Uuid)>, ApiError> {
    Ok(sqlx::query_as::<_, (Vec<u8>, Uuid)>(live_sql!("= ANY($1)"))
        .bind(hashes)
        .fetch_all(db)
        .await?
        .into_iter()
        .collect())
}

impl FromRequestParts<AppState> for CurrentSession {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        session_of(parts, state)
            .await?
            .ok_or(ApiError::Unauthenticated)
    }
}

/// The live session behind a raw cookie token, or `None`. Expired rows are
/// treated as absent; the next sign-in sweeps them ([`sweep_expired`]). So is
/// any session of a disabled account (#517) or a deactivated one (GEL-287),
/// whose rows disabling and deactivating remove. A cookie no token can have
/// costs no query.
pub async fn lookup(db: &PgPool, raw: &str) -> Result<Option<CurrentSession>, ApiError> {
    if !token::is_valid(raw) {
        return Ok(None);
    }
    let hash = token::hash(raw);
    Ok(row_of(db, &hash).await?.map(|row| CurrentSession {
        user: row.user,
        hash,
        created_at: row.session_created_at,
        expires_at: row.expires_at,
        id: row.session_id,
        use_unrecorded: row.use_unrecorded,
        bot: None,
    }))
}

/// A new account `name` and its session, which lives for `ttl`.
#[cfg(test)]
pub(crate) async fn signed_in(db: &PgPool, name: &str, ttl: Duration) -> CurrentSession {
    let user = crate::auth::user::insert(
        db,
        &format!("{name}@example.test"),
        name,
        "unused",
        Default::default(),
    )
    .await
    .unwrap();
    let raw = create(db, user.id, ttl, Device::UNKNOWN).await.unwrap();
    lookup(db, &raw)
        .await
        .unwrap()
        .expect("the session is live")
}

/// The session `limits::gate` looked up for this request, `None` when the
/// cookie matches no live one. Mutations under `/api` carry it, so their
/// extractors do not query the session a second time. Every request with a
/// bot's token carries it too (`bots::authenticate`).
#[derive(Debug, Clone)]
pub struct Resolved(pub Option<CurrentSession>);

/// The request's session: the one the gate resolved, else a lookup of the
/// cookie (GETs, `/ws`, and the sign-in routes, which the gate keys by
/// address alone). Either way this use renews it ([`renew`], #195); the
/// renewed expiry goes back into [`Resolved`], so a second extractor of
/// the same request does not write again.
async fn session_of(
    parts: &mut Parts,
    state: &AppState,
) -> Result<Option<CurrentSession>, ApiError> {
    let (session, from_gate) = found(parts, state).await?;
    let Some(mut session) = session else {
        return Ok(None);
    };
    // A bot's token has no end to move (`bots`).
    if session.bot.is_some() {
        return Ok(Some(session));
    }
    let renewed = renew(state, &session, Device::from_headers(&parts.headers)).await;
    // Also when the end cannot move: a session at its absolute end
    // (`API_SESSION_TTL_HOURS`) is used without being renewed.
    if session.use_unrecorded {
        used(&state.db, session.user.id).await;
        session.use_unrecorded = false;
    }
    if renewed > session.expires_at
        && let Some(CookieRefresh(flag)) = parts.extensions.get::<CookieRefresh>()
    {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    session.expires_at = renewed;
    if from_gate {
        parts.extensions.insert(Resolved(Some(session.clone())));
    }
    Ok(Some(session))
}

/// The request's session as it stands, and whether the gate resolved it:
/// a lookup and no use, so nothing is renewed.
async fn found(
    parts: &Parts,
    state: &AppState,
) -> Result<(Option<CurrentSession>, bool), ApiError> {
    Ok(match parts.extensions.get::<Resolved>().cloned() {
        Some(Resolved(session)) => (session, true),
        None => match cookies::get(&parts.headers, SESSION_COOKIE) {
            Some(raw) => (lookup(&state.db, &raw).await?, false),
            None => (None, false),
        },
    })
}

/// The signed-in user of a request that is no use of the session: the
/// session authorizes it and is not renewed. For what a browser fetches by
/// itself while the app is closed: the service worker loads the sender's
/// avatar for a push's notification (GEL-201). Renewed by that, a session
/// would not end after its idle time for as long as messages come, would
/// read as "last active" at the time of the push (`devices`), and would be
/// told of its end a second time (`push::last_call`). Rejects with
/// `401 unauthenticated` like [`CurrentUser`].
#[derive(Debug, Clone)]
pub struct PassiveUser(pub User);

impl FromRequestParts<AppState> for PassiveUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        match found(parts, state).await?.0 {
            Some(session) => Ok(Self(session.user)),
            None => Err(ApiError::Unauthenticated),
        }
    }
}

/// Stable Redis identifier for the stored hash, never the raw cookie token.
pub fn fingerprint(hash: &[u8]) -> String {
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Set by [`session_of`] when this request moved the session's end, so
/// [`refresh_cookie`] sends the cookie again.
#[derive(Clone)]
struct CookieRefresh(std::sync::Arc<std::sync::atomic::AtomicBool>);

/// Sends the session cookie again, with a fresh `Max-Age`, on a response
/// to a request that renewed its session (GEL-83). Renewals are throttled
/// to one per step ([`needs_renewal`]), so most responses carry none. A
/// response that sets or clears the cookie itself (sign-in, logout) keeps
/// its own.
pub async fn refresh_cookie(
    axum::extract::State(state): axum::extract::State<AppState>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let raw = cookies::get(request.headers(), SESSION_COOKIE).filter(|raw| token::is_valid(raw));
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    if raw.is_some() {
        request.extensions_mut().insert(CookieRefresh(flag.clone()));
    }
    let mut response = next.run(request).await;
    let Some(raw) = raw else {
        return response;
    };
    let prefix = format!("{SESSION_COOKIE}=");
    let sets_own = response
        .headers()
        .get_all(axum::http::header::SET_COOKIE)
        .iter()
        .any(|value| value.as_bytes().starts_with(prefix.as_bytes()));
    if flag.load(std::sync::atomic::Ordering::Relaxed) && !sets_own {
        let (name, value) = cookie(&state, raw).header();
        response.headers_mut().append(name, value);
    }
    response
}

/// Why a session ended, as the gateway's close frame tells the client
/// (GEL-83, `docs/native/protocol-gateway.md` §1.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// Its time ran out (idle window or absolute end), or no other reason
    /// is known.
    Expired,
    /// Another device (or this one) signed it out: a logout, "sign out
    /// everywhere", the signed-in devices list.
    SignedOut,
    /// The account's password changed or was reset.
    PasswordChanged,
    /// The operator disabled the account.
    Disabled,
    /// The account was deleted.
    Deleted,
}

impl EndReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expired => "expired",
            Self::SignedOut => "signed_out",
            Self::PasswordChanged => "password_changed",
            Self::Disabled => "disabled",
            Self::Deleted => "deleted",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        [
            Self::Expired,
            Self::SignedOut,
            Self::PasswordChanged,
            Self::Disabled,
            Self::Deleted,
        ]
        .into_iter()
        .find(|reason| reason.as_str() == raw)
    }
}

/// Where a revocation leaves its reason for sockets on other API processes,
/// which learn of it only from the database ([`end_reason`]).
fn end_key(fingerprint: &str) -> String {
    format!("gb:session:end:{fingerprint}")
}

/// How long a revocation's reason stays readable: well past the sockets'
/// own backstop check (10 s) and a lost notice.
const END_REASON_TTL: Duration = Duration::from_secs(600);

/// Why the session behind `hash` is gone, for the close frame of a socket
/// that found it so. The reason its revocation left ([`disconnect`]); else
/// a deleted (or waiting for its deletion), disabled or deactivated
/// account (its owner signed out everywhere); else it expired. Best effort: without
/// Redis or the database the answer is `Expired`.
pub async fn end_reason(state: &AppState, hash: &[u8], user_id: Uuid) -> EndReason {
    let key = end_key(&fingerprint(hash));
    let stored = tokio::time::timeout(
        Duration::from_millis(500),
        state.gateway.with_redis(|mut conn| {
            let key = key.clone();
            async move {
                redis::cmd("GET")
                    .arg(key)
                    .query_async::<Option<String>>(&mut conn)
                    .await
            }
        }),
    )
    .await;
    if let Ok(Ok(Some(raw))) = stored
        && let Some(reason) = EndReason::parse(&raw)
    {
        return reason;
    }
    let account = tokio::time::timeout(
        Duration::from_millis(500),
        sqlx::query_as::<_, (bool, bool, bool)>(
            "SELECT disabled_at IS NOT NULL, \
                 deleted_at IS NOT NULL OR deletion_due_at IS NOT NULL, \
                 deactivated_at IS NOT NULL FROM users WHERE id = $1",
        )
        .bind(user_id)
        .fetch_optional(&state.db),
    )
    .await;
    match account {
        Ok(Ok(Some((_, true, _)))) => EndReason::Deleted,
        Ok(Ok(Some((true, _, _)))) => EndReason::Disabled,
        Ok(Ok(Some((_, _, true)))) => EndReason::SignedOut,
        // A bot whose server was deleted (GEL-292) went with it.
        Ok(Ok(None)) => EndReason::Deleted,
        _ => EndReason::Expired,
    }
}

/// Ends the sessions `hashes` that `tx` deleted: leaves `reason` in Redis,
/// commits, then closes their sockets and media tickets. The reason goes
/// first: a socket whose own check finds its row gone reads it at once,
/// on any API process (GEL-496).
pub async fn end(
    state: &AppState,
    tx: sqlx::Transaction<'_, sqlx::Postgres>,
    hashes: &[Vec<u8>],
    reason: EndReason,
) -> Result<(), ApiError> {
    leave_reason(state, hashes, reason).await;
    tx.commit().await?;
    close(state, hashes, reason).await;
    Ok(())
}

/// [`end`] for sessions whose deletion has committed already. Only for
/// reasons the account row says too ([`end_reason`]): a socket that finds
/// its row gone before the reason reaches Redis still reads them.
pub async fn disconnect(state: &AppState, hashes: &[Vec<u8>], reason: EndReason) {
    debug_assert!(
        matches!(reason, EndReason::Disabled | EndReason::Deleted),
        "{reason:?} is only in Redis: use session::end"
    );
    leave_reason(state, hashes, reason).await;
    close(state, hashes, reason).await;
}

/// Where the sockets of `hashes` on other API processes read why they
/// ended once their check finds the row gone ([`end_reason`]).
async fn leave_reason(state: &AppState, hashes: &[Vec<u8>], reason: EndReason) {
    if hashes.is_empty() {
        return;
    }
    let stored = tokio::time::timeout(
        Duration::from_millis(500),
        state.gateway.with_redis(|mut conn| {
            let mut pipe = redis::pipe();
            for hash in hashes {
                pipe.cmd("SET")
                    .arg(end_key(&fingerprint(hash)))
                    .arg(reason.as_str())
                    .arg("EX")
                    .arg(END_REASON_TTL.as_secs())
                    .ignore();
            }
            async move { pipe.query_async::<()>(&mut conn).await }
        }),
    )
    .await;
    if !matches!(stored, Ok(Ok(()))) {
        warn!("session end reason not stored; other processes say expired");
    }
}

/// Closes this process's sockets and media tickets of `hashes`, telling
/// them `reason`, and has the other processes check theirs.
async fn close(state: &AppState, hashes: &[Vec<u8>], reason: EndReason) {
    for hash in hashes {
        let key = fingerprint(hash);
        state.gateway.revoke_session(&key, reason).await;
        crate::media::cleanup_session(state.redis.clone(), key).await;
    }
}

/// Deletes every session of the account in the caller's transaction and
/// returns their hashes for [`end`].
pub(crate) async fn delete_all(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> sqlx::Result<Vec<Vec<u8>>> {
    sqlx::query_scalar("DELETE FROM sessions WHERE user_id = $1 RETURNING token_hash")
        .bind(user_id)
        .fetch_all(conn)
        .await
}

/// Delete first, then notify only sockets/tickets bound to that session hash.
/// Database revalidation also covers other API instances and a lost notification.
pub async fn revoke_current(state: &AppState, raw: Option<&str>) -> Result<(), ApiError> {
    let Some(hash) = raw.filter(|raw| token::is_valid(raw)).map(token::hash) else {
        return Ok(());
    };
    // The targeted DB revoke is durable even if Redis is unavailable. No other
    // session's expired-row cleanup delays this logout.
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
    end(state, tx, std::slice::from_ref(&hash), EndReason::SignedOut).await
}
