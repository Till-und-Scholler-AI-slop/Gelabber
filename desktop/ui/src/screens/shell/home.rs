//! `/` (pages/WorkspaceIndexPage.tsx): back to the last server or DM, or
//! the first server; someone without servers gets the welcome with
//! "Server erstellen" and "Server beitreten".

use egui::{Rect, Stroke, StrokeKind, Ui, Vec2, pos2};
use gelabber_i18n::{common, shell};

use super::state::{self, Place};
use crate::app::AppCtx;
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::{Button, ButtonSize};

/// `startPlace`: sends "/" on. True when it did or still waits for the
/// lists, false when the welcome is to be drawn.
pub fn redirect(ui: &Ui, app: &mut AppCtx) -> bool {
    let (servers_loaded, servers, dms_loaded, dms, user) = app.client.with_state(|s| {
        (
            s.servers_loaded,
            s.servers.iter().map(|v| v.id).collect::<Vec<_>>(),
            s.dms_loaded || matches!(s.op("bootstrap"), Some(gelabber_client::OpState::Failed(_))),
            s.dms
                .iter()
                .map(gelabber_client::Conversation::id)
                .collect::<Vec<_>>(),
            s.me().map(|m| m.id),
        )
    });
    if !servers_loaded {
        // A failed load shows the welcome with its error.
        return !failed(ui.ctx(), app);
    }
    // One being left stays listed until its request ends: not a way back.
    let left = state::with(ui.ctx(), |s| s.left.clone());
    let servers: Vec<_> = servers
        .into_iter()
        .filter(|id| !left.contains(id))
        .collect();
    let remembered = state::memory(ui.ctx(), user).place;
    let target = match remembered {
        Some(Place::Server(id)) if servers.contains(&id) => Some(format!("/s/{id}")),
        Some(Place::Dm(id)) if dms.contains(&id) => Some(format!("/d/{id}")),
        Some(Place::Dm(_)) if !dms_loaded => return true,
        _ => servers.first().map(|id| format!("/s/{id}")),
    };
    match target {
        Some(target) => {
            app.nav.replace(&target);
            true
        }
        None => false,
    }
}

/// The first load failed (`isError` of the server list).
fn failed(ctx: &egui::Context, app: &AppCtx) -> bool {
    let loaded = app.client.with_state(|s| s.servers_loaded);
    bootstrap_failed(ctx, app.client, loaded)
}

/// Whether the workspace's first load failed and `loaded` is still false.
/// It stays failed while "Erneut versuchen" runs, as a query keeps
/// `isError` during its refetch: the error shows with a pending button
/// instead of falling back to the skeleton.
pub fn bootstrap_failed(
    ctx: &egui::Context,
    client: &gelabber_client::Client,
    loaded: bool,
) -> bool {
    use gelabber_client::OpState;
    let id = egui::Id::unique("gelabber-bootstrap-failed");
    let op = client.with_state(|s| s.op("bootstrap").cloned());
    let failed = match op {
        _ if loaded => false,
        Some(OpState::Failed(_)) => true,
        Some(OpState::Pending) => ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false),
        _ => false,
    };
    ctx.data_mut(|d| d.insert_temp(id, failed));
    failed
}

/// Whether "/" still waits for the lists (`MainSkeleton kind="overview"`).
pub fn loading(ctx: &egui::Context, app: &AppCtx) -> bool {
    app.client.with_state(|s| !s.servers_loaded) && !failed(ctx, app)
}

/// `.welcome__error`: the alert and "Erneut versuchen" in one row under
/// the greeting (margin-top 20, padding 10 12, the 3px danger bar).
fn welcome_error(ui: &mut Ui, app: &mut AppCtx, left: f32, top: f32, width: f32) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let message = shell::welcome_load_failed();
    let block = Block::single(ui, message, text::BODY, c.danger);
    let width = width.min(2.0 * 360.0 + 16.0);
    let rect = Rect::from_min_size(pos2(left, top), Vec2::new(width, 10.0 + 32.0 + 10.0));
    let painter = ui.painter().clone();
    painter.rect_filled(
        rect,
        corner(theme.radius.sm),
        crate::theme::over(c.bg, c.danger_bg, 0.18),
    );
    painter
        .with_clip_rect(Rect::from_min_max(
            rect.min,
            pos2(rect.left() + 3.0, rect.bottom()),
        ))
        .rect_filled(rect, corner(theme.radius.sm), c.danger);
    let text_top = rect.center().y - block.height() / 2.0;
    block.paint(&painter, pos2(rect.left() + 15.0, text_top));
    let alert = ui.interact(
        Rect::from_min_size(pos2(rect.left() + 15.0, text_top), block.size()),
        egui::Id::unique("welcome-error"),
        egui::Sense::hover(),
    );
    crate::widgets::announce(&alert, egui::Role::Alert, message);
    let pending = app
        .client
        .with_state(|s| matches!(s.op("bootstrap"), Some(gelabber_client::OpState::Pending)));
    let label = common::try_again();
    let bw = Block::single(ui, label, text::UI, c.text).width() + 26.0;
    let button = Rect::from_min_size(
        pos2(rect.left() + 15.0 + block.width() + 12.0, rect.top() + 10.0),
        Vec2::new(bw, 32.0),
    );
    if ui
        .put(
            button,
            Button::new(label)
                .small()
                .pending(pending.then_some(common::loading())),
        )
        .clicked()
        && !pending
    {
        app.client.bootstrap();
    }
    rect.height() + 20.0
}

/// `.welcome`: the header line, then padding 40 32 32, the greeting and two
/// 360px cards.
pub fn welcome(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    crate::gradient::paint_page(ui.painter(), rect);
    // The header line other pages have, with the channel list's button.
    crate::screens::settings::controls::header(ui, rect, "", None);
    let rect = Rect::from_min_max(pos2(rect.left(), rect.top() + 52.0), rect.max);
    let name = app.client.with_state(|s| s.me().map(|m| m.name.clone()));
    let title = match name {
        Some(name) => shell::welcome_title_named(&name),
        None => shell::welcome_title().to_owned(),
    };
    let left = rect.left() + 32.0;
    let width = rect.width() - 64.0;
    let h1 = Block::wrapped(ui, &title, text::HERO.tracking(-0.035), c.text, width);
    h1.paint(ui.painter(), pos2(left, rect.top() + 40.0));
    let mut top = rect.top() + 40.0 + h1.height() + 32.0;
    if failed(ui.ctx(), app) {
        top += welcome_error(ui, app, left, rect.top() + 40.0 + h1.height() + 20.0, width) - 20.0
            + 12.0;
    }
    let card_w = ((width - 16.0) / 2.0).min(360.0);
    let card_h = 20.0 + 20.8 + 8.0 + 21.0 + 12.0 + 44.0 + 20.0;
    for i in 0..2 {
        let card = Rect::from_min_size(
            pos2(left + i as f32 * (card_w + 16.0), top),
            Vec2::new(card_w, card_h),
        );
        ui.painter().rect(
            card,
            corner(theme.radius.lg),
            c.panel,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
        let inner = card.shrink(21.0);
        let (h2, p) = if i == 0 {
            (
                shell::welcome_create_title(),
                Some(shell::welcome_create_lead()),
            )
        } else {
            (shell::welcome_join_title(), None)
        };
        let block = Block::single(ui, h2, text::TITLE_SM, c.text);
        block.paint(ui.painter(), inner.min);
        if let Some(p) = p {
            let y = inner.top() + block.height() + 8.0;
            let block = Block::wrapped(ui, p, text::BODY, c.muted, inner.width());
            block.paint(ui.painter(), pos2(inner.left(), y));
        }
        let action = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 44.0), inner.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(action));
        if i == 0 {
            if child
                .add(
                    Button::new(shell::welcome_create_action())
                        .primary()
                        .size(ButtonSize::Lg)
                        .fill(),
                )
                .clicked()
            {
                super::dialogs::open_add(ui.ctx(), state::AddStep::Create);
            }
        } else if child
            .add(
                Button::new(shell::welcome_join_title())
                    .size(ButtonSize::Lg)
                    .fill(),
            )
            .clicked()
        {
            super::dialogs::open_add(ui.ctx(), state::AddStep::Join);
        }
    }
    // `.welcome__next`, under the cards: in a narrow window it is wider
    // than one of them.
    let next = Rect::from_min_size(pos2(left, top + card_h + 24.0), Vec2::new(width, 20.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(next));
    super::dialogs::discover_link(&mut child, app);
}

#[cfg(test)]
mod tests {
    use crate::app::testkit::{click_node, click_role, id_of};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use crate::app::testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label};
    use crate::platform::paths::testing::TempConfig;

    /// The lists fail to load (500) until `fail` is cleared.
    fn failing(fail: Arc<AtomicBool>) -> FakeApi {
        FakeApi::start(true, move |method, path, _| {
            (method == "GET" && matches!(path, "/servers" | "/dms") && fail.load(Ordering::SeqCst))
                .then(|| Reply::error(500, "internal"))
        })
    }

    /// WorkspaceIndexPage: the welcome with its error and a retry.
    #[test]
    fn a_failed_server_list_says_so_on_the_welcome() {
        let _config = TempConfig::new("home-failed");
        let fail = Arc::new(AtomicBool::new(true));
        let api = failing(fail.clone());
        let mut harness = launcher(&api, "/");
        let message = "Die Server konnten nicht geladen werden.";
        wait_for_label(&mut harness, message);
        fail.store(false, Ordering::SeqCst);
        click_role(&mut harness, Role::Button, "Erneut versuchen");
        wait_for(&mut harness, "the list", |h| {
            h.query_by_label(message).is_none()
        });
    }

    /// With the error shown nothing moves: the rail's placeholders do not
    /// pulse, so the app does not draw frame after frame.
    #[test]
    fn a_failed_server_list_leaves_the_app_idle() {
        let _config = TempConfig::new("home-failed-idle");
        let api = failing(Arc::new(AtomicBool::new(true)));
        let mut harness = launcher(&api, "/");
        wait_for_label(&mut harness, "Die Server konnten nicht geladen werden.");
        // Settled: the failure's toast and the window's first frames.
        crate::app::testkit::wait_for(&mut harness, "the app to stop repainting", |h| {
            !h.ctx.has_requested_repaint()
        });
    }

    /// GEL-252: while the lists load, the placeholders of the rail, the
    /// channel list and the page pulse. Under reduced motion they stand
    /// still, and the app does not draw frame after frame.
    #[test]
    fn placeholders_stand_still_under_reduced_motion() {
        use crate::app::testkit::{HOME, workspace};
        use crate::screens::settings::prefs::{self, Motion};
        /// Lets the held requests go at the end, also of a failed test.
        struct Release(Arc<AtomicBool>);
        impl Drop for Release {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let _config = TempConfig::new("placeholders-still");
        let release = Release(Arc::new(AtomicBool::new(false)));
        let hold = release.0.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if path.starts_with("/servers") {
                while !hold.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
            workspace(method, path)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for(&mut harness, "the channel list's placeholder", |h| {
            h.query_by_label(gelabber_i18n::shell::sidebar_loading_label())
                .is_some()
        });
        prefs::update(&harness.ctx, |p| p.motion = Motion::Reduce);
        wait_for(&mut harness, "the app to stop repainting", |h| {
            !h.ctx.has_requested_repaint()
        });
        prefs::update(&harness.ctx, |p| p.motion = Motion::Full);
        for _ in 0..10 {
            harness.step();
            assert!(harness.ctx.has_requested_repaint(), "they pulse again");
        }
    }

    /// DmIndexPage and the DM sidebar's placeholder: LoadError and its text.
    #[test]
    fn a_failed_dm_list_says_so_twice() {
        let _config = TempConfig::new("dms-failed");
        let fail = Arc::new(AtomicBool::new(true));
        let api = failing(fail.clone());
        let mut harness = launcher(&api, "/d");
        // Page and sidebar say the same sentence (GEL-250).
        let failed = "Die Direktnachrichten konnten nicht geladen werden.";
        wait_for(&mut harness, "two alerts", |h| {
            h.query_all_by_label(failed).count() == 2
        });
        assert!(harness.query_by_label("Navigation").is_some());
        fail.store(false, Ordering::SeqCst);
        click_node(&mut harness, "a retry button", |h| {
            h.query_all_by_label("Erneut versuchen").next().map(id_of)
        });
        wait_for(&mut harness, "the list", |h| {
            h.query_all_by_label(failed).next().is_none()
        });
    }

    /// "Erneut versuchen" keeps the error up while it runs, with the pending
    /// button (a query's refetch keeps `isError`), instead of the skeleton.
    #[test]
    fn a_retry_keeps_the_error_while_it_runs() {
        let _config = TempConfig::new("dms-retry");
        // 0: the lists fail, 1: they hang, 2: they load.
        let phase = Arc::new(std::sync::atomic::AtomicU8::new(0));
        let serve = phase.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if method != "GET" || !matches!(path, "/servers" | "/dms") {
                return None;
            }
            match serve.load(Ordering::SeqCst) {
                0 => Some(Reply::error(500, "internal")),
                _ => {
                    while serve.load(Ordering::SeqCst) == 1 {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    None
                }
            }
        });
        let mut harness = launcher(&api, "/d");
        use egui_kittest::kittest::NodeT;
        // Page and sidebar say the same sentence (GEL-250); the sidebar's
        // is the left one.
        let failed = "Die Direktnachrichten konnten nicht geladen werden.";
        let lefts = |h: &egui_kittest::Harness<'_, crate::Launcher>| -> Vec<f64> {
            h.query_all_by_label(failed)
                .filter_map(|n| n.accesskit_node().bounding_box())
                .map(|alert| alert.x0)
                .collect()
        };
        wait_for(&mut harness, "two alerts", |h| lefts(h).len() == 2);
        let sidebar = lefts(&harness).into_iter().fold(f64::MAX, f64::min);
        phase.store(1, Ordering::SeqCst);
        click_node(&mut harness, "a retry button", |h| {
            h.query_all_by_label("Erneut versuchen").next().map(id_of)
        });
        wait_for_label(&mut harness, "Wird geladen…");
        harness.run_steps(5);
        // The page keeps its alert while the retry runs.
        let now = lefts(&harness);
        assert!(
            now.iter().any(|x| *x > sidebar),
            "{now:?} right of {sidebar}"
        );
        phase.store(2, Ordering::SeqCst);
        wait_for(&mut harness, "the list", |h| {
            h.query_all_by_label(failed).next().is_none()
        });
    }

    /// Leaving a server sends the user to "/" while the request runs: "/"
    /// does not send them back into it, and its end shows no "not found".
    #[test]
    fn leaving_a_server_does_not_come_back_to_it() {
        use crate::app::testkit::{HOME, workspace};
        let _config = TempConfig::new("leave-server");
        let release = Arc::new(AtomicBool::new(false));
        let left = Arc::new(AtomicBool::new(false));
        let (hold, gone) = (release.clone(), left.clone());
        let api = FakeApi::start(true, move |method, path, _| {
            if method == "POST" && path == format!("/servers/{HOME}/leave") {
                while !hold.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                gone.store(true, Ordering::SeqCst);
                return Some(Reply::json(serde_json::Value::Null));
            }
            if gone.load(Ordering::SeqCst) && path.starts_with(&format!("/servers/{HOME}")) {
                return Some(Reply::error(403, "forbidden"));
            }
            workspace(method, path)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        // What server settings does on "Server verlassen".
        let ctx = harness.ctx.clone();
        let home: uuid::Uuid = HOME.parse().expect("id");
        {
            let app = harness.state_mut().app().expect("app");
            let client = app.client().clone();
            crate::screens::shell::leave_server(&ctx, &client, home);
            client.leave_server(home);
            app.navigate("/");
        }
        let route = |h: &mut egui_kittest::Harness<'_, crate::Launcher>| {
            h.state_mut().app().expect("app").nav().route().clone()
        };
        for _ in 0..30 {
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(10));
            assert_eq!(route(&mut harness), crate::route::Route::Home);
        }
        release.store(true, Ordering::SeqCst);
        wait_for(&mut harness, "the server to go", |h| {
            h.query_by_label("allgemein").is_none() && h.query_by_label("Wohnzimmer").is_none()
        });
        crate::app::testkit::wait_until_idle(&mut harness);
        assert_eq!(route(&mut harness), crate::route::Route::Home);
        assert!(
            harness
                .query_by_label_contains("Server nicht gefunden")
                .is_none()
        );
    }

    /// A failed leave makes the server reachable again; leaving it once
    /// more does not take the old failure for this request's end.
    #[test]
    fn a_failed_leave_is_a_way_back_and_a_second_one_holds() {
        use crate::app::testkit::{HOME, workspace};
        let _config = TempConfig::new("leave-again");
        let fail = Arc::new(AtomicBool::new(true));
        let release = Arc::new(AtomicBool::new(false));
        let (failing, hold) = (fail.clone(), release.clone());
        let api = FakeApi::start(true, move |method, path, _| {
            if method == "POST" && path == format!("/servers/{HOME}/leave") {
                if failing.load(Ordering::SeqCst) {
                    return Some(Reply::error(503, "internal"));
                }
                while !hold.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                return Some(Reply::error(503, "internal"));
            }
            workspace(method, path)
        });
        /// Lets the held request go also when the test fails.
        struct Release(Arc<AtomicBool>);
        impl Drop for Release {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let _release = Release(release.clone());
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        let ctx = harness.ctx.clone();
        let home: uuid::Uuid = HOME.parse().expect("id");
        let leave = |h: &mut egui_kittest::Harness<'_, crate::Launcher>| {
            let app = h.state_mut().app().expect("app");
            let client = app.client().clone();
            crate::screens::shell::leave_server(&ctx, &client, home);
            client.leave_server(home);
            app.navigate("/");
        };
        let route = |h: &mut egui_kittest::Harness<'_, crate::Launcher>| {
            h.state_mut().app().expect("app").nav().route().clone()
        };
        leave(&mut harness);
        // Failed: "/" leads to the server again.
        wait_for(&mut harness, "the way back", |h| {
            h.query_by_label_contains("Server nicht verlassen")
                .is_some()
        });
        wait_for_label(&mut harness, "allgemein");
        fail.store(false, Ordering::SeqCst);
        leave(&mut harness);
        for _ in 0..30 {
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(10));
            assert_eq!(route(&mut harness), crate::route::Route::Home);
        }
    }

    /// While the workspace loads: the sidebar's skeleton and the page's.
    #[test]
    fn loading_shows_skeletons() {
        let _config = TempConfig::new("home-loading");
        /// Lets the held request go also when the test fails.
        struct Release(Arc<AtomicBool>);
        impl Drop for Release {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let release = Release(Arc::new(AtomicBool::new(false)));
        let wait = release.0.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if method == "GET" && path == "/servers" {
                while !wait.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
            None
        });
        let mut harness = launcher(&api, "/d");
        wait_for_label(&mut harness, "Navigation wird geladen");
        wait_for_label(&mut harness, "Wird geladen…");
        release.0.store(true, Ordering::SeqCst);
        wait_for(&mut harness, "the lists", |h| {
            h.query_by_label("Navigation wird geladen").is_none()
        });
    }
}
