//! The pictures of a server ([`ServerImage`]): its icon, instead of the
//! name's initials in the server rail, and its banner (GEL-130), behind the
//! name above the channel list and on the invite page. Same storage rules as
//! profile images (`crate::avatars`): the client sends a small, already
//! scaled image, the API keeps it in the object store under
//! `server-icons/{server}/{file}` or `server-banners/{server}/{file}` and
//! serves the bytes itself. Each upload gets a new file name, so a URL never
//! changes its content; a replaced or removed image is deleted through
//! `storage_cleanup`, also when the server itself is deleted.
//!
//! Setting or removing one needs `manage_server`. Any signed-in account may
//! download it, because invite previews show it to people who are not
//! members yet; the URL holds two random UUIDs. Without a session only a
//! working invite leads to its server's images
//! (`super::invite::public_picture`, GEL-123).

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::response::{Json, Response};
use axum::routing::{get, put};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::avatars::{self, BANNER_MAX_BYTES, ImageKind, MAX_BYTES, PENDING_SECS};
use crate::error::ApiError;
use crate::path::Id;
use crate::state::AppState;

use super::access;
use super::audit::{self, Action, Entry};
use super::membership::{self, Membership};
use super::permissions::Permission;
use super::{ServerRow, ServerView, server_columns};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerImage {
    Icon,
    Banner,
}

impl ServerImage {
    /// The profile image whose size and file types it shares.
    fn rules(self) -> ImageKind {
        match self {
            Self::Icon => ImageKind::Avatar,
            Self::Banner => ImageKind::Banner,
        }
    }

    /// Where it lies: `/api/{folder}/{server}/{file}`, and the object store
    /// without `/api/`.
    fn folder(self) -> &'static str {
        match self {
            Self::Icon => "server-icons",
            Self::Banner => "server-banners",
        }
    }

    /// `/api/{folder}/{server}/{file}` with both parts as UUIDs, else `None`.
    fn parse(self, url: &str) -> Option<(Uuid, Uuid)> {
        let (server, file) = url
            .strip_prefix("/api/")?
            .strip_prefix(self.folder())?
            .strip_prefix('/')?
            .split_once('/')?;
        Some((Uuid::parse_str(server).ok()?, Uuid::parse_str(file).ok()?))
    }

    fn url_for(self, server: Uuid, file: Uuid) -> String {
        format!("/api/{}", self.object_key(server, file))
    }

    fn object_key(self, server: Uuid, file: Uuid) -> String {
        format!("{}/{server}/{file}", self.folder())
    }

    fn of(self, server: &ServerRow) -> Option<&str> {
        match self {
            Self::Icon => server.icon_url.as_deref(),
            Self::Banner => server.banner_url.as_deref(),
        }
    }

    fn update(self) -> &'static str {
        match self {
            Self::Icon => concat!(
                "UPDATE servers AS s SET icon_url = $2, updated_at = now() WHERE s.id = $1 \
                 RETURNING ",
                server_columns!()
            ),
            Self::Banner => concat!(
                "UPDATE servers AS s SET banner_url = $2, updated_at = now() WHERE s.id = $1 \
                 RETURNING ",
                server_columns!()
            ),
        }
    }

    fn set_action(self) -> Action {
        match self {
            Self::Icon => Action::ServerIcon,
            Self::Banner => Action::ServerBanner,
        }
    }

    fn remove_action(self) -> Action {
        match self {
            Self::Icon => Action::ServerIconRemove,
            Self::Banner => Action::ServerBannerRemove,
        }
    }
}

pub fn router() -> Router<AppState> {
    let icons = Router::new()
        .route(
            "/api/servers/{id}/icon",
            put(upload_icon).delete(remove_icon),
        )
        .route("/api/server-icons/{server}/{file}", get(download_icon))
        .layer(DefaultBodyLimit::max(MAX_BYTES));
    let banners = Router::new()
        .route(
            "/api/servers/{id}/banner",
            put(upload_banner).delete(remove_banner),
        )
        .route("/api/server-banners/{server}/{file}", get(download_banner))
        .layer(DefaultBodyLimit::max(BANNER_MAX_BYTES));
    icons.merge(banners)
}

/// Records the deletion of `server_id`'s `image` at `url` in the caller's
/// transaction and returns its key for an immediate delete after commit.
/// Another server's path is never touched.
pub async fn schedule_removal(
    tx: &mut sqlx::PgConnection,
    image: ServerImage,
    server_id: Uuid,
    url: Option<&str>,
) -> Result<Option<String>, ApiError> {
    let Some(key) = url
        .and_then(|url| image.parse(url))
        .filter(|(owner, _)| *owner == server_id)
        .map(|(owner, file)| image.object_key(owner, file))
    else {
        return Ok(None);
    };
    avatars::queue_cleanup(tx, &key).await?;
    Ok(Some(key))
}

async fn upload_icon(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    body: Bytes,
) -> Result<Json<ServerView>, ApiError> {
    upload(&state, ServerImage::Icon, server_id, user.id, body).await
}

async fn upload_banner(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    body: Bytes,
) -> Result<Json<ServerView>, ApiError> {
    upload(&state, ServerImage::Banner, server_id, user.id, body).await
}

async fn upload(
    state: &AppState,
    image: ServerImage,
    server_id: Uuid,
    user_id: Uuid,
    body: Bytes,
) -> Result<Json<ServerView>, ApiError> {
    // Checked before the quota is charged; checked again under the lock.
    membership::load(&state.db, server_id, user_id)
        .await?
        .require(Permission::ManageServer)?;
    let content_type = image.rules().checked(&body)?;
    avatars::consume_quota(state, user_id, body.len()).await?;
    let file = Uuid::new_v4();
    let key = image.object_key(server_id, file);
    // Durable intent first, as for avatars: an upload that never reaches
    // the server row is removed by the cleanup worker.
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
        .put(&key, content_type, body.to_vec())
        .await
        .map_err(avatars::store_internal)?;
    let new = Some((image.url_for(server_id, file), key.as_str()));
    save(state, image, server_id, user_id, new).await
}

async fn remove_icon(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<ServerView>, ApiError> {
    save(&state, ServerImage::Icon, server_id, user.id, None).await
}

async fn remove_banner(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<ServerView>, ApiError> {
    save(&state, ServerImage::Banner, server_id, user.id, None).await
}

/// Points the server at the new image (`Some((url, key))`) or at none, and
/// deletes the one this update really replaced, as read under the
/// server's exclusive lock. Rolled back, the new object is discarded; a
/// commit error is ambiguous and keeps it (its pending cleanup row is
/// still there if the commit did not happen).
async fn save(
    state: &AppState,
    image: ServerImage,
    server_id: Uuid,
    user_id: Uuid,
    new: Option<(String, &str)>,
) -> Result<Json<ServerView>, ApiError> {
    let staged = stage(state, image, server_id, user_id, new.as_ref()).await;
    let (tx, member, replaced) = match staged {
        Ok(staged) => staged,
        Err(err) => {
            if let Some((_, key)) = new {
                avatars::discard(state, key).await;
            }
            return Err(err);
        }
    };
    tx.commit().await?;
    if let Some(key) = replaced {
        avatars::discard(state, &key).await;
    }
    access::publish_changed(state, server_id).await;
    Ok(Json(member.into()))
}

type Staged<'a> = (
    sqlx::Transaction<'a, sqlx::Postgres>,
    Membership,
    Option<String>,
);

async fn stage<'a>(
    state: &'a AppState,
    image: ServerImage,
    server_id: Uuid,
    user_id: Uuid,
    new: Option<&(String, &str)>,
) -> Result<Staged<'a>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user_id).await?;
    member.require(Permission::ManageServer)?;
    if let Some((_, key)) = new {
        // `attempts = 0`: see `avatars::save_profile`.
        let kept = sqlx::query("DELETE FROM storage_cleanup WHERE object_key=$1 AND attempts=0")
            .bind(key)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if kept == 0 {
            return Err(ApiError::Internal("server image upload expired".into()));
        }
    }
    let url = new.map(|(url, _)| url.as_str());
    let server = sqlx::query_as::<_, ServerRow>(image.update())
        .bind(server_id)
        .bind(url)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    let previous = image.of(&member.server).filter(|old| Some(*old) != url);
    // Removing an image the server does not have changes nothing to log.
    let action = match (url, previous) {
        (Some(_), _) => Some(image.set_action()),
        (None, Some(_)) => Some(image.remove_action()),
        (None, None) => None,
    };
    if let Some(action) = action {
        audit::record(&mut tx, server_id, user_id, Entry::new(action)).await?;
    }
    let replaced = schedule_removal(&mut tx, image, server_id, previous).await?;
    Ok((tx, Membership { server, ..member }, replaced))
}

async fn download_icon(
    State(state): State<AppState>,
    _: CurrentUser,
    path: Path<(String, String)>,
) -> Result<Response, ApiError> {
    download(&state, ServerImage::Icon, path).await
}

async fn download_banner(
    State(state): State<AppState>,
    _: CurrentUser,
    path: Path<(String, String)>,
) -> Result<Response, ApiError> {
    download(&state, ServerImage::Banner, path).await
}

async fn download(
    state: &AppState,
    image: ServerImage,
    Path((server, file)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let (Ok(server), Ok(file)) = (Uuid::parse_str(&server), Uuid::parse_str(&file)) else {
        return Err(ApiError::NotFound);
    };
    serve(state, image, server, file).await
}

/// The image at a server's `icon_url` or `banner_url`.
pub(super) async fn stored(
    state: &AppState,
    image: ServerImage,
    url: &str,
) -> Result<Response, ApiError> {
    let (server, file) = image.parse(url).ok_or(ApiError::NotFound)?;
    serve(state, image, server, file).await
}

async fn serve(
    state: &AppState,
    image: ServerImage,
    server: Uuid,
    file: Uuid,
) -> Result<Response, ApiError> {
    let (width, height) = image.rules().max_size();
    avatars::stored_image(state, &image.object_key(server, file), width, height).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_its_own_paths() {
        let server = Uuid::new_v4();
        let file = Uuid::new_v4();
        for (image, folder) in [
            (ServerImage::Icon, "server-icons"),
            (ServerImage::Banner, "server-banners"),
        ] {
            let url = image.url_for(server, file);
            assert_eq!(url, format!("/api/{folder}/{server}/{file}"));
            assert_eq!(image.parse(&url), Some((server, file)));
            assert_eq!(
                image.object_key(server, file),
                format!("{folder}/{server}/{file}")
            );
            assert_eq!(image.parse(&format!("/api/avatars/{server}/{file}")), None);
            assert_eq!(image.parse(&format!("/api/{folder}/{server}")), None);
            assert_eq!(image.parse(&format!("{url}/x")), None);
            assert_eq!(image.parse(&format!("https://example.com{url}")), None);
        }
        let icon = ServerImage::Icon.url_for(server, file);
        assert_eq!(ServerImage::Banner.parse(&icon), None);
    }
}
