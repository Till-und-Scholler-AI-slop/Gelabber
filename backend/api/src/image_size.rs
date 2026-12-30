//! Pixel dimensions of uploaded PNG, JPEG and WebP images, and the canvas
//! and frame count of GIFs and animated WebPs ([`animation`]), read from
//! their headers without decoding. A file under the byte limit can still declare
//! a huge canvas (a 15000×15000 PNG compresses to well under 1 MiB and
//! decodes to ~860 MiB RGBA), and every viewer's browser would decode it.
//! Uploads and downloads of profile images therefore check the size the
//! decoder will use, not just the byte count.

/// Width and height as the image header declares them, or `None` when the
/// header is missing, truncated or of a kind browsers would not decode the
/// same way (unsupported JPEG process, chunk other than the first frame).
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(bytes)?
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        jpeg(bytes)?
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        webp(bytes)?
    } else {
        return None;
    };
    (width > 0 && height > 0).then_some((width, height))
}

/// Whether the declared size fits `max_width`×`max_height`.
pub fn fits(bytes: &[u8], max_width: u32, max_height: u32) -> bool {
    dimensions(bytes).is_some_and(|(w, h)| w <= max_width && h <= max_height)
}

/// The canvas and frame count a GIF or an animated WebP declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Animation {
    pub width: u32,
    pub height: u32,
    pub frames: u32,
}

/// A GIF, or a WebP whose `VP8X` chunk sets the animation flag: a file that
/// may hold frames, even when it holds one.
pub fn is_animation(bytes: &[u8]) -> bool {
    is_gif(bytes) || webp_animation_flag(bytes).is_some_and(|flag| flag)
}

/// What a GIF or an animated WebP declares, read from its headers alone:
/// GIF data is skipped by its sub-block lengths, never LZW-decoded, and
/// WebP frames by their chunk lengths. `None` when the file cannot be
/// walked to its end, holds no frame, or a frame reaches past the canvas
/// (browsers then grow the canvas, so its size would not bound the decode)
/// or, in a WebP, holds a picture of another size than its own.
pub fn animation(bytes: &[u8]) -> Option<Animation> {
    if is_gif(bytes) {
        gif(bytes)
    } else if webp_animation_flag(bytes)? {
        animated_webp(bytes)
    } else {
        None
    }
}

fn is_gif(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}

/// For a WebP that starts with `VP8X`, whether it sets the animation flag.
fn webp_animation_flag(bytes: &[u8]) -> Option<bool> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..16)? != b"WEBPVP8X" {
        return None;
    }
    Some(bytes.get(20)? & 0x02 != 0)
}

/// The logical screen, then extensions and image descriptors up to the
/// trailer.
fn gif(bytes: &[u8]) -> Option<Animation> {
    let (width, height) = (le16(bytes, 6)?, le16(bytes, 8)?);
    let flags = *bytes.get(10)?;
    let mut at = 13;
    if flags & 0x80 != 0 {
        at += 3 << ((flags & 0x07) + 1);
    }
    let mut frames = 0;
    loop {
        match *bytes.get(at)? {
            // Extension: introducer, label, sub-blocks.
            0x21 => at = gif_sub_blocks(bytes, at + 2)?,
            0x2c => {
                let (left, top) = (le16(bytes, at + 1)?, le16(bytes, at + 3)?);
                let (frame_width, frame_height) = (le16(bytes, at + 5)?, le16(bytes, at + 7)?);
                if frame_width == 0
                    || frame_height == 0
                    || left + frame_width > width
                    || top + frame_height > height
                {
                    return None;
                }
                let local = *bytes.get(at + 9)?;
                at += 10;
                if local & 0x80 != 0 {
                    at += 3 << ((local & 0x07) + 1);
                }
                // LZW minimum code size, then the data sub-blocks.
                at = gif_sub_blocks(bytes, at + 1)?;
                frames += 1;
            }
            0x3b => {
                return (frames > 0).then_some(Animation {
                    width,
                    height,
                    frames,
                });
            }
            _ => return None,
        }
    }
}

/// Where the sub-blocks starting at `at` end, after their empty one.
pub(crate) fn gif_sub_blocks(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let len = usize::from(*bytes.get(at)?);
        at += 1 + len;
        if len == 0 {
            return Some(at);
        }
    }
}

/// The `VP8X` canvas and its `ANMF` chunks, all inside the RIFF size.
fn animated_webp(bytes: &[u8]) -> Option<Animation> {
    let riff_end = usize::try_from(le32(bytes, 4)?).ok()?.checked_add(8)?;
    let bytes = bytes.get(..riff_end)?;
    let mut at = 12;
    let (mut width, mut height, mut frames) = (0, 0, 0);
    while at < bytes.len() {
        let (kind, data, next) = webp_chunk(bytes, at)?;
        if at == 12 {
            // Flags, reserved, then 24-bit (width-1) and (height-1).
            (width, height) = (le24(data, 4)? + 1, le24(data, 7)? + 1);
        } else if kind == b"ANMF" {
            // Offsets in units of two pixels, then (width-1) and (height-1).
            let (x, y) = (le24(data, 0)? * 2, le24(data, 3)? * 2);
            let (frame_width, frame_height) = (le24(data, 6)? + 1, le24(data, 9)? + 1);
            if x + frame_width > width || y + frame_height > height {
                return None;
            }
            // The decoder allocates by the picture's own size and, behind
            // an alpha plane, indexes by it. It also looks for the next
            // frame right after an odd length, not after the padding.
            if webp_frame_picture(data)? != (frame_width, frame_height) || data.len() % 2 == 1 {
                return None;
            }
            frames += 1;
        }
        at = next;
    }
    (frames > 0).then_some(Animation {
        width,
        height,
        frames,
    })
}

/// The RIFF chunk at `at`: its kind, its data and where the next one
/// starts, as chunks are padded to an even length.
fn webp_chunk(bytes: &[u8], at: usize) -> Option<(&[u8], &[u8], usize)> {
    let kind = bytes.get(at..at + 4)?;
    let len = usize::try_from(le32(bytes, at + 4)?).ok()?;
    let end = (at + 8).checked_add(len)?;
    Some((kind, bytes.get(at + 8..end)?, end + (len & 1)))
}

/// The size of the picture in an `ANMF` chunk's data, after its 16 bytes of
/// header: lossy, alone or behind its alpha plane, or lossless.
fn webp_frame_picture(data: &[u8]) -> Option<(u32, u32)> {
    let (kind, picture, next) = webp_chunk(data, 16)?;
    if kind != b"ALPH" {
        return webp_picture(kind, picture);
    }
    let (kind, picture, _) = webp_chunk(data, next)?;
    (kind == b"VP8 ").then(|| webp_picture(kind, picture))?
}

fn be16(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 2)?;
    Some(u32::from(u16::from_be_bytes([b[0], b[1]])))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn le16(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 2)?;
    Some(u32::from(u16::from_le_bytes([b[0], b[1]])))
}

fn le24(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 3)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], 0]))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    let b = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// IHDR must be the first chunk; APNG frames must fit inside it.
fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    if be32(bytes, 8)? != 13 || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    Some((be32(bytes, 16)?, be32(bytes, 20)?))
}

/// The first frame header before any scan. Only the processes browsers
/// decode: baseline (SOF0), extended sequential (SOF1) and progressive
/// (SOF2). A height of 0 (defined later by a DNL marker) is refused.
fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        // Any number of 0xff fill bytes may precede a marker.
        while *bytes.get(at)? == 0xff {
            at += 1;
        }
        let marker = *bytes.get(at)?;
        at += 1;
        match marker {
            // Standalone markers carry no length.
            0x01 | 0xd0..=0xd7 => continue,
            // End of image or start of scan before any frame header.
            0xd9 | 0xda => return None,
            _ => {}
        }
        let length = be16(bytes, at)? as usize;
        if length < 2 {
            return None;
        }
        match marker {
            0xc0..=0xc2 => {
                // length, precision, height, width
                return Some((be16(bytes, at + 5)?, be16(bytes, at + 3)?));
            }
            // Only segments a decoder skips by length too: DHT, DQT, DNL,
            // DRI, APPn, COM. Anything else (`FF 00` stuffing included) a
            // decoder may read differently, so the size is not proven.
            0xc4 | 0xdb..=0xdd | 0xe0..=0xef | 0xfe => at += length,
            _ => return None,
        }
    }
}

/// The first chunk decides the format: `VP8 ` (lossy), `VP8L` (lossless)
/// or `VP8X` (extended; its canvas bounds every frame and the alpha plane).
fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    let (fourcc, data) = (bytes.get(12..16)?, bytes.get(20..)?);
    match fourcc {
        b"VP8X" => Some((le24(data, 4)? + 1, le24(data, 7)? + 1)),
        _ => webp_picture(fourcc, data),
    }
}

/// The size in the header of a `VP8 ` or `VP8L` chunk's data.
fn webp_picture(fourcc: &[u8], data: &[u8]) -> Option<(u32, u32)> {
    match fourcc {
        b"VP8 " => {
            if data.get(3..6)? != [0x9d, 0x01, 0x2a] {
                return None;
            }
            // 14 bits of size; the top two are an upscaling hint the
            // decoder ignores.
            Some((le16(data, 6)? & 0x3fff, le16(data, 8)? & 0x3fff))
        }
        b"VP8L" => {
            if *data.first()? != 0x2f {
                return None;
            }
            let bits = le32(data, 1)?;
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        _ => None,
    }
}

/// Minimal headers with a given size, for tests here and in `api/tests`.
#[doc(hidden)]
pub mod fixtures {
    /// PNG signature and IHDR (RGBA, 8 bit); no pixel data.
    pub fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        bytes
    }

    /// RIFF/WEBP with a lossy `VP8 ` key frame header; no pixel data.
    pub fn webp(width: u16, height: u16) -> Vec<u8> {
        let mut chunk = vec![0x10, 0x02, 0x00, 0x9d, 0x01, 0x2a];
        chunk.extend_from_slice(&width.to_le_bytes());
        chunk.extend_from_slice(&height.to_le_bytes());
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(4 + 8 + chunk.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WEBPVP8 ");
        bytes.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&chunk);
        bytes
    }

    /// A GIF of `frames` image descriptors that each cover the screen, with
    /// placeholder data sub-blocks; not decodable.
    pub fn gif(width: u16, height: u16, frames: usize) -> Vec<u8> {
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&[0, 0, 0]);
        for _ in 0..frames {
            // Graphic control extension, then the image descriptor.
            bytes.extend_from_slice(&[0x21, 0xf9, 4, 0, 10, 0, 0, 0]);
            bytes.extend_from_slice(&[0x2c, 0, 0, 0, 0]);
            bytes.extend_from_slice(&width.to_le_bytes());
            bytes.extend_from_slice(&height.to_le_bytes());
            bytes.extend_from_slice(&[0, 2, 2, 0x4c, 0x01, 0]);
        }
        bytes.push(0x3b);
        bytes
    }

    /// RIFF/WEBP with `VP8X` (animation flag set) and `frames` `ANMF`
    /// chunks that each cover the canvas and hold the header of a lossy
    /// picture of that size; no pixel data.
    pub fn animated_webp(width: u16, height: u16, frames: usize) -> Vec<u8> {
        let picture = &webp(width, height)[12..];
        animated_webp_of(width, height, &vec![picture; frames])
    }

    /// [`animated_webp`] with one frame for each of `pictures`, the chunks
    /// inside its `ANMF`.
    pub fn animated_webp_of(width: u16, height: u16, pictures: &[&[u8]]) -> Vec<u8> {
        let (width, height) = (u32::from(width), u32::from(height));
        let mut body = b"WEBPVP8X\x0a\0\0\0\x02\0\0\0".to_vec();
        body.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
        body.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
        body.extend_from_slice(b"ANIM\x06\0\0\0\0\0\0\0\0\0");
        for picture in pictures {
            body.extend_from_slice(b"ANMF");
            body.extend_from_slice(&(16 + picture.len() as u32).to_le_bytes());
            body.extend_from_slice(&[0; 6]);
            body.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
            body.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
            body.extend_from_slice(&[100, 0, 0, 0]);
            body.extend_from_slice(picture);
        }
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&body);
        bytes
    }

    /// SOI, an APP0 segment and a baseline SOF0; no scan.
    pub fn jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00];
        bytes.extend_from_slice(&[0xff, 0xff, 0xc0, 0x00, 0x11, 0x08]);
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_png_jpeg_and_webp_headers() {
        assert_eq!(dimensions(&fixtures::png(256, 256)), Some((256, 256)));
        assert_eq!(
            dimensions(&fixtures::png(15000, 15000)),
            Some((15000, 15000))
        );
        assert_eq!(dimensions(&fixtures::jpeg(960, 320)), Some((960, 320)));
        assert_eq!(dimensions(&fixtures::webp(960, 320)), Some((960, 320)));
        // VP8L: signature, then (width-1) and (height-1) in 14 bits each.
        let bits: u32 = 255 | (127 << 14);
        let mut lossless = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
        lossless.extend_from_slice(&bits.to_le_bytes());
        assert_eq!(dimensions(&lossless), Some((256, 128)));
        // VP8X: flags, reserved, then 24-bit (width-1) and (height-1).
        let mut extended = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x10\0\0\0".to_vec();
        extended.extend_from_slice(&[0x97, 0x3a, 0x00, 0x96, 0x3a, 0x00]);
        assert_eq!(dimensions(&extended), Some((15000, 14999)));
    }

    #[test]
    fn webp_scale_bits_do_not_count() {
        let mut bytes = fixtures::webp(100, 50);
        // Set both upscaling hints.
        bytes[27] |= 0xc0;
        bytes[29] |= 0xc0;
        assert_eq!(dimensions(&bytes), Some((100, 50)));
    }

    #[test]
    fn refuses_what_it_cannot_prove() {
        assert_eq!(dimensions(b"\x89PNG\r\n\x1a\nnot really pixels"), None);
        assert_eq!(dimensions(b"RIFF\x10\0\0\0WEBPVP8 pixels"), None);
        assert_eq!(dimensions(&fixtures::png(0, 10)), None);
        assert_eq!(dimensions(&fixtures::png(256, 256)[..20]), None);
        // IHDR not first.
        let mut late = fixtures::png(1, 1);
        late[12..16].copy_from_slice(b"tEXt");
        assert_eq!(dimensions(&late), None);
        // JPEG: scan before frame, unsupported process, height from DNL.
        assert_eq!(dimensions(&[0xff, 0xd8, 0xff, 0xda, 0x00, 0x02]), None);
        let mut lossless = fixtures::jpeg(10, 10);
        lossless[10] = 0xc3;
        assert_eq!(dimensions(&lossless), None);
        assert_eq!(dimensions(&fixtures::jpeg(10, 0)), None);
        assert_eq!(dimensions(&[0xff, 0xd8, 0xff]), None);
        assert_eq!(dimensions(&[0xff, 0xd8, 0x00, 0x00]), None);
        // An APP segment that claims to run past the end.
        assert_eq!(
            dimensions(&[0xff, 0xd8, 0xff, 0xe1, 0xff, 0xff, 0x00]),
            None
        );
        assert_eq!(
            dimensions(b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\0\0\0"),
            None
        );
        assert_eq!(dimensions(b"RIFF\0\0\0\0WEBPALPH\0\0\0\0"), None);
        assert_eq!(dimensions(b"GIF89a"), None);
    }

    #[test]
    fn jpeg_skips_only_segments_decoders_skip() {
        // libjpeg treats `FF 00` as stuffing and reads the 16000×16000 frame
        // behind it; skipping 0x00 by "length" would land on the small one.
        let mut bytes = vec![0xff, 0xd8, 0xff, 0x00, 0x00, 0x1a];
        bytes.extend_from_slice(&fixtures::jpeg(16000, 16000)[8..]);
        bytes.extend_from_slice(&[0xff, 0xfe, 0x00, 0x15]);
        bytes.extend_from_slice(&fixtures::jpeg(16, 16)[8..]);
        assert_eq!(dimensions(&bytes), None);
        // An unknown marker is not skipped either.
        let mut unknown = fixtures::jpeg(16, 16);
        unknown[3] = 0xc8;
        assert_eq!(dimensions(&unknown), None);
        // Tables and comments before the frame are still skipped.
        let mut tables = vec![0xff, 0xd8];
        for marker in [0xdb, 0xc4, 0xdd, 0xfe, 0xe1] {
            tables.extend_from_slice(&[0xff, marker, 0x00, 0x04, 0x00, 0x00]);
        }
        tables.extend_from_slice(&fixtures::jpeg(64, 32)[8..]);
        assert_eq!(dimensions(&tables), Some((64, 32)));
    }

    #[test]
    fn counts_gif_frames_without_decoding() {
        let declared = |width, height, frames| {
            Some(Animation {
                width,
                height,
                frames,
            })
        };
        assert_eq!(animation(&fixtures::gif(64, 64, 1)), declared(64, 64, 1));
        assert_eq!(
            animation(&fixtures::gif(512, 300, 201)),
            declared(512, 300, 201)
        );
        assert!(is_animation(&fixtures::gif(64, 64, 1)));
        // A global colour table (4 entries) before the first frame.
        let mut table = fixtures::gif(8, 8, 2);
        table[10] = 0x81;
        table.splice(13..13, [0; 12]);
        assert_eq!(animation(&table), declared(8, 8, 2));
        // Large data sub-blocks are skipped by their length.
        let mut long = fixtures::gif(8, 8, 1);
        let data = long.len() - 5;
        long.splice(data..data + 3, [255].into_iter().chain([7; 255]));
        assert_eq!(animation(&long), declared(8, 8, 1));
    }

    #[test]
    fn refuses_gifs_it_cannot_walk() {
        let gif = fixtures::gif(64, 64, 2);
        assert_eq!(animation(&gif[..gif.len() - 1]), None, "no trailer");
        assert_eq!(animation(&gif[..30]), None, "cut in a frame");
        assert_eq!(animation(&fixtures::gif(64, 64, 0)), None, "no frame");
        // A frame wider than the screen, or pushed past its edge.
        // The frame's descriptor follows the 13-byte header and the
        // 8-byte graphic control extension: left, top, width, height.
        let mut wide = fixtures::gif(64, 64, 1);
        assert_eq!(wide[21], 0x2c);
        wide[26] = 65;
        assert_eq!(animation(&wide), None);
        let mut shifted = fixtures::gif(64, 64, 1);
        shifted[22] = 1;
        assert_eq!(animation(&shifted), None);
        // An unknown block.
        let mut unknown = fixtures::gif(64, 64, 1);
        unknown[13] = 0x00;
        assert_eq!(animation(&unknown), None);
        assert_eq!(animation(b"GIF89a"), None);
        // Still pictures are not animations.
        assert_eq!(animation(&fixtures::png(64, 64)), None);
        assert!(!is_animation(&fixtures::png(64, 64)));
        assert!(!is_animation(&fixtures::webp(64, 64)));
    }

    #[test]
    fn counts_animated_webp_frames() {
        let bytes = fixtures::animated_webp(300, 300, 3);
        assert!(is_animation(&bytes));
        assert_eq!(
            animation(&bytes),
            Some(Animation {
                width: 300,
                height: 300,
                frames: 3,
            })
        );
        // VP8X without the animation flag: a still picture.
        let mut still = fixtures::animated_webp(300, 300, 1);
        still[20] = 0x10;
        assert!(!is_animation(&still));
        assert_eq!(animation(&still), None);
        // A chunk running past the RIFF size, and a frame past the canvas.
        assert_eq!(animation(&bytes[..bytes.len() - 1]), None);
        let mut shifted = fixtures::animated_webp(300, 300, 1);
        // The first `ANMF` chunk's X offset, in units of two pixels.
        let anmf = 12 + 18 + 14;
        assert_eq!(&shifted[anmf..anmf + 4], b"ANMF");
        shifted[anmf + 8] = 1;
        assert_eq!(animation(&shifted), None);
        assert_eq!(
            animation(&fixtures::animated_webp(300, 300, 0)),
            None,
            "no frame"
        );
    }

    /// The decoder takes a frame's picture at the size its own header says,
    /// and compares it with the frame's only afterwards, or, behind an
    /// alpha plane, not at all.
    #[test]
    fn refuses_webp_frames_whose_picture_has_another_size() {
        let of = |pictures: &[&[u8]]| animation(&fixtures::animated_webp_of(64, 64, pictures));
        let lossy = |width, height| fixtures::webp(width, height)[12..].to_vec();
        let lossless = |edge: u32| {
            let bits = (edge - 1) | ((edge - 1) << 14);
            [&b"VP8L\x05\0\0\0\x2f"[..], &bits.to_le_bytes(), &[0]].concat()
        };
        let behind_alpha = |picture: &[u8]| [&b"ALPH\x01\0\0\0\0\0"[..], picture].concat();
        assert!(of(&[&lossy(64, 64), &lossless(64), &behind_alpha(&lossy(64, 64))]).is_some());

        for (what, picture) in [
            ("a huge lossy picture", lossy(16383, 16383)),
            ("a smaller one", lossy(64, 63)),
            ("a huge lossless picture", lossless(16383)),
            (
                "a huge one behind alpha",
                behind_alpha(&lossy(16383, 16383)),
            ),
            ("lossless behind alpha", behind_alpha(&lossless(64))),
            ("alpha alone", behind_alpha(&[])),
            ("another chunk first", b"EXIF\0\0\0\0".to_vec()),
            ("no picture", Vec::new()),
            ("an odd length", [&lossy(64, 64)[..], &[0]].concat()),
        ] {
            assert_eq!(of(&[&picture]), None, "{what}");
            // Clients decode every frame, not only the first.
            assert_eq!(of(&[&lossy(64, 64), &picture]), None, "{what}, second");
        }
    }

    #[test]
    fn fits_checks_both_edges() {
        assert!(fits(&fixtures::png(256, 256), 256, 256));
        assert!(fits(&fixtures::png(64, 64), 256, 256));
        assert!(!fits(&fixtures::png(257, 256), 256, 256));
        assert!(!fits(&fixtures::png(256, 257), 256, 256));
        assert!(!fits(&fixtures::webp(960, 321), 960, 320));
        assert!(!fits(b"\x89PNG\r\n\x1a\n", 256, 256));
    }
}
