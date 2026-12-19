//! The Opus encoder and decoder of the native core, without audio devices.

use gelabber_media_core::opus::{OpusDecoder, OpusEncoder};

const RATE: f32 = 48_000.0;
const FRAME: usize = 960;

fn tone(hz: f32, samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|n| 0.4 * (std::f32::consts::TAU * hz * n as f32 / RATE).sin())
        .collect()
}

/// How alike two signals are, 1 for the same shape.
fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(x, y)| x * y).sum::<f32>();
    dot(a, b) / (dot(a, a) * dot(b, b)).sqrt()
}

fn packets(encoder: &mut OpusEncoder, samples: &[f32]) -> Vec<Vec<u8>> {
    samples
        .chunks(FRAME)
        .map(|frame| encoder.encode(frame).unwrap().to_vec())
        .collect()
}

#[test]
fn a_decoded_recording_is_the_recorded_one() {
    let mut encoder = OpusEncoder::new(48_000).unwrap();
    let skip = usize::from(encoder.lookahead().unwrap());
    let recorded = tone(440.0, FRAME * 50);
    let packets = packets(&mut encoder, &recorded);
    // About 48 kbit/s: a second is about 6000 bytes.
    let size: usize = packets.iter().map(Vec::len).sum();
    assert!((2_000..9_000).contains(&size), "{size} bytes for a second");

    let mut decoder = OpusDecoder::new(1).unwrap();
    let mut played = Vec::new();
    for packet in &packets {
        played.extend_from_slice(decoder.decode(packet).unwrap());
    }
    assert_eq!(played.len(), recorded.len());
    // The first 50 ms settle.
    let played = &played[skip + 2400..];
    let alike = likeness(played, &recorded[2400..2400 + played.len()]);
    assert!(alike > 0.95, "likeness {alike}");
}

#[test]
fn a_mono_packet_plays_on_both_channels() {
    let mut encoder = OpusEncoder::new(48_000).unwrap();
    let packets = packets(&mut encoder, &tone(300.0, FRAME * 5));
    let mut decoder = OpusDecoder::new(2).unwrap();
    for packet in &packets {
        let samples = decoder.decode(packet).unwrap();
        assert_eq!(samples.len(), FRAME * 2);
        assert!(samples.chunks(2).all(|pair| pair[0] == pair[1]));
    }
}

#[test]
fn a_broken_packet_is_an_error_and_the_next_one_plays() {
    let mut encoder = OpusEncoder::new(48_000).unwrap();
    let packets = packets(&mut encoder, &tone(300.0, FRAME * 2));
    let mut decoder = OpusDecoder::new(1).unwrap();
    // Code 3 without its frame count byte (RFC 6716, 3.2.5).
    assert!(decoder.decode(&[0xff]).is_err());
    assert!(decoder.decode(&[]).is_err());
    decoder.reset().unwrap();
    assert_eq!(decoder.decode(&packets[0]).unwrap().len(), FRAME);
}

#[test]
fn a_frame_length_opus_has_not_is_an_error() {
    let mut encoder = OpusEncoder::new(48_000).unwrap();
    assert!(encoder.encode(&[0.0; 1000]).is_err());
}
