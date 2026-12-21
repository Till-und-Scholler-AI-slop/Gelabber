//! Animated avatars (GEL-330): a GIF or an animated WebP, stored as it is
//! next to a [`AVATAR_MAX_EDGE`]-square PNG of its first frame, the still
//! every list shows. Its headers must prove the limits before anything is
//! decoded ([`image_size::animation`]); then only the first frame is
//! decoded, one upload at a time per account. A GIF or WebP of one frame
//! becomes an ordinary still.

use std::collections::HashSet;
use std::io::Cursor;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{Json, Response};
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{ExtendedColorType, ImageEncoder, ImageFormat, ImageReader, Limits};
use uuid::Uuid;

use super::{AVATAR_MAX_EDGE, UploadedAvatar, avatar_visible, consume_quota, store};
use crate::auth::session::PassiveUser;
use crate::auth::user::{ProfilePatch, User};
use crate::error::ApiError;
use crate::image_size::{self, Animation};
use crate::state::AppState;

/// Largest animated upload, and the avatar upload route's body limit.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
/// Largest width and height; an animation must be square.
pub const MAX_EDGE: u32 = 512;
pub const MAX_FRAMES: u32 = 200;
const LIMITS: &str =
    "animated image must be square and at most 512x512 pixels, 2 MiB and 200 frames";

/// Room for the decoder's buffers of one [`MAX_EDGE`]-square frame.
const DECODE_ALLOC_MAX: u64 = 32 * 1024 * 1024;

/// The type `bytes` prove, if they are a GIF or an animated WebP within
/// the limits.
fn checked(bytes: &[u8]) -> Option<(Animation, ImageFormat)> {
    let animation = image_size::animation(bytes)
        .filter(|a| a.width == a.height && a.width <= MAX_EDGE && a.frames <= MAX_FRAMES)?;
    let format = if bytes.starts_with(b"GIF") {
        ImageFormat::Gif
    } else {
        ImageFormat::WebP
    };
    (bytes.len() <= MAX_BYTES).then_some((animation, format))
}

/// `PUT /api/me/avatar` with a GIF or an animated WebP
/// ([`image_size::is_animation`]).
pub(super) async fn upload(
    state: &AppState,
    user_id: Uuid,
    body: Bytes,
) -> Result<Json<User>, ApiError> {
    let (animation, format) = checked(&body).ok_or_else(|| ApiError::BadRequest(LIMITS.into()))?;
    let decoding = Decoding::start(user_id).ok_or(ApiError::RateLimited { retry_after: 1 })?;
    let still = {
        let body = body.clone();
        // The guard goes with the decode, which outlives a dropped request.
        tokio::task::spawn_blocking(move || {
            let _decoding = decoding;
            first_frame(format, &body)
        })
        .await??
    };
    consume_quota(state, user_id, body.len()).await?;
    let avatar = UploadedAvatar::new(user_id, animation.frames > 1);
    let mut objects = vec![(avatar.still_key(), "image/png", still)];
    if avatar.animated() {
        objects.push((avatar.animation_key(), content_type(format), body.to_vec()));
    }
    let patch = ProfilePatch {
        avatar_url: Some(Some(avatar.url())),
        ..ProfilePatch::default()
    };
    store(state, user_id, objects, patch).await
}

fn content_type(format: ImageFormat) -> &'static str {
    if format == ImageFormat::Gif {
        "image/gif"
    } else {
        "image/webp"
    }
}

/// The first frame as an [`AVATAR_MAX_EDGE`]-square PNG. Blocking.
fn first_frame(format: ImageFormat, bytes: &[u8]) -> Result<Vec<u8>, ApiError> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(DECODE_ALLOC_MAX);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    // Both decoders read the first frame only.
    let first = reader
        .decode()
        .map_err(|err| ApiError::BadRequest(format!("animated image is unreadable: {err}")))?;
    let edge = AVATAR_MAX_EDGE;
    let still = first
        .resize_exact(edge, edge, FilterType::Triangle)
        .into_rgba8();
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&still, edge, edge, ExtendedColorType::Rgba8)
        .map_err(|err| ApiError::Internal(format!("avatar still: {err}")))?;
    Ok(png)
}

/// Accounts whose animated upload is being decoded in this process.
static DECODING: LazyLock<Mutex<HashSet<Uuid>>> = LazyLock::new(Mutex::default);

fn decoding() -> MutexGuard<'static, HashSet<Uuid>> {
    DECODING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An account's one decode; a second upload meanwhile is refused.
struct Decoding(Uuid);

impl Decoding {
    fn start(user_id: Uuid) -> Option<Self> {
        // Lazily: a refused start must not drop a guard, which would lock
        // again and end the running decode's turn.
        let started = decoding().insert(user_id);
        started.then(|| Self(user_id))
    }
}

impl Drop for Decoding {
    fn drop(&mut self) {
        decoding().remove(&self.0);
    }
}

/// `GET /api/avatars/{user}/{file}/animated`: who may load the still may
/// load this. Only a GIF or WebP whose headers keep to the limits is
/// served; `super::stored_image` serves stills alone, so server icons and
/// banners never become animations.
pub(super) async fn download(
    State(state): State<AppState>,
    PassiveUser(viewer): PassiveUser,
    Path((user, file)): Path<(String, String)>,
) -> Result<Response, ApiError> {
    let (Ok(user_id), Ok(file)) = (Uuid::parse_str(&user), Uuid::parse_str(&file)) else {
        return Err(ApiError::NotFound);
    };
    let avatar = UploadedAvatar { user_id, file };
    if !avatar.animated() || !avatar_visible(&state, &viewer, user_id, file).await? {
        return Err(ApiError::NotFound);
    }
    let bytes = super::fetch(&state, &avatar.animation_key()).await?;
    let (_, format) = checked(&bytes).ok_or(ApiError::NotFound)?;
    Ok(super::immutable_image(content_type(format), bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_size::fixtures;

    #[test]
    fn limits_come_from_the_headers() {
        let gif = |edge, frames| checked(&fixtures::gif(edge, edge, frames));
        assert!(gif(512, 200).is_some_and(|(_, format)| format == ImageFormat::Gif));
        assert!(gif(513, 2).is_none(), "too large");
        assert!(gif(64, 201).is_none(), "too many frames");
        assert!(checked(&fixtures::gif(64, 32, 2)).is_none(), "not square");
        let webp = checked(&fixtures::animated_webp(300, 300, 3));
        assert!(webp.is_some_and(|(_, format)| format == ImageFormat::WebP));
        assert!(checked(&fixtures::animated_webp(300, 299, 3)).is_none());
        // Past the byte limit: a long comment extension before the trailer.
        let mut long = fixtures::gif(64, 64, 2);
        let trailer = long.pop().unwrap();
        long.extend_from_slice(&[0x21, 0xfe]);
        while long.len() <= MAX_BYTES {
            long.push(255);
            long.extend_from_slice(&[b'x'; 255]);
        }
        long.extend_from_slice(&[0, trailer]);
        assert!(image_size::animation(&long).is_some());
        assert!(checked(&long).is_none(), "more than 2 MiB");
    }

    #[test]
    fn one_decode_at_a_time_per_account() {
        let ada = Uuid::new_v4();
        let first = Decoding::start(ada).unwrap();
        assert!(Decoding::start(ada).is_none());
        assert!(Decoding::start(Uuid::new_v4()).is_some(), "others go on");
        drop(first);
        assert!(Decoding::start(ada).is_some());
    }
}
