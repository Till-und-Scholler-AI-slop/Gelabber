//! "App" in the desktop app: the updates (the automatic check, a check now,
//! the install), starting with the system, the window (closing to the tray,
//! drawing without the graphics card) and the log. The web's area offers
//! installing Gelabber as an app, which the desktop app is already.

use std::sync::mpsc;

use egui::{Color32, Id, Rect, Role, Sense, Ui, vec2};
use gelabber_i18n::settings as texts;

use super::controls::{self, Scope};
use crate::platform::autostart::{self, Status};
use crate::platform::update::{self, Offer, SetupAsk, SetupView};
use crate::platform::{DesktopInfo, Software, log};
use crate::text::{self, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::Button;

#[derive(Default)]
pub struct State {
    /// desktop.json could not be written.
    setting_failed: bool,
    /// What the system has, read when the area showed.
    autostart: Option<Status>,
    /// A change on its way: the Background portal may ask the user first.
    autostart_change: Option<mpsc::Receiver<Result<Status, String>>>,
    /// Why the last change failed.
    autostart_failed: Option<String>,
}

/// Whether the area has anything to show: the updates (published by the
/// running app's Updater), the desktop app's own settings or the log.
pub fn has_content(ctx: &egui::Context) -> bool {
    update::setup_view(ctx).is_some() || desktop(ctx).is_some() || log::of(ctx).is_some()
}

fn desktop(ctx: &egui::Context) -> Option<DesktopInfo> {
    crate::platform::desktop_info(ctx)
}

/// The page's subtitle: what it holds here.
pub fn description(ctx: &egui::Context) -> &'static str {
    match (update::setup_view(ctx).is_some(), desktop(ctx).is_some()) {
        (true, true) => texts::area_app_description_desktop(),
        (false, true) => texts::area_app_description_window(),
        (true, false) => texts::area_app_description_updates(),
        (false, false) => texts::area_app_description_log(),
    }
}

pub fn area(ui: &mut Ui, s: &mut State) {
    let ctx = ui.ctx().clone();
    if let Some(view) = update::setup_view(&ctx) {
        updates(ui, &view);
        ui.add_space(32.0);
    }
    if let Some(info) = desktop(&ctx) {
        if autostart::supported() {
            start(ui, s, &info);
            ui.add_space(32.0);
        }
        window(ui, s, &info);
        ui.add_space(32.0);
    }
    if let Some(log) = log::of(&ctx) {
        log_group(ui, &log);
    }
}

fn log_group(ui: &mut Ui, log: &log::Log) {
    controls::group_legend(ui, texts::app_log_title(), Some(Scope::Device));
    let mut on = log.verbose();
    let hint = if log.from_env() {
        texts::app_log_from_env()
    } else {
        texts::app_log_verbose_hint()
    };
    if controls::switch_row(
        ui,
        "verbose-log",
        texts::app_log_verbose(),
        Some(hint),
        &mut on,
        log.from_env(),
    ) {
        log.set_verbose(on);
    }
    ui.add_space(12.0);
    controls::row(ui, 8.0, 36.0, |ui| {
        if ui.add(Button::new(texts::app_log_open())).clicked() {
            crate::platform::open_folder(ui.ctx(), log.dir());
        }
    });
}

/// "Updates": the switch, the status line and what can be done now.
fn updates(ui: &mut Ui, view: &SetupView) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    controls::group_legend(ui, texts::app_updates_title(), Some(Scope::Device));
    let mut auto = view.auto_check;
    if controls::switch_row(
        ui,
        "auto-check",
        texts::app_auto_check(),
        None,
        &mut auto,
        view.checking,
    ) {
        update::ask(&ctx, SetupAsk::AutoCheck(auto));
    }
    ui.add_space(12.0);
    let width = ui.available_width();
    let line = view.status();
    // An update there (or at work) is the news: body text, not a hint.
    let news = view.available.is_some() && !view.checking;
    let (style, color) = if news {
        (text::BODY, c.text)
    } else {
        (controls::HINT, c.muted)
    };
    let width_text = width.min(529.9);
    say(
        ui,
        "status",
        &line,
        (style, color),
        width_text,
        Role::Status,
    );
    if let Some(detail) = view.detail.as_deref() {
        ui.add_space(6.0);
        let line = gelabber_i18n::app::details(detail);
        say(
            ui,
            "detail",
            &line,
            (controls::HINT, c.muted),
            width_text,
            Role::Label,
        );
    }
    let notice = view.notice.as_ref();
    if let Some(done) = notice.and_then(update::Notice::progress) {
        ui.add_space(6.0);
        let (track, _) = ui.allocate_exact_size(vec2(width.min(320.0), 3.0), Sense::hover());
        ui.painter().rect_filled(track, corner(2.0), c.border);
        let bar = Rect::from_min_size(track.min, vec2(track.width() * done, 3.0));
        ui.painter().rect_filled(bar, corner(2.0), c.accent);
    }
    // What the update found offers here; a package manager's says so in the line.
    let offer = notice.map(|n| n.offer);
    if let Some(n) = notice.filter(|n| matches!(n.offer, Offer::PackageManager(_))) {
        ui.add_space(6.0);
        let hint = (controls::HINT, c.muted);
        say(ui, "manager", &n.text(), hint, width_text, Role::Label);
    }
    if offer == Some(Offer::Restart) && view.can_install() {
        // What the install does, with the status it explains.
        ui.add_space(2.0);
        let hint = (controls::HINT, c.muted);
        let restart = texts::app_restart_note();
        say(ui, "restart", restart, hint, width_text, Role::Label);
    }
    ui.add_space(12.0);
    controls::row(ui, 8.0, 36.0, |ui| {
        if offer == Some(Offer::Restart) && (view.can_install() || view.installing()) {
            let install = Button::new(gelabber_i18n::app::update_install())
                .primary()
                .pending(view.installing().then_some(texts::app_installing()));
            if ui.add(install).clicked() {
                update::ask(&ctx, SetupAsk::Install);
            }
        }
        if offer == Some(Offer::Download)
            && let Some(n) = notice
            && ui
                .add(
                    Button::new(gelabber_i18n::app::update_download())
                        .primary()
                        .external(),
                )
                .clicked()
        {
            crate::platform::open_link(&ctx, &update::release_page(&n.version));
        }
        let check = Button::new(texts::app_check_updates())
            .pending(view.checking.then_some(texts::app_checking_updates()))
            .disabled(view.installing());
        if ui.add(check).clicked() {
            update::ask(&ctx, SetupAsk::CheckNow);
        }
    });
}

/// A line of text that is also in the accessibility tree, as `role`.
fn say(ui: &mut Ui, id: &str, line: &str, look: (TextStyle, Color32), width: f32, role: Role) {
    let rect = controls::paragraph(ui, line, look.0, look.1, width);
    let response = ui.interact(rect, Id::unique(("gelabber-app-line", id)), Sense::hover());
    crate::widgets::announce(&response, role, line);
}

/// A hint under a group, in the hint's colour or as an error; screen
/// readers find it too.
fn note(ui: &mut Ui, line: &str, error: bool) {
    let theme = Theme::of(ui.ctx());
    let look = if error {
        (text::META, theme.c.danger)
    } else {
        (controls::HINT, theme.c.muted)
    };
    ui.add_space(6.0);
    let w = ui.available_width().min(529.9);
    say(ui, line, line, look, w, Role::Label);
}

/// "Start" (GEL-253): the system's autostart entry, read from the system,
/// and starting in the tray, which needs a tray the window can hide in.
fn start(ui: &mut Ui, s: &mut State, info: &DesktopInfo) {
    let ctx = ui.ctx().clone();
    if let Some(change) = &s.autostart_change {
        match change.try_recv() {
            Ok(done) => {
                s.autostart_change = None;
                s.autostart_failed = done.as_ref().err().cloned();
                s.autostart = Some(done.or_else(|_| autostart::status()).unwrap_or(Status::Off));
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            Err(mpsc::TryRecvError::Disconnected) => s.autostart_change = None,
        }
    }
    let status = *s.autostart.get_or_insert_with(|| {
        autostart::status().unwrap_or_else(|e| {
            tracing::warn!("autostart: {e}");
            Status::Off
        })
    });
    controls::group_legend(ui, texts::app_start_title(), Some(Scope::Device));
    let mut on = status == Status::On;
    let busy = s.autostart_change.is_some() || status == Status::SwitchedOff;
    let hint = if cfg!(target_os = "linux") && !crate::platform::flatpak() {
        Some(texts::app_autostart_hint_linux())
    } else {
        None
    };
    if controls::switch_row(ui, "autostart", texts::app_autostart(), hint, &mut on, busy) {
        let (done, change) = mpsc::channel();
        s.autostart_change = Some(change);
        s.autostart_failed = None;
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("gelabber-autostart".into())
            .spawn(move || {
                let _ = done.send(autostart::set(on));
                wake.request_repaint();
            });
        if let Err(e) = spawned {
            s.autostart_change = None;
            s.autostart_failed = Some(e.to_string());
        }
    }
    if status == Status::SwitchedOff {
        note(ui, texts::app_autostart_switched_off(), false);
    }
    if let Some(failed) = &s.autostart_failed {
        note(ui, &texts::app_autostart_failed(failed), true);
    }
    if status == Status::On && info.can_hide_in_tray() {
        ui.add_space(12.0);
        let mut hidden = info.start_hidden;
        if controls::switch_row(
            ui,
            "start-hidden",
            texts::app_start_hidden(),
            Some(texts::app_start_hidden_hint()),
            &mut hidden,
            false,
        ) {
            s.setting_failed = crate::platform::set_start_hidden(&ctx, hidden).is_err();
        }
    }
}

/// "Fenster": closing into the tray (CloseToTray.tsx), with a tray the
/// window can hide in, and drawing without the graphics card.
fn window(ui: &mut Ui, s: &mut State, info: &DesktopInfo) {
    let ctx = ui.ctx().clone();
    controls::group_legend(ui, texts::app_window_title(), Some(Scope::Device));
    if info.can_hide_in_tray() {
        let mut on = info.close_to_tray;
        if controls::switch_row(
            ui,
            "close-to-tray",
            texts::app_close_to_tray(),
            Some(texts::app_close_to_tray_hint()),
            &mut on,
            false,
        ) {
            s.setting_failed = crate::platform::set_close_to_tray(&ctx, on).is_err();
        }
        ui.add_space(12.0);
    } else if info.tray {
        // Wayland: why both tray options are missing.
        note(ui, texts::app_wayland_tray(), false);
        ui.add_space(12.0);
    }
    let drawing = info.drawing;
    let mut software = drawing.setting;
    let missing = !drawing.available && !software;
    if controls::switch_row(
        ui,
        "software-render",
        texts::app_software_render(),
        Some(texts::app_software_render_hint()),
        &mut software,
        missing,
    ) {
        s.setting_failed = crate::platform::set_software_render(&ctx, software).is_err();
    }
    if missing {
        note(ui, texts::app_software_render_missing(), false);
    }
    if let Some(why) = drawing.software {
        let line = match why {
            Software::Setting => texts::app_software_now_setting(),
            Software::StartOption => texts::app_software_now_option(),
            Software::Fallback => texts::app_software_now_fallback(),
        };
        note(ui, line, false);
    }
    if s.setting_failed {
        note(ui, texts::app_setting_failed(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::{description, log};
    use crate::app::testkit::{FakeApi, launcher, wait_for, wait_for_label, workspace};
    use crate::app::testkit::{click_node, click_role, id_of};
    use crate::platform::paths::testing::TempConfig;
    use crate::platform::update::{
        Manager, Notice, Offer, Phase, SetupAsk, SetupView, show_setup, take_ask,
    };
    use crate::platform::{DesktopInfo, Drawing, Software, settings, show_desktop_info};
    use crate::setup::Launcher;
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};

    type Harness = egui_kittest::Harness<'static, Launcher>;

    const AUTO: &str = "Beim Start und alle 6 Stunden nach Updates suchen";
    const TRAY: &str = "Fenster schließen minimiert in den Infobereich";

    /// The row and the switch in it are both named after the setting.
    fn switch<'h>(harness: &'h Harness, label: &'h str) -> egui_kittest::Node<'h> {
        harness
            .get_all_by_role_and_label(Role::Switch, label)
            .next()
            .expect(label)
    }

    /// Listed once it has something; the switch, the check and the right
    /// install action for how the app came; "Fenster" with a tray only.
    #[test]
    fn the_app_area_shows_the_updates_and_the_window() {
        let _config = TempConfig::new("settings-app");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Darstellung");
        harness.run_steps(3);
        assert!(
            harness.query_by_role_and_label(Role::Link, "App").is_none(),
            "nothing to show, not listed"
        );

        let latest = SetupView {
            current: "0.9.0".into(),
            auto_check: true,
            checked: true,
            ..SetupView::default()
        };
        show_setup(&harness.ctx, Some(latest.clone()));
        harness.run_steps(3);
        click_role(&mut harness, Role::Link, "App");
        wait_for_label(&mut harness, "Nach Updates suchen");
        assert_eq!(description(&harness.ctx), "Updates und Log dieser App.");
        assert!(harness.query_by_label(TRAY).is_none());
        let status = harness.get_by_label("Installiert: 0.9.0. Das ist die neueste Version.");
        assert_eq!(status.accesskit_node().role(), Role::Status);
        assert!(harness.query_by_label("Update installieren").is_none());
        click_node(&mut harness, AUTO, |h| {
            h.get_all_by_role_and_label(Role::Switch, AUTO)
                .next()
                .map(id_of)
        });
        harness.run_steps(3);
        assert_eq!(take_ask(&harness.ctx), Some(SetupAsk::AutoCheck(false)));
        click_role(&mut harness, Role::Button, "Nach Updates suchen");
        harness.run_steps(3);
        assert_eq!(take_ask(&harness.ctx), Some(SetupAsk::CheckNow));

        // The Windows setup: "Update installieren", and what it does.
        let offer = |offer, phase| SetupView {
            available: Some("0.9.1".into()),
            installs: offer == Offer::Restart,
            notice: Some(Notice {
                phase,
                ..Notice::new("0.9.1", offer)
            }),
            ..latest.clone()
        };
        show_setup(&harness.ctx, Some(offer(Offer::Restart, Phase::Offer)));
        harness.run_steps(3);
        harness.get_by_label("Installiert: 0.9.0. Verfügbar: 0.9.1.");
        harness.get_by_label("Zum Installieren startet die App neu.");
        click_role(&mut harness, Role::Button, "Update installieren");
        harness.run_steps(3);
        assert_eq!(take_ask(&harness.ctx), Some(SetupAsk::Install));

        // At work: no second check, the install button busy.
        let downloading = Phase::Downloading {
            downloaded: 1,
            total: Some(4),
        };
        show_setup(&harness.ctx, Some(offer(Offer::Restart, downloading)));
        harness.run_steps(3);
        harness.get_by_label("Update wird geladen … 25 %");
        let busy = harness.get_by_role_and_label(Role::Button, "Wird installiert…");
        assert!(busy.accesskit_node().is_disabled());
        let check = harness.get_by_role_and_label(Role::Button, "Nach Updates suchen");
        assert!(check.accesskit_node().is_disabled());
        assert!(
            harness
                .query_by_label("Zum Installieren startet die App neu.")
                .is_none()
        );

        // The tarball links the release; pacman's says where updates come from.
        show_setup(&harness.ctx, Some(offer(Offer::Download, Phase::Offer)));
        harness.run_steps(3);
        let download = harness.get_by_role_and_label(Role::Button, "Update herunterladen");
        assert_eq!(
            download.accesskit_node().description().as_deref(),
            Some("Öffnet im Browser")
        );
        assert!(harness.query_by_label("Update installieren").is_none());
        show_setup(
            &harness.ctx,
            Some(offer(Offer::PackageManager(Manager::Pacman), Phase::Offer)),
        );
        harness.run_steps(3);
        assert!(harness.query_by_label_contains("über pacman").is_some());
        assert!(harness.query_by_label("Update herunterladen").is_none());
        // The Flatpak's: the software centre, nothing to download.
        show_setup(
            &harness.ctx,
            Some(offer(Offer::PackageManager(Manager::Flatpak), Phase::Offer)),
        );
        harness.run_steps(3);
        assert!(
            harness
                .query_by_label_contains("über die Softwareverwaltung")
                .is_some()
        );
        assert!(harness.query_by_label("Update herunterladen").is_none());

        // With a tray: "Fenster" and its switch, moved from Benachrichtigungen.
        show_desktop_info(
            &harness.ctx,
            Some(DesktopInfo {
                tray: true,
                window_hides: true,
                system_notifications: true,
                ..DesktopInfo::default()
            }),
        );
        harness.run_steps(3);
        let tray = switch(&harness, TRAY);
        assert_eq!(tray.accesskit_node().toggled(), Some(Toggled::False));
        assert_eq!(
            description(&harness.ctx),
            "Updates, Start, Fenster und Log dieser App."
        );
        show_setup(&harness.ctx, None);
        assert_eq!(
            description(&harness.ctx),
            "Start, Fenster und Log dieser App."
        );
    }

    const AUTOSTART: &str = "Mit dem System starten";
    const HIDDEN: &str = "Im Hintergrund starten";
    const SOFTWARE: &str = "Ohne Grafikkarte zeichnen";

    fn toggled(harness: &egui_kittest::Harness<'_, Launcher>, label: &str) -> Option<Toggled> {
        harness
            .query_all_by_role_and_label(Role::Switch, label)
            .next()
            .and_then(|n| n.accesskit_node().toggled())
    }

    fn flip(harness: &mut Harness, label: &str) {
        click_node(harness, label, |h| {
            h.get_all_by_role_and_label(Role::Switch, label)
                .next()
                .map(id_of)
        });
    }

    /// GEL-253: "Mit dem System starten" writes and removes the entry the
    /// system reads, and only while it is on offers "Im Hintergrund
    /// starten"; on Wayland both tray options are missing and the page
    /// says why; "Ohne Grafikkarte zeichnen" is kept for the next start,
    /// says why this start draws without the graphics card, and is missing
    /// without a software renderer.
    #[test]
    fn the_app_area_starts_with_the_system_and_draws_without_the_graphics_card() {
        let config = TempConfig::new("settings-app-start");
        let entry = config.dir.join("autostart").join("gelabber.desktop");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Darstellung");
        let x11 = DesktopInfo {
            tray: true,
            window_hides: true,
            system_notifications: true,
            drawing: Drawing {
                available: true,
                ..Drawing::default()
            },
            ..DesktopInfo::default()
        };
        show_desktop_info(&harness.ctx, Some(x11));
        harness.run_steps(3);
        click_role(&mut harness, Role::Link, "App");
        wait_for(&mut harness, AUTOSTART, |h| toggled(h, AUTOSTART).is_some());
        assert_eq!(toggled(&harness, AUTOSTART), Some(Toggled::False));
        assert!(harness.query_by_label(HIDDEN).is_none());

        flip(&mut harness, AUTOSTART);
        wait_for(&mut harness, "the entry written", |h| {
            toggled(h, AUTOSTART) == Some(Toggled::True)
        });
        let text = std::fs::read_to_string(&entry).unwrap();
        assert!(text.contains(" --autostart\n"), "{text}");
        wait_for(&mut harness, HIDDEN, |h| toggled(h, HIDDEN).is_some());
        assert_eq!(toggled(&harness, HIDDEN), Some(Toggled::False));
        flip(&mut harness, HIDDEN);
        harness.run_steps(3);
        assert!(settings::start_hidden());
        assert_eq!(toggled(&harness, HIDDEN), Some(Toggled::True));

        // Switched off, the file goes, and the option that needs it.
        flip(&mut harness, AUTOSTART);
        wait_for(&mut harness, "the entry removed", |h| {
            toggled(h, AUTOSTART) == Some(Toggled::False)
        });
        assert!(!entry.exists());
        assert!(harness.query_by_label(HIDDEN).is_none());

        // Wayland: no tray options, and why.
        show_desktop_info(
            &harness.ctx,
            Some(DesktopInfo {
                window_hides: false,
                ..x11
            }),
        );
        harness.run_steps(3);
        assert!(harness.query_by_label(TRAY).is_none());
        assert!(
            harness
                .query_by_label_contains("Unter Wayland kann die App")
                .is_some()
        );

        // Drawing: kept for the next start.
        assert_eq!(toggled(&harness, SOFTWARE), Some(Toggled::False));
        flip(&mut harness, SOFTWARE);
        harness.run_steps(3);
        assert!(settings::software_render());
        assert_eq!(toggled(&harness, SOFTWARE), Some(Toggled::True));
        assert!(harness.query_by_label_contains("zeichnet gerade").is_none());

        // The graphics card failed at start, and nothing draws in software
        // for the next one: the switch is missing, with what it needs.
        settings::set_software_render(false).unwrap();
        show_desktop_info(
            &harness.ctx,
            Some(DesktopInfo {
                drawing: Drawing {
                    setting: false,
                    software: Some(Software::Fallback),
                    available: false,
                },
                ..x11
            }),
        );
        harness.run_steps(3);
        assert!(switch(&harness, SOFTWARE).accesskit_node().is_disabled());
        assert!(harness.query_by_label_contains("vulkan-swrast").is_some());
        assert!(
            harness
                .query_by_label_contains("weil die Grafikkarte beim Start nicht ging")
                .is_some()
        );
    }

    #[test]
    fn the_log_opens_its_folder_and_takes_more_details() {
        let _config = TempConfig::new("settings-app-log");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/appearance");
        wait_for_label(&mut harness, "Darstellung");
        let dir = std::path::PathBuf::from("/home/lena/.config/gelabber");
        let (log, _filter) = log::Log::new(dir.clone(), None);
        log::show(&harness.ctx, log);
        harness.run_steps(3);
        click_role(&mut harness, Role::Link, "App");
        wait_for_label(&mut harness, "Log-Ordner öffnen");
        assert_eq!(description(&harness.ctx), "Log dieser App.");

        let opened = crate::platform::open_testing::Recording::start();
        click_role(&mut harness, Role::Button, "Log-Ordner öffnen");
        harness.run_steps(2);
        assert_eq!(opened.opened(), ["/home/lena/.config/gelabber"]);

        let verbose = "Ausführliches Log";
        click_node(&mut harness, verbose, |h| {
            h.get_all_by_role_and_label(Role::Switch, verbose)
                .next()
                .map(id_of)
        });
        harness.run_steps(3);
        assert!(log::of(&harness.ctx).expect("the log").verbose());
        assert_eq!(
            switch(&harness, verbose).accesskit_node().toggled(),
            Some(Toggled::True)
        );

        let from_env = tracing_subscriber::EnvFilter::new("info");
        log::show(&harness.ctx, log::Log::new(dir, Some(from_env)).0);
        harness.run_steps(3);
        assert!(switch(&harness, verbose).accesskit_node().is_disabled());
    }
}
