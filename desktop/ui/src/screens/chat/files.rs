//! Which files a message takes (messages/rules.ts `validateAttachment`,
//! `validateAttachmentSet`, `inferContentType`; Composer.tsx `addFiles`;
//! messages/clipboard.ts for pasted pictures), mirroring the API's checks.

use gelabber_client::{AttachmentLimits, OutgoingFile};

/// `FILENAME_MAX`, `ATTACHMENTS_MAX`; the sizes are the server's
/// [`AttachmentLimits`] (GEL-614).
const FILENAME_MAX: usize = 255;
const ATTACHMENTS_MAX: usize = 10;

/// Source code and other text: stored as text/plain, the name keeps the
/// extension. HTML, SVG and XML are deliberately absent: they are only ever a
/// download, never a preview.
const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "log", "ini", "cfg", "conf", "toml", "yaml", "yml", "env", "rs", "py", "js", "mjs",
    "cjs", "ts", "tsx", "jsx", "c", "h", "cc", "cpp", "hpp", "cs", "java", "kt", "go", "rb", "php",
    "swift", "lua", "sh", "bash", "zsh", "fish", "ps1", "sql", "css", "scss", "diff", "patch",
    "nix", "zig", "hs", "ex", "exs", "dart", "r", "pl", "vue", "svelte", "gradle", "lock",
];

/// `inferContentType`: the type to declare for a file of this name. A type
/// the API does not know is attached like any and only ever a download
/// (GEL-305).
fn content_type(name: &str) -> &'static str {
    let ext = match name.rsplit_once('.') {
        Some((_, ext)) => ext.to_lowercase(),
        None => String::new(),
    };
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        "pdf" => "application/pdf",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "tar" => "application/x-tar",
        "7z" => "application/x-7z-compressed",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "weba" => "audio/webm",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        other if TEXT_EXTENSIONS.contains(&other) => "text/plain",
        _ => "application/octet-stream",
    }
}

/// `validateAttachment`: the field and code the API would give, or `None`.
pub fn validate_attachment(
    file: &OutgoingFile,
    limits: AttachmentLimits,
) -> Option<(&'static str, &'static str)> {
    let name = file
        .filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .trim();
    if name.is_empty() {
        return Some(("filename", "required"));
    }
    if name.chars().count() > FILENAME_MAX {
        return Some(("filename", "too_long"));
    }
    let size = file.data.len();
    if size == 0 {
        return Some(("size", "required"));
    }
    if size as u64 > limits.file {
        return Some(("size", "too_long"));
    }
    None
}

/// `extensionOf` (messages/fileName.ts): the extension with its dot, ""
/// without one: short, with a letter ("v1.2" has none) and after a name
/// (".gitignore" has none).
pub(super) fn extension(name: &str) -> &str {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return "";
    };
    let short = (1..=10).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric());
    if stem.is_empty() || !short || !ext.contains(|c: char| c.is_ascii_alphabetic()) {
        return "";
    }
    let tar = stem.len().checked_sub(4).filter(|at| {
        *at > 0
            && stem
                .get(*at..)
                .is_some_and(|tar| tar.eq_ignore_ascii_case(".tar"))
    });
    &name[tar.unwrap_or(stem.len())..]
}

/// Where the extension of a file called `name` starts, in characters.
pub fn stem_chars(name: &str) -> usize {
    name.chars().count() - extension(name).len()
}

/// `typedName`: what becomes of the name typed for a file called `current`,
/// or the field code. Without an extension it keeps the current one;
/// another one is the person's choice.
pub fn typed_name(current: &str, typed: &str) -> Result<String, &'static str> {
    // As the server's `filename`: characters that turn the reading
    // direction would hide the real extension (GEL-305).
    let plain = typed.replace(
        |c: char| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'),
        "",
    );
    let name = plain.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    let ext = extension(current);
    let name = if !ext.is_empty() && name != ext && extension(name).is_empty() {
        let stem = name.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
        format!("{stem}{ext}")
    } else {
        name.to_owned()
    };
    if ["", ".", "..", ext].contains(&name.as_str()) {
        return Err("required");
    }
    if name.chars().count() > FILENAME_MAX {
        return Err("too_long");
    }
    Ok(name)
}

/// `validateAttachmentSet`: one message's files together.
pub fn validate_attachment_set(
    sizes: &[usize],
    limits: AttachmentLimits,
) -> Option<(&'static str, &'static str)> {
    if sizes.len() > ATTACHMENTS_MAX {
        return Some(("attachment_ids", "too_long"));
    }
    if sizes.iter().sum::<usize>() as u64 > limits.message {
        return Some(("attachment_ids", "too_large"));
    }
    None
}

/// `addFiles`: adds `next` to `files`, leaving out invalid ones and what
/// would go over the message's limits; the note names every file left
/// out ("<name> ist leer.", "<name>: <reason>", "Nicht angehängt: a, b.
/// <reason>").
pub fn add_files(
    files: &mut Vec<OutgoingFile>,
    next: Vec<OutgoingFile>,
    limits: AttachmentLimits,
) -> Option<String> {
    let mut notes = Vec::new();
    let mut over: Vec<(String, Vec<String>)> = Vec::new();
    for candidate in next {
        // Whatever its name or type: an empty file says so (GEL-227).
        if candidate.data.is_empty() {
            notes.push(gelabber_i18n::chat::composer_empty(&candidate.filename));
            continue;
        }
        if let Some((field, code)) = validate_attachment(&candidate, limits) {
            notes.push(format!(
                "{}: {}",
                candidate.filename,
                crate::rules::attachment_message(field, code, limits)
            ));
            continue;
        }
        // A smaller file further on may still fit under the size limit.
        let mut sizes: Vec<usize> = files.iter().map(|f| f.data.len()).collect();
        sizes.push(candidate.data.len());
        if let Some((field, code)) = validate_attachment_set(&sizes, limits) {
            let reason = crate::rules::attachment_message(field, code, limits);
            match over.iter_mut().find(|(r, _)| *r == reason) {
                Some((_, names)) => names.push(candidate.filename),
                None => over.push((reason, vec![candidate.filename])),
            }
            continue;
        }
        files.push(candidate);
    }
    for (reason, names) in over {
        notes.push(gelabber_i18n::chat::composer_not_attached(
            &names.join(", "),
            &reason,
        ));
    }
    (!notes.is_empty()).then(|| notes.join(" "))
}

/// `textFile` (messages/textFile.ts): `text` as `message.txt`, UTF-8, line
/// breaks as "\n".
pub fn text_file(text: &str) -> OutgoingFile {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    OutgoingFile {
        filename: "message.txt".into(),
        content_type: "text/plain".into(),
        data: std::sync::Arc::new(text.into_bytes()),
        description: None,
        voice: None,
        spoiler: false,
    }
}

/// Where an attached file comes from.
pub enum Source {
    /// A file on the disk (chosen or dropped).
    Path(std::path::PathBuf),
    /// A picture pasted into the draft.
    Pasted(std::sync::Arc<egui::ColorImage>),
}

/// The files of [`load`] once they are read, and the notes for those left
/// out before reading.
pub type Loaded = (Vec<OutgoingFile>, Vec<String>);
pub type Loading = std::sync::Arc<parking_lot::Mutex<Option<Loaded>>>;

/// Reads `sources` on a worker thread; a file over `limits` by its size on
/// disk is named, not read, as is one that cannot be read, and folders are
/// named once, not opened.
pub fn load(
    ctx: &egui::Context,
    sources: Vec<Source>,
    now: chrono::DateTime<chrono::Utc>,
    limits: AttachmentLimits,
) -> Loading {
    let slot = Loading::default();
    let out = slot.clone();
    let ctx = ctx.clone();
    let work = move || {
        let unreadable = gelabber_i18n::chat::composer_unreadable;
        let mut files = Vec::new();
        let mut notes = Vec::new();
        let mut folder = false;
        for source in sources {
            match source {
                Source::Path(path) => {
                    let filename = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    match std::fs::metadata(&path) {
                        Ok(meta) if meta.len() > limits.file => notes.push(format!(
                            "{filename}: {}",
                            crate::rules::attachment_message("size", "too_long", limits)
                        )),
                        Ok(meta) if meta.is_dir() => folder = true,
                        // Only a file: a pipe would never end.
                        Ok(meta) if !meta.is_file() => notes.push(unreadable(&filename)),
                        Ok(_) => match std::fs::read(&path) {
                            Ok(data) => files.push(OutgoingFile {
                                content_type: content_type(&filename).into(),
                                filename,
                                data: std::sync::Arc::new(data),
                                description: None,
                                voice: None,
                                spoiler: false,
                            }),
                            Err(e) => {
                                tracing::warn!("attach: {e}");
                                notes.push(unreadable(&filename));
                            }
                        },
                        Err(e) => {
                            tracing::warn!("attach: {e}");
                            notes.push(unreadable(&filename));
                        }
                    }
                }
                Source::Pasted(image) => files.extend(pasted_image(&image, now)),
            }
        }
        if folder {
            notes.push(gelabber_i18n::chat::composer_folder().to_owned());
        }
        *out.lock() = Some((files, notes));
        ctx.request_repaint();
    };
    if let Err(e) = std::thread::Builder::new()
        .name("gelabber-attach".into())
        .spawn(work)
    {
        tracing::warn!("attach: no thread: {e}");
        *slot.lock() = Some((Vec::new(), Vec::new()));
    }
    slot
}

/// A pasted picture as a PNG file named like the web's
/// "Bild-20261105-143000.png".
pub fn pasted_image(
    image: &egui::ColorImage,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<OutgoingFile> {
    let [w, h] = image.resolution();
    let rgba: Vec<u8> = image
        .pixels()
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect();
    let buffer = image::RgbaImage::from_raw(w as u32, h as u32, rgba)?;
    let mut png = Vec::new();
    buffer
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(OutgoingFile {
        filename: format!(
            "{}.png",
            gelabber_i18n::chat::composer_pasted_image_name(
                &now.format("%Y%m%d-%H%M%S").to_string()
            )
        ),
        content_type: "image/png".into(),
        data: std::sync::Arc::new(png),
        description: None,
        voice: None,
        spoiler: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: usize = 1024 * 1024;
    const DEFAULT: AttachmentLimits = AttachmentLimits {
        file: 25 * 1024 * 1024,
        message: 100 * 1024 * 1024,
    };

    fn file(name: &str, size: usize) -> OutgoingFile {
        OutgoingFile {
            filename: name.into(),
            content_type: content_type(name).into(),
            data: std::sync::Arc::new(vec![1; size]),
            description: None,
            voice: None,
            spoiler: false,
        }
    }

    #[test]
    fn types_come_from_the_name() {
        assert_eq!(content_type("main.rs"), "text/plain");
        assert_eq!(content_type("Foto.JPG"), "image/jpeg");
        assert_eq!(content_type("a.mov"), "video/quicktime");
        assert_eq!(content_type("IMG_1.HEIC"), "image/heic");
        assert_eq!(content_type("bild.AVIF"), "image/avif");
    }

    /// GEL-307: the rule of messages/fileName.ts.
    #[test]
    fn a_typed_name_keeps_the_extension_unless_another_is_typed() {
        for (current, typed, name) in [
            ("foto.png", "Strand", Ok("Strand.png")),
            ("foto.png", "Strand.png", Ok("Strand.png")),
            ("foto.png", " Strand . ", Ok("Strand.png")),
            ("foto.png", "Strand.jpg", Ok("Strand.jpg")),
            ("foto.PNG", "Strand", Ok("Strand.PNG")),
            // A version, a date or a long word is no extension.
            ("plan.pdf", "Plan v1.2", Ok("Plan v1.2.pdf")),
            ("plan.pdf", "Stand.Donnerstags", Ok("Stand.Donnerstags.pdf")),
            ("plan.pdf", ".gitignore", Ok(".gitignore.pdf")),
            ("video.mp4", "Film", Ok("Film.mp4")),
            ("archiv.tar.gz", "Sicherung", Ok("Sicherung.tar.gz")),
            ("archiv.tar.gz", "Sicherung.zip", Ok("Sicherung.zip")),
            ("Makefile", "Bauplan", Ok("Bauplan")),
            ("Makefile", "Bauplan.", Ok("Bauplan.")),
            (".gitignore", "regeln", Ok("regeln")),
            // As the server takes it: no folders, no hidden characters.
            ("foto.png", "C:\\Bilder\\Strand.png", Ok("Strand.png")),
            ("foto.png", "a/b/Strand", Ok("Strand.png")),
            ("foto.png", "Stra\u{7}nd\n", Ok("Strand.png")),
            ("foto.png", "\u{202e}gnp\u{2066}.exe", Ok("gnp.exe")),
            ("foto.png", "", Err("required")),
            ("foto.png", "  ", Err("required")),
            ("foto.png", ".png", Err("required")),
            ("archiv.tar.gz", ".tar.gz", Err("required")),
            ("foto.png", "..", Err("required")),
            ("foto.png", "Bilder/", Err("required")),
            ("Makefile", ".", Err("required")),
        ] {
            assert_eq!(
                typed_name(current, typed),
                name.map(str::to_owned),
                "{typed:?} for {current}"
            );
        }
        // The limit counts characters, the extension with them.
        let long = "ä".repeat(251);
        assert_eq!(typed_name("a.png", &long), Ok(format!("{long}.png")));
        assert_eq!(typed_name("a.png", &format!("{long}ä")), Err("too_long"));
        assert_eq!(stem_chars("Fähre.tar.gz"), 5);
    }

    /// GEL-305: HTML, SVG and XML among them, so they are never shown as a
    /// picture or as a text preview.
    #[test]
    fn any_other_type_is_attached_as_a_plain_download() {
        let names = [
            "setup.exe",
            "brief.docx",
            "film.mkv",
            "seite.html",
            "logo.svg",
            "daten.xml",
            "notiz.xyz",
            "Makefile",
        ];
        let mut files = Vec::new();
        let next = names.map(|name| file(name, 10)).to_vec();
        assert_eq!(add_files(&mut files, next, DEFAULT), None);
        assert_eq!(files.len(), names.len());
        for file in files {
            assert_eq!(
                file.content_type, "application/octet-stream",
                "{}",
                file.filename
            );
        }
    }

    #[test]
    fn a_file_the_api_refuses_is_named_with_its_reason() {
        let mut files = Vec::new();
        let note = add_files(
            &mut files,
            vec![file("leer.txt", 0), file("ok.txt", 10)],
            DEFAULT,
        );
        assert_eq!(note.as_deref(), Some("leer.txt ist leer."));
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content_type, "text/plain");
        let mut files = Vec::new();
        let note = add_files(&mut files, vec![file("gross.zip", 25 * MIB + 1)], DEFAULT);
        assert_eq!(
            note.as_deref(),
            Some("gross.zip: Die Datei ist zu groß (max. 25 MB).")
        );
    }

    /// One moved away before it was read; the others are attached.
    #[test]
    fn a_file_that_cannot_be_read_is_named() {
        let dir = std::env::temp_dir().join(format!("gelabber-unreadable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("da.txt"), "da").unwrap();
        let sources = ["da.txt", "weg.txt"].map(|name| Source::Path(dir.join(name)));
        let loading = load(
            &egui::Context::default(),
            sources.into(),
            chrono::Utc::now(),
            DEFAULT,
        );
        crate::app::testkit::eventually("the files", || loading.lock().is_some());
        std::fs::remove_dir_all(&dir).unwrap();
        let (files, notes) = loading.lock().take().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].filename, "da.txt");
        assert_eq!(notes, ["weg.txt konnte nicht gelesen werden."]);
    }

    /// GEL-614: the server's own limit decides, and the note names it.
    #[test]
    fn the_servers_limit_decides_and_is_named() {
        let larger = AttachmentLimits {
            file: 100 * MIB as u64,
            message: 100 * MIB as u64,
        };
        let mut files = Vec::new();
        let note = add_files(&mut files, vec![file("film.mp4", 90 * MIB)], larger);
        assert_eq!(note, None);
        assert_eq!(files.len(), 1);
        let note = add_files(
            &mut Vec::new(),
            vec![file("film.mp4", 100 * MIB + 1)],
            larger,
        );
        assert_eq!(
            note.as_deref(),
            Some("film.mp4: Die Datei ist zu groß (max. 100 MB).")
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let note = add_files(&mut Vec::new(), vec![file("film.mp4", 90 * MIB)], DEFAULT);
        assert_eq!(
            note.as_deref(),
            Some("film.mp4: The file is too large (max. 25 MB).")
        );
    }

    /// An empty file says so, whatever its name or type, before any
    /// upload; a folder is named once and not opened (GEL-227).
    #[test]
    fn empty_files_and_folders_are_left_out_with_their_reason() {
        let mut files = Vec::new();
        let note = add_files(
            &mut files,
            vec![file("notiz.xyz", 0), file("ok.txt", 1)],
            DEFAULT,
        );
        assert_eq!(note.as_deref(), Some("notiz.xyz ist leer."));
        assert_eq!(files.len(), 1);
        {
            let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
            let note = add_files(&mut Vec::new(), vec![file("leer.txt", 0)], DEFAULT);
            assert_eq!(note.as_deref(), Some("leer.txt is empty."));
        }

        let dir = std::env::temp_dir().join(format!("gelabber-attach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (one, two) = (dir.join("Fotos"), dir.join("Musik"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        std::fs::write(dir.join("leer.txt"), b"").unwrap();
        std::fs::write(dir.join("ok.txt"), b"hallo").unwrap();
        let ctx = egui::Context::default();
        let loading = load(
            &ctx,
            vec![
                Source::Path(one),
                Source::Path(dir.join("leer.txt")),
                Source::Path(two),
                Source::Path(dir.join("ok.txt")),
            ],
            chrono::Utc::now(),
            DEFAULT,
        );
        let (loaded, mut notes) = loop {
            if let Some(done) = loading.lock().take() {
                break done;
            }
            std::thread::yield_now();
        };
        let mut files = Vec::new();
        notes.extend(add_files(&mut files, loaded, DEFAULT));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            notes,
            [
                "Ordner können nicht angehängt werden. Häng die Dateien darin an.",
                "leer.txt ist leer.",
            ]
        );
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].filename, "ok.txt");
    }

    #[test]
    fn a_text_becomes_message_txt() {
        let file = text_file("Zeile 1\r\nZeile 2\rä");
        assert_eq!(file.filename, "message.txt");
        assert_eq!(file.content_type, "text/plain");
        assert_eq!(*file.data, "Zeile 1\nZeile 2\nä".as_bytes());
        assert!(file.description.is_none());
        assert_eq!(validate_attachment(&file, DEFAULT), None);
    }

    #[test]
    fn what_goes_over_the_messages_limits_is_left_out_together() {
        let mut files: Vec<OutgoingFile> = (0..9).map(|i| file(&format!("{i}.txt"), 1)).collect();
        let note = add_files(
            &mut files,
            vec![file("a.txt", 1), file("b.txt", 1), file("c.txt", 1)],
            DEFAULT,
        );
        assert_eq!(
            note.as_deref(),
            Some("Nicht angehängt: b.txt, c.txt. Höchstens 10 Dateien pro Nachricht.")
        );
        assert_eq!(files.len(), 10);
        // Over the total: a smaller one after a big one still fits.
        let mut files = vec![file("a.zip", 20 * 1024 * 1024); 4];
        let note = add_files(
            &mut files,
            vec![file("b.zip", 25 * 1024 * 1024), file("c.zip", 1024)],
            DEFAULT,
        );
        assert_eq!(
            note.as_deref(),
            Some("Nicht angehängt: b.zip. Alle Dateien zusammen sind zu groß (max. 100 MB).")
        );
        assert_eq!(files.len(), 5);
    }

    #[test]
    fn a_pasted_picture_becomes_a_named_png() {
        let image = egui::ColorImage::filled([2, 2], egui::Color32::RED);
        let now = "2026-11-05T14:30:00Z".parse().unwrap();
        let file = pasted_image(&image, now).expect("png");
        assert_eq!(file.filename, "Bild-20261105-143000.png");
        assert_eq!(validate_attachment(&file, DEFAULT), None);
        assert_eq!(
            crate::images::decode(&file.data).unwrap().resolution(),
            [2, 2]
        );
    }
}
