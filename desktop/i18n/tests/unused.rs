//! Every text of the catalogs is one the app shows: a text whose last use
//! goes with a redesign goes with it.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, into: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("a source folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            if path.file_name().is_none_or(|name| name != "target") {
                rust_files(&path, into);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            into.push(path);
        }
    }
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The names a file outside of a catalog takes from somewhere: after `::`,
/// also in a list of them.
fn taken(source: &str, into: &mut HashSet<String>) {
    for (at, _) in source.match_indices("::") {
        let rest = &source[at + 2..];
        let rest = rest.strip_prefix("r#").unwrap_or(rest);
        let list = match rest.strip_prefix('{') {
            Some(list) => &list[..list.find('}').unwrap_or(0)],
            None => &rest[..rest.find(|c| !is_name(c)).unwrap_or(rest.len())],
        };
        let names = list.split(|c| !is_name(c)).filter(|name| !name.is_empty());
        into.extend(names.map(str::to_owned));
    }
}

/// The texts a catalog defines.
fn defined(catalog: &str) -> Vec<&str> {
    let name = |line: &str| line.find(|c| !is_name(c)).unwrap_or(line.len());
    catalog
        .lines()
        .filter_map(|line| {
            if let Some(line) = line.strip_prefix("pub fn ") {
                return Some(&line[..name(line)]);
            }
            let line = line.strip_prefix("    ")?;
            let end = name(line);
            (end > 0 && line[end..].starts_with(" =")).then(|| &line[..end])
        })
        .collect()
}

#[test]
fn every_text_is_shown_somewhere() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let desktop = here.parent().expect("desktop/");
    let mut files = Vec::new();
    rust_files(desktop, &mut files);
    let sources: Vec<(PathBuf, String)> = files
        .into_iter()
        .map(|path| {
            let source = fs::read_to_string(&path).expect("a source file");
            (path, source)
        })
        .collect();
    let catalogs = here.join("src");
    let mut unused = Vec::new();
    let mut texts = 0;
    let mut elsewhere = HashSet::new();
    for (path, source) in &sources {
        if !path.starts_with(&catalogs) {
            taken(source, &mut elsewhere);
        }
    }
    for (path, source) in sources.iter().filter(|(p, _)| p.starts_with(&catalogs)) {
        // What one catalog takes from another, or builds of its own texts.
        let mut beside = HashSet::new();
        for (other, source) in &sources {
            if other.starts_with(&catalogs) && other != path {
                taken(source, &mut beside);
            }
        }
        for text in defined(source) {
            texts += 1;
            let calls = source.matches(&format!("{text}(")).count();
            let itself = source.matches(&format!("fn {text}(")).count();
            if !elsewhere.contains(text) && !beside.contains(text) && calls <= itself {
                let catalog = path.file_stem().unwrap_or_default().to_string_lossy();
                unused.push(format!("{catalog}::{text}"));
            }
        }
    }
    assert!(texts > 1000, "the catalogs were read: {texts}");
    assert_eq!(unused, Vec::<String>::new(), "delete these texts");
}
