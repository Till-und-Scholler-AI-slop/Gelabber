//! Stand-ins for the devices of voice messages: a microphone that says what
//! a test has it say, and loudspeakers that play as far as a test lets them.

use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};

use crate::audio_file::OpusDecoder;
use crate::ogg_opus::FRAME;
use crate::playback::{Ended, Speakers, Stream};
use crate::recorder::{CaptureSink, Encoder, Microphone};

const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Mic {
    sink: Option<CaptureSink>,
    refusal: Option<String>,
    held: bool,
    asked: bool,
    opened: bool,
    closed_after_open: bool,
    unplugged: bool,
}

#[derive(Default)]
pub struct FakeMicrophone {
    mic: Mutex<Mic>,
    changed: Condvar,
}

impl FakeMicrophone {
    /// Says a steady tone-less `level` for `millis`, in blocks of 10 ms.
    /// Nothing hears it while the microphone is closed.
    pub fn speak(&self, level: f32, millis: usize) {
        for _ in 0..millis.div_ceil(10) {
            // Out of the lock: the recorder may close the microphone in it.
            let Some(mut sink) = self.mic.lock().sink.take() else {
                return;
            };
            sink(&[level; 480]);
            let mut mic = self.mic.lock();
            if mic.opened {
                mic.sink = Some(sink);
            }
        }
    }

    /// The next open fails with this text.
    pub fn refuse(&self, text: &str) {
        self.mic.lock().refusal = Some(text.to_owned());
    }

    /// The next open takes until [`Self::let_open`].
    pub fn hold(&self) {
        self.mic.lock().held = true;
    }

    pub fn let_open(&self) {
        self.mic.lock().held = false;
        self.changed.notify_all();
    }

    /// Silence is no loss until this.
    pub fn unplug(&self) {
        self.mic.lock().unplugged = true;
    }

    pub fn is_open(&self) -> bool {
        self.mic.lock().opened
    }

    #[track_caller]
    pub fn wait_open(&self, open: bool) {
        self.wait(|mic| mic.opened == open);
    }

    /// The recorder is opening the microphone.
    #[track_caller]
    pub fn wait_asked(&self) {
        self.wait(|mic| mic.asked);
    }

    #[track_caller]
    pub fn wait_closed_after_open(&self) {
        self.wait(|mic| mic.closed_after_open);
    }

    #[track_caller]
    fn wait(&self, done: impl Fn(&Mic) -> bool) {
        let mut mic = self.mic.lock();
        while !done(&mic) {
            let late = self.changed.wait_for(&mut mic, PATIENCE).timed_out();
            assert!(!late);
        }
    }
}

impl Microphone for FakeMicrophone {
    fn encoder(&self) -> Result<Box<dyn Encoder>, String> {
        Ok(Box::new(FakeEncoder))
    }

    fn open(&self, sink: CaptureSink) -> Result<(), String> {
        let mut mic = self.mic.lock();
        mic.asked = true;
        self.changed.notify_all();
        while mic.held {
            self.changed.wait(&mut mic);
        }
        if let Some(text) = mic.refusal.take() {
            return Err(text);
        }
        mic.sink = Some(sink);
        mic.opened = true;
        self.changed.notify_all();
        Ok(())
    }

    fn close(&self) {
        let mut mic = self.mic.lock();
        mic.sink = None;
        mic.closed_after_open |= mic.opened;
        mic.opened = false;
        self.changed.notify_all();
    }

    fn is_gone(&self, _silence: Duration) -> bool {
        self.mic.lock().unplugged
    }
}

/// Plays a packet of [`FakeEncoder`] as a constant level.
struct FakeDecoder {
    channels: usize,
    samples: Vec<f32>,
}

impl OpusDecoder for FakeDecoder {
    fn decode(&mut self, packet: &[u8]) -> Option<&[f32]> {
        let level = f32::from(*packet.get(1)?) / 255.0;
        self.samples = vec![level; FRAME * self.channels];
        Some(&self.samples)
    }
}

pub(crate) fn opus_decoder(channels: u8) -> Option<Box<dyn OpusDecoder>> {
    Some(Box::new(FakeDecoder {
        channels: channels.into(),
        samples: Vec::new(),
    }))
}

/// Packets of the loudness of their first sample, marked as 20 ms of mono.
struct FakeEncoder;

/// The first byte of such a packet (RFC 6716, 3.1).
const MONO_20_MS: u8 = 31 << 3;

impl Encoder for FakeEncoder {
    fn lookahead(&self) -> u16 {
        312
    }

    fn encode(&mut self, frame: &[f32]) -> Option<Vec<u8>> {
        Some(vec![MONO_20_MS, (frame[0].abs() * 255.0) as u8, 0, 0])
    }
}

/// What the speakers were given to play.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Played {
    pub device: String,
    pub rate: u32,
    pub channels: u16,
    /// Samples per channel until the end.
    pub frames: u64,
}

#[derive(Default)]
struct Heard {
    streams: Vec<Played>,
    /// Of the stream that plays now.
    progress: Option<Arc<crate::playback::Progress>>,
    finish: bool,
    broken: bool,
}

#[derive(Default)]
pub struct FakeSpeakers {
    heard: Mutex<Heard>,
}

impl FakeSpeakers {
    pub fn streams(&self) -> Vec<Played> {
        self.heard.lock().streams.clone()
    }

    pub fn is_playing(&self) -> bool {
        self.heard.lock().progress.is_some()
    }

    /// The stream that plays has sounded for `millis` so far.
    pub fn heard(&self, millis: u64) {
        let heard = self.heard.lock();
        let rate = heard.streams.last().map_or(0, |s| u64::from(s.rate));
        if let Some(progress) = &heard.progress {
            progress.set(millis * rate / 1000);
        }
    }

    /// The stream that plays, or the next one, plays to its end.
    pub fn finish(&self) {
        self.heard.lock().finish = true;
    }

    /// Nothing plays from now on, as without a sound server.
    pub fn break_down(&self) {
        self.heard.lock().broken = true;
    }
}

impl Speakers for FakeSpeakers {
    fn play(&self, mut stream: Stream) -> Ended {
        if self.heard.lock().broken {
            return Ended::Failed;
        }
        let (mut samples, mut count) = (Vec::new(), 0);
        while (stream.source)(&mut samples) {
            count += samples.len() as u64;
        }
        {
            let mut heard = self.heard.lock();
            heard.streams.push(Played {
                device: stream.device,
                rate: stream.rate,
                channels: stream.channels,
                frames: count / u64::from(stream.channels),
            });
            heard.progress = Some(stream.progress);
        }
        let ended = loop {
            match stream.stopped.recv_timeout(Duration::from_millis(2)) {
                Err(RecvTimeoutError::Timeout) => {
                    if std::mem::take(&mut self.heard.lock().finish) {
                        break Ended::Finished;
                    }
                }
                _ => break Ended::Stopped,
            }
        };
        self.heard.lock().progress = None;
        ended
    }
}
