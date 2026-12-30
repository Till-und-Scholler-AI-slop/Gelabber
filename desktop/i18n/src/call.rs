//! The call engine's own messages (desktop/call): why a call failed or
//! ended, and the notices it raises while running. The wording follows
//! the web's voice catalog (error.*, video.*, mic.*) where the texts are
//! the same; the rest is the desktop app's own.

use crate::{Locale, get};

crate::strings! {
    // A media error code of the voice server (voice error.*).
    error_update = "Aktualisiere Gelabber und tritt wieder bei."
        | "Update Gelabber and join again.";
    error_unauthorized = "Der Sprachserver hat dich nicht verbunden. Tritt noch einmal bei."
        | "The voice server did not connect you. Join again.";
    error_gone = "Der Sprachserver antwortet nicht."
        | "The voice server does not answer.";
    error_unavailable = "Kein freier Sprachplatz." | "No free voice seat.";
    error_room_full = "Dieser Sprachkanal ist voll." | "This voice channel is full.";
    error_too_many_devices = "Du bist auf zu vielen Geräten in Anrufen."
        | "You are in calls on too many devices.";
    error_forbidden = "Dafür fehlt dir die Berechtigung."
        | "You don’t have permission for that.";
    error_stream_failed = "Live nicht verbunden. Der Anruf läuft weiter."
        | "Live not connected. The call goes on.";
    error_reconnect_failed = "Verbindung verloren. Tritt noch einmal bei."
        | "Connection lost. Join again.";
    // Why a call lost its media for good (GEL-237).
    error_server_down = "Der Sprachserver antwortet nicht. Versuche es später."
        | "The voice server does not answer. Try again later.";
    error_network_blocked = "Verbindung blockiert. Prüfe Firewall und VPN."
        | "Connection blocked. Check your firewall and VPN.";
    error_seat_conflict = "Verbindung getrennt. Tritt noch einmal bei."
        | "Disconnected. Join again.";

    // Live and the camera.
    live_not_allowed = "In diesem Server darfst du nicht live gehen."
        | "You can’t go live on this server.";
    camera_unavailable = "Die Kamera ist nicht verfügbar." | "The camera isn’t available.";
    camera_background_slow = "Dein Gerät ist zu langsam für den Hintergrund."
        | "Your device is too slow for the background.";
    camera_background_failed = "Der Hintergrund geht gerade nicht."
        | "The background isn’t working right now.";
    live_rejoin_needed = "Tritt neu bei, um live zu gehen."
        | "Rejoin to go live.";
    live_rejoin_failed = "Beitritt fehlgeschlagen. Gelabber versucht es weiter."
        | "Joining failed. Gelabber keeps trying.";
    screen_failed = "Bildschirmaufnahme nicht gestartet."
        | "Screen capture not started.";
    source_switch_failed = "Quelle nicht gewechselt. Dein Live läuft weiter."
        | "Source not switched. Your Live goes on.";

    // The microphone.
    mic_not_found = "Kein Mikrofon gefunden, du hörst nur zu."
        | "No microphone found, you’re only listening.";
    mic_denied = "Mikrofon nicht erlaubt, du hörst nur zu."
        | "Microphone not allowed, you are only listening.";
    mic_listen_only = "Mikrofon geht nicht, du hörst nur zu."
        | "Microphone not working, you are only listening.";
    mic_switch_failed = "Mikrofon nicht gewechselt."
        | "Microphone not switched.";
    mic_test_failed = "Mikrofontest nicht gestartet. Prüfe dein Mikrofon."
        | "Microphone test not started. Check your microphone.";
    mic_test_stalled = "Dein Mikrofon ist still. Prüfe es."
        | "Your microphone is silent. Check it.";
    mic_test_no_levels = "Mikrofonpegel nicht verfügbar." | "Microphone level unavailable.";

    // The media core.
    no_media_core = "Anrufe gehen in dieser Version nicht."
        | "Calls don’t work in this version.";
    // Joining without a sound server or card (GEL-505): the call is refused.
    no_audio_device = "Kein Audiogerät gefunden. Schließ eins an und tritt noch einmal bei."
        | "No audio device found. Connect one and join again.";
}

/// "Anruf nicht gestartet ({reason})."
pub fn engine_failed(reason: &str) -> String {
    match get() {
        Locale::De => format!("Anruf nicht gestartet ({reason})."),
        Locale::En => format!("Call not started ({reason})."),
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
