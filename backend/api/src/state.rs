use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use uuid::Uuid;

use gelabber_shared::ice::{self, IceServer};

use crate::attachments::thumbs::Thumbnails;
use crate::auth::two_factor::key::TotpKey;
use crate::config::{Config, OperatorContact, RegistrationMode, StartupWarning};
use crate::gateway::{ConnTable, EventLog, Gateway};
use crate::gifs::Gifs;
use crate::limits::{Limiter, Limits};
use crate::metrics::HttpMetrics;
use crate::previews::LinkPreviews;
use crate::storage::ObjectStore;

/// How long someone whose last socket closed still shows as they did
/// (GEL-1080). A reload or a phone that changes networks is back within it,
/// and nobody hears of either; who really left goes offline that much later.
pub const OFFLINE_WAIT: Duration = Duration::from_secs(5);

/// One subscribe's replay, gap and `ok` together. They are written after the
/// frame's transaction has ended (GEL-42), so no row or pool connection waits
/// on them; a client that reads too slowly for them loses the socket instead
/// of holding its own loop for minutes.
pub const REPLAY_DEADLINE: Duration = Duration::from_secs(5);

/// How long a "stopped typing" without its message waits (GEL-1079). A client
/// sends both at the same moment; the message takes longer, as it is stored
/// first. Much longer than that, and a line nobody types stays visible.
pub const STOP_WAIT: Duration = Duration::from_millis(150);

/// Shared handles for request handlers. Both clients are created lazily so
/// the process boots even while Postgres/Redis are still starting; `/ready`
/// reports the live state instead.
#[derive(Clone)]
pub struct AppState {
    /// Connection pool for domain queries.
    pub db: PgPool,
    /// The gateway's per-socket session and access checks (every frame in
    /// but heartbeats and cursors, every delivered batch, the timers). A pool
    /// of their own keeps thousands of sockets from queueing ahead of REST
    /// requests and the outbox worker, whose events they wait for (#611,
    /// #612). The same pool as `db` when `API_DB_GATEWAY_CONNECTIONS` is 0
    /// and in tests.
    pub gateway_db: PgPool,
    /// Parsed `DATABASE_URL`; `/ready` opens a fresh connection from it so a
    /// refused or misconfigured Postgres surfaces its real error immediately
    /// instead of the pool's retry-until-timeout behaviour.
    pub pg_connect: PgConnectOptions,
    pub redis: redis::Client,
    pub ready_timeout: Duration,
    pub cookie_secure: bool,
    pub allow_plain_http: bool,
    /// `Config::session_ttl`: `None` without an absolute lifetime.
    pub session_ttl: Option<Duration>,
    pub session_idle: Duration,
    /// Native WS gateway (issue #6). Facade over the three realtime jobs.
    pub gateway: Gateway,
    /// Socket table and Redis subscriber.
    pub connections: ConnTable,
    /// Sequenced chat log (`publish` / `catch_up_epoch`).
    pub events: EventLog,
    pub ws_heartbeat: Duration,
    pub ws_dead: Duration,
    pub ws_idle: Duration,
    /// [`OFFLINE_WAIT`].
    pub ws_offline_wait: Duration,
    /// How long one subscribe's replay may take to write ([`REPLAY_DEADLINE`]).
    pub ws_replay_deadline: Duration,
    /// How long a typing stop waits for the message it comes with
    /// ([`STOP_WAIT`]).
    pub ws_stop_wait: Duration,
    /// `Config::ws_shared_checks`.
    pub ws_shared_checks: bool,
    pub ice_servers: Vec<IceServer>,
    pub turn_auth_secret: Option<String>,
    pub turn_cred_ttl: Duration,
    pub media_ticket_ttl: Duration,
    /// MinIO (or in-memory in tests) for attachment bytes.
    pub store: ObjectStore,
    pub(crate) thumbnails: Arc<Thumbnails>,
    pub(crate) storage_worker_started: Arc<AtomicBool>,
    pub(crate) media_worker_started: Arc<AtomicBool>,
    pub limits: Limits,
    pub limiter: Arc<Limiter>,
    pub metrics: Arc<HttpMetrics>,
    /// Klipy relay; `None` when `KLIPY_API_KEY` is unset.
    pub gifs: Option<Gifs>,
    /// Web Push sender (#243); `None` without `VAPID_PRIVATE_KEY`.
    pub push: Option<crate::push::Push>,
    /// Link previews; `None` when `API_LINK_PREVIEWS=false`.
    pub previews: Option<LinkPreviews>,
    /// Account mail (#195); `None` without `SMTP_HOST`.
    pub mail: Option<crate::mail::Mailer>,
    /// `APP_PUBLIC_URL`, for links the API hands out (`Config::public_url`).
    pub public_url: Option<url::Url>,
    /// `API_OPERATOR_EMAILS`, canonical (`operator::access`).
    pub operators: Arc<HashSet<String>>,
    /// `API_OPERATOR_CONTACT` (`operator::measure`).
    pub operator_contact: Option<OperatorContact>,
    /// `API_REGISTRATION`.
    pub registration: RegistrationMode,
    /// `API_TOTP_KEY` (`auth::two_factor`); `None` without it.
    pub totp_key: Option<TotpKey>,
    /// The passkeys' relying party at `public_url` (`auth::passkeys`);
    /// `None` without one.
    pub webauthn: Option<Arc<webauthn_rs::Webauthn>>,
    /// [`Config::startup_warnings`]: `main` logs them, `GET /api/operator`
    /// shows them.
    pub startup_warnings: Arc<[StartupWarning]>,
    /// Sign-in through OpenID Connect; `None` while it is off.
    pub oidc: Option<Arc<crate::auth::oidc::Oidc>>,
    /// `API_DIRECTORY`: the server directory is on (`directory`).
    pub directory: bool,
    /// Wakes the purge of deleted accounts (`account::deletion`).
    pub(crate) account_purge: Arc<tokio::sync::Notify>,
    pub(crate) purge_worker_started: Arc<AtomicBool>,
    /// Wakes the picture worker (`attachments::media`).
    pub(crate) pictures_due: Arc<tokio::sync::Notify>,
    /// `API_EXPORT_RETENTION_HOURS`.
    pub export_retention: Duration,
    /// `API_EXPORT_MAX_BYTES`.
    pub export_max_bytes: u64,
    /// Wakes the data export worker (`account::export`).
    pub(crate) account_export: Arc<tokio::sync::Notify>,
    pub(crate) export_worker_started: Arc<AtomicBool>,
    /// `API_ACCOUNT_RETENTION_DAYS`: unused accounts are deleted after this
    /// many days (`account::retention`); `None` keeps them.
    pub account_retention_days: Option<u32>,
    /// `API_ACCOUNT_DELETION_GRACE_DAYS`: how long a deleted account can
    /// still be restored (`account::deletion`); 0 deletes it at once.
    pub account_deletion_grace_days: u32,
    /// `API_MIN_AGE`: the age registration asks to confirm.
    pub min_age: Option<u8>,
    pub(crate) retention_worker_started: Arc<AtomicBool>,
    /// The sweeper of the public feedback form (`feedback::public`).
    pub(crate) feedback_worker_started: Arc<AtomicBool>,
    /// The sweeper of old server audit entries (`servers::audit`).
    pub(crate) audit_worker_started: Arc<AtomicBool>,
    /// The message deletions of bans (`servers::ban_deletion`).
    pub(crate) ban_deletion_worker_started: Arc<AtomicBool>,
    /// The operators' report mails (`operator::report_mail`).
    pub(crate) report_mail_worker_started: Arc<AtomicBool>,
    /// The end of operator measures (`operator::measure`).
    pub(crate) measure_worker_started: Arc<AtomicBool>,
    pub(crate) server_tag_worker_started: Arc<AtomicBool>,
    pub(crate) join_request_worker_started: Arc<AtomicBool>,
    pub(crate) stats_worker_started: Arc<AtomicBool>,
    pub(crate) presence_worker_started: Arc<AtomicBool>,
    pub(crate) afk_worker_started: Arc<AtomicBool>,
    pub(crate) call_worker_started: Arc<AtomicBool>,
    /// The sending of scheduled messages (`messages::scheduled`).
    pub(crate) scheduled_worker_started: Arc<AtomicBool>,
    pub(crate) poll_worker_started: Arc<AtomicBool>,
    /// The reminders of saved messages (`messages::bookmarks`).
    pub(crate) reminder_worker_started: Arc<AtomicBool>,
    /// The starts of server events (`servers::events`).
    pub(crate) event_worker_started: Arc<AtomicBool>,
    /// How long one media ticket keeps the session's media authority
    /// renewed (`media::MEDIA_DEMAND`).
    pub media_demand: Duration,
    /// How long kick, ban and server delete wait for the server row
    /// (`servers::membership::SERVER_LOCK_WAIT`).
    pub server_lock_wait: Duration,
    /// How long an access change waits for Redis to say who is in voice
    /// ([`crate::servers::access::VOICE_LOOKUP_WAIT`]).
    pub voice_lookup_wait: Duration,
    /// How long a ban's answer waits for the deletion of the messages
    /// (`servers::ban_deletion::ANSWER_WAIT`).
    pub ban_deletion_wait: Duration,
    /// Which background workers `app()` starts and how often each looks for
    /// work on its own.
    pub workers: Workers,
    /// Which of those workers have finished a pass, for the start-up check
    /// in `tests/workers.rs` (GEL-434).
    pub worker_passes: Arc<WorkerPasses>,
}

/// The background workers `app()` starts, each with the interval at which it
/// looks for work without being woken; `None` leaves that worker off. A
/// server runs all of them at [`Workers::default`]. Tests switch off the
/// workers whose steps they drive by hand, so the app's own copy cannot take
/// the work first, and shorten the intervals they would otherwise wait for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Workers {
    /// Gateway outbox delivery (`gateway::delivery`): a write wakes it, and
    /// it polls this often for rows a wake missed.
    pub delivery: Option<Duration>,
    /// Object deletion and upload expiry (`attachments::cleanup`).
    pub storage_cleanup: Option<Duration>,
    /// Picture metadata and thumbnails (`attachments::media`), between wakes.
    pub pictures: Option<Duration>,
    /// Purge of deleted accounts (`account::deletion`), between wakes.
    pub account_purge: Option<Duration>,
    /// Data exports and their retention (`account::export`), between wakes.
    pub account_export: Option<Duration>,
    /// Warnings and deletions of unused accounts (`account::retention`).
    /// Off as well while `API_ACCOUNT_RETENTION_DAYS` is unset.
    pub account_retention: Option<Duration>,
    /// Link preview jobs, and the sweep of old previews at this interval
    /// (`previews`). Off as well while previews are off.
    pub link_previews: Option<Duration>,
    /// End of timed presence modes (`presence`).
    pub presence_modes: Option<Duration>,
    /// Last-call pushes before a session ends (`push::last_call`). Off as
    /// well while push is off.
    pub last_call: Option<Duration>,
    /// Sweep of the public feedback form's pending entries
    /// (`feedback::public`).
    pub feedback_sweep: Option<Duration>,
    /// Removal of server audit entries older than 90 days
    /// (`servers::audit`).
    pub audit_sweep: Option<Duration>,
    /// Message deletions of bans that a restart or an error left behind
    /// (`servers::ban_deletion`).
    pub ban_deletions: Option<Duration>,
    /// The trailing report mails to operators (`operator::report_mail`).
    pub report_mail: Option<Duration>,
    /// The end of blocks, delistings and disablings whose end date passed
    /// (`operator::measure`).
    pub measure_expiry: Option<Duration>,
    /// The sending of scheduled messages (`messages::scheduled`).
    pub scheduled_messages: Option<Duration>,
    /// End of polls whose time is up (`messages::polls`).
    pub polls: Option<Duration>,
    /// The reminders of saved messages (`messages::bookmarks`).
    pub reminders: Option<Duration>,
    /// The starts of server events, and the end of old ones
    /// (`servers::events`).
    pub events: Option<Duration>,
    /// The moves of idle members to the AFK channel (`servers::afk`).
    pub afk: Option<Duration>,
    /// The end of calls in conversations (`dms::calls`), between wakes.
    pub calls: Option<Duration>,
    /// The announcements of changed server tags (`directory::tags`).
    pub server_tags: Option<Duration>,
    /// The trailing notices of new join requests, and the end of the
    /// history of decided ones (`directory::requests`).
    pub join_requests: Option<Duration>,
    /// The writing of voice time and the end of old weeks
    /// (`servers::stats`).
    pub server_stats: Option<Duration>,
}

impl Workers {
    /// Every worker off: a test that drives each step it needs by hand.
    pub const fn none() -> Self {
        Self {
            delivery: None,
            storage_cleanup: None,
            pictures: None,
            account_purge: None,
            account_export: None,
            account_retention: None,
            link_previews: None,
            presence_modes: None,
            last_call: None,
            feedback_sweep: None,
            audit_sweep: None,
            ban_deletions: None,
            report_mail: None,
            measure_expiry: None,
            scheduled_messages: None,
            polls: None,
            reminders: None,
            events: None,
            afk: None,
            calls: None,
            server_tags: None,
            join_requests: None,
            server_stats: None,
        }
    }
}

impl Default for Workers {
    fn default() -> Self {
        Self {
            delivery: Some(crate::gateway::delivery::POLL),
            storage_cleanup: Some(crate::attachments::cleanup::TICK),
            pictures: Some(crate::attachments::media::TICK),
            account_purge: Some(crate::account::deletion::TICK),
            account_export: Some(crate::account::export::TICK),
            account_retention: Some(crate::account::retention::TICK),
            link_previews: Some(crate::previews::SWEEP_EVERY),
            presence_modes: Some(crate::presence::SWEEP_EVERY),
            last_call: Some(crate::push::last_call::SWEEP_EVERY),
            feedback_sweep: Some(crate::feedback::public::SWEEP_EVERY),
            audit_sweep: Some(crate::servers::audit::SWEEP_EVERY),
            ban_deletions: Some(crate::servers::ban_deletion::TICK),
            report_mail: Some(crate::operator::report_mail::SWEEP_EVERY),
            measure_expiry: Some(crate::operator::measure::SWEEP_EVERY),
            scheduled_messages: Some(crate::messages::scheduled::TICK),
            polls: Some(crate::messages::polls::TICK),
            reminders: Some(crate::messages::bookmarks::TICK),
            events: Some(crate::servers::events::TICK),
            afk: Some(crate::servers::afk::SWEEP_EVERY),
            calls: Some(crate::dms::calls::TICK),
            server_tags: Some(crate::directory::tags::TICK),
            join_requests: Some(crate::directory::requests::SWEEP_EVERY),
            server_stats: Some(crate::servers::stats::SWEEP_EVERY),
        }
    }
}

/// A background worker's loop, as [`WorkerPasses`] records it. Storage
/// cleanup runs two; link previews count their sweep (their jobs wait for a
/// message, not a timer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Worker {
    Delivery,
    StorageDeletes,
    UploadExpiry,
    Pictures,
    AccountPurge,
    AccountExport,
    AccountRetention,
    PreviewSweep,
    PresenceModes,
    LastCall,
    FeedbackSweep,
    AuditSweep,
    BanDeletions,
    ReportMail,
    MeasureExpiry,
    ScheduledMessages,
    Polls,
    Reminders,
    Events,
    Afk,
    Calls,
    ServerTags,
    JoinRequests,
    ServerStats,
}

/// The background workers that finished a pass in this process; a pass
/// counts once its work ran without an error. `tests/workers.rs` waits on it
/// to check that a server starts every worker (GEL-434). After a worker's
/// first pass, its later ones change nothing and wake nobody.
#[derive(Debug)]
pub struct WorkerPasses(tokio::sync::watch::Sender<HashSet<Worker>>);

impl Default for WorkerPasses {
    fn default() -> Self {
        Self(tokio::sync::watch::Sender::new(HashSet::new()))
    }
}

impl WorkerPasses {
    pub(crate) fn finished(&self, worker: Worker) {
        self.0.send_if_modified(|passed| passed.insert(worker));
    }

    /// Returns once `worker` has finished a pass.
    pub async fn first(&self, worker: Worker) {
        let mut passed = self.0.subscribe();
        // The sender lives as long as `self`, so the wait cannot fail.
        let _ = passed.wait_for(|passed| passed.contains(&worker)).await;
    }
}

#[derive(Debug)]
pub enum StateError {
    Database(sqlx::Error),
    Redis(redis::RedisError),
    Store(String),
    Http(String),
    Mail(String),
    Oidc(String),
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(err) => write!(f, "invalid DATABASE_URL: {err}"),
            Self::Redis(err) => write!(f, "invalid REDIS_URL: {err}"),
            Self::Store(err) => write!(f, "invalid object store: {err}"),
            Self::Http(err) => write!(f, "http client: {err}"),
            Self::Mail(err) => write!(f, "mail: {err}"),
            Self::Oidc(err) => write!(f, "sign-in provider: {err}"),
        }
    }
}

impl std::error::Error for StateError {}

/// How long a socket's check waits for a connection of the gateway pool
/// before the socket ends.
const GATEWAY_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(10);

impl AppState {
    pub fn from_config(config: &Config) -> Result<Self, StateError> {
        let pg_connect =
            PgConnectOptions::from_str(&config.database_url).map_err(StateError::Database)?;

        let db = PgPoolOptions::new()
            .max_connections(config.db_max_connections)
            .acquire_timeout(config.ready_timeout)
            .connect_lazy_with(pg_connect.clone());
        let mut state = Self::with_pool(config, db)?;
        if config.db_gateway_connections > 0 {
            // Sockets queue for this pool under load; waiting delays their
            // next batch, so it may take longer than a request would.
            state.gateway_db = PgPoolOptions::new()
                .max_connections(config.db_gateway_connections)
                .acquire_timeout(GATEWAY_ACQUIRE_TIMEOUT)
                // A wait of a few seconds is normal here during a connect
                // wave; warn only when it nears the timeout.
                .acquire_slow_threshold(GATEWAY_ACQUIRE_TIMEOUT / 2)
                .connect_lazy_with(pg_connect);
        }
        Ok(state)
    }

    /// Like `from_config` but with a caller-supplied pool. Integration tests
    /// use it to point the app at a per-test database from `#[sqlx::test]`.
    pub fn with_pool(config: &Config, db: PgPool) -> Result<Self, StateError> {
        let pg_connect =
            PgConnectOptions::from_str(&config.database_url).map_err(StateError::Database)?;
        let redis = redis::Client::open(config.redis_url.as_str()).map_err(StateError::Redis)?;
        let store = if config.minio.is_none() && config.allow_memory_store {
            Ok(ObjectStore::memory())
        } else {
            ObjectStore::from_minio(config.minio.as_ref())
        }
        .map_err(|err| StateError::Store(err.to_string()))?;
        let metrics = Arc::new(HttpMetrics::new());
        let gifs = config
            .gifs
            .as_ref()
            .map(|gifs| Gifs::new(gifs, metrics.clone()))
            .transpose()
            .map_err(|err| StateError::Http(err.to_string()))?;
        let push = config
            .push
            .as_ref()
            .map(crate::push::Push::new)
            .transpose()
            .map_err(StateError::Http)?;
        let mail = config
            .mail
            .as_ref()
            .map(crate::mail::Mailer::new)
            .transpose()
            .map_err(StateError::Mail)?;
        let oidc = config
            .oidc
            .as_ref()
            .map(crate::auth::oidc::Oidc::new)
            .transpose()
            .map_err(StateError::Oidc)?
            .map(Arc::new);
        let gateway = Gateway::new(redis.clone(), config.ws_replay, config.ws_presence_ttl);

        Ok(Self {
            gateway_db: db.clone(),
            db,
            pg_connect,
            redis: redis.clone(),
            ready_timeout: config.ready_timeout,
            cookie_secure: config.cookie_secure,
            allow_plain_http: config.allow_plain_http,
            session_ttl: config.session_ttl,
            session_idle: config.session_idle,
            connections: gateway.connections.clone(),
            events: gateway.events.clone(),
            gateway,
            ws_heartbeat: config.ws_heartbeat,
            ws_dead: config.ws_dead,
            ws_idle: config.ws_idle,
            ws_offline_wait: OFFLINE_WAIT,
            ws_replay_deadline: REPLAY_DEADLINE,
            ws_stop_wait: STOP_WAIT,
            ws_shared_checks: config.ws_shared_checks,
            ice_servers: config.ice_servers.clone(),
            turn_auth_secret: config.turn_auth_secret.clone(),
            turn_cred_ttl: config.turn_cred_ttl,
            media_ticket_ttl: config.media_ticket_ttl,
            store,
            thumbnails: Arc::default(),
            storage_worker_started: Arc::new(AtomicBool::new(false)),
            media_worker_started: Arc::new(AtomicBool::new(false)),
            limits: config.limits,
            limiter: Arc::new(Limiter::new()),
            metrics,
            gifs,
            push,
            previews: config.previews.as_ref().map(LinkPreviews::new),
            mail,
            public_url: config.public_url.clone(),
            operators: Arc::new(config.operators.clone()),
            operator_contact: config.operator_contact.clone(),
            registration: config.registration,
            totp_key: config.totp_key.clone(),
            webauthn: config
                .public_url
                .as_ref()
                .and_then(crate::auth::passkeys::relying_party),
            startup_warnings: config.startup_warnings().into(),
            oidc,
            directory: config.directory,
            account_purge: Arc::new(tokio::sync::Notify::new()),
            purge_worker_started: Arc::new(AtomicBool::new(false)),
            pictures_due: Arc::new(tokio::sync::Notify::new()),
            export_retention: config.export_retention,
            export_max_bytes: config.export_max_bytes,
            account_export: Arc::new(tokio::sync::Notify::new()),
            export_worker_started: Arc::new(AtomicBool::new(false)),
            account_retention_days: config.account_retention_days,
            account_deletion_grace_days: config.account_deletion_grace_days,
            min_age: config.min_age,
            retention_worker_started: Arc::new(AtomicBool::new(false)),
            feedback_worker_started: Arc::new(AtomicBool::new(false)),
            audit_worker_started: Arc::new(AtomicBool::new(false)),
            ban_deletion_worker_started: Arc::new(AtomicBool::new(false)),
            report_mail_worker_started: Arc::new(AtomicBool::new(false)),
            measure_worker_started: Arc::new(AtomicBool::new(false)),
            server_tag_worker_started: Arc::new(AtomicBool::new(false)),
            join_request_worker_started: Arc::new(AtomicBool::new(false)),
            stats_worker_started: Arc::new(AtomicBool::new(false)),
            presence_worker_started: Arc::new(AtomicBool::new(false)),
            afk_worker_started: Arc::new(AtomicBool::new(false)),
            call_worker_started: Arc::new(AtomicBool::new(false)),
            scheduled_worker_started: Arc::new(AtomicBool::new(false)),
            poll_worker_started: Arc::new(AtomicBool::new(false)),
            reminder_worker_started: Arc::new(AtomicBool::new(false)),
            event_worker_started: Arc::new(AtomicBool::new(false)),
            media_demand: crate::media::MEDIA_DEMAND,
            server_lock_wait: crate::servers::membership::SERVER_LOCK_WAIT,
            voice_lookup_wait: crate::servers::access::VOICE_LOOKUP_WAIT,
            ban_deletion_wait: crate::servers::ban_deletion::ANSWER_WAIT,
            workers: Workers::default(),
            worker_passes: Arc::default(),
        })
    }

    /// Applies pending `api/migrations` to the configured database. Called
    /// once at boot, before the listener accepts traffic.
    pub async fn migrate(&self) -> Result<(), sqlx::migrate::MigrateError> {
        crate::migrations::run(&self.db).await
    }

    /// Starts a background worker once per process: `pass` runs `every`
    /// after the start and then after each pass, until the pool closes.
    pub(crate) fn start_worker<F>(
        &self,
        every: Option<Duration>,
        started: &AtomicBool,
        pass: impl Fn(Self) -> F + Send + 'static,
    ) where
        F: Future<Output = ()> + Send + 'static,
    {
        let Some(every) = every else {
            return;
        };
        if started.swap(true, Ordering::AcqRel) {
            return;
        }
        let state = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                if state.db.is_closed() {
                    break;
                }
                pass(state.clone()).await;
            }
        });
    }

    /// Ticket ICE list. Static username/password unless `TURN_AUTH_SECRET`
    /// is an explicit private secret (coturn REST).
    pub fn ticket_ice_servers(&self, user_id: Uuid) -> Vec<IceServer> {
        let Some(secret) = self.turn_auth_secret.as_deref() else {
            return self.ice_servers.clone();
        };
        if secret.is_empty() || self.ice_servers.is_empty() {
            return self.ice_servers.clone();
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let (username, credential) = ice::turn_rest_credentials(
            secret,
            &user_id.to_string(),
            self.turn_cred_ttl.as_secs(),
            now,
        );
        ice::with_turn_credentials(&self.ice_servers, &username, &credential)
    }
}
