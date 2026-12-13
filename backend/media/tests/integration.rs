//! The integration tests of gelabber-media, built as one test binary
//! (GEL-579). Each file in `tests/` is a module of it, so a change to
//! gelabber-media links the mediasoup worker into one test executable
//! instead of one per file. `autotests = false` in `Cargo.toml` stops Cargo
//! from building each file on its own, and `every_test_file_is_a_module`
//! fails when a file here is not declared below.

mod support;

mod access_revocation;
mod health;
mod join_deadline;
mod mediasoup_control;
mod socket_limits;
mod ticket_ws;

/// A file or folder in `tests/` that this file does not declare would
/// never be compiled; this test names it instead.
#[test]
fn every_test_file_is_a_module() {
    let declared: Vec<&str> = include_str!("integration.rs")
        .lines()
        .filter_map(|line| line.strip_prefix("mod ")?.strip_suffix(';'))
        .collect();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut missing: Vec<String> = std::fs::read_dir(&folder)
        .expect("tests folder")
        .map(|entry| entry.expect("tests folder entry").path())
        .filter_map(|path| {
            let module = if path.is_dir() {
                path.file_name()?
            } else if path.extension()? == "rs" {
                path.file_stem()?
            } else {
                return None;
            };
            let module = module.to_str()?;
            (module != "integration" && !declared.contains(&module))
                .then(|| path.strip_prefix(&folder).unwrap().display().to_string())
        })
        .collect();
    missing.sort();
    assert!(
        missing.is_empty(),
        "not compiled: {missing:?}; declare each as `mod <name>;` in tests/integration.rs"
    );
}
