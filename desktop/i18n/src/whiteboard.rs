//! The server's whiteboard (the `whiteboard.*` texts of
//! web/src/i18n/catalogs/servers.ts, GEL-284).

use crate::{Locale, get};

crate::strings! {
    title = "Whiteboard" | "Whiteboard";
    load_failed = "Whiteboard nicht geladen" | "Whiteboard not loaded";
    rest = "Der Rest des Whiteboards wird geladen …" | "Loading the rest of the whiteboard…";
    clear = "Leeren" | "Clear";
    clear_title = "Whiteboard leeren?" | "Clear the whiteboard?";
    clear_message = "Löscht alles für alle. Lässt sich nicht rückgängig machen."
        | "Deletes everything for everyone. This can’t be undone.";
    not_cleared = "Whiteboard nicht geleert." | "Whiteboard not cleared.";
    close = "Whiteboard schließen" | "Close whiteboard";
    full = "Das Whiteboard ist voll. Lösche etwas, um weiterzuzeichnen."
        | "The whiteboard is full. Delete something to go on drawing.";
    read_only = "Du kannst hier nicht zeichnen." | "You can’t draw here.";
    not_saved = "Nicht gespeichert." | "Not saved.";
    element_gone = "Das ist nicht mehr auf dem Whiteboard." | "This is no longer on the whiteboard.";
    tools = "Werkzeuge" | "Tools";
    tool_move = "Verschieben" | "Move";
    tool_pen = "Stift" | "Pen";
    tool_note = "Notiz" | "Note";
    tool_rect = "Rechteck" | "Rectangle";
    tool_arrow = "Pfeil" | "Arrow";
    tool_eraser = "Radierer" | "Eraser";
    colors = "Farbe" | "Colour";
    color_text = "Textfarbe" | "Text colour";
    color_accent = "Akzentfarbe" | "Accent colour";
    color_red = "Rot" | "Red";
    color_amber = "Bernstein" | "Amber";
    color_green = "Grün" | "Green";
    color_blue = "Blau" | "Blue";
    color_violet = "Violett" | "Violet";
    sizes = "Strichstärke" | "Line width";
    size_s = "Dünn" | "Thin";
    size_m = "Mittel" | "Medium";
    size_l = "Dick" | "Thick";
    undo = "Rückgängig" | "Undo";
    redo = "Wiederholen" | "Redo";
    more = "Mehr" | "More";
    zoom = "Zoom" | "Zoom";
    zoom_out = "Verkleinern" | "Zoom out";
    zoom_in = "Vergrößern" | "Zoom in";
    show_all = "Alles zeigen" | "Show all";
    note_text = "Text der Notiz" | "Text of the note";
}

pub fn elements(count: usize) -> String {
    match (get(), count) {
        (Locale::De, 1) => "Whiteboard, 1 Element".into(),
        (Locale::De, _) => format!("Whiteboard, {count} Elemente"),
        (Locale::En, 1) => "Whiteboard, 1 element".into(),
        (Locale::En, _) => format!("Whiteboard, {count} elements"),
    }
}

pub fn percent(percent: i32) -> String {
    match get() {
        Locale::De => format!("{percent} %"),
        Locale::En => format!("{percent}%"),
    }
}

pub fn zoom_reset(percent: i32) -> String {
    match get() {
        Locale::De => format!("{percent} %, auf 100 % setzen"),
        Locale::En => format!("{percent}%, set to 100%"),
    }
}

/// How a note is read out; `name` is unknown for a deleted account.
pub fn note_of(name: Option<&str>, text: &str) -> String {
    match (get(), name) {
        (Locale::De, Some(name)) => format!("Notiz von {name}: {text}"),
        (Locale::En, Some(name)) => format!("Note by {name}: {text}"),
        (Locale::De, None) => format!("Notiz: {text}"),
        (Locale::En, None) => format!("Note: {text}"),
    }
}
