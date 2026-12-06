//! The sender's picture in a notification (GEL-201): an avatar this server
//! stores, fetched through the session, decoded and scaled down off the UI
//! thread, and kept for the next notification. A linked avatar (another
//! host's `https://…`) is left out: a notification contacts no foreign
//! host. The web does the same in pwa/notifications.ts `notificationIcon`.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;

/// The side a picture is scaled down to: the services show it at 48 to 96
/// pixels.
pub const SIDE: u32 = 96;
/// How long a notification waits for its picture before it shows without
/// one (the web's `ICON_WAIT_MS`, GEL-514). The fetch goes on, and the
/// picture is kept for the next notification.
pub const WAIT_MS: i64 = 400;
/// Pictures kept; beyond, all make room and are fetched again when needed.
const KEPT: usize = 64;
/// No avatar is larger: the server scales an upload down.
const MAX_EDGE: u32 = 4096;

/// A decoded avatar: RGBA with straight alpha, four bytes a pixel, rows
/// without padding.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.width, self.height)
    }
}

impl Picture {
    /// PNG, JPEG, WebP or GIF (first frame), at most [`SIDE`] on its longer
    /// edge; `None` for anything else.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_EDGE);
        limits.max_image_height = Some(MAX_EDGE);
        limits.max_alloc = Some(u64::from(MAX_EDGE) * u64::from(MAX_EDGE) * 4);
        reader.limits(limits);
        let image = reader.decode().ok()?;
        let image = if image.width().max(image.height()) > SIDE {
            image.resize(SIDE, SIDE, image::imageops::FilterType::Triangle)
        } else {
            image
        };
        let image = image.to_rgba8();
        Some(Self {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        })
    }

    /// The picture as a PNG file in `dir`, for a service that takes a file
    /// and no pixels (Windows toasts). One file per picture: written once.
    #[cfg(any(windows, test))]
    pub fn save(&self, dir: &std::path::Path) -> Option<std::path::PathBuf> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (self.width, self.height, &self.rgba).hash(&mut hasher);
        let path = dir.join(format!("{:016x}.png", hasher.finish()));
        if path.is_file() {
            return Some(path);
        }
        let image = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone())?;
        let mut png = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .ok()?;
        crate::platform::paths::write_atomic(&path, &png, true).ok()?;
        Some(path)
    }
}

enum Slot {
    Loading,
    /// Still on its way after a notice gave up waiting for it: the next
    /// ones show without it at once.
    Late,
    Ready(Arc<Picture>),
    Failed,
}

/// What is known about an avatar's picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    Ready(Arc<Picture>),
    /// Asked for; [`Pictures::settle`] answers.
    Loading,
    /// No picture: none set, a linked one, or it could not be fetched.
    None,
}

#[derive(Default)]
struct Inner {
    slots: HashMap<String, Slot>,
    /// Asked for and not yet handed out by [`Pictures::take_wanted`].
    wanted: Vec<String>,
}

/// The pictures of the avatars that notifications showed.
#[derive(Clone, Default)]
pub struct Pictures {
    inner: Arc<Mutex<Inner>>,
}

impl Pictures {
    /// The picture of `avatar` for a new notification; asks for it the
    /// first time, and again after a failure.
    pub fn want(&self, avatar: Option<&str>) -> Lookup {
        let Some(url) =
            avatar.filter(|url| crate::screens::settings::profile::is_uploaded_avatar(url))
        else {
            return Lookup::None;
        };
        let mut inner = self.inner.lock();
        match inner.slots.get(url) {
            Some(Slot::Ready(picture)) => return Lookup::Ready(picture.clone()),
            Some(Slot::Loading) => return Lookup::Loading,
            Some(Slot::Late) => return Lookup::None,
            Some(Slot::Failed) | None => {}
        }
        if inner.slots.len() >= KEPT {
            inner
                .slots
                .retain(|_, slot| matches!(slot, Slot::Loading | Slot::Late));
        }
        inner.slots.insert(url.to_owned(), Slot::Loading);
        inner.wanted.push(url.to_owned());
        Lookup::Loading
    }

    /// The same for a notification that already waits: asks for nothing.
    pub fn waited(&self, url: &str) -> Lookup {
        match self.inner.lock().slots.get(url) {
            Some(Slot::Ready(picture)) => Lookup::Ready(picture.clone()),
            Some(Slot::Loading) => Lookup::Loading,
            Some(Slot::Late | Slot::Failed) | None => Lookup::None,
        }
    }

    /// A notice waited [`WAIT_MS`] for `url` in vain. The fetch may take
    /// much longer (a slow server, up to the download's own limit): until
    /// it ends, notices of this author show without a picture and do not
    /// wait again.
    pub fn late(&self, url: &str) {
        if let Some(slot @ Slot::Loading) = self.inner.lock().slots.get_mut(url) {
            *slot = Slot::Late;
        }
    }

    /// The avatars to fetch now.
    pub fn take_wanted(&self) -> Vec<String> {
        std::mem::take(&mut self.inner.lock().wanted)
    }

    /// The fetch of `url`, which settles it once it ends ([`Fetch`]).
    pub fn fetch(&self, url: String) -> Fetch {
        Fetch {
            pictures: self.clone(),
            url,
            open: true,
        }
    }

    /// The fetch of `url` ended, with the file's bytes or without. Decodes:
    /// not for the UI thread.
    pub fn settle(&self, url: &str, bytes: Option<&[u8]>) {
        // A decoder that panics on a crafted file fails the picture only.
        let picture = bytes.and_then(|bytes| {
            std::panic::catch_unwind(|| Picture::decode(bytes))
                .ok()
                .flatten()
        });
        let slot = match picture {
            Some(picture) => Slot::Ready(Arc::new(picture)),
            None => Slot::Failed,
        };
        self.inner.lock().slots.insert(url.to_owned(), slot);
    }
}

/// One fetch of a picture ([`Pictures::fetch`]). Dropped before it
/// [`settle`](Fetch::settle)s (its task ended early, a panic), it settles
/// without a picture: a slot left loading would hold back every later
/// notice of that author for the whole wait, and the picture would never
/// be asked for again.
pub struct Fetch {
    pictures: Pictures,
    url: String,
    open: bool,
}

impl Fetch {
    /// [`Pictures::settle`].
    pub fn settle(mut self, bytes: Option<&[u8]>) {
        self.open = false;
        self.pictures.settle(&self.url, bytes);
    }
}

impl Drop for Fetch {
    fn drop(&mut self) {
        if self.open {
            self.pictures.settle(&self.url, None);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const AVATAR: &str =
        "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/1b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";

    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([200, 100, 50, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png");
        png
    }

    #[test]
    fn an_uploaded_avatar_is_asked_for_once_and_kept() {
        let pictures = Pictures::default();
        assert_eq!(pictures.want(Some(AVATAR)), Lookup::Loading);
        assert_eq!(pictures.take_wanted(), vec![AVATAR.to_owned()]);
        // A second notification while it loads asks for nothing more.
        assert_eq!(pictures.want(Some(AVATAR)), Lookup::Loading);
        assert!(pictures.take_wanted().is_empty());
        pictures.settle(AVATAR, Some(&png(300, 150)));
        let Lookup::Ready(picture) = pictures.want(Some(AVATAR)) else {
            panic!("no picture");
        };
        // Scaled down to the side a service shows, in its proportions.
        assert_eq!((picture.width, picture.height), (SIDE, SIDE / 2));
        assert_eq!(picture.rgba.len(), (SIDE * SIDE / 2 * 4) as usize);
        assert_eq!(&picture.rgba[..4], &[200, 100, 50, 255]);
        assert!(pictures.take_wanted().is_empty());
    }

    #[test]
    fn a_linked_avatar_or_none_is_never_fetched() {
        let pictures = Pictures::default();
        assert_eq!(pictures.want(None), Lookup::None);
        assert_eq!(
            pictures.want(Some("https://bilder.example/ada.png")),
            Lookup::None
        );
        assert_eq!(pictures.want(Some("/api/avatars/x/y")), Lookup::None);
        assert!(pictures.take_wanted().is_empty());
    }

    #[test]
    fn a_picture_that_failed_is_asked_for_again_with_the_next_notification() {
        let pictures = Pictures::default();
        assert_eq!(pictures.want(Some(AVATAR)), Lookup::Loading);
        pictures.take_wanted();
        pictures.settle(AVATAR, Some(b"kein Bild"));
        // The notification that waited shows without one and asks no more.
        assert_eq!(pictures.waited(AVATAR), Lookup::None);
        assert!(pictures.take_wanted().is_empty());
        assert_eq!(pictures.want(Some(AVATAR)), Lookup::Loading);
        assert_eq!(pictures.take_wanted(), vec![AVATAR.to_owned()]);
        pictures.settle(AVATAR, None);
        assert_eq!(pictures.waited(AVATAR), Lookup::None);
    }

    #[test]
    fn a_small_picture_keeps_its_size_and_saves_as_a_png_once() {
        let picture = Picture::decode(&png(40, 30)).expect("decoded");
        assert_eq!((picture.width, picture.height), (40, 30));
        let dir = std::env::temp_dir().join(format!(
            "gelabber-notify-picture-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let path = picture.save(&dir).expect("saved");
        assert_eq!(picture.save(&dir), Some(path.clone()));
        let read = image::open(&path).expect("a png").to_rgba8();
        assert_eq!((read.width(), read.height()), (40, 30));
        assert_eq!(read.into_raw(), picture.rgba);
        // Another picture gets another file.
        let other = Picture::decode(&png(41, 30)).expect("decoded");
        assert_ne!(other.save(&dir), Some(path));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
