//! Real animated pictures for upload tests (GEL-330), made with the `image`
//! crate. Frame `i` is one colour, [`colour`]`(i)`.

use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::webp::WebPEncoder;
use image::{Delay, ExtendedColorType, Frame, Rgba, RgbaImage};

pub fn colour(frame: usize) -> Rgba<u8> {
    Rgba([(frame * 60 % 256) as u8, 200, 40, 255])
}

fn frame(width: u32, height: u32, index: usize) -> RgbaImage {
    RgbaImage::from_pixel(width, height, colour(index))
}

/// A looping GIF of `frames` frames, each `width`×`height`.
pub fn gif(width: u32, height: u32, frames: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder.set_repeat(Repeat::Infinite).unwrap();
        encoder
            .encode_frames((0..frames).map(|index| {
                Frame::from_parts(
                    frame(width, height, index),
                    0,
                    0,
                    Delay::from_numer_denom_ms(100, 1),
                )
            }))
            .unwrap();
    }
    bytes
}

/// A looping animated WebP of `frames` lossless frames, each
/// `edge`×`edge`: `VP8X`, `ANIM`, then one `ANMF` per frame around the
/// `VP8L` chunk the encoder writes for a still.
pub fn animated_webp(edge: u32, frames: usize) -> Vec<u8> {
    let le24 = |value: u32| value.to_le_bytes()[..3].to_vec();
    let mut body = b"WEBP".to_vec();
    body.extend_from_slice(b"VP8X\x0a\0\0\0");
    // Animation and alpha.
    body.extend_from_slice(&[0x12, 0, 0, 0]);
    body.extend(le24(edge - 1));
    body.extend(le24(edge - 1));
    body.extend_from_slice(b"ANIM\x06\0\0\0\0\0\0\0\0\0");
    for index in 0..frames {
        let mut still = Vec::new();
        WebPEncoder::new_lossless(&mut still)
            .encode(
                &frame(edge, edge, index),
                edge,
                edge,
                ExtendedColorType::Rgba8,
            )
            .unwrap();
        assert_eq!(&still[12..16], b"VP8L", "a simple lossless WebP");
        let chunk = &still[12..];
        let mut data = [le24(0), le24(0), le24(edge - 1), le24(edge - 1), le24(100)].concat();
        data.push(0);
        data.extend_from_slice(chunk);
        body.extend_from_slice(b"ANMF");
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(&data);
        if data.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&body);
    bytes
}
