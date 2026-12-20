//! Audio & video settings (web/src/i18n/catalogs/voiceSettings.ts): the
//! settings page, the quick call settings, push to talk and the
//! microphone test. The desktop app's own texts follow the web's entries.

use crate::{Locale, get};

crate::strings! {
    /// The section at the end of Settings → Audio (#570).
    diagnostics_title = "Diagnose"
        | "Diagnostics";
    form_intro = "Passe Mikrofon, Lautsprecher und Kamera an. Die Übertragung hat standardmäßig keine Bitratengrenze durch Gelabber."
        | "Adjust your microphone, speakers and camera. By default, Gelabber puts no bitrate limit on what you send.";
    form_apply_note = "Änderungen gelten beim nächsten Start und werden, soweit unterstützt, auch auf laufende Streams angewendet."
        | "Changes apply from the next start and, where supported, to running streams too.";
    input_title = "Eingabe"
        | "Input";
    input_microphone = "Mikrofon"
        | "Microphone";
    input_test_microphone = "Mikrofon testen"
        | "Test microphone";
    input_gain = "Mikrofonverstärkung"
        | "Microphone gain";
    input_gain_hint = "100 % fügt keine Verstärkung hinzu. Andere Werte laufen über Web Audio."
        | "100% adds no gain. Other values go through Web Audio.";
    input_filter = "Rauschfilter"
        | "Noise filter";
    output_title = "Ausgabe"
        | "Output";
    output_speaker = "Lautsprecher"
        | "Speaker";
    output_speaker_unsupported = "Dieser Browser kann den Lautsprecher nicht wählen. Der Ton folgt der Ausgabe deines Geräts."
        | "This browser can’t choose the speaker. Sound follows your device’s output.";
    output_calls = "Anrufe"
        | "Calls";
    output_calls_hint = "Über 100 % wird der Ton digital verstärkt. Nutze dafür Kopfhörer: Über Lautsprecher können die anderen sonst ihr eigenes Echo hören."
        | "Above 100%, sound is boosted digitally. Use headphones for that: through speakers, the others may hear their own echo.";
    output_live_sound = "Live-Ton"
        | "Live audio";
    output_live_sound_hint = "Der Ton von Lives hat eine eigene Lautstärke. Taub schaltet auch diesen Ton aus."
        | "Live audio has its own volume. Deafen turns it off too.";
    output_mute_live_sound = "Live-Ton stummschalten"
        | "Mute Live audio";
    output_call_sounds = "Signaltöne"
        | "Call sounds";
    output_call_sounds_hint = "Unten wählst du, welche Töne du im Anruf hörst."
        | "Choose below which sounds you hear in a call.";
    output_call_sound_volume = "Lautstärke der Signaltöne"
        | "Call sound volume";
    output_call_sound_volume_speaker_hint = "Nutzt deinen gewählten Lautsprecher und die Wiedergabelautstärke."
        | "Uses your chosen speaker and the playback volume.";
    output_call_sound_volume_hint = "Nutzt die Wiedergabelautstärke."
        | "Uses the playback volume.";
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
    advanced_title = "Echo und Browserfilter"
        | "Echo and browser filters";
    advanced_subtitle = "Für Musik oder Lautsprecher"
        | "For music or speakers";
    advanced_echo = "Echo"
        | "Echo";
    advanced_echo_hint = "Echo-Unterdrückung (AEC). Bei Lautsprechern empfohlen. Für Musik mit Kopfhörern kannst du sie ausschalten."
        | "Echo cancellation (AEC). Recommended with speakers. For music on headphones, you can turn it off.";
    advanced_noise = "Rauschunterdrückung"
        | "Noise suppression";
    advanced_noise_hint = "Rauschunterdrückung des Browsers."
        | "The browser’s noise suppression.";
    advanced_auto_gain = "Auto-Gain"
        | "Auto gain";
    advanced_auto_gain_hint = "Auto-Gain des Browsers. Gleicht leise und laute Mikrofone auf einen hörbaren Pegel an."
        | "The browser’s auto gain. Brings quiet and loud microphones to an audible level.";
    camera_title = "Kamera"
        | "Camera";
    camera_device = "Gerät"
        | "Device";
    devices_reveal_mic_failed = "Der Browser gibt die Gerätenamen ohne Mikrofonzugriff nicht heraus."
        | "Your browser won’t share device names without microphone access.";
    devices_reveal_mic_hint = "Die Gerätenamen zeigt der Browser erst, wenn du den Mikrofonzugriff erlaubst."
        | "Your browser shows device names once you allow microphone access.";
    devices_reveal_mic = "Gerätenamen anzeigen"
        | "Show device names";
    devices_reveal_camera_failed = "Der Browser gibt die Kameranamen ohne Kamerazugriff nicht heraus."
        | "Your browser won’t share camera names without camera access.";
    devices_reveal_camera_hint = "Die Kameranamen zeigt der Browser erst, wenn du den Kamerazugriff erlaubst."
        | "Your browser shows camera names once you allow camera access.";
    devices_reveal_camera = "Kameranamen anzeigen"
        | "Show camera names";
    devices_default = "Standard"
        | "Default";
    devices_chosen = "Gewähltes Gerät"
        | "Chosen device";
    quality_label = "Qualität"
        | "Quality";
    quality_resolution = "Auflösung"
        | "Resolution";
    quality_resolution_auto = "Auto (bis 1080p)"
        | "Auto (up to 1080p)";
    quality_frame_rate = "Bildrate"
        | "Frame rate";
    quality_frame_rate_auto = "Auto (bis 30 FPS)"
        | "Auto (up to 30 FPS)";
    quality_auto = "Automatisch"
        | "Automatic";
    quality_applied_live = "Auf den laufenden Stream angewendet."
        | "Applied to the running stream.";
    quality_applies_next = "Bitrate und FPS-Limit gelten sofort. Die Auflösung gilt ab dem nächsten Stream."
        | "Bitrate and FPS limit apply at once. Resolution applies from the next stream.";
    live_title = "Live"
        | "Live";
    live_quality_hint = "Höhere Werte brauchen mehr Rechenleistung und Upload. Die erreichbare Qualität hängt von Quelle, Gerät und Verbindung ab."
        | "Higher values need more processing power and upload. The quality you get depends on source, device and connection.";
    live_keep_sharp = "Text scharf halten"
        | "Keep text sharp";
    live_keep_sharp_on = "Bei schwacher Verbindung sinkt zuerst die Bildrate, die Auflösung bleibt. Gut für Office und Terminal. Gilt sofort, auch im laufenden Live."
        | "On a weak connection the frame rate drops first and the resolution stays. Good for office work and terminals. Applies at once, also during a Live.";
    live_keep_sharp_off = "Bei schwacher Verbindung sinkt zuerst die Auflösung, das Bild bleibt flüssig. Gut für Spiele und Videos. Gilt sofort, auch im laufenden Live."
        | "On a weak connection the resolution drops first and motion stays smooth. Good for games and videos. Applies at once, also during a Live.";
    live_sound_label = "Ton im Live"
        | "Sound in a Live";
    live_share_sound = "Ton mitsenden"
        | "Share sound";
    live_share_sound_hint = "Gilt ab deinem nächsten Live; Ausschalten wirkt sofort. Wähle den Ton im Browserdialog aus; je nach Browser und Quelle ist nur Video verfügbar. Der Live-Ton wird als Stereo-Musik übertragen, ohne Mikrofonfilter."
        | "Applies from your next Live; turning it off works at once. Pick the sound in the browser dialog; depending on browser and source, only video may be available. Live audio is sent as stereo music, without microphone filters.";
    upload_title = "Upload"
        | "Upload";
    upload_no_limit_badge = "ohne Limit"
        | "no limit";
    upload_economy = "Sparmodus"
        | "Data saver";
    upload_video_limit = "Video-Limit"
        | "Video limit";
    upload_no_limit = "Ohne Limit"
        | "No limit";
    upload_custom_limit = "Eigenes Limit"
        | "Custom limit";
    upload_custom_limit_unit = "Mbit/s für alle Videos zusammen"
        | "Mbit/s for all videos combined";
    upload_custom_limit_label = "Eigenes gemeinsames Video-Limit (Mbit/s)"
        | "Custom combined video limit (Mbit/s)";
    upload_limit_hint = "Der Browser passt die tatsächliche Bitrate an die Verbindung an. Das Limit ist eine Obergrenze, keine feste Datenrate."
        | "The browser adapts the actual bitrate to the connection. The limit is a cap, not a fixed rate.";
    mode_enhanced = "Standard"
        | "Standard";
    mode_enhanced_hint = "Lokale Rauschunterdrückung (RNNoise) und Auto-Gain; Browserfilter als Ersatz"
        | "Local noise suppression (RNNoise) and auto gain; browser filters as a fallback";
    mode_strong = "Stark"
        | "Strong";
    mode_strong_hint = "Entfernt mehr Tippen und Klicken (DeepFilterNet3). Braucht mehr Rechenleistung, lädt beim ersten Mal ein größeres Modell, 10 ms mehr Verzögerung; Standard als Ersatz"
        | "Removes more typing and clicks (DeepFilterNet3). Needs more processing power, downloads a larger model the first time, 10 ms more delay; Standard as a fallback";
    mode_browser = "Browserfilter"
        | "Browser filters";
    mode_browser_hint = "Rauschunterdrückung und Auto-Gain deines Browsers"
        | "Your browser’s noise suppression and auto gain";
    mode_original = "Aus (Original / Musik)"
        | "Off (original / music)";
    mode_original_hint = "Stereo sofern unterstützt, ohne Rauschfilter, Auto-Gain oder Sprechpausen-Erkennung"
        | "Stereo where supported, without noise filter, auto gain or silence detection";
    ptt_send = "Senden"
        | "Send";
    ptt_mode_label = "Sprachübertragung"
        | "Voice transmission";
    ptt_activity = "Sprachaktivierung"
        | "Voice activity";
    ptt_activity_hint = "Das Mikrofon sendet, sobald du sprichst."
        | "Your microphone sends as soon as you speak.";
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
    mic_test_comparison = "Lokaler Audiovergleich"
        | "Local audio comparison";
    mic_test_input_clip = "Eingang (einschließlich Browser-Capture)"
        | "Input (including browser capture)";
    mic_test_delete_clips = "Aufnahmen löschen"
        | "Delete recordings";
    mic_test_switch_note = "Ein Wechsel des Rauschfilters startet den Test neu und löscht die Aufnahmen."
        | "Switching the noise filter restarts the test and deletes the recordings.";
    mic_test_error_not_allowed = "Der Mikrofonzugriff wurde nicht erlaubt. Du kannst die Berechtigung in den Browser-Einstellungen ändern und es erneut versuchen."
        | "Microphone access was not allowed. You can change the permission in your browser settings and try again.";
    mic_test_error_not_found = "Es wurde kein Mikrofon gefunden. Schließe ein Mikrofon an und versuche es erneut."
        | "No microphone was found. Connect a microphone and try again.";
    mic_test_error_not_readable = "Das Mikrofon ist gerade nicht verfügbar. Prüfe, ob eine andere Anwendung darauf zugreift."
        | "The microphone isn’t available right now. Check whether another app is using it.";
    mic_test_error_security = "Der Browser erlaubt hier keinen Mikrofonzugriff. Der Test benötigt eine sichere Verbindung oder localhost."
        | "Your browser doesn’t allow microphone access here. The test needs a secure connection or localhost.";
    mic_test_error_unsupported = "Dein Browser unterstützt hier keinen Mikrofonzugriff. Nutze einen aktuellen Browser mit HTTPS oder localhost."
        | "Your browser doesn’t support microphone access here. Use a current browser with HTTPS or localhost.";
    mic_test_error_ended = "Die Mikrofonverbindung wurde beendet. Du kannst den Test erneut starten."
        | "The microphone connection ended. You can start the test again.";
    mic_test_error_failed = "Der Mikrofontest konnte nicht gestartet werden. Prüfe dein Audiogerät und versuche es erneut."
        | "The microphone test could not start. Check your audio device and try again.";
    mic_test_allow_browser = "Bitte erlaube den lokalen Mikrofonzugriff im Browser."
        | "Please allow local microphone access in your browser.";
    mic_test_speak = "Sprich, um den Pegel zu prüfen."
        | "Speak to check the level.";
    mic_test_allow = "Bitte erlaube den lokalen Mikrofonzugriff."
        | "Please allow local microphone access.";
    mic_test_error_noise_filter = "Rauschfilter ausgefallen. Beende den Test und starte ihn erneut."
        | "Noise filter failed. Stop the test and start it again.";
    mic_test_error_connection_ended = "Mikrofonverbindung beendet. Starte den Test erneut."
        | "Microphone connection ended. Start the test again.";
    mic_test_error_denied = "Mikrofonzugriff nicht erlaubt. Prüfe die Browserberechtigung."
        | "Microphone access not allowed. Check the browser permission.";
    mic_test_error_start_failed = "Mikrofontest konnte nicht starten. Prüfe Gerät und Berechtigung."
        | "The microphone test couldn’t start. Check the device and permission.";
    mic_test_recording_unsupported = "Dieser Browser unterstützt keine lokale Aufnahme."
        | "This browser doesn’t support local recording.";
    mic_test_recording_failed = "Aufnahme fehlgeschlagen; Mikrofontest läuft weiter."
        | "Recording failed; the microphone test keeps running.";
    mic_test_recording_unsupported_here = "Lokale Aufnahme wird hier nicht unterstützt."
        | "Local recording isn’t supported here.";
    quick_call_settings = "Anrufeinstellungen"
        | "Call settings";
    quick_unmute_live_sound = "Live-Ton wieder einschalten"
        | "Unmute Live audio";
    quick_deafened = "Taubgeschaltet."
        | "Deafened.";
    quick_mic_denied = "Kein Zugriff aufs Mikrofon."
        | "No access to the microphone.";
    quick_names_after_permission = "Namen zeigt der Browser erst nach deiner Erlaubnis."
        | "Your browser shows names once you allow access.";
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

/// "{name} (Standard)".
pub fn devices_default_named(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} (Standard)"),
        Locale::En => format!("{name} (default)"),
    }
}

/// "Ausdrückliche Obergrenzen: Sprache {voice} kbit/s, Live-Ton 128 kbit/s, Video gemeinsam {video}.".
pub fn upload_economy_on(voice: &str, video: &str) -> String {
    match get() {
        Locale::De => format!(
            "Ausdrückliche Obergrenzen: Sprache {voice} kbit/s, Live-Ton 128 kbit/s, Video gemeinsam {video}."
        ),
        Locale::En => format!(
            "Explicit limits: voice {voice} kbit/s, Live audio 128 kbit/s, video {video} combined."
        ),
    }
}

/// "Für wenig Upload: Sprache {voice} kbit/s, Live-Ton 128 kbit/s, Video gemeinsam {video}.".
pub fn upload_economy_off(voice: &str, video: &str) -> String {
    match get() {
        Locale::De => format!(
            "Für wenig Upload: Sprache {voice} kbit/s, Live-Ton 128 kbit/s, Video gemeinsam {video}."
        ),
        Locale::En => format!(
            "For low upload: voice {voice} kbit/s, Live audio 128 kbit/s, video {video} combined."
        ),
    }
}

/// "Sparmodus ({limit})".
pub fn upload_economy_limit(limit: &str) -> String {
    match get() {
        Locale::De => format!("Sparmodus ({limit})"),
        Locale::En => format!("Data saver ({limit})"),
    }
}
