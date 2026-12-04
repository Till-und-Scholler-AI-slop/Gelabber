//! Settings kept on this device only (the web's localStorage stores
//! `gelabber.interface` and the media settings of voice/settings.ts), in
//! `<config>/gelabber/settings.json`. Other parts of the app read them
//! through [`get`].

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Context, Id};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};

/// `UI_SCALES` of interface/preferences.ts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UiScale {
    #[default]
    Compact,
    Standard,
    Large,
}

impl UiScale {
    pub const ALL: [UiScale; 3] = [Self::Compact, Self::Standard, Self::Large];

    pub fn factor(self) -> f32 {
        match self {
            Self::Compact => 1.0,
            Self::Standard => 1.125,
            Self::Large => 1.25,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => gelabber_i18n::settings::appearance_scale_compact(),
            Self::Standard => gelabber_i18n::settings::appearance_scale_standard(),
            Self::Large => gelabber_i18n::settings::appearance_scale_large(),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Large => "large",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "standard" => Self::Standard,
            "large" => Self::Large,
            _ => Self::Compact,
        }
    }
}

/// Every device-local setting, with the web's defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub ui_scale: UiScale,
    pub compact_rooms: bool,
    pub reduced_motion: bool,
    pub audio_input_id: String,
    pub audio_output_id: String,
    pub video_input_id: String,
    pub echo_cancellation: bool,
    pub noise_suppression: bool,
    pub auto_gain_control: bool,
    pub output_volume: f64,
    pub input_gain: f64,
    /// `auto`, `on` or `off`.
    pub source_audio_share: String,
    pub source_audio_app: String,
    pub source_audio_volume: f64,
    pub source_audio_muted: bool,
    /// `enhanced` (Standard), `strong`, `browser` or `original`.
    pub processing_mode: String,
    pub economy_mode: bool,
    /// `balanced` or `<height>p<fps>`.
    pub camera_profile: String,
    pub screen_profile: String,
    /// `sharp` ("Text scharf halten") or `smooth` (GEL-26).
    pub screen_mode: String,
    /// Bits per second; 0 = no limit.
    pub video_upload_limit: f64,
    pub call_sounds: bool,
    pub call_sound_volume: f64,
    pub other_mute_sounds: bool,
    pub message_toasts: bool,
    /// A new message of a voice channel's closed chat shows over the stage
    /// for a moment (GEL-211).
    pub voice_chat_preview: bool,
    pub desktop_notify: bool,
    pub message_sound: bool,
    /// The cue also for the conversation being read (GEL-201).
    pub open_conversation_sound: bool,
    /// The window's title, the taskbar and the tray also mark unread
    /// messages that nothing counts (GEL-204, the web's `unreadDot`).
    pub unread_dot: bool,
    /// The taskbar button flashes for a direct message (GEL-204). Only this
    /// app has it: a browser tab cannot.
    pub taskbar_flash: bool,
    /// `activity` or `ptt`.
    pub voice_input: String,
    pub ptt_key: String,
    pub ptt_key_label: String,
    pub ptt_release_delay: f64,
    /// Input sensitivity (GEL-27): automatic, or below `gate_threshold_db`.
    pub gate_auto: bool,
    pub gate_threshold_db: f64,
    /// How the next call starts (GEL-114): the microphone choice, kept apart
    /// from deafen as in a call, and the headset. A call keeps them in step
    /// (voice/sync.rs), so a join arrives as the last call left off.
    pub join_muted: bool,
    pub join_deafened: bool,
    /// The floating view's corner (GEL-147), as the web keeps it in
    /// `localStorage["gelabber.liveFloat.corner"]`: `top-left`, `top-right`,
    /// `bottom-left` or `bottom-right`.
    pub live_float_corner: String,
    /// Its size, `small` or `large` (`gelabber.liveFloat.size`).
    pub live_float_size: String,
    /// Whether a watched Live floats off the call's page at all (the web's
    /// media setting `liveFloat`).
    pub live_float: bool,
    /// The account's last theme, painted at start before /me/themes answers.
    pub theme: Option<gelabber_client::Theme>,
    /// The language the app showed last, for the next start and while
    /// signed out (the web's `localStorage["gelabber.locale"]`).
    pub locale: Option<gelabber_i18n::Locale>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            ui_scale: UiScale::Compact,
            compact_rooms: false,
            reduced_motion: false,
            audio_input_id: String::new(),
            audio_output_id: String::new(),
            video_input_id: String::new(),
            echo_cancellation: true,
            noise_suppression: true,
            auto_gain_control: true,
            output_volume: 1.0,
            input_gain: 1.0,
            source_audio_share: "auto".into(),
            source_audio_app: String::new(),
            source_audio_volume: 1.0,
            source_audio_muted: false,
            processing_mode: "enhanced".into(),
            economy_mode: false,
            camera_profile: "balanced".into(),
            screen_profile: "balanced".into(),
            screen_mode: "smooth".into(),
            video_upload_limit: 0.0,
            call_sounds: true,
            call_sound_volume: 0.35,
            other_mute_sounds: true,
            message_toasts: true,
            voice_chat_preview: true,
            // The desktop app announces messages from the start, as chat
            // apps do (`desktopNotify: isDesktopApp()`).
            desktop_notify: true,
            message_sound: true,
            open_conversation_sound: false,
            unread_dot: true,
            taskbar_flash: true,
            voice_input: "activity".into(),
            ptt_key: String::new(),
            ptt_key_label: String::new(),
            ptt_release_delay: 200.0,
            gate_auto: true,
            gate_threshold_db: gelabber_call::logic::GATE_THRESHOLD_DEFAULT,
            join_muted: false,
            join_deafened: false,
            live_float_corner: "top-right".into(),
            live_float_size: "small".into(),
            live_float: true,
            theme: None,
            locale: None,
        }
    }
}

impl Prefs {
    fn from_json(v: &Value) -> Self {
        let d = Self::default();
        let b = |k: &str, def: bool| v.get(k).and_then(Value::as_bool).unwrap_or(def);
        let n = |k: &str, def: f64| {
            v.get(k)
                .and_then(Value::as_f64)
                .filter(|x| x.is_finite())
                .unwrap_or(def)
        };
        let s = |k: &str, def: &str| v.get(k).and_then(Value::as_str).unwrap_or(def).to_owned();
        Self {
            ui_scale: UiScale::parse(&s("uiScale", "compact")),
            compact_rooms: b("compactRooms", d.compact_rooms),
            reduced_motion: b("reducedMotion", d.reduced_motion),
            audio_input_id: audio_device_id(s("audioInputId", "")),
            audio_output_id: audio_device_id(s("audioOutputId", "")),
            video_input_id: s("videoInputId", ""),
            echo_cancellation: b("echoCancellation", d.echo_cancellation),
            noise_suppression: b("noiseSuppression", d.noise_suppression),
            auto_gain_control: b("autoGainControl", d.auto_gain_control),
            output_volume: n("outputVolume", d.output_volume).clamp(0.0, 4.0),
            input_gain: n("inputGain", d.input_gain).clamp(0.0, 2.0),
            source_audio_share: match s("sourceAudioShare", "auto").as_str() {
                "on" => "on".into(),
                "off" => "off".into(),
                _ => "auto".into(),
            },
            source_audio_app: s("sourceAudioApp", ""),
            source_audio_volume: n("sourceAudioVolume", d.source_audio_volume).clamp(0.0, 4.0),
            source_audio_muted: b("sourceAudioMuted", d.source_audio_muted),
            processing_mode: match s("processingMode", "enhanced").as_str() {
                "strong" => "strong".into(),
                "browser" => "browser".into(),
                "original" => "original".into(),
                _ => "enhanced".into(),
            },
            economy_mode: b("economyMode", d.economy_mode),
            camera_profile: s("cameraProfile", "balanced"),
            screen_profile: s("screenProfile", "balanced"),
            screen_mode: if s("screenMode", "smooth") == "sharp" {
                "sharp".into()
            } else {
                "smooth".into()
            },
            video_upload_limit: n("videoUploadLimit", 0.0).max(0.0),
            call_sounds: b("callSounds", d.call_sounds),
            call_sound_volume: n("callSoundVolume", d.call_sound_volume).clamp(0.0, 1.0),
            other_mute_sounds: b("otherMuteSounds", d.other_mute_sounds),
            message_toasts: b("messageToasts", d.message_toasts),
            voice_chat_preview: b("voiceChatPreview", d.voice_chat_preview),
            desktop_notify: b("desktopNotify", d.desktop_notify),
            message_sound: b("messageSound", d.message_sound),
            open_conversation_sound: b("openConversationSound", d.open_conversation_sound),
            unread_dot: b("unreadDot", d.unread_dot),
            taskbar_flash: b("taskbarFlash", d.taskbar_flash),
            voice_input: if s("voiceInput", "activity") == "ptt" {
                "ptt".into()
            } else {
                "activity".into()
            },
            ptt_key: s("pttKey", ""),
            ptt_key_label: s("pttKeyLabel", ""),
            ptt_release_delay: n("pttReleaseDelay", d.ptt_release_delay).clamp(0.0, 1000.0),
            gate_auto: b("gateAuto", d.gate_auto),
            gate_threshold_db: n("gateThresholdDb", d.gate_threshold_db)
                .clamp(
                    gelabber_call::logic::GATE_THRESHOLD_MIN,
                    gelabber_call::logic::GATE_THRESHOLD_MAX,
                )
                .round(),
            join_muted: b("joinMuted", d.join_muted),
            join_deafened: b("joinDeafened", d.join_deafened),
            live_float_corner: s("liveFloatCorner", &d.live_float_corner),
            live_float_size: s("liveFloatSize", &d.live_float_size),
            live_float: b("liveFloat", d.live_float),
            theme: v
                .get("theme")
                .and_then(|t| serde_json::from_value(t.clone()).ok()),
            locale: v
                .get("locale")
                .and_then(Value::as_str)
                .and_then(gelabber_i18n::Locale::parse),
        }
    }

    fn to_json(&self) -> Value {
        let mut m = Map::new();
        let mut put = |k: &str, v: Value| {
            m.insert(k.to_owned(), v);
        };
        put("uiScale", json!(self.ui_scale.key()));
        put("compactRooms", json!(self.compact_rooms));
        put("reducedMotion", json!(self.reduced_motion));
        put("audioInputId", json!(self.audio_input_id));
        put("audioOutputId", json!(self.audio_output_id));
        put("videoInputId", json!(self.video_input_id));
        put("echoCancellation", json!(self.echo_cancellation));
        put("noiseSuppression", json!(self.noise_suppression));
        put("autoGainControl", json!(self.auto_gain_control));
        put("outputVolume", json!(self.output_volume));
        put("inputGain", json!(self.input_gain));
        put("sourceAudioShare", json!(self.source_audio_share));
        put("sourceAudioApp", json!(self.source_audio_app));
        put("sourceAudioVolume", json!(self.source_audio_volume));
        put("sourceAudioMuted", json!(self.source_audio_muted));
        put("processingMode", json!(self.processing_mode));
        put("economyMode", json!(self.economy_mode));
        put("cameraProfile", json!(self.camera_profile));
        put("screenProfile", json!(self.screen_profile));
        put("screenMode", json!(self.screen_mode));
        put("videoUploadLimit", json!(self.video_upload_limit));
        put("callSounds", json!(self.call_sounds));
        put("callSoundVolume", json!(self.call_sound_volume));
        put("otherMuteSounds", json!(self.other_mute_sounds));
        put("messageToasts", json!(self.message_toasts));
        put("voiceChatPreview", json!(self.voice_chat_preview));
        put("desktopNotify", json!(self.desktop_notify));
        put("messageSound", json!(self.message_sound));
        put("openConversationSound", json!(self.open_conversation_sound));
        put("unreadDot", json!(self.unread_dot));
        put("taskbarFlash", json!(self.taskbar_flash));
        put("voiceInput", json!(self.voice_input));
        put("pttKey", json!(self.ptt_key));
        put("pttKeyLabel", json!(self.ptt_key_label));
        put("pttReleaseDelay", json!(self.ptt_release_delay));
        put("gateAuto", json!(self.gate_auto));
        put("gateThresholdDb", json!(self.gate_threshold_db));
        put("joinMuted", json!(self.join_muted));
        put("joinDeafened", json!(self.join_deafened));
        put("liveFloatCorner", json!(self.live_float_corner));
        put("liveFloatSize", json!(self.live_float_size));
        put("liveFloat", json!(self.live_float));
        if let Some(theme) = &self.theme {
            put("theme", serde_json::to_value(theme).unwrap_or(Value::Null));
        }
        if let Some(locale) = self.locale {
            put("locale", json!(locale.as_str()));
        }
        Value::Object(m)
    }
}

/// `settings.json` in the app's config directory, next to `desktop.json`
/// (platform/paths.rs).
fn file() -> Option<PathBuf> {
    config_file("settings.json")
}

/// A file of this device's settings in the app's config directory.
pub(crate) fn config_file(name: &str) -> Option<PathBuf> {
    crate::platform::paths::file(name)
}

/// The id of the audio device stored as `stored` (GEL-492). libwebrtc's
/// PulseAudio module cuts a device's name to 127 bytes, in the middle of a
/// character too. Up to v0.14 the media core listed what was left of that
/// character as one U+FFFD, after the 124 to 126 bytes before it and before
/// the " (2)" of a repeated name; the core now drops it, so the id is the
/// same without it. remove in v0.16
fn audio_device_id(stored: String) -> String {
    const KEPT_BYTES: std::ops::RangeInclusive<usize> = 124..=126;
    let Some(at) = stored.find('\u{FFFD}') else {
        return stored;
    };
    let rest = &stored[at + '\u{FFFD}'.len_utf8()..];
    let numbered = rest
        .strip_prefix(" (")
        .and_then(|r| r.strip_suffix(')'))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if KEPT_BYTES.contains(&at) && (rest.is_empty() || numbered) {
        format!("{}{rest}", &stored[..at])
    } else {
        stored
    }
}

fn stored() -> Option<Value> {
    file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
}

fn load() -> Prefs {
    stored().map(|v| Prefs::from_json(&v)).unwrap_or_default()
}

fn save(prefs: &Prefs) {
    let Some(path) = file() else { return };
    let text = serde_json::to_string_pretty(&prefs.to_json()).unwrap_or_default();
    // Off the UI thread and in order: a slider drag saves every frame.
    crate::platform::paths::write_latest(path, text.into_bytes(), false);
}

type Shared = Arc<Mutex<Prefs>>;

fn shared(ctx: &Context) -> Shared {
    let id = Id::unique("gelabber-device-prefs");
    if let Some(s) = ctx.data(|d| d.get_temp::<Shared>(id)) {
        return s;
    }
    let stored = stored();
    let prefs = stored.as_ref().map(Prefs::from_json).unwrap_or_default();
    // Device ids stored as v0.14 listed them are kept as they are now, so
    // that v0.16 no longer needs to read them (audio_device_id).
    // remove in v0.16
    if let Some(stored) = &stored {
        let stored_id = |k: &str| stored.get(k).and_then(Value::as_str).unwrap_or_default();
        if stored_id("audioInputId") != prefs.audio_input_id
            || stored_id("audioOutputId") != prefs.audio_output_id
        {
            save(&prefs);
        }
    }
    let s: Shared = Arc::new(Mutex::new(prefs));
    ctx.data_mut(|d| d.insert_temp(id, s.clone()));
    s
}

/// The current device settings.
pub fn get(ctx: &Context) -> Prefs {
    shared(ctx).lock().clone()
}

/// Changes and stores them (`patch`), and applies what affects the whole
/// window (text size, motion).
pub fn update(ctx: &Context, change: impl FnOnce(&mut Prefs)) {
    let s = shared(ctx);
    let next = {
        let mut p = s.lock();
        let before = p.clone();
        change(&mut p);
        (*p != before).then(|| p.clone())
    };
    if let Some(p) = next {
        save(&p);
        apply(ctx, &p);
    }
}

/// The language the app showed last on this device, before any window
/// (the start reads it: setup.rs `start_locale`).
pub fn stored_locale() -> Option<gelabber_i18n::Locale> {
    load().locale
}

/// Shows the interface in `locale` from the next frame on, and keeps it for
/// the next start.
pub fn show_locale(ctx: &Context, locale: gelabber_i18n::Locale) {
    gelabber_i18n::set(locale);
    update(ctx, |p| p.locale = Some(locale));
}

/// Text size as egui zoom (the web's `zoom: var(--lr-ui-scale)`) and
/// reduced motion as instant animations.
pub fn apply(ctx: &Context, prefs: &Prefs) {
    let factor = prefs.ui_scale.factor();
    if (ctx.zoom_factor() - factor).abs() > 0.001 {
        ctx.set_zoom_factor(factor);
    }
    let time = if prefs.reduced_motion {
        0.0
    } else {
        crate::theme::motion::STANDARD
    };
    if ctx.global_style().animation_time != time {
        ctx.all_styles_mut(|s| s.animation_time = time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_values_and_fills_defaults() {
        let p = Prefs {
            ui_scale: UiScale::Large,
            input_gain: 1.5,
            voice_input: "ptt".into(),
            join_muted: true,
            join_deafened: true,
            open_conversation_sound: true,
            live_float_corner: "top-left".into(),
            live_float_size: "large".into(),
            live_float: false,
            voice_chat_preview: false,
            locale: Some(gelabber_i18n::Locale::En),
            ..Prefs::default()
        };
        assert_eq!(Prefs::from_json(&p.to_json()), p);
        assert_eq!(p.to_json()["locale"], "en");
        assert_eq!(p.to_json()["liveFloatCorner"], "top-left");
        assert_eq!(p.to_json()["liveFloatSize"], "large");
        assert_eq!(p.to_json()["liveFloat"], false);
        assert_eq!(Prefs::from_json(&json!({"locale": "fr"})).locale, None);
        let partial = Prefs::from_json(&json!({"inputGain": 9, "voiceInput": "x"}));
        assert_eq!(partial.input_gain, 2.0);
        assert_eq!(partial.voice_input, "activity");
        assert!(partial.message_toasts);
        // Off until someone asks for it (GEL-201).
        assert!(!partial.open_conversation_sound);
        // The floating view floats top right, small, until chosen otherwise.
        assert!(partial.live_float);
        assert_eq!(partial.live_float_corner, "top-right");
        assert_eq!(partial.live_float_size, "small");
        assert!(partial.voice_chat_preview);
    }

    /// GEL-204: what an older version stored says nothing about the two
    /// switches, which are on; each is kept on its own once it is off.
    #[test]
    fn the_unread_dot_and_the_taskbar_flash_are_on_until_switched_off() {
        let kept = |stored: Value| {
            let v = Prefs::from_json(&stored).to_json();
            (v["unreadDot"].clone(), v["taskbarFlash"].clone())
        };
        assert_eq!(kept(json!({})), (json!(true), json!(true)));
        assert_eq!(
            kept(json!({"unreadDot": false})),
            (json!(false), json!(true))
        );
        assert_eq!(
            kept(json!({"taskbarFlash": false})),
            (json!(true), json!(false))
        );
    }

    /// GEL-492: a device whose name the media core of v0.14 cut inside a
    /// character was stored with U+FFFD in its id, which no device has now.
    /// remove in v0.16
    #[test]
    fn a_device_id_stored_with_a_cut_character_finds_its_device() {
        let ascii = "Gelabber-".to_owned() + &"a".repeat(117);
        assert_eq!(ascii.len(), 126);
        let stored = json!({
            "audioInputId": format!("{}\u{FFFD}", &ascii[..125]),
            "audioOutputId": format!("{ascii}\u{FFFD} (2)"),
        });
        let p = Prefs::from_json(&stored);
        assert_eq!(p.audio_input_id, &ascii[..125]);
        assert_eq!(p.audio_output_id, format!("{ascii} (2)"));
        // The core's id for such a device: valid UTF-8 up to the cut.
        let umlaut = "Gelabber ".to_owned() + &"ü".repeat(60);
        let listed = &umlaut[..125];
        assert!(umlaut.is_char_boundary(125));
        assert_eq!(audio_device_id(format!("{listed}\u{FFFD}")), listed);
        // Other ids keep every character.
        for kept in [
            "",
            "Built-in Audio Analog Stereo",
            "USB Headset (2)",
            "Lautsprecher (Büro) \u{FFFD}",
            "{0.0.0.00000000}.{6f1c2c1a-6d8e-4bd8-9b6e-2f0e0a0c3f11}",
        ] {
            assert_eq!(audio_device_id(kept.to_owned()), kept);
        }
        let short = format!("{}\u{FFFD}", &ascii[..100]);
        assert_eq!(audio_device_id(short.clone()), short, "no cut at 100 bytes");
        let long = format!("{ascii}a\u{FFFD}");
        assert_eq!(audio_device_id(long.clone()), long, "no cut at 127 bytes");
        let other = format!("{}\u{FFFD} (USB)", &ascii[..125]);
        assert_eq!(audio_device_id(other.clone()), other, "text after it");
    }

    /// GEL-28: the strong filter is kept; an unknown mode is Standard.
    #[test]
    fn the_strong_filter_is_kept_and_unknown_modes_are_standard() {
        let strong = Prefs {
            processing_mode: "strong".into(),
            ..Prefs::default()
        };
        assert_eq!(strong.to_json()["processingMode"], "strong");
        assert_eq!(Prefs::from_json(&strong.to_json()), strong);
        let unknown = Prefs::from_json(&json!({"processingMode": "ultra"}));
        assert_eq!(unknown.processing_mode, "enhanced");
    }
}
