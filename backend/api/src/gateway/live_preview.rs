//! The preview images of running Lives (GEL-222). Only the newest image of
//! each exists, only in Redis, and no longer than its Live: the script that
//! announces a Live's end (`leases`) deletes the image in the same turn.

use std::time::Duration;

use uuid::Uuid;

use super::hub::{VoiceRoster, live_preview_channel, redis_err};
use super::leases::room_key;
use super::protocol::{LivePreview, REDIS_PREFIX};
use crate::error::ApiError;

/// How long an image stays without a newer one.
pub const PREVIEW_KEPT: Duration = Duration::from_secs(120);
/// One image per person in this long.
pub const PREVIEW_EVERY: Duration = Duration::from_secs(10);

/// What became of an uploaded preview image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewUpload {
    Stored,
    /// The person is not live in the channel.
    NotLive,
    /// Less than [`PREVIEW_EVERY`] after their last one.
    Wait(Duration),
}

/// The Lua function `live`: whether `u` publishes a screen in the channel
/// whose seat index is `room`.
macro_rules! live {
    () => {
        r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
local function live(room, u)
  for _, key in ipairs(redis.call('ZRANGEBYSCORE', room, '('..ms, '+inf')) do
    local raw = redis.call('GET', key)
    local seat = raw and cjson.decode(raw)
    if seat and seat.u == u then
      for _, kind in ipairs(seat.p) do
        if kind == 's' then return true end
      end
    end
  end
  return false
end
"#
    };
}

// KEYS: seats of the channel, image, wait, Pub/Sub channel. ARGV: person,
// image, its lifetime, the wait in ms, and the frame without its closing
// brace. The image is numbered by the time it came: a new one always has a
// higher number. Answers -1 for someone not live, else the ms to wait.
const STORE: &str = concat!(
    live!(),
    r#"
if not live(KEYS[1], ARGV[1]) then return -1 end
local wait = redis.call('PTTL', KEYS[3])
if wait > 0 then return wait end
redis.call('SET', KEYS[3], '1', 'PX', ARGV[4])
redis.call('SET', KEYS[2], ARGV[2], 'PX', ARGV[3])
redis.call('PUBLISH', KEYS[4], ARGV[5]..',"n":'..string.format('%.0f', ms)..'}')
return 0
"#
);
// A Live whose API process died ends without a word; its image is not shown
// until it runs out.
const READ: &str = concat!(
    live!(),
    "return live(KEYS[1], ARGV[1]) and redis.call('GET', KEYS[2])"
);
const DROP: &str = r#"
if redis.call('DEL', KEYS[1]) == 1 then redis.call('PUBLISH', KEYS[2], ARGV[1]) end
return 1
"#;

pub(super) fn preview_key(c: Uuid, u: Uuid) -> String {
    format!("{REDIS_PREFIX}voice:preview:{c}:{u}")
}

fn wait_key(u: Uuid) -> String {
    format!("{REDIS_PREFIX}voice:preview_wait:{u}")
}

fn ms(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// The `lp` frame that says there is no image.
fn gone(s: Uuid, c: Uuid, u: Uuid) -> Result<String, ApiError> {
    serde_json::to_string(&LivePreview { s, c, u, n: None })
        .map_err(|err| ApiError::Internal(format!("live preview: {err}")))
}

impl VoiceRoster {
    /// Replaces the preview image of `u`'s Live in channel `c` of server `s`.
    pub async fn store_preview(
        &self,
        s: Uuid,
        c: Uuid,
        u: Uuid,
        image: &[u8],
    ) -> Result<PreviewUpload, ApiError> {
        let frame = gone(s, c, u)?;
        let open = frame.trim_end_matches('}');
        let wait: i64 = self
            .connections
            .with_conn(|mut conn| async move {
                redis::Script::new(STORE)
                    .key(room_key(c))
                    .key(preview_key(c, u))
                    .key(wait_key(u))
                    .key(live_preview_channel(c))
                    .arg(u.to_string())
                    .arg(image)
                    .arg(ms(PREVIEW_KEPT))
                    .arg(ms(PREVIEW_EVERY))
                    .arg(open)
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)?;
        Ok(match u64::try_from(wait) {
            Ok(0) => PreviewUpload::Stored,
            Ok(wait) => PreviewUpload::Wait(Duration::from_millis(wait)),
            Err(_) => PreviewUpload::NotLive,
        })
    }

    /// The preview image of `u`'s Live in channel `c`, if it runs and has one.
    pub async fn preview(&self, c: Uuid, u: Uuid) -> Result<Option<Vec<u8>>, ApiError> {
        self.connections
            .with_conn(|mut conn| async move {
                redis::Script::new(READ)
                    .key(room_key(c))
                    .key(preview_key(c, u))
                    .arg(u.to_string())
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)
    }

    /// Deletes the preview image of `u`'s Live in channel `c`; whoever sees
    /// the channel hears of it.
    pub async fn drop_preview(&self, s: Uuid, c: Uuid, u: Uuid) -> Result<(), ApiError> {
        let frame = &gone(s, c, u)?;
        self.connections
            .with_conn(|mut conn| async move {
                redis::Script::new(DROP)
                    .key(preview_key(c, u))
                    .key(live_preview_channel(c))
                    .arg(frame)
                    .invoke_async::<()>(&mut conn)
                    .await
            })
            .await
            .map_err(redis_err)
    }
}
