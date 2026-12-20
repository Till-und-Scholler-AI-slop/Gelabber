//! What a file to attach shows in its chip (GEL-267): a picture the chat
//! shows as its thumbnail, decoded on this device off the UI thread; any
//! other file, and a picture too large or unreadable, as the icon of its
//! type. A spoiler stays visible to the one sending it.

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use egui::{ColorImage, TextureHandle};
use gelabber_client::OutgoingFile;
use parking_lot::Mutex;

use super::attachments::is_image;
use crate::icons::Icon;

/// A thumbnail's side in pixels: 40 points at twice the density.
const SIDE: u32 = 80;

/// What a chip shows for its file.
#[derive(Clone)]
pub enum Thumb {
    /// A picture still being decoded.
    Pending,
    Picture(TextureHandle),
    Icon(Icon),
}

/// A picture's decode: running, or done (`None`: no picture came out).
enum Decode {
    Running,
    Done(Option<ColorImage>),
    Shown(Thumb),
}

/// One file's thumbnail. `data` keeps the key's address from being reused
/// by another file while the entry lives.
struct Entry {
    data: Weak<Vec<u8>>,
    decode: Decode,
}

/// The thumbnails of one context, by the address of the file's bytes.
type Cache = Arc<Mutex<HashMap<usize, Entry>>>;

fn cache_id() -> egui::Id {
    egui::Id::unique("gelabber-chip-thumbs")
}

/// The icon of a file of `content_type`.
pub fn icon(content_type: &str) -> Icon {
    match content_type.split('/').next() {
        Some("image") => Icon::Image,
        Some("audio") => Icon::Music,
        Some("video") => Icon::Play,
        _ => Icon::File,
    }
}

/// What `file`'s chip shows now; a picture starts decoding the first time
/// it is asked for, and a repaint follows when it is done.
pub fn thumb(ctx: &egui::Context, file: &OutgoingFile) -> Thumb {
    if !is_image(&file.content_type) {
        return Thumb::Icon(icon(&file.content_type));
    }
    let cache = ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(cache_id()).clone());
    let mut entries = cache.lock();
    entries.retain(|_, e| e.data.strong_count() > 0);
    let key = Arc::as_ptr(&file.data) as usize;
    let Some(entry) = entries.get_mut(&key) else {
        entries.insert(
            key,
            Entry {
                data: Arc::downgrade(&file.data),
                decode: Decode::Running,
            },
        );
        drop(entries);
        let (ctx, cache, data) = (ctx.clone(), cache.clone(), file.data.clone());
        crate::images::decode_off_thread(Box::new(move || {
            // A decoder that panics on a crafted file gives the icon.
            let image = std::panic::catch_unwind(|| crate::images::thumbnail(&data, SIDE))
                .ok()
                .flatten();
            if let Some(entry) = cache.lock().get_mut(&key) {
                entry.decode = Decode::Done(image);
            }
            ctx.request_repaint();
        }));
        return Thumb::Pending;
    };
    match &mut entry.decode {
        Decode::Running => Thumb::Pending,
        Decode::Shown(thumb) => thumb.clone(),
        Decode::Done(image) => {
            let thumb = match image.take() {
                Some(image) => Thumb::Picture(ctx.load_texture(
                    "gelabber-chip-thumb",
                    image,
                    crate::images::PHOTO,
                )),
                None => Thumb::Icon(Icon::Image),
            };
            entry.decode = Decode::Shown(thumb.clone());
            thumb
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn file(content_type: &str, data: Vec<u8>) -> OutgoingFile {
        OutgoingFile {
            filename: "datei".into(),
            content_type: content_type.into(),
            data: Arc::new(data),
            description: None,
            voice: None,
            spoiler: false,
        }
    }

    /// What `file`'s chip shows once its decode is done.
    pub(crate) fn settled(ctx: &egui::Context, file: &OutgoingFile) -> Thumb {
        let mut thumb = Thumb::Pending;
        crate::app::testkit::eventually("the thumbnail", || {
            thumb = super::thumb(ctx, file);
            !matches!(thumb, Thumb::Pending)
        });
        thumb
    }

    fn icon_of(thumb: Thumb) -> Option<Icon> {
        match thumb {
            Thumb::Icon(icon) => Some(icon),
            _ => None,
        }
    }

    #[test]
    fn a_picture_shows_itself_within_80_pixels() {
        let ctx = egui::Context::default();
        let png = file("image/png", crate::images::tests::png(300, 200));
        let Thumb::Picture(texture) = settled(&ctx, &png) else {
            panic!("no picture");
        };
        assert_eq!(texture.resolution(), [80, 80]);
        // A small one is not made larger.
        let small = file("image/png", crate::images::tests::png(30, 20));
        let Thumb::Picture(texture) = settled(&ctx, &small) else {
            panic!("no picture");
        };
        assert_eq!(texture.resolution(), [20, 20]);
    }

    /// The sender sees the picture a spoiler covers for the others.
    #[test]
    fn a_spoiler_shows_its_picture_to_the_sender() {
        let ctx = egui::Context::default();
        let png = OutgoingFile {
            spoiler: true,
            ..file("image/png", crate::images::tests::png(100, 100))
        };
        assert!(matches!(settled(&ctx, &png), Thumb::Picture(_)));
    }

    #[test]
    fn other_files_and_broken_or_huge_pictures_show_their_type() {
        let ctx = egui::Context::default();
        let cases = [
            ("text/plain", b"Sonne".to_vec(), Icon::File),
            ("audio/ogg", b"OggS".to_vec(), Icon::Music),
            ("video/mp4", Vec::new(), Icon::Play),
            ("image/png", b"\x89PNG kaputt".to_vec(), Icon::Image),
            // More pixels than a picture may have, by its header alone.
            (
                "image/png",
                crate::images::tests::png_header(10_000, 10_000),
                Icon::Image,
            ),
            // Not a picture the chat shows.
            ("image/svg+xml", b"<svg/>".to_vec(), Icon::Image),
        ];
        for (content_type, data, want) in cases {
            let f = file(content_type, data);
            assert_eq!(icon_of(settled(&ctx, &f)), Some(want), "{content_type}");
        }
    }
}
