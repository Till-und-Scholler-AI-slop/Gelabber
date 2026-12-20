//! Plays the chat's audio attachments (GEL-309): one at a time, on the
//! output device chosen for calls, each from where it was paused. The file
//! stays in memory while it is the current one; its samples are decoded as
//! the speakers take them.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use uuid::Uuid;

use crate::audio_file::{self, AudioFile, MakeOpus};
use crate::call_output::{self, CallOutput, InCall};

/// A jump waits this long for another one, so a held arrow key does not
/// start the sound at every step.
const SETTLE: Duration = Duration::from_millis(80);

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

/// How far a stream has sounded.
#[derive(Default)]
pub struct Progress {
    rate: AtomicU64,
    frames: AtomicU64,
    /// Those that sounded elsewhere before ([`Self::go_on_from`]).
    before: AtomicU64,
    /// With a clock, `frames` are those handed over, which sound in real
    /// time from then on; without, those that sounded.
    clock: OnceLock<Instant>,
}

impl Progress {
    pub(crate) fn set(&self, frames: u64) {
        self.frames.store(frames, Ordering::Release);
    }

    /// The stream goes on at `frames` in other speakers, which count from 0.
    fn go_on_from(&self, frames: u64) {
        self.frames.store(0, Ordering::Release);
        self.before.store(frames, Ordering::Release);
    }

    /// The first samples sound from `at` on.
    pub(crate) fn start_clock(&self, at: Instant) {
        let _ = self.clock.set(at);
    }

    fn millis(&self) -> u64 {
        let rate = self.rate.load(Ordering::Acquire).max(1);
        let millis = |frames: &AtomicU64| frames.load(Ordering::Acquire) * 1000 / rate;
        let here = millis(&self.frames);
        let here = match self.clock.get() {
            Some(clock) => {
                let passed = Instant::now().saturating_duration_since(*clock);
                here.min(passed.as_millis() as u64)
            }
            None => here,
        };
        millis(&self.before) + here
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

#[derive(Clone, Copy, Default)]
struct Begun {
    millis: u64,
    length: Option<u64>,
}

struct Run {
    turn: u64,
    /// Dropped to stop the sound.
    _stop: mpsc::Sender<()>,
    /// Set once it sounds.
    progress: Option<Arc<Progress>>,
}

#[derive(Default)]
struct State {
    /// Each file that was begun and not heard to its end.
    begun: HashMap<Uuid, Begun>,
    /// The last one played, with its bytes once they are here.
    current: Option<(Uuid, Option<Arc<[u8]>>)>,
    run: Option<Run>,
    turns: u64,
    unplayable: HashSet<Uuid>,
    notices: Vec<String>,
}

impl State {
    /// Where `id` stands now.
    fn position(&self, id: Uuid) -> Option<Begun> {
        let mut begun = *self.begun.get(&id)?;
        if let (Some((current, _)), Some(run)) = (&self.current, &self.run)
            && *current == id
            && let Some(progress) = &run.progress
        {
            begun.millis += progress.millis();
            if let Some(length) = begun.length {
                begun.millis = begun.millis.min(length);
            }
        }
        Some(begun)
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
}

struct Shared {
    state: Mutex<State>,
    devices: Mutex<(Arc<dyn Speakers>, MakeOpus)>,
    repaint: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub(crate) struct Player(Arc<Shared>);

impl Player {
    pub(crate) fn new(
        speakers: Arc<dyn Speakers>,
        opus: MakeOpus,
        repaint: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State::default()),
            devices: Mutex::new((speakers, opus)),
            repaint: Box::new(repaint),
        }))
    }

    #[cfg(feature = "testing")]
    pub(crate) fn set_devices(&self, speakers: Arc<dyn Speakers>, opus: MakeOpus) {
        *self.0.devices.lock() = (speakers, opus);
    }

    pub(crate) fn playback(&self, id: Uuid) -> Option<Playback> {
        let state = self.0.state.lock();
        let at = state.position(id)?;
        let current = state.current.as_ref().is_some_and(|(c, _)| *c == id);
        let phase = match state.run.as_ref().filter(|_| current) {
            Some(run) if run.progress.is_some() => PlaybackPhase::Playing,
            Some(_) => PlaybackPhase::Loading,
            None => PlaybackPhase::Paused,
        };
        Some(Playback {
            phase,
            millis: at.millis,
            length: at.length,
        })
    }

    /// Nothing here plays the file: it was tried.
    pub(crate) fn unplayable(&self, id: Uuid) -> bool {
        self.0.state.lock().unplayable.contains(&id)
    }

    pub(crate) fn take_notices(&self) -> Vec<String> {
        std::mem::take(&mut self.0.state.lock().notices)
    }

    /// Plays `id` from where it stands and pauses what plays.
    pub(crate) fn play(&self, id: Uuid, output: Output, fetch: Fetch) {
        let mut state = self.0.state.lock();
        if state.run.is_some() && state.current.as_ref().is_some_and(|(c, _)| *c == id) {
            return;
        }
        self.start(&mut state, id, output, fetch, Duration::ZERO);
    }

    /// Goes to `millis`. A file that plays goes on from there; another waits
    /// there. `length` where it is known without the file.
    pub(crate) fn seek(
        &self,
        id: Uuid,
        millis: u64,
        length: Option<u64>,
        output: Output,
        fetch: Fetch,
    ) {
        let mut state = self.0.state.lock();
        let playing = state.run.is_some() && state.current.as_ref().is_some_and(|(c, _)| *c == id);
        let begun = state.begun.entry(id).or_default();
        begun.length = begun.length.or(length);
        begun.millis = begun.length.map_or(millis, |length| millis.min(length));
        if playing {
            // The place is the new one, not where the sound was.
            state.run = None;
            self.start(&mut state, id, output, fetch, SETTLE);
        }
        drop(state);
        (self.0.repaint)();
    }

    fn start(&self, state: &mut State, id: Uuid, output: Output, fetch: Fetch, settle: Duration) {
        state.pause();
        state.begun.entry(id).or_default();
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
            progress: None,
        });
        let shared = Arc::downgrade(&self.0);
        std::thread::spawn(move || {
            if matches!(stopped.recv_timeout(settle), Err(RecvTimeoutError::Timeout)) {
                let run = || run(&shared, turn, id, data, fetch, output, stopped);
                // Symphonia panics over some damaged files, and this one may
                // be anybody's.
                if catch_unwind(AssertUnwindSafe(run)).is_err() {
                    fail(&shared, turn, id, true, no_audio());
                }
            }
        });
    }

    pub(crate) fn pause(&self, id: Uuid) {
        let mut state = self.0.state.lock();
        if state.current.as_ref().is_some_and(|(c, _)| *c == id) {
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

    /// Stops the sound and forgets where everything stood.
    pub(crate) fn stop(&self) {
        let mut state = self.0.state.lock();
        state.run = None;
        state.current = None;
        state.begun.clear();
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
    let (speakers, opus) = shared_now.devices.lock().clone();
    let Some(mut file) = AudioFile::open(Cursor::new(data), from, opus) else {
        if from > 0 {
            // Nothing left after this place.
            return finish(shared, turn, id);
        }
        return fail(shared, turn, id, true, no_audio());
    };
    let progress = Arc::new(Progress::default());
    progress.rate.store(u64::from(file.rate), Ordering::Release);
    {
        let mut state = shared_now.state.lock();
        match &mut state.run {
            Some(run) if run.turn == turn => run.progress = Some(progress.clone()),
            _ => return,
        }
    }
    (shared_now.repaint)();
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

/// The file was heard to its end and stands at its start again.
fn finish(shared: &Weak<Shared>, turn: u64, id: Uuid) {
    let Some(shared) = shared.upgrade() else {
        return;
    };
    let mut state = shared.state.lock();
    if state.runs(turn) {
        state.run = None;
        state.begun.remove(&id);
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
        state.notices.push(text);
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
        let player = Player::new(speakers.clone(), fakes::opus_decoder, move || {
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
