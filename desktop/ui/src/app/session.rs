use crate::task::{Pending, poll};
use gelabber_client::models::User;
use gelabber_client::{ApiError, Client, SessionRetry};
use gelabber_i18n::intl::TimeFormat;
use serde_json::Value;

/// `useSession` status.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionStatus {
    /// Not asked yet, or the check failed (see [`Session::failed`]).
    Unknown,
    Anonymous,
    /// The signed-in user (`User` of GET /api/auth/session).
    Authenticated(Value),
}

/// GET /api/auth/mail: whether the server sends account mail.
pub(super) fn mail_check(client: &Client) -> Pending<Result<Value, ApiError>> {
    let http = client.http().clone();
    Pending::spawn(client, async move { http.get::<Value>("/auth/mail").await })
}

/// The waits for the small questions beside the session, such as whether the
/// server sends mail.
const RETRY: [f64; 4] = [2.0, 5.0, 15.0, 30.0];

/// How long to wait before asking again after `failures` in a row, at
/// least one.
pub(crate) fn retry_wait(failures: usize) -> f64 {
    RETRY[failures.clamp(1, 4) - 1]
}

/// The server gave no answer to go by (offline, restarting, too many
/// requests), so the same question may get one later.
pub(crate) fn unanswered(error: &ApiError) -> bool {
    error.status().is_none_or(|s| s >= 500 || s == 429)
}

pub struct Session {
    pub status: SessionStatus,
    check: Option<Pending<Result<Value, ApiError>>>,
    /// What the failed checks so far say about the next one.
    retry: Option<SessionRetry>,
    retry_at: Option<f64>,
    /// `SessionResponse.operator`: the account may open "Betrieb".
    operator: bool,
}

impl Session {
    pub(crate) fn new() -> Self {
        Self {
            status: SessionStatus::Unknown,
            check: None,
            retry: None,
            retry_at: None,
            operator: false,
        }
    }

    /// Signed in as an instance operator (the session store's `operator`).
    pub fn operator(&self) -> bool {
        self.operator && self.user().is_some()
    }

    pub fn user(&self) -> Option<&Value> {
        match &self.status {
            SessionStatus::Authenticated(user) => Some(user),
            _ => None,
        }
    }

    pub fn checking(&self) -> bool {
        self.check.is_some()
    }

    /// The last check failed (network, 5xx): the recovery notice shows.
    pub fn failed(&self) -> bool {
        self.retry.is_some() && self.status == SessionStatus::Unknown
    }

    /// Checks follow each other closely: the notice says so, without a
    /// change at each of them.
    pub fn trying(&self) -> bool {
        self.failed() && self.retry.is_some_and(|r| r.quick())
    }

    /// Seconds until the next automatic check, when one is planned.
    pub fn retry_in(&self, now: f64) -> Option<f64> {
        self.retry_at.map(|at| (at - now).max(0.0))
    }

    /// Starts GET /api/auth/session unless one is running.
    pub fn check(&mut self, client: &Client) {
        if self.check.is_some() {
            return;
        }
        self.retry_at = None;
        let http = client.http().clone();
        self.check = Some(Pending::spawn(client, async move { http.session().await }));
    }

    /// Adopts a `SessionResponse` (login, register, reset, verify).
    pub fn adopt(&mut self, response: &Value) {
        self.retry = None;
        let id = |user: Option<&Value>| user.and_then(|u| u.get("id")).cloned();
        let same = id(self.user()).is_some() && id(self.user()) == id(response.get("user"));
        self.operator = match response.get("operator").and_then(Value::as_bool) {
            Some(operator) => operator,
            // A changed profile (`{"user": …}` alone) keeps the account's flag.
            None => same && self.operator,
        };
        self.status = match response.get("user") {
            Some(user) if !user.is_null() => SessionStatus::Authenticated(user.clone()),
            _ => SessionStatus::Anonymous,
        };
    }

    pub(super) fn poll(&mut self, now: f64) {
        match poll(&mut self.check) {
            Some(Ok(response)) => self.adopt(&response),
            Some(Err(error)) => {
                let wait = self.retry.get_or_insert_default().after(&error);
                self.retry_at = Some(now + wait.as_secs_f64());
            }
            None => {}
        }
    }
}

/// The signed-in account's id and language as the server last confirmed
/// it; `None` signed out. The client's
/// user follows the `lc` frames and saves; the session's answer is there
/// before the client knows the account.
pub fn account_locale(session: &Session, client: &Client) -> Option<(String, String)> {
    let id = session.user()?.get("id")?.as_str()?.to_owned();
    let locale = account_field(session, client, "locale", |me| Some(me.locale.clone()))?;
    Some((id, locale))
}

/// The signed-in account's time format, read as [`account_locale`] reads the
/// language. `None` signed out, and for one this client does not know.
pub fn account_time_format(session: &Session, client: &Client) -> Option<TimeFormat> {
    let format = account_field(session, client, "time_format", |me| {
        Some(me.time_format.clone())
    })?;
    TimeFormat::parse(&format)
}

fn account_field(
    session: &Session,
    client: &Client,
    key: &str,
    of: impl Fn(&User) -> Option<String>,
) -> Option<String> {
    let user = session.user()?;
    let id = user.get("id")?.as_str()?;
    client
        .with_state(|s| s.me().filter(|me| me.id.to_string() == id).and_then(of))
        .or_else(|| user.get(key)?.as_str().map(str::to_owned))
}
