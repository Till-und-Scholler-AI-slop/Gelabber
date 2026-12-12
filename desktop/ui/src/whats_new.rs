//! "Neu in Gelabber" (GEL-286): what changed for members, per version, in
//! German and English. The web client ships the same file
//! (web/src/whatsNew/notes.json); the release writes the coming version's
//! text into the update manifest as well (`whatsNew`, [`Localized`]).

use std::sync::OnceLock;

use semver::Version;
use serde::{Deserialize, Deserializer};

/// A member-facing text in both languages.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Localized {
    pub de: String,
    pub en: String,
}

impl Localized {
    /// The text in the language the interface shows now.
    pub fn current(&self) -> &str {
        match gelabber_i18n::get() {
            gelabber_i18n::Locale::De => &self.de,
            gelabber_i18n::Locale::En => &self.en,
        }
    }
}

/// One version's text.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Entry {
    #[serde(deserialize_with = "version")]
    pub version: Version,
    #[serde(flatten)]
    pub text: Localized,
}

fn version<'de, D: Deserializer<'de>>(d: D) -> Result<Version, D::Error> {
    let text = String::deserialize(d)?;
    Version::parse(&text).map_err(serde::de::Error::custom)
}

/// `notes.json` read into entries, newest first; empty when it does not
/// parse, so a broken file costs the notes and not the app.
fn parse(json: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = serde_json::from_str(json).unwrap_or_default();
    entries.sort_by(|a, b| b.version.cmp(&a.version));
    entries
}

/// The entries this build ships, newest first.
pub fn entries() -> &'static [Entry] {
    static ENTRIES: OnceLock<Vec<Entry>> = OnceLock::new();
    ENTRIES.get_or_init(|| parse(include_str!("../../../web/src/whatsNew/notes.json")))
}

/// The entries newer than `last_seen` and not newer than `current`, newest
/// first. Without `last_seen` (a fresh install, or the first version that
/// keeps it) there are none: that start only sets the baseline.
pub fn unseen<'a>(entries: &'a [Entry], last_seen: Option<&str>, current: &str) -> Vec<&'a Entry> {
    let parse = |v: &str| Version::parse(v).ok();
    let (Some(seen), Some(current)) = (last_seen.and_then(parse), parse(current)) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|e| e.version > seen && e.version <= current)
        .collect()
}

/// Takes the notice after an update: the newest entry `seen` has not seen
/// up to `current`, and `seen` moves on to `current` unless it is already
/// there or further (a downgrade keeps it, so going back up shows nothing
/// twice).
pub fn take<'a>(
    seen: &mut Option<String>,
    entries: &'a [Entry],
    current: &str,
) -> Option<&'a Entry> {
    let newest = unseen(entries, seen.as_deref(), current).first().copied();
    let parse = |v: &str| Version::parse(v).ok();
    let behind = match (seen.as_deref().and_then(parse), parse(current)) {
        (Some(seen), Some(current)) => seen < current,
        (None, Some(_)) => true,
        (_, None) => false,
    };
    if behind {
        *seen = Some(current.to_owned());
    }
    newest
}

#[cfg(test)]
mod tests {
    use gelabber_i18n::{Locale, on_this_thread};

    use super::*;

    fn entries() -> Vec<Entry> {
        parse(
            r#"[
                {"version": "0.17.0", "de": "Siebzehn", "en": "Seventeen"},
                {"version": "0.19.0", "de": "Neunzehn", "en": "Nineteen"},
                {"version": "0.18.0", "de": "Achtzehn", "en": "Eighteen"}
            ]"#,
        )
    }

    fn versions(found: &[&Entry]) -> Vec<String> {
        found.iter().map(|e| e.version.to_string()).collect()
    }

    #[test]
    fn the_shipped_notes_parse_and_say_something_in_both_languages() {
        let shipped = super::entries();
        assert!(!shipped.is_empty());
        for entry in shipped {
            assert!(!entry.text.de.trim().is_empty(), "{}", entry.version);
            assert!(!entry.text.en.trim().is_empty(), "{}", entry.version);
        }
    }

    #[test]
    fn a_broken_file_is_no_notes() {
        assert_eq!(parse("kaputt"), []);
        assert_eq!(parse(r#"[{"version": "neu", "de": "a", "en": "b"}]"#), []);
        assert_eq!(parse(r#"[{"version": "0.17.0", "de": "a"}]"#), []);
    }

    #[test]
    fn the_text_follows_the_language() {
        let text = Localized {
            de: "Hallo".into(),
            en: "Hello".into(),
        };
        let _de = on_this_thread(Locale::De);
        assert_eq!(text.current(), "Hallo");
        let _en = on_this_thread(Locale::En);
        assert_eq!(text.current(), "Hello");
    }

    #[test]
    fn unseen_are_the_versions_since_the_last_seen_up_to_this_one_newest_first() {
        let all = entries();
        assert_eq!(
            versions(&unseen(&all, Some("0.16.2"), "0.18.0")),
            ["0.18.0", "0.17.0"]
        );
        assert_eq!(
            versions(&unseen(&all, Some("0.17.0"), "0.19.0")),
            ["0.19.0", "0.18.0"]
        );
        // A fresh install, the same version, a downgrade: none.
        assert_eq!(unseen(&all, None, "0.19.0"), Vec::<&Entry>::new());
        assert_eq!(unseen(&all, Some("0.18.0"), "0.18.0"), Vec::<&Entry>::new());
        assert_eq!(unseen(&all, Some("0.19.0"), "0.17.0"), Vec::<&Entry>::new());
    }

    #[test]
    fn a_fresh_install_shows_nothing_and_keeps_its_version() {
        let all = entries();
        let mut seen = None;
        assert_eq!(take(&mut seen, &all, "0.18.0"), None);
        assert_eq!(seen.as_deref(), Some("0.18.0"));
        let mut garbled = Some("gestern".to_owned());
        assert_eq!(take(&mut garbled, &all, "0.18.0"), None);
        assert_eq!(garbled.as_deref(), Some("0.18.0"));
    }

    #[test]
    fn an_update_shows_its_version_once() {
        let all = entries();
        let mut seen = Some("0.17.0".to_owned());
        let shown = take(&mut seen, &all, "0.18.0").map(|e| e.version.to_string());
        assert_eq!(shown.as_deref(), Some("0.18.0"));
        assert_eq!(seen.as_deref(), Some("0.18.0"));
        assert_eq!(take(&mut seen, &all, "0.18.0"), None);
    }

    #[test]
    fn a_jump_over_versions_shows_the_newest() {
        let all = entries();
        let mut seen = Some("0.16.0".to_owned());
        let shown = take(&mut seen, &all, "0.19.0").map(|e| e.version.to_string());
        assert_eq!(shown.as_deref(), Some("0.19.0"));
        assert_eq!(seen.as_deref(), Some("0.19.0"));
    }

    #[test]
    fn a_version_without_notes_shows_nothing_but_counts_as_seen() {
        let all = entries();
        let mut seen = Some("0.19.0".to_owned());
        assert_eq!(take(&mut seen, &all, "0.19.1"), None);
        assert_eq!(seen.as_deref(), Some("0.19.1"));
    }

    #[test]
    fn a_downgrade_shows_nothing_and_keeps_the_newer_version() {
        let all = entries();
        let mut seen = Some("0.19.0".to_owned());
        assert_eq!(take(&mut seen, &all, "0.18.0"), None);
        assert_eq!(seen.as_deref(), Some("0.19.0"));
        // Back up to 0.19.0: seen already.
        assert_eq!(take(&mut seen, &all, "0.19.0"), None);
    }
}
