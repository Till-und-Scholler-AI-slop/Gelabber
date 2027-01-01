//! The desktop around the window, what the Tauri app (up to 0.8) did
//! outside its page: persistence in its config directory, system
//! notifications, the tray with close-to-tray, one app per user, the
//! global push-to-talk key, and the update check. The binary owns one
//! [`Platform`] and calls it every pass; parity runs go without one.

pub mod account_file;
pub mod accounts;
pub mod aumid;
pub mod autostart;
pub mod call_control;
pub mod contrast;
pub mod files;
pub mod graphics;
pub mod idle;
pub mod inhibit;
pub mod instance;
pub mod log;
pub mod motion;
pub mod notify;
mod open;
pub mod paths;
pub mod ptt;
#[cfg(target_os = "linux")]
pub mod scheme;
pub mod session;
pub mod settings;
pub mod state;
#[cfg(target_os = "linux")]
pub mod system_colors;
pub mod taskbar;
pub mod title;
pub mod tray;
pub mod update;
#[cfg(all(windows, not(test)))]
mod windows_settings;

#[cfg(test)]
pub(crate) use open::testing as open_testing;
pub use open::{
    has_microphone_settings, open_file, open_folder, open_link, open_microphone_settings, open_url,
    opens, show_in_folder,
};

/// What the launcher shows, for [`Platform::logic`].
pub enum Page<'a> {
    /// The setup screen: no server chosen yet.
    Setup,
    /// The page that tries the chosen server again.
    Retry,
    App(&'a mut GelabberApp),
}

impl Page<'_> {
    /// The window is to close: whether unsaved forms keep it open, to ask
    /// about them first (GEL-134).
    fn holds_window(&mut self) -> bool {
        match self {
            Self::App(app) => app.nav_mut().holds_window(),
            Self::Setup | Self::Retry => false,
        }
    }
}

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use egui::{Context, Id, ViewportCommand};
use gelabber_call::logic::{self as call_logic, CallIntent, Resume};
use gelabber_client::{Client, GatewayStatus, Session};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::app::GelabberApp;
use crate::app_icon::AppIcon;
use crate::route::Route;
use crate::screens::settings::prefs;
use crate::screens::{chat, shell};
use call_control::{After, CallAction, Origin};

/// The file Flatpak puts at the root of every sandbox.
pub const FLATPAK_INFO: &str = "/.flatpak-info";

/// The Flatpak's id (desktop/packaging/flatpak), which its desktop entry,
/// icon and portal permissions carry; fixed once people have installed it.
pub const FLATPAK_APP_ID: &str = "io.github.till_und_scholler_ai_slop.Gelabber";

/// Gives back what a crashed run left turned down of other programs, and
/// turns them down for the calls of this one (GEL-263).
#[cfg(feature = "media")]
pub fn start_program_volumes() {
    if let Some(file) = paths::file("program-volumes.json") {
        gelabber_call::program_volumes::start(file);
    }
}

/// Whether this process runs in a Flatpak sandbox (GEL-249).
pub fn flatpak() -> bool {
    static FLATPAK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FLATPAK
        .get_or_init(|| cfg!(target_os = "linux") && std::path::Path::new(FLATPAK_INFO).is_file())
}

/// The desktop entry's and the window's id (Wayland app id, notification
/// `desktop-entry`, portal registration, tray id): `gelabber`, or the
/// Flatpak's id in its sandbox, where the portals know the app by that.
pub fn app_id() -> &'static str {
    if flatpak() {
        FLATPAK_APP_ID
    } else {
        "gelabber"
    }
}

/// What the settings page shows only in the desktop app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesktopInfo {
    /// A tray is on screen.
    pub tray: bool,
    /// The window can hide in the tray and come back: not on Wayland,
    /// where winit neither hides nor raises it.
    pub window_hides: bool,
    pub close_to_tray: bool,
    /// "Im Hintergrund starten".
    pub start_hidden: bool,
    /// The system shows the notifications (no browser permission): false
    /// once it turned out to have no notification service, true while it
    /// is still asked.
    pub system_notifications: bool,
    pub drawing: Drawing,
}

impl DesktopInfo {
    /// Closing and starting in the tray need both.
    pub fn can_hide_in_tray(&self) -> bool {
        self.tray && self.window_hides
    }
}

/// How the window draws (GEL-253).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drawing {
    /// "Ohne Grafikkarte zeichnen", for the next start.
    pub setting: bool,
    /// Why this start draws without the graphics card, if it does.
    pub software: Option<Software>,
    /// The system has a software renderer (Linux: a software Vulkan
    /// driver; Windows: WARP).
    pub available: bool,
}

/// Why a start draws without the graphics card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Software {
    /// "Ohne Grafikkarte zeichnen".
    Setting,
    /// `--software-render`.
    StartOption,
    /// The graphics card failed at start.
    Fallback,
}

fn info_id() -> Id {
    Id::unique("gelabber-desktop-info")
}

/// `None` outside the desktop app (parity runs, tests).
pub fn desktop_info(ctx: &Context) -> Option<DesktopInfo> {
    ctx.data(|d| d.get_temp::<Option<DesktopInfo>>(info_id()))
        .flatten()
}

/// Tests: the desktop app's facts as [`Platform::logic`] publishes them.
#[cfg(test)]
pub(crate) fn show_desktop_info(ctx: &Context, info: Option<DesktopInfo>) {
    ctx.data_mut(|d| d.insert_temp(info_id(), info));
}

/// `close_to_tray` of desktop.json, as the window's close reads it.
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(false);
/// `start_hidden` and `software_render` of desktop.json, for the settings page.
static START_HIDDEN: AtomicBool = AtomicBool::new(false);
static SOFTWARE_RENDER: AtomicBool = AtomicBool::new(false);

/// Writes a switch of desktop.json and shows it on the settings page at once.
fn set_switch(
    ctx: &Context,
    write: fn(bool) -> Result<(), String>,
    kept: &AtomicBool,
    shown: fn(&mut DesktopInfo) -> &mut bool,
    enabled: bool,
) -> Result<(), String> {
    write(enabled)?;
    kept.store(enabled, Ordering::Relaxed);
    ctx.data_mut(|d| {
        if let Some(info) = d
            .get_temp_mut_or_default::<Option<DesktopInfo>>(info_id())
            .as_mut()
        {
            *shown(info) = enabled;
        }
    });
    Ok(())
}

/// The settings switch "Fenster schließen minimiert in den Infobereich".
pub fn set_close_to_tray(ctx: &Context, enabled: bool) -> Result<(), String> {
    set_switch(
        ctx,
        settings::set_close_to_tray,
        &CLOSE_TO_TRAY,
        |i| &mut i.close_to_tray,
        enabled,
    )
}

/// The settings switch "Im Hintergrund starten".
pub fn set_start_hidden(ctx: &Context, enabled: bool) -> Result<(), String> {
    set_switch(
        ctx,
        settings::set_start_hidden,
        &START_HIDDEN,
        |i| &mut i.start_hidden,
        enabled,
    )
}

/// The settings switch "Ohne Grafikkarte zeichnen".
pub fn set_software_render(ctx: &Context, enabled: bool) -> Result<(), String> {
    set_switch(
        ctx,
        settings::set_software_render,
        &SOFTWARE_RENDER,
        |i| &mut i.drawing.setting,
        enabled,
    )
}

/// How long a start in the background waits for a tray before it shows
/// the window.
const TRAY_WAIT: Duration = Duration::from_secs(5);

/// A start in the background that has not settled yet: the window waits
/// in the tray until a tray showed and an account is signed in, and comes
/// out for whatever needs it.
#[derive(Clone, Copy, Debug)]
struct BackgroundStart {
    /// A tray must show by then; `None` once one did.
    tray_by: Option<Instant>,
}

/// The global shortcuts as the binding reports them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GlobalStatus {
    /// They work outside the window; each action's key as the desktop
    /// names it, where it says (Linux).
    Bound { triggers: Vec<(CallAction, String)> },
    /// Only inside the window, and why.
    Failed { reason: String },
}

/// The keys bound outside the window now (GEL-256): during a call, the
/// ones the user assigned, push-to-talk's while it is the voice input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalShortcuts {
    pub actions: Vec<CallAction>,
    /// `None` while the binding has not answered yet.
    pub status: Option<GlobalStatus>,
}

impl GlobalShortcuts {
    /// The window leaves `action`'s key to the binding, so one press does
    /// not count twice: only where the binding sees that key too. The
    /// Windows hook (`hook`) watches every key it was given; a portal
    /// shortcut has a key only once the desktop names one (Hyprland binds
    /// none by itself, KDE none on a conflict), and the desktop takes that
    /// key from the window.
    pub fn bound(&self, action: CallAction, hook: bool) -> bool {
        matches!(self.status, Some(GlobalStatus::Bound { .. }))
            && self.actions.contains(&action)
            && (hook || self.trigger(action).is_some())
    }

    /// The key the desktop reports for `action`.
    pub fn trigger(&self, action: CallAction) -> Option<&str> {
        match &self.status {
            Some(GlobalStatus::Bound { triggers }) => triggers
                .iter()
                .find(|(a, _)| *a == action)
                .map(|(_, t)| t.as_str()),
            _ => None,
        }
    }
}

fn global_id() -> Id {
    Id::unique("gelabber-global-shortcuts")
}

/// `None` while no global key is wanted (not in a call, nothing assigned).
pub fn global_shortcuts(ctx: &Context) -> Option<GlobalShortcuts> {
    ctx.data(|d| d.get_temp::<Option<GlobalShortcuts>>(global_id()))
        .flatten()
}

/// Tests: the global shortcuts as the binding would report them.
#[cfg(test)]
pub(crate) fn show_global_shortcuts(ctx: &Context, shown: Option<GlobalShortcuts>) {
    ctx.data_mut(|d| d.insert_temp(global_id(), shown));
}

/// `action`'s key is bound outside the window now, and the binding sees
/// it ([`GlobalShortcuts::bound`]).
pub fn bound_globally(ctx: &Context, action: CallAction) -> bool {
    global_shortcuts(ctx).is_some_and(|g| g.bound(action, cfg!(windows)))
}

/// Pointer or key input in the window: presence counts it as activity
/// (`PRESENCE_ACTIVITY_EVENTS` on the web).
fn is_user_input(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::PointerMoved(_)
            | egui::Event::PointerButton { .. }
            | egui::Event::MouseWheel { .. }
            | egui::Event::Key { .. }
            | egui::Event::Text(_)
            | egui::Event::Touch { .. }
    )
}

/// How often [`Platform::tick`] runs at most.
const TICK: Duration = Duration::from_millis(500);

/// How long the tick keeps coming by itself after the person did something
/// or a call ended: what that started is over by then.
const AWAKE: Duration = Duration::from_secs(5);

/// The longest an idle app goes without a pass: the look for updates, and
/// the clocks after the computer slept or its time was set.
const ASLEEP: Duration = Duration::from_secs(60);

/// How long until the next full hour, when every line that names a day or
/// greets by the hour may change.
fn next_hour(now: chrono::DateTime<chrono::Local>) -> Duration {
    use chrono::Timelike;
    let into = u64::from(now.minute() * 60 + now.second().min(59)) * 1000;
    let into = into + u64::from(now.nanosecond() / 1_000_000).min(999);
    Duration::from_millis(3_600_000 - into)
}

/// How long an idle app may sleep: until the next thing ends that no page
/// watches.
pub(crate) fn next_end(client: &Client) -> Duration {
    // Ends are read against this device's clock and the server's.
    let ends = [chrono::Utc::now(), client.http().server_now()].map(|now| {
        let end = client.with_state(|s| s.next_end(now));
        end.and_then(|end| (end - now).to_std().ok())
    });
    ends.into_iter()
        .flatten()
        .chain([next_hour(chrono::Local::now())])
        .fold(ASLEEP, Duration::min)
}

type Wake = Arc<Mutex<Option<Context>>>;

fn waker(slot: &Wake) -> Arc<dyn Fn() + Send + Sync> {
    let slot = slot.clone();
    Arc::new(move || {
        if let Some(ctx) = slot.lock().as_ref() {
            ctx.request_repaint();
        }
    })
}

pub struct Platform {
    wake: Wake,
    instance: Option<instance::Instance>,
    tray: Option<tray::Tray>,
    tray_events: tray::Events,
    notifier: notify::Notifier,
    keeper: Arc<Mutex<Option<session::Keeper>>>,
    started: bool,
    hidden: bool,
    /// False on Wayland, where winit can neither hide nor raise the window.
    window_can_hide: bool,
    /// A start by the system with "Im Hintergrund starten" (GEL-253),
    /// until its first pass hides the window.
    start_in_background: bool,
    background: Option<BackgroundStart>,
    /// Why this start draws without the graphics card, if it does.
    software: Option<Software>,
    /// The system has a software renderer.
    software_available: bool,
    quitting: bool,
    front: Option<bool>,
    /// The egui pass whose input presence last looked at.
    input_pass: Option<u64>,
    /// Its own clock: logic-only passes (hidden, not composited) keep egui's still.
    next_tick: Option<Instant>,
    /// When the pass [`Self::next_pass`] asked for is due.
    planned: Option<Instant>,
    /// Until then the tick comes back by itself ([`Self::next_pass`]).
    awake_until: Instant,
    stored: state::Stored,
    saved: state::Stored,
    restored_for: Option<Uuid>,
    /// The call a crash or an update restart ended, until the gateway is
    /// ready to join it again (GEL-290).
    resume: Option<CallIntent>,
    shortcuts: ShortcutLink,
    updates: update::Updater,
    /// The window title last sent (`titleWith`, or a sign-in page's).
    title: String,
    /// The window's icon last sent.
    icon: AppIcon,
    /// The title bar's theme last sent.
    title_bar: Option<egui::SystemTheme>,
    /// Keeps the screen on while a received picture plays.
    screen: Option<inhibit::Screen>,
    /// The unread overlay on the window's taskbar button.
    #[cfg(windows)]
    taskbar: Option<taskbar::Taskbar>,
    /// The unread count on the Linux launcher icon.
    #[cfg(target_os = "linux")]
    badge: Option<(tray::unity::Badge, u32)>,
}

impl Platform {
    /// Before the window opens; `instance` keeps other starts out.
    pub fn new(instance: Option<instance::Instance>) -> Self {
        let wake: Wake = Arc::default();
        let notifier = notify::Notifier::new(notify::start_backend, waker(&wake));
        let stored = state::load();
        CLOSE_TO_TRAY.store(settings::close_to_tray(), Ordering::Relaxed);
        START_HIDDEN.store(settings::start_hidden(), Ordering::Relaxed);
        SOFTWARE_RENDER.store(settings::software_render(), Ordering::Relaxed);
        Self {
            instance,
            tray: None,
            tray_events: Arc::default(),
            notifier,
            keeper: Arc::default(),
            started: false,
            hidden: false,
            window_can_hide: true,
            start_in_background: false,
            background: None,
            software: None,
            software_available: false,
            quitting: false,
            front: None,
            input_pass: None,
            next_tick: None,
            planned: None,
            awake_until: Instant::now() + update::FIRST_CHECK + AWAKE,
            saved: stored.clone(),
            stored,
            restored_for: None,
            resume: None,
            shortcuts: ShortcutLink::default(),
            updates: update::Updater::default(),
            title: "Gelabber".into(),
            icon: AppIcon::at_start(),
            title_bar: None,
            screen: None,
            #[cfg(windows)]
            taskbar: None,
            #[cfg(target_os = "linux")]
            badge: None,
            wake,
        }
    }

    /// For the launcher: each new client gets the remembered sign-in and
    /// reports its chat events, before its first request.
    pub fn prepare_hook(&self) -> Box<dyn Fn(&Client)> {
        let keeper = self.keeper.clone();
        let tap = self.notifier.tap(waker(&self.wake));
        Box::new(move |client: &Client| {
            *keeper.lock() = Some(session::Keeper::restore(client));
            client.set_event_tap(Some(tap.clone()));
        })
    }

    /// Before the window opens: a start by the system with "Im Hintergrund
    /// starten" keeps the window in the tray where it can.
    pub fn start_in_background(&mut self) {
        self.start_in_background = true;
    }

    /// Before the window opens: why this start draws without the graphics
    /// card, if it does.
    pub fn set_software(&mut self, software: Option<Software>) {
        self.software = software;
    }

    /// Once the window exists. On Wayland winit 0.30 ignores hiding, un-minimizing
    /// and focus, so a window closed to the tray would stay and never return.
    /// eframe 0.38 could open a window again after its loop ended, but the
    /// new renderer would lack every texture the old one had (the font
    /// atlas, pictures, emoji): Wayland keeps closing the app (GEL-253).
    pub fn set_window(&mut self, cc: &eframe::CreationContext<'_>) {
        use eframe::egui_wgpu::wgpu::rwh::{HasDisplayHandle, RawDisplayHandle};
        let wayland = matches!(
            cc.display_handle().map(|h| h.as_raw()),
            Ok(RawDisplayHandle::Wayland(_))
        );
        self.window_can_hide = !wayland;
        if let Some(render) = &cc.wgpu_render_state {
            use eframe::egui_wgpu::wgpu::DeviceType;
            self.software_available = render
                .available_adapters
                .iter()
                .any(|a| a.get_info().device_type == DeviceType::Cpu);
        }
        #[cfg(windows)]
        {
            use eframe::egui_wgpu::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
            if let Ok(RawWindowHandle::Win32(window)) = cc.window_handle().map(|h| h.as_raw()) {
                self.taskbar = Some(taskbar::Taskbar::new(window.hwnd.get()));
            }
        }
    }

    fn start(&mut self, ctx: &Context) {
        self.started = true;
        *self.wake.lock() = Some(ctx.clone());
        crate::screens::layout::set_sidebars(ctx, self.stored.sidebars);
        #[cfg(target_os = "linux")]
        {
            self.badge = tray::unity::Badge::start(None).map(|b| (b, u32::MAX));
            // winit reports no light or dark on Linux; "System" and the
            // setup screen follow the portal's preference, "System" its
            // accent colour too, "Follow system" its motion, and the hint
            // about high contrast its contrast.
            let scheme = ctx.clone();
            scheme::watch(None, move |change| match change {
                scheme::Change::Dark(dark) => crate::theme::set_os_dark(&scheme, dark),
                scheme::Change::Accent(accent) => crate::theme::set_os_accent(&scheme, accent),
                scheme::Change::ReducedMotion(on) => motion::set_system(&scheme, Some(on)),
                scheme::Change::MoreContrast(on) => contrast::set_system(&scheme, Some(on)),
            });
            // ... and the desktop theme's colours (Omarchy, KDE).
            if let Some(places) = system_colors::Places::from_env() {
                let palette = ctx.clone();
                system_colors::watch(places, move |p| {
                    crate::theme::set_desktop_palette(&palette, p);
                });
            }
        }
        if let Some(instance) = &self.instance {
            instance.set_wake(waker(&self.wake));
        }
        self.tray = tray::Tray::start(self.tray_events.clone(), waker(&self.wake));
        self.updates.start(Instant::now());
        // Tests keep their animations, whatever the test machine is set to,
        // and see no hint about its contrast.
        #[cfg(all(windows, not(test)))]
        windows_settings::watch(ctx.clone());
        // Tests stay on window input: the process-wide source would leak
        // the test machine's input into every client.
        #[cfg(not(test))]
        idle::start();
        // ... and leave the test machine's screen to its own timeout.
        #[cfg(not(test))]
        {
            self.screen = inhibit::Screen::start(ctx);
        }
    }

    fn show_window(&mut self, ctx: &Context) {
        self.hidden = false;
        self.background = None;
        self.stay_awake();
        inhibit::in_tray(ctx, false);
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn hide_window(&mut self, ctx: &Context) {
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        self.hidden = true;
        // Its taskbar button goes, and may be back before the next tick.
        #[cfg(windows)]
        if let Some(taskbar) = &mut self.taskbar {
            taskbar.hidden();
        }
    }

    /// A start in the background shows the window for the setup screen,
    /// the sign-in, or when no tray turns up in time; it has settled once
    /// a tray showed and an account is signed in. The page that tries the
    /// server again waits in the tray: the network may come up later.
    fn settle_background(&mut self, ctx: &Context, page: &Page<'_>) {
        let Some(mut start) = self.background else {
            return;
        };
        if self.tray.as_ref().is_some_and(tray::Tray::visible) {
            start.tray_by = None;
        }
        let late = start.tray_by.is_some_and(|by| Instant::now() >= by);
        let session = match page {
            Page::App(app) => Some(app.client().with_state(|s| s.session.clone())),
            Page::Setup | Page::Retry => None,
        };
        match session {
            _ if late => self.show_window(ctx),
            None if matches!(page, Page::Setup) => self.show_window(ctx),
            Some(Session::Anonymous) => self.show_window(ctx),
            Some(Session::Authenticated(_)) if start.tray_by.is_none() => self.background = None,
            _ => {
                self.background = Some(start);
                if let Some(by) = start.tray_by {
                    ctx.request_repaint_after(by.saturating_duration_since(Instant::now()));
                }
            }
        }
    }

    /// The `gelabber://` links to open since the last call (GEL-312): the
    /// one this start was given, then those later starts handed over. The
    /// window is shown for them like for any second start.
    pub fn take_links(&mut self) -> Vec<String> {
        self.instance
            .as_ref()
            .map(instance::Instance::take_links)
            .unwrap_or_default()
    }

    /// Whether the window is in the tray or minimised.
    pub fn away(&self, ctx: &Context) -> bool {
        self.hidden || ctx.input(|i| i.viewport().minimized) == Some(true)
    }

    /// Closes the window for good: it does not go to the tray.
    fn quit(&mut self, ctx: &Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Every pass, also while the window is hidden in the tray.
    pub fn logic(&mut self, ctx: &Context, mut page: Page<'_>) {
        if !self.started {
            self.start(ctx);
        }
        if self.instance.as_ref().is_some_and(|i| i.take_show()) {
            self.show_window(ctx);
        }
        let events = std::mem::take(&mut *self.tray_events.lock());
        // The call's entries need the app; without one there is no call.
        let mut call_actions = Vec::new();
        for event in events {
            match event {
                tray::Event::Show => self.show_window(ctx),
                // Unsaved forms are asked about first, in the window.
                tray::Event::Quit if page.holds_window() => self.show_window(ctx),
                tray::Event::Quit => self.quit(ctx),
                tray::Event::Call(action) => call_actions.push(action),
            }
        }
        // Close-to-tray needs a tray and a window that can hide and return.
        let tray_shown =
            self.window_can_hide && self.tray.as_ref().is_some_and(tray::Tray::visible);
        let (close, focused, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (v.close_requested(), v.focused, v.minimized)
        });
        // A call keeps running in the hidden window.
        if close && !self.quitting && CLOSE_TO_TRAY.load(Ordering::Relaxed) && tray_shown {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide_window(ctx);
        } else if close && !self.quitting && page.holds_window() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.show_window(ctx);
        }
        if let Page::App(app) = &mut page
            && app.nav_mut().take_close_window()
        {
            self.quit(ctx);
        }
        // eframe shows the window after its first frame; hidden again in
        // the same pass, before anything is on screen for long.
        if std::mem::take(&mut self.start_in_background) && self.window_can_hide {
            self.hide_window(ctx);
            self.background = Some(BackgroundStart {
                tray_by: Some(Instant::now() + TRAY_WAIT),
            });
        }
        self.settle_background(ctx, &page);
        // The window's passes go on in the tray: its pictures show nobody
        // anything there, and must not keep the screen on (GEL-152).
        inhibit::in_tray(ctx, self.hidden);
        let in_front = focused.unwrap_or(true) && minimized != Some(true) && !self.hidden;
        ctx.data_mut(|d| {
            d.insert_temp(
                info_id(),
                Some(DesktopInfo {
                    tray: self.tray.as_ref().is_some_and(tray::Tray::visible),
                    window_hides: self.window_can_hide,
                    close_to_tray: CLOSE_TO_TRAY.load(Ordering::Relaxed),
                    start_hidden: START_HIDDEN.load(Ordering::Relaxed),
                    system_notifications: self.notifier.shows_notifications(),
                    drawing: Drawing {
                        setting: SOFTWARE_RENDER.load(Ordering::Relaxed),
                        software: self.software,
                        available: self.software_available,
                    },
                }),
            )
        });
        let now = Instant::now();
        // Title bar and decorations in the theme's mode, the setup screen's
        // too (it shows in the active theme, as the sign-in pages).
        let title_bar = if crate::theme::Theme::of(ctx).is_dark() {
            egui::SystemTheme::Dark
        } else {
            egui::SystemTheme::Light
        };
        if self.title_bar != Some(title_bar) {
            self.title_bar = Some(title_bar);
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(title_bar));
        }
        self.updates.setup(ctx);
        let app = match page {
            Page::App(app) => Some(app),
            Page::Setup | Page::Retry => None,
        };
        let Some(app) = app else {
            // Leaving for another instance left the call.
            self.follow_call(None);
            self.save();
            self.show_unread(ctx, tray::Unread::default(), "Gelabber".into());
            if let Some(tray) = &mut self.tray {
                tray.set_call(None);
            }
            // The call ended with the app: the global keys go with it.
            self.shortcuts.stop(ctx);
            // "Update installieren" on the setup screen: no call to wait for.
            if self.updates.tick_setup(ctx) {
                self.quit(ctx);
            }
            return;
        };
        let client = app.client().clone();
        for action in call_actions {
            let _ = call_control::run(ctx, app.call(), action, Origin::Outside, true);
        }
        self.show_call(app);
        let me = client.with_state(|s| s.me().map(|u| u.id));
        self.restore(ctx, &client, me);
        // A voice channel whose chat is closed is no conversation in front
        // (GEL-510); set before the claims below go out.
        let stage = crate::screens::voice::chat::closed_on_page(ctx);
        client.set_closed_voice_chat(stage);
        if self.front != Some(in_front) {
            self.front = Some(in_front);
            self.stay_awake();
            client.set_focused(in_front);
        }
        // While hidden, logic-only passes see the last shown frame's events
        // again: count each pass's input once.
        let pass = ctx.cumulative_pass_nr();
        if self.input_pass != Some(pass) {
            self.input_pass = Some(pass);
            if ctx.input(|i| i.events.iter().any(is_user_input)) {
                client.activity();
                self.stay_awake();
            }
        }
        let p = prefs::get(ctx);
        // While it notifies, the account's browser tabs stay quiet (GEL-125).
        client.set_notifies(p.desktop_notify);
        let (joined, deafened) = app
            .call()
            .with_state(|s| (crate::screens::voice::session::joined(s), s.deafened));
        let outcome = self.notifier.frame(
            &client,
            notify::Context {
                in_front,
                desktop_enabled: p.desktop_notify,
                kinds: p.notify_kinds,
                sounds: p.sound_kinds,
                toasts: p.message_toasts,
                open_sound: p.open_conversation_sound,
                flash: p.taskbar_flash,
                stage,
                stage_preview: p.voice_chat_preview,
                now_ms: state::now_ms(),
                server_now: client.http().server_now(),
                joined,
                deafened,
                operator_open: *app.nav().route() == crate::route::Route::OperatorMessages,
                server_settings: match app.nav().route() {
                    crate::route::Route::ServerSettings(server) => Some(*server),
                    _ => None,
                },
                own_requests: *app.nav().route() == crate::route::Route::OwnRequests,
            },
        );
        if outcome.focus {
            self.show_window(ctx);
        }
        if let Some(path) = outcome.navigate {
            app.navigate(&path);
        }
        if let Some((server, channel)) = outcome.join {
            crate::screens::voice::ring::join_soon(ctx, server, channel);
        }
        // A notice waiting for its sender's picture shows when the wait
        // ends, hidden in the tray too.
        if let Some(ms) = outcome.wake_in_ms {
            ctx.request_repaint_after(Duration::from_millis(ms.unsigned_abs()));
        }
        if outcome.attention {
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        let call = app.call().clone();
        if outcome.sound && !call.with_state(|s| s.deafened) {
            call.play_sound(gelabber_call::Sound::Message);
        }
        if outcome.live_sound && !deafened {
            call.play_sound(gelabber_call::Sound::LiveStart);
        }
        if self.shortcuts.tick(ctx, &call, &p) == After::ShowWindow {
            self.show_window(ctx);
            // Wayland lets no window come to the front by itself.
            if !self.window_can_hide {
                ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Informational,
                ));
            }
        }
        // Hidden, minimised or behind another window, the window sees no
        // key's release (no paint runs then): its hold ends here. The
        // global hook's hold is its own and goes on.
        if !in_front || joined.is_none() {
            crate::screens::voice::call_bar::release_window(ctx, &call);
        }
        // egui runs a pass up to a frame before its time.
        let news = self.planned.is_none_or(|at| now + TICK / 10 < at);
        if !news || self.next_tick.is_none_or(|next| now >= next) {
            self.next_tick = Some(now + TICK);
            self.follow_call(Some(&mut *app));
            let route = app.nav().route().clone();
            self.tick(ctx, &client, &route, in_front);
        }
        // An accepted update: the window closes, main.rs runs the installer.
        if self.updates.tick(&client, now) {
            self.quit(ctx);
        }
        let next = self.next_pass(ctx, app, news);
        self.planned = Some(now + next);
        ctx.request_repaint_after(next);
    }

    fn stay_awake(&mut self) {
        self.awake_until = self.awake_until.max(Instant::now() + AWAKE);
    }

    /// How long until a pass that nothing else asks for. An idle app sleeps:
    /// what changes wakes it, and what a page counts asks for its own frame.
    /// A pass for `news` is followed by a tick, as the page drawn after it may
    /// have moved on.
    fn next_pass(&mut self, ctx: &Context, app: &GelabberApp, news: bool) -> Duration {
        let client = app.client();
        if app.call().with_state(gelabber_call::in_call) {
            self.stay_awake();
        }
        let attended = Instant::now() < self.awake_until;
        let awake = attended || app.busy() || client.with_state(|s| s.me().is_none());
        // A caret nobody types at stands still, as in GTK and on Windows: its
        // blinking draws the whole window twice a second.
        if ctx.global_style().visuals.text_cursor.blink != attended {
            ctx.all_styles_mut(|style| style.visuals.text_cursor.blink = attended);
        }
        if awake && self.hidden {
            return Duration::from_secs(1);
        }
        if awake || news {
            return TICK;
        }
        let read = client.next_refresh().unwrap_or(ASLEEP);
        next_end(client).min(read)
    }

    /// The sign-in, the tray's dot, the window title, what is remembered.
    fn tick(&mut self, ctx: &Context, client: &Client, route: &Route, in_front: bool) {
        if let Some(keeper) = self.keeper.lock().as_mut() {
            keeper.tick(client);
        }
        let dot = prefs::get(ctx).unread_dot;
        let (me, unread, place) = client.with_state(|s| {
            let reading = s.view.channel.filter(|_| in_front);
            let now = client.http().server_now();
            (
                s.me().map(|u| u.id),
                tray::Unread::of(s.outside_badge(reading, now), dot),
                title::place(route, s),
            )
        });
        // Signed out: nothing unread (useUnreadIndicators unmounts).
        let unread = if me.is_some() {
            unread
        } else {
            tray::Unread::default()
        };
        let host = title::instance_host(client.http().base());
        let window = title::window_title(route, host.as_deref(), place.as_deref(), unread);
        self.show_unread(ctx, unread, window);
        self.remember(ctx, client, me);
    }

    /// The call in the tray, each pass: it changes only with the call.
    fn show_call(&mut self, app: &GelabberApp) {
        let Some(tray) = &mut self.tray else {
            return;
        };
        let call = app.call();
        let channel = call.with_state(crate::screens::voice::session::joined);
        let name = channel.and_then(|(server, channel)| {
            app.client().with_state(|s| s.call_name(server, channel))
        });
        tray.set_call(call.with_state(|s| call_control::InCall::of(s, name)));
    }

    /// The tray's icon and dot, the window's icon and title, the taskbar's
    /// overlay and the launcher's count.
    fn show_unread(&mut self, ctx: &Context, unread: tray::Unread, title: String) {
        let icon = prefs::app_icon(ctx);
        if self.icon != icon {
            self.icon = icon;
            // winit sets only the title bar's icon on Windows.
            #[cfg(windows)]
            if let Some(taskbar) = &mut self.taskbar {
                taskbar.set_window_icon(icon);
            }
            #[cfg(not(windows))]
            ctx.send_viewport_cmd(ViewportCommand::Icon(icon.window().map(Arc::new)));
        }
        if let Some(tray) = &mut self.tray {
            tray.set_icon(icon);
            tray.set_unread(unread);
            tray.set_locale(gelabber_i18n::get());
        }
        if self.title != title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        #[cfg(windows)]
        if let Some(taskbar) = &mut self.taskbar {
            taskbar.show(unread);
        }
        #[cfg(target_os = "linux")]
        if let Some((badge, shown)) = &mut self.badge
            && *shown != unread.count
        {
            badge.set(unread.count);
            *shown = unread.count;
        }
    }

    /// Restores an account's memory once.
    /// Every pass, before the shell's route effects: "/" must already find
    /// the remembered place on the pass the account becomes known.
    fn restore(&mut self, ctx: &Context, client: &Client, me: Option<Uuid>) {
        if let Some(user) = me
            && self.restored_for != Some(user)
        {
            self.restored_for = Some(user);
            chat::switch_account(ctx, user);
            shell::switch_account(ctx, user);
            self.resume = None;
            if let Some(account) = self.stored.accounts.get(&user) {
                shell::restore_memory(ctx, user, account.memory());
                chat::restore_drafts(ctx, account.fresh_drafts(state::now_ms()));
                client.restore_outbox(user, account.outbox.clone());
                self.resume = account.call.clone();
            }
        }
    }

    /// The stored call intent follows the call (GEL-290): a start's intent
    /// waits for the gateway and is joined once, then the running call is
    /// kept, and none once it ended. No app (the setup screen) is no call.
    fn follow_call(&mut self, mut app: Option<&mut GelabberApp>) {
        let Some(user) = self.restored_for else {
            return;
        };
        let now = state::now_ms();
        if let Some(intent) = self.resume.clone() {
            let (ready, in_call, moved) = app.as_deref().map_or((false, false, false), |app| {
                let (ready, moved) = app
                    .client()
                    .with_state(|s| (s.gateway == GatewayStatus::Open, s.voice_moved));
                (ready, app.call().with_state(|s| s.channel.is_some()), moved)
            });
            // The account took its call to another device meanwhile (GEL-304).
            let resume = if moved {
                Resume::Drop
            } else {
                call_logic::resume(&intent, user, now, ready, in_call)
            };
            match resume {
                Resume::Wait => return,
                Resume::Join => {
                    if let Some(app) = app.as_deref_mut() {
                        app.resume_call(&intent);
                    }
                }
                Resume::Drop => {}
            }
            self.resume = None;
        }
        let account = self.stored.accounts.entry(user).or_default();
        let current = app.and_then(|app| {
            let call = app.call().state();
            let client = app.client();
            let stored = account.call.as_ref();
            CallIntent::of(
                &call,
                user,
                |server, channel| {
                    client
                        .with_state(|s| s.call_name(server, channel))
                        .or_else(|| {
                            stored
                                .filter(|i| (i.server_id, i.channel_id) == (server, channel))
                                .map(|i| i.channel_name.clone())
                        })
                        .unwrap_or_default()
                },
                now,
            )
        });
        account.call = call_logic::follow_call(account.call.as_ref(), current);
    }

    fn remember(&mut self, ctx: &Context, client: &Client, me: Option<Uuid>) {
        let now = state::now_ms();
        if let Some(user) = me.filter(|u| self.restored_for == Some(*u)) {
            let account = self.stored.accounts.entry(user).or_default();
            if let Some(memory) = shell::memory_of(ctx, user) {
                account.set_memory(&memory);
            }
            account.set_drafts(&chat::drafts(ctx), now);
            // Read with the account: a sign-out meanwhile left nothing of it.
            if let Some(outbox) =
                client.with_state(|s| (s.me().map(|u| u.id) == Some(user)).then(|| s.outbox()))
            {
                account.outbox = outbox;
            }
        }
        self.track_window(ctx);
        self.stored.sidebars = crate::screens::layout::sidebars(ctx);
        self.save();
    }

    /// Writes what changed since the last write.
    fn save(&mut self) {
        if self.stored != self.saved {
            state::save(&self.stored);
            self.saved = self.stored.clone();
        }
    }

    fn track_window(&mut self, ctx: &Context) {
        let (inner, outer, maximized, fullscreen, minimized) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.inner_rect,
                v.outer_rect,
                v.maximized,
                v.fullscreen,
                v.minimized,
            )
        });
        let Some(inner) = inner else { return };
        let mut window = self.stored.window.unwrap_or(state::Window {
            width: state::DEFAULT_SIZE[0],
            height: state::DEFAULT_SIZE[1],
            x: None,
            y: None,
            maximized: false,
        });
        if minimized == Some(true) || fullscreen == Some(true) || self.hidden {
            return;
        }
        window.maximized = maximized == Some(true);
        // egui's points shrink with the text size; the window opens before
        // any zoom is set, so it is stored in the desktop's logical pixels.
        let zoom = ctx.zoom_factor();
        let (width, height) = (inner.width() * zoom, inner.height() * zoom);
        // A maximized window keeps the size it comes back to.
        if !window.maximized && width >= state::MIN_SIZE[0] && height >= state::MIN_SIZE[1] {
            window.width = width.round();
            window.height = height.round();
            if let Some(outer) = outer {
                window.x = Some((outer.min.x * zoom).round());
                window.y = Some((outer.min.y * zoom).round());
            }
        }
        self.stored.window = Some(window);
    }

    /// The app ends: what it showed goes, what it remembers is written.
    pub fn on_exit(&mut self) {
        self.exit(update::restarting());
    }

    /// [`Self::on_exit`]. Quitting leaves the call on purpose; the restart
    /// for an update (`restarting`) keeps its intent for the new version to
    /// join (GEL-290).
    fn exit(&mut self, restarting: bool) {
        self.notifier.clear();
        self.screen = None;
        if !restarting
            && let Some(account) = self
                .restored_for
                .and_then(|u| self.stored.accounts.get_mut(&u))
        {
            account.call = None;
        }
        gelabber_call::program_volumes::close();
        self.save();
        // The queued writes (state, settings, volumes) finish before the process ends.
        if !paths::flush(Duration::from_secs(3)) {
            tracing::warn!("state: writes still running at exit");
        }
    }
}

/// The keys to bind outside the window: during a call, those the user
/// assigned (not the defaults), push-to-talk's while push-to-talk is the
/// voice input; only keys the platform binding knows. `None`: nothing to
/// bind, so no binding (no portal session) at all.
fn wanted_globally(call: &gelabber_call::Call, p: &prefs::Prefs) -> Option<Vec<ptt::Wanted>> {
    let (in_call, rights) = call.with_state(|s| {
        (
            matches!(
                s.status,
                gelabber_call::CallStatus::Connecting
                    | gelabber_call::CallStatus::Connected
                    | gelabber_call::CallStatus::Reconnecting
            ),
            s.rights,
        )
    });
    if !in_call {
        return None;
    }
    // Push-to-talk also where the server allows no voice activity.
    let ptt = rights.push_to_talk(p.voice_input == "ptt");
    let wanted: Vec<ptt::Wanted> = CallAction::ALL
        .into_iter()
        .filter(|a| *a != CallAction::PushToTalk || ptt)
        .filter_map(|action| {
            let shortcut = p.shortcuts.user_assigned(action)?;
            ptt::known(&shortcut.binding.code).then(|| ptt::Wanted {
                action,
                shortcut: shortcut.clone(),
            })
        })
        .collect();
    (!wanted.is_empty()).then_some(wanted)
}

/// Binds the global keys while a call wants them and hands each press to
/// [`call_control::run`] beside the window's own.
#[derive(Default)]
struct ShortcutLink {
    /// The keys last bound or tried; a failed binding is not tried every
    /// pass, and an unchanged list is not bound again (each binding is a
    /// question of the desktop's on Linux).
    wanted: Option<Vec<ptt::Wanted>>,
    binding: Option<ptt::Global>,
    events: Arc<Mutex<Vec<ptt::Event>>>,
    status: Option<GlobalStatus>,
    /// Push-to-talk's key is down.
    ptt_down: bool,
}

impl ShortcutLink {
    /// No app (the setup screen), so no call: the binding (Windows hook,
    /// portal session) ends.
    fn stop(&mut self, ctx: &Context) {
        if self.wanted.is_some() || self.status.is_some() {
            self.binding = None;
            self.events.lock().clear();
            self.ptt_down = false;
            self.status = None;
            self.wanted = None;
            ctx.data_mut(|d| d.insert_temp::<Option<GlobalShortcuts>>(global_id(), None));
        }
    }

    fn tick(&mut self, ctx: &Context, call: &gelabber_call::Call, p: &prefs::Prefs) -> After {
        let want = wanted_globally(call, p);
        if self.wanted != want {
            // The old binding ends before a new one starts.
            self.binding = None;
            self.events.lock().clear();
            if std::mem::take(&mut self.ptt_down) {
                let _ =
                    call_control::run(ctx, call, CallAction::PushToTalk, Origin::Outside, false);
            }
            self.status = None;
            self.wanted = want.clone();
            if let Some(wanted) = want {
                let events = self.events.clone();
                let wake = ctx.clone();
                let report: ptt::Report = Arc::new(move |e| {
                    events.lock().push(e);
                    wake.request_repaint();
                });
                match ptt::bind(&wanted, report) {
                    Ok(binding) => self.binding = Some(binding),
                    Err(reason) => self.status = Some(GlobalStatus::Failed { reason }),
                }
            }
        }
        let mut after = After::Done;
        for event in std::mem::take(&mut *self.events.lock()) {
            let (action, down) = match event {
                ptt::Event::Press(action) => (action, true),
                ptt::Event::Release(action) => (action, false),
                ptt::Event::Bound { triggers } => {
                    self.status = Some(GlobalStatus::Bound { triggers });
                    continue;
                }
                ptt::Event::Failed { reason } => {
                    self.status = Some(GlobalStatus::Failed { reason });
                    continue;
                }
            };
            // While the settings record a key, its press is the
            // recorder's (as in the window, `call_bar::shortcuts`): moving
            // a key mutes, leaves or switches nothing. A release still goes
            // through, so a held key never stays held.
            if down && crate::screens::settings::shortcuts::recording_key(ctx) {
                continue;
            }
            if action == CallAction::PushToTalk {
                self.ptt_down = down;
            }
            if call_control::run(ctx, call, action, Origin::Outside, down) == After::ShowWindow {
                after = After::ShowWindow;
            }
        }
        let shown = self.wanted.as_ref().map(|wanted| GlobalShortcuts {
            actions: wanted.iter().map(|w| w.action).collect(),
            status: self.status.clone(),
        });
        ctx.data_mut(|d| d.insert_temp(global_id(), shown));
        after
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Connected to a voice channel.
    fn connected() -> gelabber_call::CallState {
        gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: Some(Uuid::from_u128(0xa0)),
            channel: Some(Uuid::from_u128(0xb1)),
            ..Default::default()
        }
    }

    /// One pass of the platform with `app` open.
    fn app_pass(ctx: &Context, platform: &mut Platform, app: &mut GelabberApp) {
        platform.next_tick = None;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            platform.logic(ui.ctx(), Page::App(app));
        });
        out.textures_delta.clear();
    }

    /// Without a tray, a notification service or a call the passes run,
    /// remember the window and publish what the settings page shows.
    #[test]
    fn passes_run_without_a_desktop_and_remember_the_window() {
        let config = paths::testing::TempConfig::new("platform-pass");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        platform.prepare_hook()(&client);
        let mut app = GelabberApp::with_context(&ctx, client, None);
        let mut input = egui::RawInput::default();
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .inner_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(900.0, 700.0),
        ));
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| {
                platform.logic(ui.ctx(), Page::App(&mut app));
            });
            out.textures_delta.clear();
        }
        let info = desktop_info(&ctx).unwrap();
        assert!(!info.close_to_tray);
        assert_eq!(global_shortcuts(&ctx), None);
        platform.on_exit();
        let stored = state::load();
        let window = stored.window.unwrap();
        assert_eq!((window.width, window.height), (900.0, 700.0));
        drop(config);
    }

    /// GEL-214: the window gets the chosen icon once, on the setup screen
    /// too. Windows sets it past egui (taskbar.rs).
    #[cfg(not(windows))]
    #[test]
    fn a_new_app_icon_reaches_the_window_once() {
        let _config = paths::testing::TempConfig::new("platform-app-icon");
        let ctx = Context::default();
        let mut platform = Platform::new(None);
        let mut icons = || {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), Page::Setup);
            });
            out.textures_delta.clear();
            let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
            commands
                .iter()
                .filter_map(|c| match c {
                    ViewportCommand::Icon(icon) => icon.as_deref().cloned(),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(icons(), [], "the window opened with it");
        prefs::update(&ctx, |p| p.app_icon = AppIcon::Light);
        assert_eq!(icons(), [AppIcon::Light.window().unwrap()]);
        assert_eq!(icons(), []);
    }

    /// GEL-134: closing the window over unsaved server settings keeps it
    /// open for the question; once the user agrees, it closes.
    #[test]
    fn unsaved_forms_keep_the_window_open_until_the_user_agrees() {
        let _config = paths::testing::TempConfig::new("platform-unsaved");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client, None);
        let mut pass = |app: &mut GelabberApp, close: bool| {
            let mut input = egui::RawInput::default();
            if close {
                let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
                root.events.push(egui::ViewportEvent::Close);
            }
            let mut out = ctx.run_ui(input, |ui| platform.logic(ui.ctx(), Page::App(app)));
            out.textures_delta.clear();
            let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
            (
                commands.contains(&ViewportCommand::CancelClose),
                commands.contains(&ViewportCommand::Close),
            )
        };
        assert_eq!(pass(&mut app, true), (false, false), "it closes");
        app.nav_mut().set_unsaved(true);
        assert_eq!(pass(&mut app, true), (true, false), "it asks");
        assert!(app.nav().leaving());
        app.nav_mut().stay();
        assert_eq!(pass(&mut app, false), (false, false));
        assert_eq!(pass(&mut app, true), (true, false), "it asks again");
        app.nav_mut().leave();
        assert_eq!(pass(&mut app, false), (false, true), "it closes itself");
        app.nav_mut().set_unsaved(true);
        assert_eq!(pass(&mut app, true), (false, false), "and is let go");
    }

    /// A text in a composer outlasts signing out: it is there again at the
    /// account's next sign-in, so the sign-out's question does not call it
    /// lost (user_panel.rs `losses`, GEL-277).
    #[test]
    fn a_draft_outlasts_signing_out() {
        use crate::app::testkit::{ALLGEMEIN, FakeApi, LENA, eventually, workspace};
        let _config = paths::testing::TempConfig::new("platform-draft");
        let (channel, lena): (Uuid, Uuid) = (ALLGEMEIN.parse().unwrap(), LENA.parse().unwrap());
        let drafts = std::collections::HashMap::from([(
            channel,
            chat::Unsent {
                text: "angefangen".into(),
                reply: None,
            },
        )]);
        let mut stored = state::Stored::default();
        let account = stored.accounts.entry(lena).or_default();
        account.set_drafts(&drafts, state::now_ms());
        state::save(&stored);
        assert!(paths::flush(Duration::from_secs(3)));

        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let client = Client::new(&api.origin).unwrap();
        let ctx = Context::default();
        let mut app = GelabberApp::with_context(&ctx, client.clone(), Some("/settings".into()));
        let mut platform = Platform::new(None);
        let mut pass = || {
            platform.next_tick = None;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), Page::App(&mut app));
            });
            out.textures_delta.clear();
        };
        client.restore_session();
        eventually("the session", || client.with_state(|s| s.me().is_some()));
        pass();
        assert_eq!(chat::drafts(&ctx), drafts);
        client.logout();
        eventually("the sign-out", || client.with_state(|s| s.me().is_none()));
        pass();
        platform.exit(false);
        let next_start = state::load().accounts[&lena].fresh_drafts(state::now_ms());
        assert_eq!(next_start, drafts);
    }

    /// GEL-290: the call a crash left a minute ago is joined again once the
    /// gateway is ready, and a notice says so; the running call then keeps
    /// its intent current.
    #[test]
    fn a_start_joins_the_call_a_crash_left_once_the_gateway_is_ready() {
        use crate::app::testkit::{FakeApi, HOME, LENA, eventually, workspace};
        use gelabber_call::{CallState, CallStatus};
        // Wohnzimmer, the fixture's voice channel.
        const SOFA: &str = "00000000-0000-4000-8000-0000000000c2";
        let _config = paths::testing::TempConfig::new("platform-resume");
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let (home, sofa, lena): (Uuid, Uuid, Uuid) = (
            HOME.parse().unwrap(),
            SOFA.parse().unwrap(),
            LENA.parse().unwrap(),
        );
        let left = CallIntent {
            server_id: home,
            channel_id: sofa,
            channel_name: "Wohnzimmer".into(),
            muted: true,
            deafened: true,
            user_id: lena,
            at: state::now_ms() - 60_000,
        };
        let mut stored = state::Stored::default();
        stored.accounts.entry(lena).or_default().call = Some(left.clone());
        state::save(&stored);
        assert!(paths::flush(Duration::from_secs(3)));

        let ctx = Context::default();
        let start = |api: &FakeApi| {
            let client = Client::new(&api.origin).unwrap();
            let app = GelabberApp::with_context(&ctx, client.clone(), Some("/settings".into()));
            app.call().count_joins_only();
            client.restore_session();
            (Platform::new(None), app, client)
        };

        // A gateway that does not open: the intent waits, and stays.
        let down = FakeApi::start(true, |method, path, _| workspace(method, path));
        let (mut platform, mut app, client) = start(&down);
        eventually("the gateway's first try", || {
            client.with_state(|s| s.me().is_some() && s.gateway != GatewayStatus::Idle)
        });
        app_pass(&ctx, &mut platform, &mut app);
        assert_eq!(platform.restored_for, Some(lena));
        assert_eq!(app.call().join_attempts(), 0);
        assert_eq!(platform.stored.accounts[&lena].call, Some(left.clone()));
        platform.exit(true);
        drop((platform, app, client));

        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        let (mut platform, mut app, client) = start(&api);
        eventually("the join", || {
            app_pass(&ctx, &mut platform, &mut app);
            app.call().join_attempts() > 0
        });
        assert_eq!(app.call().last_join(), Some((home, sofa, false)));
        assert_eq!(app.toast_texts(), ["Anruf in Wohnzimmer fortgesetzt."]);

        // The call runs as the join started it, its server open: its
        // intent stays, renewed.
        client.open_server(home);
        eventually("the server's channels", || {
            client.with_state(|s| s.channel(sofa).is_some())
        });
        app.call().set_state(CallState {
            status: CallStatus::Connecting,
            server: Some(home),
            channel: Some(sofa),
            muted: true,
            deafened: true,
            pre_deafen_muted: true,
            ..CallState::default()
        });
        app_pass(&ctx, &mut platform, &mut app);
        let kept = platform.stored.accounts[&lena].call.clone().unwrap();
        assert_eq!(
            kept,
            CallIntent {
                at: kept.at,
                ..left.clone()
            }
        );
        assert!(kept.at >= left.at + 60_000);
        // Joined once only.
        app_pass(&ctx, &mut platform, &mut app);
        assert_eq!(app.call().join_attempts(), 1);
    }

    /// GEL-304: a start's call that has not been joined yet stays left once
    /// the account took its call to another device; a running call ends
    /// with no leave sent, its intent goes, and a notice says why.
    #[test]
    fn a_call_moved_to_another_device_is_not_joined_again() {
        use crate::app::testkit::{FakeApi, HOME, LENA, eventually, workspace};
        use gelabber_call::{CallState, CallStatus};
        use serde_json::json;
        const SOFA: &str = "00000000-0000-4000-8000-0000000000c2";
        const KINO: &str = "00000000-0000-4000-8000-0000000000c9";
        let _config = paths::testing::TempConfig::new("platform-moved");
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let (home, sofa, lena): (Uuid, Uuid, Uuid) = (
            HOME.parse().unwrap(),
            SOFA.parse().unwrap(),
            LENA.parse().unwrap(),
        );
        let left = CallIntent {
            server_id: home,
            channel_id: sofa,
            channel_name: "Wohnzimmer".into(),
            muted: false,
            deafened: false,
            user_id: lena,
            at: state::now_ms() - 60_000,
        };
        let mut stored = state::Stored::default();
        stored.accounts.entry(lena).or_default().call = Some(left);
        state::save(&stored);
        assert!(paths::flush(Duration::from_secs(3)));

        let ctx = Context::default();
        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        let client = Client::new(&api.origin).unwrap();
        let mut app = GelabberApp::with_context(&ctx, client.clone(), Some("/settings".into()));
        app.call().count_joins_only();
        client.restore_session();
        let mut platform = Platform::new(None);
        eventually("the gateway", || !api.gateway.sent_by_app().is_empty());
        let moved = json!({"op": "vm", "s": HOME, "c": KINO});

        // Not in a call: the call the start would join stays left.
        api.gateway.push(moved.clone());
        eventually("the move", || client.with_state(|s| s.voice_moved));
        app_pass(&ctx, &mut platform, &mut app);
        assert_eq!(platform.restored_for, Some(lena));
        assert_eq!(app.call().join_attempts(), 0);
        assert_eq!(platform.stored.accounts[&lena].call, None);
        assert!(client.take_notices().is_empty(), "no call ended here");

        // In a call: it ends without a leave, and its intent goes.
        client.voice_join(home, sofa);
        eventually("the seat", || {
            api.gateway
                .sent_by_app()
                .iter()
                .any(|f| f["op"] == "sig" && f["t"] == "j")
        });
        app.call().set_state(CallState {
            status: CallStatus::Connected,
            server: Some(home),
            channel: Some(sofa),
            ..CallState::default()
        });
        app_pass(&ctx, &mut platform, &mut app);
        assert!(platform.stored.accounts[&lena].call.is_some());
        api.gateway.push(moved);
        eventually("the seat to go", || {
            client.with_state(|s| s.voice_self.channel.is_none())
        });
        app_pass(&ctx, &mut platform, &mut app);
        assert_eq!(app.call().state().channel, None);
        assert_eq!(platform.stored.accounts[&lena].call, None);
        assert_eq!(
            client.take_notices(),
            [gelabber_client::Notice::Info(
                "Der Anruf läuft jetzt auf einem anderen Gerät.".into()
            )]
        );
        // A join queued after the move finds no seat to leave first.
        client.voice_join(home, KINO.parse().unwrap());
        eventually("the next join", || {
            api.gateway
                .sent_by_app()
                .iter()
                .any(|f| f["op"] == "sig" && f["t"] == "j" && f["c"] == KINO)
        });
        let left: Vec<_> = api
            .gateway
            .sent_by_app()
            .into_iter()
            .filter(|f| f["op"] == "sig" && f["t"] == "l")
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    /// GEL-290: the intent goes with the call, also when the app goes for
    /// another instance; quitting forgets it, the restart for an update
    /// keeps it for the new version.
    #[test]
    fn only_the_restart_for_an_update_keeps_the_call_for_the_next_start() {
        use gelabber_call::{CallState, CallStatus};
        let user = Uuid::from_u128(7);
        let running = CallState {
            status: CallStatus::Connected,
            server: Some(Uuid::from_u128(1)),
            channel: Some(Uuid::from_u128(2)),
            ..CallState::default()
        };
        let stored_call = |platform: &Platform| {
            platform
                .stored
                .accounts
                .get(&user)
                .and_then(|a| a.call.clone())
        };
        for restarting in [true, false] {
            let config = paths::testing::TempConfig::new("platform-call-exit");
            let ctx = Context::default();
            let client = Client::new("http://127.0.0.1:9").unwrap();
            let mut platform = Platform::new(None);
            let mut app = GelabberApp::with_context(&ctx, client, None);
            platform.restored_for = Some(user);
            app.call().set_state(running.clone());
            platform.follow_call(Some(&mut app));
            assert!(stored_call(&platform).is_some());
            // "Verlassen", a kick, a lost connection: no call runs.
            app.call().set_state(CallState::default());
            platform.follow_call(Some(&mut app));
            assert_eq!(stored_call(&platform), None);
            // Another instance: no app, no call.
            app.call().set_state(running.clone());
            platform.follow_call(Some(&mut app));
            platform.follow_call(None);
            assert_eq!(stored_call(&platform), None);

            app.call().set_state(running.clone());
            platform.follow_call(Some(&mut app));
            platform.exit(restarting);
            let next_start = state::load()
                .accounts
                .get(&user)
                .and_then(|a| a.call.clone());
            assert_eq!(next_start.is_some(), restarting, "restarting: {restarting}");
            drop(config);
        }
    }

    /// Signed out on the sign-in page, the window title names the page and
    /// the instance for a password manager's auto-type (GEL-80).
    #[test]
    fn the_sign_in_page_names_itself_and_the_instance_in_the_title() {
        let _config = paths::testing::TempConfig::new("platform-title");
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client, Some("/login".into()));
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            platform.logic(ui.ctx(), Page::App(&mut app));
        });
        out.textures_delta.clear();
        assert_eq!(platform.title, "Anmelden – 127.0.0.1:9 – Gelabber");
        let sent = &out.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(sent.contains(&ViewportCommand::Title(
            "Anmelden – 127.0.0.1:9 – Gelabber".into()
        )));
    }

    /// GEL-204: the window title marks plain unread messages only while the
    /// switch is on, as the browser tab's does.
    #[test]
    fn the_title_marks_plain_unread_messages_only_with_the_switch_on() {
        use crate::app::testkit::{FakeApi, Reply, eventually, workspace};
        let _config = paths::testing::TempConfig::new("platform-unread-dot");
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/messages/unread") => Some(Reply::json(serde_json::json!([{
                "channel_id": "00000000-0000-4000-8000-0000000000c3",
                "server_id": crate::app::testkit::HOME,
                "read_message_id": null, "read_at": null, "read_order": 0,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 3,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 3, "mention_count": 0, "level": "all",
                "muted": false, "muted_until": null
            }]))),
            _ => workspace(method, path),
        });
        let ctx = Context::default();
        let client = Client::new(&api.origin).unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client.clone(), Some("/settings".into()));
        // The sign-in, as the app's own frames start it.
        client.restore_session();
        eventually("the unread messages", || {
            client.with_state(|s| s.me().is_some() && !s.read.is_empty())
        });
        let mut title = |dot: bool| {
            prefs::update(&ctx, |p| p.unread_dot = dot);
            // The tick is due on this pass.
            platform.next_tick = None;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), Page::App(&mut app));
            });
            out.textures_delta.clear();
            platform.title.clone()
        };
        // On /settings the title names the place behind the mark (GEL-315).
        assert_eq!(title(true), "• Einstellungen – Gelabber");
        assert_eq!(title(false), "Einstellungen – Gelabber");
        assert_eq!(title(true), "• Einstellungen – Gelabber");
    }

    /// An idle app sleeps until something changes or ends: a pass nobody
    /// asked for is followed by one more, then by none before the mute ends.
    #[test]
    fn an_idle_app_wakes_only_for_news_and_for_what_ends() {
        use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, Reply, eventually, workspace};
        let _config = paths::testing::TempConfig::new("platform-idle");
        let ends = chrono::Utc::now() + chrono::Duration::seconds(40);
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/messages/unread") => Some(Reply::json(serde_json::json!([{
                "channel_id": ALLGEMEIN, "server_id": HOME,
                "read_message_id": null, "read_at": null, "read_order": 0,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 3,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 3, "mention_count": 0, "level": "all",
                "muted": true, "muted_until": ends
            }]))),
            _ => workspace(method, path),
        });
        let ctx = Context::default();
        let client = Client::new(&api.origin).unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client.clone(), Some("/settings".into()));
        client.restore_session();
        eventually("the unread messages", || {
            client.with_state(|s| s.me().is_some() && !s.read.is_empty())
        });
        eventually("all answers", || !app.busy());
        let mut pass = |platform: &mut Platform| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), Page::App(&mut app));
            });
            out.textures_delta.clear();
            platform.planned.unwrap() - Instant::now()
        };
        pass(&mut platform);
        platform.awake_until = Instant::now();
        assert!(pass(&mut platform) <= TICK, "the page may have moved on");
        platform.planned = Some(Instant::now());
        let asleep = pass(&mut platform);
        let hour = next_hour(chrono::Local::now());
        let left = (ends - chrono::Utc::now()).to_std().unwrap();
        let second = Duration::from_secs(1);
        assert!(asleep <= left + second, "it wakes when the mute ends");
        let first = client.next_refresh().map_or(left, |read| read.min(left));
        assert!(asleep + second >= first.min(hour), "and not before");
        let blinks = || ctx.global_style().visuals.text_cursor.blink;
        assert!(!blinks(), "a caret would draw the window twice a second");
        platform.stay_awake();
        assert!(pass(&mut platform) <= TICK);
        assert!(blinks());
    }

    /// GEL-510: each pass tells the client which voice channel on the page
    /// has its chat closed, so its focus claim leaves that channel out.
    #[test]
    fn a_closed_voice_chat_reaches_the_focus_claim() {
        use crate::screens::layout::ChatLayout;
        use crate::screens::voice::chat::{Plan, set_planned};
        let _config = paths::testing::TempConfig::new("platform-closed-chat");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client.clone(), None);
        let voice = Uuid::new_v4();
        let mut pass = |shown: bool| {
            set_planned(
                &ctx,
                Plan {
                    server: Uuid::new_v4(),
                    channel: voice,
                    layout: ChatLayout::Column {
                        chat: 320.0,
                        max: 480.0,
                    },
                    opening: ChatLayout::Column {
                        chat: 320.0,
                        max: 480.0,
                    },
                    shown,
                    share: 1.0,
                },
            );
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), Page::App(&mut app));
            });
            out.textures_delta.clear();
            client.closed_voice_chat()
        };
        assert_eq!(pass(false), Some(voice));
        assert_eq!(pass(true), None);
    }

    /// GEL-204: a direct message while the window is away flashes the taskbar
    /// button only while the switch is on.
    #[test]
    fn a_direct_message_asks_for_attention_only_with_the_switch_on() {
        use crate::app::testkit::{FakeApi, eventually, workspace};
        let _config = paths::testing::TempConfig::new("platform-flash");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let ctx = Context::default();
        let client = Client::new(&api.origin).unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client.clone(), Some("/settings".into()));
        client.restore_session();
        eventually("the sign-in", || client.with_state(|s| s.me().is_some()));
        // No notification on the test machine's own desktop.
        prefs::update(&ctx, |p| p.desktop_notify = false);
        let tap = platform.notifier.tap(Arc::new(|| {}));
        let mut flashes = |on: bool| {
            prefs::update(&ctx, |p| p.taskbar_flash = on);
            let dm = Uuid::new_v4();
            tap(&gelabber_client::EventFrame {
                t: gelabber_client::EventKind::C,
                s: dm,
                c: Some(dm),
                n: 1,
                ep: None,
                i: None,
                d: Some(serde_json::json!({
                    "id": Uuid::new_v4(), "channel_id": dm,
                    "author": {"id": Uuid::new_v4(), "name": "Anna", "avatar_url": null},
                    "content": "hallo", "created_at": client.http().server_now(),
                    "edited_at": null, "revision": 1, "created_order": 1, "mentions": [],
                })),
                r: None,
                personal: gelabber_client::Personal::No,
            });
            let mut input = egui::RawInput::default();
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .minimized = Some(true);
            let mut out = ctx.run_ui(input, |ui| platform.logic(ui.ctx(), Page::App(&mut app)));
            out.textures_delta.clear();
            out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Informational,
                ))
        };
        assert!(!flashes(false));
        assert!(flashes(true));
    }

    /// Pointer input in the window counts for presence (#566).
    #[test]
    fn window_input_reports_presence() {
        use gelabber_client::{ClientFrame, PresenceStatus};
        let config = paths::testing::TempConfig::new("platform-presence");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let tap = sent.clone();
        client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| {
            if let ClientFrame::Presence { st, .. } = frame {
                tap.lock().push(*st);
            }
        })));
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client, None);
        let mut pass = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| platform.logic(ui.ctx(), Page::App(&mut app)));
            out.textures_delta.clear();
        };
        pass(Vec::new());
        assert!(sent.lock().is_empty(), "no input, no presence");
        pass(vec![egui::Event::PointerMoved(egui::pos2(10.0, 10.0))]);
        assert_eq!(*sent.lock(), vec![Some(PresenceStatus::Online)]);
        drop(config);
    }

    /// A hidden or uncomposited window gets logic-only passes whose input
    /// time stands still; the twice-a-second duties must go on regardless.
    #[test]
    fn the_tick_runs_on_passes_whose_input_time_stands_still() {
        let config = paths::testing::TempConfig::new("platform-tick-clock");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client, None);
        let pass = |platform: &mut Platform, app: &mut GelabberApp, size: egui::Vec2| {
            let mut input = egui::RawInput {
                time: Some(10.0),
                ..Default::default()
            };
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .inner_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
            let mut out = ctx.run_ui(input, |ui| platform.logic(ui.ctx(), Page::App(app)));
            out.textures_delta.clear();
        };
        pass(&mut platform, &mut app, egui::vec2(900.0, 700.0));
        assert_eq!(platform.stored.window.unwrap().width, 900.0);
        // Real time is what is under test: the tick comes due on the
        // platform's own clock while the input's time stays at 10 s.
        crate::app::testkit::eventually("the tick on the platform's clock", || {
            pass(&mut platform, &mut app, egui::vec2(1000.0, 700.0));
            platform.stored.window.unwrap().width == 1000.0
        });
        drop(config);
    }

    /// A key held in the window as it is minimised: the logic pass, which
    /// runs without a paint, lets the window's hold go; the hook's stays.
    #[test]
    fn a_hidden_window_lets_its_push_to_talk_key_go() {
        use crate::screens::voice::call_bar::{PttSource, push_to_talk_from};
        let config = paths::testing::TempConfig::new("platform-ptt-hidden");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client, None);
        let call = app.call().clone();
        call.set_state(connected());
        let pass = |platform: &mut Platform, app: &mut GelabberApp, minimized: bool| {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .minimized = Some(minimized);
            let mut out = ctx.run_ui(input, |ui| platform.logic(ui.ctx(), Page::App(app)));
            out.textures_delta.clear();
        };
        prefs::update(&ctx, |p| {
            p.voice_input = "ptt".into();
            p.shortcuts.assign(
                CallAction::PushToTalk,
                crate::shortcuts::Shortcut::new(crate::shortcuts::Binding::key("KeyA"), "A"),
            );
        });
        let p = prefs::get(&ctx);
        call.set_settings(crate::screens::voice::sync::settings(&p));
        // Taken as bound already: no portal session on the developer's own bus.
        platform.shortcuts.wanted = wanted_globally(&call, &p);
        assert!(platform.shortcuts.wanted.is_some());
        push_to_talk_from(&ctx, &call, PttSource::Window, true);
        pass(&mut platform, &mut app, false);
        assert!(call.push_to_talk_held(), "shown: the window keeps it");
        pass(&mut platform, &mut app, true);
        assert!(!call.push_to_talk_held(), "minimised: let go");
        push_to_talk_from(&ctx, &call, PttSource::Hook, true);
        pass(&mut platform, &mut app, true);
        assert!(call.push_to_talk_held(), "the hook holds while hidden");
        assert!(
            platform.shortcuts.binding.is_none(),
            "no real shortcut was bound"
        );
        drop(config);
    }

    /// GEL-152: closed to the tray during a call, the window's passes go
    /// on (eframe hides nothing it does not know as minimised or covered),
    /// and the stage's Live must not keep the screen on from there.
    #[test]
    fn a_window_in_the_tray_does_not_keep_the_screen_on() {
        let config = paths::testing::TempConfig::new("platform-inhibit-tray");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client, None);
        // A pass as eframe runs it: the logic, then a tile with a
        // received picture.
        let pass = |platform: &mut Platform, app: &mut GelabberApp| {
            let before = inhibit::watching(&ctx).last();
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), Page::App(app));
                crate::screens::voice::video::received(ui, ui.max_rect());
            });
            out.textures_delta.clear();
            inhibit::watching(&ctx).last() != before
        };
        assert!(pass(&mut platform, &mut app), "on screen: it counts");
        // As the close button leaves it with a tray.
        platform.hidden = true;
        assert!(!pass(&mut platform, &mut app), "in the tray");
        assert!(!pass(&mut platform, &mut app), "and on its next pass");
        // The tray's "Öffnen".
        platform.show_window(&ctx);
        assert!(pass(&mut platform, &mut app), "shown again");
        drop(config);
    }

    /// GEL-253: a start by the system with "Im Hintergrund starten" hides
    /// the window on its first pass and keeps it in the tray while the
    /// account signs in; the tray's "Gelabber öffnen" brings it back. It
    /// comes out by itself for the sign-in page, the setup screen, or when
    /// no tray showed in time.
    #[test]
    fn a_start_in_the_background_waits_in_the_tray() {
        use crate::app::testkit::{FakeApi, eventually, workspace};
        let _config = paths::testing::TempConfig::new("platform-background");
        let ctx = Context::default();
        // A pass; whether it asked the window to show or hide.
        let pass_on = |platform: &mut Platform, page: Page<'_>| {
            let mut page = Some(page);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), page.take().expect("one run"));
            });
            out.textures_delta.clear();
            let commands = out
                .viewport_output
                .remove(&egui::ViewportId::ROOT)
                .map(|v| v.commands)
                .unwrap_or_default();
            commands.into_iter().rev().find_map(|c| match c {
                ViewportCommand::Visible(visible) => Some(visible),
                _ => None,
            })
        };
        let pass =
            |platform: &mut Platform, app: &mut GelabberApp| pass_on(platform, Page::App(app));
        let start = |signed_in: bool| {
            let api = FakeApi::start(signed_in, |method, path, _| workspace(method, path));
            let client = Client::new(&api.origin).unwrap();
            let app = GelabberApp::with_context(&ctx, client.clone(), None);
            client.restore_session();
            let mut platform = Platform::new(None);
            platform.start_in_background();
            (api, client, app, platform)
        };
        let tray_shows = |platform: &mut Platform| {
            platform.background = Some(BackgroundStart { tray_by: None });
        };

        let (_api, client, mut app, mut platform) = start(true);
        assert_eq!(pass(&mut platform, &mut app), Some(false));
        assert!(platform.hidden);
        tray_shows(&mut platform);
        eventually("the sign-in", || {
            client.with_state(|s| matches!(s.session, Session::Authenticated(_)))
        });
        assert_eq!(pass(&mut platform, &mut app), None);
        assert!(platform.hidden && platform.background.is_none(), "settled");
        platform.tray_events.lock().push(tray::Event::Show);
        assert_eq!(pass(&mut platform, &mut app), Some(true));
        assert!(!platform.hidden);

        // Nobody signed in: the sign-in page needs the window, from the
        // first pass on once the answer is there (no stored sign-in may
        // answer before any request).
        let (_api, client, mut app, mut platform) = start(false);
        eventually("the answer", || {
            client.with_state(|s| s.session == Session::Anonymous)
        });
        assert_eq!(pass(&mut platform, &mut app), Some(true));
        assert!(!platform.hidden && platform.background.is_none());

        // No tray in time (Windows has a real one in tests: gone here).
        let (_api, _client, mut app, mut platform) = start(true);
        pass(&mut platform, &mut app);
        platform.tray = None;
        platform.background = Some(BackgroundStart {
            tray_by: Some(Instant::now()),
        });
        assert_eq!(pass(&mut platform, &mut app), Some(true));

        // The setup screen: no server to sign in to.
        let mut platform = Platform::new(None);
        platform.start_in_background();
        let first = pass_on(&mut platform, Page::Setup);
        assert!(!platform.hidden, "{first:?}");
        assert_eq!(first, Some(true));

        // The server does not answer yet (the network comes up after the
        // sign-in to the system): its page tries again in the tray, and
        // the app it opens then settles the start as above.
        let mut platform = Platform::new(None);
        platform.start_in_background();
        assert_eq!(pass_on(&mut platform, Page::Retry), Some(false));
        tray_shows(&mut platform);
        assert_eq!(pass_on(&mut platform, Page::Retry), None);
        assert!(platform.hidden && platform.background.is_some());
        let (_api, client, mut app, _) = start(false);
        eventually("the answer", || {
            client.with_state(|s| s.session == Session::Anonymous)
        });
        assert_eq!(pass(&mut platform, &mut app), Some(true));
        assert!(!platform.hidden && platform.background.is_none());
    }

    /// GEL-245: the tray's "Stummschalten" mutes the call, also while the
    /// window is hidden; one a moderator muted stays as it is.
    #[test]
    fn the_tray_mutes_the_call_unless_a_moderator_did() {
        use call_control::CallAction;
        let config = paths::testing::TempConfig::new("platform-tray-mute");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client, None);
        let call = app.call().clone();
        let joined = connected();
        call.set_state(joined.clone());
        platform.hidden = true;
        let click = |platform: &mut Platform, app: &mut GelabberApp| {
            platform
                .tray_events
                .lock()
                .push(tray::Event::Call(CallAction::Mute));
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), Page::App(app));
            });
            out.textures_delta.clear();
        };
        click(&mut platform, &mut app);
        assert_eq!(call.mute_presses(), [true]);
        call.set_state(gelabber_call::CallState {
            moderator_muted: true,
            ..joined
        });
        click(&mut platform, &mut app);
        assert_eq!(call.mute_presses(), [true], "locked");
        drop(config);
    }

    /// GEL-256: the keys the user assigned are bound during a call only,
    /// the defaults never, push-to-talk's while it is the voice input; a
    /// global press does what the button does, also while the window is
    /// hidden, and the Live key brings the window up with the Live menu
    /// instead of sharing anything.
    #[test]
    fn global_shortcuts_act_on_the_call_while_the_window_is_hidden() {
        use crate::shortcuts::{Binding, Shortcut};
        let config = paths::testing::TempConfig::new("platform-global-keys");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client, None);
        let call = app.call().clone();
        let f = |n: &str| Shortcut::new(Binding::key(n), n);
        prefs::update(&ctx, |p| {
            p.shortcuts.assign(CallAction::PushToTalk, f("F13"));
            p.shortcuts.assign(CallAction::Camera, f("F14"));
            p.shortcuts.assign(CallAction::Live, f("F15"));
        });
        let actions = |p: &prefs::Prefs| {
            wanted_globally(&call, p).map(|w| w.iter().map(|w| w.action).collect::<Vec<_>>())
        };
        assert_eq!(actions(&prefs::get(&ctx)), None, "no call, nothing bound");
        call.set_state(connected());
        // Mute and deafen keep their defaults: in the window only.
        assert_eq!(
            actions(&prefs::get(&ctx)),
            Some(vec![CallAction::Camera, CallAction::Live])
        );
        prefs::update(&ctx, |p| p.voice_input = "ptt".into());
        let p = prefs::get(&ctx);
        call.set_settings(crate::screens::voice::sync::settings(&p));
        assert_eq!(
            actions(&p),
            Some(vec![
                CallAction::PushToTalk,
                CallAction::Camera,
                CallAction::Live
            ])
        );
        // Taken as bound: no hook or portal session on the developer's machine.
        platform.shortcuts.wanted = wanted_globally(&call, &p);
        platform.hidden = true;
        let pass = |platform: &mut Platform, app: &mut GelabberApp, events: &[ptt::Event]| {
            platform.shortcuts.events.lock().extend_from_slice(events);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), Page::App(app));
            });
            out.textures_delta.clear();
        };
        pass(
            &mut platform,
            &mut app,
            &[ptt::Event::Bound {
                triggers: vec![(CallAction::Camera, "Alt+F13".into())],
            }],
        );
        assert!(bound_globally(&ctx, CallAction::Camera));
        assert!(!bound_globally(&ctx, CallAction::Mute));
        pass(
            &mut platform,
            &mut app,
            &[ptt::Event::Press(CallAction::PushToTalk)],
        );
        assert!(call.push_to_talk_held());
        pass(
            &mut platform,
            &mut app,
            &[ptt::Event::Release(CallAction::PushToTalk)],
        );
        assert!(!call.push_to_talk_held());
        // The camera directly, without the question about the picture.
        pass(
            &mut platform,
            &mut app,
            &[ptt::Event::Press(CallAction::Camera)],
        );
        assert_eq!(call.camera_presses(), [true]);
        assert!(platform.hidden);
        pass(
            &mut platform,
            &mut app,
            &[ptt::Event::Press(CallAction::Live)],
        );
        assert!(!platform.hidden, "the window comes up for the question");
        assert!(crate::screens::voice::call_bar::live_asked(&ctx));
        assert_eq!(call.live_stops(), 0);
        drop(config);
    }

    /// GEL-256: while the settings record a key, a press the
    /// global hook or portal reports is the recorder's. Pressing Alt+F14
    /// to move it from the camera to mute neither switches the camera nor
    /// holds push-to-talk; once recording ends the keys act again.
    #[test]
    fn global_presses_wait_while_a_key_is_recorded() {
        use crate::shortcuts::{Binding, Shortcut};
        let config = paths::testing::TempConfig::new("platform-global-recording");
        let ctx = Context::default();
        let client = Client::new("http://127.0.0.1:9").unwrap();
        let mut platform = Platform::new(None);
        let mut app = GelabberApp::with_context(&ctx, client, None);
        let call = app.call().clone();
        let f = |n: &str| Shortcut::new(Binding::key(n), n);
        prefs::update(&ctx, |p| {
            p.voice_input = "ptt".into();
            p.shortcuts.assign(CallAction::PushToTalk, f("F13"));
            p.shortcuts.assign(CallAction::Camera, f("F14"));
        });
        call.set_state(connected());
        let p = prefs::get(&ctx);
        call.set_settings(crate::screens::voice::sync::settings(&p));
        platform.shortcuts.wanted = wanted_globally(&call, &p);
        let pass = |platform: &mut Platform,
                    app: &mut GelabberApp,
                    recording: bool,
                    events: &[ptt::Event]| {
            platform.shortcuts.events.lock().extend_from_slice(events);
            if recording {
                crate::screens::settings::shortcuts::mark_recording(&ctx);
            }
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                platform.logic(ui.ctx(), Page::App(app));
            });
            out.textures_delta.clear();
        };
        let press = [
            ptt::Event::Press(CallAction::Camera),
            ptt::Event::Press(CallAction::PushToTalk),
        ];
        pass(&mut platform, &mut app, true, &press);
        assert!(call.camera_presses().is_empty(), "the recorder's key");
        assert!(!call.push_to_talk_held());
        let release = [
            ptt::Event::Release(CallAction::Camera),
            ptt::Event::Release(CallAction::PushToTalk),
        ];
        pass(&mut platform, &mut app, true, &release);
        pass(&mut platform, &mut app, false, &[]);
        pass(&mut platform, &mut app, false, &press);
        assert_eq!(call.camera_presses(), [true]);
        assert!(call.push_to_talk_held());
        drop(config);
    }

    /// GEL-256: a portal shortcut the desktop gave no key (Hyprland
    /// without a `bind` line, a KDE conflict) stays the window's, so the
    /// assigned key works at least there; the Windows hook sees every key
    /// it was given, so the window leaves those to it.
    #[test]
    fn the_window_keeps_keys_the_binding_does_not_see() {
        let shortcuts = GlobalShortcuts {
            actions: vec![CallAction::Mute, CallAction::Camera],
            status: Some(GlobalStatus::Bound {
                triggers: vec![(CallAction::Camera, "Alt+F13".into())],
            }),
        };
        assert!(shortcuts.bound(CallAction::Camera, false));
        assert!(
            !shortcuts.bound(CallAction::Mute, false),
            "no key from the desktop"
        );
        assert!(shortcuts.bound(CallAction::Mute, true), "the hook sees it");
        assert!(!shortcuts.bound(CallAction::Live, true), "not bound at all");
        let failed = GlobalShortcuts {
            status: Some(GlobalStatus::Failed {
                reason: "none".into(),
            }),
            ..shortcuts
        };
        assert!(!failed.bound(CallAction::Camera, true));
    }

    /// "Adresse wechseln …" in a push-to-talk call: the setup screen has no
    /// call, so the global key (hook, portal session) is let go.
    #[test]
    fn the_setup_screen_lets_the_global_key_go() {
        let config = paths::testing::TempConfig::new("platform-ptt-setup");
        let ctx = Context::default();
        let mut platform = Platform::new(None);
        platform.shortcuts.wanted = Some(vec![ptt::Wanted {
            action: CallAction::PushToTalk,
            shortcut: crate::shortcuts::Shortcut::new(crate::shortcuts::Binding::key("F13"), "F13"),
        }]);
        platform.shortcuts.status = Some(GlobalStatus::Bound {
            triggers: Vec::new(),
        });
        let shown = GlobalShortcuts {
            actions: vec![CallAction::PushToTalk],
            status: platform.shortcuts.status.clone(),
        };
        ctx.data_mut(|d| d.insert_temp(global_id(), Some(shown)));
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            platform.logic(ui.ctx(), Page::Setup);
        });
        out.textures_delta.clear();
        assert_eq!(platform.shortcuts.wanted, None);
        assert_eq!(global_shortcuts(&ctx), None);
        drop(config);
    }

    /// "Groß" zooms egui's points by 1.25; the window opens before any zoom,
    /// so what is stored must be the window's own size, not the points.
    #[test]
    fn the_window_is_remembered_without_the_text_size() {
        let config = paths::testing::TempConfig::new("platform-zoom");
        let ctx = Context::default();
        ctx.set_zoom_factor(1.25);
        let mut platform = Platform::new(None);
        let mut input = egui::RawInput::default();
        let viewport = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        viewport.inner_rect = Some(egui::Rect::from_min_size(
            egui::pos2(80.0, 40.0),
            egui::vec2(800.0, 560.0),
        ));
        viewport.outer_rect = Some(egui::Rect::from_min_size(
            egui::pos2(80.0, 16.0),
            egui::vec2(800.0, 584.0),
        ));
        let mut out = ctx.run_ui(input, |ui| platform.track_window(ui.ctx()));
        out.textures_delta.clear();
        let window = platform.stored.window.unwrap();
        assert_eq!((window.width, window.height), (1000.0, 700.0));
        assert_eq!((window.x, window.y), (Some(100.0), Some(20.0)));
        drop(config);
    }
}
