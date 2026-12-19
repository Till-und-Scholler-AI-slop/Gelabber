//! Einstellungen → Sicherheit, from the account package (v0.10, #519)
//! (web/src/i18n/catalogs/account.ts): the signed-in devices, the data
//! export and deleting the account. The section Anmeldung keeps its
//! `settings` entries. System and browser names are the same in every
//! language and are not catalog strings.

use crate::{Locale, get, plural};

crate::strings! {
    devices_title = "Angemeldete Geräte" | "Signed-in devices";
    devices_load_failed = "Deine Geräte konnten nicht geladen werden."
        | "Your devices could not be loaded.";
    devices_current = "Dieses Gerät" | "This device";
    devices_new = "Neu" | "New";
    devices_browser = "Browser" | "Browser";
    devices_unknown = "Unbekanntes Gerät" | "Unknown device";
    devices_last_active_now = "gerade eben" | "just now";
    devices_last_active_today = "heute" | "today";
    devices_last_active_yesterday = "gestern" | "yesterday";
    devices_sign_out = "Abmelden" | "Sign out";
    devices_signing_out = "Abmelden…" | "Signing out…";
    devices_unknown_hint = "Du erkennst ein Gerät nicht? Melde es ab und ändere dein Passwort."
        | "Don’t recognise a device? Sign it out and change your password.";
    devices_others = "Alle anderen Geräte abmelden" | "Sign out all other devices";
    devices_others_hint = "Dieses Gerät bleibt angemeldet." | "This device stays signed in.";
    devices_others_failed = "Die anderen Geräte sind noch angemeldet. Versuche es erneut."
        | "The other devices are still signed in. Try again.";
    devices_one_failed = "Das Gerät ist noch angemeldet. Versuche es erneut."
        | "The device is still signed in. Try again.";
    devices_confirm_password = "Bestätige mit deinem Passwort." | "Confirm with your password.";

    data_title = "Kontodaten" | "Account data";
    export_title = "Daten exportieren" | "Export data";
    export_load_failed = "Der Stand deines Exports konnte nicht geladen werden."
        | "The state of your export could not be loaded.";
    export_hint_none = "Deine Nachrichten, Dateien und Kontodaten als Archiv."
        | "Your messages, files and account data as an archive.";
    export_hint_mail = "Du bekommst eine E-Mail, sobald es bereitsteht."
        | "You will get an email as soon as it is ready.";
    export_hint_no_mail = "Du kannst es hier herunterladen, sobald es bereitsteht."
        | "You can download it here as soon as it is ready.";
    export_hint_building = "Wird erstellt. Das kann eine Weile dauern."
        | "Being prepared. This can take a while.";
    export_hint_failed = "Etwas ist schiefgelaufen. Versuche es erneut."
        | "Something went wrong. Try again.";
    export_request = "Export anfordern" | "Request export";
    export_building = "Wird erstellt…" | "Being prepared…";
    export_download = "Herunterladen" | "Download";
    export_retry = "Erneut anfordern" | "Request again";
    export_new = "Neuer Export" | "New export";
    export_dialog_lead = "Wähle, was das Archiv enthält."
        | "Choose what the archive contains.";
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
    deactivate_hint = "Verbirgt dein Konto, bis du dich wieder anmeldest. Nachrichten und Mitgliedschaften bleiben."
        | "Hides your account until you sign in again. Messages and memberships stay.";
    deactivate_owned_lead = "Dir gehören noch diese Server. Übergib sie an ein anderes Mitglied oder lösche sie, bevor du dein Konto deaktivierst."
        | "You still own these servers. Hand them over to another member or delete them before you deactivate your account.";
    deactivate_confirm_title = "Konto deaktivieren?" | "Deactivate your account?";
    deactivate_confirm_lead = "Du wirst überall abgemeldet. Niemand kann dir schreiben oder dir eine Freundschaftsanfrage senden. Deine Nachrichten, Dateien und Mitgliedschaften bleiben. Melde dich wieder an, um dein Konto wiederherzustellen."
        | "You will be signed out everywhere. Nobody can message you or send you a friend request. Your messages, files and memberships stay. Sign in again to restore your account.";
    deactivate_submit = "Deaktivieren" | "Deactivate";
    deactivate_deactivating = "Deaktivieren…" | "Deactivating…";

    delete_title = "Konto löschen" | "Delete account";
    delete_hint = "Endgültig. Server, die dir gehören, übergibst oder löschst du vorher."
        | "Final. Hand over or delete the servers you own before you do this.";
    delete_owned_lead = "Dir gehören noch diese Server. Übergib sie an ein anderes Mitglied oder lösche sie, bevor du dein Konto löschst."
        | "You still own these servers. Hand them over to another member or delete them before you delete your account.";
    delete_owned_settings = "Servereinstellungen" | "Server settings";
    delete_confirm_title = "Konto endgültig löschen?" | "Delete your account for good?";
    /// Where the terms of the deletion could not be read: no choice, and
    /// the messages go too.
    delete_confirm_lead = "Deine Nachrichten, Dateien, Direktnachrichten und Reaktionen werden gelöscht. Du verlässt alle Server. Das lässt sich nicht rückgängig machen."
        | "Your messages, files, direct messages and reactions will be deleted. You will leave every server. This cannot be undone.";
    /// GEL-291: an instance that deletes at once (`grace_days` 0).
    delete_confirm_lead_now = "Dein Konto wird sofort gelöscht, mit deinen Mitgliedschaften, Freundschaften, Dateien und Reaktionen. Deine Nachrichten bleiben ohne deinen Namen oder werden gelöscht, wie du unten wählst. In Direktnachrichten behält die andere Person ihre eigenen Nachrichten. Das lässt sich nicht rückgängig machen."
        | "Your account is deleted at once, with your memberships, friends, files and reactions. Your messages stay without your name or are deleted, as you choose below. In direct messages the other person keeps their own messages. This cannot be undone.";
    /// GEL-291: what happens to one's messages.
    delete_messages_keep = "Meine Nachrichten für andere behalten, ohne meinen Namen"
        | "Keep my messages for others, without my name";
    delete_messages_delete = "Meine Nachrichten auch löschen" | "Delete my messages too";
    /// GEL-291: deleting an owned server from the deletion dialog, which
    /// asks for its name first.
    delete_owned_name = "Name des Servers" | "Server name";
    delete_owned_name_wrong = "Der Name stimmt nicht." | "That is not the server’s name.";
    delete_confirm_export_hint = "Exportiere deine Daten vorher, wenn du sie behalten willst."
        | "Export your data first if you want to keep it.";
    delete_password = "Passwort" | "Password";
    delete_email = "E-Mail-Adresse" | "Email address";
    delete_email_hint = "Dein Konto hat kein Passwort. Gib zur Bestätigung seine E-Mail-Adresse ein."
        | "Your account has no password. Enter its email address to confirm.";
    delete_email_wrong = "Das ist nicht die Adresse deines Kontos."
        | "That is not your account’s address.";
    delete_deleting = "Löschen…" | "Deleting…";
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

/// `devices.lastActive`: "Zuletzt aktiv: gestern".
pub fn devices_last_active(when: &str) -> String {
    match get() {
        Locale::De => format!("Zuletzt aktiv: {when}"),
        Locale::En => format!("Last active: {when}"),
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
        Locale::De => format!("Einen neuen Export kannst du ab {date}, {time} Uhr anfordern."),
        Locale::En => format!("You can request a new export from {date}, {time}."),
    }
}

/// `export.hint.tooLarge`: the archive would pass the server's limit.
pub fn export_hint_too_large(size: &str) -> String {
    match get() {
        Locale::De => format!(
            "Das Archiv wäre größer als {size}. Lass deine Dateien weg und versuche es erneut."
        ),
        Locale::En => {
            format!("The archive would be larger than {size}. Leave out your files and try again.")
        }
    }
}

/// `export.hint.tooLargeWithoutFiles`: it would although the files were
/// left out already.
pub fn export_hint_too_large_without_files(size: &str) -> String {
    match get() {
        Locale::De => {
            format!("Das Archiv wäre größer als {size}. Wähle weniger aus und versuche es erneut.")
        }
        Locale::En => {
            format!("The archive would be larger than {size}. Choose less and try again.")
        }
    }
}

/// `export.tooSoon`: `when` is a relative time ("in 5 Stunden").
pub fn export_too_soon(when: &str) -> String {
    match get() {
        Locale::De => format!("Einen neuen Export kannst du {when} anfordern."),
        Locale::En => format!("You can request a new export {when}."),
    }
}

/// GEL-291: the deletion waits until `date`; signing in before then
/// restores everything.
pub fn delete_confirm_lead_grace(date: &str) -> String {
    match get() {
        Locale::De => format!(
            "Bis zum {date} ist dein Konto nur deaktiviert, und alles bleibt. Melde dich bis dahin an, um es wiederherzustellen. Danach werden deine Mitgliedschaften, Freundschaften, Dateien und Reaktionen gelöscht. Deine Nachrichten bleiben ohne deinen Namen oder werden gelöscht, wie du unten wählst. In Direktnachrichten behält die andere Person ihre eigenen Nachrichten."
        ),
        Locale::En => format!(
            "Until {date} your account is only deactivated, and everything stays. Sign in before then to restore it. After that your memberships, friends, files and reactions are deleted. Your messages stay without your name or are deleted, as you choose below. In direct messages the other person keeps their own messages."
        ),
    }
}

/// GEL-291: the hint under the name field of an owned server's deletion.
pub fn delete_owned_name_hint(name: &str) -> String {
    match get() {
        Locale::De => format!("Gib „{name}“ ein, um das Löschen zu bestätigen."),
        Locale::En => format!("Type “{name}” to confirm."),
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
