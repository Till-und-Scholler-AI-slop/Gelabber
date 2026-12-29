//! The call's rules that need no media core, ported from web/src/voice:
//! video codec choice (videoCodec.ts), codec options (session.ts), stream
//! profiles and upload limits (settings.ts, videoLimits.ts), priorities
//! (mediaPriority.ts), speaking (speaking.ts), the quality bars
//! (diagnostics.ts), volumes (userVolume.ts) and the seat retry
//! (mediaPeer.ts).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use gelabber_client::{AudioQuality, CHANNEL_FULL, RULES_NOT_ACCEPTED};
use gelabber_i18n::call as texts;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{LiveSeat, LiveSound, Sound};

pub const H264: &str = "video/h264";
pub const AV1: &str = "video/av1";
pub const VP8: &str = "video/vp8";
pub const VP9: &str = "video/vp9";
/// Three spatial and three temporal layers, inter-layer prediction on key
/// frames only.
pub const VP9_SVC_MODE: &str = "L3T3_KEY";
/// libwebrtc's start estimate in kbit/s for video.
pub const VIDEO_START_BITRATE_KBPS: u32 = 5000;

/// Which codecs the core encodes in hardware, and VP9 in layers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HardwareVideo {
    pub av1: bool,
    pub h264: bool,
    pub vp9_svc: bool,
    /// The system encodes H.264 in software too; the core has no such
    /// encoder of its own.
    pub h264_software: bool,
}

impl HardwareVideo {
    /// From `gelabber_media_core::video_codecs()`; the core always sends
    /// VP9 in layers (`vp9-svc` of the desktop app).
    pub fn from_codecs(codecs: &Value) -> Self {
        Self {
            av1: codecs["av1"]["hardwareEncoder"] == true,
            h264: codecs["h264"]["hardwareEncoder"] == true,
            vp9_svc: true,
            h264_software: codecs["h264"]["softwareEncoder"].is_string(),
        }
    }

    /// What is left of it for `choice`.
    pub fn for_choice(self, choice: VideoChoice) -> Self {
        if choice.software {
            Self {
                av1: false,
                h264: false,
                ..self
            }
        } else {
            self
        }
    }

    /// Whether this device can send `codec`: VP8 and AV1 always, with the
    /// core's own encoders.
    pub fn sends(self, codec: PreferredCodec) -> bool {
        codec != PreferredCodec::H264 || self.h264 || self.h264_software
    }
}

/// "Bevorzugter Codec" (GEL-190); the web stores the same values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreferredCodec {
    #[default]
    Auto,
    Vp8,
    H264,
    Av1,
}

impl PreferredCodec {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Vp8, Self::H264, Self::Av1];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vp8 => "vp8",
            Self::H264 => "h264",
            Self::Av1 => "av1",
        }
    }

    /// A stored value; an unknown one is "auto".
    pub fn parse(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.as_str() == value)
            .unwrap_or_default()
    }

    pub fn mime(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Vp8 => Some(VP8),
            Self::H264 => Some(H264),
            Self::Av1 => Some(AV1),
        }
    }
}

/// How the settings want video encoded; it counts from the next camera or
/// Live on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoChoice {
    /// "Video nur in Software kodieren".
    pub software: bool,
    pub preferred: PreferredCodec,
}

fn mime(codec: &Value) -> String {
    codec["mimeType"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase()
}

/// VP9 profile 0, which every receiver decodes.
pub fn publishable_vp9(codec: &Value) -> bool {
    mime(codec) == VP9 && codec["parameters"]["profile-id"].as_f64().unwrap_or(0.0) == 0.0
}

/// H.264 packetization mode 1, Constrained Baseline.
pub fn publishable_h264(codec: &Value) -> bool {
    if mime(codec) != H264 {
        return false;
    }
    let parameters = &codec["parameters"];
    let profile = parameters["profile-level-id"]
        .as_str()
        .unwrap_or("42001f")
        .to_lowercase();
    let constraints = profile
        .get(2..4)
        .and_then(|c| u8::from_str_radix(c, 16).ok())
        .unwrap_or(0);
    let mode = parameters["packetization-mode"]
        .as_f64()
        .or_else(|| parameters["packetization-mode"].as_str()?.parse().ok());
    mode == Some(1.0) && profile.starts_with("42") && constraints & 0x40 != 0
}

/// The codec to send video in: the preferred one where every receiver
/// decodes it and this device sends it, else the best of `codecs` they decode
/// (`chooseVideoCodec`).
pub fn choose_video_codec<'a>(
    codecs: &'a [Value],
    allowed: Option<&[String]>,
    hardware: HardwareVideo,
    choice: VideoChoice,
) -> Option<&'a Value> {
    let hardware = hardware.for_choice(choice);
    // The device lists H.264 for its hardware encoder too.
    let no_h264 = choice.software && !hardware.h264_software;
    let find = |m: &str, usable: &dyn Fn(&Value) -> bool| {
        codecs.iter().find(|c| mime(c) == m && usable(c))
    };
    if let Some(allowed) = allowed.filter(|a| !a.is_empty()) {
        let mut order = Vec::from_iter(choice.preferred.mime());
        if hardware.av1 {
            order.push(AV1);
        }
        if hardware.h264 {
            order.push(H264);
        }
        order.extend([VP8, H264, VP9, AV1]);
        for m in order {
            if !allowed.iter().any(|a| a == m) || (m == H264 && no_h264) {
                continue;
            }
            let usable =
                |c: &Value| (m != H264 || publishable_h264(c)) && (m != VP9 || publishable_vp9(c));
            if let Some(codec) = find(m, &usable) {
                return Some(codec);
            }
        }
    }
    [VP8, H264, VP9, AV1]
        .into_iter()
        .filter(|m| *m != H264 || !no_h264)
        .find_map(|m| find(m, &|_| true))
}

/// Receive capabilities without AV1 and its RTX unless AV1 decodes
/// smoothly here (`receivableCapabilities`).
pub fn receivable_capabilities(capabilities: &Value, av1_decoding: bool) -> Value {
    let Some(codecs) = capabilities["codecs"].as_array() else {
        return capabilities.clone();
    };
    if av1_decoding {
        return capabilities.clone();
    }
    let av1: Vec<i64> = codecs
        .iter()
        .filter(|c| mime(c) == AV1)
        .filter_map(|c| c["preferredPayloadType"].as_i64())
        .collect();
    let kept: Vec<Value> = codecs
        .iter()
        .filter(|c| {
            let m = mime(c);
            m != AV1
                && !(m == "video/rtx"
                    && c["parameters"]["apt"]
                        .as_i64()
                        .is_some_and(|apt| av1.contains(&apt)))
        })
        .cloned()
        .collect();
    let mut out = capabilities.clone();
    out["codecs"] = Value::Array(kept);
    out
}

/// Source kinds of the media server (`k`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Microphone.
    A,
    /// Camera.
    V,
    /// Live picture.
    S,
    /// Live sound.
    Sa,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::V => "v",
            Self::S => "s",
            Self::Sa => "sa",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "a" => Self::A,
            "v" => Self::V,
            "s" => Self::S,
            "sa" => Self::Sa,
            _ => return None,
        })
    }

    pub fn video(self) -> bool {
        matches!(self, Self::V | Self::S)
    }

    /// The `kind` a consumer of this source must have.
    pub fn media(self) -> &'static str {
        if self.video() { "video" } else { "audio" }
    }

    pub fn track(self) -> gelabber_client::TrackKind {
        match self {
            Self::A => gelabber_client::TrackKind::A,
            Self::V => gelabber_client::TrackKind::V,
            Self::S => gelabber_client::TrackKind::S,
            Self::Sa => gelabber_client::TrackKind::Sa,
        }
    }

    pub fn of_track(kind: gelabber_client::TrackKind) -> Self {
        match kind {
            gelabber_client::TrackKind::A => Self::A,
            gelabber_client::TrackKind::V => Self::V,
            gelabber_client::TrackKind::S => Self::S,
            gelabber_client::TrackKind::Sa => Self::Sa,
        }
    }
}

/// Microphone processing (`AudioProcessingMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProcessingMode {
    /// RNNoise in the core ("Enhanced voice: Standard").
    #[default]
    Enhanced,
    /// DeepFilterNet3 in the core, RNNoise beside it for the gate and as
    /// the fallback ("Enhanced voice: Strong", GEL-28).
    Strong,
    /// WebRTC's noise suppression and auto gain.
    Browser,
    /// Stereo where possible, no filters.
    Original,
}

impl ProcessingMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enhanced => "enhanced",
            Self::Strong => "strong",
            Self::Browser => "browser",
            Self::Original => "original",
        }
    }

    /// Anything else, a newer client's mode too, is Standard.
    pub fn parse(text: &str) -> Self {
        match text {
            "strong" => Self::Strong,
            "browser" => Self::Browser,
            "original" => Self::Original,
            _ => Self::Enhanced,
        }
    }
}

/// Input sensitivity (GEL-27): the core's gate, as the web's `GateMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GateMode {
    #[default]
    Off,
    Auto,
    Manual,
}

impl GateMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Manual => "manual",
        }
    }

    pub fn parse(text: &str) -> Self {
        match text {
            "auto" => Self::Auto,
            "manual" => Self::Manual,
            _ => Self::Off,
        }
    }

    /// Original sound stays unprocessed and push-to-talk sends what the
    /// key opens (web `gateConfig`); otherwise the user's choice.
    pub fn for_settings(mode: ProcessingMode, push_to_talk: bool, auto: bool) -> Self {
        if mode == ProcessingMode::Original || push_to_talk {
            Self::Off
        } else if auto {
            Self::Auto
        } else {
            Self::Manual
        }
    }
}

/// The input sensitivity slider's range and start, in dB.
pub const GATE_THRESHOLD_MIN: f64 = -80.0;
pub const GATE_THRESHOLD_MAX: f64 = 0.0;
pub const GATE_THRESHOLD_DEFAULT: f64 = -50.0;

/// The core's `gate` option.
pub fn gate_options(mode: GateMode, threshold_db: f64) -> Value {
    let threshold = if threshold_db.is_finite() {
        threshold_db
            .clamp(GATE_THRESHOLD_MIN, GATE_THRESHOLD_MAX)
            .round()
    } else {
        GATE_THRESHOLD_DEFAULT
    };
    json!({ "mode": mode.as_str(), "thresholdDb": threshold })
}

/// The gate's last block from `gm_audio_levels`, if the core reports one.
pub fn gate_levels(levels: &Value) -> Option<crate::GateLevels> {
    let gate = levels.get("gate")?;
    Some(crate::GateLevels {
        mode: GateMode::parse(gate["mode"].as_str().unwrap_or_default()),
        level_db: gate["levelDb"].as_f64()?,
        threshold_db: gate["thresholdDb"].as_f64()?,
        open: gate["open"].as_bool().unwrap_or(true),
    })
}

/// Whose output the microphone's last block carried (`filter` of
/// `gm_audio_levels`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoiseFilterUsed {
    #[default]
    Off,
    /// RNNoise, also in Strong while DeepFilterNet3 loads or after it fell back.
    Standard,
    Strong,
}

/// Where DeepFilterNet3 stands (`strongFilter.state`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StrongFilterState {
    /// Another mode.
    #[default]
    Off,
    /// The core has no DeepFilterNet3.
    Unavailable,
    Loading,
    Active,
    /// It could not be built or failed on a block: Standard instead.
    Failed,
    /// Too slow for this machine: Standard instead.
    Slow,
}

/// The noise filter of the microphone's last block, if the core reports it.
pub fn noise_filter_levels(levels: &Value) -> Option<crate::NoiseFilterLevels> {
    let used = match levels.get("filter")?.as_str()? {
        "standard" => NoiseFilterUsed::Standard,
        "strong" => NoiseFilterUsed::Strong,
        _ => NoiseFilterUsed::Off,
    };
    let strong = levels.get("strongFilter")?;
    Some(crate::NoiseFilterLevels {
        used,
        strong: match strong["state"].as_str().unwrap_or_default() {
            "unavailable" => StrongFilterState::Unavailable,
            "loading" => StrongFilterState::Loading,
            "active" => StrongFilterState::Active,
            "failed" => StrongFilterState::Failed,
            "slow" => StrongFilterState::Slow,
            _ => StrongFilterState::Off,
        },
        ms_per_block: strong["msPerBlock"].as_f64().unwrap_or(0.0),
        max_ms: strong["maxMs"].as_f64().unwrap_or(0.0),
    })
}

/// What a microphone or a Live's sound sends at most, in bit/s: the codec
/// is produced with it and the running sender follows it. Economy mode caps
/// lower than the channel's audio quality (GEL-158); "Original / Musik"
/// sends its own rate everywhere.
pub fn audio_bitrate(
    kind: Kind,
    mode: ProcessingMode,
    economy: bool,
    quality: AudioQuality,
) -> u64 {
    match (economy, kind == Kind::Sa) {
        (true, true) => 128_000,
        (true, false) => 64_000,
        (false, true) => 510_000,
        (false, false) if mode == ProcessingMode::Original => 510_000,
        (false, false) => match quality {
            AudioQuality::Standard => 128_000,
            AudioQuality::High => 192_000,
            AudioQuality::Music => 256_000,
        },
    }
}

/// Opus options for a microphone or a Live's sound (`codecOptionsFor`);
/// video gets the start estimate only.
pub fn codec_options(
    kind: Kind,
    mode: ProcessingMode,
    economy: bool,
    quality: AudioQuality,
) -> Value {
    match kind {
        Kind::V | Kind::S => json!({ "videoGoogleStartBitrate": VIDEO_START_BITRATE_KBPS }),
        Kind::A | Kind::Sa => {
            let source = kind == Kind::Sa;
            let original = mode == ProcessingMode::Original;
            json!({
                "opusFec": true,
                "opusDtx": !source && !original,
                "opusStereo": source || original,
                "opusMaxAverageBitrate": audio_bitrate(kind, mode, economy, quality),
            })
        }
    }
}

/// Microphone options for the core (`Source::microphone`).
pub fn microphone_options(
    mode: ProcessingMode,
    echo_cancellation: bool,
    noise_suppression: bool,
    auto_gain_control: bool,
    input_gain: f64,
    gate: Value,
) -> Value {
    json!({
        "processingMode": mode.as_str(),
        "echoCancellation": echo_cancellation,
        "noiseSuppression": noise_suppression,
        "autoGainControl": auto_gain_control,
        "inputGain": input_gain.clamp(0.0, 2.0),
        "gate": gate,
    })
}

/// Encodings for a video producer: three simulcast layers for VP8 and
/// H.264, three spatial layers inside VP9, one stream otherwise.
pub fn video_encodings(mime: &str, vp9_svc: bool) -> Option<Value> {
    match mime {
        VP8 | H264 => Some(json!([
            { "scaleResolutionDownBy": 4 },
            { "scaleResolutionDownBy": 2 },
            { "scaleResolutionDownBy": 1 },
        ])),
        VP9 if vp9_svc => Some(json!([{ "scalabilityMode": VP9_SVC_MODE }])),
        _ => None,
    }
}

/// A capture profile (`STREAM_PROFILES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamProfile {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

pub const VIDEO_MAX_FPS: u32 = 60;
/// The shared video pool in economy mode, bit/s.
pub const VIDEO_SEND_BUDGET: u64 = 2_500_000;

fn resolution_width(height: u32) -> Option<u32> {
    Some(match height {
        480 => 854,
        720 => 1280,
        1080 => 1920,
        1440 => 2560,
        2160 => 3840,
        _ => return None,
    })
}

/// A profile other than `balanced`: `economy`, `detail` or
/// `<height>p<fps>`.
fn explicit_profile(id: &str) -> Option<StreamProfile> {
    match id {
        "economy" => Some(StreamProfile {
            width: 854,
            height: 480,
            fps: 15,
        }),
        "detail" => Some(StreamProfile {
            width: 1920,
            height: 1080,
            fps: 30,
        }),
        other => {
            let (h, f) = other.split_once('p')?;
            let height: u32 = h.parse().ok()?;
            let fps: u32 = f.parse().ok()?;
            matches!(fps, 15 | 24 | 30 | 45 | 60).then_some(())?;
            Some(StreamProfile {
                width: resolution_width(height)?,
                height,
                fps,
            })
        }
    }
}

/// The profile of a setting; anything unknown is `balanced` (720p30).
pub fn stream_profile(id: &str) -> StreamProfile {
    explicit_profile(id).unwrap_or(StreamProfile {
        width: 1280,
        height: 720,
        fps: 30,
    })
}

/// What a camera or screen is captured at: the profile, or for `balanced`
/// the web's safe defaults (camera 720p30, screen up to 1080p30).
pub fn capture_size(screen: bool, id: &str) -> StreamProfile {
    match explicit_profile(id) {
        Some(p) => StreamProfile {
            fps: p.fps.min(VIDEO_MAX_FPS),
            ..p
        },
        None if screen => StreamProfile {
            width: 1920,
            height: 1080,
            fps: 30,
        },
        None => stream_profile("balanced"),
    }
}

/// Per video sender, its share of an explicit upload limit
/// (`allocateVideoBitrates`); `None` without a limit.
pub fn allocate_video_bitrates(
    profiles: &[StreamProfile],
    upload_limit: f64,
    economy: bool,
) -> Vec<Option<u64>> {
    let limit = if upload_limit.is_finite() && upload_limit > 0.0 {
        upload_limit.clamp(1.0, f64::from(u32::MAX)).round() as u64
    } else {
        0
    };
    let pool = if limit > 0 {
        limit
    } else if economy {
        VIDEO_SEND_BUDGET
    } else {
        0
    };
    if pool == 0 {
        return vec![None; profiles.len()];
    }
    let weights: Vec<u64> = profiles
        .iter()
        .map(|p| u64::from(p.width) * u64::from(p.height) * u64::from(p.fps))
        .collect();
    let sum: u64 = weights.iter().sum::<u64>().max(1);
    weights
        .iter()
        .map(|w| Some(((pool as u128 * *w as u128) / sum as u128).max(1) as u64))
        .collect()
}

/// 0.1 bit per pixel (`videoBitrateCeiling`).
pub fn video_bitrate_ceiling(width: f64, height: f64, fps: f64) -> u64 {
    (width * height * fps * 0.1).round() as u64
}

/// Per encoding, its ceiling, split by `share` when one is set.
pub fn encoding_bitrates(
    scales: &[f64],
    width: f64,
    height: f64,
    fps: &[f64],
    weights: &[f64],
    share: Option<u64>,
) -> Vec<u64> {
    let ceilings: Vec<u64> = scales
        .iter()
        .zip(fps)
        .enumerate()
        .map(|(i, (s, f))| {
            let weight = weights.get(i).copied().unwrap_or(1.0);
            (video_bitrate_ceiling(width / s, height / s, *f) as f64 * weight).round() as u64
        })
        .collect();
    let Some(share) = share else {
        return ceilings;
    };
    let total: u64 = ceilings.iter().sum::<u64>().max(1);
    ceilings
        .iter()
        .map(|c| (*c).min((share as u128 * *c as u128 / total as u128) as u64))
        .collect()
}

/// What a Live gives up first on a tight connection (GEL-26, the web's
/// `ScreenMode`): `Sharp` keeps the resolution and lowers the frame rate,
/// so text stays readable; `Smooth`, the default, behaves as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenMode {
    Sharp,
    Smooth,
}

impl ScreenMode {
    pub fn from_sharp(sharp: bool) -> Self {
        if sharp { Self::Sharp } else { Self::Smooth }
    }

    /// The screen track's content hint (`core::Source::screen`).
    pub fn content_hint(self) -> &'static str {
        match self {
            Self::Sharp => "text",
            Self::Smooth => "detail",
        }
    }

    /// `default` hands the choice back to libwebrtc, as before GEL-26.
    pub fn degradation(self) -> &'static str {
        match self {
            Self::Sharp => "maintain-resolution",
            Self::Smooth => "default",
        }
    }
}

/// Frame rate of a sharp Live's smaller layers (the web's
/// `SHARP_FALLBACK_FPS`): they stay cheap, so the full-size layer gets the
/// upload, and still move often enough to carry a weak viewer.
pub const SHARP_FALLBACK_FPS: u32 = 15;

/// Share of its usual bitrate ceiling a sharp Live's smaller layer gets
/// (the web's `SHARP_FALLBACK_WEIGHT`).
pub const SHARP_FALLBACK_WEIGHT: f64 = 0.5;

/// Per-layer weights on the bitrate ceilings (the web's
/// `layerBitrateWeights`).
pub fn layer_bitrate_weights(scales: &[f64], mode: Option<ScreenMode>) -> Vec<f64> {
    if mode != Some(ScreenMode::Sharp) || scales.len() < 2 {
        return scales.iter().map(|_| 1.0).collect();
    }
    let top = scales.iter().copied().fold(f64::INFINITY, f64::min);
    scales
        .iter()
        .map(|s| {
            if *s == top {
                1.0
            } else {
                SHARP_FALLBACK_WEIGHT
            }
        })
        .collect()
}

/// Per-layer frame rates: every layer at `fps`, or for a sharp Live with
/// layers, the full-size one only (the web's `layerFrameRates`).
pub fn layer_frame_rates(scales: &[f64], fps: u32, mode: Option<ScreenMode>) -> Vec<u32> {
    if mode != Some(ScreenMode::Sharp) || scales.len() < 2 {
        return scales.iter().map(|_| fps).collect();
    }
    let top = scales.iter().copied().fold(f64::INFINITY, f64::min);
    scales
        .iter()
        .map(|s| {
            if *s == top {
                fps
            } else {
                fps.min(SHARP_FALLBACK_FPS)
            }
        })
        .collect()
}

/// The layers' `scaleResolutionDownBy` that bring a screen of `width` x
/// `height` within `profile`, never enlarged. A browser captures within the
/// profile; the desktop captures what was picked at its own size.
fn fit_layers(scales: &[f64], profile: StreamProfile, width: u32, height: u32) -> Vec<f64> {
    let fit = (f64::from(width) / f64::from(profile.width))
        .max(f64::from(height) / f64::from(profile.height))
        .max(1.0);
    // The running layers may already carry an earlier profile's fit.
    let top = scales.iter().copied().fold(f64::INFINITY, f64::min);
    scales.iter().map(|s| (s / top).round() * fit).collect()
}

/// The sender parameters for a video producer: bitrate and rate per
/// layer, low priority (audio goes first, `prioritizeSender`). A Live
/// (`mode`) also gets its size, content hint and degradation preference.
pub fn video_parameters(
    current: &Value,
    profile: StreamProfile,
    width: u32,
    height: u32,
    share: Option<u64>,
    mode: Option<ScreenMode>,
) -> Value {
    let encodings = current["encodings"].as_array().cloned().unwrap_or_default();
    let scales: Vec<f64> = encodings
        .iter()
        .map(|e| e["scaleResolutionDownBy"].as_f64().unwrap_or(1.0))
        .collect();
    let fps = profile.fps.min(VIDEO_MAX_FPS);
    let (w, h) = if width > 0 && height > 0 {
        (width, height)
    } else {
        (profile.width, profile.height)
    };
    let scales = match mode {
        Some(_) => fit_layers(&scales, profile, w, h),
        None => scales,
    };
    let rates = layer_frame_rates(&scales, fps, mode);
    let rates_f: Vec<f64> = rates.iter().map(|r| f64::from(*r)).collect();
    let weights = layer_bitrate_weights(&scales, mode);
    let bitrates = encoding_bitrates(
        &scales,
        f64::from(w),
        f64::from(h),
        &rates_f,
        &weights,
        share,
    );
    let encodings: Vec<Value> = encodings
        .iter()
        .zip(scales)
        .zip(bitrates)
        .zip(rates)
        .map(|(((e, scale), bitrate), rate)| {
            let mut e = e.clone();
            if mode.is_some() {
                e["scaleResolutionDownBy"] = scale.into();
            }
            e["maxBitrate"] = bitrate.into();
            e["maxFramerate"] = rate.into();
            e["priority"] = "low".into();
            if e.get("networkPriority").is_some() {
                e["networkPriority"] = "low".into();
            }
            e
        })
        .collect();
    match mode {
        Some(mode) => json!({
            "encodings": encodings,
            "degradationPreference": mode.degradation(),
            "contentHint": mode.content_hint(),
        }),
        None => json!({ "encodings": encodings }),
    }
}

/// Audio senders go first on a full uplink.
pub fn audio_parameters(current: &Value, bitrate: u64) -> Value {
    let encodings: Vec<Value> = current["encodings"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|mut e| {
            e["priority"] = "high".into();
            if e.get("networkPriority").is_some() {
                e["networkPriority"] = "high".into();
            }
            e["maxBitrate"] = bitrate.into();
            e
        })
        .collect();
    json!({ "encodings": encodings })
}

// ------------------------------------------------------------- speaking

/// `SPEAKING_LEVEL` on the 0..1 RMS scale.
pub const SPEAKING_LEVEL: f64 = 0.02;
pub const SPEAKING_HOLD: Duration = Duration::from_millis(400);
/// The core's meters are RMS x 350, capped at 100.
pub const NATIVE_METER_SCALE: f64 = 350.0;
pub const SPEAKING_POLL: Duration = Duration::from_millis(250);

/// Who spoke lately (`watchSpeaking`): loud once, speaking for the hold.
#[derive(Default)]
pub struct Speaking {
    last_loud: HashMap<Uuid, Instant>,
}

impl Speaking {
    /// A meter value of the core, counted only when its counter moved.
    pub fn level(meter: f64, moved: bool) -> f64 {
        if moved {
            meter / NATIVE_METER_SCALE
        } else {
            0.0
        }
    }

    pub fn note(&mut self, user: Uuid, level: f64, now: Instant) {
        if level >= SPEAKING_LEVEL {
            self.last_loud.insert(user, now);
        }
    }

    pub fn forget(&mut self, user: Uuid) {
        self.last_loud.remove(&user);
    }

    pub fn clear(&mut self) {
        self.last_loud.clear();
    }

    /// Everyone loud within the hold; older entries go.
    pub fn speaking(&mut self, now: Instant) -> Vec<Uuid> {
        self.last_loud
            .retain(|_, at| now.saturating_duration_since(*at) < SPEAKING_HOLD);
        self.last_loud.keys().copied().collect()
    }
}

// ----------------------------------------------------- silent microphone

/// The product rule (GEL-169, GEL-515, `SILENT_MIC_MS`): this long without
/// a signal while the microphone is open, counted on the clock whoever else
/// speaks, and the call bar says so.
pub const SILENT_MIC: Duration = Duration::from_secs(8);
/// How long "Mikrofon sendet wieder" shows once a signal ended the notice
/// (`SILENT_MIC_BACK_MS`).
pub const SILENT_MIC_BACK: Duration = Duration::from_secs(4);
/// Below this the capture carries no signal (`SILENT_MIC_LEVEL`, as dB of
/// full scale): a device that is switched off delivers zeros, at most its
/// converter's last bit or an echo canceller's comfort noise (-90 dBFS and
/// below); a microphone in a quiet room is expected above it. Not measured
/// on real devices: how far libwebrtc's noise suppression ("WebRTC-Filter")
/// or a headset's own gate push a quiet room down.
pub const SILENT_MIC_FLOOR_DB: f64 = -80.0;
/// Two samples further apart than this say nothing about the time between
/// them.
const SILENT_MIC_MAX_STEP: Duration = Duration::from_secs(1);
/// How often a call whose notice came asks the system which microphone is
/// its default ([`SilentMic::asks_default`]).
const SILENT_MIC_DEFAULT_PERIOD: Duration = Duration::from_secs(5);

/// The system's default microphone by name in the core's device listing
/// (`gm_audio_devices`), where the listing knows it: PulseAudio lists the
/// default first, with the id "" and the name "default: <its source>".
/// Windows lists "Default" there whatever the endpoint is, which tells
/// nothing.
pub fn default_input(devices: &Value) -> Option<&str> {
    devices["inputs"]
        .as_array()?
        .iter()
        .find(|device| device["id"] == "")?["name"]
        .as_str()
        .filter(|name| name.starts_with("default: "))
}

/// The capture's level in dB of full scale (`inputDb` of
/// `gm_audio_levels`), if the core reports it: before Gelabber's own noise
/// filter, gain and gate, and after libwebrtc's processing (echo
/// cancellation and auto gain as configured, in the mode "browser" its
/// noise suppression). `moved`: the capture delivered a block since the
/// last look; one that stands still says nothing about its device.
pub fn input_db(levels: &Value, moved: bool) -> Option<f64> {
    levels.get("inputDb")?.as_f64().filter(|_| moved)
}

/// One look at the own microphone and the call around it.
#[derive(Clone, Copy, Debug)]
pub struct SilentMicSample<'a> {
    /// The capture's level ([`input_db`]); `None` where it cannot
    /// be measured right now.
    pub level_db: Option<f64>,
    /// The device the capture comes from; `None` while there is none to
    /// ask, which changes nothing.
    pub device: Option<&'a str>,
    /// Muted or deafened.
    pub muted: bool,
    /// Push-to-talk holds the microphone closed right now (its key is up):
    /// the count waits, as it does for the time the key holds it open.
    pub held: bool,
    pub mic: crate::MicStatus,
}

impl SilentMicSample<'_> {
    /// The microphone is meant to send: unmuted and captured.
    fn open(&self) -> bool {
        !self.muted && self.mic == crate::MicStatus::Live && self.device.is_some()
    }
}

/// What [`SilentMic`] says after a sample (web `SilentMicState`):
/// `silent` while the microphone is known to send nothing (the mark on the
/// call bar's microphone), `notice` while the bar also says so in words
/// (not after "Hinweis schließen"), `back` for [`SILENT_MIC_BACK`] after a
/// signal ended it ("Mikrofon sendet wieder").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SilentMicState {
    pub silent: bool,
    pub notice: bool,
    pub back: bool,
}

/// Whether the notice of a microphone that sends no sound shows, sample by
/// sample (web `createSilentMicDetector`). One per call; all time comes in
/// with the samples.
#[derive(Debug, Default)]
pub struct SilentMic {
    device: Option<String>,
    quiet: Duration,
    /// The last silent sample that counted, to measure the next one from.
    last: Option<Instant>,
    raised: bool,
    /// "Hinweis schließen" for this silent stretch: the words stay away
    /// until a signal comes or the device changes.
    dismissed: bool,
    /// Until when "Mikrofon sendet wieder" shows.
    back_until: Option<Instant>,
    /// The system's default microphone by name, once it was asked for.
    default: Option<String>,
    /// When the system was last asked for it.
    asked: Option<Instant>,
}

impl SilentMic {
    pub fn note(&mut self, sample: SilentMicSample<'_>, now: Instant) -> SilentMicState {
        if let Some(device) = sample.device
            && self.device.as_deref() != Some(device)
        {
            self.start(Some(device.to_owned()));
        }
        if !sample.open() {
            // Muted: nothing to say, and the count starts over.
            self.quiet = Duration::ZERO;
            self.last = None;
            self.raised = false;
            self.dismissed = false;
            self.back_until = None;
            return SilentMicState::default();
        }
        let Some(level) = sample.level_db.filter(|_| !sample.held) else {
            self.last = None;
            return self.state(now);
        };
        if level >= SILENT_MIC_FLOOR_DB {
            self.quiet = Duration::ZERO;
            self.last = None;
            if self.raised {
                // It sends again: said briefly, and a new silent stretch
                // may bring the notice back.
                self.raised = false;
                self.dismissed = false;
                self.back_until = Some(now + SILENT_MIC_BACK);
            }
            return self.state(now);
        }
        if self.raised {
            return self.state(now);
        }
        if let Some(last) = self.last {
            self.quiet += now.saturating_duration_since(last).min(SILENT_MIC_MAX_STEP);
        }
        self.last = Some(now);
        if self.quiet >= SILENT_MIC {
            self.raised = true;
            self.back_until = None;
        }
        self.state(now)
    }

    fn state(&mut self, now: Instant) -> SilentMicState {
        if self.raised {
            return SilentMicState {
                silent: true,
                notice: !self.dismissed,
                back: false,
            };
        }
        if self.back_until.is_some_and(|until| now < until) {
            return SilentMicState {
                back: true,
                ..SilentMicState::default()
            };
        }
        self.back_until = None;
        SilentMicState::default()
    }

    /// Another device from here on. Chosen while the notice shows, the
    /// notice stays until that one delivers a signal, unless it was put
    /// away: another device is no proof that it works.
    fn start(&mut self, device: Option<String>) {
        *self = Self {
            device,
            raised: self.raised && !self.dismissed,
            default: self.default.take(),
            asked: self.asked,
            ..Self::default()
        };
    }

    /// "Hinweis schließen": the words go until a signal comes or the
    /// device changes; the mark on the microphone stays until a signal.
    pub fn dismiss(&mut self) {
        if self.raised {
            self.dismissed = true;
        }
    }

    /// Whether to ask the system now which microphone is its default
    /// ([`default_input`], then [`Self::default_is`]). A capture from the
    /// system default (device "") keeps its name when the system's choice
    /// changes, so only the listing tells. Asked while the notice or its
    /// mark shows, every [`SILENT_MIC_DEFAULT_PERIOD`]: a notice put away
    /// comes back after the new default's own 8 s. Otherwise a new default
    /// changes nothing (its silence counts on, its signal ends the notice),
    /// and the listing runs on libwebrtc's worker thread, which a call
    /// otherwise leaves alone.
    pub fn asks_default(&mut self, now: Instant) -> bool {
        let due = self.device.as_deref() == Some("")
            && self.raised
            && self
                .asked
                .is_none_or(|at| now.saturating_duration_since(at) >= SILENT_MIC_DEFAULT_PERIOD);
        if due {
            self.asked = Some(now);
        }
        due
    }

    /// The system's default microphone by name. Another one than the last
    /// time is another device: the count starts over and the notice may
    /// come again (the web sees it as the capture's new `groupId`).
    pub fn default_is(&mut self, name: &str) {
        if self.default.as_deref().is_some_and(|known| known != name) {
            let device = self.device.take();
            self.start(device);
        }
        self.default = Some(name.to_owned());
    }
}

/// The microphone test (web `createSilentTestDetector`): the same rule on
/// the test's own capture.
#[derive(Debug, Default)]
pub struct SilentTestMic(SilentMic);

impl SilentTestMic {
    /// One look at the test's capture ([`input_db`]); whether it is
    /// known to send nothing.
    pub fn note(&mut self, level_db: Option<f64>, now: Instant) -> bool {
        let sample = SilentMicSample {
            level_db,
            device: Some("test"),
            muted: false,
            held: false,
            mic: crate::MicStatus::Live,
        };
        self.0.note(sample, now).silent
    }
}

/// The fake microphone as the web's parity shots meet it in Chromium: its
/// fake capture device beeps every 500 ms (sine peak about 0.65 after
/// processing), and the page reads it as libwebrtc's send level.
pub const FAKE_BEEP_PERIOD: Duration = Duration::from_millis(500);
const FAKE_BEEP_PEAK: f64 = 0.65;
/// libwebrtc's `AudioLevel` publishes the peak every 11 frames of 10 ms
/// and then quarters it, so a beep stays visible for a few windows.
const SEND_LEVEL_WINDOW: Duration = Duration::from_millis(110);
/// `PEAK_PER_RMS` of speaking.ts.
const PEAK_PER_RMS: f64 = 3.0;
/// The browser's poll (`POLL_MS`), which fake calls use: the desktop app's
/// slower one misses the gaps between beeps the browser bridges.
pub const BROWSER_SPEAKING_POLL: Duration = Duration::from_millis(120);

/// The fake microphone's level on the RMS scale at `now`, for beeps at
/// `origin` + k·period: the beep's peak, quartered each meter window since.
pub fn fake_beep_level(origin: Instant, now: Instant) -> f64 {
    let since = now.saturating_duration_since(origin).as_nanos() % FAKE_BEEP_PERIOD.as_nanos();
    let windows = (since / SEND_LEVEL_WINDOW.as_nanos()) as i32;
    FAKE_BEEP_PEAK / 4f64.powi(windows) / PEAK_PER_RMS
}

/// A level from a voice's received bitrate, for calls without playout
/// (dummy audio): Opus in DTX silence sends a few hundred bit/s, speech or a
/// tone tens of kbit/s.
pub fn bitrate_level(bytes: u64, seconds: f64) -> f64 {
    if seconds <= 0.0 {
        return 0.0;
    }
    let kbps = bytes as f64 * 8.0 / seconds / 1000.0;
    ((kbps - 12.0) / 1000.0).max(0.0)
}

// --------------------------------------------------------------- quality

/// Round trip and audio loss limits of the bars (`CALL_QUALITY_LIMITS`).
const RTT_LIMITS: [f64; 3] = [150.0, 300.0, 500.0];
const LOSS_LIMITS: [f64; 3] = [0.02, 0.05, 0.1];

fn steps(value: Option<f64>, limits: &[f64; 3]) -> u8 {
    match value {
        None => 0,
        Some(v) => limits.iter().position(|l| v < *l).unwrap_or(3) as u8,
    }
}

/// 4 is good, 1 bad, 0 nothing measured (`callQuality`).
pub fn quality_level(rtt_ms: Option<f64>, loss: Option<f64>) -> u8 {
    if rtt_ms.is_none() && loss.is_none() {
        return 0;
    }
    4 - steps(rtt_ms, &RTT_LIMITS).max(steps(loss, &LOSS_LIMITS))
}

/// Visits every stats entry of a core stats answer (an array, or an
/// object of entries).
pub fn stats_entries(stats: &Value) -> Vec<&Value> {
    match stats {
        Value::Array(items) => items.iter().collect(),
        Value::Object(map) => {
            if let Some(rtc) = map.get("rtc") {
                return stats_entries(rtc);
            }
            if map.contains_key("type") {
                vec![stats]
            } else {
                map.values().collect()
            }
        }
        _ => Vec::new(),
    }
}

/// The round trip of the selected candidate pair, in ms.
pub fn transport_rtt_ms(stats: &Value) -> Option<f64> {
    let entries = stats_entries(stats);
    let pair = entries.iter().find(|e| {
        e["type"] == "candidate-pair"
            && (e["nominated"] == true || e["selected"] == true)
            && e["state"] == "succeeded"
    })?;
    pair["currentRoundTripTime"].as_f64().map(|s| s * 1000.0)
}

/// Packets lost and received of the audio streams in `stats`, both
/// directions, for a loss ratio between two samples.
pub fn audio_packets(stats: &Value) -> (u64, u64) {
    let mut lost = 0;
    let mut received = 0;
    let mut sent = 0;
    let mut lost_sent = 0;
    for e in stats_entries(stats) {
        let audio = e["kind"] == "audio" || e["mediaType"] == "audio";
        if e["type"] == "inbound-rtp" && audio {
            lost += e["packetsLost"].as_i64().unwrap_or(0).max(0) as u64;
            received += e["packetsReceived"].as_u64().unwrap_or(0);
        }
        if e["type"] == "outbound-rtp" && audio {
            sent += e["packetsSent"].as_u64().unwrap_or(0);
        }
        if e["type"] == "remote-inbound-rtp" && audio {
            lost_sent += e["packetsLost"].as_i64().unwrap_or(0).max(0) as u64;
        }
    }
    // What the far end got of ours; without it any sent loss reads as 100 %.
    (lost + lost_sent, received + sent.saturating_sub(lost_sent))
}

/// The entries of several stats answers as one, in the order given, as
/// the web's `getStats` merges both transports.
pub fn merge_stats(answers: &[Value]) -> Value {
    Value::Array(answers.iter().flat_map(stats_entries).cloned().collect())
}

// --------------------------------------------------------------- volumes

/// `MAX_PLAYBACK_VOLUME`: 400 % through the core's playout limiter.
pub const MAX_PLAYBACK_VOLUME: f64 = 4.0;

pub fn clamp_playback_volume(volume: f64) -> f64 {
    if volume.is_finite() {
        volume.clamp(0.0, MAX_PLAYBACK_VOLUME)
    } else {
        1.0
    }
}

/// One person's voice at "Anrufe" times their own volume, or their Live at
/// "Live-Ton" times its own; silent while muted here or deafened
/// (`effectiveVoiceVolume`, `effectiveLiveVolume`).
pub fn received_volume(overall: f64, own: f64, muted: bool, deafened: bool) -> f64 {
    if deafened || muted {
        return 0.0;
    }
    (clamp_playback_volume(overall) * clamp_playback_volume(own)).min(MAX_PLAYBACK_VOLUME)
}

/// Where the voices of `others` play (`placeVoices`): `places` without the
/// centre. A single other person has no one to be told apart from and plays
/// from there too.
pub fn voice_places(others: &[Uuid], places: &HashMap<Uuid, f64>) -> HashMap<Uuid, f64> {
    if others.len() < 2 {
        return HashMap::new();
    }
    others
        .iter()
        .filter_map(|user| Some((*user, *places.get(user)?)))
        .filter(|(_, pan)| *pan != 0.0)
        .collect()
}

/// The cameras one seat asked the media server to leave out (GEL-180).
#[derive(Debug, Default)]
pub struct HiddenCameras {
    told: HashSet<Uuid>,
}

impl HiddenCameras {
    /// What to tell the server so that it leaves out the cameras of
    /// `hidden`: each person whose camera goes (`false`) or comes back.
    pub fn change(&mut self, hidden: HashSet<Uuid>) -> Vec<(Uuid, bool)> {
        let told = std::mem::replace(&mut self.told, hidden);
        let now = &self.told;
        now.difference(&told)
            .map(|user| (*user, false))
            .chain(told.difference(now).map(|user| (*user, true)))
            .collect()
    }
}

/// "Live-Ton absenken, wenn jemand spricht" (GEL-215, web
/// voice/liveDucking.ts): how far the Lives go down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DuckingStrength {
    Light,
    #[default]
    Medium,
    Strong,
}

impl DuckingStrength {
    pub const ALL: [Self; 3] = [Self::Light, Self::Medium, Self::Strong];

    /// As the settings keep it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Strong => "strong",
        }
    }

    pub fn parse(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|strength| strength.as_str() == value)
            .unwrap_or_default()
    }

    pub fn db(self) -> f64 {
        match self {
            Self::Light => -6.0,
            Self::Medium => -12.0,
            Self::Strong => -18.0,
        }
    }
}

/// The fade is 95 % of the way after this long, down and up.
const DUCKING_ATTACK: Duration = Duration::from_millis(50);
const DUCKING_RELEASE: Duration = Duration::from_millis(600);
/// Closer than this to its end, in dB, a fade is over.
const DUCKING_ARRIVED: f64 = 0.1;

/// Where a fade at `db` towards `target` is after `elapsed` (`duckStep`).
pub fn duck_step(db: f64, target: f64, elapsed: Duration) -> f64 {
    let whole = if target < db {
        DUCKING_ATTACK
    } else {
        DUCKING_RELEASE
    };
    let time_constant = whole.as_secs_f64() / 3.0;
    let next = target + (db - target) * (-elapsed.as_secs_f64() / time_constant).exp();
    if (next - target).abs() < DUCKING_ARRIVED {
        target
    } else {
        next
    }
}

// ------------------------------------------------------------ recovery

/// Seat rebuild attempts before giving up on a seat that never connected in
/// this join (`MediaRetry`): a blocked path, not a lost connection.
pub const SEAT_RETRIES: u32 = 7;
/// How long a lost seat that had connected in this join is rebuilt,
/// counted from the first failure of the current run (GEL-290).
pub const SEAT_RECONNECT_WINDOW: Duration = Duration::from_secs(180);

/// Whether rebuild `attempt` (0-based, of the current run of failures)
/// still runs: until [`SEAT_RECONNECT_WINDOW`] has passed since the run's
/// first failure (`failing_for`) when a transport connected in this join
/// (`connected`), else [`SEAT_RETRIES`] times.
pub fn seat_retry(attempt: u32, connected: bool, failing_for: Duration) -> bool {
    if connected {
        failing_for < SEAT_RECONNECT_WINDOW
    } else {
        attempt < SEAT_RETRIES
    }
}

/// Wait before rebuild `attempt` (0-based): 250 ms doubling up to 4 s,
/// times `jitter` in 0.8..1.2.
pub fn seat_backoff(attempt: u32, jitter: f64) -> Duration {
    let base = (250u64 << attempt.min(5)).min(4000) as f64;
    Duration::from_millis((base * jitter.clamp(0.8, 1.2)).round() as u64)
}

pub const ICE_DISCONNECTED_RESTART_DELAY: Duration = Duration::from_millis(2000);
pub const ICE_RECOVERY_DEADLINE: Duration = Duration::from_millis(10_000);
pub const MEDIA_REQUEST_DEADLINE: Duration = Duration::from_millis(10_000);
pub const MEDIA_PROTOCOL_VERSION: u8 = 4;
/// A peer's mute change sounds once they were in the room this long.
pub const PEER_SETTLE: Duration = Duration::from_millis(2000);

/// `VIEWER_SOUND_GAP_MS`.
pub const VIEWER_SOUND_GAP: Duration = Duration::from_millis(2000);

/// Who watches the own Live, and the sound for someone who starts or stops:
/// at most one every [`VIEWER_SOUND_GAP`], the first of several (web
/// voice/watchers.ts `LiveViewers`).
#[derive(Debug, Default)]
pub struct LiveViewers {
    watching: HashSet<Uuid>,
    sounded_at: Option<Instant>,
}

impl LiveViewers {
    /// `user` watches the own Live now, or does not. `quiet`: no news, as
    /// in a replay.
    pub fn note(&mut self, user: Uuid, watches: bool, quiet: bool, now: Instant) -> Option<Sound> {
        let changed = if watches {
            self.watching.insert(user)
        } else {
            self.watching.remove(&user)
        };
        let soon = self
            .sounded_at
            .is_some_and(|at| now.saturating_duration_since(at) < VIEWER_SOUND_GAP);
        if !changed || quiet || soon {
            return None;
        }
        self.sounded_at = Some(now);
        Some(if watches {
            Sound::ViewerJoin
        } else {
            Sound::ViewerLeave
        })
    }

    /// The Live ended.
    pub fn clear(&mut self) {
        self.watching.clear();
    }
}

/// The text for a media error code of the server (session.ts), in the
/// current language.
pub fn media_error_message(code: &str) -> &'static str {
    match code {
        "update_required" => texts::error_update(),
        // The seat, not the sign-in: the ticket endpoint answers for that.
        "unauthorized" => texts::error_unauthorized(),
        "gone" => texts::error_gone(),
        "unavailable" => texts::error_unavailable(),
        "room_full" => texts::error_room_full(),
        "too_many_devices" => texts::error_too_many_devices(),
        "forbidden" => texts::error_forbidden(),
        _ => texts::error_stream_failed(),
    }
}

/// Whether the gateway's `code` says no to a join, for the call to end with
/// its text instead of trying again: `timed_out` a timeout this client did
/// not know of yet (GEL-113), `waiting_period` a new member's wait
/// (GEL-157), the rules, which the owner asked everyone to accept again
/// (GEL-160), and what keeps a person out of a conversation's call
/// (GEL-322).
pub fn refuses_join(code: &str) -> bool {
    matches!(
        code,
        "forbidden"
            | "not_found"
            | "bad_request"
            | "timed_out"
            | "waiting_period"
            | CHANNEL_FULL
            | RULES_NOT_ACCEPTED
            | "call_over"
            | "call_unavailable"
            | "blocked"
            | "peer_deleted"
    )
}

/// Where a media error came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaStage {
    /// The `j` of a new seat.
    Join,
    /// A request of a seat still being built: capabilities, receive transport.
    Building,
    /// An `err` of a working seat.
    Seat,
}

/// What a media error does to the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaErrorAction {
    Ignore,
    /// A new seat with a new ticket, without a word.
    Rebuild,
    /// The server said no: one new ticket decides, the ticket endpoint
    /// being the authority.
    Renew,
    /// The call ends with the code's message.
    Leave,
    /// A message; `once` only the first of the call. The seat goes on.
    Notify {
        once: bool,
    },
}

/// `rebuilding`: an earlier seat of this call was lost.
pub fn media_error_action(code: &str, stage: MediaStage, rebuilding: bool) -> MediaErrorAction {
    use MediaErrorAction::*;
    match (code, stage) {
        ("ice_failed", _) => Ignore,
        ("update_required", _) => Leave,
        ("unauthorized", _) => Renew,
        // A first join has no seat to wait for.
        ("unavailable" | "room_full" | "too_many_devices", MediaStage::Join) if !rebuilding => {
            Leave
        }
        // A half-built seat neither receives nor sends: a new one.
        (_, MediaStage::Join | MediaStage::Building) => Rebuild,
        ("connection_closed" | "network" | "request_timeout" | "connect_timeout" | "gone", _) => {
            Rebuild
        }
        ("forbidden", _) => Notify { once: false },
        _ => Notify { once: true },
    }
}

/// A seat that stayed up this long since the last revocation counts as
/// working again.
pub const REVOCATION_CALM: Duration = Duration::from_secs(30);
pub const REVOCATION_WINDOW: Duration = Duration::from_secs(60);
pub const REVOCATION_LIMIT: usize = 4;

/// Notes a revocation nobody asked for (`unauthorized` or `gone` of a
/// working seat) at `now`; true for the [`REVOCATION_LIMIT`]-th within
/// [`REVOCATION_WINDOW`], when the servers disagree and rebuilding is futile.
pub fn revoked_too_often(revocations: &mut Vec<Instant>, now: Instant) -> bool {
    if revocations
        .last()
        .is_some_and(|last| now.saturating_duration_since(*last) >= REVOCATION_CALM)
    {
        revocations.clear();
    }
    revocations.retain(|at| now.saturating_duration_since(*at) < REVOCATION_WINDOW);
    revocations.push(now);
    revocations.len() >= REVOCATION_LIMIT
}

/// Why a call lost its media for good (GEL-237, web `LostCause`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LostCause {
    /// The media server did not answer.
    ServerDown,
    /// It answered, but no media transport connected during the join.
    NetworkBlocked,
    /// The API and the media server kept disagreeing about the seat
    /// ([`revoked_too_often`]).
    SeatConflict,
    /// None of these.
    ConnectionLost,
}

impl LostCause {
    /// The text, in the current language.
    pub fn message(self) -> &'static str {
        match self {
            Self::ServerDown => texts::error_server_down(),
            Self::NetworkBlocked => texts::error_network_blocked(),
            Self::SeatConflict => texts::error_seat_conflict(),
            Self::ConnectionLost => texts::error_reconnect_failed(),
        }
    }

    /// The voice diagnostics can tell more ("Alle Details").
    pub fn diagnosable(self) -> bool {
        matches!(self, Self::ServerDown | Self::NetworkBlocked)
    }
}

/// How the media server answered the latest seat attempt's join (`j`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signalling {
    Answered,
    /// No answer at all: a timeout, or a socket that closed or never opened.
    Silent,
}

/// What one join learned about its way to the media server (web
/// `MediaPath`). `signalling` is `None` before the latest attempt's join
/// went either way, after a refusal, and when the attempt did not reach the
/// media server. `connected`: a media transport reached "connected" at
/// some point of this join.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaPath {
    pub signalling: Option<Signalling>,
    pub connected: bool,
}

/// The media server did not answer (web `signallingSilent`), with the
/// native socket's own codes for one that never opened.
pub fn signalling_silent(code: &str) -> bool {
    matches!(
        code,
        "request_timeout" | "connection_closed" | "connect_timeout" | "network"
    )
}

/// Why the call ends once its seat cannot be built again. "Blocked" only
/// when no transport connected during the whole join: a relay that works
/// or a short drop is no blocked path.
pub fn lost_cause(path: MediaPath) -> LostCause {
    match path.signalling {
        Some(Signalling::Silent) => LostCause::ServerDown,
        Some(Signalling::Answered) if !path.connected => LostCause::NetworkBlocked,
        _ => LostCause::ConnectionLost,
    }
}

// --------------------------------------------------------- call intent

/// A start finds an intent at most this old and rejoins it (GEL-290).
pub const CALL_INTENT_MAX_AGE_MS: i64 = 5 * 60 * 1000;
/// While the call runs its intent's time is renewed this often, so that a
/// crash leaves a recent one.
pub const CALL_INTENT_REFRESH_MS: i64 = 30 * 1000;

/// Being in a call, as it outlives the process (GEL-290, the web's call
/// intent): stored while a call runs, gone once the call ends in any other
/// way than the process ending, joined again by the next start.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CallIntent {
    pub server_id: Uuid,
    pub channel_id: Uuid,
    /// For the notice that the call was resumed.
    pub channel_name: String,
    /// The microphone choice without deafen (`pre_deafen_muted`).
    pub muted: bool,
    pub deafened: bool,
    pub user_id: Uuid,
    /// Milliseconds since 1970 of the last write.
    pub at: i64,
}

impl CallIntent {
    /// The intent of the call `state` shows for `user` at `now`; `None`
    /// while no call runs (never joined, left, removed, failed for good).
    /// `channel_name` names the channel by server and id.
    pub fn of(
        state: &crate::CallState,
        user: Uuid,
        channel_name: impl FnOnce(Uuid, Uuid) -> String,
        now: i64,
    ) -> Option<Self> {
        use crate::CallStatus::{Connected, Connecting, Reconnecting};
        if !matches!(state.status, Connecting | Connected | Reconnecting) {
            return None;
        }
        let (server_id, channel_id) = (state.server?, state.channel?);
        Some(Self {
            server_id,
            channel_id,
            channel_name: channel_name(server_id, channel_id),
            muted: state.pre_deafen_muted,
            deafened: state.deafened,
            user_id: user,
            at: now,
        })
    }
}

/// The stored intent after a look at the call (`current`, from
/// [`CallIntent::of`]): the running call's, written again when anything
/// changed or [`CALL_INTENT_REFRESH_MS`] passed; none once no call runs.
pub fn follow_call(stored: Option<&CallIntent>, current: Option<CallIntent>) -> Option<CallIntent> {
    let current = current?;
    match stored {
        Some(stored)
            if current.at - stored.at < CALL_INTENT_REFRESH_MS
                && CallIntent {
                    at: current.at,
                    ..stored.clone()
                } == current =>
        {
            Some(stored.clone())
        }
        _ => Some(current),
    }
}

/// What a start does with the intent it found, each pass until it acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resume {
    /// Not yet: the gateway is not ready.
    Wait,
    /// Join its channel with its microphone and deafen, and say so.
    Join,
    /// Not this one: too old, another account's, or a call runs already.
    Drop,
}

/// [`Resume`] for `intent` at `now`, signed in as `user`. A clock set back
/// counts as age too, so that a wrong clock cannot keep one forever.
pub fn resume(
    intent: &CallIntent,
    user: Uuid,
    now: i64,
    gateway_ready: bool,
    in_call: bool,
) -> Resume {
    let fresh = (now - intent.at).abs() <= CALL_INTENT_MAX_AGE_MS;
    if intent.user_id != user || !fresh || in_call {
        Resume::Drop
    } else if gateway_ready {
        Resume::Join
    } else {
        Resume::Wait
    }
}

// The call's messages, in the current language when they are made.
pub fn live_forbidden_message() -> &'static str {
    texts::live_not_allowed()
}
pub fn camera_unavailable() -> &'static str {
    texts::camera_unavailable()
}

/// What ended the camera's background effect (GEL-184), from
/// `Source::state` of the media core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundProblem {
    /// More than 40 ms per picture over five seconds.
    Slow,
    Failed,
}

impl BackgroundProblem {
    pub fn of(source: &serde_json::Value) -> Option<Self> {
        match source["background"]["state"].as_str()? {
            "slow" => Some(Self::Slow),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Slow => texts::camera_background_slow(),
            Self::Failed => texts::camera_background_failed(),
        }
    }
}

/// Whether the effect has kept up over a full window of five seconds.
pub fn background_keeps_up(source: &serde_json::Value) -> bool {
    let background = &source["background"];
    background["state"] == "active" && background["msPerPicture"].as_f64() > Some(0.0)
}

/// A seat whose ticket was minted with `go_live` or without it (GEL-234).
pub fn seat_for_live(may_go_live: bool) -> LiveSeat {
    if may_go_live {
        LiveSeat::Ready
    } else {
        LiveSeat::Outdated
    }
}
/// A Live the media server refused (`forbidden`): the seat's ticket
/// predates the right, or the right is gone.
pub fn live_refused(may_go_live: bool) -> &'static str {
    if may_go_live {
        texts::live_rejoin_needed()
    } else {
        texts::live_not_allowed()
    }
}
/// The seat asked for with "Neu beitreten" did not come.
pub fn live_rejoin_failed() -> &'static str {
    texts::live_rejoin_failed()
}
/// `microphoneFailure` for a join that goes on listening.
pub fn mic_not_found() -> &'static str {
    texts::mic_not_found()
}
pub fn mic_denied() -> &'static str {
    texts::mic_denied()
}
/// The processing note of a call without a microphone.
pub fn mic_listen_only() -> &'static str {
    texts::mic_listen_only()
}
/// A device or processing change that failed while the old one still runs.
pub fn mic_switch_failed() -> &'static str {
    texts::mic_switch_failed()
}
/// The microphone test (voice/native/microphoneTest.ts).
pub fn mic_test_failed() -> &'static str {
    texts::mic_test_failed()
}
pub fn mic_test_stalled() -> &'static str {
    texts::mic_test_stalled()
}
pub fn mic_test_no_levels() -> &'static str {
    texts::mic_test_no_levels()
}

/// `SILENT_SECONDS` of localSourceAudio.ts: a chosen application may pause
/// between two songs; only one quiet this many polls in a row counts.
pub const SILENT_POLLS: u32 = 3;

/// One poll of the Live sound's capture (`streams` playback streams of the
/// chosen `app`): `Some(Some(app))` once it stays without any, `Some(None)`
/// while it plays, `None` when nothing can be said ("every application",
/// or no count from the core).
pub fn silent_app(app: &str, streams: Option<u64>, quiet: &mut u32) -> Option<Option<String>> {
    if app.is_empty() {
        return None;
    }
    let streams = streams?;
    *quiet = if streams > 0 { 0 } else { *quiet + 1 };
    Some((*quiet >= SILENT_POLLS).then(|| app.to_owned()))
}

/// What the Live's sound is after a poll of its capture: whether that is
/// `live`, and [`silent_app`]'s word. `None`: as it was. Without a capture
/// (off, unavailable) a poll says nothing.
pub fn polled_sound(
    now: &LiveSound,
    live: bool,
    silent: Option<Option<String>>,
) -> Option<LiveSound> {
    match now {
        LiveSound::Sharing | LiveSound::Silent(_) | LiveSound::Ended => {}
        LiveSound::Off | LiveSound::Unavailable(_) => return None,
    }
    if !live {
        return Some(LiveSound::Ended);
    }
    match silent {
        Some(silent) => Some(silent.map_or(LiveSound::Sharing, LiveSound::Silent)),
        None => (*now == LiveSound::Ended).then_some(LiveSound::Sharing),
    }
}

/// Mute and deafen after "mute `want`" (unmuting also undeafens); `None`
/// when that changes nothing, so no cue plays and nothing is sent. Without
/// `speak` (GEL-84) the microphone stays closed: unmuting changes nothing.
pub fn mute_change(muted: bool, deafened: bool, want: bool, speak: bool) -> Option<(bool, bool)> {
    let want = want || !speak;
    let next = (want, deafened && want);
    (next != (muted, deafened)).then_some(next)
}

/// Mute, deafen and the mute choice under deafen a join starts with
/// (GEL-114, `joinVoice`): a move keeps the call's (`current`); from outside
/// a call it is the kept start (`kept`: the choice and deafen), with the
/// microphone closed on top when `mute` ("Zuschauen"). Without `speak`
/// (GEL-84) the microphone is closed whatever the choice, which stays for
/// the servers that let one speak.
pub fn join_flags(
    current: Option<(bool, bool, bool)>,
    kept: (bool, bool),
    mute: bool,
    speak: bool,
) -> (bool, bool, bool) {
    let (muted, deafened, choice) = match current {
        Some((muted, deafened, pre_deafen_muted)) => {
            (muted || deafened, deafened, pre_deafen_muted)
        }
        None => {
            let (choice, deafened) = (kept.0 || mute, kept.1);
            (choice || deafened, deafened, choice)
        }
    };
    (muted || !speak, deafened, choice)
}

/// The microphone's two switches (`applyLocalAudio`): its track, which
/// push-to-talk closes too, and the server's pause, which only mute and
/// deafen set. The producer's own pause stays unused: it is the same track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MicSwitches {
    pub enabled: bool,
    pub paused: bool,
}

pub fn mic_switches(muted: bool, deafened: bool, gate_open: bool) -> MicSwitches {
    let off = muted || deafened;
    MicSwitches {
        enabled: !off && gate_open,
        paused: off,
    }
}

/// `applySourceAudioChoice` of the desktop app, for a running Live whose
/// "Ton mitsenden" or application changed: whether its sound stops, and
/// whether a new capture starts.
pub fn source_audio_change(wanted: bool, running: bool, app_changed: bool) -> (bool, bool) {
    (
        running && (!wanted || app_changed),
        wanted && (!running || app_changed),
    )
}

/// Whose window a shared source is, from the `app` of its state; a source
/// without one is a screen, or a window the system does not name.
pub fn window_app(app: &serde_json::Value) -> Option<crate::Device> {
    let id = app["id"].as_str().filter(|id| !id.is_empty())?;
    Some(crate::Device {
        id: id.to_owned(),
        label: app["name"].as_str().unwrap_or_default().to_owned(),
    })
}

/// What becomes of a Live's sound once its publication is answered
/// (`addLocalSourceAudio`'s `mine()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublishedSound {
    /// Still the sound wanted: the others hear of it.
    Announce,
    /// Switched off meanwhile: the producer of this Live goes again.
    Close,
    /// Replaced meanwhile: the newer capture takes the producer over, or
    /// it belongs to another Live.
    Keep,
}

/// `current`: no change of the sound or the Live since it was asked;
/// `newer`: a capture holds the Live's sound now; `ours`: the seat's sound
/// producer is this Live's.
pub fn published_sound(current: bool, newer: bool, ours: bool) -> PublishedSound {
    if current {
        PublishedSound::Announce
    } else if !newer && ours {
        PublishedSound::Close
    } else {
        PublishedSound::Keep
    }
}

/// Whether a consumer that failed here is reported (`consumerFailed`),
/// which counts against the server's retries for its producer: not one
/// this client let go of meanwhile (a watch switched off), nor one the
/// server already took back (`forbidden`).
pub fn reports_consumer_failure(wanted: bool, code: Option<&str>) -> bool {
    wanted && code != Some("forbidden")
}

/// Whether the core's microphone error is a refused permission rather
/// than a missing or busy device (`micRefused`).
pub fn mic_refused(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    [
        "permission",
        "denied",
        "not allowed", // i18n-ok: a word of the core's error
        "notallowed",
        "access",
    ]
    .iter()
    .any(|w| e.contains(w))
}
pub fn no_media_core() -> &'static str {
    texts::no_media_core()
}

pub fn no_audio_device() -> &'static str {
    texts::no_audio_device()
}

pub fn engine_failed(reason: &str) -> String {
    texts::engine_failed(reason)
}

pub fn screen_failed(reason: &str) -> String {
    let reason = reason.trim();
    if reason.is_empty() {
        texts::screen_failed().into()
    } else {
        texts::screen_failed_because(reason)
    }
}

/// Another source did not start: the Live goes on with the one it has.
pub fn source_switch_failed() -> &'static str {
    texts::source_switch_failed()
}

/// A stable picture key per person and kind, so a tile keeps its key
/// across reconnects.
pub fn video_key(user: Uuid, kind: Kind) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in user.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (hash & !3) | if kind == Kind::S { 1 } else { 0 }
}

/// An error of the media core for the log, without the network addresses and
/// the SDP attributes (candidates, ICE passwords) it may quote.
pub fn for_log(error: &impl std::fmt::Display) -> String {
    let private = |word: &str| {
        let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != ':');
        word.parse::<std::net::IpAddr>().is_ok()
            || word.parse::<std::net::SocketAddr>().is_ok()
            || format!("[{word}").parse::<std::net::SocketAddr>().is_ok()
            || word.starts_with("a=")
            || word.starts_with("candidate:")
            || word.ends_with(".local")
    };
    error
        .to_string()
        .split_whitespace()
        .map(|word| if private(word) { "…" } else { word }) // i18n-ok
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The web's tests are the same (watchers.test.ts).
    #[test]
    fn a_viewer_sounds_once_as_they_start_and_stop() {
        let (mira, start) = (Uuid::from_u128(1), Instant::now());
        let mut viewers = LiveViewers::default();
        assert_eq!(viewers.note(mira, false, false, start), None);
        assert_eq!(
            viewers.note(mira, true, false, start),
            Some(Sound::ViewerJoin)
        );
        let later = start + VIEWER_SOUND_GAP;
        assert_eq!(viewers.note(mira, true, false, later), None);
        assert_eq!(
            viewers.note(mira, false, false, later),
            Some(Sound::ViewerLeave)
        );
    }

    #[test]
    fn several_viewers_within_two_seconds_make_one_sound() {
        let (mira, tom, start) = (Uuid::from_u128(1), Uuid::from_u128(2), Instant::now());
        let mut viewers = LiveViewers::default();
        assert_eq!(
            viewers.note(mira, true, false, start),
            Some(Sound::ViewerJoin)
        );
        assert_eq!(viewers.note(tom, true, false, start), None);
        let just_before = start + VIEWER_SOUND_GAP - Duration::from_millis(1);
        assert_eq!(viewers.note(mira, false, false, just_before), None);
        assert_eq!(
            viewers.note(tom, false, false, start + VIEWER_SOUND_GAP),
            Some(Sound::ViewerLeave)
        );
    }

    #[test]
    fn a_replay_of_viewers_is_silent_and_the_next_live_starts_over() {
        let (mira, now) = (Uuid::from_u128(1), Instant::now());
        let mut viewers = LiveViewers::default();
        assert_eq!(viewers.note(mira, true, true, now), None);
        assert_eq!(viewers.note(mira, true, false, now), None, "known already");
        viewers.clear();
        assert_eq!(viewers.note(mira, false, false, now), None);
        assert_eq!(
            viewers.note(mira, true, false, now),
            Some(Sound::ViewerJoin)
        );
    }

    #[test]
    fn a_chosen_application_counts_as_silent_after_three_quiet_polls() {
        let mut quiet = 0;
        assert_eq!(silent_app("Spotify", Some(0), &mut quiet), Some(None));
        assert_eq!(silent_app("Spotify", Some(0), &mut quiet), Some(None));
        assert_eq!(
            silent_app("Spotify", Some(0), &mut quiet),
            Some(Some("Spotify".into()))
        );
        // A song again: sharing.
        assert_eq!(silent_app("Spotify", Some(2), &mut quiet), Some(None));
        assert_eq!(quiet, 0);
        // "Every application" with nothing playing is ordinary silence.
        assert_eq!(silent_app("", Some(0), &mut quiet), None);
        assert_eq!(silent_app("Spotify", None, &mut quiet), None);
    }

    fn codec(mime: &str, parameters: Value) -> Value {
        json!({ "mimeType": mime, "parameters": parameters, "kind": "video" })
    }

    fn device_codecs() -> Vec<Value> {
        vec![
            codec("video/VP8", json!({})),
            codec("video/VP9", json!({ "profile-id": 2 })),
            codec("video/VP9", json!({ "profile-id": 0 })),
            codec(
                "video/H264",
                json!({ "packetization-mode": 0, "profile-level-id": "42e01f" }),
            ),
            codec(
                "video/H264",
                json!({ "packetization-mode": 1, "profile-level-id": "42e01f" }),
            ),
            codec("video/AV1", json!({})),
        ]
    }

    #[test]
    fn codec_follows_the_room_and_the_hardware() {
        let codecs = device_codecs();
        let soft = HardwareVideo::default();
        let pick = |allowed: Option<&[String]>, hardware| {
            choose_video_codec(&codecs, allowed, hardware, VideoChoice::default()).cloned()
        };
        let all: Vec<String> = [VP8, H264, VP9, AV1].map(String::from).to_vec();
        assert_eq!(pick(Some(&all), soft).unwrap()["mimeType"], "video/VP8");
        let hw = HardwareVideo { h264: true, ..soft };
        let h264 = pick(Some(&all), hw).unwrap();
        assert_eq!(h264["parameters"]["packetization-mode"], 1, "mode 1 only");
        let av1 = HardwareVideo { av1: true, ..hw };
        assert_eq!(pick(Some(&all), av1).unwrap()["mimeType"], "video/AV1");
        let vp9: Vec<String> = vec![VP9.into()];
        assert_eq!(
            pick(Some(&vp9), soft).unwrap()["parameters"]["profile-id"],
            0,
            "profile 0 only"
        );
        assert_eq!(pick(None, av1).unwrap()["mimeType"], "video/VP8");
    }

    #[test]
    fn codec_follows_the_troubleshooting_settings() {
        let codecs = device_codecs();
        let gpu = HardwareVideo::from_codecs(&json!({
            "h264": { "hardwareEncoder": true, "softwareEncoder": "x264enc" },
            "av1": { "hardwareEncoder": true, "softwareEncoder": null },
        }));
        let gpu_only = HardwareVideo::from_codecs(&json!({
            "h264": { "hardwareEncoder": true, "softwareEncoder": null },
        }));
        let pick = |allowed: &[&str], hardware, software, preferred| {
            let allowed: Vec<String> = allowed.iter().map(ToString::to_string).collect();
            let choice = VideoChoice {
                software,
                preferred,
            };
            mime(choose_video_codec(&codecs, Some(&allowed), hardware, choice).expect("a codec"))
        };
        use PreferredCodec::{Auto, Av1, H264 as Avc, Vp8};
        let all = [VP8, H264, VP9, AV1];

        assert_eq!(pick(&all, gpu, false, Auto), AV1);
        assert_eq!(pick(&all, gpu, true, Auto), VP8, "as without a GPU");

        assert_eq!(pick(&all, gpu, false, Vp8), VP8);
        assert_eq!(pick(&all, gpu, true, Avc), H264);
        assert_eq!(pick(&all, HardwareVideo::default(), false, Av1), AV1);

        assert_eq!(pick(&[VP8, VP9], gpu, false, Avc), VP8, "not in this room");
        assert_eq!(pick(&[VP8, H264], gpu, false, Av1), H264, "then automatic");

        assert_eq!(pick(&all, gpu_only, false, Avc), H264);
        assert_eq!(pick(&all, gpu_only, true, Avc), VP8, "no software encoder");
        assert_eq!(pick(&[H264, AV1], gpu_only, true, Auto), AV1);
        assert!(
            !gpu_only
                .for_choice(VideoChoice {
                    software: true,
                    preferred: Auto
                })
                .sends(Avc)
        );
        assert!(gpu_only.sends(Avc));
    }

    #[test]
    fn an_unknown_codec_setting_is_automatic() {
        for codec in PreferredCodec::ALL {
            assert_eq!(PreferredCodec::parse(codec.as_str()), codec);
        }
        assert_eq!(PreferredCodec::parse("vp9"), PreferredCodec::Auto);
    }

    #[test]
    fn av1_is_left_out_of_receiving_unless_it_decodes() {
        let caps = json!({ "codecs": [
            { "mimeType": "video/AV1", "preferredPayloadType": 45 },
            { "mimeType": "video/rtx", "preferredPayloadType": 46, "parameters": { "apt": 45 } },
            { "mimeType": "video/VP8", "preferredPayloadType": 96 },
            { "mimeType": "video/rtx", "preferredPayloadType": 97, "parameters": { "apt": 96 } },
        ], "headerExtensions": [] });
        let out = receivable_capabilities(&caps, false);
        let types: Vec<i64> = out["codecs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["preferredPayloadType"].as_i64().unwrap())
            .collect();
        assert_eq!(types, vec![96, 97]);
        assert_eq!(receivable_capabilities(&caps, true), caps);
    }

    #[test]
    fn opus_options_follow_the_mode() {
        let mic = codec_options(
            Kind::A,
            ProcessingMode::Enhanced,
            false,
            AudioQuality::Standard,
        );
        assert_eq!(mic["opusDtx"], true);
        assert_eq!(mic["opusStereo"], false);
        assert_eq!(mic["opusMaxAverageBitrate"], 128_000);
        let music = codec_options(
            Kind::A,
            ProcessingMode::Original,
            false,
            AudioQuality::Standard,
        );
        assert_eq!(music["opusDtx"], false);
        assert_eq!(music["opusStereo"], true);
        assert_eq!(music["opusMaxAverageBitrate"], 510_000);
        let live = codec_options(
            Kind::Sa,
            ProcessingMode::Enhanced,
            true,
            AudioQuality::Standard,
        );
        assert_eq!(live["opusMaxAverageBitrate"], 128_000);
        assert_eq!(live["opusStereo"], true);
        assert_eq!(
            codec_options(
                Kind::A,
                ProcessingMode::Browser,
                true,
                AudioQuality::Standard
            )["opusMaxAverageBitrate"],
            64_000
        );
        assert_eq!(
            codec_options(
                Kind::V,
                ProcessingMode::Enhanced,
                false,
                AudioQuality::Standard
            )["videoGoogleStartBitrate"],
            5000
        );
    }

    /// GEL-158: the channel's audio quality, as settings.test.ts.
    #[test]
    fn a_microphone_sends_at_the_channels_audio_quality() {
        use AudioQuality::{High, Music, Standard};
        let sent = |mode, economy| {
            [Standard, High, Music].map(|quality| {
                let rate = audio_bitrate(Kind::A, mode, economy, quality);
                let options = codec_options(Kind::A, mode, economy, quality);
                assert_eq!(options["opusMaxAverageBitrate"], rate);
                assert_eq!(options["opusStereo"], mode == ProcessingMode::Original);
                rate
            })
        };
        assert_eq!(
            sent(ProcessingMode::Enhanced, false),
            [128_000, 192_000, 256_000]
        );
        assert_eq!(sent(ProcessingMode::Original, false), [510_000; 3]);
        // Economy mode caps lower, whatever the channel allows.
        assert_eq!(sent(ProcessingMode::Enhanced, true), [64_000; 3]);
        assert_eq!(sent(ProcessingMode::Original, true), [64_000; 3]);
        // A Live's sound is no microphone.
        assert_eq!(
            audio_bitrate(Kind::Sa, ProcessingMode::Enhanced, false, High),
            510_000
        );
    }

    #[test]
    fn layers_by_codec() {
        assert_eq!(
            video_encodings(VP8, true)
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            video_encodings(VP9, true).unwrap()[0]["scalabilityMode"],
            VP9_SVC_MODE
        );
        assert!(video_encodings(VP9, false).is_none());
        assert!(video_encodings(AV1, true).is_none());
    }

    #[test]
    fn profiles_parse_like_the_web() {
        assert_eq!(
            stream_profile("1440p60"),
            StreamProfile {
                width: 2560,
                height: 1440,
                fps: 60
            }
        );
        assert_eq!(stream_profile("2160p24").width, 3840);
        assert_eq!(stream_profile("nonsense"), stream_profile("balanced"));
        assert_eq!(stream_profile("720p31"), stream_profile("balanced"));
        assert_eq!(capture_size(true, "balanced").height, 1080);
        assert_eq!(capture_size(false, "balanced").height, 720);
        assert_eq!(capture_size(false, "480p15").fps, 15);
    }

    #[test]
    fn upload_limits_split_by_pixels() {
        let profiles = [stream_profile("balanced"), stream_profile("detail")];
        assert_eq!(
            allocate_video_bitrates(&profiles, 0.0, false),
            vec![None, None]
        );
        let shares = allocate_video_bitrates(&profiles, 0.0, true);
        let total: u64 = shares.iter().map(|s| s.unwrap()).sum();
        assert!(total <= VIDEO_SEND_BUDGET);
        assert!(shares[1] > shares[0]);
        let ceilings = encoding_bitrates(&[4.0, 2.0, 1.0], 1280.0, 720.0, &[30.0; 3], &[], None);
        assert_eq!(ceilings, vec![172_800, 691_200, 2_764_800]);
        let split = encoding_bitrates(
            &[4.0, 2.0, 1.0],
            1280.0,
            720.0,
            &[30.0; 3],
            &[],
            Some(1_000_000),
        );
        assert!(split.iter().sum::<u64>() <= 1_000_000);
    }

    #[test]
    fn video_parameters_set_every_layer() {
        let current = json!({ "encodings": [
            { "active": true, "scaleResolutionDownBy": 4 },
            { "active": true, "scaleResolutionDownBy": 2 },
            { "active": true, "scaleResolutionDownBy": 1, "networkPriority": "medium" },
        ]});
        let out = video_parameters(&current, stream_profile("balanced"), 1280, 720, None, None);
        assert_eq!(out["encodings"][2]["maxBitrate"], 2_764_800);
        assert_eq!(out["encodings"][0]["maxFramerate"], 30);
        assert_eq!(out["encodings"][2]["networkPriority"], "low");
        assert!(out["encodings"][0].get("networkPriority").is_none());
        let audio = audio_parameters(&json!({"encodings": [{}]}), 64_000);
        assert_eq!(audio["encodings"][0]["priority"], "high");
        assert_eq!(audio["encodings"][0]["maxBitrate"], 64_000);
    }

    #[test]
    fn a_live_is_sent_within_its_profile_at_any_time() {
        let sizes = |parameters: &Value| -> Vec<f64> {
            parameters["encodings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| 2880.0 / e["scaleResolutionDownBy"].as_f64().unwrap())
                .collect()
        };
        let mode = Some(ScreenMode::Smooth);
        let mut current = json!({ "encodings": [
            { "scaleResolutionDownBy": 4 }, { "scaleResolutionDownBy": 1 },
        ]});
        // From profile to profile, each time from what the sender has now.
        for (profile, widths, bitrate) in [
            ("1080p30", [480.0, 1920.0], 6_220_800),
            ("720p60", [320.0, 1280.0], 5_529_600),
            ("1440p30", [640.0, 2560.0], 11_059_200),
            // Never larger than what is captured.
            ("2160p30", [720.0, 2880.0], 13_996_800),
            ("1080p30", [480.0, 1920.0], 6_220_800),
        ] {
            current = video_parameters(&current, stream_profile(profile), 2880, 1620, None, mode);
            for (size, wanted) in sizes(&current).iter().zip(widths) {
                assert!((size - wanted).abs() < 0.01, "{profile}: {current}");
            }
            assert_eq!(current["encodings"][1]["maxBitrate"], bitrate, "{profile}");
        }
        // A screen on its side fits by its height.
        let portrait =
            video_parameters(&current, stream_profile("1080p30"), 1080, 1920, None, mode);
        let scale = portrait["encodings"][1]["scaleResolutionDownBy"].as_f64();
        assert!((scale.unwrap() - 1920.0 / 1080.0).abs() < 0.001);
        // The only stream of a codec without layers has no factor yet.
        let single = json!({ "encodings": [{ "active": true }] });
        let single = video_parameters(&single, stream_profile("1080p30"), 3840, 2160, None, mode);
        assert_eq!(single["encodings"][0]["scaleResolutionDownBy"], 2.0);
    }

    #[test]
    fn a_sharp_live_keeps_its_upload_for_the_full_size_layer() {
        let current = json!({ "encodings": [
            { "scaleResolutionDownBy": 4 },
            { "scaleResolutionDownBy": 2 },
            { "scaleResolutionDownBy": 1 },
        ]});
        let profile = stream_profile("1080p30");
        let sharp = video_parameters(&current, profile, 1920, 1080, None, Some(ScreenMode::Sharp));
        let rates: Vec<u64> = (0..3)
            .map(|i| sharp["encodings"][i]["maxFramerate"].as_u64().unwrap())
            .collect();
        assert_eq!(rates, vec![15, 15, 30]);
        // The smaller layers are capped for their own 15 FPS, at half weight.
        assert_eq!(sharp["encodings"][1]["maxBitrate"], 388_800);
        assert_eq!(sharp["encodings"][2]["maxBitrate"], 6_220_800);
        assert_eq!(sharp["degradationPreference"], "maintain-resolution");
        assert_eq!(sharp["contentHint"], "text");

        let smooth = video_parameters(
            &current,
            profile,
            1920,
            1080,
            None,
            Some(ScreenMode::Smooth),
        );
        assert_eq!(smooth["encodings"][0]["maxFramerate"], 30);
        assert_eq!(smooth["degradationPreference"], "default");
        assert_eq!(smooth["contentHint"], "detail");

        // One stream (AV1) or a camera: every layer at the profile's rate.
        assert_eq!(
            layer_frame_rates(&[1.0], 30, Some(ScreenMode::Sharp)),
            vec![30]
        );
        assert_eq!(
            layer_frame_rates(&[4.0, 2.0, 1.0], 30, None),
            vec![30, 30, 30]
        );
    }

    #[test]
    fn the_fake_microphone_keeps_speaking_through_its_beeps() {
        let origin = Instant::now();
        let at = |ms: u64| origin + Duration::from_millis(ms);
        assert!(fake_beep_level(origin, at(0)) >= SPEAKING_LEVEL);
        assert!(
            fake_beep_level(origin, at(150)) >= SPEAKING_LEVEL,
            "the next window"
        );
        assert!(
            fake_beep_level(origin, at(250)) < SPEAKING_LEVEL,
            "quartered twice"
        );
        assert!(
            fake_beep_level(origin, at(510)) >= SPEAKING_LEVEL,
            "the next beep"
        );
        // Polled as fake calls do, with up to 40 ms of lateness, the ring
        // never drops between beeps.
        let user = Uuid::from_u128(1);
        let mut speaking = Speaking::default();
        for poll in 0..80u64 {
            let late = (poll * 37) % 41;
            let now = at(poll * BROWSER_SPEAKING_POLL.as_millis() as u64 + late);
            speaking.note(user, fake_beep_level(origin, now), now);
            assert_eq!(speaking.speaking(now), vec![user], "poll {poll}");
        }
    }

    /// A detector on a clock the test moves: `run` feeds one sample every
    /// 120 ms for `time` and returns whether the last one showed the
    /// notice; `state` is what it said in full. It starts alone in a call
    /// with a microphone that delivers nothing.
    struct Silence {
        mic: SilentMic,
        now: Instant,
        sample: SilentMicSample<'static>,
        state: SilentMicState,
    }

    const SILENT_STEP: Duration = Duration::from_millis(120);
    const DEAD: Option<f64> = Some(-100.0);
    const ROOM: Option<f64> = Some(SILENT_MIC_FLOOR_DB + 10.0);

    impl Silence {
        fn new() -> Self {
            Self {
                mic: SilentMic::default(),
                now: Instant::now(),
                sample: SilentMicSample {
                    level_db: DEAD,
                    device: Some("headset"),
                    muted: false,
                    held: false,
                    mic: crate::MicStatus::Live,
                },
                state: SilentMicState::default(),
            }
        }

        fn run(&mut self, time: Duration) -> bool {
            let mut passed = Duration::ZERO;
            while passed < time {
                passed += SILENT_STEP;
                self.now += SILENT_STEP;
                self.state = self.mic.note(self.sample, self.now);
            }
            self.state.notice
        }
    }

    #[test]
    fn a_silent_microphone_is_noticed_after_eight_seconds() {
        let mut s = Silence::new();
        // The product rule itself, not the constant.
        assert!(
            !s.run(Duration::from_secs(8) - SILENT_STEP),
            "not before 8 s"
        );
        assert!(s.run(2 * SILENT_STEP), "after 8 s");
    }

    /// GEL-515 (F4): the notice may come again in the same call, after a
    /// new silent stretch of its own.
    #[test]
    fn the_notice_goes_with_a_signal_and_comes_back_after_a_new_silent_stretch() {
        let mut s = Silence::new();
        assert!(s.run(SILENT_MIC + SILENT_STEP));
        s.sample.level_db = ROOM;
        assert!(!s.run(SILENT_STEP), "a signal takes it away");
        s.sample.level_db = DEAD;
        assert!(!s.run(SILENT_MIC - SILENT_STEP));
        assert!(s.run(2 * SILENT_STEP), "the same device, silent again");
        s.sample.level_db = ROOM;
        s.run(SILENT_STEP);
        s.sample.level_db = DEAD;
        s.sample.device = Some("webcam");
        assert!(!s.run(SILENT_MIC - SILENT_STEP));
        assert!(s.run(2 * SILENT_STEP), "another device, also dead");
    }

    /// GEL-515 (F4): "Mikrofon sendet wieder" for a few seconds.
    #[test]
    fn a_signal_after_the_notice_is_said_briefly() {
        let mut s = Silence::new();
        s.run(SILENT_MIC + SILENT_STEP);
        assert!(!s.state.back);
        s.sample.level_db = ROOM;
        s.run(SILENT_STEP);
        assert_eq!(
            s.state,
            SilentMicState {
                silent: false,
                notice: false,
                back: true
            }
        );
        s.run(SILENT_MIC_BACK - 2 * SILENT_STEP);
        assert!(s.state.back, "not gone before 4 s");
        s.run(2 * SILENT_STEP);
        assert!(!s.state.back, "gone after 4 s");
        // Without a notice before, a signal says nothing.
        let mut quiet = Silence::new();
        quiet.run(SILENT_MIC - SILENT_STEP);
        quiet.sample.level_db = ROOM;
        quiet.run(SILENT_STEP);
        assert!(!quiet.state.back);
        // Muting takes it away.
        let mut muted = Silence::new();
        muted.run(SILENT_MIC + SILENT_STEP);
        muted.sample.level_db = ROOM;
        muted.run(SILENT_STEP);
        muted.sample.muted = true;
        muted.run(SILENT_STEP);
        muted.sample.muted = false;
        muted.run(SILENT_STEP);
        assert!(!muted.state.back);
    }

    #[test]
    fn a_new_silent_stretch_counts_while_the_signal_is_said() {
        let mut s = Silence::new();
        s.run(SILENT_MIC + SILENT_STEP);
        s.sample.level_db = ROOM;
        s.run(SILENT_STEP);
        s.sample.level_db = DEAD;
        assert!(!s.run(SILENT_STEP));
        assert!(s.state.back);
        assert!(!s.run(SILENT_MIC - 2 * SILENT_STEP));
        assert!(!s.state.back);
        assert!(s.run(2 * SILENT_STEP));
    }

    /// Design review F4: another device is no proof that it works.
    #[test]
    fn the_notice_stays_when_another_device_is_chosen_until_that_one_sends() {
        let mut s = Silence::new();
        assert!(s.run(SILENT_MIC + SILENT_STEP));
        s.sample.device = Some("webcam");
        assert!(s.run(SILENT_STEP));
        assert!(s.run(3 * SILENT_MIC));
        s.sample.level_db = ROOM;
        assert!(!s.run(SILENT_STEP));
        // Then that one falls silent too: after its own 8 s.
        s.sample.level_db = DEAD;
        assert!(!s.run(SILENT_MIC - SILENT_STEP));
        assert!(s.run(2 * SILENT_STEP));
    }

    /// Design review F28: the native microphone test says it too, after
    /// the same 8 s, with nobody else to wait for.
    #[test]
    fn the_microphone_test_tells_a_silent_microphone() {
        let mut test = SilentTestMic::default();
        let mut now = Instant::now();
        let mut run = |level: Option<f64>, time: Duration| {
            let mut silent = false;
            let mut passed = Duration::ZERO;
            while passed < time {
                passed += SILENT_STEP;
                now += SILENT_STEP;
                silent = test.note(level, now);
            }
            silent
        };
        assert!(!run(DEAD, SILENT_MIC - SILENT_STEP));
        assert!(run(DEAD, 2 * SILENT_STEP));
        assert!(!run(ROOM, SILENT_STEP), "a signal takes it away");
    }

    #[test]
    fn a_quiet_room_is_no_silent_microphone() {
        let mut s = Silence::new();
        for _ in 0..4 {
            s.sample.level_db = DEAD;
            assert!(!s.run(SILENT_MIC - 2 * SILENT_STEP));
            // Room noise, far below speech.
            s.sample.level_db = Some(-70.0);
            assert!(!s.run(SILENT_STEP));
        }
    }

    #[test]
    fn a_converters_last_bit_is_no_signal() {
        let mut s = Silence::new();
        s.sample.level_db = Some(-90.0);
        assert!(s.run(SILENT_MIC + SILENT_STEP));
    }

    /// Design review F6: push-to-talk counts the time its key holds the
    /// microphone open, across presses.
    #[test]
    fn push_to_talk_counts_while_its_key_is_held_and_waits_between() {
        let mut s = Silence::new();
        s.sample.held = true;
        assert!(!s.run(3 * SILENT_MIC), "the key is up");
        s.sample.held = false;
        assert!(!s.run(SILENT_MIC / 2));
        s.sample.held = true;
        assert!(!s.run(3 * SILENT_MIC));
        s.sample.held = false;
        assert!(!s.run(SILENT_MIC / 2 - SILENT_STEP));
        assert!(s.run(2 * SILENT_STEP), "the holds add up");
        // Let go, it stays: nothing came yet.
        s.sample.held = true;
        assert!(s.run(SILENT_MIC));
    }

    #[test]
    fn a_missing_microphone_is_no_silent_microphone() {
        let mut s = Silence::new();
        for mic in [crate::MicStatus::Unavailable, crate::MicStatus::Denied] {
            s.sample.mic = mic;
            assert!(!s.run(3 * SILENT_MIC), "{mic:?}");
        }
        s.sample.mic = crate::MicStatus::Live;
        assert!(!s.run(SILENT_MIC - SILENT_STEP), "the count starts over");
        assert!(s.run(2 * SILENT_STEP));
    }

    #[test]
    fn a_muted_microphone_says_nothing_and_starts_over() {
        let mut s = Silence::new();
        s.sample.muted = true;
        assert!(!s.run(3 * SILENT_MIC));
        s.sample.muted = false;
        assert!(!s.run(SILENT_MIC - SILENT_STEP));
        assert!(s.run(2 * SILENT_STEP));
        // Muting takes the notice away; the microphone is still dead after.
        s.sample.muted = true;
        assert!(!s.run(SILENT_STEP));
        s.sample.muted = false;
        assert!(!s.run(SILENT_MIC - SILENT_STEP));
        assert!(s.run(2 * SILENT_STEP));
    }

    #[test]
    fn time_nobody_measured_is_no_silence() {
        let mut s = Silence::new();
        s.run(SILENT_STEP);
        // The poll stood still for a minute.
        s.now += Duration::from_secs(60);
        assert!(!s.run(SILENT_STEP));
        // A capture that delivers no block is no silence either.
        s.sample.level_db = None;
        assert!(!s.run(3 * SILENT_MIC));
    }

    #[test]
    fn a_dismissed_notice_stays_away_until_the_device_changes_or_a_signal_comes() {
        let mut s = Silence::new();
        assert!(s.run(SILENT_MIC + SILENT_STEP));
        s.mic.dismiss();
        assert!(!s.run(2 * SILENT_MIC));
        // Design review F3: the microphone stays marked until a signal
        // comes.
        assert_eq!(
            s.state,
            SilentMicState {
                silent: true,
                notice: false,
                back: false
            }
        );
        // Another device starts over; the words come after its own 8 s.
        s.sample.device = Some("webcam");
        assert!(!s.run(SILENT_MIC - SILENT_STEP));
        assert!(!s.state.silent);
        assert!(s.run(2 * SILENT_STEP));
        s.sample.level_db = ROOM;
        assert!(!s.run(SILENT_STEP));
        assert!(!s.state.silent);
        // Put away, then a signal: the next silent stretch says it again.
        s.sample.level_db = DEAD;
        assert!(s.run(SILENT_MIC + SILENT_STEP));
        s.mic.dismiss();
        assert!(!s.run(SILENT_STEP));
        s.sample.level_db = ROOM;
        assert!(!s.run(SILENT_STEP));
        assert!(s.state.back);
        s.sample.level_db = DEAD;
        assert!(s.run(SILENT_MIC + SILENT_STEP));
    }

    /// GEL-169: the capture from the system default keeps its name ("")
    /// when the system's choice changes; its name in the listing tells.
    #[test]
    fn a_new_system_default_brings_the_notice_back() {
        let mut s = Silence::new();
        s.sample.device = Some("");
        assert!(s.run(SILENT_MIC + SILENT_STEP));
        s.mic.default_is("default: headset");
        assert!(s.run(SILENT_STEP), "the first name is no change");
        // The user makes a working microphone the default.
        s.mic.default_is("default: webcam");
        assert!(
            s.run(SILENT_STEP),
            "another device: the notice stays until it sends (F4)"
        );
        s.sample.level_db = ROOM;
        assert!(!s.run(SILENT_MIC));
        // Then one that is dead too.
        s.sample.level_db = DEAD;
        s.mic.default_is("default: dock");
        assert!(!s.run(SILENT_MIC - SILENT_STEP), "not before 8 s");
        assert!(s.run(2 * SILENT_STEP), "the new default is silent as well");
        // A notice put away comes back with the next default, after its
        // own 8 s.
        s.mic.dismiss();
        assert!(!s.run(SILENT_STEP));
        s.mic.default_is("default: dock");
        assert!(!s.run(2 * SILENT_MIC), "asked again, still the same");
        s.mic.default_is("default: headset");
        assert!(!s.run(SILENT_MIC - SILENT_STEP), "not before 8 s");
        assert!(s.run(2 * SILENT_STEP));
    }

    /// The listing runs on libwebrtc's worker thread: it is asked only
    /// where its answer can change something, and not with every sample.
    #[test]
    fn the_system_default_is_asked_only_once_its_notice_came() {
        let mut s = Silence::new();
        s.sample.device = Some("");
        s.run(SILENT_MIC - SILENT_STEP);
        assert!(!s.mic.asks_default(s.now), "still counting");
        assert!(s.run(2 * SILENT_STEP));
        assert!(s.mic.asks_default(s.now), "the notice came");
        assert!(!s.mic.asks_default(s.now), "asked just now");
        s.now += Duration::from_secs(5) - SILENT_STEP;
        assert!(!s.mic.asks_default(s.now), "not before 5 s");
        s.now += SILENT_STEP;
        assert!(s.mic.asks_default(s.now), "5 s later");
        // Put away, the next default still brings it back.
        s.mic.dismiss();
        s.now += Duration::from_secs(5);
        assert!(s.mic.asks_default(s.now));
        // Gone with a signal, a new default changes nothing: its silence
        // brings the notice back by itself (GEL-515).
        s.sample.level_db = ROOM;
        s.run(SILENT_STEP);
        s.now += Duration::from_secs(5);
        assert!(!s.mic.asks_default(s.now));

        // A chosen device has its own name: a new one is seen without.
        let mut chosen = Silence::new();
        assert!(chosen.run(SILENT_MIC + SILENT_STEP));
        assert!(!chosen.mic.asks_default(chosen.now));
    }

    #[test]
    fn the_listing_names_the_system_default_where_it_knows_it() {
        // PulseAudio (libwebrtc's device 0).
        let pulse = json!({ "inputs": [
            { "id": "", "name": "default: alsa_input.usb-headset" },
            { "id": "alsa_input.usb-headset", "name": "Headset" },
        ], "outputs": [{ "id": "", "name": "default: alsa_output.pci" }] });
        assert_eq!(
            default_input(&pulse),
            Some("default: alsa_input.usb-headset")
        );
        // Windows: the default is a role, the listing has only the word.
        let windows = json!({ "inputs": [
            { "id": "", "name": "Default" },
            { "id": "{0.0.1}", "name": "Headset" },
        ] });
        assert_eq!(default_input(&windows), None);
        // Dummy audio lists nothing.
        assert_eq!(default_input(&json!({ "inputs": [] })), None);
        assert_eq!(default_input(&Value::Null), None);
    }

    #[test]
    fn the_capture_level_is_read_where_the_core_reports_it() {
        let levels = json!({"input": 0, "inputDb": -72.5});
        assert_eq!(input_db(&levels, true), Some(-72.5));
        // No such level: nothing to hold against the floor.
        assert_eq!(input_db(&json!({"input": 0}), true), None);
        // The window of a capture that stands still is an old one.
        assert_eq!(input_db(&levels, false), None);
    }

    #[test]
    fn speaking_holds_for_a_moment() {
        let start = Instant::now();
        let user = Uuid::new_v4();
        let mut speaking = Speaking::default();
        speaking.note(user, Speaking::level(10.0, true), start);
        assert_eq!(speaking.speaking(start), vec![user]);
        assert_eq!(
            speaking.speaking(start + Duration::from_millis(399)),
            vec![user]
        );
        assert!(speaking.speaking(start + SPEAKING_HOLD).is_empty());
        speaking.note(user, Speaking::level(10.0, false), start);
        assert!(
            speaking.speaking(start).is_empty(),
            "a still meter is silence"
        );
        speaking.note(user, Speaking::level(5.0, true), start);
        assert!(speaking.speaking(start).is_empty(), "below the threshold");
    }

    #[test]
    fn bitrate_stands_in_for_the_level() {
        assert_eq!(bitrate_level(19, 0.25), 0.0, "DTX silence");
        assert!(bitrate_level(2742, 0.25) >= SPEAKING_LEVEL, "a tone");
        assert_eq!(bitrate_level(100, 0.0), 0.0);
    }

    #[test]
    fn quality_bars() {
        assert_eq!(quality_level(None, None), 0);
        assert_eq!(quality_level(Some(20.0), Some(0.0)), 4);
        assert_eq!(quality_level(Some(200.0), None), 3);
        assert_eq!(quality_level(Some(20.0), Some(0.06)), 2);
        assert_eq!(quality_level(Some(600.0), Some(0.0)), 1);
        let stats = json!([
            { "type": "candidate-pair", "state": "succeeded", "nominated": true, "currentRoundTripTime": 0.042 },
            { "type": "inbound-rtp", "kind": "audio", "packetsLost": 2, "packetsReceived": 98 },
        ]);
        assert_eq!(transport_rtt_ms(&stats), Some(42.0));
        assert_eq!(audio_packets(&stats), (2, 98));
    }

    #[test]
    fn quality_bars_when_alone() {
        // Alone the receive transport never connects: no pair, no inbound.
        let recv = json!({ "rtc": [
            { "type": "candidate-pair", "state": "waiting", "nominated": false },
        ]});
        let send = json!({ "rtc": [
            { "id": "p", "type": "candidate-pair", "state": "succeeded", "nominated": true, "currentRoundTripTime": 0.031 },
            { "id": "o", "type": "outbound-rtp", "kind": "audio", "packetsSent": 500, "remoteId": "r" },
            { "id": "r", "type": "remote-inbound-rtp", "kind": "audio", "packetsLost": 5 },
            { "id": "v", "type": "outbound-rtp", "kind": "video", "packetsSent": 9000 },
        ]});
        assert_eq!(transport_rtt_ms(&recv), None);
        assert_eq!(audio_packets(&recv), (0, 0));
        let stats = merge_stats(&[send, recv]);
        let rtt = transport_rtt_ms(&stats);
        assert_eq!(rtt, Some(31.0));
        // Sent packets count against the far end's loss, not as 100 % loss.
        assert_eq!(audio_packets(&stats), (5, 495));
        assert_eq!(quality_level(rtt, Some(5.0 / 500.0)), 4);
    }

    #[test]
    fn volumes() {
        assert_eq!(received_volume(1.0, 2.0, false, false), 2.0);
        assert_eq!(received_volume(3.0, 3.0, false, false), 4.0);
        assert_eq!(received_volume(1.0, 1.0, true, false), 0.0);
        assert_eq!(received_volume(1.0, 1.0, false, true), 0.0);
    }

    /// GEL-215: down within 50 ms, back over 600 ms, the same way in many
    /// steps as in one (web liveDucking.test.ts).
    #[test]
    fn the_lives_go_down_quickly_and_come_back_slowly() {
        let after = |db, target, ms| duck_step(db, target, Duration::from_millis(ms));
        assert!((after(0.0, -12.0, 50) + 11.4).abs() < 0.05);
        assert!((after(-12.0, 0.0, 600) + 0.6).abs() < 0.05);
        assert!(after(-12.0, 0.0, 100) < -7.0, "a pause brings back little");
        let steps = |count| (0..count).fold(-12.0, |db, _| after(db, 0.0, 10));
        assert!((steps(30) - after(-12.0, 0.0, 300)).abs() < 1e-6);
        assert_eq!(steps(100), 0.0);
    }

    #[test]
    fn voices_have_places_from_two_other_people_on() {
        let (ada, bea, cem) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let places = HashMap::from([(ada, -0.54), (bea, 0.0), (cem, 0.54)]);
        assert_eq!(
            voice_places(&[ada, bea], &places),
            HashMap::from([(ada, -0.54)]),
            "no place for who is in the centre or not in the call"
        );
        assert_eq!(voice_places(&[ada], &places), HashMap::new());
    }

    #[test]
    fn the_media_server_hears_of_each_hidden_camera_once() {
        let (ada, bea) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut seat = HiddenCameras::default();
        assert_eq!(seat.change([ada].into()), [(ada, false)]);
        assert_eq!(seat.change([ada].into()), []);
        assert_eq!(seat.change([ada, bea].into()), [(bea, false)]);
        assert_eq!(seat.change([bea].into()), [(ada, true)]);
        // A new seat hears of all of them again.
        let mut next = HiddenCameras::default();
        assert_eq!(next.change([bea].into()), [(bea, false)]);
    }

    #[test]
    fn muting_again_changes_nothing() {
        assert_eq!(mute_change(false, false, true, true), Some((true, false)));
        assert_eq!(mute_change(true, false, true, true), None);
        assert_eq!(mute_change(false, false, false, true), None);
        // Deafened is muted: muting again is no change, unmuting undeafens.
        assert_eq!(mute_change(true, true, true, true), None);
        assert_eq!(mute_change(true, true, false, true), Some((false, false)));
    }

    /// GEL-84: without `speak` nothing unmutes, deafened or not.
    #[test]
    fn without_speak_nothing_unmutes() {
        assert_eq!(mute_change(true, false, false, false), None);
        assert_eq!(mute_change(true, true, false, false), None);
        assert_eq!(mute_change(true, false, true, false), None);
    }

    /// GEL-114: a call from outside one starts as this device keeps it,
    /// "Zuschauen" closes the microphone on top, a move keeps the call's.
    #[test]
    fn a_join_starts_as_kept_and_a_move_keeps_the_call() {
        // (muted, deafened, mute choice under deafen)
        assert_eq!(
            join_flags(None, (false, false), false, true),
            (false, false, false)
        );
        assert_eq!(
            join_flags(None, (true, false), false, true),
            (true, false, true)
        );
        assert_eq!(
            join_flags(None, (false, true), false, true),
            (true, true, false)
        );
        assert_eq!(
            join_flags(None, (false, false), true, true),
            (true, false, true)
        );
        assert_eq!(
            join_flags(None, (false, true), true, true),
            (true, true, true)
        );
        let call = Some((false, false, false));
        assert_eq!(
            join_flags(call, (true, true), true, true),
            (false, false, false)
        );
        let deafened = Some((true, true, false));
        assert_eq!(
            join_flags(deafened, (false, false), false, true),
            (true, true, false)
        );
    }

    /// GEL-84: without `speak` a join and a move start muted; the choice
    /// stays open for the next server that lets one speak.
    #[test]
    fn without_speak_a_join_starts_muted_and_keeps_the_choice() {
        assert_eq!(
            join_flags(None, (false, false), false, false),
            (true, false, false)
        );
        assert_eq!(
            join_flags(Some((false, false, false)), (false, false), false, false),
            (true, false, false)
        );
        assert_eq!(
            join_flags(None, (false, true), false, false),
            (true, true, false)
        );
    }

    #[test]
    fn media_errors_rebuild_a_half_built_seat_and_renew_a_refused_one() {
        use MediaErrorAction::*;
        use MediaStage::*;
        for code in [
            "unavailable",
            "room_full",
            "forbidden",
            "negotiation_failed",
            "bad_request",
        ] {
            assert_eq!(media_error_action(code, Building, false), Rebuild, "{code}");
        }
        assert_eq!(media_error_action("unauthorized", Seat, false), Renew);
        assert_eq!(media_error_action("unauthorized", Building, false), Renew);
        assert_eq!(media_error_action("gone", Seat, false), Rebuild);
        assert_eq!(media_error_action("update_required", Seat, false), Leave);
        for code in ["unavailable", "room_full", "too_many_devices"] {
            assert_eq!(media_error_action(code, Join, false), Leave, "{code}");
            assert_eq!(media_error_action(code, Join, true), Rebuild, "{code}");
        }
        assert_eq!(
            media_error_action("forbidden", Seat, false),
            Notify { once: false }
        );
        assert_eq!(
            media_error_action("bad_request", Seat, false),
            Notify { once: true }
        );
        assert_eq!(media_error_action("ice_failed", Seat, false), Ignore);
    }

    #[test]
    fn a_lost_call_names_the_side_at_fault() {
        let path = |signalling, connected| MediaPath {
            signalling,
            connected,
        };
        use LostCause::*;
        use Signalling::*;
        assert_eq!(lost_cause(path(Some(Silent), false)), ServerDown);
        assert_eq!(lost_cause(path(Some(Silent), true)), ServerDown);
        assert_eq!(lost_cause(path(Some(Answered), false)), NetworkBlocked);
        // A transport that connected once is no blocked path.
        assert_eq!(lost_cause(path(Some(Answered), true)), ConnectionLost);
        assert_eq!(lost_cause(MediaPath::default()), ConnectionLost);
        for code in [
            "request_timeout",
            "connection_closed",
            "connect_timeout",
            "network",
        ] {
            assert!(signalling_silent(code), "{code}");
        }
        for code in ["gone", "unauthorized", "unavailable"] {
            assert!(!signalling_silent(code), "{code}");
        }
        assert!(ServerDown.diagnosable() && NetworkBlocked.diagnosable());
        assert!(!SeatConflict.diagnosable() && !ConnectionLost.diagnosable());
    }

    /// The web says the same, word for word (GEL-542).
    #[test]
    fn a_refused_seat_says_what_the_web_says() {
        let web = include_str!("../../../web/src/i18n/catalogs/voice.ts");
        for code in ["unavailable", "room_full", "too_many_devices"] {
            for locale in [gelabber_i18n::Locale::De, gelabber_i18n::Locale::En] {
                let _language = gelabber_i18n::on_this_thread(locale);
                let text = media_error_message(code);
                assert!(web.contains(&format!("\"{text}\"")), "{code}: {text}");
            }
        }
    }

    /// The web says the same, word for word (GEL-237).
    #[test]
    fn a_lost_call_says_what_the_web_says() {
        let web = include_str!("../../../web/src/i18n/catalogs/voice.ts");
        for cause in [
            LostCause::ServerDown,
            LostCause::NetworkBlocked,
            LostCause::SeatConflict,
            LostCause::ConnectionLost,
        ] {
            for locale in [gelabber_i18n::Locale::De, gelabber_i18n::Locale::En] {
                let _language = gelabber_i18n::on_this_thread(locale);
                let text = cause.message();
                assert!(web.contains(&format!("\"{text}\"")), "{cause:?}: {text}");
            }
        }
    }

    #[test]
    fn the_fourth_revocation_within_a_minute_ends_the_seat() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut seen = Vec::new();
        assert!(!revoked_too_often(&mut seen, at(0)));
        assert!(!revoked_too_often(&mut seen, at(10)));
        assert!(!revoked_too_often(&mut seen, at(20)));
        assert!(revoked_too_often(&mut seen, at(29)));
        // A seat that stayed up 30 s starts the count again.
        let mut seen = Vec::new();
        for s in [0, 20, 40] {
            assert!(!revoked_too_often(&mut seen, at(s)));
        }
        assert!(!revoked_too_often(&mut seen, at(70)));
        // Older than a minute no longer counts, even without a calm spell.
        let mut seen = Vec::new();
        for s in [0, 25, 50, 75] {
            assert!(!revoked_too_often(&mut seen, at(s)), "{s}");
        }
        assert!(revoked_too_often(&mut seen, at(80)));
    }

    #[test]
    fn push_to_talk_closes_the_track_and_leaves_the_server_running() {
        let open = |enabled, paused| MicSwitches { enabled, paused };
        // Key up: silent here, but no server pause that would resume it.
        assert_eq!(mic_switches(false, false, false), open(false, false));
        assert_eq!(mic_switches(false, false, true), open(true, false));
        // Mute and deafen close both, whatever the key.
        assert_eq!(mic_switches(true, false, true), open(false, true));
        assert_eq!(mic_switches(true, true, false), open(false, true));
    }

    /// GEL-827: Windows' audio service restarts during a Live with the sound
    /// of every application; its capture is opened again.
    #[test]
    fn an_interrupted_live_sound_is_said_and_comes_back() {
        let mut quiet = 0;
        let mut poll = |now: &LiveSound, live| {
            let silent = silent_app("", Some(u64::from(live)), &mut quiet);
            polled_sound(now, live, silent)
        };
        assert_eq!(poll(&LiveSound::Sharing, true), None);
        assert_eq!(poll(&LiveSound::Sharing, false), Some(LiveSound::Ended));
        assert_eq!(poll(&LiveSound::Ended, false), Some(LiveSound::Ended));
        assert_eq!(poll(&LiveSound::Ended, true), Some(LiveSound::Sharing));
        // Switched off meanwhile: a late poll does not switch it on.
        assert_eq!(poll(&LiveSound::Off, true), None);
        assert_eq!(poll(&LiveSound::Unavailable(None), true), None);
    }

    #[test]
    fn the_live_sound_follows_its_switch_and_application() {
        // Off during a Live: the sound stops, nothing new.
        assert_eq!(source_audio_change(false, true, false), (true, false));
        // On during a Live without sound: a capture starts.
        assert_eq!(source_audio_change(true, false, false), (false, true));
        // Another application: the sound is replaced.
        assert_eq!(source_audio_change(true, true, true), (true, true));
        // Another application while off: nothing to do.
        assert_eq!(source_audio_change(false, false, true), (false, false));
    }

    /// GEL-230: the saved application never turns into the window's, a choice
    /// made by hand holds for every source until the Live ends.
    #[test]
    fn a_shared_window_brings_its_application_for_this_source_only() {
        use crate::LiveApp;
        let game = json!({ "id": "game.exe", "name": "Spiel" });
        let mut app = LiveApp::default();
        assert_eq!((app.id("saved"), app.name("saved")), ("saved", "saved"));
        app.follow(window_app(&game));
        assert_eq!((app.id("saved"), app.name("saved")), ("game.exe", "Spiel"));
        // A screen, or a system that names nothing (Linux' portal).
        app.follow(window_app(&Value::Null));
        assert_eq!(app, LiveApp::Saved);
        assert_eq!(window_app(&json!({ "id": "", "name": "Spiel" })), None);

        let mut app = LiveApp::Chosen(String::new());
        app.follow(window_app(&game));
        assert_eq!(app.id("saved"), "", "every application, as chosen");
    }

    #[test]
    fn a_sound_switched_off_while_it_was_published_goes_again() {
        use PublishedSound::*;
        assert_eq!(published_sound(true, true, true), Announce);
        // Off during the publication: nothing announced, the producer goes.
        assert_eq!(published_sound(false, false, true), Close);
        // Another application meanwhile: its capture replaces the source.
        assert_eq!(published_sound(false, true, true), Keep);
        // The Live ended meanwhile: another Live's producer stays.
        assert_eq!(published_sound(false, false, false), Keep);
    }

    #[test]
    fn only_wanted_consumers_count_against_the_retries() {
        assert!(reports_consumer_failure(true, None));
        assert!(reports_consumer_failure(true, Some("sdk_failed")));
        // The watch went off while it was made, or the server took it back.
        assert!(!reports_consumer_failure(false, None));
        assert!(!reports_consumer_failure(true, Some("forbidden")));
    }

    #[test]
    fn backoff_doubles_to_four_seconds() {
        let waits: Vec<u64> = (0..7)
            .map(|n| seat_backoff(n, 1.0).as_millis() as u64)
            .collect();
        assert_eq!(waits, vec![250, 500, 1000, 2000, 4000, 4000, 4000]);
        assert_eq!(seat_backoff(0, 0.5).as_millis(), 200);
    }

    /// A seat that never connected in this join has a blocked path: seven
    /// rebuilds, however quick.
    #[test]
    fn a_seat_that_never_connected_is_rebuilt_seven_times() {
        let quick = Duration::from_secs(1);
        assert!(seat_retry(0, false, quick));
        assert!(seat_retry(SEAT_RETRIES - 1, false, quick));
        assert!(!seat_retry(SEAT_RETRIES, false, quick));
    }

    /// GEL-290: a seat that had connected is rebuilt for three minutes from
    /// the first failure of the run, however many attempts that takes.
    #[test]
    fn a_lost_seat_that_had_connected_is_rebuilt_for_three_minutes() {
        assert!(seat_retry(SEAT_RETRIES, true, Duration::from_secs(20)));
        assert!(seat_retry(50, true, Duration::from_secs(179)));
        assert!(!seat_retry(50, true, Duration::from_secs(180)));
        assert!(!seat_retry(0, true, Duration::from_secs(181)));
    }

    fn running_call(status: crate::CallStatus) -> crate::CallState {
        crate::CallState {
            status,
            server: Some(Uuid::from_u128(1)),
            channel: Some(Uuid::from_u128(2)),
            muted: true,
            deafened: true,
            pre_deafen_muted: false,
            ..crate::CallState::default()
        }
    }

    fn intent_of(state: &crate::CallState, now: i64) -> Option<CallIntent> {
        CallIntent::of(state, Uuid::from_u128(9), |_, _| "Lounge".into(), now)
    }

    /// GEL-290: a running call is stored with the microphone choice under
    /// deafen, and written again on a change and every 30 seconds.
    #[test]
    fn a_running_call_keeps_its_intent_current() {
        use crate::CallStatus::Connected;
        let call = running_call(Connected);
        let stored = follow_call(None, intent_of(&call, 1_000)).unwrap();
        assert_eq!(
            stored,
            CallIntent {
                server_id: Uuid::from_u128(1),
                channel_id: Uuid::from_u128(2),
                channel_name: "Lounge".into(),
                muted: false,
                deafened: true,
                user_id: Uuid::from_u128(9),
                at: 1_000,
            }
        );
        let later = 1_000 + CALL_INTENT_REFRESH_MS - 1;
        assert_eq!(
            follow_call(Some(&stored), intent_of(&call, later)),
            Some(stored.clone())
        );
        let renewed = follow_call(Some(&stored), intent_of(&call, later + 1)).unwrap();
        assert_eq!(renewed.at, later + 1);
        // Undeafened: written at once.
        let undeafened = crate::CallState {
            deafened: false,
            muted: false,
            ..call.clone()
        };
        let changed = follow_call(Some(&stored), intent_of(&undeafened, 2_000)).unwrap();
        assert_eq!((changed.deafened, changed.at), (false, 2_000));
        // Reconnecting is still the call.
        let reconnecting = running_call(crate::CallStatus::Reconnecting);
        assert!(follow_call(Some(&stored), intent_of(&reconnecting, 3_000)).is_some());
    }

    /// GEL-290: whatever ended the call — "Verlassen", a kick or ban, a
    /// refused seat, signing out or switching the instance (each leaves the
    /// call), the connection lost for good — the intent goes with it.
    #[test]
    fn every_end_of_the_call_clears_its_intent() {
        let stored = intent_of(&running_call(crate::CallStatus::Connected), 1_000);
        let ends = [
            // `leave`: deliberate, removed, signed out, another instance.
            crate::CallState::default(),
            // `give_up`: refused, or lost after the retries.
            crate::CallState {
                status: crate::CallStatus::Failed("Verbindung verloren".into()),
                ..crate::CallState::default()
            },
            // No media core: the channel stays, the call does not run.
            running_call(crate::CallStatus::Failed("kein Medienkern".into())),
        ];
        for end in ends {
            assert_eq!(
                follow_call(stored.as_ref(), intent_of(&end, 2_000)),
                None,
                "{end:?}"
            );
        }
    }

    /// GEL-290: a start rejoins its account's intent of the last five
    /// minutes once the gateway is ready, and drops any other.
    #[test]
    fn a_start_rejoins_a_fresh_intent_of_the_same_account() {
        let intent = intent_of(&running_call(crate::CallStatus::Connected), 1_000_000).unwrap();
        let me = intent.user_id;
        let at = intent.at;
        assert_eq!(resume(&intent, me, at + 60_000, false, false), Resume::Wait);
        assert_eq!(resume(&intent, me, at + 60_000, true, false), Resume::Join);
        let oldest = at + CALL_INTENT_MAX_AGE_MS;
        assert_eq!(resume(&intent, me, oldest, true, false), Resume::Join);
        assert_eq!(resume(&intent, me, oldest + 1, false, false), Resume::Drop);
        // Another account's.
        assert_eq!(
            resume(&intent, Uuid::from_u128(8), at, true, false),
            Resume::Drop
        );
        // Joined somewhere else before the gateway was ready.
        assert_eq!(resume(&intent, me, at, true, true), Resume::Drop);
        // A clock set back far does not keep it.
        let back = at - CALL_INTENT_MAX_AGE_MS - 1;
        assert_eq!(resume(&intent, me, back, true, false), Resume::Drop);
    }

    #[test]
    fn video_keys_are_stable_and_distinct() {
        let user = Uuid::new_v4();
        assert_eq!(video_key(user, Kind::V), video_key(user, Kind::V));
        assert_ne!(video_key(user, Kind::V), video_key(user, Kind::S));
    }

    /// GEL-28: "strong" is stored as the web stores it; a value this app
    /// does not know (a newer client's) is Standard.
    #[test]
    fn the_strong_filter_is_a_mode_of_its_own() {
        for mode in [
            ProcessingMode::Enhanced,
            ProcessingMode::Strong,
            ProcessingMode::Browser,
            ProcessingMode::Original,
        ] {
            assert_eq!(ProcessingMode::parse(mode.as_str()), mode);
        }
        assert_eq!(ProcessingMode::Strong.as_str(), "strong");
        assert_eq!(ProcessingMode::parse("stronger"), ProcessingMode::Enhanced);
        // The gate and Opus treat it as voice, like Standard.
        assert_eq!(
            GateMode::for_settings(ProcessingMode::Strong, false, true),
            GateMode::Auto
        );
        assert_eq!(
            codec_options(
                Kind::A,
                ProcessingMode::Strong,
                false,
                AudioQuality::Standard
            ),
            codec_options(
                Kind::A,
                ProcessingMode::Enhanced,
                false,
                AudioQuality::Standard
            )
        );
        assert_eq!(
            microphone_options(ProcessingMode::Strong, true, true, true, 1.0, json!(null))["processingMode"],
            "strong"
        );
    }

    #[test]
    fn the_noise_filter_is_read_from_the_meters() {
        let levels = json!({
            "filter": "standard",
            "strongFilter": {"state": "slow", "error": "", "msPerBlock": 6.25, "maxMs": 9.5},
        });
        assert_eq!(
            noise_filter_levels(&levels),
            Some(crate::NoiseFilterLevels {
                used: NoiseFilterUsed::Standard,
                strong: StrongFilterState::Slow,
                ms_per_block: 6.25,
                max_ms: 9.5,
            })
        );
        let active = json!({"filter": "strong", "strongFilter": {"state": "active"}});
        let read = noise_filter_levels(&active).unwrap();
        assert_eq!(
            (read.used, read.strong),
            (NoiseFilterUsed::Strong, StrongFilterState::Active)
        );
        for (state, parsed) in [
            ("off", StrongFilterState::Off),
            ("unavailable", StrongFilterState::Unavailable),
            ("loading", StrongFilterState::Loading),
            ("failed", StrongFilterState::Failed),
        ] {
            let levels = json!({"filter": "off", "strongFilter": {"state": state}});
            assert_eq!(noise_filter_levels(&levels).unwrap().strong, parsed);
        }
        // An older core reports neither.
        assert_eq!(noise_filter_levels(&json!({"denoised": true})), None);
    }

    /// GEL-184: only "slow" and "failed" end the camera; a source without
    /// an effect, or one whose effect still loads, goes on.
    #[test]
    fn a_background_effect_ends_the_camera_when_it_is_slow_or_failed() {
        let source = |state: &str, ms: f64| {
            serde_json::json!({"state": "live",
                "background": {"state": state, "msPerPicture": ms}})
        };
        assert_eq!(
            BackgroundProblem::of(&source("slow", 41.0)),
            Some(BackgroundProblem::Slow)
        );
        assert_eq!(
            BackgroundProblem::of(&source("failed", 0.0)),
            Some(BackgroundProblem::Failed)
        );
        for state in ["off", "loading", "active"] {
            assert_eq!(BackgroundProblem::of(&source(state, 12.0)), None, "{state}");
        }
        assert_eq!(BackgroundProblem::of(&serde_json::Value::Null), None);
        // Nothing is known before the first window of five seconds is over.
        assert!(!background_keeps_up(&source("active", 0.0)));
        assert!(background_keeps_up(&source("active", 12.0)));
        assert!(!background_keeps_up(&source("slow", 41.0)));
    }

    /// GEL-322: what the server says no to a conversation's call with ends
    /// the join with its own words; what may pass is tried again.
    #[test]
    fn a_refused_call_ends_and_says_why() {
        for (code, said) in [
            ("call_over", "Der Anruf ist schon vorbei."),
            ("call_unavailable", "Der Anruf ist gerade nicht möglich."),
            ("blocked", gelabber_i18n::auth::error_blocked()),
            ("peer_deleted", gelabber_i18n::auth::error_peer_deleted()),
        ] {
            assert!(refuses_join(code), "{code}");
            assert_eq!(gelabber_client::error_message(code), said);
        }
        assert!(refuses_join("forbidden") && refuses_join("not_found"));
        assert!(!refuses_join("unavailable") && !refuses_join("rate_limited"));
    }

    #[test]
    fn messages_follow_the_language() {
        assert_eq!(
            media_error_message("unavailable"),
            "Kein freier Sprachplatz."
        );
        assert_eq!(
            media_error_message("room_full"),
            "Dieser Sprachkanal ist voll."
        );
        assert_eq!(
            media_error_message("too_many_devices"),
            "Du bist auf zu vielen Geräten in Anrufen."
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(media_error_message("unavailable"), "No free voice seat.");
        assert_eq!(
            media_error_message("room_full"),
            "This voice channel is full."
        );
        assert_eq!(
            media_error_message("too_many_devices"),
            "You are in calls on too many devices."
        );
        assert_eq!(
            mic_denied(),
            "Microphone access not allowed, you’re only listening."
        );
        assert_eq!(
            screen_failed(" timeout "),
            "Screen capture could not be started (timeout)."
        );
    }

    #[test]
    fn a_logged_core_error_holds_no_address() {
        let error = "Failed to parse: \"a=candidate:1 1 udp 2122 192.168.1.7 50000 typ host\" \
            a=ice-pwd:secret c=IN IP6 fe80::1, 10.0.0.1:443 [2001:db8::1]:443 \
            candidate:2 (0f1e.local). Invalid m-line 3";
        assert_eq!(
            for_log(&error),
            "Failed to parse: … 1 udp 2122 … 50000 typ host\" … c=IN IP6 … … … … … Invalid m-line 3"
        );
    }
}
