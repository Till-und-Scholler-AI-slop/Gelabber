//! Presign upload, metadata, and authenticated download (issue #7).
//!
//! The client asks for a presigned PUT, writes the bytes to MinIO itself,
//! then posts a message with `attachment_ids`. Downloads go through this
//! module so there is no public object URL without a membership check.
//! With `ATTACHMENT_DELIVERY=proxy` (#348) the upload link points at this
//! module instead of MinIO, and downloads stream through it as well, so
//! browsers only ever talk to the app's own origin.

pub mod cleanup;
pub mod media;
pub mod metadata;
pub mod quota;
pub mod sniff;
pub mod validate;
pub mod voice;

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, SystemTime};

use axum::Router;
use axum::body::Body as RawBody;
use axum::extract::{Query, State};
use axum::http::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE,
    CONTENT_SECURITY_POLICY, CONTENT_TYPE, RANGE, VARY, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Redirect, Response};
use axum::routing::{get, post, put};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use tracing::info;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::csrf::CSRF_HEADER;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::limits;
use crate::messages::{self, Message};
use crate::path::Id;
use crate::state::AppState;
use crate::storage::{self, ObjectBody, ObjectStore, PUT_TTL, StoreError, StoredObject};

use self::validate::{is_inline, is_text};
use self::voice::{Voice, VoiceBody, VoiceColumns};

/// How long an upload may wait for its message. Up to ten files go up one
/// after another, so the first one must outlive the whole set on a slow
/// line, not just its own ten-minute upload link (`PUT_TTL`). The link
/// expires first; expiry cleanup and its grace for unfinished uploads run
/// from this later deadline.
pub const PENDING_TTL: std::time::Duration = std::time::Duration::from_secs(3600);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/channels/{id}/attachments", post(presign))
        .route("/api/attachments/{id}", get(download))
        .route("/api/attachments/{id}/upload", put(upload))
        .route("/api/servers/{id}/attachments", get(shared_in_server))
        .merge(quota::router())
}

/// What the server overview's "Geteilt" asks for when it does not say.
const SHARED_DEFAULT: i64 = 12;
const SHARED_MAX: i64 = 50;

/// One file sent in a server's text channel (GEL-69): the file and the
/// message that carries it, so the overview can name who sent it, where,
/// and open the chat at it.
#[derive(Debug, Serialize)]
pub struct SharedFile {
    #[serde(flatten)]
    pub attachment: Attachment,
    pub message_id: Uuid,
    pub channel_id: Uuid,
    pub author: messages::Author,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, FromRow)]
struct SharedRow {
    #[sqlx(flatten)]
    file: AttachmentRow,
    channel_id: Uuid,
    author_id: Uuid,
    author_name: String,
    author_avatar_url: Option<String>,
    author_deleted: bool,
    sent_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Deserialize)]
struct SharedParams {
    limit: Option<i64>,
}

/// The newest files of the server's text channels and voice channel chats
/// (GEL-512) the user may read, newest message first; a message's own
/// files in the order they were sent. Only what each channel's history
/// already shows: no DM, no limited channel the user cannot see, no
/// sender-only message of someone else.
async fn shared_in_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    crate::path::Id(server_id): crate::path::Id,
    Query(params): Query<SharedParams>,
) -> Result<Json<Vec<SharedFile>>, ApiError> {
    let member = crate::servers::membership::load(&state.db, server_id, user.id).await?;
    let limit = match params.limit {
        None => SHARED_DEFAULT,
        Some(n) if (1..=SHARED_MAX).contains(&n) => n,
        Some(_) => {
            return Err(ApiError::Validation(FieldErrors::from([(
                "limit", "invalid",
            )])));
        }
    };
    let rows = sqlx::query_as::<_, SharedRow>(
        // Each channel's messages with the newest sent files, read from
        // `attachments_sent_by_channel_idx`, then all files of those
        // messages: the work grows with the channels and `limit`, not
        // with every file the server has.
        "SELECT a.id, a.message_id, a.filename, a.content_type, a.size_bytes, a.width, \
                a.height, a.placeholder, a.placeholder_version, a.animated, a.thumb_type, \
                a.description, a.spoiler, a.duration_ms, a.waveform, c.id AS channel_id, m.author_id, u.name AS author_name, \
                u.avatar_url AS author_avatar_url, \
                u.deleted_at IS NOT NULL AS author_deleted, m.created_at AS sent_at \
         FROM channels c \
         CROSS JOIN LATERAL ( \
             SELECT DISTINCT recent.message_id FROM ( \
                 SELECT a.message_id \
                 FROM attachments a \
                 JOIN messages m ON m.id = a.message_id \
                 WHERE a.channel_id = c.id AND a.message_id IS NOT NULL \
                   AND (NOT m.sender_only OR m.author_id = $2) \
                   AND ($4::timestamptz IS NULL OR m.created_at >= $4) \
                 ORDER BY a.created_at DESC, a.id DESC \
                 LIMIT $3 \
             ) recent \
         ) picked \
         JOIN messages m ON m.id = picked.message_id AND m.channel_id = c.id \
         JOIN attachments a ON a.message_id = m.id \
         JOIN users u ON u.id = m.author_id \
         WHERE c.server_id = $1 AND c.kind IN ('text', 'voice') \
           AND channel_visible_to(c.id, $2) \
         ORDER BY m.created_at DESC, m.id DESC, a.created_at, a.id \
         LIMIT $3",
    )
    .bind(server_id)
    .bind(user.id)
    .bind(limit)
    // Without `read_history` only files sent since the caller joined
    // (GEL-329).
    .bind(member.history_from())
    .fetch_all(&state.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .filter_map(|row| {
                Some(SharedFile {
                    message_id: row.file.message_id?,
                    channel_id: row.channel_id,
                    author: messages::Author {
                        id: row.author_id,
                        name: row.author_name,
                        avatar_url: row.author_avatar_url,
                        deleted: row.author_deleted,
                    },
                    created_at: row.sent_at,
                    attachment: row.file.into(),
                })
            })
            .collect(),
    ))
}

/// How long a browser may keep an attachment it got through the API: the
/// same 60 minutes a signed MinIO link and its cached copy live
/// (`storage::GET_TTL`, accepted for access revocation).
const PROXIED_CACHE: HeaderValue = HeaderValue::from_static("private, max-age=3600");

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Attachment {
    pub id: Uuid,
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    /// Pictures (#574): the size as shown, known before any byte loads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i32>,
    /// Shown while the picture loads; its form depends on the version
    /// (1: average colour as `#rrggbb`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder_version: Option<i16>,
    /// More than one frame: browsers play it, a thumbnail does not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
    /// `?size=400` and `?size=800` answer with a thumbnail.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub thumbnail: bool,
    /// The picture's alt text (#575), set by the uploader.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Covered until the reader reveals it (GEL-112), set by the uploader.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub spoiler: bool,
    /// A voice message (GEL-309).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<Voice>,
}

/// The attachment columns the JSON is made from.
macro_rules! row_columns {
    () => {
        "id, message_id, filename, content_type, size_bytes, width, height, \
         placeholder, placeholder_version, animated, thumb_type, description, \
         spoiler, duration_ms, waveform"
    };
}

#[derive(Debug, Clone, FromRow)]
struct AttachmentRow {
    id: Uuid,
    message_id: Option<Uuid>,
    filename: String,
    content_type: String,
    size_bytes: i64,
    width: Option<i32>,
    height: Option<i32>,
    placeholder: Option<String>,
    placeholder_version: Option<i16>,
    animated: bool,
    thumb_type: Option<String>,
    description: Option<String>,
    spoiler: bool,
    #[sqlx(flatten)]
    voice: VoiceColumns,
}

impl From<AttachmentRow> for Attachment {
    fn from(row: AttachmentRow) -> Self {
        Self {
            id: row.id,
            filename: row.filename,
            content_type: row.content_type,
            size: row.size_bytes,
            width: row.width,
            height: row.height,
            placeholder: row.placeholder,
            placeholder_version: row.placeholder_version,
            animated: row.animated,
            thumbnail: row.thumb_type.is_some(),
            description: row.description,
            spoiler: row.spoiler,
            voice: row.voice.into(),
        }
    }
}

#[derive(Debug, FromRow)]
#[allow(dead_code)]
struct PendingRow {
    id: Uuid,
    channel_id: Uuid,
    uploader_id: Uuid,
    object_key: String,
    filename: String,
    content_type: String,
    size_bytes: i64,
    message_id: Option<Uuid>,
    /// The scheduled message that holds it (GEL-96); it then does not expire.
    scheduled_id: Option<Uuid>,
    expired: bool,
    /// Set once `check_uploads` has prepared the picture (`media::prepare`).
    stripped_size: Option<i64>,
}

impl PendingRow {
    /// Whether `uploader_id` may send it in `channel_id`: not sent yet, and
    /// either held by the scheduled message `held` that is being sent, or
    /// by none and not expired.
    fn usable(&self, channel_id: Uuid, uploader_id: Uuid, held: Option<Uuid>) -> bool {
        self.channel_id == channel_id
            && self.uploader_id == uploader_id
            && self.message_id.is_none()
            && self.scheduled_id == held
            && (held.is_some() || !self.expired)
    }
}

#[derive(Debug, FromRow)]
#[allow(dead_code)]
struct StoredRow {
    id: Uuid,
    message_id: Option<Uuid>,
    channel_id: Uuid,
    uploader_id: Uuid,
    object_key: String,
    filename: String,
    content_type: String,
    size_bytes: i64,
}

#[derive(FromRow)]
struct UploadRow {
    #[sqlx(flatten)]
    row: StoredRow,
    /// Until the expiry cleanup's grace ends.
    transfer_secs: f64,
}

#[derive(Debug, Deserialize)]
pub struct PresignBody {
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub content_type: String,
    #[serde(default)]
    pub size: i64,
    /// Makes the file a voice message (GEL-309).
    #[serde(default)]
    pub voice: Option<VoiceBody>,
}

#[derive(Debug, Serialize)]
pub struct PresignResponse {
    pub id: Uuid,
    pub upload_url: String,
    pub headers: HashMap<String, String>,
    pub expires_in: u64,
    pub attachment: Attachment,
}

async fn presign(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    request_headers: HeaderMap,
    Body(body): Body<PresignBody>,
) -> Result<(StatusCode, Json<PresignResponse>), ApiError> {
    let access = messages::messaging_channel(&state.db, channel_id, user.id).await?;
    access.require_send_files()?;

    let mut errors = FieldErrors::new();
    let filename = validate::filename(&body.filename, &mut errors);
    let content_type = validate::content_type(&body.content_type, &mut errors);
    let size = validate::size(body.size, state.limits.attachments, &mut errors);
    let voice = body
        .voice
        .as_ref()
        .and_then(|raw| voice::validate(raw, content_type.as_deref(), &mut errors));
    validate::finish(errors)?;
    let filename = filename.expect("validated");
    let content_type = content_type.expect("validated");
    let size = size.expect("validated");

    if let Err(err) = state.store.ensure_ready().await {
        return Err(store_internal(err));
    }

    let id = Uuid::new_v4();
    let object_key = format!("att/{id}");
    let mut signed = state
        .store
        .presign_put(&object_key, &content_type, size)
        .map_err(store_internal)?;
    if state.store.proxies() {
        // The upload goes to `upload` below. A mutation there needs the CSRF
        // header like any other; this request carried a valid one, and the
        // client sends every header listed here (also one that predates
        // proxy delivery).
        signed.url = format!("/api/attachments/{id}/upload");
        if let Some(token) = request_headers
            .get(&CSRF_HEADER)
            .and_then(|value| value.to_str().ok())
        {
            signed
                .headers
                .push(("X-CSRF-Token".to_owned(), token.to_owned()));
        }
    }

    let mut tx = state.db.begin().await?;
    // Parent locks precede the ledger lock. A concurrent parent cascade must
    // not hold the channel while waiting for a quota row owned by this insert.
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE id=$1 FOR KEY SHARE")
        .bind(user.id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::Unauthenticated)?;
    sqlx::query_scalar::<_, Uuid>("SELECT id FROM channels WHERE id=$1 FOR KEY SHARE")
        .bind(channel_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    let quota_day = limits::reserve_upload_quota(&state, &mut tx, user.id, size).await?;
    sqlx::query(
        "INSERT INTO attachments \
         (id, channel_id, uploader_id, object_key, filename, content_type, size_bytes, quota_day, \
          expires_at, voice, duration_ms, waveform) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now() + make_interval(secs => $9), $10, $11, $12)",
    )
    .bind(id)
    .bind(channel_id)
    .bind(user.id)
    .bind(&object_key)
    .bind(&filename)
    .bind(&content_type)
    .bind(size)
    .bind(quota_day)
    .bind(PENDING_TTL.as_secs_f64())
    .bind(voice.is_some())
    .bind(voice.as_ref().map(|voice| voice.duration_ms))
    .bind(voice.as_ref().map(|voice| &voice.waveform))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    info!(
        channel_id = %channel_id,
        attachment_id = %id,
        size,
        content_type = %content_type,
        "attachment presigned"
    );

    let headers = signed.headers.into_iter().collect();
    Ok((
        StatusCode::CREATED,
        Json(PresignResponse {
            id,
            upload_url: signed.url,
            headers,
            expires_in: PUT_TTL.as_secs(),
            attachment: Attachment {
                id,
                filename,
                content_type,
                size,
                width: None,
                height: None,
                placeholder: None,
                placeholder_version: None,
                animated: false,
                thumbnail: false,
                description: None,
                spoiler: false,
                voice,
            },
        }),
    ))
}

#[derive(Debug, Default, Deserialize)]
struct DownloadParams {
    /// `?download=1`: the file to save, not to show (see `ObjectStore::download`).
    #[serde(default)]
    download: Option<String>,
    /// `?size=400|800`: a picture's thumbnail with that long edge (#574).
    /// Until the media worker has made it, the original, not to be cached.
    #[serde(default)]
    size: Option<String>,
}

#[derive(Debug, FromRow)]
struct DownloadRow {
    #[sqlx(flatten)]
    row: StoredRow,
    thumb_type: Option<String>,
}

async fn download(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(attachment_id): Id,
    Query(params): Query<DownloadParams>,
    request_headers: HeaderMap,
) -> Result<Response, ApiError> {
    // Before the lookup: a stranger gets the same answer for any id.
    let edge = match params.size.as_deref() {
        None => None,
        Some("400") => Some(400),
        Some("800") => Some(800),
        Some(_) => {
            return Err(ApiError::Validation(FieldErrors::from([(
                "size", "invalid",
            )])));
        }
    };
    let DownloadRow { row, thumb_type } = sqlx::query_as::<_, DownloadRow>(
        "SELECT id, message_id, channel_id, uploader_id, object_key, \
                filename, content_type, size_bytes, thumb_type \
         FROM attachments WHERE id = $1 \
           AND (message_id IS NOT NULL OR scheduled_id IS NOT NULL OR expires_at > now())",
    )
    .bind(attachment_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;

    // Pending (not yet on a message): only the uploader. Bound: any member
    // of the text channel. Foreign / unknown stays `404`.
    if row.message_id.is_none() && row.uploader_id != user.id {
        return Err(ApiError::NotFound);
    }
    let access = messages::messaging_channel(&state.db, row.channel_id, user.id).await?;
    // A file of a message from before the caller joined, without
    // `read_history` (GEL-329), is not there for them.
    if let (Some(from), Some(message_id)) = (access.history_from(), row.message_id) {
        let older: bool = sqlx::query_scalar("SELECT created_at < $2 FROM messages WHERE id = $1")
            .bind(message_id)
            .bind(from)
            .fetch_optional(&state.db)
            .await?
            .unwrap_or(false);
        if older {
            return Err(ApiError::NotFound);
        }
    }

    // Pictures and media play in the page; everything else is only ever a
    // download, whichever link asked for it.
    let save = params.download.as_deref() == Some("1") || !is_inline(&row.content_type);
    let disposition =
        content_disposition(if save { "attachment" } else { "inline" }, &row.filename);
    // A thumbnail when one was asked for and exists; while the worker has
    // not made it yet, the original, which the browser must not keep under
    // the thumbnail's URL.
    let thumb = match (edge, &thumb_type) {
        (Some(edge), Some(kind)) if !save => {
            Some((media::thumb_key(&row.object_key, edge), kind.as_str()))
        }
        _ => None,
    };
    let interim = edge.is_some() && thumb.is_none() && !save;
    let thumbnail = thumb.is_some();
    let (object_key, served) = match thumb {
        Some((key, kind)) => (key, kind),
        None => (row.object_key.clone(), served_type(&row.content_type)),
    };
    // One clock read: the link's signing window and the redirect's cache
    // time must come from the same window.
    let now = SystemTime::now();
    let range = request_headers
        .get(RANGE)
        .and_then(|value| value.to_str().ok());
    let body = state
        .store
        .serve(
            &object_key,
            served,
            // Always signed, so MinIO never replays one sent with the PUT.
            Some(disposition.as_str()),
            range,
            now,
        )
        .await;
    match body {
        Ok(ObjectBody::Redirect(url)) => {
            let mut response = Redirect::temporary(&url).into_response();
            let headers = response.headers_mut();
            // The answer belongs to this session: after a logout, or for
            // another account in the same browser, it is asked for anew.
            headers.insert(VARY, HeaderValue::from_static("Cookie"));
            if save || interim {
                // A click on "Herunterladen" is rare; check membership anew.
                headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
            } else {
                // The link is the same for the rest of its signing window;
                // the browser may reuse this redirect until then.
                let (_, left) = storage::get_window(now);
                if let Ok(value) = HeaderValue::from_str(&format!("private, max-age={left}")) {
                    headers.insert(CACHE_CONTROL, value);
                }
            }
            Ok(response)
        }
        Ok(ObjectBody::Stream(object)) => {
            Ok(streamed(&disposition, served, save || interim, object))
        }
        Err(StoreError::NotFound) => Err(ApiError::NotFound),
        Err(StoreError::RangeNotSatisfiable) => {
            let mut response = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            // The original's length; a thumbnail's is not in the row.
            if !thumbnail
                && let Ok(value) = HeaderValue::from_str(&format!("bytes */{}", row.size_bytes))
            {
                response.headers_mut().insert(CONTENT_RANGE, value);
            }
            Ok(response)
        }
        Err(err) => Err(store_internal(err)),
    }
}

/// The bytes through the API (proxy delivery, memory store), with the
/// headers MinIO would have answered a signed link with, and `sandbox` on
/// top: the file now comes from the app's own origin, so even a document
/// opened on its own must never run as part of the app. The data export's
/// download answers the same way (`account`).
pub(crate) fn streamed(
    disposition: &str,
    content_type: &str,
    save: bool,
    object: StoredObject,
) -> Response {
    let mut headers = HeaderMap::new();
    if let Ok(value) = HeaderValue::from_str(content_type) {
        headers.insert(CONTENT_TYPE, value);
    }
    headers.insert(
        CACHE_CONTROL,
        if save {
            HeaderValue::from_static("private, no-store")
        } else {
            PROXIED_CACHE
        },
    );
    headers.insert(VARY, HeaderValue::from_static("Cookie"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static("sandbox"));
    if let Ok(value) = HeaderValue::from_str(disposition) {
        headers.insert(CONTENT_DISPOSITION, value);
    }
    if object.ranges {
        headers.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    }
    if let Some(length) = object.content_length {
        headers.insert(CONTENT_LENGTH, HeaderValue::from(length));
    }
    let status = match object
        .content_range
        .as_deref()
        .and_then(|range| HeaderValue::from_str(range).ok())
    {
        Some(range) => {
            headers.insert(CONTENT_RANGE, range);
            StatusCode::PARTIAL_CONTENT
        }
        None => StatusCode::OK,
    };
    (status, headers, object.body).into_response()
}

/// Proxy delivery: the browser's PUT of a presigned upload (#348). The
/// same rules as MinIO's signed link: only the uploader, only before the
/// link expires and the file is bound, the signed type and exactly the
/// signed size. The upload may replace bytes put earlier, as a second PUT
/// to the link could; `check_uploads` reads them at bind time.
async fn upload(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(attachment_id): Id,
    request_headers: HeaderMap,
    body: RawBody,
) -> Result<StatusCode, ApiError> {
    if !state.store.proxies() {
        return Err(ApiError::NotFound);
    }
    let UploadRow { row, transfer_secs } = sqlx::query_as::<_, UploadRow>(
        "SELECT id, message_id, channel_id, uploader_id, object_key, \
                filename, content_type, size_bytes, \
                EXTRACT(EPOCH FROM expires_at + interval '14 minutes' - now())::float8 \
                  AS transfer_secs \
         FROM attachments \
         WHERE id = $1 AND uploader_id = $2 AND message_id IS NULL AND scheduled_id IS NULL \
           AND expires_at > now() AND created_at > now() - make_interval(secs => $3)",
    )
    .bind(attachment_id)
    .bind(user.id)
    .bind(PUT_TTL.as_secs_f64())
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    messages::messaging_channel(&state.db, row.channel_id, user.id)
        .await?
        .require_send_files()?;

    let declared_type = request_headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !declared_type.trim().eq_ignore_ascii_case(&row.content_type) {
        return Err(ApiError::Validation(FieldErrors::from([(
            "content_type",
            "invalid",
        )])));
    }
    let declared_size = request_headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<i64>().ok());
    if declared_size != Some(row.size_bytes) {
        return Err(ApiError::Validation(FieldErrors::from([(
            "size", "invalid",
        )])));
    }

    match state
        .store
        .upload(
            &row.object_key,
            &row.content_type,
            row.size_bytes as u64,
            body,
            // A minute inside the expiry cleanup's 15-minute grace, so an
            // upload never lands as its row is refunded and forgotten.
            Duration::from_secs_f64(transfer_secs.max(0.0)),
        )
        .await
    {
        Ok(()) => {}
        // The link has expired meanwhile, as a new attempt would find.
        Err(StoreError::TimedOut) => return Err(ApiError::NotFound),
        Err(StoreError::SizeMismatch) => {
            return Err(ApiError::Validation(FieldErrors::from([(
                "size", "invalid",
            )])));
        }
        Err(err) => return Err(store_internal(err)),
    }
    info!(
        channel_id = %row.channel_id,
        attachment_id = %row.id,
        size = row.size_bytes,
        "attachment uploaded through the api"
    );
    Ok(StatusCode::NO_CONTENT)
}

/// The type a file is served with: the checked type from the database, and
/// any text as plain text, so a renamed `.html` can never render as a page.
/// No charset: text may be in any encoding (see `sniff`).
fn served_type(content_type: &str) -> &str {
    if is_text(content_type) {
        "text/plain"
    } else {
        content_type
    }
}

/// `Content-Disposition` with an ASCII `filename` every browser reads and,
/// for any other name, the exact one as RFC 6266 `filename*`. Quotes,
/// backslashes and control characters never reach the header.
fn content_disposition(kind: &str, filename: &str) -> String {
    let ascii: String = filename
        .chars()
        .map(|c| {
            if c == '"' || c == '\\' || c.is_control() || !c.is_ascii() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut value = format!("{kind}; filename=\"{ascii}\"");
    if !filename.is_ascii() {
        value.push_str("; filename*=UTF-8''");
        for byte in filename.bytes() {
            if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
                value.push(byte as char);
            } else {
                value.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    value
}

/// Load attachments for a page of messages (one query).
pub async fn for_messages(db: &PgPool, messages: &mut [Message]) -> Result<(), ApiError> {
    let ids: Vec<Uuid> = messages.iter().map(|m| m.id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query_as::<_, AttachmentRow>(concat!(
        "SELECT ",
        row_columns!(),
        " FROM attachments WHERE message_id = ANY($1) ORDER BY created_at, id"
    ))
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let mut by_message: HashMap<Uuid, Vec<Attachment>> = HashMap::new();
    for row in rows {
        if let Some(message_id) = row.message_id {
            by_message.entry(message_id).or_default().push(row.into());
        }
    }
    for message in messages {
        message.attachments = by_message.remove(&message.id).unwrap_or_default();
        message.own_descriptions();
    }
    Ok(())
}

pub async fn for_message(
    db: impl sqlx::PgExecutor<'_>,
    message_id: Uuid,
) -> Result<Vec<Attachment>, ApiError> {
    let rows = sqlx::query_as::<_, AttachmentRow>(concat!(
        "SELECT ",
        row_columns!(),
        " FROM attachments WHERE message_id = $1 ORDER BY created_at, id"
    ))
    .bind(message_id)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Attachment::from).collect())
}

/// One field per position in `attachment_ids`, so the client can name the
/// file a check rejected (issue #255).
const AT: [&str; validate::ATTACHMENTS_MAX] = [
    "attachment_ids.0",
    "attachment_ids.1",
    "attachment_ids.2",
    "attachment_ids.3",
    "attachment_ids.4",
    "attachment_ids.5",
    "attachment_ids.6",
    "attachment_ids.7",
    "attachment_ids.8",
    "attachment_ids.9",
];

pub(super) fn invalid() -> ApiError {
    ApiError::Validation(FieldErrors::from([("attachment_ids", "invalid")]))
}

/// The store side of binding, asked before the message transaction takes
/// the channel lock: each object exists with its declared size, its
/// first bytes are the declared type, a picture shows a readable size
/// within the pixel bounds, and all of them fit one message.
/// All objects are asked at once; a slow store holds this request only,
/// never the channel. The database conditions are checked again under the
/// lock in `bind_to_message`.
///
/// The upload link stays valid until its expiry, so the uploader could
/// still replace the bytes with others of the same signed length after
/// this check. The served type (always the checked type, text as plain
/// text), `nosniff` and the download link's signed `identity` coding stop
/// swapped bytes from running as another type, but not e.g. an image too
/// large to decode: this check catches mistakes, not a determined uploader.
///
/// `held` is the scheduled message being sent, which holds the files.
pub async fn check_uploads(
    db: &PgPool,
    store: &ObjectStore,
    limits: validate::AttachmentLimits,
    channel_id: Uuid,
    uploader_id: Uuid,
    ids: &[Uuid],
    held: Option<Uuid>,
) -> Result<(), ApiError> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query_as::<_, PendingRow>(
        "SELECT id, channel_id, uploader_id, object_key, filename, \
                content_type, size_bytes, message_id, scheduled_id, \
                expires_at <= now() AS expired, stripped_size \
         FROM attachments WHERE id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let mut ordered = Vec::with_capacity(ids.len());
    let mut total: i64 = 0;
    for id in ids {
        let row = rows.iter().find(|row| row.id == *id).ok_or_else(invalid)?;
        if !row.usable(channel_id, uploader_id, held) {
            return Err(invalid());
        }
        total += row.size_bytes;
        ordered.push(row);
    }
    if total > limits.message() {
        return Err(ApiError::Validation(FieldErrors::from([(
            "attachment_ids",
            "too_large",
        )])));
    }
    let checks = ordered.iter().enumerate().map(|(index, row)| async move {
        let meta = match store.head(&row.object_key).await {
            Ok(meta) => meta,
            Err(StoreError::NotFound) => return Err(invalid()),
            Err(err) => return Err(store_internal(err)),
        };
        // The upload as declared, or what `prepare` wrote over it (it
        // records the stripped size before it overwrites the object).
        let original = meta.size == row.size_bytes;
        if !original && row.stripped_size != Some(meta.size) {
            // The caller quarantines objects of the wrong size.
            return Err(ApiError::Validation(FieldErrors::from([(
                "size", "invalid",
            )])));
        }
        // The declared type must be what the bytes are. A mismatch stays
        // unbound and goes with the expiry cleanup.
        let head = match store
            .prefix(&row.object_key, sniff::prefix_len(&row.content_type))
            .await
        {
            Ok(head) => head,
            Err(StoreError::NotFound) => return Err(invalid()),
            Err(err) => return Err(store_internal(err)),
        };
        if !sniff::matches(&row.content_type, &head) {
            return Err(ApiError::Validation(FieldErrors::from([(
                AT[index], "mismatch",
            )])));
        }
        let refuse = |code| ApiError::Validation(FieldErrors::from([(AT[index], code)]));
        if sniff::too_many_pixels(&row.content_type, &head) {
            return Err(refuse("too_long"));
        }
        // Not prepared yet, or maybe not to the end (a send cancelled or
        // failed while it ran): the object may still be the original.
        // Stripping a clean file again changes nothing. `prepare` checks
        // the pixel bounds again on the whole file and refuses a picture
        // whose size it cannot read; it writes nothing when it refuses, so
        // a later send is refused again.
        if metadata::strips(&row.content_type) && (row.stripped_size.is_none() || original) {
            let prepared = media::prepare(
                db,
                store,
                row.id,
                &row.object_key,
                &row.content_type,
                row.size_bytes,
            )
            .await?;
            match prepared {
                media::Prepared::Ready => {}
                media::Prepared::TooManyPixels => return Err(refuse("too_long")),
                media::Prepared::Unreadable => return Err(refuse("mismatch")),
            }
        }
        Ok(())
    });
    // The first failing file in the order the client sent them.
    for result in futures_util::future::join_all(checks).await {
        result?;
    }
    Ok(())
}

/// Bind pending uploads to a new message, under the channel lock. Each id
/// must still belong to this channel and uploader, be unbound and not
/// expired, or be held by the scheduled message `held` that this one sends.
/// `check_uploads` has already asked the store.
pub async fn bind_to_message(
    tx: &mut Transaction<'_, Postgres>,
    message_id: Uuid,
    channel_id: Uuid,
    uploader_id: Uuid,
    ids: &[Uuid],
    held: Option<Uuid>,
) -> Result<Vec<Attachment>, ApiError> {
    let mut bound = Vec::with_capacity(ids.len());
    for id in ids {
        let row = sqlx::query_as::<_, PendingRow>(
            "SELECT id, channel_id, uploader_id, object_key, filename, \
                    content_type, size_bytes, message_id, scheduled_id, \
                    expires_at <= now() AS expired, stripped_size \
             FROM attachments WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(invalid)?;
        if !row.usable(channel_id, uploader_id, held) {
            return Err(invalid());
        }
        // The quota triggers account the size as reserved (the upload's);
        // from now on the file is the one without metadata.
        let updated = sqlx::query_as::<_, AttachmentRow>(concat!(
            "UPDATE attachments SET message_id = $2, scheduled_id = NULL, \
                 quota_state='consumed', \
                 size_bytes = COALESCE(stripped_size, size_bytes) \
             WHERE id = $1 AND message_id IS NULL \
               AND (scheduled_id IS NOT NULL OR expires_at > clock_timestamp()) \
             RETURNING ",
            row_columns!()
        ))
        .bind(id)
        .bind(message_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(invalid)?;
        bound.push(updated.into());
    }
    Ok(bound)
}

/// Gives `message_id`, a forward by `uploader_id` in `channel_id` (GEL-151),
/// the attachments of `source` as everyone reads them: rows of its own that
/// name the same stored files. Nothing is uploaded and no quota used. The
/// source's rows stay locked until the commit, so their files cannot be
/// cleaned up before the copies are there (`cleanup::release_shared`).
pub async fn share(
    tx: &mut Transaction<'_, Postgres>,
    source: Uuid,
    message_id: Uuid,
    channel_id: Uuid,
    uploader_id: Uuid,
) -> Result<Vec<Attachment>, ApiError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM attachments WHERE message_id = $1 ORDER BY id FOR UPDATE",
    )
    .bind(source)
    .fetch_all(&mut **tx)
    .await?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query("UPDATE attachments SET shared = true WHERE id = ANY($1) AND NOT shared")
        .bind(&ids)
        .execute(&mut **tx)
        .await?;
    // `created_at` keeps the files' order; `expires_at` is how long the
    // upload link could still write to the stored file.
    sqlx::query(
        "INSERT INTO attachments \
             (message_id, channel_id, uploader_id, object_key, filename, content_type, size_bytes, \
              quota_state, shared, created_at, expires_at, width, height, placeholder, \
              placeholder_version, animated, thumb_type, media_version, description, spoiler, \
              voice, duration_ms, waveform) \
         SELECT $2, $3, $4, object_key, filename, content_type, size_bytes, \
              'unused', true, \
              now() + row_number() OVER (ORDER BY created_at, id) * interval '1 microsecond', \
              expires_at, width, height, placeholder, \
              placeholder_version, animated, thumb_type, media_version, description, spoiler, \
              voice, duration_ms, waveform \
         FROM attachments WHERE id = ANY($1)",
    )
    .bind(&ids)
    .bind(message_id)
    .bind(channel_id)
    .bind(uploader_id)
    .execute(&mut **tx)
    .await?;
    for_message(&mut **tx, message_id).await
}

/// Gives pending uploads to the new scheduled message `scheduled_id`
/// (GEL-96), in its transaction: they stay until it is sent or deleted.
/// They count as used, like those of a sent message. `check_uploads` has
/// already asked the store.
pub async fn hold(
    tx: &mut Transaction<'_, Postgres>,
    scheduled_id: Uuid,
    channel_id: Uuid,
    uploader_id: Uuid,
    ids: &[Uuid],
    texts: &[(Uuid, Option<String>)],
    spoilers: &BTreeMap<Uuid, bool>,
) -> Result<(), ApiError> {
    for id in ids {
        let text = texts
            .iter()
            .find(|(described, _)| described == id)
            .and_then(|(_, text)| text.as_deref());
        let held = sqlx::query(
            "UPDATE attachments SET scheduled_id = $2, quota_state = 'consumed', \
                 description = $5, spoiler = $6 \
             WHERE id = $1 AND channel_id = $3 AND uploader_id = $4 AND message_id IS NULL \
               AND scheduled_id IS NULL AND expires_at > clock_timestamp()",
        )
        .bind(id)
        .bind(scheduled_id)
        .bind(channel_id)
        .bind(uploader_id)
        .bind(text)
        .bind(spoilers.get(id).copied().unwrap_or(false))
        .execute(&mut **tx)
        .await?
        .rows_affected();
        if held == 0 {
            return Err(invalid());
        }
    }
    Ok(())
}

/// The files of scheduled messages, by the message that holds them, with
/// the size they will be sent with.
pub async fn for_scheduled(
    db: &PgPool,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Attachment>>, ApiError> {
    #[derive(FromRow)]
    struct Held {
        scheduled_id: Uuid,
        #[sqlx(flatten)]
        file: AttachmentRow,
    }
    let rows = sqlx::query_as::<_, Held>(
        "SELECT scheduled_id, id, message_id, filename, content_type, \
                COALESCE(stripped_size, size_bytes) AS size_bytes, width, height, \
                placeholder, placeholder_version, animated, thumb_type, description, \
                spoiler, duration_ms, waveform \
         FROM attachments WHERE scheduled_id = ANY($1) ORDER BY created_at, id",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let mut held: HashMap<Uuid, Vec<Attachment>> = HashMap::new();
    for row in rows {
        held.entry(row.scheduled_id)
            .or_default()
            .push(row.file.into());
    }
    Ok(held)
}

/// Sets the alt texts (#575) of pictures of `message_id`, which the caller
/// has checked is the author's. Every id must be a picture of that message,
/// else nothing is written. Returns whether a text changed.
pub async fn describe(
    tx: &mut Transaction<'_, Postgres>,
    message_id: Uuid,
    texts: &[(Uuid, Option<String>)],
) -> Result<bool, ApiError> {
    let mut changed = false;
    for (id, text) in texts {
        let before: Option<Option<String>> = sqlx::query_scalar(
            "SELECT description FROM attachments \
             WHERE id = $1 AND message_id = $2 AND content_type = ANY($3) FOR UPDATE",
        )
        .bind(id)
        .bind(message_id)
        .bind(PICTURE_TYPES)
        .fetch_optional(&mut **tx)
        .await?;
        let Some(before) = before else {
            return Err(ApiError::Validation(FieldErrors::from([(
                "attachment_descriptions",
                "invalid",
            )])));
        };
        if before != *text {
            sqlx::query("UPDATE attachments SET description = $2 WHERE id = $1")
                .bind(id)
                .bind(text)
                .execute(&mut **tx)
                .await?;
            changed = true;
        }
    }
    Ok(changed)
}

/// Marks attachments of `message_id`, which the caller has checked is the
/// author's, as spoilers or not (GEL-112). An id the message does not have is
/// ignored. Returns whether a mark changed.
pub async fn mark_spoilers(
    tx: &mut sqlx::PgConnection,
    message_id: Uuid,
    spoilers: &BTreeMap<Uuid, bool>,
) -> Result<bool, ApiError> {
    if spoilers.is_empty() {
        return Ok(false);
    }
    let (ids, marks): (Vec<Uuid>, Vec<bool>) = spoilers.iter().unzip();
    let changed = sqlx::query(
        "UPDATE attachments a SET spoiler = marked.spoiler \
         FROM unnest($2::uuid[], $3::bool[]) AS marked (id, spoiler) \
         WHERE a.message_id = $1 AND a.id = marked.id AND a.spoiler <> marked.spoiler",
    )
    .bind(message_id)
    .bind(ids)
    .bind(marks)
    .execute(tx)
    .await?
    .rows_affected();
    Ok(changed > 0)
}

/// The types shown as pictures ([`validate::is_image`]): only they take an
/// alt text.
pub(crate) const PICTURE_TYPES: &[&str] = &["image/jpeg", "image/png", "image/gif", "image/webp"];

pub(crate) fn store_internal(err: StoreError) -> ApiError {
    match err {
        StoreError::Unconfigured => ApiError::Internal("object store is not configured".into()),
        other => ApiError::Internal(format!("object store: {other}")),
    }
}

#[cfg(test)]
mod disposition_tests {
    use super::content_disposition;

    #[test]
    fn ascii_names_stay_and_quotes_or_controls_never_reach_the_header() {
        assert_eq!(
            content_disposition("attachment", "pic.png"),
            "attachment; filename=\"pic.png\""
        );
        assert_eq!(
            content_disposition("inline", "a\"b\\c\r\nd.png"),
            "inline; filename=\"a_b_c__d.png\""
        );
    }

    #[test]
    fn other_names_carry_the_exact_name_encoded() {
        assert_eq!(
            content_disposition("attachment", "Bär 1.png"),
            "attachment; filename=\"B_r 1.png\"; filename*=UTF-8''B%C3%A4r%201.png"
        );
    }
}
