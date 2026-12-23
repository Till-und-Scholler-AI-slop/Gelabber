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

/// Follows "Animation effects" of the Windows settings on a thread of its
/// own. Windows announces a change to windows only, which winit does not
/// pass on: one cheap call a second reads it instead.
#[cfg(windows)]
pub fn watch(ctx: Context) {
    const POLL: std::time::Duration = std::time::Duration::from_secs(1);
    let spawned = std::thread::Builder::new()
        .name("gelabber-motion".into())
        .spawn(move || {
            loop {
                set_system(&ctx, client_area_animation().map(|plays| !plays));
                std::thread::sleep(POLL);
            }
        });
    if let Err(e) = spawned {
        tracing::info!("system motion: {e}");
    }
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
