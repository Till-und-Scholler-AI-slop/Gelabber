//! Calls for the native client: joining a voice channel, the media socket
//! (`/media/ws`, docs/native/protocol-gateway.md), mediasoup transports
//! through gelabber-media-core, and the state the interface draws. It is the
//! Rust counterpart of web/src/voice/session.ts and mediasoupConnection.ts.
//!
//! The interface reads [`Call::state`] each frame and calls the commands;
//! nothing here blocks the calling thread.
//!
//! `GELABBER_FAKE_MEDIA=1` runs without devices, like Chromium's fake
//! devices: no sound card (the core's dummy audio, which sends silence; the
//! own speaking meter beeps every 500 ms like Chromium's fake microphone)
//! and a test pattern for the camera and a Live.
#![cfg_attr(not(feature = "media"), allow(dead_code))]

mod audio_file;
mod auto_watch;
mod call_output;
pub mod diagnostics;
#[cfg(any(test, feature = "testing"))]
pub mod fakes;
mod left_call;
pub mod live_causes;
mod live_preview;
pub mod logic;
#[cfg(feature = "media")]
mod media;
mod mic_clips;
mod mp4_rotation;
mod ogg_opus;
mod pictures;
mod playback;
mod posters;
pub mod program_volumes;
pub mod ptt;
mod recorder;
mod socket;
mod sounds;
mod speakers;
mod synth;
mod video;
mod video_file;
#[cfg(test)]
mod video_tests;
mod voice_message;
mod waveform;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use gelabber_client::store::conversation_call;
use gelabber_client::{
    AudioQuality, Client, GatewayEvent, Repaint, ServerFrame, SigFrame, SigKind, Talk, VoiceRights,
};
use gelabber_i18n::call as texts;
use parking_lot::{Mutex, RwLock};
use uuid::Uuid;

pub use logic::{BackgroundProblem, MAX_PLAYBACK_VOLUME, ProcessingMode};
pub use mic_clips::{MAX_LENGTH as MAX_MIC_CLIP, MicClips};
pub use playback::{Playback, PlaybackPhase};
pub use recorder::{MAX_MILLIS as MAX_VOICE_MILLIS, RecorderState, RecordingEnd, VoiceRecording};
pub use sounds::{SoundGroup, SoundGroups};
pub use video::{Poster, Unplayable, VIDEO_SPEEDS, VideoPhase, VideoPlayback};
pub use voice_message::in_call;

/// Where a call stands, as the call bar shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum CallStatus {
    #[default]
    Idle,
    Connecting,
    Connected,
    Reconnecting,
    /// Text for the person, e.g. a refused microphone.
    Failed(String),
}

/// One video in the call (a camera or a Live), for [`Call::frame`]. Stable
/// per person and kind, also across reconnects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VideoKey(pub u64);

impl VideoKey {
    /// The own camera before the others see it ([`Call::preview_camera`]).
    pub const CAMERA_PREVIEW: Self = Self(2);

    pub fn camera(user: Uuid) -> Self {
        Self(logic::video_key(user, logic::Kind::V))
    }

    pub fn live(user: Uuid) -> Self {
        Self(logic::video_key(user, logic::Kind::S))
    }
}

/// A person in the call, the own seat included.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Participant {
    pub user: Uuid,
    pub me: bool,
    pub muted: bool,
    pub deafened: bool,
    /// Above the speaking threshold right now (the green ring); never while
    /// muted or deafened.
    pub speaking: bool,
    pub camera: Option<VideoKey>,
    pub live: Option<VideoKey>,
    /// The Live carries sound.
    pub live_audio: bool,
    /// This client watches the person's Live.
    pub watching: bool,
    /// This client's choice for the person's Live (GEL-32): `Some(true)`
    /// keeps text sharp, `Some(false)` keeps it smooth, `None` follows the
    /// person's own "Text scharf halten".
    pub view_mode: Option<bool>,
    /// Playback volume, 1.0 = 100 %, up to [`MAX_PLAYBACK_VOLUME`].
    pub volume: f32,
    /// Muted for this client only ("Lokal stummschalten").
    pub locally_muted: bool,
    /// The person's camera is hidden on this client ("Kamera ausblenden",
    /// GEL-180): `camera` still says whether it runs.
    pub camera_hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Devices {
    pub inputs: Vec<Device>,
    pub outputs: Vec<Device>,
    pub cameras: Vec<Device>,
    /// Applications playing sound, for "Ton von".
    pub apps: Vec<Device>,
    pub input: Option<String>,
    pub output: Option<String>,
    pub camera: Option<String>,
    /// The video encoders, once looked up.
    pub encoders: Option<logic::HardwareVideo>,
    /// The inputs [`CallSettings::raw_microphone`] can open ("" the
    /// system's), once listed. `None` where neither it nor
    /// [`CallSettings::system_echo`] exists: anywhere but on Windows.
    pub raw_inputs: Option<Vec<String>>,
    /// Whether [`CallSettings::program_ducking`] works here (Linux: PipeWire
    /// runs), once asked. `None` on macOS, which has no such volumes.
    pub program_volumes: Option<bool>,
}

/// The own camera for this client alone (GEL-170), shown under
/// [`VideoKey::CAMERA_PREVIEW`].
#[derive(Clone, Debug, Default, PartialEq)]
pub enum CameraPreview {
    #[default]
    Off,
    Starting,
    Live,
    /// Text for the person, as in a call.
    Failed(String),
}

/// The call's microphone (web `VoiceMic` without push-to-talk's states).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MicStatus {
    #[default]
    Live,
    /// None found, or it is busy: the call goes on listening only.
    Unavailable,
    /// The system refused access to it.
    Denied,
}

/// The sound of the own Live (web `sourceAudio.s`).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum LiveSound {
    /// No sound asked for, or no Live.
    #[default]
    Off,
    Sharing,
    /// Sent, but the chosen application plays nothing.
    Silent(String),
    /// Asked for but not captured, with the core's reason if it gave one.
    Unavailable(Option<String>),
    /// It stopped during the Live; the video goes on.
    Ended,
}

/// Whose sound the own Live sends (GEL-230).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum LiveApp {
    /// The saved [`CallSettings::source_audio_app`]: for a screen, and where
    /// the system does not say whose window is shared.
    #[default]
    Saved,
    /// The application of the window shared now, for this source only. It
    /// stays on this device and out of the logs.
    Window(Device),
    /// Chosen by hand, until the Live ends.
    Chosen(String),
}

impl LiveApp {
    /// The application's id, with `saved` as the saved one; "" is every
    /// application but this.
    pub fn id<'a>(&'a self, saved: &'a str) -> &'a str {
        match self {
            Self::Saved => saved,
            Self::Window(app) => &app.id,
            Self::Chosen(id) => id,
        }
    }

    /// What to call it, as [`Self::id`] where only that is known.
    pub fn name<'a>(&'a self, saved: &'a str) -> &'a str {
        match self {
            Self::Window(app) if !app.label.is_empty() => &app.label,
            _ => self.id(saved),
        }
    }

    /// Another source was picked: a window of `app`, or one nobody can name.
    /// A choice made by hand goes on.
    fn follow(&mut self, app: Option<Device>) {
        if !matches!(self, Self::Chosen(_)) {
            *self = app.map_or(Self::Saved, Self::Window);
        }
    }
}

/// How the call's connection goes, from the newest measurement (web
/// `callQuality` and `directionTotal`); `None` fields are unmeasured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connection {
    pub rtt_ms: Option<f64>,
    /// The worst audio loss, 0..1.
    pub loss: Option<f64>,
    /// True when the selected candidate pair runs over a TURN relay.
    pub relay: Option<bool>,
    pub sent_bps: Option<f64>,
    pub received_bps: Option<f64>,
}

/// Who runs the microphone test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicTestUse {
    /// "Mikrofon testen": a call is muted for the others meanwhile (GEL-170).
    Dialog,
    /// The input sensitivity's meter, which mutes nothing.
    LevelCheck,
}

/// Where the microphone test stands (web `ComparisonState`).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum MicTestPhase {
    #[default]
    Idle,
    Pending,
    Active,
    Error(String),
}

impl MicTestPhase {
    /// The microphone is open, or opening.
    pub fn running(&self) -> bool {
        matches!(self, Self::Pending | Self::Active)
    }
}

/// The microphone test: its meters, 0..100, and its recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MicTest {
    pub phase: MicTestPhase,
    /// The microphone the test captures from ("" the system's), once it runs.
    pub device: Option<String>,
    pub input: f64,
    pub processed: f64,
    pub clipping: bool,
    /// The capture has delivered no signal for 8 seconds
    /// ([`logic::SilentTestMic`]).
    pub silent: bool,
    /// The input sensitivity gate, as the test hears it.
    pub input_gate: Option<GateLevels>,
    /// The noise filter the test hears.
    pub noise_filter: Option<NoiseFilterLevels>,
    /// It records for the comparison (GEL-170).
    pub recording: bool,
    /// The last recording, while the test runs.
    pub clips: Option<MicClips>,
}

/// The microphone's noise filter on its last 10 ms block (GEL-28).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoiseFilterLevels {
    pub used: logic::NoiseFilterUsed,
    pub strong: logic::StrongFilterState,
    /// DeepFilterNet3's mean time per 10 ms block over the last second.
    pub ms_per_block: f64,
    /// Its slowest block in that second.
    pub max_ms: f64,
}

/// The input sensitivity gate's last 10 ms block (GEL-27), in dB of full
/// scale after the input gain.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GateLevels {
    pub mode: logic::GateMode,
    pub level_db: f64,
    pub threshold_db: f64,
    /// The microphone sends; closed, it sends silence.
    pub open: bool,
}

/// Whether the seat's ticket lets this account go live (GEL-234). The
/// server mints `go_live` into a ticket and never adds it later.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LiveSeat {
    #[default]
    Ready,
    /// Taken without the right: going live needs a new seat.
    Outdated,
    /// [`Call::renew_live_seat`] fetches the new one.
    Renewing,
}

/// Everything the interface draws about the call.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CallState {
    pub status: CallStatus,
    pub server: Option<Uuid>,
    pub channel: Option<Uuid>,
    /// What the call's server and channel let this account do in it
    /// (GEL-84, GEL-92); all outside a call. Without `speak` the call stays
    /// muted.
    pub rights: VoiceRights,
    /// What the call's channel lets its microphones send (GEL-158).
    pub audio_quality: AudioQuality,
    pub muted: bool,
    pub deafened: bool,
    /// The microphone choice under deafen: what undeafening returns to, and
    /// what the next call starts with (GEL-114). Without deafen it is `muted`.
    pub pre_deafen_muted: bool,
    /// A moderator muted this account for everyone in the call's server
    /// (GEL-145): the microphone is closed and not sent, and its control
    /// locked. `muted` stays the person's own choice, which holds again
    /// once the moderator lifts it.
    pub moderator_muted: bool,
    /// A moderator deafened this account (GEL-145): nobody is heard, and
    /// the headset's control is locked.
    pub moderator_deafened: bool,
    /// The microphone test runs (GEL-170): the others do not hear it, and
    /// the microphone's control is locked. `muted` stays the person's own
    /// choice, which holds again once the test ends. Also set outside a
    /// call, for one joined meanwhile.
    pub test_muted: bool,
    pub camera: bool,
    pub live: bool,
    pub live_seat: LiveSeat,
    /// The own Live sends application sound.
    pub live_audio: bool,
    pub live_sound: LiveSound,
    pub live_app: LiveApp,
    /// The running Live could not take the newest resolution and frame rate:
    /// they apply from the next one on.
    pub live_quality_waits: bool,
    pub mic: MicStatus,
    /// The microphone the call captures from ("" the system's) while it
    /// does: the chosen one, or the system's when that one would not open.
    pub mic_input: Option<String>,
    pub participants: Vec<Participant>,
    /// 0..=4 bars, as the web's connection indicator; 0 = not measured.
    pub quality: u8,
    /// The newest measurement, while one runs.
    pub connection: Option<Connection>,
    /// Each picture's figures, while something asks for them
    /// ([`Call::watch_pictures`]): the own ones as sent, the others' as
    /// received.
    pub pictures: HashMap<VideoKey, diagnostics::Picture>,
    /// Why the Lives here stutter (GEL-226).
    pub live_causes: live_causes::LiveCauses,
    pub devices: Devices,
    /// Lives can be watched (the media connection is up).
    pub watch_supported: bool,
    /// Push-to-talk is on and its key (or the delay after it) lets the
    /// microphone send.
    pub push_to_talk_open: bool,
    /// The input sensitivity gate of the call's microphone, while it sends.
    pub input_gate: Option<GateLevels>,
    /// The noise filter of the call's microphone, while it sends.
    pub noise_filter: Option<NoiseFilterLevels>,
    /// [`CallSettings::system_echo`] and [`CallSettings::raw_microphone`]
    /// could not be followed when the microphone last ran: it runs as
    /// without them.
    pub system_echo_failed: bool,
    pub raw_microphone_failed: bool,
    /// The open microphone has delivered no signal for 8 seconds
    /// ([`logic::SilentMic`]): the call bar marks it until one arrives.
    pub mic_silent: bool,
    /// The notice of it was put away ("Hinweis schließen"): the words go,
    /// the mark stays.
    pub mic_silent_dismissed: bool,
    /// The microphone sends again after that notice: "Mikrofon sendet
    /// wieder", for a few seconds ([`logic::SILENT_MIC_BACK`]).
    pub mic_back: bool,
    /// The call whose connection was lost, to offer joining it again.
    pub lost_call: Option<LostCall>,
}

impl CallState {
    /// Muted: by the own choice, a moderator or the microphone test.
    pub fn mic_muted(&self) -> bool {
        self.muted || self.moderator_muted || self.test_muted
    }

    /// The microphone sends nothing: muted or deafened (push-to-talk aside).
    pub fn mic_closed(&self) -> bool {
        self.mic_muted() || self.deafened
    }

    /// Nobody is heard: deafened, or deafened by a moderator.
    pub fn headset_closed(&self) -> bool {
        self.deafened || self.moderator_deafened
    }

    /// The state without a call, with what outlasts one; a join starts
    /// from it too.
    fn without_call(&mut self) -> Self {
        Self {
            devices: std::mem::take(&mut self.devices),
            push_to_talk_open: self.push_to_talk_open,
            test_muted: self.test_muted,
            ..Self::default()
        }
    }
}

/// A call whose connection was lost: where it was, and why (GEL-237).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LostCall {
    pub server: Uuid,
    pub channel: Uuid,
    pub cause: logic::LostCause,
}

/// The newest decoded picture of a video, I420.
#[derive(Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    pub stride_y: u32,
    pub stride_u: u32,
    pub stride_v: u32,
    /// Clockwise degrees: 0, 90, 180 or 270.
    pub rotation: u32,
    /// Counts up with every new picture.
    pub serial: u64,
}

/// Sounds the call plays (web voice/callSoundSynth.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    JoinSelf,
    JoinOther,
    LeaveSelf,
    LeaveOther,
    Mute,
    Unmute,
    Deafen,
    Undeafen,
    CameraOn,
    CameraOff,
    OtherMute,
    OtherUnmute,
    LiveStart,
    LiveEnd,
    ViewerJoin,
    ViewerLeave,
    /// The push-to-talk key opens the microphone, and closes it.
    PttOn,
    PttOff,
    Message,
}

impl Sound {
    /// In the order the settings list them ([`SoundGroup::sounds`]).
    const ALL: [Self; 19] = [
        Self::JoinSelf,
        Self::JoinOther,
        Self::LeaveSelf,
        Self::LeaveOther,
        Self::Mute,
        Self::Unmute,
        Self::Deafen,
        Self::Undeafen,
        Self::CameraOn,
        Self::CameraOff,
        Self::OtherMute,
        Self::OtherUnmute,
        Self::LiveStart,
        Self::LiveEnd,
        Self::ViewerJoin,
        Self::ViewerLeave,
        Self::PttOn,
        Self::PttOff,
        Self::Message,
    ];
}

/// The media settings a call follows (web voice/settings.ts), set by the
/// interface from its saved preferences with [`Call::set_settings`].
#[derive(Clone, Debug, PartialEq)]
pub struct CallSettings {
    pub processing_mode: ProcessingMode,
    pub echo_cancellation: bool,
    /// The echo canceller knows everything the output plays, not only this
    /// app's sound (GEL-263, Windows).
    pub system_echo: bool,
    /// The microphone without the processing of the system and its driver
    /// (GEL-263, Windows).
    pub raw_microphone: bool,
    pub noise_suppression: bool,
    pub auto_gain_control: bool,
    /// Mic-Gain, 1.0 = 100 %, up to 2.0.
    pub input_gain: f64,
    /// Device ids; "" is the system default.
    pub input: String,
    pub output: String,
    pub camera: String,
    /// What is behind one in the camera's picture (GEL-184): `off` or an
    /// effect of the media core.
    pub camera_background: String,
    /// "Anrufe", up to 4.0.
    pub output_volume: f64,
    /// "Stream-Ton".
    pub stream_volume: f64,
    pub stream_muted: bool,
    /// How far the Lives go down while someone speaks (GEL-215); `None`,
    /// the default, leaves them as they are.
    pub live_ducking: Option<logic::DuckingStrength>,
    /// Whether the own voice lowers them too.
    pub live_ducking_own: bool,
    /// How far other programs go down while someone else speaks (GEL-263);
    /// `None`, the default, leaves them alone.
    pub program_ducking: Option<logic::DuckingStrength>,
    /// "Räumlicher Klang" (GEL-194, off by default): each voice plays from
    /// its place on the stage ([`Call::place_voices`]).
    pub spatial_audio: bool,
    /// `balanced`, `economy`, `detail` or `<height>p<fps>`.
    pub camera_profile: String,
    pub screen_profile: String,
    /// "Text scharf halten" (GEL-26, off by default): a Live lowers its
    /// frame rate before its resolution on a tight connection.
    pub keep_text_sharp: bool,
    /// "Vorschaubild zeigen" (GEL-222): members who may join the channel see
    /// a still picture of the own Live.
    pub live_preview: bool,
    /// "Neue Lives automatisch ansehen" (GEL-222).
    pub auto_watch_lives: bool,
    pub economy_mode: bool,
    /// All videos together, bit/s; 0 = no limit.
    pub video_upload_limit: f64,
    /// Encoder and codec of the next camera or Live.
    pub video: logic::VideoChoice,
    /// The application whose sound a Live sends; "" = every one but this.
    pub source_audio_app: String,
    /// "Ton mitsenden".
    pub share_source_audio: bool,
    pub call_sounds: bool,
    pub call_sound_volume: f64,
    /// Which of them, while `call_sounds` is on (GEL-175).
    pub call_sound_groups: SoundGroups,
    pub message_sound: bool,
    pub push_to_talk: bool,
    pub ptt_release_delay_ms: u64,
    /// Input sensitivity: the gate finds its threshold itself.
    pub gate_auto: bool,
    /// The threshold without `gate_auto`, in dB (-80..0).
    pub gate_threshold_db: f64,
    /// How a call joined from outside one starts (GEL-114): the microphone
    /// choice, kept apart from deafen as [`CallState::pre_deafen_muted`],
    /// and the headset.
    pub join_muted: bool,
    pub join_deafened: bool,
}

impl Default for CallSettings {
    fn default() -> Self {
        Self {
            processing_mode: ProcessingMode::Enhanced,
            echo_cancellation: true,
            system_echo: false,
            raw_microphone: false,
            noise_suppression: true,
            auto_gain_control: true,
            input_gain: 1.0,
            input: String::new(),
            output: String::new(),
            camera: String::new(),
            camera_background: "off".into(),
            output_volume: 1.0,
            stream_volume: 1.0,
            stream_muted: false,
            live_ducking: None,
            live_ducking_own: false,
            program_ducking: None,
            spatial_audio: false,
            camera_profile: "balanced".into(),
            screen_profile: "balanced".into(),
            keep_text_sharp: false,
            live_preview: false,
            auto_watch_lives: false,
            economy_mode: false,
            video_upload_limit: 0.0,
            video: logic::VideoChoice::default(),
            source_audio_app: String::new(),
            share_source_audio: true,
            call_sounds: true,
            call_sound_volume: 0.5,
            call_sound_groups: SoundGroups::default(),
            message_sound: true,
            push_to_talk: false,
            ptt_release_delay_ms: ptt::RELEASE_DELAY_DEFAULT_MS,
            gate_auto: true,
            gate_threshold_db: logic::GATE_THRESHOLD_DEFAULT,
            join_muted: false,
            join_deafened: false,
        }
    }
}

impl CallSettings {
    /// The core's `gate` option for these settings.
    pub fn gate_options(&self) -> serde_json::Value {
        logic::gate_options(
            logic::GateMode::for_settings(self.processing_mode, self.push_to_talk, self.gate_auto),
            self.gate_threshold_db,
        )
    }

    fn sounds(&self) -> sounds::SoundSettings {
        sounds::SoundSettings {
            enabled: self.call_sounds,
            volume: self.call_sound_volume,
            output_volume: self.output_volume,
            groups: self.call_sound_groups,
        }
    }
}

/// One person's playback level here (web voice/userVolume.ts).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UserVolume {
    pub volume: f64,
    pub muted: bool,
    /// Their camera is neither shown nor, where the media server can leave
    /// it out, received (GEL-180).
    pub camera_hidden: bool,
}

impl Default for UserVolume {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
            camera_hidden: false,
        }
    }
}

/// How one streamer's Live plays here (web voice/liveVolume.ts), apart from
/// the person's voice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveLevel {
    pub volume: f64,
    pub muted: bool,
}

impl Default for LiveLevel {
    fn default() -> Self {
        Self {
            volume: 1.0,
            muted: false,
        }
    }
}

/// What a tile asked for a video ([`Call::request_video`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct VideoRequest {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

pub(crate) struct Inner {
    client: Client,
    picture_repaint: RwLock<Option<Repaint>>,
    state: RwLock<CallState>,
    settings: RwLock<CallSettings>,
    volumes: Mutex<HashMap<Uuid, UserVolume>>,
    /// Who is not in it plays their Live at "Live-Ton".
    live_levels: Mutex<HashMap<Uuid, LiveLevel>>,
    /// Where each voice of this call plays ([`Call::place_voices`]).
    places: Mutex<HashMap<Uuid, f64>>,
    frames: Mutex<HashMap<VideoKey, Arc<Frame>>>,
    /// Per key, whether its current sink may still put frames.
    sinks: Mutex<HashMap<VideoKey, Arc<AtomicBool>>>,
    /// What the call last wanted of the other programs.
    programs: Mutex<program_volumes::Wanted>,
    /// The last measured level per person, 0..1 RMS.
    levels: Mutex<HashMap<Uuid, f32>>,
    live_sound_levels: Mutex<HashMap<Uuid, f32>>,
    requests: Mutex<HashMap<VideoKey, VideoRequest>>,
    /// Keys no tile shows any more: their sinks drop frames until asked
    /// again, the last picture kept.
    released: Mutex<HashSet<VideoKey>>,
    notices: Mutex<Vec<String>>,
    diagnostics: Mutex<diagnostics::Diagnostics>,
    picture_meter: Mutex<diagnostics::PictureMeter>,
    mic_test: Mutex<MicTest>,
    /// Bumped by every start and stop of the microphone test.
    mic_test_turn: std::sync::atomic::AtomicU64,
    /// The running test mutes the call ([`MicTestUse::Dialog`]).
    mic_test_mutes: AtomicBool,
    mic_tape: Arc<Mutex<mic_clips::Tape>>,
    /// The files of [`MicTest::clips`].
    mic_clips: Mutex<HashMap<Uuid, Vec<u8>>>,
    camera_preview: Mutex<CameraPreview>,
    /// The background effect that last ended and why, until it has kept up.
    background_problem: Mutex<Option<(String, BackgroundProblem)>>,
    /// The effect took the camera off air; the interface has yet to say so.
    camera_off_for: Mutex<Option<BackgroundProblem>>,
    player: sounds::Player,
    voice_messages: voice_message::VoiceMessages,
    gate: Mutex<ptt::Gate>,
    live_preview: live_preview::LivePreview,
    #[cfg(feature = "testing")]
    retries: std::sync::atomic::AtomicU64,
    #[cfg(feature = "testing")]
    filter_retries: std::sync::atomic::AtomicU64,
    #[cfg(feature = "testing")]
    camera_presses: Mutex<Vec<bool>>,
    #[cfg(feature = "testing")]
    mute_presses: Mutex<Vec<bool>>,
    #[cfg(feature = "testing")]
    deafen_presses: Mutex<Vec<bool>>,
    #[cfg(feature = "testing")]
    leaves: std::sync::atomic::AtomicU64,
    #[cfg(feature = "testing")]
    live_starts: std::sync::atomic::AtomicU64,
    #[cfg(feature = "testing")]
    live_stops: std::sync::atomic::AtomicU64,
    #[cfg(feature = "testing")]
    joins: std::sync::atomic::AtomicU64,
    #[cfg(feature = "testing")]
    last_join: Mutex<Option<(Uuid, Uuid, bool)>>,
    #[cfg(feature = "testing")]
    last_join_moved_here: AtomicBool,
    #[cfg(feature = "testing")]
    last_join_rang: AtomicBool,
    #[cfg(feature = "testing")]
    joins_counted_only: AtomicBool,
    #[cfg(feature = "testing")]
    refreshes: std::sync::atomic::AtomicU64,
    #[cfg(feature = "testing")]
    watch_asks: Mutex<Vec<(Uuid, bool)>>,
    #[cfg(feature = "testing")]
    source_switches: std::sync::atomic::AtomicU64,
    #[cfg(feature = "testing")]
    previews: Mutex<Vec<Sound>>,
    runtime: OnceLock<tokio::runtime::Runtime>,
    #[cfg(feature = "media")]
    media: media::Media,
}

impl Drop for Inner {
    fn drop(&mut self) {
        #[cfg(feature = "media")]
        self.media.shutdown(&self.client);
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

impl Inner {
    pub(crate) fn runtime(&self) -> &tokio::runtime::Runtime {
        self.runtime.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("gelabber-call")
                .enable_all()
                .build()
                .expect("call runtime")
        })
    }

    pub(crate) fn client(&self) -> &Client {
        &self.client
    }

    /// The settings the call follows: the person's, with push-to-talk
    /// where the call's server allows no voice activity (GEL-84).
    pub(crate) fn settings(&self) -> CallSettings {
        let mut settings = self.settings.read().clone();
        settings.push_to_talk = self.read(|s| s.rights).push_to_talk(settings.push_to_talk);
        settings
    }

    /// The application the own Live takes its sound from, by its id.
    #[cfg(feature = "media")]
    pub(crate) fn live_app(&self) -> String {
        let saved = self.settings.read().source_audio_app.clone();
        self.read(|s| s.live_app.id(&saved).to_owned())
    }

    /// What `server` lets this account do in a call in `channel` (GEL-84),
    /// once the server list holds it. Whether one speaks there also
    /// follows the channel's "Sprechen" list (GEL-92) once the server's
    /// channels are loaded; until then the list holds nobody back. A
    /// preview of the server (GEL-110) does not change the running call:
    /// it reads the server as the API sent it.
    /// In a conversation's call (GEL-322) everyone may do everything.
    pub(crate) fn rights_in(&self, server: Uuid, channel: Uuid) -> Option<VoiceRights> {
        if conversation_call(server, channel) {
            return Some(VoiceRights::ALL);
        }
        self.client.with_state(|s| {
            let talk = match (s.raw_detail(server), s.me()) {
                (Some(detail), Some(me)) => detail.talks_in(channel, me.id),
                _ if s.is_afk_channel(server, channel) => Talk::Nobody,
                _ => Talk::Yes,
            };
            s.raw_server(server).map(|v| v.voice_rights(&talk))
        })
    }

    /// Whether `server` lets this account go live (`go_live`); one not
    /// loaded yet does, as in [`Self::rights_in`]'s callers.
    pub(crate) fn may_go_live(&self, server: Uuid) -> bool {
        self.client.with_state(|s| {
            s.raw_server(server)
                .is_none_or(|v| v.can(gelabber_client::Permission::GoLive))
        })
    }

    /// The call is in its server's AFK channel (GEL-198).
    pub(crate) fn in_afk_channel(&self) -> bool {
        self.read(|s| s.server.zip(s.channel))
            .is_some_and(|(server, channel)| {
                self.client
                    .with_state(|s| s.is_afk_channel(server, channel))
            })
    }

    /// The audio quality of `channel` (GEL-158), once the server's channels
    /// are loaded.
    pub(crate) fn audio_quality_of(&self, server: Uuid, channel: Uuid) -> Option<AudioQuality> {
        self.client.with_state(|s| {
            let detail = s.raw_detail(server)?;
            let channel = detail.channels.iter().find(|c| c.id == channel)?;
            Some(channel.audio_quality)
        })
    }

    pub(crate) fn write(&self, change: impl FnOnce(&mut CallState)) {
        let changed = {
            let mut state = self.state.write();
            let before = state.clone();
            change(&mut state);
            *state != before
        };
        if changed {
            self.client.repaint();
        }
    }

    pub(crate) fn read<R>(&self, read: impl FnOnce(&CallState) -> R) -> R {
        read(&self.state.read())
    }

    pub(crate) fn notify(&self, text: impl Into<String>) {
        self.notices.lock().push(text.into());
        self.client.repaint();
    }

    pub(crate) fn play(&self, sound: Sound, remote: Option<bool>) {
        let (settings, device) = {
            let settings = self.settings.read();
            (settings.sounds(), settings.output.clone())
        };
        let call = self.call_output();
        self.player
            .play(synth::Cue::of(sound), remote, settings, &device, call);
    }

    /// The output of the call that runs, for the app's own sounds.
    fn call_output(&self) -> Option<Arc<dyn call_output::CallOutput>> {
        #[cfg(feature = "media")]
        return self.media.call_output();
        #[cfg(not(feature = "media"))]
        None
    }

    pub(crate) fn set_sounds_deafened(&self, deafened: bool) {
        self.player.set_deafened(deafened);
    }

    pub(crate) fn stop_sounds(&self) {
        self.player.stop();
    }

    pub(crate) fn volume_of(&self, user: Uuid) -> UserVolume {
        self.volumes.lock().get(&user).copied().unwrap_or_default()
    }

    pub(crate) fn place_voices(&self, others: &[Uuid], places: &HashMap<Uuid, f64>) {
        let next = logic::voice_places(others, places);
        {
            let mut current = self.places.lock();
            if *current == next {
                return;
            }
            *current = next;
        }
        #[cfg(feature = "media")]
        media::apply_places(self);
    }

    /// Someone left: `others` are still in the call.
    #[cfg(feature = "media")]
    pub(crate) fn keep_places(&self, others: &[Uuid]) {
        let places = self.places.lock().clone();
        self.place_voices(others, &places);
    }

    pub(crate) fn request_of(&self, key: VideoKey) -> Option<VideoRequest> {
        self.requests.lock().get(&key).copied()
    }

    /// No tile shows `key`: its frames are not taken.
    pub(crate) fn released(&self, key: VideoKey) -> bool {
        self.released.lock().contains(&key)
    }

    /// A new sink for `key`: its frames count while the flag holds; an
    /// older sink of the key is cut off.
    pub(crate) fn open_sink(&self, key: VideoKey) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(true));
        let _frames = self.frames.lock();
        if let Some(old) = self.sinks.lock().insert(key, flag.clone()) {
            old.store(false, Ordering::Release);
        }
        flag
    }

    /// Takes a frame from a sink that is still `flag`'s; checked under the
    /// frames' lock, so a closed sink never puts a picture back.
    pub(crate) fn put_frame(&self, key: VideoKey, flag: &AtomicBool, frame: Frame) {
        let shape = |f: &Frame| (f.width, f.height, f.rotation);
        let now = shape(&frame);
        let same_shape = {
            let mut frames = self.frames.lock();
            if !flag.load(Ordering::Acquire) {
                return;
            }
            // A picture nobody asked for repaints once, so a view that
            // shows a key only with a picture can ask for it.
            let before = frames.insert(key, Arc::new(frame));
            if before.is_some() && !self.requests.lock().contains_key(&key) {
                return;
            }
            before.is_some_and(|before| shape(&before) == now)
        };
        // A first picture, or one of another shape, can move the layout.
        let repaint = self.picture_repaint.read().clone();
        match repaint.filter(|_| same_shape) {
            Some(repaint) => repaint(),
            None => self.client.repaint(),
        }
    }

    /// Ends the sink `flag` and, while it is the key's, the key's picture.
    pub(crate) fn close_sink(&self, key: VideoKey, flag: &Arc<AtomicBool>) {
        let mut frames = self.frames.lock();
        flag.store(false, Ordering::Release);
        let mut sinks = self.sinks.lock();
        if sinks.get(&key).is_some_and(|f| Arc::ptr_eq(f, flag)) {
            sinks.remove(&key);
            frames.remove(&key);
            self.released.lock().remove(&key);
        }
    }

    /// No more pictures of `key`, from any sink.
    pub(crate) fn drop_frame(&self, key: VideoKey) {
        let removed = {
            let mut frames = self.frames.lock();
            if let Some(flag) = self.sinks.lock().remove(&key) {
                flag.store(false, Ordering::Release);
            }
            // The next sink of the key brings a first picture again.
            self.released.lock().remove(&key);
            frames.remove(&key).is_some()
        };
        if removed {
            self.client.repaint();
        }
    }

    pub(crate) fn drop_frames(&self) {
        let mut frames = self.frames.lock();
        for (_, flag) in self.sinks.lock().drain() {
            flag.store(false, Ordering::Release);
        }
        frames.clear();
        self.released.lock().clear();
        self.levels.lock().clear();
        self.live_sound_levels.lock().clear();
    }

    pub(crate) fn set_levels(&self, voices: HashMap<Uuid, f32>, lives: HashMap<Uuid, f32>) {
        *self.levels.lock() = voices;
        *self.live_sound_levels.lock() = lives;
    }

    pub(crate) fn gate_open(&self) -> bool {
        self.gate.lock().is_open()
    }

    pub(crate) fn diagnostics(&self) -> parking_lot::MutexGuard<'_, diagnostics::Diagnostics> {
        self.diagnostics.lock()
    }

    /// Every change of the microphone test goes through here: whatever ends
    /// it also ends its recording and gives the call its mute back.
    pub(crate) fn set_mic_test(&self, change: impl FnOnce(&mut MicTest)) {
        let (changed, muted) = {
            let mut test = self.mic_test.lock();
            let before = test.clone();
            change(&mut test);
            let running = test.phase.running();
            if !running {
                test.recording = false;
                test.clips = None;
            }
            self.mic_tape.lock().run(test.recording);
            if let Some(old) = before.clips.filter(|_| test.clips != before.clips) {
                let mut files = self.mic_clips.lock();
                for id in [old.input, old.processed] {
                    files.remove(&id);
                    self.voice_messages.player().forget(id);
                }
            }
            // Set under the test's lock, so the last change has the last word.
            let mutes = running && self.mic_test_mutes.load(Ordering::Acquire);
            let muted = self.read(|s| s.test_muted) != mutes;
            if muted {
                self.write(|s| s.test_muted = mutes);
                self.client.set_voice_test_muted(mutes);
            }
            (*test != before, muted)
        };
        #[cfg(feature = "media")]
        if muted {
            media::own_mute_changed(self);
        }
        #[cfg(not(feature = "media"))]
        let _ = muted;
        if changed {
            self.client.repaint();
        }
    }

    /// [`Self::set_mic_test`] by the test started as `turn`: changes nothing
    /// once that test was stopped or replaced.
    pub(crate) fn set_mic_test_of(&self, turn: u64, change: impl FnOnce(&mut MicTest)) {
        self.set_mic_test(|test| {
            if self.mic_test_turn() == turn {
                change(test);
            }
        });
    }

    /// Ends the recording, if one runs, and offers its two clips.
    pub(crate) fn finish_mic_recording(&self) {
        self.set_mic_test(|test| {
            let Some(([input, processed], length)) = self.mic_tape.lock().finish() else {
                test.recording = false;
                return;
            };
            test.recording = false;
            let clips = MicClips {
                input: Uuid::new_v4(),
                processed: Uuid::new_v4(),
                length,
            };
            self.mic_clips
                .lock()
                .extend([(clips.input, input), (clips.processed, processed)]);
            test.clips = Some(clips);
        });
    }

    pub(crate) fn set_camera_preview(&self, next: CameraPreview) {
        let before = std::mem::replace(&mut *self.camera_preview.lock(), next.clone());
        if before != next {
            self.client.repaint();
        }
    }

    #[cfg(feature = "media")]
    pub(crate) fn set_background_problem(&self, effect: &str, problem: Option<BackgroundProblem>) {
        let mut last = self.background_problem.lock();
        match problem {
            Some(problem) => *last = Some((effect.to_owned(), problem)),
            None if last.as_ref().is_some_and(|(ended, _)| ended == effect) => *last = None,
            None => return,
        }
        drop(last);
        self.client.repaint();
    }

    pub(crate) fn mic_test_turn(&self) -> u64 {
        self.mic_test_turn.load(Ordering::Acquire)
    }
}

/// Lets go of `arc`; when that was the last hold, it is dropped on a thread
/// of its own. A frame sink runs on the core's delivery thread, and tearing
/// the call down there would wait for that very delivery.
pub(crate) fn release_elsewhere<T: Send + 'static>(arc: Arc<T>) {
    if let Some(last) = Arc::into_inner(arc) {
        std::thread::spawn(move || drop(last));
    }
}

/// Opus for [`audio_file`]; none without the media core.
#[cfg(not(feature = "media"))]
fn opus_decoder(_channels: u8) -> Option<Box<dyn audio_file::OpusDecoder>> {
    None
}
#[cfg(feature = "media")]
use media::opus_decoder;

/// Whether `GELABBER_FAKE_MEDIA=1` asks for a call without devices.
pub fn fake_media() -> bool {
    std::env::var("GELABBER_FAKE_MEDIA").is_ok_and(|v| v == "1" || v == "true")
}

static FAKE_SILENT_MIC: AtomicBool = AtomicBool::new(false);

/// Switches fake media's microphone off for the calls joined from now on:
/// it delivers no signal instead of its beep, as Chromium's fake capture
/// does with a silent file (the parity scenes with `silentMic`).
pub fn set_fake_silent_mic(silent: bool) {
    FAKE_SILENT_MIC.store(silent, Ordering::Release);
}

pub(crate) fn fake_silent_mic() -> bool {
    fake_media() && FAKE_SILENT_MIC.load(Ordering::Acquire)
}

/// Whether fake media also replaces the screen picker with a test pattern;
/// `GELABBER_FAKE_SCREEN=0` keeps the real picker (to test its failures).
pub fn fake_screen() -> bool {
    fake_media() && !std::env::var("GELABBER_FAKE_SCREEN").is_ok_and(|v| v == "0")
}

/// Cheap to clone; one per app.
#[derive(Clone)]
pub struct Call {
    inner: Arc<Inner>,
}

impl Call {
    pub fn new(client: Client) -> Self {
        let call = Self {
            inner: Arc::new(Inner {
                client: client.clone(),
                picture_repaint: RwLock::new(None),
                state: RwLock::new(CallState {
                    push_to_talk_open: true,
                    ..CallState::default()
                }),
                settings: RwLock::new(CallSettings::default()),
                volumes: Mutex::new(HashMap::new()),
                live_levels: Mutex::new(HashMap::new()),
                places: Mutex::new(HashMap::new()),
                frames: Mutex::new(HashMap::new()),
                sinks: Mutex::new(HashMap::new()),
                programs: Mutex::new(program_volumes::Wanted::NOTHING),
                levels: Mutex::new(HashMap::new()),
                live_sound_levels: Mutex::new(HashMap::new()),
                requests: Mutex::new(HashMap::new()),
                released: Mutex::new(HashSet::new()),
                notices: Mutex::new(Vec::new()),
                diagnostics: Mutex::new(diagnostics::Diagnostics::default()),
                picture_meter: Mutex::new(diagnostics::PictureMeter::default()),
                mic_test: Mutex::new(MicTest::default()),
                mic_test_turn: std::sync::atomic::AtomicU64::new(0),
                mic_test_mutes: AtomicBool::new(false),
                mic_tape: Arc::default(),
                mic_clips: Mutex::new(HashMap::new()),
                camera_preview: Mutex::default(),
                background_problem: Mutex::default(),
                camera_off_for: Mutex::default(),
                player: sounds::Player::default(),
                voice_messages: voice_message::VoiceMessages::new(&client),
                gate: Mutex::new(ptt::Gate::default()),
                live_preview: live_preview::LivePreview::default(),
                #[cfg(feature = "testing")]
                retries: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "testing")]
                filter_retries: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "testing")]
                camera_presses: Mutex::new(Vec::new()),
                #[cfg(feature = "testing")]
                mute_presses: Mutex::new(Vec::new()),
                #[cfg(feature = "testing")]
                deafen_presses: Mutex::new(Vec::new()),
                #[cfg(feature = "testing")]
                leaves: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "testing")]
                live_starts: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "testing")]
                live_stops: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "testing")]
                joins: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "testing")]
                last_join: Mutex::new(None),
                #[cfg(feature = "testing")]
                last_join_moved_here: AtomicBool::new(false),
                #[cfg(feature = "testing")]
                last_join_rang: AtomicBool::new(false),
                #[cfg(feature = "testing")]
                joins_counted_only: AtomicBool::new(false),
                #[cfg(feature = "testing")]
                refreshes: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "testing")]
                watch_asks: Mutex::new(Vec::new()),
                #[cfg(feature = "testing")]
                source_switches: std::sync::atomic::AtomicU64::new(0),
                #[cfg(feature = "testing")]
                previews: Mutex::new(Vec::new()),
                runtime: OnceLock::new(),
                #[cfg(feature = "media")]
                media: media::Media::default(),
            }),
        };
        let weak: Weak<Inner> = Arc::downgrade(&call.inner);
        client.set_voice_hook(Some(Arc::new(move |event: &GatewayEvent| {
            if let Some(inner) = weak.upgrade() {
                Self { inner }.on_gateway(event);
            }
        })));
        call
    }

    pub fn client(&self) -> &Client {
        &self.inner.client
    }

    /// Called in place of the client's repaint for a picture that only
    /// replaces one of the same size and rotation.
    pub fn set_picture_repaint(&self, repaint: Repaint) {
        *self.inner.picture_repaint.write() = Some(repaint);
    }

    pub fn state(&self) -> CallState {
        self.inner.state.read().clone()
    }

    pub fn with_state<R>(&self, read: impl FnOnce(&CallState) -> R) -> R {
        read(&self.inner.state.read())
    }

    /// Replaces the whole state, as a running call would (interface tests).
    #[cfg(feature = "testing")]
    pub fn set_state(&self, state: CallState) {
        *self.inner.state.write() = state;
    }

    /// True while joining.
    pub fn busy(&self) -> bool {
        matches!(self.inner.state.read().status, CallStatus::Connecting)
    }

    /// Messages for toasts since the last call (refused camera,
    /// lost connection, …).
    pub fn take_notices(&self) -> Vec<String> {
        let mut notices = std::mem::take(&mut *self.inner.notices.lock());
        notices.extend(self.inner.voice_messages.take_notices());
        notices
    }

    /// The person's settings, as [`Self::set_settings`] took them.
    pub fn settings(&self) -> CallSettings {
        self.inner.settings.read().clone()
    }

    /// New media settings; a running call follows them (volumes, devices,
    /// microphone processing, push-to-talk, video limits).
    pub fn set_settings(&self, settings: CallSettings) {
        #[cfg(feature = "media")]
        let followed = self.inner.settings();
        let previous = std::mem::replace(&mut *self.inner.settings.write(), settings.clone());
        if previous == settings {
            return;
        }
        let sounds_changed = previous.call_sounds != settings.call_sounds
            || previous.call_sound_volume != settings.call_sound_volume
            || previous.output_volume != settings.output_volume;
        if sounds_changed {
            self.inner.stop_sounds();
        }
        self.sync_push_to_talk();
        self.follow_live_preview();
        #[cfg(feature = "media")]
        media::settings_changed(&self.inner, &followed, &self.inner.settings());
    }

    /// Follows what the call's server lets this account do (GEL-84), as
    /// the server's permissions change during the call, e.g. by a role
    /// change, or the channel's "Sprechen" list does (GEL-92); the
    /// interface calls it once per frame.
    /// The channel's audio quality (GEL-158) is followed the same way. A
    /// server missing from the list for a moment changes nothing.
    pub fn follow_rights(&self) {
        let Some((server, channel)) = self.with_state(|s| s.server.zip(s.channel)) else {
            return;
        };
        if let Some(rights) = self.inner.rights_in(server, channel) {
            self.set_rights(rights);
        }
        // The server cuts a seat that loses `go_live`, and one given back
        // needs a new ticket (GEL-234).
        if self.with_state(|s| s.live_seat) == LiveSeat::Ready && !self.inner.may_go_live(server) {
            self.inner.write(|s| s.live_seat = LiveSeat::Outdated);
        }
        if let Some(quality) = self.inner.audio_quality_of(server, channel)
            && quality != self.with_state(|s| s.audio_quality)
        {
            self.inner.write(|s| s.audio_quality = quality);
            #[cfg(feature = "media")]
            media::audio_quality_changed(&self.inner);
        }
    }

    /// The call under `rights`: without `speak` it mutes, without `camera`
    /// the camera stops, without `voice_activity` push-to-talk holds. The
    /// person's own choices stay for the servers that allow more.
    fn set_rights(&self, rights: VoiceRights) {
        let before = self.with_state(|s| s.rights);
        if before == rights {
            return;
        }
        #[cfg(feature = "media")]
        let followed = self.inner.settings();
        self.inner.write(|s| {
            s.rights = rights;
            s.muted |= !rights.speak;
        });
        if !rights.speak {
            self.inner.client.set_voice_muted(true);
        }
        self.sync_push_to_talk();
        #[cfg(feature = "media")]
        media::rights_changed(&self.inner, before, rights, &followed);
    }

    /// Joins (or moves to) a voice channel: the gateway seat at once, the
    /// media connection in the background. From outside a call it starts
    /// with the settings' `join_muted`/`join_deafened`; a move keeps the
    /// call's.
    pub fn join(&self, server: Uuid, channel: Uuid) {
        self.join_as(server, channel, false, None, false, false);
    }

    /// [`Self::join`], with the microphone closed when it starts a call
    /// ("Zuschauen" from outside one, GEL-114); a move keeps the call's.
    pub fn join_muted(&self, server: Uuid, channel: Uuid) {
        self.join_as(server, channel, true, None, false, false);
    }

    /// [`Self::join`], or with `mute` [`Self::join_muted`], that takes the
    /// call from the account's other devices ("Auf dieses Gerät wechseln", GEL-304):
    /// the gateway drops their seats.
    pub fn move_here(&self, server: Uuid, channel: Uuid, mute: bool) {
        self.join_as(server, channel, mute, None, true, false);
    }

    /// "Anrufen" in a DM or group (GEL-322): joins its call and rings the
    /// others there. `take_over`: see [`Self::move_here`].
    pub fn start_call(&self, conversation: Uuid, take_over: bool) {
        self.join_as(conversation, conversation, false, None, take_over, true);
    }

    /// Joins the call of `intent` again, with its microphone choice and
    /// deafen instead of the settings' (GEL-290).
    pub fn resume(&self, intent: &logic::CallIntent) {
        self.join_as(
            intent.server_id,
            intent.channel_id,
            false,
            Some((intent.muted, intent.deafened)),
            false,
            false,
        );
    }

    /// `kept`: the microphone choice and deafen a join from outside a call
    /// starts with; `None` takes the settings'. `take_over`: see
    /// [`Self::move_here`]. `ring`: see [`Self::start_call`].
    fn join_as(
        &self,
        server: Uuid,
        channel: Uuid,
        mute: bool,
        kept: Option<(bool, bool)>,
        take_over: bool,
        ring: bool,
    ) {
        self.inner.voice_messages.release_microphone();
        #[cfg(feature = "testing")]
        {
            self.inner.joins.fetch_add(1, Ordering::AcqRel);
            *self.inner.last_join.lock() = Some((server, channel, mute));
            self.inner
                .last_join_moved_here
                .store(take_over, Ordering::Release);
            self.inner.last_join_rang.store(ring, Ordering::Release);
            if self.inner.joins_counted_only.load(Ordering::Acquire) {
                return;
            }
        }
        #[cfg(feature = "media")]
        {
            media::join(&self.inner, server, channel, mute, kept, take_over, ring);
            self.sync_push_to_talk();
        }
        #[cfg(not(feature = "media"))]
        {
            let _ = (server, channel, mute, kept, take_over, ring);
            self.inner
                .write(|s| s.status = CallStatus::Failed(texts::no_media_core().into()));
            self.inner.notify(texts::no_media_core());
        }
    }

    /// Tests: drops the media socket as a network loss would, so the call
    /// rebuilds its seat. Without a media session (interface tests) the
    /// call ends as a lost one, the state the bar then offers to rejoin.
    #[doc(hidden)]
    pub fn simulate_media_loss(&self) {
        #[cfg(feature = "media")]
        if media::simulate_media_loss(&self.inner) {
            return;
        }
        self.inner.write(|s| {
            if let (Some(server), Some(channel)) = (s.server, s.channel) {
                *s = CallState {
                    status: CallStatus::Failed(logic::LostCause::ConnectionLost.message().into()),
                    lost_call: Some(LostCall {
                        server,
                        channel,
                        cause: logic::LostCause::ConnectionLost,
                    }),
                    ..s.without_call()
                };
            }
        });
    }

    /// Asks for the microphone again after it was missing or refused
    /// (`retryMicrophone`); the call keeps going either way.
    pub fn retry_microphone(&self) {
        #[cfg(feature = "testing")]
        self.inner.retries.fetch_add(1, Ordering::AcqRel);
        #[cfg(feature = "media")]
        media::retry_microphone(&self.inner);
    }

    /// Tries the chosen noise filter again where it failed or was too slow
    /// (GEL-233): the microphone opens again with the same settings, and
    /// the core loads Strong again or gives it a clean history. Nothing
    /// without a call.
    pub fn retry_noise_filter(&self) {
        #[cfg(feature = "testing")]
        self.inner.filter_retries.fetch_add(1, Ordering::AcqRel);
        #[cfg(feature = "media")]
        media::retry_noise_filter(&self.inner);
    }

    /// Puts away the notice of a microphone that sends no sound; its words
    /// stay away until a signal comes or the device changes, the mark on
    /// the microphone until a signal comes.
    pub fn dismiss_silent_mic(&self) {
        #[cfg(feature = "media")]
        media::dismiss_silent_mic(&self.inner);
        self.inner.write(|s| s.mic_silent_dismissed = s.mic_silent);
    }

    /// Tests: a picture of `key`, as its sink delivers one.
    #[cfg(feature = "testing")]
    pub fn show_frame(&self, key: VideoKey, frame: Frame) {
        self.inner.frames.lock().insert(key, Arc::new(frame));
    }

    /// Tests: [`Self::show_frame`] that also wakes the interface, as a
    /// picture from the network does.
    #[cfg(feature = "testing")]
    pub fn deliver_frame(&self, key: VideoKey, frame: Frame) {
        self.inner.put_frame(key, &AtomicBool::new(true), frame);
    }

    /// Tests: from here on a join is counted ([`Self::join_attempts`],
    /// [`Self::last_join`]) and starts nothing: no seat, no media. For
    /// interface tests of a signed-in app. There a join starts the media
    /// engine in a build with `media`, which opens the machine's audio
    /// device and asks the server for a media seat (GEL-167). A call whose
    /// client is signed out starts none either way.
    #[cfg(feature = "testing")]
    pub fn count_joins_only(&self) {
        self.inner.joins_counted_only.store(true, Ordering::Release);
    }

    /// Tests: how often [`Self::join`] was called.
    #[cfg(feature = "testing")]
    pub fn join_attempts(&self) -> u64 {
        self.inner.joins.load(Ordering::Acquire)
    }

    /// Tests: the last join's channel, and whether it closed the microphone
    /// ([`Self::join_muted`]).
    #[cfg(feature = "testing")]
    pub fn last_join(&self) -> Option<(Uuid, Uuid, bool)> {
        *self.inner.last_join.lock()
    }

    /// Tests: whether the last join rang the others ([`Self::start_call`]).
    #[cfg(feature = "testing")]
    pub fn last_join_rang(&self) -> bool {
        self.inner.last_join_rang.load(Ordering::Acquire)
    }

    /// Tests: whether the last join took the call from the account's other
    /// devices ([`Self::move_here`]).
    #[cfg(feature = "testing")]
    pub fn last_join_moved_here(&self) -> bool {
        self.inner.last_join_moved_here.load(Ordering::Acquire)
    }

    /// Tests: what [`Self::watch`] was asked, in order.
    #[cfg(feature = "testing")]
    pub fn watch_asks(&self) -> Vec<(Uuid, bool)> {
        self.inner.watch_asks.lock().clone()
    }

    /// Tests: how often [`Self::switch_live_source`] was asked.
    #[cfg(feature = "testing")]
    pub fn source_switches(&self) -> u64 {
        self.inner.source_switches.load(Ordering::Relaxed)
    }

    /// Tests: what [`Self::preview_sound`] was asked, in order.
    #[cfg(feature = "testing")]
    pub fn previews(&self) -> Vec<Sound> {
        self.inner.previews.lock().clone()
    }

    /// Tests: how often [`Self::refresh_devices`] was called.
    #[cfg(feature = "testing")]
    pub fn device_refreshes(&self) -> u64 {
        self.inner.refreshes.load(Ordering::Acquire)
    }

    /// Tests: how often [`Self::retry_microphone`] was called.
    #[cfg(feature = "testing")]
    pub fn microphone_retries(&self) -> u64 {
        self.inner.retries.load(Ordering::Acquire)
    }

    /// Tests: how often [`Self::retry_noise_filter`] was called.
    #[cfg(feature = "testing")]
    pub fn noise_filter_retries(&self) -> u64 {
        self.inner.filter_retries.load(Ordering::Acquire)
    }

    /// The measurements of the running call, for the diagnostics tab.
    pub fn diagnostics(&self) -> diagnostics::Diagnostics {
        self.inner.diagnostics.lock().clone()
    }

    /// Has [`CallState::pictures`] read every second, once for the whole
    /// connection however many ask. Holds for a few seconds, so what shows
    /// them asks with each frame.
    pub fn watch_pictures(&self) {
        self.inner
            .picture_meter
            .lock()
            .ask(std::time::Instant::now());
    }

    #[cfg(feature = "testing")]
    pub fn pictures_watched(&self) -> bool {
        self.inner
            .picture_meter
            .lock()
            .asked(std::time::Instant::now())
    }

    /// Whether a call left anything to export.
    pub fn has_diagnostics(&self) -> bool {
        let diagnostics = self.inner.diagnostics.lock();
        !diagnostics.samples.is_empty() || !diagnostics.events.is_empty()
    }

    /// Tests: a measurement as the call would take it.
    #[cfg(feature = "testing")]
    pub fn push_sample(&self, sample: diagnostics::Sample) {
        self.inner.diagnostics.lock().push(sample);
    }

    /// What the running call said of its room's codecs and the encoders.
    #[cfg(feature = "testing")]
    pub fn set_video_caps(&self, video: diagnostics::VideoCaps) {
        self.inner.diagnostics.lock().video = Some(video);
    }

    /// The microphone test's state and meters.
    pub fn mic_test(&self) -> MicTest {
        self.inner.mic_test.lock().clone()
    }

    /// Replaces the microphone test's state, as a running test would
    /// (interface tests). It takes over from a test started before: what that
    /// one's engine still reports no longer counts.
    #[cfg(any(test, feature = "testing"))]
    pub fn set_mic_test(&self, test: MicTest) {
        self.inner.mic_test_turn.fetch_add(1, Ordering::AcqRel);
        self.inner.set_mic_test(|t| *t = test);
    }

    /// Starts the microphone test: capture and
    /// processing without a call, the meters polled until [`Self::stop_mic_test`].
    pub fn start_mic_test(&self, by: MicTestUse) {
        self.inner.voice_messages.release_microphone();
        self.inner
            .mic_test_mutes
            .store(by == MicTestUse::Dialog, Ordering::Release);
        let turn = self.inner.mic_test_turn.fetch_add(1, Ordering::AcqRel) + 1;
        self.inner.set_mic_test(|t| {
            *t = MicTest {
                phase: MicTestPhase::Pending,
                ..MicTest::default()
            }
        });
        #[cfg(feature = "media")]
        media::start_mic_test(&self.inner, turn);
        #[cfg(not(feature = "media"))]
        {
            let _ = turn;
            self.inner.set_mic_test(|t| {
                t.phase = MicTestPhase::Error(texts::mic_test_failed().into());
            });
        }
    }

    /// Records what the running test hears, raw and processed, for up to
    /// [`MAX_MIC_CLIP`]; a recording before it goes. What plays is paused,
    /// so that it is not recorded.
    pub fn record_mic_test(&self) {
        self.inner.voice_messages.player().pause_any();
        self.inner.set_mic_test(|t| {
            if t.phase == MicTestPhase::Active && !t.recording {
                t.recording = true;
                t.clips = None;
            }
        });
    }

    /// Ends the recording before its time is up: [`MicTest::clips`].
    pub fn finish_mic_recording(&self) {
        self.inner.finish_mic_recording();
    }

    /// "Aufnahmen löschen".
    pub fn delete_mic_clips(&self) {
        self.inner.set_mic_test(|t| t.clips = None);
    }

    /// Plays one of [`MicTest::clips`] on the output device of calls, from
    /// where [`Self::pause_audio`] paused it; [`Self::playback`] says where
    /// it is.
    pub fn play_mic_clip(&self, id: Uuid) {
        let Some(file) = self.inner.mic_clips.lock().get(&id).cloned() else {
            return;
        };
        let player = self.inner.voice_messages.player();
        let load = playback::Load::Audio(Box::new(move |_| Ok(file)));
        player.play(id, self.clip_output(), load);
    }

    /// Goes to `millis` of one of [`MicTest::clips`], as
    /// [`Self::seek_audio`] does.
    pub fn seek_mic_clip(&self, id: Uuid, millis: u64) {
        let Some(file) = self.inner.mic_clips.lock().get(&id).cloned() else {
            return;
        };
        let output = self.clip_output();
        let player = self.inner.voice_messages.player();
        let load = playback::Load::Audio(Box::new(move |_| Ok(file)));
        player.seek(id, millis, None, output, load);
    }

    fn clip_output(&self) -> playback::Output {
        playback::Output {
            device: self.inner.settings().output,
            call: self.inner.call_output(),
        }
    }

    /// Tests: a block of the microphone, as the running test hears it.
    #[cfg(feature = "testing")]
    pub fn hear_mic_test(&self, input: &[f32], processed: &[f32]) {
        self.inner.mic_tape.lock().add(input, processed);
    }

    /// Ends the microphone test and frees the microphone.
    pub fn stop_mic_test(&self) {
        self.inner.mic_test_turn.fetch_add(1, Ordering::AcqRel);
        #[cfg(feature = "media")]
        media::stop_mic_test(&self.inner);
        self.inner.set_mic_test(|t| *t = MicTest::default());
    }

    /// Puts away the note of a call whose connection was lost or failed.
    pub fn dismiss_lost_call(&self) {
        self.inner.write(|s| {
            if s.channel.is_none() {
                s.status = CallStatus::Idle;
                s.lost_call = None;
            }
        });
    }

    pub fn leave(&self) {
        #[cfg(feature = "testing")]
        self.inner.leaves.fetch_add(1, Ordering::AcqRel);
        #[cfg(feature = "media")]
        media::leave(&self.inner);
        self.sync_push_to_talk();
    }

    /// Mute on or off; unmuting while deafened also undeafens. Locked
    /// while a moderator mutes the account (GEL-145) and while the
    /// microphone test does (GEL-170).
    pub fn set_muted(&self, muted: bool) {
        if self.with_state(|s| s.moderator_muted || s.test_muted) {
            return;
        }
        #[cfg(feature = "testing")]
        self.inner.mute_presses.lock().push(muted);
        #[cfg(feature = "media")]
        media::set_muted(&self.inner, muted);
        #[cfg(not(feature = "media"))]
        let _ = muted;
    }

    /// Deafen also mutes; undeafening restores the mute from before.
    /// Locked while a moderator deafens the account (GEL-145).
    pub fn set_deafened(&self, deafened: bool) {
        if self.with_state(|s| s.moderator_deafened) {
            return;
        }
        #[cfg(feature = "testing")]
        self.inner.deafen_presses.lock().push(deafened);
        #[cfg(feature = "media")]
        media::set_deafened(&self.inner, deafened);
        #[cfg(not(feature = "media"))]
        let _ = deafened;
    }

    pub fn toggle_mute(&self) {
        let (muted, deafened) = self.with_state(|s| (s.muted, s.deafened));
        self.set_muted(!(muted || deafened));
    }

    /// The microphone a switch of channels starts with is closed (GEL-114):
    /// the call's own, but in the AFK channel, where it is locked, the
    /// choice that comes back on leaving (GEL-198).
    pub fn start_muted(&self) -> bool {
        let in_afk = self.inner.in_afk_channel();
        self.with_state(|s| {
            if in_afk {
                s.pre_deafen_muted || s.deafened
            } else {
                s.mic_closed()
            }
        })
    }

    /// Turns [`Self::start_muted`] around.
    pub fn toggle_start_mute(&self) {
        if !self.inner.in_afk_channel() {
            return self.toggle_mute();
        }
        let muted = !self.start_muted();
        if self.with_state(|s| s.deafened) {
            self.set_deafened(false);
        }
        self.inner.write(|s| s.pre_deafen_muted = muted);
    }

    pub fn toggle_deafen(&self) {
        let deafened = self.with_state(|s| s.deafened);
        self.set_deafened(!deafened);
    }

    /// Camera on or off; on only where the server allows it (GEL-84).
    pub fn set_camera(&self, on: bool) {
        if on && !self.with_state(|s| s.rights.camera) {
            return;
        }
        #[cfg(feature = "testing")]
        self.inner.camera_presses.lock().push(on);
        #[cfg(feature = "media")]
        media::set_camera(&self.inner, on);
        #[cfg(not(feature = "media"))]
        let _ = on;
    }

    /// Tests: what [`Self::set_camera`] was asked for.
    #[cfg(feature = "testing")]
    pub fn camera_presses(&self) -> Vec<bool> {
        self.inner.camera_presses.lock().clone()
    }

    /// Tests: what [`Self::set_muted`] was asked for past its locks.
    #[cfg(feature = "testing")]
    pub fn mute_presses(&self) -> Vec<bool> {
        self.inner.mute_presses.lock().clone()
    }

    /// Tests: what [`Self::set_deafened`] was asked for past its lock.
    #[cfg(feature = "testing")]
    pub fn deafen_presses(&self) -> Vec<bool> {
        self.inner.deafen_presses.lock().clone()
    }

    /// Tests: how often [`Self::leave`] was called.
    #[cfg(feature = "testing")]
    pub fn leaves(&self) -> u64 {
        self.inner.leaves.load(Ordering::Acquire)
    }

    /// Why the chosen background effect last ended here (GEL-184), until it
    /// has kept up for a while.
    pub fn background_problem(&self) -> Option<BackgroundProblem> {
        let chosen = self.inner.settings.read().camera_background.clone();
        let last = self.inner.background_problem.lock();
        last.as_ref()
            .filter(|(effect, _)| *effect == chosen)
            .map(|(_, problem)| *problem)
    }

    /// Told once after the background effect took the camera off air: it
    /// goes off rather than show the room.
    pub fn take_camera_off_for_background(&self) -> Option<BackgroundProblem> {
        self.inner.camera_off_for.lock().take()
    }

    /// Tests: the background effect ended, on air or in the preview.
    #[cfg(feature = "testing")]
    pub fn end_background(&self, problem: BackgroundProblem, on_air: bool) {
        let effect = self.inner.settings.read().camera_background.clone();
        *self.inner.background_problem.lock() = Some((effect, problem));
        if on_air {
            *self.inner.camera_off_for.lock() = Some(problem);
        }
    }

    /// Where the own camera's preview stands.
    pub fn camera_preview(&self) -> CameraPreview {
        self.inner.camera_preview.lock().clone()
    }

    /// Opens the chosen camera for this client alone, or lets it go
    /// (GEL-170): no call needed, and nothing of it reaches the server. It
    /// follows the chosen camera and quality; [`Self::set_camera`] takes
    /// the running capture over.
    pub fn preview_camera(&self, on: bool) {
        if on == (self.camera_preview() != CameraPreview::Off) {
            return;
        }
        self.start_camera_preview(on);
    }

    /// Tries the preview again after it failed.
    pub fn retry_camera_preview(&self) {
        if matches!(self.camera_preview(), CameraPreview::Failed(_)) {
            self.start_camera_preview(true);
        }
    }

    fn start_camera_preview(&self, on: bool) {
        // Interface tests say themselves how the camera opened, and start
        // no engine; the live tests run the test pattern.
        #[cfg(feature = "media")]
        if cfg!(not(feature = "testing")) || fake_media() {
            return media::preview_camera(&self.inner, on);
        }
        self.inner.set_camera_preview(match on {
            true if cfg!(feature = "testing") => CameraPreview::Starting,
            true => CameraPreview::Failed(texts::no_media_core().into()),
            false => CameraPreview::Off,
        });
    }

    /// Tests: how opening the previewed camera went.
    #[cfg(feature = "testing")]
    pub fn set_camera_preview(&self, preview: CameraPreview) {
        self.inner.set_camera_preview(preview);
    }

    /// Asks for the screen with the system's picker (ScreenCast portal on
    /// Linux, WGC on Windows) and goes live; on a seat without the right no
    /// picker opens (GEL-234).
    pub fn start_live(&self, with_audio: bool) {
        if self.with_state(|s| s.live_seat) != LiveSeat::Ready {
            return;
        }
        #[cfg(feature = "testing")]
        self.inner.live_starts.fetch_add(1, Ordering::AcqRel);
        #[cfg(feature = "media")]
        media::start_live(&self.inner, with_audio);
        #[cfg(not(feature = "media"))]
        let _ = with_audio;
    }

    /// Tests: how often [`Self::start_live`] asked for the screen.
    #[cfg(feature = "testing")]
    pub fn live_starts(&self) -> u64 {
        self.inner.live_starts.load(Ordering::Acquire)
    }

    /// "Neu beitreten" in the Live menu (GEL-234): the same call on a new
    /// seat, whose ticket lets this account go live. Mute, deafen and the
    /// watched Lives stay.
    pub fn renew_live_seat(&self) {
        if self.with_state(|s| s.channel.is_none() || s.live_seat != LiveSeat::Outdated) {
            return;
        }
        self.inner.write(|s| s.live_seat = LiveSeat::Renewing);
        #[cfg(feature = "media")]
        media::renew_seat(&self.inner);
    }

    /// Tests: how often [`Self::stop_live`] was called.
    #[cfg(feature = "testing")]
    pub fn live_stops(&self) -> u64 {
        self.inner.live_stops.load(Ordering::Acquire)
    }

    /// Opens the picker for another source in the running Live, which goes
    /// on with the one it has until then.
    pub fn switch_live_source(&self) {
        #[cfg(feature = "testing")]
        self.inner.source_switches.fetch_add(1, Ordering::Relaxed);
        #[cfg(feature = "media")]
        media::switch_live_source(&self.inner);
    }

    /// "Ton von" in the Live menu: the running Live, or else the next one of
    /// this call, sends the sound of `app` ("" every application but this),
    /// whatever window it shows. The interface saves the choice as well.
    pub fn choose_live_app(&self, app: &str) {
        self.inner
            .write(|s| s.live_app = LiveApp::Chosen(app.to_owned()));
        #[cfg(feature = "media")]
        media::live_app_chosen(&self.inner);
    }

    pub fn stop_live(&self) {
        #[cfg(feature = "testing")]
        self.inner.live_stops.fetch_add(1, Ordering::AcqRel);
        #[cfg(feature = "media")]
        media::stop_live(&self.inner);
    }

    /// Watches someone's Live in this call (`w`), or stops.
    pub fn watch(&self, user: Uuid, on: bool) {
        #[cfg(feature = "testing")]
        self.inner.watch_asks.lock().push((user, on));
        #[cfg(feature = "media")]
        media::watch(&self.inner, user, on);
        #[cfg(not(feature = "media"))]
        let _ = (user, on);
    }

    /// Puts the hint on `owner`'s Live away until that Live ends (GEL-226).
    pub fn close_live_hint(&self, owner: Uuid, hint: live_causes::LiveHint) {
        self.inner.write(|s| s.live_causes.close(owner, hint));
    }

    /// How this client wants someone's Live (`viewMode`, GEL-32): sharp,
    /// smooth, or as its owner set it (`None`). Holds for this call.
    pub fn set_view_mode(&self, user: Uuid, sharp: Option<bool>) {
        #[cfg(feature = "media")]
        media::view_mode(&self.inner, user, sharp);
        #[cfg(not(feature = "media"))]
        let _ = (user, sharp);
    }

    /// A person's playback volume here, 1.0 = 100 %, up to 4.0.
    pub fn set_volume(&self, user: Uuid, volume: f32) {
        {
            let mut volumes = self.inner.volumes.lock();
            let entry = volumes.entry(user).or_default();
            entry.volume = logic::clamp_playback_volume(f64::from(volume));
        }
        self.volumes_changed();
    }

    /// Mutes a person for this client only.
    pub fn set_user_muted(&self, user: Uuid, muted: bool) {
        self.inner.volumes.lock().entry(user).or_default().muted = muted;
        self.volumes_changed();
    }

    /// The volume the media core plays `user`'s voice at (1.0 = 100 %, 0
    /// when muted for me or deafened), once their voice is received here:
    /// where [`Self::set_volume`] and [`Self::set_user_muted`] arrive.
    pub fn voice_volume(&self, user: Uuid) -> Option<f64> {
        #[cfg(feature = "media")]
        return media::voice_volume(&self.inner, user);
        #[cfg(not(feature = "media"))]
        {
            let _ = user;
            None
        }
    }

    /// Every person's level, to keep across starts.
    pub fn volumes(&self) -> HashMap<Uuid, UserVolume> {
        self.inner.volumes.lock().clone()
    }

    /// Levels kept from before (no effect on people not in the call yet).
    pub fn set_volumes(&self, volumes: HashMap<Uuid, UserVolume>) {
        *self.inner.volumes.lock() = volumes;
        self.volumes_changed();
    }

    /// The level of each streamer's Live on this client (GEL-215), on top
    /// of [`CallSettings::stream_volume`], also for Lives not watched yet.
    pub fn set_live_levels(&self, levels: HashMap<Uuid, LiveLevel>) {
        *self.inner.live_levels.lock() = levels;
        #[cfg(feature = "media")]
        media::apply_volumes(&self.inner);
    }

    pub fn live_levels(&self) -> HashMap<Uuid, LiveLevel> {
        self.inner.live_levels.lock().clone()
    }

    /// Where the open stage shows the call's `others`, from -0.6 (left) to
    /// 0.6 (right); who is not in `places` plays from the centre, and so
    /// does a single other person. The stage says it in every frame. While
    /// it is closed everyone keeps the last place (web voicePlaces.ts).
    pub fn place_voices(&self, others: &[Uuid], places: &HashMap<Uuid, f64>) {
        #[cfg(feature = "media")]
        if media::awaiting_join(&self.inner) {
            // The room is said again: who is in it shows only after that.
            return;
        }
        self.inner.place_voices(others, places);
    }

    /// The voices that do not play from the centre while
    /// [`CallSettings::spatial_audio`] is on.
    pub fn voice_places(&self) -> HashMap<Uuid, f64> {
        self.inner.places.lock().clone()
    }

    fn volumes_changed(&self) {
        #[cfg(feature = "media")]
        {
            media::apply_volumes(&self.inner);
            media::follow_hidden_cameras(&self.inner);
        }
        let volumes = self.inner.volumes.lock().clone();
        self.inner.write(|s| {
            for p in &mut s.participants {
                let v = volumes.get(&p.user).copied().unwrap_or_default();
                p.volume = v.volume as f32;
                p.locally_muted = v.muted;
                p.camera_hidden = v.camera_hidden;
            }
        });
    }

    pub fn set_input(&self, device: Option<String>) {
        let mut settings = self.settings();
        settings.input = device.unwrap_or_default();
        self.set_settings(settings);
    }

    pub fn set_output(&self, device: Option<String>) {
        let mut settings = self.settings();
        settings.output = device.unwrap_or_default();
        self.set_settings(settings);
    }

    pub fn set_camera_device(&self, device: Option<String>) {
        let mut settings = self.settings();
        settings.camera = device.unwrap_or_default();
        self.set_settings(settings);
    }

    /// Lists microphones, speakers and cameras again into
    /// [`CallState::devices`].
    pub fn refresh_devices(&self) {
        // Interface tests draw the lists they set, and start no engine.
        #[cfg(feature = "testing")]
        self.inner.refreshes.fetch_add(1, Ordering::AcqRel);
        #[cfg(all(feature = "media", not(feature = "testing")))]
        media::refresh_devices(&self.inner);
    }

    /// Push-to-talk key down or up (window keys or a global hook).
    pub fn push_to_talk(&self, pressed: bool) {
        let now = Instant::now();
        let (changed, turned, pending) = {
            let mut gate = self.inner.gate.lock();
            let held = gate.held();
            let changed = gate.set_held(pressed, now);
            (changed, gate.held() != held, gate.pending())
        };
        if changed {
            self.gate_changed();
        }
        // After the gate, which it must not hold up; a release sounds as
        // the key comes up. Only where the key opens or closes a microphone.
        if turned && self.with_state(|s| s.mic == MicStatus::Live && !s.mic_closed()) {
            let sound = if pressed { Sound::PttOn } else { Sound::PttOff };
            self.inner.play(sound, None);
        }
        if let Some(at) = pending {
            let call = Arc::downgrade(&self.inner);
            self.inner.runtime().spawn(async move {
                tokio::time::sleep_until(at.into()).await;
                if let Some(inner) = call.upgrade() {
                    let closed = inner.gate.lock().tick(Instant::now());
                    if closed {
                        Self { inner }.gate_changed();
                    }
                }
            });
        }
    }

    /// Whether the push-to-talk key is held down right now.
    pub fn push_to_talk_held(&self) -> bool {
        self.inner.gate.lock().held()
    }

    fn sync_push_to_talk(&self) {
        let settings = self.inner.settings();
        let joined = self.with_state(|s| s.channel.is_some());
        let delay = (joined && settings.push_to_talk).then(|| {
            Duration::from_millis(settings.ptt_release_delay_ms.min(ptt::RELEASE_DELAY_MAX_MS))
        });
        let changed = self.inner.gate.lock().configure(delay);
        if changed {
            self.gate_changed();
        }
    }

    fn gate_changed(&self) {
        let open = self.inner.gate_open();
        self.inner.write(|s| s.push_to_talk_open = open);
        #[cfg(feature = "media")]
        media::apply_local_audio(&self.inner);
    }

    /// The sound of a notice: a message, or a Live that starts elsewhere.
    /// No group holds it back, as those are for the call's own events.
    pub fn play_sound(&self, sound: Sound) {
        let settings = self.settings();
        let enabled = if sound == Sound::Message {
            settings.message_sound
        } else {
            settings.call_sounds
        };
        self.play_ungrouped(sound, enabled, &settings);
    }

    /// The settings' play button: heard whatever the switches and deafen
    /// say, at the set volume.
    pub fn preview_sound(&self, sound: Sound) {
        #[cfg(feature = "testing")]
        self.inner.previews.lock().push(sound);
        self.play_ungrouped(sound, true, &self.settings());
    }

    fn play_ungrouped(&self, sound: Sound, enabled: bool, settings: &CallSettings) {
        let sounds = sounds::SoundSettings {
            enabled,
            groups: SoundGroups::default(),
            ..settings.sounds()
        };
        self.inner.player.play(
            synth::Cue::of(sound),
            Some(false),
            sounds,
            &settings.output,
            self.inner.call_output(),
        );
    }

    /// The last measured sound level per person in the call, 0..1 RMS
    /// (own microphone after processing, others as they play out); for
    /// meters and diagnostics. `speaking` in the state is what tiles show.
    pub fn levels(&self) -> HashMap<Uuid, f32> {
        self.inner.levels.lock().clone()
    }

    /// The same for the sound of each watched Live, by who sends it.
    pub fn live_sound_levels(&self) -> HashMap<Uuid, f32> {
        self.inner.live_sound_levels.lock().clone()
    }

    /// Replaces the measured levels, of voices and of Lives (interface tests).
    #[cfg(feature = "testing")]
    pub fn set_levels(&self, voices: HashMap<Uuid, f32>, lives: HashMap<Uuid, f32>) {
        self.inner.set_levels(voices, lives);
    }

    /// The newest picture of `key`, if any arrived.
    pub fn frame(&self, key: VideoKey) -> Option<Arc<Frame>> {
        self.inner.frames.lock().get(&key).cloned()
    }

    /// The size and rate a tile shows `key` at, so the core scales and
    /// drops frames before they reach Rust. Physical pixels; 0 = no limit.
    pub fn request_video(&self, key: VideoKey, width: u32, height: u32, fps: u32) {
        let request = VideoRequest { width, height, fps };
        self.inner.released.lock().remove(&key);
        let previous = self.inner.requests.lock().insert(key, request);
        #[cfg(feature = "media")]
        if previous != Some(request) {
            media::apply_request(&self.inner, key, request);
        }
        #[cfg(not(feature = "media"))]
        let _ = previous;
    }

    /// No tile shows `key` any more: its size is forgotten, so the next
    /// tile's [`Self::request_video`] reaches the core even at that size,
    /// and until then its frames are neither scaled nor copied nor repaint.
    /// [`Self::frame`] keeps the last one.
    pub fn release_video(&self, key: VideoKey) {
        let had = self.inner.requests.lock().remove(&key).is_some();
        self.inner.released.lock().insert(key);
        #[cfg(feature = "media")]
        if had {
            media::apply_request(&self.inner, key, media::RELEASED);
        }
        #[cfg(not(feature = "media"))]
        let _ = had;
    }

    /// What a tile asked for `key`: width, height and rate.
    pub fn video_request(&self, key: VideoKey) -> Option<(u32, u32, u32)> {
        self.inner
            .requests
            .lock()
            .get(&key)
            .map(|r| (r.width, r.height, r.fps))
    }

    fn on_gateway(&self, event: &GatewayEvent) {
        match event {
            GatewayEvent::Frame(ServerFrame::VoiceMoved { .. }) => return self.moved_away(),
            GatewayEvent::Frame(ServerFrame::VoiceRemoved { s, c, to, .. }) => {
                return self.removed(*s, *c, *to);
            }
            GatewayEvent::Frame(ServerFrame::Sig(sig)) => self.follow_moderation(sig),
            _ => {}
        }
        #[cfg(feature = "media")]
        media::on_gateway(&self.inner, event);
    }

    fn follow_live_preview(&self) {
        let on = self.inner.settings.read().live_preview;
        self.inner.live_preview.follow(on);
    }

    /// A moderator took the call's seat (`vr`, GEL-145), or the server moved
    /// an idle member to its AFK channel (GEL-198): the call ends
    /// here without a leave, as a move to another device ends it; with
    /// `to` it joins there at once, as a switch of channels keeps the
    /// microphone and headset. The client lets the seat go and says why.
    fn removed(&self, server: Uuid, channel: Uuid, to: Option<Uuid>) {
        if self.with_state(|s| (s.server, s.channel)) != (Some(server), Some(channel)) {
            return;
        }
        match to {
            Some(to) => self.join(server, to),
            None => self.moved_away(),
        }
    }

    /// The account's own mute and deafen by a moderator in the call's
    /// server (GEL-145), from their events, the own join and a snapshot.
    fn follow_moderation(&self, sig: &SigFrame) {
        let Some(me) = self.inner.client.with_state(|s| s.me().map(|u| u.id)) else {
            return;
        };
        let (server, channel, muted, deafened) =
            self.with_state(|s| (s.server, s.channel, s.moderator_muted, s.moderator_deafened));
        if channel.is_none() || server != Some(sig.s) {
            return;
        }
        let next = match sig.t {
            SigKind::Sm if sig.u == Some(me) => (sig.on == Some(true), deafened),
            SigKind::Sd if sig.u == Some(me) => (muted, sig.on == Some(true)),
            SigKind::J if sig.u == Some(me) => (sig.sm, sig.sd),
            SigKind::R => match sig.snap.iter().flatten().find(|e| e.u == me) {
                Some(seat) => (seat.sm, seat.sd),
                None => return,
            },
            _ => return,
        };
        self.set_moderation(next);
    }

    fn set_moderation(&self, (muted, deafened): (bool, bool)) {
        let before = self.with_state(|s| (s.moderator_muted, s.moderator_deafened));
        if before == (muted, deafened) {
            return;
        }
        self.inner.write(|s| {
            s.moderator_muted = muted;
            s.moderator_deafened = deafened;
        });
        #[cfg(feature = "media")]
        media::moderation_changed(&self.inner, before, (muted, deafened));
    }

    /// The account took its call to another device (`vm`, GEL-304): the
    /// call ends here as "Verlassen" ends it, without leaving the seat the
    /// gateway dropped already. The client lets the seat go and says why.
    fn moved_away(&self) {
        #[cfg(feature = "media")]
        media::end(&self.inner, false);
        self.inner.write(|s| {
            if s.channel.is_some() {
                *s = s.without_call();
            }
        });
        self.sync_push_to_talk();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_keys_differ_per_kind() {
        let user = Uuid::new_v4();
        assert_ne!(VideoKey::camera(user), VideoKey::live(user));
    }

    #[cfg(not(feature = "media"))]
    #[test]
    fn without_the_core_a_call_says_why() {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        call.join(Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(
            call.state().status,
            CallStatus::Failed(texts::no_media_core().into())
        );
        assert_eq!(call.take_notices(), vec![texts::no_media_core().to_owned()]);
    }

    /// The last hold let go of on a frame's thread drops the call
    /// elsewhere, so its teardown cannot wait for that thread.
    #[test]
    fn the_last_hold_on_a_delivery_thread_drops_elsewhere() {
        struct Noted(std::sync::mpsc::Sender<std::thread::ThreadId>);
        impl Drop for Noted {
            fn drop(&mut self) {
                let _ = self.0.send(std::thread::current().id());
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let held = Arc::new(Noted(tx));
        let weak = Arc::downgrade(&held);
        let delivery = std::thread::spawn(move || {
            // The sink's upgrade, then the app's own hold goes meanwhile.
            let during = weak.upgrade().expect("alive");
            drop(held);
            release_elsewhere(during);
            std::thread::current().id()
        })
        .join()
        .unwrap();
        let dropped_on = rx.recv_timeout(Duration::from_secs(5)).expect("dropped");
        assert_ne!(dropped_on, delivery);
        // Not the last hold: nothing is dropped.
        let (tx, rx) = std::sync::mpsc::channel();
        let held = Arc::new(Noted(tx));
        release_elsewhere(held.clone());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_tile_that_went_lets_its_size_be_asked_again() {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        let key = VideoKey::camera(Uuid::new_v4());
        call.request_video(key, 640, 360, 30);
        assert_eq!(call.video_request(key), Some((640, 360, 30)));
        call.release_video(key);
        assert_eq!(call.video_request(key), None);
        call.request_video(key, 640, 360, 30);
        assert_eq!(call.video_request(key), Some((640, 360, 30)));
    }

    /// Cues, the settings' test sound and the message sound included, go
    /// to the output device chosen for calls (GEL-117).
    #[test]
    fn sounds_play_on_the_output_device_of_calls() {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        call.preview_sound(Sound::JoinSelf);
        call.set_output(Some("USB Headset".into()));
        call.preview_sound(Sound::JoinSelf);
        call.play_sound(Sound::Message);
        call.inner.play(Sound::JoinOther, None);
        assert_eq!(
            call.inner.player.played_on(),
            ["", "USB Headset", "USB Headset", "USB Headset"]
        );
        call.inner.stop_sounds();
    }

    /// GEL-175: a preview is heard with everything switched off and while
    /// deafened, but not at volume 0; a notice hangs on no group.
    #[test]
    fn a_preview_sounds_whatever_the_switches_say() {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        let mut settings = call.settings();
        for group in SoundGroup::ALL {
            settings.call_sound_groups.set(group, false);
        }
        call.set_settings(settings.clone());
        call.inner.play(Sound::LiveStart, None);
        assert_eq!(call.inner.player.played(), []);
        call.play_sound(Sound::LiveStart);
        assert_eq!(call.inner.player.played(), [synth::Cue::LiveStart]);

        settings.call_sounds = false;
        call.set_settings(settings.clone());
        call.inner.set_sounds_deafened(true);
        call.play_sound(Sound::LiveStart);
        call.preview_sound(Sound::ViewerJoin);
        assert_eq!(
            call.inner.player.played(),
            [synth::Cue::LiveStart, synth::Cue::ViewerJoin]
        );

        settings.call_sound_volume = 0.0;
        call.set_settings(settings);
        call.preview_sound(Sound::ViewerJoin);
        assert_eq!(call.inner.player.played().len(), 2);
        call.inner.stop_sounds();
    }

    /// GEL-175: one sound per press and release, the release's at once, and
    /// none without a call or a microphone that the key opens.
    #[test]
    fn push_to_talk_sounds_where_it_opens_the_microphone() {
        use synth::Cue::{PttOff, PttOn};
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        let mut settings = call.settings();
        settings.push_to_talk = true;
        settings.ptt_release_delay_ms = 1000;
        call.set_settings(settings);
        let press = || {
            for pressed in [true, true, false, false] {
                call.push_to_talk(pressed);
            }
        };
        press();
        assert_eq!(call.inner.player.played(), [], "no call");

        call.inner.write(|s| s.channel = Some(Uuid::new_v4()));
        call.sync_push_to_talk();
        press();
        assert!(call.inner.gate_open(), "the delay still runs");
        assert_eq!(call.inner.player.played(), [PttOn, PttOff]);

        let closed: [fn(&mut CallState); 5] = [
            |s| s.muted = true,
            |s| s.deafened = true,
            |s| s.moderator_muted = true,
            |s| s.test_muted = true,
            |s| s.mic = MicStatus::Unavailable,
        ];
        for close in closed {
            let before = call.state();
            call.inner.write(close);
            press();
            call.inner.write(|s| *s = before);
        }
        assert_eq!(call.inner.player.played(), [PttOn, PttOff]);
        call.inner.stop_sounds();
    }

    /// GEL-304: a move to another device ends the call in any state, with
    /// nothing left to rejoin; outside a call it changes nothing.
    #[test]
    fn a_move_to_another_device_ends_the_call() {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        let moved = GatewayEvent::Frame(ServerFrame::VoiceMoved {
            s: Uuid::new_v4(),
            c: Uuid::new_v4(),
        });
        for status in [
            CallStatus::Connecting,
            CallStatus::Connected,
            CallStatus::Reconnecting,
        ] {
            call.inner.write(|s| {
                *s = CallState {
                    status,
                    server: Some(Uuid::new_v4()),
                    channel: Some(Uuid::new_v4()),
                    muted: true,
                    push_to_talk_open: true,
                    ..CallState::default()
                }
            });
            call.on_gateway(&moved);
            assert_eq!(
                call.state(),
                CallState {
                    push_to_talk_open: true,
                    ..CallState::default()
                }
            );
        }
        let lost = CallState {
            status: CallStatus::Failed("weg".into()),
            push_to_talk_open: true,
            ..CallState::default()
        };
        call.inner.write(|s| *s = lost.clone());
        call.on_gateway(&moved);
        assert_eq!(call.state(), lost);
    }

    /// GEL-145: a moderator's disconnect ends the call in its room as a
    /// move to another device does; one for another room changes nothing.
    #[test]
    fn a_moderators_disconnect_ends_the_call_in_its_room() {
        let call = in_a_call(CallSettings::default());
        let running = call.state();
        let (server, sofa) = (running.server.unwrap(), running.channel.unwrap());
        let removed = |c| {
            GatewayEvent::Frame(ServerFrame::VoiceRemoved {
                s: server,
                c,
                to: None,
                r: None,
            })
        };
        call.on_gateway(&removed(Uuid::from_u128(9)));
        assert_eq!(call.state(), running);
        call.on_gateway(&removed(sofa));
        assert_eq!(
            call.state(),
            CallState {
                push_to_talk_open: true,
                ..CallState::default()
            }
        );
    }

    /// GEL-145: muted by a moderator the microphone is closed whatever the
    /// person chose, and their choice holds again once it is lifted;
    /// deafened by one, nobody is heard. A call ends with neither.
    #[test]
    fn a_moderators_mute_closes_the_microphone_over_the_own_choice() {
        let call = in_a_call(CallSettings::default());
        call.set_moderation((true, false));
        let state = call.state();
        assert!(state.mic_closed() && state.moderator_muted);
        assert!(!state.muted, "the own choice stays open underneath");
        assert!(!state.headset_closed());
        call.set_moderation((false, false));
        assert!(!call.state().mic_closed(), "back to the own choice");
        // Closed by the person, it stays closed after the lift.
        call.inner.write(|s| s.muted = true);
        call.set_moderation((true, true));
        assert!(call.state().headset_closed());
        call.set_moderation((false, false));
        let state = call.state();
        assert!(state.mic_closed() && state.muted && !state.headset_closed());
        call.set_moderation((true, true));
        call.moved_away();
        let state = call.state();
        assert!(!state.moderator_muted && !state.moderator_deafened);
    }

    /// A call in Sofa, unmuted, with the person's own settings.
    fn in_a_call(settings: CallSettings) -> Call {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        call.set_settings(settings);
        call.inner.write(|s| {
            *s = CallState {
                status: CallStatus::Connected,
                server: Some(Uuid::from_u128(1)),
                channel: Some(Uuid::from_u128(2)),
                push_to_talk_open: true,
                ..CallState::default()
            }
        });
        call.sync_push_to_talk();
        call
    }

    /// GEL-170: "Mikrofon testen" closes the call's microphone while it
    /// runs, however it ends; the own choice stays underneath, also across
    /// a join, and a moderator's mute outlasts it. The sensitivity's meter
    /// mutes nothing.
    #[test]
    fn a_microphone_test_mutes_the_call_while_it_runs() {
        let call = in_a_call(CallSettings::default());
        let phase = |phase| call.inner.set_mic_test(|t| t.phase = phase);
        let start = |by: MicTestUse| {
            call.inner
                .mic_test_mutes
                .store(by == MicTestUse::Dialog, Ordering::Release);
            phase(MicTestPhase::Pending);
        };
        for end in [MicTestPhase::Idle, MicTestPhase::Error("weg".into())] {
            start(MicTestUse::Dialog);
            assert!(call.state().mic_closed(), "from the start on");
            phase(MicTestPhase::Active);
            let state = call.state();
            assert!(state.mic_closed() && state.test_muted && !state.muted);
            phase(end);
            assert!(!call.state().mic_closed(), "back to the own choice");
        }

        start(MicTestUse::LevelCheck);
        assert!(!call.state().mic_closed());
        phase(MicTestPhase::Idle);

        start(MicTestUse::Dialog);
        call.set_moderation((true, false));
        phase(MicTestPhase::Idle);
        let state = call.state();
        assert!(state.mic_closed() && state.moderator_muted && !state.test_muted);
        call.set_moderation((false, false));

        start(MicTestUse::Dialog);
        call.moved_away();
        assert!(call.state().test_muted, "for a call joined meanwhile");
        call.stop_mic_test();
        assert!(!call.state().mic_closed());
    }

    /// GEL-675: the engine answers a start late. By then the test may have
    /// been replaced or stopped, and the answer changes neither.
    #[test]
    fn a_late_answer_to_a_microphone_tests_start_changes_nothing() {
        let call = in_a_call(CallSettings::default());
        call.inner.mic_test_mutes.store(true, Ordering::Release);
        let answer = |turn, phase| call.inner.set_mic_test_of(turn, |t| t.phase = phase);

        let replaced = call.inner.mic_test_turn();
        answer(replaced, MicTestPhase::Pending);
        assert!(call.state().test_muted, "in time, it counts");
        call.set_mic_test(MicTest {
            phase: MicTestPhase::Active,
            ..MicTest::default()
        });
        answer(replaced, MicTestPhase::Error("weg".into()));
        assert_eq!(call.mic_test().phase, MicTestPhase::Active);
        assert!(call.state().test_muted);

        let stopped = call.inner.mic_test_turn();
        call.stop_mic_test();
        answer(stopped, MicTestPhase::Active);
        assert_eq!(call.mic_test().phase, MicTestPhase::Idle);
        assert!(!call.state().test_muted, "nobody stays muted");
    }

    /// GEL-170: the recording is there to play while the test runs, and
    /// goes with it, with a new one, or when deleted.
    #[test]
    fn a_microphone_tests_recording_goes_with_the_test() {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        let hear = || call.inner.mic_tape.lock().add(&[0.5; 480], &[0.1; 480]);
        let files = || call.inner.mic_clips.lock().len();
        call.record_mic_test();
        assert!(!call.mic_test().recording, "nothing to record");
        let record = || {
            call.inner.set_mic_test(|t| t.phase = MicTestPhase::Active);
            call.record_mic_test();
            hear();
            call.finish_mic_recording();
            call.mic_test().clips.expect("two clips")
        };
        let first = record();
        assert_eq!(files(), 2);
        let second = record();
        assert_ne!(first, second);
        assert_eq!(files(), 2, "only the last one is kept");
        call.delete_mic_clips();
        assert_eq!((call.mic_test().clips, files()), (None, 0));
        record();
        call.stop_mic_test();
        assert_eq!((call.mic_test(), files()), (MicTest::default(), 0));
        hear();
        call.finish_mic_recording();
        assert_eq!(call.mic_test().clips, None, "nothing records after it");
    }

    /// GEL-84: a server without `voice_activity` holds the call to
    /// push-to-talk, the key up closes the microphone; the person's choice
    /// stays and holds again once the server allows it.
    #[test]
    fn without_voice_activity_push_to_talk_holds() {
        let call = in_a_call(CallSettings {
            ptt_release_delay_ms: 0,
            ..CallSettings::default()
        });
        assert!(call.state().push_to_talk_open, "voice activity");
        call.set_rights(VoiceRights {
            voice_activity: false,
            ..VoiceRights::ALL
        });
        assert!(!call.state().push_to_talk_open, "the key is up");
        assert!(call.inner.settings().push_to_talk);
        assert!(!call.settings().push_to_talk, "the choice stays");
        call.push_to_talk(true);
        assert!(call.state().push_to_talk_open, "the key holds it open");
        call.push_to_talk(false);
        call.set_rights(VoiceRights::ALL);
        assert!(call.state().push_to_talk_open, "voice activity again");
    }

    /// GEL-84: without `speak` the call mutes; the mute choice stays for
    /// the next server that lets one speak.
    #[test]
    fn without_speak_the_call_mutes() {
        let call = in_a_call(CallSettings::default());
        call.set_rights(VoiceRights {
            speak: false,
            ..VoiceRights::ALL
        });
        let state = call.state();
        assert!(state.muted);
        assert!(!state.pre_deafen_muted, "the choice stays");
        // Given back, the microphone stays closed until the person opens it.
        call.set_rights(VoiceRights::ALL);
        assert!(call.state().muted);
        // Outside a call nothing is held back.
        call.inner.write(|s| *s = CallState::default());
        assert_eq!(call.state().rights, VoiceRights::ALL);
    }

    #[test]
    fn push_to_talk_gates_only_in_a_call() {
        let call = Call::new(Client::new("http://127.0.0.1:9").unwrap());
        call.set_settings(CallSettings {
            push_to_talk: true,
            ptt_release_delay_ms: 0,
            ..CallSettings::default()
        });
        assert!(call.state().push_to_talk_open, "no call, no gate");
    }
}
