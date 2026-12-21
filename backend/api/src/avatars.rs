//! Uploaded profile images: avatars (#208) and profile card banners. The
//! browser sends a small, already scaled image; the API keeps it in the
//! object store and serves the bytes itself, so viewers never contact a
//! foreign host and MinIO stays off the image path. The profile stores
//! `/api/avatars/{user}/{file}` or `/api/banners/{user}/{file}`; each
//! upload gets a new file name, so a URL never changes its content.
//!
//! Who may download: any signed-in account may load someone's current
//! avatar, as with names, because avatars travel with message authors, ban
//! lists and other places that outlive a shared server. A replaced avatar
//! ([`recent`], GEL-332) is its owner's alone. A banner appears only on the
//! profile card, so it follows the card's rule (`user::card_visible`).
//! Both are checked for their declared pixel size on upload and again on
//! download (`image_size`), so no viewer decodes an oversized image.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::HeaderValue;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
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

pub mod recent;

use recent::RecentAvatar;

/// The web client sends 256×256 WebP, JPEG or PNG, far below this.
pub const MAX_BYTES: usize = 512 * 1024;
/// The web client sends 960×320 WebP or JPEG.
pub const BANNER_MAX_BYTES: usize = 1024 * 1024;
/// Largest accepted size in pixels: what the web client produces
/// (`web/src/auth/avatarImage.ts`), smaller is fine.
pub const AVATAR_MAX_EDGE: u32 = 256;
pub const BANNER_MAX_WIDTH: u32 = 960;
pub const BANNER_MAX_HEIGHT: u32 = 320;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Avatar,
    Banner,
}

impl ImageKind {
    const ALL: [Self; 2] = [Self::Avatar, Self::Banner];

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
    pub fn parse(self, url: &str) -> Option<(Uuid, Uuid)> {
        let (user, file) = url.strip_prefix(self.url_prefix())?.split_once('/')?;
        Some((Uuid::parse_str(user).ok()?, Uuid::parse_str(file).ok()?))
    }

    fn url_for(self, user: Uuid, file: Uuid) -> String {
        format!("{}{user}/{file}", self.url_prefix())
    }

    /// Width and height an image of this kind may declare.
    fn max_size(self) -> (u32, u32) {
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

    /// The object behind `url` if it is `user`'s own upload of this kind;
    /// `None` for a link or someone else's path.
    pub(crate) fn owned_object_key(self, user: Uuid, url: &str) -> Option<String> {
        self.parse(url)
            .filter(|(owner, _)| *owner == user)
            .map(|(owner, file)| self.object_key(owner, file))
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
    let avatars = Router::new()
        .route("/api/me/avatar", put(upload_avatar))
        .route("/api/avatars/{user}/{file}", get(download_avatar))
        .merge(recent::router())
        .layer(DefaultBodyLimit::max(MAX_BYTES));
    let banners = Router::new()
        .route("/api/me/banner", put(upload_banner))
        .route("/api/banners/{user}/{file}", get(download_banner))
        .layer(DefaultBodyLimit::max(BANNER_MAX_BYTES));
    avatars.merge(banners)
}

/// `/api/avatars/{user}/{file}` with both parts as UUIDs, else `None`.
pub fn parse_url(url: &str) -> Option<(Uuid, Uuid)> {
    ImageKind::Avatar.parse(url)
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

async fn upload_avatar(
    state: State<AppState>,
    current: CurrentUser,
    body: Bytes,
) -> Result<Json<User>, ApiError> {
    upload(ImageKind::Avatar, state, current, body).await
}

async fn upload_banner(
    state: State<AppState>,
    current: CurrentUser,
    body: Bytes,
) -> Result<Json<User>, ApiError> {
    upload(ImageKind::Banner, state, current, body).await
}

async fn upload(
    kind: ImageKind,
    State(state): State<AppState>,
    CurrentUser(current): CurrentUser,
    body: Bytes,
) -> Result<Json<User>, ApiError> {
    let content_type = sniff(&body)
        .ok_or_else(|| ApiError::BadRequest("image must be PNG, JPEG or WebP".into()))?;
    // A small file can declare a huge canvas (decompression bomb); only
    // what the header proves to be within the client's size is stored.
    if !kind.fits(&body) {
        let (width, height) = kind.max_size();
        return Err(ApiError::BadRequest(format!(
            "image must be at most {width}x{height} pixels"
        )));
    }
    // The bytes count against the daily upload quota before anything is
    // stored, so a denied upload leaves nothing behind.
    limits::consume_upload_quota(
        &state,
        &mut *state.db.acquire().await?,
        current.id,
        body.len() as i64,
    )
    .await?;
    let file = Uuid::new_v4();
    let key = kind.object_key(current.id, file);
    // Durable intent first: if the request dies after the PUT (client
    // abort, crash, failed update), the cleanup worker removes the object.
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, next_attempt, retain_until) \
         VALUES ($1, now() + $2 * interval '1 second', now() + $2 * interval '1 second')",
    )
    .bind(&key)
    .bind(PENDING_SECS)
    .execute(&state.db)
    .await?;
    // A failed PUT may still land (a client-side timeout does not stop
    // MinIO), so its pending cleanup row stays: the worker deletes the key
    // once it is due. No immediate delete, which would withdraw the row.
    state
        .store
        .put(&key, content_type, body.to_vec())
        .await
        .map_err(store_internal)?;
    let patch = kind.patch(kind.url_for(current.id, file));
    match save_profile(&state, current.id, &patch, NewImage::Upload(&key)).await? {
        Some(updated) => Ok(Json(updated)),
        None => Err(ApiError::Unauthenticated),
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
    /// A new upload at this object key.
    Upload(&'a str),
    /// A recent avatar made current again; it must still be in the list.
    Recent(RecentAvatar),
}

/// Updates the profile and moves on the uploads that this update really
/// replaced (as returned by the locked `UPDATE`, not as read at request
/// start), so overlapping writes never delete the object that stays.
/// A replaced avatar becomes a recent one, unless the avatar was cleared;
/// a cleared avatar, a replaced banner and what the recent list pushes out
/// are deleted. Deletion is recorded in `storage_cleanup` before commit, so
/// a failed or interrupted delete is retried by the cleanup worker.
/// A [`NewImage::Upload`]'s pending cleanup is withdrawn in the same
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
        if let NewImage::Upload(key) = new {
            // `attempts = 0`: the worker has not started deleting it. The
            // claim statement in `attachments::cleanup::delete_pending`
            // increments `attempts` and nothing ever resets it, so a row
            // the worker has claimed once can never be withdrawn here.
            let kept =
                sqlx::query("DELETE FROM storage_cleanup WHERE object_key=$1 AND attempts=0")
                    .bind(key)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
            if kept == 0 {
                return Err(ApiError::Internal("avatar upload expired".into()));
            }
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
            && !recent::take(&mut tx, recent).await?
        {
            return Err(ApiError::NotFound);
        }
        let mut replaced = Vec::new();
        for kind in ImageKind::ALL {
            let (previous, current) = match kind {
                ImageKind::Avatar => (&row.previous_avatar_url, &row.user.avatar_url),
                ImageKind::Banner => (&row.previous_banner_url, &row.user.card.banner_url),
            };
            let Some((_, file)) = previous
                .as_deref()
                .filter(|previous| current.as_deref() != Some(*previous))
                .and_then(|previous| kind.parse(previous))
                .filter(|(owner, _)| *owner == user_id)
            else {
                continue;
            };
            if kind == ImageKind::Avatar && current.is_some() {
                let pushed = recent::keep(&mut tx, RecentAvatar { user_id, file }).await?;
                replaced.extend(pushed.into_iter().flat_map(RecentAvatar::object_keys));
            } else {
                replaced.push(kind.object_key(user_id, file));
            }
        }
        for key in &replaced {
            queue_cleanup(&mut tx, key).await?;
        }
        Ok(Some((tx, row.user, replaced)))
    }
    .await;
    let (tx, updated, replaced) = match staged {
        Ok(Some(staged)) => staged,
        // Rolled back: the profile does not point at the new object.
        Ok(None) | Err(_) => {
            if let NewImage::Upload(key) = new {
                discard(state, key).await;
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
        ImageKind::Avatar => viewer.id == user || is_current_avatar(&state, user, file).await?,
        ImageKind::Banner => user::card_visible(&state.db, viewer.id, user).await?,
    };
    if !visible {
        return Err(ApiError::NotFound);
    }
    let (width, height) = kind.max_size();
    stored_image(&state, &kind.object_key(user, file), width, height).await
}

/// Whether `file` is `user`'s avatar now, not a recent one or an upload in
/// progress.
async fn is_current_avatar(state: &AppState, user: Uuid, file: Uuid) -> Result<bool, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND avatar_url = $2)")
            .bind(user)
            .bind(ImageKind::Avatar.url_for(user, file))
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
    let (_, bytes) = match state.store.fetch(key).await {
        Ok(object) => object,
        Err(StoreError::NotFound) => return Err(ApiError::NotFound),
        Err(err) => return Err(store_internal(err)),
    };
    // Served under our own origin: only what the bytes prove, never the
    // stored header, and no sniffing by the browser.
    let content_type = sniff(&bytes).ok_or(ApiError::NotFound)?;
    if !crate::image_size::fits(&bytes, max_width, max_height) {
        return Err(ApiError::NotFound);
    }
    Ok((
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
        .into_response())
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
        let url_for = |user, file| ImageKind::Avatar.url_for(user, file);
        assert_eq!(parse_url(&url_for(user, file)), Some((user, file)));
        let banner = ImageKind::Banner.url_for(user, file);
        assert_eq!(parse_banner_url(&banner), Some((user, file)));
        assert_eq!(parse_url(&banner), None, "a banner is not an avatar");
        assert_eq!(parse_banner_url(&url_for(user, file)), None);
        assert_eq!(
            ImageKind::Banner.object_key(user, file),
            format!("banners/{user}/{file}")
        );
        assert_eq!(parse_url("https://example.com/api/avatars/a/b"), None);
        assert_eq!(parse_url(&format!("/api/avatars/{user}")), None);
        assert_eq!(parse_url(&format!("/api/avatars/{user}/{file}/x")), None);
        assert_eq!(parse_url(&format!("/api/avatars/{user}/../{file}")), None);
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
