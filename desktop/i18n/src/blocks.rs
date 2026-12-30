//! Blocking people (#565, web/src/i18n/catalogs/blocks.ts): the button and
//! its question and its toast, the "Blockiert" settings area, a blocked
//! DM's composer and folded messages and reply quotes on servers.

use crate::{Locale, get, plural};

crate::strings! {
    action_block = "Blockieren" | "Block";
    action_unblock = "Blockierung aufheben" | "Unblock";
    confirm_message = "Ihr könnt euch nicht mehr schreiben. Eure Freundschaft endet."
        | "You can no longer message each other. Your friendship ends.";
    block_failed = "Nicht blockiert." | "Not blocked.";
    unblock_failed = "Blockierung nicht aufgehoben." | "Not unblocked.";
    area_empty = "Niemand blockiert. Blockieren kannst du im Profil einer Person."
        | "Nobody blocked. You can block someone from their profile.";
    area_load_failed = "Liste nicht geladen." | "List not loaded.";
    folded_show = "Anzeigen" | "Show";
    reply_folded = "Antwort auf eine blockierte Nachricht" | "Reply to a blocked message";
}

/// "{name} blockieren?"
pub fn confirm_title(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} blockieren?"),
        Locale::En => format!("Block {name}?"),
    }
}

/// "{name} blockiert." once a block went through.
pub fn blocked(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} blockiert."),
        Locale::En => format!("{name} blocked."),
    }
}

/// "Seit {date}" beside a blocked person.
pub fn area_since(date: &str) -> String {
    match get() {
        Locale::De => format!("Seit {date}"),
        Locale::En => format!("Since {date}"),
    }
}

/// "Du hast {name} blockiert." in place of a blocked DM's composer.
pub fn composer_blocked(name: &str) -> String {
    match get() {
        Locale::De => format!("Du hast {name} blockiert."),
        Locale::En => format!("You blocked {name}."),
    }
}

/// "Blockierte Nachricht" / "{count} blockierte Nachrichten".
pub fn folded(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            "Blockierte Nachricht".to_owned(),
            format!("{count} blockierte Nachrichten"),
        ),
        Locale::En => plural(
            count,
            "Blocked message".to_owned(),
            format!("{count} blocked messages"),
        ),
    }
}
