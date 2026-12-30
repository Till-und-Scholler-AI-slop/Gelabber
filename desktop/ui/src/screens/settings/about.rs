//! "App & Hilfe": this copy of the app, its language, feedback and what
//! support asks for, and at the end what the app and its server say about
//! themselves.

use egui::{Role, Ui, vec2};
use gelabber_client::{Http, User};
use gelabber_i18n::{auth, common, settings as texts};

use super::controls::{self, RowButton};
use super::{Page, PageState, desktop_app, locale};
use crate::app::AppCtx;
use crate::platform::open_link;
use crate::platform::update;
use crate::screens::auth::layout::legal_links;
use crate::screens::chat::clipboard;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::Link;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How many points the notes of this version have at most.
const POINTS: usize = 5;

#[derive(Default)]
pub struct State {
    copy: controls::Status,
}

/// The system and architecture, from `std::env::consts`.
fn platform(os: &str, arch: &str) -> String {
    let os = match os {
        "windows" => "Windows",
        "linux" => "Linux",
        "macos" => "macOS",
        other => other,
    };
    format!("{os} {arch}")
}

/// What support asks for, one fact a line.
fn support_text(version: &str, platform: &str, account: &str) -> String {
    format!(
        "Gelabber {version}\n{platform}\n{}: {account}", // i18n-ok
        texts::advanced_account_id()
    )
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

/// The page; the address of the page under it that was asked for.
pub(super) fn page(
    ui: &mut Ui,
    app: &mut AppCtx,
    user: &User,
    s: &mut PageState,
) -> Option<String> {
    let ctx = ui.ctx().clone();
    desktop_app::group(ui, &mut s.desktop_app);
    locale::group(ui, app, &mut s.locale);
    controls::group_gap(ui);
    let to = help(ui, app, user, &mut s.about);
    controls::group_gap(ui);
    about(ui, app);
    if desktop_app::has_advanced(&ctx) {
        controls::group_gap(ui);
        controls::fold(ui, "advanced", texts::area_advanced_label(), |ui| {
            desktop_app::advanced(ui, &mut s.desktop_app);
        });
    }
    to
}

fn help(ui: &mut Ui, app: &mut AppCtx, user: &User, s: &mut State) -> Option<String> {
    let ctx = ui.ctx().clone();
    controls::group_legend(ui, texts::app_help_title());
    let mut to = None;
    if crate::screens::feedback::enabled(&ctx, app) == Some(true) {
        let unread = crate::screens::feedback::unread(&ctx, app) > 0;
        let dot = unread.then(texts::area_feedback_unread);
        if controls::page_row(ui, Page::Feedback.label(), dot) {
            to = Some(Page::Feedback.href());
        }
    }
    let status = s.copy.current(ui);
    let status = status.as_ref().map(|(line, tone)| (line.as_str(), *tone));
    let copy = RowButton::new(common::copy());
    if controls::action_row(ui, texts::app_support(), "", status, Some(copy)) {
        let platform = platform(std::env::consts::OS, std::env::consts::ARCH);
        let text = support_text(VERSION, &platform, &user.id.to_string());
        if clipboard::copy(&ctx, &text) {
            s.copy.success(ui, common::copied());
        } else {
            s.copy.error(ui, texts::about_app_copy_failed());
        }
    }
    to
}

fn about(ui: &mut Ui, app: &AppCtx) {
    controls::group_legend(ui, texts::area_about_label());
    let version = crate::whats_new::entries()
        .first()
        .map(|entry| entry.text.current());
    controls::action_row(ui, &texts::about_whats_new_version(VERSION), "", None, None);
    if let Some(notes) = version {
        points(ui, notes);
    }
    let http = app.client.http();
    let mut links = vec![(
        texts::about_app_older(),
        format!("{}/releases", update::REPOSITORY),
    )];
    // Not known yet: say nothing about them.
    if let Some(pages) = &app.public_pages {
        links.extend(legal_links(pages, http));
    }
    links.push((texts::about_licences_title(), notices_url(VERSION)));
    let emoji = crate::screens::chat::emoji::licence();
    links.push((&emoji, UNICODE_LICENCE.to_owned()));
    ui.add_space(space::S2);
    // As tall as the links, not as a control; only this row.
    let drawn = ui
        .scope(|ui| {
            ui.spacing_mut().interact_size.y = 0.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(space::S4, space::S2);
                for (label, url) in &links {
                    let link = Link::new(label).style(text::UI).external();
                    if ui.add(link).clicked() {
                        open_link(ui.ctx(), url);
                    }
                }
            })
            .response
        })
        .inner;
    crate::widgets::announce(&drawn, Role::Navigation, auth::legal_label());
    ui.add_space(space::S2);
    let address = instance(http);
    controls::action_row(ui, texts::about_instance_address(), &address, None, None);
}

/// The sentences of `notes`, which stand in one paragraph for the web app
/// too: a full stop and a capital letter part them, not the stops of "z. B.".
fn sentences(notes: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = notes.trim();
    let mut from = 0;
    while let Some(at) = rest[from..].find(". ") {
        let end = from + at + 1;
        let next = rest[end..].trim_start();
        let word = rest[..end - 1].rsplit(' ').next().unwrap_or_default();
        if word.chars().count() > 1 && next.starts_with(char::is_uppercase) {
            found.push(&rest[..end]);
            rest = next;
            from = 0;
        } else {
            from = end;
        }
    }
    if !rest.is_empty() {
        found.push(rest);
    }
    found
}

/// What is new, a point a sentence.
fn points(ui: &mut Ui, notes: &str) {
    let c = Theme::of(ui.ctx()).c;
    for sentence in sentences(notes).into_iter().take(POINTS) {
        let width = ui.available_width() - space::S4;
        let block = Block::wrapped(ui, sentence, text::UI, c.muted, width);
        let size = vec2(ui.available_width(), block.height() + space::S1_5);
        let (rect, said) = ui.allocate_exact_size(size, egui::Sense::hover());
        crate::widgets::announce(&said, Role::Label, sentence);
        let middle = rect.top() + text::UI.line_px() / 2.0;
        ui.painter()
            .circle_filled(egui::pos2(rect.left() + 3.0, middle), 2.0, c.muted);
        block.paint(ui.painter(), rect.min + vec2(space::S4, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::env::consts::{ARCH, OS};

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use gelabber_i18n::Locale;

    use super::*;
    use crate::app::testkit::{
        FakeApi, Reply, click_role, english_account, launcher, wait_for_label, wait_for_text,
        wait_until_idle, workspace,
    };
    use crate::platform::open_testing::Recording;
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::chat::clipboard;

    #[test]
    fn support_gets_a_fact_a_line() {
        assert_eq!(platform("linux", "x86_64"), "Linux x86_64");
        assert_eq!(platform("windows", "x86_64"), "Windows x86_64");
        assert_eq!(
            support_text("0.34.0", &platform("macos", "aarch64"), "6f1c"),
            "Gelabber 0.34.0\nmacOS aarch64\nKonto-ID: 6f1c"
        );
    }

    #[test]
    fn the_notes_part_at_a_full_stop_before_a_capital() {
        assert_eq!(
            sentences("Neu in 0.34. Bilder laden z. B. GIFs. Weniger CPU"),
            ["Neu in 0.34.", "Bilder laden z. B. GIFs.", "Weniger CPU"]
        );
        assert_eq!(sentences("Ein Satz mit 1.5 MB."), ["Ein Satz mit 1.5 MB."]);
        assert!(sentences("  ").is_empty());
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
        let mut harness = launcher(&api, "/settings/app#about");
        wait_for_label(&mut harness, "Impressum");
        wait_until_idle(&mut harness);
        harness.get_by_label(&api.origin);
        harness.get_by_label(&texts::about_whats_new_version(VERSION));
        // The sidebar's area is not one of these.
        let legal = harness.get_by_role_and_label(Role::Navigation, "Rechtliches");
        for label in ["Datenschutz", "Nutzungsbedingungen"] {
            legal.get_by_role_and_label(Role::Link, label);
        }
        for (label, url) in [
            ("Impressum", format!("{}/de/impressum", api.origin)),
            (
                "Ältere Versionen",
                format!("{}/releases", update::REPOSITORY),
            ),
            (
                &crate::screens::chat::emoji::licence(),
                UNICODE_LICENCE.to_owned(),
            ),
            ("Lizenzen Dritter", notices_url(VERSION)),
        ] {
            click_role(&mut harness, Role::Link, label);
            harness.run_steps(2);
            assert_eq!(opened.opened().last(), Some(&url), "{label}");
        }
    }

    thread_local! {
        static COPIED: RefCell<String> = const { RefCell::new(String::new()) };
    }

    #[test]
    fn the_copy_button_copies_what_support_asks_for() {
        let _config = TempConfig::new("settings-about-copy");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/app");
        wait_for_label(&mut harness, "Angaben für den Support kopieren");
        clipboard::set_copier(&harness.ctx, |_, _| false);
        click_role(&mut harness, Role::Button, "Kopieren");
        wait_for_label(&mut harness, "Kopieren nicht möglich.");

        clipboard::set_copier(&harness.ctx, |_, text| {
            COPIED.with(|c| text.clone_into(&mut c.borrow_mut()));
            true
        });
        click_role(&mut harness, Role::Button, "Kopieren");
        wait_for_label(&mut harness, "Kopiert");
        assert_eq!(
            COPIED.with(RefCell::take),
            support_text(VERSION, &platform(OS, ARCH), crate::app::testkit::LENA)
        );
    }

    #[test]
    fn nothing_is_said_of_legal_pages_nobody_published() {
        let _config = TempConfig::new("settings-about-no-legal");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/app");
        wait_for_label(&mut harness, "Lizenzen Dritter");
        wait_until_idle(&mut harness);
        assert!(
            harness
                .query_by_role_and_label(Role::Link, "Impressum")
                .is_none()
        );
    }

    /// GEL-286: the notes of this version in the interface's language, a
    /// point a sentence.
    #[test]
    fn about_speaks_english() {
        let _locale = gelabber_i18n::on_this_thread(Locale::En);
        let _config = TempConfig::new("settings-about-english");
        let api = FakeApi::start(true, |method, path, _| {
            english_account(method, path).or_else(|| published(method, path))
        });
        let mut harness = launcher(&api, "/settings/app");
        for label in [
            "Imprint",
            "Copy details for support",
            "Third-party licences",
            "Older versions",
        ] {
            wait_for_label(&mut harness, label);
        }
        let newest = &crate::whats_new::entries()[0];
        for sentence in sentences(&newest.text.en).into_iter().take(POINTS) {
            harness.get_by_label(sentence);
        }
    }

    /// GEL-286: after an update the app says once what is new, and
    /// "Ansehen" opens the page with the notes.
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
        wait_for_label(&mut harness, &texts::about_whats_new_version(VERSION));
        harness.get_by_label(sentences(&crate::whats_new::entries()[0].text.de)[0]);
    }
}
