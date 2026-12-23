//! The system's own "reduced motion" (GEL-252), which "Follow system"
//! follows. Windows: `SPI_GETCLIENTAREAANIMATION`, here. Linux: the
//! Settings portal, read beside light and dark (scheme.rs). Elsewhere
//! nothing tells it.

use egui::{Context, Id};

fn id() -> Id {
    Id::unique("gelabber-system-motion")
}

/// What the system asks for: `true` for less motion, `None` where it does
/// not tell.
pub fn set_system(ctx: &Context, reduces: Option<bool>) {
    if system(ctx) != reduces {
        ctx.data_mut(|d| d.insert_temp(id(), reduces));
        ctx.request_repaint();
    }
}

/// The last [`set_system`], `None` before it.
pub fn system(ctx: &Context) -> Option<bool> {
    ctx.data(|d| d.get_temp::<Option<bool>>(id())).flatten()
}

/// Whether "Animation effects" of the Windows settings are off
/// (platform/windows_settings.rs asks).
#[cfg(windows)]
pub fn read() -> Option<bool> {
    client_area_animation().map(|plays| !plays)
}

#[cfg(windows)]
fn client_area_animation() -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut plays: windows_sys::core::BOOL = 0;
    // SAFETY: this action writes one BOOL to the pointer it is given.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::from_mut(&mut plays).cast(),
            0,
        )
    };
    (read != 0).then_some(plays != 0)
}

#[cfg(all(test, windows))]
mod tests {
    /// Every supported Windows answers, whichever way it is set.
    #[test]
    fn windows_tells_its_animation_setting() {
        assert!(super::client_area_animation().is_some());
    }
}
