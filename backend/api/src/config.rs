//! Runtime configuration. Everything comes from the environment (Compose
//! injects the same names as `api/.env.example`); there is no config file.

use std::collections::HashSet;
use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;

use serde::Serialize;

use crate::attachments::validate::AttachmentLimits;
use crate::auth::two_factor::key::TotpKey;
use crate::limits::{FrameRate, Limits};
use gelabber_shared::ice::{IceServer, parse_ice_servers};

pub const API_ADDR: &str = "API_ADDR";
pub const DATABASE_URL: &str = "DATABASE_URL";
pub const REDIS_URL: &str = "REDIS_URL";
pub const API_READY_TIMEOUT_MS: &str = "API_READY_TIMEOUT_MS";
pub const API_DB_MAX_CONNECTIONS: &str = "API_DB_MAX_CONNECTIONS";
/// Pool for the gateway's per-socket checks (#611, #612). `0` shares the
/// main pool.
pub const API_DB_GATEWAY_CONNECTIONS: &str = "API_DB_GATEWAY_CONNECTIONS";
pub const API_COOKIE_SECURE: &str = "API_COOKIE_SECURE";
pub const API_ALLOW_PLAIN_HTTP: &str = "API_ALLOW_PLAIN_HTTP";
/// Explicit opt-in for an in-memory object store when MinIO is not set.
pub const API_ALLOW_MEMORY_STORE: &str = "API_ALLOW_MEMORY_STORE";
pub const API_SESSION_TTL_HOURS: &str = "API_SESSION_TTL_HOURS";
pub const API_SESSION_IDLE_HOURS: &str = "API_SESSION_IDLE_HOURS";
pub const API_WS_HEARTBEAT_MS: &str = "API_WS_HEARTBEAT_MS";
pub const API_WS_DEAD_MS: &str = "API_WS_DEAD_MS";
pub const API_WS_REPLAY: &str = "API_WS_REPLAY";
pub const API_WS_IDLE_MS: &str = "API_WS_IDLE_MS";
pub const API_WS_PRESENCE_TTL_MS: &str = "API_WS_PRESENCE_TTL_MS";
pub const API_WS_TYPING_TTL_MS: &str = "API_WS_TYPING_TTL_MS";
pub const TURN_URLS: &str = "TURN_URLS";
pub const TURN_USERNAME: &str = "TURN_USERNAME";
pub const TURN_PASSWORD: &str = "TURN_PASSWORD";
pub const TURN_AUTH_SECRET: &str = "TURN_AUTH_SECRET";
pub const TURN_CRED_TTL_SECS: &str = "TURN_CRED_TTL_SECS";
pub const MEDIA_TICKET_TTL_SECS: &str = "MEDIA_TICKET_TTL_SECS";
pub const MINIO_ENDPOINT: &str = "MINIO_ENDPOINT";
pub const MINIO_PUBLIC_ENDPOINT: &str = "MINIO_PUBLIC_ENDPOINT";
pub const MINIO_ACCESS_KEY: &str = "MINIO_ACCESS_KEY";
pub const MINIO_SECRET_KEY: &str = "MINIO_SECRET_KEY";
pub const MINIO_ROOT_USER: &str = "MINIO_ROOT_USER";
pub const MINIO_ROOT_PASSWORD: &str = "MINIO_ROOT_PASSWORD";
pub const MINIO_BUCKET: &str = "MINIO_BUCKET";
pub const ATTACHMENT_DELIVERY: &str = "ATTACHMENT_DELIVERY";
pub const API_RATE_AUTH_PER_MIN: &str = "API_RATE_AUTH_PER_MIN";
pub const API_RATE_API_PER_MIN: &str = "API_RATE_API_PER_MIN";
pub const API_RATE_MSG_PER_MIN: &str = "API_RATE_MSG_PER_MIN";
pub const API_RATE_UPLOAD_PER_HOUR: &str = "API_RATE_UPLOAD_PER_HOUR";
pub const API_UPLOAD_QUOTA_BYTES_PER_DAY: &str = "API_UPLOAD_QUOTA_BYTES_PER_DAY";
/// Largest attachment in MiB, 1 to 1024 (GEL-614); default 25.
pub const API_ATTACHMENT_MAX_MB: &str = "API_ATTACHMENT_MAX_MB";
pub const API_RATE_LOGIN_FAILURES_PER_ACCOUNT: &str = "API_RATE_LOGIN_FAILURES_PER_ACCOUNT";
pub const API_RATE_LOGIN_FAILURES_ACCOUNT_CEILING: &str = "API_RATE_LOGIN_FAILURES_ACCOUNT_CEILING";
pub const API_RATE_GIF_PER_MIN: &str = "API_RATE_GIF_PER_MIN";
pub const API_RATE_GIF_MEDIA_PER_MIN: &str = "API_RATE_GIF_MEDIA_PER_MIN";
pub const KLIPY_API_KEY: &str = "KLIPY_API_KEY";
pub const VAPID_PRIVATE_KEY: &str = "VAPID_PRIVATE_KEY";
pub const VAPID_SUBJECT: &str = "VAPID_SUBJECT";
pub const PUSH_ALLOWED_HOSTS: &str = "PUSH_ALLOWED_HOSTS";
/// The push services of Chrome/Android, Firefox, Edge/Windows and Safari.
/// Subscriptions name the URL the server POSTs to; any other host is
/// refused, so a client cannot point the server at an internal address.
pub const DEFAULT_PUSH_HOSTS: &[&str] = &[
    "fcm.googleapis.com",
    "push.services.mozilla.com",
    "notify.windows.com",
    "push.apple.com",
];
pub const KLIPY_CONTENT_FILTER: &str = "KLIPY_CONTENT_FILTER";
pub const KLIPY_CACHE_SECS: &str = "KLIPY_CACHE_SECS";
pub const API_LINK_PREVIEWS: &str = "API_LINK_PREVIEWS";
pub const API_LINK_PREVIEW_DENY_HOSTS: &str = "API_LINK_PREVIEW_DENY_HOSTS";
pub const API_RATE_PREVIEW_PER_MIN: &str = "API_RATE_PREVIEW_PER_MIN";
pub const API_RATE_WS_FRAMES_PER_MIN: &str = "API_RATE_WS_FRAMES_PER_MIN";
pub const API_RATE_WS_FRAMES_BURST: &str = "API_RATE_WS_FRAMES_BURST";
pub const API_RATE_WS_TYPING_PER_MIN: &str = "API_RATE_WS_TYPING_PER_MIN";
pub const API_RATE_WS_TYPING_BURST: &str = "API_RATE_WS_TYPING_BURST";
pub const API_RATE_WS_SIG_PER_MIN: &str = "API_RATE_WS_SIG_PER_MIN";
pub const API_RATE_WS_SIG_BURST: &str = "API_RATE_WS_SIG_BURST";
pub const API_RATE_WS_PRESENCE_PER_MIN: &str = "API_RATE_WS_PRESENCE_PER_MIN";
pub const API_RATE_WS_PRESENCE_BURST: &str = "API_RATE_WS_PRESENCE_BURST";
pub const SMTP_HOST: &str = "SMTP_HOST";
pub const SMTP_PORT: &str = "SMTP_PORT";
pub const SMTP_SECURITY: &str = "SMTP_SECURITY";
pub const SMTP_USERNAME: &str = "SMTP_USERNAME";
pub const SMTP_PASSWORD: &str = "SMTP_PASSWORD";
pub const MAIL_FROM: &str = "MAIL_FROM";
pub const APP_PUBLIC_URL: &str = "APP_PUBLIC_URL";
/// Read by `telemetry::init`, not by `Config`, because the subscriber has to
/// exist before anything else can be logged.
pub const RUST_LOG: &str = "RUST_LOG";
/// Encrypts the authenticator secrets of two-factor sign-in (GEL-258).
pub const API_TOTP_KEY: &str = "API_TOTP_KEY";
/// Comma-separated addresses of the instance operators (v0.10 "Betrieb").
pub const API_OPERATOR_EMAILS: &str = "API_OPERATOR_EMAILS";
/// Where people affected by an operator's block, delisting or disabling
/// turn to object (GEL-176): `mailto:<address>` or an `https://` URL.
pub const API_OPERATOR_CONTACT: &str = "API_OPERATOR_CONTACT";
/// `open` (default) or `invitation`: who may create an account.
pub const API_REGISTRATION: &str = "API_REGISTRATION";
/// Sign-in with Google (OpenID Connect). Both client values set: on.
pub const OIDC_GOOGLE_CLIENT_ID: &str = "OIDC_GOOGLE_CLIENT_ID";
pub const OIDC_GOOGLE_CLIENT_SECRET: &str = "OIDC_GOOGLE_CLIENT_SECRET";
/// Optional; default [`GOOGLE_ISSUER`]. Tests point it at a mock issuer.
pub const OIDC_GOOGLE_ISSUER: &str = "OIDC_GOOGLE_ISSUER";
/// `true` turns on the server directory "Entdecken" (v0.10); off by default.
pub const API_DIRECTORY: &str = "API_DIRECTORY";
/// Hours a finished data export stays downloadable (`account::export`).
pub const API_EXPORT_RETENTION_HOURS: &str = "API_EXPORT_RETENTION_HOURS";
/// Largest data export archive in bytes (`account::export`).
pub const API_EXPORT_MAX_BYTES: &str = "API_EXPORT_MAX_BYTES";
/// Days after which an unused account is deleted (`account::retention`);
/// unset: never.
pub const API_ACCOUNT_RETENTION_DAYS: &str = "API_ACCOUNT_RETENTION_DAYS";
/// Days between a person deleting their account and its purge
/// (`account::deletion`, GEL-291); `0` deletes it at once.
pub const API_ACCOUNT_DELETION_GRACE_DAYS: &str = "API_ACCOUNT_DELETION_GRACE_DAYS";
/// The age a new account must confirm it has reached (GEL-251); unset:
/// nothing is asked.
pub const API_MIN_AGE: &str = "API_MIN_AGE";

const DEFAULT_API_ADDR: &str = "0.0.0.0:8080";
const DEFAULT_READY_TIMEOUT_MS: u64 = 2000;
const DEFAULT_DB_MAX_CONNECTIONS: u32 = 20;
const DEFAULT_DB_GATEWAY_CONNECTIONS: u32 = 10;
const DEFAULT_SESSION_IDLE_HOURS: u64 = 24 * 14;
/// Ten years. Far past any sensible lifetime, and small enough that the
/// expiry arithmetic (`now + idle`, hours to seconds) cannot overflow.
const MAX_SESSION_HOURS: u64 = 24 * 365 * 10;
const DEFAULT_WS_HEARTBEAT_MS: u64 = 15_000;
const DEFAULT_WS_DEAD_MS: u64 = 30_000;
const DEFAULT_WS_REPLAY: usize = 256;
const DEFAULT_WS_IDLE_MS: u64 = 300_000;
const DEFAULT_WS_PRESENCE_TTL_MS: u64 = 45_000;
const DEFAULT_WS_TYPING_TTL_MS: u64 = 6_000;
const DEFAULT_TURN_CRED_TTL_SECS: u64 = 21_600;
const DEFAULT_MEDIA_TICKET_TTL_SECS: u64 = 30;
/// A week; at most 30 days.
const DEFAULT_EXPORT_RETENTION_HOURS: u64 = 168;
const MAX_EXPORT_RETENTION_HOURS: u64 = 720;
/// 10 GiB: the archive is built in the temporary directory first.
const DEFAULT_EXPORT_MAX_BYTES: u64 = 10 * 1024 * 1024 * 1024;
/// A year: the warnings start 30 days before, and an account used once a
/// year never gets one.
const MIN_ACCOUNT_RETENTION_DAYS: u32 = 365;
/// Ten years, as for sessions: the dates the worker reckons stay in range.
const MAX_ACCOUNT_RETENTION_DAYS: u32 = 3650;
const MAX_MIN_AGE: u8 = 99;
const DEFAULT_ACCOUNT_DELETION_GRACE_DAYS: u32 = 14;
/// A year: long enough for anyone, short enough that a deleted account
/// does not linger.
const MAX_ACCOUNT_DELETION_GRACE_DAYS: u32 = 365;

#[derive(Debug, Clone)]
pub struct Config {
    pub api_addr: SocketAddr,
    pub database_url: String,
    pub redis_url: String,
    /// Upper bound for each individual `/ready` dependency check.
    pub ready_timeout: Duration,
    pub db_max_connections: u32,
    /// Size of the gateway's own pool; `0` shares [`Self::db_max_connections`].
    pub db_gateway_connections: u32,
    /// Adds `Secure` to the session and CSRF cookies. Off by default because
    /// the Compose dev entry is plain HTTP on Caddy; set to `true` behind TLS.
    /// The gateway takes it as "the app's pages are `https://`" and refuses
    /// `http://` origins then (`gateway::origin_allowed`).
    pub cookie_secure: bool,
    /// With `cookie_secure` on, responses also carry HSTS and the shipped
    /// default passwords are refused at startup ([`refuse_public_defaults`]).
    /// With `cookie_secure` off, sign-in is only offered to loopback hosts
    /// (`http://localhost`): a session cookie without `Secure` would travel
    /// in clear text over any other network. This lets a trusted test
    /// network sign in over plain HTTP anyway.
    pub allow_plain_http: bool,
    /// Absolute lifetime of a session, counted from sign-in: the latest its
    /// database row expires through renewal. `None` (the default, GEL-83):
    /// a session in use never ends on a schedule, only `session_idle` ends
    /// it. A voice seat holds a session past either end
    /// (`auth::session::hold_for_seat`).
    pub session_ttl: Option<Duration>,
    /// Sliding idle timeout: a session that goes unused this long ends.
    /// Every use pushes the row's expiry to `now + session_idle`, never past
    /// `created_at + session_ttl` when that is set
    /// (`auth::session::touch`). Never longer than `session_ttl`.
    pub session_idle: Duration,
    /// How often the gateway sends an application heartbeat (`{"op":"h"}`).
    pub ws_heartbeat: Duration,
    /// Close a socket that has sent nothing for this long (silent death).
    pub ws_dead: Duration,
    /// Bounded Redis replay buffer per topic, for reconnect catch-up.
    pub ws_replay: usize,
    /// Per-connection idle timeout. Heartbeat is liveness only and does
    /// not reset this; after it elapses the connection is `idle`.
    pub ws_idle: Duration,
    /// Redis TTL for presence keys. Must outlive the heartbeat so an idle
    /// but connected client does not fall out of Redis.
    pub ws_presence_ttl: Duration,
    /// Redis TTL for a typing key. Clients also hide locally after this.
    pub ws_typing_ttl: Duration,
    /// Browser-facing STUN/TURN (coturn). Empty if TURN is not configured.
    pub ice_servers: Vec<IceServer>,
    /// Optional TURN REST auth secret. When set, ticket responses mint
    /// time-limited TURN credentials for the current user.
    pub turn_auth_secret: Option<String>,
    /// TURN REST credential lifetime in seconds.
    pub turn_cred_ttl: Duration,
    /// How long an SFU join ticket lives in Redis.
    pub media_ticket_ttl: Duration,
    /// MinIO / S3-compatible store for attachments. Absent in unit tests.
    pub minio: Option<MinioConfig>,
    /// Explicit opt-in for volatile storage in tests/development.
    pub allow_memory_store: bool,
    /// Request windows and daily upload bytes (issue #16).
    pub limits: Limits,
    /// GIF search through the API (Klipy). `None` turns GIFs off.
    pub gifs: Option<GifConfig>,
    /// Web Push (#243). `None` without `VAPID_PRIVATE_KEY`: no push.
    pub push: Option<PushConfig>,
    /// Link previews (#254). `None` turns them off; links still work.
    pub previews: Option<PreviewConfig>,
    /// Account mail (#195): address confirmation and password reset.
    /// `None` without `SMTP_HOST`; registration then signs in at once.
    pub mail: Option<MailConfig>,
    /// `APP_PUBLIC_URL`: where people open Gelabber. Links the API hands
    /// out (mails, beta invitations) point here. Required with account
    /// mail, optional otherwise.
    pub public_url: Option<url::Url>,
    /// `API_OPERATOR_EMAILS`, each in the form addresses are counted under
    /// (`auth::validate::canonical`). Empty: the instance has no operator.
    pub operators: HashSet<String>,
    /// `API_OPERATOR_CONTACT`. `None`: clients and mails point to the
    /// instance's imprint instead.
    pub operator_contact: Option<OperatorContact>,
    /// `API_REGISTRATION`.
    pub registration: RegistrationMode,
    /// `API_TOTP_KEY`: encrypts the secrets of two-factor sign-in. `None`:
    /// nobody can set it up.
    pub totp_key: Option<TotpKey>,
    /// Sign-in through OpenID Connect. `None` (off) unless a provider's
    /// client ID and secret are both set.
    pub oidc: Option<OidcConfig>,
    /// `API_DIRECTORY`: the server directory is on.
    pub directory: bool,
    /// `API_EXPORT_RETENTION_HOURS`: how long a finished data export can be
    /// downloaded before the archive is deleted. 1 to 720 hours.
    pub export_retention: Duration,
    /// `API_EXPORT_MAX_BYTES`: an export whose archive would be larger
    /// fails instead of filling the temporary directory.
    pub export_max_bytes: u64,
    /// `API_ACCOUNT_RETENTION_DAYS`: accounts unused this long are deleted.
    /// `None` (default): never. At least 365.
    pub account_retention_days: Option<u32>,
    /// `API_ACCOUNT_DELETION_GRACE_DAYS`, 0 to 365: how long a deleted
    /// account can still be restored. Default 14; 0 deletes it at once.
    pub account_deletion_grace_days: u32,
    /// `API_MIN_AGE`, 1 to 99: registration asks to confirm this age.
    /// `None` (default): it asks nothing.
    pub min_age: Option<u8>,
}

/// Whom people affected by an operator's measure contact
/// (`API_OPERATOR_CONTACT`), as it was configured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperatorContact {
    /// `mailto:<address>` with an ASCII domain; the address also answers
    /// replies to the mail about the measure.
    Mail(String),
    /// An `https://` page, such as a contact form.
    Web(String),
}

impl OperatorContact {
    /// The configured value: `mailto:<address>` or the URL.
    pub fn uri(&self) -> String {
        match self {
            Self::Mail(address) => format!("mailto:{address}"),
            Self::Web(url) => url.clone(),
        }
    }

    /// What a text shows: the address of a `mailto:`, or the URL.
    pub fn label(&self) -> &str {
        match self {
            Self::Mail(address) | Self::Web(address) => address,
        }
    }
}

/// Who may create an account (`API_REGISTRATION`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistrationMode {
    /// Anyone; invitation codes are ignored.
    #[default]
    Open,
    /// Only with a beta invitation or a server invite of a server that is
    /// not blocked (`operator::admission`).
    Invitation,
}

impl RegistrationMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Invitation => "invitation",
        }
    }
}

/// How the API reaches the SMTP relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpSecurity {
    /// Plain connection upgraded with STARTTLS, which must succeed (587).
    StartTls,
    /// TLS from the first byte (465).
    Tls,
    /// No encryption, for a relay on the same host or private network (25).
    None,
}

impl SmtpSecurity {
    pub fn default_port(self) -> u16 {
        match self {
            Self::StartTls => 587,
            Self::Tls => 465,
            Self::None => 25,
        }
    }
}

/// Outgoing account mail through the operator's SMTP relay.
#[derive(Clone, PartialEq, Eq)]
pub struct MailConfig {
    pub host: String,
    pub port: u16,
    pub security: SmtpSecurity,
    /// Username and password for `AUTH`, both or neither.
    pub credentials: Option<(String, String)>,
    /// `Gelabber <noreply@example.org>` or a bare address.
    pub from: String,
    /// Where people open Gelabber, without a trailing slash. Links in the
    /// mails point here, never at the `Host` of the request that caused
    /// them, which a client chooses.
    pub public_url: url::Url,
}

impl fmt::Debug for MailConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("security", &self.security)
            .field(
                "credentials",
                &self
                    .credentials
                    .as_ref()
                    .map(|(user, _)| (user, "<redacted>")),
            )
            .field("from", &self.from)
            .field("public_url", &self.public_url.as_str())
            .finish()
    }
}

/// Google's issuer, the base of its discovery document.
pub const GOOGLE_ISSUER: &str = "https://accounts.google.com";

/// Sign-in through OpenID Connect providers. Only Google is read from the
/// environment in v0.10; the rest of the code is provider-generic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OidcConfig {
    /// `APP_PUBLIC_URL`: the callback is `{public_url}/api/auth/oidc/{id}/callback`.
    pub public_url: url::Url,
    pub providers: Vec<OidcProvider>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct OidcProvider {
    /// In routes and tables: `google`.
    pub id: &'static str,
    /// Shown on buttons and under Sicherheit: `Google`.
    pub name: &'static str,
    /// Discovery base. `https://`, or `http://` on a loopback host (tests).
    pub issuer: url::Url,
    pub client_id: String,
    pub client_secret: String,
    pub scopes: &'static str,
    /// Added to the authorization URL.
    pub extra_auth_params: &'static [(&'static str, &'static str)],
}

impl fmt::Debug for OidcProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OidcProvider")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("issuer", &self.issuer.as_str())
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("scopes", &self.scopes)
            .field("extra_auth_params", &self.extra_auth_params)
            .finish()
    }
}

/// `localhost` (and `*.localhost`), `127.0.0.0/8` or `[::1]`.
pub fn is_loopback_url(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(host)) => {
            host.eq_ignore_ascii_case("localhost")
                || host.to_ascii_lowercase().ends_with(".localhost")
        }
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

#[derive(Clone, Debug)]
pub struct PushConfig {
    pub vapid: crate::push::webpush::Vapid,
    /// Hosts (and their subdomains) a subscription may point at.
    pub hosts: Vec<String>,
}

/// The API fetches the pages that messages link to (`previews::net`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewConfig {
    /// Host names never fetched, on top of single-label and local names:
    /// the hosts of `DATABASE_URL`, `REDIS_URL`, the MinIO endpoints and
    /// `TURN_URLS`, plus `API_LINK_PREVIEW_DENY_HOSTS`. Lowercase.
    pub deny_hosts: Vec<String>,
}

/// Klipy is only ever called by the API: the key stays on the server and
/// browsers load GIF bytes from `/api/gifs/media`, never from Klipy.
#[derive(Clone, PartialEq, Eq)]
pub struct GifConfig {
    pub api_key: String,
    /// `https://api.klipy.com`; tests point it at a local stand-in.
    pub api_base: String,
    /// Origins `/api/gifs/media` fetches from. Klipy's documented media
    /// hosts; anything else is refused, so the proxy cannot be aimed
    /// elsewhere.
    pub media_origins: Vec<String>,
    /// Klipy's `content_filter`: `off`, `low`, `medium` or `high`.
    pub content_filter: String,
    /// How long a search or trending page stays in Redis, shared by every
    /// user. Zero asks Klipy every time.
    pub cache_ttl: Duration,
}

impl fmt::Debug for GifConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GifConfig")
            .field("api_key", &"<redacted>")
            .field("api_base", &self.api_base)
            .field("media_origins", &self.media_origins)
            .field("content_filter", &self.content_filter)
            .field("cache_ttl", &self.cache_ttl)
            .finish()
    }
}

pub const KLIPY_API_BASE: &str = "https://api.klipy.com";
pub const KLIPY_MEDIA_ORIGINS: &[&str] = &[
    "https://static.klipy.com",
    "https://static1.klipy.com",
    "https://static2.klipy.com",
];
const DEFAULT_KLIPY_CONTENT_FILTER: &str = "medium";
const DEFAULT_KLIPY_CACHE_SECS: u64 = 600;
const KLIPY_CACHE_SECS_MAX: u64 = 86_400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinioConfig {
    /// API → MinIO (Compose: `http://minio:9000`).
    pub endpoint: String,
    /// Browser-facing host used on presigned URLs (Compose: `http://localhost:9000`).
    pub public_endpoint: String,
    pub access_key: String,
    pub secret_key: String,
    pub bucket: String,
    /// Signed in with `MINIO_ROOT_*` because `MINIO_ACCESS_KEY` is unset:
    /// a Compose file from before #196. Works, but the API holds root.
    pub root_credentials: bool,
    /// How attachment bytes reach the browser (#348).
    pub delivery: AttachmentDelivery,
}

/// `ATTACHMENT_DELIVERY`: who carries attachment bytes between the browser
/// and MinIO (#348).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AttachmentDelivery {
    /// The browser talks to MinIO itself: a presigned PUT for uploads and a
    /// redirect to a signed link for downloads. Needs `MINIO_PUBLIC_ENDPOINT`
    /// reachable from every browser (its own host on 443, deploy/README.md).
    #[default]
    Redirect,
    /// Uploads and downloads go through the API on the app's own origin;
    /// MinIO stays on the internal network and `MINIO_PUBLIC_ENDPOINT` is
    /// unused. Costs the API the bandwidth of every attachment.
    Proxy,
}

impl MinioConfig {
    /// Startup warnings for a public endpoint browsers likely cannot use.
    /// Only redirect delivery hands that endpoint to browsers; with
    /// `cookie_secure` the app runs on HTTPS for other machines, so a
    /// loopback host or plain HTTP there breaks every attachment (#348).
    pub fn public_endpoint_warnings(&self, cookie_secure: bool) -> Vec<String> {
        if self.delivery == AttachmentDelivery::Proxy {
            return Vec::new();
        }
        let fix = "set it to MinIO's own public host (deploy/README.md, MinIO on 443) or ATTACHMENT_DELIVERY=proxy";
        let mut warnings = Vec::new();
        if let Some(port) = self.public_port() {
            warnings.push(format!(
                "MINIO_PUBLIC_ENDPOINT uses port {port} instead of 443: attachments load and upload only on networks that allow this port; {fix}"
            ));
        }
        if !cookie_secure {
            return warnings;
        }
        let Ok(url) = url::Url::parse(&self.public_endpoint) else {
            return warnings;
        };
        let loopback = match url.host() {
            Some(url::Host::Domain(host)) => {
                host.eq_ignore_ascii_case("localhost")
                    || host.to_ascii_lowercase().ends_with(".localhost")
            }
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        };
        if loopback {
            warnings.push(format!(
                "MINIO_PUBLIC_ENDPOINT={} is a loopback address: browsers on other machines cannot load or upload attachments; {fix}",
                self.public_endpoint
            ));
        } else if url.scheme() == "http" {
            warnings.push(format!(
                "MINIO_PUBLIC_ENDPOINT={} is plain HTTP while the app runs on HTTPS (API_COOKIE_SECURE=true): browsers block these attachment links; {fix}",
                self.public_endpoint
            ));
        }
        warnings
    }

    /// The explicit port of an `https://` public endpoint other than 443.
    /// Attachments then load and upload only on networks that allow that
    /// port (#206). Parsed with `url` like the presigner; `Url::port` is
    /// `None` for the scheme default, so 443 never shows.
    pub fn public_port(&self) -> Option<u16> {
        url::Url::parse(&self.public_endpoint)
            .ok()
            .filter(|url| url.scheme() == "https")
            .and_then(|url| url.port())
    }
}

/// A setting that works but needs fixing. The API logs `text` at start and
/// the operators' console shows it (GEL-172) with a link to `docs`, a path
/// in the repository with its anchor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartupWarning {
    pub text: String,
    pub docs: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Missing(&'static str),
    Invalid {
        key: &'static str,
        value: String,
        reason: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(key) => write!(f, "missing required environment variable {key}"),
            Self::Invalid { key, value, reason } => {
                write!(f, "invalid value {value:?} for {key}: {reason}")
            }
        }
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_source(|key| std::env::var(key).ok())
    }

    /// What the API warns about at start, in that order.
    pub fn startup_warnings(&self) -> Vec<StartupWarning> {
        let Some(minio) = self.minio.as_ref() else {
            return Vec::new();
        };
        let mut warnings: Vec<StartupWarning> = minio
            .public_endpoint_warnings(self.cookie_secure)
            .into_iter()
            .map(|text| StartupWarning {
                text,
                docs: "deploy/README.md#minio-on-443",
            })
            .collect();
        if minio.root_credentials {
            warnings.push(StartupWarning {
                text: "signed in to MinIO as root (MINIO_ROOT_USER): set MINIO_APP_PASSWORD and update deploy/compose so the API uses its bucket-scoped user (deploy/README.md, MinIO user)".to_owned(),
                docs: "deploy/README.md#minio-user",
            });
        }
        warnings
    }

    /// Builds the config from an arbitrary lookup so tests do not have to
    /// mutate process-global environment variables.
    pub fn from_source(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |key: &str| lookup(key).filter(|value| !value.trim().is_empty());

        let api_addr_raw = get(API_ADDR).unwrap_or_else(|| DEFAULT_API_ADDR.to_owned());
        let api_addr = api_addr_raw
            .parse::<SocketAddr>()
            .map_err(|err| invalid(API_ADDR, &api_addr_raw, err))?;

        let database_url = get(DATABASE_URL).ok_or(ConfigError::Missing(DATABASE_URL))?;
        let redis_url = get(REDIS_URL).ok_or(ConfigError::Missing(REDIS_URL))?;

        let ready_timeout_ms = match get(API_READY_TIMEOUT_MS) {
            Some(raw) => parse_positive::<u64>(API_READY_TIMEOUT_MS, &raw)?,
            None => DEFAULT_READY_TIMEOUT_MS,
        };

        let db_max_connections = match get(API_DB_MAX_CONNECTIONS) {
            Some(raw) => parse_positive::<u32>(API_DB_MAX_CONNECTIONS, &raw)?,
            None => DEFAULT_DB_MAX_CONNECTIONS,
        };

        let db_gateway_connections = match get(API_DB_GATEWAY_CONNECTIONS) {
            Some(raw) => raw
                .trim()
                .parse::<u32>()
                .map_err(|err| invalid(API_DB_GATEWAY_CONNECTIONS, &raw, err))?,
            None => DEFAULT_DB_GATEWAY_CONNECTIONS,
        };

        let cookie_secure = match get(API_COOKIE_SECURE) {
            Some(raw) => parse_bool(API_COOKIE_SECURE, &raw)?,
            None => false,
        };
        let allow_plain_http = match get(API_ALLOW_PLAIN_HTTP) {
            Some(raw) => parse_bool(API_ALLOW_PLAIN_HTTP, &raw)?,
            None => false,
        };

        let session_ttl_hours = match get(API_SESSION_TTL_HOURS) {
            Some(raw) => {
                let hours = parse_positive::<u64>(API_SESSION_TTL_HOURS, &raw)?;
                if hours > MAX_SESSION_HOURS {
                    return Err(invalid(
                        API_SESSION_TTL_HOURS,
                        &raw,
                        "must be at most 87600 (ten years)",
                    ));
                }
                Some(hours)
            }
            None => None,
        };
        // The default shrinks to a short configured TTL; an explicit idle
        // timeout longer than the TTL would never take effect, so it is a
        // configuration mistake.
        let session_idle_hours = match get(API_SESSION_IDLE_HOURS) {
            Some(raw) => {
                let hours = parse_positive::<u64>(API_SESSION_IDLE_HOURS, &raw)?;
                if hours > MAX_SESSION_HOURS {
                    return Err(invalid(
                        API_SESSION_IDLE_HOURS,
                        &raw,
                        "must be at most 87600 (ten years)",
                    ));
                }
                if session_ttl_hours.is_some_and(|ttl| hours > ttl) {
                    return Err(invalid(
                        API_SESSION_IDLE_HOURS,
                        &raw,
                        "must not be greater than API_SESSION_TTL_HOURS",
                    ));
                }
                hours
            }
            None => session_ttl_hours.map_or(DEFAULT_SESSION_IDLE_HOURS, |ttl| {
                DEFAULT_SESSION_IDLE_HOURS.min(ttl)
            }),
        };

        let ws_heartbeat_ms = match get(API_WS_HEARTBEAT_MS) {
            Some(raw) => parse_positive::<u64>(API_WS_HEARTBEAT_MS, &raw)?,
            None => DEFAULT_WS_HEARTBEAT_MS,
        };
        let ws_dead_ms = match get(API_WS_DEAD_MS) {
            Some(raw) => parse_positive::<u64>(API_WS_DEAD_MS, &raw)?,
            None => DEFAULT_WS_DEAD_MS,
        };
        if ws_dead_ms <= ws_heartbeat_ms {
            return Err(invalid(
                API_WS_DEAD_MS,
                &ws_dead_ms.to_string(),
                "must be greater than API_WS_HEARTBEAT_MS",
            ));
        }
        let ws_replay = match get(API_WS_REPLAY) {
            Some(raw) => parse_positive::<usize>(API_WS_REPLAY, &raw)?,
            None => DEFAULT_WS_REPLAY,
        };
        let ws_idle_ms = match get(API_WS_IDLE_MS) {
            Some(raw) => parse_positive::<u64>(API_WS_IDLE_MS, &raw)?,
            None => DEFAULT_WS_IDLE_MS,
        };
        let ws_presence_ttl_ms = match get(API_WS_PRESENCE_TTL_MS) {
            Some(raw) => parse_positive::<u64>(API_WS_PRESENCE_TTL_MS, &raw)?,
            None => DEFAULT_WS_PRESENCE_TTL_MS,
        };
        if ws_presence_ttl_ms <= ws_heartbeat_ms {
            return Err(invalid(
                API_WS_PRESENCE_TTL_MS,
                &ws_presence_ttl_ms.to_string(),
                "must be greater than API_WS_HEARTBEAT_MS",
            ));
        }
        let ws_typing_ttl_ms = match get(API_WS_TYPING_TTL_MS) {
            Some(raw) => parse_positive::<u64>(API_WS_TYPING_TTL_MS, &raw)?,
            None => DEFAULT_WS_TYPING_TTL_MS,
        };

        let ice_servers = parse_ice_servers(
            get(TURN_URLS).as_deref(),
            get(TURN_USERNAME).as_deref(),
            get(TURN_PASSWORD).as_deref(),
        );
        let turn_auth_secret = parse_turn_auth_secret(get(TURN_AUTH_SECRET))?;
        let turn_cred_ttl_secs = match get(TURN_CRED_TTL_SECS) {
            Some(raw) => parse_positive::<u64>(TURN_CRED_TTL_SECS, &raw)?,
            None => DEFAULT_TURN_CRED_TTL_SECS,
        };
        let media_ticket_ttl_secs = match get(MEDIA_TICKET_TTL_SECS) {
            Some(raw) => parse_positive::<u64>(MEDIA_TICKET_TTL_SECS, &raw)?,
            None => DEFAULT_MEDIA_TICKET_TTL_SECS,
        };
        let minio = parse_minio(&get)?;
        let allow_memory_store = match get(API_ALLOW_MEMORY_STORE) {
            Some(raw) => parse_bool(API_ALLOW_MEMORY_STORE, &raw)?,
            None => false,
        };
        let limits = parse_limits(&get)?;
        let gifs = parse_gifs(&get)?;
        let push = parse_push(&get)?;
        let previews = parse_previews(&get, &[&database_url, &redis_url], minio.as_ref())?;
        let public_url = parse_public_url(&get, cookie_secure)?;
        let mail = parse_mail(&get, public_url.as_ref())?;
        let operators = parse_operators(&get)?;
        let operator_contact = parse_operator_contact(&get)?;
        let registration = match get(API_REGISTRATION) {
            Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                "open" => RegistrationMode::Open,
                "invitation" => RegistrationMode::Invitation,
                _ => {
                    return Err(invalid(
                        API_REGISTRATION,
                        &raw,
                        "expected open or invitation",
                    ));
                }
            },
            None => RegistrationMode::Open,
        };
        let oidc = parse_oidc(&get, public_url.as_ref())?;
        let directory = match get(API_DIRECTORY) {
            Some(raw) => parse_bool(API_DIRECTORY, &raw)?,
            None => false,
        };
        let export_retention_hours = match get(API_EXPORT_RETENTION_HOURS) {
            Some(raw) => {
                let hours = parse_positive::<u64>(API_EXPORT_RETENTION_HOURS, &raw)?;
                if hours > MAX_EXPORT_RETENTION_HOURS {
                    return Err(invalid(
                        API_EXPORT_RETENTION_HOURS,
                        &raw,
                        "must be at most 720 (30 days)",
                    ));
                }
                hours
            }
            None => DEFAULT_EXPORT_RETENTION_HOURS,
        };
        let export_max_bytes = match get(API_EXPORT_MAX_BYTES) {
            Some(raw) => parse_positive::<u64>(API_EXPORT_MAX_BYTES, &raw)?,
            None => DEFAULT_EXPORT_MAX_BYTES,
        };
        let account_retention_days = match get(API_ACCOUNT_RETENTION_DAYS) {
            Some(raw) => {
                let days = raw
                    .trim()
                    .parse::<u32>()
                    .map_err(|err| invalid(API_ACCOUNT_RETENTION_DAYS, &raw, err))?;
                if days < MIN_ACCOUNT_RETENTION_DAYS {
                    return Err(invalid(
                        API_ACCOUNT_RETENTION_DAYS,
                        &raw,
                        "must be at least 365 days; leave it empty to keep accounts",
                    ));
                }
                if days > MAX_ACCOUNT_RETENTION_DAYS {
                    return Err(invalid(
                        API_ACCOUNT_RETENTION_DAYS,
                        &raw,
                        "must be at most 3650 days; leave it empty to keep accounts",
                    ));
                }
                Some(days)
            }
            None => None,
        };
        let account_deletion_grace_days = match get(API_ACCOUNT_DELETION_GRACE_DAYS) {
            Some(raw) => {
                let days = raw
                    .trim()
                    .parse::<u32>()
                    .map_err(|err| invalid(API_ACCOUNT_DELETION_GRACE_DAYS, &raw, err))?;
                if days > MAX_ACCOUNT_DELETION_GRACE_DAYS {
                    return Err(invalid(
                        API_ACCOUNT_DELETION_GRACE_DAYS,
                        &raw,
                        "must be at most 365 days; 0 deletes accounts at once",
                    ));
                }
                days
            }
            None => DEFAULT_ACCOUNT_DELETION_GRACE_DAYS,
        };
        let totp_key = match get(API_TOTP_KEY) {
            Some(raw) => Some(TotpKey::parse(&raw).ok_or_else(|| {
                invalid(
                    API_TOTP_KEY,
                    "<redacted>",
                    "expected 64 hex characters (openssl rand -hex 32)",
                )
            })?),
            None => None,
        };
        let min_age = match get(API_MIN_AGE) {
            Some(raw) => {
                let age = parse_positive::<u8>(API_MIN_AGE, &raw)?;
                if age > MAX_MIN_AGE {
                    return Err(invalid(API_MIN_AGE, &raw, "must be at most 99"));
                }
                Some(age)
            }
            None => None,
        };
        if cookie_secure {
            refuse_public_defaults(
                &database_url,
                minio.as_ref(),
                get(TURN_PASSWORD).as_deref(),
                turn_auth_secret.is_some(),
            )?;
        }

        Ok(Self {
            api_addr,
            database_url,
            redis_url,
            ready_timeout: Duration::from_millis(ready_timeout_ms),
            db_max_connections,
            db_gateway_connections,
            cookie_secure,
            allow_plain_http,
            session_ttl: session_ttl_hours.map(|hours| Duration::from_secs(hours * 3600)),
            session_idle: Duration::from_secs(session_idle_hours * 3600),
            ws_heartbeat: Duration::from_millis(ws_heartbeat_ms),
            ws_dead: Duration::from_millis(ws_dead_ms),
            ws_replay,
            ws_idle: Duration::from_millis(ws_idle_ms),
            ws_presence_ttl: Duration::from_millis(ws_presence_ttl_ms),
            ws_typing_ttl: Duration::from_millis(ws_typing_ttl_ms),
            ice_servers,
            turn_auth_secret,
            turn_cred_ttl: Duration::from_secs(turn_cred_ttl_secs),
            media_ticket_ttl: Duration::from_secs(media_ticket_ttl_secs),
            minio,
            allow_memory_store,
            limits,
            gifs,
            push,
            previews,
            mail,
            public_url,
            operators,
            operator_contact,
            registration,
            totp_key,
            oidc,
            directory,
            export_retention: Duration::from_secs(export_retention_hours * 3600),
            export_max_bytes,
            account_retention_days,
            account_deletion_grace_days,
            min_age,
        })
    }
}

/// `APP_PUBLIC_URL`, parsed once for every link the API hands out.
fn parse_public_url(
    get: &impl Fn(&str) -> Option<String>,
    cookie_secure: bool,
) -> Result<Option<url::Url>, ConfigError> {
    let Some(raw_url) = get(APP_PUBLIC_URL) else {
        return Ok(None);
    };
    let public_url = url::Url::parse(raw_url.trim())
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
        .filter(|url| url.query().is_none() && url.fragment().is_none())
        .ok_or_else(|| invalid(APP_PUBLIC_URL, &raw_url, "expected an http(s) URL"))?;
    if cookie_secure && public_url.scheme() != "https" {
        return Err(invalid(
            APP_PUBLIC_URL,
            &raw_url,
            format!("must be https:// while {API_COOKIE_SECURE}=true"),
        ));
    }
    Ok(Some(public_url))
}

/// `API_OPERATOR_EMAILS`: comma-separated, empty entries skipped. Each entry
/// follows the sign-in rules for an address (`auth::validate::email`); one
/// that does not fails startup rather than leaving an operator locked out.
fn parse_operators(get: &impl Fn(&str) -> Option<String>) -> Result<HashSet<String>, ConfigError> {
    let mut operators = HashSet::new();
    for entry in get(API_OPERATOR_EMAILS).unwrap_or_default().split(',') {
        if entry.trim().is_empty() {
            continue;
        }
        let mut errors = crate::error::FieldErrors::new();
        let Some(email) = crate::auth::validate::email(entry, &mut errors) else {
            return Err(invalid(
                API_OPERATOR_EMAILS,
                entry.trim(),
                "expected comma-separated e-mail addresses",
            ));
        };
        operators.insert(crate::auth::validate::canonical(&email));
    }
    Ok(operators)
}

/// `API_OPERATOR_CONTACT`: `mailto:` with one address that mail can be
/// sent to (it becomes the mails' `Reply-To`), or an `https://` URL with a
/// host. Anything else fails startup: a contact nobody can reach would leave
/// the people a measure affects without one.
fn parse_operator_contact(
    get: &impl Fn(&str) -> Option<String>,
) -> Result<Option<OperatorContact>, ConfigError> {
    let Some(raw) = get(API_OPERATOR_CONTACT) else {
        return Ok(None);
    };
    let value = raw.trim();
    let refused = || {
        invalid(
            API_OPERATOR_CONTACT,
            &raw,
            "expected mailto:<address> or an https:// URL",
        )
    };
    if let Some(address) = value.strip_prefix("mailto:") {
        // A host name, so no `?subject=` or `#` rides along into Reply-To.
        let host_name = address.rsplit_once('@').is_some_and(|(_, domain)| {
            domain.contains('.')
                && domain
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        });
        if !host_name || address.parse::<lettre::Address>().is_err() {
            return Err(refused());
        }
        return Ok(Some(OperatorContact::Mail(address.to_owned())));
    }
    url::Url::parse(value)
        .ok()
        .filter(|url| url.scheme() == "https" && url.host_str().is_some())
        .ok_or_else(refused)?;
    Ok(Some(OperatorContact::Web(value.to_owned())))
}

/// `OIDC_GOOGLE_*`. Both client values unset: off. Needs `APP_PUBLIC_URL`,
/// where the provider sends people back. No network here: discovery is
/// fetched on the first sign-in.
fn parse_oidc(
    get: &impl Fn(&str) -> Option<String>,
    public_url: Option<&url::Url>,
) -> Result<Option<OidcConfig>, ConfigError> {
    let (client_id, client_secret) =
        match (get(OIDC_GOOGLE_CLIENT_ID), get(OIDC_GOOGLE_CLIENT_SECRET)) {
            (None, None) => return Ok(None),
            (Some(id), Some(secret)) => (id.trim().to_owned(), secret.trim().to_owned()),
            (Some(_), None) => return Err(ConfigError::Missing(OIDC_GOOGLE_CLIENT_SECRET)),
            (None, Some(_)) => return Err(ConfigError::Missing(OIDC_GOOGLE_CLIENT_ID)),
        };
    let public_url = public_url
        .cloned()
        .ok_or(ConfigError::Missing(APP_PUBLIC_URL))?;
    let raw_issuer = get(OIDC_GOOGLE_ISSUER).unwrap_or_else(|| GOOGLE_ISSUER.to_owned());
    let issuer = url::Url::parse(raw_issuer.trim())
        .ok()
        .filter(|url| url.host_str().is_some())
        .filter(|url| url.query().is_none() && url.fragment().is_none())
        .filter(|url| url.scheme() == "https" || (url.scheme() == "http" && is_loopback_url(url)))
        .ok_or_else(|| {
            invalid(
                OIDC_GOOGLE_ISSUER,
                &raw_issuer,
                "expected an https:// URL (http:// only on a loopback host)",
            )
        })?;
    Ok(Some(OidcConfig {
        public_url,
        providers: vec![OidcProvider {
            id: "google",
            name: "Google",
            issuer,
            client_id,
            client_secret,
            scopes: "openid email profile",
            extra_auth_params: &[("prompt", "select_account")],
        }],
    }))
}

fn parse_mail(
    get: &impl Fn(&str) -> Option<String>,
    public_url: Option<&url::Url>,
) -> Result<Option<MailConfig>, ConfigError> {
    let Some(host) = get(SMTP_HOST).map(|host| host.trim().to_owned()) else {
        return Ok(None);
    };
    let security = match get(SMTP_SECURITY) {
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "starttls" => SmtpSecurity::StartTls,
            "tls" => SmtpSecurity::Tls,
            "none" => SmtpSecurity::None,
            _ => {
                return Err(invalid(
                    SMTP_SECURITY,
                    &raw,
                    "expected starttls, tls or none",
                ));
            }
        },
        None => SmtpSecurity::StartTls,
    };
    let port = match get(SMTP_PORT) {
        Some(raw) => parse_positive::<u16>(SMTP_PORT, &raw)?,
        None => security.default_port(),
    };
    let credentials = match (get(SMTP_USERNAME), get(SMTP_PASSWORD)) {
        (None, None) => None,
        (Some(user), Some(password)) => Some((user.trim().to_owned(), password)),
        (Some(_), None) => return Err(ConfigError::Missing(SMTP_PASSWORD)),
        (None, Some(_)) => return Err(ConfigError::Missing(SMTP_USERNAME)),
    };
    if security == SmtpSecurity::None && credentials.is_some() {
        return Err(invalid(
            SMTP_SECURITY,
            "none",
            "refusing to send SMTP_PASSWORD unencrypted; use starttls or tls",
        ));
    }
    let from = get(MAIL_FROM).ok_or(ConfigError::Missing(MAIL_FROM))?;
    let from = from.trim().to_owned();
    if from.parse::<lettre::message::Mailbox>().is_err() {
        return Err(invalid(
            MAIL_FROM,
            &from,
            "expected an address like noreply@example.org or Gelabber <noreply@example.org>",
        ));
    }
    let public_url = public_url
        .cloned()
        .ok_or(ConfigError::Missing(APP_PUBLIC_URL))?;
    Ok(Some(MailConfig {
        host,
        port,
        security,
        credentials,
        from,
        public_url,
    }))
}

fn parse_push(get: &impl Fn(&str) -> Option<String>) -> Result<Option<PushConfig>, ConfigError> {
    let Some(private) = get(VAPID_PRIVATE_KEY).filter(|raw| !raw.trim().is_empty()) else {
        return Ok(None);
    };
    let subject = get(VAPID_SUBJECT).unwrap_or_default();
    let subject = subject.trim();
    if !(subject.starts_with("mailto:") || subject.starts_with("https://")) {
        return Err(invalid(
            VAPID_SUBJECT,
            subject,
            "set a mailto: or https:// contact for the push services",
        ));
    }
    let vapid = crate::push::webpush::Vapid::parse(&private, subject).ok_or_else(|| {
        invalid(
            VAPID_PRIVATE_KEY,
            "<redacted>",
            "expected a base64url P-256 private key (gelabber-api vapid-keys)",
        )
    })?;
    // Empty, as Compose passes an unset variable: the default services.
    let hosts = match get(PUSH_ALLOWED_HOSTS).filter(|raw| !raw.trim().is_empty()) {
        Some(raw) => raw
            .split(',')
            .map(|host| host.trim().to_ascii_lowercase())
            .filter(|host| !host.is_empty())
            .collect(),
        None => DEFAULT_PUSH_HOSTS.iter().map(|h| (*h).to_owned()).collect(),
    };
    Ok(Some(PushConfig { vapid, hosts }))
}

/// On unless `API_LINK_PREVIEWS=false`.
fn parse_previews(
    get: &impl Fn(&str) -> Option<String>,
    internal_urls: &[&str],
    minio: Option<&MinioConfig>,
) -> Result<Option<PreviewConfig>, ConfigError> {
    let enabled = match get(API_LINK_PREVIEWS) {
        Some(raw) => parse_bool(API_LINK_PREVIEWS, &raw)?,
        None => true,
    };
    if !enabled {
        return Ok(None);
    }
    let mut deny_hosts: Vec<String> = Vec::new();
    let mut add = |host: &str| {
        let host = host
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if !host.is_empty() && !deny_hosts.contains(&host) {
            deny_hosts.push(host);
        }
    };
    let endpoints = minio
        .map(|m| [m.endpoint.as_str(), m.public_endpoint.as_str()])
        .unwrap_or_default();
    for url in internal_urls.iter().chain(endpoints.iter()) {
        if let Some(host) = url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
        {
            add(&host);
        }
    }
    // `turn:host:port?transport=udp`, `turns:[v6]:port`: no `//`, so by
    // hand. That also takes the `turn://host` form some operators write,
    // and `stun:` entries alike.
    for turn in get(TURN_URLS).unwrap_or_default().split(',') {
        add(ice_url_host(turn));
    }
    for host in get(API_LINK_PREVIEW_DENY_HOSTS)
        .unwrap_or_default()
        .split(',')
    {
        add(host);
    }
    Ok(Some(PreviewConfig { deny_hosts }))
}

/// The host of one `TURN_URLS` entry, without brackets: `turn:h:3478`,
/// `turns:[2001:db8::1]:5349?transport=tcp` and `turn://h:3478` all name
/// `h` or the v6 address. Empty when there is no host.
fn ice_url_host(url: &str) -> &str {
    let rest = url.trim().split_once(':').map_or("", |(_, rest)| rest);
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let rest = rest.split('?').next().unwrap_or("");
    let rest = rest.split('/').next().unwrap_or("");
    if let Some(v6) = rest.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        rest.split(':').next().unwrap_or("")
    }
}

fn parse_gifs(get: &impl Fn(&str) -> Option<String>) -> Result<Option<GifConfig>, ConfigError> {
    let Some(api_key) = get(KLIPY_API_KEY).map(|key| key.trim().to_owned()) else {
        return Ok(None);
    };
    // The key is a path segment of every Klipy URL.
    if !api_key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ConfigError::Invalid {
            key: KLIPY_API_KEY,
            value: "<redacted>".to_owned(),
            reason: "expected letters, digits, '-' or '_'".to_owned(),
        });
    }
    let content_filter = match get(KLIPY_CONTENT_FILTER) {
        Some(raw) => {
            let value = raw.trim().to_ascii_lowercase();
            if !["off", "low", "medium", "high"].contains(&value.as_str()) {
                return Err(invalid(
                    KLIPY_CONTENT_FILTER,
                    &raw,
                    "expected off, low, medium or high",
                ));
            }
            value
        }
        None => DEFAULT_KLIPY_CONTENT_FILTER.to_owned(),
    };
    let cache_secs = match get(KLIPY_CACHE_SECS) {
        Some(raw) => {
            let secs = parse_u64_allow_zero(KLIPY_CACHE_SECS, &raw)?;
            if secs > KLIPY_CACHE_SECS_MAX {
                return Err(invalid(
                    KLIPY_CACHE_SECS,
                    &raw,
                    "expected at most 86400 (one day)",
                ));
            }
            secs
        }
        None => DEFAULT_KLIPY_CACHE_SECS,
    };
    Ok(Some(GifConfig {
        api_key,
        api_base: KLIPY_API_BASE.to_owned(),
        media_origins: KLIPY_MEDIA_ORIGINS
            .iter()
            .map(|o| (*o).to_owned())
            .collect(),
        content_filter,
        cache_ttl: Duration::from_secs(cache_secs),
    }))
}

fn parse_limits(get: &impl Fn(&str) -> Option<String>) -> Result<Limits, ConfigError> {
    let defaults = Limits::default();
    let auth_per_min = match get(API_RATE_AUTH_PER_MIN) {
        Some(raw) => parse_u32_allow_zero(API_RATE_AUTH_PER_MIN, &raw)?,
        None => defaults.auth_per_min,
    };
    let api_per_min = match get(API_RATE_API_PER_MIN) {
        Some(raw) => parse_u32_allow_zero(API_RATE_API_PER_MIN, &raw)?,
        None => defaults.api_per_min,
    };
    let msg_per_min = match get(API_RATE_MSG_PER_MIN) {
        Some(raw) => parse_u32_allow_zero(API_RATE_MSG_PER_MIN, &raw)?,
        None => defaults.msg_per_min,
    };
    let upload_per_hour = match get(API_RATE_UPLOAD_PER_HOUR) {
        Some(raw) => parse_u32_allow_zero(API_RATE_UPLOAD_PER_HOUR, &raw)?,
        None => defaults.upload_per_hour,
    };
    let upload_bytes_per_day = match get(API_UPLOAD_QUOTA_BYTES_PER_DAY) {
        Some(raw) => parse_u64_allow_zero(API_UPLOAD_QUOTA_BYTES_PER_DAY, &raw)?,
        None => defaults.upload_bytes_per_day,
    };
    let attachments = match get(API_ATTACHMENT_MAX_MB) {
        Some(raw) => {
            let mb = parse_positive::<u64>(API_ATTACHMENT_MAX_MB, &raw)?;
            if mb > AttachmentLimits::FILE_MB_MAX {
                return Err(invalid(
                    API_ATTACHMENT_MAX_MB,
                    &raw,
                    "must be at most 1024 (1 GiB)",
                ));
            }
            AttachmentLimits::from_file_mb(mb)
        }
        None => defaults.attachments,
    };
    let login_failures_per_account = match get(API_RATE_LOGIN_FAILURES_PER_ACCOUNT) {
        Some(raw) => parse_u32_allow_zero(API_RATE_LOGIN_FAILURES_PER_ACCOUNT, &raw)?,
        None => defaults.login_failures_per_account,
    };
    let login_failures_ceiling = match get(API_RATE_LOGIN_FAILURES_ACCOUNT_CEILING) {
        Some(raw) => parse_u32_allow_zero(API_RATE_LOGIN_FAILURES_ACCOUNT_CEILING, &raw)?,
        None => defaults.login_failures_ceiling,
    };
    let gif_per_min = match get(API_RATE_GIF_PER_MIN) {
        Some(raw) => parse_u32_allow_zero(API_RATE_GIF_PER_MIN, &raw)?,
        None => defaults.gif_per_min,
    };
    let gif_media_per_min = match get(API_RATE_GIF_MEDIA_PER_MIN) {
        Some(raw) => parse_u32_allow_zero(API_RATE_GIF_MEDIA_PER_MIN, &raw)?,
        None => defaults.gif_media_per_min,
    };
    let preview_per_min = match get(API_RATE_PREVIEW_PER_MIN) {
        Some(raw) => parse_u32_allow_zero(API_RATE_PREVIEW_PER_MIN, &raw)?,
        None => defaults.preview_per_min,
    };
    let ws_frames = parse_frame_rate(
        get,
        (API_RATE_WS_FRAMES_PER_MIN, API_RATE_WS_FRAMES_BURST),
        defaults.ws_frames,
    )?;
    let ws_typing = parse_frame_rate(
        get,
        (API_RATE_WS_TYPING_PER_MIN, API_RATE_WS_TYPING_BURST),
        defaults.ws_typing,
    )?;
    let ws_sig = parse_frame_rate(
        get,
        (API_RATE_WS_SIG_PER_MIN, API_RATE_WS_SIG_BURST),
        defaults.ws_sig,
    )?;
    let ws_presence = parse_frame_rate(
        get,
        (API_RATE_WS_PRESENCE_PER_MIN, API_RATE_WS_PRESENCE_BURST),
        defaults.ws_presence,
    )?;
    Ok(Limits {
        auth_per_min,
        api_per_min,
        msg_per_min,
        upload_per_hour,
        upload_bytes_per_day,
        attachments,
        login_failures_per_account,
        login_failures_ceiling,
        gif_per_min,
        gif_media_per_min,
        preview_per_min,
        ws_frames,
        ws_typing,
        ws_sig,
        ws_presence,
    })
}

/// A per-socket budget: refill per minute (`0` turns it off) and a burst of
/// at least one frame.
fn parse_frame_rate(
    get: &impl Fn(&str) -> Option<String>,
    (per_min_key, burst_key): (&'static str, &'static str),
    defaults: FrameRate,
) -> Result<FrameRate, ConfigError> {
    let per_min = match get(per_min_key) {
        Some(raw) => parse_u32_allow_zero(per_min_key, &raw)?,
        None => defaults.per_min,
    };
    let burst = match get(burst_key) {
        Some(raw) => parse_positive::<u32>(burst_key, &raw)?,
        None => defaults.burst,
    };
    Ok(FrameRate { per_min, burst })
}

fn parse_u32_allow_zero(key: &'static str, raw: &str) -> Result<u32, ConfigError> {
    raw.trim()
        .parse::<u32>()
        .map_err(|err| invalid(key, raw, err))
}

fn parse_u64_allow_zero(key: &'static str, raw: &str) -> Result<u64, ConfigError> {
    raw.trim()
        .parse::<u64>()
        .map_err(|err| invalid(key, raw, err))
}

fn parse_minio(get: &impl Fn(&str) -> Option<String>) -> Result<Option<MinioConfig>, ConfigError> {
    let endpoint = get(MINIO_ENDPOINT);
    // Bucket-scoped keys (#196) win. Root stays accepted so a new image under
    // an old Compose file (Watchtower) keeps working until the operator
    // switches over.
    let (user, password, root_credentials) = match get(MINIO_ACCESS_KEY) {
        Some(user) => match get(MINIO_SECRET_KEY) {
            Some(password) => (Some(user), Some(password), false),
            None => return Err(ConfigError::Missing(MINIO_SECRET_KEY)),
        },
        // A lone secret would otherwise fall back to root unnoticed.
        None if get(MINIO_SECRET_KEY).is_some() => {
            return Err(ConfigError::Missing(MINIO_ACCESS_KEY));
        }
        None => (get(MINIO_ROOT_USER), get(MINIO_ROOT_PASSWORD), true),
    };
    let bucket = get(MINIO_BUCKET);
    let delivery = match get(ATTACHMENT_DELIVERY) {
        None => AttachmentDelivery::Redirect,
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "redirect" => AttachmentDelivery::Redirect,
            "proxy" => AttachmentDelivery::Proxy,
            _ => {
                return Err(invalid(
                    ATTACHMENT_DELIVERY,
                    &raw,
                    "expected redirect or proxy",
                ));
            }
        },
    };
    match (endpoint, user, password, bucket) {
        (None, None, None, None) => Ok(None),
        (Some(endpoint), Some(access_key), Some(secret_key), Some(bucket)) => {
            if !endpoint.starts_with("http://") && !endpoint.starts_with("https://") {
                return Err(invalid(MINIO_ENDPOINT, &endpoint, "must be an http(s) URL"));
            }
            let public_endpoint = get(MINIO_PUBLIC_ENDPOINT).unwrap_or_else(|| endpoint.clone());
            if !public_endpoint.starts_with("http://") && !public_endpoint.starts_with("https://") {
                return Err(invalid(
                    MINIO_PUBLIC_ENDPOINT,
                    &public_endpoint,
                    "must be an http(s) URL",
                ));
            }
            Ok(Some(MinioConfig {
                endpoint,
                public_endpoint,
                access_key,
                secret_key,
                bucket,
                root_credentials,
                delivery,
            }))
        }
        _ => Err(ConfigError::Missing(MINIO_ENDPOINT)),
    }
}

fn parse_bool(key: &'static str, raw: &str) -> Result<bool, ConfigError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(invalid(key, raw, "expected true or false")),
    }
}

fn parse_positive<T>(key: &'static str, raw: &str) -> Result<T, ConfigError>
where
    T: std::str::FromStr + PartialOrd + Default,
    T::Err: fmt::Display,
{
    let value = raw
        .trim()
        .parse::<T>()
        .map_err(|err| invalid(key, raw, err))?;
    if value <= T::default() {
        return Err(invalid(key, raw, "must be greater than zero"));
    }
    Ok(value)
}

/// Public Compose fallback this change removes. REST mode must not turn on
/// with a secret that shipped in the repo.
const PUBLIC_TURN_AUTH_SECRET: &str = "gelabberturnsecret";

/// Empty (and the retired public default) keep static `TURN_USERNAME` /
/// `TURN_PASSWORD`. A private secret turns on coturn REST credentials.
fn parse_turn_auth_secret(raw: Option<String>) -> Result<Option<String>, ConfigError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let secret = raw.trim();
    if secret.is_empty() {
        return Ok(None);
    }
    if secret == PUBLIC_TURN_AUTH_SECRET {
        return Err(invalid(
            TURN_AUTH_SECRET,
            secret,
            "refusing the public default; unset TURN_AUTH_SECRET for static TURN credentials, or set a private secret shared by the API and coturn",
        ));
    }
    Ok(Some(secret.to_owned()))
}

/// Passwords that shipped in `deploy/compose/*.example` and as Compose
/// fallbacks before v0.6. Anyone who read the repository knows them.
const PUBLIC_POSTGRES_PASSWORDS: &[&str] = &["gelabber", "change-me"];
const PUBLIC_MINIO_ROOT_PASSWORDS: &[&str] = &["gelabbergelabber", "change-me-minio"];
const PUBLIC_TURN_PASSWORDS: &[&str] = &["gelabberturn", "change-me-turn"];

/// A deployment behind TLS (`API_COOKIE_SECURE=true`) is reachable from
/// elsewhere, so it must not run on the public defaults: with them the
/// database, every attachment in MinIO and the TURN relay are open to whoever
/// reaches those ports. Plain-HTTP development on localhost keeps them.
/// The values themselves are not echoed in the error.
fn refuse_public_defaults(
    database_url: &str,
    minio: Option<&MinioConfig>,
    turn_password: Option<&str>,
    turn_rest: bool,
) -> Result<(), ConfigError> {
    let refuse = |key: &'static str| ConfigError::Invalid {
        key,
        value: "<public default>".to_owned(),
        reason: format!(
            "refusing a password from the repository while {API_COOKIE_SECURE}=true; set a private one (see deploy/README.md)"
        ),
    };
    let db_password = url::Url::parse(database_url)
        .ok()
        .and_then(|url| url.password().map(str::to_owned));
    if db_password.is_some_and(|password| PUBLIC_POSTGRES_PASSWORDS.contains(&password.as_str())) {
        return Err(refuse(DATABASE_URL));
    }
    if let Some(minio) = minio
        && PUBLIC_MINIO_ROOT_PASSWORDS.contains(&minio.secret_key.as_str())
    {
        return Err(refuse(if minio.root_credentials {
            MINIO_ROOT_PASSWORD
        } else {
            MINIO_SECRET_KEY
        }));
    }
    // REST mode never hands out the static password.
    if !turn_rest
        && turn_password.is_some_and(|password| PUBLIC_TURN_PASSWORDS.contains(&password.trim()))
    {
        return Err(refuse(TURN_PASSWORD));
    }
    Ok(())
}

fn invalid(key: &'static str, value: &str, reason: impl fmt::Display) -> ConfigError {
    ConfigError::Invalid {
        key,
        value: value.to_owned(),
        reason: reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn source(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn applies_defaults() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
        ]))
        .expect("valid config");

        assert_eq!(config.api_addr, "0.0.0.0:8080".parse().unwrap());
        assert_eq!(config.ready_timeout, Duration::from_millis(2000));
        assert_eq!(config.db_max_connections, 20);
        assert_eq!(config.db_gateway_connections, 10);
        assert!(!config.cookie_secure);
        // No absolute lifetime by default (GEL-83): a session in use stays.
        assert_eq!(config.session_ttl, None);
        assert_eq!(config.session_idle, Duration::from_secs(14 * 24 * 3600));
        assert_eq!(config.ws_heartbeat, Duration::from_millis(15_000));
        assert_eq!(config.ws_dead, Duration::from_millis(30_000));
        assert_eq!(config.ws_replay, 256);
        assert_eq!(config.ws_idle, Duration::from_millis(300_000));
        assert_eq!(config.ws_presence_ttl, Duration::from_millis(45_000));
        assert_eq!(config.ws_typing_ttl, Duration::from_millis(6_000));
        assert!(config.ice_servers.is_empty());
        assert_eq!(config.turn_auth_secret, None);
        assert_eq!(config.turn_cred_ttl, Duration::from_secs(21_600));
        assert_eq!(config.media_ticket_ttl, Duration::from_secs(30));
        assert!(config.minio.is_none());
        assert_eq!(config.limits, Limits::default());
        assert!(config.gifs.is_none());
    }

    #[test]
    fn klipy_key_turns_gifs_on_with_the_klipy_hosts() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (KLIPY_API_KEY, " key-123_A "),
        ]))
        .expect("valid config");
        let gifs = config.gifs.expect("gifs on");
        assert_eq!(gifs.api_key, "key-123_A");
        assert_eq!(gifs.api_base, "https://api.klipy.com");
        assert_eq!(gifs.content_filter, "medium");
        assert_eq!(gifs.cache_ttl, Duration::from_secs(600));
        assert!(
            gifs.media_origins
                .contains(&"https://static.klipy.com".to_owned())
        );
        assert!(!format!("{gifs:?}").contains("key-123_A"));

        // Compose passes an unset key through as an empty value.
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (KLIPY_API_KEY, " "),
        ]))
        .expect("valid config");
        assert!(config.gifs.is_none());
    }

    #[test]
    fn rejects_an_unknown_klipy_filter_and_a_key_that_is_no_path_segment() {
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (KLIPY_API_KEY, "key"),
            (KLIPY_CONTENT_FILTER, "strict"),
        ]))
        .unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Invalid {
                key: KLIPY_CONTENT_FILTER,
                ..
            }
        ));
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (KLIPY_API_KEY, "a/b?c"),
        ]))
        .unwrap_err();
        assert!(
            matches!(err, ConfigError::Invalid { key: KLIPY_API_KEY, ref value, .. } if value == "<redacted>")
        );
    }

    #[test]
    fn klipy_cache_can_be_tuned_or_turned_off() {
        let ttl = |raw: &str| {
            Config::from_source(source(&[
                (DATABASE_URL, "postgres://u:p@localhost/db"),
                (REDIS_URL, "redis://localhost"),
                (KLIPY_API_KEY, "key"),
                (KLIPY_CACHE_SECS, raw),
            ]))
            .map(|config| config.gifs.expect("gifs on").cache_ttl)
        };
        assert_eq!(ttl("0").unwrap(), Duration::ZERO);
        assert_eq!(ttl(" 300 ").unwrap(), Duration::from_secs(300));
        for raw in ["86401", "-1", "ten"] {
            assert!(
                matches!(
                    ttl(raw),
                    Err(ConfigError::Invalid {
                        key: KLIPY_CACHE_SECS,
                        ..
                    })
                ),
                "{raw}"
            );
        }
    }

    #[test]
    fn parses_limit_overrides_including_zero() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_RATE_AUTH_PER_MIN, "3"),
            (API_UPLOAD_QUOTA_BYTES_PER_DAY, "0"),
            (API_RATE_GIF_MEDIA_PER_MIN, "500"),
            (API_RATE_LOGIN_FAILURES_ACCOUNT_CEILING, "0"),
        ]))
        .expect("valid config");
        assert_eq!(config.limits.login_failures_ceiling, 0);
        assert_eq!(config.limits.auth_per_min, 3);
        assert_eq!(config.limits.upload_bytes_per_day, 0);
        assert_eq!(config.limits.gif_media_per_min, 500);
        assert_eq!(config.limits.gif_per_min, Limits::default().gif_per_min);
        assert_eq!(config.limits.api_per_min, Limits::default().api_per_min);
    }

    #[test]
    fn the_largest_attachment_is_set_in_mib_up_to_one_gib() {
        let base = [
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
        ];
        let with = |value: &'static str| {
            let mut pairs = base.to_vec();
            pairs.push((API_ATTACHMENT_MAX_MB, value));
            Config::from_source(source(&pairs))
        };
        let config = with("100").expect("valid config");
        assert_eq!(config.limits.attachments.file(), 100 * 1024 * 1024);
        assert_eq!(config.limits.attachments.message(), 100 * 1024 * 1024);
        assert_eq!(
            with("1024")
                .expect("valid config")
                .limits
                .attachments
                .file(),
            1024 * 1024 * 1024
        );
        for refused in ["0", "1025", "-1", "25MB"] {
            assert!(
                matches!(
                    with(refused),
                    Err(ConfigError::Invalid {
                        key: API_ATTACHMENT_MAX_MB,
                        ..
                    })
                ),
                "{refused}"
            );
        }
        let unset = Config::from_source(source(&base)).expect("valid config");
        assert_eq!(unset.limits.attachments, AttachmentLimits::default());
    }

    #[test]
    fn parses_frame_budgets_and_refuses_an_empty_burst() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_RATE_WS_FRAMES_PER_MIN, "0"),
            (API_RATE_WS_TYPING_PER_MIN, "12"),
            (API_RATE_WS_TYPING_BURST, "2"),
            (API_RATE_WS_PRESENCE_PER_MIN, "6"),
        ]))
        .expect("valid config");
        assert_eq!(config.limits.ws_frames.per_min, 0);
        assert_eq!(
            config.limits.ws_frames.burst,
            Limits::default().ws_frames.burst
        );
        assert_eq!(
            config.limits.ws_typing,
            FrameRate {
                per_min: 12,
                burst: 2
            }
        );
        assert_eq!(config.limits.ws_sig, Limits::default().ws_sig);
        assert_eq!(
            config.limits.ws_presence,
            FrameRate {
                per_min: 6,
                burst: Limits::default().ws_presence.burst
            }
        );

        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_RATE_WS_SIG_BURST, "0"),
        ]))
        .expect_err("a burst of zero would refuse every frame");
        assert!(err.to_string().contains(API_RATE_WS_SIG_BURST), "{err}");
    }

    #[test]
    fn ice_url_host_takes_both_uri_forms() {
        assert_eq!(ice_url_host("turn:h:3478?transport=udp"), "h");
        assert_eq!(ice_url_host("turns:[2001:db8::1]:5349"), "2001:db8::1");
        assert_eq!(ice_url_host(" turn://h:3478 "), "h");
        assert_eq!(ice_url_host("turn://[::1]:3478?transport=tcp"), "::1");
        assert_eq!(ice_url_host("turn://h/"), "h");
        assert_eq!(ice_url_host("stun:h"), "h");
        assert_eq!(ice_url_host("stun://h:3478"), "h");
        assert_eq!(ice_url_host(""), "");
        assert_eq!(ice_url_host("turn:"), "");
    }

    #[test]
    fn parses_turn_auth_secret_and_cred_ttl() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (TURN_AUTH_SECRET, "secret"),
            (TURN_CRED_TTL_SECS, "900"),
        ]))
        .expect("valid config");
        assert_eq!(config.turn_auth_secret.as_deref(), Some("secret"));
        assert_eq!(config.turn_cred_ttl, Duration::from_secs(900));
    }

    #[test]
    fn empty_turn_auth_secret_keeps_static_credentials() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (TURN_AUTH_SECRET, "  "),
        ]))
        .expect("valid config");
        assert_eq!(config.turn_auth_secret, None);
    }

    #[test]
    fn public_turn_auth_secret_is_rejected() {
        let error = Config::from_source(source(&[
            (DATABASE_URL, "postgres://localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (TURN_AUTH_SECRET, "gelabberturnsecret"),
        ]))
        .expect_err("public default");
        let message = error.to_string();
        assert!(message.contains(TURN_AUTH_SECRET), "{message}");
        assert!(message.contains("public default"), "{message}");
    }

    #[test]
    fn flags_a_public_https_endpoint_off_443() {
        let port = |url: &str| {
            MinioConfig {
                endpoint: "http://minio:9000".into(),
                public_endpoint: url.into(),
                access_key: String::new(),
                secret_key: String::new(),
                bucket: String::new(),
                root_credentials: false,
                delivery: AttachmentDelivery::Redirect,
            }
            .public_port()
        };
        assert_eq!(port("https://example.com:9000"), Some(9000));
        assert_eq!(port("https://[2001:db8::1]:9000/"), Some(9000));
        assert_eq!(port("https://minio.example.com"), None);
        assert_eq!(port("https://minio.example.com:443"), None);
        assert_eq!(port("https://[2001:db8::1]"), None);
        // Plain HTTP is the loopback default, not a public deployment.
        assert_eq!(port("http://localhost:9000"), None);
    }

    #[test]
    fn parses_minio_and_defaults_public_endpoint() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (MINIO_ENDPOINT, "http://minio:9000"),
            (MINIO_ROOT_USER, "gelabber"),
            (MINIO_ROOT_PASSWORD, "gelabbergelabber"),
            (MINIO_BUCKET, "gelabber"),
        ]))
        .expect("valid config");
        let minio = config.minio.expect("minio");
        assert_eq!(minio.endpoint, "http://minio:9000");
        assert_eq!(minio.public_endpoint, "http://minio:9000");
        assert_eq!(minio.bucket, "gelabber");
        assert!(minio.root_credentials);
    }

    #[test]
    fn attachment_delivery_defaults_to_redirect_and_takes_proxy() {
        let delivery = |value: Option<&str>| {
            let mut pairs = vec![
                (DATABASE_URL, "postgres://u:p@localhost/db"),
                (REDIS_URL, "redis://localhost"),
                (MINIO_ENDPOINT, "http://minio:9000"),
                (MINIO_ACCESS_KEY, "gelabber-api"),
                (MINIO_SECRET_KEY, "private-app"),
                (MINIO_BUCKET, "gelabber"),
            ];
            if let Some(value) = value {
                pairs.push((ATTACHMENT_DELIVERY, value));
            }
            Config::from_source(source(&pairs)).map(|config| config.minio.expect("minio").delivery)
        };
        assert_eq!(delivery(None), Ok(AttachmentDelivery::Redirect));
        assert_eq!(delivery(Some("")), Ok(AttachmentDelivery::Redirect));
        assert_eq!(delivery(Some("redirect")), Ok(AttachmentDelivery::Redirect));
        assert_eq!(delivery(Some(" Proxy ")), Ok(AttachmentDelivery::Proxy));
        let error = delivery(Some("stream")).expect_err("unknown mode");
        assert!(error.to_string().contains(ATTACHMENT_DELIVERY), "{error}");
    }

    #[test]
    fn warns_about_a_public_endpoint_browsers_cannot_use() {
        let warnings = |url: &str, delivery: AttachmentDelivery, cookie_secure: bool| {
            MinioConfig {
                endpoint: "http://minio:9000".into(),
                public_endpoint: url.into(),
                access_key: String::new(),
                secret_key: String::new(),
                bucket: String::new(),
                root_credentials: false,
                delivery,
            }
            .public_endpoint_warnings(cookie_secure)
        };
        use AttachmentDelivery::{Proxy, Redirect};
        // The case of #348: a port nobody outside can reach.
        let off_443 = warnings("https://sscholler.de:9000", Redirect, true);
        assert_eq!(off_443.len(), 1, "{off_443:?}");
        assert!(off_443[0].contains("port 9000"), "{off_443:?}");
        assert!(
            off_443[0].contains("ATTACHMENT_DELIVERY=proxy"),
            "{off_443:?}"
        );
        // Behind TLS, loopback and plain HTTP cannot work for other machines.
        for url in [
            "http://localhost:9000",
            "http://127.0.0.1:9000",
            "https://minio.localhost",
            "http://[::1]:9000",
        ] {
            let found = warnings(url, Redirect, true);
            assert!(
                found.iter().any(|w| w.contains("loopback")),
                "{url}: {found:?}"
            );
        }
        let plain = warnings("http://minio.example.com", Redirect, true);
        assert!(plain[0].contains("plain HTTP"), "{plain:?}");
        // Local development (no TLS) and a proper vHost stay quiet.
        assert!(warnings("http://localhost:9000", Redirect, false).is_empty());
        assert!(warnings("https://minio.example.com", Redirect, true).is_empty());
        // Proxy delivery never hands the endpoint to a browser.
        assert!(warnings("https://sscholler.de:9000", Proxy, true).is_empty());
        assert!(warnings("http://localhost:9000", Proxy, true).is_empty());
    }

    #[test]
    fn bucket_scoped_minio_keys_win_over_root() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (MINIO_ENDPOINT, "http://minio:9000"),
            (MINIO_ACCESS_KEY, "gelabber-api"),
            (MINIO_SECRET_KEY, "private-app"),
            (MINIO_ROOT_USER, "gelabber"),
            (MINIO_ROOT_PASSWORD, "private-root"),
            (MINIO_BUCKET, "gelabber"),
        ]))
        .expect("valid config");
        let minio = config.minio.expect("minio");
        assert_eq!(minio.access_key, "gelabber-api");
        assert_eq!(minio.secret_key, "private-app");
        assert!(!minio.root_credentials);
    }

    #[test]
    fn minio_access_key_needs_its_secret() {
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (MINIO_ENDPOINT, "http://minio:9000"),
            (MINIO_ACCESS_KEY, "gelabber-api"),
            (MINIO_ROOT_USER, "gelabber"),
            (MINIO_ROOT_PASSWORD, "private-root"),
            (MINIO_BUCKET, "gelabber"),
        ]))
        .unwrap_err();
        assert!(
            matches!(err, ConfigError::Missing(MINIO_SECRET_KEY)),
            "{err}"
        );
    }

    #[test]
    fn parses_cookie_and_session_settings() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_COOKIE_SECURE, "true"),
            (API_SESSION_TTL_HOURS, "12"),
        ]))
        .expect("valid config");

        assert!(config.cookie_secure);
        assert_eq!(config.session_ttl, Some(Duration::from_secs(12 * 3600)));
        // The default idle timeout (14 days) shrinks to a shorter TTL.
        assert_eq!(config.session_idle, Duration::from_secs(12 * 3600));
    }

    #[test]
    fn parses_session_idle_timeout() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_SESSION_IDLE_HOURS, "48"),
        ]))
        .expect("valid config");
        assert_eq!(config.session_ttl, None);
        assert_eq!(config.session_idle, Duration::from_secs(48 * 3600));
    }

    #[test]
    fn rejects_session_idle_longer_than_ttl() {
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_SESSION_TTL_HOURS, "24"),
            (API_SESSION_IDLE_HOURS, "25"),
        ]))
        .unwrap_err();
        assert!(
            matches!(
                err,
                ConfigError::Invalid {
                    key: API_SESSION_IDLE_HOURS,
                    ..
                }
            ),
            "{err}"
        );
    }

    #[test]
    fn rejects_session_lifetimes_past_ten_years() {
        for (key, value) in [
            (API_SESSION_TTL_HOURS, "87601"),
            (API_SESSION_TTL_HOURS, "18446744073709551615"),
            (API_SESSION_IDLE_HOURS, "87601"),
        ] {
            let mut pairs = vec![
                (DATABASE_URL, "postgres://u:p@localhost/db"),
                (REDIS_URL, "redis://localhost"),
            ];
            pairs.push((key, value));
            let err = Config::from_source(source(&pairs)).unwrap_err();
            assert!(
                matches!(err, ConfigError::Invalid { key: k, .. } if k == key),
                "{key}={value}: {err}"
            );
        }
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_SESSION_TTL_HOURS, "87600"),
            (API_SESSION_IDLE_HOURS, "87600"),
        ]))
        .unwrap();
        assert_eq!(config.session_ttl, Some(Duration::from_secs(87600 * 3600)));
    }

    #[test]
    fn rejects_unparseable_cookie_secure() {
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_COOKIE_SECURE, "maybe"),
        ]))
        .unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Invalid {
                key: API_COOKIE_SECURE,
                ..
            }
        ));
    }

    #[test]
    fn rejects_missing_database_url() {
        let err = Config::from_source(source(&[(REDIS_URL, "redis://localhost")])).unwrap_err();
        assert_eq!(err, ConfigError::Missing(DATABASE_URL));
        assert!(err.to_string().contains("DATABASE_URL"));
    }

    #[test]
    fn treats_blank_values_as_missing() {
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "   "),
        ]))
        .unwrap_err();
        assert_eq!(err, ConfigError::Missing(REDIS_URL));
    }

    #[test]
    fn rejects_non_positive_timeout() {
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_READY_TIMEOUT_MS, "0"),
        ]))
        .unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Invalid {
                key: API_READY_TIMEOUT_MS,
                ..
            }
        ));
    }

    #[test]
    fn rejects_presence_ttl_not_greater_than_heartbeat() {
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_WS_HEARTBEAT_MS, "100"),
            (API_WS_PRESENCE_TTL_MS, "100"),
        ]))
        .unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Invalid {
                key: API_WS_PRESENCE_TTL_MS,
                ..
            }
        ));
    }

    #[test]
    fn rejects_dead_timeout_not_greater_than_heartbeat() {
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_WS_HEARTBEAT_MS, "100"),
            (API_WS_DEAD_MS, "100"),
        ]))
        .unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Invalid {
                key: API_WS_DEAD_MS,
                ..
            }
        ));
    }

    #[test]
    fn rejects_unparseable_addr() {
        let err = Config::from_source(source(&[
            (API_ADDR, "not-an-addr"),
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
        ]))
        .unwrap_err();
        assert!(matches!(err, ConfigError::Invalid { key: API_ADDR, .. }));
    }

    #[test]
    fn gateway_pool_size_accepts_zero_and_rejects_garbage() {
        let with = |value: &str| {
            Config::from_source(source(&[
                (DATABASE_URL, "postgres://u:p@localhost/db"),
                (REDIS_URL, "redis://localhost"),
                (API_DB_GATEWAY_CONNECTIONS, value),
            ]))
        };
        assert_eq!(with("0").unwrap().db_gateway_connections, 0);
        assert_eq!(with(" 32 ").unwrap().db_gateway_connections, 32);
        assert_eq!(with("").unwrap().db_gateway_connections, 10);
        for bad in ["-1", "many"] {
            assert!(matches!(
                with(bad).unwrap_err(),
                ConfigError::Invalid {
                    key: API_DB_GATEWAY_CONNECTIONS,
                    ..
                }
            ));
        }
    }

    fn secure_source(extra: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let mut map: HashMap<String, String> = [
            (DATABASE_URL, "postgres://gelabber:private-db@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (API_COOKIE_SECURE, "true"),
            (MINIO_ENDPOINT, "http://minio:9000"),
            (MINIO_ROOT_USER, "gelabber"),
            (MINIO_ROOT_PASSWORD, "private-minio"),
            (MINIO_BUCKET, "gelabber"),
            (TURN_PASSWORD, "private-turn"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
        for (key, value) in extra {
            map.insert((*key).to_owned(), (*value).to_owned());
        }
        move |key| map.get(key).cloned()
    }

    #[test]
    fn behind_tls_private_passwords_pass() {
        let config = Config::from_source(secure_source(&[])).expect("valid config");
        assert!(config.cookie_secure);
        assert!(!config.allow_plain_http);
    }

    #[test]
    fn behind_tls_public_default_passwords_are_refused() {
        for (key, value) in [
            (
                DATABASE_URL,
                "postgres://gelabber:gelabber@postgres:5432/gelabber",
            ),
            (MINIO_ROOT_PASSWORD, "gelabbergelabber"),
            (TURN_PASSWORD, "gelabberturn"),
        ] {
            let err = Config::from_source(secure_source(&[(key, value)])).unwrap_err();
            assert!(
                matches!(&err, ConfigError::Invalid { key: refused, value, .. } if *refused == key && value == "<public default>"),
                "{key}: {err}"
            );
        }
    }

    #[test]
    fn minio_secret_key_needs_its_access_key() {
        let err = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (MINIO_ENDPOINT, "http://minio:9000"),
            (MINIO_SECRET_KEY, "private-app"),
            (MINIO_ROOT_USER, "gelabber"),
            (MINIO_ROOT_PASSWORD, "private-root"),
            (MINIO_BUCKET, "gelabber"),
        ]))
        .unwrap_err();
        assert!(
            matches!(err, ConfigError::Missing(MINIO_ACCESS_KEY)),
            "{err}"
        );
    }

    #[test]
    fn behind_tls_public_default_as_app_secret_is_refused() {
        let err = Config::from_source(secure_source(&[
            (MINIO_ACCESS_KEY, "gelabber-api"),
            (MINIO_SECRET_KEY, "gelabbergelabber"),
        ]))
        .unwrap_err();
        assert!(
            matches!(
                &err,
                ConfigError::Invalid {
                    key: MINIO_SECRET_KEY,
                    ..
                }
            ),
            "{err}"
        );
    }

    #[test]
    fn turn_rest_mode_does_not_use_the_static_password() {
        Config::from_source(secure_source(&[
            (TURN_PASSWORD, "gelabberturn"),
            (TURN_AUTH_SECRET, "private-secret"),
        ]))
        .expect("valid config");
    }

    #[test]
    fn plain_http_development_keeps_the_public_defaults() {
        let config = Config::from_source(source(&[
            (
                DATABASE_URL,
                "postgres://gelabber:gelabber@127.0.0.1:5432/gelabber",
            ),
            (REDIS_URL, "redis://localhost"),
            (TURN_PASSWORD, "gelabberturn"),
            (API_ALLOW_PLAIN_HTTP, "true"),
        ]))
        .expect("valid config");
        assert!(!config.cookie_secure);
        assert!(config.allow_plain_http);
    }

    fn mail_source(extra: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let mut map: HashMap<String, String> = [
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (SMTP_HOST, "smtp.example.org"),
            (MAIL_FROM, "Gelabber <noreply@example.org>"),
            (APP_PUBLIC_URL, "https://chat.example.org/"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
        for (key, value) in extra {
            map.insert((*key).to_owned(), (*value).to_owned());
        }
        move |key| map.get(key).cloned()
    }

    #[test]
    fn mail_is_off_without_an_smtp_host() {
        let config = Config::from_source(source(&[
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
            (SMTP_HOST, " "),
            (MAIL_FROM, "noreply@example.org"),
        ]))
        .expect("valid config");
        assert!(config.mail.is_none());
    }

    #[test]
    fn parses_mail_with_starttls_on_587_by_default() {
        let mail = Config::from_source(mail_source(&[
            (SMTP_USERNAME, "gelabber"),
            (SMTP_PASSWORD, "smtp-secret"),
        ]))
        .expect("valid config")
        .mail
        .expect("mail on");
        assert_eq!(mail.host, "smtp.example.org");
        assert_eq!(mail.security, SmtpSecurity::StartTls);
        assert_eq!(mail.port, 587);
        assert_eq!(mail.public_url.as_str(), "https://chat.example.org/");
        assert!(!format!("{mail:?}").contains("smtp-secret"));

        let mail = Config::from_source(mail_source(&[(SMTP_SECURITY, "TLS")]))
            .unwrap()
            .mail
            .unwrap();
        assert_eq!((mail.security, mail.port), (SmtpSecurity::Tls, 465));
        let mail =
            Config::from_source(mail_source(&[(SMTP_SECURITY, "none"), (SMTP_PORT, "2525")]))
                .unwrap()
                .mail
                .unwrap();
        assert_eq!((mail.security, mail.port), (SmtpSecurity::None, 2525));
    }

    #[test]
    fn mail_needs_a_sender_and_the_public_url() {
        let err = Config::from_source(mail_source(&[(MAIL_FROM, "")])).unwrap_err();
        assert_eq!(err, ConfigError::Missing(MAIL_FROM));
        let err = Config::from_source(mail_source(&[(MAIL_FROM, "not an address")])).unwrap_err();
        assert!(
            matches!(err, ConfigError::Invalid { key: MAIL_FROM, .. }),
            "{err}"
        );
        let err = Config::from_source(mail_source(&[(APP_PUBLIC_URL, "")])).unwrap_err();
        assert_eq!(err, ConfigError::Missing(APP_PUBLIC_URL));
        for url in [
            "chat.example.org",
            "ftp://chat.example.org",
            "https://x.org/?a=b",
        ] {
            let err = Config::from_source(mail_source(&[(APP_PUBLIC_URL, url)])).unwrap_err();
            assert!(
                matches!(
                    err,
                    ConfigError::Invalid {
                        key: APP_PUBLIC_URL,
                        ..
                    }
                ),
                "{url}: {err}"
            );
        }
    }

    #[test]
    fn mail_refuses_cleartext_passwords_and_http_links_behind_tls() {
        let err = Config::from_source(mail_source(&[
            (SMTP_SECURITY, "none"),
            (SMTP_USERNAME, "gelabber"),
            (SMTP_PASSWORD, "smtp-secret"),
        ]))
        .unwrap_err();
        assert!(
            matches!(
                err,
                ConfigError::Invalid {
                    key: SMTP_SECURITY,
                    ..
                }
            ),
            "{err}"
        );
        let err = Config::from_source(mail_source(&[(SMTP_PASSWORD, "smtp-secret")])).unwrap_err();
        assert_eq!(err, ConfigError::Missing(SMTP_USERNAME));
        let err = Config::from_source(mail_source(&[(SMTP_SECURITY, "ssl")])).unwrap_err();
        assert!(
            matches!(
                err,
                ConfigError::Invalid {
                    key: SMTP_SECURITY,
                    ..
                }
            ),
            "{err}"
        );

        let http = Config::from_source(mail_source(&[(APP_PUBLIC_URL, "http://localhost:8088")]))
            .expect("plain http in development");
        assert_eq!(
            http.mail.unwrap().public_url.as_str(),
            "http://localhost:8088/"
        );
        let err = Config::from_source(secure_source(&[
            (SMTP_HOST, "smtp.example.org"),
            (MAIL_FROM, "noreply@example.org"),
            (APP_PUBLIC_URL, "http://chat.example.org"),
        ]))
        .unwrap_err();
        assert!(
            matches!(
                err,
                ConfigError::Invalid {
                    key: APP_PUBLIC_URL,
                    ..
                }
            ),
            "{err}"
        );
    }

    #[test]
    fn empty_push_hosts_mean_the_default_services() {
        let (private, _) = crate::push::webpush::Vapid::generate();
        let hosts = |value: Option<&str>| {
            let mut pairs = vec![
                (VAPID_PRIVATE_KEY, private.as_str()),
                (VAPID_SUBJECT, "mailto:admin@example.org"),
            ];
            if let Some(value) = value {
                pairs.push((PUSH_ALLOWED_HOSTS, value));
            }
            parse_push(&source(&pairs)).unwrap().unwrap().hosts
        };
        let default: Vec<String> = DEFAULT_PUSH_HOSTS.iter().map(|h| (*h).to_owned()).collect();
        assert_eq!(hosts(None), default);
        assert_eq!(hosts(Some("")), default);
        assert_eq!(
            hosts(Some(" Push.Example ")),
            vec!["push.example".to_owned()]
        );
    }

    fn base(extra: &[(&'static str, &'static str)]) -> Result<Config, ConfigError> {
        let mut pairs = vec![
            (DATABASE_URL, "postgres://u:p@localhost/db"),
            (REDIS_URL, "redis://localhost"),
        ];
        pairs.extend_from_slice(extra);
        Config::from_source(source(&pairs))
    }

    #[test]
    fn the_totp_key_is_optional_and_never_shown() {
        assert!(base(&[]).unwrap().totp_key.is_none());
        assert!(base(&[(API_TOTP_KEY, " ")]).unwrap().totp_key.is_none());
        let key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(base(&[(API_TOTP_KEY, key)]).unwrap().totp_key.is_some());
        // A truncated key stops the start, without its text in the log.
        let err = base(&[(API_TOTP_KEY, "0123456789abcdef")]).unwrap_err();
        assert!(err.to_string().contains(API_TOTP_KEY), "{err}");
        assert!(!format!("{err} {err:?}").contains("0123456789abcdef"));
    }

    #[test]
    fn registration_is_open_unless_set_to_invitation() {
        assert_eq!(base(&[]).unwrap().registration, RegistrationMode::Open);
        // Compose passes an unset variable through as an empty value.
        assert_eq!(
            base(&[(API_REGISTRATION, "")]).unwrap().registration,
            RegistrationMode::Open
        );
        assert_eq!(
            base(&[(API_REGISTRATION, "open")]).unwrap().registration,
            RegistrationMode::Open
        );
        assert_eq!(
            base(&[(API_REGISTRATION, " Invitation ")])
                .unwrap()
                .registration,
            RegistrationMode::Invitation
        );
        for raw in ["closed", "invite", "true"] {
            let err = base(&[(API_REGISTRATION, raw)]).unwrap_err();
            assert!(
                matches!(
                    err,
                    ConfigError::Invalid {
                        key: API_REGISTRATION,
                        ..
                    }
                ),
                "{raw}: {err}"
            );
        }
        assert_eq!(RegistrationMode::Invitation.as_str(), "invitation");
        assert_eq!(
            serde_json::to_value(RegistrationMode::Open).unwrap(),
            "open"
        );
    }

    #[test]
    fn directory_is_off_unless_turned_on() {
        assert!(!base(&[]).unwrap().directory);
        // Compose passes an unset variable through as an empty value.
        assert!(!base(&[(API_DIRECTORY, "")]).unwrap().directory);
        assert!(!base(&[(API_DIRECTORY, "false")]).unwrap().directory);
        assert!(base(&[(API_DIRECTORY, " True ")]).unwrap().directory);
        for raw in ["maybe", "2", "enabled"] {
            let err = base(&[(API_DIRECTORY, raw)]).unwrap_err();
            assert!(
                matches!(
                    err,
                    ConfigError::Invalid {
                        key: API_DIRECTORY,
                        ..
                    }
                ),
                "{raw}: {err}"
            );
        }
    }

    #[test]
    fn operator_emails_are_trimmed_lower_cased_and_skip_empty_entries() {
        assert!(base(&[]).unwrap().operators.is_empty());
        assert!(
            base(&[(API_OPERATOR_EMAILS, " , ")])
                .unwrap()
                .operators
                .is_empty()
        );
        let operators = base(&[(
            API_OPERATOR_EMAILS,
            " Lena@Example.TEST,,tom@example.test , lena@example.test",
        )])
        .unwrap()
        .operators;
        let mut sorted: Vec<_> = operators.into_iter().collect();
        sorted.sort();
        assert_eq!(sorted, ["lena@example.test", "tom@example.test"]);
        // The domain in its ASCII form, as registration stores it.
        let operators = base(&[(API_OPERATOR_EMAILS, "ada@Bücher.de")])
            .unwrap()
            .operators;
        assert!(operators.contains("ada@xn--bcher-kva.de"), "{operators:?}");
    }

    #[test]
    fn the_operator_contact_is_a_mail_address_or_an_https_page() {
        assert_eq!(base(&[]).unwrap().operator_contact, None);
        let contact = |raw| base(&[(API_OPERATOR_CONTACT, raw)]).map(|c| c.operator_contact);
        assert_eq!(
            contact(" mailto:abuse@example.org ").unwrap(),
            Some(OperatorContact::Mail("abuse@example.org".into()))
        );
        assert_eq!(
            contact("https://example.org/kontakt").unwrap(),
            Some(OperatorContact::Web("https://example.org/kontakt".into()))
        );
        for raw in [
            "abuse@example.org",
            "mailto:",
            "mailto:abuse",
            "mailto:a b@example.org",
            "mailto:abuse@example.org?subject=x",
            "http://example.org/kontakt",
            "https://",
            "javascript:alert(1)",
            "ftp://example.org",
        ] {
            let err = contact(raw).unwrap_err();
            assert!(
                matches!(
                    &err,
                    ConfigError::Invalid {
                        key: API_OPERATOR_CONTACT,
                        ..
                    }
                ),
                "{raw}: {err}"
            );
        }
        let mail = OperatorContact::Mail("abuse@example.org".into());
        assert_eq!(mail.uri(), "mailto:abuse@example.org");
        assert_eq!(mail.label(), "abuse@example.org");
    }

    #[test]
    fn an_invalid_operator_email_fails_startup() {
        for raw in [
            "lena",
            "lena@example.test, tom@",
            "a@b@example.test",
            "x@nodot",
        ] {
            let err = base(&[(API_OPERATOR_EMAILS, raw)]).unwrap_err();
            assert!(
                matches!(
                    err,
                    ConfigError::Invalid {
                        key: API_OPERATOR_EMAILS,
                        ..
                    }
                ),
                "{raw}: {err}"
            );
        }
    }

    #[test]
    fn public_url_is_parsed_without_mail_and_shared_with_it() {
        assert_eq!(base(&[]).unwrap().public_url, None);
        let config = base(&[(APP_PUBLIC_URL, " https://chat.example.org ")]).unwrap();
        assert!(config.mail.is_none());
        assert_eq!(
            config.public_url.as_ref().map(url::Url::as_str),
            Some("https://chat.example.org/")
        );
        let config = Config::from_source(mail_source(&[])).unwrap();
        assert_eq!(
            config.public_url.as_ref(),
            Some(&config.mail.as_ref().unwrap().public_url)
        );
        let err = base(&[(APP_PUBLIC_URL, "chat.example.org")]).unwrap_err();
        assert!(
            matches!(
                err,
                ConfigError::Invalid {
                    key: APP_PUBLIC_URL,
                    ..
                }
            ),
            "{err}"
        );
        let err = Config::from_source(secure_source(&[(
            APP_PUBLIC_URL,
            "http://chat.example.org",
        )]))
        .unwrap_err();
        assert!(
            matches!(
                err,
                ConfigError::Invalid {
                    key: APP_PUBLIC_URL,
                    ..
                }
            ),
            "{err}"
        );
    }
    #[test]
    fn oidc_is_off_by_default_and_with_empty_values() {
        assert_eq!(base(&[]).unwrap().oidc, None);
        // Compose passes unset variables through as empty values.
        let config = base(&[
            (OIDC_GOOGLE_CLIENT_ID, ""),
            (OIDC_GOOGLE_CLIENT_SECRET, " "),
            (OIDC_GOOGLE_ISSUER, ""),
        ])
        .unwrap();
        assert_eq!(config.oidc, None);
    }

    #[test]
    fn oidc_reads_the_google_provider() {
        let oidc = base(&[
            (APP_PUBLIC_URL, "https://chat.example.org"),
            (OIDC_GOOGLE_CLIENT_ID, " id.apps.googleusercontent.com "),
            (OIDC_GOOGLE_CLIENT_SECRET, "google-secret"),
        ])
        .unwrap()
        .oidc
        .expect("oidc on");
        assert_eq!(oidc.public_url.as_str(), "https://chat.example.org/");
        let [google] = oidc.providers.as_slice() else {
            panic!("one provider: {:?}", oidc.providers);
        };
        assert_eq!(google.id, "google");
        assert_eq!(google.name, "Google");
        assert_eq!(google.issuer.as_str(), "https://accounts.google.com/");
        assert_eq!(google.client_id, "id.apps.googleusercontent.com");
        assert_eq!(google.client_secret, "google-secret");
        assert_eq!(google.scopes, "openid email profile");
        assert_eq!(google.extra_auth_params, &[("prompt", "select_account")]);
    }

    #[test]
    fn oidc_needs_both_client_values() {
        let err = base(&[
            (APP_PUBLIC_URL, "https://chat.example.org"),
            (OIDC_GOOGLE_CLIENT_ID, "id"),
        ])
        .unwrap_err();
        assert_eq!(err, ConfigError::Missing(OIDC_GOOGLE_CLIENT_SECRET));
        let err = base(&[
            (APP_PUBLIC_URL, "https://chat.example.org"),
            (OIDC_GOOGLE_CLIENT_SECRET, "secret"),
        ])
        .unwrap_err();
        assert_eq!(err, ConfigError::Missing(OIDC_GOOGLE_CLIENT_ID));
    }

    #[test]
    fn oidc_needs_the_public_url() {
        let err = base(&[
            (OIDC_GOOGLE_CLIENT_ID, "id"),
            (OIDC_GOOGLE_CLIENT_SECRET, "secret"),
        ])
        .unwrap_err();
        assert_eq!(err, ConfigError::Missing(APP_PUBLIC_URL));
    }

    #[test]
    fn oidc_issuer_is_https_unless_loopback() {
        let issuer = |raw: &'static str| {
            base(&[
                (APP_PUBLIC_URL, "https://chat.example.org"),
                (OIDC_GOOGLE_CLIENT_ID, "id"),
                (OIDC_GOOGLE_CLIENT_SECRET, "secret"),
                (OIDC_GOOGLE_ISSUER, raw),
            ])
            .map(|config| config.oidc.unwrap().providers[0].issuer.to_string())
        };
        assert_eq!(
            issuer("https://issuer.example.org").unwrap(),
            "https://issuer.example.org/"
        );
        for raw in [
            "http://127.0.0.1:41234",
            "http://localhost:8080/issuer",
            "http://[::1]:9000",
        ] {
            assert!(issuer(raw).is_ok(), "{raw}");
        }
        for raw in [
            "http://issuer.example.org",
            "http://10.0.0.1",
            "ftp://issuer.example.org",
            "issuer.example.org",
            "https://issuer.example.org/?x=1",
        ] {
            let err = issuer(raw).unwrap_err();
            assert!(
                matches!(
                    err,
                    ConfigError::Invalid {
                        key: OIDC_GOOGLE_ISSUER,
                        ..
                    }
                ),
                "{raw}: {err}"
            );
        }
    }

    #[test]
    fn oidc_secret_is_redacted_in_debug() {
        let config = base(&[
            (APP_PUBLIC_URL, "https://chat.example.org"),
            (OIDC_GOOGLE_CLIENT_ID, "id.apps.googleusercontent.com"),
            (OIDC_GOOGLE_CLIENT_SECRET, "very-secret-value"),
        ])
        .unwrap();
        let printed = format!("{config:?}");
        assert!(!printed.contains("very-secret-value"), "{printed}");
        assert!(printed.contains("<redacted>"), "{printed}");
        assert!(
            printed.contains("id.apps.googleusercontent.com"),
            "{printed}"
        );
    }

    #[test]
    fn export_retention_is_a_week_unless_set_within_a_month() {
        let hours = |raw: &'static str| {
            base(&[(API_EXPORT_RETENTION_HOURS, raw)]).map(|config| config.export_retention)
        };
        assert_eq!(
            base(&[]).unwrap().export_retention,
            Duration::from_secs(168 * 3600)
        );
        assert_eq!(hours("").unwrap(), Duration::from_secs(168 * 3600));
        assert_eq!(hours("1").unwrap(), Duration::from_secs(3600));
        assert_eq!(hours(" 720 ").unwrap(), Duration::from_secs(720 * 3600));
        for raw in ["0", "721", "-1", "a week"] {
            assert!(
                matches!(
                    hours(raw),
                    Err(ConfigError::Invalid {
                        key: API_EXPORT_RETENTION_HOURS,
                        ..
                    })
                ),
                "{raw}"
            );
        }
    }

    #[test]
    fn account_retention_is_off_unless_set_between_one_and_ten_years() {
        let days = |raw: &'static str| {
            base(&[(API_ACCOUNT_RETENTION_DAYS, raw)]).map(|config| config.account_retention_days)
        };
        assert_eq!(base(&[]).unwrap().account_retention_days, None);
        assert_eq!(days("").unwrap(), None);
        assert_eq!(days("365").unwrap(), Some(365));
        assert_eq!(days(" 730 ").unwrap(), Some(730));
        assert_eq!(days("3650").unwrap(), Some(3650));
        for raw in ["364", "0", "-365", "a year", "365.5", "3651", "4294967295"] {
            assert!(
                matches!(
                    days(raw),
                    Err(ConfigError::Invalid {
                        key: API_ACCOUNT_RETENTION_DAYS,
                        ..
                    })
                ),
                "{raw}"
            );
        }
    }

    #[test]
    fn deleted_accounts_wait_14_days_unless_set_between_0_and_365() {
        let days = |raw: &'static str| {
            base(&[(API_ACCOUNT_DELETION_GRACE_DAYS, raw)])
                .map(|config| config.account_deletion_grace_days)
        };
        assert_eq!(base(&[]).unwrap().account_deletion_grace_days, 14);
        assert_eq!(days("0").unwrap(), 0);
        assert_eq!(days(" 30 ").unwrap(), 30);
        assert_eq!(days("365").unwrap(), 365);
        assert_eq!(days("").unwrap(), 14);
        for raw in ["-1", "366", "two weeks", "1.5"] {
            assert!(
                matches!(
                    days(raw),
                    Err(ConfigError::Invalid {
                        key: API_ACCOUNT_DELETION_GRACE_DAYS,
                        ..
                    })
                ),
                "{raw}"
            );
        }
    }

    #[test]
    fn the_minimum_age_is_off_unless_set_between_1_and_99() {
        let age = |raw: &'static str| base(&[(API_MIN_AGE, raw)]).map(|config| config.min_age);
        assert_eq!(base(&[]).unwrap().min_age, None);
        assert_eq!(age("").unwrap(), None);
        assert_eq!(age("16").unwrap(), Some(16));
        assert_eq!(age(" 18 ").unwrap(), Some(18));
        assert_eq!(age("99").unwrap(), Some(99));
        for raw in ["0", "-16", "100", "256", "sixteen", "16.5"] {
            assert!(
                matches!(
                    age(raw),
                    Err(ConfigError::Invalid {
                        key: API_MIN_AGE,
                        ..
                    })
                ),
                "{raw}"
            );
        }
    }

    #[test]
    fn export_size_is_capped_at_10_gib_unless_set() {
        let max = |raw: &'static str| {
            base(&[(API_EXPORT_MAX_BYTES, raw)]).map(|config| config.export_max_bytes)
        };
        assert_eq!(base(&[]).unwrap().export_max_bytes, 10 << 30);
        assert_eq!(max("").unwrap(), 10 << 30);
        assert_eq!(max(" 1048576 ").unwrap(), 1 << 20);
        for raw in ["0", "-1", "10G"] {
            assert!(
                matches!(
                    max(raw),
                    Err(ConfigError::Invalid {
                        key: API_EXPORT_MAX_BYTES,
                        ..
                    })
                ),
                "{raw}"
            );
        }
    }
}
