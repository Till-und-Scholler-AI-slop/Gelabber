//! An app nobody uses draws no frame before the time its last one asked for
//! ([`Platform`](crate::platform::Platform)). So what a page counts or lets
//! end by itself has to ask for its own frame; a page that forgets shows old
//! news for up to a minute.
//!
//! Every test of the whole app ends with [`check`], on the page it ends on:
//! the clock goes on to just before the frame the page asked for, and what
//! is drawn then has to look the same.

use std::cell::Cell;
use std::time::{Duration, Instant};

use egui::ViewportId;
use egui::epaint::{ClippedShape, Shape};

use crate::setup::Launcher;

/// How long before the frame asked for the app is looked at.
const BEFORE: Duration = Duration::from_millis(250);

/// Frames until a page that moves (a spinner, a skeleton) is left alone: it
/// draws on by itself.
const SETTLES: usize = 12;

thread_local! {
    /// How far this thread's clocks are ahead, in ns.
    static AHEAD: Cell<i64> = const { Cell::new(0) };
}

/// Puts this thread's clocks `by` ahead, `Instant` and the wall clock.
fn ahead(by: Duration) {
    let by = i64::try_from(by.as_nanos()).expect("a test's time");
    AHEAD.with(|ahead| ahead.set(by));
}

#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}

/// The clock std and chrono read: the linker takes it before the system's.
///
/// # Safety
/// As the system's: `out` is valid for a write.
#[unsafe(no_mangle)]
unsafe extern "C" fn clock_gettime(clock: i32, out: *mut Timespec) -> i32 {
    #[cfg(target_os = "macos")]
    let now = {
        unsafe extern "C" {
            fn clock_gettime_nsec_np(clock: i32) -> u64;
        }
        // SAFETY: takes any clock's number.
        unsafe { clock_gettime_nsec_np(clock) }.cast_signed()
    };
    #[cfg(target_os = "linux")]
    let now = {
        unsafe extern "C" {
            fn syscall(number: i64, ...) -> i64;
        }
        #[cfg(target_arch = "x86_64")]
        const CLOCK_GETTIME: i64 = 228;
        #[cfg(target_arch = "aarch64")]
        const CLOCK_GETTIME: i64 = 113;
        let mut now = Timespec { sec: 0, nsec: 0 };
        // SAFETY: the kernel writes one timespec to `now`.
        if unsafe { syscall(CLOCK_GETTIME, i64::from(clock), &raw mut now) } != 0 {
            return -1;
        }
        now.sec * 1_000_000_000 + now.nsec
    };
    let now = now + AHEAD.try_with(Cell::get).unwrap_or(0);
    // SAFETY: the caller's promise.
    unsafe {
        out.write(Timespec {
            sec: now / 1_000_000_000,
            nsec: now % 1_000_000_000,
        });
    }
    0
}

struct Frame {
    shapes: Vec<ClippedShape>,
    /// When the app draws again if nothing happens.
    next: Instant,
    /// Something is on its way, or draws frame after frame.
    moves: bool,
}

fn draw(app: &mut Launcher, ctx: &egui::Context, after: Duration) -> Frame {
    let input = egui::RawInput {
        time: Some(ctx.input(|i| i.time) + after.as_secs_f64()),
        focused: ctx.input(|i| i.focused),
        ..Default::default()
    };
    let mut frame = eframe::Frame::_new_kittest();
    let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
    out.textures_delta.clear();
    let now = Instant::now();
    let asked = out.viewport_output[&ViewportId::ROOT].repaint_delay;
    let longest = app.app().map_or(Duration::from_secs(60), |app| {
        crate::platform::next_end(app.client())
    });
    let longest = longest.min(asked);
    Frame {
        shapes: out.shapes,
        next: now + longest,
        moves: longest < Duration::from_secs(1) || app.busy() || super::answering() > 0,
    }
}

fn texts(shapes: &[ClippedShape]) -> Vec<String> {
    fn walk(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(text) => out.push(text.galley.text().to_owned()),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// Draws until two frames are alike and nothing is on its way.
fn settle(app: &mut Launcher, ctx: &egui::Context) -> Option<Frame> {
    // Short animations are over after a few.
    let step = Duration::from_millis(100);
    let mut last = draw(app, ctx, step);
    for _ in 0..SETTLES {
        if last.moves {
            // An answer comes from another thread.
            std::thread::sleep(Duration::from_millis(1));
        }
        let next = draw(app, ctx, step);
        let still = !next.moves && !last.moves && next.shapes == last.shapes;
        last = next;
        if still {
            return Some(last);
        }
    }
    None
}

/// What changed before its time, or `None` when nothing did or the app is
/// not still.
fn changed(app: &mut Launcher, ctx: &egui::Context) -> Option<String> {
    let last = settle(app, ctx)?;
    let by = last.next.saturating_duration_since(Instant::now() + BEFORE);
    ahead(by);
    let later = draw(app, ctx, by);
    ahead(Duration::ZERO);
    if later.shapes == last.shapes {
        return None;
    }
    let (old, new) = (texts(&last.shapes), texts(&later.shapes));
    let only = |a: &[String], b: &[String]| {
        let only = a.iter().filter(|t| !b.contains(t));
        only.cloned().collect::<Vec<_>>()
    };
    Some(format!(
        "{:?} became {:?}",
        only(&old, &new),
        only(&new, &old)
    ))
}

/// Fails the test when the page it ends on changes without a frame of its
/// own.
pub fn check(app: &mut Launcher, ctx: &egui::Context) {
    if std::thread::panicking() {
        return;
    }
    // Signed out, the window draws twice a second by itself.
    if (app.app()).is_some_and(|app| app.client().with_state(|s| s.me().is_none())) {
        return;
    }
    // A caret blinks only while someone types.
    ctx.all_styles_mut(|style| style.visuals.text_cursor.blink = false);
    // Time makes the same change again; an answer that came just then does
    // not.
    let Some(what) = changed(app, ctx) else {
        return;
    };
    if changed(app, ctx).as_ref() == Some(&what) {
        let page = app.app().map(|app| app.nav().route().path());
        panic!(
            "{} changes on its own and asks for no frame: {what}. An idle window does not \
             draw it in time: ask with `request_repaint_after` for when it changes, in every \
             frame that shows it.",
            page.unwrap_or_else(|| "the setup".to_owned())
        );
    }
}

/// Without the clock above, [`check`] would find every page still.
#[test]
fn the_clocks_go_ahead() {
    const BY: Duration = Duration::from_secs(3600);
    let clocks = || (Instant::now(), chrono::Utc::now());
    let (instant, wall) = clocks();
    ahead(BY);
    let (later, later_wall) = clocks();
    ahead(Duration::ZERO);
    assert!(later - instant >= BY);
    assert!(later_wall - wall >= chrono::Duration::seconds(3599));
}
