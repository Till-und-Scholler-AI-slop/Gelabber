//! Uploaded profile images: avatars (#208) and profile card banners. The
//! browser sends a small, already scaled image; the API keeps it in the
//! object store and serves the bytes itself, so viewers never contact a
//! foreign host and MinIO stays off the image path. The profile stores
//! `/api/avatars/{user}/{file}` or `/api/banners/{user}/{file}`; each
//! upload gets a new file name, so a URL never changes its content. An
//! animated avatar ([`animated`], GEL-330) has a version-8 UUID as its file
//! name: its path serves a still of its first frame, `…/{file}/animated` the
//! animation ([`UploadedAvatar`]).
//!
//! Who may download: any signed-in account may load someone's current
//! avatar, as with names, because avatars travel with message authors, ban
//! lists and other places that outlive a shared server. A replaced avatar
//! ([`recent`], GEL-332) is its owner's alone. A banner appears only on the
//! profile card, so it follows the card's rule (`user::whole_card_visible`).
//! Both are checked for their declared pixel size on upload and again on
//! download (`image_size`), so no viewer decodes an oversized image.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, put};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::session::{CurrentUser, PassiveUser};
use crate::auth::user::{self, ProfilePatch, User};
use crate::auth::username;
use crate::error::ApiError;
use crate::limits;
use crate::state::AppState;
use crate::storage::StoreError;

pub mod animated;
pub mod recent;

/// The web client sends 256×256 WebP, JPEG or PNG, far below this.
pub const MAX_BYTES: usize = 512 * 1024;
/// The web client sends 960×320 WebP or JPEG.
pub const BANNER_MAX_BYTES: usize = 1024 * 1024;
/// Largest accepted size in pixels: what the web client produces
/// (`web/src/auth/avatarImage.ts`), smaller is fine.
pub const AVATAR_MAX_EDGE: u32 = 256;
pub const BANNER_MAX_WIDTH: u32 = 960;
pub const BANNER_MAX_HEIGHT: u32 = 320;

/// An uploaded avatar, current or recent: the still `avatars/{user}/{file}`
/// and, for an animated one, the animation `avatars/{user}/{file}/animated`.
/// Its URL is `/api/avatars/{user}/{file}` either way, the shape v0.28
/// clients accept, and serves the still. What marks an animated one is its
/// file name: a version-8 UUID (RFC 9562, custom), where every other upload
/// has a random version-4 one. Clients read the version digit to find the
/// animation (`web/src/auth/avatarUrl.ts`, `desktop/ui/src/screens/settings/profile.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadedAvatar {
    pub user_id: Uuid,
    pub file: Uuid,
}

/// The UUID version that marks an animated avatar's file name.
const ANIMATED_VERSION: usize = 8;

impl UploadedAvatar {
    /// A new upload of `user_id`'s, with a random file name that says
    /// whether it is `animated`.
    pub fn new(user_id: Uuid, animated: bool) -> Self {
        let random = Uuid::new_v4();
        let file = if animated {
            uuid::Builder::from_custom_bytes(random.into_bytes()).into_uuid()
        } else {
            random
        };
        Self { user_id, file }
    }

    /// `/api/avatars/{user}/{file}` with both parts as UUIDs; else `None`.
    pub fn parse(url: &str) -> Option<Self> {
        let (user_id, file) = ImageKind::Avatar.parse(url)?;
        Some(Self { user_id, file })
    }

    pub fn url(self) -> String {
        ImageKind::Avatar.url_for(self.user_id, self.file)
    }

    /// Whether there is an animation besides the still.
    pub fn animated(self) -> bool {
        self.file.get_version_num() == ANIMATED_VERSION
    }

    fn still_key(self) -> String {
        ImageKind::Avatar.object_key(self.user_id, self.file)
    }

    fn animation_key(self) -> String {
        format!("{}/animated", self.still_key())
    }

    /// Every stored object, each with what an export appends to its name:
    /// the still, then the animation.
    pub fn objects(self) -> Vec<(String, &'static str)> {
        let mut objects = vec![(self.still_key(), "")];
        if self.animated() {
            objects.push((self.animation_key(), "-animated"));
        }
        objects
    }

    /// Every stored object.
    pub fn object_keys(self) -> Vec<String> {
        self.objects().into_iter().map(|(key, _)| key).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Avatar,
    Banner,
}

impl ImageKind {
    fn url_prefix(self) -> &'static str {
        match self {
            Self::Avatar => "/api/avatars/",
            Self::Banner => "/api/banners/",
        }
    }

    fn key_prefix(self) -> &'static str {
        match self {
            Self::Avatar => "avatars",
            Self::Banner => "banners",
        }
    }

    /// `{prefix}{user}/{file}` with both parts as UUIDs, else `None`.
    fn parse(self, url: &str) -> Option<(Uuid, Uuid)> {
        let (user, file) = url.strip_prefix(self.url_prefix())?.split_once('/')?;
        Some((Uuid::parse_str(user).ok()?, Uuid::parse_str(file).ok()?))
    }

    fn url_for(self, user: Uuid, file: Uuid) -> String {
        format!("{}{user}/{file}", self.url_prefix())
    }

    /// Width and height an image of this kind may declare.
    pub(crate) fn max_size(self) -> (u32, u32) {
        match self {
            Self::Avatar => (AVATAR_MAX_EDGE, AVATAR_MAX_EDGE),
            Self::Banner => (BANNER_MAX_WIDTH, BANNER_MAX_HEIGHT),
        }
    }

    /// The bytes' declared size fits this kind (see `image_size`).
    fn fits(self, bytes: &[u8]) -> bool {
        let (width, height) = self.max_size();
        crate::image_size::fits(bytes, width, height)
    }

    fn object_key(self, user: Uuid, file: Uuid) -> String {
        format!("{}/{user}/{file}", self.key_prefix())
    }

    /// The objects behind `url` if it is `user`'s own upload of this kind,
    /// as [`UploadedAvatar::objects`] names them; none for a link or someone
    /// else's path.
    pub(crate) fn owned_objects(self, user: Uuid, url: &str) -> Vec<(String, &'static str)> {
        match self {
            Self::Avatar => UploadedAvatar::parse(url)
                .filter(|avatar| avatar.user_id == user)
                .map(UploadedAvatar::objects)
                .unwrap_or_default(),
            Self::Banner => self
                .parse(url)
                .filter(|(owner, _)| *owner == user)
                .map(|(owner, file)| vec![(self.object_key(owner, file), "")])
                .unwrap_or_default(),
        }
    }

    /// The types an upload of this kind may have, for its error.
    fn accepted_types(self) -> &'static str {
        match self {
            Self::Avatar => "PNG, JPEG, WebP or GIF",
            Self::Banner => "PNG, JPEG or WebP",
        }
    }

    /// The type of an upload of a still image of this kind, or why it is
    /// refused. A small file can declare a huge canvas (decompression bomb);
    /// only what the header proves to be within the client's size passes.
    pub(crate) fn checked(self, bytes: &[u8]) -> Result<&'static str, ApiError> {
        let content_type = sniff(bytes).ok_or_else(|| {
            ApiError::BadRequest(format!("image must be {}", self.accepted_types()))
        })?;
        if !self.fits(bytes) {
            let (width, height) = self.max_size();
            return Err(ApiError::BadRequest(format!(
                "image must be at most {width}x{height} pixels"
            )));
        }
        Ok(content_type)
    }

    fn patch(self, url: String) -> ProfilePatch {
        match self {
            Self::Avatar => ProfilePatch {
                avatar_url: Some(Some(url)),
                ..ProfilePatch::default()
            },
            Self::Banner => ProfilePatch {
                banner_url: Some(Some(url)),
                ..ProfilePatch::default()
            },
        }
    }
}

pub fn router() -> Router<AppState> {
    // An animated avatar may be larger than a still; `upload_avatar` keeps
    // stills to `MAX_BYTES`.
    let upload = Router::new()
        .route("/api/me/avatar", put(upload_avatar))
        .layer(DefaultBodyLimit::max(animated::MAX_BYTES));
    let avatars = Router::new()
        .route("/api/avatars/{user}/{file}", get(download_avatar))
        .route(
            "/api/avatars/{user}/{file}/animated",
            get(animated::download),
        )
        .merge(recent::router())
        .layer(DefaultBodyLimit::max(MAX_BYTES))
        .merge(upload);
    let banners = Router::new()
        .route("/api/me/banner", put(upload_banner))
        .route("/api/banners/{user}/{file}", get(download_banner))
        .layer(DefaultBodyLimit::max(BANNER_MAX_BYTES));
    avatars.merge(banners)
}

/// `/api/banners/{user}/{file}` with both parts as UUIDs, else `None`.
pub fn parse_banner_url(url: &str) -> Option<(Uuid, Uuid)> {
    ImageKind::Banner.parse(url)
}

/// The type comes from the bytes, never from the request header. No SVG:
/// it can carry script.
pub(crate) fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// A GIF or an animated WebP goes to [`animated::upload`]; anything else is
/// a still, at most [`MAX_BYTES`] as before animated avatars raised the
/// route's body limit.
async fn upload_avatar(
    State(state): State<AppState>,
    CurrentUser(current): CurrentUser,
    body: Bytes,
) -> Result<Response, ApiError> {
    let updated = if crate::image_size::is_animation(&body) {
        animated::upload(&state, current.id, body).await?
    } else if body.len() > MAX_BYTES {
        return Ok(StatusCode::PAYLOAD_TOO_LARGE.into_response());
    } else {
        upload(ImageKind::Avatar, &state, current.id, body).await?
    };
    Ok(updated.into_response())
}

async fn upload_banner(
    State(state): State<AppState>,
    CurrentUser(current): CurrentUser,
    body: Bytes,
) -> Result<Json<User>, ApiError> {
    upload(ImageKind::Banner, &state, current.id, body).await
}

async fn upload(
    kind: ImageKind,
    state: &AppState,
    user_id: Uuid,
    body: Bytes,
) -> Result<Json<User>, ApiError> {
    let content_type = kind.checked(&body)?;
    consume_quota(state, user_id, body.len()).await?;
    let file = Uuid::new_v4();
    let objects = vec![(kind.object_key(user_id, file), content_type, body.to_vec())];
    store(
        state,
        user_id,
        objects,
        kind.patch(kind.url_for(user_id, file)),
    )
    .await
}

/// The bytes count against the daily upload quota before anything is
/// stored, so a denied upload leaves nothing behind.
pub(crate) async fn consume_quota(
    state: &AppState,
    user_id: Uuid,
    len: usize,
) -> Result<(), ApiError> {
    limits::consume_upload_quota(state, &mut *state.db.acquire().await?, user_id, len as i64).await
}

/// Stores a new upload's objects (key, type, bytes) and points the profile
/// at them with `patch`.
async fn store(
    state: &AppState,
    user_id: Uuid,
    objects: Vec<(String, &'static str, Vec<u8>)>,
    patch: ProfilePatch,
) -> Result<Json<User>, ApiError> {
    let keys = put_pending(state, objects).await?;
    match save_profile(state, user_id, &patch, NewImage::Upload(&keys)).await? {
        Some(updated) => Ok(Json(updated)),
        None => Err(ApiError::Unauthenticated),
    }
}

/// Stores a new upload's objects (key, type, bytes), each with a pending
/// cleanup, and returns their keys. The transaction that shows them takes
/// the cleanups back ([`withdraw_pending`]).
pub(crate) async fn put_pending(
    state: &AppState,
    objects: Vec<(String, &'static str, Vec<u8>)>,
) -> Result<Vec<String>, ApiError> {
    let keys: Vec<String> = objects.iter().map(|(key, _, _)| key.clone()).collect();
    // Durable intent first: if the request dies after a PUT (client abort,
    // crash, failed update), the cleanup worker removes the objects.
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, next_attempt, retain_until) \
         SELECT key, now() + $2 * interval '1 second', now() + $2 * interval '1 second' \
         FROM unnest($1::text[]) AS key",
    )
    .bind(&keys)
    .bind(PENDING_SECS)
    .execute(&state.db)
    .await?;
    // A failed PUT may still land (a client-side timeout does not stop
    // MinIO), so its pending cleanup row stays: the worker deletes the key
    // once it is due. No immediate delete, which would withdraw the row.
    for (key, content_type, bytes) in objects {
        state
            .store
            .put(&key, content_type, bytes)
            .await
            .map_err(store_internal)?;
    }
    Ok(keys)
}

/// Takes back the pending cleanups of an upload in the transaction that
/// shows it, or fails when the worker has started on one.
pub(crate) async fn withdraw_pending(
    conn: &mut PgConnection,
    keys: &[String],
) -> Result<(), ApiError> {
    // `attempts = 0`: the worker has not started deleting it. The claim
    // statement in `attachments::cleanup::delete_pending` increments
    // `attempts` and nothing ever resets it, so a row the worker has claimed
    // once can never be withdrawn here.
    let kept = sqlx::query("DELETE FROM storage_cleanup WHERE object_key = ANY($1) AND attempts=0")
        .bind(keys)
        .execute(conn)
        .await?
        .rows_affected();
    if kept == keys.len() as u64 {
        Ok(())
    } else {
        Err(ApiError::Internal("image upload expired".into()))
    }
}

/// How long an upload may take from its PUT to the profile update before
/// the cleanup worker treats it as abandoned.
pub(crate) const PENDING_SECS: f64 = 600.0;

/// Where a profile update's new image comes from.
#[derive(Debug, Clone, Copy)]
pub enum NewImage<'a> {
    /// The profile form: a link, clearing, or no new image at all.
    Form,
    /// A new upload with these object keys.
    Upload(&'a [String]),
    /// A recent avatar made current again; it must still be in the list.
    Recent(UploadedAvatar),
}

/// Updates the profile and moves on the uploads that this update really
/// replaced (as returned by the locked `UPDATE`, not as read at request
/// start), so overlapping writes never delete the object that stays.
/// A replaced avatar becomes a recent one, unless the avatar was cleared;
/// a cleared avatar, a replaced banner and what the recent list pushes out
/// are deleted. Deletion is recorded in `storage_cleanup` before commit, so
/// a failed or interrupted delete is retried by the cleanup worker.
/// A [`NewImage::Upload`]'s pending cleanups are withdrawn in the same
/// transaction that points the profile at it; a [`NewImage::Recent`] that
/// is no longer in the list is `NotFound`, and nothing changes.
/// Another user's path is never touched. After the commit, the person's
/// servers and DM peers learn of the change ([`crate::profile::publish_changed`]).
pub async fn save_profile(
    state: &AppState,
    user_id: Uuid,
    patch: &ProfilePatch,
    new: NewImage<'_>,
) -> Result<Option<User>, ApiError> {
    let staged = async {
        let mut tx = state.db.begin().await?;
        if let NewImage::Upload(keys) = new {
            withdraw_pending(&mut tx, keys).await?;
        }
        if let Some(username) = &patch.username {
            username::change(&mut tx, user_id, username).await?;
        } else if patch.keep_username {
            username::keep(&mut tx, user_id).await?;
        }
        // Under the row lock the `UPDATE` takes, before the list's rows.
        let Some(row) = user::update_profile(&mut *tx, user_id, patch).await? else {
            return Ok(None);
        };
        if let NewImage::Recent(recent) = new
            && recent::take(&mut tx, user_id, recent.file).await?.is_none()
        {
            return Err(ApiError::NotFound);
        }
        let replaced_by = |previous: &Option<String>, current: &Option<String>| {
            previous
                .clone()
                .filter(|previous| current.as_ref() != Some(previous))
        };
        let mut replaced = Vec::new();
        let previous_avatar = replaced_by(&row.previous_avatar_url, &row.user.avatar_url)
            .and_then(|url| UploadedAvatar::parse(&url))
            .filter(|avatar| avatar.user_id == user_id);
        if let Some(previous) = previous_avatar {
            if row.user.avatar_url.is_some() {
                let pushed = recent::keep(&mut tx, previous).await?;
                replaced.extend(pushed.into_iter().flat_map(UploadedAvatar::object_keys));
            } else {
                replaced.extend(previous.object_keys());
            }
        }
        if let Some(url) = replaced_by(&row.previous_banner_url, &row.user.card.banner_url) {
            let objects = ImageKind::Banner.owned_objects(user_id, &url);
            replaced.extend(objects.into_iter().map(|(key, _)| key));
        }
        for key in &replaced {
            queue_cleanup(&mut tx, key).await?;
        }
        Ok(Some((tx, row.user, replaced)))
    }
    .await;
    let (tx, updated, replaced) = match staged {
        Ok(Some(staged)) => staged,
        // Rolled back: the profile does not point at the new objects.
        Ok(None) | Err(_) => {
            if let NewImage::Upload(keys) = new {
                for key in keys {
                    discard(state, key).await;
                }
            }
            return staged.map(|_| None);
        }
    };
    // A commit error is ambiguous: keep the new object; if the commit did
    // not happen its pending cleanup is still there.
    tx.commit().await?;
    for key in replaced {
        discard(state, &key).await;
    }
    crate::profile::publish_changed(state, &updated).await;
    Ok(Some(updated))
}

/// Records that `key` is to be deleted, at once. Call [`discard`] after
/// the commit; the cleanup worker retries what that misses.
pub(crate) async fn queue_cleanup(conn: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, retain_until) VALUES ($1, now()) \
         ON CONFLICT (object_key) DO UPDATE SET next_attempt = now()",
    )
    .bind(key)
    .execute(conn)
    .await?;
    Ok(())
}

/// Best-effort immediate delete; the `storage_cleanup` row recorded
/// before stays until the object is gone, so the worker retries failures.
pub(crate) async fn discard(state: &AppState, key: &str) {
    match state.store.delete(key).await {
        Ok(()) => {
            if let Err(err) =
                sqlx::query("DELETE FROM storage_cleanup WHERE object_key=$1 AND claim IS NULL")
                    .bind(key)
                    .execute(&state.db)
                    .await
            {
                tracing::warn!(error = %err, key, "avatar cleanup row not removed");
            }
        }
        Err(err) => tracing::warn!(error = %err, key, "avatar object not deleted; worker retries"),
    }
}

/// An avatar needs a session and is no use of it ([`PassiveUser`]): the
/// service worker fetches the sender's for a push's notification while
/// the app is closed (GEL-201).
async fn download_avatar(
    state: State<AppState>,
    PassiveUser(viewer): PassiveUser,
    path: Path<(String, String)>,
) -> Result<Response, ApiError> {
    download(ImageKind::Avatar, state, viewer, path).await
}

async fn download_banner(
    state: State<AppState>,
    CurrentUser(viewer): CurrentUser,
    path: Path<(String, String)>,
) -> Result<Response, ApiError> {
    download(ImageKind::Banner, state, viewer, path).await
}

async fn download(
    kind: ImageKind,
    State(state): State<AppState>,
    viewer: User,
    Path((user, file)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let (Ok(user), Ok(file)) = (Uuid::parse_str(&user), Uuid::parse_str(&file)) else {
        return Err(ApiError::NotFound);
    };
    let visible = match kind {
        ImageKind::Avatar => avatar_visible(&state, &viewer, user, file).await?,
        ImageKind::Banner => user::whole_card_visible(&state.db, viewer.id, user).await?,
    };
    if !visible {
        return Err(ApiError::NotFound);
    }
    let (width, height) = kind.max_size();
    stored_image(&state, &kind.object_key(user, file), width, height).await
}

/// Whether `viewer` may load `user`'s avatar `file`, still or animation:
/// its owner always, anyone else while it is `user`'s avatar now, not a
/// recent one or an upload in progress.
async fn avatar_visible(
    state: &AppState,
    viewer: &User,
    user: Uuid,
    file: Uuid,
) -> Result<bool, ApiError> {
    if viewer.id == user {
        return Ok(true);
    }
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND avatar_url = $2)")
            .bind(user)
            .bind(
                UploadedAvatar {
                    user_id: user,
                    file,
                }
                .url(),
            )
            .fetch_one(&state.db)
            .await?,
    )
}

/// Serves the image at `key`, whose bytes never change, unless it is larger
/// than `max_width`×`max_height`: uploads stored before the size check
/// (avatars since v0.6.1) are not trusted either.
pub(crate) async fn stored_image(
    state: &AppState,
    key: &str,
    max_width: u32,
    max_height: u32,
) -> Result<Response, ApiError> {
    let bytes = fetch(state, key).await?;
    // Served under our own origin: only what the bytes prove, never the
    // stored header, and no sniffing by the browser.
    let content_type = sniff(&bytes).ok_or(ApiError::NotFound)?;
    if !crate::image_size::fits(&bytes, max_width, max_height) {
        return Err(ApiError::NotFound);
    }
    Ok(immutable_image(content_type, bytes))
}

/// The bytes of the object at `key`; a missing one is `NotFound`.
async fn fetch(state: &AppState, key: &str) -> Result<Vec<u8>, ApiError> {
    match state.store.fetch(key).await {
        Ok((_, bytes)) => Ok(bytes),
        Err(StoreError::NotFound) => Err(ApiError::NotFound),
        Err(err) => Err(store_internal(err)),
    }
}

/// An image whose bytes never change, as `content_type` (which the caller
/// read from the bytes).
fn immutable_image(content_type: &'static str, bytes: Vec<u8>) -> Response {
    (
        [
            (CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (
                CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=31536000, immutable"),
            ),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ],
        bytes,
    )
        .into_response()
}

pub(crate) fn store_internal(err: StoreError) -> ApiError {
    match err {
        StoreError::Unconfigured => ApiError::Internal("object store is not configured".into()),
        other => ApiError::Internal(format!("object store: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_our_own_avatar_paths() {
        let user = Uuid::new_v4();
        let file = Uuid::new_v4();
        let parse_url = UploadedAvatar::parse;
        let still = UploadedAvatar {
            user_id: user,
            file,
        };
        let url = format!("/api/avatars/{user}/{file}");
        assert_eq!(still.url(), url);
        assert_eq!(parse_url(&url), Some(still));
        assert!(!still.animated());
        let banner = ImageKind::Banner.url_for(user, file);
        assert_eq!(parse_banner_url(&banner), Some((user, file)));
        assert_eq!(parse_url(&banner), None, "a banner is not an avatar");
        assert_eq!(parse_banner_url(&url), None);
        assert_eq!(
            ImageKind::Banner.object_key(user, file),
            format!("banners/{user}/{file}")
        );
        assert_eq!(parse_url("https://example.com/api/avatars/a/b"), None);
        assert_eq!(parse_url(&format!("/api/avatars/{user}")), None);
        assert_eq!(parse_url(&format!("/api/avatars/{user}/{file}/x")), None);
        assert_eq!(parse_url(&format!("/api/avatars/{user}/../{file}")), None);
        assert_eq!(parse_url(&format!("{url}/animated")), None);
        assert_eq!(parse_url(&format!("{url}?animated")), None);
    }

    #[test]
    fn an_animated_avatar_has_two_objects() {
        let user = Uuid::new_v4();
        let animated = UploadedAvatar::new(user, true);
        assert!(animated.animated());
        assert_eq!(UploadedAvatar::parse(&animated.url()), Some(animated));
        let file = animated.file;
        assert_eq!(
            animated.object_keys(),
            [
                format!("avatars/{user}/{file}"),
                format!("avatars/{user}/{file}/animated")
            ]
        );
        let still = UploadedAvatar::new(user, false);
        assert!(!still.animated());
        assert_eq!(
            still.object_keys(),
            [format!("avatars/{user}/{}", still.file)]
        );
        assert!(
            ImageKind::Avatar
                .owned_objects(Uuid::new_v4(), &animated.url())
                .is_empty()
        );
    }

    /// v0.28 clients (desktop `is_uploaded_avatar`, web `isUploadedAvatar`)
    /// take an avatar for an upload only when its path is two UUIDs and
    /// nothing else; otherwise their profile form calls it invalid and will
    /// not save (GEL-330 review). An animated avatar's URL must pass.
    #[test]
    fn an_animated_avatar_url_is_one_v0_28_clients_accept() {
        fn v0_28_uploaded(url: &str) -> bool {
            url.strip_prefix("/api/avatars/").is_some_and(|rest| {
                let mut parts = rest.split('/');
                matches!(
                    (parts.next(), parts.next(), parts.next()),
                    (Some(a), Some(b), None)
                        if Uuid::parse_str(a).is_ok() && Uuid::parse_str(b).is_ok()
                )
            })
        }
        for animated in [false, true] {
            let url = UploadedAvatar::new(Uuid::new_v4(), animated).url();
            assert!(v0_28_uploaded(&url), "{url}");
        }
    }

    #[test]
    fn sniffs_raster_images_only() {
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(sniff(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"), None);
        assert_eq!(sniff(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(sniff(b""), None);
    }
}
