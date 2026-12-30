//! Web Push (issue #243): direct messages and mentions reach a browser or an
//! installed app that is closed. A browser subscribes with the push service
//! its vendor runs; on a new message the server encrypts a short preview for
//! each subscription of the recipients and posts it there.
//!
//! Nothing is pushed for a conversation someone muted or set to "nothing"
//! (#242), nor to a page of the app that is in front and follows the
//! conversation (`ClientFrame::Focus`).
//!
//! A server channel pushes by the level each member has for it (#616), as
//! the pages announce it (`wantsNotification` in
//! web/src/messages/notifyLevel.ts). A mention reaches everyone it names
//! but those at "nothing", at once. A message that names nobody reaches the
//! members at "all": not while they use the app on any device, and at most
//! once per channel in [`ORDINARY_WINDOW`]. A member without a setting of
//! their own has the server's default level, which its owner chooses
//! (GEL-203).
//!
//! A member whose server setting ignores `@everyone` and `@here` (GEL-207)
//! and whom the message does not name personally (`names_personally`,
//! migration 0084) is not mentioned by it: they hear it as a message that
//! names nobody, titled as one.
//!
//! Someone going live in a voice channel pushes by the member's Live choice
//! for the server, else like a message that names nobody ([`voice`]): the
//! voice channel's own setting is its chat's (GEL-211), whose messages push
//! like a text channel's.
//!
//! An account in Do not disturb (#590) gets no push at all while it lasts.
//!
//! Each device decides for its own subscription (GEL-235): `enabled` off
//! takes no push at all, last call included, and `kinds` names the
//! [`Kind`]s it takes. A recall still reaches whoever took the push it
//! recalls.
//!
//! An account that hides the content of its notifications (#268) gets only
//! "Neue Nachricht von Ada": no preview, no conversation. Until a person
//! confirms the content notice of a channel or server (GEL-264), its
//! messages push as "Neue Nachricht in #kanal".
//!
//! A deleted message is recalled (#277): each subscription that took its
//! push gets another one under the same `Topic`. A push service still
//! holding the first (a phone offline) replaces it; one already shown is
//! replaced on screen by "Nachricht gelöscht" (`web/public/sw.js`).
//!
//! A read withdraws (GEL-239): once the account reads a conversation on one
//! device, each of its other subscriptions that took a push of it up to the
//! read message gets a quiet push that closes those notifications
//! ([`withdraw`]). A message's push offers "Als gelesen markieren" where the
//! browser shows actions; the worker then marks the conversation read with
//! the device's session, as the app would.
//!
//! The words of a push come from `crate::i18n`, in each recipient's locale
//! (#314).

pub mod events;
pub mod join_requests;
pub mod last_call;
pub mod reaction;
pub mod reminder;
pub mod voice;
pub mod webpush;

use std::{collections::HashMap, time::Duration};

use axum::{
    Router,
    extract::State,
    http::StatusCode,
    response::Json,
    routing::{get, post},
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::{
    auth::session::{CurrentSession, CurrentUser},
    config::PushConfig,
    error::{ApiError, FieldErrors},
    i18n::{self, ChannelName, Locale, Starter, TimeFormat},
    json::Body,
    messages::{
        Author, Message,
        tokens::{self, Token},
    },
    operator::{self, messages::Arrived},
    previews::urls::{mask_spoilers, unmarked},
    servers::{
        DefaultLevel, content_warning,
        member_profile::Shown,
        permissions::{Permission, Permissions},
    },
    state::AppState,
};
use webpush::{Receiver, Vapid};

/// What a push is about, as a device chooses what it takes (GEL-235):
/// `push_subscriptions.kinds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Kind {
    /// A message in a server channel, mention or not, and new requests to
    /// join a server.
    Server,
    /// A direct message, and an operator message.
    Dm,
    /// A friend or message request, and its acceptance, and the decline of a
    /// request to join a server.
    Request,
    /// A Live, a call that began, a ring into a voice channel, and a call in
    /// a DM or group.
    Voice,
}

impl Kind {
    /// What a subscription takes unless its device chose otherwise.
    const ALL: [Kind; 4] = [Kind::Server, Kind::Dm, Kind::Request, Kind::Voice];
}

/// More subscriptions per account are not kept; the oldest go first.
const MAX_PER_USER: i64 = 20;
const MAX_ENDPOINT: usize = 1024;
/// A push older than this is not worth showing any more. As long, a push
/// service may still hold it, and a deleted message recalls it.
const TTL_SECS: u64 = 3600;
/// How long `push_receipts` keep who took a push: as long, a read on
/// another device withdraws its notification, which may stay on a screen
/// long after the push service let go of it.
const RECEIPTS_KEPT: Duration = Duration::from_secs(7 * 24 * 3600);
/// `@everyone` in a server with more members than this pushes only to the
/// ones named in the message: a crowd that large is not paged by phone.
/// More at "all" by the server's default level than this are not paged by
/// that default: only those who chose "all" themselves are ([`listening`],
/// [`voice`]), and more of them than this by none.
const MAX_RECIPIENTS: usize = 500;
/// `@everyone` pushes per server within [`EVERYONE_WINDOW`], whoever wrote
/// them; beyond that only the members named in the message are pushed to.
const EVERYONE_PER_WINDOW: u32 = 5;
const EVERYONE_WINDOW: Duration = Duration::from_secs(10 * 60);
/// Messages being pushed at once across the process; direct messages,
/// server mentions and ordinary server messages each on their own: a few
/// large `@everyone` fan-outs must not crowd out DMs, nor a lively channel
/// the mentions. A burst beyond that is dropped (and counted as
/// `push_dropped`): pushes are best effort, and the pages show everything on
/// their own.
const MAX_DELIVERIES: usize = 16;
/// Pushes of one delivery on their way at once. Each holds a connection of
/// its own (HTTP/1.1), for up to ten seconds where the service hangs.
const AT_ONCE: usize = 8;
/// The same for a delivery that got a share of [`WIDE_CONNECTIONS`], for each
/// push service on its own: one that hangs does not hold up the others.
const AT_ONCE_WIDE: usize = 32;
/// Connections all wide deliveries of the process may hold together. A
/// delivery that finds too few left sends as one always could, [`AT_ONCE`].
/// The API's sockets share the container's limit of open files, often 1,024.
const WIDE_CONNECTIONS: usize = 128;
/// The ordinary messages of one channel push at most once in this time: a
/// lively conversation is one buzz on a phone, not one per line. Mentions
/// are not held back by it.
const ORDINARY_WINDOW: Duration = Duration::from_secs(30);

const PREVIEW_CHARS: usize = 180;

/// How often expired `push_receipts` are dropped.
const PRUNE_EVERY: Duration = Duration::from_secs(10 * 60);

#[derive(Clone)]
pub struct Push {
    vapid: Vapid,
    hosts: Vec<String>,
    http: reqwest::Client,
    dm_deliveries: std::sync::Arc<tokio::sync::Semaphore>,
    server_deliveries: std::sync::Arc<tokio::sync::Semaphore>,
    /// Server messages that name nobody.
    channel_deliveries: std::sync::Arc<tokio::sync::Semaphore>,
    /// [`WIDE_CONNECTIONS`] not taken.
    wide_connections: std::sync::Arc<tokio::sync::Semaphore>,
    /// When this process last dropped expired receipts (Unix seconds).
    pruned_at: std::sync::Arc<std::sync::atomic::AtomicI64>,
    /// The [`last_call`] worker runs once per process.
    last_call_started: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Recalls spawned and not yet ended: they take a delivery slot only
    /// after reading their receipts ([`recall`]).
    recalls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

/// One recall in [`Push::recalls`], taken back when its task ends.
struct Recalling(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Recalling {
    fn start(recalls: &std::sync::Arc<std::sync::atomic::AtomicUsize>) -> Self {
        recalls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(recalls.clone())
    }
}

impl Drop for Recalling {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Push {
    /// Message and request pushes still being decided or sent on this
    /// process. Tests wait for none before they check what went out.
    pub fn deliveries_under_way(&self) -> usize {
        [
            &self.dm_deliveries,
            &self.server_deliveries,
            &self.channel_deliveries,
        ]
        .iter()
        .map(|deliveries| MAX_DELIVERIES - deliveries.available_permits())
        .sum::<usize>()
            + self.recalls.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn new(config: &PushConfig) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            // A push service answers itself; a redirect could lead anywhere.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|err| format!("push client: {err}"))?;
        Ok(Self {
            vapid: config.vapid.clone(),
            hosts: config.hosts.clone(),
            http,
            dm_deliveries: std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_DELIVERIES)),
            server_deliveries: std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_DELIVERIES)),
            channel_deliveries: std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_DELIVERIES)),
            wide_connections: std::sync::Arc::new(tokio::sync::Semaphore::new(WIDE_CONNECTIONS)),
            pruned_at: Default::default(),
            last_call_started: Default::default(),
            recalls: Default::default(),
        })
    }

    /// Drops receipts past [`RECEIPTS_KEPT`], at most once per
    /// [`PRUNE_EVERY`] and process: nothing reads them any more.
    async fn prune_receipts(&self, state: &AppState) {
        use std::sync::atomic::Ordering;
        let now = chrono::Utc::now().timestamp();
        let last = self.pruned_at.load(Ordering::Relaxed);
        if now - last < PRUNE_EVERY.as_secs() as i64
            || self
                .pruned_at
                .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
        {
            return;
        }
        let _ = sqlx::query(
            "DELETE FROM push_receipts WHERE sent_at < now() - make_interval(secs => $1)",
        )
        .bind(RECEIPTS_KEPT.as_secs_f64())
        .execute(&state.db)
        .await;
    }

    /// The push service's origin for an endpoint this server may post to.
    /// HTTPS on its default port to one of the allowed hosts; plain HTTP,
    /// and any port, only to a loopback address listed explicitly (tests).
    pub fn audience(&self, endpoint: &str) -> Option<String> {
        let url = url::Url::parse(endpoint).ok()?;
        let host = url.host_str()?.to_ascii_lowercase();
        let allowed = self
            .hosts
            .iter()
            .any(|h| host == *h || host.ends_with(&format!(".{h}")));
        let loopback = matches!(
            url.host(),
            Some(url::Host::Ipv4(ip)) if ip.is_loopback()
        );
        let scheme_ok = loopback || (url.scheme() == "https" && url.port().is_none());
        let scheme_ok = scheme_ok && matches!(url.scheme(), "https" | "http");
        (allowed && scheme_ok && url.username().is_empty() && url.password().is_none())
            .then(|| url.origin().ascii_serialization())
    }
}

pub fn router() -> Router<AppState> {
    Router::new().route("/api/push/key", get(key)).route(
        "/api/push/subscriptions",
        post(subscribe).delete(unsubscribe),
    )
}

#[derive(Serialize)]
struct KeyBody {
    /// The server's application server key; null without push.
    key: Option<String>,
}

async fn key(State(state): State<AppState>, CurrentUser(_): CurrentUser) -> Json<KeyBody> {
    Json(KeyBody {
        key: state.push.as_ref().map(|push| push.vapid.public.clone()),
    })
}

#[derive(Deserialize)]
struct Keys {
    p256dh: String,
    auth: String,
}

/// What `PushSubscription.toJSON()` gives, and the device's choice
/// (GEL-235). Without one, a new subscription takes every push and one of
/// the same account keeps what it had.
#[derive(Deserialize)]
struct SubscribeBody {
    endpoint: String,
    keys: Keys,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    kinds: Option<Vec<KindField>>,
}

/// A kind as a client names it: one this server does not know is a field
/// error, not a malformed body.
#[derive(Deserialize)]
#[serde(untagged)]
enum KindField {
    Known(Kind),
    Unknown(serde::de::IgnoredAny),
}

/// The kinds named, each once; `None` when one is unknown.
fn known(kinds: Vec<KindField>) -> Option<Vec<Kind>> {
    let mut kinds = kinds
        .into_iter()
        .map(|kind| match kind {
            KindField::Known(kind) => Some(kind),
            KindField::Unknown(_) => None,
        })
        .collect::<Option<Vec<_>>>()?;
    kinds.sort_unstable();
    kinds.dedup();
    Some(kinds)
}

async fn subscribe(
    State(state): State<AppState>,
    session: CurrentSession,
    Body(body): Body<SubscribeBody>,
) -> Result<StatusCode, ApiError> {
    let push = state.push.as_ref().ok_or(ApiError::NotFound)?;
    let mut errors = FieldErrors::new();
    if body.endpoint.len() > MAX_ENDPOINT || push.audience(&body.endpoint).is_none() {
        errors.insert("endpoint", "invalid");
    }
    if Receiver::parse(&body.keys.p256dh, &body.keys.auth).is_err() {
        errors.insert("keys", "invalid");
    }
    let kinds = match body.kinds.map(known) {
        Some(None) => {
            errors.insert("kinds", "invalid");
            None
        }
        kinds => kinds.flatten(),
    };
    if !errors.is_empty() {
        return Err(ApiError::Validation(errors));
    }
    let user = session.user.id;
    // Holds the session row: a logout or revocation in the meantime ends in
    // 401, not in a foreign key violation.
    let mut tx = session
        .lock_live(&state.db)
        .await?
        .ok_or(ApiError::Unauthenticated)?;
    // A browser that signs in as someone else keeps its endpoint and its
    // keys: it moves, and takes every push until its device chooses again.
    // Someone who only knows the endpoint cannot take it over; their
    // request changes nothing.
    sqlx::query(
        "INSERT INTO push_subscriptions (endpoint,user_id,session_hash,p256dh,auth,enabled,kinds)
         VALUES ($1,$2,$3,$4,$5,COALESCE($6,true),COALESCE($7,$8)) ON CONFLICT (endpoint) DO UPDATE
         SET user_id=EXCLUDED.user_id, session_hash=EXCLUDED.session_hash,
             p256dh=EXCLUDED.p256dh, auth=EXCLUDED.auth, created_at=now(),
             warned_at=CASE WHEN push_subscriptions.session_hash=EXCLUDED.session_hash
                            THEN push_subscriptions.warned_at END,
             enabled=CASE WHEN $6::boolean IS NULL
                               AND push_subscriptions.user_id=EXCLUDED.user_id
                          THEN push_subscriptions.enabled ELSE EXCLUDED.enabled END,
             kinds=CASE WHEN $7::text[] IS NULL
                             AND push_subscriptions.user_id=EXCLUDED.user_id
                        THEN push_subscriptions.kinds ELSE EXCLUDED.kinds END
         WHERE push_subscriptions.user_id=EXCLUDED.user_id
            OR (push_subscriptions.p256dh=EXCLUDED.p256dh
                AND push_subscriptions.auth=EXCLUDED.auth)",
    )
    .bind(&body.endpoint)
    .bind(user)
    .bind(&session.hash)
    .bind(&body.keys.p256dh)
    .bind(&body.keys.auth)
    .bind(body.enabled)
    .bind(kinds)
    .bind(Kind::ALL.as_slice())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM push_subscriptions WHERE user_id=$1 AND endpoint NOT IN (
           SELECT endpoint FROM push_subscriptions WHERE user_id=$1
           ORDER BY created_at DESC LIMIT $2)",
    )
    .bind(user)
    .bind(MAX_PER_USER)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct UnsubscribeBody {
    endpoint: String,
}

async fn unsubscribe(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<UnsubscribeBody>,
) -> Result<StatusCode, ApiError> {
    sqlx::query("DELETE FROM push_subscriptions WHERE endpoint=$1 AND user_id=$2")
        .bind(&body.endpoint)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What a push is about: the fields the page puts on its own notifications,
/// so taps and dedupe work alike (`web/public/sw.js`).
struct Payload<'a> {
    title: &'a str,
    body: &'a str,
    path: &'a str,
    user: Uuid,
    channel: Uuid,
    message: Uuid,
    at: chrono::DateTime<chrono::Utc>,
    /// The push takes back what an earlier one showed.
    recall: Option<Recall>,
}

/// Why a push takes back what an earlier one of its conversation showed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Recall {
    /// The message was deleted: its notification says so instead.
    Deleted,
    /// The account read the conversation up to the message on another
    /// device (GEL-239): its notifications up to then close.
    Read,
}

impl Payload<'_> {
    /// The push message, as a declarative one (Push API, `"web_push": 8030`;
    /// #616). A browser that knows them (Safari from iOS 18.4) builds the
    /// notification itself and, the message being `mutable`, hands it to the
    /// worker first; whatever the worker does not manage (it was removed, it
    /// failed, it showed nothing) the browser shows as declared, and no
    /// subscription is lost over a push that showed nothing. Every other
    /// browser hands the worker the JSON as before.
    ///
    /// `navigate` is where a tap leads when no worker answers it. The worker
    /// reads the payload under `notification` as well.
    fn encode(&self, navigate: &str, locale: Locale) -> serde_json::Result<Vec<u8>> {
        self.encode_with(navigate, locale, &Extras::default())
    }

    /// As [`Payload::encode`], with what only a message's push carries.
    fn encode_with(
        &self,
        navigate: &str,
        locale: Locale,
        extras: &Extras<'_>,
    ) -> serde_json::Result<Vec<u8>> {
        #[derive(Serialize)]
        struct Message<'a> {
            web_push: u16,
            notification: Declared<'a>,
            mutable: bool,
        }
        #[derive(Serialize)]
        struct Declared<'a> {
            title: &'a str,
            body: &'a str,
            navigate: &'a str,
            /// The tag of the worker and the pages: one notification per
            /// conversation and account.
            tag: String,
            lang: &'static str,
            renotify: bool,
            silent: bool,
            data: Data<'a>,
        }
        #[derive(Serialize)]
        struct Data<'a> {
            path: &'a str,
            user: Uuid,
            channel: Uuid,
            message: Uuid,
            at: chrono::DateTime<chrono::Utc>,
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            recall: bool,
            /// With `recall`: the conversation was read, nothing deleted. The
            /// title and body show only where the browser displays the
            /// declarative push itself, without the worker.
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            read: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            icon: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            more: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            many: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            many_title: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            many_body: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            read_action: Option<&'a str>,
        }
        serde_json::to_vec(&Message {
            web_push: 8030,
            notification: Declared {
                title: self.title,
                body: self.body,
                navigate,
                tag: format!("gelabber:{}:{}", self.user, self.channel),
                lang: locale.as_str(),
                // A recall replaces what is on screen without a sound.
                renotify: self.recall.is_none(),
                silent: self.recall.is_some(),
                data: Data {
                    path: self.path,
                    user: self.user,
                    channel: self.channel,
                    message: self.message,
                    at: self.at,
                    recall: self.recall.is_some(),
                    read: self.recall == Some(Recall::Read),
                    icon: extras.icon,
                    more: extras.more,
                    many: extras.many,
                    many_title: extras.many_title,
                    many_body: extras.many_body,
                    read_action: extras.read_action,
                },
            },
            mutable: true,
        })
    }
}

/// What a message's push carries for the worker beyond [`Payload`], in the
/// notification's `data` (GEL-201). A worker of the release before reads
/// neither and shows the app's icon and no count.
#[derive(Default)]
struct Extras<'a> {
    /// The author's picture, as a path of this server. It needs the
    /// session, so only the worker can load it; the declared notification
    /// names no icon.
    icon: Option<&'a str>,
    /// "{count} neue Nachrichten" in the recipient's language: what the
    /// body ends with when the notification replaces an older one of its
    /// conversation (GEL-514). The worker counts those; it has no texts of
    /// its own. Empty with the content hidden: no count is said (F14).
    more: Option<&'a str>,
    /// With the content hidden, the title from the second message on
    /// ("Neue Nachrichten von Ada"), where the title names a single one.
    many: Option<&'a str>,
    /// Otherwise the title from the second message on of a channel: its
    /// place, "#allgemein · Runde", as several may come from several
    /// people (F13). Not `many`: a worker of the release before would show
    /// it without the author's name and with the count first.
    many_title: Option<&'a str>,
    /// The body from the second message on, before the count: "Ada: hallo"
    /// under a channel's place. None: the body holds.
    many_body: Option<&'a str>,
    /// "Als gelesen markieren" in the recipient's language (GEL-239): the
    /// title of the notification's action that marks the conversation read
    /// up to the message, where the browser shows actions.
    read_action: Option<&'a str>,
}

/// Where a tap on a declared notification leads: the page of `path` under
/// `APP_PUBLIC_URL`. Without that setting the path alone, which a browser
/// resolves against the app's own address, or else treats the message as an
/// ordinary one for the worker.
fn navigate(state: &AppState, path: &str) -> String {
    match &state.public_url {
        Some(base) => format!("{}{path}", base.as_str().trim_end_matches('/')),
        None => path.to_owned(),
    }
}

#[derive(sqlx::FromRow)]
struct Target {
    endpoint: String,
    user_id: Uuid,
    p256dh: String,
    auth: String,
    hide_content: bool,
    locale: Locale,
    /// Read only for a push that shows a message's text, which may hold a
    /// time.
    #[sqlx(default)]
    time_format: TimeFormat,
    /// The message is a direct message to them or names them; false for
    /// someone who only listens to every message of the channel.
    #[sqlx(default)]
    addressed: bool,
    /// They have not confirmed the content notice in front of the message
    /// (GEL-264).
    #[sqlx(default)]
    content_hidden: bool,
}

impl Target {
    fn hides_text(&self) -> bool {
        self.hide_content || self.content_hidden
    }

    /// The text of the message's push, from `preview`, or why it has none.
    fn shown(&self, preview: impl FnOnce() -> String) -> Preview {
        if self.hide_content {
            Preview::Hidden
        } else if self.content_hidden {
            Preview::Unconfirmed
        } else {
            Preview::Text(preview())
        }
    }
}

/// What a message's notification may show of it.
enum Preview {
    Text(String),
    /// The account hides the content of its notifications (#268).
    Hidden,
    /// The content notice in front of it is not confirmed (GEL-264).
    Unconfirmed,
}

/// Whom a message goes to beside those it is addressed to by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    Named,
    /// Who listens to every message of its channel.
    Listening,
    /// Who follows the post it was written in (GEL-272): it is meant for them
    /// as an answer would be.
    Followers,
}

/// After a message is stored: push it in the background, unless
/// [`MAX_DELIVERIES`] of its kind are under way already. `in_post`: it was
/// written in a post of a forum.
pub fn announce(state: &AppState, message: &Message, server: Option<Uuid>, in_post: bool) {
    let Some(push) = state.push.clone() else {
        return;
    };
    let names_someone = in_post || message.mention_everyone || !message.mentioned().is_empty();
    let Some((slot, ordinary)) = slot(state, &push, message.channel_id, server, names_someone)
    else {
        return;
    };
    let reach = match (in_post, ordinary) {
        (true, _) => Reach::Followers,
        (false, true) => Reach::Listening,
        (false, false) => Reach::Named,
    };
    let state = state.clone();
    let message = message.clone();
    tokio::spawn(async move {
        if let Err(err) = deliver(&state, &push, &message, server, reach).await {
            debug!(error = err.code(), "push not sent");
        }
        drop(slot);
    });
}

/// After an edit of a server message: push it to whom it mentions for the
/// first time ([`Message::mentioned_now`], GEL-217), as a new message that
/// mentions them would be.
pub fn announce_mentions(state: &AppState, message: &Message, server: Uuid) {
    if message.mentioned_now.is_empty() {
        return;
    }
    let Some(push) = state.push.clone() else {
        return;
    };
    // Not through [`slot`]: an edit leaves the channel's window for
    // ordinary messages alone.
    let Ok(slot) = push.server_deliveries.clone().try_acquire_owned() else {
        state.metrics.rate_limited("push_dropped");
        debug!(channel_id = %message.channel_id, "push dropped, deliveries busy");
        return;
    };
    let state = state.clone();
    let message = message.clone();
    tokio::spawn(async move {
        if let Err(err) = deliver(&state, &push, &message, Some(server), Reach::Named).await {
            debug!(error = err.code(), "push not sent");
        }
        drop(slot);
    });
}

/// A delivery slot for a new message, and whether the message may also go
/// to the members who listen to every message of its channel; a mention
/// goes out either way. `None`: nothing to push, or no slot free.
fn slot(
    state: &AppState,
    push: &Push,
    channel: Uuid,
    server: Option<Uuid>,
    names_someone: bool,
) -> Option<(tokio::sync::OwnedSemaphorePermit, bool)> {
    let ordinary = server.is_some() && ordinary_may_push(state, channel);
    let deliveries = match server {
        None => &push.dm_deliveries,
        Some(_) if names_someone => &push.server_deliveries,
        Some(_) if ordinary => &push.channel_deliveries,
        Some(_) => return None,
    };
    let Ok(slot) = deliveries.clone().try_acquire_owned() else {
        // Nothing went out, so the channel's window is not used up: the
        // next message may push.
        if ordinary {
            state.limiter.refund("push-channel", &channel.to_string());
        }
        state.metrics.rate_limited("push_dropped");
        debug!(channel_id = %channel, "push dropped, deliveries busy");
        return None;
    };
    Some((slot, ordinary))
}

async fn deliver(
    state: &AppState,
    push: &Push,
    message: &Message,
    server: Option<Uuid>,
    reach: Reach,
) -> Result<(), ApiError> {
    let author = message.author.id;
    // Whom the message is for by name: the other side of a direct message,
    // the people a server message mentions.
    let mut addressed: Vec<Uuid> = match server {
        // An edit: only whom it mentions for the first time.
        Some(server) if !message.mentioned_now.is_empty() => {
            let mut named = named(state, message, server).await?;
            named.retain(|id| message.mentioned_now.contains(id));
            named
        }
        None => {
            sqlx::query_scalar(
                "SELECT user_id FROM channel_members WHERE channel_id=$1 AND user_id<>$2",
            )
            .bind(message.channel_id)
            .bind(author)
            .fetch_all(&state.db)
            .await?
        }
        Some(server) if message.mention_everyone && everyone_may_push(state, server) => {
            let members: Vec<Uuid> = sqlx::query_scalar(
                "SELECT m.user_id FROM server_members m
                 JOIN servers s ON s.id=m.server_id AND s.blocked_at IS NULL
                 WHERE m.server_id=$1 AND m.user_id<>$2
                 AND channel_visible_to($4, m.user_id) LIMIT $3",
            )
            .bind(server)
            .bind(author)
            .bind(MAX_RECIPIENTS as i64 + 1)
            .bind(message.channel_id)
            .fetch_all(&state.db)
            .await?;
            if members.len() > MAX_RECIPIENTS {
                named(state, message, server).await?
            } else {
                members
            }
        }
        Some(server) => named(state, message, server).await?,
    };
    // Who else may hear it.
    let listening = match server {
        Some(server) if reach == Reach::Listening => listening(state, message, server).await?,
        _ => Vec::new(),
    };
    let followers = match reach {
        Reach::Followers => followers(state, message).await?,
        Reach::Named | Reach::Listening => Vec::new(),
    };
    let mentioned = message.mentioned();
    let crowd = match server {
        Some(server) if message.mention_everyone || !mentioned.is_empty() => {
            let mut heard = addressed.clone();
            heard.extend(&listening);
            crowd_only(
                state,
                server,
                &heard,
                &Mention {
                    content: &message.content,
                    roles: &message.mention_roles,
                    reply_to: message.reply.as_ref().map(|reply| reply.id),
                    mentioned: &mentioned,
                },
            )
            .await?
        }
        _ => Vec::new(),
    };
    addressed.retain(|id| !crowd.contains(id));
    addressed.extend(&followers);
    let recipients: Vec<Uuid> = {
        let mut all = addressed.clone();
        all.extend(&listening);
        all.sort_unstable();
        all.dedup();
        all
    };
    if recipients.is_empty() {
        return Ok(());
    }
    // Live sessions only, not from someone the recipient blocks (#565), and
    // not where the conversation is muted; the channel's own level wins
    // over its category's (GEL-171), that over its server's, and the
    // server's default level over all missing (GEL-203); a DM has no server
    // and "all", a post its forum's settings. Someone addressed is left out
    // only at "nothing", someone listening is in only at "all".
    // Do not disturb (#590): no push of any kind while it lasts. Only to
    // devices that take this kind (GEL-235).
    let targets: Vec<Target> = sqlx::query_as(concat!(
        "SELECT p.endpoint, p.user_id, p.p256dh, p.auth,
                u.notifications_hide_content AS hide_content, u.locale, u.time_format,
                p.user_id=ANY($5) AS addressed,
                COALESCE(content_hidden_from($2, p.user_id), false) AS content_hidden
         FROM push_subscriptions p
         JOIN sessions s ON s.token_hash=p.session_hash AND s.expires_at>now()
         JOIN users u ON u.id=p.user_id
         LEFT JOIN channels ch
           ON ch.id=(SELECT COALESCE(parent_id, id) FROM channels WHERE id=$2)
         LEFT JOIN notification_settings cs ON cs.user_id=p.user_id
           AND cs.scope_kind='channel' AND cs.scope_id=ch.id
         LEFT JOIN notification_settings gs ON gs.user_id=p.user_id
           AND gs.scope_kind='category' AND gs.scope_id=ch.category_id
         LEFT JOIN notification_settings ss ON ss.user_id=p.user_id
           AND ss.scope_kind='server' AND ss.scope_id=$3
         LEFT JOIN servers sv ON sv.id=$3
         WHERE p.user_id=ANY($1) AND p.enabled AND $6=ANY(p.kinds)
           AND ((p.user_id=ANY($5) AND COALESCE(cs.level, gs.level, ss.level, 'all')<>'none')
                OR COALESCE(cs.level, gs.level, ss.level, sv.default_notify_level, 'all')='all')
           AND NOT (cs.muted IS TRUE AND (cs.muted_until IS NULL OR cs.muted_until>now()))
           AND NOT (ss.muted IS TRUE AND (ss.muted_until IS NULL OR ss.muted_until>now()))
           AND NOT EXISTS (SELECT 1 FROM user_blocks b
                           WHERE b.blocker_id=p.user_id AND b.blocked_id=$4)
           AND NOT ",
        crate::category_mutes!(),
        " AND NOT ",
        crate::dnd_active!()
    ))
    .bind(&recipients)
    .bind(message.channel_id)
    .bind(server)
    .bind(message.author.id)
    .bind(&addressed)
    .bind(if server.is_some() {
        Kind::Server
    } else {
        Kind::Dm
    })
    .fetch_all(&state.db)
    .await?;
    if targets.is_empty() {
        return Ok(());
    }
    let (place, path) = heading(state, message.channel_id, server).await?;
    let shown = shown_author(state, server, &message.author).await?;
    let author_name = shown.name;
    let icon = shown.icon.as_deref();
    let link = navigate(state, &path);
    let link = link.as_str();
    let named = if targets.iter().all(Target::hides_text) {
        Named::default()
    } else {
        with_names(state, message, server).await?
    };
    let users = |addressed: bool| {
        let mut users: Vec<Uuid> = targets
            .iter()
            .filter(|t| t.addressed == addressed)
            .map(|t| t.user_id)
            .collect();
        users.sort_unstable();
        users.dedup();
        users
    };
    // Someone addressed is spared the push only by a page in front that
    // follows the conversation; someone listening by any page in front: who
    // uses the app sees the channel turn unread there.
    // A voice channel's page follows its channel while it shows the stage;
    // its chat is read only while open, and only then does the page claim
    // the channel as the conversation in front (GEL-510).
    // Without Redis nobody counts as in front: push anyway.
    let addressed = users(true);
    let mut in_front = if matches!(place, Place::Channel { voice: true, .. }) {
        state.gateway.showing(&addressed, message.channel_id).await
    } else {
        state
            .gateway
            .in_front_in(&addressed, message.channel_id)
            .await
    }
    .unwrap_or_default();
    in_front.extend(
        state
            .gateway
            .in_front(&users(false))
            .await
            .unwrap_or_default(),
    );
    let pushes = targets
        .into_iter()
        .filter(|target| !in_front.contains(&target.user_id))
        .filter_map(|target| {
            let locale = target.locale;
            let shown = Texts::of(
                locale,
                &author_name,
                &place,
                mentions(message.mention_everyone, &mentioned, &crowd, target.user_id),
                target.shown(|| preview(locale, target.time_format, message, &named)),
            );
            let payload = Payload {
                title: &shown.title,
                body: &shown.body,
                path: &path,
                user: target.user_id,
                channel: message.channel_id,
                message: message.id,
                // An edit's push is as new as the edit: a notification
                // of the channel stands for the newest message it
                // knows (`notOlder` in web/public/sw.js).
                at: if message.mentioned_now.is_empty() {
                    message.created_at
                } else {
                    message.edited_at.unwrap_or(message.created_at)
                },
                recall: None,
            };
            // Who wrote is said with the content hidden, so the picture
            // stays; in front of an unconfirmed notice nobody is named.
            let hidden = target.hides_text();
            let extras = Extras {
                icon: icon.filter(|_| target.hide_content || !target.content_hidden),
                more: Some(if hidden {
                    ""
                } else {
                    i18n::new_messages(locale)
                }),
                many: shown.many.as_deref().filter(|_| hidden),
                many_title: shown.many.as_deref().filter(|_| !hidden),
                many_body: shown.many_body.as_deref(),
                read_action: Some(i18n::mark_as_read(locale)),
            };
            // A phone asleep is woken for what is meant for its owner; the
            // rest may wait for its next look at the network.
            let urgency = if target.addressed {
                Urgency::High
            } else {
                Urgency::Normal
            };
            match payload.encode_with(link, locale, &extras) {
                Ok(raw) => Some((target, raw, urgency, message.id)),
                Err(err) => {
                    warn!(error = %err, "push payload not encoded");
                    None
                }
            }
        });
    let sent = send_all(state, push, TTL_SECS, pushes).await;
    if !sent.is_empty() {
        keep_receipts(state, push, message.id, message.channel_id, &sent).await;
        // Deleted while its pushes were on their way: the delete found no
        // receipts to recall, so recall here. The pushes are out either way,
        // so a failure here is only logged.
        let exists: Result<bool, sqlx::Error> =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM messages WHERE id=$1)")
                .bind(message.id)
                .fetch_one(&state.db)
                .await;
        let recalled = match exists {
            Ok(true) => Ok(()),
            Ok(false) => match take_receipts(state, message.id).await {
                Ok(targets) => {
                    send_recall(state, push, &Recalled::from(message), server, targets).await
                }
                Err(err) => Err(err),
            },
            Err(err) => Err(err.into()),
        };
        if let Err(err) = recalled {
            debug!(
                error = err.code(),
                "push not recalled after a racing delete"
            );
        }
    }
    let sent = sent.len();
    debug!(message_id = %message.id, sent, "push delivered");
    Ok(())
}

/// Remembers which endpoints took the push of `message`, to take it back.
async fn keep_receipts(
    state: &AppState,
    push: &Push,
    message: Uuid,
    channel: Uuid,
    sent: &[String],
) {
    let kept = sqlx::query(
        "INSERT INTO push_receipts (message_id, endpoint, channel_id)
         SELECT $1, endpoint, $3 FROM push_subscriptions WHERE endpoint=ANY($2)
         ON CONFLICT DO NOTHING",
    )
    .bind(message)
    .bind(sent)
    .bind(channel)
    .execute(&state.db)
    .await;
    if let Err(err) = kept {
        warn!(error = %err, message_id = %message, "push receipts not stored; a delete cannot recall it");
    }
    push.prune_receipts(state).await;
}

/// Runs `deliver` in the background with one of `deliveries`' slots; without
/// a free one the push is dropped ([`MAX_DELIVERIES`]).
fn in_background<F>(
    state: &AppState,
    deliveries: fn(&Push) -> &std::sync::Arc<tokio::sync::Semaphore>,
    deliver: impl FnOnce(AppState, Push) -> F,
) where
    F: Future<Output = ()> + Send + 'static,
{
    let Some(push) = state.push.clone() else {
        return;
    };
    let Ok(slot) = deliveries(&push).clone().try_acquire_owned() else {
        state.metrics.rate_limited("push_dropped");
        return;
    };
    let delivery = deliver(state.clone(), push);
    tokio::spawn(async move {
        delivery.await;
        drop(slot);
    });
}

/// How soon a push has to reach a sleeping phone. No `&'static str`: with a
/// reference in the items of [`send_all`], the compiler cannot show that the
/// spawned delivery is `Send`.
#[derive(Clone, Copy)]
enum Urgency {
    High,
    Normal,
}

impl Urgency {
    fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Normal => "normal",
        }
    }
}

/// Sends `pushes`, each an encoded payload with its urgency and topic
/// ([`send`]), [`AT_ONCE_WIDE`] at a time to each push service, or
/// [`AT_ONCE`] in all while other deliveries hold the connections for that;
/// returns the endpoints that took theirs.
async fn send_all(
    state: &AppState,
    push: &Push,
    ttl: u64,
    pushes: impl Iterator<Item = (Target, Vec<u8>, Urgency, Uuid)>,
) -> Vec<String> {
    let mut services: HashMap<Option<String>, Vec<_>> = HashMap::new();
    for item in pushes {
        let service = push.audience(&item.0.endpoint);
        services.entry(service).or_default().push(item);
    }
    let mut lanes: Vec<Vec<_>> = services.into_values().collect();
    let total: usize = lanes.iter().map(Vec::len).sum();
    let connections: usize = lanes.iter().map(|lane| lane.len().min(AT_ONCE_WIDE)).sum();
    let wide = if total > AT_ONCE {
        push.wide_connections
            .try_acquire_many(connections.try_into().unwrap_or(u32::MAX))
            .ok()
    } else {
        None
    };
    let at_once = if wide.is_some() {
        AT_ONCE_WIDE
    } else {
        lanes = vec![lanes.into_iter().flatten().collect()];
        AT_ONCE
    };
    let sending = lanes.into_iter().map(|lane| {
        futures_util::stream::iter(lane)
            .map(|(target, raw, urgency, topic)| async move {
                (
                    send(push, &target, &raw, urgency.as_str(), topic, ttl).await,
                    target.endpoint,
                )
            })
            .buffer_unordered(at_once)
            .collect::<Vec<_>>()
    });
    let results = futures_util::future::join_all(sending).await;
    drop(wide);
    settle(state, push, results.into_iter().flatten().collect()).await
}

/// Records what the push services answered; returns the endpoints that took
/// the push.
async fn settle(state: &AppState, push: &Push, results: Vec<(Outcome, String)>) -> Vec<String> {
    let mut sent = Vec::new();
    let mut gone = Vec::new();
    // A subscription that has not taken a push for 30 days goes on its next
    // failure (a 413, an unexpected 4xx), but only in a batch where another
    // push went out: when none did, the fault is more likely ours.
    let mut failed = Vec::new();
    let mut refused = Vec::new();
    for (outcome, endpoint) in results {
        match outcome {
            Outcome::Sent => sent.push(endpoint),
            Outcome::Gone => gone.push(endpoint),
            Outcome::Refused => refused.push(endpoint),
            Outcome::Failed => failed.push(endpoint),
            Outcome::Transient => {}
        }
    }
    // A refusal is the subscription's fault only where the same service took
    // another push of this message. Refused across the board, it is ours (a
    // VAPID token the service rejects, a clock off, a bad header), and
    // deleting would silence every phone until its app is opened again.
    let accepting: Vec<String> = sent.iter().filter_map(|e| push.audience(e)).collect();
    for endpoint in refused {
        if push
            .audience(&endpoint)
            .is_some_and(|origin| accepting.contains(&origin))
        {
            gone.push(endpoint);
        } else {
            failed.push(endpoint);
        }
    }
    if !sent.is_empty() {
        let _ =
            sqlx::query("UPDATE push_subscriptions SET last_ok_at=now() WHERE endpoint=ANY($1)")
                .bind(&sent)
                .execute(&state.db)
                .await;
    }
    if !gone.is_empty() {
        info!(
            count = gone.len(),
            "push subscriptions expired or refused, removed"
        );
        let _ = sqlx::query("DELETE FROM push_subscriptions WHERE endpoint=ANY($1)")
            .bind(&gone)
            .execute(&state.db)
            .await;
    }
    if !failed.is_empty() && !sent.is_empty() {
        // `created_at` moves on every re-subscribe from an opened app, so a
        // quiet but live subscription counts from then, not its last push.
        let _ = sqlx::query(
            "DELETE FROM push_subscriptions WHERE endpoint=ANY($1)
             AND GREATEST(last_ok_at, created_at) < now() - interval '30 days'",
        )
        .bind(&failed)
        .execute(&state.db)
        .await;
    }
    sent
}

/// What a request push (#563) is about. It never carries content.
#[derive(Debug, Clone, Copy)]
pub enum Invite {
    /// A friend request; a tap opens the friend list.
    Friend,
    /// The first message of a message request; a tap opens the requests.
    Message { channel: Uuid, message: Uuid },
    /// The recipient accepted the account's friend request (GEL-242); a tap
    /// opens the friend list.
    FriendAccepted,
    /// The recipient accepted the account's message request (GEL-242); a
    /// tap opens the DM.
    MessageAccepted { channel: Uuid },
}

/// "X wants to message you" / "X sent you a friend request", or that X
/// accepted one, to `to`, in the background. Like a DM push: not while a
/// page of the app is in front, and one about a DM not where `to` set that
/// DM to "nothing" or muted it.
pub fn invite(state: &AppState, to: Uuid, from: &str, kind: Invite) {
    let from = from.to_owned();
    in_background(
        state,
        |push| &push.dm_deliveries,
        |state, push| async move {
            if let Err(err) = deliver_invite(&state, &push, to, &from, kind).await {
                debug!(error = err.code(), "request push not sent");
            }
        },
    );
}

async fn deliver_invite(
    state: &AppState,
    push: &Push,
    to: Uuid,
    from: &str,
    kind: Invite,
) -> Result<(), ApiError> {
    if state.gateway.has_focus(to).await.unwrap_or(false) {
        return Ok(());
    }
    let channel = match kind {
        Invite::Message { channel, .. } | Invite::MessageAccepted { channel } => Some(channel),
        Invite::Friend | Invite::FriendAccepted => None,
    };
    // Do not disturb (#590) holds these back too.
    let targets: Vec<Target> = sqlx::query_as(concat!(
        "SELECT p.endpoint, p.user_id, p.p256dh, p.auth,
                u.notifications_hide_content AS hide_content, u.locale
         FROM push_subscriptions p
         JOIN sessions s ON s.token_hash=p.session_hash AND s.expires_at>now()
         JOIN users u ON u.id=p.user_id
         LEFT JOIN notification_settings cs ON cs.user_id=p.user_id
           AND cs.scope_kind='channel' AND cs.scope_id=$2
         WHERE p.user_id=$1 AND p.enabled AND $3=ANY(p.kinds)
           AND COALESCE(cs.level, 'all')<>'none'
           AND NOT (cs.muted IS TRUE AND (cs.muted_until IS NULL OR cs.muted_until>now()))
           AND NOT ",
        crate::dnd_active!()
    ))
    .bind(to)
    .bind(channel)
    .bind(Kind::Request)
    .fetch_all(&state.db)
    .await?;
    if targets.is_empty() {
        return Ok(());
    }
    let (path, tag, message) = match kind {
        Invite::Friend | Invite::FriendAccepted => ("/d/friends".to_owned(), to, Uuid::new_v4()),
        Invite::Message { channel, message } => ("/d/requests".to_owned(), channel, message),
        Invite::MessageAccepted { channel } => (format!("/d/{channel}"), channel, Uuid::new_v4()),
    };
    let path = path.as_str();
    let at = chrono::Utc::now();
    let link = navigate(state, path);
    let link = link.as_str();
    let pushes = targets.into_iter().filter_map(|target| {
        let title = match kind {
            Invite::Friend => i18n::friend_request_from(target.locale, from),
            Invite::Message { .. } => i18n::message_request_from(target.locale, from),
            Invite::FriendAccepted => i18n::friend_request_accepted(target.locale, from),
            Invite::MessageAccepted { .. } => i18n::message_request_accepted(target.locale, from),
        };
        let payload = Payload {
            title: &title,
            body: "",
            path,
            user: target.user_id,
            channel: tag,
            message,
            at,
            recall: None,
        };
        payload
            .encode(link, target.locale)
            .ok()
            .map(|raw| (target, raw, Urgency::Normal, message))
    });
    send_all(state, push, TTL_SECS, pushes).await;
    Ok(())
}

/// An official operator message (GEL-191) to `to`, in the background. Like
/// a DM push, but no conversation setting or message request rule applies:
/// not while a page of the app is in front, not during do not disturb, and
/// without the text for an account that hides it.
pub fn operator_message(state: &AppState, to: Uuid, message: &Arrived) {
    let message = message.clone();
    in_background(
        state,
        |push| &push.dm_deliveries,
        |state, push| async move {
            if let Err(err) = deliver_operator_message(&state, &push, to, &message).await {
                debug!(error = err.code(), "operator message push not sent");
            }
        },
    );
}

async fn deliver_operator_message(
    state: &AppState,
    push: &Push,
    to: Uuid,
    message: &Arrived,
) -> Result<(), ApiError> {
    // An operator message is a direct message to the account (GEL-235).
    let targets = own_targets(state, to, Some(Kind::Dm)).await?;
    if targets.is_empty() {
        return Ok(());
    }
    let title = i18n::operator_title(&operator::messages::instance(state));
    let path = operator::messages::PATH;
    let link = navigate(state, path);
    let link = link.as_str();
    let pushes = targets.into_iter().filter_map(|target| {
        let locale = target.locale;
        let body = if target.hide_content {
            i18n::new_operator_message(locale).to_owned()
        } else {
            cut(&readable(&message.content, locale, target.time_format))
        };
        let payload = Payload {
            title: &title,
            body: &body,
            path,
            user: target.user_id,
            channel: operator::messages::CONVERSATION,
            message: message.id,
            at: message.created_at,
            recall: None,
        };
        let extras = Extras {
            more: Some(if target.hide_content {
                ""
            } else {
                i18n::new_messages(locale)
            }),
            ..Extras::default()
        };
        payload
            .encode_with(link, locale, &extras)
            .ok()
            .map(|raw| (target, raw, Urgency::High, message.id))
    });
    send_all(state, push, TTL_SECS, pushes).await;
    Ok(())
}

/// The subscriptions of `to` that a push about them alone reaches: none
/// while a page of the app is in front, none in do not disturb (#590), and
/// only those of a device that takes `kind` (GEL-235); without one, of every
/// device that takes pushes.
async fn own_targets(
    state: &AppState,
    to: Uuid,
    kind: Option<Kind>,
) -> Result<Vec<Target>, ApiError> {
    if state.gateway.has_focus(to).await.unwrap_or(false) {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(concat!(
        "SELECT p.endpoint, p.user_id, p.p256dh, p.auth,
                u.notifications_hide_content AS hide_content, u.locale, u.time_format
         FROM push_subscriptions p
         JOIN sessions s ON s.token_hash=p.session_hash AND s.expires_at>now()
         JOIN users u ON u.id=p.user_id
         WHERE p.user_id=$1 AND p.enabled AND ($2 IS NULL OR $2=ANY(p.kinds)) AND NOT ",
        crate::dnd_active!()
    ))
    .bind(to)
    .bind(kind)
    .fetch_all(&state.db)
    .await?)
}

/// What a recall needs of a deleted message: what its push showed.
#[derive(Debug, Clone)]
pub struct Recalled {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub author: Author,
    pub mention_everyone: bool,
    /// Everyone it mentions, hidden or not ([`Message::mentioned`]).
    pub mentioned: Vec<Uuid>,
    /// Its text, the roles it mentions and the message it answers: whom
    /// it names personally (GEL-207).
    pub content: String,
    pub mention_roles: Vec<Uuid>,
    pub reply_to: Option<Uuid>,
}

impl From<&Message> for Recalled {
    fn from(message: &Message) -> Self {
        Self {
            id: message.id,
            channel_id: message.channel_id,
            created_at: message.created_at,
            author: message.author.clone(),
            mention_everyone: message.mention_everyone,
            mentioned: message.mentioned(),
            content: message.content.clone(),
            mention_roles: message.mention_roles.clone(),
            reply_to: message.reply.as_ref().map(|reply| reply.id),
        }
    }
}

/// After a message is deleted: recall its pushes in the background.
pub fn recall(state: &AppState, message: Recalled, server: Option<Uuid>) {
    let Some(push) = state.push.clone() else {
        return;
    };
    let state = state.clone();
    let recalling = Recalling::start(&push.recalls);
    tokio::spawn(async move {
        let _recalling = recalling;
        let targets = match take_receipts(&state, message.id).await {
            Ok(targets) if targets.is_empty() => return,
            Ok(targets) => targets,
            Err(err) => {
                debug!(error = err.code(), "push not recalled");
                return;
            }
        };
        // Unlike a new message's push, a recall waits for its turn: dropped,
        // the preview it should take down stays.
        let deliveries = if server.is_none() {
            &push.dm_deliveries
        } else {
            &push.server_deliveries
        };
        let Ok(slot) = deliveries.clone().acquire_owned().await else {
            return;
        };
        if let Err(err) = send_recall(&state, &push, &message, server, targets).await {
            debug!(error = err.code(), "push not recalled");
        }
        drop(slot);
    });
}

/// The subscriptions that took the message's push within the TTL. Taking
/// the receipts deletes them, so a recall from the delete and one from a
/// delivery that raced it do not both send.
async fn take_receipts(state: &AppState, message: Uuid) -> Result<Vec<Target>, ApiError> {
    Ok(sqlx::query_as(
        "WITH taken AS (
            DELETE FROM push_receipts WHERE message_id=$1
            RETURNING endpoint, channel_id, sent_at
         )
         SELECT p.endpoint, p.user_id, p.p256dh, p.auth,
                u.notifications_hide_content AS hide_content, u.locale,
                COALESCE(content_hidden_from(t.channel_id, p.user_id), false) AS content_hidden
         FROM taken t
         JOIN push_subscriptions p ON p.endpoint=t.endpoint
         JOIN users u ON u.id=p.user_id
         WHERE t.sent_at >= now() - make_interval(secs => $2)",
    )
    .bind(message)
    .bind(TTL_SECS as f64)
    .fetch_all(&state.db)
    .await?)
}

/// Sends each of `targets` a replacement under the same topic.
async fn send_recall(
    state: &AppState,
    push: &Push,
    message: &Recalled,
    server: Option<Uuid>,
    targets: Vec<Target>,
) -> Result<(), ApiError> {
    if targets.is_empty() {
        return Ok(());
    }
    let (place, path) = heading(state, message.channel_id, server).await?;
    let author_name = shown_author(state, server, &message.author).await?.name;
    let link = navigate(state, &path);
    let link = link.as_str();
    let crowd = match server {
        Some(server) if message.mention_everyone || !message.mentioned.is_empty() => {
            let users: Vec<Uuid> = targets.iter().map(|t| t.user_id).collect();
            crowd_only(
                state,
                server,
                &users,
                &Mention {
                    content: &message.content,
                    roles: &message.mention_roles,
                    reply_to: message.reply_to,
                    mentioned: &message.mentioned,
                },
            )
            .await?
        }
        _ => Vec::new(),
    };
    let pushes = targets.into_iter().filter_map(|target| {
        let locale = target.locale;
        // Titled as the message's own push was.
        let title = Texts::of(
            locale,
            &author_name,
            &place,
            mentions(
                message.mention_everyone,
                &message.mentioned,
                &crowd,
                target.user_id,
            ),
            target.shown(String::new),
        )
        .title;
        let payload = Payload {
            title: &title,
            body: i18n::message_deleted(locale),
            path: &path,
            user: target.user_id,
            channel: message.channel_id,
            message: message.id,
            at: message.created_at,
            recall: Some(Recall::Deleted),
        };
        match payload.encode(link, locale) {
            Ok(raw) => Some((target, raw, Urgency::Normal, message.id)),
            Err(err) => {
                warn!(error = %err, "push payload not encoded");
                None
            }
        }
    });
    let sent = send_all(state, push, TTL_SECS, pushes).await.len();
    debug!(message_id = %message.id, sent, "push recalled");
    Ok(())
}

/// A conversation the account read up to a message, for [`withdraw`].
#[derive(Debug, Clone)]
pub struct Read {
    pub channel: Uuid,
    /// Its server; none for a DM.
    pub server: Option<Uuid>,
    pub message: Uuid,
    pub at: chrono::DateTime<chrono::Utc>,
    pub order: i64,
}

/// A push service endpoint of Apple's (`strictAboutSilentPushes` in
/// web/public/sw.js).
const APPLE_ENDPOINT: &str = r"^https://([^/?#]*\.)?push\.apple\.com(:[0-9]+)?/";

/// After reads moved the account's positions forward: close, in the
/// background, the notifications they cover on the account's other devices
/// (GEL-239). The session that read keeps its own: its pages close them
/// (`silenceWhileViewing` in web/src/pwa/notifications.ts), and its worker
/// closed the one whose action marked the conversation read.
///
/// A subscription is sent something only where it took a push of the
/// conversation up to the read message, and once: the withdrawal takes the
/// receipts. Apple's are left as they are: Safari ends a subscription whose
/// pushes show nothing, and a notification that only says "read" would be
/// one more on the screen.
pub fn withdraw(state: &AppState, user: Uuid, session: &[u8], reads: Vec<Read>) {
    let Some(push) = state.push.clone() else {
        return;
    };
    if reads.is_empty() {
        return;
    }
    let state = state.clone();
    let session = session.to_vec();
    let recalling = Recalling::start(&push.recalls);
    tokio::spawn(async move {
        let _recalling = recalling;
        for read in reads {
            if let Err(err) = withdraw_read(&state, &push, user, &session, &read).await {
                debug!(error = err.code(), "read not withdrawn");
            }
        }
    });
}

/// A subscription that took pushes [`Read`] covers.
#[derive(sqlx::FromRow)]
struct Held {
    #[sqlx(flatten)]
    target: Target,
    /// The newest of them: its message, the push's topic.
    message: Uuid,
    /// The latest time those pushes stand for, an edit's included
    /// (`notOlder` in web/public/sw.js).
    at: chrono::DateTime<chrono::Utc>,
}

async fn withdraw_read(
    state: &AppState,
    push: &Push,
    user: Uuid,
    session: &[u8],
    read: &Read,
) -> Result<(), ApiError> {
    let held: Vec<Held> = sqlx::query_as(
        "WITH taken AS (
            DELETE FROM push_receipts r USING push_subscriptions p, messages m
            WHERE p.endpoint=r.endpoint AND m.id=r.message_id
              AND p.user_id=$1 AND p.session_hash IS DISTINCT FROM $2
              AND r.channel_id=$3 AND m.channel_id=$3 AND m.created_order<=$4
              AND p.endpoint !~ $5
            RETURNING r.endpoint, m.id, m.created_order,
                      COALESCE(m.edited_at, m.created_at) AS at
         )
         SELECT p.endpoint, p.user_id, p.p256dh, p.auth,
                u.notifications_hide_content AS hide_content, u.locale,
                (array_agg(t.id ORDER BY t.created_order DESC))[1] AS message,
                max(t.at) AS at
         FROM taken t
         JOIN push_subscriptions p ON p.endpoint=t.endpoint
         JOIN users u ON u.id=p.user_id
         GROUP BY p.endpoint, u.id",
    )
    .bind(user)
    .bind(session)
    .bind(read.channel)
    .bind(read.order)
    .bind(APPLE_ENDPOINT)
    .fetch_all(&state.db)
    .await?;
    if held.is_empty() {
        return Ok(());
    }
    // Like a recall, it waits for its turn: dropped, the notification
    // stays.
    let deliveries = if read.server.is_none() {
        &push.dm_deliveries
    } else {
        &push.server_deliveries
    };
    let Ok(_slot) = deliveries.clone().acquire_owned().await else {
        return Ok(());
    };
    let (_, path) = heading(state, read.channel, read.server).await?;
    let sent = close_shown(
        state,
        push,
        held,
        &path,
        read.channel,
        read.message,
        read.at,
    )
    .await;
    debug!(channel_id = %read.channel, sent, "read withdrawn");
    Ok(())
}

/// Has the workers of `held` close what they show of `channel` up to
/// `message` of `at`. Returns how many push services took it.
async fn close_shown(
    state: &AppState,
    push: &Push,
    held: Vec<Held>,
    path: &str,
    channel: Uuid,
    message: Uuid,
    at: chrono::DateTime<chrono::Utc>,
) -> usize {
    let link = navigate(state, path);
    let link = link.as_str();
    let pushes = held.into_iter().filter_map(|held| {
        let locale = held.target.locale;
        let payload = Payload {
            title: i18n::read_elsewhere(locale),
            body: "",
            path,
            user: held.target.user_id,
            channel,
            message,
            at: held.at.max(at),
            recall: Some(Recall::Read),
        };
        match payload.encode(link, locale) {
            // Under the topic of the newest push it covers: a push service
            // still holding that one hands over this instead.
            Ok(raw) => Some((held.target, raw, Urgency::Normal, held.message)),
            Err(err) => {
                warn!(error = %err, "push payload not encoded");
                None
            }
        }
    });
    send_all(state, push, TTL_SECS, pushes).await.len()
}

/// The users the message names who are still in the server and still see
/// its channel: the names were resolved before the message was stored, and
/// someone removed since gets no preview.
async fn named(state: &AppState, message: &Message, server: Uuid) -> Result<Vec<Uuid>, ApiError> {
    // Hidden mentions (GEL-43) too: hidden from other readers, not from
    // whom they name.
    let mentioned = message.mentioned();
    if mentioned.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar(
        "SELECT m.user_id FROM server_members m
         JOIN servers s ON s.id=m.server_id AND s.blocked_at IS NULL
         WHERE m.server_id=$1 AND m.user_id=ANY($2)
         AND m.user_id<>$3 AND channel_visible_to($4, m.user_id)",
    )
    .bind(server)
    .bind(&mentioned)
    .bind(message.author.id)
    .bind(message.channel_id)
    .fetch_all(&state.db)
    .await?)
}

/// Whether an ordinary message of this channel may push now: the first in
/// [`ORDINARY_WINDOW`] that gets a delivery slot does ([`slot`]).
fn ordinary_may_push(state: &AppState, channel: Uuid) -> bool {
    state
        .limiter
        .hit("push-channel", &channel.to_string(), 1, ORDINARY_WINDOW)
        .is_ok()
}

/// The members who may hear an ordinary message of this channel: those who
/// see it and are at "all", by their setting for the channel, else for its
/// category, else for the server, else by the server's default level (GEL-203). The levels are
/// read again with the subscriptions, with the mutes.
///
/// More than [`MAX_RECIPIENTS`] at "all" by the default are a crowd, as for
/// `@everyone`: then only those who chose "all" themselves hear it, and
/// more than that of those, nobody.
async fn listening(
    state: &AppState,
    message: &Message,
    server: Uuid,
) -> Result<Vec<Uuid>, ApiError> {
    let default: Option<DefaultLevel> = sqlx::query_scalar(
        "SELECT default_notify_level FROM servers WHERE id=$1 AND blocked_at IS NULL",
    )
    .bind(server)
    .fetch_optional(&state.db)
    .await?;
    let Some(default) = default else {
        return Ok(Vec::new());
    };
    if default == DefaultLevel::All {
        let everyone: Vec<Uuid> = sqlx::query_scalar(
            "SELECT m.user_id FROM server_members m
             LEFT JOIN notification_settings cs ON cs.user_id=m.user_id
               AND cs.scope_kind='channel' AND cs.scope_id=$3
             LEFT JOIN channels ch ON ch.id=$3
             LEFT JOIN notification_settings gs ON gs.user_id=m.user_id
               AND gs.scope_kind='category' AND gs.scope_id=ch.category_id
             LEFT JOIN notification_settings ss ON ss.user_id=m.user_id
               AND ss.scope_kind='server' AND ss.scope_id=$1
             WHERE m.server_id=$1 AND m.user_id<>$2
               AND COALESCE(cs.level, gs.level, ss.level, 'all')='all'
               AND channel_visible_to($3, m.user_id)
             LIMIT $4",
        )
        .bind(server)
        .bind(message.author.id)
        .bind(message.channel_id)
        .bind(MAX_RECIPIENTS as i64 + 1)
        .fetch_all(&state.db)
        .await?;
        if everyone.len() <= MAX_RECIPIENTS {
            return Ok(everyone);
        }
    }
    let mut chose: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT n.user_id FROM notification_settings n
         JOIN server_members m ON m.server_id=$1 AND m.user_id=n.user_id
         WHERE n.level='all' AND n.user_id<>$2
           AND ((n.scope_kind='channel' AND n.scope_id=$3)
                OR (n.scope_kind='category'
                    AND n.scope_id=(SELECT category_id FROM channels WHERE id=$3))
                OR (n.scope_kind='server' AND n.scope_id=$1))
           AND channel_visible_to($3, n.user_id)
         LIMIT $4",
    )
    .bind(server)
    .bind(message.author.id)
    .bind(message.channel_id)
    .bind(MAX_RECIPIENTS as i64 + 1)
    .fetch_all(&state.db)
    .await?;
    if chose.len() > MAX_RECIPIENTS {
        chose.clear();
    }
    Ok(chose)
}

/// Who follows the post `message` was written in and still sees it, without
/// its author.
async fn followers(state: &AppState, message: &Message) -> Result<Vec<Uuid>, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT user_id FROM post_follows \
         WHERE post_id=$1 AND following AND user_id<>$2 AND channel_visible_to($1, user_id) \
         LIMIT $3",
    )
    .bind(message.channel_id)
    .bind(message.author.id)
    .bind(MAX_RECIPIENTS as i64)
    .fetch_all(&state.db)
    .await?)
}

/// Whether this server's `@everyone` may still page its members by push.
fn everyone_may_push(state: &AppState, server: Uuid) -> bool {
    let allowed = state
        .limiter
        .hit(
            "push-everyone",
            &server.to_string(),
            EVERYONE_PER_WINDOW,
            EVERYONE_WINDOW,
        )
        .is_ok();
    if !allowed {
        state.metrics.rate_limited("push_everyone");
    }
    allowed
}

enum Outcome {
    Sent,
    /// 404/410: the browser dropped the subscription.
    Gone,
    /// 400/403: the service will not take it, e.g. one subscribed under an
    /// old VAPID key. With up to 20 per account and 500 recipients a
    /// message, such rows are not kept for a month of retries; a browser
    /// still subscribed sends it again on its next start (`syncPush`).
    Refused,
    /// Any other 4xx (a 413, say): counts against a silent subscription.
    Failed,
    /// Unreachable, 429 or 5xx, or our own encryption: says nothing about
    /// the subscription, so it never costs one.
    Transient,
}

/// `topic` names what the push is about: a later push with the same topic
/// replaces it at the push service while it is not delivered yet. `ttl` is
/// how many seconds the service keeps it for a device it cannot reach.
async fn send(
    push: &Push,
    target: &Target,
    payload: &[u8],
    urgency: &str,
    topic: Uuid,
    ttl: u64,
) -> Outcome {
    let Some(audience) = push.audience(&target.endpoint) else {
        return Outcome::Gone;
    };
    let Ok(receiver) = Receiver::parse(&target.p256dh, &target.auth) else {
        return Outcome::Gone;
    };
    let Ok(body) = webpush::encrypt(&receiver, payload) else {
        return Outcome::Transient;
    };
    let expires = chrono::Utc::now().timestamp() + 12 * 3600;
    let response = push
        .http
        .post(&target.endpoint)
        .header(
            "Authorization",
            push.vapid.authorization(&audience, expires),
        )
        .header("TTL", ttl.to_string())
        .header("Urgency", urgency)
        // 32 hex digits: within the 32 URL-safe base64 characters RFC 8030
        // allows a topic.
        .header("Topic", topic.simple().to_string())
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .body(body)
        .send()
        .await;
    match response {
        Ok(response) if response.status().is_success() => Outcome::Sent,
        Ok(response) if matches!(response.status().as_u16(), 404 | 410) => Outcome::Gone,
        Ok(response) if matches!(response.status().as_u16(), 400 | 403) => {
            debug!(
                status = response.status().as_u16(),
                "push service refused the subscription"
            );
            Outcome::Refused
        }
        Ok(response) if response.status().is_client_error() && response.status() != 429 => {
            warn!(status = response.status().as_u16(), "push service refused");
            Outcome::Failed
        }
        Ok(response) => {
            warn!(
                status = response.status().as_u16(),
                "push service unavailable"
            );
            Outcome::Transient
        }
        Err(err) => {
            warn!(error = %err, "push service unreachable");
            Outcome::Transient
        }
    }
}

/// Where a message was written: a DM, or a server channel whose name may
/// be gone by now, with its server's.
enum Place {
    Dm,
    Channel {
        channel: Option<ChannelName>,
        /// The chat of a voice channel (GEL-211), named "Chat in Lounge" as
        /// the pages and the desktop app do (GEL-511).
        voice: bool,
        /// The forum of a post (GEL-272): "hilfe › Wie geht das?".
        forum: Option<String>,
        server: Option<String>,
    },
}

/// Someone as a push shows them.
pub(crate) struct ShownPerson {
    pub name: String,
    /// An uploaded picture only: a link to another host is left alone, so a
    /// notification never contacts one.
    pub icon: Option<String>,
}

/// How a push about something in `server` shows `user`: by their nickname
/// (GEL-91) and picture (GEL-94) there, else by their account's `name` and
/// `avatar_url`. A private nickname (GEL-313) never goes into a push.
pub(crate) async fn shown_person(
    state: &AppState,
    server: Option<Uuid>,
    user: Uuid,
    name: &str,
    avatar_url: Option<&str>,
) -> Result<ShownPerson, ApiError> {
    let shown: Shown = match server {
        Some(server) => sqlx::query_as(
            "SELECT nickname, avatar_url AS server_avatar_url FROM server_members
             WHERE server_id=$1 AND user_id=$2",
        )
        .bind(server)
        .bind(user)
        .fetch_optional(&state.db)
        .await?
        .unwrap_or_default(),
        None => Shown::default(),
    };
    Ok(ShownPerson {
        name: shown.nickname.unwrap_or_else(|| name.to_owned()),
        icon: shown.server_avatar_url.or_else(|| {
            avatar_url
                .filter(|url| crate::avatars::UploadedAvatar::parse(url).is_some())
                .map(str::to_owned)
        }),
    })
}

/// [`shown_person`] for who wrote or did something, who may be no person:
/// [`Author::labelled`].
async fn shown_author(
    state: &AppState,
    server: Option<Uuid>,
    author: &Author,
) -> Result<ShownPerson, ApiError> {
    let avatar_url = author.avatar_url.as_deref();
    let shown = shown_person(state, server, author.id, &author.name, avatar_url).await?;
    Ok(ShownPerson {
        name: author.labelled(shown.name),
        icon: shown.icon,
    })
}

/// Where the message was written, and where a tap leads
/// (`conversationPath` in web/src/messages/notify.ts): for a voice
/// channel's chat its page with the chat open (`#chat`, GEL-511).
async fn heading(
    state: &AppState,
    channel_id: Uuid,
    server: Option<Uuid>,
) -> Result<(Place, String), ApiError> {
    let Some(server) = server else {
        return Ok((Place::Dm, format!("/d/{channel_id}")));
    };
    #[derive(FromRow)]
    struct Names {
        name: Option<String>,
        starter_key: Option<Starter>,
        kind: Option<String>,
        forum: Option<String>,
        server: String,
    }
    let names: Option<Names> = sqlx::query_as(
        "SELECT c.name, c.starter_key, c.kind, f.name AS forum, s.name AS server FROM servers s
         LEFT JOIN channels c ON c.id=$1 AND c.server_id=s.id
         LEFT JOIN channels f ON f.id=c.parent_id
         WHERE s.id=$2",
    )
    .bind(channel_id)
    .bind(server)
    .fetch_optional(&state.db)
    .await?;
    let (channel, kind, forum, server_name) = match names {
        Some(row) => {
            let starter_key = row.starter_key;
            let channel = row.name.map(|name| ChannelName { name, starter_key });
            (channel, row.kind, row.forum, Some(row.server))
        }
        None => (None, None, None, None),
    };
    let voice = kind.as_deref() == Some("voice");
    let fragment = if voice { "#chat" } else { "" };
    Ok((
        Place::Channel {
            channel,
            voice,
            forum,
            server: server_name,
        },
        format!("/s/{server}/c/{channel_id}{fragment}"),
    ))
}

/// What a message's notification says (GEL-514), as the pages
/// (`notificationText` in web/src/messages/notificationPrivacy.ts) and the
/// desktop app (`notification_text`) say it.
struct Texts {
    title: String,
    body: String,
    /// See [`Extras::many`].
    many: Option<String>,
    /// See [`Extras::many_body`].
    many_body: Option<String>,
}

impl Texts {
    /// With the content hidden only who wrote, no place and no text (#268);
    /// in front of an unconfirmed content notice only where (GEL-264), a
    /// post's forum without the title someone gave the post.
    ///  - A DM: "Ada", its text.
    ///  - A channel's message: "Ada · #allgemein · Runde", its text; two
    ///    servers may each have an #allgemein (GEL-201).
    ///  - A mention (F12): "Ada hat dich erwähnt", the place as the first
    ///    line of the text.
    ///  - Several of a channel (F13): titled by place, "Ada: hallo".
    fn of(locale: Locale, author: &str, place: &Place, mentioned: bool, preview: Preview) -> Self {
        let author = title_part(author);
        let place = label(locale, place, !matches!(preview, Preview::Unconfirmed));
        let without_text = |title, many| Self {
            title,
            body: String::new(),
            many: Some(many),
            many_body: None,
        };
        let preview = match (preview, &place) {
            (Preview::Text(preview), _) => preview,
            (Preview::Unconfirmed, Some(place)) => {
                return without_text(
                    i18n::new_message_in(locale, place),
                    i18n::new_messages_in(locale, place),
                );
            }
            // No DM has a content notice.
            (Preview::Hidden | Preview::Unconfirmed, _) => {
                return without_text(
                    i18n::new_message_from(locale, &author),
                    i18n::new_messages_from(locale, &author),
                );
            }
        };
        let Some(label) = place else {
            return Self {
                title: author,
                body: preview,
                many: None,
                many_body: None,
            };
        };
        let many_body = Some(i18n::by_author(&author, &preview));
        let (title, body) = if mentioned {
            (
                i18n::mentioned_you(locale, &author),
                format!("{label}\n{preview}"),
            )
        } else {
            (format!("{author} · {label}"), preview)
        };
        Self {
            title,
            body,
            many: Some(label),
            many_body,
        }
    }
}

/// Whether a message's notification is titled as a mention for `user`
/// (F12): it names them, or everyone, as the pages (`mentionsMe`) and the
/// desktop app decide, unless `user` is among its `crowd` ([`crowd_only`]).
/// Not whether it was pushed as one: @everyone in a large server pushes
/// only to those it names.
fn mentions(everyone: bool, mentioned: &[Uuid], crowd: &[Uuid], user: Uuid) -> bool {
    (everyone || mentioned.contains(&user)) && !crowd.contains(&user)
}

/// What [`crowd_only`] reads of a message.
struct Mention<'a> {
    content: &'a str,
    roles: &'a [Uuid],
    /// The message it answers (GEL-228).
    reply_to: Option<Uuid>,
    /// Everyone it mentions, hidden or not ([`Message::mentioned`]).
    mentioned: &'a [Uuid],
}

/// Those of `users` whose setting for `server` ignores `@everyone` and
/// `@here` (GEL-207) and whom the message does not name personally: for
/// them it mentions nobody.
async fn crowd_only(
    state: &AppState,
    server: Uuid,
    users: &[Uuid],
    message: &Mention<'_>,
) -> Result<Vec<Uuid>, ApiError> {
    if users.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar(
        "SELECT s.user_id FROM notification_settings s
         WHERE s.scope_kind='server' AND s.scope_id=$1 AND s.user_id=ANY($2)
           AND s.suppress_everyone
           AND NOT (s.user_id=ANY($3) AND names_personally($4, $5, $6, s.user_id))",
    )
    .bind(server)
    .bind(users)
    .bind(message.mentioned)
    .bind(message.content)
    .bind(message.roles)
    .bind(message.reply_to)
    .fetch_all(&state.db)
    .await?)
}

/// A channel's place, "#allgemein · Runde"; a voice channel's chat "Chat in
/// Lounge · Runde" (GEL-511), a post "hilfe › Wie geht das? · Runde", as the pages and the desktop app name it
/// (`channelLabel` in web/src/messages/useMessageToasts.ts). Each part is
/// cut on its own ([`title_part`]). None for a DM: its author names it.
/// Without `titled` a post is named by its forum alone.
fn label(locale: Locale, place: &Place, titled: bool) -> Option<String> {
    let Place::Channel {
        channel,
        voice,
        forum,
        server,
    } = place
    else {
        return None;
    };
    let channel = match channel {
        Some(channel) => channel.shown(locale),
        None => i18n::unnamed_channel(locale),
    };
    let channel = if let Some(forum) = forum {
        // A media channel's post may have no title (GEL-276).
        if channel.is_empty() || !titled {
            title_part(forum)
        } else {
            format!("{} › {}", title_part(forum), title_part(channel))
        }
    } else if *voice {
        title_part(&i18n::voice_chat(locale, channel))
    } else {
        title_part(&format!("#{channel}"))
    };
    Some(match server {
        Some(server) => format!("{channel} · {}", title_part(server)),
        None => channel,
    })
}

/// How many characters one part of a title keeps before the ellipsis.
const TITLE_PART_MAX: usize = 20;

/// One part of a title (who wrote, the channel, the server), cut after
/// [`TITLE_PART_MAX`] characters with an ellipsis: where the system shows
/// the title on one line, a long name does not push the parts after it out
/// (GEL-201). The pages and the desktop app cut the same way (`titlePart`
/// in web/src/messages/notificationPrivacy.ts).
fn title_part(text: &str) -> String {
    match text.char_indices().nth(TITLE_PART_MAX) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

/// A message's text as [`with_names`] read it. Only the names of the
/// channels it links depend on the reader (GEL-115), so those are put in
/// last.
#[derive(Default)]
pub(crate) struct Named {
    text: String,
    channels: HashMap<Uuid, ChannelName>,
}

impl Named {
    /// As a reader in `locale` sees it.
    fn shown(&self, locale: Locale) -> String {
        self.linked(|channel| channel.shown(locale))
    }

    /// With the channels' names as they are stored, as reports keep it
    /// (`operator::reports`).
    pub(crate) fn stored(&self) -> String {
        self.linked(|channel| &channel.name)
    }

    fn linked(&self, name: impl Fn(&ChannelName) -> &str) -> String {
        tokens::replace(&self.text, |token| match token {
            Token::Channel(id) => self
                .channels
                .get(&id)
                .map(|channel| format!("#{}", name(channel))),
            _ => None,
        })
    }
}

/// The text with the mentions of people still around, of the server's roles
/// (GEL-107) and of its channels that every member sees (GEL-338) as names,
/// and a server's own emoji as `:name:` (GEL-349); read once for every
/// recipient.
pub(crate) async fn with_names(
    state: &AppState,
    message: &Message,
    server: Option<Uuid>,
) -> Result<Named, ApiError> {
    let mut text = message.content.clone();
    let mut channels = HashMap::new();
    if let Some(server) = server
        && text.contains("<@&")
    {
        let roles: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, name FROM server_roles \
             WHERE server_id=$1 AND strpos($2, '<@&' || id::text || '>') > 0",
        )
        .bind(server)
        .bind(&text)
        .fetch_all(&state.db)
        .await?;
        for (id, name) in roles {
            text = text.replace(&format!("<@&{id}>"), &format!("@{name}"));
        }
    }
    if !message.mentions.is_empty() {
        let names: Vec<(Uuid, String)> =
            sqlx::query_as("SELECT id, name FROM users WHERE id=ANY($1)")
                .bind(&message.mentions)
                .fetch_all(&state.db)
                .await?;
        for (id, name) in names {
            text = text.replace(&format!("<@{id}>"), &format!("@{name}"));
        }
    }
    if let Some(server) = server
        && text.contains("<#")
    {
        let rows: Vec<(Uuid, String, Option<Starter>)> = sqlx::query_as(
            "SELECT c.id, CASE WHEN f.content_warning IS NOT NULL OR c.name='' \
                 THEN f.name ELSE c.name END AS name, c.starter_key \
             FROM channels c JOIN servers s ON s.id=c.server_id \
             LEFT JOIN channels f ON f.id=c.parent_id \
             WHERE s.id=$1 AND NOT COALESCE(f.limited, c.limited) AND s.member_permissions & $2 <> 0 \
               AND strpos(lower($3), '<#' || c.id::text || '>') > 0",
        )
        .bind(server)
        .bind(Permissions::NONE.with(Permission::ViewChannels).bits())
        .bind(&text)
        .fetch_all(&state.db)
        .await?;
        channels.extend(
            rows.into_iter()
                .map(|(id, name, starter_key)| (id, ChannelName { name, starter_key })),
        );
    }
    if text.contains("<:") {
        text = tokens::replace(&text, |token| match token {
            Token::Emoji { name, .. } => Some(format!(":{name}:")),
            _ => None,
        });
    }
    Ok(Named { text, channels })
}

/// The text ([`with_names`]) cut short; a file, GIF or poll named as such in
/// the recipient's language.
fn preview(locale: Locale, clock: TimeFormat, message: &Message, named: &Named) -> String {
    if message.poll.is_some() {
        return cut(&i18n::poll(locale, &message.content));
    }
    let text = readable(&named.shown(locale), locale, clock);
    if !text.is_empty() {
        cut(&text)
    } else if message.gif.is_some() {
        i18n::gif(locale).into()
    } else if message.attachments.iter().any(|a| a.spoiler) {
        i18n::spoiler(locale).into()
    } else if let Some(voice) = message.attachments.iter().find_map(|a| a.voice.as_ref()) {
        i18n::voice_message(locale, voice.duration_ms)
    } else if !message.attachments.is_empty() {
        i18n::file(locale).into()
    } else {
        String::new()
    }
}

/// The text of `message` as its push previews it to `reader` in `locale`,
/// its times on their `clock`; empty while they have not confirmed the
/// content notice in front of it.
pub(crate) async fn excerpt(
    state: &AppState,
    message: &Message,
    server: Option<Uuid>,
    reader: Uuid,
    locale: Locale,
    clock: TimeFormat,
) -> Result<String, ApiError> {
    if content_warning::hidden_from(&state.db, message.channel_id, reader).await? {
        return Ok(String::new());
    }
    let named = with_names(state, message, server).await?;
    Ok(preview(locale, clock, message, &named))
}

/// What [`with_names`] left: people no longer around as "@Unbekannt",
/// roles not of the server as "@unbekannte Rolle", channels not everyone
/// sees as "#unbekannter Kanal", and times in UTC, since no reader's time
/// zone is known. Without line marks and addresses behind a link's text
/// ([`unmarked`]), spoilers as ▒▒▒, whitespace folded.
fn readable(text: &str, locale: Locale, clock: TimeFormat) -> String {
    let words = tokens::replace(&mask_spoilers(&unmarked(text)), |token| {
        Some(match token {
            Token::User(_) => format!("@{}", i18n::unknown_user(locale)),
            Token::Role(_) => format!("@{}", i18n::unknown_role(locale)),
            Token::Channel(_) => format!("#{}", i18n::unknown_channel(locale)),
            Token::Time(at) => i18n::time(locale, clock, at),
            Token::Emoji { name, .. } => format!(":{name}:"),
        })
    });
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(text: &str) -> String {
    if text.chars().count() <= PREVIEW_CHARS {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(PREVIEW_CHARS - 1).collect();
    short.push('…');
    short
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push(hosts: &[&str]) -> Push {
        let (private, _) = Vapid::generate();
        Push::new(&PushConfig {
            vapid: Vapid::parse(&private, "mailto:a@b.c").unwrap(),
            hosts: hosts.iter().map(|h| (*h).to_owned()).collect(),
        })
        .unwrap()
    }

    #[test]
    fn busy_server_pushes_leave_direct_messages_their_slots() {
        let push = push(&["fcm.googleapis.com"]);
        let held: Vec<_> = (0..MAX_DELIVERIES)
            .map(|_| push.server_deliveries.clone().try_acquire_owned().unwrap())
            .collect();
        assert!(push.server_deliveries.clone().try_acquire_owned().is_err());
        assert!(push.dm_deliveries.clone().try_acquire_owned().is_ok());
        drop(held);
    }

    /// A state with push and no database or Redis behind it.
    fn state() -> AppState {
        let (private, _) = Vapid::generate();
        let config = crate::Config::from_source(|key| match key {
            "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
            "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".to_owned()),
            "REDIS_URL" => Some("redis://127.0.0.1:1".to_owned()),
            "VAPID_PRIVATE_KEY" => Some(private.clone()),
            "VAPID_SUBJECT" => Some("mailto:a@b.c".to_owned()),
            _ => None,
        })
        .unwrap();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://unused:unused@127.0.0.1:1/unused")
            .unwrap();
        AppState::with_pool(&config, pool).unwrap()
    }

    #[tokio::test]
    async fn a_dropped_ordinary_message_leaves_its_channel_the_window() {
        let state = state();
        let push = state.push.clone().unwrap();
        let (server, channel) = (Some(Uuid::new_v4()), Uuid::new_v4());
        let held: Vec<_> = (0..MAX_DELIVERIES)
            .map(|_| push.channel_deliveries.clone().try_acquire_owned().unwrap())
            .collect();
        assert!(slot(&state, &push, channel, server, false).is_none());
        drop(held);
        // The message after it is the first that pushes.
        let (_slot, ordinary) = slot(&state, &push, channel, server, false).expect("a slot");
        assert!(ordinary);
        assert!(slot(&state, &push, channel, server, false).is_none());
        // A mention goes out within the window, to whom it names.
        let (_slot, ordinary) = slot(&state, &push, channel, server, true).expect("a slot");
        assert!(!ordinary);
    }

    #[tokio::test]
    async fn a_dropped_mention_leaves_its_channel_the_window() {
        let state = state();
        let push = state.push.clone().unwrap();
        let (server, channel) = (Some(Uuid::new_v4()), Uuid::new_v4());
        let held: Vec<_> = (0..MAX_DELIVERIES)
            .map(|_| push.server_deliveries.clone().try_acquire_owned().unwrap())
            .collect();
        assert!(slot(&state, &push, channel, server, true).is_none());
        drop(held);
        let (_slot, ordinary) = slot(&state, &push, channel, server, false).expect("a slot");
        assert!(ordinary);
        // A direct message knows no window.
        let (_slot, ordinary) = slot(&state, &push, channel, None, false).expect("a slot");
        assert!(!ordinary);
    }

    #[test]
    fn only_the_known_push_services_are_posted_to() {
        let push = push(crate::config::DEFAULT_PUSH_HOSTS);
        assert_eq!(
            push.audience("https://fcm.googleapis.com/fcm/send/abc")
                .as_deref(),
            Some("https://fcm.googleapis.com")
        );
        assert!(
            push.audience("https://updates.push.services.mozilla.com/wpush/v2/x")
                .is_some()
        );
        assert!(
            push.audience("https://wns2-am3p.notify.windows.com/w/?token=x")
                .is_some()
        );
        assert!(push.audience("https://web.push.apple.com/QGx").is_some());
        for bad in [
            "http://fcm.googleapis.com/fcm/send/abc",
            "https://evilfcm.googleapis.com.example.org/x",
            "https://notgoogleapis.com/x",
            "https://user:pw@fcm.googleapis.com/x",
            "https://127.0.0.1/x",
            "https://10.0.0.1/x",
            "https://fcm.googleapis.com:8443/fcm/send/abc",
            "https://fcm.googleapis.com:443x/x",
            "file:///etc/passwd",
            "not a url",
        ] {
            assert!(push.audience(bad).is_none(), "{bad}");
        }
        // A loopback service in tests, only when listed.
        let local = super::tests::push(&["127.0.0.1"]);
        assert!(local.audience("http://127.0.0.1:4000/x").is_some());
        assert!(push.audience("http://127.0.0.1:4000/x").is_none());
    }

    /// The title of one ordinary message.
    fn title(locale: Locale, author: &str, place: &Place) -> String {
        Texts::of(locale, author, place, false, Preview::Text(String::new())).title
    }

    fn channel(name: &str) -> Option<ChannelName> {
        Some(ChannelName {
            name: name.into(),
            starter_key: None,
        })
    }

    fn runde() -> Place {
        Place::Channel {
            channel: channel("allgemein"),
            voice: false,
            forum: None,
            server: Some("Runde".into()),
        }
    }

    /// GEL-292, GEL-337: they can write under any name, also a member's.
    #[test]
    fn a_title_says_that_a_bot_or_a_webhook_wrote() {
        let mut author = crate::messages::Author {
            id: Uuid::new_v4(),
            name: "Ada Lovelace aus Runde".into(),
            avatar_url: None,
            deleted: false,
            bot: true,
            webhook: true,
        };
        let shown = |author: &crate::messages::Author| {
            title(Locale::De, &author.labelled(author.name.clone()), &runde())
        };
        assert_eq!(shown(&author), "Webhook Ada Lovelace… · #allgemein · Runde");
        author.webhook = false;
        assert_eq!(shown(&author), "Bot Ada Lovelace aus… · #allgemein · Runde");
        author.bot = false;
        assert_eq!(shown(&author), "Ada Lovelace aus Run… · #allgemein · Runde");
    }

    /// GEL-201 design pass: one long name does not push the others out of
    /// a title shown on one line.
    #[test]
    fn each_part_of_a_title_is_cut_on_its_own() {
        let place = Place::Channel {
            channel: channel("ankündigungen-und-termine"),
            voice: false,
            forum: None,
            server: Some("Die Wohnzimmer-Runde am Sonntag".into()),
        };
        assert_eq!(
            title(Locale::De, "Ada", &place),
            "Ada · #ankündigungen-und-t… · Die Wohnzimmer-Runde…"
        );
        assert_eq!(
            title(Locale::De, "Maximilian Alexander Müller", &Place::Dm),
            "Maximilian Alexander…"
        );
        assert_eq!(title_part("Die Runde am Montag zu"), "Die Runde am Montag…");
        assert_eq!(title_part(&"x".repeat(20)), "x".repeat(20));
    }

    /// GEL-511: a voice channel's chat is named as the pages and the
    /// desktop app name it, not like a text channel.
    #[test]
    fn a_voice_chats_message_names_the_chat() {
        let lounge = |server: Option<&str>| Place::Channel {
            channel: channel("Lounge"),
            voice: true,
            forum: None,
            server: server.map(Into::into),
        };
        for locale in [Locale::De, Locale::En] {
            assert_eq!(
                title(locale, "Ada", &lounge(Some("Runde"))),
                "Ada · Chat in Lounge · Runde"
            );
            assert_eq!(title(locale, "Ada", &lounge(None)), "Ada · Chat in Lounge");
        }
        let long = Place::Channel {
            channel: channel("Wohnzimmer-Sofa"),
            voice: true,
            forum: None,
            server: Some("Runde".into()),
        };
        assert_eq!(
            title(Locale::En, "Ada", &long),
            "Ada · Chat in Wohnzimmer-S… · Runde"
        );
    }

    #[test]
    fn a_posts_message_names_its_forum_and_title() {
        let place = Place::Channel {
            channel: channel("Wie richte ich mein Mikrofon ein?"),
            voice: false,
            forum: Some("hilfe".into()),
            server: Some("Runde".into()),
        };
        assert_eq!(
            title(Locale::De, "Ada", &place),
            "Ada · hilfe › Wie richte ich mein… · Runde"
        );
        let untitled = Place::Channel {
            channel: channel(""),
            voice: false,
            forum: Some("fotos".into()),
            server: Some("Runde".into()),
        };
        assert_eq!(title(Locale::De, "Ada", &untitled), "Ada · fotos · Runde");
    }

    /// GEL-514, Rafi's decisions: a mention's title is the person, the
    /// place the text's first line (F12); several of a channel are titled
    /// by place, the author before the text (F13); a DM by its author.
    #[test]
    fn a_notification_says_who_and_where_as_decided() {
        let text = |place: &Place, mentioned: bool| {
            let t = Texts::of(
                Locale::De,
                "Ada",
                place,
                mentioned,
                Preview::Text("hallo".into()),
            );
            (t.title, t.body, t.many, t.many_body)
        };
        assert_eq!(
            text(&runde(), true),
            (
                "Ada hat dich erwähnt".into(),
                "#allgemein · Runde\nhallo".into(),
                Some("#allgemein · Runde".into()),
                Some("Ada: hallo".into()),
            )
        );
        assert_eq!(
            text(&runde(), false),
            (
                "Ada · #allgemein · Runde".into(),
                "hallo".into(),
                Some("#allgemein · Runde".into()),
                Some("Ada: hallo".into()),
            )
        );
        // A DM's other side is addressed, but nobody is mentioned.
        assert_eq!(
            text(&Place::Dm, true),
            ("Ada".into(), "hallo".into(), None, None)
        );
        let en = Texts::of(
            Locale::En,
            "Ada",
            &runde(),
            true,
            Preview::Text("hi".into()),
        );
        assert_eq!(en.title, "Ada mentioned you");
    }

    /// F14: with the content hidden only who wrote, in the singular or the
    /// plural, and never a place or a text.
    #[test]
    fn a_hidden_notification_names_only_who_wrote() {
        for (place, mentioned) in [(runde(), true), (runde(), false), (Place::Dm, true)] {
            let t = Texts::of(Locale::De, "Ada", &place, mentioned, Preview::Hidden);
            assert_eq!(t.title, "Neue Nachricht von Ada");
            assert_eq!(t.body, "");
            assert_eq!(t.many.as_deref(), Some("Neue Nachrichten von Ada"));
            assert_eq!(t.many_body, None);
        }
    }

    #[test]
    fn a_notification_before_an_unconfirmed_notice_names_only_the_place() {
        for mentioned in [true, false] {
            let t = Texts::of(Locale::De, "Ada", &runde(), mentioned, Preview::Unconfirmed);
            assert_eq!(t.title, "Neue Nachricht in #allgemein · Runde");
            assert_eq!(t.body, "");
            assert_eq!(
                t.many.as_deref(),
                Some("Neue Nachrichten in #allgemein · Runde")
            );
            assert_eq!(t.many_body, None);
        }
    }

    #[test]
    fn previews_are_short_and_readable() {
        assert_eq!(
            readable(
                "hi  <@0190f7a2-0000-7000-8000-00000000000a>\n!",
                Locale::De,
                TimeFormat::Auto
            ),
            "hi @Unbekannt !"
        );
        assert_eq!(
            readable("a <@x> b", Locale::De, TimeFormat::Auto),
            "a <@x> b"
        );
        // GEL-112: a lock screen reveals no spoiler.
        assert_eq!(
            readable("Ende: ||Snape||!", Locale::De, TimeFormat::Auto),
            "Ende: ▒▒▒!"
        );
        assert_eq!(
            readable(
                "## Plan\n1. [Regeln](https://a.example/r)",
                Locale::De,
                TimeFormat::Auto
            ),
            "Plan Regeln"
        );
        // GEL-107: a role that is not the server's (any more).
        assert_eq!(
            readable(
                "an <@&0190f7a2-0000-7000-8000-00000000000a>",
                Locale::De,
                TimeFormat::Auto
            ),
            "an @unbekannte Rolle"
        );
        assert_eq!(
            readable(
                "to <@&0190f7a2-0000-7000-8000-00000000000a>",
                Locale::En,
                TimeFormat::Auto
            ),
            "to @unknown role"
        );
        assert_eq!(
            readable("a <@&x> b", Locale::De, TimeFormat::Auto),
            "a <@&x> b"
        );
        // GEL-338: a channel without a name for everyone, and a time.
        let both = "<#0190f7a2-0000-7000-8000-00000000000a> <t:1795287600:R>";
        assert_eq!(
            readable(both, Locale::De, TimeFormat::Auto),
            "#unbekannter Kanal 21.11.2026, 19:00 UTC"
        );
        assert_eq!(
            readable(both, Locale::En, TimeFormat::Auto),
            "#unknown channel 21/11/2026, 19:00 UTC"
        );
        // GEL-260: on a 12-hour clock.
        let time = "<t:1795287600:t>";
        for (locale, text) in [
            (Locale::De, "21.11.2026, 7:00 PM UTC"),
            (Locale::En, "21/11/2026, 7:00 pm UTC"),
        ] {
            assert_eq!(readable(time, locale, TimeFormat::H12), text);
        }
        assert_eq!(
            readable(
                "Fest <:party:0190f7a2-0000-7000-8000-00000000000a>!",
                Locale::De,
                TimeFormat::Auto
            ),
            "Fest :party:!"
        );
        let long = "x".repeat(400);
        assert_eq!(cut(&long).chars().count(), PREVIEW_CHARS);
        assert!(cut(&long).ends_with('…'));
    }
}
