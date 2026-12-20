//! The measurements behind the diagnostics tab and its JSON export (web
//! voice/diagnostics.ts, connectionSummary.ts): one sample every two
//! seconds while a call runs, its flows from libwebrtc's stats, the flows
//! grouped as people think of them, and the export's shape.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gelabber_i18n::{diagnostics as texts, intl};
use serde_json::{Value, json};

use crate::logic::{self, Kind};
use crate::{CallSettings, Connection};

/// `DIAGNOSTIC_LIMITS`.
pub const INTERVAL_MS: u64 = 2_000;
pub const SAMPLES: usize = 48;
pub const EVENTS: usize = 64;
pub const PHASES: usize = 16;
/// What of the export goes along with feedback: below the server's 256 KiB.
pub const FEEDBACK_BYTES: usize = 240 * 1024;

/// One sent or received track (`FlowStats`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flow {
    pub send: bool,
    pub audio: bool,
    /// `voice`, `camera`, `screen`, `screen-audio` or `video`.
    pub source: &'static str,
    pub codec: Option<String>,
    pub bitrate_bps: Option<f64>,
    pub loss: Option<f64>,
    pub packets_lost: Option<u64>,
    pub jitter_ms: Option<f64>,
    pub rtt_ms: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    /// `cpu`, `bandwidth` or `other`.
    pub limited_by: Option<String>,
    /// The encoder at work on a sent video, and whether it is hardware.
    pub encoder: Option<String>,
    pub encoder_hardware: Option<bool>,
    /// What a sent video is captured at: its size and frame rate.
    pub captured: Option<(u32, u32)>,
    pub captured_fps: Option<f64>,
    /// A received video froze or lost frames since the last answer.
    pub froze: bool,
    /// The share of received packets lost since the last answer.
    pub lost_now: Option<f64>,
}

/// The largest layer of `flows` that is really sent. A stopped layer keeps
/// its last size in the report.
pub fn largest_running(flows: &[Flow]) -> Option<&Flow> {
    let area = |f: &&Flow| u64::from(f.width.unwrap_or(0)) * u64::from(f.height.unwrap_or(0));
    flows
        .iter()
        .filter(|f| f.bitrate_bps != Some(0.0))
        .max_by_key(area)
        .or_else(|| flows.iter().max_by_key(area))
}

/// One picture's figures: what is measured over all its layers as one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub codec: Option<String>,
    /// 0 while no picture is sent or received.
    pub bitrate_bps: Option<f64>,
}

impl Picture {
    /// The largest running layer, with the bitrate of them all.
    pub fn of(flows: &[Flow]) -> Option<Self> {
        let largest = largest_running(flows)?;
        let rates: Vec<f64> = flows.iter().filter_map(|f| f.bitrate_bps).collect();
        Some(Self {
            width: largest.width,
            height: largest.height,
            fps: largest.fps,
            codec: largest.codec.clone(),
            bitrate_bps: (!rates.is_empty()).then(|| rates.iter().sum()),
        })
    }
}

#[derive(Debug, Default)]
pub struct PictureMeter {
    asked: Option<Instant>,
    pub counters: Counters,
}

impl PictureMeter {
    pub const EVERY: Duration = Duration::from_secs(1);
    const ASK_HOLDS: Duration = Duration::from_secs(3);

    pub fn ask(&mut self, now: Instant) {
        self.asked = Some(now);
    }

    pub fn asked(&self, now: Instant) -> bool {
        self.asked
            .is_some_and(|at| now.saturating_duration_since(at) < Self::ASK_HOLDS)
    }
}

/// The transport of a sample (`TransportSnapshot`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transport {
    pub relay: Option<bool>,
    pub rtt_ms: Option<f64>,
    pub available_out_bps: Option<f64>,
    pub available_in_bps: Option<f64>,
}

/// `DiagnosticSample` of the call's own connection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sample {
    /// ISO 8601, UTC.
    pub at: String,
    /// `voice-only`, `stream-on` …
    pub phase: &'static str,
    pub transport: Transport,
    pub flows: Vec<Flow>,
}

impl Sample {
    /// `callQuality` of the sample, as the call bar and popover show it.
    pub fn connection(&self) -> Connection {
        let audio: Vec<&Flow> = self.flows.iter().filter(|f| f.audio).collect();
        let rtt = self
            .transport
            .rtt_ms
            .or_else(|| worst(audio.iter().map(|f| f.rtt_ms)));
        let total = |send: bool| {
            let rates: Vec<f64> = self
                .flows
                .iter()
                .filter(|f| f.send == send)
                .filter_map(|f| f.bitrate_bps)
                .collect();
            (!rates.is_empty()).then(|| rates.iter().sum())
        };
        Connection {
            rtt_ms: rtt,
            loss: worst(audio.iter().map(|f| f.loss)),
            relay: self.transport.relay,
            sent_bps: total(true),
            received_bps: total(false),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "at": self.at,
            "phase": self.phase,
            "voice": {
                "role": "voice",
                "transport": {
                    "path": self.transport.relay.map(|r| if r { "turn" } else { "direct" }),
                    "rttMs": self.transport.rtt_ms,
                    "availableOutgoingBps": self.transport.available_out_bps,
                    "availableIncomingBps": self.transport.available_in_bps,
                },
                "flows": self.flows.iter().map(Flow::to_json).collect::<Vec<_>>(),
            },
            "watch": null,
        })
    }
}

impl Flow {
    fn to_json(&self) -> Value {
        json!({
            "direction": if self.send { "send" } else { "recv" },
            "kind": if self.audio { "audio" } else { "video" },
            "source": self.source,
            "codec": self.codec,
            "measuredBitrateBps": self.bitrate_bps,
            "packetLoss": self.loss,
            "packetsLost": self.packets_lost,
            "jitterMs": self.jitter_ms,
            "rttMs": self.rtt_ms,
            "width": self.width,
            "height": self.height,
            "fps": self.fps,
            "qualityLimitationReason": self.limited_by,
            "encoder": self.encoder,
            "encoderHardware": self.encoder_hardware,
        })
    }
}

fn worst(values: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    values
        .flatten()
        .filter(|v| v.is_finite())
        .fold(None, |a: Option<f64>, v| Some(a.map_or(v, |a| a.max(v))))
}

/// A noted event (`DiagnosticEvent`): stream start and stop, recovery …
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub at: String,
    pub kind: &'static str,
    pub detail: String,
}

/// `VideoChoice`: what this device and the room can do with video.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoCaps {
    /// `video/vp8` …, as the server lists them for the room.
    pub room_codecs: Option<Vec<String>>,
    pub encoders: logic::HardwareVideo,
    pub decodes_av1: bool,
}

impl VideoCaps {
    fn to_json(&self, app_version: &str) -> Value {
        json!({
            "roomCodecs": self.room_codecs,
            "encoders": {
                "av1": self.encoders.av1,
                "h264": self.encoders.h264,
                "vp9Svc": self.encoders.vp9_svc,
            },
            "decodesAv1": self.decodes_av1,
            "desktopApp": app_version,
        })
    }
}

/// What the tab and the export read.
#[derive(Clone, Debug, Default)]
pub struct Diagnostics {
    pub video: Option<VideoCaps>,
    pub samples: VecDeque<Sample>,
    pub events: VecDeque<Event>,
    /// `(at, phase)` whenever the phase changed.
    pub phases: VecDeque<(String, &'static str)>,
    pub counters: Counters,
}

/// What each stats entry had counted at the last answer, for rates.
#[derive(Clone, Debug, Default)]
pub struct Counters(HashMap<String, Counted>);

#[derive(Clone, Debug, Default)]
struct Counted {
    bytes: u64,
    at_us: f64,
    received: u64,
    lost: u64,
    decoded: Option<u64>,
    /// Freezes, the seconds they took and the frames dropped, all together.
    trouble: f64,
}

impl Counted {
    fn of(e: &Value, bytes_key: &str, at_ms: f64) -> Self {
        let count = |key: &str| e[key].as_f64().unwrap_or(0.0);
        Self {
            bytes: e[bytes_key].as_u64().unwrap_or(0),
            // libwebrtc stamps stats in microseconds.
            at_us: e["timestamp"].as_f64().unwrap_or(at_ms * 1000.0),
            received: e["packetsReceived"].as_u64().unwrap_or(0),
            lost: e["packetsLost"].as_i64().unwrap_or(0).max(0) as u64,
            decoded: e["framesDecoded"].as_u64(),
            trouble: count("freezeCount") + count("totalFreezesDuration") + count("framesDropped"),
        }
    }

    fn bitrate_since(&self, before: &Self) -> Option<f64> {
        let seconds = (self.at_us - before.at_us) / 1_000_000.0;
        (seconds > 0.0).then(|| self.bytes.saturating_sub(before.bytes) as f64 * 8.0 / seconds)
    }

    fn loss_since(&self, before: &Self) -> Option<f64> {
        let lost = self.lost.saturating_sub(before.lost);
        let all = lost + self.received.saturating_sub(before.received);
        (all > 0).then(|| lost as f64 / all as f64)
    }

    /// It froze or dropped frames, or packets came and no picture did.
    fn froze_since(&self, before: &Self) -> bool {
        self.trouble > before.trouble
            || (self.decoded.is_some()
                && self.decoded == before.decoded
                && self.received > before.received)
    }
}

impl Diagnostics {
    pub fn latest(&self) -> Option<&Sample> {
        self.samples.back()
    }

    pub fn push(&mut self, sample: Sample) {
        if self.phases.back().is_none_or(|(_, p)| *p != sample.phase) {
            self.phases.push_back((sample.at.clone(), sample.phase));
            while self.phases.len() > PHASES {
                self.phases.pop_front();
            }
        }
        self.samples.push_back(sample);
        while self.samples.len() > SAMPLES {
            self.samples.pop_front();
        }
    }

    pub fn note(&mut self, kind: &'static str, detail: impl Into<String>) {
        self.events.push_back(Event {
            at: now_iso(),
            kind,
            detail: detail.into(),
        });
        while self.events.len() > EVENTS {
            self.events.pop_front();
        }
    }

    /// A new call starts with nothing measured.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The ping of the last `count` samples, oldest first, padded with
    /// `None` at the start (`pingHistory`).
    pub fn pings(&self, count: usize) -> Vec<Option<f64>> {
        let recent: Vec<Option<f64>> = self
            .samples
            .iter()
            .rev()
            .take(count)
            .map(|s| s.connection().rtt_ms)
            .collect();
        let mut out = vec![None; count - recent.len()];
        out.extend(recent.into_iter().rev());
        out
    }
}

impl Counters {
    /// Flows of one producer's or consumer's stats answer.
    pub fn flows(&mut self, stats: &Value, send: bool, kind: Kind, at_ms: f64) -> Vec<Flow> {
        let entries = logic::stats_entries(stats);
        let codec_of = |id: &Value| -> Option<String> {
            let id = id.as_str()?;
            entries
                .iter()
                .find(|e| e["type"] == "codec" && e["id"] == id)
                .and_then(|e| e["mimeType"].as_str())
                .map(|m| m.split('/').nth(1).unwrap_or(m).to_owned())
        };
        let source = match (send, kind) {
            (_, Kind::A) => "voice",
            (_, Kind::Sa) => "screen-audio",
            (true, Kind::V) => "camera",
            (true, Kind::S) => "screen",
            (false, Kind::V) => "video",
            (false, Kind::S) => "screen",
        };
        let wanted = if send { "outbound-rtp" } else { "inbound-rtp" };
        let mut out = Vec::new();
        for e in entries.iter().filter(|e| e["type"] == wanted) {
            let id = e["id"].as_str().unwrap_or_default().to_owned();
            let bytes_key = if send { "bytesSent" } else { "bytesReceived" };
            let counted = Counted::of(e, bytes_key, at_ms);
            let before = self.0.insert(id, counted.clone());
            let captured = e["mediaSourceId"]
                .as_str()
                .and_then(|source| entries.iter().find(|s| s["id"] == source));
            // Loss of a sent stream is what the far end reports back.
            let remote = e["remoteId"].as_str().and_then(|rid| {
                entries
                    .iter()
                    .find(|r| r["id"] == rid && r["type"] == "remote-inbound-rtp")
            });
            let (loss, lost, jitter, rtt) = if send {
                match remote {
                    Some(r) => (
                        r["fractionLost"].as_f64(),
                        r["packetsLost"].as_i64().map(|n| n.max(0) as u64),
                        r["jitter"].as_f64().map(|s| s * 1000.0),
                        r["roundTripTime"].as_f64().map(|s| s * 1000.0),
                    ),
                    None => (None, None, None, None),
                }
            } else {
                let lost = e["packetsLost"].as_i64().map(|n| n.max(0) as u64);
                let received = e["packetsReceived"].as_u64();
                let loss = match (lost, received) {
                    (Some(l), Some(r)) if l + r > 0 => Some(l as f64 / (l + r) as f64),
                    _ => None,
                };
                (loss, lost, e["jitter"].as_f64().map(|s| s * 1000.0), None)
            };
            let audio = matches!(kind, Kind::A | Kind::Sa);
            let encodes = send && !audio;
            out.push(Flow {
                send,
                audio,
                source,
                codec: codec_of(&e["codecId"]),
                bitrate_bps: before.as_ref().and_then(|b| counted.bitrate_since(b)),
                loss,
                packets_lost: lost,
                jitter_ms: jitter,
                rtt_ms: rtt,
                width: e["frameWidth"].as_u64().map(|v| v as u32),
                height: e["frameHeight"].as_u64().map(|v| v as u32),
                fps: e["framesPerSecond"].as_f64(),
                limited_by: e["qualityLimitationReason"]
                    .as_str()
                    .filter(|r| *r != "none")
                    .map(str::to_owned),
                encoder: e["encoderImplementation"]
                    .as_str()
                    .filter(|_| encodes)
                    .and_then(encoder_name),
                encoder_hardware: e["powerEfficientEncoder"].as_bool().filter(|_| encodes),
                captured: captured.and_then(|s| {
                    let side = |key: &str| s[key].as_u64().map(|v| v as u32).filter(|v| *v > 0);
                    side("width").zip(side("height"))
                }),
                captured_fps: captured.and_then(|s| s["framesPerSecond"].as_f64()),
                froze: !send && !audio && before.as_ref().is_some_and(|b| counted.froze_since(b)),
                lost_now: before
                    .as_ref()
                    .filter(|_| !send)
                    .and_then(|b| counted.loss_since(b)),
            });
        }
        out
    }
}

/// An encoder's name in the characters the web lets through; an MFT may
/// bring others.
fn encoder_name(name: &str) -> Option<String> {
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "_.:/+(), -".contains(*c))
        .take(120)
        .collect();
    (!name.is_empty()).then_some(name)
}

/// Path, round trip and available bitrates of a transport's stats.
pub fn transport(stats: &Value) -> Transport {
    let entries = logic::stats_entries(stats);
    let pair = entries.iter().find(|e| {
        e["type"] == "candidate-pair"
            && (e["nominated"] == true || e["selected"] == true)
            && e["state"] == "succeeded"
    });
    let Some(pair) = pair else {
        return Transport::default();
    };
    let relay = pair["localCandidateId"].as_str().and_then(|id| {
        entries
            .iter()
            .find(|e| e["id"] == id)
            .and_then(|c| c["candidateType"].as_str())
            .map(|t| t == "relay")
    });
    Transport {
        relay,
        rtt_ms: logic::transport_rtt_ms(stats),
        available_out_bps: pair["availableOutgoingBitrate"].as_f64(),
        available_in_bps: pair["availableIncomingBitrate"].as_f64(),
    }
}

/// `flowGroups`: one row per direction, kind and name.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowGroup {
    pub send: bool,
    pub audio: bool,
    pub name: &'static str,
    pub count: usize,
    pub codec: Option<String>,
    pub bitrate_bps: Option<f64>,
    pub loss: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub limited_by: Option<String>,
}

/// `SOURCE_LABEL`, with received video as the others' cameras.
fn flow_name(flow: &Flow) -> &'static str {
    match flow.source {
        "voice" => texts::source_voice(),
        "camera" => texts::source_camera(),
        "screen" => texts::source_screen(),
        "screen-audio" => texts::source_screen_audio(),
        _ => texts::source_video(),
    }
}

pub fn flow_groups(flows: &[Flow]) -> Vec<FlowGroup> {
    let mut order: Vec<(bool, bool, &'static str)> = Vec::new();
    let mut groups: HashMap<(bool, bool, &'static str), Vec<&Flow>> = HashMap::new();
    for flow in flows {
        let key = (flow.send, flow.audio, flow_name(flow));
        if !groups.contains_key(&key) {
            order.push(key);
        }
        groups.entry(key).or_default().push(flow);
    }
    let rank = |g: &FlowGroup| (if g.send { 0 } else { 2 }) + usize::from(!g.audio);
    let mut out: Vec<FlowGroup> = order
        .into_iter()
        .map(|key| {
            let list = &groups[&key];
            let first = list[0];
            let same_codec = list.iter().all(|f| f.codec == first.codec);
            let rates: Vec<f64> = list.iter().filter_map(|f| f.bitrate_bps).collect();
            let largest = list
                .iter()
                .max_by_key(|f| f.width.unwrap_or(0) as u64 * f.height.unwrap_or(0) as u64)
                .copied()
                .unwrap_or(first);
            FlowGroup {
                send: key.0,
                audio: key.1,
                name: key.2,
                count: list.len(),
                codec: if same_codec {
                    first.codec.clone()
                } else {
                    None
                },
                bitrate_bps: (!rates.is_empty()).then(|| rates.iter().sum()),
                loss: worst(list.iter().map(|f| f.loss)),
                jitter_ms: worst(list.iter().map(|f| f.jitter_ms)),
                width: largest.width,
                height: largest.height,
                fps: largest.fps,
                limited_by: list.iter().find_map(|f| f.limited_by.clone()),
            }
        })
        .collect();
    out.sort_by_key(rank);
    out
}

/// `formatBps`: "38 kbit/s", "1,2 Mbit/s"; "unbekannt" without a value.
pub fn format_bps(bps: Option<f64>) -> String {
    let Some(bps) = bps.filter(|b| b.is_finite()) else {
        return texts::value_unknown().into();
    };
    let abs = bps.abs();
    let (scaled, unit) = if abs >= 1_000_000.0 {
        (abs / 1_000_000.0, "Mbit/s")
    } else {
        (abs / 1_000.0, "kbit/s")
    };
    let digits = if scaled.fract() == 0.0 || scaled >= 100.0 {
        0
    } else {
        1
    };
    format!("{} {unit}", number(scaled, digits, false))
}

/// `formatRatio`: "0,0 %".
pub fn format_ratio(ratio: Option<f64>) -> String {
    match ratio.filter(|r| r.is_finite()) {
        Some(r) => texts::percent(&number(r * 100.0, 1, true)),
        None => texts::value_unknown().into(),
    }
}

/// `formatMs`: up to one decimal.
pub fn format_ms(ms: Option<f64>) -> String {
    match ms.filter(|m| m.is_finite()) {
        Some(m) => format!("{} ms", number(m, 1, false)),
        None => texts::value_unknown().into(),
    }
}

/// `formatNumber` in the current language with up to (or, `fixed`,
/// exactly) `digits` decimals: "1.234,5" / "1,234.5".
pub fn number(value: f64, digits: usize, fixed: bool) -> String {
    intl::format_number(value, if fixed { digits } else { 0 }, digits)
}

/// Now as ISO 8601 in UTC with milliseconds, like `Date.toISOString`.
pub fn now_iso() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    iso(now.as_millis() as i64)
}

/// `ms` since the epoch as `2026-10-28T20:00:00.000Z`.
pub fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Civil date from days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// `relevantSettings` of the media settings.
fn relevant_settings(settings: &CallSettings, processing: &Value) -> Value {
    let fps = logic::stream_profile(&settings.camera_profile)
        .fps
        .max(logic::stream_profile(&settings.screen_profile).fps);
    json!({
        "audioQuality": "standard",
        "economyMode": settings.economy_mode,
        "processingMode": settings.processing_mode.as_str(),
        "effectiveProcessing": processing,
        "audioMaxBitrate": null,
        "cameraProfile": settings.camera_profile,
        "screenProfile": settings.screen_profile,
        "screenMode": if settings.keep_text_sharp { "sharp" } else { "smooth" },
        "echoCancellation": settings.echo_cancellation,
        "noiseSuppression": settings.noise_suppression,
        "autoGainControl": settings.auto_gain_control,
        "outputVolume": settings.output_volume,
        "inputGain": settings.input_gain,
        "shareSourceAudio": settings.share_source_audio,
        "sourceAudioVolume": settings.stream_volume,
        "sourceAudioMuted": settings.stream_muted,
        "sourceAudioMaxBitrate": null,
        "videoSendBudget": (settings.video_upload_limit > 0.0).then_some(settings.video_upload_limit),
        "videoMaxFps": fps,
        "customAudioInput": !settings.input.is_empty(),
        "customAudioOutput": !settings.output.is_empty(),
        "customVideoInput": !settings.camera.is_empty(),
        "videoEncoder": if settings.video.software { "software" } else { "auto" },
        "preferredCodec": settings.video.preferred.as_str(),
    })
}

/// `buildDiagnosticExport`: what "Diagnose herunterladen" saves.
pub fn export(
    diagnostics: &Diagnostics,
    settings: &CallSettings,
    processing: &Value,
    app_version: &str,
    exported_at: &str,
) -> Value {
    let video = diagnostics
        .video
        .as_ref()
        .map_or(Value::Null, |v| v.to_json(app_version));
    json!({
        "exportedAt": exported_at,
        "appVersion": app_version,
        "browser": {
            "userAgent": format!("Gelabber Desktop {app_version}"), // i18n-ok: a user agent
            "platform": std::env::consts::OS,
            "language": gelabber_i18n::get().intl_tag(),
        },
        "settings": relevant_settings(settings, processing),
        "video": video,
        "note": texts::export_note(),
        "phases": diagnostics.phases.iter().map(|(at, phase)| json!({ "at": at, "phase": phase })).collect::<Vec<_>>(),
        "events": diagnostics.events.iter().map(|e| json!({
            "at": e.at, "kind": e.kind, "connection": "voice", "detail": e.detail,
        })).collect::<Vec<_>>(),
        "samples": diagnostics.samples.iter().map(Sample::to_json).collect::<Vec<_>>(),
    })
}

/// `export` for a feedback entry, without its oldest samples where it would
/// be too large.
pub fn for_feedback(mut export: Value) -> Value {
    let size = |value: &Value| value.to_string().len();
    let mut over = size(&export).saturating_sub(FEEDBACK_BYTES);
    if let Some(samples) = export["samples"].as_array_mut() {
        let comma = 1;
        let mut drop = 0;
        while over > 0 && drop < samples.len() {
            over = over.saturating_sub(size(&samples[drop]) + comma);
            drop += 1;
        }
        samples.drain(..drop);
    }
    export
}

/// The export's file name (`gelabber-diagnose-<time>.json`, `:` and `.`
/// as dashes).
pub fn export_name(exported_at: &str) -> String {
    format!(
        "gelabber-diagnose-{}.json",
        exported_at.replace([':', '.'], "-")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_793_217_600_123), "2026-10-28T20:00:00.123Z");
        assert_eq!(
            export_name("2026-10-28T20:00:00.123Z"),
            "gelabber-diagnose-2026-10-28T20-00-00-123Z.json"
        );
    }

    #[test]
    fn german_numbers() {
        assert_eq!(format_bps(Some(38_000.0)), "38 kbit/s");
        assert_eq!(format_bps(Some(1_250_000.0)), "1,3 Mbit/s");
        assert_eq!(format_bps(Some(352_000.0)), "352 kbit/s");
        assert_eq!(format_bps(None), "unbekannt");
        assert_eq!(format_ratio(Some(0.06)), "6,0 %");
        assert_eq!(format_ms(Some(14.0)), "14 ms");
        assert_eq!(number(1234.5, 1, false), "1.234,5");
    }

    #[test]
    fn english_numbers() {
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(format_bps(Some(1_250_000.0)), "1.3 Mbit/s");
        assert_eq!(format_bps(None), "unknown");
        assert_eq!(format_ratio(Some(0.06)), "6.0%");
        assert_eq!(number(1234.5, 1, false), "1,234.5");
    }

    fn flow(send: bool, loss: f64) -> Flow {
        Flow {
            send,
            audio: true,
            source: "voice",
            codec: Some("opus".into()),
            bitrate_bps: Some(40_000.0),
            loss: Some(loss),
            ..Flow::default()
        }
    }

    #[test]
    fn everyones_voice_is_one_row() {
        let groups = flow_groups(&[flow(false, 0.0), flow(true, 0.0), flow(false, 0.06)]);
        assert_eq!(groups.len(), 2);
        assert!(groups[0].send);
        assert_eq!(groups[1].name, "Sprache");
        assert_eq!(groups[1].count, 2);
        assert_eq!(groups[1].loss, Some(0.06));
        assert_eq!(groups[1].bitrate_bps, Some(80_000.0));
    }

    #[test]
    fn the_export_has_the_web_keys() {
        let mut d = Diagnostics::default();
        d.push(Sample {
            at: iso(1_793_217_600_000),
            phase: "voice-only",
            transport: Transport {
                relay: Some(false),
                rtt_ms: Some(14.0),
                ..Transport::default()
            },
            flows: vec![flow(true, 0.0)],
        });
        d.note("recovery", "Verbindung wiederhergestellt");
        let out = export(
            &d,
            &CallSettings::default(),
            &Value::Null,
            "0.9.0",
            "2026-10-28T20:00:00.000Z",
        );
        let keys = |v: &Value| -> Vec<String> {
            let mut k: Vec<String> = v.as_object().expect("object").keys().cloned().collect();
            k.sort();
            k
        };
        let mut top = vec![
            "exportedAt",
            "appVersion",
            "browser",
            "settings",
            "video",
            "note",
            "phases",
            "events",
            "samples",
        ];
        top.sort();
        assert_eq!(keys(&out), top);
        let mut settings = vec![
            "audioQuality",
            "economyMode",
            "processingMode",
            "effectiveProcessing",
            "audioMaxBitrate",
            "cameraProfile",
            "screenProfile",
            "screenMode",
            "echoCancellation",
            "noiseSuppression",
            "autoGainControl",
            "outputVolume",
            "inputGain",
            "shareSourceAudio",
            "sourceAudioVolume",
            "sourceAudioMuted",
            "sourceAudioMaxBitrate",
            "videoSendBudget",
            "videoMaxFps",
            "customAudioInput",
            "customAudioOutput",
            "customVideoInput",
            "videoEncoder",
            "preferredCodec",
        ];
        settings.sort();
        assert_eq!(keys(&out["settings"]), settings);
        assert_eq!(keys(&out["browser"]), ["language", "platform", "userAgent"]);
        let sample = &out["samples"][0];
        assert_eq!(keys(sample), ["at", "phase", "voice", "watch"]);
        assert_eq!(sample["voice"]["transport"]["path"], "direct");
        assert_eq!(sample["voice"]["flows"][0]["direction"], "send");
        assert_eq!(out["phases"][0]["phase"], "voice-only");
        assert_eq!(out["events"][0]["kind"], "recovery");
        assert_eq!(
            out["note"],
            "Messwerte sind Anhaltspunkte und keine bewiesene Fehlerursache."
        );
    }

    #[test]
    fn the_export_names_no_address_candidate_or_device() {
        let mut d = Diagnostics::default();
        let candidate = |id: &str, kind: &str, ip: &str| {
            json!({"type": kind, "id": id, "candidateType": "srflx", "ip": ip, "address": ip,
                "port": 50_123, "relatedAddress": "192.168.178.20", "usernameFragment": "uFrAg",
                "url": "turn:turn.example.org:3478", "networkType": "wifi"})
        };
        let connection = json!([
            {"type": "candidate-pair", "id": "CP1", "nominated": true, "state": "succeeded",
             "localCandidateId": "I1", "remoteCandidateId": "I2", "currentRoundTripTime": 0.014,
             "availableOutgoingBitrate": 2_500_000.0},
            candidate("I1", "local-candidate", "203.0.113.7"),
            candidate("I2", "remote-candidate", "2001:db8::17"),
        ]);
        let sent = json!([
            {"type": "codec", "id": "C1", "mimeType": "video/H264"},
            {"type": "outbound-rtp", "id": "O1", "codecId": "C1", "bytesSent": 1,
             "timestamp": 1, "trackIdentifier": "Kamera-Kennung", "rid": "r0",
             "encoderImplementation": "GStreamer x264enc", "powerEfficientEncoder": false},
        ]);
        let flows = d.counters.flows(&sent, true, Kind::V, 0.0);
        d.push(Sample {
            at: iso(0),
            phase: "voice-only",
            transport: transport(&connection),
            flows,
        });
        d.note("stream-start", "Live");
        let settings = CallSettings {
            input: "alsa_input.usb-Mikrofon".into(),
            output: "Lautsprecher-Kennung".into(),
            camera: "/dev/video-Kamera".into(),
            source_audio_app: "Musikprogramm".into(),
            video: logic::VideoChoice {
                software: true,
                preferred: logic::PreferredCodec::H264,
            },
            ..CallSettings::default()
        };
        let out = export(&d, &settings, &Value::Null, "0.25.0", &iso(0));

        assert_eq!(out["settings"]["videoEncoder"], "software");
        assert_eq!(out["settings"]["preferredCodec"], "h264");
        let voice = &out["samples"][0]["voice"];
        assert_eq!(voice["transport"]["rttMs"], 14.0);
        assert_eq!(voice["flows"][0]["encoder"], "GStreamer x264enc");
        assert_eq!(voice["flows"][0]["encoderHardware"], false);
        let text = out.to_string();
        for secret in [
            "203.0.113.7",
            "2001:db8",
            "192.168.178.20",
            "50123",
            "uFrAg",
            "turn.example.org",
            "Mikrofon",
            "Lautsprecher",
            "Kamera",
            "Musikprogramm",
        ] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }

    #[test]
    fn only_a_sent_video_names_its_encoder() {
        let mut d = Diagnostics::default();
        let stats = |kind: &str, name: &str| {
            json!([{"type": kind, "id": "1", "encoderImplementation": name,
                "powerEfficientEncoder": true}])
        };
        let gpu = stats("outbound-rtp", "Media Foundation Intel® H.264 <MFT>");
        let camera = &d.counters.flows(&gpu, true, Kind::V, 0.0)[0];
        assert_eq!(
            camera.encoder.as_deref(),
            Some("Media Foundation Intel H.264 MFT")
        );
        assert_eq!(camera.encoder_hardware, Some(true));
        assert_eq!(d.counters.flows(&gpu, true, Kind::A, 0.0)[0].encoder, None);
        let watched = stats("inbound-rtp", "x");
        assert_eq!(
            d.counters.flows(&watched, false, Kind::S, 0.0)[0].encoder,
            None
        );
    }

    #[test]
    fn feedback_takes_the_newest_samples_that_fit() {
        let mut d = Diagnostics::default();
        let sample = |n: i64, flows: usize| Sample {
            at: iso(n * 1000),
            phase: "watch",
            transport: Transport::default(),
            flows: vec![flow(false, 0.0); flows],
        };
        let send = |d: &Diagnostics| {
            let settings = CallSettings::default();
            for_feedback(export(d, &settings, &Value::Null, "0.25.0", &iso(0)))
        };
        d.push(sample(0, 3));
        assert_eq!(send(&d)["samples"].as_array().expect("samples").len(), 1);

        for n in 1..=SAMPLES as i64 {
            d.push(sample(n, 60));
        }
        let sent = send(&d);
        let size = serde_json::to_vec(&sent).expect("JSON").len();
        let one = sample(0, 60).to_json().to_string().len();
        assert!(size <= FEEDBACK_BYTES, "{size}");
        assert!(
            size + one + 1 > FEEDBACK_BYTES,
            "no more than needed: {size}"
        );
        let left = sent["samples"].as_array().expect("samples");
        assert_eq!(
            left.last().expect("the newest")["at"],
            iso(SAMPLES as i64 * 1000)
        );
        assert_eq!(sent["settings"], send(&Diagnostics::default())["settings"]);
    }

    #[test]
    fn rates_come_from_two_samples() {
        let mut d = Diagnostics::default();
        let stats = |bytes: u64, at: f64| {
            json!([
                {"type": "codec", "id": "c1", "mimeType": "audio/opus"},
                {"type": "inbound-rtp", "id": "i1", "kind": "audio", "codecId": "c1",
                 "bytesReceived": bytes, "timestamp": at, "packetsLost": 1, "packetsReceived": 99,
                 "jitter": 0.002}
            ])
        };
        let first = d.counters.flows(&stats(0, 0.0), false, Kind::A, 0.0);
        assert_eq!(first[0].bitrate_bps, None);
        assert_eq!(first[0].codec.as_deref(), Some("opus"));
        let second = d
            .counters
            .flows(&stats(10_000, 2_000_000.0), false, Kind::A, 2000.0);
        assert_eq!(second[0].bitrate_bps, Some(40_000.0));
        assert_eq!(second[0].loss, Some(0.01));
        assert_eq!(second[0].jitter_ms, Some(2.0));
    }

    /// libwebrtc stamps each stats object in microseconds
    /// (`RTCStats::ToJson`: `timestamp_.us()`); the core passes them on.
    #[test]
    fn rates_read_microsecond_timestamps() {
        let mut d = Diagnostics::default();
        let sample = |bytes: u64, at_us: u64| {
            json!([
                {"type": "codec", "id": "COT01_111", "timestamp": at_us,
                 "mimeType": "audio/opus", "payloadType": 111, "clockRate": 48000, "channels": 2},
                {"type": "outbound-rtp", "id": "OT01A1234", "timestamp": at_us, "ssrc": 1234,
                 "kind": "audio", "mediaType": "audio", "transportId": "T01",
                 "codecId": "COT01_111", "packetsSent": 100, "bytesSent": bytes,
                 "headerBytesSent": 1200, "mid": "0", "mediaSourceId": "SA1", "active": true}
            ])
        };
        let at_ms = 1_793_217_600_000.0;
        let first = d
            .counters
            .flows(&sample(10_000, 1_793_217_600_000_000), true, Kind::A, at_ms);
        assert_eq!(first[0].bitrate_bps, None);
        // 10 kB more two seconds later: 40 kbit/s.
        let second = d.counters.flows(
            &sample(20_000, 1_793_217_602_000_000),
            true,
            Kind::A,
            at_ms + 2000.0,
        );
        assert_eq!(second[0].bitrate_bps, Some(40_000.0));
    }

    /// What the hint on a Live goes by (GEL-226): since the last answer, not
    /// since the call began.
    #[test]
    fn a_received_picture_tells_new_freezes_and_losses() {
        let mut counters = Counters::default();
        let mut read = |received: u64, lost: i64, decoded: u64, freezes: u64| {
            let stats = json!([{"type": "inbound-rtp", "id": "I1", "packetsReceived": received,
                "packetsLost": lost, "framesDecoded": decoded, "freezeCount": freezes}]);
            let flow = counters.flows(&stats, false, Kind::S, 0.0).remove(0);
            (flow.froze, flow.lost_now)
        };
        assert_eq!(read(1000, 500, 100, 3), (false, None), "before this look");
        assert_eq!(read(1090, 510, 130, 4), (true, Some(0.1)));
        assert_eq!(read(1190, 510, 160, 4), (false, Some(0.0)));
        assert_eq!(read(1200, 510, 160, 4), (true, Some(0.0)), "no frame came");
        assert_eq!(read(1200, 510, 160, 4), (false, None), "nothing is sent");
    }

    #[test]
    fn a_sent_picture_tells_what_it_was_captured_at() {
        let stats = json!([
            {"type": "media-source", "id": "S1", "width": 2560, "height": 1440,
             "framesPerSecond": 12.0},
            {"type": "outbound-rtp", "id": "O1", "mediaSourceId": "S1"},
        ]);
        let flow = Counters::default()
            .flows(&stats, true, Kind::S, 0.0)
            .remove(0);
        assert_eq!(flow.captured, Some((2560, 1440)));
        assert_eq!(flow.captured_fps, Some(12.0));
    }

    #[test]
    fn a_picture_is_the_largest_layer_really_sent() {
        let layer = |height: u32, bitrate: Option<f64>| Flow {
            send: true,
            source: "screen",
            codec: Some("VP9".into()),
            bitrate_bps: bitrate,
            width: Some(height * 16 / 9),
            height: Some(height),
            fps: Some(30.0),
            ..Flow::default()
        };
        let layers = [
            layer(1080, Some(0.0)),
            layer(720, Some(1_000_000.0)),
            layer(360, Some(200_000.0)),
        ];
        let picture = Picture::of(&layers).expect("a picture");
        assert_eq!((picture.width, picture.height), (Some(1280), Some(720)));
        assert_eq!(picture.bitrate_bps, Some(1_200_000.0));
        assert_eq!(picture.codec.as_deref(), Some("VP9"));
        let first = Picture::of(&[layer(720, None)]).expect("a picture");
        assert_eq!((first.height, first.bitrate_bps), (Some(720), None));
        let idle = Picture::of(&[layer(720, Some(0.0))]).expect("a picture");
        assert_eq!(idle.bitrate_bps, Some(0.0));
        assert_eq!(Picture::of(&[]), None);
    }

    #[test]
    fn pictures_are_read_only_while_something_asks() {
        let mut meter = PictureMeter::default();
        let now = Instant::now();
        assert!(!meter.asked(now));
        meter.ask(now);
        assert!(meter.asked(now + PictureMeter::EVERY));
        assert!(!meter.asked(now + Duration::from_secs(10)));
    }
}
