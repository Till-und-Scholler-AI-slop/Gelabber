//! Notifications (web/src/i18n/catalogs/notifications.ts): the settings
//! area (Nachrichten, Sperrbildschirm) and the per-server, channel or DM
//! choices with their mute and level names. The desktop app's own lines,
//! where the system and not a browser shows the notifications, are written
//! in the same tone.

use crate::{Locale, get};

crate::strings! {
    alerts_toasts = "Popup in der App" | "Pop-up in the app";
    in_app_title = "In der App" | "In the app";
    alerts_voice_chat = "Chat-Vorschau im Sprachkanal" | "Chat preview in voice channels";
    /// The desktop app's switch: its window, not a browser tab.
    alerts_desktop_app = "Benachrichtigungen vom System" | "System notifications";
    /// The desktop app's note under that switch: there is no browser
    /// permission to ask for.
    alerts_desktop_app_note = "„Nicht stören“ stellst du im System ein."
        | "You set “Do not disturb” in your system.";
    /// The desktop app's note under that switch where the system has no
    /// notification service (a Linux session without one): the switch is
    /// off and cannot be turned on.
    alerts_desktop_app_none = "Dein System zeigt keine Benachrichtigungen."
        | "Your system shows no notifications.";
    alerts_sound = "Ton bei neuen Nachrichten" | "Sound for new messages";
    /// Plays the message cue once (GEL-514).
    alerts_sound_listen = "Anhören" | "Listen";
    /// The link to Settings › Sound & video under the message sound (GEL-247).
    alerts_call_sounds_link = "Töne im Anruf" | "Sounds in calls";
    /// The desktop app's line under its notification switch where it has a
    /// tray: closed without one, the app ends (GEL-247).
    alerts_tray_hint = "Kommen nur, solange Gelabber im Hintergrund läuft."
        | "Only arrive while Gelabber runs in the background.";
    alerts_open_sound = "Ton für die geöffnete Unterhaltung" | "Sound for the open conversation";
    alerts_unread_dot = "Punkt für Ungelesenes" | "Dot for unread messages";
    /// The desktop app's line under that switch: its window, not a tab.
    alerts_unread_dot_hint_app = "Am App-Symbol und im Infobereich."
        | "On the app icon and in the notification area.";
    /// Only the desktop app has this switch: a browser tab cannot flash.
    alerts_flash = "Taskleiste bei Direktnachrichten blinken lassen" | "Flash the taskbar for direct messages";

    /// The kinds of system notification the desktop app shows (GEL-235),
    /// switched under its notification switch; the push's kinds.
    kind_server = "Server" | "Servers";
    kind_dm = "Direktnachrichten" | "Direct messages";
    kind_request = "Anfragen" | "Requests";
    kind_voice = "Anrufe und Live" | "Calls and Live";
    column_notice = "Meldung" | "Notice";
    column_sound = "Ton" | "Sound";

    live_notices = "Live-Hinweise" | "Live notices";
    live_notices_hint_account = "Server mit eigener Einstellung bleiben, wie sie sind."
        | "Servers with their own setting stay as they are.";

    /// Who hears about reactions to their own messages (GEL-231), an
    /// account setting.
    reactions_title = "Reaktionen auf deine Nachrichten" | "Reactions to your messages";
    reactions_off = "Aus" | "Off";
    reactions_dms = "In Direktnachrichten" | "In direct messages";
    reactions_all = "Überall" | "Everywhere";

    privacy_title = "Meldungen" | "Notifications";
    privacy_hide_content = "Inhalt in Benachrichtigungen verbergen" | "Hide content in notifications";
    privacy_hide_content_hint = "Zeigt nur „Neue Nachricht von …“."
        | "Only shows “New message from …”.";
    privacy_failed = "Nicht gespeichert. Versuche es noch einmal." | "Not saved. Try again.";

    dialog_gone = "Nicht mehr verfügbar." | "No longer available.";
    dialog_not_saved = "Nicht gespeichert. Versuch es noch einmal." | "Not saved. Try again.";
    dialog_mute = "Stummschalten" | "Mute";
    /// The mute field while nothing is muted.
    mute_off = "Nein" | "No";
    dialog_category_muted = "Die ganze Kategorie ist gerade stumm." | "The whole category is muted right now.";
    dialog_server_muted = "Der ganze Server ist gerade stumm." | "The whole server is muted right now.";
    dialog_level_legend = "Benachrichtigen bei" | "Notify me about";
    voice_call = "Push, wenn ein Anruf beginnt" | "Push when a call begins";
    dialog_mark_read = "Als gelesen markieren" | "Mark as read";
    suppress_everyone = "@everyone und @here ignorieren" | "Ignore @everyone and @here";
    /// The server's channels with a setting of their own (GEL-207).
    dialog_channels_legend = "Ausnahmen" | "Exceptions";
    dialog_channel_reset = "Zurücksetzen" | "Reset";
    dialog_all_settings = "Alle Benachrichtigungseinstellungen" | "All notification settings";

    /// Settings › Notifications: the servers with a setting of their own
    /// (GEL-210).
    servers_title = "Server" | "Servers";
    servers_none = "Noch keine Ausnahmen." | "No exceptions yet.";
    servers_change = "Ändern" | "Change";

    mute_quarter_hour = "15 Minuten" | "15 minutes";
    mute_hour = "1 Stunde" | "1 hour";
    mute_three_hours = "3 Stunden" | "3 hours";
    mute_eight_hours = "8 Stunden" | "8 hours";
    mute_day = "24 Stunden" | "24 hours";
    mute_three_days = "3 Tage" | "3 days";
    mute_forever = "Bis ich es wieder einschalte" | "Until I turn it back on";

    level_all = "Alle Nachrichten" | "All messages";
    level_mentions = "Nur @Erwähnungen" | "Only @mentions";
    level_none = "Nichts" | "Nothing";

    muted_until_unmuted = "Stumm, bis du es aufhebst" | "Muted until you unmute";
    /// The tooltip of a channel row's crossed bell for its own level
    /// "Nichts".
    row_level_none = "Benachrichtigungen: Nichts" | "Notifications: Nothing";

    done_all_dms_read = "Alle Direktnachrichten als gelesen markiert"
        | "All direct messages marked as read";
    done_everything_read = "Alles als gelesen markiert" | "Everything marked as read";
    /// The button of a change's notice: puts back what was there before.
    undo = "Rückgängig" | "Undo";
    /// A due reminder (GEL-120) while the content is hidden.
    reminder_hidden = "Erinnerung an eine gespeicherte Nachricht" | "Reminder of a saved message";
    /// News of an event (GEL-280) while the content is hidden.
    event_started_hidden = "Ein Event beginnt" | "An event is starting";
    event_moved_hidden = "Ein Event wurde verschoben" | "An event was moved";
    event_cancelled_hidden = "Ein Event wurde abgesagt" | "An event was cancelled";
}

/// A reaction notice (GEL-231): the system notification's title and the
/// popup's line. `others`: further people besides `name` with a reaction
/// on the message.
pub fn reaction_sentence(name: &str, emoji: &str, others: u32) -> String {
    match (get(), others) {
        (Locale::De, 0) => format!("{name} hat mit {emoji} auf deine Nachricht reagiert"),
        (Locale::De, 1) => {
            format!("{name} und 1 weitere Person haben mit {emoji} auf deine Nachricht reagiert")
        }
        (Locale::De, n) => {
            format!("{name} und {n} weitere haben mit {emoji} auf deine Nachricht reagiert")
        }
        (Locale::En, 0) => format!("{name} reacted with {emoji} to your message"),
        (Locale::En, 1) => format!("{name} and 1 other reacted with {emoji} to your message"),
        (Locale::En, n) => format!("{name} and {n} others reacted with {emoji} to your message"),
    }
}

/// An event the user is going to begins (GEL-280).
pub fn event_started(title: &str) -> String {
    match get() {
        Locale::De => format!("{title} beginnt"),
        Locale::En => format!("{title} is starting"),
    }
}

pub fn event_moved(title: &str) -> String {
    match get() {
        Locale::De => format!("{title} wurde verschoben"),
        Locale::En => format!("{title} was moved"),
    }
}

pub fn event_cancelled(title: &str) -> String {
    match get() {
        Locale::De => format!("{title} wurde abgesagt"),
        Locale::En => format!("{title} was cancelled"),
    }
}

/// When a moved event is now.
pub fn event_new_time(when: &str) -> String {
    match get() {
        Locale::De => format!("Neue Zeit: {when}"),
        Locale::En => format!("New time: {when}"),
    }
}

/// A due reminder (GEL-120): the system notification's title and the
/// popup's line.
pub fn reminder_sentence(author: &str) -> String {
    match get() {
        Locale::De => format!("Erinnerung: Nachricht von {author}"),
        Locale::En => format!("Reminder: message from {author}"),
    }
}

/// "Benachrichtigungen: {name}".
pub fn dialog_title_for(name: &str) -> String {
    match get() {
        Locale::De => format!("Benachrichtigungen: {name}"),
        Locale::En => format!("Notifications: {name}"),
    }
}

/// A listed channel's "Zurücksetzen", by name: "{name} zurücksetzen".
pub fn dialog_channel_reset_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} zurücksetzen"),
        Locale::En => format!("Reset {name}"),
    }
}

/// A listed server's "Ändern", by name.
pub fn servers_change_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Benachrichtigungen von {name} ändern"),
        Locale::En => format!("Change notifications of {name}"),
    }
}

/// A channel's level that follows the server's: "Wie der Server ({level})".
pub fn level_inherit(level: &str) -> String {
    match get() {
        Locale::De => format!("Wie der Server ({level})"),
        Locale::En => format!("Same as the server ({level})"),
    }
}

/// A channel's level that follows its category's (GEL-171): "Wie die
/// Kategorie ({level})".
pub fn level_inherit_category(level: &str) -> String {
    match get() {
        Locale::De => format!("Wie die Kategorie ({level})"),
        Locale::En => format!("Same as the category ({level})"),
    }
}

/// A server's level that follows its default (GEL-203):
/// "Server-Standard: {level}".
pub fn level_server_default(level: &str) -> String {
    match get() {
        Locale::De => format!("Server-Standard: {level}"),
        Locale::En => format!("Server default: {level}"),
    }
}

/// The level that holds without a choice: "{level} (Standard)".
pub fn level_standard(level: &str) -> String {
    match get() {
        Locale::De => format!("{level} (Standard)"),
        Locale::En => format!("{level} (default)"),
    }
}

/// "Stumm bis {until}".
pub fn muted_until(until: &str) -> String {
    match get() {
        Locale::De => format!("Stumm bis {until}"),
        Locale::En => format!("Muted until {until}"),
    }
}

/// A menu's timed mute went through: "{name} für {duration}
/// stummgeschaltet", `duration` the length as the menu names it.
pub fn done_muted(name: &str, duration: &str) -> String {
    match get() {
        Locale::De => format!("{name} für {duration} stummgeschaltet"),
        Locale::En => format!("{name} muted for {duration}"),
    }
}

/// A menu's mute until it is lifted went through.
pub fn done_muted_forever(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} stummgeschaltet, bis du es aufhebst"),
        Locale::En => format!("{name} muted until you unmute"),
    }
}

/// A menu's unmute went through.
pub fn done_unmuted(name: &str) -> String {
    match get() {
        Locale::De => format!("Stummschaltung für {name} aufgehoben"),
        Locale::En => format!("{name} unmuted"),
    }
}

/// A menu's level went through: `level` as the level submenu's second
/// line names it now.
pub fn done_level(name: &str, level: &str) -> String {
    match get() {
        Locale::De => format!("Benachrichtigungen für {name}: {level}"),
        Locale::En => format!("Notifications for {name}: {level}"),
    }
}

/// A menu's "Als gelesen markieren" went through.
pub fn done_marked_read(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} als gelesen markiert"),
        Locale::En => format!("{name} marked as read"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The notices of a menu's change (GEL-195) say the same as the web's
    /// `done.*` in both languages.
    #[test]
    fn a_menu_change_is_confirmed_in_both_languages() {
        let _de = crate::on_this_thread(Locale::De);
        assert_eq!(
            done_muted("#allgemein", "1 Stunde"),
            "#allgemein für 1 Stunde stummgeschaltet"
        );
        assert_eq!(
            done_muted_forever("Sofa"),
            "Sofa stummgeschaltet, bis du es aufhebst"
        );
        assert_eq!(done_unmuted("Jonas"), "Stummschaltung für Jonas aufgehoben");
        assert_eq!(
            done_level("Wohnzimmer", "Nur @Erwähnungen"),
            "Benachrichtigungen für Wohnzimmer: Nur @Erwähnungen"
        );
        assert_eq!(done_marked_read("#spiele"), "#spiele als gelesen markiert");
        let _en = crate::on_this_thread(Locale::En);
        assert_eq!(
            done_muted("#general", "1 hour"),
            "#general muted for 1 hour"
        );
        assert_eq!(done_muted_forever("Sofa"), "Sofa muted until you unmute");
        assert_eq!(done_unmuted("Jonas"), "Jonas unmuted");
        assert_eq!(
            done_level("Home", "Same as the server (All messages)"),
            "Notifications for Home: Same as the server (All messages)"
        );
        assert_eq!(done_marked_read("#games"), "#games marked as read");
    }

    /// GEL-231: who reacted, with what, and how many more, in both
    /// languages, as the web and the push say it.
    #[test]
    fn a_reaction_notice_counts_the_others() {
        let _de = crate::on_this_thread(Locale::De);
        assert_eq!(
            reaction_sentence("Ada", "👍", 0),
            "Ada hat mit 👍 auf deine Nachricht reagiert"
        );
        assert_eq!(
            reaction_sentence("Ada", "👍", 1),
            "Ada und 1 weitere Person haben mit 👍 auf deine Nachricht reagiert"
        );
        assert_eq!(
            reaction_sentence("Ada", "🎉", 3),
            "Ada und 3 weitere haben mit 🎉 auf deine Nachricht reagiert"
        );
        let _en = crate::on_this_thread(Locale::En);
        assert_eq!(
            reaction_sentence("Ada", "👍", 0),
            "Ada reacted with 👍 to your message"
        );
        assert_eq!(
            reaction_sentence("Ada", "👍", 1),
            "Ada and 1 other reacted with 👍 to your message"
        );
        assert_eq!(
            reaction_sentence("Ada", "🎉", 3),
            "Ada and 3 others reacted with 🎉 to your message"
        );
    }
}
