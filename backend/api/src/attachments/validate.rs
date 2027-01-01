//! Type and size limits for chat attachments. Field codes match the rest
//! of the API; the client mirrors them in `web/src/messages/rules.ts`.

pub use crate::auth::validate::finish;
use crate::error::FieldErrors;

const MIB: i64 = 1024 * 1024;

/// The largest file and the largest message, all its files together, in
/// bytes (GEL-614). The operator sets the file (`API_ATTACHMENT_MAX_MB`);
/// the message follows so that one file of that size always fits. The
/// clients read both from `GET /api/me/upload-quota`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachmentLimits {
    file: i64,
    message: i64,
}

impl AttachmentLimits {
    /// Without the setting: 25 MiB a file, 100 MiB a message.
    pub const DEFAULT_FILE_MB: u64 = 25;
    /// 1 GiB: the desktop app holds a download in memory before saving it.
    pub const FILE_MB_MAX: u64 = 1024;
    const MESSAGE_FLOOR: i64 = 100 * MIB;

    /// `mb` is at most [`Self::FILE_MB_MAX`]; the config refuses more.
    pub fn from_file_mb(mb: u64) -> Self {
        let file = mb.min(Self::FILE_MB_MAX) as i64 * MIB;
        Self {
            file,
            message: file.max(Self::MESSAGE_FLOOR),
        }
    }

    pub fn file(self) -> i64 {
        self.file
    }

    pub fn message(self) -> i64 {
        self.message
    }
}

impl Default for AttachmentLimits {
    fn default() -> Self {
        Self::from_file_mb(Self::DEFAULT_FILE_MB)
    }
}

pub const FILENAME_MAX: usize = 255;
/// Files per message (issue #255). A constant, not configuration: the
/// clients mirror it and would otherwise disagree.
pub const ATTACHMENTS_MAX: usize = 10;

/// The type of every file outside [`KNOWN_TYPES`] (GEL-305): only ever a
/// download.
pub const OTHER_TYPE: &str = "application/octet-stream";

/// The types kept as declared; `sniff` checks the file against them. HTML,
/// SVG and XML stay out: they could run script if a browser showed them.
/// Source code and other plain text is stored as `text/plain`; the file
/// name keeps its extension.
const KNOWN_TYPES: &[&str] = &[
    "image/jpeg",
    "image/png",
    "image/gif",
    "image/webp",
    // Android camera photos (#574): kept as a plain file, never shown
    // inline (no HEIF decoder), see `is_image`.
    "image/heic",
    "image/heif",
    // The same for AVIF: `image` decodes it only with dav1d (GEL-346).
    "image/avif",
    "application/pdf",
    "text/plain",
    "text/markdown",
    "text/csv",
    "application/json",
    "application/zip",
    "application/gzip",
    "application/x-tar",
    "application/x-7z-compressed",
    "audio/mpeg",
    "audio/wav",
    "audio/ogg",
    "audio/flac",
    "audio/mp4",
    "audio/aac",
    "audio/webm",
    "video/mp4",
    "video/webm",
    "video/quicktime",
];

/// Names browsers and systems use for a known type.
fn canonical(value: &str) -> &str {
    match value {
        "image/jpg" | "image/pjpeg" => "image/jpeg",
        "audio/mp3" | "audio/x-mpeg" => "audio/mpeg",
        "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => "audio/wav",
        "audio/x-flac" => "audio/flac",
        "audio/x-m4a" | "audio/m4a" => "audio/mp4",
        "audio/x-aac" => "audio/aac",
        "application/x-zip-compressed" | "application/x-zip" => "application/zip",
        "application/x-gzip" | "application/x-tgz" => "application/gzip",
        "text/x-markdown" => "text/markdown",
        other => other,
    }
}

/// The pictures clients show. Only they take an alt text.
pub const IMAGE_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/gif", "image/webp"];

pub fn is_image(content_type: &str) -> bool {
    IMAGE_TYPES.contains(&content_type)
}

/// Shown in the page rather than saved: pictures and the media players.
pub fn is_inline(content_type: &str) -> bool {
    is_image(content_type)
        || content_type.starts_with("video/")
        || content_type.starts_with("audio/")
}

/// Text types are served as plain text, whatever they hold.
pub fn is_text(content_type: &str) -> bool {
    content_type.starts_with("text/") || content_type == "application/json"
}

pub fn filename(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    let trimmed = raw.trim();
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    // Characters that turn the reading direction would show "x<RLO>fdp.exe"
    // as "xexe.pdf"; the name must show its real extension (GEL-305).
    let name = name.replace(
        |c| matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'),
        "",
    );
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        errors.insert("filename", "required");
        return None;
    }
    if name.chars().count() > FILENAME_MAX {
        errors.insert("filename", "too_long");
        return None;
    }
    if name.chars().any(char::is_control) {
        errors.insert("filename", "invalid");
        return None;
    }
    Some(name.to_owned())
}

/// The type to store: a known one, else [`OTHER_TYPE`].
pub fn content_type(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    let value = raw.trim().to_ascii_lowercase();
    let value = value.split(';').next().unwrap_or("").trim().to_owned();
    if value.is_empty() {
        errors.insert("content_type", "required");
        return None;
    }
    let value = canonical(&value);
    let known = KNOWN_TYPES.contains(&value);
    Some(if known { value } else { OTHER_TYPE }.to_owned())
}

pub fn size(raw: i64, limits: AttachmentLimits, errors: &mut FieldErrors) -> Option<i64> {
    if raw <= 0 {
        errors.insert("size", "required");
        return None;
    }
    if raw > limits.file() {
        errors.insert("size", "too_long");
        return None;
    }
    Some(raw)
}

pub fn attachment_ids(raw: &[uuid::Uuid], errors: &mut FieldErrors) -> Option<Vec<uuid::Uuid>> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for id in raw {
        if !seen.insert(*id) {
            errors.insert("attachment_ids", "invalid");
            return None;
        }
        out.push(*id);
    }
    if out.len() > ATTACHMENTS_MAX {
        errors.insert("attachment_ids", "too_long");
        return None;
    }
    Some(out)
}

/// Alt text of a picture (#575): as long as Discord's, a little shorter.
pub const DESCRIPTION_MAX: usize = 1000;

/// Alt texts by attachment id, as a send or an edit names them: trimmed,
/// line breaks as `\n`, empty or `null` for none. Same rules as message
/// content: no control characters besides line breaks and tabs.
pub fn descriptions(
    raw: &std::collections::BTreeMap<uuid::Uuid, Option<String>>,
    errors: &mut FieldErrors,
) -> Option<Vec<(uuid::Uuid, Option<String>)>> {
    if raw.len() > ATTACHMENTS_MAX {
        errors.insert("attachment_descriptions", "too_long");
        return None;
    }
    let mut out = Vec::with_capacity(raw.len());
    for (id, text) in raw {
        let text = text
            .as_deref()
            .map(|t| {
                t.replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .trim()
                    .to_owned()
            })
            .filter(|t| !t.is_empty());
        if let Some(t) = &text {
            if t.chars().count() > DESCRIPTION_MAX {
                errors.insert("attachment_descriptions", "too_long");
                return None;
            }
            if t.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
                errors.insert("attachment_descriptions", "invalid");
                return None;
            }
        }
        out.push((*id, text));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn run<T>(f: impl FnOnce(&mut FieldErrors) -> Option<T>) -> (Option<T>, FieldErrors) {
        let mut errors = FieldErrors::new();
        let value = f(&mut errors);
        (value, errors)
    }

    #[test]
    fn filename_strips_paths_and_rejects_junk() {
        assert_eq!(
            run(|e| filename("  photos/cat.png  ", e)).0.as_deref(),
            Some("cat.png")
        );
        assert_eq!(
            run(|e| filename("..", e)).1.get("filename"),
            Some(&"required")
        );
        assert_eq!(
            run(|e| filename(&"x".repeat(FILENAME_MAX + 1), e))
                .1
                .get("filename"),
            Some(&"too_long")
        );
        assert_eq!(
            run(|e| filename("a\0b.jpg", e)).1.get("filename"),
            Some(&"invalid")
        );
        // Shown as "Rechnungexe.pdf" with the override in it.
        assert_eq!(
            run(|e| filename("Rechnung\u{202E}fdp.exe", e)).0.as_deref(),
            Some("Rechnungfdp.exe")
        );
        assert_eq!(
            run(|e| filename("\u{2067}\u{2069}", e)).1.get("filename"),
            Some(&"required")
        );
    }

    #[test]
    fn known_types_are_kept_and_all_others_are_a_download() {
        assert_eq!(
            run(|e| content_type("image/PNG; charset=binary", e))
                .0
                .as_deref(),
            Some("image/png")
        );
        assert_eq!(
            run(|e| content_type("  ", e)).1.get("content_type"),
            Some(&"required")
        );
        assert_eq!(
            run(|e| content_type("audio/x-m4a", e)).0.as_deref(),
            Some("audio/mp4")
        );
        assert_eq!(
            run(|e| content_type("image/avif", e)).0.as_deref(),
            Some("image/avif")
        );
        assert!(!is_inline("image/avif"));
        for other in [
            "application/x-msdownload",
            "video/x-matroska",
            "text/html",
            "text/xml",
            "image/svg+xml",
            "application/xhtml+xml",
            "application/octet-stream",
            "unsinn",
        ] {
            assert_eq!(
                run(|e| content_type(other, e)).0.as_deref(),
                Some(OTHER_TYPE),
                "{other}"
            );
        }
        assert!(!is_inline(OTHER_TYPE) && !is_text(OTHER_TYPE));
    }

    #[test]
    fn size_bounds() {
        let limits = AttachmentLimits::default();
        let max = 25 * MIB;
        assert_eq!(run(|e| size(1, limits, e)).0, Some(1));
        assert_eq!(run(|e| size(max, limits, e)).0, Some(max));
        assert_eq!(run(|e| size(0, limits, e)).1.get("size"), Some(&"required"));
        assert_eq!(
            run(|e| size(max + 1, limits, e)).1.get("size"),
            Some(&"too_long")
        );
        let larger = AttachmentLimits::from_file_mb(100);
        assert_eq!(run(|e| size(90 * MIB, larger, e)).0, Some(90 * MIB));
    }

    #[test]
    fn one_file_of_the_largest_size_always_fits_a_message() {
        let default = AttachmentLimits::default();
        assert_eq!((default.file(), default.message()), (25 * MIB, 100 * MIB));
        let small = AttachmentLimits::from_file_mb(5);
        assert_eq!((small.file(), small.message()), (5 * MIB, 100 * MIB));
        let large = AttachmentLimits::from_file_mb(500);
        assert_eq!((large.file(), large.message()), (500 * MIB, 500 * MIB));
    }

    #[test]
    fn descriptions_are_trimmed_capped_and_clean() {
        use std::collections::BTreeMap;
        let a = uuid::Uuid::from_u128(1);
        let b = uuid::Uuid::from_u128(2);
        let one = |t: Option<&str>| BTreeMap::from([(a, t.map(str::to_owned))]);
        assert_eq!(
            run(|e| descriptions(&one(Some("  Fehler\r\n413 ")), e)).0,
            Some(vec![(a, Some("Fehler\n413".into()))])
        );
        assert_eq!(
            run(|e| descriptions(&one(Some("   ")), e)).0,
            Some(vec![(a, None)])
        );
        assert_eq!(
            run(|e| descriptions(&one(None), e)).0,
            Some(vec![(a, None)])
        );
        let long = "ä".repeat(DESCRIPTION_MAX);
        assert!(run(|e| descriptions(&one(Some(&long)), e)).0.is_some());
        let longer = "ä".repeat(DESCRIPTION_MAX + 1);
        assert_eq!(
            run(|e| descriptions(&one(Some(&longer)), e))
                .1
                .get("attachment_descriptions"),
            Some(&"too_long")
        );
        assert_eq!(
            run(|e| descriptions(&one(Some("a\u{7}b")), e))
                .1
                .get("attachment_descriptions"),
            Some(&"invalid")
        );
        let two = BTreeMap::from([(a, None), (b, Some("x".into()))]);
        assert_eq!(run(|e| descriptions(&two, e)).0.map(|d| d.len()), Some(2));
    }

    #[test]
    fn attachment_ids_cap_and_dedup() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        assert_eq!(
            run(|e| attachment_ids(&[a], e)).0.as_deref(),
            Some(&[a][..])
        );
        assert_eq!(
            run(|e| attachment_ids(&[a, b], e)).0.map(|ids| ids.len()),
            Some(2)
        );
        let eleven: Vec<Uuid> = (0..=ATTACHMENTS_MAX as u128).map(Uuid::from_u128).collect();
        assert_eq!(
            run(|e| attachment_ids(&eleven, e)).1.get("attachment_ids"),
            Some(&"too_long")
        );
        assert_eq!(
            run(|e| attachment_ids(&[a, a], e)).1.get("attachment_ids"),
            Some(&"invalid")
        );
    }
}
