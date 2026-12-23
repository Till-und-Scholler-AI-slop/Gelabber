//! What the quick switcher finds of the settings (GEL-200,
//! web pages/settingsSearch.ts): every area and the sections and settings
//! people look for. Each is found by its name and by the keywords of both
//! languages; the name shows in the interface's.

use gelabber_i18n::{
    Text, account, in_every_language, language, notifications, settings as texts,
    settings_search as keywords, voice_settings,
};

use super::Section::{self, *};
use super::{AREAS, section};
use crate::app::{AppCtx, Location};

/// Name and keywords; push-to-talk is a setting of its section.
const SECTIONS: [(Section, Text, Text); 23] = [
    (
        Password,
        texts::security_sign_in_password,
        keywords::security_password,
    ),
    (
        Passkeys,
        texts::security_passkeys,
        keywords::security_passkeys,
    ),
    (
        TwoFactor,
        texts::security_two_factor,
        keywords::security_two_factor,
    ),
    (Devices, account::devices_title, keywords::security_devices),
    (
        DeleteAccount,
        account::delete_title,
        keywords::security_delete_account,
    ),
    (
        Language,
        language::section_title,
        keywords::appearance_language,
    ),
    (
        ColorScheme,
        texts::appearance_color_scheme,
        keywords::appearance_color_scheme,
    ),
    (View, texts::appearance_view, keywords::appearance_view),
    (
        MessageContent,
        texts::appearance_messages,
        keywords::appearance_messages,
    ),
    (Input, texts::media_input_microphone, keywords::audio_input),
    (Input, texts::media_ptt_ptt, keywords::audio_push_to_talk),
    (Output, texts::media_output_title, keywords::audio_output),
    (
        VoiceProcessing,
        texts::media_advanced_title,
        keywords::audio_voice_processing,
    ),
    (
        Diagnostics,
        voice_settings::diagnostics_title,
        keywords::audio_diagnostics,
    ),
    (Camera, texts::media_camera_title, keywords::video_camera),
    (Live, texts::media_live_title, keywords::video_live),
    (
        Messages,
        notifications::alerts_title,
        keywords::notifications_messages,
    ),
    (
        Reactions,
        notifications::reactions_title,
        keywords::notifications_reactions,
    ),
    (
        LiveNotices,
        notifications::live_title,
        keywords::notifications_live,
    ),
    (
        Servers,
        notifications::servers_title,
        keywords::notifications_servers,
    ),
    (
        LockScreen,
        notifications::privacy_title,
        keywords::notifications_lock_screen,
    ),
    (
        Requests,
        texts::privacy_requests_title,
        keywords::privacy_requests,
    ),
    (
        TrustedDomains,
        texts::privacy_trusted_title,
        keywords::privacy_trusted_domains,
    ),
];

/// An area, or one of its sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Area(&'static str),
    Section(Section),
}

impl Place {
    fn href(self) -> String {
        match self {
            Self::Area(id) => format!("/settings/{id}"),
            Self::Section(section) => section.href(),
        }
    }
}

pub(crate) struct Found {
    pub place: Place,
    pub label: &'static str,
    /// "Einstellungen", and the area of a section.
    pub detail: String,
    /// The names and keywords of both languages, separated by commas.
    pub keywords: String,
}

fn words(name: Text, keywords: Text) -> String {
    [name, keywords]
        .map(|text| in_every_language(text).join(", "))
        .join(", ")
}

/// The areas the navigation lists, each followed by its sections.
pub(crate) fn found(ctx: &egui::Context, app: &AppCtx) -> Vec<Found> {
    found_in(|id: &str| super::listed(ctx, app, id))
}

pub(crate) fn found_in(listed: impl Fn(&str) -> bool) -> Vec<Found> {
    let mut out = Vec::new();
    for area in AREAS.iter().filter(|area| listed(area.id)) {
        let label = (area.label)();
        out.push(Found {
            place: Place::Area(area.id),
            label,
            detail: texts::title().to_owned(),
            keywords: words(area.label, area.keywords),
        });
        let sections = SECTIONS
            .iter()
            .filter(|(section, ..)| section.address().0 == area.id);
        out.extend(sections.map(|&(section, name, keywords)| Found {
            place: Place::Section(section),
            label: name(),
            detail: keywords::detail(label),
            keywords: words(name, keywords),
        }));
    }
    out
}

/// Opens `place`, after asking where changes would be lost.
pub(crate) fn open(ctx: &egui::Context, app: &mut AppCtx, place: Place) {
    let href = place.href();
    // Already there: the section opens there again.
    if *app.nav.location() == Location::parse(&href) {
        section::again(ctx);
    }
    super::go(ctx, app, &href);
}
