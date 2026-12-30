//! This copy of the app in "App & Hilfe": its updates, starting with the
//! system and staying in the tray; and under "Erweitert" drawing without the
//! graphics card and the log.

use std::sync::mpsc;

use egui::{Rect, Sense, Ui, vec2};
use gelabber_i18n::settings as texts;

use super::controls::{self, Named, RowButton, note};
use crate::platform::autostart::{self, Status};
use crate::platform::update::{self, Offer, SetupAsk, SetupView};
use crate::platform::{DesktopInfo, Software, desktop_info, log};
use crate::theme::{Theme, corner, space};
use crate::widgets::{ButtonVariant, StatusTone};

#[derive(Default)]
pub struct State {
    /// The switch whose change desktop.json did not take.
    failed: Option<&'static str>,
    /// What the system has, read when the area showed.
    autostart: Option<Status>,
    /// A change on its way: the Background portal may ask the user first.
    autostart_change: Option<mpsc::Receiver<Result<Status, String>>>,
    /// Why the last change failed.
    autostart_failed: Option<String>,
}

impl State {
    /// Keeps what became of the change `key` made, for the line under it.
    fn keep<E>(&mut self, key: &'static str, saved: Result<(), E>) {
        self.failed = saved.is_err().then_some(key);
    }

    fn say_failed(&self, ui: &mut Ui, key: &'static str) {
        if self.failed == Some(key) {
            controls::failed(ui, key, texts::app_setting_failed());
        }
    }
}

/// The updates and how the app starts and closes; nothing where the running
/// app published neither.
pub fn group(ui: &mut Ui, s: &mut State) {
    let ctx = ui.ctx().clone();
    let updates = update::setup_view(&ctx);
    let info = desktop_info(&ctx);
    if updates.is_none() && info.is_none() {
        return;
    }
    controls::group_legend(ui, texts::about_app_title());
    if let Some(view) = &updates {
        self::updates(ui, view);
    }
    if let Some(info) = &info {
        if autostart::supported() {
            start(ui, s, info);
        }
        tray(ui, s, info);
    }
    controls::group_gap(ui);
}

/// What only someone looking for a fault needs.
pub fn advanced(ui: &mut Ui, s: &mut State) {
    let ctx = ui.ctx().clone();
    if let Some(info) = desktop_info(&ctx) {
        software(ui, s, &info);
    }
    if let Some(log) = log::of(&ctx) {
        let mut on = log.verbose();
        let hint = if log.from_env() {
            texts::app_log_from_env()
        } else {
            texts::app_log_verbose_hint()
        };
        let named = Named::new(texts::app_log_verbose()).hint(hint);
        if controls::switch_row(ui, "verbose-log", named, &mut on, log.from_env()) {
            log.set_verbose(on);
        }
        let open = RowButton::new(texts::app_log_open());
        if controls::action_row(ui, texts::app_log_title(), "", None, Some(open)) {
            crate::platform::open_folder(&ctx, log.dir());
        }
    }
}

/// Whether [`advanced`] has anything to show.
pub fn has_advanced(ctx: &egui::Context) -> bool {
    desktop_info(ctx).is_some() || log::of(ctx).is_some()
}

/// What the updates are at with what can be done now, and the switch.
fn updates(ui: &mut Ui, view: &SetupView) {
    let ctx = ui.ctx().clone();
    let notice = view.notice.as_ref();
    let offer = notice.map(|n| n.offer);
    let mut buttons = vec![
        RowButton::new(texts::app_check_updates())
            .pending(view.checking.then_some(texts::app_checking_updates()))
            .disabled(view.installing()),
    ];
    if offer == Some(Offer::Restart) && (view.can_install() || view.installing()) {
        let install = RowButton::new(gelabber_i18n::app::update_install())
            .variant(ButtonVariant::Primary)
            .pending(view.installing().then_some(texts::app_installing()));
        buttons.push(install);
    }
    if offer == Some(Offer::Download) {
        let download = RowButton::new(gelabber_i18n::app::update_download())
            .variant(ButtonVariant::Primary)
            .external();
        buttons.push(download);
    }
    let line = view.status();
    let status = Some((line.as_str(), StatusTone::Neutral));
    let title = texts::app_updates_title();
    match controls::action_row_buttons(ui, title, &[], "", status, &buttons) {
        Some(0) => update::ask(&ctx, SetupAsk::CheckNow),
        Some(_) if offer == Some(Offer::Restart) => update::ask(&ctx, SetupAsk::Install),
        Some(_) => {
            if let Some(n) = notice {
                crate::platform::open_link(&ctx, &update::release_page(&n.version));
            }
        }
        None => {}
    }
    if let Some(done) = notice.and_then(update::Notice::progress) {
        let c = Theme::of(&ctx).c;
        let width = ui.available_width();
        let (track, _) = ui.allocate_exact_size(vec2(width, 3.0), Sense::hover());
        ui.painter().rect_filled(track, corner(2.0), c.border);
        let bar = Rect::from_min_size(track.min, vec2(track.width() * done, 3.0));
        ui.painter().rect_filled(bar, corner(2.0), c.accent);
        ui.add_space(space::S2);
    }
    if let Some(detail) = view.detail.as_deref() {
        note(
            ui,
            &gelabber_i18n::app::details(detail),
            StatusTone::Neutral,
        );
    }
    // A package manager installs it, or the app restarts for it.
    if let Some(n) = notice.filter(|n| matches!(n.offer, Offer::PackageManager(_))) {
        note(ui, &n.text(), StatusTone::Neutral);
    }
    if offer == Some(Offer::Restart) && view.can_install() {
        note(ui, texts::app_restart_note(), StatusTone::Neutral);
    }
    let mut auto = view.auto_check;
    let named = texts::app_auto_check();
    if controls::switch_row(ui, "auto-check", named, &mut auto, view.checking) {
        update::ask(&ctx, SetupAsk::AutoCheck(auto));
    }
}

/// Starting with the system (GEL-253): its autostart entry, read from the
/// system, and starting in the tray, which needs a tray the window can hide
/// in.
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
    let mut on = status == Status::On;
    let switched_off = status == Status::SwitchedOff;
    let busy = s.autostart_change.is_some() || switched_off;
    let named = Named::new(texts::app_autostart())
        .hint(switched_off.then_some(texts::app_autostart_switched_off()));
    if controls::switch_row(ui, "autostart", named, &mut on, busy) {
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
    if let Some(failed) = &s.autostart_failed {
        note(ui, &texts::app_autostart_failed(failed), StatusTone::Error);
    }
    if status == Status::On && info.can_hide_in_tray() {
        let mut hidden = info.start_hidden;
        let named = texts::app_start_hidden();
        if controls::switch_row(ui, "start-hidden", named, &mut hidden, false) {
            s.keep(
                "start-hidden",
                crate::platform::set_start_hidden(&ctx, hidden),
            );
        }
        s.say_failed(ui, "start-hidden");
    }
}

/// Closing into the tray, with a tray the window can hide in; under Wayland
/// the switch is off and says why.
fn tray(ui: &mut Ui, s: &mut State, info: &DesktopInfo) {
    if !info.tray {
        return;
    }
    let can = info.can_hide_in_tray();
    let mut on = can && info.close_to_tray;
    let named = Named::new(texts::app_close_to_tray()).hint(if can {
        texts::app_close_to_tray_hint()
    } else {
        texts::app_wayland_tray()
    });
    if controls::switch_row(ui, "close-to-tray", named, &mut on, !can) {
        let saved = crate::platform::set_close_to_tray(ui.ctx(), on);
        s.keep("close-to-tray", saved);
    }
    s.say_failed(ui, "close-to-tray");
}

fn software(ui: &mut Ui, s: &mut State, info: &DesktopInfo) {
    let drawing = info.drawing;
    let mut on = drawing.setting;
    let missing = !drawing.available && !on;
    let named = Named::new(texts::app_software_render()).hint(if missing {
        texts::app_software_render_missing()
    } else {
        texts::app_software_render_hint()
    });
    if controls::switch_row(ui, "software-render", named, &mut on, missing) {
        let saved = crate::platform::set_software_render(ui.ctx(), on);
        s.keep("software-render", saved);
    }
    s.say_failed(ui, "software-render");
    // Why this start draws without the graphics card although the switch
    // does not say so.
    match drawing.software {
        Some(Software::StartOption) => {
            note(ui, texts::app_software_now_option(), StatusTone::Neutral);
        }
        Some(Software::Fallback) => {
            note(ui, texts::app_software_now_fallback(), StatusTone::Neutral);
        }
        Some(Software::Setting) | None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::log;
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

    const AUTO: &str = "Automatisch nach Updates suchen";
    const TRAY: &str = "Beim Schließen im Hintergrund weiterlaufen";

    /// The row and the switch in it are both named after the setting.
    fn switch<'h>(harness: &'h Harness, label: &'h str) -> egui_kittest::Node<'h> {
        harness
            .get_all_by_role_and_label(Role::Switch, label)
            .next()
            .expect(label)
    }

    /// "Diese App" once there is something about it; the switch, the check
    /// and the right install action for how the app came; the tray's switch
    /// with a tray only.
    #[test]
    fn the_app_area_shows_the_updates_and_the_window() {
        let _config = TempConfig::new("settings-app");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/app");
        wait_for_label(&mut harness, "Hilfe");
        assert!(harness.query_by_label("Diese App").is_none());

        let latest = SetupView {
            current: "0.9.0".into(),
            auto_check: true,
            checked: true,
            ..SetupView::default()
        };
        show_setup(&harness.ctx, Some(latest.clone()));
        wait_for_label(&mut harness, "Nach Updates suchen");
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
        let busy = harness.get_by_role_and_label(Role::Button, "Wird installiert …");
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
        assert!(
            harness
                .query_by_label_contains("Aktualisiere das Paket")
                .is_some()
        );
        assert!(harness.query_by_label("Update herunterladen").is_none());
        // The Flatpak's: the software centre, nothing to download.
        show_setup(
            &harness.ctx,
            Some(offer(Offer::PackageManager(Manager::Flatpak), Phase::Offer)),
        );
        harness.run_steps(3);
        assert!(
            harness
                .query_by_label_contains("in der Softwareverwaltung")
                .is_some()
        );
        assert!(harness.query_by_label("Update herunterladen").is_none());

        // With a tray: "Fenster" and its switch.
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
    /// starten"; on Wayland the tray's switch is off and says why; "Ohne Grafikkarte zeichnen" is kept for the next start,
    /// says why this start draws without the graphics card, and is missing
    /// without a software renderer.
    #[test]
    fn the_app_area_starts_with_the_system_and_draws_without_the_graphics_card() {
        let config = TempConfig::new("settings-app-start");
        let entry = config.dir.join("autostart").join("gelabber.desktop");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/app");
        wait_for_label(&mut harness, "Hilfe");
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

        // Wayland: the switch rests, and why.
        show_desktop_info(
            &harness.ctx,
            Some(DesktopInfo {
                window_hides: false,
                ..x11
            }),
        );
        harness.run_steps(3);
        let tray = switch(&harness, TRAY);
        assert!(tray.accesskit_node().is_disabled());
        assert_eq!(
            tray.accesskit_node().description().as_deref(),
            Some("Unter Wayland nicht möglich.")
        );

        // Drawing, folded away: kept for the next start.
        let app = harness.state_mut().app().expect("app");
        app.navigate("/settings/app#software-render");
        wait_for(&mut harness, SOFTWARE, |h| toggled(h, SOFTWARE).is_some());
        assert_eq!(toggled(&harness, SOFTWARE), Some(Toggled::False));
        flip(&mut harness, SOFTWARE);
        harness.run_steps(3);
        assert!(settings::software_render());
        assert_eq!(toggled(&harness, SOFTWARE), Some(Toggled::True));
        assert!(harness.query_by_label_contains("ausgefallen").is_none());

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
                .query_by_label_contains("Grafikkarte beim Start ausgefallen")
                .is_some()
        );
    }

    #[test]
    fn the_log_opens_its_folder_and_takes_more_details() {
        let _config = TempConfig::new("settings-app-log");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/settings/app#log");
        wait_for_label(&mut harness, "Hilfe");
        let dir = std::path::PathBuf::from("/home/lena/.config/gelabber");
        let (log, _filter) = log::Log::new(dir.clone(), None);
        log::show(&harness.ctx, log);
        wait_for_label(&mut harness, "Log-Ordner öffnen");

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
