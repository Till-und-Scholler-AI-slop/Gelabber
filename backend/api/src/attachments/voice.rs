//! Voice messages (GEL-309): an audio attachment whose sender's client
//! names its length and waveform, so every reader sees both before a byte of
//! it loads. The server checks their bounds and passes them on; the upload
//! limits and the quota count the file's bytes alone.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize, Serializer};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::error::{ApiError, FieldErrors};

/// Recordings stop at ten minutes; the clients mirror it.
pub const DURATION_MS_MAX: i64 = 10 * 60 * 1000;
/// Loudness samples of a waveform, one byte each.
pub const WAVEFORM_SAMPLES: std::ops::RangeInclusive<usize> = 64..=128;

/// What recorders write: Opus in Ogg or WebM, and AAC in MP4 from Safari.
const TYPES: &[&str] = &["audio/ogg", "audio/webm", "audio/mp4"];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Voice {
    pub duration_ms: i32,
    /// Base64 in JSON.
    #[serde(serialize_with = "base64")]
    pub waveform: Vec<u8>,
}

fn base64<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&STANDARD.encode(bytes))
}

#[derive(Debug, Deserialize)]
pub struct VoiceBody {
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub waveform: String,
}

/// The columns of a voice message: both, or neither for any other file.
#[derive(Debug, Clone, FromRow)]
pub struct VoiceColumns {
    duration_ms: Option<i32>,
    waveform: Option<Vec<u8>>,
}

impl From<VoiceColumns> for Option<Voice> {
    fn from(row: VoiceColumns) -> Self {
        Some(Voice {
            duration_ms: row.duration_ms?,
            waveform: row.waveform?,
        })
    }
}

/// `content_type` is the stored type, `None` when it was refused already.
pub fn validate(
    body: &VoiceBody,
    content_type: Option<&str>,
    errors: &mut FieldErrors,
) -> Option<Voice> {
    if content_type.is_some_and(|kind| !TYPES.contains(&kind)) {
        errors.insert("content_type", "invalid");
    }
    let duration_ms = match body.duration_ms {
        ..=0 => Err("required"),
        ms if ms > DURATION_MS_MAX => Err("too_long"),
        ms => Ok(ms as i32),
    };
    let waveform = STANDARD
        .decode(&body.waveform)
        .ok()
        .filter(|samples| WAVEFORM_SAMPLES.contains(&samples.len()));
    if let Err(code) = duration_ms {
        errors.insert("duration_ms", code);
    }
    if waveform.is_none() {
        errors.insert("waveform", "invalid");
    }
    Some(Voice {
        duration_ms: duration_ms.ok()?,
        waveform: waveform?,
    })
}

/// Whether one of these files is a voice message. Set at the presign, it
/// never changes.
pub async fn any(db: &PgPool, ids: &[Uuid]) -> Result<bool, ApiError> {
    if ids.is_empty() {
        return Ok(false);
    }
    Ok(
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM attachments WHERE id = ANY($1) AND voice)",
        )
        .bind(ids)
        .fetch_one(db)
        .await?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(duration_ms: i64, samples: usize, kind: &str) -> (Option<Voice>, FieldErrors) {
        let body = VoiceBody {
            duration_ms,
            waveform: STANDARD.encode(vec![7; samples]),
        };
        let mut errors = FieldErrors::new();
        let voice = validate(&body, Some(kind), &mut errors);
        (voice, errors)
    }

    #[test]
    fn length_waveform_and_type_have_bounds() {
        for (ms, samples) in [(1, 64), (42_000, 100), (DURATION_MS_MAX, 128)] {
            let (voice, errors) = run(ms, samples, "audio/ogg");
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(voice.unwrap().waveform.len(), samples);
        }
        for (ms, samples, kind, field, code) in [
            (0, 64, "audio/ogg", "duration_ms", "required"),
            (-5, 64, "audio/ogg", "duration_ms", "required"),
            (
                DURATION_MS_MAX + 1,
                64,
                "audio/webm",
                "duration_ms",
                "too_long",
            ),
            (1, 63, "audio/mp4", "waveform", "invalid"),
            (1, 129, "audio/mp4", "waveform", "invalid"),
            (1, 64, "audio/mpeg", "content_type", "invalid"),
        ] {
            assert_eq!(run(ms, samples, kind).1, FieldErrors::from([(field, code)]));
        }
        let mut errors = FieldErrors::new();
        let body = VoiceBody {
            duration_ms: 1,
            waveform: "kein Base64!".into(),
        };
        assert_eq!(validate(&body, Some("audio/ogg"), &mut errors), None);
        assert_eq!(errors, FieldErrors::from([("waveform", "invalid")]));
    }
}
