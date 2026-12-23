//! Themes (web/src/i18n/catalogs/themes.ts): the gallery and editor
//! (Einstellungen → Themes), the theme sync's messages and the small
//! preview of the app. Gelabber's own presets are named in the
//! interface's language; the other presets' names (Nord, Catppuccin) are
//! proper names and stay as they are, and custom themes keep their own.

use crate::{Locale, get};

crate::strings! {
    color_background = "Hintergrund" | "Background";
    color_panel = "Seitenleiste" | "Sidebar";
    color_surface = "Flächen" | "Surfaces";
    color_rail = "Serverleiste" | "Server bar";
    color_text = "Text" | "Text";
    color_muted = "Sekundärtext" | "Secondary text";
    color_accent = "Akzent" | "Accent";
    color_border = "Rahmen" | "Borders";
    color_sidebar_text = "Seitenleisten: Text" | "Sidebars: text";
    color_sidebar_muted = "Seitenleisten: Sekundärtext" | "Sidebars: secondary text";
    style_clear = "Klar" | "Clear";
    style_soft = "Weich" | "Soft";
    style_terminal = "Terminal" | "Terminal";
    mode_light = "Hell" | "Light";
    mode_dark = "Dunkel" | "Dark";
    filter_label = "Themes filtern" | "Filter themes";
    filter_all = "Alle" | "All";
    filter_light = "Hell" | "Light";
    filter_dark = "Dunkel" | "Dark";
    filter_own = "Eigene" | "Custom";

    preset_dark = "Gelabber Dunkel" | "Gelabber Dark";
    preset_light = "Gelabber Hell" | "Gelabber Light";
    preset_light_dark_sidebars = "Gelabber Hell mit dunklen Seitenleisten"
        | "Gelabber Light with dark sidebars";
    preset_high_contrast_light = "Hoher Kontrast hell" | "High contrast light";
    preset_high_contrast_dark = "Hoher Kontrast dunkel" | "High contrast dark";

    // Gradients in the editor (GEL-229).
    gradient_background = "Verlauf im Hintergrund" | "Gradient in the background";
    gradient_sidebar = "Verlauf in den Seitenleisten" | "Gradient in the sidebars";
    gradient_accent = "Verlauf im Akzent" | "Gradient in the accent";
    gradient_angle_0 = "Oben" | "Up";
    gradient_angle_45 = "Oben rechts" | "Up and right";
    gradient_angle_90 = "Rechts" | "Right";
    gradient_angle_135 = "Unten rechts" | "Down and right";
    gradient_angle_180 = "Unten" | "Down";
    gradient_high_contrast = "Themes mit hohem Kontrast zeigen keine Verläufe."
        | "High-contrast themes show no gradients.";
    gradient_blocked = "Ein Theme mit Verlauf lässt sich erst speichern, wenn alles darauf gut lesbar ist."
        | "A theme with a gradient can only be saved once everything on it is easy to read.";

    // The system asks for more contrast (GEL-248).
    contrast_hint_text = "Dein Gerät ist auf mehr Kontrast eingestellt."
        | "Your device is set to more contrast.";
    contrast_hint_dismiss = "Nicht jetzt" | "Not now";

    gallery_label = "Themes" | "Themes";
    gallery_empty = "Keine eigenen Themes." | "No custom themes.";
    gallery_active = "Aktiv" | "Active";
    system_name = "System" | "System";
    system_hint = "Folgt dem Gerät" | "Follows your device";
    system_title = "Wie dein Gerät" | "Same as your device";
    system_pick_hint = "Welches Theme erscheint, wenn dein Gerät hell oder dunkel ist."
        | "Which theme shows while your device is light and while it is dark.";

    /// The desktop's own colours as a theme, on this device only.
    desktop_name = "Farben deines Desktops" | "Your desktop’s colours";
    /// Its source: the KDE colour scheme's colours.
    system_source_kde = "KDE-Farben" | "KDE colours";
    /// Its source: Gelabber's light or dark with the desktop's accent.
    system_source_accent = "Akzentfarbe des Geräts" | "Your device’s accent colour";

    device_label = "Auf diesem Gerät ein anderes Theme verwenden"
        | "Use a different theme on this device";
    device_off = "Dieses Gerät zeigt das Theme deines Kontos."
        | "This device shows your account’s theme.";
    server_accents_label = "Akzentfarben von Servern verwenden" | "Use server accent colours";
    server_accents_hint = "Hat ein Server eine eigene Akzentfarbe, ersetzt sie dort die deines Themes."
        | "If a server has its own accent colour, it replaces the one of your theme there.";

    /// The toolbar's and the chosen theme's way to a copy of it.
    action_copy = "Als eigenes Theme kopieren" | "Copy as custom theme";
    action_import = "Importieren" | "Import";
    action_import_label = "Theme-Datei importieren" | "Import theme file";
    /// The desktop app's save dialog for an exported theme.
    action_export_title = "Theme exportieren" | "Export theme";
    action_edit = "Bearbeiten" | "Edit";
    action_export = "Exportieren" | "Export";
    action_retry_apply = "Erneut anwenden" | "Apply again";
    action_load_saved = "Gespeicherten Stand laden" | "Load saved version";
    action_try_on = "Anprobieren" | "Try on";
    action_keep = "Behalten" | "Keep";
    action_random = "Zufällige Farben" | "Random colours";
    action_send = "Senden an …" | "Send to…";
    send_title = "Theme senden an …" | "Send theme to…";

    notice_saved = "Theme gespeichert und angewendet." | "Theme saved and applied.";
    notice_deleted = "Theme gelöscht." | "Theme deleted.";
    notice_import_failed = "Import fehlgeschlagen." | "Import failed.";
    sync_saving = "Wird mit deinem Konto synchronisiert …" | "Syncing with your account…";
    discard_pending_title = "Lokale Änderung verwerfen?" | "Discard local change?";
    discard_pending_message = "Gelabber lädt dann wieder den Theme-Stand deines Kontos."
        | "Gelabber then loads your account’s themes again.";

    workbench_draft = "Dein Entwurf" | "Your draft";
    workbench_preview = "Vorschau" | "Preview";
    workbench_new_theme = "Neues Theme" | "New theme";
    contrast_title = "Kontrast prüfen" | "Check contrast";
    contrast_fix = "Kontraste verbessern" | "Improve contrast";
    editor_name = "Name" | "Name";
    editor_mode = "Modus" | "Mode";
    editor_style = "Stil" | "Style";
    editor_colors = "Farben" | "Colours";
    editor_sidebars = "Eigene Textfarben für die Seitenleisten"
        | "Separate text colours for the sidebars";
    editor_save = "Speichern und anwenden" | "Save and apply";
    draft_discard_title = "Ungespeicherten Theme-Entwurf verwerfen?" | "Discard unsaved theme draft?";
    draft_discard_message = "Deine Änderungen an diesem Theme gehen verloren."
        | "Your changes to this theme will be lost.";
    draft_discard = "Verwerfen" | "Discard";

    footnote_synced = "Mit deinem Konto synchronisiert." | "Synced with your account.";
    footnote_account = "Deine Themes gehören zu deinem Konto." | "Your themes belong to your account.";
    footnote_credit = "Paletten nach <link>Omarchy</link>, für Gelabber angepasst."
        | "Palettes based on <link>Omarchy</link>, adapted for Gelabber.";

    issue_text = "Text ist auf mindestens einer Fläche schwer lesbar."
        | "Text is hard to read on at least one surface.";
    issue_muted = "Sekundärtext braucht mehr Kontrast." | "Secondary text needs more contrast.";
    issue_accent_ink = "Schrift auf der Akzentfarbe ist schwer lesbar."
        | "Text on the accent colour is hard to read.";
    issue_accent_text = "Links in der Akzentfarbe heben sich zu wenig ab."
        | "Links in the accent colour don’t stand out enough.";
    issue_border = "Rahmen von Eingabefeldern heben sich zu wenig ab."
        | "Input field borders don’t stand out enough.";

    error_file_too_large = "Die Datei darf höchstens 64 KiB groß sein." | "The file can be 64 KiB at most.";
    error_invalid_json = "Die Datei enthält kein gültiges JSON." | "The file does not contain valid JSON.";
    error_invalid_format = "Das Theme-Format ist ungültig oder wird noch nicht unterstützt."
        | "The theme format is invalid or not supported yet.";
    error_not_synced = "Noch nicht synchronisiert." | "Not synced yet.";
    error_too_many = "Du kannst höchstens 50 eigene Themes speichern." | "You can save up to 50 custom themes.";
    error_unavailable = "Das ausgewählte Theme ist nicht mehr verfügbar."
        | "The selected theme is no longer available.";
    error_server_format = "Unbekanntes Theme-Format vom Server." | "Unknown theme format from the server.";
    error_unknown_format = "Unbekanntes Theme-Format." | "Unknown theme format.";
    error_load_failed = "Themes konnten nicht geladen werden. Bitte erneut versuchen."
        | "Themes could not be loaded. Please try again.";
    error_save_failed = "Theme konnte nicht gespeichert werden." | "Theme could not be saved.";
    error_conflict = "Auf einem anderen Gerät geändert. Deine Änderung bleibt erhalten. Erneut anwenden übernimmt sie auf den aktuellen Stand."
        | "Changed on another device. Your change is kept. “Apply again” puts it on top of the current version.";
    error_offline = "Noch nicht synchronisiert. Deine Änderung ist hier gespeichert."
        | "Not synced yet. Your change is saved here.";

    // The small picture of the app on every theme card.
    preview_channels = "KANÄLE" | "CHANNELS";
    preview_overview = "Übersicht" | "Overview";
    preview_general = "allgemein" | "general";
    preview_living_room = "Wohnzimmer" | "Living room";
    preview_topic = "Allgemeiner Chat" | "General chat";
    preview_question = "Wer ist heute Abend dabei?" | "Who’s in tonight?";
    preview_you = "Du" | "You";
    preview_you_initials = "DU" | "YO";
    preview_answer = "Bin im Wohnzimmer." | "I’m in the living room.";
    preview_composer = "Nachricht an #allgemein" | "Message #general";
    preview_send = "Senden" | "Send";
    preview_connected = "Verbunden · Wohnzimmer" | "Connected · Living room";
    preview_mic_on = "Mikrofon an" | "Mic on";
}

/// A colour's picker: "{name} wählen".
pub fn color_pick_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} wählen"),
        Locale::En => format!("Pick {name}"),
    }
}

/// The desktop's colours from Omarchy's current theme: "Omarchy: Tokyo
/// Night".
pub fn system_source_omarchy(name: &str) -> String {
    match get() {
        Locale::De => format!("Omarchy: {name}"),
        Locale::En => format!("Omarchy: {name}"),
    }
}

/// A colour's hex field: "{name} Hexwert".
pub fn color_hex_label(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} Hexwert"),
        Locale::En => format!("{name} hex value"),
    }
}

/// The button of the contrast hint: "„{name}“ verwenden".
pub fn contrast_hint_use(name: &str) -> String {
    match get() {
        Locale::De => format!("„{name}“ verwenden"),
        Locale::En => format!("Use “{name}”"),
    }
}

/// The field of a gradient's second colour; `name`: the area's own colour.
pub fn gradient_to(name: &str) -> String {
    match get() {
        Locale::De => format!("{name}: zweite Farbe"),
        Locale::En => format!("{name}: second colour"),
    }
}

/// The field of a gradient's direction.
pub fn gradient_angle(name: &str) -> String {
    match get() {
        Locale::De => format!("{name}: Richtung"),
        Locale::En => format!("{name}: direction"),
    }
}

/// A copied preset's name: "{name} – Eigene".
pub fn copy_name(name: &str) -> String {
    match get() {
        Locale::De => format!("{name} – Eigene"),
        Locale::En => format!("{name} – Custom"),
    }
}

/// Under the switch for this device's own theme while it is on; `name`:
/// the account's theme.
pub fn device_on(name: &str) -> String {
    match get() {
        Locale::De => {
            format!("Was du hier wählst, gilt nur auf diesem Gerät. Dein Konto behält „{name}“.")
        }
        Locale::En => {
            format!("What you pick here applies to this device only. Your account keeps “{name}”.")
        }
    }
}

/// The bar of a theme tried on.
pub fn preview_bar_showing(name: &str) -> String {
    match get() {
        Locale::De => format!("„{name}“ wird angezeigt"),
        Locale::En => format!("Showing “{name}”"),
    }
}

/// A theme file's card in a chat.
pub fn card_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Theme „{name}“"),
        Locale::En => format!("Theme “{name}”"),
    }
}

/// `name`: the conversation it goes to.
pub fn send_started(name: &str) -> String {
    match get() {
        Locale::De => format!("Theme wird an {name} gesendet."),
        Locale::En => format!("Sending the theme to {name}."),
    }
}

/// `why`: a sentence of its own.
pub fn send_failed(name: &str, why: &str) -> String {
    match get() {
        Locale::De => format!("Das Theme an {name} wurde nicht gesendet. {why}"),
        Locale::En => format!("The theme was not sent to {name}. {why}"),
    }
}

/// "„{name}“ angewendet."
pub fn notice_applied(name: &str) -> String {
    match get() {
        Locale::De => format!("„{name}“ angewendet."),
        Locale::En => format!("“{name}” applied."),
    }
}

/// "Theme „{name}“ löschen?"
pub fn delete_title(name: &str) -> String {
    match get() {
        Locale::De => format!("Theme „{name}“ löschen?"),
        Locale::En => format!("Delete theme “{name}”?"),
    }
}
