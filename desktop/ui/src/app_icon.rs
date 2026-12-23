//! The app icon in the colour variant this device chose (GEL-214): the logo
//! on the start screen and the sign-in pages, the window's and the tray's
//! icon. web/scripts/generate-icon-variants.py makes the pictures; the
//! values are those of `APP_ICONS` in web/src/interface/preferences.ts.

use egui::{CornerRadius, IconData, Rect, Ui};

use crate::images;
use crate::platform::tray::UNREAD;
use crate::screens::settings::prefs;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppIcon {
    #[default]
    Amber,
    /// One colour on a light ground.
    Light,
    /// One colour on a dark ground.
    Dark,
}

impl AppIcon {
    pub const ALL: [Self; 3] = [Self::Amber, Self::Light, Self::Dark];

    pub fn key(self) -> &'static str {
        match self {
            Self::Amber => "amber",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn parse(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|icon| icon.key() == key)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        use gelabber_i18n::settings as texts;
        match self {
            Self::Amber => texts::appearance_app_icon_amber(),
            Self::Light => texts::appearance_app_icon_light(),
            Self::Dark => texts::appearance_app_icon_dark(),
        }
    }

    fn file(self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Amber => (
                "icon-192",
                include_bytes!("../assets/images/icon-192.png").as_slice(),
            ),
            Self::Light => (
                "icon-light-192",
                include_bytes!("../assets/images/icon-light-192.png").as_slice(),
            ),
            Self::Dark => (
                "icon-dark-192",
                include_bytes!("../assets/images/icon-dark-192.png").as_slice(),
            ),
        }
    }

    pub fn picture(self) -> Option<image::RgbaImage> {
        Some(image::load_from_memory(self.file().1).ok()?.to_rgba8())
    }

    /// The tray's dot for unread messages that nothing counts. The light dot
    /// would vanish on the light icon; the grey one also shows on light and
    /// dark panels.
    pub fn unread_dot(self) -> [u8; 4] {
        match self {
            Self::Amber | Self::Dark => UNREAD,
            Self::Light => [0x73, 0x76, 0x74, 0xff],
        }
    }

    /// For the window and the taskbar.
    pub fn window(self) -> Option<IconData> {
        let picture = self.picture()?;
        Some(IconData {
            width: picture.width(),
            height: picture.height(),
            rgba: picture.into_raw(),
        })
    }

    /// The icon the window opens with. eframe makes it the Dock's on macOS,
    /// which stays the default.
    pub fn at_start() -> Self {
        if cfg!(target_os = "macos") {
            Self::default()
        } else {
            prefs::stored_app_icon()
        }
    }
}

/// Draws this device's variant.
pub fn paint(ui: &Ui, rect: Rect, corner: CornerRadius) {
    let (name, bytes) = prefs::app_icon(ui.ctx()).file();
    if let Some(texture) = images::bundled(ui.ctx(), name, bytes) {
        images::paint_cover(ui.painter(), rect, corner, &texture);
    }
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::*;
    use crate::theme::contrast;

    /// Every variant is a picture of its own that decodes, and the unread
    /// dot stands out on its ground (GEL-214).
    #[test]
    fn every_variant_decodes_and_shows_the_unread_dot() {
        let pictures = AppIcon::ALL.map(|icon| icon.picture().expect("decodes"));
        for (i, (icon, picture)) in AppIcon::ALL.iter().zip(&pictures).enumerate() {
            assert_eq!(picture.dimensions(), (192, 192), "{icon:?}");
            assert!(!pictures[..i].contains(picture), "{icon:?} is another's");
            let [r, g, b, _] = picture.get_pixel(0, 0).0;
            let ground = Color32::from_rgb(r, g, b);
            let [r, g, b, _] = icon.unread_dot();
            let ratio = contrast(ground, Color32::from_rgb(r, g, b));
            assert!(ratio >= 3.0, "{icon:?}: {ratio}");
        }
    }
}
