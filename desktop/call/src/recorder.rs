//! Records a voice message (GEL-309): one recording at a time, from the
//! chosen microphone through the person's noise filter and gain, into an
//! Ogg Opus file in memory.
//!
//! The microphone opens and closes on a thread of the recorder's own, in the
//! order it was asked to, so a discarded recording has let the device go
//! before the next one takes it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::ogg_opus::{self, FRAME};
use crate::waveform::Loudness;

/// The longest voice message: ten minutes.
pub const MAX_MILLIS: u32 = 600_000;
const SAMPLES_PER_MS: u64 = 48;
const MAX_SAMPLES: u64 = MAX_MILLIS as u64 * SAMPLES_PER_MS;
/// A microphone that delivers nothing for this long is gone.
const STALL: Duration = Duration::from_secs(2);

/// Takes the processed microphone: mono, 48 kHz, -1..1. It runs on the
/// audio thread.
pub type CaptureSink = Box<dyn FnMut(&[f32]) + Send>;

/// The device side of a recording. Calls may block; they come one at a time.
pub trait Microphone: Send + Sync {
    fn encoder(&self) -> Result<Box<dyn Encoder>, String>;
    /// Delivers to `sink` until [`Self::close`]. The error is text for the
    /// person.
    fn open(&self, sink: CaptureSink) -> Result<(), String>;
    /// Releases the device; once this returns, the sink is not called again.
    fn close(&self);
    /// Whether an open microphone that delivered nothing for `silence` is
    /// gone.
    fn is_gone(&self, silence: Duration) -> bool {
        silence >= STALL
    }
}

/// Opus, mono at 48 kHz.
pub trait Encoder: Send {
    /// Samples a player has to skip at the start.
    fn lookahead(&self) -> u16;
    /// 20 ms as a packet.
    fn encode(&mut self, frame: &[f32]) -> Option<Vec<u8>>;
}

/// A finished recording, as a voice message carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceRecording {
    /// An Ogg Opus file.
    pub data: Vec<u8>,
    pub duration_ms: u32,
    /// 100 bars, 0..=255.
    pub waveform: Vec<u8>,
}

/// What the composer shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RecorderState {
    #[default]
    Idle,
    /// The microphone is being opened.
    Opening,
    Recording {
        millis: u32,
        /// 0..1 of full scale.
        level: f32,
    },
    /// The microphone is closed and the recording waits to be sent or
    /// discarded.
    Stopped { millis: u32, why: RecordingEnd },
}

/// Why a recording ended by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingEnd {
    /// It reached [`MAX_MILLIS`].
    Limit,
    /// A call took the microphone.
    Call,
    /// The microphone delivers nothing any more.
    Lost,
}

enum State {
    Idle,
    Opening {
        turn: u64,
        microphone: Arc<dyn Microphone>,
    },
    Recording {
        turn: u64,
        microphone: Arc<dyn Microphone>,
        tape: Arc<Mutex<Tape>>,
    },
    Stopped {
        tape: Arc<Mutex<Tape>>,
        why: RecordingEnd,
    },
}

/// What was recorded so far.
struct Tape {
    encoder: Box<dyn Encoder>,
    /// Less than a frame, not encoded yet.
    pending: Vec<f32>,
    packets: Vec<Vec<u8>>,
    samples: u64,
    loudness: Loudness,
    broken: bool,
}

impl Tape {
    fn new(encoder: Box<dyn Encoder>) -> Self {
        Self {
            encoder,
            pending: Vec::with_capacity(FRAME * 2),
            packets: Vec::new(),
            samples: 0,
            loudness: Loudness::default(),
            broken: false,
        }
    }

    /// Takes what still fits; true once the tape is full.
    fn add(&mut self, samples: &[f32]) -> bool {
        let room = (MAX_SAMPLES - self.samples).min(samples.len() as u64) as usize;
        let samples = &samples[..room];
        self.samples += room as u64;
        self.loudness.add(samples);
        self.pending.extend_from_slice(samples);
        while self.pending.len() >= FRAME {
            self.encode_frame();
        }
        self.samples == MAX_SAMPLES
    }

    fn encode_frame(&mut self) {
        match self.encoder.encode(&self.pending[..FRAME]) {
            Some(packet) => self.packets.push(packet),
            None => self.broken = true,
        }
        self.pending.drain(..FRAME);
    }

    fn millis(&self) -> u32 {
        (self.samples / SAMPLES_PER_MS) as u32
    }

    fn finish(&mut self) -> Option<VoiceRecording> {
        let pre_skip = self.encoder.lookahead();
        let needed = (self.samples + u64::from(pre_skip)).div_ceil(FRAME as u64) as usize;
        while self.packets.len() < needed && !self.broken {
            self.pending.resize(FRAME, 0.0);
            self.encode_frame();
        }
        (!self.broken).then(|| VoiceRecording {
            data: ogg_opus::file(&self.packets, pre_skip, self.samples),
            duration_ms: self.millis().clamp(1, MAX_MILLIS),
            waveform: self.loudness.bars(),
        })
    }
}

type Job = Box<dyn FnOnce(&mut Option<Watch>) + Send>;

/// The open microphone the recorder's thread keeps an eye on.
struct Watch {
    turn: u64,
    microphone: Arc<dyn Microphone>,
    tape: Arc<Mutex<Tape>>,
    samples: u64,
    moved: Instant,
}

struct Shared {
    state: Mutex<State>,
    turns: AtomicU64,
    jobs: Mutex<Option<mpsc::Sender<Job>>>,
    /// Text for toasts.
    notices: Mutex<Vec<String>>,
    repaint: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub(crate) struct Recorder(Arc<Shared>);

impl Recorder {
    pub(crate) fn new(repaint: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State::Idle),
            turns: AtomicU64::new(0),
            jobs: Mutex::new(None),
            notices: Mutex::new(Vec::new()),
            repaint: Box::new(repaint),
        }))
    }

    pub(crate) fn state(&self) -> RecorderState {
        match &*self.0.state.lock() {
            State::Idle => RecorderState::Idle,
            State::Opening { .. } => RecorderState::Opening,
            State::Recording { tape, .. } => {
                let tape = tape.lock();
                RecorderState::Recording {
                    millis: tape.millis(),
                    level: tape.loudness.level(),
                }
            }
            State::Stopped { tape, why } => RecorderState::Stopped {
                millis: tape.lock().millis(),
                why: *why,
            },
        }
    }

    pub(crate) fn take_notices(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.notices.lock())
    }

    /// Does nothing while there is a recording.
    pub(crate) fn start(&self, microphone: Arc<dyn Microphone>) {
        let turn = self.0.turns.fetch_add(1, Ordering::AcqRel) + 1;
        {
            let mut state = self.0.state.lock();
            if !matches!(*state, State::Idle) {
                return;
            }
            *state = State::Opening {
                turn,
                microphone: microphone.clone(),
            };
        }
        let shared = Arc::downgrade(&self.0);
        self.0.run(Box::new(move |watch| {
            if let Some(shared) = shared.upgrade() {
                *watch = shared.open(turn, &microphone);
            }
        }));
        (self.0.repaint)();
    }

    /// Ends the recording and drops it.
    pub(crate) fn discard(&self) {
        let was = std::mem::replace(&mut *self.0.state.lock(), State::Idle);
        if let State::Opening { microphone, .. } | State::Recording { microphone, .. } = was {
            self.0.close(microphone);
        }
        (self.0.repaint)();
    }

    /// Ends the recording and hands it to `deliver` on another thread; the
    /// recorder is free at once. False with nothing recorded, so a second
    /// press sends nothing.
    pub(crate) fn finish(&self, deliver: impl FnOnce(VoiceRecording) + Send + 'static) -> bool {
        let tape = {
            let mut state = self.0.state.lock();
            match std::mem::replace(&mut *state, State::Idle) {
                State::Recording {
                    microphone, tape, ..
                } => {
                    self.0.close(microphone);
                    tape
                }
                State::Stopped { tape, .. } => tape,
                other => {
                    *state = other;
                    return false;
                }
            }
        };
        // After the microphone's close in the queue: the tape is whole.
        let shared = self.0.clone();
        self.0.run(Box::new(move |_| {
            match tape.lock().finish() {
                Some(recording) => deliver(recording),
                None => shared.notify(gelabber_i18n::chat::voice_message_failed()),
            }
            (shared.repaint)();
        }));
        (self.0.repaint)();
        true
    }

    /// A call takes the microphone: what was recorded waits to be sent.
    pub(crate) fn release_microphone(&self) {
        let opening = matches!(*self.0.state.lock(), State::Opening { .. });
        if opening {
            self.discard();
        } else {
            self.0.stop(None, RecordingEnd::Call);
        }
    }
}

impl Shared {
    /// Queues `job` for the recorder's thread, which lives as long as this.
    fn run(self: &Arc<Self>, job: Job) {
        let mut jobs = self.jobs.lock();
        let queue = jobs.get_or_insert_with(|| {
            let (sender, receiver) = mpsc::channel();
            let shared = Arc::downgrade(self);
            std::thread::spawn(move || work(&receiver, &shared));
            sender
        });
        let _ = queue.send(job);
    }

    fn close(self: &Arc<Self>, microphone: Arc<dyn Microphone>) {
        self.run(Box::new(move |watch| {
            *watch = None;
            microphone.close();
        }));
    }

    /// On the recorder's thread. A discard meanwhile has queued the close.
    fn open(self: &Arc<Self>, turn: u64, microphone: &Arc<dyn Microphone>) -> Option<Watch> {
        if !self.is_opening(turn) {
            return None;
        }
        let tape = match microphone.encoder() {
            Ok(encoder) => Arc::new(Mutex::new(Tape::new(encoder))),
            Err(text) => {
                self.fail(turn, &text);
                return None;
            }
        };
        let shared = Arc::downgrade(self);
        let recorded = tape.clone();
        let mut began = false;
        let opened = microphone.open(Box::new(move |samples| {
            let full = recorded.lock().add(samples);
            let Some(shared) = shared.upgrade() else {
                return;
            };
            if !began {
                began = true;
                shared.begin(turn, &recorded);
            }
            if full {
                shared.stop(Some(turn), RecordingEnd::Limit);
            }
        }));
        if let Err(text) = opened {
            microphone.close();
            self.fail(turn, &text);
            return None;
        }
        Some(Watch {
            turn,
            microphone: microphone.clone(),
            tape,
            samples: 0,
            moved: Instant::now(),
        })
    }

    fn is_opening(&self, turn: u64) -> bool {
        matches!(*self.state.lock(), State::Opening { turn: t, .. } if t == turn)
    }

    /// The first samples came: the clock runs from here.
    fn begin(&self, turn: u64, tape: &Arc<Mutex<Tape>>) {
        let mut state = self.state.lock();
        if let State::Opening {
            turn: t,
            microphone,
        } = &*state
            && *t == turn
        {
            *state = State::Recording {
                turn,
                microphone: microphone.clone(),
                tape: tape.clone(),
            };
            drop(state);
            (self.repaint)();
        }
    }

    /// The recording, or only that of `turn`, ends and waits.
    fn stop(self: &Arc<Self>, turn: Option<u64>, why: RecordingEnd) -> bool {
        let mut state = self.state.lock();
        let State::Recording {
            turn: t,
            microphone,
            tape,
        } = &*state
        else {
            return false;
        };
        if turn.is_some_and(|turn| turn != *t) {
            return false;
        }
        let microphone = microphone.clone();
        *state = State::Stopped {
            tape: tape.clone(),
            why,
        };
        drop(state);
        self.close(microphone);
        (self.repaint)();
        true
    }

    /// The microphone of `turn` did not open, or never delivered.
    fn fail(&self, turn: u64, text: &str) {
        let mut state = self.state.lock();
        if matches!(*state, State::Opening { turn: t, .. } if t == turn) {
            *state = State::Idle;
            drop(state);
            self.notify(text);
        }
    }

    fn notify(&self, text: &str) {
        self.notices.lock().push(text.to_owned());
        (self.repaint)();
    }
}

/// The recorder's thread: the jobs in order, and a look at the open
/// microphone in between.
fn work(jobs: &mpsc::Receiver<Job>, shared: &Weak<Shared>) {
    let mut watch: Option<Watch> = None;
    loop {
        let job = if watch.is_some() {
            jobs.recv_timeout(STALL / 4)
        } else {
            jobs.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match job {
            Ok(job) => job(&mut watch),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let Some(open) = &mut watch else { continue };
                let samples = open.tape.lock().samples;
                if samples != open.samples {
                    open.samples = samples;
                    open.moved = Instant::now();
                } else if open.microphone.is_gone(open.moved.elapsed())
                    && let Some(shared) = shared.upgrade()
                {
                    shared.lost(open.turn);
                }
            }
        }
    }
}

impl Shared {
    /// The microphone of `turn` delivers nothing any more.
    fn lost(self: &Arc<Self>, turn: u64) {
        if self.stop(Some(turn), RecordingEnd::Lost) {
            return;
        }
        let microphone = match &*self.state.lock() {
            State::Opening {
                turn: t,
                microphone,
            } if *t == turn => microphone.clone(),
            _ => return,
        };
        self.fail(turn, gelabber_i18n::voice::mic_not_found());
        self.close(microphone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeMicrophone;

    /// Waits until `done` with the recorder's own repaints as the signal.
    struct Bench {
        recorder: Recorder,
        changed: mpsc::Receiver<()>,
        microphone: Arc<FakeMicrophone>,
    }

    impl Bench {
        fn new() -> Self {
            let (change, changed) = mpsc::channel();
            let recorder = Recorder::new(move || {
                let _ = change.send(());
            });
            Self {
                recorder,
                changed,
                microphone: Arc::new(FakeMicrophone::default()),
            }
        }

        fn until(&self, done: impl Fn(&RecorderState) -> bool) -> RecorderState {
            loop {
                let state = self.recorder.state();
                if done(&state) {
                    return state;
                }
                self.changed
                    .recv_timeout(Duration::from_secs(10))
                    .unwrap_or_else(|_| panic!("still {state:?}"));
            }
        }

        fn record(&self, millis: usize) {
            self.recorder.start(self.microphone.clone());
            self.microphone.wait_open(true);
            self.microphone.speak(0.5, millis);
            self.until(|s| matches!(s, RecorderState::Recording { .. }));
        }

        /// Sends and waits for what arrives.
        fn send(&self) -> VoiceRecording {
            let (done, delivered) = mpsc::channel();
            assert!(self.recorder.finish(move |recording| {
                let _ = done.send(recording);
            }));
            delivered.recv_timeout(Duration::from_secs(10)).unwrap()
        }
    }

    #[test]
    fn a_recording_is_sent_whole_and_frees_the_microphone() {
        let bench = Bench::new();
        bench.record(1234);
        assert!(matches!(
            bench.recorder.state(),
            RecorderState::Recording { millis: 1230..=1240, level } if (level - 0.5).abs() < 0.01
        ));
        let recording = bench.send();
        assert_eq!(recording.duration_ms, 1240, "blocks of 10 ms");
        assert_eq!(recording.waveform, vec![255; 100]);
        assert_eq!(&recording.data[..4], b"OggS");
        assert_eq!(bench.recorder.state(), RecorderState::Idle);
        bench.microphone.wait_open(false);
    }

    #[test]
    fn a_second_press_on_send_sends_nothing() {
        let bench = Bench::new();
        bench.record(100);
        bench.send();
        assert!(!bench.recorder.finish(|_| panic!("sent twice")));
    }

    #[test]
    fn discarding_frees_the_microphone_for_the_next_recording() {
        let bench = Bench::new();
        bench.record(500);
        bench.recorder.discard();
        assert_eq!(bench.recorder.state(), RecorderState::Idle);
        bench.microphone.wait_open(false);
        bench.record(100);
        assert_eq!(bench.send().duration_ms, 100, "nothing of the first one");
    }

    #[test]
    fn a_discard_while_the_microphone_opens_closes_it_again() {
        let bench = Bench::new();
        bench.microphone.hold();
        bench.recorder.start(bench.microphone.clone());
        bench.microphone.wait_asked();
        bench.recorder.discard();
        assert_eq!(bench.recorder.state(), RecorderState::Idle);
        bench.microphone.let_open();
        bench.microphone.wait_closed_after_open();
        assert_eq!(bench.recorder.state(), RecorderState::Idle);
    }

    #[test]
    fn a_refused_microphone_says_why_and_leaves_no_recording() {
        let bench = Bench::new();
        bench.microphone.refuse("Kein Mikrofon");
        bench.recorder.start(bench.microphone.clone());
        bench.until(|s| *s == RecorderState::Idle);
        assert_eq!(bench.recorder.take_notices(), ["Kein Mikrofon"]);
    }

    #[test]
    fn at_ten_minutes_the_recording_ends_and_waits() {
        let bench = Bench::new();
        bench.record(10);
        bench.microphone.speak(0.1, 601_000);
        let state = bench.until(|s| matches!(s, RecorderState::Stopped { .. }));
        assert_eq!(
            state,
            RecorderState::Stopped {
                millis: MAX_MILLIS,
                why: RecordingEnd::Limit
            }
        );
        bench.microphone.wait_open(false);
        assert_eq!(bench.send().duration_ms, MAX_MILLIS);
    }

    #[test]
    fn a_call_ends_the_recording_and_keeps_it() {
        let bench = Bench::new();
        bench.record(700);
        bench.recorder.release_microphone();
        assert_eq!(
            bench.recorder.state(),
            RecorderState::Stopped {
                millis: 700,
                why: RecordingEnd::Call
            }
        );
        bench.microphone.wait_open(false);
        assert_eq!(bench.send().duration_ms, 700);
    }

    #[test]
    fn a_microphone_that_goes_keeps_what_was_recorded() {
        let bench = Bench::new();
        bench.record(300);
        bench.microphone.unplug();
        let lost = RecorderState::Stopped {
            millis: 300,
            why: RecordingEnd::Lost,
        };
        bench.until(|s| *s == lost);
        bench.microphone.wait_open(false);
        assert_eq!(bench.send().duration_ms, 300);
    }

    #[test]
    fn a_microphone_that_never_delivers_is_an_error() {
        let bench = Bench::new();
        bench.recorder.start(bench.microphone.clone());
        bench.microphone.wait_open(true);
        assert_eq!(bench.recorder.state(), RecorderState::Opening);
        bench.microphone.unplug();
        bench.until(|s| *s == RecorderState::Idle);
        bench.microphone.wait_open(false);
        assert_eq!(bench.recorder.take_notices().len(), 1);
    }
}
