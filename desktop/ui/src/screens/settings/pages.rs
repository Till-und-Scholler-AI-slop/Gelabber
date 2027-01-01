//! The pages of the settings: eight areas in the list, and the pages under
//! some of them, with the addresses all of them had before.

use gelabber_i18n::{Text, settings as texts, settings_search as keywords};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    Profile,
    Security,
    Devices,
    Privacy,
    Notifications,
    /// The sounds of a call.
    Sounds,
    Media,
    Diagnostics,
    /// Where `/settings` leads, and the gear the first time.
    #[default]
    Appearance,
    Themes,
    Shortcuts,
    App,
    /// While the instance takes feedback (#542).
    Feedback,
}

/// The areas of the list, with the label over each group.
pub(super) const GROUPS: [(Text, &[Page]); 2] = [
    (
        texts::group_account,
        &[Page::Profile, Page::Security, Page::Privacy],
    ),
    (
        texts::group_app,
        &[
            Page::Notifications,
            Page::Media,
            Page::Appearance,
            Page::Shortcuts,
            Page::App,
        ],
    ),
];

impl Page {
    pub const ALL: [Self; 13] = [
        Self::Profile,
        Self::Security,
        Self::Devices,
        Self::Privacy,
        Self::Notifications,
        Self::Sounds,
        Self::Media,
        Self::Diagnostics,
        Self::Appearance,
        Self::Themes,
        Self::Shortcuts,
        Self::App,
        Self::Feedback,
    ];

    /// Its place in the address, `/settings/<id>`.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::Security => "security",
            Self::Devices => "devices",
            Self::Privacy => "privacy",
            Self::Notifications => "notifications",
            Self::Sounds => "sounds",
            Self::Media => "media",
            Self::Diagnostics => "diagnostics",
            Self::Appearance => "appearance",
            Self::Themes => "themes",
            Self::Shortcuts => "shortcuts",
            Self::App => "app",
            Self::Feedback => "feedback",
        }
    }

    pub fn of_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.id() == id)
    }

    /// The page's name, and what else finds it.
    pub(super) const fn texts(self) -> (Text, Text) {
        match self {
            Self::Profile => (texts::area_profile_label, keywords::profile),
            Self::Security => (texts::area_security_label, keywords::security),
            Self::Devices => (texts::area_devices_label, keywords::security_devices),
            Self::Privacy => (texts::area_privacy_label, keywords::privacy),
            Self::Notifications => (texts::area_notifications_label, keywords::notifications),
            Self::Sounds => (texts::area_sounds_label, keywords::audio_call_sounds),
            Self::Media => (texts::area_media_label, keywords::media),
            Self::Diagnostics => (texts::area_diagnostics_label, keywords::diagnostics),
            Self::Appearance => (texts::area_appearance_label, keywords::appearance),
            Self::Themes => (texts::area_themes_label, keywords::themes),
            Self::Shortcuts => (texts::area_shortcuts_label, keywords::shortcuts),
            Self::App => (texts::area_app_label, keywords::app),
            Self::Feedback => (texts::area_feedback_label, keywords::feedback),
        }
    }

    pub fn label(self) -> &'static str {
        (self.texts().0)()
    }

    /// The area a page of its own belongs to; none for an area.
    pub const fn parent(self) -> Option<Self> {
        match self {
            Self::Devices => Some(Self::Security),
            Self::Sounds => Some(Self::Notifications),
            Self::Diagnostics => Some(Self::Media),
            Self::Themes => Some(Self::Appearance),
            Self::Feedback => Some(Self::App),
            _ => None,
        }
    }

    /// The area marked in the list.
    pub fn area(self) -> Self {
        self.parent().unwrap_or(self)
    }

    /// 1 for an area, 2 for a page under it; the list itself is 0.
    pub fn level(self) -> u8 {
        1 + u8::from(self.parent().is_some())
    }

    pub fn href(self) -> String {
        format!("/settings/{}", self.id())
    }
}

/// Where an address leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place<'a> {
    pub page: Page,
    /// The section or the setting; empty for the whole page.
    pub part: &'a str,
}

/// Where `/settings/<id>#<part>` leads: areas had German ids until GEL-257,
/// which mails already sent link to, and there were fifteen of them until
/// v0.34 (GEL-910). An id nobody knows leads to the first page.
pub(super) fn place<'a>(id: &str, part: &'a str) -> Place<'a> {
    let to = |page| Place { page, part };
    let at = |page, part| Place { page, part };
    match (id, part) {
        ("profil" | "profilkarte", _) => to(Page::Profile),
        ("konto" | "security", "devices") => at(Page::Devices, ""),
        ("konto", _) => to(Page::Security),
        ("blockiert" | "blocked", _) => at(Page::Privacy, "blocked"),
        ("appearance" | "darstellung", "language") => to(Page::App),
        ("darstellung", _) => to(Page::Appearance),
        ("chat", _) => at(Page::Appearance, "messages"),
        ("audio" | "media", "diagnostics") => at(Page::Diagnostics, ""),
        ("audio" | "media", "call-sounds") => at(Page::Sounds, ""),
        ("audio", _) => to(Page::Media),
        ("video", "") => at(Page::Media, "camera"),
        ("video", _) => to(Page::Media),
        ("notifications" | "benachrichtigungen", "lock-screen") => to(Page::Privacy),
        ("benachrichtigungen", _) => to(Page::Notifications),
        ("advanced", _) => at(Page::App, "support"),
        ("about", _) => at(Page::App, "about"),
        _ => to(Page::of_id(id).unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every address a link, a mail or a remembered place can hold still
    /// leads to what it named.
    #[test]
    fn addresses_of_earlier_versions_lead_to_the_new_place() {
        for (old, new) in [
            ("profil", "profile"),
            ("profilkarte", "profile"),
            ("konto", "security"),
            ("security#two-factor", "security#two-factor"),
            ("security#devices", "devices"),
            ("blockiert", "privacy#blocked"),
            ("blocked", "privacy#blocked"),
            ("darstellung", "appearance"),
            ("appearance#language", "app#language"),
            ("chat", "appearance#messages"),
            ("audio", "media"),
            ("audio#output", "media#output"),
            ("audio#diagnostics", "diagnostics"),
            ("audio#call-sounds", "sounds"),
            ("media#call-sounds", "sounds"),
            ("video", "media#camera"),
            ("video#live", "media#live"),
            ("benachrichtigungen", "notifications"),
            ("notifications#lock-screen", "privacy#lock-screen"),
            ("advanced", "app#support"),
            ("about", "app#about"),
            ("themes", "themes"),
            ("gibtesnicht", "appearance"),
        ] {
            let (id, part) = old.split_once('#').unwrap_or((old, ""));
            let place = place(id, part);
            let hash = if place.part.is_empty() { "" } else { "#" };
            let got = format!("{}{hash}{}", place.page.id(), place.part);
            assert_eq!(got, new, "{old}");
        }
    }
}
