//! Stand-ins for the devices of voice messages and videos: a microphone that
//! says what a test has it say, loudspeakers that play as far as a test lets
//! them, and video decoders whose pictures name their time.

use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};

use crate::Frame;
use crate::audio_file::OpusDecoder;
use crate::ogg_opus::FRAME;
use crate::pictures::{Decoded, PictureSink, VideoDecode, VideoDecoders};
use crate::playback::{Ended, Source, Speakers, Stream};
use crate::recorder::{CaptureSink, Encoder, Microphone};
use crate::video_file::{Unit, VideoCodec};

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
    /// Streams are read as far as [`FakeSpeakers::read`] reads, not whole.
    held: bool,
    /// Of the stream that plays now, while held.
    source: Option<Source>,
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

    /// The streams from now on are read only as far as [`Self::read`]
    /// reads, as they play; their `frames` stay 0.
    pub fn hold(&self) {
        self.heard.lock().held = true;
    }

    /// At least `count` samples more of the held stream that plays, fewer
    /// at its end.
    pub fn read(&self, count: usize) -> Vec<i16> {
        let mut heard = self.heard.lock();
        let (mut samples, mut next) = (Vec::new(), Vec::new());
        if let Some(source) = &mut heard.source {
            while samples.len() < count && source(&mut next) {
                samples.append(&mut next);
            }
        }
        samples
    }
}

impl Speakers for FakeSpeakers {
    fn play(&self, stream: Stream) -> Ended {
        if self.heard.lock().broken {
            return Ended::Failed;
        }
        let (mut samples, mut count) = (Vec::new(), 0);
        let mut source = Some(stream.source);
        if !self.heard.lock().held {
            let source = source.as_mut().expect("the stream's");
            while source(&mut samples) {
                count += samples.len() as u64;
            }
        }
        {
            let mut heard = self.heard.lock();
            if heard.held {
                heard.source = source.take();
            }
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
        let mut heard = self.heard.lock();
        (heard.progress, heard.source) = (None, None);
        ended
    }
}

#[derive(Default)]
struct FakeVideo {
    no_h264: bool,
    /// As a build without the media core: no video plays.
    no_core: bool,
    /// Decoders made and not dropped.
    running: usize,
    /// Units decoded, by every decoder.
    units: usize,
}

#[derive(Default)]
struct FakeVideoShared {
    video: Mutex<FakeVideo>,
    changed: Condvar,
}

/// Video decoders that put out a picture for every unit at once, a tiny one
/// whose first bytes name the unit's time ([`picture_micros`]).
#[derive(Default)]
pub struct FakeVideoDecoders(Arc<FakeVideoShared>);

impl FakeVideoDecoders {
    /// From now on this system has no H.264 decoder.
    pub fn without_h264(&self) {
        self.0.video.lock().no_h264 = true;
    }

    /// From now on there is no decoder at all, as in a build without the
    /// media core.
    pub fn without_media_core(&self) {
        self.0.video.lock().no_core = true;
    }

    /// The decoders made and not dropped: a video that is not playing has
    /// none.
    pub fn running(&self) -> usize {
        self.0.video.lock().running
    }

    #[track_caller]
    pub fn wait_running(&self, count: usize) {
        let mut video = self.0.video.lock();
        while video.running != count {
            let late = self.0.changed.wait_for(&mut video, PATIENCE).timed_out();
            assert!(!late, "{} decoders run, not {count}", video.running);
        }
    }

    /// The units decoded so far.
    pub fn units(&self) -> usize {
        self.0.video.lock().units
    }
}

/// The time of the unit a picture of [`FakeVideoDecoders`] came from, in
/// microseconds.
pub fn picture_micros(frame: &Frame) -> i64 {
    let bytes = frame.y[..8].try_into().expect("a fake picture");
    i64::from_le_bytes(bytes)
}

impl VideoDecoders for FakeVideoDecoders {
    fn available(&self) -> bool {
        !self.0.video.lock().no_core
    }

    fn make(
        &self,
        codec: VideoCodec,
        _max: (u32, u32),
        sink: PictureSink,
    ) -> Option<Box<dyn VideoDecode>> {
        let mut video = self.0.video.lock();
        if video.no_h264 && codec == VideoCodec::H264 {
            return None;
        }
        video.running += 1;
        self.0.changed.notify_all();
        Some(Box::new(FakeVideoDecoder {
            shared: self.0.clone(),
            sink,
        }))
    }
}

struct FakeVideoDecoder {
    shared: Arc<FakeVideoShared>,
    sink: PictureSink,
}

impl VideoDecode for FakeVideoDecoder {
    fn decode(&mut self, unit: &Unit) -> bool {
        self.shared.video.lock().units += 1;
        // 16 x 12 in I420.
        let mut y = vec![128; 16 * 12];
        y[..8].copy_from_slice(&unit.micros.to_le_bytes());
        let frame = Frame {
            width: 16,
            height: 12,
            y,
            u: vec![128; 8 * 6],
            v: vec![128; 8 * 6],
            stride_y: 16,
            stride_u: 8,
            stride_v: 8,
            rotation: 0,
            serial: 0,
        };
        (self.sink)(Decoded {
            frame,
            micros: unit.micros,
        });
        true
    }
}

impl Drop for FakeVideoDecoder {
    fn drop(&mut self) {
        self.shared.video.lock().running -= 1;
        self.shared.changed.notify_all();
    }
}
