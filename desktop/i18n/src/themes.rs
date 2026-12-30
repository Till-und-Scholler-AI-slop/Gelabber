//! Themes (web/src/i18n/catalogs/themes.ts): the gallery and editor
//! (Einstellungen → Themes), the theme sync's messages and the small
//! preview of the app. Gelabber's own presets are named in the
//! interface's language; the other presets' names (Nord, Catppuccin) are
//! proper names and stay as they are, and custom themes keep their own.

use crate::{Locale, get};

crate::strings! {
    color_shade = "Sättigung und Helligkeit" | "Saturation and brightness";
    color_hue = "Farbton" | "Hue";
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
    filter_own = "Eigene" | "Custom";

    preset_dark = "Gelabber Dunkel" | "Gelabber Dark";
    preset_light = "Gelabber Hell" | "Gelabber Light";
    preset_light_dark_sidebars = "Gelabber Zweifarbig" | "Gelabber Two-tone";
    preset_high_contrast_light = "Hoher Kontrast hell" | "High contrast light";
    preset_high_contrast_dark = "Hoher Kontrast dunkel" | "High contrast dark";

    // Gradients in the editor (GEL-229).
    gradient_background = "Hintergrund" | "Background";
    gradient_sidebar = "Seitenleisten" | "Sidebars";
    gradient_accent = "Akzent" | "Accent";
    gradient_angle_0 = "Oben" | "Up";
    gradient_angle_45 = "Oben rechts" | "Up and right";
    gradient_angle_90 = "Rechts" | "Right";
    gradient_angle_135 = "Unten rechts" | "Down and right";
    gradient_angle_180 = "Unten" | "Down";
    gradient_high_contrast = "Bei hohem Kontrast ohne Verlauf." | "No gradient with high contrast.";
    gradient_blocked = "Noch nicht lesbar genug zum Speichern." | "Not readable enough to save yet.";

    // The system asks for more contrast (GEL-248).
    contrast_hint_text = "Dein Gerät nutzt hohen Kontrast." | "Your device uses high contrast.";
    contrast_hint_dismiss = "Nicht jetzt" | "Not now";

    gallery_empty = "Noch kein eigenes Theme" | "No theme of your own yet";
    system_name = "System" | "System";

    /// The desktop's own colours as a theme, on this device only.
    desktop_name = "Farben deines Desktops" | "Your desktop’s colours";
    /// Its source: the KDE colour scheme's colours.
    system_source_kde = "KDE-Farben" | "KDE colours";
    /// Its source: Gelabber's light or dark with the desktop's accent.
    system_source_accent = "Akzentfarbe des Geräts" | "Your device’s accent colour";

    device_label = "Eigenes Theme auf diesem Gerät" | "Separate theme on this device";
    server_accents_label = "Akzentfarben von Servern" | "Server accent colours";

    /// A copy of the theme in use, open in the editor.
    action_new = "Eigenes Theme erstellen" | "Create your own theme";
    /// In a theme's menu: a copy of it, open in the editor.
    action_copy = "Kopieren" | "Copy";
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
    discard_pending_title = "Lokale Änderung verwerfen?" | "Discard local change?";
    discard_pending_message = "Danach gilt wieder das Theme deines Kontos."
        | "Your account’s theme applies again.";

    workbench_new_theme = "Neues Theme" | "New theme";
    contrast_fix = "Kontraste verbessern" | "Improve contrast";
    editor_title = "Eigenes Theme" | "Your own theme";
    editor_menu = "Weitere Aktionen" | "More actions";
    editor_gradients = "Verläufe" | "Gradients";
    gradient_second = "Zweite Farbe" | "Second colour";
    gradient_direction = "Richtung" | "Direction";
    editor_name = "Name" | "Name";
    editor_mode = "Modus" | "Mode";
    editor_style = "Stil" | "Style";
    editor_colors = "Alle Farben" | "All colours";
    editor_sidebars = "Eigene Textfarben für Seitenleisten" | "Separate text colours for sidebars";
    editor_save = "Speichern und anwenden" | "Save and apply";
    draft_discard_title = "Ungespeicherten Theme-Entwurf verwerfen?" | "Discard unsaved theme draft?";
    draft_discard_message = "Deine Änderungen an diesem Theme gehen verloren."
        | "Your changes to this theme will be lost.";
    draft_discard = "Verwerfen" | "Discard";

    footnote_credit = "Paletten nach <link>Omarchy</link>, für Gelabber angepasst."
        | "Palettes based on <link>Omarchy</link>, adapted for Gelabber.";

    error_file_too_large = "Höchstens 64 KiB." | "64 KiB at most.";
    error_invalid_json = "Das ist keine Theme-Datei." | "This is not a theme file.";
    error_invalid_format = "Diese Theme-Datei passt nicht zu dieser Version."
        | "This theme file does not fit this version.";
    error_too_many = "Du kannst höchstens 50 eigene Themes speichern." | "You can save up to 50 custom themes.";
    error_unavailable = "Das ausgewählte Theme ist nicht mehr verfügbar."
        | "The selected theme is no longer available.";
    error_server_format = "Unbekanntes Theme-Format vom Server." | "Unknown theme format from the server.";
    error_load_failed = "Themes konnten nicht geladen werden. Bitte erneut versuchen."
        | "Themes could not be loaded. Please try again.";
    error_conflict = "Auf einem anderen Gerät geändert. Deine Änderung anwenden?"
        | "Changed on another device. Apply your change?";
    error_offline = "Hier gespeichert, noch nicht im Konto." | "Saved here, not in your account yet.";

    // The small picture of the app on every theme card.
    preview_games = "spiele" | "games";
    preview_general = "allgemein" | "general";
    preview_living_room = "Wohnzimmer" | "Living room";
    preview_question = "Wer ist heute Abend dabei?" | "Who’s in tonight?";
    preview_you = "Du" | "You";
    preview_you_initials = "D" | "Y";
    preview_answer = "Bin im Wohnzimmer." | "I’m in the living room.";
    preview_composer = "Nachricht an #allgemein" | "Message #general";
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

/// The button that opens the menu of the theme `name`.
pub fn menu_label(name: &str) -> String {
    match get() {
        Locale::De => format!("Aktionen für „{name}“"),
        Locale::En => format!("Actions for “{name}”"),
    }
}

/// Under the switch for this device's own theme while it is on; `name`:
/// the account's theme.
pub fn device_on(name: &str) -> String {
    match get() {
        Locale::De => format!("Dein Konto behält „{name}“."),
        Locale::En => format!("Your account keeps “{name}”."),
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
