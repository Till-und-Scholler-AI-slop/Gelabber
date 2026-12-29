//! The emoji picker (web/src/i18n/catalogs/emoji.ts), for the composer and
//! reactions. The emoji's own names and search words come from CLDR
//! (desktop/ui/assets/emoji/emoji-data.json, and emoji-names.en.json in
//! English), not from here.

use crate::{Locale, get};

crate::strings! {
    picker_search = "Emoji suchen" | "Search emoji";
    picker_groups = "Kategorien" | "Categories";
    picker_tone = "Hautfarbe" | "Skin tone";
    picker_server = "Emojis dieses Servers" | "This server’s emoji";
    picker_frequent = "Häufig verwendet" | "Frequently used";
    picker_none = "Kein Emoji gefunden" | "No emoji found";
    /// After a row of reactions, all of the emoji.
    picker_more = "Mehr" | "More";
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

/// The licence link: "Unicode {version} / CLDR {cldr} – Lizenz".
pub fn picker_licence(version: &str, cldr: &str) -> String {
    match get() {
        Locale::De => format!("Unicode {version} / CLDR {cldr} – Lizenz"),
        Locale::En => format!("Unicode {version} / CLDR {cldr} – licence"),
    }
}
