//! Einstellungen → Anmeldung & Sicherheit, from the account package (v0.10, #519)
//! (web/src/i18n/catalogs/account.ts): the signed-in devices, the data
//! export and deleting the account. The section Anmeldung keeps its
//! `settings` entries. System and browser names are the same in every
//! language and are not catalog strings.

use crate::{Locale, get, plural};

crate::strings! {
    devices_load_failed = "Geräte nicht geladen." | "Devices not loaded.";
    devices_current = "Dieses Gerät" | "This device";
    devices_other_title = "Andere Geräte" | "Other devices";
    devices_new = "Neu" | "New";
    devices_browser = "Browser" | "Browser";
    devices_unknown = "Unbekanntes Gerät" | "Unknown device";
    devices_last_active_now = "gerade eben" | "just now";
    devices_last_active_today = "heute" | "today";
    devices_last_active_yesterday = "gestern" | "yesterday";
    devices_sign_out = "Abmelden" | "Sign out";
    devices_signing_out = "Abmelden …" | "Signing out…";
    /// Prevents: leaving a stranger's device signed in.
    devices_unknown_hint = "Unbekanntes Gerät? Abmelden und Passwort ändern."
        | "Unknown device? Sign it out and change your password.";
    devices_others = "Alle anderen Geräte" | "All other devices";
    devices_others_title = "Alle anderen Geräte abmelden?" | "Sign out all other devices?";
    devices_others_failed = "Noch angemeldet. Versuche es noch einmal."
        | "Still signed in. Try again.";
    devices_one_failed = "Noch angemeldet. Versuche es noch einmal."
        | "Still signed in. Try again.";
    devices_confirm_password = "Bestätige mit deinem Passwort." | "Confirm with your password.";
    leaving_title = "Konto verlassen" | "Leaving";

    data_title = "Deine Daten" | "Your data";
    export_title = "Daten exportieren" | "Export data";
    export_load_failed = "Export nicht geladen." | "Export not loaded.";
    export_hint_none = "Nachrichten, Dateien und Kontodaten." | "Messages, files and account data.";
    export_hint_mail = "E-Mail folgt, sobald er fertig ist." | "You get an email once it is ready.";
    export_hint_building = "Wird erstellt. Das kann eine Weile dauern."
        | "Being prepared. This can take a while.";
    export_hint_failed = "Nicht exportiert. Versuche es noch einmal." | "Not exported. Try again.";
    export_request = "Daten exportieren" | "Export data";
    export_ask = "Exportieren" | "Export";
    export_building = "Wird erstellt …" | "Being prepared…";
    export_download = "Herunterladen" | "Download";
    export_retry = "Erneut versuchen" | "Try again";
    export_new = "Neu exportieren" | "Export again";
    export_dialog_replaces = "Das bisherige Archiv wird dabei gelöscht."
        | "This deletes the current archive.";
    export_part_account = "Konto und Profil" | "Account and profile";
    export_part_messages = "Nachrichten" | "Messages";
    export_part_files = "Gesendete Dateien" | "Files I sent";
    export_part_servers = "Eigene Server" | "Servers I own";

    /// Deactivating the account (GEL-287): the row above "Konto löschen"
    /// and its dialogs, which take the delete texts for the password,
    /// the address and a fresh sign-in.
    deactivate_title = "Konto deaktivieren" | "Deactivate account";
    /// Prevents: taking it for a deletion.
    deactivate_hint = "Verborgen, bis du dich wieder anmeldest."
        | "Hidden until you sign in again.";
    /// Prevents: looking for why the button is missing.
    deactivate_owned_lead = "Übergib oder lösche zuerst diese Server:"
        | "Hand over or delete these servers first:";
    deactivate_confirm_title = "Konto deaktivieren?" | "Deactivate your account?";
    /// Prevents: fearing that everything is lost.
    deactivate_confirm_lead = "Du wirst überall abgemeldet. Beim nächsten Anmelden ist alles wieder da."
        | "You are signed out everywhere. Everything is back when you next sign in.";
    deactivate_submit = "Deaktivieren" | "Deactivate";
    deactivate_deactivating = "Deaktivieren …" | "Deactivating…";

    delete_title = "Konto löschen" | "Delete account";
    /// Prevents: taking it for something that can be undone.
    delete_hint = "Lässt sich nicht rückgängig machen." | "This cannot be undone.";
    /// Prevents: looking for why the button is missing.
    delete_owned_lead = "Übergib oder lösche zuerst diese Server:"
        | "Hand over or delete these servers first:";
    delete_owned_settings = "Servereinstellungen" | "Server settings";
    delete_confirm_title = "Konto endgültig löschen?" | "Delete your account for good?";
    delete_submit = "Löschen" | "Delete";
    delete_confirm_export = "Daten vorher exportieren" | "Export data first";
    /// Where the terms of the deletion could not be read: no choice, and
    /// the messages go too.
    /// Prevents: expecting messages to stay.
    delete_confirm_lead = "Löscht Nachrichten, Dateien und Mitgliedschaften. Lässt sich nicht rückgängig machen."
        | "Deletes messages, files and memberships. This cannot be undone.";
    /// GEL-291: an instance that deletes at once (`grace_days` 0).
    delete_confirm_lead_now = "Löscht Dateien, Freundschaften und Mitgliedschaften sofort. Lässt sich nicht rückgängig machen."
        | "Deletes files, friendships and memberships at once. This cannot be undone.";
    /// GEL-291: what happens to one's messages.
    delete_messages_keep = "Nachrichten ohne meinen Namen behalten"
        | "Keep messages without my name";
    delete_messages_delete = "Meine Nachrichten auch löschen" | "Delete my messages too";
    delete_password = "Passwort" | "Password";
    delete_email = "E-Mail-Adresse" | "Email address";
    /// Prevents: typing something else into the field.
    delete_email_hint = "Gib zur Bestätigung deine E-Mail-Adresse ein."
        | "Enter your email address to confirm.";
    delete_email_wrong = "Das ist nicht die Adresse deines Kontos."
        | "That is not your account’s address.";
    delete_deleting = "Löschen …" | "Deleting…";
}

/// `devices.desktop`: "Gelabber 0.22 für Linux".
pub fn devices_desktop(app: &str, os: &str) -> String {
    match get() {
        Locale::De => format!("{app} für {os}"),
        Locale::En => format!("{app} for {os}"),
    }
}

/// `devices.one.title`: "Firefox unter Windows abmelden?".
pub fn devices_one_title(device: &str) -> String {
    match get() {
        Locale::De => format!("{device} abmelden?"),
        Locale::En => format!("Sign out {device}?"),
    }
}

/// `devices.browserOn`: "Firefox unter Windows".
pub fn devices_browser_on(browser: &str, os: &str) -> String {
    match get() {
        Locale::De => format!("{browser} unter {os}"),
        Locale::En => format!("{browser} on {os}"),
    }
}

/// `devices.signedIn`: "Angemeldet am 3. Mai 2026".
pub fn devices_signed_in(date: &str) -> String {
    match get() {
        Locale::De => format!("Angemeldet am {date}"),
        Locale::En => format!("Signed in {date}"),
    }
}

/// "Zuletzt aktiv: gestern, angemeldet am 3. Mai 2026".
pub fn devices_line(when: &str, date: &str) -> String {
    match get() {
        Locale::De => format!("Zuletzt aktiv: {when}, angemeldet am {date}"),
        Locale::En => format!("Last active: {when}, signed in {date}"),
    }
}

/// `devices.lastActive.daysAgo`: "vor 12 Tagen".
pub fn devices_last_active_days_ago(count: u64) -> String {
    match get() {
        Locale::De => format!("vor {count} {}", plural(count, "Tag", "Tagen")),
        Locale::En => format!("{count} {} ago", plural(count, "day", "days")),
    }
}

/// `export.hint.ready`: "Bereit bis 18. November 2036, 46,0 MB."; both
/// are formatted already.
pub fn export_hint_ready(date: &str, size: &str) -> String {
    match get() {
        Locale::De => format!("Bereit bis {date}, {size}."),
        Locale::En => format!("Ready until {date}, {size}."),
    }
}

/// `export.hint.next`: from when on a new export can be requested.
pub fn export_hint_next(date: &str, time: &str) -> String {
    match get() {
        Locale::De => format!("Wieder möglich ab {date}, {time}"),
        Locale::En => format!("Possible again from {date}, {time}"),
    }
}

/// `export.hint.tooLarge`: the archive would pass the server's limit.
pub fn export_hint_too_large(size: &str) -> String {
    match get() {
        Locale::De => format!("Größer als {size}. Lass Dateien weg."),
        Locale::En => {
            format!("Larger than {size}. Leave out files.")
        }
    }
}

/// `export.hint.tooLargeWithoutFiles`: it would although the files were
/// left out already.
pub fn export_hint_too_large_without_files(size: &str) -> String {
    match get() {
        Locale::De => {
            format!("Größer als {size}. Wähle weniger aus.")
        }
        Locale::En => {
            format!("Larger than {size}. Choose less.")
        }
    }
}

/// `export.tooSoon`: `when` is a relative time ("in 5 Stunden").
pub fn export_too_soon(when: &str) -> String {
    match get() {
        Locale::De => format!("Wieder möglich {when}"),
        Locale::En => format!("Possible again {when}"),
    }
}

/// GEL-291: the deletion waits until `date`; signing in before then
/// restores everything.
pub fn delete_confirm_lead_grace(date: &str) -> String {
    match get() {
        Locale::De => format!(
            "Bis zum {date} kannst du dich wieder anmelden. Danach wird dein Konto gelöscht."
        ),
        Locale::En => {
            format!("You can sign in again until {date}. After that your account is deleted.")
        }
    }
}

/// `delete.owned.members`: "5 Mitglieder".
pub fn delete_owned_members(count: u64) -> String {
    let n = crate::intl::count(count);
    match get() {
        Locale::De => format!("{n} {}", plural(count, "Mitglied", "Mitglieder")),
        Locale::En => format!("{n} {}", plural(count, "member", "members")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::on_this_thread;

    #[test]
    fn counts_speak_both_languages() {
        let _de = on_this_thread(Locale::De);
        assert_eq!(devices_last_active_days_ago(12), "vor 12 Tagen");
        assert_eq!(devices_last_active_days_ago(1), "vor 1 Tag");
        assert_eq!(delete_owned_members(1), "1 Mitglied");
        assert_eq!(delete_owned_members(5), "5 Mitglieder");
        drop(_de);
        let _en = on_this_thread(Locale::En);
        assert_eq!(devices_last_active_days_ago(2), "2 days ago");
        assert_eq!(delete_owned_members(1), "1 member");
    }
}
