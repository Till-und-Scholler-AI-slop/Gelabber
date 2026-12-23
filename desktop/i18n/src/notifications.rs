//! Notifications (web/src/i18n/catalogs/notifications.ts): the settings
//! area (Nachrichten, Sperrbildschirm) and the per-server, channel or DM
//! choices with their mute and level names. The desktop app's own lines,
//! where the system and not a browser shows the notifications, are written
//! in the same tone.

use crate::{Locale, get};

crate::strings! {
    alerts_title = "Nachrichten" | "Messages";
    alerts_toasts = "Popup bei neuen Nachrichten in anderen Unterhaltungen" | "Pop-up for new messages in other conversations";
    alerts_voice_chat = "Chat-Vorschau im Sprachkanal" | "Chat preview in voice channels";
    alerts_voice_chat_hint = "Zeigt neue Nachrichten kurz auf der Seite des Sprachkanals, solange sein Chat geschlossen ist."
        | "Shows new messages briefly on the voice channel’s page while its chat is closed.";
    alerts_desktop = "Browser-Benachrichtigung, wenn der Tab nicht im Vordergrund ist"
        | "Browser notification when the tab is in the background";
    /// The desktop app's switch: its window, not a browser tab.
    alerts_desktop_app = "Benachrichtigung, wenn das Gelabber-Fenster nicht im Vordergrund ist"
        | "Notification when the Gelabber window is not in the foreground";
    /// The desktop app's note under that switch: there is no browser
    /// permission to ask for.
    alerts_desktop_app_note = "Benachrichtigungen laufen über dein System. Sperrbildschirm und „Nicht stören“ stellst du dort ein."
        | "Notifications go through your system. You set the lock screen and “Do not disturb” there.";
    /// The desktop app's note under that switch where the system has no
    /// notification service (a Linux session without one): the switch is
    /// off and cannot be turned on.
    alerts_desktop_app_none = "Dein System bietet keinen Benachrichtigungsdienst an. Läuft einer, geht der Schalter nach einem Neustart von Gelabber wieder."
        | "Your system offers no notification service. Once one runs, the switch works again after Gelabber restarts.";
    alerts_sound = "Ton bei neuen Nachrichten" | "Sound for new messages";
    /// Plays the message cue once (GEL-514).
    alerts_sound_listen = "Anhören" | "Listen";
    alerts_sound_hint = "Bei Benachrichtigungen und beim Popup einer Direktnachricht oder Erwähnung. Nie, während du taubgeschaltet bist."
        | "With notifications and with the pop-up of a direct message or mention. Never while you are deafened.";
    /// The link to Settings › Audio under the message sound (GEL-247).
    alerts_call_sounds_link = "Lautstärke und Signaltöne stehen unter Audio"
        | "Volume and call sounds are under Audio";
    /// The desktop app's line under its notification switch where it has a
    /// tray: closed without one, the app ends (GEL-247).
    alerts_tray_hint = "Bei geschlossenem Fenster kommen Benachrichtigungen nur an, solange Gelabber im Infobereich weiterläuft."
        | "With the window closed, notifications only arrive while Gelabber keeps running in the notification area.";
    alerts_open_sound = "Ton für die geöffnete Unterhaltung" | "Sound for the open conversation";
    alerts_open_sound_hint = "Auch Nachrichten in der Unterhaltung, die du gerade liest, spielen den Ton."
        | "Messages in the conversation you are reading play the sound too.";
    alerts_unread_dot = "Punkt für ungelesene Nachrichten anzeigen" | "Show a dot for unread messages";
    /// The desktop app's line under that switch: its window, not a tab.
    alerts_unread_dot_hint_app = "Im Fenstertitel, am App-Symbol und im Infobereich. Erwähnungen und Direktnachrichten zählen weiter."
        | "In the window title, on the app icon and in the notification area. Mentions and direct messages still count.";
    /// Only the desktop app has this switch: a browser tab cannot flash.
    alerts_flash = "Taskleiste bei Direktnachrichten blinken lassen" | "Flash the taskbar for direct messages";
    alerts_flash_hint = "Wenn das Gelabber-Fenster nicht im Vordergrund ist."
        | "When the Gelabber window is not in the foreground.";

    /// The kinds of system notification the desktop app shows (GEL-235),
    /// switched under its notification switch; the push's kinds.
    kind_server = "Servernachrichten" | "Server messages";
    kind_dm = "Direktnachrichten" | "Direct messages";
    kind_request = "Freundschafts- und Nachrichtenanfragen" | "Friend and message requests";
    kind_voice = "Anrufe und Live" | "Calls and Live";

    /// Lives announced independently of the message level (GEL-235): the
    /// account's switch, under its own legend, and a server's in its
    /// dialog.
    live_title = "Live" | "Live";
    live_notices = "Live-Hinweise" | "Live notices";
    live_notices_hint_account = "Für Server, auf denen du nichts gewählt hast."
        | "For servers where you have not chosen.";
    live_notices_hint_server = "Wenn hier jemand live geht, unabhängig von der Nachrichtenstufe."
        | "When someone goes live here, whatever the message level.";

    permission_push_on = "Benachrichtigungen kommen auch an, wenn Gelabber geschlossen ist."
        | "Notifications arrive even when Gelabber is closed.";
    permission_push_not_set_up = "Benachrichtigungen bei geschlossenem Gelabber sind auf dieser Instanz nicht eingerichtet."
        | "Notifications when Gelabber is closed are not set up on this instance.";
    permission_push_after_allow = "Danach kommen Benachrichtigungen auch bei geschlossener App an, sofern der Server das unterstützt."
        | "Then notifications arrive even when the app is closed, if the server supports it.";
    permission_while_running = "Auf diesem Gerät kommen Benachrichtigungen nur an, solange Gelabber im Hintergrund läuft."
        | "On this device, notifications only arrive while Gelabber runs in the background.";
    permission_allow = "Benachrichtigungen erlauben" | "Allow notifications";
    permission_failed = "Die Berechtigung konnte nicht abgefragt werden. Versuche es erneut."
        | "Could not ask for permission. Try again.";

    /// Who hears about reactions to their own messages (GEL-231), an
    /// account setting.
    reactions_title = "Reaktionen auf meine Nachrichten" | "Reactions to my messages";
    reactions_off = "Aus" | "Off";
    reactions_dms = "In Direktnachrichten" | "In direct messages";
    reactions_all = "Überall" | "Everywhere";

    privacy_title = "Sperrbildschirm" | "Lock screen";
    privacy_hide_content = "Inhalt in Benachrichtigungen verbergen" | "Hide content in notifications";
    privacy_hide_content_hint = "Benachrichtigungen zeigen nur „Neue Nachricht von …“, ohne Text und ohne Chat. Gilt für alle Geräte deines Kontos."
        | "Notifications only show “New message from …”, without text or chat. Applies to all devices on your account.";
    privacy_failed = "Die Einstellung konnte nicht gespeichert werden. Versuche es erneut."
        | "The setting could not be saved. Try again.";

    dialog_title = "Benachrichtigungen" | "Notifications";
    dialog_gone = "Nicht mehr verfügbar." | "No longer available.";
    dialog_not_saved = "Nicht gespeichert. Versuch es noch einmal." | "Not saved. Try again.";
    dialog_mute = "Stummschalten" | "Mute";
    dialog_unmute = "Aufheben" | "Unmute";
    dialog_mute_hint_dm = "Stumm: kein Zähler, keine Benachrichtigung und kein Ton."
        | "Muted: no count, no notification and no sound.";
    dialog_mute_hint_channel = "Stumm: kein Punkt, keine Benachrichtigung und kein Ton. @Erwähnungen zählen weiter."
        | "Muted: no dot, no notification and no sound. @mentions still count.";
    dialog_mute_hint_category = "Stumm: kein Punkt, keine Benachrichtigung und kein Ton. @Erwähnungen zählen weiter. Kanäle mit eigener Stufe bleiben laut."
        | "Muted: no dot, no notification and no sound. @mentions still count. Channels with their own level stay unmuted.";
    dialog_category_muted = "Die ganze Kategorie ist gerade stumm." | "The whole category is muted right now.";
    dialog_server_muted = "Der ganze Server ist gerade stumm." | "The whole server is muted right now.";
    dialog_level_legend = "Benachrichtigen bei" | "Notify me about";
    dialog_voice_legend = "Sprachkanäle" | "Voice channels";
    voice_call = "Push, wenn ein Anruf beginnt" | "Push when a call begins";
    voice_call_hint = "Wenn jemand einen leeren Sprachkanal betritt. Kommt auf Geräten an, auf denen Gelabber geschlossen ist."
        | "When someone joins an empty voice channel. Arrives on devices where Gelabber is closed.";
    dialog_mark_read = "Als gelesen markieren" | "Mark as read";
    /// A server's switch for `@everyone` and `@here` (GEL-207).
    dialog_mentions_legend = "Erwähnungen" | "Mentions";
    suppress_everyone = "@everyone und @here ignorieren" | "Ignore @everyone and @here";
    suppress_everyone_hint = "Solche Nachrichten benachrichtigen dich nicht und zählen nicht als Erwähnung. Mit @Name oder über eine deiner Rollen erreicht man dich weiter."
        | "Those messages neither notify you nor count as a mention. @Name or one of your roles still reaches you.";
    /// The server's channels with a setting of their own (GEL-207).
    dialog_channels_legend = "Kategorien und Kanäle mit eigener Einstellung" | "Categories and channels with their own setting";
    dialog_channels_none = "Alle Kategorien und Kanäle folgen dem Server." | "Every category and channel follows the server.";
    dialog_channel_reset = "Zurücksetzen" | "Reset";
    dialog_all_settings = "Alle Benachrichtigungseinstellungen" | "All notification settings";

    /// Settings › Notifications: the servers with a setting of their own
    /// (GEL-210).
    servers_title = "Server" | "Servers";
    servers_none = "Noch kein Server hat eine eigene Einstellung. Du legst sie im Menü eines Servers fest."
        | "No server has its own setting yet. Set one in a server’s menu.";
    servers_change = "Ändern" | "Change";

    bell_title = "Benachrichtigungen" | "Notifications";
    bell_title_muted = "Stummgeschaltet" | "Muted";

    mute_quarter_hour = "15 Minuten" | "15 minutes";
    mute_quarter_hour_short = "15 Min." | "15 min";
    mute_hour = "1 Stunde" | "1 hour";
    mute_hour_short = "1 Std." | "1 hr";
    mute_three_hours = "3 Stunden" | "3 hours";
    mute_three_hours_short = "3 Std." | "3 hrs";
    mute_eight_hours = "8 Stunden" | "8 hours";
    mute_eight_hours_short = "8 Std." | "8 hrs";
    mute_day = "24 Stunden" | "24 hours";
    mute_day_short = "24 Std." | "24 hrs";
    mute_three_days = "3 Tage" | "3 days";
    mute_three_days_short = "3 Tage" | "3 days";
    mute_forever = "Bis ich es wieder einschalte" | "Until I turn it back on";
    mute_forever_short = "Bis zum Einschalten" | "Until turned on";

    level_all = "Alle Nachrichten" | "All messages";
    level_all_hint = "Jede neue Nachricht" | "Every new message";
    level_mentions = "Nur @Erwähnungen" | "Only @mentions";
    level_mentions_hint = "Wenn dich jemand erwähnt oder @everyone/@here schreibt"
        | "When someone mentions you or writes @everyone/@here";
    level_none = "Nichts" | "Nothing";
    level_none_hint = "Keine Benachrichtigungen, kein Zähler" | "No notifications, no count";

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

/// The bell's accessible name.
pub fn bell_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Benachrichtigungen für {name}"),
        Locale::En => format!("Notifications for {name}"),
    }
}

/// The bell's accessible name while muted.
pub fn bell_label_muted(name: &str) -> String {
    match get() {
        Locale::De => format!("Benachrichtigungen für {name} (stumm)"),
        Locale::En => format!("Notifications for {name} (muted)"),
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

/// A mute's end today: "{time} Uhr" / "{time}".
pub fn until_today(time: &str) -> String {
    match get() {
        Locale::De => format!("{time} Uhr"),
        Locale::En => time.to_owned(),
    }
}

/// A mute's end on a later day: "{date}, {time} Uhr" / "{date}, {time}".
pub fn until_later(date: &str, time: &str) -> String {
    match get() {
        Locale::De => format!("{date}, {time} Uhr"),
        Locale::En => format!("{date}, {time}"),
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
        assert_eq!(
            done_all_dms_read(),
            "Alle Direktnachrichten als gelesen markiert"
        );
        assert_eq!(done_everything_read(), "Alles als gelesen markiert");
        assert_eq!(mute_forever_short(), "Bis zum Einschalten");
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
        assert_eq!(done_everything_read(), "Everything marked as read");
        assert_eq!(undo(), "Undo");
        assert_eq!(row_level_none(), "Notifications: Nothing");
        assert_eq!(mute_forever_short(), "Until turned on");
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
        assert_eq!(reactions_title(), "Reaktionen auf meine Nachrichten");
        assert_eq!(
            [reactions_off(), reactions_dms(), reactions_all()],
            ["Aus", "In Direktnachrichten", "Überall"]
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
        assert_eq!(reactions_title(), "Reactions to my messages");
        assert_eq!(
            [reactions_off(), reactions_dms(), reactions_all()],
            ["Off", "In direct messages", "Everywhere"]
        );
    }
}
