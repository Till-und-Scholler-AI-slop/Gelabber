//! The app around the screens: the frame's shared texts (skip link,
//! session recovery, sign-out strip), the instance setup, updates, the tray,
//! system notifications, files, push-to-talk and the single instance.
//! Texts the web has too keep its wording (shell, chat, themes); the
//! native-only ones are written in the same tone.

use crate::{Locale, get, plural};

crate::strings! {
    // The frame (web shell).
    skip_link = "Zum Inhalt springen" | "Skip to content";
    recovery_no_answer = "Gelabber antwortet nicht" | "Gelabber is not answering";
    recovery_no_answer_lead = "Vielleicht startet Gelabber gerade neu."
        | "Gelabber may be restarting.";
    recovery_checking = "Wird geprüft…" | "Checking…";
    recovery_retry_now = "Jetzt erneut versuchen" | "Try again now";
    recovery_signing_out = "Wird abgemeldet…" | "Signing out…";
    recovery_sign_out_again = "Erneut abmelden" | "Sign out again";
    /// The instance's status page, in the browser (GEL-308).
    recovery_status = "Status ansehen" | "View status";

    // The first start and the choice of an address (native only). "Server"
    // is a community in the app; the installation it connects to is named
    // by its address.
    setup_welcome_title = "Willkommen" | "Welcome";
    setup_create_account = "Konto anlegen" | "Create account";
    setup_sign_in = "Anmelden" | "Sign in";
    setup_own_server = "Eigener Server" | "Your own server";
    setup_error_refused = "Keine Antwort. Stimmen Adresse und Port?"
        | "No answer. Are the address and port right?";
    setup_error_timed_out = "Keine Antwort. Stimmt die Adresse?"
        | "No answer. Is the address right?";
    setup_error_offline = "Kein Netzwerk. Ist dein Computer online?"
        | "No network. Is your computer online?";
    setup_error_host_unreachable = "Von hier aus nicht erreichbar. Bist du im richtigen Netz?"
        | "Can’t be reached from here. Are you on the right network?";
    setup_error_unreachable = "Nicht erreichbar." | "Can’t be reached.";
    setup_error_not_gelabber = "Unter dieser Adresse läuft kein Gelabber."
        | "There is no Gelabber at this address.";
    setup_error_server_trouble = "Gelabber hat dort gerade ein Problem. Versuche es gleich noch einmal."
        | "Gelabber has a problem there right now. Try again in a moment.";
    setup_error_tls = "Keine sichere Verbindung möglich." | "No secure connection is possible.";
    setup_error_tls_certificate = "Keine sichere Verbindung möglich. Das Zertifikat wird nicht anerkannt."
        | "No secure connection is possible. The certificate isn’t recognised.";
    setup_error_empty = "Gib eine Adresse ein." | "Enter an address.";
    setup_error_no_address = "Gib eine Webadresse ein, zum Beispiel gelabber.example.org."
        | "Enter a web address, for example gelabber.example.org.";
    setup_title_switch = "Adresse wechseln" | "Change address";
    setup_address_label = "Adresse oder Einladungslink" | "Address or invite link";
    setup_connect = "Verbinden" | "Connect";
    setup_connecting = "Verbinde…" | "Connecting…";
    setup_retry_now = "Jetzt erneut versuchen" | "Retry now";
    setup_use_another = "Andere Adresse verwenden" | "Use another address";
    setup_switch_in_call_title = "Anruf verlassen und Adresse wechseln?"
        | "Leave the call and change the address?";
    setup_switch_in_call_message = "Du verlässt dabei den Sprachkanal."
        | "This makes you leave the voice channel.";
    setup_switch_in_call_confirm = "Wechseln" | "Change";
    /// The toggle in front of what the system said about a failure.
    setup_details = "Details" | "Details";

    // `gelabber://` links (GEL-312, native only).
    link_refused = "Diesen Link kann Gelabber nicht öffnen."
        | "Gelabber can’t open this link.";
    link_switch_message = "Der Link gehört zu einer anderen Adresse."
        | "The link belongs to another address.";
    link_switch_in_call = "Du verlässt dafür den Sprachkanal."
        | "This makes you leave the voice channel.";
    setup_updates_title = "Updates" | "Updates";
    setup_installing = "Wird installiert…" | "Installing…";
    setup_check_updates = "Nach Updates suchen" | "Check for updates";
    setup_checking_updates = "Suche läuft…" | "Checking…";

    // Updates (native only).
    update_line_checking = " Suche läuft …" | " Checking…";
    update_line_latest = " Das ist die neueste Version." | " This is the latest version.";
    /// The update server answered with an error (GEL-540); the status sits
    /// behind Details.
    update_server_error = "Der Update-Server hat mit einem Fehler geantwortet."
        | "The update server answered with an error.";
    /// The update server's answer could not be read.
    update_unreadable = "Die Antwort des Update-Servers ist nicht lesbar."
        | "The update server’s answer can’t be read.";
    // Why a download failed (GEL-270): the sentence; the file, status or
    // what the system said sit behind Details.
    update_download_rejected = "Der Server hat den Download des Updates abgelehnt."
        | "The server refused the update download.";
    update_too_large = "Das Update ist zu groß." | "The update is too large.";
    update_bad_signature = "Die Signatur des Updates stimmt nicht. Es wird nicht installiert."
        | "The update’s signature doesn’t match. It won’t be installed.";
    update_not_stored = "Das Update konnte nicht gespeichert werden."
        | "The update couldn’t be saved.";
    /// The thread or runtime of a check or download did not start.
    update_not_started = "Die Update-Funktion konnte nicht starten."
        | "The updater couldn’t start.";
    update_installing = "Update wird installiert, Gelabber startet neu …"
        | "Installing the update, Gelabber is restarting…";
    // One name per action wherever it is offered: the notice, Settings ›
    // App, the setup screen and the user menu (GEL-270).
    update_install = "Update installieren" | "Install update";
    update_download = "Update herunterladen" | "Download update";
    update_later = "Später" | "Later";
    notices_less = "Weniger" | "Less";
    // After an update, once (GEL-286): its button opens "About" in Settings › App & help.
    whats_new_view = "Ansehen" | "View";
    // This app and the server more than one minor version apart (GEL-283).
    version_app_too_old = "Diese App ist zu alt. Lade die neue Version herunter."
        | "This app is too old. Download the new version.";
    version_server_too_old = "Dein Betreiber muss Gelabber aktualisieren. Bis dahin geht manches nicht."
        | "Your operator needs to update Gelabber. Until then some things don’t work.";
    // A server that no longer supports this app (`426 update_required`).
    update_required_title = "Update nötig" | "Update needed";
    update_required_lead = "Lade die neue Version herunter, dann geht es weiter."
        | "Download the new version to carry on.";

    // A link the system could not open (GEL-270): the address goes to the
    // clipboard instead.
    open_browser_failed = "Der Browser ließ sich nicht öffnen." | "The browser couldn’t be opened.";
    open_mail_failed = "Das Mailprogramm ließ sich nicht öffnen."
        | "The mail program couldn’t be opened.";
    open_address_copied = "Die Adresse ist in der Zwischenablage." | "The address is on the clipboard.";
    /// The description of an entry that opens the browser.
    opens_in_browser = "Öffnet im Browser" | "Opens in the browser";

    // The tray (native only).
    tray_unread = "Gelabber: ungelesene Nachrichten" | "Gelabber: unread messages";
    tray_open = "Gelabber öffnen" | "Open Gelabber";
    tray_quit = "Beenden" | "Quit";
    /// The call in the tray (GEL-245): the tooltip's state, the menu's entries.
    tray_in_call = "Im Anruf" | "In a call";
    tray_leave = "Anruf verlassen" | "Leave call";
    tray_cannot_speak = "Du kannst hier nicht sprechen" | "You can’t speak here";

    // Files (native only).
    file_save_no_name = "Datei nicht gespeichert. Der Dateiname fehlt."
        | "File not saved. The file name is missing.";
    file_no_downloads = "Kein Ordner für Downloads gefunden." | "No folder for downloads found.";
    file_path_label = "Dateipfad" | "File path";
    file_path_placeholder_windows = "C:\\Users\\…\\bild.png" | "C:\\Users\\…\\picture.png";
    file_path_placeholder = "/home/…/bild.png" | "/home/…/picture.png";
    file_open = "Öffnen" | "Open";
    file_cannot_open = "Diese Datei lässt sich nicht öffnen." | "This file can’t be opened.";
    /// Why the window's own file picker opened (GEL-267), per system.
    file_no_dialog_linux = "Kein Dateidialog des Systems gefunden (xdg-desktop-portal, zenity oder kdialog)."
        | "No file dialog of the system found (xdg-desktop-portal, zenity or kdialog).";
    file_no_dialog_windows = "Der Dateidialog von Windows ließ sich nicht öffnen."
        | "The Windows file dialog couldn’t be opened.";
    file_no_dialog_macos = "Der Dateidialog von macOS (osascript) ließ sich nicht öffnen."
        | "The macOS file dialog (osascript) couldn’t be opened.";
    /// To the folder above.
    file_up = "Hoch" | "Up";
    file_folder_empty = "Dieser Ordner ist leer." | "This folder is empty.";
    file_folder_unreadable = "Dieser Ordner lässt sich nicht lesen." | "This folder can’t be read.";
    /// A saved file's toast: its folder in the file manager (GEL-267).
    file_show_folder = "Ordner öffnen" | "Open folder";

    // System notifications (web chat `notify.*`, `toast.*`).
    notify_open = "Öffnen" | "Open";
    notify_new_message = "Neue Nachricht" | "New message";
    notify_file = "Datei" | "File";
    notify_direct_message = "Direktnachricht" | "Direct message";
    notify_channel = "Kanal" | "Channel";
    notify_someone = "Jemand" | "Someone";

    // Push-to-talk through the desktop portal (native only).
    ptt_cancelled = "Abgebrochen." | "Cancelled.";
    ptt_no_portal = "Der Desktop bietet keine globalen Tasten an (GlobalShortcuts-Portal fehlt)."
        | "The desktop offers no global keys (the GlobalShortcuts portal is missing).";
    ptt_no_session = "Das Portal nennt keine Sitzung." | "The portal names no session.";

    // A second start while the first does not answer (native only).
    instance_not_responding = "Gelabber läuft schon, reagiert aber nicht. Beende Gelabber im Task-Manager und starte es dann noch einmal."
        | "Gelabber is already running but not responding. End Gelabber in Task Manager and then start it again.";

    // A theme's contrast problems (web themes `issue.*`).
    theme_issue_text = "Text ist auf mindestens einer Fläche schwer lesbar."
        | "Text is hard to read on at least one surface.";
    theme_issue_muted = "Sekundärtext braucht mehr Kontrast." | "Secondary text needs more contrast.";
    theme_issue_sidebar_text = "Text in den Seitenleisten ist schwer lesbar."
        | "Text in the sidebars is hard to read.";
    theme_issue_sidebar_muted = "Sekundärtext in den Seitenleisten braucht mehr Kontrast."
        | "Secondary text in the sidebars needs more contrast.";
    theme_issue_accent_ink = "Schrift auf der Akzentfarbe ist schwer lesbar."
        | "Text on the accent colour is hard to read.";
    theme_issue_accent_text = "Links in der Akzentfarbe heben sich zu wenig ab."
        | "Links in the accent colour don’t stand out enough.";
    theme_issue_border = "Rahmen von Eingabefeldern heben sich zu wenig ab."
        | "Input field borders don’t stand out enough.";
}

/// The file manager did not start for `folder`.
pub fn open_folder_failed(folder: &str) -> String {
    match get() {
        Locale::De => format!("Der Ordner ließ sich nicht öffnen: {folder}"),
        Locale::En => format!("The folder couldn’t be opened: {folder}"),
    }
}

/// Nothing on this system opened the file at `path` (GEL-267).
pub fn open_file_failed(path: &str) -> String {
    match get() {
        Locale::De => format!("Die Datei ließ sich nicht öffnen: {path}"),
        Locale::En => format!("The file couldn’t be opened: {path}"),
    }
}

/// `submit.cooldown`: a form's submit button while a rate limit lasts.
pub fn submit_cooldown(seconds: u64) -> String {
    match get() {
        Locale::De => format!("Erneut versuchen in {seconds} s"),
        Locale::En => format!("Try again in {seconds} s"),
    }
}

/// `recovery.retryIn`.
pub fn recovery_retry_in(seconds: u64) -> String {
    match get() {
        Locale::De => format!("Neuer Versuch in {seconds} s"),
        Locale::En => format!("Trying again in {seconds} s"),
    }
}

/// Where the account of the first start lives.
pub fn setup_welcome_lead(host: &str) -> String {
    match get() {
        Locale::De => format!("Dein Konto liegt auf {host}."),
        Locale::En => format!("Your account is on {host}."),
    }
}

/// The question before a `gelabber://` link switches to its instance.
pub fn link_switch_title(host: &str) -> String {
    match get() {
        Locale::De => format!("Zu {host} wechseln?"),
        Locale::En => format!("Switch to {host}?"),
    }
}

/// The setup's error for a host name that does not resolve.
pub fn setup_error_not_found(host: &str) -> String {
    match get() {
        Locale::De => format!("{host} gibt es nicht. Ist die Adresse richtig geschrieben?"),
        Locale::En => format!("{host} doesn’t exist. Is the address spelt correctly?"),
    }
}

/// The setup's error for a redirect to another origin.
pub fn setup_error_redirect(to: &str) -> String {
    match get() {
        Locale::De => {
            format!("Die Adresse leitet auf {to} weiter. Nimm sie nur, wenn du ihr vertraust.")
        }
        Locale::En => format!("The address redirects to {to}. Only use it if you trust it."),
    }
}

/// The button that takes over the address a redirect named.
pub fn setup_use_address(to: &str) -> String {
    match get() {
        Locale::De => format!("{to} verwenden"),
        Locale::En => format!("Use {to}"),
    }
}

/// The page while the stored instance does not answer at start.
pub fn setup_cannot_reach(host: &str) -> String {
    match get() {
        Locale::De => format!("{host} ist nicht erreichbar"),
        Locale::En => format!("Can’t reach {host}"),
    }
}

/// What the system said about a failure, on a muted line under the
/// sentence people read: a setup check, an update check or download.
pub fn details(detail: &str) -> String {
    match get() {
        Locale::De => format!("Details: {detail}"),
        Locale::En => format!("Details: {detail}"),
    }
}

/// The way back to the server in use, after it did not answer.
pub fn setup_reconnect_to(host: &str) -> String {
    match get() {
        Locale::De => format!("Erneut verbinden mit {host}"),
        Locale::En => format!("Reconnect to {host}"),
    }
}

/// The way back to the server in use.
pub fn setup_back_to(host: &str) -> String {
    match get() {
        Locale::De => format!("Zurück zu {host}"),
        Locale::En => format!("Back to {host}"),
    }
}

/// The start of the updates' status line.
pub fn update_line_installed(current: &str) -> String {
    match get() {
        Locale::De => format!("Installiert: {current}."),
        Locale::En => format!("Installed: {current}."),
    }
}

/// The status line's update found, after its start.
pub fn update_line_available(available: &str) -> String {
    match get() {
        Locale::De => format!(" Verfügbar: {available}."),
        Locale::En => format!(" Available: {available}."),
    }
}

/// The status line's failed check, at its end.
pub fn update_line_error(error: &str) -> String {
    match get() {
        Locale::De => format!(" Letzte Suche: {error}"),
        Locale::En => format!(" Last check: {error}"),
    }
}

/// The entry at the account once an update is loaded.
pub fn update_restart(version: &str) -> String {
    match get() {
        Locale::De => format!("Neu starten für {version}"),
        Locale::En => format!("Restart for {version}"),
    }
}

/// The entry at the account that opens a new version's release page.
pub fn update_get(version: &str) -> String {
    match get() {
        Locale::De => format!("Version {version} laden"),
        Locale::En => format!("Get version {version}"),
    }
}

/// The notices a small window leaves out: "2 weitere".
pub fn notices_more(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} weitere"),
            format!("{count} weitere"),
        ),
        Locale::En => format!("{count} more"),
    }
}

/// The notice after an update to `version` (GEL-286).
pub fn whats_new_notice(version: &str) -> String {
    match get() {
        Locale::De => format!("Neu in Gelabber {version}"),
        Locale::En => format!("New in Gelabber {version}"),
    }
}

/// The notice where the app installs the update by restarting.
pub fn update_offer_restart(version: &str) -> String {
    match get() {
        Locale::De => format!("Gelabber {version} ist da. Zum Installieren startet die App neu."),
        Locale::En => format!("Gelabber {version} is here. The app restarts to install it."),
    }
}

/// The notice where the update is downloaded from the release page.
pub fn update_offer_download(version: &str) -> String {
    match get() {
        Locale::De => format!("Gelabber {version} ist da."),
        Locale::En => format!("Gelabber {version} is here."),
    }
}

/// The notice where pacman updates the app.
pub fn update_offer_package_manager(version: &str, package: &str) -> String {
    match get() {
        Locale::De => {
            format!("Gelabber {version} ist da. Updates kommen über pacman (Paket {package}).")
        }
        Locale::En => {
            format!("Gelabber {version} is here. Updates come through pacman (package {package}).")
        }
    }
}

/// The notice where the software centre updates the app (the Flatpak).
pub fn update_offer_software_centre(version: &str) -> String {
    match get() {
        Locale::De => {
            format!("Gelabber {version} ist da. Updates kommen über die Softwareverwaltung.")
        }
        Locale::En => {
            format!("Gelabber {version} is here. Updates come through your software centre.")
        }
    }
}

/// The notice while the update downloads; `percent` is " 42 %" or empty.
pub fn update_downloading(percent: &str) -> String {
    match get() {
        Locale::De => format!("Update wird geladen …{percent}"),
        Locale::En => format!("Downloading the update…{percent}"),
    }
}

/// The update's signature names no version; a detail behind Details.
pub fn update_signed_without_version() -> &'static str {
    match get() {
        Locale::De => "ohne Version signiert",
        Locale::En => "signed without a version",
    }
}

/// The update's signature names another version than the one offered; a
/// detail behind Details.
pub fn update_signed_for(signed: &str, version: &str) -> String {
    match get() {
        Locale::De => format!("signiert für {signed}, nicht {version}"),
        Locale::En => format!("signed for {signed}, not {version}"),
    }
}

/// The tray's tooltip with `count` new messages (`shell_unread`).
pub fn tray_new_messages(count: u64) -> String {
    match get() {
        Locale::De => format!(
            "Gelabber: {count} {}",
            plural(count, "neue Nachricht", "neue Nachrichten")
        ),
        Locale::En => format!(
            "Gelabber: {count} {}",
            plural(count, "new message", "new messages")
        ),
    }
}

/// A file not saved, and why.
pub fn file_not_saved(reason: &str) -> String {
    match get() {
        Locale::De => format!("Datei nicht gespeichert. {reason}"),
        Locale::En => format!("File not saved. {reason}"),
    }
}

/// A file saved, and where.
pub fn file_saved_to(path: &str) -> String {
    match get() {
        Locale::De => format!("Gespeichert unter {path}."),
        Locale::En => format!("Saved to {path}."),
    }
}

/// `notify.newMessageFrom`: the title when message content is hidden.
pub fn notify_new_message_from(author: &str) -> String {
    match get() {
        Locale::De => format!("Neue Nachricht von {author}"),
        Locale::En => format!("New message from {author}"),
    }
}

/// `notify.newMessagesFrom`: that title once the notification stands for
/// several messages.
pub fn notify_new_messages_from(author: &str) -> String {
    match get() {
        Locale::De => format!("Neue Nachrichten von {author}"),
        Locale::En => format!("New messages from {author}"),
    }
}

/// `notify.newMessageIn`: the title behind a content notice the reader has
/// not confirmed (GEL-264).
pub fn notify_new_message_in(place: &str) -> String {
    match get() {
        Locale::De => format!("Neue Nachricht in {place}"),
        Locale::En => format!("New message in {place}"),
    }
}

/// `notify.newMessagesIn`: that title once the notification stands for
/// several messages.
pub fn notify_new_messages_in(place: &str) -> String {
    match get() {
        Locale::De => format!("Neue Nachrichten in {place}"),
        Locale::En => format!("New messages in {place}"),
    }
}

/// `notify.newCount`: what a notification that replaced older ones of its
/// conversation ends with (GEL-514).
pub fn notify_new_count(count: u32) -> String {
    match get() {
        Locale::De => format!("{count} neue Nachrichten"),
        Locale::En => format!("{count} new messages"),
    }
}

/// `notify.mentionedTitle`: a mention's title, the person only; the place
/// is the first line of the text (GEL-514).
pub fn notify_mentioned_title(author: &str) -> String {
    match get() {
        Locale::De => format!("{author} hat dich erwähnt"),
        Locale::En => format!("{author} mentioned you"),
    }
}

/// `notify.byAuthor`: the text under a channel's place once its notification
/// stands for several messages (GEL-514).
pub fn notify_by_author(author: &str, preview: &str) -> String {
    format!("{author}: {preview}")
}

/// The portal refused a request.
pub fn ptt_portal_refuses(method: &str, code: impl std::fmt::Display) -> String {
    match get() {
        Locale::De => format!("Das Portal lehnt ab ({method}, {code})."),
        Locale::En => format!("The portal refuses ({method}, {code})."),
    }
}
