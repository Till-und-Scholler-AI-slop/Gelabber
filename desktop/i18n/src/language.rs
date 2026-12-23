//! The language itself: the "Sprache" section of Einstellungen →
//! Darstellung (web/src/i18n/catalogs/language.ts). The web's splash and
//! offline texts belong to pages the native app does not have.

crate::strings! {
    section_title = "Sprache" | "Language";
    /// Each language is named in its own language on its option.
    option_de = "Deutsch" | "Deutsch";
    option_en = "English" | "English";
    /// The language's name in the interface's language, under its option.
    name_de = "Deutsch" | "German";
    name_en = "Englisch" | "English";
    hint = "Gilt auf allen deinen Geräten, auch für Benachrichtigungen und E-Mails von Gelabber. Nachrichten anderer werden nicht übersetzt."
        | "Applies on all your devices, including notifications and emails from Gelabber. Other people’s messages are not translated.";
    time_label = "Zeitformat" | "Time format";
    time_auto = "Passend zur Sprache" | "Follow language";
    time_h12 = "12 Stunden" | "12-hour";
    time_h23 = "24 Stunden" | "24-hour";
}

/// Under the time format: what it makes of an afternoon's time.
pub fn time_example(time: &str) -> String {
    match crate::get() {
        crate::Locale::De => format!("Uhrzeiten sehen so aus: {time}"),
        crate::Locale::En => format!("Times look like this: {time}"),
    }
}

/// A time format's name on its option.
pub fn time_format(format: crate::intl::TimeFormat) -> &'static str {
    match format {
        crate::intl::TimeFormat::Auto => time_auto(),
        crate::intl::TimeFormat::H12 => time_h12(),
        crate::intl::TimeFormat::H23 => time_h23(),
    }
}

/// The option's label: the language named in itself.
pub fn option(locale: crate::Locale) -> &'static str {
    match locale {
        crate::Locale::De => option_de(),
        crate::Locale::En => option_en(),
    }
}

/// The language's name in the interface's language.
pub fn name(locale: crate::Locale) -> &'static str {
    match locale {
        crate::Locale::De => name_de(),
        crate::Locale::En => name_en(),
    }
}
