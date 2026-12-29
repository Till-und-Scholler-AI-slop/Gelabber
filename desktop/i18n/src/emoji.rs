//! The emoji picker (web/src/i18n/catalogs/emoji.ts), for the composer and
//! reactions. The emoji's own names and search words come from CLDR
//! (desktop/ui/assets/emoji/emoji-data.json, and emoji-names.en.json in
//! English), not from here.

use crate::{Locale, get, plural};

crate::strings! {
    picker_search = "Emoji suchen" | "Search emoji";
    picker_groups = "Kategorien" | "Categories";
    picker_tone = "Hautfarbe" | "Skin tone";
    picker_grid_label = "Emoji-Auswahl" | "Emoji picker";
    picker_server = "Emojis dieses Servers" | "This server’s emoji";
    picker_frequent = "Häufig verwendet" | "Frequently used";
    picker_loading = "Emoji-Auswahl wird geladen…" | "Loading emoji picker…";
    picker_load_failed = "Die Emoji-Auswahl konnte nicht geladen werden." | "Couldn’t load the emoji picker.";
}

/// The skin tones: the default, then light to dark.
pub fn tones() -> [&'static str; 6] {
    match get() {
        Locale::De => [
            "Standard",
            "Hell",
            "Mittelhell",
            "Mittel",
            "Mitteldunkel",
            "Dunkel",
        ],
        Locale::En => [
            "Default",
            "Light",
            "Medium-light",
            "Medium",
            "Medium-dark",
            "Dark",
        ],
    }
}

/// "{count} Emojis gefunden" (one and other read the same in English).
pub fn picker_found(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} {} gefunden", plural(count, "Emoji", "Emojis")),
        Locale::En => format!("{n} emoji found"),
    }
}

/// The licence link: "Unicode {version} / CLDR {cldr} – Lizenz".
pub fn picker_licence(version: &str, cldr: &str) -> String {
    match get() {
        Locale::De => format!("Unicode {version} / CLDR {cldr} – Lizenz"),
        Locale::En => format!("Unicode {version} / CLDR {cldr} – licence"),
    }
}
