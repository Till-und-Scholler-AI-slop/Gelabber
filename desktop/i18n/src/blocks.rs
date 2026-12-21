//! Blocking people (#565, web/src/i18n/catalogs/blocks.ts): the button and
//! its question and its toast, the "Blockiert" settings area, a blocked
//! DM's composer and folded messages and reply quotes on servers.

use crate::{Locale, get, plural};

crate::strings! {
    action_block = "Blockieren" | "Block";
    action_unblock = "Blockierung aufheben" | "Unblock";
    confirm_message = "Die Person kann dir nicht mehr schreiben und keine Freundschaftsanfrage schicken. Du bekommst keine Benachrichtigungen mehr von ihr, und ihre Nachrichten auf gemeinsamen Servern werden eingeklappt. Eine bestehende Freundschaft endet und kommt nicht von selbst zurück. Die Person bekommt keine Nachricht darüber. Sie kann aber merken, dass du für sie offline bist und dein Profil fast leer ist."
        | "They can’t message you or send friend requests. You’ll stop getting their notifications, and their messages on shared servers are collapsed. An existing friendship ends and doesn’t come back on its own. They get no message about it. They may notice, though, that you appear offline to them and your profile is almost empty.";
    block_failed = "Nicht blockiert." | "Not blocked.";
    unblock_failed = "Blockierung nicht aufgehoben." | "Not unblocked.";
    area_hint = "Wen du blockierst, kann dir nicht schreiben und keine Freundschaftsanfrage schicken. Die Person bekommt keine Nachricht darüber. Sie kann aber merken, dass du für sie offline bist und dein Profil fast leer ist."
        | "People you block can’t message you or send friend requests. They get no message about it. They may notice, though, that you appear offline to them and your profile is almost empty.";
    area_empty = "Du blockierst niemanden." | "You don’t block anyone.";
    area_load_failed = "Die Liste konnte nicht geladen werden." | "Couldn’t load the list.";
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
