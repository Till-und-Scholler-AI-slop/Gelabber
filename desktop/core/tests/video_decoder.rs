//! The video of a file, outside any call ([`VideoDecoder`]), on the fixtures
//! in tests/fixtures/video (made by make.sh there): 16 units of a 192x108
//! picture, keyframes at 0 and 8, in each codec. H264 has two B-frames
//! between its P-frames, so its pictures come out in another order than its
//! units go in; it runs where the system has an H264 decoder, and
//! GELABBER_EXPECT_H264=1 demands one, as in the loopback call.

mod common;

use gelabber_media_core::{VideoCodec, VideoDecoder, VideoFrame, VideoSinkLimits};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver},
    },
    time::Duration,
};

const SIZE: (u32, u32) = (192, 108);
const UNITS: usize = 16;
const KEYFRAMES: [usize; 2] = [0, 8];
/// Longer than any decoder needs for a picture, under emulation too.
const PATIENCE: Duration = Duration::from_secs(30);

/// A unit's timestamp: 10 fps, away from 0, a frame's default.
fn timestamp(unit: usize) -> i64 {
    1_000_000 + unit as i64 * 100_000
}

/// IVF: a file header, then each frame behind its size (4 bytes, little
/// endian) and timestamp (8 bytes).
fn ivf(file: &'static [u8]) -> Vec<&'static [u8]> {
    assert_eq!(&file[..4], b"DKIF");
    let mut rest = &file[usize::from(u16::from_le_bytes([file[6], file[7]]))..];
    let mut frames = Vec::new();
    while !rest.is_empty() {
        let size = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
        frames.push(&rest[12..12 + size]);
        rest = &rest[12 + size..];
    }
    frames
}

/// The start of each NAL unit's header in an Annex B stream.
fn nal_starts(stream: &[u8]) -> Vec<usize> {
    (3..stream.len())
        .filter(|&at| stream[at - 3..at] == [0, 0, 1])
        .collect()
}

/// Annex B access units: each from its delimiter (NAL type 9) on, with the
/// start code's leading zero.
fn access_units(stream: &'static [u8]) -> Vec<&'static [u8]> {
    let mut starts: Vec<usize> = nal_starts(stream)
        .into_iter()
        .filter(|&at| stream[at] & 0x1f == 9)
        .map(|at| {
            if at >= 4 && stream[at - 4] == 0 {
                at - 4
            } else {
                at - 3
            }
        })
        .collect();
    starts.push(stream.len());
    starts.windows(2).map(|w| &stream[w[0]..w[1]]).collect()
}

/// Whether a unit decodes on its own, from its bitstream.
fn is_keyframe(codec: VideoCodec, unit: &[u8]) -> bool {
    match codec {
        // The frame tag's lowest bit: 0 for a key frame.
        VideoCodec::Vp8 => unit[0] & 1 == 0,
        // Profile 0's uncompressed header: frame marker, profile,
        // show_existing_frame, then frame_type 0 for a key frame. A
        // superframe's first frame decides.
        VideoCodec::Vp9 => unit[0] >> 6 == 2 && unit[0] & 0x0c == 0,
        // The first frame (header) OBU: show_existing_frame 0, frame_type 0.
        VideoCodec::Av1 => {
            let mut at = 0;
            loop {
                let header = unit[at];
                let kind = (header >> 3) & 0x0f;
                at += 1 + usize::from(header & 0x04 != 0);
                let (mut size, mut shift) = (0usize, 0);
                loop {
                    let byte = unit[at];
                    at += 1;
                    size |= usize::from(byte & 0x7f) << shift;
                    shift += 7;
                    if byte & 0x80 == 0 {
                        break;
                    }
                }
                if kind == 3 || kind == 6 {
                    return unit[at] & 0xe0 == 0;
                }
                at += size;
            }
        }
        // An IDR slice (NAL type 5).
        VideoCodec::H264 => nal_starts(unit).iter().any(|&at| unit[at] & 0x1f == 5),
    }
}

/// The fixture's units, checked against what make.sh says of them.
fn fixture(codec: VideoCodec) -> Vec<&'static [u8]> {
    let units = match codec {
        VideoCodec::Vp8 => ivf(include_bytes!("fixtures/video/vp8.ivf")),
        VideoCodec::Vp9 => ivf(include_bytes!("fixtures/video/vp9.ivf")),
        VideoCodec::Av1 => ivf(include_bytes!("fixtures/video/av1.ivf")),
        VideoCodec::H264 => access_units(include_bytes!("fixtures/video/h264.264")),
    };
    assert_eq!(units.len(), UNITS, "{codec:?} units");
    let keyframes: Vec<usize> = (0..UNITS)
        .filter(|&index| is_keyframe(codec, units[index]))
        .collect();
    assert_eq!(keyframes, KEYFRAMES, "{codec:?} keyframes");
    units
}

/// What the sink saw of a picture.
#[derive(Debug)]
struct Picture {
    timestamp_us: i64,
    size: (u32, u32),
    source: (u32, u32),
    /// The frame's number in display order, from its top left corner
    /// (make.sh): luma 16 + 14 * (7n mod 16).
    shown: Option<usize>,
    /// The luma spans more than a flat grey: testsrc2's colour bars.
    varied: bool,
}

impl Picture {
    fn of(frame: &VideoFrame<'_>) -> Self {
        let (width, height) = (frame.width as usize, frame.height as usize);
        // The middle of the 32x32 corner of 192x108, scaled as the picture.
        let (columns, rows) = (
            width * 8 / 192..width * 24 / 192,
            height * 8 / 108..height * 24 / 108,
        );
        let corner: Vec<u32> = rows
            .flat_map(|row| {
                columns
                    .clone()
                    .map(move |column| row * frame.stride_y + column)
            })
            .map(|at| u32::from(frame.y[at]))
            .collect();
        let luma = corner.iter().sum::<u32>() as f64 / corner.len() as f64;
        let step = (luma - 16.0) / 14.0;
        let shown = (step.round() - step).abs() < 0.4 && (0.0..16.0).contains(&step.round());
        let (low, high) = (frame.y.iter().min(), frame.y.iter().max());
        Self {
            timestamp_us: frame.timestamp_us,
            size: (frame.width, frame.height),
            source: (frame.source_width, frame.source_height),
            shown: shown.then(|| 7 * step.round() as usize % 16),
            varied: high.zip(low).is_some_and(|(high, low)| high - low > 100),
        }
    }
}

/// A decoder whose pictures arrive at the receiver; `None` where this
/// system has no H264 decoder and nothing demands one.
fn start(codec: VideoCodec, limits: VideoSinkLimits) -> Option<(VideoDecoder, Receiver<Picture>)> {
    let (sender, pictures) = mpsc::channel();
    let sink = Box::new(move |frame: &VideoFrame<'_>| {
        let _ = sender.send(Picture::of(frame));
    });
    match VideoDecoder::new(codec, limits, sink) {
        Ok(decoder) => Some((decoder, pictures)),
        Err(error) if codec == VideoCodec::H264 && !h264_demanded() => {
            eprintln!("skipped: no H264 decoder on this system ({error})");
            None
        }
        Err(error) => panic!("{codec:?} decoder: {error}"),
    }
}

fn h264_demanded() -> bool {
    let var = |name| std::env::var(name).ok();
    let decoder = var("GELABBER_EXPECT_ENCODER").or_else(|| var("GELABBER_EXPECT_DECODER"));
    common::h264_demanded_by(var("GELABBER_EXPECT_H264").as_deref(), decoder.as_deref()).is_some()
}

/// Decodes `units` (fixture indices) with their timestamps, then the
/// fixture once more with later ones, which pushes out what a decoder holds
/// back (H264's B-frames). Returns the pictures of `units` in the order they
/// came, once all of `wanted` are there.
fn decode(
    decoder: &mut VideoDecoder,
    pictures: &Receiver<Picture>,
    codec: VideoCodec,
    units: &[usize],
    wanted: &[usize],
) -> Vec<Picture> {
    let data = fixture(codec);
    for &index in units {
        decoder
            .decode(
                data[index],
                timestamp(index),
                is_keyframe(codec, data[index]),
            )
            .unwrap_or_else(|error| panic!("{codec:?} unit {index}: {error}"));
    }
    for (index, unit) in data.iter().enumerate() {
        decoder
            .decode(unit, timestamp(UNITS + index), KEYFRAMES.contains(&index))
            .unwrap();
    }
    let mut seen = Vec::new();
    while !wanted.iter().all(|&index| {
        seen.iter()
            .any(|p: &Picture| p.timestamp_us == timestamp(index))
    }) {
        let picture = pictures.recv_timeout(PATIENCE).unwrap_or_else(|_| {
            panic!("{codec:?}: no picture for some of {wanted:?}; came {seen:?}")
        });
        if picture.timestamp_us < timestamp(UNITS) {
            seen.push(picture);
        }
    }
    seen
}

/// Each unit yields one picture, in display order, at the stream's size.
/// The timestamps that come back are the units' ones, each once.
fn plays(codec: VideoCodec) {
    let Some((mut decoder, pictures)) = start(codec, VideoSinkLimits::default()) else {
        return;
    };
    let all: Vec<usize> = (0..UNITS).collect();
    let seen = decode(&mut decoder, &pictures, codec, &all, &all);
    let shown: Vec<Option<usize>> = seen.iter().map(|p| p.shown).collect();
    let in_order: Vec<Option<usize>> = (0..UNITS).map(Some).collect();
    assert_eq!(shown, in_order, "{codec:?}: pictures in display order");
    let mut timestamps: Vec<i64> = seen.iter().map(|p| p.timestamp_us).collect();
    timestamps.sort_unstable();
    let submitted: Vec<i64> = (0..UNITS).map(timestamp).collect();
    assert_eq!(timestamps, submitted, "{codec:?}: timestamps");
    for picture in &seen {
        assert_eq!(picture.size, SIZE, "{codec:?}: {picture:?}");
        assert_eq!(picture.source, SIZE, "{codec:?}: {picture:?}");
        assert!(picture.varied, "{codec:?}: a flat picture {picture:?}");
    }
}

#[test]
fn vp8_plays_each_unit() {
    plays(VideoCodec::Vp8);
}

#[test]
fn vp9_plays_each_unit() {
    plays(VideoCodec::Vp9);
}

#[test]
fn av1_plays_each_unit() {
    plays(VideoCodec::Av1);
}

/// B-frames: the pictures come out in display order, not in the units'.
#[test]
fn h264_with_b_frames_plays_each_unit() {
    plays(VideoCodec::H264);
}

/// The sink's limits scale a picture down, aspect kept, to even sides.
#[test]
fn pictures_are_scaled_down_to_the_limits() {
    for codec in [VideoCodec::Vp9, VideoCodec::H264] {
        let limits = VideoSinkLimits {
            max_width: 100,
            max_height: 100,
            max_fps: 0,
        };
        let Some((mut decoder, pictures)) = start(codec, limits) else {
            continue;
        };
        let all: Vec<usize> = (0..UNITS).collect();
        let seen = decode(&mut decoder, &pictures, codec, &all, &all);
        let shown: Vec<Option<usize>> = seen.iter().map(|p| p.shown).collect();
        assert_eq!(
            shown,
            all.iter().copied().map(Some).collect::<Vec<_>>(),
            "{codec:?}"
        );
        for picture in seen {
            // 192x108 within 100x100: 100x56.25, to even sides.
            assert_eq!(picture.size, (100, 56), "{codec:?}: {picture:?}");
            assert_eq!(picture.source, SIZE, "{codec:?}: {picture:?}");
            assert!(picture.varied, "{codec:?}: a flat picture {picture:?}");
        }
    }
}

/// After a unit of noise, which the decoder refuses or turns into some
/// picture, the stream goes on from the next keyframe: dav1d, for one,
/// refuses every unit after it until it starts afresh.
#[test]
fn after_a_broken_unit_the_next_keyframe_plays() {
    for codec in [
        VideoCodec::Vp8,
        VideoCodec::Vp9,
        VideoCodec::Av1,
        VideoCodec::H264,
    ] {
        let Some((mut decoder, pictures)) = start(codec, VideoSinkLimits::default()) else {
            continue;
        };
        let data = fixture(codec);
        for (index, unit) in data.iter().enumerate().take(4) {
            decoder.decode(unit, timestamp(index), index == 0).unwrap();
        }
        // A unit of the right kind whose content is noise.
        let mut broken = data[5][..data[5].len().min(16)].to_vec();
        broken.extend((0..400u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 13) as u8));
        let refused = decoder.decode(&broken, timestamp(4), false).is_err();
        let rest: Vec<usize> = (KEYFRAMES[1]..UNITS).collect();
        let seen = decode(&mut decoder, &pictures, codec, &rest, &rest);
        let mut timestamps: Vec<i64> = seen.iter().map(|p| p.timestamp_us).collect();
        timestamps.sort_unstable();
        timestamps.dedup();
        assert_eq!(
            timestamps.len(),
            seen.len(),
            "{codec:?}: a timestamp twice (refused: {refused}) in {seen:?}"
        );
        let shown: Vec<usize> = seen.iter().filter_map(|p| p.shown).collect();
        assert!(
            shown.ends_with(&rest),
            "{codec:?}: the second keyframe's pictures in display order (refused: {refused}) in {seen:?}"
        );
    }
}

/// Once the decoder is dropped, its sink is gone and not called again,
/// also with pictures still inside the decoder (GStreamer's pipeline).
#[test]
fn a_dropped_decoder_calls_its_sink_no_more() {
    for codec in [VideoCodec::H264, VideoCodec::Vp8] {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let sink = Box::new(move |_: &VideoFrame<'_>| {
            counted.fetch_add(1, Ordering::SeqCst);
        });
        let mut decoder = match VideoDecoder::new(codec, VideoSinkLimits::default(), sink) {
            Ok(decoder) => decoder,
            Err(_) if codec == VideoCodec::H264 && !h264_demanded() => continue,
            Err(error) => panic!("{codec:?} decoder: {error}"),
        };
        let data = fixture(codec);
        for (index, unit) in data.iter().enumerate() {
            decoder
                .decode(unit, timestamp(index), KEYFRAMES.contains(&index))
                .unwrap();
        }
        drop(decoder);
        let at_drop = calls.load(Ordering::SeqCst);
        assert_eq!(Arc::strong_count(&calls), 1, "{codec:?}: the sink lives on");
        // Another decoder plays the whole stream meanwhile, as long as the
        // first one would have needed for what it held.
        let (mut other, pictures) = start(codec, VideoSinkLimits::default()).unwrap();
        let all: Vec<usize> = (0..UNITS).collect();
        decode(&mut other, &pictures, codec, &all, &all);
        assert_eq!(calls.load(Ordering::SeqCst), at_drop, "{codec:?}");
    }
}

/// A stream starts at a keyframe: a unit before the first one is refused,
/// and the keyframe still plays.
#[test]
fn a_stream_starts_at_a_keyframe() {
    let (mut decoder, pictures) = start(VideoCodec::Vp8, VideoSinkLimits::default()).unwrap();
    let data = fixture(VideoCodec::Vp8);
    assert!(decoder.decode(data[1], timestamp(1), false).is_err());
    let seen = decode(&mut decoder, &pictures, VideoCodec::Vp8, &[0], &[0]);
    assert_eq!(seen.iter().map(|p| p.shown).collect::<Vec<_>>(), [Some(0)]);
}
