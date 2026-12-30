//! Voice diagnostics (web/src/i18n/catalogs/diagnostics.ts): the
//! connection's status and measurements, the Diagnose tab, the saved
//! report, and the audio processing's state. The desktop app's own texts
//! follow the web's entries.

use crate::{Locale, get, plural};

crate::strings! {
    processing_inactive = "Mikrofon inaktiv"
        | "Microphone inactive";
    value_unknown = "unbekannt"
        | "unknown";
    export_note = "Messwerte sind Anhaltspunkte und keine bewiesene Fehlerursache."
        | "Measurements are clues, not a proven cause of a fault.";
    phase_voice_only = "nur Sprache"
        | "voice only";
    phase_stream_on = "Stream an"
        | "stream on";
    phase_stream_off = "Stream aus"
        | "stream off";
    phase_watch = "Watch"
        | "Watch";
    source_voice = "Sprache"
        | "Voice";
    source_camera = "Kamera"
        | "Camera";
    source_screen = "Live"
        | "Live";
    source_screen_audio = "Live-Ton"
        | "Live audio";
    source_video = "Video"
        | "Video";
    limit_none = "keine"
        | "none";
    limit_cpu = "CPU"
        | "CPU";
    limit_bandwidth = "Bandbreite"
        | "bandwidth";
    limit_other = "sonstige"
        | "other";
    status_ping = "Ping"
        | "Ping";
    status_packet_loss = "Paketverlust"
        | "Packet loss";
    status_connected = "Verbunden"
        | "Connected";
    status_path_direct = "Direkt"
        | "Direct";
    status_path_relay = "Relay"
        | "Relay";
    ui_download_title = "Als JSON-Datei speichern"
        | "Save as a JSON file";
    ui_download = "Diagnose herunterladen"
        | "Download diagnostics";
    tip_text = "Viel Verlust? Sparmodus einschalten."
        | "Losing a lot? Turn on data saver.";
    tip_action = "Zum Sparmodus"
        | "Go to data saver";
    flows_title = "Übertragung"
        | "Transmission";
    flows_last_measurement = "letzte Messung"
        | "last measurement";
    flows_waiting = "Wird gemessen …"
        | "Measuring…";
    flows_idle = "Erst im Anruf verfügbar."
        | "Only available in a call.";
    flows_track = "Spur"
        | "Track";
    flows_codec = "Codec"
        | "Codec";
    flows_bitrate = "Bitrate"
        | "Bitrate";
    flows_loss = "Verlust"
        | "Loss";
    flows_jitter = "Jitter"
        | "Jitter";
    flows_no_limit = "Gelabber setzt keine Bitratengrenze."
        | "Gelabber sets no bitrate limit.";
    mic_title = "Mikrofon"
        | "Microphone";
    mic_processing = "Rauschfilter"
        | "Noise filter";
    mic_format = "Format"
        | "Format";
    mic_mono = "Mono"
        | "Mono";
    mic_stereo = "Stereo"
        | "Stereo";
    mic_echo = "Echo-Unterdrückung"
        | "Echo cancellation";
    mic_gain = "Mikrofonverstärkung"
        | "Microphone gain";
    mic_buffer = "Filter-Puffer"
        | "Filter buffer";
    mic_gate = "Eingabeempfindlichkeit"
        | "Input sensitivity";
    mic_gate_auto = "automatisch"
        | "automatic";
    mic_gate_off = "aus"
        | "off";
    mic_gate_open = "offen"
        | "open";
    mic_gate_closed = "zu"
        | "closed";
    value_on = "an"
        | "on";
    value_off = "aus"
        | "off";
    value_yes = "ja"
        | "yes";
    value_no = "nein"
        | "no";
    debug_video = "Video auf diesem Gerät"
        | "Video on this device";
    debug_connections = "Verbindungen"
        | "Connections";
    debug_audio_graph = "Audio-Graph"
        | "Audio graph";
    debug_no_graph = "ohne Graph"
        | "no graph";
    debug_tracks = "Spuren einzeln"
        | "Individual tracks";
    debug_no_rtp = "Keine RTP-Statistik."
        | "No RTP statistics.";
    debug_history = "Verlauf"
        | "History";
    debug_no_history = "noch kein Verlauf"
        | "no history yet";
    debug_events = "Ereignisse"
        | "Events";
    debug_no_events = "noch keine Ereignisse"
        | "no events yet";
    debug_room_codecs = "Raum-Codecs"
        | "Room codecs";
    debug_av1_hardware = "AV1 in Hardware"
        | "AV1 in hardware";
    debug_h264_hardware = "H.264 in Hardware"
        | "H.264 in hardware";
    debug_vp9_layers = "VP9 in Schichten"
        | "VP9 in layers";
    debug_av1_receive = "AV1 empfangen"
        | "Receives AV1";
    transport_direct = "direkt"
        | "direct";
    line_send = "Senden"
        | "Send";
    line_receive = "Empfangen"
        | "Receive";
    line_no_cap = "keine Gelabber-Bitratengrenze"
        | "no Gelabber bitrate limit";
    line_hardware = "Hardware" | "Hardware";
    line_software = "Software" | "Software";
    line_resolution_unknown = "Auflösung unbekannt"
        | "Resolution unknown";
    line_fps_unknown = "FPS unbekannt"
        | "FPS unknown";
    event_stream_start = "Streamstart"
        | "Stream start";
    event_stream_stop = "Streamstopp"
        | "Stream stop";
    event_device_change = "Gerätewechsel"
        | "Device change";
    event_recovery = "Recovery"
        | "Recovery";

    // The desktop app's own.
    processing_desktop_browser = "WebRTC-Filter"
        | "WebRTC filter";
    processing_desktop_original = "Aus"
        | "Off";
    processing_desktop_enhanced = "Standard"
        | "Standard";
    processing_desktop_no_filter = "Aus, Mikrofon ohne 48 kHz"
        | "Off, microphone not at 48 kHz";
    processing_desktop_strong = "Stark"
        | "Strong";
    processing_desktop_strong_loading = "Stark lädt, bis dahin Standard"
        | "Strong is loading, Standard until then";
    processing_desktop_strong_failed = "Stark nicht verfügbar, Standard läuft"
        | "Strong unavailable, Standard is running";
    processing_desktop_strong_slow = "Stark zu langsam, Standard läuft"
        | "Strong too slow, Standard is running";
    mic_strong = "Starker Filter (DeepFilterNet3)"
        | "Strong filter (DeepFilterNet3)";
    mic_strong_waiting = "läuft; erste Messung nach einer Sekunde"
        | "running; first reading after a second";
    mic_strong_loading = "lädt"
        | "loading";
    strong_reason_slow = "Gerät zu langsam"
        | "device too slow";
    strong_reason_error = "Filter ausgefallen"
        | "filter failed";
    strong_reason_load = "nicht geladen"
        | "not loaded";
    strong_reason_rate = "Mikrofon nicht mit 48 kHz"
        | "microphone not at 48 kHz";
    mic_noise_webrtc = "Rauschfilter (WebRTC)" | "Noise filter (WebRTC)";
    mic_auto_gain_webrtc = "Auto-Gain (WebRTC)" | "Auto gain (WebRTC)";
    ui_save_title = "Diagnose speichern" | "Save diagnostics";
    debug_desktop_app = "Desktop-App" | "Desktop app";
    verdict_good = "Verbindung gut"
        | "Connection good";
    verdict_loss = "Du verlierst Ton. Prüfe dein WLAN."
        | "You are losing sound. Check your Wi-Fi.";
    verdict_delay = "Ton kommt spät an. Prüfe dein WLAN."
        | "Sound arrives late. Check your Wi-Fi.";
    result_connection = "Verbindung"
        | "Connection";
    result_good = "Gut"
        | "Good";
    result_works = "Funktioniert"
        | "Works";
    result_no_speaker = "Kein Lautsprecher gefunden"
        | "No speaker found";
}

/// "{percent} %".
pub fn percent(percent: &str) -> String {
    match get() {
        Locale::De => format!("{percent} %"),
        Locale::En => format!("{percent}%"),
    }
}

/// "Obergrenzen: {limits}.".
pub fn flows_limits(count: u64, limits: &str) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("Obergrenze: {limits}."),
            format!("Obergrenzen: {limits}."),
        ),
        Locale::En => plural(
            count,
            format!("Limit: {limits}."),
            format!("Limits: {limits}."),
        ),
    }
}

/// "Sprache {bitrate}".
pub fn flows_limit_voice(bitrate: &str) -> String {
    match get() {
        Locale::De => format!("Sprache {bitrate}"),
        Locale::En => format!("Voice {bitrate}"),
    }
}

/// "Video {bitrate}".
pub fn flows_limit_video(bitrate: &str) -> String {
    match get() {
        Locale::De => format!("Video {bitrate}"),
        Locale::En => format!("Video {bitrate}"),
    }
}

/// "Video höchstens {fps} FPS.".
pub fn flows_max_fps(fps: &str) -> String {
    match get() {
        Locale::De => format!("Video höchstens {fps} FPS."),
        Locale::En => format!("Video at most {fps} FPS."),
    }
}

/// "{count} Schichten".
pub fn flows_layers(count: u64) -> String {
    match get() {
        Locale::De => plural(
            count,
            format!("{count} Schicht"),
            format!("{count} Schichten"),
        ),
        Locale::En => plural(count, format!("{count} layer"), format!("{count} layers")),
    }
}

/// "gebremst durch {reason}".
pub fn flows_limited_by(reason: &str) -> String {
    match get() {
        Locale::De => format!("gebremst durch {reason}"),
        Locale::En => format!("held back by {reason}"),
    }
}

/// "{rate} kHz".
pub fn mic_kilo_hertz(rate: &str) -> String {
    match get() {
        Locale::De => format!("{rate} kHz"),
        Locale::En => format!("{rate} kHz"),
    }
}

/// "{path} · RTT {rtt} · Bandbreite senden {up}, empfangen {down}".
pub fn transport_line(path: &str, rtt: &str, up: &str, down: &str) -> String {
    match get() {
        Locale::De => format!("{path} · RTT {rtt} · Bandbreite senden {up}, empfangen {down}"),
        Locale::En => format!("{path} · RTT {rtt} · bandwidth send {up}, receive {down}"),
    }
}

/// "{name} (Video)".
pub fn line_video(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} (Video)"),
        Locale::En => format!("{name} (video)"),
    }
}

/// "Codec: {codec}".
pub fn line_codec(codec: &str) -> String {
    match get() {
        Locale::De => format!("Codec: {codec}"),
        Locale::En => format!("Codec: {codec}"),
    }
}

/// "Bitrate: {bitrate}".
pub fn line_bitrate(bitrate: &str) -> String {
    match get() {
        Locale::De => format!("Bitrate: {bitrate}"),
        Locale::En => format!("Bitrate: {bitrate}"),
    }
}

/// "Paketverlust: {loss}".
pub fn line_loss(loss: &str) -> String {
    match get() {
        Locale::De => format!("Paketverlust: {loss}"),
        Locale::En => format!("Packet loss: {loss}"),
    }
}

/// "Paketverlust: {loss} ({packets} Pakete)".
pub fn line_loss_packets(loss: &str, packets: &str) -> String {
    match get() {
        Locale::De => format!("Paketverlust: {loss} ({packets} Pakete)"),
        Locale::En => format!("Packet loss: {loss} ({packets} packets)"),
    }
}

/// "Jitter: {jitter}".
pub fn line_jitter(jitter: &str) -> String {
    match get() {
        Locale::De => format!("Jitter: {jitter}"),
        Locale::En => format!("Jitter: {jitter}"),
    }
}

/// "Encoder: {encoder}".
pub fn line_encoder(encoder: &str) -> String {
    match get() {
        Locale::De => format!("Encoder: {encoder}"),
        Locale::En => format!("Encoder: {encoder}"),
    }
}

/// "RTT: {rtt}".
pub fn line_rtt(rtt: &str) -> String {
    match get() {
        Locale::De => format!("RTT: {rtt}"),
        Locale::En => format!("RTT: {rtt}"),
    }
}

/// "Qualitätslimit: {limit}".
pub fn line_quality_limit(limit: &str) -> String {
    match get() {
        Locale::De => format!("Qualitätslimit: {limit}"),
        Locale::En => format!("Quality limit: {limit}"),
    }
}

/// "{words}; Standardmikrofon": the chosen microphone did not open.
pub fn processing_default_mic(words: &str) -> String {
    match get() {
        Locale::De => format!("{words}; Standardmikrofon"),
        Locale::En => format!("{words}; default microphone"),
    }
}

/// DeepFilterNet3's time per block and its slowest (web `mic.strongTime`).
pub fn mic_strong_time(ms: &str, max: &str) -> String {
    match get() {
        Locale::De => {
            format!("{ms} ms je 10-ms-Block, langsamster {max} ms (Mittel der letzten Sekunde)")
        }
        Locale::En => {
            format!("{ms} ms per 10 ms block, slowest {max} ms (mean of the last second)")
        }
    }
}

/// Strong runs as Standard: "aus: {reason}" (web `mic.strongOff`).
pub fn mic_strong_off(reason: &str) -> String {
    match get() {
        Locale::De => format!("aus: {reason}"),
        Locale::En => format!("off: {reason}"),
    }
}

/// The same with its last time (web `mic.strongOffTime`).
pub fn mic_strong_off_time(reason: &str, ms: &str) -> String {
    match get() {
        Locale::De => format!("aus: {reason}, zuletzt {ms} ms je 10-ms-Block"),
        Locale::En => format!("off: {reason}, last {ms} ms per 10 ms block"),
    }
}

/// The manual input sensitivity in the diagnostics: "Schwelle {db} dB".
pub fn mic_gate_manual(db: i64) -> String {
    match get() {
        Locale::De => format!("Schwelle {db} dB"),
        Locale::En => format!("threshold {db} dB"),
    }
}
