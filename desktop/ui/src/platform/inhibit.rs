//! Keeps the screen on while a received picture plays (GEL-152): a Live or
//! a camera of someone else, as a browser's wake lock does for the web
//! client. Talk alone and the own preview keep nothing awake.
//!
//! A tile says so each time it paints such a picture ([`picture_shown`]);
//! one thread holds the system's inhibition while the last of these is
//! younger than [`HOLD`] and lets go after. Paints, not a start and an end:
//! a window the system stops drawing (minimised, on another Wayland
//! workspace) runs no pass that could say its picture went, and shows nobody
//! a picture either.
//!
//! Not every pass shows its window, though, and those do not count
//! ([`picture_shown`]): the main window hidden in the tray still runs its
//! passes (eframe takes a window for hidden only when it is minimised or
//! covered), and so does a minimised or covered main window for a video
//! window of its own that is on screen.
//!
//! How, the first that works:
//! - Linux: the XDG portal's `org.freedesktop.portal.Inhibit` with the flag
//!   idle, else `org.freedesktop.ScreenSaver.Inhibit` on the session bus,
//!   else nothing. The portal counts once it took the call; the answer its
//!   backend sends later on the request object is not waited for.
//! - Windows: `SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_CONTINUOUS)`
//!   on the thread, which keeps the display on until the thread clears it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Context, Id, ViewportId};
use parking_lot::{Condvar, Mutex, MutexGuard};

/// How long after a picture's last paint the screen stays on: longer than
/// [`BEAT`] and than a pass that takes its time, far shorter than any
/// screen timeout.
pub const HOLD: Duration = Duration::from_secs(5);

/// How soon a window that shows a received picture paints again, also when
/// the picture stands still: its next paint renews the hold.
pub const BEAT: Duration = Duration::from_secs(1);

/// How long a system that refused is left alone before it is asked again
/// for the pictures still playing: a portal that was not up yet at login
/// takes the next call.
pub const RETRY: Duration = Duration::from_secs(60);

/// The system's side: keeping the screen on, and letting it go dark again.
/// May block for a moment; runs on the inhibit thread only.
pub trait Inhibitor: Send {
    /// False where the system has no way or refuses.
    fn inhibit(&mut self) -> bool;
    fn release(&mut self);
}

#[derive(Default)]
struct Seen {
    /// The last paint of a received picture.
    at: Option<Instant>,
    /// The thread sleeps without a deadline: the next paint wakes it.
    asleep: bool,
    /// The app ends: the thread lets go and returns.
    stopped: bool,
}

/// What the windows tell the thread.
#[derive(Default)]
pub struct Watching {
    seen: Mutex<Seen>,
    changed: Condvar,
}

impl Watching {
    /// A received picture is on screen now.
    fn mark(&self) {
        let mut seen = self.seen.lock();
        // The time is taken under the lock: one taken before could be
        // older than the thread's last look by the time it gets here.
        self.mark_at(&mut seen, Instant::now());
    }

    fn mark_at(&self, seen: &mut Seen, now: Instant) {
        seen.at = Some(now);
        // Whether the thread sleeps is its own word, not a guess from the
        // times: a paint close after the last one must wake it too.
        if seen.asleep {
            seen.asleep = false;
            self.changed.notify_all();
        }
    }

    fn stop(&self) {
        self.seen.lock().stopped = true;
        self.changed.notify_all();
    }

    #[cfg(test)]
    pub(crate) fn last(&self) -> Option<Instant> {
        self.seen.lock().at
    }
}

fn id() -> Id {
    Id::unique("gelabber-screen-awake")
}

/// The context's [`Watching`]: every window of the app shares it.
pub fn watching(ctx: &Context) -> Arc<Watching> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Watching>>(id()).clone())
}

fn tray_id() -> Id {
    Id::unique("gelabber-screen-awake-tray")
}

/// The main window is hidden in the tray, or back: said by the platform
/// every pass, since the window's own state does not tell.
pub fn in_tray(ctx: &Context, hidden: bool) {
    ctx.data_mut(|d| d.insert_temp(tray_id(), hidden));
}

/// Whether the main window is hidden in the tray.
pub fn is_in_tray(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(tray_id())).unwrap_or(false)
}

/// Whether this pass's window is on screen. A pass also runs for the main
/// window in the tray, and for a minimised or covered one whose video
/// window is on screen.
fn window_shown(ctx: &Context) -> bool {
    let in_tray = ctx.viewport_id() == ViewportId::ROOT && is_in_tray(ctx);
    !in_tray && ctx.input(|i| i.viewport().visible()) != Some(false)
}

/// A tile paints a picture received from someone else in this pass. Where
/// the window is on screen, it paints again within [`BEAT`], so a still
/// picture keeps counting for as long as the system draws the window.
pub fn picture_shown(ctx: &Context) {
    if !window_shown(ctx) {
        return;
    }
    watching(ctx).mark();
    ctx.request_repaint_after(BEAT);
}

/// Holds the inhibition while a picture was painted within `hold`.
struct Keeper<I> {
    inhibitor: I,
    hold: Duration,
    held: bool,
    /// When the system refused for the pictures now showing: it is asked
    /// again [`RETRY`] later and for the next pictures, not on every look.
    refused: Option<Instant>,
}

impl<I: Inhibitor> Keeper<I> {
    fn new(inhibitor: I, hold: Duration) -> Self {
        Self {
            inhibitor,
            hold,
            held: false,
            refused: None,
        }
    }

    /// One look at the clock: holds or lets go. Returns when the hold runs
    /// out unless a picture is painted before; `None` while nobody watches.
    /// A picture that plays on brings a look at least once per hold, which
    /// is often enough to ask a system that refused again.
    fn look(&mut self, seen: Option<Instant>, now: Instant) -> Option<Instant> {
        let until = seen.map(|at| at + self.hold).filter(|until| *until > now);
        if until.is_some() {
            let ask = self.refused.is_none_or(|at| now >= at + RETRY);
            if !self.held && ask {
                self.held = self.inhibitor.inhibit();
                self.refused = (!self.held).then_some(now);
            }
        } else {
            self.let_go();
        }
        until
    }

    fn let_go(&mut self) {
        if self.held {
            self.inhibitor.release();
            self.held = false;
        }
        self.refused = None;
    }
}

/// The thread's loop: sleeps until the hold runs out, or, while nobody
/// watches, until the next picture. `now` is the clock its looks read.
fn run(watching: &Watching, inhibitor: impl Inhibitor, hold: Duration, now: fn() -> Instant) {
    let mut keeper = Keeper::new(inhibitor, hold);
    let mut seen = watching.seen.lock();
    while !seen.stopped {
        let at = seen.at;
        // Unlocked: the system's answer may take a moment, and a tile's
        // paint must not wait for it.
        let until = MutexGuard::unlocked(&mut seen, || keeper.look(at, now()));
        if seen.stopped || seen.at != at {
            continue;
        }
        match until {
            Some(until) => {
                watching.changed.wait_until(&mut seen, until);
            }
            None => {
                seen.asleep = true;
                watching.changed.wait(&mut seen);
                seen.asleep = false;
            }
        }
    }
    drop(seen);
    keeper.let_go();
}

/// The inhibit thread; dropping it lets the screen go dark again.
pub struct Screen {
    watching: Arc<Watching>,
}

impl Screen {
    /// Starts the thread for `ctx`'s windows with the system's way.
    pub fn start(ctx: &Context) -> Option<Self> {
        Self::start_with(watching(ctx), system(), HOLD, Instant::now)
    }

    fn start_with(
        watching: Arc<Watching>,
        inhibitor: impl Inhibitor + 'static,
        hold: Duration,
        now: fn() -> Instant,
    ) -> Option<Self> {
        let thread = watching.clone();
        let spawned = std::thread::Builder::new()
            .name("gelabber-inhibit".into())
            .spawn(move || run(&thread, inhibitor, hold, now));
        match spawned {
            Ok(_) => Some(Self { watching }),
            Err(e) => {
                tracing::debug!("screen inhibit: {e}");
                None
            }
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.watching.stop();
    }
}

#[cfg(target_os = "linux")]
fn system() -> impl Inhibitor {
    linux::SessionBus::new(None)
}

#[cfg(windows)]
fn system() -> impl Inhibitor {
    windows::ExecutionState
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system() -> impl Inhibitor {
    struct Nothing;
    impl Inhibitor for Nothing {
        fn inhibit(&mut self) -> bool {
            false
        }
        fn release(&mut self) {}
    }
    Nothing
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState,
    };

    /// The inhibit thread's execution state: Windows keeps the display on
    /// for as long as the thread that asked holds `ES_DISPLAY_REQUIRED`.
    pub struct ExecutionState;

    impl super::Inhibitor for ExecutionState {
        fn inhibit(&mut self) -> bool {
            // Its answer is the state before, not a verdict: these flags
            // are always taken.
            // SAFETY: flags only; the state belongs to the calling thread.
            unsafe { SetThreadExecutionState(ES_DISPLAY_REQUIRED | ES_CONTINUOUS) };
            true
        }

        fn release(&mut self) {
            // SAFETY: as above; `ES_CONTINUOUS` alone clears the request.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::platform::inhibit::Inhibitor;

        /// The thread's state as Windows has it: setting it answers with
        /// the state before.
        fn display_required(then: u32) -> bool {
            // SAFETY: flags only; the state belongs to the calling thread.
            let before = unsafe { SetThreadExecutionState(then) };
            before & ES_DISPLAY_REQUIRED != 0
        }

        #[test]
        fn the_thread_asks_for_the_display_and_gives_it_back() {
            // A thread of its own, as in the app: the state is a thread's.
            let checked = std::thread::spawn(|| {
                let mut state = ExecutionState;
                assert!(state.inhibit());
                assert!(display_required(ES_DISPLAY_REQUIRED | ES_CONTINUOUS));
                state.release();
                assert!(!display_required(ES_CONTINUOUS));
            });
            checked.join().expect("the display request");
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::time::Duration;

    use zbus::blocking::{Connection, connection};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
    const INHIBIT: &str = "org.freedesktop.portal.Inhibit";
    const REQUEST: &str = "org.freedesktop.portal.Request";
    /// Names an app that runs outside a sandbox (xdg-desktop-portal 1.19+).
    const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
    /// `org.freedesktop.portal.Inhibit`'s flag "Idle".
    const IDLE: u32 = 8;
    const SCREEN_SAVER: &str = "org.freedesktop.ScreenSaver";
    /// Where the specification puts it and where KDE and others also answer.
    const SCREEN_SAVER_PATHS: [&str; 2] = ["/org/freedesktop/ScreenSaver", "/ScreenSaver"];
    const APP_NAME: &str = "Gelabber"; // i18n-ok
    const CALL_TIMEOUT: Duration = Duration::from_secs(4);

    /// What holds the screen on, to give back.
    enum Held {
        /// The portal's request object: closing it ends the inhibition.
        Portal(OwnedObjectPath),
        /// The screen saver's cookie, and the path that gave it.
        ScreenSaver(&'static str, u32),
    }

    /// The session bus, on a connection per hold: both services also end
    /// an inhibition when its connection goes, so one that fails to say
    /// goodbye holds nothing.
    pub struct SessionBus {
        /// A bus address for tests; the user's session bus when `None`.
        bus: Option<String>,
        held: Option<(Connection, Held)>,
    }

    impl SessionBus {
        pub fn new(bus: Option<String>) -> Self {
            Self { bus, held: None }
        }

        fn connect(&self) -> zbus::Result<Connection> {
            match &self.bus {
                Some(address) => connection::Builder::address(address.as_str())?,
                None => connection::Builder::session()?,
            }
            .method_timeout(CALL_TIMEOUT)
            .build()
        }
    }

    fn portal(conn: &Connection, reason: &str) -> zbus::Result<Held> {
        // So the desktop can say who keeps the screen on. Must be the
        // connection's first portal call; older portals do not know it. A
        // sandbox names the app itself, and the portal refuses it there.
        if !crate::platform::flatpak() {
            let _ = conn.call_method(
                Some(PORTAL),
                PORTAL_PATH,
                Some(REGISTRY),
                "Register",
                &(
                    crate::platform::app_id(),
                    HashMap::<String, OwnedValue>::new(),
                ),
            );
        }
        let options = HashMap::from([("reason", Value::from(reason))]);
        // No parent window: the portal shows no dialog for this.
        let request: OwnedObjectPath = conn
            .call_method(
                Some(PORTAL),
                PORTAL_PATH,
                Some(INHIBIT),
                "Inhibit",
                &("", IDLE, options),
            )?
            .body()
            .deserialize()?;
        Ok(Held::Portal(request))
    }

    fn screen_saver(conn: &Connection, reason: &str) -> zbus::Result<Held> {
        let at = |path: &'static str| {
            let cookie: u32 = conn
                .call_method(
                    Some(SCREEN_SAVER),
                    path,
                    Some(SCREEN_SAVER),
                    "Inhibit",
                    &(APP_NAME, reason),
                )?
                .body()
                .deserialize()?;
            Ok(Held::ScreenSaver(path, cookie))
        };
        at(SCREEN_SAVER_PATHS[0]).or_else(|_: zbus::Error| at(SCREEN_SAVER_PATHS[1]))
    }

    impl super::Inhibitor for SessionBus {
        fn inhibit(&mut self) -> bool {
            let conn = match self.connect() {
                Ok(conn) => conn,
                Err(e) => {
                    tracing::debug!("screen inhibit: no session bus: {e}");
                    return false;
                }
            };
            let reason = gelabber_i18n::voice::screen_awake_reason();
            let held = portal(&conn, reason).or_else(|portal| {
                screen_saver(&conn, reason).inspect_err(|saver| {
                    tracing::debug!(
                        "screen inhibit: no portal ({portal}), no screen saver ({saver})"
                    );
                })
            });
            match held {
                Ok(held) => {
                    tracing::debug!(
                        "screen inhibit: {}",
                        match held {
                            Held::Portal(_) => INHIBIT,
                            Held::ScreenSaver(..) => SCREEN_SAVER,
                        }
                    );
                    self.held = Some((conn, held));
                    true
                }
                Err(_) => false,
            }
        }

        fn release(&mut self) {
            let Some((conn, held)) = self.held.take() else {
                return;
            };
            let done = match held {
                Held::Portal(request) => {
                    conn.call_method(Some(PORTAL), request.as_str(), Some(REQUEST), "Close", &())
                }
                Held::ScreenSaver(path, cookie) => conn.call_method(
                    Some(SCREEN_SAVER),
                    path,
                    Some(SCREEN_SAVER),
                    "UnInhibit",
                    &(cookie,),
                ),
            };
            if let Err(e) = done {
                tracing::debug!("screen inhibit: release: {e}");
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::sync::mpsc;

        use parking_lot::Mutex;
        use zbus::zvariant::ObjectPath;

        use super::*;
        use crate::platform::inhibit::Inhibitor;
        use crate::platform::testing::private_bus;

        const REQUEST_PATH: &str = "/org/freedesktop/portal/desktop/request/1_7/gelabber";

        type Log = Mutex<mpsc::Sender<String>>;

        struct Portal {
            log: Log,
        }

        #[zbus::interface(name = "org.freedesktop.portal.Inhibit")]
        impl Portal {
            fn inhibit(
                &self,
                window: String,
                flags: u32,
                options: HashMap<String, OwnedValue>,
            ) -> zbus::zvariant::OwnedObjectPath {
                let reason = options
                    .get("reason")
                    .and_then(|v| String::try_from(v.try_clone().ok()?).ok());
                self.log
                    .lock()
                    .send(format!("portal inhibit {window:?} {flags} {reason:?}"))
                    .unwrap();
                ObjectPath::try_from(REQUEST_PATH).unwrap().into()
            }
        }

        struct Registry {
            log: Log,
        }

        #[zbus::interface(name = "org.freedesktop.host.portal.Registry")]
        impl Registry {
            fn register(&self, app: String, _options: HashMap<String, OwnedValue>) {
                self.log.lock().send(format!("register {app}")).unwrap();
            }
        }

        struct Request {
            log: Log,
        }

        #[zbus::interface(name = "org.freedesktop.portal.Request")]
        impl Request {
            fn close(&self) {
                self.log.lock().send("portal close".into()).unwrap();
            }
        }

        struct Saver {
            log: Log,
        }

        #[zbus::interface(name = "org.freedesktop.ScreenSaver")]
        impl Saver {
            fn inhibit(&self, application: String, reason: String) -> u32 {
                self.log
                    .lock()
                    .send(format!("saver inhibit {application} {reason:?}"))
                    .unwrap();
                41
            }

            fn un_inhibit(&self, cookie: u32) {
                self.log
                    .lock()
                    .send(format!("saver uninhibit {cookie}"))
                    .unwrap();
            }
        }

        fn saver_on(address: &str, path: &str, log: &mpsc::Sender<String>) -> Connection {
            connection::Builder::address(address)
                .unwrap()
                .name(SCREEN_SAVER)
                .unwrap()
                .serve_at(
                    path,
                    Saver {
                        log: Mutex::new(log.clone()),
                    },
                )
                .unwrap()
                .build()
                .unwrap()
        }

        const REASON: &str = "Ein Live oder eine Kamera wird angesehen.";

        /// What the services were asked so far and not yet looked at. A
        /// call returns after its service answered, so nothing is still
        /// on its way.
        fn asked(logged: &mpsc::Receiver<String>) -> Vec<String> {
            logged.try_iter().collect()
        }

        /// A desktop with the portal (and the screen saver beside it);
        /// `registry`: a portal new enough to be told the app's name.
        fn desktop_with_portal(
            address: &str,
            registry: bool,
            log: &mpsc::Sender<String>,
        ) -> (Connection, Connection) {
            let mut portal = connection::Builder::address(address)
                .unwrap()
                .name(PORTAL)
                .unwrap()
                .serve_at(
                    PORTAL_PATH,
                    Portal {
                        log: Mutex::new(log.clone()),
                    },
                )
                .unwrap()
                .serve_at(
                    REQUEST_PATH,
                    Request {
                        log: Mutex::new(log.clone()),
                    },
                )
                .unwrap();
            if registry {
                portal = portal
                    .serve_at(
                        PORTAL_PATH,
                        Registry {
                            log: Mutex::new(log.clone()),
                        },
                    )
                    .unwrap();
            }
            (
                portal.build().unwrap(),
                saver_on(address, SCREEN_SAVER_PATHS[0], log),
            )
        }

        #[test]
        fn the_portal_inhibits_idle_and_its_request_is_closed() {
            let Some((_daemon, address)) = private_bus("inhibit-portal") else {
                return gelabber_testing::missing("dbus-daemon");
            };
            let (log, logged) = mpsc::channel();
            let _desktop = desktop_with_portal(&address, true, &log);
            let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
            let mut bus = SessionBus::new(Some(address));
            assert!(bus.inhibit());
            // The portal alone, told who asks; not the screen saver as well.
            assert_eq!(
                asked(&logged),
                [
                    "register gelabber".to_owned(),
                    format!("portal inhibit \"\" 8 Some({REASON:?})")
                ]
            );
            bus.release();
            assert_eq!(asked(&logged), ["portal close"]);
            // Given back once: a second release calls nobody.
            bus.release();
            assert_eq!(asked(&logged), [] as [&str; 0]);
        }

        #[test]
        fn a_portal_that_takes_no_name_inhibits_all_the_same() {
            let Some((_daemon, address)) = private_bus("inhibit-portal-old") else {
                return gelabber_testing::missing("dbus-daemon");
            };
            let (log, logged) = mpsc::channel();
            let _desktop = desktop_with_portal(&address, false, &log);
            let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
            let mut bus = SessionBus::new(Some(address));
            assert!(bus.inhibit());
            assert_eq!(
                asked(&logged),
                [format!("portal inhibit \"\" 8 Some({REASON:?})")]
            );
            bus.release();
            assert_eq!(asked(&logged), ["portal close"]);
        }

        #[test]
        fn without_the_portal_the_screen_saver_inhibits() {
            for path in SCREEN_SAVER_PATHS {
                let Some((_daemon, address)) = private_bus("inhibit-saver") else {
                    return gelabber_testing::missing("dbus-daemon");
                };
                let (log, logged) = mpsc::channel();
                let _saver = saver_on(&address, path, &log);
                let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
                let mut bus = SessionBus::new(Some(address));
                assert!(bus.inhibit(), "{path}");
                assert_eq!(
                    asked(&logged),
                    [format!("saver inhibit Gelabber {REASON:?}")],
                    "{path}"
                );
                bus.release();
                assert_eq!(asked(&logged), ["saver uninhibit 41"], "{path}");
            }
        }

        #[test]
        fn a_desktop_with_neither_is_left_alone() {
            let Some((_daemon, address)) = private_bus("inhibit-none") else {
                return gelabber_testing::missing("dbus-daemon");
            };
            let mut bus = SessionBus::new(Some(address));
            assert!(!bus.inhibit());
            bus.release();
            // No bus at all, as in a container.
            let mut nowhere = SessionBus::new(Some("unix:path=/nonexistent/gelabber-bus".into()));
            assert!(!nowhere.inhibit());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use super::*;
    use crate::app::testkit::eventually;

    /// Says what it was asked, and answers `works`.
    struct Fake {
        log: mpsc::Sender<&'static str>,
        works: Arc<AtomicBool>,
    }

    impl Inhibitor for Fake {
        fn inhibit(&mut self) -> bool {
            let _ = self.log.send("inhibit");
            self.works.load(Ordering::Relaxed)
        }

        fn release(&mut self) {
            let _ = self.log.send("release");
        }
    }

    type Logged = mpsc::Receiver<&'static str>;

    fn fake(works: bool) -> (Fake, Logged, Arc<AtomicBool>) {
        let (log, logged) = mpsc::channel();
        let works = Arc::new(AtomicBool::new(works));
        let fake = Fake {
            log,
            works: works.clone(),
        };
        (fake, logged, works)
    }

    fn keeper(works: bool) -> (Keeper<Fake>, Logged, Arc<AtomicBool>) {
        let (fake, logged, works) = fake(works);
        (Keeper::new(fake, HOLD), logged, works)
    }

    fn asked(logged: &Logged) -> Vec<&'static str> {
        logged.try_iter().collect()
    }

    /// One pass of the window `viewport` with what the system says of each
    /// window; whether a picture painted in it counted.
    fn painted_in(
        ctx: &Context,
        viewport: ViewportId,
        windows: &[(ViewportId, egui::ViewportInfo)],
    ) -> bool {
        let before = watching(ctx).last();
        let input = egui::RawInput {
            viewport_id: viewport,
            viewports: windows.iter().cloned().collect(),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| picture_shown(ui.ctx()));
        out.textures_delta.clear();
        watching(ctx).last() != before
    }

    fn window(minimized: bool, occluded: bool) -> egui::ViewportInfo {
        egui::ViewportInfo {
            minimized: Some(minimized),
            occluded: Some(occluded),
            ..Default::default()
        }
    }

    #[test]
    fn the_screen_stays_on_while_a_picture_is_painted_and_no_longer() {
        let (mut keeper, logged, _) = keeper(true);
        let start = Instant::now();
        let second = Duration::from_secs(1);
        // An audio call: nothing was ever painted.
        assert_eq!(keeper.look(None, start), None);
        assert_eq!(asked(&logged), [] as [&str; 0]);

        // A Live plays: held once, however often its tile paints.
        assert_eq!(keeper.look(Some(start), start), Some(start + HOLD));
        assert_eq!(asked(&logged), ["inhibit"]);
        let later = start + second * 60;
        assert_eq!(keeper.look(Some(later), later + second), Some(later + HOLD));
        assert_eq!(asked(&logged), [] as [&str; 0]);

        // Its last paint is HOLD ago: the picture ended, or its window is
        // no longer drawn.
        assert_eq!(keeper.look(Some(later), later + HOLD), None);
        assert_eq!(asked(&logged), ["release"]);
        assert_eq!(keeper.look(Some(later), later + HOLD * 2), None);
        assert_eq!(asked(&logged), [] as [&str; 0]);

        // The next picture is held anew.
        let again = later + second * 600;
        assert_eq!(keeper.look(Some(again), again), Some(again + HOLD));
        assert_eq!(asked(&logged), ["inhibit"]);
    }

    /// A portal that is not up yet at login refuses the first call of a
    /// Live that then plays for hours.
    #[test]
    fn a_system_that_refuses_is_asked_again_after_a_pause_and_for_the_next_picture() {
        let (mut keeper, logged, works) = keeper(false);
        let start = Instant::now();
        let second = Duration::from_secs(1);
        // The picture plays on, a paint and a look every second.
        let look = |keeper: &mut Keeper<Fake>, at: Instant| keeper.look(Some(at), at);
        look(&mut keeper, start);
        assert_eq!(asked(&logged), ["inhibit"]);
        look(&mut keeper, start + second);
        look(&mut keeper, start + RETRY - second);
        assert_eq!(asked(&logged), [] as [&str; 0], "not on every look");
        look(&mut keeper, start + RETRY);
        assert_eq!(asked(&logged), ["inhibit"], "again after the pause");
        look(&mut keeper, start + RETRY + second);
        assert_eq!(asked(&logged), [] as [&str; 0], "and a pause from there");

        // The system came up: its next answer holds, and is not asked for
        // twice.
        works.store(true, Ordering::Relaxed);
        look(&mut keeper, start + RETRY * 2);
        look(&mut keeper, start + RETRY * 3);
        assert_eq!(asked(&logged), ["inhibit"]);
        let last = start + RETRY * 3;
        keeper.look(Some(last), last + HOLD);
        assert_eq!(asked(&logged), ["release"]);

        // A refusal holds nothing, so nothing is given back, and the next
        // picture is asked for at once.
        works.store(false, Ordering::Relaxed);
        let next = last + second * 30;
        look(&mut keeper, next);
        assert_eq!(asked(&logged), ["inhibit"]);
        keeper.look(Some(next), next + HOLD);
        assert_eq!(asked(&logged), [] as [&str; 0]);
        look(&mut keeper, next + HOLD + second);
        assert_eq!(asked(&logged), ["inhibit"]);
    }

    /// The thread follows the windows: held with the first paint, given
    /// back when the app ends.
    #[test]
    fn the_thread_holds_from_the_first_paint_until_the_app_ends() {
        let (fake, logged, _) = fake(true);
        let ctx = Context::default();
        let screen = Screen::start_with(watching(&ctx), fake, HOLD, Instant::now).expect("thread");
        picture_shown(&ctx);
        assert_eq!(logged.recv().unwrap(), "inhibit");
        drop(screen);
        assert_eq!(logged.recv().unwrap(), "release");
        // The thread is gone: its end of the log closed.
        assert_eq!(logged.recv().ok(), None);
    }

    /// The picture ended and the app runs on: the thread gives the screen
    /// back by itself once the hold is over.
    #[test]
    fn the_thread_lets_go_when_the_hold_runs_out() {
        let (fake, logged, _) = fake(true);
        let watching = Arc::<Watching>::default();
        let hold = Duration::from_millis(50);
        let _screen =
            Screen::start_with(watching.clone(), fake, hold, Instant::now).expect("thread");
        // Paints until the thread took one within its hold, however late
        // it gets to run.
        let first = loop {
            watching.mark();
            if let Ok(said) = logged.try_recv() {
                break said;
            }
            std::thread::yield_now();
        };
        assert_eq!(first, "inhibit");
        // No paint any more.
        assert_eq!(logged.recv().unwrap(), "release");
    }

    /// A paint whose time is older than the thread's last look, as one
    /// taken a moment before the hold ran out, still starts a hold: it
    /// arrives close after the paint before it, with the thread asleep.
    #[test]
    fn a_paint_close_after_the_last_one_wakes_the_sleeping_thread() {
        const LONG: Duration = Duration::from_secs(3600);
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        let start = *START.get_or_init(Instant::now);
        // The thread's clock stands a second past the first paint's hold.
        fn clock() -> Instant {
            *START.get().expect("set") + LONG + Duration::from_secs(1)
        }
        let (fake, logged, _) = fake(true);
        let watching = Arc::<Watching>::default();
        let screen = Screen::start_with(watching.clone(), fake, LONG, clock).expect("thread");
        watching.mark_at(&mut watching.seen.lock(), start);
        // Its hold is over on the thread's clock: nothing to hold.
        eventually("the thread asleep", || {
            let seen = watching.seen.lock();
            seen.asleep && seen.at == Some(start)
        });
        assert_eq!(asked(&logged), [] as [&str; 0]);
        // Less than a hold after the first, and its own hold not over.
        let paint = start + LONG - Duration::from_secs(1);
        watching.mark_at(&mut watching.seen.lock(), paint);
        assert_eq!(logged.recv().unwrap(), "inhibit");
        drop(screen);
        assert_eq!(logged.recv().unwrap(), "release");
    }

    #[test]
    fn a_thread_that_held_nothing_ends_quietly() {
        let (fake, logged, _) = fake(true);
        let ctx = Context::default();
        let screen = Screen::start_with(watching(&ctx), fake, HOLD, Instant::now).expect("thread");
        drop(screen);
        assert_eq!(logged.recv().ok(), None);
    }

    /// Closed to the tray, the main window still runs its passes (eframe
    /// knows a hidden window only as minimised or covered): the Live on
    /// its stage is heard there, not watched.
    #[test]
    fn the_main_window_in_the_tray_shows_no_picture() {
        let ctx = Context::default();
        let root = ViewportId::ROOT;
        let video = ViewportId::from_hash_of("video window");
        let windows = [(root, window(false, false)), (video, window(false, false))];
        assert!(painted_in(&ctx, root, &windows), "on screen");
        in_tray(&ctx, true);
        assert!(!painted_in(&ctx, root, &windows), "in the tray");
        // A video window stays on screen when the main one hides.
        assert!(painted_in(&ctx, video, &windows));
        in_tray(&ctx, false);
        assert!(painted_in(&ctx, root, &windows), "shown again");
    }

    /// A minimised or covered main window gets a pass all the same while
    /// a video window of its own is on screen: the stage's pictures do not
    /// count then, the video window's do.
    #[test]
    fn a_window_that_is_not_on_screen_shows_no_picture() {
        let root = ViewportId::ROOT;
        let video = ViewportId::from_hash_of("video window");
        for (what, gone) in [
            ("minimised", window(true, false)),
            ("covered", window(false, true)),
        ] {
            let ctx = Context::default();
            let windows = [(root, gone.clone()), (video, window(false, false))];
            assert!(!painted_in(&ctx, root, &windows), "{what}");
            assert!(
                painted_in(&ctx, video, &windows),
                "{what}: its video window"
            );
            // And the other way round.
            let windows = [(root, window(false, false)), (video, gone)];
            assert!(!painted_in(&ctx, video, &windows), "{what} video window");
            assert!(painted_in(&ctx, root, &windows), "{what}: the main window");
        }
        // A system that says nothing of its windows (None) shows them.
        let ctx = Context::default();
        let unknown = [(root, egui::ViewportInfo::default())];
        assert!(painted_in(&ctx, root, &unknown));
    }
}
