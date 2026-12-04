//! Link previews (#254). After a message with links is sent or edited, a
//! background worker fetches up to three of its links through the SSRF
//! guard in [`net`], reads title, description, site name and image
//! ([`html`], oEmbed for YouTube), copies the image into the object store
//! and attaches the result to the message with an edit event. Sending never
//! waits for it. Each fetch is a row of its own that its messages keep: a
//! later fetch of the same URL, after a day (an hour after a failure),
//! changes only the messages that link it from then on. Browsers load
//! preview images from `/api/previews/{id}/{file}`, never from the linked
//! site; a YouTube video loads from `youtube-nocookie.com` only once the
//! viewer presses play.
//!
//! A link straight at a picture (PNG, JPEG, WebP or GIF, GEL-159) is its
//! own preview: the picture is checked and stored like a card's image,
//! within the same limits and the author's upload quota, and served from
//! the same route. A link straight at a video or audio file stores only
//! its kind and file name; nothing of the file is read, and the viewer's
//! player loads it from its host after a click.
//!
//! Every link that gets no card logs why at `info`, with its host but not
//! the URL, and counts in `gelabber_link_previews_total` (#349).
//!
//! `API_LINK_PREVIEWS=false` turns all of it off; links stay links.

pub mod html;
pub mod net;
pub mod urls;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, HOST, X_CONTENT_TYPE_OPTIONS};
use axum::http::{HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgConnection, PgPool};
use tokio::sync::{Semaphore, mpsc};
use tracing::{debug, info, warn};
use url::Url;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::config::PreviewConfig;
use crate::error::ApiError;
use crate::limits::{MINUTE, PREVIEW_SERVER_FACTOR};
use crate::state::{AppState, Worker};
use crate::storage::StoreError;

use self::net::{Class, FetchError, Fetcher, Kind, Policy};

/// Previews older than this are fetched again when a new message links them.
const FRESH_HOURS: i32 = 24;
/// A failed fetch is retried after this long.
const RETRY_HOURS: i32 = 1;
/// Unreferenced previews are dropped after this long.
const KEEP_UNUSED_DAYS: i32 = 7;
/// One message, all its links: what a slow site can cost a worker. A
/// request that times out also puts its host in backoff (`net::BACKOFF`).
const JOB_BUDGET: Duration = Duration::from_secs(8);
const WORKERS: usize = 4;
const QUEUE: usize = 256;
/// Largest preview image in pixels; the bytes are capped by `net`.
const IMAGE_MAX_EDGE: u32 = 4096;
pub(crate) const SWEEP_EVERY: Duration = Duration::from_secs(3600);
/// How long a stored image may wait for its row before cleanup removes it.
const PENDING_SECS: f64 = 600.0;
const YOUTUBE_OEMBED: &str = "https://www.youtube.com/oembed";
const YOUTUBE_THUMBNAILS: &str = "https://i.ytimg.com";

/// One preview as messages carry it. Text is plain text from the page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LinkPreview {
    pub url: String,
    /// What the link answered with. A page is sent without it, so page
    /// cards look as before GEL-159 and a client that does not know the
    /// field reads every preview as a page.
    #[serde(default, skip_serializing_if = "PreviewKind::is_page")]
    pub kind: PreviewKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site_name: Option<String>,
    /// `/api/previews/{id}/{file}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<PreviewImage>,
    /// A YouTube video: the client offers a click-to-play embed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub youtube_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreviewImage {
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// More than one frame (a GIF or animated WebP): clients play it, or
    /// show its first frame while motion is reduced. Sent only when true.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
}

/// What a link answered with (GEL-159): an HTML page (a card with text),
/// a picture (shown alone, stored like a card's image), or a video or
/// audio file (a card whose player loads the file from its host on click).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PreviewKind {
    #[default]
    Page,
    Image,
    Video,
    Audio,
}

impl PreviewKind {
    pub fn is_page(&self) -> bool {
        *self == Self::Page
    }

    /// The column value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
        }
    }

    /// The column's text; the check constraint allows nothing else, and
    /// anything else would read as a page.
    fn from_db(text: &str) -> Self {
        match text {
            "image" => Self::Image,
            "video" => Self::Video,
            "audio" => Self::Audio,
            _ => Self::Page,
        }
    }
}

#[derive(Clone)]
pub struct LinkPreviews {
    inner: Arc<Inner>,
}

struct Inner {
    fetcher: Fetcher,
    /// oEmbed endpoint and thumbnail origin; tests use stand-ins.
    youtube: (String, String),
    /// Each job with its message's author, who pays for stored images.
    queue: mpsc::Sender<Queued>,
    receiver: Mutex<Option<mpsc::Receiver<Queued>>>,
    /// Jobs queued or running ([`LinkPreviews::settled`]).
    pending: Arc<tokio::sync::watch::Sender<usize>>,
}

/// A job with its author and its count in [`Inner::pending`].
type Queued = (Uuid, Job, Pending);

/// One count in [`Inner::pending`], taken back when the job ends or is
/// dropped (a full queue, a panic).
struct Pending(Arc<tokio::sync::watch::Sender<usize>>);

impl Pending {
    fn start(pending: &Arc<tokio::sync::watch::Sender<usize>>) -> Self {
        pending.send_modify(|count| *count += 1);
        Self(pending.clone())
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

#[derive(Debug)]
pub struct Job {
    pub message_id: Uuid,
    pub channel_id: Uuid,
    /// Event scope: the server, or the DM channel.
    pub server_id: Uuid,
    pub urls: Vec<Url>,
    /// The host the message was sent to: links to this server itself get
    /// no preview (and no request back to it).
    pub own_host: Option<String>,
}

impl LinkPreviews {
    pub fn new(config: &PreviewConfig) -> Self {
        Self::with_policy(Policy {
            deny_hosts: config.deny_hosts.clone(),
            ..Policy::default()
        })
    }

    /// Tests point the fetcher at local stand-ins through the policy's
    /// fixed DNS answers and trusted addresses.
    pub fn with_policy(policy: Policy) -> Self {
        let (queue, receiver) = mpsc::channel(QUEUE);
        Self {
            inner: Arc::new(Inner {
                fetcher: Fetcher::new(policy),
                youtube: (YOUTUBE_OEMBED.to_owned(), YOUTUBE_THUMBNAILS.to_owned()),
                queue,
                receiver: Mutex::new(Some(receiver)),
                pending: Arc::new(tokio::sync::watch::Sender::new(0)),
            }),
        }
    }

    /// Waits until every job queued so far has ended: a card or a fetch
    /// not there by then does not come.
    pub async fn settled(&self) {
        let mut pending = self.inner.pending.subscribe();
        // The sender lives in `self`, so the wait cannot end without zero.
        let _ = pending.wait_for(|count| *count == 0).await;
    }

    /// Tests: YouTube's oEmbed endpoint and thumbnail origin elsewhere.
    pub fn with_youtube(self, oembed: &str, thumbnails: &str) -> Self {
        let inner = Arc::into_inner(self.inner).expect("not shared yet");
        Self {
            inner: Arc::new(Inner {
                youtube: (oembed.to_owned(), thumbnails.to_owned()),
                ..inner
            }),
        }
    }

    pub fn policy(&self) -> &Policy {
        self.inner.fetcher.policy()
    }
}

pub fn router() -> Router<AppState> {
    Router::new().route("/api/previews/{id}/{file}", get(image))
}

/// Starts the workers and the hourly sweep once per state.
pub fn start(state: AppState) {
    let Some(every) = state.workers.link_previews else {
        return;
    };
    let Some(previews) = &state.previews else {
        return;
    };
    let Some(mut receiver) = previews.inner.receiver.lock().expect("lock").take() else {
        return;
    };
    let workers = Arc::new(Semaphore::new(WORKERS));
    let jobs = state.clone();
    tokio::spawn(async move {
        while let Some((author_id, job, pending)) = receiver.recv().await {
            let Ok(permit) = workers.clone().acquire_owned().await else {
                break;
            };
            let state = jobs.clone();
            tokio::spawn(async move {
                process(&state, author_id, job).await;
                drop(permit);
                drop(pending);
            });
        }
    });
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        loop {
            tick.tick().await;
            if state.db.is_closed() {
                break;
            }
            match sweep(&state.db).await {
                Ok(_) => state.worker_passes.finished(Worker::PreviewSweep),
                Err(err) => warn!(error = %err, "link preview sweep failed"),
            }
        }
    });
}

/// Queues previews for a message just written, if it links anything and
/// its author and server are within their rate. Never blocks the request.
pub fn enqueue(state: &AppState, author_id: Uuid, job: Job) {
    let Some(previews) = &state.previews else {
        return;
    };
    if job.urls.is_empty() {
        return;
    }
    let per_min = state.limits.preview_per_min;
    if per_min > 0 {
        let user = state
            .limiter
            .hit("preview", &author_id.to_string(), per_min, MINUTE);
        let server = state.limiter.hit(
            "preview-server",
            &job.server_id.to_string(),
            per_min.saturating_mul(PREVIEW_SERVER_FACTOR),
            MINUTE,
        );
        if user.is_err() || server.is_err() {
            debug!(message_id = %job.message_id, "link previews skipped: rate");
            return;
        }
    }
    let pending = Pending::start(&previews.inner.pending);
    if let Err(err) = previews.inner.queue.try_send((author_id, job, pending)) {
        warn!(error = %err, "link preview queue full; previews skipped");
    }
}

/// The host name a request was sent to, without the port.
pub fn request_host(headers: &HeaderMap) -> Option<String> {
    let host = headers.get(HOST)?.to_str().ok()?;
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => host.rsplit_once(':').map_or(host, |(name, _)| name),
    };
    (!name.is_empty()).then(|| name.trim_end_matches('.').to_ascii_lowercase())
}

async fn process(state: &AppState, author_id: Uuid, job: Job) {
    let budget = state
        .previews
        .as_ref()
        .and_then(|previews| previews.policy().job_budget)
        .unwrap_or(JOB_BUDGET);
    let deadline = tokio::time::Instant::now() + budget;
    // An edit keeps the card a link already has: it is not fetched again,
    // and a slow site cannot take it away by spending the budget.
    let existing: HashMap<String, Uuid> = sqlx::query_as(
        "SELECT lp.url, mp.preview_id FROM message_previews mp \
         JOIN link_previews lp ON lp.id = mp.preview_id WHERE mp.message_id = $1",
    )
    .bind(job.message_id)
    .fetch_all(&state.db)
    .await
    .map(|rows: Vec<(String, Uuid)>| rows.into_iter().collect())
    .unwrap_or_default();
    let mut ids = Vec::new();
    let mut spent = false;
    for url in &job.urls {
        if job.own_host.as_deref().is_some_and(|own| {
            url.host_str().is_some_and(|host| {
                host.trim_start_matches('[')
                    .trim_end_matches(['.', ']'])
                    .eq_ignore_ascii_case(own)
            })
        }) {
            continue;
        }
        if let Some(id) = existing.get(url.as_str()) {
            ids.push(*id);
            continue;
        }
        if spent {
            continue;
        }
        match tokio::time::timeout_at(deadline, preview_for(state, author_id, url)).await {
            Ok(Ok(Some(id))) => ids.push(id),
            Ok(Ok(None)) => {}
            Ok(Err(err)) => warn!(error = err.code(), "link preview failed"),
            // The budget is spent, not necessarily by this URL: no backoff
            // here (a host that timed out itself got one in the fetcher),
            // and the rest of the message's new links go without a card.
            Err(_) => {
                state.metrics.link_preview("budget");
                info!(
                    host = host_of(url),
                    reason = "budget",
                    "link preview: no card, the message's time is spent"
                );
                debug!(url = %url, "link preview budget spent");
                spent = true;
            }
        }
    }
    if let Err(err) = crate::messages::attach_previews(state, &job, &ids).await {
        warn!(error = err.code(), message_id = %job.message_id, "link previews not attached");
    }
}

fn host_of(url: &Url) -> &str {
    url.host_str().unwrap_or("")
}

fn url_hash(url: &Url) -> Vec<u8> {
    Sha256::digest(url.as_str().as_bytes()).to_vec()
}

#[derive(FromRow)]
struct Cached {
    fresh: bool,
    /// The newest successful fetch, which may be older than the newest row.
    last_ok: Option<Uuid>,
}

/// The preview for `url`: the newest fetch while it is fresh, otherwise a
/// new one. A failed fetch leaves the last good one in use; `None` when
/// there never was one.
async fn preview_for(
    state: &AppState,
    author_id: Uuid,
    url: &Url,
) -> Result<Option<Uuid>, ApiError> {
    let hash = url_hash(url);
    let cached = sqlx::query_as::<_, Cached>(
        "SELECT fetched_at > now() - make_interval(hours => CASE WHEN status = 'ok' THEN $2 ELSE $3 END) AS fresh, \
         (SELECT o.id FROM link_previews o WHERE o.url_hash = $1 AND o.status = 'ok' \
          ORDER BY o.fetched_at DESC LIMIT 1) AS last_ok \
         FROM link_previews WHERE url_hash = $1 ORDER BY fetched_at DESC LIMIT 1",
    )
    .bind(&hash)
    .bind(FRESH_HOURS)
    .bind(RETRY_HOURS)
    .fetch_optional(&state.db)
    .await?;
    let last_ok = cached.as_ref().and_then(|c| c.last_ok);
    if cached.as_ref().is_some_and(|c| c.fresh) {
        if last_ok.is_some() {
            state.metrics.link_preview("cached");
        } else {
            state.metrics.link_preview("retry_later");
            info!(
                host = host_of(url),
                reason = "retry_later",
                "link preview: no card, the last try failed less than {RETRY_HOURS} h ago"
            );
        }
        return Ok(last_ok);
    }
    let previews = state.previews.as_ref().expect("previews on");
    let mut unfurled = match unfurl(&previews.inner, url).await {
        Ok(unfurled) => Some(unfurled),
        Err(err) => {
            state.metrics.link_preview(err.code());
            if let UnfurlError::Picture(reason) = err {
                state.metrics.link_preview_image(reason);
            }
            info!(
                host = host_of(url),
                reason = err.code(),
                detail = %err,
                "link preview: no card"
            );
            debug!(url = %url, error = ?err, "link preview fetch failed");
            None
        }
    };
    // A direct picture link is its picture: without it there is nothing to
    // show, and the row is a failed fetch, tried again like any other.
    let picture = unfurled
        .as_ref()
        .is_some_and(|u| u.kind == PreviewKind::Image);
    let id = Uuid::new_v4();
    // An image that cannot be fetched or stored costs the card its image,
    // never its text.
    let image = match unfurled.as_mut().and_then(|u| u.image.take()) {
        None => None,
        Some(Err(reason)) => {
            state.metrics.link_preview_image(reason);
            info!(
                host = host_of(url),
                reason, "link preview: card without its image"
            );
            None
        }
        Some(Ok(image)) => match store_image(state, author_id, id, &image).await {
            Ok(stored) => {
                state.metrics.link_preview_image("stored");
                Some(stored)
            }
            Err(ApiError::QuotaExceeded) => {
                state.metrics.link_preview_image("quota");
                if picture {
                    state.metrics.link_preview("quota");
                    info!(
                        host = host_of(url),
                        reason = "quota",
                        "link preview: no card, the author's upload quota is used up"
                    );
                    unfurled = None;
                } else {
                    info!(
                        host = host_of(url),
                        "link preview: card without its image, the author's upload quota is used up"
                    );
                }
                None
            }
            Err(err) => {
                state.metrics.link_preview_image("store_failed");
                if picture {
                    state.metrics.link_preview("store_failed");
                    warn!(
                        host = host_of(url),
                        error = ?err,
                        "link preview image not stored; the picture link stays a link"
                    );
                    unfurled = None;
                } else {
                    warn!(
                        host = host_of(url),
                        error = ?err,
                        "link preview image not stored; the card keeps its text"
                    );
                }
                None
            }
        },
    };
    if unfurled.is_some() {
        state.metrics.link_preview("ok");
    }
    let saved = save(&state.db, id, &hash, url, unfurled.as_ref(), image.as_ref()).await;
    if saved.is_err()
        && let Some(stored) = &image
    {
        discard(state, &stored.key).await;
    }
    saved?;
    Ok(if unfurled.is_some() {
        Some(id)
    } else {
        last_ok
    })
}

struct Unfurled {
    kind: PreviewKind,
    meta: html::Meta,
    youtube_id: Option<String>,
    /// `None` when the page names no image; the error is a fixed reason.
    /// A direct picture link's picture is always `Ok`.
    image: Option<Result<Image, &'static str>>,
}

struct Image {
    bytes: Vec<u8>,
    content_type: &'static str,
    width: u32,
    height: u32,
    /// More than one frame (GIF, animated WebP).
    animated: bool,
}

/// A stored image: its object key, size and whether it moves.
struct Stored {
    key: String,
    width: u32,
    height: u32,
    animated: bool,
}

#[derive(Debug)]
enum UnfurlError {
    Fetch(FetchError),
    Empty,
    /// A direct picture link whose bytes are no picture we show, with the
    /// fixed reason ([`picture`]).
    Picture(&'static str),
}

impl UnfurlError {
    /// The fixed reason for logs and the metric label.
    fn code(&self) -> &'static str {
        match self {
            Self::Fetch(err) => err.code(),
            Self::Empty => "no_metadata",
            Self::Picture(reason) => reason,
        }
    }
}

impl std::fmt::Display for UnfurlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // `Status(403)`, `Refused("address")`, the client's error text.
            Self::Fetch(err) => write!(f, "{err}"),
            Self::Empty => f.write_str("no title, description or image"),
            Self::Picture(reason) => write!(f, "picture: {reason}"),
        }
    }
}

impl From<FetchError> for UnfurlError {
    fn from(err: FetchError) -> Self {
        Self::Fetch(err)
    }
}

async fn unfurl(previews: &Inner, url: &Url) -> Result<Unfurled, UnfurlError> {
    let policy = &previews.fetcher;
    let (meta, youtube_id) = match youtube_id(url) {
        Some(id) => (youtube(previews, &id).await, Some(id)),
        None => {
            let fetched = policy.get(url, Kind::Link).await?;
            match net::class(&fetched.content_type) {
                Some(Class::Image) => {
                    let image = picture(fetched.body).map_err(UnfurlError::Picture)?;
                    return Ok(Unfurled {
                        kind: PreviewKind::Image,
                        meta: html::Meta::default(),
                        youtube_id: None,
                        image: Some(Ok(image)),
                    });
                }
                Some(Class::Page) => {
                    let text = html::decode(&fetched.body, fetched.charset.as_deref());
                    (html::parse(&text, &fetched.url), None)
                }
                // Nothing of the file was read: the card names the file of
                // the message's own link, and the viewer's player loads it.
                Some(class @ (Class::Video | Class::Audio)) => {
                    return Ok(Unfurled {
                        kind: if class == Class::Video {
                            PreviewKind::Video
                        } else {
                            PreviewKind::Audio
                        },
                        meta: html::Meta {
                            title: file_name(url),
                            ..html::Meta::default()
                        },
                        youtube_id: None,
                        image: None,
                    });
                }
                None => return Err(FetchError::ContentType.into()),
            }
        }
    };
    if meta.is_empty() {
        return Err(UnfurlError::Empty);
    }
    let image = match &meta.image {
        Some(image_url) => Some(fetch_image(policy, image_url).await),
        None => None,
    };
    Ok(Unfurled {
        kind: PreviewKind::Page,
        meta,
        youtube_id,
        image,
    })
}

/// A raster image whose header proves a sane size (no SVG, no pixel bombs),
/// or why not.
async fn fetch_image(policy: &Fetcher, url: &Url) -> Result<Image, &'static str> {
    let fetched = policy
        .get(url, Kind::Image)
        .await
        .map_err(|err| err.code())?;
    let content_type = crate::avatars::sniff(&fetched.body).ok_or("not_an_image")?;
    let (width, height) = crate::image_size::dimensions(&fetched.body).ok_or("not_an_image")?;
    if width > IMAGE_MAX_EDGE || height > IMAGE_MAX_EDGE {
        return Err("dimensions");
    }
    Ok(Image {
        bytes: fetched.body,
        content_type,
        width,
        height,
        animated: false,
    })
}

/// The last non-empty path segment of a link, percent-decoded (invalid
/// UTF-8 replaced), control characters dropped, cut at
/// [`html::TITLE_MAX`] characters and trimmed; `None` when nothing is left.
fn file_name(url: &Url) -> Option<String> {
    let segment = url.path_segments()?.rev().find(|s| !s.is_empty())?;
    let raw = segment.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (raw[at], raw.get(at + 1), raw.get(at + 2)) {
            (b'%', Some(&high), Some(&low)) if hex(high).is_some() && hex(low).is_some() => {
                bytes.push((hex(high)? * 16 + hex(low)?) as u8);
                at += 3;
            }
            (byte, _, _) => {
                bytes.push(byte);
                at += 1;
            }
        }
    }
    let name: String = String::from_utf8_lossy(&bytes)
        .chars()
        .filter(|c| !c.is_control())
        .take(html::TITLE_MAX)
        .collect();
    // A name of blanks alone (`%20`) would be a title nobody can read or click.
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// The type the bytes prove: PNG, JPEG, WebP or GIF. Never the response
/// header, never SVG (it can carry script).
fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    crate::avatars::sniff(bytes).or_else(|| {
        (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")).then_some("image/gif")
    })
}

/// A direct link's picture, stored whole: the type from its bytes, its
/// size as shown (EXIF turn applied, a GIF's canvas), both edges at most
/// [`IMAGE_MAX_EDGE`], and whether it has more than one frame.
fn picture(bytes: Vec<u8>) -> Result<Image, &'static str> {
    use crate::attachments::metadata;
    let content_type = picture_type(&bytes).ok_or("not_an_image")?;
    let (width, height) = metadata::display_size(content_type, &bytes).ok_or("not_an_image")?;
    if width == 0 || height == 0 {
        return Err("not_an_image");
    }
    if width > IMAGE_MAX_EDGE || height > IMAGE_MAX_EDGE {
        return Err("dimensions");
    }
    let animated = metadata::animated(content_type, &bytes);
    Ok(Image {
        bytes,
        content_type,
        width,
        height,
        animated,
    })
}

/// The video id of a YouTube watch, short, live, embed or `youtu.be` link.
pub fn youtube_id(url: &Url) -> Option<String> {
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let mut path = url.path_segments()?;
    let id = match host {
        "youtu.be" => path.next()?.to_owned(),
        "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
            match path.next()? {
                "watch" => url
                    .query_pairs()
                    .find(|(key, _)| key == "v")
                    .map(|(_, v)| v.into_owned())?,
                "shorts" | "live" | "embed" => path.next()?.to_owned(),
                _ => return None,
            }
        }
        _ => return None,
    };
    (id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    .then_some(id)
}

#[derive(Deserialize)]
struct OEmbed {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    author_name: Option<String>,
}

/// YouTube's oEmbed answer, which every region gets without a consent page,
/// and its standard thumbnail. Without oEmbed the thumbnail alone.
async fn youtube(previews: &Inner, id: &str) -> html::Meta {
    let (oembed, thumbnails) = &previews.youtube;
    let Ok(mut oembed) = Url::parse(oembed) else {
        return html::Meta::default();
    };
    oembed
        .query_pairs_mut()
        .append_pair("format", "json")
        .append_pair("url", &format!("https://www.youtube.com/watch?v={id}"));
    let data = match previews.fetcher.get(&oembed, Kind::Json).await {
        Ok(fetched) => serde_json::from_slice::<OEmbed>(&fetched.body).ok(),
        Err(err) => {
            debug!(error = ?err, "youtube oembed failed");
            None
        }
    };
    let (title, author) = data.map_or((None, None), |d| (d.title, d.author_name));
    html::Meta {
        title: html::clean(title, html::TITLE_MAX),
        description: html::clean(author, html::SITE_NAME_MAX),
        site_name: Some("YouTube".into()),
        image: Url::parse(&format!("{thumbnails}/vi/{id}/hqdefault.jpg")).ok(),
    }
}

fn object_key(id: Uuid, file: Uuid) -> String {
    format!("previews/{id}/{file}")
}

/// Stores the image with a pending cleanup row that [`save`] withdraws.
/// Its bytes count against the author's daily upload quota, like a file
/// they attached; never refunded, also not when storing fails afterwards.
async fn store_image(
    state: &AppState,
    author_id: Uuid,
    id: Uuid,
    image: &Image,
) -> Result<Stored, ApiError> {
    let mut db = state.db.acquire().await?;
    crate::limits::consume_upload_quota(state, &mut db, author_id, image.bytes.len() as i64)
        .await?;
    drop(db);
    let key = object_key(id, Uuid::new_v4());
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, next_attempt, retain_until) \
         VALUES ($1, now() + $2 * interval '1 second', now() + $2 * interval '1 second')",
    )
    .bind(&key)
    .bind(PENDING_SECS)
    .execute(&state.db)
    .await?;
    state
        .store
        .put(&key, image.content_type, image.bytes.clone())
        .await
        .map_err(|err| ApiError::Internal(format!("object store: {err}")))?;
    Ok(Stored {
        key,
        width: image.width,
        height: image.height,
        animated: image.animated,
    })
}

/// Stores one fetch as a new row and withdraws its image's pending
/// cleanup, in one transaction. Rows are never changed afterwards.
async fn save(
    db: &PgPool,
    id: Uuid,
    hash: &[u8],
    url: &Url,
    unfurled: Option<&Unfurled>,
    image: Option<&Stored>,
) -> Result<(), ApiError> {
    let meta = unfurled.map(|u| &u.meta);
    let mut tx = db.begin().await?;
    sqlx::query(
        "INSERT INTO link_previews \
           (id, url_hash, url, status, kind, title, description, site_name, youtube_id, \
            image_key, image_width, image_height, image_animated, fetched_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, now())",
    )
    .bind(id)
    .bind(hash)
    .bind(url.as_str())
    .bind(if unfurled.is_some() { "ok" } else { "failed" })
    .bind(unfurled.map_or(PreviewKind::Page, |u| u.kind).as_str())
    .bind(meta.and_then(|m| m.title.clone()))
    .bind(meta.and_then(|m| m.description.clone()))
    .bind(meta.and_then(|m| m.site_name.clone()))
    .bind(unfurled.and_then(|u| u.youtube_id.clone()))
    .bind(image.map(|i| i.key.clone()))
    .bind(image.map(|i| i.width as i32))
    .bind(image.map(|i| i.height as i32))
    .bind(image.is_some_and(|i| i.animated))
    .execute(&mut *tx)
    .await?;
    if let Some(stored) = image {
        sqlx::query("DELETE FROM storage_cleanup WHERE object_key = $1 AND attempts = 0")
            .bind(&stored.key)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn queue_delete(db: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, retain_until) VALUES ($1, now()) \
         ON CONFLICT (object_key) DO UPDATE SET next_attempt = now()",
    )
    .bind(key)
    .execute(db)
    .await
    .map(|_| ())
}

/// An image whose row never landed: its pending cleanup row removes it
/// once due; deleting now just saves the wait.
async fn discard(state: &AppState, key: &str) {
    if let Err(err) = state.store.delete(key).await {
        debug!(error = %err, key, "preview image left to cleanup");
    }
}

/// Drops fetches older than [`KEEP_UNUSED_DAYS`] that no message uses:
/// superseded and failed ones, and previews nobody linked again.
pub async fn sweep(db: &PgPool) -> Result<u64, sqlx::Error> {
    let mut tx = db.begin().await?;
    let keys: Vec<Option<String>> = sqlx::query_scalar(
        "DELETE FROM link_previews lp WHERE fetched_at < now() - make_interval(days => $1) \
         AND NOT EXISTS (SELECT 1 FROM message_previews mp WHERE mp.preview_id = lp.id) \
         RETURNING image_key",
    )
    .bind(KEEP_UNUSED_DAYS)
    .fetch_all(&mut *tx)
    .await?;
    for key in keys.iter().flatten() {
        queue_delete(&mut tx, key).await?;
    }
    tx.commit().await?;
    Ok(keys.len() as u64)
}

#[derive(FromRow)]
struct PreviewRow {
    message_id: Uuid,
    url: String,
    title: Option<String>,
    description: Option<String>,
    site_name: Option<String>,
    youtube_id: Option<String>,
    image_key: Option<String>,
    image_width: Option<i32>,
    image_height: Option<i32>,
    kind: String,
    image_animated: bool,
}

impl From<PreviewRow> for LinkPreview {
    fn from(row: PreviewRow) -> Self {
        let image = match (row.image_key, row.image_width, row.image_height) {
            (Some(key), Some(width), Some(height)) => {
                key.strip_prefix("previews/").map(|path| PreviewImage {
                    url: format!("/api/previews/{path}"),
                    width: width as u32,
                    height: height as u32,
                    animated: row.image_animated,
                })
            }
            _ => None,
        };
        Self {
            url: row.url,
            kind: PreviewKind::from_db(&row.kind),
            title: row.title,
            description: row.description,
            site_name: row.site_name,
            image,
            youtube_id: row.youtube_id,
        }
    }
}

const PREVIEWS_SQL: &str = "SELECT mp.message_id, lp.url, lp.title, lp.description, lp.site_name, \
     lp.youtube_id, lp.image_key, lp.image_width, lp.image_height, lp.kind, lp.image_animated \
     FROM message_previews mp JOIN link_previews lp ON lp.id = mp.preview_id \
     WHERE mp.message_id = ANY($1) AND lp.status = 'ok' \
     ORDER BY mp.message_id, mp.position";

/// Previews of a page of messages, one query.
pub async fn for_messages(
    db: impl sqlx::PgExecutor<'_>,
    messages: &mut [crate::messages::Message],
) -> Result<(), ApiError> {
    let ids: Vec<Uuid> = messages.iter().map(|m| m.id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query_as::<_, PreviewRow>(PREVIEWS_SQL)
        .bind(&ids)
        .fetch_all(db)
        .await?;
    let mut by_message: HashMap<Uuid, Vec<LinkPreview>> = HashMap::new();
    for row in rows {
        by_message
            .entry(row.message_id)
            .or_default()
            .push(row.into());
    }
    for message in messages {
        message.previews = by_message.remove(&message.id).unwrap_or_default();
        own_text_only(message);
    }
    Ok(())
}

/// A message read with its author's own text (GEL-21) shows only the
/// previews of links still in that text: the stored ones follow the text
/// everyone else reads.
pub fn own_text_only(message: &mut crate::messages::Message) {
    if !message.own_text {
        return;
    }
    let kept: Vec<String> = urls::preview_urls(&message.content)
        .into_iter()
        .map(String::from)
        .collect();
    message
        .previews
        .retain(|preview| kept.contains(&preview.url));
}

/// `/api/previews/{id}/{file}`: the stored image of a current preview, to
/// any signed-in account (previews show public pages).
async fn image(
    State(state): State<AppState>,
    CurrentUser(_viewer): CurrentUser,
    Path((id, file)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let (Ok(id), Ok(file)) = (Uuid::parse_str(&id), Uuid::parse_str(&file)) else {
        return Err(ApiError::NotFound);
    };
    let key = object_key(id, file);
    let current: Option<String> =
        sqlx::query_scalar("SELECT image_key FROM link_previews WHERE id = $1 AND image_key = $2")
            .bind(id)
            .bind(&key)
            .fetch_optional(&state.db)
            .await?;
    if current.is_none() {
        return Err(ApiError::NotFound);
    }
    let (_, bytes) = match state.store.fetch(&key).await {
        Ok(object) => object,
        Err(StoreError::NotFound) => return Err(ApiError::NotFound),
        Err(err) => return Err(ApiError::Internal(format!("object store: {err}"))),
    };
    // Only what the bytes prove, never the stored header, and no sniffing.
    let content_type = picture_type(&bytes).ok_or(ApiError::NotFound)?;
    let size = if content_type == "image/gif" {
        crate::attachments::sniff::gif_size(&bytes)
    } else {
        crate::image_size::dimensions(&bytes)
    };
    if !size.is_some_and(|(width, height)| width <= IMAGE_MAX_EDGE && height <= IMAGE_MAX_EDGE) {
        return Err(ApiError::NotFound);
    }
    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static(content_type)),
            // Each stored image has its own file name.
            (
                CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=31536000, immutable"),
            ),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ],
        bytes,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::{LinkPreview, PreviewImage, PreviewKind, request_host, youtube_id};
    use axum::http::HeaderMap;
    use axum::http::header::HOST;
    use serde_json::json;
    use url::Url;

    fn preview(url: &str, kind: PreviewKind) -> LinkPreview {
        LinkPreview {
            url: url.into(),
            kind,
            title: None,
            description: None,
            site_name: None,
            image: None,
            youtube_id: None,
        }
    }

    /// Absent `kind` is a page card: rows and clients from before GEL-159
    /// read and write the same bytes as before.
    #[test]
    fn a_page_preview_has_no_kind_on_the_wire() {
        let page = LinkPreview {
            title: Some("A".into()),
            image: Some(PreviewImage {
                url: "/api/previews/x/y".into(),
                width: 10,
                height: 5,
                animated: false,
            }),
            ..preview("https://a.example/", PreviewKind::Page)
        };
        assert_eq!(
            serde_json::to_value(&page).unwrap(),
            json!({
                "url": "https://a.example/",
                "title": "A",
                "image": {"url": "/api/previews/x/y", "width": 10, "height": 5}
            })
        );
        let read: LinkPreview =
            serde_json::from_value(json!({"url": "https://a.example/"})).unwrap();
        assert_eq!(read.kind, PreviewKind::Page);
    }

    #[test]
    fn a_picture_preview_says_its_kind_and_whether_it_moves() {
        let gif = LinkPreview {
            image: Some(PreviewImage {
                url: "/api/previews/x/y".into(),
                width: 640,
                height: 360,
                animated: true,
            }),
            ..preview("https://a.example/k.gif", PreviewKind::Image)
        };
        assert_eq!(
            serde_json::to_value(&gif).unwrap(),
            json!({
                "url": "https://a.example/k.gif",
                "kind": "image",
                "image": {"url": "/api/previews/x/y", "width": 640, "height": 360, "animated": true}
            })
        );
        for (kind, text) in [(PreviewKind::Video, "video"), (PreviewKind::Audio, "audio")] {
            assert_eq!(
                serde_json::to_value(preview("https://a.example/m", kind)).unwrap()["kind"],
                text
            );
            assert_eq!(kind.as_str(), text);
        }
    }

    /// A phone photo turned by EXIF (orientation 6) is shown upright, so
    /// its box must have the turned size; SVG is never a picture.
    #[test]
    fn a_turned_photo_reports_the_size_as_shown() {
        let mut bytes = vec![0xFF, 0xD8];
        bytes.extend_from_slice(&[0xFF, 0xE1, 0x00, 0x22, 0x45, 0x78, 0x69, 0x66, 0x00, 0x00]);
        bytes.extend_from_slice(&[
            0x4D, 0x4D, 0x00, 0x2A, 0x00, 0x00, 0x00, 0x08, 0x00, 0x01, 0x01, 0x12, 0x00, 0x03,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ]);
        bytes.extend_from_slice(&crate::image_size::fixtures::jpeg(800, 600)[2..]);
        // The EXIF reader walks the segments up to the end marker.
        bytes.extend_from_slice(&[0xFF, 0xD9]);
        let shown = super::picture(bytes).unwrap();
        assert_eq!(shown.content_type, "image/jpeg");
        assert_eq!((shown.width, shown.height), (600, 800));
        assert!(!shown.animated);
        assert_eq!(
            super::picture(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec()).err(),
            Some("not_an_image")
        );
    }

    #[test]
    fn the_file_name_of_a_media_link() {
        let name = |url: &str| super::file_name(&Url::parse(url).unwrap());
        assert_eq!(
            name("https://a.example/media/Mein%20Clip%20%C3%BC.mp4?x=1#t").as_deref(),
            Some("Mein Clip ü.mp4")
        );
        assert_eq!(name("https://a.example/"), None);
        assert_eq!(name("https://a.example/%20"), None);
        assert_eq!(name("https://a.example/a/b/").as_deref(), Some("b"));
        assert_eq!(
            name("https://a.example/%0Aclip.webm").as_deref(),
            Some("clip.webm")
        );
    }

    #[test]
    fn request_host_drops_the_port() {
        let host = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(HOST, value.parse().unwrap());
            request_host(&headers)
        };
        assert_eq!(host("Chat.Example:8443").as_deref(), Some("chat.example"));
        assert_eq!(host("chat.example").as_deref(), Some("chat.example"));
        assert_eq!(host("[::1]:80").as_deref(), Some("::1"));
        assert_eq!(request_host(&HeaderMap::new()), None);
    }

    #[test]
    fn finds_youtube_video_ids() {
        for url in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42",
            "https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abc",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/live/dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
        ] {
            assert_eq!(
                youtube_id(&Url::parse(url).unwrap()).as_deref(),
                Some("dQw4w9WgXcQ"),
                "{url}"
            );
        }
        for url in [
            "https://www.youtube.com/",
            "https://www.youtube.com/watch?v=short",
            "https://www.youtube.com/channel/UCabcdefghijk",
            "https://notyoutube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ/../x\"",
        ] {
            assert_eq!(youtube_id(&Url::parse(url).unwrap()), None, "{url}");
        }
    }
}
