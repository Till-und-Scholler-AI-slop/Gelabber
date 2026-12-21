//! Reads the video track of a file for playing: its units one at a time in
//! decode order, as the media core's decoder takes them, and a place to jump
//! to. Symphonia takes the container apart; what it does not say about the
//! frames (which one is a keyframe, H.264 in the form a decoder takes) is
//! read from the frames themselves.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::io::{self, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};

use symphonia::core::codecs::video::VideoCodecParameters;
use symphonia::core::codecs::video::well_known::extra_data::VIDEO_EXTRA_DATA_ID_AVC_DECODER_CONFIG;
use symphonia::core::codecs::video::well_known::{
    CODEC_ID_AV1, CODEC_ID_H264, CODEC_ID_VP8, CODEC_ID_VP9,
};
use symphonia::core::errors::Result as SymphoniaResult;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::packet::Packet;
use symphonia::core::units::{TimeBase, Timestamp};

/// A unit whose frame has not come back from the decoder this long after a
/// later one did is lost (see [`Timeline`]).
const LOST_AFTER_MICROS: i64 = 1_000_000;

/// A video codec the media core decodes; mirrors its `VideoCodec`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VideoCodec {
    Vp8,
    Vp9,
    H264,
    Av1,
}

/// Why a file does not open as a video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenError {
    /// No container Symphonia reads, or one without a video track.
    NoVideo,
    /// A video track in a codec the media core does not decode.
    Codec,
    /// The file breaks off or is damaged before its first keyframe.
    Damaged,
}

/// What the decoder gets for one frame.
#[derive(Debug)]
pub(crate) struct Unit {
    /// H.264 in Annex B with SPS and PPS in front of each keyframe, a VP8
    /// frame, a VP9 frame or superframe, an AV1 temporal unit.
    pub(crate) data: Vec<u8>,
    /// The container's time of the frame: the decode time in MP4, which
    /// Symphonia reads without the offsets to the presentation time, the
    /// presentation time in Matroska. [`Timeline`] makes either the time
    /// the frame is shown.
    pub(crate) micros: i64,
    /// Decodable on its own.
    pub(crate) keyframe: bool,
}

/// The video track of a file, from one place on.
pub(crate) struct VideoTrack {
    /// `None` once the file could not be read again from its start.
    reader: Option<Box<dyn FormatReader>>,
    track: u32,
    base: TimeBase,
    bitstream: Bitstream,
    size: (u32, u32),
    /// Clockwise degrees to turn its pictures for display (MP4 only).
    rotation: u32,
    millis: u64,
    has_audio: bool,
    /// When the keyframes come, on the track's clock, in decode order.
    keyframes: Vec<i64>,
    /// The packet a seek found, to come next.
    ahead: Option<Packet>,
}

impl VideoTrack {
    /// Reads the file once to the end to learn where its keyframes are,
    /// then stands at its start.
    pub(crate) fn open(mut source: Box<dyn MediaSource>) -> Result<Self, OpenError> {
        let rotation = if source.is_seekable() {
            // The source may panic over a damaged file, as with Symphonia.
            let read = || Ok(crate::mp4_rotation::read(&mut *source));
            let rotation = match guarded(read) {
                Guarded::Done(rotation) => rotation,
                Guarded::Failed | Guarded::Panicked => 0,
            };
            source
                .seek(SeekFrom::Start(0))
                .map_err(|_| OpenError::Damaged)?;
            rotation
        } else {
            0
        };
        let source = MediaSourceStream::new(source, Default::default());
        let mut reader = match guarded(|| probe(source)) {
            Guarded::Done(reader) => reader,
            Guarded::Failed => return Err(OpenError::NoVideo),
            Guarded::Panicked => return Err(OpenError::Damaged),
        };
        let track = reader
            .default_track(TrackType::Video)
            .ok_or(OpenError::NoVideo)?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.video())
            .ok_or(OpenError::NoVideo)?;
        let bitstream = Bitstream::new(params).ok_or(OpenError::Codec)?;
        let size = (
            params.width.map_or(0, u32::from),
            params.height.map_or(0, u32::from),
        );
        let (id, base) = (track.id, track.time_base.ok_or(OpenError::Damaged)?);
        let has_audio = reader.default_track(TrackType::Audio).is_some();

        // The pass stops where the file breaks off; what came before plays.
        let mut keyframes = Vec::new();
        let mut end = None;
        while let Guarded::Done(Some(packet)) = guarded(|| reader.next_packet()) {
            if packet.track_id != id {
                continue;
            }
            if bitstream.keyframe(&packet.data) {
                keyframes.push(packet.pts.get());
            }
            let ends = packet.pts.saturating_add(packet.dur).get();
            end = end.max(Some(ends));
        }
        if keyframes.is_empty() {
            return Err(OpenError::Damaged);
        }
        let millis = end.map_or(0, |end| {
            let time = base.calc_time_saturating(Timestamp::new(end));
            u64::try_from(time.as_millis()).unwrap_or(0)
        });
        let reader = rewind(reader).ok_or(OpenError::Damaged)?;
        Ok(Self {
            reader: Some(reader),
            track: id,
            base,
            bitstream,
            size,
            rotation,
            millis,
            has_audio,
            keyframes,
            ahead: None,
        })
    }

    pub(crate) fn codec(&self) -> VideoCodec {
        self.bitstream.codec()
    }

    /// Width and height in pixels, as the container says.
    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Clockwise degrees to turn its pictures for display: 0, 90, 180 or
    /// 270, as an MP4's track header says (an upright phone video).
    pub(crate) fn rotation(&self) -> u32 {
        self.rotation
    }

    /// How long the video plays: to the end of its last frame that could be
    /// read.
    pub(crate) fn millis(&self) -> u64 {
        self.millis
    }

    /// Whether the file has a sound track too, for `AudioFile`.
    pub(crate) fn has_audio(&self) -> bool {
        self.has_audio
    }

    /// The next unit in decode order; `None` at the end, or where the file
    /// breaks off.
    pub(crate) fn next(&mut self) -> Option<Unit> {
        let packet = match self.ahead.take() {
            Some(packet) => packet,
            None => self.read()?,
        };
        let keyframe = self.bitstream.keyframe(&packet.data);
        Some(Unit {
            micros: self.micros(packet.pts.get()),
            data: self.bitstream.unit(packet.data, keyframe),
            keyframe,
        })
    }

    /// Goes to the keyframe at or before `micros`, the first one if there is
    /// none before; returns its time. The next unit is that keyframe.
    /// `None` if the file cannot be read there any more.
    pub(crate) fn seek(&mut self, micros: i64) -> Option<i64> {
        let before = self
            .keyframes
            .partition_point(|key| self.micros(*key) <= micros);
        let key = self.keyframes[before.saturating_sub(1)];
        self.ahead = None;
        // Symphonia 0.6.1 does not always land there: its Matroska reader
        // seeks only forward in a file without Cues and stops at the frame
        // before; its seek over Cues fails or lands elsewhere; its MP4
        // reader reads nothing more once it reached the end. So the units
        // up to the keyframe are skipped, and where it is not found that
        // way, the file is read again from its start.
        let to = SeekTo::Timestamp {
            ts: Timestamp::new(key),
            track_id: self.track,
        };
        let reader = self.reader.as_mut()?;
        let seeked = matches!(
            guarded(|| reader.seek(SeekMode::Accurate, to)),
            Guarded::Done(_)
        );
        if !(seeked && self.read_to(key)) {
            self.reader = rewind(self.reader.take()?);
            if !self.read_to(key) {
                return None;
            }
        }
        Some(self.micros(key))
    }

    /// Reads up to the packet at `key` and keeps it to come next; false if
    /// the file is past it or ends before it.
    fn read_to(&mut self, key: i64) -> bool {
        while let Some(packet) = self.read() {
            match packet.pts.get() {
                at if at < key => {}
                at if at == key => {
                    self.ahead = Some(packet);
                    return true;
                }
                _ => return false,
            }
        }
        false
    }

    /// The next packet of the video track.
    fn read(&mut self) -> Option<Packet> {
        let reader = self.reader.as_mut()?;
        loop {
            match guarded(|| reader.next_packet()) {
                Guarded::Done(Some(packet)) if packet.track_id == self.track => {
                    return Some(packet);
                }
                Guarded::Done(Some(_)) => {}
                _ => return None,
            }
        }
    }

    fn micros(&self, ticks: i64) -> i64 {
        let time = self.base.calc_time_saturating(Timestamp::new(ticks));
        i64::try_from(time.as_micros()).unwrap_or(i64::MAX)
    }
}

/// The start of a file whose whole length is known, such as a download not
/// yet done. Symphonia's MP4 reader takes no frames from a file that ends
/// inside its media data, so this tells the whole length; reading past the
/// start finds the end there.
pub(crate) struct Partial<S> {
    source: S,
    length: u64,
}

impl<S: MediaSource> Partial<S> {
    pub(crate) fn new(source: S, length: u64) -> Self {
        Self { source, length }
    }
}

impl<S: MediaSource> Read for Partial<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.source.read(buf)
    }
}

impl<S: MediaSource> Seek for Partial<S> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match to {
            SeekFrom::End(delta) => {
                let at = self.length.checked_add_signed(delta);
                let at = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
                self.source.seek(SeekFrom::Start(at))
            }
            to => self.source.seek(to),
        }
    }
}

impl<S: MediaSource> MediaSource for Partial<S> {
    fn is_seekable(&self) -> bool {
        self.source.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.length)
    }
}

fn probe(source: MediaSourceStream<'static>) -> SymphoniaResult<Box<dyn FormatReader>> {
    symphonia::default::get_probe().probe(
        &Hint::new(),
        source,
        Default::default(),
        Default::default(),
    )
}

/// The same file, read again from its start, where Symphonia's seek does
/// not get to.
fn rewind(reader: Box<dyn FormatReader>) -> Option<Box<dyn FormatReader>> {
    let again = || {
        let mut source = reader.into_inner();
        source.seek(SeekFrom::Start(0))?;
        probe(source)
    };
    match guarded(again) {
        Guarded::Done(reader) => Some(reader),
        _ => None,
    }
}

enum Guarded<T> {
    Done(T),
    Failed,
    Panicked,
}

/// Runs a call into Symphonia, which panics over some damaged files; and
/// this one may be anybody's.
fn guarded<T>(work: impl FnOnce() -> SymphoniaResult<T>) -> Guarded<T> {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Ok(value)) => Guarded::Done(value),
        Ok(Err(_)) => Guarded::Failed,
        Err(_) => Guarded::Panicked,
    }
}

/// What a codec's frames need to be told apart and handed to the decoder.
enum Bitstream {
    /// Length-prefixed NAL units (AVCC), and the SPS and PPS that go in
    /// front of a keyframe in Annex B.
    H264 {
        length_size: usize,
        parameter_sets: Vec<u8>,
    },
    Vp8,
    Vp9,
    Av1,
}

const START_CODE: [u8; 4] = [0, 0, 0, 1];

impl Bitstream {
    fn new(params: &VideoCodecParameters) -> Option<Self> {
        match params.codec {
            CODEC_ID_H264 => {
                let extra = params.extra_data.iter();
                let mut avc = extra.filter(|e| e.id == VIDEO_EXTRA_DATA_ID_AVC_DECODER_CONFIG);
                avcc(&avc.next()?.data)
            }
            CODEC_ID_VP8 => Some(Self::Vp8),
            CODEC_ID_VP9 => Some(Self::Vp9),
            CODEC_ID_AV1 => Some(Self::Av1),
            _ => None,
        }
    }

    fn codec(&self) -> VideoCodec {
        match self {
            Self::H264 { .. } => VideoCodec::H264,
            Self::Vp8 => VideoCodec::Vp8,
            Self::Vp9 => VideoCodec::Vp9,
            Self::Av1 => VideoCodec::Av1,
        }
    }

    fn keyframe(&self, data: &[u8]) -> bool {
        match self {
            Self::H264 { length_size, .. } => nal_units(data, *length_size).any(idr),
            // The frame tag's first bit is 0 (RFC 6386, 9.1).
            Self::Vp8 => data.first().is_some_and(|b| b & 1 == 0),
            Self::Vp9 => vp9_keyframe(data),
            Self::Av1 => av1_keyframe(data),
        }
    }

    fn unit(&self, data: Box<[u8]>, keyframe: bool) -> Vec<u8> {
        match self {
            Self::H264 {
                length_size,
                parameter_sets,
            } => {
                let mut unit = Vec::with_capacity(data.len() + parameter_sets.len() + 16);
                // Right before the first IDR slice, after a delimiter or SEI.
                let mut sets = keyframe.then_some(&parameter_sets[..]);
                for nal in nal_units(&data, *length_size) {
                    if idr(nal) {
                        unit.extend_from_slice(sets.take().unwrap_or_default());
                    }
                    unit.extend_from_slice(&START_CODE);
                    unit.extend_from_slice(nal);
                }
                unit
            }
            Self::Vp8 | Self::Vp9 | Self::Av1 => data.into_vec(),
        }
    }
}

/// The AVCDecoderConfigurationRecord (ISO/IEC 14496-15, 5.3.3.1): how long
/// the NAL units' lengths are, and the SPS and PPS in Annex B.
fn avcc(record: &[u8]) -> Option<Bitstream> {
    let length_size = usize::from(record.get(4)? & 3) + 1;
    let mut parameter_sets = Vec::new();
    let mut at = 5;
    // First the SPS, then the PPS, each with its count and lengths.
    for count_mask in [0x1f, 0xff] {
        let count = record.get(at)? & count_mask;
        at += 1;
        for _ in 0..count {
            let length = usize::from(u16::from_be_bytes([*record.get(at)?, *record.get(at + 1)?]));
            let set = record.get(at + 2..at + 2 + length)?;
            parameter_sets.extend_from_slice(&START_CODE);
            parameter_sets.extend_from_slice(set);
            at += 2 + length;
        }
    }
    Some(Bitstream::H264 {
        length_size,
        parameter_sets,
    })
}

/// Whether an H.264 NAL unit is a slice of an IDR picture.
fn idr(nal: &[u8]) -> bool {
    nal.first().is_some_and(|header| header & 0x1f == 5)
}

/// The NAL units of an AVCC frame, up to where a length runs past its end.
fn nal_units(data: &[u8], length_size: usize) -> impl Iterator<Item = &[u8]> {
    let mut rest = data;
    std::iter::from_fn(move || {
        let length = rest
            .get(..length_size)?
            .iter()
            .fold(0usize, |length, byte| length << 8 | usize::from(*byte));
        let nal = rest.get(length_size..length_size + length)?;
        rest = &rest[length_size + length..];
        Some(nal)
    })
}

/// Whether a VP9 frame, or the first frame of a superframe, is a keyframe
/// (VP9 bitstream specification, 6.2 and annex B).
fn vp9_keyframe(data: &[u8]) -> bool {
    let mut bits = Bits::new(vp9_first_frame(data));
    let Some(marker) = bits.take(2) else {
        return false;
    };
    let profile = bits.take(1).unwrap_or(0) | bits.take(1).unwrap_or(0) << 1;
    if profile == 3 {
        bits.take(1);
    }
    // show_existing_frame, then frame_type 0 for a keyframe.
    marker == 2 && bits.take(1) == Some(0) && bits.take(1) == Some(0)
}

/// A superframe's first frame, from the index at its end; else the frame.
fn vp9_first_frame(data: &[u8]) -> &[u8] {
    let Some(&last) = data.last() else {
        return data;
    };
    if last & 0xe0 != 0xc0 {
        return data;
    }
    let frames = usize::from(last & 7) + 1;
    let size_bytes = usize::from(last >> 3 & 3) + 1;
    let index = 2 + frames * size_bytes;
    let Some(start) = data.len().checked_sub(index) else {
        return data;
    };
    if data[start] != last {
        return data;
    }
    let size = data[start + 1..start + 1 + size_bytes]
        .iter()
        .rev()
        .fold(0usize, |size, byte| size << 8 | usize::from(*byte));
    data.get(..size).unwrap_or(data)
}

const OBU_FRAME_HEADER: u8 = 3;
const OBU_FRAME: u8 = 6;

/// Whether an AV1 temporal unit's first frame is a key frame (AV1 bitstream
/// specification, 5.9.2; a video has no reduced still picture header).
fn av1_keyframe(data: &[u8]) -> bool {
    let mut frames = obus(data).filter(|(kind, _)| matches!(*kind, OBU_FRAME_HEADER | OBU_FRAME));
    frames.next().is_some_and(|(_, header)| {
        let mut bits = Bits::new(header);
        // show_existing_frame, then frame_type 0 for a key frame.
        bits.take(1) == Some(0) && bits.take(2) == Some(0)
    })
}

/// The OBUs of a temporal unit with their payloads, up to where one runs
/// past its end (AV1 bitstream specification, 5.3).
fn obus(data: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut rest = data;
    std::iter::from_fn(move || {
        let header = *rest.first()?;
        let kind = header >> 3 & 0xf;
        let mut at = 1 + usize::from(header & 4 != 0);
        let size = if header & 2 != 0 {
            let mut size = 0usize;
            for shift in 0..8 {
                let byte = *rest.get(at)?;
                at += 1;
                size |= usize::from(byte & 0x7f) << (7 * shift);
                if byte & 0x80 == 0 {
                    break;
                }
            }
            size
        } else {
            rest.len().checked_sub(at)?
        };
        let payload = rest.get(at..at.checked_add(size)?)?;
        rest = &rest[at + size..];
        Some((kind, payload))
    })
}

/// Reads bits from the most significant on.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn take(&mut self, count: usize) -> Option<u32> {
        let mut value = 0;
        for _ in 0..count {
            let byte = self.data.get(self.at / 8)?;
            value = value << 1 | u32::from(byte >> (7 - self.at % 8) & 1);
            self.at += 1;
        }
        Some(value)
    }
}

/// When to show the frames a decoder puts out. Decoders put them out in
/// presentation order, but some (Media Foundation) with the time of the
/// unit they came in with, which in MP4 is a decode time; others (GStreamer,
/// libvpx) with the times already sorted. Either way the n-th frame out is
/// shown at the n-th smallest time sent in: each frame at the smallest time
/// not yet used.
///
/// A frame the decoder loses would make every later one come a frame early.
/// A time that has not come back a second after a later one did belongs to
/// such a frame, and one time not yet used goes with it.
#[derive(Default)]
pub(crate) struct Timeline {
    /// The times of the units sent and not yet used to show a frame.
    unused: BinaryHeap<Reverse<i64>>,
    /// The times of the units sent and not yet back from the decoder, and
    /// how often each was sent.
    out: BTreeMap<i64, usize>,
}

impl Timeline {
    /// A unit with this time went to the decoder.
    pub(crate) fn sent(&mut self, micros: i64) {
        self.unused.push(Reverse(micros));
        *self.out.entry(micros).or_default() += 1;
    }

    /// When to show the frame the decoder put out with `micros`.
    pub(crate) fn shown_at(&mut self, micros: i64) -> i64 {
        if let Some(count) = self.out.get_mut(&micros) {
            *count -= 1;
            if *count == 0 {
                self.out.remove(&micros);
            }
        }
        let lost_before = micros.saturating_sub(LOST_AFTER_MICROS);
        while let Some(mut lost) = self.out.first_entry()
            && *lost.key() < lost_before
        {
            *lost.get_mut() -= 1;
            if *lost.get() == 0 {
                lost.remove();
            }
            self.unused.pop();
        }
        self.unused.pop().map_or(micros, |Reverse(at)| at)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::{audio_file, fakes};

    /// A fixture of tests/fixtures/video, as generate.sh made it: 30 frames
    /// at 15 a second, 128x96, a keyframe every 10 frames.
    struct Fixture {
        name: &'static str,
        data: &'static [u8],
        codec: VideoCodec,
        has_audio: bool,
        /// When the keyframes come, in milliseconds.
        keyframes: [i64; 3],
        /// Its index is behind the frames: MP4's moov atom, Matroska's Cues
        /// (where ffmpeg writes them into a file).
        index_at_end: bool,
    }

    const FRAMES: usize = 30;
    const MP4_KEYS: [i64; 3] = [0, 667, 1333];

    const FIXTURES: &[Fixture] = &[
        Fixture {
            name: "h264-aac.mp4",
            data: include_bytes!("../tests/fixtures/video/h264-aac.mp4"),
            codec: VideoCodec::H264,
            has_audio: true,
            keyframes: MP4_KEYS,
            index_at_end: false,
        },
        Fixture {
            name: "h264-silent.mp4",
            data: include_bytes!("../tests/fixtures/video/h264-silent.mp4"),
            codec: VideoCodec::H264,
            has_audio: false,
            keyframes: MP4_KEYS,
            index_at_end: false,
        },
        Fixture {
            name: "moov-at-end.mp4",
            data: include_bytes!("../tests/fixtures/video/moov-at-end.mp4"),
            codec: VideoCodec::H264,
            has_audio: true,
            keyframes: MP4_KEYS,
            index_at_end: true,
        },
        Fixture {
            name: "vp8-vorbis.webm",
            data: include_bytes!("../tests/fixtures/video/vp8-vorbis.webm"),
            codec: VideoCodec::Vp8,
            has_audio: true,
            keyframes: [3, 670, 1336],
            index_at_end: false,
        },
        Fixture {
            name: "vp9-opus.webm",
            data: include_bytes!("../tests/fixtures/video/vp9-opus.webm"),
            codec: VideoCodec::Vp9,
            has_audio: true,
            keyframes: MP4_KEYS,
            index_at_end: true,
        },
        Fixture {
            name: "av1-opus.webm",
            data: include_bytes!("../tests/fixtures/video/av1-opus.webm"),
            codec: VideoCodec::Av1,
            has_audio: true,
            keyframes: MP4_KEYS,
            index_at_end: true,
        },
    ];

    fn open(data: &[u8]) -> Result<VideoTrack, OpenError> {
        VideoTrack::open(Box::new(Cursor::new(data.to_vec())))
    }

    fn rest(track: &mut VideoTrack) -> Vec<Unit> {
        std::iter::from_fn(|| track.next()).collect()
    }

    fn millis(micros: i64) -> i64 {
        (micros + 500) / 1000
    }

    /// The types of the NAL units of an Annex B unit; panics where it is
    /// none.
    fn nal_types(unit: &[u8]) -> Vec<u8> {
        assert!(unit.starts_with(&START_CODE), "no start code in front");
        unit.windows(5)
            .filter(|window| window[..4] == START_CODE)
            .map(|window| window[4] & 0x1f)
            .collect()
    }

    #[test]
    fn every_fixture_opens_with_its_codec_size_and_length() {
        for fixture in FIXTURES {
            let name = fixture.name;
            let track = open(fixture.data).unwrap();
            assert_eq!(track.codec(), fixture.codec, "{name}");
            assert_eq!(track.size(), (128, 96), "{name}");
            assert_eq!(track.has_audio(), fixture.has_audio, "{name}");
            let length = track.millis();
            assert!((1990..2010).contains(&length), "{name}: {length} ms long");
        }
    }

    #[test]
    fn a_file_on_disk_opens_as_well() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/video/moov-at-end.mp4"
        );
        let mut track = VideoTrack::open(Box::new(std::fs::File::open(path).unwrap())).unwrap();
        assert_eq!(rest(&mut track).len(), FRAMES);
    }

    #[test]
    fn every_frame_is_one_unit_and_every_tenth_a_keyframe() {
        for fixture in FIXTURES {
            let name = fixture.name;
            let units = rest(&mut open(fixture.data).unwrap());
            assert_eq!(units.len(), FRAMES, "{name}");
            let keyframes: Vec<usize> = (0..FRAMES).filter(|n| units[*n].keyframe).collect();
            assert_eq!(keyframes, [0, 10, 20], "{name}");
            let times: Vec<i64> = keyframes.iter().map(|n| millis(units[*n].micros)).collect();
            assert_eq!(times, fixture.keyframes, "{name}");
        }
    }

    #[test]
    fn h264_comes_in_annex_b_with_sps_and_pps_before_each_keyframe() {
        for fixture in FIXTURES.iter().filter(|f| f.codec == VideoCodec::H264) {
            for unit in rest(&mut open(fixture.data).unwrap()) {
                let types = nal_types(&unit.data);
                let idr = types.iter().position(|t| *t == 5);
                assert_eq!(idr.is_some(), unit.keyframe, "{}: {types:?}", fixture.name);
                if let Some(idr) = idr {
                    assert_eq!(types[idr - 2..idr], [7, 8], "{}: {types:?}", fixture.name);
                }
            }
        }
    }

    #[test]
    fn a_seek_lands_on_the_keyframe_at_or_before_the_time() {
        for fixture in FIXTURES {
            let name = fixture.name;
            let mut track = open(fixture.data).unwrap();
            let [first, second, third] = fixture.keyframes;
            // Forward from the start, back from the end, back from the middle
            // and to before the first frame: the readers seek differently.
            let jumps = [(1400, third, 10), (1000, second, 20), (100, first, 30)];
            for (to, key, left) in jumps.into_iter().chain([(-5, first, 30)]) {
                let landed = track.seek(to * 1000).unwrap();
                assert_eq!(millis(landed), key, "{name}: seek to {to}");
                let units = rest(&mut track);
                assert!(units[0].keyframe, "{name}: seek to {to}");
                assert_eq!(units[0].micros, landed, "{name}: seek to {to}");
                assert_eq!(units.len(), left, "{name}: seek to {to}");
            }
        }
    }

    #[test]
    fn a_seek_in_the_middle_of_reading_lands_on_the_keyframe() {
        for fixture in FIXTURES {
            let mut track = open(fixture.data).unwrap();
            for _ in 0..15 {
                track.next().unwrap();
            }
            let landed = track.seek(800_000).unwrap();
            assert_eq!(millis(landed), fixture.keyframes[1], "{}", fixture.name);
            assert_eq!(track.next().unwrap().micros, landed, "{}", fixture.name);
        }
    }

    #[test]
    fn a_vp9_superframe_is_a_keyframe_when_its_first_frame_is() {
        let vp9 = FIXTURES
            .iter()
            .find(|f| f.codec == VideoCodec::Vp9)
            .unwrap();
        let units = rest(&mut open(vp9.data).unwrap());
        // The fixture's own superframes count already in its keyframes.
        let superframes = units
            .iter()
            .filter(|unit| vp9_first_frame(&unit.data).len() < unit.data.len());
        assert!(superframes.count() > 0, "{} has no superframes", vp9.name);
        let (key, inter) = (&units[0].data, vp9_first_frame(&units[1].data));
        // Two frames, sizes in two bytes each.
        let superframe = |first: &[u8], second: &[u8]| {
            let marker = 0xc0 | 1 << 3 | 1;
            let mut data = [first, second].concat();
            data.push(marker);
            for frame in [first, second] {
                data.extend_from_slice(&(frame.len() as u16).to_le_bytes());
            }
            data.push(marker);
            data
        };
        assert!(vp9_keyframe(&superframe(key, inter)));
        assert!(!vp9_keyframe(&superframe(inter, key)));
    }

    /// The first half of a fixture.
    fn half(fixture: &Fixture) -> Vec<u8> {
        fixture.data[..fixture.data.len() / 2].to_vec()
    }

    #[test]
    fn the_start_of_a_download_plays_the_frames_it_has() {
        for fixture in FIXTURES {
            let name = fixture.name;
            let whole = fixture.data.len() as u64;
            let source = Partial::new(Cursor::new(half(fixture)), whole);
            let opened = VideoTrack::open(Box::new(source));
            if fixture.index_at_end {
                assert_eq!(opened.err(), Some(OpenError::NoVideo), "{name}");
                continue;
            }
            let mut track = opened.expect(name);
            let units = rest(&mut track);
            assert!(
                (1..FRAMES).contains(&units.len()),
                "{name}: {}",
                units.len()
            );
            assert!(units[0].keyframe, "{name}");
            let landed = track.seek(400_000).unwrap();
            assert_eq!(millis(landed), fixture.keyframes[0], "{name}");
            assert_eq!(track.next().unwrap().micros, landed, "{name}");
        }
    }

    #[test]
    fn a_file_that_breaks_off_plays_the_frames_it_has_or_does_not_open() {
        for fixture in FIXTURES {
            let name = fixture.name;
            // Symphonia takes no frames from MP4 media data that runs past
            // the end of the file; there it takes `Partial`.
            let plays = !fixture.index_at_end && name.ends_with(".webm");
            match open(&half(fixture)) {
                Ok(mut track) => {
                    assert!(plays, "{name}");
                    let units = rest(&mut track);
                    assert!(
                        (1..FRAMES).contains(&units.len()),
                        "{name}: {}",
                        units.len()
                    );
                }
                Err(error) => assert!(!plays, "{name}: {error:?}"),
            }
        }
    }

    #[test]
    fn what_is_no_video_does_not_open() {
        let text = b"Das ist kein Film.".repeat(1000);
        assert_eq!(open(&text).err(), Some(OpenError::NoVideo));
        let tone = include_bytes!("../tests/audio/tone.m4a");
        assert_eq!(open(tone).err(), Some(OpenError::NoVideo));
    }

    #[test]
    fn a_damaged_file_never_panics_out() {
        // Bytes overwritten all through the file, the same on every run.
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for fixture in FIXTURES {
            for _ in 0..40 {
                let mut data = fixture.data.to_vec();
                for _ in 0..8 {
                    let at = random() as usize % data.len();
                    data[at] = random() as u8;
                }
                if let Ok(mut track) = open(&data) {
                    rest(&mut track);
                    track.seek(700_000);
                    rest(&mut track);
                    track.seek(0);
                    rest(&mut track);
                }
            }
        }
    }

    /// A file that panics when it is read from a place on, as Symphonia
    /// does over some damaged files.
    struct Panicking {
        data: Cursor<Vec<u8>>,
        from: u64,
    }

    impl Read for Panicking {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let left = self.from.saturating_sub(self.data.position());
            assert!(left > 0, "damaged");
            let up_to = buf.len().min(usize::try_from(left).unwrap());
            self.data.read(&mut buf[..up_to])
        }
    }

    impl Seek for Panicking {
        fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
            self.data.seek(to)
        }
    }

    impl MediaSource for Panicking {
        fn is_seekable(&self) -> bool {
            true
        }

        fn byte_len(&self) -> Option<u64> {
            Some(self.data.get_ref().len() as u64)
        }
    }

    #[test]
    fn a_panic_while_reading_ends_the_video_there() {
        for fixture in FIXTURES.iter().filter(|f| !f.index_at_end) {
            let name = fixture.name;
            let source = Panicking {
                data: Cursor::new(fixture.data.to_vec()),
                from: fixture.data.len() as u64 / 2,
            };
            let mut track = VideoTrack::open(Box::new(source)).expect(name);
            let units = rest(&mut track);
            assert!(
                (1..FRAMES).contains(&units.len()),
                "{name}: {}",
                units.len()
            );
            assert!(track.next().is_none(), "{name}");
            // The keyframes behind the place are not known.
            let last = units.iter().rev().find(|unit| unit.keyframe).unwrap();
            assert_eq!(track.seek(1_900_000), Some(last.micros), "{name}");
            assert_eq!(track.next().unwrap().micros, last.micros, "{name}");
        }
    }

    #[test]
    fn the_sound_of_a_video_plays_as_an_audio_file() {
        for fixture in FIXTURES.iter().filter(|f| f.has_audio) {
            let name = fixture.name;
            let length = audio_file::millis(Cursor::new(fixture.data)).unwrap();
            assert!((1950..2100).contains(&length), "{name}: {length} ms long");
            let mut file =
                audio_file::AudioFile::open(Cursor::new(fixture.data), 0, fakes::opus_decoder)
                    .unwrap();
            let mut samples = Vec::new();
            while file.read(&mut samples) {}
            assert!(samples.iter().any(|s| *s != 0), "{name} is silent");
        }
    }

    /// Feeds units with these times to a decoder that gives the frames back
    /// with `returned` times, `delay` units after they went in; the times
    /// the frames are shown at.
    fn shown(sent: &[i64], returned: &[i64], delay: usize) -> Vec<i64> {
        let mut timeline = Timeline::default();
        let mut out = returned.iter();
        let mut shown = Vec::new();
        for (n, micros) in sent.iter().enumerate() {
            timeline.sent(*micros);
            if n >= delay {
                shown.extend(out.next().map(|at| timeline.shown_at(*at)));
            }
        }
        shown.extend(out.map(|at| timeline.shown_at(*at)));
        shown
    }

    #[test]
    fn frames_in_order_are_shown_at_their_own_time() {
        let times: Vec<i64> = (0..10).map(|n| n * 66_667).collect();
        assert_eq!(shown(&times, &times, 0), times);
    }

    #[test]
    fn b_frames_are_shown_in_order_whatever_times_the_decoder_returns() {
        let slots: Vec<i64> = (0..7).map(|n| n * 100).collect();
        // Decode order I0 P3 B1 B2 P6 B4 B5; in MP4 every unit has the next
        // decode time, in Matroska its presentation time.
        let mp4 = [0, 100, 200, 300, 400, 500, 600];
        let matroska = [0, 300, 100, 200, 600, 400, 500];
        // Media Foundation gives each frame back with the time of its unit;
        // the frames in presentation order I0 B1 B2 P3 B4 B5 P6.
        let foundation_mp4 = [0, 200, 300, 100, 500, 600, 400];
        assert_eq!(shown(&mp4, &foundation_mp4, 2), slots);
        assert_eq!(shown(&matroska, &slots, 2), slots);
        // GStreamer gives the times back sorted.
        assert_eq!(shown(&mp4, &slots, 2), slots);
        assert_eq!(shown(&matroska, &slots, 2), slots);
    }

    #[test]
    fn a_frame_the_decoder_lost_shifts_the_others_for_a_second_at_most() {
        let times: Vec<i64> = (0..90).map(|n| n * 33_333).collect();
        let lost = times[10];
        let returned: Vec<i64> = times.iter().copied().filter(|at| *at != lost).collect();
        let shown = shown(&times, &returned, 0);
        for (at, shown) in returned.iter().zip(&shown) {
            if *at > lost + LOST_AFTER_MICROS {
                assert_eq!(shown, at);
            } else {
                assert!(at - shown <= 33_333, "{at} shown at {shown}");
            }
        }
    }
}
