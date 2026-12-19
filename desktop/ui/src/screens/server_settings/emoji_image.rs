//! The picture of a server's own emoji before its upload (GEL-349; web
//! servers/emojiImage.ts): a PNG, JPEG, WebP or GIF that does not move,
//! scaled to what the server takes.

use std::io::Cursor;

use egui::ColorImage;
use gelabber_i18n::server_settings as texts;
use image::{AnimationDecoder, ImageFormat, ImageReader};

use crate::screens::settings::controls;

const MAX_BYTES: usize = 256 * 1024;
const MAX_EDGE: u32 = 128;

/// A picture ready for its upload.
pub(super) struct Picture {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    /// The same, to be shown.
    pub pixels: ColorImage,
}

/// The file whole, no side above [`MAX_EDGE`], or why it does not do.
pub(super) fn prepare(bytes: &[u8]) -> Result<Picture, String> {
    if bytes.len() > MAX_BYTES {
        return Err(texts::emoji_too_large().into());
    }
    let unreadable = || controls::unreadable();
    let format = image::guess_format(bytes).map_err(|_| unreadable())?;
    if moves(bytes, format).map_err(|_| unreadable())? {
        return Err(texts::emoji_animated().into());
    }
    // The reader refuses a picture that would not fit in memory.
    let mut picture = ImageReader::with_format(Cursor::new(bytes), format)
        .decode()
        .map_err(|_| unreadable())?;
    if picture.width().max(picture.height()) > MAX_EDGE {
        picture = picture.resize(MAX_EDGE, MAX_EDGE, image::imageops::FilterType::Lanczos3);
    }
    let pixels = picture.to_rgba8();
    let size = [pixels.width() as usize, pixels.height() as usize];
    let shown = ColorImage::from_rgba_unmultiplied(size, pixels.as_raw());
    let (bytes, content_type) = controls::encode_image(pixels)?;
    Ok(Picture {
        bytes,
        content_type,
        pixels: shown,
    })
}

/// Whether the picture is an animation of more than one frame.
fn moves(bytes: &[u8], format: ImageFormat) -> image::ImageResult<bool> {
    let file = Cursor::new(bytes);
    Ok(match format {
        ImageFormat::Png => image::codecs::png::PngDecoder::new(file)?.is_apng()?,
        ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(file)?.has_animation(),
        ImageFormat::Gif => {
            let frames = image::codecs::gif::GifDecoder::new(file)?.into_frames();
            frames.take(2).count() > 1
        }
        _ => false,
    })
}

/// `emojiNameFrom`: a name for the emoji from its file's, as far as names
/// allow.
pub(super) fn name_from(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let mut name = String::new();
    for c in stem.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            name.push(c);
        } else if !name.ends_with('_') {
            name.push('_');
        }
    }
    let name = name.trim_matches('_');
    name[..name.len().min(super::emoji::NAME_MAX)].to_owned()
}

#[cfg(test)]
mod tests {
    use image::{Delay, DynamicImage, Frame, Rgba, RgbaImage};

    use super::*;

    fn encoded(width: u32, height: u32, color: [u8; 4], format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, Rgba(color)))
            .write_to(&mut out, format)
            .expect("encoded");
        out.into_inner()
    }

    fn gif(frames: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
        for n in 0..frames {
            let still = RgbaImage::from_pixel(8, 8, Rgba([n as u8 * 90, 0, 0, 255]));
            encoder
                .encode_frame(Frame::from_parts(
                    still,
                    0,
                    0,
                    Delay::from_numer_denom_ms(100, 1),
                ))
                .expect("a frame");
        }
        drop(encoder);
        out
    }

    fn error(bytes: &[u8]) -> Option<String> {
        prepare(bytes).err()
    }

    const RED: [u8; 4] = [200, 0, 0, 255];
    const CLEAR: [u8; 4] = [200, 0, 0, 60];

    /// Scaled to fit with its proportions kept, never enlarged, and encoded
    /// as the server icon is.
    #[test]
    fn a_picture_is_scaled_to_fit() {
        let sent = |bytes: &[u8]| {
            let picture = prepare(bytes).expect("prepared");
            let there = image::load_from_memory(&picture.bytes).expect("a picture");
            assert_eq!(
                picture.pixels.resolution(),
                [there.width() as usize, there.height() as usize]
            );
            (there.width(), there.height(), picture.content_type)
        };
        let png = |w, h, color| encoded(w, h, color, ImageFormat::Png);
        assert_eq!(sent(&png(400, 100, CLEAR)), (128, 32, "image/png"));
        assert_eq!(sent(&png(100, 400, RED)), (32, 128, "image/jpeg"));
        assert_eq!(sent(&png(40, 20, CLEAR)), (40, 20, "image/png"));
        let webp = encoded(200, 200, CLEAR, ImageFormat::WebP);
        assert_eq!(sent(&webp), (128, 128, "image/png"));
        assert_eq!(sent(&gif(1)), (8, 8, "image/jpeg"));
    }

    #[test]
    fn a_picture_that_moves_is_refused() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let animated = Some("Animierte Bilder gehen nicht. Nimm ein Bild ohne Animation.".into());
        assert_eq!(error(&gif(2)), animated);
        // An APNG: the chunk that says so follows the header.
        let mut png = encoded(8, 8, RED, ImageFormat::Png);
        let mut chunk = b"acTL\0\0\0\x02\0\0\0\0".to_vec();
        let crc = crc32(&chunk);
        chunk.splice(0..0, 8u32.to_be_bytes());
        chunk.extend(crc.to_be_bytes());
        png.splice(33..33, chunk);
        assert_eq!(error(&png), animated);
    }

    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
                (crc >> 1) ^ (0xedb8_8320 * (crc & 1))
            })
        })
    }

    #[test]
    fn a_file_too_heavy_or_no_picture_is_refused() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        assert_eq!(
            error(&vec![0; MAX_BYTES + 1]).as_deref(),
            Some("Das Bild darf höchstens 256 KiB groß sein.")
        );
        assert_eq!(error(b"not a picture"), Some(controls::unreadable()));
    }

    #[test]
    fn the_name_comes_from_the_file() {
        assert_eq!(name_from("party.png"), "party");
        assert_eq!(name_from("Große Party (2).webp"), "Gro_e_Party_2");
        assert_eq!(name_from("a.b"), "a");
        assert_eq!(name_from("🎉.png"), "");
        assert_eq!(
            name_from(&format!("{}.png", "x".repeat(40))),
            "x".repeat(32)
        );
    }
}
