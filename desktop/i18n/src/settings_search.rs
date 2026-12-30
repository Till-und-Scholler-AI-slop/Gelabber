//! What finds the settings in the quick switcher (GEL-200) besides their
//! names, and in the search over the settings: per page or setting its
//! keywords, separated by commas. Both languages always count, so each
//! lists only its own words.

use crate::{Locale, get};

crate::strings! {
    profile = "Profilkarte, Konto" | "Profile card, account";
    security = "Konto, Login, Kennwort" | "Account, login";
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
    appearance = "Aussehen, Design" | "Look, design";
    appearance_language = "Deutsch, Englisch" | "German, English";
    appearance_color_scheme = "Theme, Design, Hell, Dunkel, Heller Modus, Dunkler Modus"
        | "Theme, light, dark, light mode, dark mode, color scheme";
    themes = "Farben, Farbpaletten, Design"
        | "Colours, colors, palettes";
    media = "Audio, Video, Headset, Kamera" | "Audio, video, headset, camera";
    diagnostics = "Fehlersuche, Verbindung, Statistik" | "Troubleshooting, connection, statistics";
    profile_picture = "Profilbild, Avatar, Foto" | "Avatar, photo";
    profile_name = "Anzeigename" | "Display name";
    profile_status = "Status, Emoji" | "Status, emoji";
    profile_bio = "Beschreibung, Bio" | "Bio, description";
    profile_username = "Nutzername, Handle, @" | "Handle, @";
    profile_look = "Farben, Rahmen, Effekt" | "Colours, colors, frame, effect";
    security_email = "E-Mail-Adresse, Mail" | "Email address, mail";
    security_uploads = "Speicherplatz, Kontingent" | "Storage, quota";
    security_export = "Datenexport, Download, Archiv" | "Data export, download, archive";
    security_deactivate = "Pausieren, Stilllegen" | "Pause, disable";
    devices_approve = "Code, Anmelden, QR" | "Code, sign in, QR";
    notifications_sound = "Nachrichtenton, Benachrichtigungston"
        | "Message sound, notification sound";
    notifications_popup = "Pop-up, Einblendung" | "Popup, toast";
    notifications_unread = "Ungelesen, Badge, Zähler" | "Unread, badge, counter";
    audio_sensitivity = "Schwelle, Sprachaktivierung"
        | "Threshold, voice activity";
    audio_noise_filter = "Rauschen, Rauschunterdrückung, RNNoise, DeepFilterNet"
        | "Noise, Noise suppression, RNNoise, DeepFilterNet";
    audio_volume = "Laut, Leise" | "Loud, quiet";
    audio_programs = "Ducking, Spiele, Musik leiser" | "Ducking, games, music";
    audio_call_sounds = "Töne, Beitritt, Klänge" | "Sounds, join sound";
    video_background = "Unschärfe, Weichzeichnen" | "Blur";
    video_quality = "Auflösung, Bildrate, fps" | "Resolution, frame rate, fps";
    video_keep_sharp = "Text scharf halten, Ruckeln" | "Keep text sharp, stutter";
    video_economy = "Datensparmodus, Mobilfunk" | "Data saver, mobile data";
    video_limit = "Bitrate, Bandbreite, Upload" | "Bitrate, bandwidth, upload";
    video_codec = "AV1, H.264, VP9" | "AV1, H.264, VP9";
    media_troubleshooting = "Problem, Ruckeln, Ton geht nicht, Kein Bild"
        | "Problem, stutter, no sound, no picture";
    media_simple_filters = "WebRTC, Rauschfilter" | "WebRTC, noise filter";
    media_reset = "Standard, Werkseinstellung" | "Defaults";
    appearance_text_size = "Schriftgröße, Zoom, Skalierung" | "Font size, zoom, scale";
    appearance_message_display = "Kompakt, Gemütlich" | "Compact, cozy";
    appearance_density = "Dichte, Kompakt" | "Density, compact";
    appearance_motion = "Animationen, Bewegung reduzieren" | "Animations, reduce motion";
    appearance_app_icon = "Logo, Symbol" | "Logo, icon";
    appearance_gifs = "Automatisch abspielen, Autoplay" | "Autoplay";
    chat_emoticons = "Smileys, Emoji" | "Smileys, emoji";
    app_updates = "Aktualisieren, Version" | "Update, version";
    app_autostart = "Systemstart, Hochfahren" | "Launch at login, start-up";
    app_tray = "Infobereich, Tray, Schließen" | "Notification area, tray, close";
    app_time_format = "Uhrzeit, 12 Stunden, 24 Stunden, AM, PM" | "Clock, 12-hour, 24-hour, am, pm";
    app_support = "Konto-ID, Version, System" | "Account ID, version, system";
    app_software_render = "Grafikkarte, GPU, Schwarz, Flackern"
        | "Graphics card, GPU, black, flicker";
    app_log = "Protokoll, Logdatei" | "Log file";
    audio_input = "Eingabe, Mikro, Headset, Verstärkung" | "Input, mic, headset, gain";
    audio_push_to_talk = "PTT, Sprechtaste, Sprachaktivierung"
        | "PTT, voice activity";
    audio_output = "Lautsprecher, Kopfhörer, Headset" | "Speakers, headphones, headset";
    audio_voice_processing = "Echounterdrückung, Rauschunterdrückung, Automatische Verstärkung, Systemton, System-Tonverarbeitung"
        | "Echo cancellation, noise suppression, automatic gain, system sound, system audio processing";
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
    privacy = "Datenschutz, Sichtbarkeit" | "Visibility";
    privacy_trusted_domains = "Links, Webseiten"
        | "Links, websites";
    app = "Fenster, Hilfe, Info" | "Window, help, about";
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
