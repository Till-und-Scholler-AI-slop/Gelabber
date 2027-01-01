//! Data export (#519): the worker that builds an account's archive.
//!
//! `POST /api/me/export` queues a row in `account_exports` and wakes the
//! worker; it also runs every 5 s. Each pass first deletes archives past
//! their `expires_at` (the `account_export_cleanup` trigger queues the
//! object for `attachments::cleanup`), then builds queued exports one at a
//! time:
//!
//! 1. **Claim** the oldest `pending` row, or a `running` one whose claim ran
//!    out, of an account not under deletion, for 30 minutes. A row claimed
//!    more than [`ATTEMPTS`] times is `failed`.
//! 2. **Build** the ZIP into a temporary file in `std::env::temp_dir()`. The
//!    entries are written in a blocking task that reads the database in
//!    pages of 500 rows and object bytes through `ObjectStore::read`, never
//!    holding a connection across an object store request. Messages and
//!    reactions are written to their entry page by page, so memory does not
//!    grow with the account. The file is deleted whatever happens.
//! 3. **Upload** it to `exports/{user}/{uuid}.zip`, streamed from the file.
//!    A `storage_cleanup` row written first deletes the object again if this
//!    attempt never gets to step 4 (GEL-811).
//! 4. **Finish:** mark it `ready` until now + `API_EXPORT_RETENTION_HOURS`,
//!    but only while the claim is still this one; otherwise the object is
//!    deleted at once. With account mail on, [`Mail::ExportReady`] goes to
//!    the account.
//!
//! A build that fails is tried again a minute later, and is `failed` after
//! its third attempt. An archive that would be larger than
//! `API_EXPORT_MAX_BYTES` is `failed` at once: the person's files are
//! summed before the build, and the file refuses to grow past the limit.
//! The row says which of the two it was ([`Failure`]).
//!
//! The archive holds only what the person wrote or owns (layout in
//! `docs/native/protocol-rest-auth.md`), and of that what the request chose
//! ([`ExportOptions`], GEL-331). `README.txt` says which parts those are:
//!
//! - **account:** `account.json`, `profile/` images (recent avatars in
//!   `profile/recent-avatars/`, GEL-332, and those of their server profiles
//!   in `profile/servers/`, GEL-94), their feedback with the
//!   diagnostics sent along and the replies to it in `feedback.json`,
//!   the official messages the operators sent them in
//!   `operator_messages.json` (GEL-191), and their requests to join a
//!   server in `join_requests.json` (GEL-146, GEL-150), and the events they
//!   planned and are going to in `events.json` (GEL-280);
//! - **messages:** their own messages per channel under `messages/`, with
//!   a file for every group they are a member of (GEL-707), those
//!   not sent yet in `scheduled_messages.json` (GEL-96),
//!   `reactions.json`, `poll_votes.json`, which messages they saved in
//!   `bookmarks.json` (GEL-120), and which they pinned and when they last
//!   opened a pin list in `pins.json` (GEL-673), the forum posts they
//!   follow in `followed_posts.json` (GEL-272), and the DMs they pinned
//!   or closed in their list in `dm_list.json` (GEL-282). A post they opened
//!   is a channel there, with its title. A call they started is a message of
//!   theirs (GEL-322); the calls of others that they missed are in
//!   `missed_calls.json`. What they drew on whiteboards is in
//!   `whiteboard.json` (GEL-284);
//! - **files:** the files they sent or scheduled under `files/` and the images of their
//!   feedback under `feedback/` (#542);
//! - **servers:** the servers they own under `servers/`
//!   ([`crate::servers::export`]).
//!
//! Push endpoints, the password hash, session tokens, other people's
//! messages and the names of operators are never part of it.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::{Body, Bytes};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use serde::ser::{Error as _, SerializeSeq};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use tokio::io::AsyncReadExt;
use tokio::runtime::Handle;
use tracing::{info, warn};
use uuid::Uuid;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use crate::attachments::voice::{Voice, VoiceColumns};
use crate::avatars::{self, ImageKind};
use crate::error::ApiError;
use crate::i18n::{self, Locale, TimeFormat};
use crate::mail::Mail;
use crate::servers::{self, content_warning::ContentWarning, whiteboard};
use crate::state::{AppState, Worker};
use crate::storage::{ObjectStore, StoreError};

/// How often the worker looks for work without being woken.
pub(crate) const TICK: Duration = Duration::from_secs(5);
/// Rows per database page.
const PAGE: i64 = 500;
/// Claims an export gets before it is `failed`.
pub const ATTEMPTS: i32 = 3;
/// How long the upload of one archive may take.
const UPLOAD_DEADLINE: Duration = Duration::from_secs(20 * 60);
/// When the cleanup worker takes an uploaded archive for abandoned: well
/// after the upload's deadline.
const PENDING: Duration = Duration::from_secs(30 * 60);
/// Bytes read from the archive file per chunk of the upload.
const CHUNK: usize = 64 * 1024;

/// The parts of the archive a request chose. One it does not name is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportOptions {
    pub account: bool,
    pub messages: bool,
    pub files: bool,
    pub servers: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            account: true,
            messages: true,
            files: true,
            servers: true,
        }
    }
}

impl ExportOptions {
    pub fn is_empty(self) -> bool {
        !(self.account || self.messages || self.files || self.servers)
    }
}

/// Why an export is `failed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Failure {
    /// The archive would be larger than `API_EXPORT_MAX_BYTES`.
    TooLarge,
    /// Every attempt failed.
    Internal,
}

/// When a ready export stops keeping a new request away: a day after it was
/// requested, or when it expires if that is sooner. In queries on
/// `account_exports`.
macro_rules! can_request_at {
    () => {
        "LEAST(account_exports.requested_at + interval '24 hours', account_exports.expires_at)"
    };
}
pub(super) use can_request_at;

/// The select list that builds an [`ExportView`] from `account_exports`.
macro_rules! export_columns {
    () => {
        concat!(
            "state, requested_at, finished_at, expires_at, size_bytes, options, failure, \
             CASE WHEN state = 'ready' THEN ",
            $crate::account::export::can_request_at!(),
            " END AS can_request_at"
        )
    };
}
pub(super) use export_columns;

/// One account's export as its owner sees it (`GET /api/me/export`).
#[derive(Debug, Clone, Serialize, FromRow)]
pub struct ExportView {
    pub state: String,
    pub requested_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub size_bytes: Option<i64>,
    #[sqlx(json)]
    pub options: ExportOptions,
    /// Why it is `failed`; `null` otherwise, and for a failure from before
    /// v0.22.
    pub failure: Option<Failure>,
    /// While it is `ready`: from when on a new one can be requested.
    pub can_request_at: Option<DateTime<Utc>>,
}

/// Starts the export worker once per process (see the module comment).
pub fn start(state: AppState) {
    let Some(tick) = state.workers.account_export else {
        return;
    };
    if state.export_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        while !state.db.is_closed() {
            let swept = match sweep(&state).await {
                Ok(_) => true,
                Err(err) => {
                    warn!(error = ?err, "export retention sweep failed");
                    false
                }
            };
            // One export at a time; after one, look for the next at once.
            let busy = match run_once(&state).await {
                Ok(worked) => {
                    if swept {
                        state.worker_passes.finished(Worker::AccountExport);
                    }
                    worked
                }
                Err(err) => {
                    warn!(error = ?err, "export pass failed");
                    false
                }
            };
            if !busy {
                let wake = state.account_export.notified();
                let _ = tokio::time::timeout(tick, wake).await;
            }
        }
    });
}

/// Tells this process's export worker that an export was requested.
pub fn wake(state: &AppState) {
    state.account_export.notify_one();
}

/// Deletes the exports past their retention; the trigger queues each
/// archive for deletion. Returns how many went.
pub async fn sweep(state: &AppState) -> Result<u64, ApiError> {
    let removed =
        sqlx::query("DELETE FROM account_exports WHERE state = 'ready' AND expires_at < now()")
            .execute(&state.db)
            .await?
            .rows_affected();
    if removed > 0 {
        info!(removed, "expired data exports removed");
    }
    Ok(removed)
}

/// Claims and builds one queued export. `false` when there was none.
pub async fn run_once(state: &AppState) -> Result<bool, ApiError> {
    let claim = Uuid::new_v4();
    let claimed: Option<(Uuid, i32, sqlx::types::Json<ExportOptions>)> = sqlx::query_as(
        "UPDATE account_exports SET state = 'running', claim = $1, \
                claimed_until = now() + interval '30 minutes', attempts = attempts + 1 \
         WHERE user_id = (SELECT e.user_id FROM account_exports e JOIN users u ON u.id = e.user_id \
                          WHERE u.deleted_at IS NULL \
                            AND (e.state = 'pending' \
                                 OR (e.state = 'running' AND e.claimed_until < now())) \
                          ORDER BY e.requested_at FOR UPDATE OF e SKIP LOCKED LIMIT 1) \
         RETURNING user_id, attempts, options",
    )
    .bind(claim)
    .fetch_optional(&state.db)
    .await?;
    let Some((user_id, attempts, sqlx::types::Json(options))) = claimed else {
        return Ok(false);
    };
    if attempts > ATTEMPTS {
        give_up(&state.db, user_id, claim, Failure::Internal).await?;
        warn!(%user_id, attempts, "data export failed");
        return Ok(true);
    }

    let max = state.export_max_bytes;
    let archive = TempFile::new();
    let files = if options.files {
        sent_bytes(&state.db, user_id).await
    } else {
        Ok(0)
    };
    let built = match files {
        Ok(files) if files > max => Ok(None),
        Ok(_) => build(state, user_id, options, archive.path().to_owned(), max).await,
        Err(err) => Err(err),
    };
    let result = match built {
        Ok(Some(size)) => publish(state, user_id, claim, &archive, size).await,
        Ok(None) => {
            drop(archive);
            // Another attempt would end the same way.
            give_up(&state.db, user_id, claim, Failure::TooLarge).await?;
            warn!(%user_id, max, "data export larger than API_EXPORT_MAX_BYTES, failed");
            return Ok(true);
        }
        Err(err) => Err(err),
    };
    drop(archive);
    if let Err(err) = result {
        warn!(error = ?err, %user_id, attempts, "data export attempt failed");
        if attempts >= ATTEMPTS {
            give_up(&state.db, user_id, claim, Failure::Internal).await?;
        } else {
            // Tried again once the short claim below runs out.
            sqlx::query(
                "UPDATE account_exports SET claim = NULL, \
                        claimed_until = now() + interval '1 minute' \
                 WHERE user_id = $1 AND claim = $2",
            )
            .bind(user_id)
            .bind(claim)
            .execute(&state.db)
            .await?;
        }
    }
    Ok(true)
}

/// The bytes of the files the person sent or scheduled and of their feedback images,
/// all of which go into an archive with files.
async fn sent_bytes(db: &PgPool, user_id: Uuid) -> Result<u64, ApiError> {
    let sum: i64 = sqlx::query_scalar(
        "SELECT (SELECT COALESCE(SUM(a.size_bytes), 0) \
                 FROM attachments a JOIN messages m ON m.id = a.message_id \
                 WHERE m.author_id = $1 AND a.uploader_id = $1)::bigint \
              + (SELECT COALESCE(SUM(size_bytes), 0) FROM attachments \
                 WHERE uploader_id = $1 AND scheduled_id IS NOT NULL)::bigint \
              + (SELECT COALESCE(SUM(image_bytes), 0) FROM feedback \
                 WHERE user_id = $1 AND image_key IS NOT NULL)::bigint",
    )
    .bind(user_id)
    .fetch_one(db)
    .await?;
    Ok(u64::try_from(sum).unwrap_or(0))
}

async fn give_up(
    db: &PgPool,
    user_id: Uuid,
    claim: Uuid,
    failure: Failure,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE account_exports SET state = 'failed', claim = NULL, claimed_until = NULL, \
                finished_at = now(), failure = $3 \
         WHERE user_id = $1 AND claim = $2",
    )
    .bind(user_id)
    .bind(claim)
    .bind(failure)
    .execute(db)
    .await?;
    Ok(())
}

/// Uploads the archive and marks the export ready, or deletes the upload
/// again when the claim was lost meanwhile (a new request, the account's
/// deletion, an expired claim).
async fn publish(
    state: &AppState,
    user_id: Uuid,
    claim: Uuid,
    archive: &TempFile,
    size: u64,
) -> Result<(), ApiError> {
    let key = format!("exports/{user_id}/{}.zip", Uuid::new_v4());
    let file = tokio::fs::File::open(archive.path())
        .await
        .map_err(|err| internal("open archive", err))?;
    let body = Body::from_stream(futures_util::stream::unfold(file, |mut file| async move {
        let mut chunk = vec![0; CHUNK];
        match file.read(&mut chunk).await {
            Ok(0) => None,
            Ok(read) => {
                chunk.truncate(read);
                Some((Ok::<_, std::io::Error>(Bytes::from(chunk)), file))
            }
            Err(err) => Some((Err(err), file)),
        }
    }));
    // Durable intent first, as in `avatars::put_pending`: whatever ends this
    // attempt after the upload began, the archive does not stay behind.
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, next_attempt, retain_until) \
         VALUES ($1, now() + make_interval(secs => $2), now() + make_interval(secs => $2))",
    )
    .bind(&key)
    .bind(PENDING.as_secs_f64())
    .execute(&state.db)
    .await?;
    state
        .store
        .upload(&key, "application/zip", size, body, UPLOAD_DEADLINE)
        .await
        .map_err(|err| internal("upload archive", err))?;

    let retention = state.export_retention.as_secs_f64();
    let mut tx = state.db.begin().await?;
    let finished: Option<(DateTime<Utc>, String, Locale)> = sqlx::query_as(
        "UPDATE account_exports e SET state = 'ready', object_key = $3, size_bytes = $4, \
                finished_at = now(), expires_at = now() + make_interval(secs => $5), \
                claim = NULL, claimed_until = NULL \
         FROM users u \
         WHERE e.user_id = $1 AND e.claim = $2 AND u.id = e.user_id AND u.deleted_at IS NULL \
         RETURNING e.expires_at, u.email, u.locale",
    )
    .bind(user_id)
    .bind(claim)
    .bind(&key)
    .bind(size as i64)
    .bind(retention)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((expires_at, email, locale)) = finished else {
        tx.rollback().await?;
        info!(%user_id, "data export no longer wanted, deleting its archive");
        avatars::discard(state, &key).await;
        return Ok(());
    };
    avatars::withdraw_pending(&mut tx, std::slice::from_ref(&key)).await?;
    tx.commit().await?;
    info!(%user_id, size, "data export ready");

    if let Some(mailer) = state.mail.clone() {
        mailer.clone().spawn(async move {
            let mail = Mail::ExportReady { expires_at };
            match mailer.send(&email, &mail, locale).await {
                Ok(()) => info!(%user_id, kind = mail.kind(), "account mail sent"),
                Err(err) => {
                    warn!(%user_id, kind = mail.kind(), error = %err, "account mail failed")
                }
            }
        });
    }
    Ok(())
}

fn internal(what: &str, err: impl std::fmt::Display) -> ApiError {
    ApiError::Internal(format!("data export: {what}: {err}"))
}

/// A file in the temporary directory that is deleted when this goes.
struct TempFile(PathBuf);

impl TempFile {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("gelabber-export-{}.zip", Uuid::new_v4())))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        match std::fs::remove_file(&self.0) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => warn!(error = %err, path = %self.0.display(), "export temp file left"),
        }
    }
}

/// Writes the archive of `user_id` with the parts in `options` to `path` and
/// returns its size, or `None` when it would be larger than `max` bytes.
async fn build(
    state: &AppState,
    user_id: Uuid,
    options: ExportOptions,
    path: PathBuf,
    max: u64,
) -> Result<Option<u64>, ApiError> {
    let db = state.db.clone();
    let store = state.store.clone();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let file = File::create(&path).map_err(|err| internal("create archive", err))?;
        let over = Arc::new(AtomicBool::new(false));
        let mut archive = Archive {
            zip: zip::ZipWriter::new(Capped {
                file,
                position: 0,
                max,
                over: over.clone(),
            }),
            db,
            store,
            handle,
            user_id,
            options,
        };
        let written = archive.write_all().and_then(|()| {
            archive
                .zip
                .finish()
                .map_err(|err| internal("finish archive", err))
        });
        if over.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let capped = written?;
        capped
            .file
            .sync_all()
            .map_err(|err| internal("sync archive", err))?;
        let size = capped
            .file
            .metadata()
            .map_err(|err| internal("archive size", err))?
            .len();
        Ok(Some(size))
    })
    .await?
}

/// The archive file, which refuses to grow past `max` bytes and then sets
/// `over`. Once over, it takes later writes without storing them: the
/// archive is thrown away, and the `ZipWriter` dropped after the error
/// finalizes quietly instead of reporting another failure.
struct Capped {
    file: File,
    position: u64,
    max: u64,
    over: Arc<AtomicBool>,
}

impl Write for Capped {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.over.load(Ordering::Relaxed) {
            return Ok(buf.len());
        }
        if self.position.saturating_add(buf.len() as u64) > self.max {
            self.over.store(true, Ordering::Relaxed);
            return Err(io::Error::other("the archive exceeds API_EXPORT_MAX_BYTES"));
        }
        let written = self.file.write(buf)?;
        self.position += written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Capped {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.position = self.file.seek(to)?;
        Ok(self.position)
    }
}

/// The archive being written, on a blocking thread: database pages and
/// object bytes are awaited through `handle`.
struct Archive {
    zip: zip::ZipWriter<Capped>,
    db: PgPool,
    store: ObjectStore,
    handle: Handle,
    user_id: Uuid,
    options: ExportOptions,
}

#[derive(FromRow)]
struct AccountRow {
    id: Uuid,
    email: String,
    name: String,
    username: String,
    created_at: DateTime<Utc>,
    email_verified_at: Option<DateTime<Utc>>,
    terms_accepted_at: Option<DateTime<Utc>>,
    age_confirmed_at: Option<DateTime<Utc>>,
    bio: Option<String>,
    pronouns: Option<String>,
    status_text: Option<String>,
    status_emoji: Option<String>,
    status_until: Option<DateTime<Utc>>,
    accent_color: Option<String>,
    banner_color: Option<String>,
    avatar_decoration: Option<String>,
    profile_effect: Option<String>,
    card_frame: Option<String>,
    card_tinted: bool,
    name_font: Option<String>,
    name_color: Option<String>,
    shown_tag_server_id: Option<Uuid>,
    notifications_hide_content: bool,
    reaction_notices: String,
    typing_style: String,
    live_notices: bool,
    message_requests: bool,
    friend_requests_from: String,
    card_friends_only: bool,
    operator_badge: Option<bool>,
    locale: Locale,
    time_format: TimeFormat,
    avatar_url: Option<String>,
    banner_url: Option<String>,
    presence_mode: String,
    presence_mode_until: Option<DateTime<Utc>>,
}

#[derive(Serialize, FromRow)]
struct NotificationSetting {
    scope_kind: String,
    scope_id: Uuid,
    level: Option<String>,
    muted: bool,
    muted_until: Option<DateTime<Utc>>,
    voice: bool,
    live: Option<bool>,
    suppress_everyone: bool,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize, FromRow)]
struct PasskeyRow {
    name: String,
    created_at: DateTime<Utc>,
    last_used_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, FromRow)]
struct GifFavouriteRow {
    gif: sqlx::types::Json<Value>,
    created_at: DateTime<Utc>,
}

#[derive(Serialize, FromRow)]
struct SessionRow {
    client: String,
    os: String,
    version: Option<String>,
    created_at: DateTime<Utc>,
    last_used_at: DateTime<Utc>,
}

/// One of `servers` in `account.json`: a membership, with the nickname
/// (GEL-91), the about text and the pronouns (GEL-94) the person chose
/// there. Its pictures are files of their own. The list is in the order the
/// person gave their servers (GEL-189), each with its folder (GEL-192).
#[derive(Serialize, FromRow)]
struct ServerRow {
    id: Uuid,
    name: String,
    owner: bool,
    joined_at: DateTime<Utc>,
    nickname: Option<String>,
    bio: Option<String>,
    pronouns: Option<String>,
    /// The version of the server's rules the person accepted, and when
    /// (GEL-160); `null` for who never had to.
    rules_accepted_version: Option<i32>,
    rules_accepted_at: Option<DateTime<Utc>>,
    /// The person's roles there (GEL-729), as `{id, name, self_assignable}`
    /// by position.
    roles: sqlx::types::Json<Value>,
    rail_folder: Option<sqlx::types::Json<crate::servers::rail::RailFolder>>,
    #[serde(skip)]
    avatar_url: Option<String>,
    #[serde(skip)]
    banner_url: Option<String>,
}

/// A content notice the person confirmed (GEL-264): of a channel, with the
/// warning it named, or of a server marked "18+".
#[derive(Serialize, FromRow)]
struct AcknowledgementRow {
    server_id: Option<Uuid>,
    channel_id: Option<Uuid>,
    content_warning: Option<ContentWarning>,
    created_at: DateTime<Utc>,
}

/// A friend, or the other side of a pending friend request (#563), and
/// since when.
#[derive(Serialize, FromRow)]
struct FriendRow {
    id: Uuid,
    name: String,
    at: DateTime<Utc>,
}

/// One of `nicknames` in `account.json` (GEL-313): `id` and `name` are the
/// friend's account.
#[derive(Serialize, FromRow)]
struct NicknameRow {
    id: Uuid,
    name: String,
    nickname: String,
    updated_at: DateTime<Utc>,
}

/// One of `active_weeks` in `account.json` (GEL-288): the weeks, by their
/// Monday, in which the person wrote or joined voice on a server, also one
/// they left.
#[derive(Serialize, FromRow)]
struct ActiveWeeksRow {
    server_id: Uuid,
    server_name: String,
    weeks: Vec<chrono::NaiveDate>,
}

#[derive(Serialize, FromRow)]
struct InviteRow {
    code: String,
    server_id: Uuid,
    created_at: DateTime<Utc>,
    expires_at: Option<DateTime<Utc>>,
    max_uses: Option<i32>,
    uses: i32,
    /// The roles the link gives (GEL-127), as `{id, name}` by position.
    roles: sqlx::types::Json<Value>,
}

/// A bot the person created, with when its token was last used, to within
/// minutes.
#[derive(Serialize, FromRow)]
struct BotRow {
    id: Uuid,
    name: String,
    server_id: Uuid,
    created_at: DateTime<Utc>,
    token_last_used_at: Option<DateTime<Utc>>,
}

/// A webhook the person created (GEL-337).
#[derive(Serialize, FromRow)]
struct WebhookRow {
    id: Uuid,
    name: String,
    server_id: Uuid,
    channel_id: Uuid,
    created_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct ChannelRow {
    id: Uuid,
    name: String,
    kind: String,
    server_id: Option<Uuid>,
    server_name: Option<String>,
    peer_id: Option<Uuid>,
    peer_name: Option<String>,
    /// A post's forum.
    forum_id: Option<Uuid>,
    forum_name: Option<String>,
    /// When the person opened the post; none for someone else's.
    opened_at: Option<DateTime<Utc>>,
    /// A group's members while the person is one of them (GEL-311).
    members: Option<sqlx::types::Json<serde_json::Value>>,
}

#[derive(FromRow)]
struct MessageRow {
    id: Uuid,
    created_at: DateTime<Utc>,
    edited_at: Option<DateTime<Utc>>,
    content: String,
    reply_to: Option<Uuid>,
    gif: Option<sqlx::types::Json<Value>>,
    poll: Option<sqlx::types::Json<Value>>,
    system: Option<sqlx::types::Json<Value>>,
    /// As a reader gets it: without whether its origin is a group.
    forward: Option<sqlx::types::Json<crate::messages::forwards::Forward>>,
}

#[derive(FromRow)]
struct AttachmentRow {
    id: Uuid,
    message_id: Uuid,
    filename: String,
    content_type: String,
    size_bytes: i64,
    description: Option<String>,
    spoiler: bool,
    #[sqlx(flatten)]
    voice: VoiceColumns,
}

#[derive(FromRow)]
struct StoredFile {
    id: Uuid,
    created_at: DateTime<Utc>,
    object_key: String,
    filename: String,
    size_bytes: i64,
}

#[derive(Serialize, FromRow)]
struct ReactionRow {
    message_id: Uuid,
    channel_id: Uuid,
    emoji: String,
}

#[derive(Serialize, FromRow)]
struct PollVoteRow {
    message_id: Uuid,
    channel_id: Uuid,
    #[serde(skip)]
    idx: i16,
    answer: String,
    created_at: DateTime<Utc>,
}

impl Archive {
    fn wait<T>(&self, future: impl Future<Output = Result<T, sqlx::Error>>) -> Result<T, ApiError> {
        self.handle.block_on(future).map_err(ApiError::from)
    }

    fn start(&mut self, name: &str, size: u64) -> Result<(), ApiError> {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(size >= u64::from(u32::MAX));
        self.zip
            .start_file(name, options)
            .map_err(|err| internal("start entry", err))
    }

    fn bytes(&mut self, name: &str, bytes: &[u8]) -> Result<(), ApiError> {
        self.start(name, bytes.len() as u64)?;
        self.zip
            .write_all(bytes)
            .map_err(|err| internal("write entry", err))
    }

    fn json(&mut self, name: &str, value: &impl Serialize) -> Result<(), ApiError> {
        let bytes =
            serde_json::to_vec_pretty(value).map_err(|err| internal("encode entry", err))?;
        self.bytes(name, &bytes)
    }

    /// Writes `value` to the entry `name` as it is serialized, for entries
    /// that read their content page by page ([`MessagePages`],
    /// [`ReactionPages`]); their size is not known up front.
    fn json_stream(&mut self, name: &str, value: &impl Serialize) -> Result<(), ApiError> {
        self.start(name, u64::MAX)?;
        let mut out = io::BufWriter::with_capacity(CHUNK, &mut self.zip);
        serde_json::to_writer_pretty(&mut out, value)
            .map_err(|err| internal("encode entry", err))?;
        out.flush().map_err(|err| internal("write entry", err))
    }

    /// Copies an object into the entry `name`. `false` when the object is
    /// gone (deleted with its message meanwhile); the entry is then not
    /// written.
    fn object(&mut self, name: &str, key: &str, size: u64) -> Result<bool, ApiError> {
        let mut chunks = match self.handle.block_on(self.store.read(key)) {
            Ok(chunks) => chunks,
            Err(StoreError::NotFound) => return Ok(false),
            Err(err) => return Err(internal("read object", err)),
        };
        self.start(name, size)?;
        while let Some(chunk) = self.handle.block_on(chunks.next()) {
            let chunk = chunk.map_err(|err| internal("read object", err))?;
            self.zip
                .write_all(&chunk)
                .map_err(|err| internal("write entry", err))?;
        }
        Ok(true)
    }

    fn write_all(&mut self) -> Result<(), ApiError> {
        self.readme()?;
        // The images first: `feedback.json` names those that were copied.
        let images = if self.options.files {
            self.feedback_images()?
        } else {
            HashSet::new()
        };
        if self.options.account {
            self.account()?;
            self.feedback(&images)?;
            self.operator_messages()?;
            self.join_requests()?;
            self.events()?;
        }
        if self.options.messages || self.options.files {
            self.channels()?;
        }
        if self.options.messages || self.options.files {
            self.scheduled_messages()?;
        }
        if self.options.messages {
            self.reactions()?;
            self.poll_votes()?;
            self.bookmarks()?;
            self.pins()?;
            self.followed_posts()?;
            self.dm_list()?;
            self.missed_calls()?;
            self.whiteboard()?;
        }
        if self.options.servers {
            self.owned_servers()?;
        }
        Ok(())
    }

    /// `README.txt`, in the account's language.
    fn readme(&mut self) -> Result<(), ApiError> {
        let locale: Locale = self.wait(
            sqlx::query_scalar("SELECT locale FROM users WHERE id = $1")
                .bind(self.user_id)
                .fetch_one(&self.db),
        )?;
        let readme = i18n::account::export_readme(locale, self.options);
        self.bytes("README.txt", readme.as_bytes())
    }

    /// `servers/{id}.json`: the layout, roles and settings of every server
    /// the person owns.
    fn owned_servers(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let ids = self
            .handle
            .block_on(servers::export::owned_by(&db, self.user_id))?;
        for id in ids {
            let server = self
                .handle
                .block_on(servers::export::load(&db, self.user_id, id))?;
            if let Some(server) = server {
                self.json(&format!("servers/{id}.json"), &server)?;
            }
        }
        Ok(())
    }

    /// `account.json` and `profile/`.
    fn account(&mut self) -> Result<(), ApiError> {
        let user_id = self.user_id;
        let db = self.db.clone();
        let row: AccountRow = self.wait(
            sqlx::query_as(concat!(
                "SELECT id, email, name, username, created_at, email_verified_at, terms_accepted_at, \
                        age_confirmed_at, bio, pronouns, ",
                crate::status_columns!(),
                ", CASE WHEN status_until > now() THEN status_until END AS status_until, \
                        accent_color, banner_color, avatar_decoration, profile_effect, \
                        card_frame, card_tinted, name_font, name_color, shown_tag_server_id, \
                        notifications_hide_content, reaction_notices, typing_style, live_notices, \
                        message_requests, friend_requests_from, card_friends_only, \
                        (SELECT profile_badge FROM operator_preferences p \
                         WHERE p.user_id = u.id) AS operator_badge, \
                        locale, time_format, avatar_url, banner_url, presence_mode, presence_mode_until \
                 FROM users u WHERE id = $1"
            ))
            .bind(user_id)
            .fetch_one(&db),
        )?;
        let themes: Option<sqlx::types::Json<Value>> = self.wait(
            sqlx::query_scalar("SELECT document FROM account_themes WHERE user_id = $1")
                .bind(user_id)
                .fetch_optional(&db),
        )?;
        // Only since when: the secret and the codes are keys to the account.
        let two_factor_since: Option<DateTime<Utc>> = self.wait(
            sqlx::query_scalar("SELECT MAX(confirmed_at) FROM user_totp WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&db),
        )?;
        // Names and dates: the credentials are keys to the account.
        let passkeys: Vec<PasskeyRow> = self.wait(
            sqlx::query_as(
                "SELECT name, created_at, last_used_at FROM user_passkeys \
                 WHERE user_id = $1 ORDER BY created_at, id",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        let gif_favourites: Vec<GifFavouriteRow> = self.wait(
            sqlx::query_as(
                "SELECT gif, created_at FROM gif_favourites \
                 WHERE user_id = $1 ORDER BY created_at, slug",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        let notification_settings: Vec<NotificationSetting> = self.wait(
            sqlx::query_as(
                "SELECT scope_kind, scope_id, level, muted, muted_until, voice, live, \
                 suppress_everyone, updated_at \
                 FROM notification_settings WHERE user_id = $1 ORDER BY scope_kind, scope_id",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        let display_settings = self.wait(crate::display_settings::load(&db, user_id))?;
        let sessions: Vec<SessionRow> = self.wait(
            sqlx::query_as(
                "SELECT device_client AS client, device_os AS os, device_version AS version, \
                     created_at, last_used_at \
                 FROM sessions WHERE user_id = $1 AND expires_at > now() \
                 ORDER BY last_used_at DESC, id",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        let servers: Vec<ServerRow> = self.wait(
            sqlx::query_as(concat!(
                "SELECT s.id, s.name, s.owner_id = $1 AS owner, m.joined_at, m.nickname, \
                        m.bio, m.pronouns, m.avatar_url, m.banner_url, \
                        CASE WHEN m.rules_accepted_at IS NOT NULL \
                             THEN m.rules_accepted_version END AS rules_accepted_version, \
                        m.rules_accepted_at, \
                        (SELECT COALESCE(jsonb_agg(jsonb_build_object('id', r.id, 'name', r.name, \
                                                                      'self_assignable', r.self_assignable) \
                                                   ORDER BY r.position, r.id), '[]') \
                           FROM server_member_roles mr JOIN server_roles r ON r.id = mr.role_id \
                          WHERE mr.server_id = m.server_id AND mr.user_id = m.user_id) AS roles, ",
                crate::servers::rail::rail_folder!(),
                " FROM server_members m JOIN servers s ON s.id = m.server_id \
                 WHERE m.user_id = $1 ORDER BY ",
                crate::servers::rail::rail_order!()
            ))
            .bind(user_id)
            .fetch_all(&db),
        )?;
        let acknowledgements: Vec<AcknowledgementRow> = self.wait(
            sqlx::query_as(
                "SELECT server_id, channel_id, content_warning, created_at \
                 FROM content_acknowledgements WHERE user_id = $1 \
                 ORDER BY created_at, COALESCE(channel_id, server_id)",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        let invites: Vec<InviteRow> = self.wait(
            sqlx::query_as(
                "SELECT i.code, i.server_id, i.created_at, i.expires_at, i.max_uses, i.uses, \
                        (SELECT COALESCE(jsonb_agg(jsonb_build_object('id', r.id, 'name', r.name) \
                                                   ORDER BY r.position, r.id), '[]') \
                           FROM invite_roles ir JOIN server_roles r ON r.id = ir.role_id \
                          WHERE ir.invite_code = i.code) AS roles \
                 FROM invites i WHERE i.created_by = $1 ORDER BY i.created_at, i.code",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        let active_weeks: Vec<ActiveWeeksRow> = self.wait(
            sqlx::query_as(
                "SELECT s.id AS server_id, s.name AS server_name, \
                        array_agg(a.week ORDER BY a.week) AS weeks \
                 FROM server_member_activity a JOIN servers s ON s.id = a.server_id \
                 WHERE a.user_id = $1 GROUP BY s.id ORDER BY s.name, s.id",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        // The bots the person created (GEL-292) that still exist.
        let bots: Vec<BotRow> = self.wait(
            sqlx::query_as(
                "SELECT u.id, u.name, u.bot_server_id AS server_id, u.created_at, \
                        t.last_used_at AS token_last_used_at \
                 FROM bot_tokens t JOIN users u ON u.id = t.bot_id \
                 WHERE t.created_by = $1 ORDER BY u.created_at, u.id",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        // The webhooks they created (GEL-337), likewise.
        let webhooks: Vec<WebhookRow> = self.wait(
            sqlx::query_as(
                "SELECT w.id, u.name, u.bot_server_id AS server_id, w.channel_id, w.created_at \
                 FROM webhooks w JOIN users u ON u.id = w.id \
                 WHERE w.created_by = $1 ORDER BY w.created_at, w.id",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        // Whom the person blocks (#565).
        let blocks = self
            .handle
            .block_on(crate::blocks::blocked_by(&db, user_id))?;
        let friend_code: Option<String> = self.wait(
            sqlx::query_scalar("SELECT friend_code FROM users WHERE id = $1")
                .bind(user_id)
                .fetch_one(&db),
        )?;
        let friends: Vec<FriendRow> = self.wait(
            sqlx::query_as(
                "SELECT u.id, u.name, f.created_at AS at FROM friendships f \
                 JOIN users u ON u.id = CASE WHEN f.user_low = $1 THEN f.user_high ELSE f.user_low END \
                 WHERE (f.user_low = $1 OR f.user_high = $1) AND u.deleted_at IS NULL \
                 ORDER BY f.created_at, u.id",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        let requests = |sql: &'static str| sqlx::query_as::<_, FriendRow>(sql).bind(user_id);
        let incoming: Vec<FriendRow> = self.wait(
            requests(
                "SELECT u.id, u.name, r.created_at AS at FROM friend_requests r \
                 JOIN users u ON u.id = r.sender_id \
                 WHERE r.recipient_id = $1 AND r.status = 'pending' AND u.deleted_at IS NULL \
                 ORDER BY r.created_at, u.id",
            )
            .fetch_all(&db),
        )?;
        let outgoing: Vec<FriendRow> = self.wait(
            requests(
                "SELECT u.id, u.name, r.created_at AS at FROM friend_requests r \
                 JOIN users u ON u.id = r.recipient_id \
                 WHERE r.sender_id = $1 AND r.status = 'pending' AND u.deleted_at IS NULL \
                 ORDER BY r.created_at, u.id",
            )
            .fetch_all(&db),
        )?;
        // The avatars the person replaced and kept (GEL-332).
        let recent_avatars = self.wait(avatars::recent::newest_first(&db, user_id))?;
        // The names the person gave friends, for themselves (GEL-313).
        let nicknames: Vec<NicknameRow> = self.wait(
            sqlx::query_as(
                "SELECT u.id, u.name, n.nickname, n.updated_at FROM user_nicknames n \
                 JOIN users u ON u.id = n.target_id \
                 WHERE n.owner_id = $1 AND u.deleted_at IS NULL \
                 ORDER BY n.updated_at, u.id",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        let recent: Vec<Value> = recent_avatars
            .iter()
            .map(|(recent, replaced_at)| {
                json!({
                    "file": recent.file,
                    "animated": recent.animated(),
                    "replaced_at": replaced_at,
                })
            })
            .collect();
        self.json(
            "account.json",
            &json!({
                "id": row.id,
                "email": row.email,
                "name": row.name,
                "username": row.username,
                "created_at": row.created_at,
                "email_verified_at": row.email_verified_at,
                "two_factor_since": two_factor_since,
                "terms_accepted_at": row.terms_accepted_at,
                "age_confirmed_at": row.age_confirmed_at,
                "passkeys": passkeys,
                "bio": row.bio,
                "pronouns": row.pronouns,
                "status_text": row.status_text,
                // The emoji and the end of the status (GEL-111).
                "status_emoji": row.status_emoji,
                "status_until": row.status_until,
                "accent_color": row.accent_color,
                "banner_color": row.banner_color,
                "avatar_decoration": row.avatar_decoration,
                "profile_effect": row.profile_effect,
                "card_frame": row.card_frame,
                "card_tinted": row.card_tinted,
                "name_font": row.name_font,
                "name_color": row.name_color,
                // Whose tag the person wears (GEL-98).
                "shown_tag_server_id": row.shown_tag_server_id,
                "notifications_hide_content": row.notifications_hide_content,
                "reaction_notices": row.reaction_notices,
                "live_notices": row.live_notices,
                // Whom the person takes requests from (GEL-320).
                "message_requests": row.message_requests,
                "friend_requests_from": row.friend_requests_from,
                "card_friends_only": row.card_friends_only,
                // An operator's own setting (GEL-106); null while never set.
                "operator_badge": row.operator_badge,
                "typing_style": row.typing_style,
                "locale": row.locale,
                "time_format": row.time_format,
                // The manual presence (#590) as set, end included.
                "presence_mode": row.presence_mode,
                "presence_mode_until": row.presence_mode_until,
                "themes": themes.map(|document| document.0),
                "gif_favourites": gif_favourites,
                "notification_settings": notification_settings,
                // How the person's apps show messages (GEL-244).
                "display_settings": display_settings,
                "sessions": sessions,
                "servers": servers,
                "active_weeks": active_weeks,
                "content_acknowledgements": acknowledgements,
                "invites": invites,
                "bots": bots,
                "webhooks": webhooks,
                "blocks": blocks,
                "friend_code": friend_code,
                "friends": friends,
                "friend_requests": {"incoming": incoming, "outgoing": outgoing},
                "nicknames": nicknames,
                "recent_avatars": recent,
            }),
        )?;

        // Uploaded profile images only; a link is not the person's file.
        let images = [
            (ImageKind::Avatar, "avatar", row.avatar_url),
            (ImageKind::Banner, "banner", row.banner_url),
        ];
        // An animated avatar's animation is `{name}-animated` next to its
        // still (GEL-330).
        for (kind, name, url) in images {
            let Some(url) = url else { continue };
            for (key, suffix) in kind.owned_objects(user_id, &url) {
                self.profile_image(&key, &format!("profile/{name}{suffix}"))?;
            }
        }
        for (recent, _) in recent_avatars {
            for (key, suffix) in recent.objects() {
                let name = format!("profile/recent-avatars/{}{suffix}", recent.file);
                self.profile_image(&key, &name)?;
            }
        }
        for server in servers {
            let images = [("avatar", server.avatar_url), ("banner", server.banner_url)];
            for (name, url) in images {
                let Some(url) = url else { continue };
                self.profile_image(
                    servers::member_profile::stored_at(&url),
                    &format!("profile/servers/{}/{name}", server.id),
                )?;
            }
        }
        Ok(())
    }

    /// The profile image at `key` as `{name}.{extension}`; one deleted
    /// meanwhile is left out.
    fn profile_image(&mut self, key: &str, name: &str) -> Result<(), ApiError> {
        let (content_type, bytes) = match self.handle.block_on(self.store.fetch(key)) {
            Ok(object) => object,
            Err(StoreError::NotFound) => return Ok(()),
            Err(err) => return Err(internal("read profile image", err)),
        };
        let extension = image_extension(&content_type);
        self.bytes(&format!("{name}.{extension}"), &bytes)
    }

    /// Every channel the person wrote in, every post they opened (GEL-272),
    /// and every group they are a member of (GEL-707): the files they sent there and one entry with their
    /// messages, each if the request chose it.
    fn channels(&mut self) -> Result<(), ApiError> {
        let user_id = self.user_id;
        let db = self.db.clone();
        let channels: Vec<Uuid> = self.wait(
            sqlx::query_scalar(
                "SELECT channel_id FROM messages WHERE author_id = $1 \
                 UNION \
                 SELECT channel_id FROM posts WHERE author_id = $1 \
                 UNION \
                 SELECT m.channel_id FROM channel_members m \
                 JOIN channels c ON c.id = m.channel_id AND c.kind = 'group' \
                 WHERE m.user_id = $1 \
                 ORDER BY channel_id",
            )
            .bind(user_id)
            .fetch_all(&db),
        )?;
        for channel_id in channels {
            // The files first: the ZIP writes one entry at a time.
            let copied = if self.options.files {
                self.channel_files(channel_id)?
            } else {
                HashSet::new()
            };
            if !self.options.messages {
                continue;
            }
            let channel: Option<ChannelRow> = self.wait(
                sqlx::query_as(
                    "SELECT c.id, c.name, c.kind, s.id AS server_id, s.name AS server_name, \
                            peer.id AS peer_id, peer.name AS peer_name, \
                            f.id AS forum_id, f.name AS forum_name, \
                            (SELECT p.created_at FROM posts p \
                              WHERE p.channel_id = c.id AND p.author_id = $2) AS opened_at, \
                            CASE WHEN c.kind = 'group' AND EXISTS ( \
                                     SELECT 1 FROM channel_members me \
                                     WHERE me.channel_id = c.id AND me.user_id = $2) \
                                 THEN (SELECT jsonb_agg(jsonb_build_object( \
                                                  'id', u.id, 'name', u.name, \
                                                  'joined_at', g.joined_at) \
                                              ORDER BY g.joined_at, u.id) \
                                       FROM channel_members g JOIN users u ON u.id = g.user_id \
                                       WHERE g.channel_id = c.id) END AS members \
                     FROM channels c \
                     LEFT JOIN servers s ON s.id = c.server_id \
                     LEFT JOIN channels f ON f.id = c.parent_id \
                     LEFT JOIN LATERAL ( \
                         SELECT u.id, u.name FROM channel_members p JOIN users u ON u.id = p.user_id \
                         WHERE c.kind = 'dm' AND p.channel_id = c.id AND p.user_id <> $2 \
                         LIMIT 1) peer ON true \
                     WHERE c.id = $1",
                )
                .bind(channel_id)
                .bind(user_id)
                .fetch_optional(&db),
            )?;
            // Deleted since the list was read.
            let Some(channel) = channel else {
                continue;
            };
            let server = channel
                .server_id
                .zip(channel.server_name)
                .map(|(id, name)| json!({ "id": id, "name": name }));
            let peer = channel
                .peer_id
                .zip(channel.peer_name)
                .map(|(id, name)| json!({ "id": id, "name": name }));
            let name = match channel.server_id {
                Some(server_id) => format!("messages/servers/{server_id}/{}.json", channel.id),
                None => format!("messages/dms/{}.json", channel.id),
            };
            let mut about = json!({
                "id": channel.id,
                "name": channel.name,
                "kind": channel.kind,
                "server": server,
                "peer": peer,
            });
            // A post's name is its title; `opened_at` says that the person
            // gave it.
            if let Some((id, name)) = channel.forum_id.zip(channel.forum_name) {
                about["forum"] = json!({ "id": id, "name": name });
                if let Some(at) = channel.opened_at {
                    about["opened_at"] = json!(at);
                }
            }
            // A group names its members (GEL-311), and only to a member:
            // who left it learns neither its name nor its members now.
            if channel.kind == "group" {
                about["name"] = json!(
                    channel
                        .members
                        .as_ref()
                        .map(|_| channel.name.as_str())
                        .filter(|name| !name.is_empty())
                );
                about["members"] = channel.members.map_or(json!([]), |members| members.0);
            }
            let file = ChannelFile {
                channel: about,
                messages: MessagePages {
                    db: self.db.clone(),
                    handle: self.handle.clone(),
                    user_id,
                    channel_id,
                    copied: &copied,
                },
            };
            self.json_stream(&name, &file)?;
        }
        Ok(())
    }

    /// Copies the files the person sent in one channel into `files/`, page
    /// by page; returns the ids of those that were still stored.
    fn channel_files(&mut self, channel_id: Uuid) -> Result<HashSet<Uuid>, ApiError> {
        let user_id = self.user_id;
        let db = self.db.clone();
        let mut copied = HashSet::new();
        let mut after: Option<(DateTime<Utc>, Uuid)> = None;
        loop {
            let page: Vec<StoredFile> = self.wait(
                sqlx::query_as(
                    "SELECT a.id, a.created_at, a.object_key, a.filename, a.size_bytes \
                     FROM attachments a JOIN messages m ON m.id = a.message_id \
                     WHERE m.author_id = $1 AND m.channel_id = $2 AND a.uploader_id = $1 \
                       AND ($3::timestamptz IS NULL OR (a.created_at, a.id) > ($3, $4)) \
                     ORDER BY a.created_at, a.id LIMIT $5",
                )
                .bind(user_id)
                .bind(channel_id)
                .bind(after.map(|(at, _)| at))
                .bind(after.map(|(_, id)| id))
                .bind(PAGE)
                .fetch_all(&db),
            )?;
            let Some(last) = page.last() else {
                break;
            };
            after = Some((last.created_at, last.id));
            let full = page.len() as i64 == PAGE;
            for file in page {
                let path = file_path(file.id, &file.filename);
                let size = u64::try_from(file.size_bytes).unwrap_or(0);
                if self.object(&path, &file.object_key, size)? {
                    copied.insert(file.id);
                }
            }
            if !full {
                break;
            }
        }
        Ok(copied)
    }

    /// The messages that wait for their time or could not be sent (GEL-96):
    /// their files and `scheduled_messages.json`, each if the request chose
    /// it.
    fn scheduled_messages(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let scheduled =
            self.handle
                .block_on(crate::messages::scheduled::load(&db, self.user_id, None))?;
        let mut copied = HashSet::new();
        if self.options.files {
            let files: Vec<StoredFile> = self.wait(
                sqlx::query_as(
                    "SELECT id, created_at, object_key, filename, size_bytes FROM attachments \
                     WHERE uploader_id = $1 AND scheduled_id IS NOT NULL ORDER BY created_at, id",
                )
                .bind(self.user_id)
                .fetch_all(&db),
            )?;
            for file in files {
                let size = u64::try_from(file.size_bytes).unwrap_or(0);
                if self.object(&file_path(file.id, &file.filename), &file.object_key, size)? {
                    copied.insert(file.id);
                }
            }
        }
        if !self.options.messages || scheduled.is_empty() {
            return Ok(());
        }
        let messages: Vec<Value> = scheduled
            .iter()
            .map(|message| {
                let attachments: Vec<Value> = message
                    .attachments
                    .iter()
                    .map(|file| {
                        let path = file_path(file.id, &file.filename);
                        json!({
                            "id": file.id,
                            "filename": file.filename,
                            "content_type": file.content_type,
                            "size_bytes": file.size,
                            "description": file.description,
                            "spoiler": file.spoiler,
                            "voice": file.voice,
                            "path": copied.contains(&file.id).then_some(path),
                        })
                    })
                    .collect();
                json!({
                    "id": message.id,
                    "channel_id": message.channel_id,
                    "target": message.target,
                    "created_at": message.created_at,
                    "send_at": message.send_at,
                    "failure": message.failure,
                    "content": message.content,
                    "reply_to": message.reply_to,
                    "attachments": attachments,
                })
            })
            .collect();
        self.json("scheduled_messages.json", &json!({ "messages": messages }))
    }

    /// `reactions.json`: every reaction the person gave.
    fn reactions(&mut self) -> Result<(), ApiError> {
        let reactions = ReactionPages {
            db: self.db.clone(),
            handle: self.handle.clone(),
            user_id: self.user_id,
        };
        self.json_stream("reactions.json", &reactions)
    }

    /// `poll_votes.json`: every vote the person has in a poll.
    fn poll_votes(&mut self) -> Result<(), ApiError> {
        let votes = PollVotePages {
            db: self.db.clone(),
            handle: self.handle.clone(),
            user_id: self.user_id,
        };
        self.json_stream("poll_votes.json", &votes)
    }

    /// `bookmarks.json`: the messages the person saved, by id, newest first;
    /// what others wrote in them is not theirs.
    fn bookmarks(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let bookmarks: Vec<BookmarkRow> = self.wait(
            sqlx::query_as(
                "SELECT b.message_id, m.channel_id, b.remind_at, b.created_at \
                 FROM bookmarks b LEFT JOIN messages m ON m.id = b.message_id \
                 WHERE b.user_id = $1 ORDER BY b.created_at DESC, b.message_id",
            )
            .bind(self.user_id)
            .fetch_all(&db),
        )?;
        self.json("bookmarks.json", &bookmarks)
    }

    /// `pins.json`: the messages the person pinned, by id, and when they
    /// last opened the pin list of each channel or DM, both newest first.
    fn pins(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let pins: Vec<PinRow> = self.wait(
            sqlx::query_as(
                "SELECT message_id, channel_id, pinned_at FROM message_pins \
                 WHERE pinned_by = $1 ORDER BY pinned_at DESC, message_id",
            )
            .bind(self.user_id)
            .fetch_all(&db),
        )?;
        let views: Vec<PinViewRow> = self.wait(
            sqlx::query_as(
                "SELECT channel_id, seen_at FROM pin_views \
                 WHERE user_id = $1 ORDER BY seen_at DESC, channel_id",
            )
            .bind(self.user_id)
            .fetch_all(&db),
        )?;
        self.json("pins.json", &json!({ "pins": pins, "views": views }))
    }

    /// `followed_posts.json`, only if there is any: the posts the person
    /// follows, by id, or stopped following (GEL-272).
    fn followed_posts(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let posts: Vec<FollowedPostRow> = self.wait(
            sqlx::query_as(
                "SELECT f.post_id, p.forum_id, f.server_id, f.following \
                 FROM post_follows f JOIN posts p ON p.channel_id = f.post_id \
                 WHERE f.user_id = $1 ORDER BY f.server_id, p.forum_id, f.post_id",
            )
            .bind(self.user_id)
            .fetch_all(&db),
        )?;
        if posts.is_empty() {
            return Ok(());
        }
        self.json("followed_posts.json", &posts)
    }

    /// `dm_list.json`, only if there is any: the DMs and groups the person
    /// pinned or closed in their list, newest first.
    fn dm_list(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let rows: Vec<DmListRow> = self.wait(
            sqlx::query_as(
                "SELECT m.channel_id, m.pinned_at, m.closed_at FROM channel_members m \
                 JOIN channels c ON c.id = m.channel_id AND c.kind IN ('dm', 'group') \
                 WHERE m.user_id = $1 AND (m.pinned_at IS NOT NULL OR m.closed_at IS NOT NULL) \
                 ORDER BY GREATEST(m.pinned_at, m.closed_at) DESC, m.channel_id",
            )
            .bind(self.user_id)
            .fetch_all(&db),
        )?;
        if rows.is_empty() {
            return Ok(());
        }
        self.json("dm_list.json", &rows)
    }

    /// `missed_calls.json`, only if there is any: the calls in DMs and groups
    /// of the person that rang them in vain (GEL-322). The line of such a
    /// call is its caller's message, but names the person.
    fn missed_calls(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let rows: Vec<MissedCallRow> = self.wait(
            sqlx::query_as(
                "SELECT m.channel_id, m.created_at AS ended_at, \
                        m.system->'params'->'by' AS by \
                 FROM channel_members me \
                 JOIN channels c ON c.id = me.channel_id AND c.kind IN ('dm', 'group') \
                 JOIN messages m ON m.channel_id = c.id AND m.created_at >= me.joined_at \
                 WHERE me.user_id = $1 AND m.system->>'kind' = 'call' \
                   AND m.system->'params'->'missed' ? $1::text \
                 ORDER BY m.created_at, m.id",
            )
            .bind(self.user_id)
            .fetch_all(&db),
        )?;
        if rows.is_empty() {
            return Ok(());
        }
        self.json("missed_calls.json", &rows)
    }

    /// `whiteboard.json`, only if there is any: what the person drew on the
    /// whiteboards of servers (GEL-284).
    fn whiteboard(&mut self) -> Result<(), ApiError> {
        let elements = WhiteboardPages {
            db: self.db.clone(),
            handle: self.handle.clone(),
            user_id: self.user_id,
        };
        let first = elements.page((Uuid::nil(), Uuid::nil()), 1);
        if self.wait(first)?.is_empty() {
            return Ok(());
        }
        self.json_stream("whiteboard.json", &elements)
    }

    /// `feedback.json`: the person's feedback and the replies to it.
    fn feedback(&mut self, copied: &HashSet<Uuid>) -> Result<(), ApiError> {
        let entries = FeedbackPages {
            db: self.db.clone(),
            handle: self.handle.clone(),
            user_id: self.user_id,
            copied,
        };
        self.json_stream("feedback.json", &entries)
    }

    /// Copies the images of the person's feedback into `feedback/`; returns
    /// the ids of the entries whose image was still stored.
    fn feedback_images(&mut self) -> Result<HashSet<Uuid>, ApiError> {
        let user_id = self.user_id;
        let db = self.db.clone();
        let mut copied = HashSet::new();
        let mut after: Option<(DateTime<Utc>, Uuid)> = None;
        loop {
            let page: Vec<FeedbackImage> = self.wait(
                sqlx::query_as(
                    "SELECT id, created_at, image_key, image_type, image_bytes FROM feedback \
                     WHERE user_id = $1 AND image_key IS NOT NULL \
                       AND ($2::timestamptz IS NULL OR (created_at, id) > ($2, $3)) \
                     ORDER BY created_at, id LIMIT $4",
                )
                .bind(user_id)
                .bind(after.map(|(at, _)| at))
                .bind(after.map(|(_, id)| id))
                .bind(PAGE)
                .fetch_all(&db),
            )?;
            let Some(last) = page.last() else {
                break;
            };
            after = Some((last.created_at, last.id));
            let full = page.len() as i64 == PAGE;
            for image in page {
                let path = feedback_image_path(image.id, &image.image_type);
                let size = u64::try_from(image.image_bytes).unwrap_or(0);
                if self.object(&path, &image.image_key, size)? {
                    copied.insert(image.id);
                }
            }
            if !full {
                break;
            }
        }
        Ok(copied)
    }

    /// `operator_messages.json`: the official messages the operators sent
    /// the person, oldest first, without who sent them.
    fn operator_messages(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let messages: Vec<OperatorMessageRow> = self.wait(
            sqlx::query_as(
                "SELECT content, created_at, read_at FROM operator_messages \
                 WHERE user_id = $1 ORDER BY created_at, id",
            )
            .bind(self.user_id)
            .fetch_all(&db),
        )?;
        self.json("operator_messages.json", &json!({ "messages": messages }))
    }

    /// `join_requests.json`, only if there is any: the person's requests to
    /// join a server that wait, with their text, then those decided in the
    /// last [`HISTORY_DAYS`](crate::directory::requests::HISTORY_DAYS),
    /// without who decided; each newest first.
    fn join_requests(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let rows: Vec<JoinRequestRow> = self.wait(
            sqlx::query_as(
                "(SELECT r.server_id, s.name AS server_name, r.message, r.created_at, \
                         NULL AS decision, NULL::timestamptz AS decided_at \
                  FROM server_join_requests r JOIN servers s ON s.id = r.server_id \
                  WHERE r.user_id = $1 AND r.status = 'pending' \
                  ORDER BY r.created_at DESC) \
                 UNION ALL \
                 (SELECT d.server_id, s.name, NULL, NULL, d.decision, d.decided_at \
                  FROM server_join_decisions d JOIN servers s ON s.id = d.server_id \
                  WHERE d.user_id = $1 AND d.decided_at > now() - make_interval(days => $2) \
                  ORDER BY d.id DESC)",
            )
            .bind(self.user_id)
            .bind(crate::directory::requests::HISTORY_DAYS)
            .fetch_all(&db),
        )?;
        if rows.is_empty() {
            return Ok(());
        }
        self.json("join_requests.json", &rows)
    }

    /// `events.json`, only if there is any: the server events the person
    /// planned, and those they are going to, by id and with the title while
    /// they see the event's voice channel; each by start.
    fn events(&mut self) -> Result<(), ApiError> {
        let db = self.db.clone();
        let created: Vec<CreatedEventRow> = self.wait(
            sqlx::query_as(
                "SELECT e.id, e.server_id, s.name AS server_name, e.channel_id, e.title, \
                     e.description, e.starts_at, e.ends_at, e.created_at \
                 FROM server_events e JOIN servers s ON s.id = e.server_id \
                 WHERE e.created_by = $1 ORDER BY e.starts_at, e.id",
            )
            .bind(self.user_id)
            .fetch_all(&db),
        )?;
        let going: Vec<GoingRow> = self.wait(
            sqlx::query_as(
                "SELECT e.id, e.server_id, s.name AS server_name, \
                     CASE WHEN channel_visible_to(e.channel_id, $1) THEN e.title END AS title, \
                     g.created_at AS marked_at \
                 FROM server_event_going g JOIN server_events e ON e.id = g.event_id \
                 JOIN servers s ON s.id = e.server_id \
                 WHERE g.user_id = $1 ORDER BY e.starts_at, e.id",
            )
            .bind(self.user_id)
            .fetch_all(&db),
        )?;
        if created.is_empty() && going.is_empty() {
            return Ok(());
        }
        self.json(
            "events.json",
            &json!({ "created": created, "going": going }),
        )
    }
}

/// One entry of `bookmarks.json`; `channel_id` is none once the message is
/// deleted.
#[derive(Serialize, FromRow)]
struct BookmarkRow {
    message_id: Uuid,
    channel_id: Option<Uuid>,
    remind_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

/// One entry of `followed_posts.json`.
#[derive(Serialize, FromRow)]
struct FollowedPostRow {
    post_id: Uuid,
    forum_id: Uuid,
    server_id: Uuid,
    following: bool,
}

/// One entry of `pins` in `pins.json`.
#[derive(Serialize, FromRow)]
struct PinRow {
    message_id: Uuid,
    channel_id: Uuid,
    pinned_at: DateTime<Utc>,
}

/// One entry of `views` in `pins.json`.
#[derive(Serialize, FromRow)]
struct PinViewRow {
    channel_id: Uuid,
    seen_at: DateTime<Utc>,
}

/// One entry of `dm_list.json`.
#[derive(Serialize, FromRow)]
struct DmListRow {
    channel_id: Uuid,
    pinned_at: Option<DateTime<Utc>>,
    closed_at: Option<DateTime<Utc>>,
}

/// One entry of `missed_calls.json`.
#[derive(Serialize, FromRow)]
struct MissedCallRow {
    channel_id: Uuid,
    ended_at: DateTime<Utc>,
    /// Who called: `id` and the name they had.
    by: sqlx::types::Json<Value>,
}

/// One entry of `operator_messages.json`.
#[derive(Serialize, FromRow)]
struct OperatorMessageRow {
    content: String,
    created_at: DateTime<Utc>,
    read_at: Option<DateTime<Utc>>,
}

/// One entry of `join_requests.json`: one that waits has `message` and
/// `created_at`, a decided one the other two. The text goes with the
/// decision.
#[derive(Serialize, FromRow)]
struct JoinRequestRow {
    server_id: Uuid,
    server_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    created_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    decision: Option<crate::directory::requests::Decision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    decided_at: Option<DateTime<Utc>>,
}

/// One entry of `created` in `events.json`.
#[derive(Serialize, FromRow)]
struct CreatedEventRow {
    id: Uuid,
    server_id: Uuid,
    server_name: String,
    channel_id: Uuid,
    title: String,
    description: String,
    starts_at: DateTime<Utc>,
    ends_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

/// One entry of `going` in `events.json`.
#[derive(Serialize, FromRow)]
struct GoingRow {
    id: Uuid,
    server_id: Uuid,
    server_name: String,
    title: Option<String>,
    marked_at: DateTime<Utc>,
}

/// Where a feedback image goes in the archive.
fn feedback_image_path(id: Uuid, content_type: &str) -> String {
    format!("feedback/{id}.{}", image_extension(content_type))
}

#[derive(FromRow)]
struct FeedbackImage {
    id: Uuid,
    created_at: DateTime<Utc>,
    image_key: String,
    image_type: String,
    image_bytes: i32,
}

#[derive(FromRow)]
struct FeedbackRow {
    id: Uuid,
    kind: String,
    status: String,
    created_at: DateTime<Utc>,
    body: String,
    client: String,
    os: Option<String>,
    app_version: Option<String>,
    locale: String,
    page: Option<String>,
    image_type: Option<String>,
    has_diagnostics: bool,
}

#[derive(FromRow)]
struct FeedbackMessageRow {
    feedback_id: Uuid,
    author_kind: String,
    body: String,
    created_at: DateTime<Utc>,
}

/// The person's feedback in `(created_at, id)` order with its thread, read
/// page by page while serialized. Operators stay unnamed. An image's
/// `path` is set when it was copied into the archive (`copied`).
struct FeedbackPages<'a> {
    db: PgPool,
    handle: Handle,
    user_id: Uuid,
    copied: &'a HashSet<Uuid>,
}

impl Serialize for FeedbackPages<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        let mut after: Option<(DateTime<Utc>, Uuid)> = None;
        loop {
            let page: Vec<FeedbackRow> = self
                .handle
                .block_on(
                    sqlx::query_as(
                        "SELECT id, kind, status, created_at, body, client, os, app_version, \
                                locale, page, image_type, \
                                diagnostics IS NOT NULL AS has_diagnostics \
                         FROM feedback \
                         WHERE user_id = $1 \
                           AND ($2::timestamptz IS NULL OR (created_at, id) > ($2, $3)) \
                         ORDER BY created_at, id LIMIT $4",
                    )
                    .bind(self.user_id)
                    .bind(after.map(|(at, _)| at))
                    .bind(after.map(|(_, id)| id))
                    .bind(PAGE)
                    .fetch_all(&self.db),
                )
                .map_err(S::Error::custom)?;
            let Some(last) = page.last() else {
                break;
            };
            after = Some((last.created_at, last.id));
            let full = page.len() as i64 == PAGE;
            let ids: Vec<Uuid> = page.iter().map(|entry| entry.id).collect();
            let messages: Vec<FeedbackMessageRow> = self
                .handle
                .block_on(
                    sqlx::query_as(
                        "SELECT feedback_id, author_kind, body, created_at \
                         FROM feedback_messages WHERE feedback_id = ANY($1) \
                         ORDER BY created_at, id",
                    )
                    .bind(&ids)
                    .fetch_all(&self.db),
                )
                .map_err(S::Error::custom)?;
            for entry in page {
                let thread: Vec<Value> = messages
                    .iter()
                    .filter(|message| message.feedback_id == entry.id)
                    .map(|message| {
                        let from = if message.author_kind == "operator" {
                            "operators"
                        } else {
                            "you"
                        };
                        json!({
                            "from": from,
                            "text": message.body,
                            "created_at": message.created_at,
                        })
                    })
                    .collect();
                let image = entry
                    .image_type
                    .as_deref()
                    .filter(|_| self.copied.contains(&entry.id))
                    .map(|content_type| feedback_image_path(entry.id, content_type));
                let diagnostics: Option<Value> = if entry.has_diagnostics {
                    self.handle
                        .block_on(
                            sqlx::query_scalar("SELECT diagnostics FROM feedback WHERE id = $1")
                                .bind(entry.id)
                                .fetch_optional(&self.db),
                        )
                        .map_err(S::Error::custom)?
                        .flatten()
                } else {
                    None
                };
                seq.serialize_element(&json!({
                    "id": entry.id,
                    "kind": entry.kind,
                    "status": entry.status,
                    "created_at": entry.created_at,
                    "text": entry.body,
                    "context": {
                        "client": entry.client,
                        "os": entry.os,
                        "app_version": entry.app_version,
                        "locale": entry.locale,
                        "page": entry.page,
                    },
                    "image": image,
                    "diagnostics": diagnostics,
                    "messages": thread,
                }))?;
            }
            if !full {
                break;
            }
        }
        seq.end()
    }
}

/// Where a sent file goes in the archive.
fn file_path(id: Uuid, filename: &str) -> String {
    format!("files/{id}/{}", safe_file_name(filename))
}

/// One `messages/…/{channel}.json`.
#[derive(Serialize)]
struct ChannelFile<'a> {
    channel: Value,
    messages: MessagePages<'a>,
}

/// The person's messages in one channel, in `(created_at, id)` order, read
/// from the database page by page while they are serialized. A file's
/// `path` is set when it was copied into the archive (`copied`).
struct MessagePages<'a> {
    db: PgPool,
    handle: Handle,
    user_id: Uuid,
    channel_id: Uuid,
    copied: &'a HashSet<Uuid>,
}

impl Serialize for MessagePages<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        let mut after: Option<(DateTime<Utc>, Uuid)> = None;
        loop {
            let page: Vec<MessageRow> = self
                .handle
                .block_on(
                    // As the person reads them: with their own text of a
                    // message they edited for themselves under a block (GEL-21).
                    sqlx::query_as(concat!(
                        "SELECT id, created_at, COALESCE(sender_only_edited_at, edited_at) AS edited_at, \
                                COALESCE(sender_only_content, content) AS content, reply_to, gif, system, ",
                        crate::messages::polls::poll_json!("1"),
                        " AS poll, ",
                        crate::messages::forwards::forward_json!("1"),
                        " AS forward \
                         FROM messages m \
                         WHERE author_id = $1 AND channel_id = $2 \
                           AND ($3::timestamptz IS NULL OR (created_at, id) > ($3, $4)) \
                         ORDER BY created_at, id LIMIT $5",
                    ))
                    .bind(self.user_id)
                    .bind(self.channel_id)
                    .bind(after.map(|(at, _)| at))
                    .bind(after.map(|(_, id)| id))
                    .bind(PAGE)
                    .fetch_all(&self.db),
                )
                .map_err(S::Error::custom)?;
            let Some(last) = page.last() else {
                break;
            };
            after = Some((last.created_at, last.id));
            let full = page.len() as i64 == PAGE;
            let ids: Vec<Uuid> = page.iter().map(|message| message.id).collect();
            let files: Vec<AttachmentRow> = self
                .handle
                .block_on(
                    sqlx::query_as(
                        "SELECT a.id, a.message_id, a.filename, a.content_type, a.size_bytes, \
                                a.spoiler, a.duration_ms, a.waveform, \
                                CASE WHEN m.sender_only_descriptions ? a.id::text \
                                     THEN m.sender_only_descriptions ->> a.id::text \
                                     ELSE a.description END AS description \
                         FROM attachments a JOIN messages m ON m.id = a.message_id \
                         WHERE a.message_id = ANY($1) AND a.uploader_id = $2 \
                         ORDER BY a.created_at, a.id",
                    )
                    .bind(&ids)
                    .bind(self.user_id)
                    .fetch_all(&self.db),
                )
                .map_err(S::Error::custom)?;
            for message in page {
                let attachments: Vec<Value> = files
                    .iter()
                    .filter(|file| file.message_id == message.id)
                    .map(|file| {
                        let path = file_path(file.id, &file.filename);
                        json!({
                            "id": file.id,
                            "filename": file.filename,
                            "content_type": file.content_type,
                            "size_bytes": file.size_bytes,
                            "description": file.description,
                            "spoiler": file.spoiler,
                            "voice": Option::<Voice>::from(file.voice.clone()),
                            "path": self.copied.contains(&file.id).then_some(path),
                        })
                    })
                    .collect();
                seq.serialize_element(&json!({
                    "id": message.id,
                    "created_at": message.created_at,
                    "edited_at": message.edited_at,
                    "content": message.content,
                    "reply_to": message.reply_to,
                    "gif": message.gif.map(|gif| gif.0),
                    "poll": message.poll.map(|poll| poll.0),
                    "system": message.system.map(|system| system.0),
                    "forward": message.forward.map(|forward| forward.0),
                    "attachments": attachments,
                }))?;
            }
            if !full {
                break;
            }
        }
        seq.end()
    }
}

/// Every reaction the person gave, read page by page while serialized.
struct ReactionPages {
    db: PgPool,
    handle: Handle,
    user_id: Uuid,
}

impl Serialize for ReactionPages {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        let mut after = (Uuid::nil(), String::new());
        loop {
            let page: Vec<ReactionRow> = self
                .handle
                .block_on(
                    sqlx::query_as(
                        "SELECT r.message_id, m.channel_id, r.emoji \
                         FROM message_reactions r JOIN messages m ON m.id = r.message_id \
                         WHERE r.user_id = $1 AND (r.message_id, r.emoji) > ($2, $3) \
                         ORDER BY r.message_id, r.emoji LIMIT $4",
                    )
                    .bind(self.user_id)
                    .bind(after.0)
                    .bind(&after.1)
                    .bind(PAGE)
                    .fetch_all(&self.db),
                )
                .map_err(S::Error::custom)?;
            let full = page.len() as i64 == PAGE;
            if let Some(last) = page.last() {
                after = (last.message_id, last.emoji.clone());
            }
            for reaction in &page {
                seq.serialize_element(reaction)?;
            }
            if !full {
                break;
            }
        }
        seq.end()
    }
}

/// Every whiteboard element of the person, read page by page while
/// serialized.
struct WhiteboardPages {
    db: PgPool,
    handle: Handle,
    user_id: Uuid,
}

impl WhiteboardPages {
    fn page(
        &self,
        after: (Uuid, Uuid),
        limit: i64,
    ) -> impl Future<Output = Result<Vec<whiteboard::Exported>, sqlx::Error>> {
        whiteboard::drawn_by(&self.db, self.user_id, after, limit)
    }
}

impl Serialize for WhiteboardPages {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        let mut after = (Uuid::nil(), Uuid::nil());
        loop {
            let page = self
                .handle
                .block_on(self.page(after, PAGE))
                .map_err(S::Error::custom)?;
            for element in &page {
                seq.serialize_element(element)?;
            }
            match page.last() {
                Some(last) if page.len() as i64 == PAGE => after = (last.server_id, last.id),
                _ => break,
            }
        }
        seq.end()
    }
}

/// Every vote the person has in a poll, read page by page while serialized.
struct PollVotePages {
    db: PgPool,
    handle: Handle,
    user_id: Uuid,
}

impl Serialize for PollVotePages {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        let mut after = (Uuid::nil(), 0i16);
        loop {
            let page: Vec<PollVoteRow> = self
                .handle
                .block_on(
                    sqlx::query_as(
                        "SELECT v.message_id, m.channel_id, v.idx, a.text AS answer, v.created_at \
                         FROM poll_votes v JOIN messages m ON m.id = v.message_id \
                         JOIN poll_answers a ON a.message_id = v.message_id AND a.idx = v.idx \
                         WHERE v.user_id = $1 AND (v.message_id, v.idx) > ($2, $3) \
                         ORDER BY v.message_id, v.idx LIMIT $4",
                    )
                    .bind(self.user_id)
                    .bind(after.0)
                    .bind(after.1)
                    .bind(PAGE)
                    .fetch_all(&self.db),
                )
                .map_err(S::Error::custom)?;
            let full = page.len() as i64 == PAGE;
            if let Some(last) = page.last() {
                after = (last.message_id, last.idx);
            }
            for vote in &page {
                seq.serialize_element(vote)?;
            }
            if !full {
                break;
            }
        }
        seq.end()
    }
}

/// The file extension of an uploaded profile image's stored type.
fn image_extension(content_type: &str) -> &'static str {
    match content_type {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "bin",
    }
}

/// A file name that is safe as one path part on every system: path
/// separators, characters Windows forbids and control characters become
/// `_`, it is cut to 200 bytes, leading and trailing dots and spaces go,
/// and a Windows device name gets a leading `_`. The same rules as the
/// native app's downloads (`safe_file_name` there).
pub fn safe_file_name(name: &str) -> String {
    let mut bytes = 0;
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= 200
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim_start_matches('.');
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if cleaned.is_empty() {
        "file".to_owned()
    } else if reserved {
        format!("_{cleaned}")
    } else {
        cleaned.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_cannot_leave_their_folder() {
        assert_eq!(safe_file_name("cat.png"), "cat.png");
        assert_eq!(safe_file_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(safe_file_name("a\\b/c"), "a_b_c");
        assert_eq!(safe_file_name("line\nbreak\u{0}.txt"), "line_break_.txt");
        assert_eq!(safe_file_name(".."), "file");
        assert_eq!(safe_file_name("   "), "file");
        assert_eq!(safe_file_name("con.txt"), "_con.txt");
        assert_eq!(safe_file_name("Grüße.pdf"), "Grüße.pdf");
        assert!(safe_file_name(&"ä".repeat(300)).len() <= 200);
    }

    #[test]
    fn profile_images_keep_their_type_as_extension() {
        assert_eq!(image_extension("image/png"), "png");
        assert_eq!(image_extension("image/jpeg"), "jpg");
        assert_eq!(image_extension("image/webp"), "webp");
        assert_eq!(image_extension("application/octet-stream"), "bin");
    }
}
