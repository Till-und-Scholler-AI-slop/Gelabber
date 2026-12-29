//! REST over the web origin, with the session cookie and the CSRF token the
//! web client uses (backend/api/src/csrf.rs: `X-CSRF-Token` on every
//! non-safe request).

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::RwLock;
use reqwest::cookie::CookieStore;
use reqwest::{Method, StatusCode, header};
use serde::Serialize;
use serde::de::DeserializeOwned;

use gelabber_i18n::{auth, servers, shell as texts};

use crate::models::{CHANNEL_FULL, CsrfResponse, Measure, RULES_NOT_ACCEPTED, Restore, SignIn};
use crate::network::{self, NetworkFault};

/// Per REST request, as the web (`REQUEST_TIMEOUT_MS`).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Uploads of attachment bytes (web `messages/api.ts`).
pub const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// An attachment upload's whole time (web `uploadTimeoutMs`): two minutes
/// plus what `size` bytes take at 256 kbit/s, 32 bytes a millisecond: the
/// server allows files up to 1 GiB (GEL-614).
pub fn upload_timeout(size: usize) -> Duration {
    UPLOAD_TIMEOUT + Duration::from_millis((size as u64).div_ceil(32))
}

/// The pieces an attachment goes out in ([`Http::put_upload`]).
const UPLOAD_CHUNK: usize = 64 * 1024;

/// A rare text of an [`ApiError`] behind one pointer, not two as a
/// `Box<str>`: so `ApiError`, and the errors that wrap it, stay small
/// enough to return (`clippy::result_large_err`).
#[allow(clippy::box_collection)]
pub type Thin = Box<String>;

/// Serialized for the unsent messages the app keeps across a restart
/// (`store::StoredSend`).
#[derive(Debug, thiserror::Error, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiError {
    /// No answer: the sentence comes from `fault`; `detail` is what the
    /// system said, for "Details" and the log (GEL-540).
    #[error("{fault:?}: {detail}")]
    Transport { fault: NetworkFault, detail: String },
    /// The API's error envelope `{error, message, fields}`.
    #[error("{message}")]
    Api {
        status: u16,
        code: String,
        message: String,
        fields: serde_json::Value,
        /// Seconds to wait before trying again (`retry_after` of a 429,
        /// else its `Retry-After` header).
        retry_after: Option<f64>,
        /// The failed request's id (`request_id`, GEL-216); servers before
        /// v0.17 send none.
        request_id: Option<Thin>,
        /// Which limit a `429 rate_limited` hit (`scope`); only the hourly
        /// upload limit names one (GEL-227).
        scope: Option<LimitScope>,
        /// The server's mention limit a `422 too_many_mentions` names
        /// (`limit`, GEL-154).
        limit: Option<u16>,
        /// The `reason`, `until` and `contact` of the measure a `403
        /// banned` (GEL-118) or `403 account_disabled` (GEL-176) names,
        /// shown only to the account it is against; boxed as [`Thin`] is.
        measure: Option<Box<Measure>>,
    },
    #[error("{}", texts::error_decode(.0))]
    Decode(String),
}

/// The limit a `429 rate_limited` names in its `scope`; a scope this app
/// does not know reads as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitScope {
    /// `"uploads"`: the hourly upload limit.
    Uploads,
}

impl LimitScope {
    fn parse(value: &str) -> Option<Self> {
        (value == "uploads").then_some(Self::Uploads)
    }
}

impl ApiError {
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Api { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// The envelope's `error`, or the web's client-side codes `network`,
    /// `timeout` and `internal` (unknown or unreadable answers).
    pub fn code(&self) -> &str {
        match self {
            Self::Api { code, .. } if KNOWN_CODES.contains(&code.as_str()) => code,
            Self::Api { .. } | Self::Decode(_) => "internal",
            Self::Transport {
                fault: NetworkFault::TimedOut,
                ..
            } => "timeout",
            Self::Transport { .. } => "network",
        }
    }

    /// The reference of a server fault (`ApiError.reference`): the failed
    /// request's id, on a 5xx only.
    pub fn reference(&self) -> Option<&str> {
        match self {
            Self::Api {
                status, request_id, ..
            } if *status >= 500 => request_id
                .as_deref()
                .map(String::as_str)
                .filter(|id| !id.is_empty()),
            _ => None,
        }
    }

    /// How long a rate limit asks to wait, in seconds (`ApiError.retryAfter`).
    pub fn retry_after(&self) -> Option<f64> {
        match self {
            Self::Api { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    /// The limit a `429 rate_limited` names (`ApiError.scope`): the hourly
    /// upload limit, `None` for the others.
    pub fn scope(&self) -> Option<LimitScope> {
        match self {
            Self::Api { scope, .. } => *scope,
            _ => None,
        }
    }

    /// The mention limit a `too_many_mentions` names (`ApiError.limit`).
    pub fn limit(&self) -> Option<u16> {
        match self {
            Self::Api { limit, .. } => *limit,
            _ => None,
        }
    }

    /// Why the caller is banned, on a `banned` that names a reason.
    pub fn ban_reason(&self) -> Option<&str> {
        self.measure("banned")?.reason.as_deref()
    }

    /// The reason, end and contact of an `account_disabled` that names
    /// any of them (GEL-176).
    pub fn disabled(&self) -> Option<&Measure> {
        self.measure("account_disabled")
    }

    /// When the account of an `account_deactivated` is deleted unless
    /// this sign-in restores it (GEL-291); `None` for a deactivation
    /// without a deletion (GEL-287).
    pub fn deletion_due(&self) -> Option<crate::models::Timestamp> {
        self.measure("account_deactivated")?.until
    }

    fn measure(&self, of: &str) -> Option<&Measure> {
        match self {
            Self::Api { code, measure, .. } if code == of => measure.as_deref(),
            _ => None,
        }
    }

    /// What to tell the user: the server's own message where it names the
    /// person it is about (`group_member_refused`, GEL-311), else
    /// [`Self::text`].
    pub fn said(&self) -> &str {
        match self {
            Self::Api { code, message, .. }
                if code == "group_member_refused" && !message.trim().is_empty() =>
            {
                message
            }
            _ => self.text(),
        }
    }

    /// The per-field codes, e.g. `{"email": "invalid"}`.
    pub fn field(&self, name: &str) -> Option<&str> {
        match self {
            Self::Api { fields, .. } => fields.get(name).and_then(|v| v.as_str()),
            _ => None,
        }
    }

    /// The text the web shows for the code (`auth/rules.ts`
    /// `errorMessage`), in the interface's language; a request without an
    /// answer says which fault it met.
    pub fn text(&self) -> &'static str {
        match self.fault() {
            Some(fault) => fault.text(),
            None => error_message(self.code()),
        }
    }

    /// Why a request got no answer; `None` once the server answered.
    pub fn fault(&self) -> Option<NetworkFault> {
        match self {
            Self::Transport { fault, .. } => Some(*fault),
            _ => None,
        }
    }

    /// What the system said, for "Details" and the log; never part of
    /// [`Self::text`].
    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Transport { detail, .. } | Self::Decode(detail) => Some(detail),
            Self::Api { .. } => None,
        }
    }

    pub fn is_unauthenticated(&self) -> bool {
        self.code() == "unauthenticated"
    }

    /// `426 update_required`: the server no longer supports this app's
    /// version (the server's `client_version.rs`).
    pub fn is_update_required(&self) -> bool {
        self.code() == "update_required"
    }

    /// Whether the server may have applied the request although it did not
    /// say so: it ran out of time, the connection broke, or a gateway in
    /// front of the server answered for it (502, 504).
    pub fn outcome_unknown(&self) -> bool {
        matches!(self.code(), "timeout" | "network") || matches!(self.status(), Some(502 | 504))
    }

    /// The server hid or removed the thing (`not_found`/`forbidden`).
    pub fn is_gone(&self) -> bool {
        matches!(self.code(), "not_found" | "forbidden")
    }

    /// A request that got no answer, by its fault.
    pub fn network(fault: NetworkFault, detail: impl std::fmt::Display) -> Self {
        Self::Transport {
            fault,
            detail: detail.to_string(),
        }
    }

    /// A request the client gave up on after its time limit.
    pub fn timeout(detail: impl std::fmt::Display) -> Self {
        Self::network(NetworkFault::TimedOut, detail)
    }

    // Without the URL: a redirect's target can be a presigned link, a
    // credential that must not reach the error text or the log.
    fn from_reqwest(error: reqwest::Error) -> Self {
        let error = error.without_url();
        Self::network(NetworkFault::of(&error), network::detail(&error))
    }
}

const KNOWN_CODES: [&str; 81] = [
    "validation_failed",
    "bad_request",
    "unauthenticated",
    "invalid_credentials",
    "csrf_invalid",
    "insecure_transport",
    "forbidden",
    "permission_not_held",
    "not_found",
    "email_taken",
    "email_unverified",
    "token_invalid",
    "theme_conflict",
    "invite_invalid",
    "template_invalid",
    "banned",
    "rate_limited",
    "quota_exceeded",
    "upstream_unavailable",
    "upstream_quota",
    "internal",
    "network",
    "timeout",
    "oidc_unavailable",
    "oidc_email_unverified",
    "oidc_account_unverified",
    "identity_taken",
    "password_required",
    "reauth_required",
    "two_factor_on",
    "passkey_rejected",
    "last_sign_in_method",
    "passkey_limit",
    "oidc_wrong_origin",
    "session_changed",
    "invitation_required",
    "invitation_invalid",
    "account_disabled",
    "account_deactivated",
    "user_deactivated",
    "peer_deleted",
    "group_member_refused",
    "group_full",
    "server_blocked",
    "join_request_required",
    "join_request_declined",
    "join_requests_full",
    "already_member",
    "owns_servers",
    "export_pending",
    "dm_not_allowed",
    "message_request_pending",
    "message_request_limit",
    "already_friends",
    "friend_request_declined",
    "friend_requests_full",
    "blocked",
    "dm_closed",
    "blocks_full",
    "gif_favourites_full",
    "scheduled_full",
    "pins_full",
    "forum_pins_full",
    "post_closed",
    "forum_tags_full",
    "bookmarks_full",
    "events_full",
    "whiteboard_full",
    "bots_full",
    "webhooks_full",
    "update_required",
    "too_many_mentions",
    "name_blocked",
    "timed_out",
    "waiting_period",
    "joins_paused",
    "dms_paused",
    CHANNEL_FULL,
    RULES_NOT_ACCEPTED,
    "call_over",
    "call_unavailable",
];

/// The copy per error code, as web/src/auth/rules.ts (the auth catalog's
/// `error_<code>`).
pub fn error_message(code: &str) -> &'static str {
    match code {
        "validation_failed" => auth::error_validation_failed(),
        "unauthenticated" => auth::error_unauthenticated(),
        "invalid_credentials" => auth::error_invalid_credentials(),
        "csrf_invalid" => auth::error_csrf_invalid(),
        "insecure_transport" => auth::error_insecure_transport(),
        "forbidden" => auth::error_forbidden(),
        "not_found" => auth::error_not_found(),
        "email_taken" => auth::error_email_taken(),
        "email_unverified" => auth::error_email_unverified(),
        "token_invalid" => auth::error_token_invalid(),
        "theme_conflict" => auth::error_theme_conflict(),
        "invite_invalid" => auth::error_invite_invalid(),
        "template_invalid" => auth::error_template_invalid(),
        "banned" => auth::error_banned(),
        "rate_limited" => auth::error_rate_limited(),
        "quota_exceeded" => auth::error_quota_exceeded(),
        "upstream_unavailable" => auth::error_upstream_unavailable(),
        "upstream_quota" => auth::error_upstream_quota(),
        "network" => auth::error_network(),
        "timeout" => auth::error_timeout(),
        "oidc_unavailable" => auth::error_oidc_unavailable(),
        "oidc_email_unverified" => auth::error_oidc_email_unverified(),
        "oidc_account_unverified" => auth::error_oidc_account_unverified(),
        "identity_taken" => auth::error_identity_taken(),
        "password_required" => auth::error_password_required(),
        "reauth_required" => auth::error_reauth_required(),
        "two_factor_on" => auth::error_two_factor_on(),
        "passkey_rejected" => auth::error_passkey_rejected(),
        "last_sign_in_method" => auth::error_last_sign_in_method(),
        "passkey_limit" => auth::error_passkey_limit(),
        "oidc_wrong_origin" => auth::error_oidc_wrong_origin(),
        "session_changed" => auth::error_session_changed(),
        "invitation_required" => auth::error_invitation_required(),
        "invitation_invalid" => auth::error_invitation_invalid(),
        "account_disabled" => auth::error_account_disabled(),
        "account_deactivated" => auth::error_account_deactivated(),
        "user_deactivated" => auth::error_user_deactivated(),
        "peer_deleted" => auth::error_peer_deleted(),
        "group_member_refused" => auth::error_group_member_refused(),
        "group_full" => auth::error_group_full(),
        "server_blocked" => auth::error_server_blocked(),
        "timed_out" => auth::error_timed_out(),
        "waiting_period" => auth::error_waiting_period(),
        "joins_paused" => auth::error_joins_paused(),
        CHANNEL_FULL => auth::error_channel_full(),
        RULES_NOT_ACCEPTED => servers::rules_own(),
        "dms_paused" => auth::error_dms_paused(),
        "call_over" => auth::error_call_over(),
        "call_unavailable" => auth::error_call_unavailable(),
        "join_request_required" => auth::error_join_request_required(),
        "join_request_declined" => auth::error_join_request_declined(),
        "join_requests_full" => auth::error_join_requests_full(),
        "already_member" => auth::error_already_member(),
        "name_blocked" => auth::error_name_blocked(),
        "too_many_mentions" => auth::error_too_many_mentions_plain(),
        "dm_not_allowed" => auth::error_dm_not_allowed(),
        "message_request_pending" => auth::error_message_request_pending(),
        "message_request_limit" => auth::error_message_request_limit(),
        "already_friends" => auth::error_already_friends(),
        "friend_request_declined" => auth::error_friend_request_declined(),
        "friend_requests_full" => auth::error_friend_requests_full(),
        "blocked" => auth::error_blocked(),
        "dm_closed" => auth::error_dm_closed(),
        "blocks_full" => auth::error_blocks_full(),
        "gif_favourites_full" => auth::error_gif_favourites_full(),
        "scheduled_full" => gelabber_i18n::chat::error_scheduled_full(),
        "pins_full" => gelabber_i18n::chat::error_pins_full(),
        "forum_pins_full" => gelabber_i18n::forums::error_pins_full(),
        "post_closed" => gelabber_i18n::forums::error_post_closed(),
        "forum_tags_full" => gelabber_i18n::forums::error_tags_full(),
        "bookmarks_full" => gelabber_i18n::chat::error_bookmarks_full(),
        "events_full" => gelabber_i18n::servers::error_events_full(),
        "whiteboard_full" => gelabber_i18n::whiteboard::full(),
        "bots_full" => gelabber_i18n::server_settings::bots_full(),
        "webhooks_full" => gelabber_i18n::server_settings::webhooks_full(),
        "update_required" => auth::error_update_required(),
        "owns_servers" => auth::error_owns_servers(),
        "export_pending" => auth::error_export_pending(),
        "role_hierarchy" => auth::error_role_hierarchy(),
        "permission_not_held" => auth::error_permission_not_held(),
        "own_manage_server" => auth::error_own_manage_server(),
        "administrator_owner_only" => auth::error_administrator_owner_only(),
        _ => auth::error_internal(),
    }
}

type Hook = Arc<dyn Fn() + Send + Sync>;

/// The session cookie's value in a `Cookie` header.
pub(crate) fn session_in(cookies: Option<&str>) -> Option<&str> {
    cookies?
        .split("; ")
        .find_map(|kv| kv.strip_prefix("gelabber_session="))
        .filter(|v| !v.is_empty())
}

/// What a download is for; each kind has its own byte cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Download {
    /// Avatars, icons, banners, picture attachments, GIFs.
    Image,
    /// A text attachment shown inline (`TEXT_PREVIEW_MAX`).
    Text,
    /// Any attachment saved to disk.
    File,
    /// The data export, streamed to disk ([`Http::download_to`]): no cap.
    Archive,
}

impl Download {
    pub const fn max_bytes(self) -> usize {
        match self {
            // An attachment's limit without the operator's setting.
            Self::Image => 25 * 1024 * 1024,
            // The largest attachment any server allows (GEL-614).
            Self::File => crate::AttachmentLimits::FILE_CEILING as usize,
            Self::Text => 100 * 1024,
            Self::Archive => usize::MAX,
        }
    }
}

/// How far a download to disk is: the bytes written, and how many there
/// are where the server said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
}

impl Progress {
    /// The share written, 0 to 100; `None` without a known total.
    pub fn percent(self) -> Option<u8> {
        let total = self.total.filter(|&t| t > 0)?;
        Some((self.done.min(total) * 100 / total) as u8)
    }
}

/// The start of a resource ([`Http::first_bytes`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub bytes: Vec<u8>,
    /// How long the whole resource is.
    pub length: u64,
}

#[derive(Clone)]
pub struct Http {
    base: url::Url,
    /// Asks for compressed answers; a file goes through [`Http::file`].
    client: reqwest::Client,
    /// Without cookies: presigned uploads go to another origin (MinIO).
    plain: reqwest::Client,
    /// Downloads from other origins: no cookies, no redirects.
    foreign: reqwest::Client,
    jar: Arc<reqwest::cookie::Jar>,
    csrf: Arc<RwLock<Option<String>>>,
    /// Server clock minus local clock in ms, from each `Date` header.
    clock_offset: Arc<AtomicI64>,
    unauthenticated: Arc<RwLock<Option<Hook>>>,
    /// The version the server named last (`server_version`, the `ok`
    /// frame's `v`); `None` from servers before v0.15.
    server_version: Arc<RwLock<Option<String>>>,
    update_required: Arc<RwLock<Option<Hook>>>,
    /// A sign-out the server has not confirmed yet; see [`Http::sign_out`].
    held: Arc<RwLock<Option<HeldSignOut>>>,
    /// Sign-outs sent with their own session on their way; see `Cookies`.
    signing_out: Arc<AtomicUsize>,
}

#[derive(Clone)]
struct HeldSignOut {
    cookie: String,
}

/// `User-Agent` of every request: the version and the system this build is
/// for, so the account's device list names it (the server's `auth/device.rs`
/// reads `Gelabber-Desktop/<version> (<os>)` with `linux`, `windows` or
/// `macos`).
#[cfg(target_os = "windows")]
pub const USER_AGENT: &str = concat!("Gelabber-Desktop/", env!("CARGO_PKG_VERSION"), " (windows)");
#[cfg(target_os = "macos")]
pub const USER_AGENT: &str = concat!("Gelabber-Desktop/", env!("CARGO_PKG_VERSION"), " (macos)");
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub const USER_AGENT: &str = concat!("Gelabber-Desktop/", env!("CARGO_PKG_VERSION"), " (linux)");

/// `Accept-Language` for the interface's language right now.
fn accept_language() -> &'static str {
    match gelabber_i18n::get() {
        gelabber_i18n::Locale::De => "de-DE,de;q=0.9",
        gelabber_i18n::Locale::En => "en-GB,en;q=0.9",
    }
}

/// The client's cookies: the jar, except that the answer to a sign-out
/// sent with its own session does not clear the session cookie, while one
/// is on its way (`signing_out`). `sign_out` takes the session out of the
/// jar before it sends, and the answer can come after another account
/// signed in, whose cookie the clear would end on this client (GEL-482).
/// Any other sign-out, such as [`Http::logout`], leaves the clearing to the
/// server's answer (GEL-485).
struct Cookies {
    jar: Arc<reqwest::cookie::Jar>,
    signing_out: Arc<AtomicUsize>,
}

impl reqwest::cookie::CookieStore for Cookies {
    fn set_cookies(
        &self,
        cookie_headers: &mut dyn Iterator<Item = &header::HeaderValue>,
        url: &url::Url,
    ) {
        let path = url.path();
        let sign_out =
            self.signing_out.load(Ordering::Acquire) > 0 && path.ends_with("/api/auth/logout");
        let mut kept = cookie_headers
            .filter(|value| !(sign_out && value.as_bytes().starts_with(b"gelabber_session=")));
        self.jar.set_cookies(&mut kept, url);
    }

    fn cookies(&self, url: &url::Url) -> Option<header::HeaderValue> {
        self.jar.cookies(url)
    }
}

impl Http {
    pub fn new(server: &str) -> Result<Self, ApiError> {
        let base =
            url::Url::parse(server).map_err(|e| ApiError::network(NetworkFault::Unreachable, e))?;
        let jar = Arc::new(reqwest::cookie::Jar::default());
        let signing_out = Arc::new(AtomicUsize::new(0));
        let mut headers = header::HeaderMap::new();
        headers.insert(
            header::ACCEPT,
            header::HeaderValue::from_static("application/json"),
        );
        // A v0.32 server leaves forums out without it (remove in v0.34).
        headers.insert(
            "x-gelabber-knows",
            header::HeaderValue::from_static("forums"),
        );
        let user_agent = USER_AGENT;
        let client = reqwest::Client::builder()
            .cookie_provider(Arc::new(Cookies {
                jar: jar.clone(),
                signing_out: signing_out.clone(),
            }))
            .default_headers(headers)
            .user_agent(user_agent)
            .timeout(REQUEST_TIMEOUT)
            .gzip(true)
            .build()
            .map_err(|e| ApiError::network(NetworkFault::Unreachable, e))?;
        let plain = reqwest::Client::builder()
            .user_agent(user_agent)
            .timeout(UPLOAD_TIMEOUT)
            .no_gzip()
            .build()
            .map_err(|e| ApiError::network(NetworkFault::Unreachable, e))?;
        let foreign = reqwest::Client::builder()
            .user_agent(user_agent)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(UPLOAD_TIMEOUT)
            .no_gzip()
            .build()
            .map_err(|e| ApiError::network(NetworkFault::Unreachable, e))?;
        Ok(Self {
            base,
            client,
            plain,
            foreign,
            jar,
            csrf: Arc::new(RwLock::new(None)),
            clock_offset: Arc::new(AtomicI64::new(0)),
            unauthenticated: Arc::new(RwLock::new(None)),
            server_version: Arc::new(RwLock::new(None)),
            update_required: Arc::new(RwLock::new(None)),
            held: Arc::new(RwLock::new(None)),
            signing_out,
        })
    }

    pub fn base(&self) -> &url::Url {
        &self.base
    }

    /// Absolute URL for a server path such as `/api/avatars/…` or `/images/…`.
    pub fn url(&self, path: &str) -> String {
        self.base
            .join(path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| path.to_owned())
    }

    pub fn reqwest(&self) -> &reqwest::Client {
        &self.client
    }

    /// The gateway URL: `ws(s)://<host>/ws` on the same origin.
    pub fn ws_url(&self, path: &str) -> String {
        let mut url = self.base.join(path).unwrap_or_else(|_| self.base.clone());
        let scheme = if self.base.scheme() == "https" {
            "wss"
        } else {
            "ws"
        };
        let _ = url.set_scheme(scheme);
        url.to_string()
    }

    /// The `Cookie` header the jar would send to the origin, for the
    /// gateway upgrade.
    pub fn cookie_header(&self) -> Option<String> {
        self.jar
            .cookies(&self.base)
            .and_then(|v| v.to_str().ok().map(str::to_owned))
    }

    /// The session cookie's value, so the desktop app can keep the sign-in
    /// across restarts.
    pub fn session_cookie(&self) -> Option<String> {
        session_in(self.cookie_header().as_deref()).map(str::to_owned)
    }

    /// The `Cookie` header for a request to `url`, read from the jar once
    /// and sent as it is (the jar is then not read again on the way), so
    /// the session a 401 answers is known; `session` is one no longer in
    /// the jar (an unconfirmed sign-out).
    fn cookies_for(&self, url: &str, session: Option<&str>) -> Option<String> {
        let jar = url::Url::parse(url)
            .ok()
            .and_then(|url| self.jar.cookies(&url))
            .and_then(|v| v.to_str().ok().map(str::to_owned));
        let Some(session) = session else { return jar };
        // A Cookie header of our own replaces the jar's: its other cookies
        // and `session`, never a session the jar took since, which the
        // server would read first (GEL-482).
        let mut cookies: Vec<String> = jar
            .iter()
            .flat_map(|jar| jar.split("; "))
            .filter(|kv| !kv.starts_with("gelabber_session="))
            .map(str::to_owned)
            .collect();
        cookies.push(format!("gelabber_session={session}"));
        Some(cookies.join("; "))
    }

    /// Puts a remembered session cookie back before the first request.
    pub fn restore_session_cookie(&self, value: &str) {
        let token = |c: char| c.is_ascii_graphic() && !matches!(c, ';' | ',' | '"' | '\\');
        if value.is_empty() || !value.chars().all(token) {
            return;
        }
        let secure = if self.base.scheme() == "https" {
            "; Secure"
        } else {
            ""
        };
        self.jar.add_cookie_str(
            &format!("gelabber_session={value}; Path=/; HttpOnly{secure}"), // i18n-ok
            &self.base,
        );
    }

    /// Takes the session cookie out of the jar; the server is not told.
    pub fn clear_session_cookie(&self) {
        self.jar
            .add_cookie_str("gelabber_session=; Path=/; Max-Age=0", &self.base); // i18n-ok
    }

    /// Whether the jar holds a session cookie (not whether it is valid).
    pub fn has_session_cookie(&self) -> bool {
        self.cookie_header()
            .is_some_and(|c| c.split("; ").any(|kv| kv.starts_with("gelabber_session=")))
    }

    pub fn csrf_token(&self) -> Option<String> {
        self.csrf.read().clone()
    }

    /// The server's clock, from the last `Date` header (second precision).
    pub fn server_now(&self) -> chrono::DateTime<chrono::Utc> {
        chrono::Utc::now()
            + chrono::Duration::milliseconds(self.clock_offset.load(Ordering::Relaxed))
    }

    /// Called when a request answers `401 unauthenticated`.
    pub fn set_unauthenticated_hook(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        *self.unauthenticated.write() = Some(hook);
    }

    /// Runs the hook of [`Self::set_unauthenticated_hook`] for a 401 to a
    /// request sent with the session cookie `sent` (also one that did not
    /// come over REST, e.g. on the gateway upgrade). Only while that is
    /// still the jar's session: a request sent before a sign-out, or
    /// without a cookie meanwhile, says nothing about a session signed in
    /// since (GEL-422).
    pub(crate) fn report_unauthenticated(&self, sent: Option<&str>) {
        if sent != self.session_cookie().as_deref() {
            tracing::debug!("401 for an earlier session ignored");
            return;
        }
        let hook = self.unauthenticated.read().clone();
        if let Some(hook) = hook {
            hook();
        }
    }

    /// Called when the server answers `426 update_required`, on REST or on
    /// the gateway upgrade.
    pub fn set_update_required_hook(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        *self.update_required.write() = Some(hook);
    }

    /// Runs the hook of [`Self::set_update_required_hook`].
    pub(crate) fn report_update_required(&self) {
        let hook = self.update_required.read().clone();
        if let Some(hook) = hook {
            hook();
        }
    }

    /// The refusal, after the hook of [`Self::set_update_required_hook`]
    /// ran for an `update_required`.
    fn refused(&self, error: ApiError) -> ApiError {
        if error.is_update_required() {
            self.report_update_required();
        }
        error
    }

    pub async fn request<B: Serialize, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<T, ApiError> {
        let body = match body {
            Some(body) => Some(Body::Json(
                serde_json::to_vec(body).map_err(|e| ApiError::Decode(e.to_string()))?,
            )),
            None => None,
        };
        let bytes = self.execute(method, path, body).await?;
        decode(path, &bytes)
    }

    /// Sends one request under `/api`, adds the CSRF header to writes and
    /// retries once after `403 csrf_invalid` with a fresh token, as the web.
    async fn execute(
        &self,
        method: Method,
        path: &str,
        body: Option<Body>,
    ) -> Result<Vec<u8>, ApiError> {
        self.execute_as(method, path, body, None).await
    }

    /// [`Self::execute`] with a session cookie that is no longer in the jar.
    async fn execute_as(
        &self,
        method: Method,
        path: &str,
        body: Option<Body>,
        session: Option<&str>,
    ) -> Result<Vec<u8>, ApiError> {
        self.execute_keeping(method, path, body, session, None, &mut None)
            .await
    }

    /// [`Self::execute_as`]; the body of a refusal also lands in `refusal`,
    /// for codes that carry more than the envelope (`owns_servers`).
    /// `timeout` replaces [`REQUEST_TIMEOUT`] for this one request.
    async fn execute_keeping(
        &self,
        method: Method,
        path: &str,
        body: Option<Body>,
        session: Option<&str>,
        timeout: Option<Duration>,
        refusal: &mut Option<Vec<u8>>,
    ) -> Result<Vec<u8>, ApiError> {
        let write = method != Method::GET && method != Method::HEAD;
        if write && self.csrf.read().is_none() {
            self.refresh_csrf().await?;
        }
        let mut retried = false;
        loop {
            let url = self.url(&format!("/api{path}"));
            let cookies = self.cookies_for(&url, session);
            let mut req = self.client.request(method.clone(), url);
            if write && let Some(token) = self.csrf.read().clone() {
                req = req.header("X-CSRF-Token", token);
            }
            if let Some(timeout) = timeout {
                req = req.timeout(timeout);
            }
            // The interface's language, as the browser sends its own: Klipy
            // picks the GIF locale from it.
            req = req.header(header::ACCEPT_LANGUAGE, accept_language());
            if let Some(cookies) = &cookies {
                req = req.header(header::COOKIE, cookies.as_str());
            }
            match &body {
                Some(Body::Json(json)) => {
                    req = req
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(json.clone());
                }
                Some(Body::Raw { content_type, data }) => {
                    req = req
                        .header(header::CONTENT_TYPE, content_type.as_str())
                        .body(data.clone());
                }
                None => {}
            }
            let res = req.send().await.map_err(ApiError::from_reqwest)?;
            self.track_clock(&res);
            let status = res.status();
            let wait = retry_after_header(res.headers());
            let bytes = read_answer(res).await?;
            if status.is_success() {
                self.remember_csrf(&bytes);
                return Ok(bytes);
            }
            let error = self.refused(envelope(status, &bytes, wait));
            if write && !retried && error.code() == "csrf_invalid" {
                retried = true;
                self.refresh_csrf().await?;
                continue;
            }
            if error.is_unauthenticated() {
                self.report_unauthenticated(session_in(cookies.as_deref()));
            }
            *refusal = Some(bytes);
            return Err(error);
        }
    }

    /// [`Self::send`], and a refusal comes with its whole body, as the
    /// web's `ApiError.body` (the servers of `409 owns_servers`).
    pub async fn send_keeping_refusal<B: Serialize, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
    ) -> Result<T, Box<(ApiError, serde_json::Value)>> {
        let json = serde_json::to_vec(body)
            .map_err(|e| Box::new((ApiError::Decode(e.to_string()), serde_json::Value::Null)))?;
        let mut refusal = None;
        let answer = self
            .execute_keeping(
                method,
                path,
                Some(Body::Json(json)),
                None,
                None,
                &mut refusal,
            )
            .await;
        let bytes = answer.map_err(|error| {
            let body = refusal
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or(serde_json::Value::Null);
            Box::new((error, body))
        })?;
        decode(path, &bytes).map_err(|e| Box::new((e, serde_json::Value::Null)))
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        self.request::<(), T>(Method::GET, path, None).await
    }

    pub async fn send<B: Serialize, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        self.request(method, path, Some(body)).await
    }

    /// A write without a body (leave, join, logout, deletes, …).
    pub async fn send_empty<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
    ) -> Result<T, ApiError> {
        self.request::<(), T>(method, path, None).await
    }

    /// Raw bytes as the body (avatar, banner, server icon).
    pub async fn send_bytes<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<T, ApiError> {
        let body = Body::Raw {
            content_type: content_type.to_owned(),
            data,
        };
        let bytes = self.execute(method, path, Some(body)).await?;
        decode(path, &bytes)
    }

    /// [`Self::send_bytes`] with `timeout` instead of [`REQUEST_TIMEOUT`]:
    /// images of several megabytes need [`UPLOAD_TIMEOUT`] on a slow line.
    pub async fn send_bytes_within<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        content_type: &str,
        data: Vec<u8>,
        timeout: Duration,
    ) -> Result<T, ApiError> {
        let body = Body::Raw {
            content_type: content_type.to_owned(),
            data,
        };
        let bytes = self
            .execute_keeping(method, path, Some(body), None, Some(timeout), &mut None)
            .await?;
        decode(path, &bytes)
    }

    /// PUT of attachment bytes to a presigned URL with exactly the headers
    /// the presign answer listed. Absolute URLs (MinIO) go without cookies;
    /// the relative proxy URL goes with the session. `progress` hears how
    /// many bytes were handed to the connection, piece by piece.
    pub async fn put_upload(
        &self,
        upload_url: &str,
        headers: &std::collections::BTreeMap<String, String>,
        data: Arc<Vec<u8>>,
        mut progress: impl FnMut(usize) + Send + 'static,
    ) -> Result<(), ApiError> {
        let same_origin = upload_url.starts_with('/');
        let client = if same_origin {
            &self.client
        } else {
            &self.plain
        };
        let target = if same_origin {
            self.url(upload_url)
        } else {
            upload_url.to_owned()
        };
        let size = data.len();
        // A body in pieces goes out chunked unless its length is named, and
        // storage refuses a chunked one under a signed URL.
        let mut req = client
            .put(target)
            .timeout(upload_timeout(size))
            .header(header::CONTENT_LENGTH, size);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("content-length") {
                req = req.header(name.as_str(), value.as_str());
            }
        }
        let pieces = (0..size).step_by(UPLOAD_CHUNK).map(move |start| {
            let end = (start + UPLOAD_CHUNK).min(size);
            progress(end);
            Ok::<_, std::convert::Infallible>(data[start..end].to_vec())
        });
        let res = req
            .body(reqwest::Body::wrap_stream(futures_util::stream::iter(
                pieces,
            )))
            .send()
            .await
            .map_err(ApiError::from_reqwest)?;
        if res.status().is_success() {
            Ok(())
        } else {
            Err(ApiError::Api {
                status: res.status().as_u16(),
                code: "upload_failed".into(),
                message: texts::error_upload_failed().into(),
                fields: serde_json::Value::Null,
                retry_after: None,
                request_id: None,
                scope: None,
                limit: None,
                measure: None,
            })
        }
    }

    /// GET /auth/session; keeps its CSRF token for later writes.
    pub async fn session(&self) -> Result<serde_json::Value, ApiError> {
        let res = self
            .client
            .get(self.url("/api/auth/session"))
            .send()
            .await
            .map_err(ApiError::from_reqwest)?;
        self.track_clock(&res);
        let status = res.status();
        let bytes = read_answer(res).await?;
        if !status.is_success() {
            return Err(self.refused(envelope(status, &bytes, None)));
        }
        let session: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|e| ApiError::Decode(format!("/auth/session: {e}")))?;
        if let Some(token) = session.get("csrf_token").and_then(|t| t.as_str()) {
            *self.csrf.write() = Some(token.to_owned());
        }
        self.note_server(&session);
        Ok(session)
    }

    /// Signs out on the server. The session cookie leaves the jar at once
    /// (so it is not kept across a restart either) and stays in memory only
    /// until the server confirms; until then a retry sends it again.
    pub async fn sign_out(&self) -> Result<CsrfResponse, ApiError> {
        let held = {
            let mut held = self.held.write();
            if let Some(cookie) = self.session_cookie() {
                self.clear_session_cookie();
                *held = Some(HeldSignOut { cookie });
            }
            held.clone()
        };
        let path = "/auth/logout";
        let cookie = held.as_ref().map(|h| h.cookie.as_str());
        /// Counts the sign-out as on its way until it ends, however it ends.
        struct OnItsWay<'a>(&'a AtomicUsize);
        impl Drop for OnItsWay<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::AcqRel);
            }
        }
        let on_its_way = cookie.map(|_| {
            self.signing_out.fetch_add(1, Ordering::AcqRel);
            OnItsWay(&self.signing_out)
        });
        let bytes = self.execute_as(Method::POST, path, None, cookie).await;
        drop(on_its_way);
        let bytes = bytes?;
        let mut current = self.held.write();
        if current.as_ref().map(|h| &h.cookie) == held.as_ref().map(|h| &h.cookie) {
            *current = None;
        }
        drop(current);
        decode(path, &bytes)
    }

    /// A new sign-in: an old unconfirmed sign-out is not retried with it.
    pub fn forget_sign_out(&self) {
        *self.held.write() = None;
    }

    async fn refresh_csrf(&self) -> Result<(), ApiError> {
        self.session().await.map(|_| ())
    }

    /// `restore`: sign in a deactivated account and so restore it
    /// (GEL-287); without it such an account answers `account_deactivated`.
    pub async fn login(
        &self,
        email: &str,
        password: &str,
        restore: Restore,
    ) -> Result<SignIn, ApiError> {
        self.sign_in_with_password(email, password, true, restore)
            .await
    }

    /// [`Self::login`] that only asks whether the address is confirmed by
    /// now: an unconfirmed account answers `email_unverified` without
    /// mailing another link.
    pub async fn login_if_confirmed(
        &self,
        email: &str,
        password: &str,
    ) -> Result<SignIn, ApiError> {
        self.sign_in_with_password(email, password, false, Restore::No)
            .await
    }

    async fn sign_in_with_password(
        &self,
        email: &str,
        password: &str,
        resend_confirmation: bool,
        restore: Restore,
    ) -> Result<SignIn, ApiError> {
        self.refresh_csrf().await?;
        let body = serde_json::json!({
            "email": email,
            "password": password,
            "resend_confirmation": resend_confirmation,
        });
        self.post_sign_in("/auth/login", body, restore)
            .await
            .map(|(signed_in, _)| signed_in)
    }

    /// Posts `body` to a route that signs in, and how far that got, with
    /// the route's whole answer.
    pub async fn post_sign_in(
        &self,
        path: &str,
        mut body: serde_json::Value,
        restore: Restore,
    ) -> Result<(SignIn, serde_json::Value), ApiError> {
        if restore == Restore::Yes {
            body["restore"] = true.into();
        }
        let answer: serde_json::Value = self.send(Method::POST, path, &body).await?;
        if answer["mfa_required"] == true {
            let ticket = serde_json::from_value(answer["ticket"].clone())
                .map_err(|e| ApiError::Decode(format!("{path}: {e}")))?;
            return Ok((SignIn::CodeRequired(ticket), answer));
        }
        // A new session has a new CSRF token.
        Ok((SignIn::Session(self.session().await?), answer))
    }

    /// A GET of a file of the own origin, uncompressed: a compressed answer
    /// has no length for the progress and the caps, and a range of it is
    /// not a range of the file.
    fn file(&self, url: String) -> reqwest::RequestBuilder {
        self.client
            .get(url)
            .header(header::ACCEPT_ENCODING, "identity")
    }

    /// Raw bytes of a resource (avatars, attachments, images), at most
    /// `kind`'s cap. Another origin (a member's avatar URL, a GIF CDN) gets
    /// neither the session cookie nor a redirect followed.
    pub async fn bytes(&self, path_or_url: &str, kind: Download) -> Result<Vec<u8>, ApiError> {
        let absolute = path_or_url.starts_with("http://") || path_or_url.starts_with("https://");
        let url = if absolute {
            path_or_url.to_owned()
        } else {
            self.url(path_or_url)
        };
        let same_origin = url::Url::parse(&url).is_ok_and(|u| u.origin() == self.base.origin());
        let request = if same_origin {
            self.file(url)
        } else {
            self.foreign.get(url)
        };
        // Attachments can be large (up to 1 GiB, GEL-614): as in
        // `download_to`, the whole may take long, a pause may not.
        let request = request.timeout(DOWNLOAD_TOTAL).send();
        let mut res = tokio::time::timeout(DOWNLOAD_IDLE, request)
            .await
            .map_err(ApiError::timeout)?
            .map_err(ApiError::from_reqwest)?;
        let status = res.status();
        let max = kind.max_bytes();
        let too_large = || ApiError::Decode(texts::error_too_large(max));
        if res.content_length().is_some_and(|n| n > max as u64) {
            return Err(too_large());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = next_chunk(&mut res).await? {
            if bytes.len() + chunk.len() > max {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            return Err(self.refused(envelope(status, &bytes, None)));
        }
        Ok(bytes)
    }

    /// The first `max` bytes of a resource of the own origin, such as the
    /// start of a video for its first picture, asked for with a range
    /// request, which a redirect to the object store keeps. A server that
    /// answers with the whole resource is read no further than `max`.
    pub async fn first_bytes(&self, path: &str, max: u64) -> Result<Start, ApiError> {
        let url = self.url(path);
        let cookies = self.cookies_for(&url, None);
        let last = max.saturating_sub(1);
        let mut req = self
            .file(url)
            .header(header::RANGE, format!("bytes=0-{last}"))
            .timeout(DOWNLOAD_TOTAL);
        if let Some(cookies) = &cookies {
            req = req.header(header::COOKIE, cookies.as_str());
        }
        let mut res = tokio::time::timeout(DOWNLOAD_IDLE, req.send())
            .await
            .map_err(ApiError::timeout)?
            .map_err(ApiError::from_reqwest)?;
        let status = res.status();
        // "bytes 0-1023/4096" of a part, else the length of the whole.
        let whole = match status {
            StatusCode::PARTIAL_CONTENT => res
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.rsplit_once('/'))
                .and_then(|(_, total)| total.trim().parse().ok()),
            _ => res.content_length(),
        };
        let mut bytes = Vec::new();
        while let Some(chunk) = next_chunk(&mut res).await? {
            let room = usize::try_from(max).unwrap_or(usize::MAX) - bytes.len();
            bytes.extend_from_slice(&chunk[..chunk.len().min(room)]);
            if bytes.len() as u64 >= max {
                break;
            }
        }
        if !status.is_success() {
            let error = self.refused(envelope(status, &bytes, None));
            if error.is_unauthenticated() {
                self.report_unauthenticated(session_in(cookies.as_deref()));
            }
            return Err(error);
        }
        let length = whole.unwrap_or(bytes.len() as u64).max(bytes.len() as u64);
        Ok(Start { bytes, length })
    }

    /// Streams a resource of the own origin (the data export, an
    /// attachment) into the file `target`, at most `kind`'s cap, without
    /// holding it in memory as [`Self::bytes`] would; `progress` hears of
    /// each piece written. A redirect to the object store is followed. The
    /// bytes go to a hidden partial file next to `target` first and replace
    /// `target` only when complete, so a failed or dropped download leaves
    /// no half file and keeps one that was there. Returns the number of
    /// bytes written.
    pub async fn download_to(
        &self,
        path: &str,
        target: &std::path::Path,
        kind: Download,
        mut progress: impl FnMut(Progress),
    ) -> Result<u64, DownloadError> {
        use tokio::io::AsyncWriteExt;

        let url = self.url(path);
        let cookies = self.cookies_for(&url, None);
        let mut req = self
            .file(url)
            // Large files: no limit on the whole, only on silence.
            .timeout(DOWNLOAD_TOTAL);
        if let Some(cookies) = &cookies {
            req = req.header(header::COOKIE, cookies.as_str());
        }
        let mut res = req.send().await.map_err(ApiError::from_reqwest)?;
        self.track_clock(&res);
        let status = res.status();
        if !status.is_success() {
            let wait = retry_after_header(res.headers());
            let mut body = Vec::new();
            while let Some(chunk) = next_chunk(&mut res).await? {
                if body.len() + chunk.len() > ERROR_BODY_MAX {
                    break;
                }
                body.extend_from_slice(&chunk);
            }
            let error = self.refused(envelope(status, &body, wait));
            if error.is_unauthenticated() {
                self.report_unauthenticated(session_in(cookies.as_deref()));
            }
            return Err(error.into());
        }
        let max = kind.max_bytes() as u64;
        let too_large =
            || DownloadError::Api(ApiError::Decode(texts::error_too_large(max as usize)));
        let total = res.content_length();
        if total.is_some_and(|n| n > max) {
            return Err(too_large());
        }
        let io = |e: std::io::Error| DownloadError::File(e.to_string());
        let part = Partial::next_to(target);
        let mut file = tokio::fs::File::create(&part.0).await.map_err(io)?;
        let mut done = 0u64;
        while let Some(chunk) = next_chunk(&mut res).await? {
            done += chunk.len() as u64;
            if done > max {
                return Err(too_large());
            }
            file.write_all(&chunk).await.map_err(io)?;
            progress(Progress { done, total });
        }
        file.flush().await.map_err(io)?;
        file.sync_all().await.map_err(io)?;
        drop(file);
        tokio::fs::rename(&part.0, target).await.map_err(io)?;
        part.kept();
        Ok(done)
    }

    /// Any successful body with a `csrf_token` string replaces the token
    /// (web `rememberCsrf`): sign-in and sign-out rotate it.
    fn remember_csrf(&self, bytes: &[u8]) {
        if !bytes.windows(10).any(|w| w == b"csrf_token") {
            return;
        }
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
            return;
        };
        if let Some(token) = value.get("csrf_token").and_then(|t| t.as_str())
            && !token.is_empty()
        {
            *self.csrf.write() = Some(token.to_owned());
        }
        self.note_server(&value);
    }

    /// Session answers name the server's version (GEL-283).
    fn note_server(&self, answer: &serde_json::Value) {
        if let Some(version) = answer.get("server_version").and_then(|v| v.as_str()) {
            self.note_server_version(version);
        }
    }

    /// The version the server named last; `None` before it named one.
    pub fn server_version(&self) -> Option<String> {
        self.server_version.read().clone()
    }

    pub fn note_server_version(&self, version: &str) {
        if version.trim().is_empty() {
            return;
        }
        let mut current = self.server_version.write();
        if current.as_deref() != Some(version) {
            *current = Some(version.to_owned());
        }
    }

    fn track_clock(&self, res: &reqwest::Response) {
        let Some(date) = res
            .headers()
            .get(header::DATE)
            .and_then(|v| v.to_str().ok())
        else {
            return;
        };
        if let Ok(server) = chrono::DateTime::parse_from_rfc2822(date) {
            let offset = server.timestamp_millis() - chrono::Utc::now().timestamp_millis();
            self.clock_offset.store(offset, Ordering::Relaxed);
        }
    }
}

/// Why [`Http::download_to`] failed: the server or the connection, or the
/// file on this device (no right to write, a full disk), which the UI
/// words as a file not saved rather than as a network failure.
#[derive(Debug, thiserror::Error, Clone)]
pub enum DownloadError {
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error("{0}")]
    File(String),
}

/// The partial file of a [`Http::download_to`], removed when dropped before
/// it became the target: on an error and when the download's future is
/// dropped. Hidden (a leading dot) and numbered, so two downloads to one
/// target never share one.
struct Partial(std::path::PathBuf);

impl Partial {
    fn next_to(target: &std::path::Path) -> Self {
        static PARTIALS: AtomicUsize = AtomicUsize::new(0);
        let n = PARTIALS.fetch_add(1, Ordering::Relaxed);
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        Self(target.with_file_name(format!(".{name}.{}-{n}.part", std::process::id())))
    }

    /// Renamed to the target: nothing left to remove.
    fn kept(mut self) {
        self.0 = std::path::PathBuf::new();
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

/// [`Http::download_to`] and [`Http::bytes`]: the whole may take long, a
/// pause may not.
const DOWNLOAD_TOTAL: Duration = Duration::from_secs(24 * 60 * 60);
/// The longest wait for an answer's head or its next bytes.
const DOWNLOAD_IDLE: Duration = UPLOAD_TIMEOUT;
/// The most of an error answer read for its envelope.
const ERROR_BODY_MAX: usize = 64 * 1024;

/// The next piece of a streamed body, or a timeout after
/// [`DOWNLOAD_IDLE`] without one.
async fn next_chunk(
    res: &mut reqwest::Response,
) -> Result<Option<impl std::ops::Deref<Target = [u8]> + use<>>, ApiError> {
    match tokio::time::timeout(DOWNLOAD_IDLE, res.chunk()).await {
        Ok(chunk) => chunk.map_err(ApiError::from_reqwest),
        Err(elapsed) => Err(ApiError::timeout(elapsed)),
    }
}

/// The most of an API answer read, counted once decompressed, so that a
/// small compressed one cannot fill the memory. The detail of a server with
/// 10,000 members and 300 channels is 6 MB.
const ANSWER_MAX: usize = 128 * 1024 * 1024;

/// The whole body of an API answer, at most [`ANSWER_MAX`].
pub(crate) async fn read_answer(mut res: reqwest::Response) -> Result<Vec<u8>, ApiError> {
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(ApiError::from_reqwest)? {
        if bytes.len() + chunk.len() > ANSWER_MAX {
            return Err(ApiError::Decode(texts::error_too_large(ANSWER_MAX)));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

enum Body {
    Json(Vec<u8>),
    Raw { content_type: String, data: Vec<u8> },
}

fn decode<T: DeserializeOwned>(path: &str, bytes: &[u8]) -> Result<T, ApiError> {
    let bytes = if bytes.is_empty() {
        &b"null"[..]
    } else {
        bytes
    };
    serde_json::from_slice(bytes).map_err(|e| ApiError::Decode(format!("{path}: {e}")))
}

/// `Retry-After` in seconds; an HTTP date counts from now.
fn retry_after_header(headers: &header::HeaderMap) -> Option<f64> {
    let value = headers.get(header::RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(seconds) = value.parse::<f64>() {
        return (seconds.is_finite() && seconds >= 0.0).then_some(seconds);
    }
    let at = chrono::DateTime::parse_from_rfc2822(value).ok()?;
    let wait = (at.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_milliseconds();
    Some((wait.max(0) as f64) / 1000.0)
}

fn envelope(status: StatusCode, bytes: &[u8], header_wait: Option<f64>) -> ApiError {
    let value: serde_json::Value = serde_json::from_slice(bytes).unwrap_or(serde_json::Value::Null);
    // The body's number first, as the web reads it (api/client.ts).
    let retry_after = value
        .get("retry_after")
        .and_then(serde_json::Value::as_f64)
        .or(header_wait);
    let text = |key: &str| value.get(key).and_then(|v| v.as_str());
    ApiError::Api {
        retry_after,
        status: status.as_u16(),
        code: match (text("error"), text("reason")) {
            // What keeps someone out of a voice channel reads as a code of
            // its own here.
            (Some("forbidden"), Some(CHANNEL_FULL)) => CHANNEL_FULL,
            (Some("forbidden"), Some(RULES_NOT_ACCEPTED)) => RULES_NOT_ACCEPTED,
            (code, _) => code.unwrap_or(""),
        }
        .to_owned(),
        message: value
            .get("message")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| texts::error_status(status.as_u16())),
        fields: value
            .get("fields")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
        request_id: value
            .get("request_id")
            .and_then(|v| v.as_str())
            .map(|id| Box::new(id.to_owned())),
        scope: value
            .get("scope")
            .and_then(|v| v.as_str())
            .and_then(LimitScope::parse),
        limit: value
            .get("limit")
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| u16::try_from(n).ok()),
        measure: measure(&value).map(Box::new),
    }
}

/// The measure an error body names in `reason`, `until` and `contact`;
/// `None` when it names none of them. A blank text or an unreadable time
/// counts as missing.
fn measure(body: &serde_json::Value) -> Option<Measure> {
    let text = |key: &str| {
        body.get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
    };
    let measure = Measure {
        reason: text("reason"),
        until: text("until")
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok())
            .map(|t| t.with_timezone(&chrono::Utc)),
        contact: text("contact"),
    };
    (measure != Measure::default()).then_some(measure)
}

/// Why a WebSocket did not open, for the log: the kind alone, as the error
/// may name the server or its address.
pub fn ws_failure(error: &tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    match error {
        Error::Http(response) => format!("HTTP {}", response.status().as_u16()), // i18n-ok
        Error::Io(error) => error.kind().to_string(),
        Error::Tls(_) => "TLS".into(), // i18n-ok
        _ => "protocol".into(),        // i18n-ok
    }
}

/// TLS for `/ws` and `/media/ws`, verified like REST (reqwest's
/// `rustls-platform-verifier`): a private CA in the OS store works for both.
pub fn ws_connector() -> Result<tokio_tungstenite::Connector, String> {
    static CONFIG: std::sync::OnceLock<Result<Arc<rustls::ClientConfig>, String>> =
        std::sync::OnceLock::new();
    CONFIG
        .get_or_init(|| {
            use rustls_platform_verifier::BuilderVerifierExt;
            let provider = rustls::crypto::CryptoProvider::get_default()
                .cloned()
                .unwrap_or_else(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()));
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .with_platform_verifier()
                .map(|b| Arc::new(b.with_no_client_auth()))
                .map_err(|e| e.to_string())
        })
        .clone()
        .map(tokio_tungstenite::Connector::Rustls)
}

/// `encodeURIComponent` for path segments (emoji, invite codes).
pub fn encode_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 3);
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// A query string from pairs, encoded like `URLSearchParams` (`|`, `:` and
/// `+` in cursors are escaped).
pub fn query(pairs: &[(&str, Option<String>)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    let mut any = false;
    for (key, value) in pairs {
        if let Some(value) = value {
            serializer.append_pair(key, value);
            any = true;
        }
    }
    if any {
        format!("?{}", serializer.finish())
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GEL-614: an attachment of the largest size a server allows still
    /// goes up on a 256 kbit/s line, as on the web (`uploadTimeoutMs`).
    #[test]
    fn an_upload_has_time_for_its_size() {
        assert_eq!(upload_timeout(0), UPLOAD_TIMEOUT);
        let gib = crate::AttachmentLimits::FILE_CEILING as usize;
        let at_256_kbit = Duration::from_secs_f64(gib as f64 * 8.0 / 256_000.0);
        assert!(upload_timeout(gib) > at_256_kbit);
        assert!(upload_timeout(gib) < at_256_kbit + UPLOAD_TIMEOUT + Duration::from_secs(1));
    }

    #[test]
    fn encodes_like_encode_uri_component() {
        assert_eq!(encode_component("👍"), "%F0%9F%91%8D");
        assert_eq!(encode_component("abc-2"), "abc-2");
        assert_eq!(
            query(&[
                ("before", Some("2026-11-05T15:24:53.9+00:00|x".into())),
                ("limit", Some("50".into())),
                ("after", None),
            ]),
            "?before=2026-11-05T15%3A24%3A53.9%2B00%3A00%7Cx&limit=50"
        );
        assert_eq!(query(&[("a", None)]), "");
    }

    #[test]
    fn error_codes_map_like_the_web() {
        let api = |code: &str| ApiError::Api {
            status: 400,
            code: code.into(),
            message: String::new(),
            fields: serde_json::json!({"email": "invalid"}),
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        };
        assert_eq!(api("not_found").code(), "not_found");
        assert_eq!(api("weird").code(), "internal");
        // Raid protection's refusals (GEL-157).
        for code in ["waiting_period", "joins_paused", "dms_paused"] {
            assert_eq!(api(code).code(), code);
        }
        // Rules to accept first (GEL-160).
        assert_eq!(
            api("rules_not_accepted").text(),
            "Akzeptiere die Regeln, um mitzumachen."
        );
        assert_eq!(api("x").field("email"), Some("invalid"));
        assert_eq!(
            ApiError::network(crate::NetworkFault::Interrupted, "x").code(),
            "network"
        );
        assert_eq!(ApiError::timeout("x").code(), "timeout");
        assert_eq!(api("banned").text(), "Du bist auf diesem Server gesperrt.");
    }

    #[test]
    fn transport_errors_leave_the_url_out() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let error = runtime
            .block_on(
                reqwest::Client::new()
                    .get("http://127.0.0.1:1/x?X-Amz-Signature=secret")
                    .send(),
            )
            .unwrap_err();
        let text = ApiError::from_reqwest(error).to_string();
        assert!(!text.contains("secret"), "{text}");
    }

    #[test]
    fn rate_limits_say_how_long_to_wait() {
        let mut headers = header::HeaderMap::new();
        assert_eq!(retry_after_header(&headers), None);
        headers.insert(header::RETRY_AFTER, header::HeaderValue::from_static("8"));
        assert_eq!(retry_after_header(&headers), Some(8.0));
        let later = (chrono::Utc::now() + chrono::Duration::seconds(30)).to_rfc2822();
        headers.insert(header::RETRY_AFTER, later.parse().unwrap());
        let wait = retry_after_header(&headers).unwrap();
        assert!((28.0..=30.0).contains(&wait), "{wait}");
        headers.insert(
            header::RETRY_AFTER,
            header::HeaderValue::from_static("soon"),
        );
        assert_eq!(retry_after_header(&headers), None);
        let body = br#"{"error":"rate_limited","message":"Too many","retry_after":12}"#;
        let limited = envelope(StatusCode::TOO_MANY_REQUESTS, body, Some(3.0));
        assert_eq!(limited.code(), "rate_limited");
        assert_eq!(limited.retry_after(), Some(12.0));
        let header_only = envelope(
            StatusCode::TOO_MANY_REQUESTS,
            br#"{"error":"rate_limited"}"#,
            Some(3.0),
        );
        assert_eq!(header_only.retry_after(), Some(3.0));
        assert_eq!(
            ApiError::network(crate::NetworkFault::Interrupted, "x").retry_after(),
            None
        );
        // Only the hourly upload limit names its scope (GEL-227).
        assert_eq!(limited.scope(), None);
        let uploads = envelope(
            StatusCode::TOO_MANY_REQUESTS,
            br#"{"error":"rate_limited","retry_after":1800,"scope":"uploads"}"#,
            None,
        );
        assert_eq!(uploads.scope(), Some(LimitScope::Uploads));
        let other = envelope(
            StatusCode::TOO_MANY_REQUESTS,
            br#"{"error":"rate_limited","scope":"logins"}"#,
            None,
        );
        assert_eq!(other.scope(), None);
        assert_eq!(uploads.retry_after(), Some(1800.0));
    }

    /// A `banned` hands its reason on to the banned account; one without
    /// a reason, or another error's `reason`, names none (GEL-118).
    #[test]
    fn a_ban_names_its_reason() {
        let banned = |body: &[u8]| envelope(StatusCode::FORBIDDEN, body, None);
        let with = banned(br#"{"error":"banned","message":"x","reason":"Spam im Chat"}"#);
        assert_eq!(with.ban_reason(), Some("Spam im Chat"));
        assert_eq!(
            banned(br#"{"error":"banned","message":"x"}"#).ban_reason(),
            None
        );
        assert_eq!(
            banned(br#"{"error":"banned","reason":"  "}"#).ban_reason(),
            None
        );
        assert_eq!(
            banned(br#"{"error":"forbidden","reason":"x"}"#).ban_reason(),
            None
        );
    }

    /// An `account_disabled` hands its reason, end and contact on to the
    /// account (GEL-176); an unreadable end counts as none, and so does
    /// an answer that names none of the three.
    #[test]
    fn a_disabled_account_names_reason_end_and_contact() {
        let disabled = |body: &[u8]| envelope(StatusCode::FORBIDDEN, body, None);
        let full = disabled(
            br#"{"error":"account_disabled","message":"x","reason":"Spam",
                "until":"2027-01-31T23:00:00Z","contact":"mailto:abuse@example.org"}"#,
        );
        assert_eq!(
            full.disabled(),
            Some(&Measure {
                reason: Some("Spam".into()),
                until: Some("2027-01-31T23:00:00Z".parse().unwrap()),
                contact: Some("mailto:abuse@example.org".into()),
            })
        );
        assert_eq!(full.ban_reason(), None);
        let contact_only = disabled(
            br#"{"error":"account_disabled","until":"soon","contact":"https://example.org/abuse"}"#,
        );
        assert_eq!(
            contact_only.disabled(),
            Some(&Measure {
                contact: Some("https://example.org/abuse".into()),
                ..Measure::default()
            })
        );
        let bare = disabled(br#"{"error":"account_disabled","message":"x"}"#);
        assert_eq!(bare.disabled(), None);
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        assert_eq!(bare.text(), "Dieses Konto ist gesperrt.");
        // Kept across a restart with the unsent messages.
        let kept: ApiError = serde_json::from_value(serde_json::to_value(&full).unwrap()).unwrap();
        assert_eq!(kept.disabled(), full.disabled());
    }

    /// A send over the server's mention limit names the limit; the
    /// GEL-154 codes are known, with their copy where it has no number.
    #[test]
    fn a_mention_refusal_names_its_limit() {
        let refused = envelope(
            StatusCode::UNPROCESSABLE_ENTITY,
            br#"{"error":"too_many_mentions","message":"This server allows at most 20 mentions per message.","limit":20}"#,
            None,
        );
        assert_eq!(refused.code(), "too_many_mentions");
        assert_eq!(refused.limit(), Some(20));
        let other = envelope(
            StatusCode::UNPROCESSABLE_ENTITY,
            br#"{"error":"validation_failed","fields":{"content":"too_long"}}"#,
            None,
        );
        assert_eq!(other.limit(), None);
        let blocked = envelope(
            StatusCode::FORBIDDEN,
            br#"{"error":"name_blocked","message":"Your name is not allowed on this server."}"#,
            None,
        );
        assert_eq!(blocked.code(), "name_blocked");
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        assert_eq!(
            blocked.text(),
            "Dein Name ist auf diesem Server nicht erlaubt."
        );
    }

    /// A server fault names its request (GEL-216); a refusal and an answer
    /// from a server before v0.17 have no reference.
    #[test]
    fn a_server_fault_carries_its_reference() {
        let fault = envelope(
            StatusCode::INTERNAL_SERVER_ERROR,
            br#"{"error":"internal","message":"x","request_id":"0123456789abcdef"}"#,
            None,
        );
        assert_eq!(fault.code(), "internal");
        assert_eq!(fault.reference(), Some("0123456789abcdef"));
        let refused = envelope(
            StatusCode::UNPROCESSABLE_ENTITY,
            br#"{"error":"validation_failed","fields":{"content":"too_long"},"request_id":"0123456789abcdef"}"#,
            None,
        );
        assert_eq!(refused.reference(), None);
        assert_eq!(refused.field("content"), Some("too_long"));
        let older = envelope(
            StatusCode::INTERNAL_SERVER_ERROR,
            br#"{"error":"internal","message":"x"}"#,
            None,
        );
        assert_eq!(older.code(), "internal");
        assert_eq!(older.reference(), None);
        assert_eq!(
            ApiError::network(crate::NetworkFault::Interrupted, "x").reference(),
            None
        );
    }

    /// Serves each connection with `answer(request head)`; what came in is
    /// kept in the returned list.
    fn serve(
        answer: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static,
    ) -> (String, Arc<parking_lot::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let log = seen.clone();
        let answer = Arc::new(answer);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let (log, answer) = (log.clone(), answer.clone());
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                    log.lock().push(head.clone());
                    let _ = stream.write_all(&answer(&head));
                });
            }
        });
        (format!("http://{addr}"), seen)
    }

    /// The session answer names the server's version (GEL-283); a server
    /// from before v0.15 names none, and none is made up.
    #[test]
    fn the_session_answer_names_the_server_version() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let answer = |body: &'static str| {
            move |_: &str| {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .into_bytes()
            }
        };
        let (old, _) = serve(answer(r#"{"user":null,"csrf_token":"c","operator":false}"#));
        let http = Http::new(&old).unwrap();
        runtime.block_on(http.session()).unwrap();
        assert_eq!(http.server_version(), None);
        let (new, _) = serve(answer(
            r#"{"user":null,"csrf_token":"c","operator":false,"server_version":"0.15.0"}"#,
        ));
        let http = Http::new(&new).unwrap();
        runtime.block_on(http.session()).unwrap();
        assert_eq!(http.server_version().as_deref(), Some("0.15.0"));
        // Any other answer that carries a session, a sign-in say.
        let (login, _) = serve(answer(
            r#"{"user":null,"csrf_token":"d","operator":false,"server_version":"0.16.1"}"#,
        ));
        let http = Http::new(&login).unwrap();
        runtime
            .block_on(http.request::<_, serde_json::Value>(
                Method::POST,
                "/auth/login",
                Some(&serde_json::json!({})),
            ))
            .unwrap();
        assert_eq!(http.server_version().as_deref(), Some("0.16.1"));
    }

    /// A server that no longer supports this version answers `426
    /// update_required`: the hook runs once per refusal, on the session
    /// check and on any other request, and the error reads as the code.
    #[test]
    fn update_required_runs_its_hook() {
        use std::sync::atomic::AtomicUsize;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, _) = serve(|_| {
            let body = r#"{"error":"update_required","message":"Diese Version der Gelabber-App ist zu alt für diesen Server."}"#;
            format!(
                "HTTP/1.1 426 Upgrade Required\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_bytes()
        });
        let http = Http::new(&base).unwrap();
        let refusals = Arc::new(AtomicUsize::new(0));
        let count = refusals.clone();
        http.set_update_required_hook(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        let error = runtime.block_on(http.session()).unwrap_err();
        assert!(error.is_update_required(), "{error:?}");
        assert_eq!(refusals.load(Ordering::SeqCst), 1);
        let error = runtime
            .block_on(http.get::<serde_json::Value>("/users/me"))
            .unwrap_err();
        assert_eq!(error.code(), "update_required");
        assert_eq!(
            error.text(),
            "Diese Version von Gelabber ist zu alt für diesen Server. Bitte lade die neue Version herunter."
        );
        assert_eq!(refusals.load(Ordering::SeqCst), 2);
        // Other refusals leave it alone.
        let (other, _) = serve(|_| {
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
        });
        let http = Http::new(&other).unwrap();
        let count = refusals.clone();
        http.set_update_required_hook(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(runtime.block_on(http.session()).is_err());
        assert_eq!(refusals.load(Ordering::SeqCst), 2);
    }

    fn ok_body(len: usize) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n"
        )
        .into_bytes();
        out.resize(out.len() + len, b'x');
        out
    }

    #[test]
    fn downloads_stop_at_their_cap() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let cap = Download::Text.max_bytes();
        let (base, _) = serve(move |head| {
            if head.starts_with("GET /small") {
                ok_body(cap)
            } else {
                // Declares nothing: the cap must hold while reading.
                let mut out = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
                out.resize(out.len() + cap + 1, b'x');
                out
            }
        });
        let http = Http::new(&base).unwrap();
        let small = runtime.block_on(http.bytes("/small", Download::Text));
        assert_eq!(small.unwrap().len(), cap);
        let large = runtime.block_on(http.bytes("/large", Download::Text));
        assert!(large.is_err(), "{large:?}");
        // The same body is fine for a picture.
        let image = runtime.block_on(http.bytes("/large", Download::Image));
        assert_eq!(image.unwrap().len(), cap + 1);
    }

    fn gzip(body: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        out.write_all(body).unwrap();
        out.finish().unwrap()
    }

    fn gzipped(body: &[u8]) -> Vec<u8> {
        let body = gzip(body);
        let mut out = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        out.extend(body);
        out
    }

    /// Behind a proxy that compresses for whoever asks, as the deployment's
    /// Caddy does: API answers come compressed, files as they are, with the
    /// length their progress and a range of them need.
    #[test]
    fn api_answers_come_compressed_and_files_do_not() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let members = serde_json::json!(vec![serde_json::json!({"name": "Lena"}); 2_000]);
        let text = members.to_string().into_bytes();
        let (size, body) = (text.len(), text.clone());
        let sent = Arc::new(AtomicUsize::new(0));
        let wire = sent.clone();
        let (base, _) = serve(move |head| {
            let head = head.to_lowercase();
            let asked = head
                .lines()
                .any(|l| l.starts_with("accept-encoding:") && l.contains("gzip"));
            let answer = if asked {
                gzipped(&body)
            } else {
                let mut out = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
                )
                .into_bytes();
                out.extend(&body);
                out
            };
            wire.store(answer.len(), Ordering::SeqCst);
            answer
        });
        let http = Http::new(&base).unwrap();

        let answer: serde_json::Value = runtime.block_on(http.get("/servers/x")).unwrap();
        assert_eq!(answer, members);
        let compressed = sent.load(Ordering::SeqCst);
        assert!(compressed < size / 10, "{compressed} of {size} bytes sent");

        let file = "/api/attachments/notes";
        let shown = runtime.block_on(http.bytes(file, Download::Text)).unwrap();
        assert_eq!(shown, text);
        let start = runtime.block_on(http.first_bytes(file, 100)).unwrap();
        assert_eq!(start.bytes, text[..100]);
        assert_eq!(start.length, size as u64);
        let target =
            std::env::temp_dir().join(format!("gelabber-notes-{}.txt", uuid::Uuid::new_v4()));
        let mut heard = Vec::new();
        runtime
            .block_on(http.download_to(file, &target, Download::File, |p| heard.push(p)))
            .unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), text);
        std::fs::remove_file(&target).unwrap();
        assert!(heard.iter().all(|p| p.total == Some(size as u64)));
        assert_eq!(heard.last().unwrap().percent(), Some(100));
    }

    /// The caps count what an answer unpacks to: a small one that inflates
    /// past its cap is refused, also where a server compresses a file
    /// although none was asked for.
    #[test]
    fn an_answer_that_inflates_past_its_cap_is_refused() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let cap = Download::Text.max_bytes();
        // Whitespace is valid around JSON, so only the size is wrong.
        let answer = gzipped(&vec![b' '; ANSWER_MAX + 1]);
        assert!(answer.len() < ANSWER_MAX / 100);
        let (base, _) = serve(move |head| {
            if head.starts_with("GET /notes") {
                gzipped(&vec![b' '; cap + 1])
            } else {
                answer.clone()
            }
        });
        let http = Http::new(&base).unwrap();
        let refused = runtime
            .block_on(http.get::<serde_json::Value>("/servers"))
            .unwrap_err();
        assert_eq!(refused.detail(), Some("mehr als 134217728 Bytes"));
        let refused = runtime.block_on(http.session()).unwrap_err();
        assert_eq!(refused.detail(), Some("mehr als 134217728 Bytes"));
        let refused = runtime
            .block_on(http.bytes("/notes", Download::Text))
            .unwrap_err();
        assert_eq!(refused.detail(), Some("mehr als 102400 Bytes"));
        let target = std::env::temp_dir().join(format!("gelabber-{}", uuid::Uuid::new_v4()));
        let refused = runtime.block_on(http.download_to("/notes", &target, Download::Text, |_| {}));
        assert!(matches!(refused, Err(DownloadError::Api(_))), "{refused:?}");
        assert!(!target.exists());
    }

    #[test]
    fn a_foreign_download_carries_no_cookie_and_follows_no_redirect() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (api, api_seen) = serve(|_| ok_body(1));
        let target = format!("{api}/api/auth/logout");
        let (foreign, foreign_seen) = serve(move |_| {
            format!(
                "HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .into_bytes()
        });
        let http = Http::new(&api).unwrap();
        http.restore_session_cookie("secret");
        let answer =
            runtime.block_on(http.bytes(&format!("{foreign}/avatar.png"), Download::Image));
        assert!(answer.is_err(), "{answer:?}");
        let heads = foreign_seen.lock().clone();
        assert_eq!(heads.len(), 1);
        assert!(
            !heads[0].to_ascii_lowercase().contains("cookie"),
            "{}",
            heads[0]
        );
        assert!(api_seen.lock().is_empty());
        // The own origin still gets the session.
        runtime
            .block_on(http.bytes(&format!("{api}/api/avatars/x"), Download::Image))
            .unwrap();
        assert!(api_seen.lock()[0].contains("gelabber_session=secret"));
    }

    /// A sign-out sent with the jar's session ([`Http::logout`]) leaves
    /// the clearing to the server's answer: the cookie goes (GEL-485).
    #[test]
    fn a_plain_sign_out_takes_the_servers_clear() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, _) = serve(|head| {
            let (status, extra, body) = if head.starts_with("GET ") {
                ("200 OK", "", r#"{"user":null,"csrf_token":"c"}"#)
            } else {
                (
                    "200 OK",
                    "Set-Cookie: gelabber_session=; Path=/; Max-Age=0\r\n",
                    r#"{"csrf_token":"d"}"#,
                )
            };
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_bytes()
        });
        let http = Http::new(&base).unwrap();
        http.restore_session_cookie("a");
        runtime.block_on(http.logout()).unwrap();
        assert_eq!(http.session_cookie(), None);
    }

    /// A sign-out refused for its CSRF token is sent again, and account B
    /// signed in meanwhile: the retry carries A's session alone, never B's,
    /// which the server would read first and end, and the answer's clear of
    /// the session cookie leaves B's in the jar (GEL-482).
    #[test]
    fn a_retried_sign_out_sends_only_its_own_session() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let http: Arc<parking_lot::Mutex<Option<Http>>> = Arc::default();
        let next = http.clone();
        let refused = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let once = refused.clone();
        let (base, seen) = serve(move |head| {
            let json = |status: &str, body: &str| {
                format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .into_bytes()
            };
            if head.starts_with("GET ") {
                json("200 OK", r#"{"user":null,"csrf_token":"c"}"#)
            } else if !once.swap(true, Ordering::SeqCst) {
                // B signs in while A's sign-out is on its way.
                if let Some(http) = next.lock().as_ref() {
                    http.restore_session_cookie("b");
                }
                json("403 Forbidden", r#"{"error":"csrf_invalid","message":"x"}"#)
            } else {
                // As the server answers a sign-out: the session cookie
                // cleared, a new CSRF cookie.
                let body = r#"{"csrf_token":"d"}"#;
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: gelabber_session=; Path=/; Max-Age=0\r\nSet-Cookie: gelabber_csrf=d; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .into_bytes()
            }
        });
        let client = Http::new(&base).unwrap();
        *http.lock() = Some(client.clone());
        client.restore_session_cookie("a");
        runtime.block_on(client.sign_out()).unwrap();
        let posts: Vec<String> = seen
            .lock()
            .iter()
            .filter(|h| h.starts_with("POST /api/auth/logout "))
            .cloned()
            .collect();
        assert_eq!(posts.len(), 2, "{posts:?}");
        for head in &posts {
            assert!(head.contains("gelabber_session=a"), "{head}");
            assert!(!head.contains("gelabber_session=b"), "{head}");
        }
        assert_eq!(client.session_cookie().as_deref(), Some("b"));
        // The answer's other cookies are taken.
        let jar = client.cookie_header().unwrap_or_default();
        assert!(jar.contains("gelabber_csrf=d"), "{jar}");
    }

    #[test]
    fn sign_in_codes_are_known_with_their_copy() {
        let api = |code: &str| ApiError::Api {
            status: 409,
            code: code.into(),
            message: String::new(),
            fields: serde_json::Value::Null,
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        };
        for code in [
            "oidc_unavailable",
            "oidc_email_unverified",
            "oidc_account_unverified",
            "identity_taken",
            "password_required",
            "reauth_required",
            "oidc_wrong_origin",
            "session_changed",
            "passkey_rejected",
            "last_sign_in_method",
            "passkey_limit",
        ] {
            assert_eq!(api(code).code(), code);
            assert_ne!(api(code).text(), auth::error_internal(), "{code}");
        }
        assert_eq!(
            api("password_required").text(),
            "Lege zuerst ein Passwort fest, sonst kannst du dich nicht mehr anmelden."
        );
        assert_eq!(
            api("last_sign_in_method").text(),
            "Das ist deine letzte Möglichkeit, dich anzumelden. Lege zuerst ein Passwort fest oder füge einen weiteren Passkey hinzu."
        );
    }

    #[test]
    fn operator_codes_are_known_with_their_copy() {
        let api = |code: &str| ApiError::Api {
            status: 403,
            code: code.into(),
            message: String::new(),
            fields: serde_json::Value::Null,
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        };
        let german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        for (code, text) in [
            (
                "invitation_required",
                "Zum Registrieren brauchst du eine Einladung.",
            ),
            (
                "invitation_invalid",
                "Diese Einladung ist unbekannt, abgelaufen oder schon benutzt.",
            ),
            ("account_disabled", "Dieses Konto ist gesperrt."),
            (
                "server_blocked",
                "Dieser Server wurde vom Betreiber gesperrt.",
            ),
        ] {
            assert_eq!(api(code).code(), code);
            assert_eq!(api(code).text(), text);
        }
        drop(german);
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            api("account_disabled").text(),
            "This account has been disabled."
        );
    }

    #[test]
    fn the_registration_status_is_read() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = serve(|_| {
            let body = r#"{"mode":"invitation","min_age":16}"#;
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_bytes()
        });
        let http = Http::new(&base).unwrap();
        let status = runtime.block_on(http.registration_status()).unwrap();
        assert_eq!(status.mode, crate::models::RegistrationMode::Invitation);
        assert_eq!(status.min_age, Some(16));
        assert!(seen.lock()[0].starts_with("GET /api/auth/registration "));
    }

    #[test]
    fn ws_url_follows_the_scheme() {
        let http = Http::new("http://127.0.0.1:5180").unwrap();
        assert_eq!(http.ws_url("/ws"), "ws://127.0.0.1:5180/ws");
        let https = Http::new("https://gelabber.example").unwrap();
        assert_eq!(https.ws_url("/media/ws"), "wss://gelabber.example/media/ws");
    }

    /// The device list tells the systems apart: the app names its own, in
    /// the form `auth/device.rs` on the server reads as `desktop`.
    #[test]
    fn the_user_agent_names_the_system() {
        let os = if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        let expected = format!("Gelabber-Desktop/{} ({os})", env!("CARGO_PKG_VERSION"));
        assert_eq!(USER_AGENT, expected);
        let rest = USER_AGENT.strip_prefix("Gelabber-Desktop/").unwrap();
        let (_, tail) = rest.split_once('(').unwrap();
        assert_eq!(tail.split_once(')').unwrap().0.trim(), os);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = serve(|_| ok_body(1));
        let http = Http::new(&base).unwrap();
        runtime.block_on(http.bytes("/x", Download::Image)).unwrap();
        runtime
            .block_on(http.bytes(&format!("{base}/y"), Download::Image))
            .unwrap();
        for head in seen.lock().iter() {
            let agent = head
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("user-agent")
                        .then(|| v.trim().to_owned())
                })
                .unwrap();
            assert_eq!(agent, expected, "{head}");
        }
    }

    /// Without it a v0.32 server answers as if there were no forums (remove
    /// in v0.34).
    #[test]
    fn every_request_says_that_the_app_knows_forums() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = serve(|_| {
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]".into()
        });
        let http = Http::new(&base).unwrap();
        runtime.block_on(http.unread()).unwrap();
        runtime
            .block_on(http.first_bytes("/api/attachments/clip", 100))
            .unwrap();
        let headers = std::collections::BTreeMap::new();
        let upload = http.put_upload("/api/uploads/x", &headers, Arc::default(), |_| {});
        runtime.block_on(upload).unwrap();
        let heads = seen.lock();
        assert_eq!(heads.len(), 3);
        for head in heads.iter() {
            let head = head.to_lowercase();
            assert!(head.contains("\r\nx-gelabber-knows: forums\r\n"), "{head}");
        }
    }

    /// The export goes to disk as it comes, past the caps of what is held
    /// in memory; an error answer keeps its code and leaves no file behind.
    #[test]
    fn a_download_to_a_file_has_no_cap() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        // Past a picture's cap; `Download::File`'s 1 GiB would take seconds.
        let size = Download::Image.max_bytes() + 1;
        let (base, seen) = serve(move |head| {
            if head.starts_with("GET /api/me/export/download ") {
                ok_body(size)
            } else {
                let body = r#"{"error":"not_found","message":"Not found"}"#;
                format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .into_bytes()
            }
        });
        let dir = std::env::temp_dir().join(format!("gelabber-download-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("gelabber-export-2026-11-11.zip");
        std::fs::write(&target, b"old").unwrap();
        let http = Http::new(&base).unwrap();
        http.restore_session_cookie("tok");
        let written = runtime
            .block_on(http.download_to(
                "/api/me/export/download",
                &target,
                Download::Archive,
                |_| {},
            ))
            .unwrap();
        assert_eq!(written, size as u64);
        assert_eq!(std::fs::metadata(&target).unwrap().len(), size as u64);
        assert!(seen.lock()[0].contains("gelabber_session=tok"));
        let gone = dir.join("gone.zip");
        let error = runtime
            .block_on(http.download_to("/api/elsewhere", &gone, Download::Archive, |_| {}))
            .unwrap_err();
        let DownloadError::Api(error) = error else {
            panic!("{error:?}");
        };
        assert_eq!(error.code(), "not_found");
        assert!(!gone.exists());
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(leftovers.len(), 1, "{leftovers:?}");
        // A folder that is not there fails on this side, not the server's.
        let error = runtime
            .block_on(http.download_to(
                "/api/me/export/download",
                &dir.join("no/such.zip"),
                Download::Archive,
                |_| {},
            ))
            .unwrap_err();
        assert!(matches!(error, DownloadError::File(_)), "{error:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An attachment streams to disk with how far it is, the share known
    /// from the answer's length; one longer than `Download::File` allows is
    /// refused before a byte is written.
    #[test]
    fn an_attachment_streams_to_disk_with_its_progress() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let size = 300_000;
        let too_large = Download::File.max_bytes() + 1;
        let (base, _) = serve(move |head| {
            if head.starts_with("GET /api/attachments/clip ") {
                ok_body(size)
            } else {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {too_large}\r\nConnection: close\r\n\r\n"
                )
                .into_bytes()
            }
        });
        let dir = std::env::temp_dir().join(format!("gelabber-download-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let http = Http::new(&base).unwrap();
        let target = dir.join("clip.mp4");
        let mut heard = Vec::new();
        let written = runtime
            .block_on(
                http.download_to("/api/attachments/clip", &target, Download::File, |p| {
                    heard.push(p)
                }),
            )
            .unwrap();
        assert_eq!(written, size as u64);
        assert_eq!(std::fs::metadata(&target).unwrap().len(), size as u64);
        let last = heard.last().copied().unwrap();
        assert_eq!(last.done, size as u64);
        assert_eq!(last.percent(), Some(100));
        assert!(heard.iter().all(|p| p.total == Some(size as u64)));
        assert!(heard.windows(2).all(|w| w[0].done < w[1].done));
        let big = dir.join("big.mkv");
        let error = runtime
            .block_on(
                http.download_to("/api/attachments/big", &big, Download::File, |_| {
                    panic!("nothing is written")
                }),
            )
            .unwrap_err();
        assert!(
            matches!(error, DownloadError::Api(ApiError::Decode(_))),
            "{error:?}"
        );
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from("clip.mp4")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A video's first picture needs only its start: a range is asked for,
    /// and the whole length comes from the part's `Content-Range`, or from
    /// a server that sends the whole, which is read only as far as asked.
    #[test]
    fn the_start_of_an_attachment_comes_with_the_whole_length() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = serve(|head| {
            if head.starts_with("GET /api/attachments/part ") {
                let mut out = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-99/5000\r\nContent-Length: 100\r\nConnection: close\r\n\r\n".to_vec();
                out.extend_from_slice(&[7; 100]);
                out
            } else {
                ok_body(300_000)
            }
        });
        let http = Http::new(&base).unwrap();
        http.restore_session_cookie("tok");
        let part = runtime
            .block_on(http.first_bytes("/api/attachments/part", 100))
            .unwrap();
        assert_eq!((part.bytes, part.length), (vec![7; 100], 5000));
        let head = seen.lock()[0].to_ascii_lowercase();
        assert!(head.contains("range: bytes=0-99\r\n"), "{head}");
        assert!(head.contains("gelabber_session=tok"), "{head}");
        let whole = runtime
            .block_on(http.first_bytes("/api/attachments/whole", 1000))
            .unwrap();
        assert_eq!((whole.bytes.len(), whole.length), (1000, 300_000));
    }

    #[test]
    fn account_codes_are_known_with_their_copy() {
        let api = |code: &str| ApiError::Api {
            status: 409,
            code: code.into(),
            message: String::new(),
            fields: serde_json::Value::Null,
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        };
        let german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        assert_eq!(api("owns_servers").code(), "owns_servers");
        assert_eq!(
            api("owns_servers").text(),
            "Dir gehören noch Server. Übergib sie an ein anderes Mitglied oder lösche sie zuerst."
        );
        assert_eq!(api("export_pending").code(), "export_pending");
        assert_eq!(
            api("export_pending").text(),
            "Dein Export wird schon erstellt."
        );
        // GEL-287: a deactivated account's sign-in, and someone who
        // reaches out to one.
        for code in ["account_deactivated", "user_deactivated"] {
            assert_eq!(api(code).code(), code);
            assert_eq!(api(code).text(), "Dieses Konto ist deaktiviert.");
        }
        // GEL-311: a refused person is named in the server's own words.
        let refused = ApiError::Api {
            status: 403,
            code: "group_member_refused".into(),
            message: "Anna kann nicht hinzugefügt werden.".into(),
            fields: serde_json::Value::Null,
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        };
        assert_eq!(refused.said(), "Anna kann nicht hinzugefügt werden.");
        assert_eq!(
            api("group_full").said(),
            "Eine Gruppe hat höchstens zehn Mitglieder."
        );
        // GEL-291: writing into the DM of a deleted account.
        assert_eq!(api("peer_deleted").code(), "peer_deleted");
        assert_eq!(api("peer_deleted").text(), "Dieses Konto wurde gelöscht.");
        drop(german);
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            api("export_pending").text(),
            "Your export is already being prepared."
        );
        assert_eq!(
            api("user_deactivated").text(),
            "This account is deactivated."
        );
        assert_eq!(api("peer_deleted").text(), "This account was deleted.");
    }

    /// GEL-291: an `account_deactivated` names when the deletion it waits
    /// for is due; a plain deactivation (GEL-287) and other codes name
    /// none.
    #[test]
    fn a_scheduled_deletion_names_its_day() {
        let refusal = |body: &str| envelope(StatusCode::FORBIDDEN, body.as_bytes(), None);
        let due = refusal(
            r#"{"error":"account_deactivated","message":"x","until":"2027-01-01T09:00:00Z"}"#,
        );
        assert_eq!(due.code(), "account_deactivated");
        assert_eq!(
            due.deletion_due().map(|at| at.to_rfc3339()).as_deref(),
            Some("2027-01-01T09:00:00+00:00")
        );
        let plain = refusal(r#"{"error":"account_deactivated","message":"x"}"#);
        assert_eq!(plain.deletion_due(), None);
        let other = refusal(r#"{"error":"banned","message":"x","until":"2027-01-01T09:00:00Z"}"#);
        assert_eq!(other.deletion_due(), None);
    }

    /// `send_bytes_within` sets its own timeout on that one request (the
    /// feedback image takes `UPLOAD_TIMEOUT` instead of the client's 10 s).
    #[test]
    fn a_byte_upload_keeps_its_own_timeout() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let (delay, body) = if head.starts_with("GET /api/auth/session ") {
                        (0, r#"{"user":null,"csrf_token":"t"}"#)
                    } else {
                        (1500, r#"{"image":"00000000-0000-0000-0000-000000000005"}"#)
                    };
                    std::thread::sleep(Duration::from_millis(delay));
                    let _ = stream.write_all(
                        format!(
                            "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    );
                });
            }
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let http = Http::new(&format!("http://{addr}")).unwrap();
        let upload = |timeout| {
            runtime.block_on(http.send_bytes_within::<serde_json::Value>(
                Method::POST,
                "/feedback/images",
                "image/png",
                b"PNG".to_vec(),
                timeout,
            ))
        };
        let error = upload(Duration::from_millis(300)).unwrap_err();
        assert_eq!(error.code(), "timeout");
        let answer = upload(Duration::from_secs(5)).unwrap();
        assert_eq!(answer["image"], "00000000-0000-0000-0000-000000000005");
    }
}
