//! The pictures of a video attachment (GEL-271): a thread of its own reads
//! the video track, has the units decoded and shows each picture once the
//! sound's clock reaches it. It decodes no further ahead than a few
//! pictures and sleeps until the next one is due.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use parking_lot::Mutex;

use crate::Frame;
use crate::playback::Progress;
use crate::video::Unplayable;
use crate::video_file::{Timeline, Unit, VideoCodec, VideoTrack};

/// Decoded pictures that wait for their time, at most.
pub(crate) const AHEAD: usize = 3;
/// A picture larger than this is shown at this size.
pub(crate) const PLAYER_SIZE: (u32, u32) = (1920, 1080);

/// A picture out of a decoder, with the time of the unit it came with.
pub(crate) struct Decoded {
    pub(crate) frame: Frame,
    pub(crate) micros: i64,
}

/// Where a decoder puts its pictures, possibly on a thread of its own.
pub(crate) type PictureSink = Box<dyn FnMut(Decoded) + Send>;

/// Decodes the units of one video track, in decode order.
pub(crate) trait VideoDecode {
    /// False where the decoder refused the unit; it then waits for the next
    /// keyframe.
    fn decode(&mut self, unit: &Unit) -> bool;
}

/// Makes decoders for video tracks: the media core's, none in a build
/// without it, or a test's.
pub(crate) trait VideoDecoders: Send + Sync {
    /// Whether any video decodes here at all.
    fn available(&self) -> bool;

    /// A decoder whose pictures fit in `max` and go to `sink`; `None` where
    /// this system has none for `codec`. On Windows it is to be used on the
    /// thread that made it (Media Foundation joins that thread to COM).
    fn make(
        &self,
        codec: VideoCodec,
        max: (u32, u32),
        sink: PictureSink,
    ) -> Option<Box<dyn VideoDecode>>;
}

/// A build without the media core.
#[cfg(any(test, not(feature = "media")))]
pub(crate) struct NoVideoDecoders;

#[cfg(any(test, not(feature = "media")))]
impl VideoDecoders for NoVideoDecoders {
    fn available(&self) -> bool {
        false
    }

    fn make(&self, _: VideoCodec, _: (u32, u32), _: PictureSink) -> Option<Box<dyn VideoDecode>> {
        None
    }
}

#[cfg(feature = "media")]
mod core_decoders {
    use gelabber_media_core as core;

    use super::{Decoded, PictureSink, VideoCodec, VideoDecode, VideoDecoders};
    use crate::Frame;
    use crate::video_file::Unit;

    /// The media core's decoders: VP8, VP9 and AV1 everywhere, H.264 where
    /// the system has a decoder.
    pub(crate) struct CoreVideoDecoders;

    impl VideoDecoders for CoreVideoDecoders {
        fn available(&self) -> bool {
            true
        }

        fn make(
            &self,
            codec: VideoCodec,
            (width, height): (u32, u32),
            mut sink: PictureSink,
        ) -> Option<Box<dyn VideoDecode>> {
            let codec = match codec {
                VideoCodec::Vp8 => core::VideoCodec::Vp8,
                VideoCodec::Vp9 => core::VideoCodec::Vp9,
                VideoCodec::H264 => core::VideoCodec::H264,
                VideoCodec::Av1 => core::VideoCodec::Av1,
            };
            let limits = core::VideoSinkLimits {
                max_width: width,
                max_height: height,
                max_fps: 0,
            };
            let sink: core::VideoSink = Box::new(move |frame: &core::VideoFrame<'_>| {
                let copy = Frame {
                    width: frame.width,
                    height: frame.height,
                    y: frame.y.to_vec(),
                    u: frame.u.to_vec(),
                    v: frame.v.to_vec(),
                    stride_y: frame.stride_y as u32,
                    stride_u: frame.stride_u as u32,
                    stride_v: frame.stride_v as u32,
                    rotation: frame.rotation,
                    serial: 0,
                };
                sink(Decoded {
                    frame: copy,
                    micros: frame.timestamp_us,
                });
            });
            match core::VideoDecoder::new(codec, limits, sink) {
                Ok(decoder) => Some(Box::new(decoder)),
                Err(error) => {
                    tracing::info!("no decoder for {codec:?}: {error}");
                    None
                }
            }
        }
    }

    impl VideoDecode for core::VideoDecoder {
        fn decode(&mut self, unit: &Unit) -> bool {
            core::VideoDecoder::decode(self, &unit.data, unit.micros, unit.keyframe).is_ok()
        }
    }
}

/// The decoders of this build.
pub(crate) fn system_decoders() -> Arc<dyn VideoDecoders> {
    #[cfg(feature = "media")]
    return Arc::new(core_decoders::CoreVideoDecoders);
    #[cfg(not(feature = "media"))]
    Arc::new(NoVideoDecoders)
}

/// Counts up with every picture shown anywhere ([`Frame::serial`]).
pub(crate) fn next_serial() -> u64 {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    SERIAL.fetch_add(1, Ordering::Relaxed) + 1
}

/// The decoded pictures that wait for their time, in the order they are
/// shown.
#[derive(Default)]
struct Waiting {
    timeline: Timeline,
    pictures: VecDeque<(i64, Frame)>,
}

/// Shows a video's pictures from `from` milliseconds on, each once `clock`
/// (which counts from `from`) reaches it, on a thread of its own, which
/// ends once the clock ended ([`Progress::end`]) or `show` returns false;
/// a `still` only shows the picture at `from`. Fails before that thread
/// decodes anything if there is no decoder for the track.
pub(crate) fn start(
    mut track: VideoTrack,
    decoders: Arc<dyn VideoDecoders>,
    from: u64,
    clock: Arc<Progress>,
    still: bool,
    show: impl FnMut(Frame) -> bool + Send + 'static,
) -> Result<JoinHandle<()>, Unplayable> {
    if !decoders.available() {
        return Err(Unplayable::NoMediaCore);
    }
    let (made, maker) = mpsc::sync_channel(1);
    let turn = track.rotation();
    let thread = std::thread::spawn(move || {
        let waiting = Arc::new(Mutex::new(Waiting::default()));
        let sink = {
            let (waiting, clock) = (waiting.clone(), clock.clone());
            Box::new(move |decoded: Decoded| {
                let mut frame = decoded.frame;
                frame.rotation = (frame.rotation + turn) % 360;
                let mut waiting = waiting.lock();
                let at = waiting.timeline.shown_at(decoded.micros);
                // In order even where a decoder starting afresh is not.
                let place = waiting.pictures.partition_point(|(t, _)| *t <= at);
                waiting.pictures.insert(place, (at, frame));
                drop(waiting);
                clock.wake();
            })
        };
        // Made and used on this thread (COM on Windows).
        let decoder = decoders.make(track.codec(), PLAYER_SIZE, sink);
        let _ = made.send(decoder.is_some());
        let Some(mut decoder) = decoder else { return };
        track.seek(millis_to_micros(from));
        let mut show = show;
        let mut show = |frame| show(frame) && !still;
        run(&mut track, &mut *decoder, &waiting, from, &clock, &mut show);
    });
    if maker.recv() == Ok(true) {
        Ok(thread)
    } else {
        let _ = thread.join();
        Err(Unplayable::Codec)
    }
}

fn millis_to_micros(millis: u64) -> i64 {
    i64::try_from(millis.saturating_mul(1000)).unwrap_or(i64::MAX)
}

fn run(
    track: &mut VideoTrack,
    decoder: &mut dyn VideoDecode,
    waiting: &Mutex<Waiting>,
    from: u64,
    clock: &Progress,
    show: &mut dyn FnMut(Frame) -> bool,
) {
    let mut first = true;
    let mut ended = false;
    loop {
        let mark = clock.mark();
        let now = millis_to_micros(from + clock.millis());
        let mut queue = waiting.lock();
        // The picture on screen at `now` is the last one due by then.
        while queue.pictures.len() > 1 && queue.pictures[1].0 <= now {
            queue.pictures.pop_front();
        }
        let next = queue.pictures.front().map(|(at, _)| *at);
        let due = match next {
            // Right at the start only once it is known that no later one
            // is due as well; before the first picture, the first at once.
            Some(at) if first => at > now || queue.pictures.len() > 1 || ended,
            Some(at) => at <= now,
            None => false,
        };
        if due {
            let (_, frame) = queue.pictures.pop_front().expect("a picture is due");
            drop(queue);
            if !show(frame) {
                return;
            }
            first = false;
            continue;
        }
        let count = queue.pictures.len();
        drop(queue);
        if first && ended && count == 0 {
            // Nothing from here on.
            return;
        }
        if count < AHEAD && !ended {
            match track.next() {
                Some(unit) => {
                    waiting.lock().timeline.sent(unit.micros);
                    decoder.decode(&unit);
                }
                None => ended = true,
            }
            continue;
        }
        // Until the next picture is due, or the clock moves without one
        // (speakers that say how far they are), or a picture comes.
        let until = next.and_then(|at| {
            let ahead = u64::try_from(at - now).unwrap_or(0);
            clock.wall(Duration::from_micros(ahead))
        });
        if !clock.wait(mark, until) {
            return;
        }
    }
}
