//! Audio & video settings (web/src/i18n/catalogs/voiceSettings.ts): the
//! settings page, the quick call settings, push to talk and the
//! microphone test. The desktop app's own texts follow the web's entries.

use crate::{Locale, get};

crate::strings! {
    /// The section at the end of Settings → Audio (#570).
    diagnostics_title = "Diagnose"
        | "Diagnostics";
    input_microphone = "Mikrofon"
        | "Microphone";
    input_test_microphone = "Mikrofon testen"
        | "Test microphone";
    input_gain = "Mikrofonverstärkung"
        | "Microphone gain";
    output_speaker = "Lautsprecher"
        | "Speaker";
    output_calls = "Anrufe"
        | "Calls";
    output_live_sound = "Live-Ton"
        | "Live audio";
    output_mute_live_sound = "Live-Ton stummschalten"
        | "Mute Live audio";
    call_sounds_presence = "Kommen und Gehen" | "Joining and leaving";
    call_sounds_join_self = "Du trittst bei" | "You join";
    call_sounds_join_other = "Jemand tritt bei" | "Someone joins";
    call_sounds_leave_self = "Du gehst" | "You leave";
    call_sounds_leave_other = "Jemand geht" | "Someone leaves";
    call_sounds_controls = "Eigene Schalter" | "Your own controls";
    call_sounds_mute_self = "Stumm" | "Muted";
    call_sounds_unmute_self = "Nicht mehr stumm" | "Unmuted";
    call_sounds_deafen = "Taub" | "Deafened";
    call_sounds_undeafen = "Nicht mehr taub" | "Undeafened";
    call_sounds_camera_on = "Kamera an" | "Camera on";
    call_sounds_camera_off = "Kamera aus" | "Camera off";
    call_sounds_other_mute = "Andere schalten stumm" | "Others mute";
    call_sounds_mute_other = "Jemand ist stumm" | "Someone is muted";
    call_sounds_unmute_other = "Jemand ist nicht mehr stumm" | "Someone is unmuted";
    call_sounds_live = "Live" | "Live";
    call_sounds_live_start = "Live beginnt" | "Live starts";
    call_sounds_live_end = "Live endet" | "Live ends";
    call_sounds_viewers = "Zuschauer" | "Viewers";
    call_sounds_viewer_join = "Jemand schaut dir zu" | "Someone watches you";
    call_sounds_viewer_leave = "Jemand schaut nicht mehr zu" | "Someone stops watching";
    call_sounds_ptt = "Push-to-Talk" | "Push to talk";
    call_sounds_ptt_on = "Taste gedrückt" | "Key pressed";
    call_sounds_ptt_off = "Taste losgelassen" | "Key released";
    camera_title = "Kamera"
        | "Camera";
    ptt_mode_label = "Sprachübertragung"
        | "Voice transmission";
    ptt_activity = "Sprachaktivierung"
        | "Voice activity";
    ptt_ptt = "Push-to-Talk"
        | "Push to talk";
    ptt_ptt_hint = "Das Mikrofon sendet nur, solange du die Taste hältst."
        | "Your microphone sends only while you hold the key.";
    ptt_key = "Taste"
        | "Key";
    ptt_recording = "Taste oder Maustaste drücken … (Esc bricht ab)"
        | "Press a key or mouse button… (Esc cancels)";
    ptt_set_key = "Taste festlegen"
        | "Set key";
    ptt_no_key_hint = "Ohne Taste bleibt dein Mikrofon in Anrufen stumm."
        | "Without a key, your microphone stays muted in calls.";
    ptt_key_hint = "Im Browser wirkt die Taste nur, solange Gelabber im Vordergrund ist. Die Desktop-App hört sie auch im Hintergrund."
        | "In the browser, the key only works while Gelabber is in the foreground. The desktop app hears it in the background too.";
    ptt_release_delay = "Nachlaufzeit"
        | "Release delay";
    ptt_release_delay_hint = "So lange sendet das Mikrofon nach dem Loslassen weiter."
        | "How long your microphone keeps sending after you let go.";
    mic_test_title = "Mikrofon testen"
        | "Test microphone";
    mic_test_intro = "Prüfe dein Mikrofon und vergleiche die Rauschfilter."
        | "Check your microphone and compare the noise filters.";
    mic_test_stopped = "Test beendet. Mikrofon und Aufnahmen wurden freigegeben."
        | "Test ended. Microphone and recordings have been released.";
    mic_test_local = "Der Test läuft lokal, ohne Übertragung. Aufnahmen dauern höchstens acht Sekunden und werden beim Schließen gelöscht."
        | "The test runs locally and sends nothing. Recordings last eight seconds at most and are deleted when you close it.";
    mic_test_input_level = "Eingangspegel"
        | "Input level";
    mic_test_processed = "Nach dem Rauschfilter"
        | "After the noise filter";
    mic_test_processing = "Rauschfilter"
        | "Noise filter";
    mic_test_clipping = "Übersteuerung erkannt. Verringere die Mikrofonverstärkung oder den Gerätepegel."
        | "Clipping detected. Lower the microphone gain or the device level.";
    mic_test_stop = "Test beenden"
        | "Stop test";
    mic_test_start = "Test starten"
        | "Start test";
    mic_test_stop_recording = "Aufnahme beenden"
        | "Stop recording";
    mic_test_start_recording = "A/B-Aufnahme starten"
        | "Start A/B recording";
    mic_test_recording = "Lokale Aufnahme läuft (maximal acht Sekunden)."
        | "Recording locally (eight seconds at most).";
    mic_test_delete_clips = "Aufnahmen löschen"
        | "Delete recordings";
    mic_test_switch_note = "Ein Wechsel des Rauschfilters startet den Test neu und löscht die Aufnahmen."
        | "Switching the noise filter restarts the test and deletes the recordings.";
    quick_call_settings = "Anrufeinstellungen"
        | "Call settings";
    quick_unmute_live_sound = "Live-Ton wieder einschalten"
        | "Unmute Live audio";
    quick_deafened = "Taubgeschaltet."
        | "Deafened.";
    quick_no_key = "Keine Taste festgelegt. Das Mikrofon bleibt stumm."
        | "No key set. Your microphone stays muted.";
    quick_ptt_only = "In diesem Server gilt nur Push-to-Talk. Deine Wahl gilt wieder in Servern, die Sprachaktivierung erlauben."
        | "Only push-to-talk works in this server. Your choice applies again in servers that allow voice activity.";
    quick_all_settings = "Alle Audioeinstellungen →"
        | "All audio settings →";
    quick_send_level = "Pegel, den die anderen hören"
        | "Level the others hear";
    quick_noise_filter = "Rauschfilter"
        | "Noise filter";
    quick_filter_hint_enhanced = "Filtert Rauschen auf diesem Gerät (RNNoise)."
        | "Filters noise on this device (RNNoise).";
    quick_filter_hint_strong = "Filtert auch Tippen und Klicken. Braucht mehr Rechenleistung, 10 ms mehr Verzögerung."
        | "Also filters typing and clicks. Needs more computing power and adds 10 ms of delay.";
    quick_filter_hint_original = "Kein Filter: Stereo, für Musik."
        | "No filter: stereo, for music.";
    quick_no_signal = "Kein Signal von diesem Gerät."
        | "No signal from this device.";
    quick_no_other_mic = "Kein weiteres Mikrofon gefunden."
        | "No other microphone found.";
    /// Why the chosen noise filter does not run, and what to do (GEL-233):
    /// after [`filter_mismatch_standard`] or [`filter_mismatch_none`].
    filter_mismatch_slow = "Dieses Gerät ist dafür zu langsam. Schließe andere Programme und versuche es erneut."
        | "This device is too slow for it. Close other programs and try again.";
    filter_mismatch_failed = "Der Filter ist ausgefallen. Versuche es erneut."
        | "The filter stopped working. Try again.";
    filter_mismatch_unavailable = "Diese Version der App enthält ihn nicht. Installiere die aktuelle Version."
        | "This version of the app doesn’t include it. Install the current version.";
    filter_mismatch_rate = "Das Mikrofon läuft nicht mit 48 kHz. Wähle ein anderes Mikrofon oder stelle es in den Toneinstellungen des Systems auf 48 kHz."
        | "The microphone doesn’t run at 48 kHz. Choose another microphone or set it to 48 kHz in your system’s sound settings.";

    // The desktop app's own.
    devices_system_default = "Systemstandard" | "System default";
    quick_filter_hint_browser = "Der Rauschfilter von WebRTC im nativen Kern."
        | "WebRTC's own noise filter in the native core.";
    mic_test_muted_in_call = "Solange der Test läuft, bist du im Anruf stummgeschaltet."
        | "While the test runs, you are muted in the call.";
    /// The recording before the processing; the web's names the browser.
    mic_test_raw_clip = "Eingang, unbearbeitet"
        | "Input, unprocessed";
    mic_test_starting = "Mikrofon wird gestartet." | "Starting the microphone.";
    mic_test_silent = "Dein Mikrofon sendet keinen Ton. Prüfe das Gerät oder wähle ein anderes."
        | "Your microphone isn’t picking up any sound. Check the device or choose another one.";
}

/// "Statt „{chosen}“ läuft „Standard“.": Strong chosen, Standard runs.
pub fn filter_mismatch_standard(chosen: &str) -> String {
    match get() {
        Locale::De => format!("Statt „{chosen}“ läuft „Standard“."),
        Locale::En => format!("“Standard” is running instead of “{chosen}”."),
    }
}

/// "„{chosen}“ läuft nicht: Es ist gar kein Rauschfilter an.": the chosen
/// filter runs no filter at all.
pub fn filter_mismatch_none(chosen: &str) -> String {
    match get() {
        Locale::De => format!("„{chosen}“ läuft nicht: Es ist gar kein Rauschfilter an."),
        Locale::En => format!("“{chosen}” isn’t running: no noise filter is on."),
    }
}

/// "„{sound}“ abspielen": the name of a call sound's play button.
pub fn call_sounds_play(sound: &str) -> String {
    match get() {
        Locale::De => format!("„{sound}“ abspielen"),
        Locale::En => format!("Play “{sound}”"),
    }
}

/// "{percent} %".
pub fn percent(percent: &str) -> String {
    match get() {
        Locale::De => format!("{percent} %"),
        Locale::En => format!("{percent}%"),
    }
}

/// "{name} (Systemstandard)": the system default where the system names
/// it (the desktop app's own), the name first where names differ.
pub fn devices_system_default_named(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} (Systemstandard)"),
        Locale::En => format!("{name} (system default)"),
    }
}
