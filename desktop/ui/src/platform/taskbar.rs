//! The unread overlay on the Windows taskbar button (GEL-204): a number for
//! what counts, a dot for other unread messages.

#[cfg(windows)]
pub use win::Taskbar;

use std::time::{Duration, Instant};

use super::tray::{ALERT, UNREAD, Unread};

const WHITE: [u8; 4] = [0xff; 4];
/// Sets the light dot off from a light taskbar.
const OUTLINE: [u8; 4] = [0x1b, 0x1e, 0x1c, 0xff];

const LABELS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "9+"];
/// The pixels of each label, row by row.
const NUMBERS: [&str; 10] = [
    "..##.. .###.. ####.. ..##.. ..##.. ..##.. ..##.. ..##.. ######",
    ".####. ##..## ....## ....## ...##. ..##.. .##... ##.... ######",
    ".####. ##..## ....## ....## ..###. ....## ....## ##..## .####.",
    "...##. ..###. .####. ##.##. ##.##. ###### ...##. ...##. ...##.",
    "###### ##.... ##.... #####. ....## ....## ....## ##..## .####.",
    "..###. .##... ##.... #####. ##..## ##..## ##..## ##..## .####.",
    "###### ....## ....## ...##. ...##. ..##.. ..##.. .##... .##...",
    ".####. ##..## ##..## ##..## .####. ##..## ##..## ##..## .####.",
    ".####. ##..## ##..## ##..## ##..## .##### ....## ...##. .###..",
    ".###..... ##.##.... ##.##..#. .####.### ...##..#. ..##..... .##......",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    /// Unread messages that nothing counts.
    Dot,
    /// 1 to 9.
    Count(u8),
    /// 10 and more.
    More,
}

impl Overlay {
    pub fn of(unread: Unread) -> Option<Self> {
        match unread.count {
            0 => unread.any.then_some(Self::Dot),
            n @ 1..=9 => Some(Self::Count(n as u8)),
            _ => Some(Self::More),
        }
    }

    /// Its place in [`LABELS`] and [`NUMBERS`].
    fn number(self) -> Option<usize> {
        match self {
            Self::Dot => None,
            Self::Count(n) => Some(usize::from(n.clamp(1, 9)) - 1),
            Self::More => Some(9),
        }
    }

    /// The number as it is written, empty for the dot.
    pub fn label(self) -> &'static str {
        self.number().map_or("", |n| LABELS[n])
    }

    /// RGBA, `size` × `size`, transparent around the shape.
    pub fn picture(self, size: u32) -> Vec<u8> {
        match self.number() {
            Some(n) => number(size, self == Self::More, NUMBERS[n]),
            None => dot(size),
        }
    }
}

/// What the window's taskbar button shows, as far as the app set it.
#[derive(Debug, Default)]
pub struct Button {
    /// Since when the window has been visible.
    visible: Option<Instant>,
    /// The overlay and its description; `None` on a new button.
    shown: Option<(Option<Overlay>, String)>,
}

impl Button {
    /// Explorer adds a window's button a moment after the window shows; an
    /// overlay set before that is lost.
    const SETTLE: Duration = Duration::from_millis(300);

    /// What to set now, if anything changed. A hidden window (at the start,
    /// in the tray) has no button and gets a new one when it shows again:
    /// that one is set once the window has been visible for [`Self::SETTLE`],
    /// however often this is asked in between.
    pub fn update(
        &mut self,
        visible: bool,
        unread: Unread,
        now: Instant,
    ) -> Option<(Option<Overlay>, String)> {
        if !visible {
            self.reset();
            return None;
        }
        let since = *self.visible.get_or_insert(now);
        if now.duration_since(since) < Self::SETTLE {
            return None;
        }
        let next = (Overlay::of(unread), unread.tooltip());
        if self.shown.as_ref() == Some(&next) {
            return None;
        }
        self.shown = Some(next.clone());
        Some(next)
    }

    /// The window was hidden: its button is gone, whether or not an update
    /// saw it hidden before it shows again.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// What [`Self::update`] gave could not be set: the next update gives it
    /// again.
    pub fn forget(&mut self) {
        self.shown = None;
    }
}

/// How far `(x, y)` lies inside a shape in the middle of the picture: a disc
/// of this radius, drawn out sideways to `reach`.
fn depth(size: u32, reach: f32, radius: f32, x: f32, y: f32) -> f32 {
    let middle = size as f32 / 2.0;
    let across = ((x - middle).abs() - (reach - radius)).max(0.0);
    radius - across.hypot(y - middle)
}

/// Paints every pixel: its colour and how much of it the shape covers.
fn paint(size: u32, pixel: impl Fn(u32, u32) -> ([u8; 4], f32)) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let ([r, g, b, _], cover) = pixel(x, y);
            let alpha = (cover.clamp(0.0, 1.0) * 255.0).round() as u8;
            // No colour where nothing shows: the icon's mask stands for it.
            out.extend(if alpha == 0 { [0; 4] } else { [r, g, b, alpha] });
        }
    }
    out
}

fn dot(size: u32) -> Vec<u8> {
    let radius = size as f32 * 0.36;
    let ring = (size as f32 / 12.0).max(2.0);
    paint(size, |x, y| {
        let depth = depth(size, radius, radius, x as f32 + 0.5, y as f32 + 0.5);
        let light = (depth - ring + 0.5).clamp(0.0, 1.0);
        let mix = |i: usize| {
            (f32::from(OUTLINE[i]) * (1.0 - light) + f32::from(UNREAD[i]) * light).round() as u8
        };
        ([mix(0), mix(1), mix(2), 0xff], depth + 0.5)
    })
}

/// White on a disc, or on a pill of the full width.
fn number(size: u32, pill: bool, rows: &str) -> Vec<u8> {
    let rows: Vec<&[u8]> = rows.split(' ').map(str::as_bytes).collect();
    let (width, height) = (rows[0].len() as u32, rows.len() as u32);
    let reach = size as f32 / 2.0;
    let radius = if pill { (size * 5 / 12) as f32 } else { reach };
    let corner = |scale: u32| {
        (
            size.saturating_sub(width * scale) / 2,
            size.saturating_sub(height * scale) / 2,
        )
    };
    // As large as fits: the top left corner lies furthest out.
    let scale = (2..=size / width.max(height))
        .rev()
        .find(|&scale| {
            let (x, y) = corner(scale);
            depth(size, reach, radius, x as f32, y as f32) >= 0.0
        })
        .unwrap_or(1);
    let (left, top) = corner(scale);
    paint(size, |x, y| {
        let lit = x >= left
            && y >= top
            && rows
                .get(((y - top) / scale) as usize)
                .and_then(|row| row.get(((x - left) / scale) as usize))
                == Some(&b'#');
        let cover = depth(size, reach, radius, x as f32 + 0.5, y as f32 + 0.5) + 0.5;
        (if lit { WHITE } else { ALERT }, cover)
    })
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
    use windows::Win32::UI::WindowsAndMessaging::HICON;
    use windows::core::{Error, HSTRING, Result};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIcon, DestroyIcon, ICON_BIG, ICON_SMALL, IsWindowVisible, SM_CXICON, SM_CXSMICON,
        SendMessageW, WM_SETICON,
    };

    use super::{Button, Overlay, Unread};
    use crate::app_icon::AppIcon;

    /// The overlay of one window's taskbar button, on the UI thread.
    pub struct Taskbar {
        window: HWND,
        button: Button,
        list: Option<List>,
        /// The window's own icons, big and small, once the app changed them.
        icons: Option<[Icon; 2]>,
        /// The last overlay could not be set, which was logged.
        failed: bool,
    }

    impl Taskbar {
        /// `window`: its `HWND`.
        pub fn new(window: isize) -> Self {
            Self {
                window: HWND(window as _),
                button: Button::default(),
                list: None,
                icons: None,
                failed: false,
            }
        }

        pub fn show(&mut self, unread: Unread) {
            // SAFETY: takes any handle, a closed window's too.
            let visible = unsafe { IsWindowVisible(self.window.0) } != 0;
            let update = self
                .button
                .update(visible, unread, std::time::Instant::now());
            let Some((overlay, description)) = update else {
                return;
            };
            match self.set(overlay, &description) {
                Ok(()) => self.failed = false,
                Err(e) => {
                    // After Explorer restarted the object may be dead: a new
                    // one tries once more, then the next change does.
                    self.list = None;
                    if !std::mem::replace(&mut self.failed, true) {
                        self.button.forget();
                        tracing::info!("taskbar overlay: {e}");
                    }
                }
            }
        }

        /// The app icon on the button (big) and in the title bar (small).
        pub fn set_window_icon(&mut self, icon: AppIcon) {
            let Some(picture) = icon.picture() else {
                return;
            };
            let sized = |metric, least| {
                // SAFETY: plain queries; a closed window's DPI is 0.
                let size =
                    unsafe { GetSystemMetricsForDpi(metric, GetDpiForWindow(self.window.0)) };
                let size = u32::try_from(size).unwrap_or(0).max(least);
                let lanczos = image::imageops::FilterType::Lanczos3;
                Icon::new(
                    &image::imageops::resize(&picture, size, size, lanczos),
                    size,
                )
            };
            let (big, small) = match (sized(SM_CXICON, 32), sized(SM_CXSMICON, 16)) {
                (Ok(big), Ok(small)) => (big, small),
                (Err(e), _) | (_, Err(e)) => return tracing::info!("window icon: {e}"),
            };
            for (kind, icon) in [(ICON_BIG, &big), (ICON_SMALL, &small)] {
                // SAFETY: the window uses the icon as long as `self.icons`
                // keeps it: until the next one took its place.
                unsafe { SendMessageW(self.window.0, WM_SETICON, kind as usize, icon.0 as isize) };
            }
            self.icons = Some([big, small]);
        }

        /// The window was hidden in the tray.
        pub fn hidden(&mut self) {
            self.button.reset();
        }

        fn set(&mut self, overlay: Option<Overlay>, description: &str) -> Result<()> {
            let icon = match overlay {
                Some(overlay) => {
                    // SAFETY: plain queries; a closed window's DPI is 0.
                    let size = unsafe {
                        GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(self.window.0))
                    };
                    let size = u32::try_from(size).unwrap_or(0).max(16);
                    Some(Icon::new(&overlay.picture(size), size)?)
                }
                None => None,
            };
            let list = match &mut self.list {
                Some(list) => list,
                none => none.insert(List::new()?),
            };
            // SAFETY: the taskbar copies the icon, which lives until then; no
            // icon takes the overlay away.
            unsafe {
                list.taskbar.SetOverlayIcon(
                    self.window,
                    icon.as_ref().map_or(HICON::default(), |i| HICON(i.0)),
                    &HSTRING::from(description),
                )
            }
        }
    }

    /// The shell's taskbar object. Its fields drop in this order.
    pub(super) struct List {
        taskbar: ITaskbarList3,
        _com: Com,
    }

    impl List {
        pub(super) fn new() -> Result<Self> {
            let com = Com::start();
            // SAFETY: COM runs on this thread for as long as the object.
            let taskbar: ITaskbarList3 =
                unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)? };
            unsafe { taskbar.HrInit()? };
            Ok(Self { taskbar, _com: com })
        }
    }

    /// COM on this thread, which winit's UI thread has already (counted).
    struct Com {
        started: bool,
    }

    impl Com {
        fn start() -> Self {
            // SAFETY: paired in `drop` where it succeeded.
            let started = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            Self { started }
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.started {
                // SAFETY: pairs the successful CoInitializeEx.
                unsafe { CoUninitialize() };
            }
        }
    }

    pub(super) struct Icon(pub(super) windows_sys::Win32::UI::WindowsAndMessaging::HICON);

    impl Icon {
        /// From `size` × `size` RGBA pixels.
        pub(super) fn new(rgba: &[u8], size: u32) -> Result<Self> {
            let mut colors = rgba.to_vec();
            // One bit per pixel, set where nothing shows; rows of whole words.
            let row = size.div_ceil(16) as usize * 2;
            let mut mask = vec![0u8; row * size as usize];
            for (i, pixel) in colors.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                pixel.swap(0, 2);
                if pixel[3] == 0 {
                    let (x, y) = (i % size as usize, i / size as usize);
                    mask[y * row + x / 8] |= 0x80 >> (x % 8);
                }
            }
            // SAFETY: both buffers hold `size` rows of their format; the icon
            // copies them.
            let icon = unsafe {
                CreateIcon(
                    std::ptr::null_mut(),
                    size as i32,
                    size as i32,
                    1,
                    32,
                    mask.as_ptr(),
                    colors.as_ptr(),
                )
            };
            if icon.is_null() {
                return Err(Error::from_thread());
            }
            Ok(Self(icon))
        }
    }

    impl Drop for Icon {
        fn drop(&mut self) {
            // SAFETY: made by `new`, used nowhere else by now.
            unsafe { DestroyIcon(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [u32; 4] = [16, 20, 24, 32];

    fn numbers() -> Vec<Overlay> {
        (1..=9).map(Overlay::Count).chain([Overlay::More]).collect()
    }

    /// The picture's pixels, row by row.
    fn pixels(overlay: Overlay, size: u32) -> Vec<[u8; 4]> {
        let picture = overlay.picture(size);
        assert_eq!(picture.len(), (size * size * 4) as usize);
        picture.as_chunks().0.to_vec()
    }

    /// GEL-204: the overlay follows what is unread, and comes back with the
    /// window's new button after it was hidden in the tray.
    #[test]
    fn the_button_is_set_once_for_each_change_while_the_window_shows() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let unread = |count| Unread {
            count,
            any: count > 0,
        };
        let mut button = Button::default();
        let start = Instant::now();
        // Twice a second, as the app asks.
        let mut tick = 0;
        let mut set = |visible, count| {
            tick += 1;
            button.update(
                visible,
                unread(count),
                start + Duration::from_millis(500) * tick,
            )
        };
        assert_eq!(set(false, 2), None, "the window starts hidden");
        assert_eq!(set(true, 2), None, "its button is not there yet");
        let two = Some((
            Some(Overlay::Count(2)),
            "Gelabber: 2 neue Nachrichten".into(),
        ));
        assert_eq!(set(true, 2), two);
        assert_eq!(set(true, 2), None);
        // The same picture, another description.
        assert_eq!(set(true, 10).unwrap().0, Some(Overlay::More));
        assert_eq!(
            set(true, 11),
            Some((Some(Overlay::More), "Gelabber: 11 neue Nachrichten".into()))
        );
        // Read, or signed out: the overlay goes.
        assert_eq!(set(true, 0).unwrap().0, None);
        assert_eq!(set(true, 2), two);
        assert_eq!(set(false, 2), None);
        assert_eq!(set(true, 2), None);
        assert_eq!(set(true, 2), two, "back from the tray");
        assert_eq!(set(true, 2), None);
    }

    /// The setup screen asks on every pass: the new button still gets its
    /// moment.
    #[test]
    fn a_new_button_is_left_alone_until_it_is_there() {
        let unread = Unread {
            count: 1,
            any: true,
        };
        let mut button = Button::default();
        let start = Instant::now();
        let mut at = |ms| button.update(true, unread, start + Duration::from_millis(ms));
        assert_eq!(at(0), None);
        assert_eq!(at(16), None);
        assert_eq!(at(299), None);
        assert_eq!(at(300).unwrap().0, Some(Overlay::Count(1)));
    }

    /// Closed to the tray and opened again between two looks at the window:
    /// the new button gets the overlay too.
    #[test]
    fn a_button_hidden_unseen_is_set_again() {
        let unread = Unread {
            count: 2,
            any: true,
        };
        let mut button = Button::default();
        let start = Instant::now();
        let at = |button: &mut Button, ms| {
            button.update(true, unread, start + Duration::from_millis(ms))
        };
        assert_eq!(at(&mut button, 0), None);
        assert!(at(&mut button, 500).is_some());
        button.reset();
        assert_eq!(
            at(&mut button, 600),
            None,
            "the new button is not there yet"
        );
        assert!(at(&mut button, 1000).is_some());
    }

    /// The taskbar refused: the same overlay is given once more, at once.
    #[test]
    fn what_could_not_be_set_is_given_again() {
        let mut button = Button::default();
        let start = Instant::now();
        let at = |button: &mut Button, ms| {
            button.update(true, Unread::default(), start + Duration::from_millis(ms))
        };
        assert_eq!(at(&mut button, 0), None);
        let clear = Some((None, "Gelabber".to_owned()));
        assert_eq!(at(&mut button, 500), clear);
        assert_eq!(at(&mut button, 1000), None);
        button.forget();
        assert_eq!(at(&mut button, 1500), clear);
    }

    #[cfg(windows)]
    #[test]
    fn the_icon_is_the_picture() {
        use windows_sys::Win32::Graphics::Gdi::{
            BI_RGB, BITMAP, BITMAPINFO, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW,
            ReleaseDC,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};
        for size in SIZES {
            for overlay in [Overlay::Dot, Overlay::More] {
                let picture = overlay.picture(size);
                let icon = win::Icon::new(&picture, size).expect("the icon");
                let mut colors = vec![0u8; picture.len()];
                // SAFETY: `info`'s bitmaps are ours and deleted below; the
                // buffer holds the rows asked for.
                let (bitmap, rows) = unsafe {
                    let mut info: ICONINFO = std::mem::zeroed();
                    assert_ne!(GetIconInfo(icon.0, &mut info), 0);
                    let mut bitmap: BITMAP = std::mem::zeroed();
                    GetObjectW(
                        info.hbmColor,
                        size_of::<BITMAP>() as i32,
                        (&raw mut bitmap).cast(),
                    );
                    let mut format: BITMAPINFO = std::mem::zeroed();
                    format.bmiHeader.biSize = size_of_val(&format.bmiHeader) as u32;
                    format.bmiHeader.biWidth = size as i32;
                    // From the top down.
                    format.bmiHeader.biHeight = -(size as i32);
                    format.bmiHeader.biPlanes = 1;
                    format.bmiHeader.biBitCount = 32;
                    format.bmiHeader.biCompression = BI_RGB;
                    let screen = GetDC(std::ptr::null_mut());
                    let rows = GetDIBits(
                        screen,
                        info.hbmColor,
                        0,
                        size,
                        colors.as_mut_ptr().cast(),
                        &mut format,
                        DIB_RGB_COLORS,
                    );
                    ReleaseDC(std::ptr::null_mut(), screen);
                    DeleteObject(info.hbmColor);
                    DeleteObject(info.hbmMask);
                    (bitmap, rows)
                };
                assert_eq!(
                    (bitmap.bmWidth, bitmap.bmHeight),
                    (size as i32, size as i32)
                );
                assert_eq!(rows, size as i32);
                for pixel in colors.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                assert!(colors == picture, "{overlay:?} at {size}");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_desktop_has_a_taskbar_to_set_it_on() {
        if let Err(e) = win::List::new() {
            gelabber_testing::missing(&format!("the taskbar ({e})"));
        }
    }

    /// A draw that goes by the icon's mask combines the colours under it
    /// with the taskbar: where nothing shows, there is no colour either.
    #[test]
    fn nothing_is_left_where_the_picture_is_clear() {
        for size in SIZES {
            for overlay in numbers().into_iter().chain([Overlay::Dot]) {
                for pixel in pixels(overlay, size) {
                    assert!(pixel[3] > 0 || pixel == [0; 4], "{overlay:?} at {size}");
                }
            }
        }
    }

    fn opaque(pixels: &[[u8; 4]]) -> usize {
        pixels.iter().filter(|p| p[3] == 0xff).count()
    }

    #[test]
    fn counts_up_to_nine_show_and_others_are_a_dot() {
        let of = |count, any| Overlay::of(Unread { count, any });
        assert_eq!(of(0, false), None);
        assert_eq!(of(0, true), Some(Overlay::Dot));
        for (count, label) in [(1, "1"), (9, "9"), (10, "9+"), (250, "9+")] {
            assert_eq!(of(count, true).map(Overlay::label), Some(label));
        }
    }

    #[test]
    fn a_number_is_white_on_red_and_whole() {
        for size in SIZES {
            for overlay in numbers() {
                let pixels = pixels(overlay, size);
                let at = |x: u32, y: u32| pixels[(y * size + x) as usize];
                let name = format!("{} at {size}", overlay.label());
                let end = size - 1;
                for corner in [at(0, 0), at(end, 0), at(0, end), at(end, end)] {
                    assert_eq!(corner[3], 0, "{name}");
                }
                assert!([ALERT, WHITE].contains(&at(size / 2, size / 2)), "{name}");
                // The shape reaches both sides.
                assert!(at(0, size / 2)[3] > 0 && at(end, size / 2)[3] > 0, "{name}");
                let mut lit = 0;
                for (i, pixel) in (0..).zip(&pixels) {
                    if pixel[..3] == WHITE[..3] {
                        lit += 1;
                        let (x, y) = (i % size, i / size);
                        assert_eq!(pixel[3], 0xff, "{name}: cut off at {x}, {y}");
                        assert!((1..end).contains(&x) && (1..end).contains(&y), "{name}");
                    }
                }
                assert!(lit > 0, "{name}");
            }
        }
    }

    #[test]
    fn every_number_has_its_own_picture() {
        for size in SIZES {
            let pictures: std::collections::HashSet<Vec<u8>> =
                numbers().iter().map(|n| n.picture(size)).collect();
            assert_eq!(pictures.len(), 10, "{size}");
        }
    }

    /// Light on a dark taskbar, its outline dark on a light one.
    #[test]
    fn the_dot_is_light_with_a_dark_outline_and_smaller_than_a_number() {
        for size in SIZES {
            let dot = pixels(Overlay::Dot, size);
            let row = &dot[(size / 2 * size) as usize..][..size as usize];
            assert_eq!(row[(size / 2) as usize], UNREAD, "{size}");
            assert_eq!(row[0][3], 0, "{size}");
            let ring = row.iter().position(|p| *p == OUTLINE).expect("the outline");
            let light = row.iter().position(|p| *p == UNREAD).expect("the dot");
            assert!(ring < light, "{size}");
            assert!(
                opaque(&dot) < opaque(&pixels(Overlay::Count(1), size)),
                "{size}"
            );
        }
    }
}
