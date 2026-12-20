//! The call engine's own messages (desktop/call): why a call failed or
//! ended, and the notices it raises while running. The wording follows
//! the web's voice catalog (error.*, video.*, mic.*) where the texts are
//! the same; the rest is the desktop app's own.

use crate::{Locale, get};

crate::strings! {
    // A media error code of the voice server (voice error.*).
    error_update = "Bitte Gelabber aktualisieren und den Sprachkanal erneut betreten."
        | "Please update Gelabber and join the voice channel again.";
    error_unauthorized = "Der Sprachserver hat die Verbindung nicht zugelassen."
        | "The voice server refused the connection.";
    error_gone = "Der Sprachserver ist gerade nicht erreichbar."
        | "The voice server can’t be reached right now.";
    error_unavailable = "Kein freier Sprachplatz." | "No free voice seat.";
    error_room_full = "Dieser Sprachkanal ist voll." | "This voice channel is full.";
    error_too_many_devices = "Du bist auf zu vielen Geräten in Anrufen."
        | "You are in calls on too many devices.";
    error_forbidden = "Dafür fehlt dir die Berechtigung."
        | "You don’t have permission for that.";
    error_stream_failed = "Der Stream konnte nicht verbunden werden. Der Sprachkanal bleibt aktiv."
        | "The stream could not be connected. The voice channel stays active.";
    error_reconnect_failed = "Die Sprachverbindung konnte nicht wiederhergestellt werden. Bitte erneut beitreten."
        | "The voice connection could not be restored. Please join again.";
    // Why a call lost its media for good (GEL-237).
    error_server_down = "Der Sprachserver antwortet nicht. Bitte später noch einmal versuchen."
        | "The voice server isn’t responding. Please try again later.";
    error_network_blocked = "Die Verbindung wird wahrscheinlich auf deiner Seite blockiert. Prüfe Firewall und VPN und ob UDP erlaubt ist."
        | "The connection is probably blocked on your side. Check your firewall and VPN, and whether UDP is allowed.";
    error_seat_conflict = "Gelabber und der Sprachserver sind sich über deinen Sprachplatz uneinig. Bitte erneut beitreten und dem Betreiber Bescheid geben, wenn das wieder passiert."
        | "Gelabber and the voice server disagree about your voice seat. Please join again, and tell the operator if it happens again.";

    // Live and the camera.
    live_not_allowed = "In diesem Server darfst du nicht live gehen."
        | "You can’t go live on this server.";
    camera_unavailable = "Die Kamera ist nicht verfügbar." | "The camera isn’t available.";
    camera_background_slow = "Dieses Gerät ist zu langsam für den Hintergrund der Kamera."
        | "This device is too slow for the camera background.";
    camera_background_failed = "Der Hintergrund der Kamera funktioniert hier gerade nicht."
        | "The camera background isn’t working here right now.";
    live_rejoin_needed = "Dein Recht, live zu gehen, gilt erst nach einem neuen Beitritt."
        | "Your permission to go live applies once you rejoin.";
    live_rejoin_failed = "Der Sprachkanal ließ sich nicht neu betreten. Gelabber versucht es weiter."
        | "Could not rejoin the voice channel. Gelabber keeps trying.";
    screen_failed = "Die Bildschirmaufnahme konnte nicht gestartet werden."
        | "Screen capture could not be started.";
    source_switch_failed = "Die Quelle konnte nicht gewechselt werden. Dein Live läuft mit der bisherigen weiter."
        | "The source could not be switched. Your Live continues with the previous one.";

    // The microphone.
    mic_not_found = "Kein Mikrofon gefunden, du hörst nur zu."
        | "No microphone found, you’re only listening.";
    mic_denied = "Mikrofonzugriff nicht erlaubt, du hörst nur zu."
        | "Microphone access not allowed, you’re only listening.";
    mic_listen_only = "Mikrofon konnte nicht aktiviert werden; du hörst weiter zu"
        | "Microphone could not be turned on; you can still listen";
    mic_switch_failed = "Mikrofonwechsel fehlgeschlagen; bisheriges Mikrofon bleibt aktiv"
        | "Couldn’t switch microphone; the previous one stays on";
    mic_test_failed = "Mikrofontest konnte nicht starten. Prüfe das Eingabegerät in den Systemeinstellungen."
        | "The microphone test couldn’t start. Check the input device in your system settings.";
    mic_test_stalled = "Das Mikrofon liefert keine Daten. Prüfe das Eingabegerät und starte den Test erneut."
        | "The microphone is sending no data. Check the input device and start the test again.";
    mic_test_no_levels = "Mikrofonpegel nicht verfügbar." | "Microphone level unavailable.";

    // The media core.
    no_media_core = "Anrufe brauchen den Medienkern der Desktop-App, der in diesem Build fehlt."
        | "Calls need the desktop app’s media core, which this build doesn’t have.";
    // Joining without a sound server or card (GEL-505): the call is refused.
    no_audio_device = "Kein Audiogerät konnte geöffnet werden. Schließe Kopfhörer oder Lautsprecher an oder prüfe die Audioeinstellungen deines Systems, dann tritt erneut bei."
        | "No audio device could be opened. Connect headphones or speakers or check your system’s sound settings, then join again.";
}

/// "Der Medienkern konnte nicht starten ({reason})."
pub fn engine_failed(reason: &str) -> String {
    match get() {
        Locale::De => format!("Der Medienkern konnte nicht starten ({reason})."),
        Locale::En => format!("The media core couldn’t start ({reason})."),
    }
}

/// "Die Bildschirmaufnahme konnte nicht gestartet werden ({reason})."
pub fn screen_failed_because(reason: &str) -> String {
    match get() {
        Locale::De => {
            format!("Die Bildschirmaufnahme konnte nicht gestartet werden ({reason}).")
        }
        Locale::En => format!("Screen capture could not be started ({reason})."),
    }
}
