//! What finds the settings in the quick switcher (GEL-200) besides their
//! names (web/src/i18n/catalogs/settingsSearch.ts): per area or section its
//! keywords, separated by commas. Both languages always count, so each
//! lists only its own words. "App" has the desktop app's own.

use crate::{Locale, get};

crate::strings! {
    profile = "Profilbild, Avatar, Anzeigename, Banner, Über mich, Status, Server-Tag, Profilkarte"
        | "Profile picture, avatar, display name, banner, about me, bio, status, server tag, profile card";
    security = "Konto, Anmeldung, E-Mail, Uploads, Speicherplatz, Datenexport"
        | "Account, sign-in, login, email, uploads, storage, data export";
    security_password = "Kennwort, Passwort ändern"
        | "Change password";
    security_passkeys = "Fingerabdruck, Sicherheitsschlüssel"
        | "Fingerprint, security key";
    security_two_factor = "Zwei-Faktor, 2FA, Zweistufige Anmeldung, Wiederherstellungscodes"
        | "Two-factor, 2FA, two-step sign-in, recovery codes";
    security_devices = "Sitzungen, Abmelden"
        | "Sessions, sign out, log out";
    security_delete_account = "Löschen"
        | "Remove account";
    feedback = "Rückmeldung, Fehler melden, Idee"
        | "Report a bug, idea";
    blocked = "Blockieren, Blockliste"
        | "Block list";
    appearance = "Aussehen, Design"
        | "Look, design";
    appearance_language = "Deutsch, Englisch, Zeitformat, Uhrzeit, 12 Stunden, 24 Stunden, AM, PM"
        | "German, English, time format, clock, 12-hour, 24-hour, am, pm";
    appearance_color_scheme = "Theme, Design, Hell, Dunkel, Heller Modus, Dunkler Modus"
        | "Theme, light, dark, light mode, dark mode, color scheme";
    appearance_view = "Textgröße, Schriftgröße, Zoom, Kompakt, Animationen, Weniger Bewegung, App-Symbol, Logo"
        | "Text size, font size, zoom, compact, animations, reduced motion, app icon, logo";
    appearance_messages = "GIFs, Automatisch abspielen, Link-Vorschau, Reaktionen ausblenden"
        | "GIFs, autoplay, link previews, hide reactions";
    chat = "Nachrichten schreiben, Smileys, Emoticons, Tippanzeige, Spoiler"
        | "Writing messages, smileys, emoticons, typing indicator, spoilers";
    themes = "Farben, Farbpaletten, Design"
        | "Colours, colors, palettes";
    audio = "Ton, Lautstärke, Headset, Kopfhörer"
        | "Sound, volume, headset, headphones";
    audio_input = "Eingabe, Mikro, Headset, Verstärkung, Empfindlichkeit, Rauschfilter, Rauschunterdrückung"
        | "Input, mic, headset, gain, sensitivity, noise filter, noise suppression";
    audio_push_to_talk = "PTT, Sprechtaste, Sprachaktivierung"
        | "PTT, voice activity";
    audio_output = "Lautsprecher, Kopfhörer, Headset, Lautstärke, Signaltöne, Live-Ton, Andere Programme leiser"
        | "Speakers, headphones, headset, volume, call sounds, turn other programs down";
    audio_voice_processing = "Echounterdrückung, Rauschunterdrückung, Automatische Verstärkung, Systemton, System-Tonverarbeitung"
        | "Echo cancellation, noise suppression, automatic gain, system sound, system audio processing";
    audio_diagnostics = "Fehlersuche, Verbindung"
        | "Troubleshooting, connection";
    video = "Bildqualität, Webcam, Bitrate, Upload"
        | "Picture quality, webcam, bitrate, upload";
    video_camera = "Webcam, Hintergrund, Unschärfe"
        | "Webcam, background, blur";
    video_live = "Bildschirm teilen, Übertragung, Stream, Bildqualität"
        | "Screen share, share screen, stream, picture quality";
    shortcuts = "Tastenkombinationen, Tastatur, Hotkeys, Push-to-Talk, Taste"
        | "Keyboard, hotkeys, keybinds, push to talk, keys";
    notifications = "Mitteilungen, Push, Hinweise"
        | "Alerts, push";
    notifications_messages = "Popup, Nachrichtenton, Push"
        | "Pop-up, popup, message sound, push";
    notifications_reactions = "Emoji"
        | "Emoji";
    notifications_live = "Live-Hinweise, Stream"
        | "Live notices, stream";
    notifications_servers = "Stummschalten, Erwähnungen"
        | "Mute, mentions";
    notifications_lock_screen = "Inhalt verbergen, Vorschau"
        | "Hide content, preview";
    privacy = "Privatsphäre, Sichtbarkeit"
        | "Visibility";
    privacy_requests = "Nachrichtenanfragen, Freundschaftsanfragen, Profilkarte"
        | "Message requests, friend requests, profile card";
    privacy_trusted_domains = "Links, Webseiten"
        | "Links, websites";
    advanced = "Konto-ID, Support"
        | "Account ID, support";
    app = "Updates, Aktualisieren, Autostart, Systemstart, Fenster, Tray, Infobereich, Protokoll"
        | "Updates, autostart, launch at login, start-up, window, tray, log";
    about = "Version, Was ist neu, Versionshinweise, Impressum, Lizenzen"
        | "Version, what's new, release notes, legal, imprint, licences";
}

/// Where a section is.
pub fn detail(area: &str) -> String {
    match get() {
        Locale::De => format!("Einstellungen › {area}"),
        Locale::En => format!("Settings › {area}"),
    }
}
