//! The rules of the app's texts (GEL-918), for every text of the catalogs
//! in both languages, those with parameters too: one word per thing, short
//! help, one form for errors and one punctuation. A message says what to
//! write instead. What has to break a rule is listed here with its reason.
//!
//! Names of settings, dialogs and buttons are texts as any other: these
//! rules read `desktop/i18n/src/<namespace>.rs`, so a new text is checked
//! as soon as it is there.

use std::collections::BTreeMap;
use std::path::Path;

use gelabber_i18n::{Locale, NAMESPACES};

/// What a text is allowed to do, and why.
type Reasons = &'static [(&'static str, &'static str)];

/// A word that is not used, and what stands instead.
struct Word {
    /// Whole words, in lower case; `*` at an end stands for any letters.
    not: &'static str,
    write: &'static str,
    /// Keys that keep it.
    but: Reasons,
}

const fn word(not: &'static str, write: &'static str) -> Word {
    Word {
        not,
        write,
        but: &[],
    }
}

const GERMAN: &[Word] = &[
    word("besitz übertragen", "Server übergeben"),
    word("anheften", "anpinnen"),
    word("angeheftet*", "angepinnt"),
    word("sprachaktivität", "Sprachaktivierung"),
    word("sprachübertragung", "Sprachaktivierung"),
    word("rauschunterdrückung", "Rauschfilter"),
    word("berechtigung*", "Recht"),
    word("stream*", "Live"),
    word("avatar*", "Profilbild"),
    word("mail", "E-Mail"),
    word("mails", "E-Mails"),
    word("dm", "Direktnachricht"),
    word("dms", "Direktnachrichten"),
    word("dm-liste", "Direktnachrichten"),
    Word {
        not: "registrieren",
        write: "Konto anlegen",
        but: GOOGLE,
    },
    word("abschalten", "ausschalten"),
    word("audit-log", "Verlauf"),
    word("afk*", "Kanal für Abwesende"),
    word("anprobieren", "Vorschau"),
    word("hierher holen", "Hierher wechseln"),
    word("leute holen", "Mitglieder anrufen"),
    word("betreiberbereich", "Betrieb"),
    word("nachlaufzeit", "Senden nach dem Loslassen"),
    word("dichte", "Abstände"),
    word("domain*", "Webseite"),
    word("upload*", "Datei oder Hochladen"),
    word("popup*", "Hinweis in der App"),
    word("nachschlagen", "Suche"),
    Word {
        not: "ptt",
        write: "Push-to-Talk",
        but: &[(
            "voice::controls_ptt_short",
            "the narrow call bar has no room for the word",
        )],
    },
];

const ENGLISH: &[Word] = &[
    word("transfer ownership", "transfer server"),
    word("noise suppression", "noise filter"),
    word("stream*", "Live"),
    word("avatar*", "profile picture"),
    word("e-mail*", "email"),
    word("dms", "direct messages"),
    word("audit log", "history"),
    Word {
        not: "ptt",
        write: "push to talk",
        but: &[(
            "voice::controls_ptt_short",
            "the narrow call bar has no room for the word",
        )],
    },
    word("popup*", "in-app notification"),
    word("look up", "search"),
];

/// Words of the machinery, in both languages. Only `diagnostics`, the
/// technical details, has them, and the search, which finds a setting by
/// them.
const TECHNICAL: &[Word] = &[
    word("rnnoise", "Rauschfilter, noise filter"),
    word("deepfilternet", "Rauschfilter, noise filter"),
    word("aec", "Echo entfernen, remove echo"),
    word("auto-gain", "Lautstärke angleichen, even out the volume"),
    word("bitrate", "Qualität, quality"),
    word("kbit*", "Qualität, quality"),
    word("kbps", "Qualität, quality"),
    word("sfu", "Server, server"),
    word("medienkern", "Gelabber"),
    word("portal", "Desktop, desktop"),
    Word {
        not: "webrtc*",
        write: "Einfach, Standard",
        but: TROUBLE,
    },
    Word {
        not: "codec*",
        write: "Bildformat, picture format",
        but: TROUBLE,
    },
    Word {
        not: "token*",
        write: "Sitzung, session",
        but: BOTS,
    },
];
const TECHNICAL_NAMESPACES: [&str; 2] = ["diagnostics", "settings_search"];

const GOOGLE: Reasons = &[(
    "auth::oidc_sign_up_with_google",
    "Google's rules for its button give the wording",
)];
const TROUBLE: Reasons = &[(
    "settings::media_trouble_codec",
    "who changes it in Fehlerbehebung was told this word",
)];
const BOTS: Reasons = &[
    (
        "server_settings::bots_",
        "programmers know a bot's token by this word",
    ),
    (
        "server_settings::bot_",
        "programmers know a bot's token by this word",
    ),
    (
        "server_settings::audit_server_bot_token",
        "as on the bot's page",
    ),
];

/// Longer than its kind allows.
const LONG: Reasons = &[
    (
        "auth::forgot_mail_sent",
        "keeps back whether the account exists",
    ),
    ("auth::consent_", "the law gives the words"),
    (
        "auth::login_account_deletion_due",
        "the date, and how to stop it",
    ),
    (
        "settings::animated_avatar_outside",
        "every limit the picture broke",
    ),
    (
        "settings::media_ptt_global_linux",
        "what to write in which file",
    ),
    (
        "notifications::reaction_sentence",
        "who, how many and with what",
    ),
    (
        "forums::post_delete_text",
        "what is lost, and that it stays lost",
    ),
    (
        "whiteboard::clear_message",
        "what is lost, and that it stays lost",
    ),
    ("blocks::confirm_message", "both things that end"),
    ("friends::new_message_request_rule", "all that is held back"),
    (
        "account::deactivate_confirm_lead",
        "what happens, and the way back",
    ),
    (
        "account::delete_confirm_lead",
        "what is lost, and that it stays lost",
    ),
    (
        "account::delete_confirm_lead_",
        "what is lost, and until when",
    ),
];

/// A help text without a full reason why it is there.
const PREVENTS: &str = "/// Prevents: ";

/// The most words of a kind of text. English takes a few more small words
/// to say the same.
struct Most {
    /// Help and messages, in at most two sentences.
    message: usize,
    label: usize,
    /// What stands in an empty list.
    empty: usize,
    /// A question before something is lost, and every other exception.
    question: usize,
}

const fn most(locale: Locale) -> Most {
    match locale {
        Locale::De => Most {
            message: 8,
            label: 5,
            empty: 5,
            question: 16,
        },
        Locale::En => Most {
            message: 10,
            label: 7,
            empty: 7,
            question: 18,
        },
    }
}

/// One text in one language, and the comment over its key.
struct Entry {
    /// `namespace::key`.
    at: String,
    locale: Locale,
    text: String,
    comment: String,
}

impl Entry {
    fn namespace(&self) -> &str {
        self.at.split("::").next().unwrap_or_default()
    }

    fn key(&self) -> &str {
        self.at.split("::").nth(1).unwrap_or_default()
    }

    /// Whether a list names it: the whole key, or the start of one that
    /// ends in "_".
    fn listed(&self, reasons: Reasons) -> bool {
        reasons.iter().any(|(at, _)| self.is(at))
    }

    fn is(&self, at: &str) -> bool {
        self.at == at || at.ends_with('_') && self.at.starts_with(at)
    }

    fn is_help(&self) -> bool {
        let help = ["_hint", "_lead", "_note", "_description"];
        // A field called "Beschreibung" is a label.
        help.iter().any(|end| self.key().ends_with(end)) && words(&self.text) > 2
    }
}

/// The string literals of a piece of Rust source.
fn literals(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = source.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut text = String::new();
        while let Some(c) = chars.next().filter(|c| *c != '"') {
            match c {
                '\\' => match chars.next() {
                    Some('n') => text.push('\n'),
                    // A line continued: the space before the next word goes.
                    Some('\n') => {
                        let rest = chars.as_str().trim_start();
                        chars = rest.chars();
                    }
                    Some(c) => text.push(c),
                    None => break,
                },
                c => text.push(c),
            }
        }
        out.push(text);
    }
    out
}

/// The comment lines straight over `line`.
fn comment(lines: &[&str], line: usize) -> String {
    let above = lines[..line].iter().rev();
    let mut over: Vec<&str> = above
        .map(|line| line.trim())
        .take_while(|line| line.starts_with("///"))
        .collect();
    over.reverse();
    over.join("\n")
}

/// Every text of the catalogs: the entries of `strings!`, and the literals
/// of each function, by the language of their arm.
fn entries() -> Vec<Entry> {
    let mut out = Vec::new();
    for (ns, texts) in NAMESPACES {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("src/{ns}.rs"));
        let source = std::fs::read_to_string(path).expect("a catalog");
        let source = source.split("#[cfg(test)]").next().unwrap_or_default();
        let lines: Vec<&str> = source.lines().collect();
        let mut push = |key: &str, locale, text: &str, comment: &str| {
            out.push(Entry {
                at: format!("{ns}::{key}"),
                locale,
                text: text.to_owned(),
                comment: comment.to_owned(),
            });
        };
        let over: BTreeMap<&str, String> = lines
            .iter()
            .enumerate()
            .filter_map(|(at, line)| {
                let (key, _) = line.strip_prefix("    ")?.split_once(" =")?;
                Some((key, comment(&lines, at)))
            })
            .collect();
        for (key, de, en) in *texts {
            let over = over.get(key).map(String::as_str).unwrap_or_default();
            push(key, Locale::De, de, over);
            push(key, Locale::En, en, over);
        }
        for (at, line) in lines.iter().enumerate() {
            let Some(rest) = line.strip_prefix("pub fn ") else {
                continue;
            };
            let key = rest.split(['(', '<']).next().unwrap_or_default();
            let end = lines[at..].iter().position(|line| *line == "}");
            let body = lines[at..at + end.unwrap_or(0)].join("\n");
            for arm in body.split("Locale::").skip(1) {
                let locale = match arm {
                    arm if arm.starts_with("De") => Locale::De,
                    arm if arm.starts_with("En") => Locale::En,
                    _ => continue,
                };
                for text in literals(arm) {
                    push(key, locale, &text, &comment(&lines, at));
                }
            }
        }
    }
    assert!(out.len() > 4000, "only {} texts were read", out.len());
    out
}

/// The words of a text, without tags, without what is only marks and
/// without the values it takes.
fn words(text: &str) -> usize {
    let mut plain = String::new();
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => plain.push(c),
            _ => {}
        }
    }
    plain
        .split_whitespace()
        .filter(|word| !word.contains('{') && word.chars().any(char::is_alphanumeric))
        .count()
}

/// How many sentences a text has.
fn sentences(text: &str) -> usize {
    let ends = text
        .trim_end()
        .match_indices(['.', '?', '!'])
        .filter(|(at, end)| {
            // "z. B." and "GIF 1.2" end nothing.
            let word = text[..*at].rsplit([' ', '.']).next().unwrap_or_default();
            text[at + end.len()..].starts_with(' ') && word.chars().count() > 1
        });
    1 + ends.count()
}

/// `text` without the names of the values it takes.
fn without_values(text: &str) -> String {
    let mut parts = text.split('{');
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str(part.split_once('}').map_or(part, |(_, rest)| rest));
    }
    out
}

/// Whether `text` has the word (or words) `not`: whole ones, or their
/// start where `not` ends in `*`.
fn has_word(text: &str, not: &str) -> bool {
    let text = text.to_lowercase();
    let (not, open) = match not.strip_suffix('*') {
        Some(start) => (start, true),
        None => (not, false),
    };
    let part = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    text.match_indices(not).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + not.len()..].chars().next();
        let starts = before.is_none_or(|c| !part(c));
        starts && (open || after.is_none_or(|c| !part(c)))
    })
}

/// Fails with every broken rule, one a line.
fn report(broken: Vec<String>) {
    assert!(
        broken.is_empty(),
        "{} texts break a rule of desktop/i18n/tests/wording.rs:\n{}",
        broken.len(),
        broken.join("\n")
    );
}

#[test]
fn one_word_per_thing() {
    let mut broken = Vec::new();
    for entry in entries() {
        let of_language = match entry.locale {
            Locale::De => GERMAN,
            Locale::En => ENGLISH,
        };
        let technical = if TECHNICAL_NAMESPACES.contains(&entry.namespace()) {
            &[]
        } else {
            TECHNICAL
        };
        // The search takes old and foreign words, to lead to the new ones.
        if entry.namespace() == "settings_search" {
            continue;
        }
        for word in of_language.iter().chain(technical) {
            if has_word(&without_values(&entry.text), word.not) && !entry.listed(word.but) {
                broken.push(format!(
                    "{}: “{}” says “{}”. Write: {}.",
                    entry.at,
                    entry.text,
                    word.not.trim_end_matches('*'),
                    word.write
                ));
            }
        }
    }
    report(broken);
}

#[test]
fn errors_and_retries_have_one_form() {
    // Each with what stands instead.
    const GERMAN: [(&str, &str); 9] = [
        ("bitte", "leave it out"),
        ("konnte nicht", "“X nicht geladen.”"),
        ("konnten nicht", "“X nicht geladen.”"),
        ("ließ sich nicht", "“X nicht geladen.”"),
        ("ließen sich nicht", "“X nicht geladen.”"),
        ("fehlgeschlagen", "“X nicht geladen.”"),
        ("noch mal", "“Versuche es noch einmal.”"),
        ("versuch es", "“Versuche es noch einmal.”"),
        ("versuche es erneut", "“Versuche es noch einmal.”"),
    ];
    const ENGLISH: [(&str, &str); 4] = [
        ("please", "leave it out"),
        ("could not be", "“X not loaded.”"),
        ("couldn’t be", "“X not loaded.”"),
        ("failed to", "“X not loaded.”"),
    ];
    let mut broken = Vec::new();
    for entry in entries() {
        // "Bitte deinen Betreiber" asks someone else: the verb.
        if entry.at == "auth::forgot_no_mail" {
            continue;
        }
        let of_language: &[(&str, &str)] = match entry.locale {
            Locale::De => &GERMAN,
            Locale::En => &ENGLISH,
        };
        for (not, write) in of_language {
            if has_word(&entry.text, not) {
                broken.push(format!(
                    "{}: “{}” says “{not}”. Write: {write}.",
                    entry.at, entry.text
                ));
            }
        }
    }
    report(broken);
}

#[test]
fn one_punctuation() {
    let mut broken = Vec::new();
    for entry in entries() {
        let text = entry.text.as_str();
        let mut wrong = |what: &str| {
            broken.push(format!("{}: “{text}”. {what}", entry.at));
        };
        if text.contains(" · ") || text.contains(" •") {
            wrong("No middle dot: one fact, or a comma.");
        }
        if text.contains(';') {
            wrong("No semicolon: a full stop.");
        }
        // "{start} – {end}" is a range.
        let range = |at: usize| text[..at].ends_with('}') && text[at..].contains(" {");
        let dash = [" – ", " — "].iter().find_map(|dash| text.find(dash));
        if dash.is_some_and(|at| !range(at)) {
            wrong("No dash between words: a full stop or a comma.");
        }
        if text.contains('→') {
            wrong("No arrow: paths have “›”, buttons have none.");
        }
        if text.contains("...") {
            wrong("Write the one character “…”.");
        }
        let empty = ["Noch kein ", "Noch keine ", "Noch nichts ", "Noch niemand "];
        if empty.iter().any(|start| text.starts_with(start)) && !text.ends_with(['.', '?']) {
            wrong("An empty list is said in a sentence, with a full stop.");
        }
        // A path or an address with a gap in it is no pause.
        if text.contains(['/', '\\']) {
            continue;
        }
        let spaced = text.contains(" …");
        let ellipses = text.matches('…').count();
        let right = match entry.locale {
            Locale::De => text.matches(" …").count() == ellipses,
            Locale::En => !spaced,
        };
        if !right {
            wrong(match entry.locale {
                Locale::De => "German has a space before “…”: “Wird geladen …”.",
                Locale::En => "English has no space before “…”: “Loading…”.",
            });
        }
    }
    report(broken);
}

#[test]
fn texts_are_short() {
    let mut broken = Vec::new();
    for entry in entries() {
        // The history's sentences and the keys' table are lists of facts.
        let sentence = entry.key().starts_with("audit_") || entry.key().starts_with("shortcuts_");
        let apart = ["diagnostics", "settings_search"].contains(&entry.namespace());
        if sentence || apart || entry.listed(LONG) {
            continue;
        }
        let text = entry.text.as_str();
        let count = words(text);
        let sentence = text.trim_end().ends_with(['.', '?', '!', ':', '…']) || sentences(text) > 1;
        let limits = most(entry.locale);
        let (kind, most, sentences_most) = if entry.is_help() {
            ("A help text", limits.message, 2)
        } else if entry.key().ends_with("_empty") && !entry.key().contains("error") {
            ("An empty list's sentence", limits.empty, 1)
        } else if sentence {
            ("A message", limits.message, 2)
        } else {
            ("A label", limits.label, 1)
        };
        if count > most || sentences(text) > sentences_most {
            broken.push(format!(
                "{}: “{text}” has {count} words. {kind} has at most {most}{}. \
                 Shorten it, or list it in LONG with what the reader loses.",
                entry.at,
                match sentences_most {
                    1 => " in one sentence",
                    _ => " in two sentences",
                }
            ));
        }
    }
    report(broken);
}

/// A listed exception has a limit too.
#[test]
fn exceptions_are_real_and_short_enough() {
    let entries = entries();
    let mut broken = Vec::new();
    for (at, _) in LONG {
        let mut texts = entries.iter().filter(|entry| entry.is(at)).peekable();
        if texts.peek().is_none() {
            broken.push(format!("{at}: no such text. Take it off the list."));
        }
        for entry in texts {
            let count = words(&entry.text);
            let most = most(entry.locale).question;
            if count > most {
                broken.push(format!(
                    "{}: “{}” has {count} words. No text has more than {most}.",
                    entry.at, entry.text
                ));
            }
        }
    }
    report(broken);
}

#[test]
fn a_help_text_says_what_it_prevents() {
    let mut broken = Vec::new();
    for entry in entries() {
        if entry.locale == Locale::De && entry.is_help() && !entry.comment.contains(PREVENTS) {
            broken.push(format!(
                "{}: “{}”. Delete it, or write over the key which mistake it \
                 prevents: “{PREVENTS}…”.",
                entry.at, entry.text
            ));
        }
    }
    report(broken);
}

/// The rules find what they are for.
#[test]
fn the_rules_find_what_they_name() {
    assert!(has_word("Avatare laden", "avatar*"));
    assert!(has_word("Eine Mail kommt.", "mail"));
    assert!(!has_word("E-Mail ändern", "mail"));
    assert!(!has_word("Dichter", "dichte"));
    assert!(has_word("Besitz übertragen", "besitz übertragen"));
    assert_eq!(words("Öffne den <link>Link hier</link> / {name} jetzt."), 5);
    assert_eq!(sentences("z. B. sie/ihr"), 1);
    assert!(!has_word(&without_values("{domain} öffnen"), "domain*"));
    assert_eq!(sentences("Weg. Lässt sich nicht rückgängig machen."), 2);
    assert_eq!(literals(r#"f("a \"b\"", "c")"#), ["a \"b\"", "c"]);
}
