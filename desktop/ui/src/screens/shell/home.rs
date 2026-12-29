//! `/` (pages/WorkspaceIndexPage.tsx): back to the last server or DM, or
//! the first server; someone without servers names their own here.

use egui::{Rect, Ui, pos2, vec2};
use gelabber_client::{ChannelKind, OpState};
use gelabber_i18n::{servers, shell};
use uuid::Uuid;

use super::first_steps;
use super::new_server::{Form, first_channel};
use super::state::{self, Place};
use crate::app::AppCtx;
use crate::screens::voice::session;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, Link, TextField, travel};

/// `startPlace`: sends "/" on. True when it did or still waits for the
/// lists, false when the welcome is to be drawn.
pub fn redirect(ui: &Ui, app: &mut AppCtx) -> bool {
    // The first server is in the list a moment before its page here takes
    // the user into its room.
    if state::with(ui.ctx(), |s| {
        s.first_server.as_ref().is_some_and(Form::pending)
    }) {
        return false;
    }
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

/// The page before the first server: its name, the seats that wait in it,
/// and one click to sit down. Below that the ways to someone else's.
pub fn first_server(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    crate::gradient::paint_page(ui.painter(), rect);
    if failed(ui.ctx(), app) {
        let pending = app
            .client
            .with_state(|s| matches!(s.op("bootstrap"), Some(OpState::Pending)));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(space::S6)));
        if crate::widgets::load_error(&mut child, shell::welcome_load_failed(), pending) {
            app.client.bootstrap();
        }
        return;
    }
    let me = app.client.with_state(|s| s.me().map(|m| m.name.clone()));
    let mut form = state::with(ui.ctx(), |s| s.first_server.take())
        .unwrap_or_else(|| Form::first(shell::first_server_name(&me.unwrap_or_default())));
    if let Some(server) = form.made(ui.ctx(), app) {
        enter(ui.ctx(), app, server);
        return;
    }
    let width = COLUMN.min(rect.width() - 2.0 * space::S6);
    let column = Rect::from_center_size(rect.center(), vec2(width, rect.height()));
    let id = egui::Id::unique("first-server-height");
    let height: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(column));
    egui::ScrollArea::vertical()
        .id_salt("first-server")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // A little above the middle, where the eye looks for it.
            ui.add_space(((rect.height() - height) * 0.42).max(space::S5));
            let top = ui.cursor().top();
            form_page(ui, app, &mut form);
            let now = ui.cursor().top() - top + space::S5;
            ui.add_space(space::S5);
            if (now - height).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(id, now));
                ui.ctx().request_discard("height of the first page"); // i18n-ok
            }
        });
    state::with(ui.ctx(), |s| s.first_server = Some(form));
}

/// The widest the page's column gets.
const COLUMN: f32 = 400.0;

fn own_seat_id() -> egui::Id {
    egui::Id::unique("first-server-seat")
}

fn form_page(ui: &mut Ui, app: &mut AppCtx, form: &mut Form) {
    let c = Theme::of(ui.ctx()).c;
    let title = shell::first_server_title();
    let block = Block::wrapped(ui, title, text::PAGE, c.text, ui.available_width());
    let (at, heading) = ui.allocate_exact_size(block.size(), egui::Sense::hover());
    block.paint(ui.painter(), at.min);
    crate::widgets::announce(&heading, egui::Role::Heading, title);
    ui.add_space(space::S4);
    let field = TextField::new(FIELD, &mut form.name)
        .name(title)
        .autofocus(true)
        .char_limit(100)
        .error(form.error.as_deref())
        .show(ui);
    if crate::widgets::field::mounted(ui.ctx(), egui::Id::unique("first-server-name")) {
        select(ui.ctx(), &form.name);
    }
    if field.response.changed() {
        form.error = None;
    }
    ui.add_space(space::S5);
    let side = SEAT.min((ui.available_width() - 3.0 * space::S4) / 4.0);
    let size = vec2(ui.available_width(), first_steps::seats_height(ui, side));
    let (row, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let at = pos2(
        row.center().x - first_steps::seats_width(side) / 2.0,
        row.top(),
    );
    let own = first_steps::seats(ui, app, at, side, None);
    first_steps::sit(ui, app, own, None);
    ui.data_mut(|d| d.insert_temp(own_seat_id(), own));
    ui.add_space(space::S5);
    let create = Button::new(shell::first_server_create())
        .primary()
        .large()
        .fill()
        .pending(form.pending().then_some(servers::form_creating()));
    if ui.add(create).clicked() || field.submitted {
        form.create(app);
    }
    ui.add_space(space::S3);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S5, space::S1);
        let invited = Link::new(shell::first_server_invited()).style(text::UI);
        if ui.add(invited).clicked() {
            super::join::open(ui.ctx());
        }
        super::dialogs::discover_link(ui, app);
    });
}

/// The seats' side where there is room for it.
const SEAT: f32 = 64.0;
const FIELD: &str = "first-server-name";

/// The suggested name is selected: typing puts another in its place.
fn select(ctx: &egui::Context, name: &str) {
    use egui::text::{CCursor, CCursorRange};
    let id = crate::widgets::field::field_id(FIELD);
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    let all = CCursorRange::two(CCursor::new(0), CCursor::new(name.chars().count()));
    state.cursor.set_char_range(Some(all));
    state.store(ctx, id);
}

/// Into the new server's room; the own seat moves along to its overview.
fn enter(ctx: &egui::Context, app: &mut AppCtx, server: Uuid) {
    if let Some(seat) = ctx.data(|d| d.get_temp::<Rect>(own_seat_id())) {
        travel::leave(ctx, first_steps::own_seat(server), seat);
    }
    app.nav.navigate(&format!("/s/{server}"));
    let room = app.client.with_state(|s| {
        let detail = s.detail(server)?;
        first_channel(detail, ChannelKind::Voice).map(|c| c.id)
    });
    if let Some(room) = room {
        session::join(ctx, app, server, room);
    }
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
