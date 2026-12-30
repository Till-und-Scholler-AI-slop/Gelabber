//! Settings kept on this device only (the web's localStorage stores
//! `gelabber.interface` and the media settings of voice/settings.ts), in
//! `<config>/gelabber/settings.json`. Other parts of the app read them
//! through [`get`].

use std::path::PathBuf;
use std::sync::Arc;

use egui::style::ScrollAnimation;
use egui::{Context, Id};
use gelabber_call::logic::{DuckingStrength, PreferredCodec, VideoChoice};
use gelabber_call::{SoundGroup, SoundGroups};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};

use crate::app_icon::AppIcon;
use crate::platform::notify::rules::Kinds;
use crate::platform::paths;
use crate::theme::Saturation;
use crate::theme::layout::{self, ListSizes};

/// `UI_SCALES` of interface/preferences.ts: the text sizes, smallest
/// first. The stored keys of 100, 112.5 and 125 % are their old names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UiScale {
    Percent75,
    Percent90,
    #[default]
    Compact,
    Standard,
    Large,
    Percent150,
    Percent175,
    Percent200,
}

/// The width in points at 100 % that a text size above 125 % leaves at
/// least (GEL-259): a narrower window draws a smaller step.
pub const NARROWEST: f32 = 320.0;

impl UiScale {
    pub const ALL: [UiScale; 8] = [
        Self::Percent75,
        Self::Percent90,
        Self::Compact,
        Self::Standard,
        Self::Large,
        Self::Percent150,
        Self::Percent175,
        Self::Percent200,
    ];

    pub fn factor(self) -> f32 {
        match self {
            Self::Percent75 => 0.75,
            Self::Percent90 => 0.9,
            Self::Compact => 1.0,
            Self::Standard => 1.125,
            Self::Large => 1.25,
            Self::Percent150 => 1.5,
            Self::Percent175 => 1.75,
            Self::Percent200 => 2.0,
        }
    }

    pub fn label(self) -> &'static str {
        use gelabber_i18n::settings as texts;
        match self {
            Self::Percent75 => texts::appearance_scale_75(),
            Self::Percent90 => texts::appearance_scale_90(),
            Self::Compact => texts::appearance_scale_compact(),
            Self::Standard => texts::appearance_scale_standard(),
            Self::Large => texts::appearance_scale_large(),
            Self::Percent150 => texts::appearance_scale_150(),
            Self::Percent175 => texts::appearance_scale_175(),
            Self::Percent200 => texts::appearance_scale_200(),
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Percent75 => "75",
            Self::Percent90 => "90",
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Large => "large",
            Self::Percent150 => "150",
            Self::Percent175 => "175",
            Self::Percent200 => "200",
        }
    }

    pub(crate) fn parse(s: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|scale| scale.key() == s)
            .unwrap_or_default()
    }

    /// The next step up, `None` at 200 %.
    pub fn larger(self) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.factor() > self.factor())
    }

    /// The next step down, `None` at 75 %.
    pub fn smaller(self) -> Option<Self> {
        Self::ALL
            .into_iter()
            .rev()
            .find(|s| s.factor() < self.factor())
    }

    /// The step a window `width` points wide at 100 % draws for this
    /// chosen size: the largest up to it that is 125 % or smaller, or
    /// leaves [`NARROWEST`] points.
    pub fn drawn(self, width: f32) -> Self {
        Self::ALL
            .into_iter()
            .filter(|s| s.factor() <= self.factor())
            .rfind(|s| s.factor() <= 1.25 || width / s.factor() >= NARROWEST)
            .unwrap_or(self)
    }
}

/// When a spoiler shows without a click (GEL-112).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spoilers {
    #[default]
    Click,
    /// On servers where the person has `manage_messages`.
    Moderated,
    Always,
}

impl Spoilers {
    pub const ALL: [Self; 3] = [Self::Click, Self::Moderated, Self::Always];

    pub fn label(self) -> &'static str {
        match self {
            Self::Click => gelabber_i18n::settings::chat_spoilers_click(),
            Self::Moderated => gelabber_i18n::settings::chat_spoilers_moderated(),
            Self::Always => gelabber_i18n::settings::chat_spoilers_always(),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::Moderated => "moderated",
            Self::Always => "always",
        }
    }

    /// Whether spoilers need no click on a server where the person
    /// `moderates`; a direct message has none.
    pub fn shown(self, moderates: bool) -> bool {
        self == Self::Always || (self == Self::Moderated && moderates)
    }
}

/// "Bewegung reduzieren" (GEL-252): whether animations play.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// As the system asks; they play where it does not tell.
    #[default]
    System,
    /// None do.
    Reduce,
    /// All do, also where the system asks for less.
    Full,
}

impl Motion {
    pub const ALL: [Self; 3] = [Self::System, Self::Reduce, Self::Full];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => gelabber_i18n::settings::appearance_motion_system(),
            Self::Reduce => gelabber_i18n::settings::appearance_motion_reduce(),
            Self::Full => gelabber_i18n::settings::appearance_motion_full(),
        }
    }

    /// What the choice cannot do here.
    pub fn hint(self, ctx: &Context) -> Option<&'static str> {
        (self == Self::System && crate::platform::motion::system(ctx).is_none())
            .then(gelabber_i18n::settings::appearance_motion_system_unknown_hint)
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Reduce => "reduce",
            Self::Full => "full",
        }
    }

    pub fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|choice| choice.key() == key)
            .unwrap_or_default()
    }

    /// The stored choice. Up to v0.30 it was the switch `reducedMotion`.
    fn stored(v: &Value) -> Self {
        match v.get("motion").and_then(Value::as_str) {
            Some(key) => Self::parse(key),
            None if v.get("reducedMotion") == Some(&Value::Bool(true)) => Self::Reduce,
            None => Self::System,
        }
    }

    /// Whether animations stand still under this choice.
    pub fn reduced(self, ctx: &Context) -> bool {
        match self {
            Self::System => crate::platform::motion::system(ctx) == Some(true),
            Self::Reduce => true,
            Self::Full => false,
        }
    }
}

/// "Dichte" (GEL-236): how tight the server rail, the channel list and the
/// member list are drawn. `Compact` tightens the voice channel view too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl Density {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Comfortable, Self::Spacious];

    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => gelabber_i18n::settings::appearance_density_compact(),
            Self::Comfortable => gelabber_i18n::settings::appearance_density_comfortable(),
            Self::Spacious => gelabber_i18n::settings::appearance_density_spacious(),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
            Self::Spacious => "spacious",
        }
    }

    pub fn sizes(self) -> ListSizes {
        match self {
            Self::Compact => layout::COMPACT,
            Self::Comfortable => layout::COMFORTABLE,
            Self::Spacious => layout::SPACIOUS,
        }
    }

    /// The stored choice. Up to v0.30 it was the switch `compactRooms`, for
    /// the voice channel view only.
    fn stored(v: &Value) -> Self {
        match v.get("density").and_then(Value::as_str) {
            Some(key) => Self::ALL
                .into_iter()
                .find(|step| step.key() == key)
                .unwrap_or_default(),
            None if v.get("compactRooms") == Some(&Value::Bool(true)) => Self::Compact,
            None => Self::Comfortable,
        }
    }
}

/// "Nachrichtenanzeige" (GEL-240): how a conversation's messages stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MessageDisplay {
    /// The avatar, and the name and time above the text.
    #[default]
    Cozy,
    /// The time, the name and the text on one line.
    Compact,
}

impl MessageDisplay {
    pub const ALL: [Self; 2] = [Self::Cozy, Self::Compact];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cozy => gelabber_i18n::settings::appearance_message_display_cozy(),
            Self::Compact => gelabber_i18n::settings::appearance_message_display_compact(),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Cozy => "cozy",
            Self::Compact => "compact",
        }
    }

    pub fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|choice| choice.key() == key)
            .unwrap_or_default()
    }
}

/// "Textgröße der Nachrichten" (GEL-240), on top of [`UiScale`]:
/// `MESSAGE_SCALES` of interface/preferences.ts, smallest first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MessageScale {
    Percent87,
    #[default]
    Percent100,
    Percent112,
    Percent125,
}

impl MessageScale {
    pub const ALL: [Self; 4] = [
        Self::Percent87,
        Self::Percent100,
        Self::Percent112,
        Self::Percent125,
    ];

    pub fn factor(self) -> f32 {
        match self {
            Self::Percent87 => 0.875,
            Self::Percent100 => 1.0,
            Self::Percent112 => 1.125,
            Self::Percent125 => 1.25,
        }
    }

    pub fn label(self) -> &'static str {
        use gelabber_i18n::settings as texts;
        match self {
            Self::Percent87 => texts::appearance_scale_87(),
            Self::Percent100 => texts::appearance_scale_compact(),
            Self::Percent112 => texts::appearance_scale_standard(),
            Self::Percent125 => texts::appearance_scale_large(),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Percent87 => "87.5",
            Self::Percent100 => "100",
            Self::Percent112 => "112.5",
            Self::Percent125 => "125",
        }
    }

    pub fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|scale| scale.key() == key)
            .unwrap_or_default()
    }
}

/// The camera's backgrounds, as the media core names them: none, the blur and
/// the built-in pictures (web voice/settings.ts).
pub const CAMERA_BACKGROUNDS: [&str; 6] = ["off", "blur", "dusk", "sea", "forest", "sand"];

/// Every device-local setting, with the web's defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub ui_scale: UiScale,
    pub message_display: MessageDisplay,
    pub message_scale: MessageScale,
    pub density: Density,
    /// A full voice channel's people show with their names in the channel
    /// list, not as one row of avatars (GEL-165).
    pub participant_names: bool,
    /// "Farbsättigung" (GEL-248).
    pub saturation: Saturation,
    pub motion: Motion,
    /// "App-Symbol" (GEL-214).
    pub app_icon: AppIcon,
    /// "Nachrichtenvorschau in der DM-Liste" (GEL-279): a DM row shows the
    /// start of its last message under the name, else the status text.
    pub dm_preview: bool,
    /// ":)" and its like are sent as emoji (GEL-344).
    pub emoticons: bool,
    pub spoilers: Spoilers,
    pub audio_input_id: String,
    pub audio_output_id: String,
    pub video_input_id: String,
    /// "Vorschau vor dem Einschalten" (GEL-170): the camera button shows the
    /// own picture first.
    pub camera_preview: bool,
    /// What is behind one in the camera's picture (GEL-184), one of
    /// [`CAMERA_BACKGROUNDS`].
    pub camera_background: String,
    pub echo_cancellation: bool,
    /// "Echo-Unterdrückung für den ganzen Systemton" and
    /// "System-Tonverarbeitung umgehen" (GEL-263, Windows).
    pub system_echo: bool,
    pub raw_microphone: bool,
    pub noise_suppression: bool,
    pub auto_gain_control: bool,
    pub output_volume: f64,
    pub input_gain: f64,
    /// `auto`, `on` or `off`.
    pub source_audio_share: String,
    pub source_audio_app: String,
    pub source_audio_volume: f64,
    pub source_audio_muted: bool,
    /// "Live-Ton absenken, wenn jemand spricht" (GEL-215), how far, and
    /// whether the own voice counts.
    pub live_ducking: bool,
    pub live_ducking_strength: DuckingStrength,
    pub live_ducking_own: bool,
    /// "Andere Programme leiser stellen, wenn jemand spricht" (GEL-263,
    /// Windows and Linux).
    pub program_ducking: bool,
    pub program_ducking_strength: DuckingStrength,
    /// "Vorschaubild zeigen" (GEL-222).
    pub live_preview: bool,
    /// "Neue Lives automatisch ansehen" (GEL-222).
    pub auto_watch_lives: bool,
    /// "Räumlicher Klang" (GEL-194).
    pub spatial_audio: bool,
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
    /// "Video ohne Grafikkarte kodieren" and "Bevorzugter Codec" (GEL-190),
    /// the web's `videoEncoder` (`auto` or `software`) and `preferredCodec`.
    pub video: VideoChoice,
    pub call_sounds: bool,
    pub call_sound_volume: f64,
    /// Which of them, while `call_sounds` is on (GEL-175).
    pub call_sound_groups: SoundGroups,
    pub message_toasts: bool,
    /// A new message of a voice channel's closed chat shows over the stage
    /// for a moment (GEL-211).
    pub voice_chat_preview: bool,
    pub desktop_notify: bool,
    /// The kinds the system notifications show (GEL-235), all until
    /// switched off; stored by the push's words.
    pub notify_kinds: Kinds,
    /// The kinds whose message sound plays, all until switched off; stored
    /// like the kinds above.
    pub sound_kinds: Kinds,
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
    /// The keys of the call's actions (GEL-256), push-to-talk's among
    /// them; stored as `shortcuts`, read from the older `pttKey` and
    /// `pttKeyLabel` while that has none for push-to-talk.
    pub shortcuts: crate::shortcuts::Shortcuts,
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
    /// What the stage leaves out on this device (GEL-180, the web's media
    /// settings `hideOwnPicture` and `onlyWithPicture`): the own camera's
    /// picture, and the people without any.
    pub hide_own_picture: bool,
    pub only_with_picture: bool,
    /// "Technische Angaben" on every large picture.
    pub picture_stats: bool,
    /// This device's own theme (GEL-220), which wins over the account's
    /// until it is switched off; `None` follows the account.
    pub device_theme: Option<String>,
    /// "Not now" on the hint about high contrast, until the system asks for
    /// it anew (GEL-248).
    pub contrast_hint_dismissed: bool,
    /// The last theme shown, painted at start before /me/themes answers, in
    /// its full colours.
    pub theme: Option<gelabber_client::Theme>,
    /// The language the app showed last, for the next start and while
    /// signed out (the web's `localStorage["gelabber.locale"]`).
    pub locale: Option<gelabber_i18n::Locale>,
    /// The newest version this device has shown "Neu in Gelabber" for, or
    /// started first (GEL-286); `None` before the first start that keeps it.
    pub whats_new_seen: Option<String>,
    /// The operator's notice closed last (GEL-308): hidden while it is
    /// the one up; a new notice has a new id and shows.
    pub notice_dismissed: Option<uuid::Uuid>,
    /// Domains whose links open without asking (GEL-161; the web's
    /// `localStorage["gelabber.trustedDomains"]`), sorted, each once.
    pub trusted_domains: Vec<String>,
    /// "Auf diesem Gerät nicht mehr fragen" (GEL-277; the web's
    /// `localStorage["gelabber.signOutUnasked"]`): a sign-out that loses
    /// nothing goes through without the question.
    pub sign_out_unasked: bool,
    /// The header's search covers the open conversation alone, not the whole
    /// server or all DMs (GEL-137; the web's
    /// `localStorage["gelabber.search.conversationOnly"]`).
    pub search_conversation_only: bool,
    /// Every forum lists its newest posts first instead of the last
    /// answered ones (GEL-272; the web's
    /// `localStorage["gelabber.forum.sort"]`).
    pub newest_posts_first: bool,
    /// The chat's videos (GEL-271), all of them together: their loudness
    /// 0 to 1, whether they are muted, and their speed, one of
    /// `gelabber_call::VIDEO_SPEEDS` (the web's
    /// `localStorage["gelabber.video.speed"]`).
    pub video_volume: f64,
    pub video_muted: bool,
    pub video_speed: f64,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            ui_scale: UiScale::Compact,
            message_display: MessageDisplay::Cozy,
            message_scale: MessageScale::Percent100,
            density: Density::Comfortable,
            participant_names: false,
            saturation: Saturation::Full,
            motion: Motion::System,
            app_icon: AppIcon::Amber,
            dm_preview: true,
            emoticons: false,
            spoilers: Spoilers::Click,
            audio_input_id: String::new(),
            audio_output_id: String::new(),
            video_input_id: String::new(),
            camera_preview: true,
            camera_background: "off".into(),
            echo_cancellation: true,
            system_echo: false,
            raw_microphone: false,
            noise_suppression: true,
            auto_gain_control: true,
            output_volume: 1.0,
            input_gain: 1.0,
            source_audio_share: "auto".into(),
            source_audio_app: String::new(),
            source_audio_volume: 1.0,
            source_audio_muted: false,
            live_ducking: false,
            live_ducking_strength: DuckingStrength::default(),
            live_ducking_own: false,
            program_ducking: false,
            program_ducking_strength: DuckingStrength::default(),
            live_preview: false,
            auto_watch_lives: false,
            spatial_audio: false,
            processing_mode: "enhanced".into(),
            economy_mode: false,
            camera_profile: "balanced".into(),
            screen_profile: "balanced".into(),
            screen_mode: "smooth".into(),
            video_upload_limit: 0.0,
            video: VideoChoice::default(),
            call_sounds: true,
            call_sound_volume: 0.35,
            call_sound_groups: SoundGroups::default(),
            message_toasts: true,
            voice_chat_preview: true,
            // The desktop app announces messages from the start, as chat
            // apps do (`desktopNotify: isDesktopApp()`).
            desktop_notify: true,
            notify_kinds: Default::default(),
            sound_kinds: Default::default(),
            open_conversation_sound: false,
            unread_dot: true,
            taskbar_flash: true,
            voice_input: "activity".into(),
            shortcuts: crate::shortcuts::Shortcuts::default(),
            ptt_release_delay: 200.0,
            gate_auto: true,
            gate_threshold_db: gelabber_call::logic::GATE_THRESHOLD_DEFAULT,
            join_muted: false,
            join_deafened: false,
            live_float_corner: "top-right".into(),
            live_float_size: "small".into(),
            live_float: true,
            hide_own_picture: false,
            only_with_picture: false,
            picture_stats: false,
            device_theme: None,
            contrast_hint_dismissed: false,
            theme: None,
            locale: None,
            whats_new_seen: None,
            notice_dismissed: None,
            trusted_domains: Vec::new(),
            sign_out_unasked: false,
            search_conversation_only: false,
            newest_posts_first: false,
            video_volume: 1.0,
            video_muted: false,
            video_speed: 1.0,
        }
    }
}

/// The kinds stored under `key`; none for anything but a list.
fn stored_kinds(v: &Value, key: &str) -> Option<Kinds> {
    let kinds = v.get(key)?.as_array()?;
    Some(Kinds::from_keys(kinds.iter().filter_map(Value::as_str)))
}

/// `storedCallSoundGroups`: a group that is not stored is on. Up to v0.24
/// the only one was `otherMuteSounds`, which names its group until the first
/// save.
fn stored_sound_groups(v: &Value) -> SoundGroups {
    let on = |value: Option<&Value>| value.and_then(Value::as_bool);
    let mut groups = SoundGroups::default();
    groups.set(
        SoundGroup::OtherMute,
        on(v.get("otherMuteSounds")).unwrap_or(true),
    );
    let kept = v.get("callSoundGroups");
    for group in SoundGroup::ALL {
        if let Some(on) = on(kept.and_then(|kept| kept.get(group.key()))) {
            groups.set(group, on);
        }
    }
    groups
}

impl Prefs {
    /// "Auf Standard zurücksetzen": what the Audio and Video pages hold, at
    /// its defaults. The chosen devices stay, all of push-to-talk, the
    /// shortcuts (GEL-256) and the camera background: a reset must not open
    /// a microphone that a key keeps closed, nor show the room behind
    /// someone whose camera runs.
    pub fn reset_audio_video(&mut self) {
        let d = Self::default();
        *self = Self {
            echo_cancellation: d.echo_cancellation,
            system_echo: d.system_echo,
            raw_microphone: d.raw_microphone,
            noise_suppression: d.noise_suppression,
            auto_gain_control: d.auto_gain_control,
            output_volume: d.output_volume,
            input_gain: d.input_gain,
            source_audio_share: d.source_audio_share,
            source_audio_volume: d.source_audio_volume,
            source_audio_muted: d.source_audio_muted,
            live_ducking: d.live_ducking,
            live_ducking_strength: d.live_ducking_strength,
            live_ducking_own: d.live_ducking_own,
            program_ducking: d.program_ducking,
            program_ducking_strength: d.program_ducking_strength,
            live_preview: d.live_preview,
            auto_watch_lives: d.auto_watch_lives,
            processing_mode: d.processing_mode,
            economy_mode: d.economy_mode,
            camera_profile: d.camera_profile,
            camera_preview: d.camera_preview,
            screen_profile: d.screen_profile,
            screen_mode: d.screen_mode,
            video_upload_limit: d.video_upload_limit,
            video: d.video,
            call_sounds: d.call_sounds,
            call_sound_volume: d.call_sound_volume,
            call_sound_groups: d.call_sound_groups,
            gate_auto: d.gate_auto,
            gate_threshold_db: d.gate_threshold_db,
            live_float: d.live_float,
            spatial_audio: d.spatial_audio,
            ..self.clone()
        };
    }

    /// Tests: push-to-talk on `code` alone, recorded as `label`.
    #[cfg(test)]
    pub(crate) fn set_ptt_key(&mut self, code: &str, label: &str) {
        use crate::shortcuts::{Binding, CallAction, Shortcut};
        self.shortcuts.assign(
            CallAction::PushToTalk,
            Shortcut::new(Binding::key(code), label),
        );
    }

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
            message_display: MessageDisplay::parse(&s("messageDisplay", "")),
            message_scale: MessageScale::parse(&s("messageScale", "")),
            density: Density::stored(v),
            participant_names: b("participantNames", d.participant_names),
            saturation: Saturation::from_key(&s("saturation", "")).unwrap_or_default(),
            motion: Motion::stored(v),
            app_icon: AppIcon::parse(&s("appIcon", "")),
            dm_preview: b("dmPreview", d.dm_preview),
            emoticons: b("emoticons", d.emoticons),
            spoilers: Spoilers::ALL
                .into_iter()
                .find(|choice| choice.key() == s("spoilers", ""))
                .unwrap_or_default(),
            audio_input_id: s("audioInputId", ""),
            audio_output_id: s("audioOutputId", ""),
            video_input_id: s("videoInputId", ""),
            echo_cancellation: b("echoCancellation", d.echo_cancellation),
            system_echo: b("systemEcho", d.system_echo),
            raw_microphone: b("rawMicrophone", d.raw_microphone),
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
            live_ducking: b("liveDucking", d.live_ducking),
            live_ducking_strength: DuckingStrength::parse(&s("liveDuckingStrength", "")),
            live_ducking_own: b("liveDuckingOwn", d.live_ducking_own),
            program_ducking: b("programDucking", d.program_ducking),
            program_ducking_strength: DuckingStrength::parse(&s("programDuckingStrength", "")),
            live_preview: b("livePreview", d.live_preview),
            auto_watch_lives: b("autoWatchLives", d.auto_watch_lives),
            spatial_audio: b("spatialAudio", d.spatial_audio),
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
            video: VideoChoice {
                software: s("videoEncoder", "auto") == "software",
                preferred: PreferredCodec::parse(&s("preferredCodec", "auto")),
            },
            call_sounds: b("callSounds", d.call_sounds),
            call_sound_volume: n("callSoundVolume", d.call_sound_volume).clamp(0.0, 1.0),
            call_sound_groups: stored_sound_groups(v),
            message_toasts: b("messageToasts", d.message_toasts),
            voice_chat_preview: b("voiceChatPreview", d.voice_chat_preview),
            desktop_notify: b("desktopNotify", d.desktop_notify),
            notify_kinds: stored_kinds(v, "notifyKinds").unwrap_or(d.notify_kinds),
            sound_kinds: stored_kinds(v, "soundKinds").unwrap_or_else(|| {
                // One switch for all kinds before v0.34; remove in v0.36.
                if b("messageSound", true) {
                    d.sound_kinds
                } else {
                    Kinds::from_keys([])
                }
            }),
            open_conversation_sound: b("openConversationSound", d.open_conversation_sound),
            unread_dot: b("unreadDot", d.unread_dot),
            taskbar_flash: b("taskbarFlash", d.taskbar_flash),
            voice_input: if s("voiceInput", "activity") == "ptt" {
                "ptt".into()
            } else {
                "activity".into()
            },
            shortcuts: crate::shortcuts::Shortcuts::from_json(
                v.get("shortcuts"),
                &s("pttKey", ""),
                &s("pttKeyLabel", ""),
            ),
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
            camera_preview: b("cameraPreview", d.camera_preview),
            camera_background: CAMERA_BACKGROUNDS
                .into_iter()
                .find(|id| *id == s("cameraBackground", ""))
                .unwrap_or("off")
                .into(),
            hide_own_picture: b("hideOwnPicture", d.hide_own_picture),
            only_with_picture: b("onlyWithPicture", d.only_with_picture),
            picture_stats: b("pictureStats", d.picture_stats),
            device_theme: v
                .get("deviceTheme")
                .and_then(Value::as_str)
                .map(str::to_owned),
            contrast_hint_dismissed: b("contrastHintDismissed", d.contrast_hint_dismissed),
            theme: v
                .get("theme")
                .and_then(|t| serde_json::from_value(t.clone()).ok()),
            locale: v
                .get("locale")
                .and_then(Value::as_str)
                .and_then(gelabber_i18n::Locale::parse),
            whats_new_seen: v
                .get("whatsNewSeen")
                .and_then(Value::as_str)
                .map(str::to_owned),
            notice_dismissed: v
                .get("noticeDismissed")
                .and_then(Value::as_str)
                .and_then(|id| id.parse().ok()),
            trusted_domains: v
                .get("trustedDomains")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .fold(Vec::new(), |mut list, domain| {
                    crate::links::trust(&mut list, domain);
                    list
                }),
            sign_out_unasked: b("signOutUnasked", d.sign_out_unasked),
            search_conversation_only: b("searchConversationOnly", d.search_conversation_only),
            newest_posts_first: b("newestPostsFirst", d.newest_posts_first),
            video_volume: n("videoVolume", d.video_volume).clamp(0.0, 1.0),
            video_muted: b("videoMuted", d.video_muted),
            // `isPlaybackSpeed`: another number is the default.
            video_speed: Some(n("videoSpeed", d.video_speed))
                .filter(|speed| {
                    gelabber_call::VIDEO_SPEEDS
                        .iter()
                        .any(|step| f64::from(*step) == *speed)
                })
                .unwrap_or(d.video_speed),
        }
    }

    fn to_json(&self) -> Value {
        let mut m = Map::new();
        let mut put = |k: &str, v: Value| {
            m.insert(k.to_owned(), v);
        };
        put("uiScale", json!(self.ui_scale.key()));
        put("messageDisplay", json!(self.message_display.key()));
        put("messageScale", json!(self.message_scale.key()));
        put("density", json!(self.density.key()));
        put("participantNames", json!(self.participant_names));
        put("saturation", json!(self.saturation.key()));
        put("motion", json!(self.motion.key()));
        put("appIcon", json!(self.app_icon.key()));
        put("dmPreview", json!(self.dm_preview));
        put("emoticons", json!(self.emoticons));
        put("spoilers", json!(self.spoilers.key()));
        put("audioInputId", json!(self.audio_input_id));
        put("audioOutputId", json!(self.audio_output_id));
        put("videoInputId", json!(self.video_input_id));
        put("echoCancellation", json!(self.echo_cancellation));
        put("systemEcho", json!(self.system_echo));
        put("rawMicrophone", json!(self.raw_microphone));
        put("noiseSuppression", json!(self.noise_suppression));
        put("autoGainControl", json!(self.auto_gain_control));
        put("outputVolume", json!(self.output_volume));
        put("inputGain", json!(self.input_gain));
        put("sourceAudioShare", json!(self.source_audio_share));
        put("sourceAudioApp", json!(self.source_audio_app));
        put("sourceAudioVolume", json!(self.source_audio_volume));
        put("sourceAudioMuted", json!(self.source_audio_muted));
        put("liveDucking", json!(self.live_ducking));
        put(
            "liveDuckingStrength",
            json!(self.live_ducking_strength.as_str()),
        );
        put("liveDuckingOwn", json!(self.live_ducking_own));
        put("programDucking", json!(self.program_ducking));
        put(
            "programDuckingStrength",
            json!(self.program_ducking_strength.as_str()),
        );
        put("livePreview", json!(self.live_preview));
        put("autoWatchLives", json!(self.auto_watch_lives));
        put("spatialAudio", json!(self.spatial_audio));
        put("processingMode", json!(self.processing_mode));
        put("economyMode", json!(self.economy_mode));
        put("cameraProfile", json!(self.camera_profile));
        put("screenProfile", json!(self.screen_profile));
        put("screenMode", json!(self.screen_mode));
        put("videoUploadLimit", json!(self.video_upload_limit));
        let encoder = if self.video.software {
            "software"
        } else {
            "auto"
        };
        put("videoEncoder", json!(encoder));
        put("preferredCodec", json!(self.video.preferred.as_str()));
        put("callSounds", json!(self.call_sounds));
        put("callSoundVolume", json!(self.call_sound_volume));
        let groups: Map<String, Value> = SoundGroup::ALL
            .into_iter()
            .map(|group| {
                let on = self.call_sound_groups.hears(group);
                (group.key().to_owned(), json!(on))
            })
            .collect();
        put("callSoundGroups", Value::Object(groups));
        put("messageToasts", json!(self.message_toasts));
        put("voiceChatPreview", json!(self.voice_chat_preview));
        put("desktopNotify", json!(self.desktop_notify));
        put("notifyKinds", json!(self.notify_kinds.keys()));
        put("soundKinds", json!(self.sound_kinds.keys()));
        put("openConversationSound", json!(self.open_conversation_sound));
        put("unreadDot", json!(self.unread_dot));
        put("taskbarFlash", json!(self.taskbar_flash));
        put("voiceInput", json!(self.voice_input));
        put("shortcuts", self.shortcuts.to_json());
        put("pttReleaseDelay", json!(self.ptt_release_delay));
        put("gateAuto", json!(self.gate_auto));
        put("gateThresholdDb", json!(self.gate_threshold_db));
        put("joinMuted", json!(self.join_muted));
        put("joinDeafened", json!(self.join_deafened));
        put("liveFloatCorner", json!(self.live_float_corner));
        put("liveFloatSize", json!(self.live_float_size));
        put("liveFloat", json!(self.live_float));
        put("cameraPreview", json!(self.camera_preview));
        put("cameraBackground", json!(self.camera_background));
        put("hideOwnPicture", json!(self.hide_own_picture));
        put("onlyWithPicture", json!(self.only_with_picture));
        put("pictureStats", json!(self.picture_stats));
        put("trustedDomains", json!(self.trusted_domains));
        put("signOutUnasked", json!(self.sign_out_unasked));
        put(
            "searchConversationOnly",
            json!(self.search_conversation_only),
        );
        put("newestPostsFirst", json!(self.newest_posts_first));
        put("videoVolume", json!(self.video_volume));
        put("videoMuted", json!(self.video_muted));
        put("videoSpeed", json!(self.video_speed));
        if let Some(id) = &self.device_theme {
            put("deviceTheme", json!(id));
        }
        put("contrastHintDismissed", json!(self.contrast_hint_dismissed));
        if let Some(theme) = &self.theme {
            put("theme", serde_json::to_value(theme).unwrap_or(Value::Null));
        }
        if let Some(locale) = self.locale {
            put("locale", json!(locale.as_str()));
        }
        if let Some(seen) = &self.whats_new_seen {
            put("whatsNewSeen", json!(seen));
        }
        if let Some(id) = self.notice_dismissed {
            put("noticeDismissed", json!(id.to_string()));
        }
        Value::Object(m)
    }
}

/// `settings.json` in the app's config directory, next to `desktop.json`
/// (platform/paths.rs).
fn file() -> Option<PathBuf> {
    paths::file("settings.json")
}

fn load() -> Prefs {
    let stored = file().map(|path| paths::read_or_set_aside::<Map<String, Value>>(&path));
    stored
        .map(|all| Prefs::from_json(&Value::Object(all)))
        .unwrap_or_default()
}

fn save(prefs: &Prefs) {
    let Some(path) = file() else { return };
    let text = serde_json::to_string_pretty(&prefs.to_json()).unwrap_or_default();
    // Off the UI thread and in order: a slider drag saves every frame.
    paths::write_latest(path, text.into_bytes(), false);
}

type Shared = Arc<Mutex<Prefs>>;

fn shared(ctx: &Context) -> Shared {
    let id = Id::unique("gelabber-device-prefs");
    if let Some(s) = ctx.data(|d| d.get_temp::<Shared>(id)) {
        return s;
    }
    let s: Shared = Arc::new(Mutex::new(load()));
    ctx.data_mut(|d| d.insert_temp(id, s.clone()));
    s
}

/// The current device settings.
pub fn get(ctx: &Context) -> Prefs {
    shared(ctx).lock().clone()
}

/// [`Prefs::motion`] alone, without a copy of them all: every animation asks
/// in every frame.
pub fn motion(ctx: &Context) -> Motion {
    shared(ctx).lock().motion
}

/// [`Prefs::saturation`] alone: the theme asks in every frame.
pub fn saturation(ctx: &Context) -> Saturation {
    shared(ctx).lock().saturation
}

/// [`Prefs::app_icon`] alone: the platform asks in every pass.
pub fn app_icon(ctx: &Context) -> AppIcon {
    shared(ctx).lock().app_icon
}

/// What the server rail, the channel list and the member list measure in
/// the chosen [`Prefs::density`].
pub fn list_sizes(ctx: &Context) -> ListSizes {
    shared(ctx).lock().density.sizes()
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

/// The app icon chosen on this device, before any window.
pub fn stored_app_icon() -> AppIcon {
    load().app_icon
}

/// The notice after an update ([`crate::whats_new::take`]): the newest
/// entry this device has not shown up to this build, and from now on this
/// build counts as seen. Nothing on the first start that keeps it.
pub fn take_whats_new(ctx: &Context) -> Option<&'static crate::whats_new::Entry> {
    let mut newest = None;
    update(ctx, |p| {
        newest = crate::whats_new::take(
            &mut p.whats_new_seen,
            crate::whats_new::entries(),
            env!("CARGO_PKG_VERSION"),
        );
    });
    newest
}

/// Shows the interface in `locale` from the next frame on, and keeps it for
/// the next start.
pub fn show_locale(ctx: &Context, locale: gelabber_i18n::Locale) {
    gelabber_i18n::set(locale);
    update(ctx, |p| p.locale = Some(locale));
}

/// The main window's width in points at 100 %: its points at the drawn
/// size times that size, so it stays the same when the size changes.
pub fn window_width(ctx: &Context) -> f32 {
    let points = ctx.input_for(egui::ViewportId::ROOT, |i| i.content_rect().width());
    (points * ctx.zoom_factor()).round()
}

/// The text size the window draws now ([`UiScale::drawn`]).
pub fn drawn_scale(ctx: &Context, prefs: &Prefs) -> UiScale {
    prefs.ui_scale.drawn(window_width(ctx))
}

/// Text size as egui zoom (the web's `zoom: var(--lr-ui-scale)`), limited
/// by the window's width, and reduced motion as instant animations and jumps
/// instead of scrolling, for what egui animates itself. Strg+Plus and its
/// like are the app's ([`super::text_size`]), not egui's own zoom.
pub fn apply(ctx: &Context, prefs: &Prefs) {
    if ctx.options(|o| o.zoom_with_keyboard) {
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
    }
    let factor = drawn_scale(ctx, prefs).factor();
    if (ctx.zoom_factor() - factor).abs() > 0.001 {
        ctx.set_zoom_factor(factor);
    }
    let (time, scroll) = if prefs.motion.reduced(ctx) {
        (0.0, ScrollAnimation::none())
    } else {
        (crate::theme::motion::PANEL, ScrollAnimation::default())
    };
    if ctx.global_style().animation_time != time {
        ctx.all_styles_mut(|s| {
            s.animation_time = time;
            s.scroll_animation = scroll;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A typo by hand: the next change starts a new file, and the old one is
    /// still there to repair.
    #[test]
    fn a_damaged_file_is_kept_beside_the_new_one() {
        let config = paths::testing::TempConfig::new("prefs-damaged");
        let damaged = r#"{"uiScale": "standard",}"#;
        std::fs::write(config.dir.join("settings.json"), damaged).unwrap();
        update(&Context::default(), |p| p.join_muted = true);
        while !paths::flush(std::time::Duration::from_secs(1)) {}
        assert!(load().join_muted);
        let aside = config.dir.join("settings.json.unreadable");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), damaged);
    }

    /// The eight text sizes say how large they are (GEL-257, GEL-259), and
    /// what older versions stored keeps its size.
    #[test]
    fn the_text_sizes_describe_their_size() {
        use gelabber_i18n::{Locale, on_this_thread};
        for (locale, labels) in [
            (
                Locale::De,
                [
                    "75 %",
                    "90 %",
                    "Normal (100 %)",
                    "112,5 %",
                    "125 %",
                    "150 %",
                    "175 %",
                    "200 %",
                ],
            ),
            (
                Locale::En,
                [
                    "75%",
                    "90%",
                    "Normal (100%)",
                    "112.5%",
                    "125%",
                    "150%",
                    "175%",
                    "200%",
                ],
            ),
        ] {
            let _locale = on_this_thread(locale);
            assert_eq!(UiScale::ALL.map(UiScale::label), labels);
        }
        assert_eq!(
            UiScale::ALL.map(UiScale::factor),
            [0.75, 0.9, 1.0, 1.125, 1.25, 1.5, 1.75, 2.0]
        );
        let stored = |key: &str| Prefs::from_json(&json!({ "uiScale": key })).ui_scale;
        for (key, factor) in [("compact", 1.0), ("standard", 1.125), ("large", 1.25)] {
            assert_eq!(stored(key).factor(), factor, "{key}");
        }
        for scale in UiScale::ALL {
            let json = Prefs {
                ui_scale: scale,
                ..Prefs::default()
            }
            .to_json();
            assert_eq!(Prefs::from_json(&json).ui_scale, scale);
        }
        assert_eq!(
            UiScale::ALL.map(UiScale::key),
            [
                "75", "90", "compact", "standard", "large", "150", "175", "200"
            ]
        );
        // What this version does not know, and nothing stored, is 100 %.
        assert_eq!(stored("huge"), UiScale::Compact);
        assert_eq!(Prefs::from_json(&json!({})).ui_scale, UiScale::Compact);
        assert_eq!(UiScale::Percent75.smaller(), None);
        assert_eq!(UiScale::Percent200.larger(), None);
        assert_eq!(UiScale::Large.larger(), Some(UiScale::Percent150));
        assert_eq!(UiScale::Compact.smaller(), Some(UiScale::Percent90));
    }

    /// A window narrower than 320 points at the chosen size draws the
    /// largest step that leaves them; up to 125 % nothing is limited.
    #[test]
    fn a_narrow_window_draws_a_smaller_step() {
        use UiScale::*;
        for (chosen, width, drawn) in [
            (Percent200, 1280.0, Percent200),
            (Percent200, 640.0, Percent200),
            (Percent200, 639.0, Percent175),
            (Percent200, 560.0, Percent175),
            (Percent200, 559.0, Percent150),
            (Percent200, 480.0, Percent150),
            (Percent200, 479.0, Large),
            (Percent175, 480.0, Percent150),
            (Percent150, 480.0, Percent150),
            (Percent150, 300.0, Large),
            (Large, 300.0, Large),
            (Standard, 100.0, Standard),
            (Percent75, 100.0, Percent75),
        ] {
            assert_eq!(chosen.drawn(width), drawn, "{chosen:?} at {width}");
        }
    }

    /// egui's own Strg+Plus is off: where no page takes the key (a video's
    /// own window), the text size does not jump for a frame.
    #[test]
    fn egui_does_not_zoom_by_itself() {
        let ctx = Context::default();
        let prefs = Prefs::default();
        for events in [
            vec![egui::Event::Key {
                key: egui::Key::Plus,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
            vec![],
        ] {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| apply(ui.ctx(), &prefs));
            out.textures_delta.clear();
            assert_eq!(ctx.zoom_factor(), 1.0);
        }
    }

    /// The drawn size follows the window, not the zoom it drew last: the
    /// same window gives the same size in every pass.
    #[test]
    fn the_drawn_size_holds_still_in_a_window() {
        let ctx = Context::default();
        let prefs = Prefs {
            ui_scale: UiScale::Percent200,
            ..Prefs::default()
        };
        let mut zooms = Vec::new();
        for pass in 0..4 {
            let input = egui::RawInput {
                screen_rect: (pass == 0)
                    .then(|| egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 360.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| apply(ui.ctx(), &prefs));
            out.textures_delta.clear();
            zooms.push(ctx.zoom_factor());
        }
        assert_eq!(zooms, [1.0, 1.5, 1.5, 1.5]);
        assert_eq!(window_width(&ctx), 480.0);
    }

    /// Push-to-talk on QWERTZ's Z, mute cleared, leave on Alt+F4.
    fn some_shortcuts() -> crate::shortcuts::Shortcuts {
        use crate::shortcuts::{Binding, CallAction, Shortcut, Shortcuts};
        let mut s = Shortcuts::default();
        s.assign(
            CallAction::PushToTalk,
            Shortcut::new(Binding::key("KeyY"), "Z"),
        );
        s.clear(CallAction::Mute);
        s.assign(
            CallAction::Leave,
            Shortcut::new(Binding::parse("Alt+F4").unwrap(), "F4"),
        );
        s
    }

    /// GEL-256: a push-to-talk key stored before the shortcuts is kept.
    #[test]
    fn the_push_to_talk_key_moves_into_the_shortcuts() {
        use crate::shortcuts::{Binding, CallAction, Shortcut};
        let before = json!({ "voiceInput": "ptt", "pttKey": "KeyY", "pttKeyLabel": "Z" });
        let p = Prefs::from_json(&before);
        assert_eq!(
            p.shortcuts.user_assigned(CallAction::PushToTalk),
            Some(&Shortcut::new(Binding::key("KeyY"), "Z"))
        );
        let written = p.to_json();
        assert_eq!(
            written["shortcuts"],
            json!({ "pushToTalk": { "key": "KeyY", "label": "Z" } })
        );
        assert_eq!(Prefs::from_json(&written), p);
    }

    #[test]
    fn a_reset_keeps_devices_push_to_talk_and_everything_else() {
        let d = Prefs::default();
        let kept = Prefs {
            audio_input_id: "mic".into(),
            audio_output_id: "speaker".into(),
            video_input_id: "cam".into(),
            camera_background: "sea".into(),
            hide_own_picture: true,
            only_with_picture: true,
            picture_stats: true,
            voice_input: "ptt".into(),
            shortcuts: some_shortcuts(),
            join_muted: true,
            join_deafened: true,
            ui_scale: UiScale::Large,
            ..d.clone()
        };
        let mut p = Prefs {
            echo_cancellation: !d.echo_cancellation,
            system_echo: !d.system_echo,
            raw_microphone: !d.raw_microphone,
            noise_suppression: !d.noise_suppression,
            auto_gain_control: !d.auto_gain_control,
            output_volume: 0.3,
            input_gain: 1.5,
            source_audio_share: "never".into(),
            source_audio_volume: 0.4,
            source_audio_muted: !d.source_audio_muted,
            live_ducking: !d.live_ducking,
            live_ducking_strength: DuckingStrength::Strong,
            live_ducking_own: !d.live_ducking_own,
            program_ducking: !d.program_ducking,
            program_ducking_strength: DuckingStrength::Strong,
            live_preview: !d.live_preview,
            auto_watch_lives: !d.auto_watch_lives,
            processing_mode: "original".into(),
            economy_mode: !d.economy_mode,
            camera_profile: "low".into(),
            camera_preview: !d.camera_preview,
            screen_profile: "low".into(),
            screen_mode: "sharp".into(),
            video_upload_limit: 2_000_000.0,
            video: VideoChoice {
                software: true,
                preferred: PreferredCodec::Av1,
            },
            call_sounds: !d.call_sounds,
            call_sound_volume: 0.9,
            call_sound_groups: {
                let mut groups = d.call_sound_groups;
                groups.set(SoundGroup::Live, false);
                groups
            },
            gate_auto: !d.gate_auto,
            gate_threshold_db: d.gate_threshold_db + 5.0,
            live_float: !d.live_float,
            spatial_audio: !d.spatial_audio,
            ..kept.clone()
        };
        p.reset_audio_video();
        assert_eq!(p, kept);
    }

    #[test]
    fn unknown_video_settings_are_automatic() {
        let stored = json!({ "videoEncoder": "gpu", "preferredCodec": "h265" });
        assert_eq!(Prefs::from_json(&stored).video, VideoChoice::default());
        let stored = json!({ "videoEncoder": "software", "preferredCodec": "h264" });
        let video = VideoChoice {
            software: true,
            preferred: PreferredCodec::H264,
        };
        assert_eq!(Prefs::from_json(&stored).video, video);
    }

    #[test]
    fn round_trip_keeps_values_and_fills_defaults() {
        let p = Prefs {
            ui_scale: UiScale::Large,
            participant_names: true,
            app_icon: AppIcon::Light,
            dm_preview: false,
            input_gain: 1.5,
            spatial_audio: true,
            system_echo: true,
            raw_microphone: true,
            program_ducking: true,
            program_ducking_strength: DuckingStrength::Strong,
            live_ducking: true,
            live_ducking_strength: DuckingStrength::Light,
            live_ducking_own: true,
            live_preview: true,
            auto_watch_lives: true,
            voice_input: "ptt".into(),
            shortcuts: some_shortcuts(),
            join_muted: true,
            join_deafened: true,
            open_conversation_sound: true,
            live_float_corner: "top-left".into(),
            live_float_size: "large".into(),
            live_float: false,
            camera_preview: false,
            camera_background: "sea".into(),
            hide_own_picture: true,
            only_with_picture: true,
            picture_stats: true,
            saturation: Saturation::Half,
            contrast_hint_dismissed: true,
            voice_chat_preview: false,
            locale: Some(gelabber_i18n::Locale::En),
            whats_new_seen: Some("0.17.0".into()),
            notice_dismissed: Some(uuid::Uuid::from_u128(7)),
            trusted_domains: vec!["a.example".into(), "example.org".into()],
            sign_out_unasked: true,
            search_conversation_only: true,
            newest_posts_first: true,
            emoticons: true,
            spoilers: Spoilers::Moderated,
            video_volume: 0.4,
            video_muted: true,
            video_speed: 1.25,
            ..Prefs::default()
        };
        assert_eq!(Prefs::from_json(&p.to_json()), p);
        assert_eq!(
            p.to_json()["noticeDismissed"],
            "00000000-0000-0000-0000-000000000007"
        );
        assert_eq!(
            Prefs::from_json(&json!({"noticeDismissed": "x"})).notice_dismissed,
            None
        );
        assert_eq!(p.to_json()["participantNames"], true);
        // The web's values; an unknown one shows full colours.
        assert_eq!(p.to_json()["saturation"], "50");
        for unknown in [
            json!({}),
            json!({"saturation": "60"}),
            json!({"saturation": 50}),
        ] {
            assert_eq!(Prefs::from_json(&unknown).saturation, Saturation::Full);
        }
        assert_eq!(p.to_json()["appIcon"], "light");
        for unknown in [json!({}), json!({"appIcon": "winter"})] {
            assert_eq!(Prefs::from_json(&unknown).app_icon, AppIcon::Amber);
        }
        assert_eq!(p.to_json()["locale"], "en");
        assert_eq!(p.to_json()["whatsNewSeen"], "0.17.0");
        assert_eq!(Prefs::from_json(&json!({})).whats_new_seen, None);
        assert_eq!(p.to_json()["liveFloatCorner"], "top-left");
        assert_eq!(p.to_json()["liveFloatSize"], "large");
        assert_eq!(p.to_json()["liveFloat"], false);
        assert_eq!(Prefs::from_json(&json!({"locale": "fr"})).locale, None);
        let partial = Prefs::from_json(&json!({"inputGain": 9, "voiceInput": "x"}));
        assert_eq!(partial.input_gain, 2.0);
        assert_eq!(partial.voice_input, "activity");
        assert!(partial.message_toasts);
        assert!(!partial.participant_names);
        // The DM list shows the last messages until switched off (GEL-279).
        assert!(partial.dm_preview);
        assert_eq!(p.to_json()["dmPreview"], false);
        // Off until someone asks for them (GEL-201, GEL-194).
        assert!(!partial.open_conversation_sound && !partial.spatial_audio);
        // The system's sound stays alone until someone asks (GEL-263).
        assert!(!partial.system_echo && !partial.raw_microphone && !partial.program_ducking);
        // The floating view floats top right, small, until chosen otherwise.
        assert!(partial.live_float);
        assert!(partial.camera_preview);
        // No effect until someone asks for one, nor for one unknown here.
        assert_eq!(partial.camera_background, "off");
        let unknown = Prefs::from_json(&json!({"cameraBackground": "beach"}));
        assert_eq!(unknown.camera_background, "off");
        // The stage shows everyone until asked otherwise (GEL-180).
        assert!(!partial.hide_own_picture && !partial.only_with_picture);
        assert!(!partial.picture_stats);
        assert_eq!(partial.live_float_corner, "top-right");
        assert_eq!(partial.live_float_size, "small");
        assert!(partial.voice_chat_preview);
        assert!(partial.trusted_domains.is_empty());
        assert!(!partial.sign_out_unasked);
        assert!(!partial.search_conversation_only);
        assert!(!partial.newest_posts_first);
        assert!(!partial.emoticons);
        assert_eq!(partial.spoilers, Spoilers::Click);
        // Videos play at full loudness and at 1x until chosen otherwise; a
        // speed the menu does not offer is 1x too.
        assert_eq!((partial.video_volume, partial.video_muted), (1.0, false));
        assert_eq!(partial.video_speed, 1.0);
        assert_eq!(Prefs::from_json(&json!({"videoSpeed": 3})).video_speed, 1.0);
    }

    /// GEL-175: the switch of the others' mute that v0.24 stored names its
    /// group until the groups are stored, each on its own.
    #[test]
    fn the_call_sound_groups_keep_the_old_switch() {
        let read = |v: Value| Prefs::from_json(&v);
        let only_off = |off: SoundGroup| {
            let mut groups = SoundGroups::default();
            groups.set(off, false);
            groups
        };
        assert_eq!(read(json!({})).call_sound_groups, SoundGroups::default());
        let old = read(json!({"callSounds": false, "otherMuteSounds": false}));
        assert!(!old.call_sounds);
        assert_eq!(old.call_sound_groups, only_off(SoundGroup::OtherMute));
        assert_eq!(read(old.to_json()), old);
        let since = json!({
            "otherMuteSounds": false,
            "callSoundGroups": {"otherMute": true, "ptt": false, "live": "no"},
        });
        assert_eq!(read(since).call_sound_groups, only_off(SoundGroup::Ptt));
    }

    /// GEL-161: a stored list reads sorted and without repeats; what is not
    /// a list of strings is left out.
    #[test]
    fn trusted_domains_read_sorted_and_once() {
        let read = |v: Value| Prefs::from_json(&json!({ "trustedDomains": v })).trusted_domains;
        assert_eq!(
            read(json!(["b.example", 7, "a.example", "b.example"])),
            ["a.example", "b.example"]
        );
        assert!(read(json!("example.org")).is_empty());
    }

    /// GEL-240: under the web's keys; anything else is the default.
    #[test]
    fn the_message_display_and_text_size_stay_on_this_device() {
        for display in MessageDisplay::ALL {
            for scale in MessageScale::ALL {
                let p = Prefs {
                    message_display: display,
                    message_scale: scale,
                    ..Prefs::default()
                };
                let written = p.to_json();
                assert_eq!(written["messageDisplay"], json!(display.key()));
                assert_eq!(written["messageScale"], json!(scale.key()));
                assert_eq!(Prefs::from_json(&written), p);
            }
        }
        let p = Prefs::from_json(&json!({"messageDisplay": "tiny", "messageScale": 100}));
        assert_eq!(p.message_display, MessageDisplay::Cozy);
        assert_eq!(p.message_scale, MessageScale::Percent100);
    }

    /// GEL-252: the switch of v0.30 and before is taken over, and no longer
    /// stored.
    #[test]
    fn the_motion_choice_takes_over_the_older_switch() {
        for (stored, motion) in [
            (json!({}), Motion::System),
            (json!({"reducedMotion": false}), Motion::System),
            (json!({"reducedMotion": true}), Motion::Reduce),
            (json!({"motion": "reduce"}), Motion::Reduce),
            (json!({"motion": "slow"}), Motion::System),
            (
                json!({"motion": "full", "reducedMotion": true}),
                Motion::Full,
            ),
        ] {
            let p = Prefs::from_json(&stored);
            assert_eq!(p.motion, motion, "{stored}");
            let written = p.to_json();
            assert_eq!(written.get("reducedMotion"), None, "{stored}");
            assert_eq!(Prefs::from_json(&written).motion, motion, "{stored}");
        }
    }

    /// GEL-236: the switch of v0.30 and before is taken over, and no longer
    /// stored.
    #[test]
    fn the_density_takes_over_the_older_switch() {
        for (stored, density) in [
            (json!({}), Density::Comfortable),
            (json!({"compactRooms": false}), Density::Comfortable),
            (json!({"compactRooms": true}), Density::Compact),
            (json!({"density": "compact"}), Density::Compact),
            (json!({"density": "tiny"}), Density::Comfortable),
            (
                json!({"density": "spacious", "compactRooms": true}),
                Density::Spacious,
            ),
        ] {
            let p = Prefs::from_json(&stored);
            assert_eq!(p.density, density, "{stored}");
            let written = p.to_json();
            assert_eq!(written.get("compactRooms"), None, "{stored}");
            assert_eq!(Prefs::from_json(&written).density, density, "{stored}");
        }
    }

    /// GEL-252: "Follow system" goes with the system, and plays where it
    /// does not tell; the other two never ask it. egui's own animations and
    /// scrolling follow while the app runs.
    #[test]
    fn only_follow_system_asks_the_system() {
        use crate::platform::motion::set_system;
        use crate::theme::motion;
        let _config = crate::platform::paths::testing::TempConfig::new("motion");
        let ctx = Context::default();
        for (choice, [unknown, plays, reduces]) in [
            (Motion::System, [false, false, true]),
            (Motion::Reduce, [true, true, true]),
            (Motion::Full, [false, false, false]),
        ] {
            update(&ctx, |p| p.motion = choice);
            for (system, still) in [(None, unknown), (Some(false), plays), (Some(true), reduces)] {
                set_system(&ctx, system);
                apply(&ctx, &get(&ctx));
                assert_eq!(motion::reduced(&ctx), still, "{choice:?} with {system:?}");
                assert_eq!(motion::time(&ctx, 0.2) == 0.0, still);
                assert_eq!(ctx.global_style().animation_time == 0.0, still);
                assert_eq!(
                    ctx.global_style().scroll_animation == ScrollAnimation::none(),
                    still
                );
            }
        }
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

    /// GEL-235: every kind of system notification is on until switched
    /// off, also after an older version that stored none; each is kept on
    /// its own once it is off.
    #[test]
    fn the_kinds_of_system_notification_are_on_until_switched_off() {
        use crate::platform::notify::rules::Kind;
        assert_eq!(Prefs::from_json(&json!({})).notify_kinds, Kinds::default());
        assert_eq!(
            Prefs::default().to_json()["notifyKinds"],
            json!(["server", "dm", "request", "voice"])
        );
        let mut p = Prefs::default();
        p.notify_kinds.set(Kind::Dm, false);
        p.notify_kinds.set(Kind::Voice, false);
        assert_eq!(p.to_json()["notifyKinds"], json!(["server", "request"]));
        assert_eq!(Prefs::from_json(&p.to_json()), p);
        let mut none = Prefs::default();
        for kind in Kind::ALL {
            none.notify_kinds.set(kind, false);
        }
        assert_eq!(Prefs::from_json(&none.to_json()), none);
        // Not a list: as never chosen.
        assert_eq!(
            Prefs::from_json(&json!({"notifyKinds": "dm"})).notify_kinds,
            Kinds::default()
        );
    }

    /// GEL-910: each kind has its own sound; who had switched the one sound
    /// off keeps them all off.
    #[test]
    fn the_one_message_sound_becomes_a_sound_per_kind() {
        use crate::platform::notify::rules::Kind;
        assert_eq!(Prefs::from_json(&json!({})).sound_kinds, Kinds::default());
        let off = Prefs::from_json(&json!({"messageSound": false}));
        assert!(!off.sound_kinds.any());
        let mut p = Prefs::default();
        p.sound_kinds.set(Kind::Server, false);
        let stored = p.to_json();
        assert_eq!(stored["soundKinds"], json!(["dm", "request", "voice"]));
        assert_eq!(Prefs::from_json(&stored), p);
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
