//! Reads an audio attachment, or the sound of a video, for playing: the
//! file's own packets one at a time, decoded as they are needed. An audio
//! attachment is in memory, a video a file of the media cache. Symphonia takes the containers apart
//! and decodes everything but Opus, which goes to the media core.

use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::packet::Packet;
use symphonia::core::units::{TimeBase, Timestamp};

const OPUS_RATE: u32 = 48_000;
/// Decoded before the place to play from, and dropped: what a decoder takes
/// from the packets before (80 ms for Opus, RFC 7845).
const PREROLL_MS: u64 = 100;
/// So many packets in a row that do not decode are no audio file.
const BROKEN_PACKETS: u32 = 50;

/// Decodes Opus packets to interleaved samples at 48 kHz.
pub(crate) trait OpusDecoder: Send {
    /// `None` for a packet that does not decode.
    fn decode(&mut self, packet: &[u8]) -> Option<&[f32]>;
}

/// Makes a decoder for that many channels; `None` where the build has none.
pub(crate) type MakeOpus = fn(channels: u8) -> Option<Box<dyn OpusDecoder>>;

enum Decoder {
    Symphonia(Box<dyn AudioDecoder>),
    Opus(Box<dyn OpusDecoder>),
}

/// An audio file from one place on.
pub(crate) struct AudioFile {
    packets: Packets,
    decoder: Decoder,
    /// Samples per second and channel, and the one or two channels that come
    /// out.
    pub(crate) rate: u32,
    pub(crate) channels: u16,
    /// Samples are played from here.
    from: f64,
    /// The first samples, decoded to learn the rate and the channels.
    first: Vec<i16>,
}

/// The packets of a file's audio track.
struct Packets {
    format: Box<dyn FormatReader>,
    track: u32,
    codec: AudioCodecParameters,
    base: TimeBase,
    /// The first sample to be heard, in seconds on the track's clock.
    origin: f64,
}

impl Packets {
    fn open(source: impl MediaSource + 'static) -> Option<Self> {
        let source = MediaSourceStream::new(Box::new(source), Default::default());
        let format = symphonia::default::get_probe()
            .probe(&Hint::new(), source, Default::default(), Default::default())
            .ok()?;
        let track = format.default_track(TrackType::Audio)?;
        let codec = track.codec_params.as_ref()?.audio()?.clone();
        let base = track
            .time_base
            .or_else(|| TimeBase::try_from_recip(codec.sample_rate?))?;
        // Symphonia leaves Opus' pre-skip in the packets.
        let delay = track
            .delay
            .filter(|_| codec.codec == CODEC_ID_OPUS)
            .map_or(0.0, |frames| f64::from(frames) / f64::from(OPUS_RATE));
        let start = track.start_ts.max(Timestamp::ZERO);
        let origin = base.calc_time_saturating(start).as_secs_f64() + delay;
        let id = track.id;
        Some(Self {
            format,
            track: id,
            codec,
            base,
            origin,
        })
    }

    /// `None` at the end, or where the file breaks off.
    fn next(&mut self) -> Option<Packet> {
        loop {
            let packet = self.format.next_packet().ok()??;
            if packet.track_id == self.track {
                return Some(packet);
            }
        }
    }

    /// When the packet's samples start and end, in seconds from the first
    /// one to be heard. An encoder's delay lies before 0.
    fn time(&self, packet: &Packet) -> (f64, f64) {
        let at = |timestamp: Timestamp| {
            self.base.calc_time_saturating(timestamp).as_secs_f64() - self.origin
        };
        let start = packet.pts.saturating_add(packet.trim_start);
        (at(start), at(start.saturating_add(packet.dur)))
    }
}

/// How long a file plays, in milliseconds; `None` if it is no audio file.
/// Read from its header, or counted where that says nothing (a browser's
/// WebM recording).
pub(crate) fn millis(source: impl MediaSource + 'static) -> Option<u64> {
    let mut packets = Packets::open(source)?;
    let told = packets
        .format
        .tracks()
        .iter()
        .find(|track| track.id == packets.track)
        .and_then(|track| track.duration)
        .filter(|duration| !duration.is_zero())
        .and_then(|duration| packets.base.calc_duration(duration))
        .map(|length| length.as_secs_f64());
    let length = match told {
        Some(length) => length,
        None => {
            let mut last = packets.next()?;
            while let Some(packet) = packets.next() {
                last = packet;
            }
            packets.time(&last).1
        }
    };
    Some((length.max(0.0) * 1000.0) as u64)
}

impl AudioFile {
    /// The file from `from` milliseconds on; `None` if nothing here plays it.
    pub(crate) fn open(
        source: impl MediaSource + 'static,
        from: u64,
        opus: MakeOpus,
    ) -> Option<Self> {
        let mut packets = Packets::open(source)?;
        let decoder = if packets.codec.codec == CODEC_ID_OPUS {
            let channels = packets.codec.channels.as_ref().map_or(2, |c| c.count());
            Decoder::Opus(opus(channels.clamp(1, 2) as u8)?)
        } else {
            let decoder = symphonia::default::get_codecs()
                .make_audio_decoder(&packets.codec, &Default::default())
                .ok()?;
            Decoder::Symphonia(decoder)
        };
        let seconds = |millis: u64| millis as f64 / 1000.0;
        let preroll = seconds(from.saturating_sub(PREROLL_MS));
        let mut packet = packets.next()?;
        while packets.time(&packet).1 < preroll {
            packet = packets.next()?;
        }
        let mut file = Self {
            packets,
            decoder,
            rate: 0,
            channels: 0,
            from: seconds(from),
            first: Vec::new(),
        };
        let mut first = Vec::new();
        let mut broken = 0;
        loop {
            match file.decode(&packet, &mut first) {
                true if !first.is_empty() => break,
                true => broken = 0,
                false => broken += 1,
            }
            if broken == BROKEN_PACKETS {
                return None;
            }
            packet = file.packets.next()?;
        }
        file.first = first;
        Some(file)
    }

    /// Adds the next samples to `out`, interleaved; false at the end.
    pub(crate) fn read(&mut self, out: &mut Vec<i16>) -> bool {
        if !self.first.is_empty() {
            out.append(&mut self.first);
            return true;
        }
        let Some(packet) = self.packets.next() else {
            return false;
        };
        // A broken packet is skipped, as a player does.
        self.decode(&packet, out);
        true
    }

    /// The packet's samples from [`Self::from`] on; false if it is broken.
    fn decode(&mut self, packet: &Packet, out: &mut Vec<i16>) -> bool {
        let mut decoded: Vec<f32> = Vec::new();
        let (channels, rate) = match &mut self.decoder {
            Decoder::Opus(opus) => {
                let Some(samples) = opus.decode(&packet.data) else {
                    return false;
                };
                let channels = self.packets.codec.channels.as_ref();
                let channels = channels.map_or(2, |c| c.count()).clamp(1, 2);
                let frames = samples.len() / channels;
                // The padding at the end.
                let trim = |duration| {
                    let time = self.packets.base.calc_duration_saturating(duration);
                    (time.as_secs_f64() * f64::from(OPUS_RATE)).round() as usize
                };
                let end = frames.saturating_sub(trim(packet.trim_end));
                decoded.extend_from_slice(&samples[..end * channels]);
                (channels, OPUS_RATE)
            }
            Decoder::Symphonia(decoder) => {
                let Ok(samples) = decoder.decode(packet) else {
                    return false;
                };
                decoded.resize(samples.samples_interleaved(), 0.0);
                samples.copy_to_slice_interleaved(&mut decoded);
                let spec = samples.spec();
                (spec.channels().count(), spec.rate())
            }
        };
        if decoded.is_empty() || channels == 0 || rate == 0 {
            return true;
        }
        if self.rate == 0 {
            self.rate = rate;
            self.channels = channels.min(2) as u16;
        }
        let begins = self.packets.time(packet).0;
        let early = (self.from - begins).max(0.0) * f64::from(rate);
        for frame in decoded.chunks_exact(channels).skip(early.round() as usize) {
            mix(frame, self.channels, out);
        }
        true
    }
}

/// One moment of every channel as one or two: the channels beyond those at
/// half their level on both.
fn mix(frame: &[f32], channels: u16, out: &mut Vec<i16>) {
    let front = usize::from(channels);
    let rest: f32 = frame.iter().skip(front).map(|sample| sample * 0.5).sum();
    out.extend((0..front).map(|channel| {
        let sample = frame.get(channel).copied().unwrap_or(0.0) + rest;
        (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
    }));
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::{fakes, ogg_opus, synth};

    fn memory(data: &[u8]) -> Cursor<Vec<u8>> {
        Cursor::new(data.to_vec())
    }

    /// Three seconds of a 440 Hz tone from ffmpeg, as the browsers and other
    /// programs write it: Firefox's and this app's Ogg, Chrome's WebM without
    /// a length or an index, Safari's MP4 in fragments.
    const TONES: &[(&str, &[u8])] = &[
        ("opus.ogg", include_bytes!("../tests/audio/opus.ogg")),
        (
            "recorder.webm",
            include_bytes!("../tests/audio/recorder.webm"),
        ),
        (
            "fragments.mp4",
            include_bytes!("../tests/audio/fragments.mp4"),
        ),
        ("tone.m4a", include_bytes!("../tests/audio/tone.m4a")),
        ("tone.aac", include_bytes!("../tests/audio/tone.aac")),
        ("tone.mp3", include_bytes!("../tests/audio/tone.mp3")),
        ("vorbis.ogg", include_bytes!("../tests/audio/vorbis.ogg")),
    ];

    /// The samples from `from` milliseconds on, of one channel, and how long
    /// they play.
    fn played(data: &[u8], from: u64) -> (Vec<i16>, u64) {
        let mut file = AudioFile::open(memory(data), from, fakes::opus_decoder).unwrap();
        let mut samples = Vec::new();
        while file.read(&mut samples) {}
        let channels = usize::from(file.channels);
        let one: Vec<i16> = samples.iter().step_by(channels).copied().collect();
        let millis = one.len() as u64 * 1000 / u64::from(file.rate);
        (one, millis)
    }

    #[test]
    fn every_kind_of_recording_plays_whole_and_knows_its_length() {
        for (name, data) in TONES {
            let length = millis(memory(data)).unwrap();
            assert!((2950..3150).contains(&length), "{name}: {length} ms long");
            let (samples, millis) = played(data, 0);
            assert!((2950..3150).contains(&millis), "{name}: played {millis} ms");
            assert!(samples.iter().any(|s| *s != 0), "{name} is silent");
        }
    }

    #[test]
    fn a_file_plays_from_the_place_it_is_sent_to() {
        for (name, data) in TONES {
            let (_, whole) = played(data, 0);
            let (_, rest) = played(data, 2000);
            let skipped = whole - rest;
            assert!(
                (1960..2040).contains(&skipped),
                "{name}: skipped {skipped} ms"
            );
        }
    }

    #[test]
    fn after_a_jump_the_sound_is_the_one_of_that_place() {
        let samples: Vec<f32> = (0..24_000).map(|n| n as f32 / 24_000.0).collect();
        let wav = synth::wave(&samples, 24_000, 1.0);
        assert_eq!(millis(memory(&wav)), Some(1000));
        let (rest, _) = played(&wav, 250);
        let quarter = rest[0];
        assert!((8180..8210).contains(&quarter), "starts at {quarter}");
    }

    #[test]
    fn the_apps_own_recording_plays_without_its_padding() {
        // 100 ms, after the encoder's delay of 312 samples.
        let packets = vec![vec![31 << 3, 128, 0, 0]; 6];
        let file = ogg_opus::file(&packets, 312, 4800);
        // The delay counts into the length Symphonia tells.
        assert_eq!(millis(memory(&file)), Some(106));
        let (samples, _) = played(&file, 0);
        assert_eq!(samples.len(), 4800);
    }

    #[test]
    fn what_is_no_audio_does_not_open() {
        let text = b"Das ist kein Ton.".repeat(1000);
        assert_eq!(millis(memory(&text)), None);
        assert!(AudioFile::open(memory(&text), 0, fakes::opus_decoder).is_none());
        // Opus in a build without the media core.
        assert!(AudioFile::open(memory(TONES[0].1), 0, |_| None).is_none());
    }

    #[test]
    fn more_channels_than_two_are_heard_on_both() {
        let mut out = Vec::new();
        mix(&[0.5, 0.0, 0.5], 2, &mut out);
        mix(&[0.5, 0.0], 1, &mut out);
        assert_eq!(out, [24_575, 8191, 16_383]);
    }
}
