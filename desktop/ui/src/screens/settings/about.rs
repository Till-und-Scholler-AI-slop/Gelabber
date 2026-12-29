//! "Über": this app's version, platform and update channel, what is new
//! in the latest versions, the instance with its legal pages, and the
//! third-party licences (AboutArea.tsx).

use std::sync::OnceLock;

use egui::{Role, Ui, vec2};
use gelabber_client::Http;
use gelabber_i18n::{auth, common, settings as texts};

use super::controls::{self, RowButton};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::platform::open_link;
use crate::platform::update::{self, Install};
use crate::screens::auth::layout::legal_links;
use crate::screens::chat::clipboard;
use crate::text;
use crate::widgets::{Button, InlineStatus, Link};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How many versions "Was ist neu" lists.
const WHATS_NEW: usize = 5;

#[derive(Default)]
pub struct State {
    copy: controls::Status,
}

/// "Desktop · Linux x86_64", from `std::env::consts`.
fn platform(os: &str, arch: &str) -> String {
    let os = match os {
        "windows" => "Windows",
        "linux" => "Linux",
        "macos" => "macOS",
        other => other,
    };
    format!("{} · {os} {arch}", texts::about_app_desktop())
}

/// What "Version kopieren" puts on the clipboard: one line for a bug report.
fn copy_text(version: &str, platform: &str) -> String {
    format!("Gelabber {version} ({platform})") // i18n-ok
}

/// The server this app talks to.
fn instance(http: &Http) -> String {
    http.base().origin().ascii_serialization()
}

/// The terms of the emoji's names and search words.
const UNICODE_LICENCE: &str = "https://www.unicode.org/license.txt";

/// The licence notices shipped with `version`.
fn notices_url(version: &str) -> String {
    format!(
        "{}/blob/v{version}/desktop/packaging/native/THIRD-PARTY-NOTICES.txt",
        update::REPOSITORY
    )
}

/// How this copy of the app gets its updates.
fn channel(install: &Install) -> &'static str {
    match install {
        Install::Setup { .. } => texts::about_app_channel_setup(),
        Install::Pacman => texts::about_app_channel_pacman(),
        Install::Flatpak => texts::about_app_channel_flatpak(),
        Install::Manual => texts::about_app_channel_manual(),
    }
}

/// Draws `line` with `draw` and puts it in the accessibility tree.
fn say(ui: &mut Ui, role: Role, line: &str, draw: impl FnOnce(&mut Ui)) {
    let drawn = ui.scope(draw).response;
    crate::widgets::announce(&drawn, role, line);
}

fn group(ui: &mut Ui, title: &str) {
    say(ui, Role::Heading, title, |ui| {
        controls::group_legend(ui, title, None);
    });
}

pub fn area(ui: &mut Ui, app: &AppCtx, s: &mut State) {
    this_app(ui, s);
    ui.add_space(32.0);
    if whats_new(ui, crate::whats_new::entries()) {
        ui.add_space(32.0);
    }
    this_instance(ui, app);
    ui.add_space(32.0);
    let licences = controls::action_row(
        ui,
        texts::about_licences_title(),
        texts::about_licences_hint(),
        None,
        Some(RowButton::new(texts::about_licences_open()).external()),
    );
    if licences {
        open_link(ui.ctx(), &notices_url(VERSION));
    }
    ui.add_space(8.0);
    let emoji = crate::screens::chat::emoji::licence();
    if ui
        .add(Link::new(&emoji).style(text::META).external())
        .clicked()
    {
        open_link(ui.ctx(), UNICODE_LICENCE);
    }
}

fn this_app(ui: &mut Ui, s: &mut State) {
    // Asks the file system: once is enough, the app does not move.
    static INSTALL: OnceLock<Install> = OnceLock::new();
    let platform = platform(std::env::consts::OS, std::env::consts::ARCH);
    group(ui, texts::about_app_title());
    for (title, value) in [
        (texts::about_app_version(), VERSION),
        (texts::about_app_platform(), &platform),
        (
            texts::about_app_channel(),
            channel(INSTALL.get_or_init(Install::current)),
        ),
    ] {
        controls::action_row(ui, title, value, None, None);
    }
    ui.add_space(12.0);
    controls::row(ui, 12.0, 32.0, |ui| {
        let copy = Button::new(texts::about_app_copy())
            .small()
            .icon(Icon::Copy);
        if ui.add(copy).clicked() {
            if clipboard::copy(ui.ctx(), &copy_text(VERSION, &platform)) {
                s.copy.success(ui, common::copied());
            } else {
                s.copy.error(ui, texts::about_app_copy_failed());
            }
        }
        let notes = Link::new(texts::about_app_release_notes())
            .style(text::BODY)
            .external();
        if ui.add(notes).clicked() {
            open_link(ui.ctx(), &update::release_page(VERSION));
        }
        if let Some((message, tone)) = s.copy.current(ui) {
            ui.add(InlineStatus::new(Some(&message), tone));
        }
    });
}

/// "Was ist neu" (GEL-286): the newest versions' notes, in the interface's
/// language; nothing without any. Says whether it drew.
fn whats_new(ui: &mut Ui, entries: &[crate::whats_new::Entry]) -> bool {
    if entries.is_empty() {
        return false;
    }
    group(ui, texts::about_whats_new_title());
    for entry in entries.iter().take(WHATS_NEW) {
        let title = texts::about_whats_new_version(&entry.version.to_string());
        controls::action_row(ui, &title, entry.text.current(), None, None);
    }
    true
}

fn this_instance(ui: &mut Ui, app: &AppCtx) {
    let http = app.client.http();
    group(ui, texts::about_instance_title());
    controls::action_row(
        ui,
        texts::about_instance_address(),
        &instance(http),
        None,
        None,
    );
    // Not known yet: say nothing about them.
    let Some(pages) = &app.public_pages else {
        return;
    };
    ui.add_space(12.0);
    let legal = legal_links(pages, http);
    if legal.is_empty() {
        let none = texts::about_legal_none();
        say(ui, Role::Label, none, |ui| {
            controls::hint(ui, none);
        });
        return;
    }
    // As tall as the links, not as a control; only this row.
    let links = ui
        .scope(|ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(16.0, 8.0);
                for (label, url) in &legal {
                    if ui
                        .add(Link::new(label).style(text::UI).external())
                        .clicked()
                    {
                        open_link(ui.ctx(), url);
                    }
                }
            })
            .response
        })
        .inner;
    crate::widgets::announce(&links, egui::Role::Navigation, auth::legal_label());
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::env::consts::{ARCH, OS};

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use gelabber_i18n::Locale;

    use super::*;
    use crate::app::testkit::{
        FakeApi, Reply, click_role, english_account, launcher, wait_for_label, wait_for_text,
        workspace,
    };
    use crate::platform::open_testing::Recording;
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::chat::clipboard;

    #[test]
    fn the_platform_names_system_and_architecture() {
        assert_eq!(platform("linux", "x86_64"), "Desktop · Linux x86_64");
        assert_eq!(platform("windows", "x86_64"), "Desktop · Windows x86_64");
        assert_eq!(platform("macos", "aarch64"), "Desktop · macOS aarch64");
    }

    #[test]
    fn one_line_for_a_bug_report() {
        assert_eq!(
            copy_text("0.15.0", "Desktop · Linux x86_64"),
            "Gelabber 0.15.0 (Desktop · Linux x86_64)"
        );
    }

    #[test]
    fn the_update_channel_follows_the_install() {
        let setup = Install::Setup { dir: "C:/x".into() };
        assert_eq!(channel(&setup), "In der App (Windows-Installer)");
        assert_eq!(channel(&Install::Pacman), "pacman (Paket gelabber-desktop)");
        assert_eq!(channel(&Install::Flatpak), "Softwareverwaltung (Flatpak)");
        assert_eq!(channel(&Install::Manual), "Manuell (Release-Seite)");
    }

    #[test]
    fn the_notices_of_this_version() {
        assert_eq!(
            notices_url("0.15.0"),
            "https://github.com/Till-und-Scholler-AI-slop/Gelabber/blob/v0.15.0/desktop/packaging/native/THIRD-PARTY-NOTICES.txt"
        );
    }

    /// The workspace of an instance that published its legal pages.
    fn published(method: &str, path: &str) -> Option<Reply> {
        if (method, path) != ("GET", "/public-pages.json") {
            return workspace(method, path);
        }
        Some(Reply::json(serde_json::json!({
            "version": 1,
            "landing": true,
            "legal": {
                "imprint": {"de": "/de/impressum", "en": "/en/imprint"},
                "privacy": {"de": "/de/datenschutz", "en": "/en/privacy"},
                "terms": {"de": "/de/nutzungsbedingungen", "en": "/en/terms"}
            }
        })))
    }

    #[test]
    fn about_lists_version_instance_legal_pages_licences_and_notes() {
        let _config = TempConfig::new("settings-about");
        let opened = Recording::start();
        let api = FakeApi::start(true, |method, path, _| published(method, path));
        let mut harness = launcher(&api, "/settings/about");
        wait_for_label(&mut harness, "Über");
        wait_for_label(&mut harness, "Impressum");
        let top = |label: &str| {
            let link = harness.get_by_role_and_label(Role::Link, label);
            link.accesskit_node().bounding_box().expect("placed").y0
        };
        assert!(top("Über") > top("Benachrichtigungen"));
        for label in [
            VERSION,
            &platform(OS, ARCH),
            "Manuell (Release-Seite)",
            &api.origin,
        ] {
            harness.get_by_label(label);
        }
        // The sidebar's area "Datenschutz" (GEL-161) is a link too.
        let legal = harness.get_by_role_and_label(Role::Navigation, "Rechtliches");
        for label in ["Datenschutz", "Nutzungsbedingungen"] {
            legal.get_by_role_and_label(Role::Link, label);
        }

        for (role, label, url) in [
            (
                Role::Link,
                "Impressum",
                format!("{}/de/impressum", api.origin),
            ),
            (
                Role::Link,
                "Versionshinweise",
                update::release_page(VERSION),
            ),
            (Role::Button, "Öffnen", notices_url(VERSION)),
            (
                Role::Link,
                &crate::screens::chat::emoji::licence(),
                UNICODE_LICENCE.to_owned(),
            ),
        ] {
            // Each release adds notes above the legal links and licences.
            harness.get_by_role_and_label(role, label).scroll_to_me();
            harness.step();
            click_role(&mut harness, role, label);
            harness.run_steps(2);
            assert_eq!(opened.opened().last(), Some(&url), "{label}");
        }
    }

    thread_local! {
        static COPIED: RefCell<String> = const { RefCell::new(String::new()) };
    }

    #[test]
    fn the_copy_button_copies_version_and_platform() {
        let _config = TempConfig::new("settings-about-copy");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/about");
        wait_for_label(&mut harness, "Version kopieren");
        clipboard::set_copier(&harness.ctx, |_, _| false);
        click_role(&mut harness, Role::Button, "Version kopieren");
        wait_for_label(&mut harness, "Kopieren nicht möglich.");

        clipboard::set_copier(&harness.ctx, |_, text| {
            COPIED.with(|c| text.clone_into(&mut c.borrow_mut()));
            true
        });
        click_role(&mut harness, Role::Button, "Version kopieren");
        wait_for_label(&mut harness, "Kopiert");
        assert_eq!(
            COPIED.with(RefCell::take),
            copy_text(VERSION, &platform(OS, ARCH))
        );
    }

    #[test]
    fn about_says_when_no_legal_page_is_published() {
        let _config = TempConfig::new("settings-about-no-legal");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/about");
        wait_for_text(&mut harness, "Dein Betreiber hat keine rechtlichen Seiten");
        assert!(
            harness
                .query_by_role_and_label(Role::Link, "Impressum")
                .is_none()
        );
    }

    #[test]
    fn about_speaks_english() {
        let _locale = gelabber_i18n::on_this_thread(Locale::En);
        let _config = TempConfig::new("settings-about-english");
        let api = FakeApi::start(true, |method, path, _| {
            english_account(method, path).or_else(|| published(method, path))
        });
        let mut harness = launcher(&api, "/settings/about");
        for label in [
            "About",
            "Imprint",
            "This app",
            "Copy version",
            "Third-party licences",
            "Release notes",
            "What’s new",
        ] {
            wait_for_label(&mut harness, label);
        }
        let newest = &crate::whats_new::entries()[0];
        harness.get_by_label(&newest.text.en);
    }

    /// Entries for "Was ist neu", newest first: 0.(n-1).0 down to 0.0.0.
    fn notes(n: u64) -> Vec<crate::whats_new::Entry> {
        (0..n)
            .rev()
            .map(|minor| crate::whats_new::Entry {
                version: semver::Version::new(0, minor, 0),
                text: crate::whats_new::Localized {
                    de: format!("Deutsch {minor}"),
                    en: format!("English {minor}"),
                },
            })
            .collect()
    }

    /// GEL-286: the five newest versions with their text in the
    /// interface's language; no group without notes.
    #[test]
    fn whats_new_lists_the_five_newest_versions_in_the_current_language() {
        let drawn = |entries: Vec<crate::whats_new::Entry>, locale: Locale| {
            let _locale = gelabber_i18n::on_this_thread(locale);
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(800.0, 900.0))
                .build_ui(move |ui| {
                    crate::fonts::install(ui.ctx());
                    whats_new(ui, &entries);
                });
            harness.run_steps(2);
            // A heading names itself in its label, a label in its value.
            harness
                .query_all(egui_kittest::kittest::By::new())
                .filter_map(|n| {
                    let node = n.accesskit_node();
                    node.label().or_else(|| node.value())
                })
                .collect::<Vec<String>>()
        };
        let labels = drawn(notes(6), Locale::De);
        let mut want = vec!["Was ist neu".to_owned()];
        for minor in (1..6).rev() {
            want.push(format!("Version 0.{minor}.0"));
            want.push(format!("Deutsch {minor}"));
        }
        assert_eq!(labels, want);
        let english = drawn(notes(1), Locale::En);
        assert_eq!(english, ["What’s new", "Version 0.0.0", "English 0"]);
        assert_eq!(drawn(Vec::new(), Locale::De), Vec::<String>::new());
    }

    /// GEL-286: after an update the app says once what is new, and
    /// "Ansehen" opens Über with the notes.
    #[test]
    fn the_notice_after_an_update_opens_whats_new() {
        let config = TempConfig::new("settings-about-whats-new");
        std::fs::write(
            config.dir.join("settings.json"),
            r#"{"whatsNewSeen": "0.0.1"}"#,
        )
        .unwrap();
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/");
        wait_for_text(&mut harness, "Neu in Gelabber ");
        click_role(&mut harness, Role::Button, "Ansehen");
        wait_for_label(&mut harness, "Was ist neu");
        harness.get_by_label(&crate::whats_new::entries()[0].text.de);
    }
}
