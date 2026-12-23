//! `/api/channels/{id}/live-preview`: a still picture of a running Live for
//! those who may join the voice channel (GEL-222).
//!
//! The person who is live sends it, if they chose to show one. Seeing it
//! needs what joining does, checked on every request; everyone else gets the
//! `404` of an unknown channel. It is kept in Redis only
//! (`gateway::live_preview`).

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use uuid::Uuid;

use super::channel::{self, ChannelKind};
use super::membership::Membership;
use super::permissions::Permission;
use super::rules;
use crate::auth::session::CurrentUser;
use crate::avatars;
use crate::dms::calls;
use crate::error::ApiError;
use crate::gateway::PreviewUpload;
use crate::image_size;
use crate::path::{Id, Ids};
use crate::state::AppState;

pub const MAX_BYTES: usize = 100 * 1024;
pub const MAX_EDGE: u32 = 640;
const JPEG: &str = "image/jpeg";

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/channels/{id}/live-preview",
            put(upload).delete(remove),
        )
        .route("/api/channels/{id}/live-preview/{user}", get(download))
        .layer(DefaultBodyLimit::max(MAX_BYTES))
}

/// The voice channel as someone who sees it may use it, or the call of their
/// conversation (GEL-322), where they may everything.
struct Room {
    server: Uuid,
    member: Option<Membership>,
}

impl Room {
    async fn of(state: &AppState, channel: Uuid, user: Uuid) -> Result<Self, ApiError> {
        let (member, channel) = match channel::channel_for(&state.db, channel, user).await {
            Err(ApiError::NotFound) => {
                let mut db = state.db.acquire().await?;
                if !calls::may_stay(&mut db, channel, user).await? {
                    return Err(ApiError::NotFound);
                }
                return Ok(Self {
                    server: channel,
                    member: None,
                });
            }
            found => found?,
        };
        if channel.kind != ChannelKind::Voice {
            return Err(ApiError::NotFound);
        }
        let member = rules::in_call(state, member, channel.id).await?;
        Ok(Self {
            server: member.server.id,
            member: Some(member),
        })
    }

    fn require(&self, permission: Permission) -> Result<(), ApiError> {
        self.member
            .as_ref()
            .map_or(Ok(()), |member| member.require(permission))
    }
}

/// `PUT`: the newest picture of the caller's own Live, `204`.
async fn upload(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel): Id,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let room = Room::of(&state, channel, user.id).await?;
    room.require(Permission::JoinVoice)?;
    room.require(Permission::GoLive)?;
    if avatars::sniff(&body) != Some(JPEG) {
        return Err(ApiError::BadRequest("image must be a JPEG".into()));
    }
    if !image_size::fits(&body, MAX_EDGE, MAX_EDGE) {
        return Err(ApiError::BadRequest(format!(
            "image must be at most {MAX_EDGE}x{MAX_EDGE} pixels"
        )));
    }
    let voice = &state.gateway.voice;
    match voice
        .store_preview(room.server, channel, user.id, &body)
        .await?
    {
        PreviewUpload::Stored => Ok(StatusCode::NO_CONTENT),
        PreviewUpload::NotLive => Err(ApiError::Forbidden("Go live in the channel first.")),
        PreviewUpload::Wait(wait) => Err(ApiError::RateLimited {
            retry_after: wait.as_millis().div_ceil(1000) as u64,
        }),
    }
}

/// `DELETE`: no picture of the caller's Live any more, `204` also when there
/// was none.
async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel): Id,
) -> Result<StatusCode, ApiError> {
    let room = Room::of(&state, channel, user.id).await?;
    let voice = &state.gateway.voice;
    voice.drop_preview(room.server, channel, user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn download(
    State(state): State<AppState>,
    CurrentUser(viewer): CurrentUser,
    Ids(channel, user): Ids,
) -> Result<Response, ApiError> {
    let room = Room::of(&state, channel, viewer.id).await?;
    if room.require(Permission::JoinVoice).is_err() {
        return Err(ApiError::NotFound);
    }
    let image = state
        .gateway
        .voice
        .preview(channel, user)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static(JPEG)),
            (CACHE_CONTROL, HeaderValue::from_static("private, no-store")),
            (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
        ],
        image,
    )
        .into_response())
}
