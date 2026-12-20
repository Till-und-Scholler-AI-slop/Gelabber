//! Plays the chat's audio attachments (GEL-309) and videos (GEL-271): one
//! at a time, on the output device chosen for calls, each from where it was
//! paused. An audio file stays in memory while it is the current one; its
//! samples are decoded as the speakers take them. A video plays from its
//! file in the media cache, its pictures following its sound
//! ([`crate::pictures`]).

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, OnceLock, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use uuid::Uuid;

use crate::Frame;
use crate::audio_file::{self, AudioFile, MakeOpus};
use crate::call_output::{self, CallOutput, InCall};
use crate::pictures::{self, VideoDecoders};
use crate::video::{Unplayable, VideoPhase, VideoPlayback};
use crate::video_file::{OpenError, VideoTrack};

/// A jump waits this long for another one, so a held arrow key does not
/// start the sound at every step.
const SETTLE: Duration = Duration::from_millis(80);
/// The clock of a video without sound: silence, mono.
const SILENT_RATE: u32 = 8_000;
/// Silence comes in blocks of 20 ms.
const SILENT_BLOCK: u64 = 20;
/// The videos that keep the picture they stand at; others show their
/// poster again.
const PICTURES_KEPT: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackPhase {
    /// The file is being downloaded.
    Loading,
    Playing,
    Paused,
}

/// Where a file that was begun stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Playback {
    pub phase: PlaybackPhase,
    pub millis: u64,
    /// `None` until the file is loaded.
    pub length: Option<u64>,
}

/// How far a stream has sounded, in the time of its file. Whoever waits
/// for it to move ([`Self::wait`]) is woken by the speakers.
pub struct Progress {
    /// Samples per second and channel of the file; the stream may play
    /// them faster or slower ([`Self::set_speed`]).
    rate: AtomicU64,
    frames: AtomicU64,
    /// Those that sounded elsewhere before ([`Self::go_on_from`]).
    before: AtomicU64,
    /// With a clock, `frames` are those handed over, which sound in real
    /// time from then on; without, those that sounded.
    clock: OnceLock<Instant>,
    /// File time per real time, in thousandths.
    speed: AtomicU64,
    wakes: Mutex<Wakes>,
    woken: Condvar,
}

#[derive(Default)]
struct Wakes {
    count: u64,
    ended: bool,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            rate: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            before: AtomicU64::new(0),
            clock: OnceLock::new(),
            speed: AtomicU64::new(1000),
            wakes: Mutex::default(),
            woken: Condvar::new(),
        }
    }
}

impl Progress {
    pub(crate) fn set(&self, frames: u64) {
        self.frames.store(frames, Ordering::Release);
        self.wake();
    }

    /// The stream goes on at `frames` in other speakers, which count from 0.
    fn go_on_from(&self, frames: u64) {
        self.frames.store(0, Ordering::Release);
        self.before.store(frames, Ordering::Release);
    }

    /// The first samples sound from `at` on.
    pub(crate) fn start_clock(&self, at: Instant) {
        let _ = self.clock.set(at);
        self.wake();
    }

    pub(crate) fn set_rate(&self, rate: u32) {
        self.rate.store(u64::from(rate), Ordering::Release);
    }

    pub(crate) fn set_speed(&self, speed: f32) {
        let thousandths = (speed * 1000.0).round().max(1.0) as u64;
        self.speed.store(thousandths, Ordering::Release);
    }

    pub(crate) fn millis(&self) -> u64 {
        let rate = self.rate.load(Ordering::Acquire).max(1);
        let millis = |frames: &AtomicU64| frames.load(Ordering::Acquire) * 1000 / rate;
        let here = millis(&self.frames);
        let here = match self.clock.get() {
            Some(clock) => {
                let passed = Instant::now().saturating_duration_since(*clock);
                let speed = self.speed.load(Ordering::Acquire);
                here.min(passed.as_millis() as u64 * speed / 1000)
            }
            None => here,
        };
        millis(&self.before) + here
    }

    /// The real time `file` of the file takes to sound; `None` while no
    /// clock runs, when only the speakers know.
    pub(crate) fn wall(&self, file: Duration) -> Option<Duration> {
        self.clock.get()?;
        let speed = self.speed.load(Ordering::Acquire);
        Some(file * 1000 / u32::try_from(speed).unwrap_or(u32::MAX))
    }

    /// Something changed for whoever waits: the stream moved, or a picture
    /// came.
    pub(crate) fn wake(&self) {
        self.wakes.lock().count += 1;
        self.woken.notify_all();
    }

    /// The stream ended: nobody waits for it any more.
    pub(crate) fn end(&self) {
        self.wakes.lock().ended = true;
        self.woken.notify_all();
    }

    /// Counts the wakes, for [`Self::wait`].
    pub(crate) fn mark(&self) -> u64 {
        self.wakes.lock().count
    }

    /// Waits for a wake after `mark`, at most `timeout`; false once the
    /// stream ended.
    pub(crate) fn wait(&self, mark: u64, timeout: Option<Duration>) -> bool {
        let mut wakes = self.wakes.lock();
        if wakes.count == mark && !wakes.ended {
            match timeout {
                Some(timeout) => {
                    self.woken.wait_for(&mut wakes, timeout);
                }
                None => self.woken.wait(&mut wakes),
            }
        }
        !wakes.ended
    }
}

/// Puts the next samples (interleaved) in place of the last; false at the
/// end.
pub type Source = Box<dyn FnMut(&mut Vec<i16>) -> bool + Send>;

/// Sound for the speakers.
pub struct Stream {
    /// The media core's id of the output device, empty for the default.
    pub device: String,
    pub rate: u32,
    pub channels: u16,
    pub source: Source,
    pub progress: Arc<Progress>,
    /// Its sender goes once the sound is to stop.
    pub stopped: mpsc::Receiver<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// Played to the end.
    Finished,
    Stopped,
    /// Nothing here plays sound.
    Failed,
}

pub trait Speakers: Send + Sync {
    /// Plays the stream, until it ended.
    fn play(&self, stream: Stream) -> Ended;
}

/// Where a file sounds.
pub(crate) struct Output {
    /// The media core's id of the output device, empty for the default.
    pub(crate) device: String,
    /// The output of the call that runs, which comes first. For short mono
    /// files: it takes all of one at once.
    pub(crate) call: Option<Arc<dyn CallOutput>>,
}

impl From<String> for Output {
    fn from(device: String) -> Self {
        Self { device, call: None }
    }
}

/// Plays the stream in the call's `output`, or gives back what is left of it
/// for the speakers.
fn play_in_call(output: &dyn CallOutput, mut stream: Stream) -> Result<Ended, Stream> {
    debug_assert_eq!(stream.channels, 1);
    let (mut samples, mut next) = (Vec::new(), Vec::new());
    while (stream.source)(&mut next) {
        samples.extend_from_slice(&next);
    }
    let sound: Vec<f32> = samples.iter().map(|s| f32::from(*s) / 32768.0).collect();
    let heard = |frames| stream.progress.set(frames);
    match call_output::play(output, &sound, stream.rate, &stream.stopped, heard) {
        InCall::Finished => Ok(Ended::Finished),
        InCall::Stopped => Ok(Ended::Stopped),
        InCall::Left(from) => {
            stream.progress.go_on_from(from as u64);
            let mut rest = Some(samples.split_off(from));
            stream.source = Box::new(move |next| rest.take().map(|rest| *next = rest).is_some());
            Err(stream)
        }
    }
}

/// Gets the file; the error is text for the person. Asked now and then
/// whether it is still wanted.
pub(crate) type Fetch = Box<dyn FnOnce(&dyn Fn() -> bool) -> Result<Vec<u8>, String> + Send>;

/// Gets a video into the media cache and tells how far it is, in percent
/// where known; the error is text for the person, empty when there is
/// nothing to tell. Asked now and then whether it is still wanted.
pub(crate) type FetchFile = Box<
    dyn FnOnce(&dyn Fn() -> bool, &mut dyn FnMut(Option<u8>)) -> Result<PathBuf, String> + Send,
>;

/// What is played.
pub(crate) enum Load {
    Audio(Fetch),
    Video(FetchFile),
    /// Only the picture at a paused video's place, from its file.
    Still(PathBuf),
}

impl From<Fetch> for Load {
    fn from(fetch: Fetch) -> Self {
        Self::Audio(fetch)
    }
}

#[derive(Clone, Default)]
struct Begun {
    millis: u64,
    length: Option<u64>,
    /// What only a video has.
    video: Option<VideoPlace>,
}

#[derive(Clone, Default)]
struct VideoPlace {
    size: Option<(u32, u32)>,
    /// The picture at `millis`, while it is one of the last few shown.
    picture: Option<Arc<Frame>>,
    /// Played to its end, and back at its start.
    ended: bool,
    /// The file in the media cache, once it is there.
    path: Option<PathBuf>,
}

/// How far a start is.
enum Stage {
    /// The file is being fetched; how far, in percent where known.
    Fetching(Option<u8>),
    /// The file is here and opens.
    Starting,
    Sounding(Arc<Progress>),
    /// A paused video shows the picture at its place.
    Still,
}

struct Run {
    turn: u64,
    /// Dropped to stop the sound.
    _stop: mpsc::Sender<()>,
    stage: Stage,
    /// The output device it plays on.
    device: String,
}

struct State {
    /// Each file that was begun and not heard to its end, and each video
    /// that was begun.
    begun: HashMap<Uuid, Begun>,
    /// The last one played, with its bytes once they are here (audio).
    current: Option<(Uuid, Option<Arc<[u8]>>)>,
    run: Option<Run>,
    turns: u64,
    unplayable: HashSet<Uuid>,
    /// The videos that do not play here, and why.
    broken: HashMap<Uuid, Unplayable>,
    notices: Vec<String>,
    /// Of every video.
    speed: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            begun: HashMap::new(),
            current: None,
            run: None,
            turns: 0,
            unplayable: HashSet::new(),
            broken: HashMap::new(),
            notices: Vec::new(),
            speed: 1.0,
        }
    }
}

impl State {
    /// Where `id` stands now.
    fn position(&self, id: Uuid) -> Option<Begun> {
        let mut begun = self.begun.get(&id)?.clone();
        if let Some(progress) = self.sounding(id) {
            begun.millis += progress.millis();
            if let Some(length) = begun.length {
                begun.millis = begun.millis.min(length);
            }
        }
        Some(begun)
    }

    /// The stream of `id`, if it is the one that sounds.
    fn sounding(&self, id: Uuid) -> Option<&Arc<Progress>> {
        match (&self.current, &self.run) {
            (Some((current, _)), Some(run)) if *current == id => match &run.stage {
                Stage::Sounding(progress) => Some(progress),
                _ => None,
            },
            _ => None,
        }
    }

    /// The run of `id`, if it is the current one.
    fn run_of(&self, id: Uuid) -> Option<&Run> {
        let current = self.current.as_ref().is_some_and(|(c, _)| *c == id);
        self.run.as_ref().filter(|_| current)
    }

    /// Whether `id` plays or is about to.
    fn plays(&self, id: Uuid) -> bool {
        self.run_of(id)
            .is_some_and(|run| !matches!(run.stage, Stage::Still))
    }

    /// Stops the sound and keeps its place.
    fn pause(&mut self) {
        if let Some((id, _)) = self.current
            && let Some(now) = self.position(id)
        {
            self.begun.insert(id, now);
        }
        self.run = None;
    }

    fn runs(&self, turn: u64) -> bool {
        self.run.as_ref().is_some_and(|run| run.turn == turn)
    }

    fn video(&mut self, id: Uuid) -> &mut VideoPlace {
        let begun = self.begun.entry(id).or_default();
        begun.video.get_or_insert_default()
    }

    /// `frame` is the picture of `id` now; the oldest picture beyond the
    /// few kept goes.
    fn show(&mut self, id: Uuid, mut frame: Frame) {
        frame.serial = pictures::next_serial();
        self.video(id).picture = Some(Arc::new(frame));
        let shown = self.begun.values_mut().filter_map(|begun| {
            let video = begun.video.as_mut()?;
            let serial = video.picture.as_ref()?.serial;
            Some((serial, video))
        });
        let mut shown: Vec<_> = shown.collect();
        if shown.len() > PICTURES_KEPT {
            shown.sort_by_key(|(serial, _)| *serial);
            shown[0].1.picture = None;
        }
    }
}

struct Devices {
    speakers: Arc<dyn Speakers>,
    opus: MakeOpus,
    video: Arc<dyn VideoDecoders>,
}

struct Shared {
    state: Mutex<State>,
    devices: Mutex<Devices>,
    /// The loudness of videos, 0 to 1, as an `f32`'s bits.
    gain: Arc<AtomicU32>,
    repaint: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub(crate) struct Player(Arc<Shared>);

impl Player {
    pub(crate) fn new(
        speakers: Arc<dyn Speakers>,
        opus: MakeOpus,
        video: Arc<dyn VideoDecoders>,
        repaint: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State::default()),
            devices: Mutex::new(Devices {
                speakers,
                opus,
                video,
            }),
            gain: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            repaint: Box::new(repaint),
        }))
    }

    #[cfg(feature = "testing")]
    pub(crate) fn set_devices(&self, speakers: Arc<dyn Speakers>, opus: MakeOpus) {
        let mut devices = self.0.devices.lock();
        (devices.speakers, devices.opus) = (speakers, opus);
    }

    #[cfg(feature = "testing")]
    pub(crate) fn set_video_decoders(&self, video: Arc<dyn VideoDecoders>) {
        self.0.devices.lock().video = video;
    }

    /// Whether this build plays any video.
    pub(crate) fn has_videos(&self) -> bool {
        self.0.devices.lock().video.available()
    }

    pub(crate) fn playback(&self, id: Uuid) -> Option<Playback> {
        let state = self.0.state.lock();
        let at = state.position(id)?;
        let phase = match state.run_of(id).map(|run| &run.stage) {
            Some(Stage::Sounding(_)) => PlaybackPhase::Playing,
            Some(Stage::Fetching(_) | Stage::Starting) => PlaybackPhase::Loading,
            Some(Stage::Still) | None => PlaybackPhase::Paused,
        };
        Some(Playback {
            phase,
            millis: at.millis,
            length: at.length,
        })
    }

    pub(crate) fn video(&self, id: Uuid) -> VideoPlayback {
        let state = self.0.state.lock();
        let begun = state.position(id).unwrap_or_default();
        let video = begun.video.unwrap_or_default();
        let phase = match (state.broken.get(&id), state.run_of(id).map(|r| &r.stage)) {
            (Some(why), _) => VideoPhase::Unplayable(*why),
            (None, Some(Stage::Fetching(percent))) => VideoPhase::Downloading(*percent),
            (None, Some(Stage::Starting)) => VideoPhase::Starting,
            (None, Some(Stage::Sounding(_))) => VideoPhase::Playing,
            (None, Some(Stage::Still)) => VideoPhase::Paused,
            (None, None) if video.ended => VideoPhase::Ended,
            (None, None) if state.begun.contains_key(&id) => VideoPhase::Paused,
            (None, None) => VideoPhase::Idle,
        };
        VideoPlayback {
            phase,
            millis: begun.millis,
            length: begun.length,
            size: video.size,
            picture: video.picture,
        }
    }

    /// Nothing here plays the file: it was tried.
    pub(crate) fn unplayable(&self, id: Uuid) -> bool {
        self.0.state.lock().unplayable.contains(&id)
    }

    pub(crate) fn take_notices(&self) -> Vec<String> {
        std::mem::take(&mut self.0.state.lock().notices)
    }

    /// Plays `id` from where it stands and pauses what plays.
    pub(crate) fn play(&self, id: Uuid, output: Output, load: impl Into<Load>) {
        let mut state = self.0.state.lock();
        if state.plays(id) {
            return;
        }
        self.start(&mut state, id, output, load.into(), Duration::ZERO);
    }

    /// Goes to `millis`. A file that plays goes on from there; another waits
    /// there, a video with the picture of there while nothing else plays.
    /// `length` where it is known without the file.
    pub(crate) fn seek(
        &self,
        id: Uuid,
        millis: u64,
        length: Option<u64>,
        output: Output,
        load: impl Into<Load>,
    ) {
        let mut state = self.0.state.lock();
        let playing = state.plays(id);
        let idle = state.run.is_none() || state.run_of(id).is_some();
        let begun = state.begun.entry(id).or_default();
        begun.length = begun.length.or(length);
        begun.millis = begun.length.map_or(millis, |length| millis.min(length));
        let mut file = None;
        if let Some(video) = &mut begun.video {
            video.ended = false;
            file = video.path.clone().filter(|path| path.is_file());
        }
        if playing {
            // The place is the new one, not where the sound was.
            state.run = None;
            self.start(&mut state, id, output, load.into(), SETTLE);
        } else if let Some(file) = file.filter(|_| idle) {
            state.run = None;
            self.start(&mut state, id, output, Load::Still(file), SETTLE);
        }
        drop(state);
        (self.0.repaint)();
    }

    /// The speed of every video, from its next start on; one that sounds
    /// goes on from where it is at once.
    pub(crate) fn set_speed(&self, speed: f32) {
        let mut state = self.0.state.lock();
        if state.speed == speed {
            return;
        }
        state.speed = speed;
        let Some((id, _)) = state.current else { return };
        let (Some(run), Some(begun)) = (&state.run, state.begun.get(&id)) else {
            return;
        };
        // Gone from the media cache (a sign-out): from the next start on.
        let path = begun.video.as_ref().and_then(|v| v.path.clone());
        let path = path.filter(|path| path.is_file());
        let (Stage::Sounding(_), Some(path)) = (&run.stage, path) else {
            return;
        };
        let device = run.device.clone();
        state.pause();
        let again: FetchFile = Box::new(move |_, _| Ok(path));
        self.start(&mut state, id, device.into(), Load::Video(again), SETTLE);
    }

    /// The loudness of every video, 0 to 1, at once also of the one that
    /// sounds.
    pub(crate) fn set_gain(&self, gain: f32) {
        let gain = gain.clamp(0.0, 1.0);
        self.0.gain.store(gain.to_bits(), Ordering::Release);
    }

    fn start(&self, state: &mut State, id: Uuid, output: Output, load: Load, settle: Duration) {
        state.pause();
        state.begun.entry(id).or_default();
        if matches!(load, Load::Video(_)) {
            state.video(id).ended = false;
            state.broken.remove(&id);
        }
        let stage = match load {
            Load::Still(_) => Stage::Still,
            _ => Stage::Fetching(None),
        };
        let data = match state.current.take() {
            Some((current, data)) if current == id => data,
            _ => None,
        };
        state.current = Some((id, data.clone()));
        state.turns += 1;
        let turn = state.turns;
        let (stop, stopped) = mpsc::channel();
        state.run = Some(Run {
            turn,
            _stop: stop,
            stage,
            device: output.device.clone(),
        });
        let shared = Arc::downgrade(&self.0);
        std::thread::spawn(move || {
            if !matches!(stopped.recv_timeout(settle), Err(RecvTimeoutError::Timeout)) {
                return;
            }
            let video = !matches!(load, Load::Audio(_));
            let play = || match load {
                Load::Audio(fetch) => run(&shared, turn, id, data, fetch, output, stopped),
                Load::Video(fetch) => run_video(&shared, turn, id, fetch, output, stopped),
                Load::Still(file) => still(&shared, turn, id, file),
            };
            // Symphonia panics over some damaged files, and this one may be
            // anybody's.
            if catch_unwind(AssertUnwindSafe(play)).is_err() {
                match video {
                    true => unplayable(&shared, turn, id, Unplayable::Damaged),
                    false => fail(&shared, turn, id, true, no_audio()),
                }
            }
        });
    }

    pub(crate) fn pause(&self, id: Uuid) {
        let mut state = self.0.state.lock();
        if state.run_of(id).is_some() {
            state.pause();
        }
    }

    pub(crate) fn pause_any(&self) {
        self.0.state.lock().pause();
    }

    /// Lets go of `id`: its sound stops, its bytes and its place go.
    pub(crate) fn forget(&self, id: Uuid) {
        let mut state = self.0.state.lock();
        if state.current.as_ref().is_some_and(|(c, _)| *c == id) {
            state.run = None;
            state.current = None;
        }
        state.begun.remove(&id);
    }

    /// Stops the sound and forgets where the audio files stand; videos keep
    /// their place until the app closes.
    pub(crate) fn stop(&self) {
        let mut state = self.0.state.lock();
        state.pause();
        state.current = None;
        state.begun.retain(|_, begun| begun.video.is_some());
    }
}

fn no_audio() -> String {
    gelabber_i18n::chat::audio_play_failed().to_owned()
}

/// On a thread of its own: loads the file if it is not here, and plays it.
fn run(
    shared: &Weak<Shared>,
    turn: u64,
    id: Uuid,
    data: Option<Arc<[u8]>>,
    fetch: Fetch,
    output: Output,
    stopped: mpsc::Receiver<()>,
) {
    let wanted = || {
        shared
            .upgrade()
            .is_some_and(|shared| shared.state.lock().runs(turn))
    };
    let data = match data {
        Some(data) => data,
        None => match fetch(&wanted) {
            Ok(data) => Arc::from(data),
            Err(text) => return fail(shared, turn, id, false, text),
        },
    };
    let Some(shared_now) = shared.upgrade() else {
        return;
    };
    let length = {
        let state = shared_now.state.lock();
        state.begun.get(&id).and_then(|begun| begun.length)
    };
    let Some(length) = length.or_else(|| audio_file::millis(Cursor::new(data.clone()))) else {
        return fail(shared, turn, id, true, no_audio());
    };
    let from = {
        let mut state = shared_now.state.lock();
        if !state.runs(turn) {
            return;
        }
        state.current = Some((id, Some(data.clone())));
        let begun = state.begun.entry(id).or_default();
        begun.length = Some(length);
        begun.millis
    };
    let (speakers, opus) = {
        let devices = shared_now.devices.lock();
        (devices.speakers.clone(), devices.opus)
    };
    let Some(mut file) = AudioFile::open(Cursor::new(data), from, opus) else {
        if from > 0 {
            // Nothing left after this place.
            return finish(shared, turn, id);
        }
        return fail(shared, turn, id, true, no_audio());
    };
    let progress = Arc::new(Progress::default());
    progress.set_rate(file.rate);
    if !sounds(&shared_now, turn, &progress) {
        return;
    }
    let damaged = Arc::new(AtomicBool::new(false));
    let found = damaged.clone();
    let stream = Stream {
        device: output.device,
        rate: file.rate,
        channels: file.channels,
        source: Box::new(move |samples| {
            samples.clear();
            // The speakers may read on a thread of their own, where nobody
            // would learn of a panic.
            catch_unwind(AssertUnwindSafe(|| file.read(samples))).unwrap_or_else(|_| {
                found.store(true, Ordering::Release);
                false
            })
        }),
        progress,
        stopped,
    };
    // The call may go while this plays.
    drop(shared_now);
    let played = match output.call {
        Some(call) => play_in_call(&*call, stream),
        None => Err(stream),
    };
    match played.unwrap_or_else(|stream| speakers.play(stream)) {
        _ if damaged.load(Ordering::Acquire) => fail(shared, turn, id, true, no_audio()),
        Ended::Finished => finish(shared, turn, id),
        Ended::Stopped => {}
        Ended::Failed => fail(shared, turn, id, false, no_audio()),
    }
}

/// The run sounds from now on, with `progress`; false if it is no longer
/// wanted.
fn sounds(shared: &Shared, turn: u64, progress: &Arc<Progress>) -> bool {
    {
        let mut state = shared.state.lock();
        match &mut state.run {
            Some(run) if run.turn == turn => run.stage = Stage::Sounding(progress.clone()),
            _ => return false,
        }
    }
    (shared.repaint)();
    true
}

/// The pictures of a run until it ends, however it ends.
struct Showing {
    clock: Arc<Progress>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Showing {
    fn drop(&mut self) {
        self.clock.end();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// On a thread of its own: shows the picture at the place of a paused
/// video, from its file.
fn still(shared: &Weak<Shared>, turn: u64, id: Uuid, file: PathBuf) {
    let Some(decoders) = shared.upgrade().map(|s| s.devices.lock().video.clone()) else {
        return;
    };
    let Some((track, from)) = File::open(&file)
        .ok()
        .and_then(|file| VideoTrack::open(Box::new(file)).ok())
        .zip(shared.upgrade().and_then(|s| s.state.lock().position(id)))
    else {
        return;
    };
    let clock = Arc::new(Progress::default());
    let show = shower(shared, turn, id);
    if let Ok(thread) = pictures::start(track, decoders, from.millis, clock, true, show) {
        let _ = thread.join();
    }
    let Some(shared) = shared.upgrade() else {
        return;
    };
    let mut state = shared.state.lock();
    if state.runs(turn) {
        state.run = None;
    }
}

/// Shows the pictures of the run `turn` of `id`, while it runs.
fn shower(
    shared: &Weak<Shared>,
    turn: u64,
    id: Uuid,
) -> impl FnMut(Frame) -> bool + Send + 'static {
    let shared = shared.clone();
    move |frame| {
        let Some(shared) = shared.upgrade() else {
            return false;
        };
        let mut state = shared.state.lock();
        if !state.runs(turn) {
            return false;
        }
        state.show(id, frame);
        drop(state);
        (shared.repaint)();
        true
    }
}

/// On a thread of its own: fetches the video into the media cache if it is
/// not there, and plays it, its pictures on another thread.
fn run_video(
    shared: &Weak<Shared>,
    turn: u64,
    id: Uuid,
    fetch: FetchFile,
    output: Output,
    stopped: mpsc::Receiver<()>,
) {
    let wanted = || {
        shared
            .upgrade()
            .is_some_and(|shared| shared.state.lock().runs(turn))
    };
    let mut percent = |now: Option<u8>| {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let mut state = shared.state.lock();
        match &mut state.run {
            Some(run) if run.turn == turn => match &mut run.stage {
                Stage::Fetching(was) if *was != now => *was = now,
                _ => return,
            },
            _ => return,
        }
        drop(state);
        (shared.repaint)();
    };
    let path = match fetch(&wanted, &mut percent) {
        Ok(path) => path,
        Err(text) => return fail(shared, turn, id, false, text),
    };
    let Some(shared_now) = shared.upgrade() else {
        return;
    };
    let opened = File::open(&path).map_err(|_| OpenError::Damaged);
    let track = match opened.and_then(|file| VideoTrack::open(Box::new(file))) {
        Ok(track) => track,
        Err(OpenError::NoVideo) => return unplayable(shared, turn, id, Unplayable::NoVideo),
        Err(OpenError::Codec) => return unplayable(shared, turn, id, Unplayable::Codec),
        Err(OpenError::Damaged) => return unplayable(shared, turn, id, Unplayable::Damaged),
    };
    let length = track.millis();
    let (from, speed) = {
        let mut state = shared_now.state.lock();
        if !state.runs(turn) {
            return;
        }
        if let Some(run) = &mut state.run {
            run.stage = Stage::Starting;
        }
        let speed = state.speed;
        let begun = state.begun.entry(id).or_default();
        begun.length = Some(length);
        let video = begun.video.get_or_insert_default();
        video.size = Some(track.size());
        video.path = Some(path.clone());
        (begun.millis.min(length), speed)
    };
    (shared_now.repaint)();
    if from >= length {
        return finish(shared, turn, id);
    }
    let (speakers, opus, decoders) = {
        let devices = shared_now.devices.lock();
        (
            devices.speakers.clone(),
            devices.opus,
            devices.video.clone(),
        )
    };
    let has_audio = track.has_audio();
    let clock = Arc::new(Progress::default());
    let show = shower(shared, turn, id);
    let thread = match pictures::start(track, decoders, from, clock.clone(), false, show) {
        Ok(thread) => thread,
        Err(why) => return unplayable(shared, turn, id, why),
    };
    let _showing = Showing {
        clock: clock.clone(),
        thread: Some(thread),
    };
    // Its own sound where it opens; a video without plays silence.
    let audio = has_audio
        .then(|| File::open(&path).ok())
        .flatten()
        .and_then(|file| AudioFile::open(file, from, opus));
    let (rate, channels) = audio
        .as_ref()
        .map_or((SILENT_RATE, 1), |file| (file.rate, file.channels));
    clock.set_rate(rate);
    clock.set_speed(speed);
    let damaged = Arc::new(AtomicBool::new(false));
    let source = video_sound(
        audio,
        rate,
        channels,
        length - from,
        &shared_now.gain,
        &damaged,
    );
    if !sounds(&shared_now, turn, &clock) {
        return;
    }
    let stream = Stream {
        device: output.device,
        rate: (rate as f32 * speed).round() as u32,
        channels,
        source,
        progress: clock,
        stopped,
    };
    drop(shared_now);
    match speakers.play(stream) {
        _ if damaged.load(Ordering::Acquire) => unplayable(shared, turn, id, Unplayable::Damaged),
        Ended::Finished => finish(shared, turn, id),
        Ended::Stopped => {}
        Ended::Failed => fail(shared, turn, id, false, no_audio()),
    }
}

/// The sound of a video, its own or silence, for at least the `millis`
/// its pictures last, at the loudness `gain` says while it plays. A file
/// whose sound turns out damaged sets `damaged` and ends.
fn video_sound(
    mut audio: Option<AudioFile>,
    rate: u32,
    channels: u16,
    millis: u64,
    gain: &Arc<AtomicU32>,
    damaged: &Arc<AtomicBool>,
) -> Source {
    let (gain, damaged) = (gain.clone(), damaged.clone());
    let mut left = millis * u64::from(rate) / 1000;
    let block = SILENT_BLOCK * u64::from(rate) / 1000;
    Box::new(move |samples| {
        samples.clear();
        if let Some(file) = &mut audio {
            // The speakers may read on a thread of their own, where nobody
            // would learn of a panic.
            match catch_unwind(AssertUnwindSafe(|| file.read(samples))) {
                Ok(true) => {}
                Ok(false) => audio = None,
                Err(_) => {
                    damaged.store(true, Ordering::Release);
                    return false;
                }
            }
        }
        if audio.is_none() {
            if left == 0 {
                return false;
            }
            let frames = left.min(block) as usize;
            samples.resize(frames * usize::from(channels), 0);
        }
        left = left.saturating_sub((samples.len() / usize::from(channels)) as u64);
        let gain = f32::from_bits(gain.load(Ordering::Acquire));
        if gain < 1.0 {
            for sample in samples.iter_mut() {
                *sample = (f32::from(*sample) * gain) as i16;
            }
        }
        true
    })
}

/// The file was heard to its end and stands at its start again; a video
/// says that it ended.
fn finish(shared: &Weak<Shared>, turn: u64, id: Uuid) {
    let Some(shared) = shared.upgrade() else {
        return;
    };
    let mut state = shared.state.lock();
    if state.runs(turn) {
        state.run = None;
        match state
            .begun
            .get_mut(&id)
            .and_then(|b| b.video.is_some().then_some(b))
        {
            Some(video) => {
                video.millis = 0;
                let place = video.video.get_or_insert_default();
                (place.ended, place.picture) = (true, None);
            }
            None => {
                state.begun.remove(&id);
            }
        }
        drop(state);
        (shared.repaint)();
    }
}

fn fail(shared: &Weak<Shared>, turn: u64, id: Uuid, unplayable: bool, text: String) {
    let Some(shared) = shared.upgrade() else {
        return;
    };
    let mut state = shared.state.lock();
    if state.runs(turn) {
        state.pause();
        if unplayable {
            state.unplayable.insert(id);
            state.begun.remove(&id);
        } else if state.begun.get(&id).is_some_and(|b| b.millis == 0) {
            state.begun.remove(&id);
        }
        if !text.is_empty() {
            state.notices.push(text);
        }
        drop(state);
        (shared.repaint)();
    }
}

/// The video does not play here, and its row says why.
fn unplayable(shared: &Weak<Shared>, turn: u64, id: Uuid, why: Unplayable) {
    let Some(shared) = shared.upgrade() else {
        return;
    };
    let mut state = shared.state.lock();
    if state.runs(turn) {
        state.pause();
        state.begun.remove(&id);
        state.broken.insert(id, why);
        drop(state);
        (shared.repaint)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call_output::fake::FakeOutput;
    use crate::fakes::{self, FakeSpeakers};
    use crate::synth;

    struct Bench {
        player: Player,
        speakers: Arc<FakeSpeakers>,
        changed: mpsc::Receiver<()>,
    }

    fn bench() -> Bench {
        let speakers = Arc::new(FakeSpeakers::default());
        let (change, changed) = mpsc::channel();
        let video = Arc::new(pictures::NoVideoDecoders);
        let player = Player::new(speakers.clone(), fakes::opus_decoder, video, move || {
            let _ = change.send(());
        });
        Bench {
            player,
            speakers,
            changed,
        }
    }

    /// Ten seconds of sound.
    fn ten_seconds() -> Fetch {
        Box::new(|_| Ok(synth::wave(&vec![0.5; 80_000], 8_000, 1.0)))
    }

    fn no_fetch() -> Fetch {
        Box::new(|_| panic!("the file is already here"))
    }

    impl Bench {
        fn until(&self, done: impl Fn() -> bool) {
            while !done() {
                self.changed
                    .recv_timeout(Duration::from_secs(10))
                    .expect("the player changes");
            }
        }

        fn phase(&self, id: Uuid) -> Option<PlaybackPhase> {
            self.player.playback(id).map(|p| p.phase)
        }

        fn wait_playing(&self, id: Uuid, streams: usize) {
            self.until(|| self.phase(id) == Some(PlaybackPhase::Playing));
            // The speakers get it right after.
            while self.speakers.streams().len() < streams {
                std::thread::yield_now();
            }
        }

        fn play(&self, id: Uuid, fetch: Fetch, streams: usize) {
            self.player.play(id, "Headset".to_owned().into(), fetch);
            self.wait_playing(id, streams);
        }
    }

    fn at(phase: PlaybackPhase, millis: u64) -> Option<Playback> {
        Some(Playback {
            phase,
            millis,
            length: Some(10_000),
        })
    }

    #[test]
    fn a_file_plays_on_the_chosen_device_and_goes_on_where_it_was_paused() {
        let bench = bench();
        let id = Uuid::new_v4();
        assert_eq!(bench.player.playback(id), None);
        bench.play(id, ten_seconds(), 1);
        bench.speakers.heard(3000);
        assert_eq!(bench.player.playback(id), at(PlaybackPhase::Playing, 3000));
        bench.player.pause(id);
        assert_eq!(bench.player.playback(id), at(PlaybackPhase::Paused, 3000));

        bench.play(id, no_fetch(), 2);
        let streams = bench.speakers.streams();
        assert_eq!(streams[0].device, "Headset");
        assert_eq!((streams[0].rate, streams[0].channels), (8_000, 1));
        assert_eq!((streams[0].frames, streams[1].frames), (80_000, 56_000));
    }

    /// GEL-494: a clip of the microphone test in a call.
    #[test]
    fn a_clip_plays_in_the_calls_output_and_goes_on_elsewhere_if_that_stops() {
        let bench = bench();
        let call = FakeOutput::running();
        let play = |id, fetch| {
            let output = Output {
                device: "Headset".into(),
                call: Some(call.of_call()),
            };
            bench.player.play(id, output, fetch);
        };
        let id = Uuid::new_v4();
        play(id, ten_seconds());
        let heard = call.wait(|sounds| sounds.len() == 1).remove(0);
        assert_eq!((heard.samples.len(), heard.rate), (80_000, 8_000));
        assert!((heard.samples[0] - 0.5).abs() < 0.001);
        call.take(16_000);
        while bench.player.playback(id) != at(PlaybackPhase::Playing, 2000) {
            std::thread::yield_now();
        }
        bench.player.pause(id);
        call.wait(|sounds| sounds[0].over);
        assert_eq!(bench.player.playback(id), at(PlaybackPhase::Paused, 2000));
        assert!(bench.speakers.streams().is_empty());

        // From there on, and the output stops a second later.
        play(id, no_fetch());
        let heard = call.wait(|sounds| sounds.len() == 2).remove(1);
        assert_eq!(heard.samples.len(), 64_000);
        call.take(8_000);
        bench.wait_playing(id, 1);
        assert_eq!(bench.speakers.streams()[0].device, "Headset");
        assert_eq!(bench.speakers.streams()[0].frames, 56_000);
        bench.speakers.heard(1000);
        assert_eq!(bench.player.playback(id), at(PlaybackPhase::Playing, 4000));
    }

    #[test]
    fn at_its_end_a_file_stands_at_its_start_again() {
        let bench = bench();
        let id = Uuid::new_v4();
        bench.play(id, ten_seconds(), 1);
        bench.speakers.finish();
        bench.until(|| bench.player.playback(id).is_none());
        bench.play(id, no_fetch(), 2);
        assert_eq!(bench.speakers.streams()[1].frames, 80_000);
    }

    #[test]
    fn another_file_pauses_the_first_which_keeps_its_place() {
        let bench = bench();
        let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
        bench.play(first, ten_seconds(), 1);
        bench.speakers.heard(4000);
        bench.play(second, ten_seconds(), 2);
        assert_eq!(
            bench.player.playback(first),
            at(PlaybackPhase::Paused, 4000)
        );
        bench.player.stop();
        assert_eq!(bench.player.playback(first), None);
        assert_eq!(bench.player.playback(second), None);
    }

    #[test]
    fn a_jump_goes_on_from_there_and_a_waiting_file_waits_there() {
        let bench = bench();
        let id = Uuid::new_v4();
        let seek = |millis| {
            let device = "Headset".to_owned();
            bench
                .player
                .seek(id, millis, Some(10_000), device.into(), ten_seconds());
        };
        seek(99_000);
        assert_eq!(
            bench.player.playback(id),
            at(PlaybackPhase::Paused, 10_000),
            "not past the end"
        );
        seek(2500);
        assert!(bench.speakers.streams().is_empty());
        bench.play(id, ten_seconds(), 1);
        bench.speakers.heard(1000);
        seek(9000);
        bench.wait_playing(id, 2);
        let frames: Vec<u64> = bench.speakers.streams().iter().map(|s| s.frames).collect();
        assert_eq!(frames, [60_000, 8_000]);
        assert_eq!(bench.player.playback(id), at(PlaybackPhase::Playing, 9000));
    }

    #[test]
    fn what_cannot_be_read_is_no_audio_file_from_then_on() {
        let bench = bench();
        let id = Uuid::new_v4();
        let text: Fetch = Box::new(|_| Ok(b"Das ist kein Ton.".repeat(99)));
        bench.player.play(id, String::new().into(), text);
        bench.until(|| bench.player.unplayable(id));
        assert_eq!(bench.player.playback(id), None);
        assert_eq!(bench.player.take_notices().len(), 1);
    }

    /// A recording of Safari's with one byte wrong in its second half, over
    /// which Symphonia panics.
    fn damaged() -> Fetch {
        let mut file = include_bytes!("../tests/audio/fragments.mp4").to_vec();
        file[3965] = 0xff;
        Box::new(|_| Ok(file))
    }

    #[test]
    fn a_damaged_file_is_no_audio_file_from_then_on() {
        let bench = bench();
        let id = Uuid::new_v4();
        bench.player.play(id, String::new().into(), damaged());
        bench.until(|| bench.player.unplayable(id));
        assert_eq!(bench.player.playback(id), None);
        assert_eq!(bench.player.take_notices().len(), 1);
    }

    #[test]
    fn a_file_whose_damage_comes_up_while_it_plays_stops_there() {
        let bench = bench();
        let id = Uuid::new_v4();
        // With its length known, the file is read only as it plays.
        let device = String::new();
        bench
            .player
            .seek(id, 0, Some(3000), device.into(), no_fetch());
        bench.player.play(id, String::new().into(), damaged());
        bench.speakers.finish();
        bench.until(|| bench.player.unplayable(id));
        assert!(bench.speakers.streams()[0].frames > 0);
        assert_eq!(bench.player.playback(id), None);
        assert_eq!(bench.player.take_notices().len(), 1);
    }

    #[test]
    fn a_failed_download_says_so_and_can_be_tried_again() {
        let bench = bench();
        let id = Uuid::new_v4();
        let offline: Fetch = Box::new(|_| Err("Keine Verbindung.".into()));
        bench.player.play(id, String::new().into(), offline);
        bench.until(|| bench.player.playback(id).is_none());
        assert_eq!(bench.player.take_notices(), ["Keine Verbindung."]);
        assert!(!bench.player.unplayable(id));
        bench.play(id, ten_seconds(), 1);
    }

    #[test]
    fn a_file_paused_while_it_loads_does_not_start() {
        let bench = bench();
        let id = Uuid::new_v4();
        let (arrive, arrived) = mpsc::channel::<()>();
        let (asked, unwanted) = mpsc::channel();
        let (begin, began) = mpsc::channel();
        let slow: Fetch = Box::new(move |wanted| {
            let _ = begin.send(());
            let _ = arrived.recv();
            let _ = asked.send(wanted());
            ten_seconds()(wanted)
        });
        bench.player.play(id, String::new().into(), slow);
        began.recv().unwrap();
        assert_eq!(bench.phase(id), Some(PlaybackPhase::Loading));
        bench.player.pause(id);
        arrive.send(()).unwrap();
        assert_eq!(unwanted.recv(), Ok(false), "the download may stop");
        assert_eq!(bench.phase(id), Some(PlaybackPhase::Paused));
        assert!(bench.speakers.streams().is_empty());
    }

    #[test]
    fn without_a_player_the_place_is_kept() {
        let bench = bench();
        let id = Uuid::new_v4();
        bench.speakers.break_down();
        bench
            .player
            .seek(id, 2000, Some(10_000), String::new().into(), no_fetch());
        bench.player.play(id, String::new().into(), ten_seconds());
        bench.until(|| !bench.player.take_notices().is_empty());
        assert_eq!(bench.player.playback(id), at(PlaybackPhase::Paused, 2000));
        assert!(!bench.player.unplayable(id));
    }
}
