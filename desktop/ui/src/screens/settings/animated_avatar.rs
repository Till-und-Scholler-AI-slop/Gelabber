//! An animated picture picked as the avatar (GEL-330): an animated GIF or
//! WebP within the server's limits uploads as it is, never cropped; one
//! outside them can give its first frame to the crop dialog instead. The
//! limits are read from the file's headers, as the server reads them.

use egui::{CornerRadius, Rect, Sense, Vec2};
use gelabber_i18n::{common, settings as texts};

use crate::text;
use crate::theme::Theme;
use crate::widgets::crop::Picture;
use crate::widgets::{Button, Modal};

/// The longest side an animated avatar may have; it must be square.
const MAX_SIDE: u32 = 512;
/// The largest file an animated avatar may be.
const MAX_BYTES: usize = 2 * 1024 * 1024;
/// The most frames an animated avatar may have.
const MAX_FRAMES: u32 = 200;

/// An animated GIF or WebP as its headers describe it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Animation {
    /// `image/gif` or `image/webp`, what it uploads as.
    pub kind: &'static str,
    pub width: u32,
    pub height: u32,
    /// Counted up to one past [`MAX_FRAMES`].
    pub frames: u32,
}

impl Animation {
    /// Whether a file of `len` bytes with this animation is within the
    /// limits: square, at most 512×512, 2 MiB and 200 frames.
    pub fn fits(&self, len: usize) -> bool {
        self.width == self.height
            && (1..=MAX_SIDE).contains(&self.width)
            && len <= MAX_BYTES
            && self.frames <= MAX_FRAMES
    }
}

/// The animation `bytes` hold: a GIF or WebP of two frames or more. `None`
/// for a still picture, any other type, or headers cut short.
pub fn read(bytes: &[u8]) -> Option<Animation> {
    gif(bytes)
        .or_else(|| webp(bytes))
        .filter(|animation| animation.frames > 1)
}

/// The logical screen and the image descriptors of a GIF; the blocks are
/// stepped over, nothing is decompressed.
fn gif(b: &[u8]) -> Option<Animation> {
    if !(b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a")) {
        return None;
    }
    let u16_at = |i: usize| {
        b.get(i..i + 2)
            .map(|s| u32::from(u16::from_le_bytes([s[0], s[1]])))
    };
    let (width, height) = (u16_at(6)?, u16_at(8)?);
    let mut i = 13 + colour_table(*b.get(10)?);
    let mut frames = 0;
    while frames <= MAX_FRAMES {
        match b.get(i) {
            // Image descriptor: 10 bytes, its colour table, the LZW code
            // size, then the data's sub-blocks.
            Some(0x2C) => {
                i = sub_blocks(b, i + 10 + colour_table(*b.get(i + 9)?) + 1)?;
                frames += 1;
            }
            // Extension: its label, then sub-blocks.
            Some(0x21) => i = sub_blocks(b, i + 2)?,
            // The trailer, or what no GIF holds.
            _ => break,
        }
    }
    Some(Animation {
        kind: "image/gif",
        width,
        height,
        frames,
    })
}

/// The bytes of the colour table a GIF's `packed` field announces.
fn colour_table(packed: u8) -> usize {
    if packed & 0x80 == 0 {
        0
    } else {
        3 << ((packed & 7) + 1)
    }
}

/// Where the sub-blocks starting at `i` end, after their empty one.
fn sub_blocks(b: &[u8], mut i: usize) -> Option<usize> {
    loop {
        let len = usize::from(*b.get(i)?);
        i += 1 + len;
        if len == 0 {
            return Some(i);
        }
    }
}

/// The `VP8X` canvas and the `ANMF` frames of a WebP's RIFF chunks.
fn webp(b: &[u8]) -> Option<Animation> {
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WEBP" {
        return None;
    }
    let u24 = |s: &[u8]| u32::from_le_bytes([s[0], s[1], s[2], 0]);
    let (mut canvas, mut frames) = (None, 0);
    let mut i = 12;
    while frames <= MAX_FRAMES
        && let Some(head) = b.get(i..i + 8)
    {
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let body = i + 8;
        match &head[..4] {
            b"VP8X" => {
                let d = b.get(body..body + 10)?;
                canvas = Some((1 + u24(&d[4..7]), 1 + u24(&d[7..10])));
            }
            b"ANMF" => frames += 1,
            _ => {}
        }
        // Chunks are padded to an even length.
        i = body.saturating_add(len).saturating_add(len & 1);
    }
    let (width, height) = canvas?;
    Some(Animation {
        kind: "image/webp",
        width,
        height,
        frames,
    })
}

/// What a picked animated picture can become.
pub enum Animated {
    /// Within the limits: the file as it is and its type.
    Fits(Vec<u8>, &'static str),
    /// Outside them: only its first frame.
    Outside,
}

impl Animated {
    /// What `bytes` can become as an avatar; `None` for a still picture.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        let animation = read(bytes)?;
        Some(if animation.fits(bytes.len()) {
            Self::Fits(bytes.to_vec(), animation.kind)
        } else {
            Self::Outside
        })
    }
}

/// What the dialog was answered with.
pub enum Answer {
    Cancel,
    /// "Hochladen" for one that fits, "Erstes Bild verwenden" for one
    /// outside the limits.
    Go,
}

/// The dialog in place of the crop step: the picture's first frame, round
/// as lists show it, and what happens to the animation.
pub struct AnimatedDialog {
    pub picture: Picture,
    pub animated: Animated,
}

impl AnimatedDialog {
    /// Draws the dialog; `Some` once it was answered.
    pub fn show(&self, ctx: &egui::Context) -> Option<Answer> {
        let fits = matches!(self.animated, Animated::Fits(..));
        let (mut go, mut cancel) = (false, false);
        let output = Modal::new("animated-avatar", texts::animated_avatar_title()).show(
            ctx,
            |ui| {
                let theme = Theme::of(ui.ctx());
                let side = 96.0;
                let (row, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), side), Sense::hover());
                let disc = Rect::from_center_size(row.center(), Vec2::splat(side));
                let preview = &self.picture.preview;
                let round = CornerRadius::same((side / 2.0) as u8);
                crate::images::paint_cover(ui.painter(), disc, round, preview);
                ui.add_space(16.0);
                let message = if fits {
                    texts::animated_avatar_fits()
                } else {
                    texts::animated_avatar_outside()
                };
                let width = ui.available_width();
                super::controls::read_paragraph(
                    ui,
                    "gelabber-animated-avatar-message",
                    egui::Role::Label,
                    message,
                    text::UI,
                    theme.c.text,
                    width,
                );
            },
            Some(&mut |ui: &mut egui::Ui| {
                crate::screens::shell::overlays::row(ui, 36.0, 8.0, |ui| {
                    cancel |= ui.add(Button::new(common::cancel()).ghost()).clicked();
                    let label = if fits {
                        texts::animated_avatar_upload()
                    } else {
                        texts::animated_avatar_first_frame()
                    };
                    go |= ui.add(Button::new(label).primary()).clicked();
                });
            }),
        );
        if output.close_requested || cancel {
            Some(Answer::Cancel)
        } else if go {
            Some(Answer::Go)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images::tests::animated_gif;

    /// A WebP of RIFF chunks: a `VP8X` canvas of `width`×`height` with the
    /// animation flag, and `frames` `ANMF` chunks of odd length (padded).
    fn animated_webp(width: u32, height: u32, frames: usize) -> Vec<u8> {
        let mut chunks = Vec::new();
        let mut vp8x = vec![0x02, 0, 0, 0];
        vp8x.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
        vp8x.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
        for (name, body) in std::iter::once((b"VP8X", vp8x))
            .chain(std::iter::once((b"ANIM", vec![0; 6])))
            .chain((0..frames).map(|_| (b"ANMF", vec![0; 17])))
        {
            chunks.extend_from_slice(name);
            chunks.extend_from_slice(&(body.len() as u32).to_le_bytes());
            let odd = body.len() % 2 == 1;
            chunks.extend_from_slice(&body);
            if odd {
                chunks.push(0);
            }
        }
        let mut b = b"RIFF".to_vec();
        b.extend_from_slice(&(chunks.len() as u32 + 4).to_le_bytes());
        b.extend_from_slice(b"WEBP");
        b.extend_from_slice(&chunks);
        b
    }

    #[test]
    fn a_gif_is_read_from_its_headers() {
        assert_eq!(
            read(&animated_gif(64, 48, 3)),
            Some(Animation {
                kind: "image/gif",
                width: 64,
                height: 48,
                frames: 3
            })
        );
        // One frame is a still picture.
        assert_eq!(read(&animated_gif(64, 64, 1)), None);
        // Counting stops past the limit.
        assert_eq!(
            read(&animated_gif(8, 8, 500)).map(|a| a.frames),
            Some(MAX_FRAMES + 1)
        );
        // Cut short inside a frame.
        let gif = animated_gif(8, 8, 3);
        assert_eq!(read(&gif[..gif.len() - 4]), None);
    }

    #[test]
    fn a_webp_is_read_from_its_chunks() {
        assert_eq!(
            read(&animated_webp(300, 300, 4)),
            Some(Animation {
                kind: "image/webp",
                width: 300,
                height: 300,
                frames: 4
            })
        );
        assert_eq!(read(&animated_webp(300, 300, 1)), None);
        assert_eq!(read(b"RIFF\0\0\0\0WEBPVP8 "), None);
    }

    #[test]
    fn still_pictures_are_no_animation() {
        let mut png = Vec::new();
        image::RgbaImage::new(4, 4)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png");
        assert_eq!(read(&png), None);
        assert_eq!(read(b"GIF8"), None);
        assert_eq!(read(b""), None);
    }

    /// Square, at most 512×512, 2 MiB and 200 frames.
    #[test]
    fn the_limits_are_the_servers() {
        let animation = |width, height, frames| Animation {
            kind: "image/gif",
            width,
            height,
            frames,
        };
        assert!(animation(512, 512, 200).fits(MAX_BYTES));
        assert!(animation(1, 1, 2).fits(10));
        assert!(!animation(512, 511, 2).fits(10));
        assert!(!animation(513, 513, 2).fits(10));
        assert!(!animation(0, 0, 2).fits(10));
        assert!(!animation(64, 64, 201).fits(10));
        assert!(!animation(64, 64, 2).fits(MAX_BYTES + 1));
        assert!(matches!(
            Animated::of(&animated_gif(64, 64, 2)),
            Some(Animated::Fits(_, "image/gif"))
        ));
        assert!(matches!(
            Animated::of(&animated_gif(600, 400, 2)),
            Some(Animated::Outside)
        ));
        assert!(Animated::of(&animated_gif(64, 64, 1)).is_none());
    }

    #[test]
    fn the_dialog_shows_the_first_frame() {
        let mut dialog = None;
        let mut h = egui_kittest::Harness::builder()
            .with_size(egui::vec2(700.0, 600.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::ensure(ui.ctx());
                let dialog = dialog.get_or_insert_with(|| AnimatedDialog {
                    picture: Picture {
                        full: std::sync::Arc::new(image::DynamicImage::new_rgba8(4, 4)),
                        preview: ui.ctx().load_texture(
                            "the first frame",
                            egui::ColorImage::filled([4, 4], egui::Color32::GOLD),
                            Default::default(),
                        ),
                    },
                    animated: Animated::Outside,
                });
                dialog.show(ui.ctx());
            });
        h.run_steps(3);
        let at = crate::images::tests::pictured(&h, "the first frame").expect("the picture");
        assert_eq!(at.size(), Vec2::splat(96.0));
    }
}
