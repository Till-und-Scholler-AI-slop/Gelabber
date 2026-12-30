//! Real animated pictures for upload tests (GEL-330), made with the `image`
//! crate. Frame `i` is one colour, [`colour`]`(i)`.

use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::webp::WebPEncoder;
use image::{Delay, ExtendedColorType, Frame, Rgba, RgbaImage};

use axum::http::{Method, StatusCode};
use serde_json::json;

use super::{Client, expect};

/// The header of a 64×64 PNG, all that the check of an upload reads.
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";

/// An upload of `bytes` to `channel`, stored but not sent yet; its id.
pub async fn upload(
    client: &mut Client,
    channel: &str,
    name: &str,
    kind: &str,
    bytes: &[u8],
) -> String {
    let path = format!("/api/channels/{channel}/attachments");
    let body = json!({ "filename": name, "content_type": kind, "size": bytes.len() });
    let made = expect(client, StatusCode::CREATED, Method::POST, &path, Some(body)).await;
    let id = made["id"].as_str().unwrap().to_owned();
    let object = format!("att/{id}");
    client
        .store
        .put(&object, kind, bytes.to_vec())
        .await
        .unwrap();
    id
}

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

/// A 16×16 lossy (`VP8 `) picture in one colour, encoded by Chromium: the
/// `image` crate writes lossless WebP only.
const LOSSY_16: [u8; 42] = [
    0x90, 0x01, 0x00, 0x9d, 0x01, 0x2a, 0x10, 0x00, 0x10, 0x00, 0x02, 0xc0, 0x4c, 0x25, 0xa0, 0x02,
    0x74, 0xba, 0x00, 0x03, 0x98, 0x00, 0xfe, 0xe7, 0x8b, 0xff, 0x42, 0x8d, 0x94, 0x4d, 0x78, 0xff,
    0xe5, 0x9f, 0xf9, 0xfd, 0xf1, 0x77, 0xb9, 0x80, 0x00, 0x00,
];

/// An animated WebP of two `edge`×`edge` frames that each hold an alpha
/// plane (`ALPH`) of that size and the same 16×16 lossy picture: sound for
/// an `edge` of 16, crafted for any other.
pub fn lossy_animated_webp(edge: u32) -> Vec<u8> {
    let le24 = |value: u32| value.to_le_bytes()[..3].to_vec();
    let chunk = |kind: &[u8], data: &[u8]| {
        let mut chunk = kind.to_vec();
        chunk.extend_from_slice(&(data.len() as u32).to_le_bytes());
        chunk.extend_from_slice(data);
        chunk.resize(chunk.len().next_multiple_of(2), 0);
        chunk
    };
    // Uncompressed and unfiltered, then one opaque byte per pixel.
    let mut alpha = vec![0];
    alpha.resize(1 + (edge * edge) as usize, 255);
    let size = [le24(edge - 1), le24(edge - 1)].concat();
    let mut frame = [&[0; 6][..], &size, &[100, 0, 0, 0]].concat();
    frame.extend(chunk(b"ALPH", &alpha));
    frame.extend(chunk(b"VP8 ", &LOSSY_16));
    let mut body = b"WEBP".to_vec();
    body.extend(chunk(b"VP8X", &[&[0x12, 0, 0, 0][..], &size].concat()));
    body.extend(chunk(b"ANIM", &[0; 6]));
    body.extend(chunk(b"ANMF", &frame).repeat(2));
    chunk(b"RIFF", &body)
}
