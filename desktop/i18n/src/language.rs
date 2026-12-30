//! The language itself: the "Sprache" section of Einstellungen →
//! App & Hilfe (web/src/i18n/catalogs/language.ts). The web's splash and
//! offline texts belong to pages the native app does not have.

crate::strings! {
    section_title = "Sprache" | "Language";
    choice = "Sprache der App" | "App language";
    /// Each language is named in its own language on its option.
    option_de = "Deutsch" | "Deutsch";
    option_en = "English" | "English";
    time_label = "Zeitformat" | "Time format";
    time_auto = "Passend zur Sprache" | "Follow language";
    time_h12 = "12 Stunden" | "12-hour";
    time_h23 = "24 Stunden" | "24-hour";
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
