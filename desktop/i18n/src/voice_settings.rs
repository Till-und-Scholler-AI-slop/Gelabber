//! Audio & video settings (web/src/i18n/catalogs/voiceSettings.ts): the
//! settings page, the quick call settings, push to talk and the
//! microphone test. The desktop app's own texts follow the web's entries.

use crate::{Locale, get};

crate::strings! {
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
    call_sounds_controls = "Eigene Schalter" | "Your own controls";
    call_sounds_other_mute = "Andere schalten stumm" | "Others mute";
    call_sounds_live = "Live" | "Live";
    call_sounds_viewers = "Zuschauer" | "Viewers";
    call_sounds_ptt = "Push-to-Talk" | "Push to talk";
    camera_title = "Kamera"
        | "Camera";
    ptt_mode_label = "Sprachübertragung"
        | "Voice transmission";
    ptt_activity = "Sprachaktivierung"
        | "Voice activity";
    ptt_ptt = "Push-to-Talk"
        | "Push to talk";
    ptt_key = "Taste"
        | "Key";
    ptt_release_delay = "Nachlaufzeit"
        | "Release delay";
    mic_test_title = "Mikrofon testen"
        | "Test microphone";
    mic_test_stopped = "Test beendet."
        | "Test ended.";
    mic_test_local = "Niemand hört mit. Aufnahmen werden beim Schließen gelöscht."
        | "Nobody is listening. Recordings are deleted when you close this.";
    mic_test_input_level = "Eingangspegel"
        | "Input level";
    mic_test_processed = "Nach dem Rauschfilter"
        | "After the noise filter";
    mic_test_processing = "Rauschfilter"
        | "Noise filter";
    mic_test_clipping = "Zu laut. Stell die Mikrofonverstärkung niedriger."
        | "Too loud. Lower the microphone gain.";
    mic_test_stop = "Test beenden"
        | "Stop test";
    mic_test_start = "Test starten"
        | "Start test";
    mic_test_stop_recording = "Aufnahme beenden"
        | "Stop recording";
    mic_test_start_recording = "Aufnahme starten"
        | "Start recording";
    mic_test_recording = "Aufnahme läuft, höchstens 8 Sekunden"
        | "Recording, 8 seconds at most";
    mic_test_delete_clips = "Aufnahmen löschen"
        | "Delete recordings";
    quick_call_settings = "Anrufeinstellungen"
        | "Call settings";
    quick_unmute_live_sound = "Live-Ton wieder einschalten"
        | "Unmute Live audio";
    quick_deafened = "Taubgeschaltet."
        | "Deafened.";
    quick_no_key = "Ohne Taste bleibst du stumm."
        | "Without a key you stay muted.";
    quick_ptt_only = "Dieser Server erlaubt nur Push-to-Talk."
        | "This server only allows push-to-talk.";
    quick_all_settings = "Alle Audioeinstellungen"
        | "All audio settings";
    quick_noise_filter = "Rauschfilter"
        | "Noise filter";
    quick_filter_hint_strong = "Filtert auch Tippen und Klicken."
        | "Also filters typing and clicking.";
    quick_filter_hint_original = "Für Musik, in Stereo."
        | "For music, in stereo.";
    quick_no_signal = "Kein Signal von diesem Gerät."
        | "No signal from this device.";
    quick_no_other_mic = "Kein weiteres Mikrofon gefunden."
        | "No other microphone found.";
    /// Why the chosen noise filter does not run, and what to do (GEL-233):
    /// after [`filter_mismatch_standard`] or [`filter_mismatch_none`].
    filter_mismatch_slow = "Dein Gerät ist gerade zu langsam dafür."
        | "Your device is too slow for it right now.";
    filter_mismatch_failed = "Der Filter ist ausgefallen. Versuche es erneut."
        | "The filter stopped working. Try again.";
    filter_mismatch_unavailable = "Dafür brauchst du die neueste Version."
        | "You need the latest version for it.";
    filter_mismatch_rate = "Dieses Mikrofon läuft nicht mit 48 kHz. Wähle ein anderes."
        | "This microphone does not run at 48 kHz. Choose another one.";

    // The desktop app's own.
    devices_system_default = "Systemstandard" | "System default";
    mic_test_muted_in_call = "Solange der Test läuft, bist du im Anruf stummgeschaltet."
        | "While the test runs, you are muted in the call.";
    /// The recording before the processing; the web's names the browser.
    mic_test_raw_clip = "Eingang, unbearbeitet"
        | "Input, unprocessed";
    mic_test_starting = "Mikrofon wird gestartet." | "Starting the microphone.";
    /// The chosen microphone did not open.
    mic_test_default_device = "Getestet wird das Standardmikrofon." | "Testing the default microphone.";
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
