//! The system's request for more contrast (GEL-248), which the Themes area
//! answers with a hint. Windows: a contrast theme (`SPI_GETHIGHCONTRAST`),
//! here. Linux: the Settings portal, read beside light and dark (scheme.rs).
//! Elsewhere nothing tells it.

use egui::{Context, Id};

fn id() -> Id {
    Id::unique("gelabber-system-contrast")
}

/// What the system asks for: `true` for more contrast, `None` where it does
/// not tell. Once it stops asking, "Not now" on the hint is over.
pub fn set_system(ctx: &Context, more: Option<bool>) {
    if system(ctx) == more {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id(), more));
    if more == Some(false) {
        crate::screens::settings::prefs::update(ctx, |p| p.contrast_hint_dismissed = false);
    }
    ctx.request_repaint();
}

/// The last [`set_system`], `None` before it.
pub fn system(ctx: &Context) -> Option<bool> {
    ctx.data(|d| d.get_temp::<Option<bool>>(id())).flatten()
}

/// Whether a Windows contrast theme is on (platform/windows_settings.rs asks).
#[cfg(windows)]
pub fn read() -> Option<bool> {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};
    let size = std::mem::size_of::<HIGHCONTRASTW>() as u32;
    let mut state = HIGHCONTRASTW {
        cbSize: size,
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    // SAFETY: this action fills the HIGHCONTRASTW it is given, whose size
    // `cbSize` and the second argument say. The name it points to is Windows'
    // own and stays unread.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size,
            std::ptr::from_mut(&mut state).cast(),
            0,
        )
    };
    (read != 0).then_some(state.dwFlags & HCF_HIGHCONTRASTON != 0)
}

#[cfg(all(test, windows))]
mod tests {
    /// Every supported Windows answers, whichever way it is set.
    #[test]
    fn windows_tells_its_contrast_setting() {
        assert!(super::read().is_some());
    }
}
