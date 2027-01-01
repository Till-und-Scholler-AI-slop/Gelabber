//! The integration tests of gelabber-api, built as one test binary
//! (GEL-566). Each file in `tests/` is a module of it, so a change to
//! gelabber-api links one test executable instead of one per file.
//! `autotests = false` in `Cargo.toml` stops Cargo from building each file
//! on its own, and `every_test_file_is_a_module` fails when a file here is
//! not declared below.

mod common;

mod access_revocation;
mod account_deactivation;
mod account_deletion;
mod account_export;
mod account_mail;
mod account_retention;
mod account_security;
mod accounts;
mod alt_text;
mod attachments;
mod auth;
mod avatars;
mod blocks;
mod bookmarks;
mod bots;
mod change_fanout;
mod channel_access;
mod channel_positions;
mod chat_workflows;
mod client_version;
mod content_warnings;
mod conversation_calls;
mod database_away;
mod device_sign_in;
mod devices;
mod directory;
mod display_settings;
mod dms;
mod events;
mod feedback;
mod feedback_operator;
mod feedback_public;
mod first_members;
mod flags;
mod forums;
mod forwarding;
mod friends;
mod gateway;
mod gifs;
mod groups;
mod http;
mod inbox;
mod invite_roles;
mod join_approval;
mod leaving;
mod limits;
mod live_preview;
mod locale;
mod media_ticket;
mod member_joins;
mod member_list_events;
mod messages;
mod migrations;
mod moderation;
mod nicknames;
mod notice;
mod notifications;
mod oidc;
mod operator;
mod operator_measures;
mod operator_messages;
mod outbox_fairness;
mod passkeys;
mod pictures;
mod pins;
mod polls;
mod presence_mode;
mod presence_race;
mod previews;
mod privacy;
mod profile_badges;
mod profile_card;
mod push;
mod reactions;
mod read_sync;
mod replies;
mod reports;
mod roles;
mod safety_raid;
mod scheduled;
mod search;
mod self_assignable_roles;
mod server_audit;
mod server_emoji;
mod server_icons;
mod server_nicknames;
mod server_profiles;
mod server_rules;
mod server_stats;
mod server_tags;
mod server_templates;
mod servers;
mod session_lifetime;
mod shared_checks;
mod shared_files;
mod shared_profile;
mod signal;
mod status;
mod storage_lifecycle;
mod subscribe_batches;
mod subscribe_snapshots;
mod themes;
mod thumbnail_access;
mod two_factor;
mod typing_stop;
mod upgrade;
mod usernames;
mod voice_afk;
mod voice_aggregate;
mod voice_calls;
mod voice_chat;
mod voice_moderation;
mod voice_ring;
mod voice_seats;
mod webhooks;
mod whiteboard;
mod workers;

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

/// `#[sqlx::test]` without a migrator copies every migration into the test,
/// and the compiler expands all copies again after each edit.
#[test]
fn every_database_test_shares_the_migrations() {
    fn copies(folder: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).expect("source folder") {
            let path = entry.expect("source folder entry").path();
            if path.is_dir() {
                copies(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path).expect("source file");
                for (index, line) in source.lines().enumerate() {
                    let line = line.trim_start();
                    if line.starts_with("#[sqlx::test")
                        && !line.contains("migrator = ")
                        && !line.contains("migrations = false")
                    {
                        found.push(format!("{}:{}", path.display(), index + 1));
                    }
                }
            }
        }
    }
    let package = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    copies(&package.join("tests"), &mut found);
    copies(&package.join("src"), &mut found);
    found.sort();
    assert!(
        found.is_empty(),
        "write #[sqlx::test(migrator = \"crate::common::MIGRATOR\")] \
         (crate::migrations::MIGRATOR in src/): {found:?}"
    );
}
