//! A video in a window of its own (VoiceTile.tsx `OwnWindow`, the Tauri
//! app's viewer.rs): for a second monitor or a tiling
//! compositor. An egui deferred viewport titled "<label> – Gelabber" that
//! draws the newest picture contained on black; its tile says "Läuft im
//! eigenen Fenster." meanwhile.

use std::collections::{HashMap, HashSet};

use egui::{Color32, Id, Sense, Vec2, ViewportBuilder, ViewportClass, ViewportId};
use gelabber_call::{Call, CallStatus, VideoKey};

use super::picture_stats;
use super::video::{self, Fit};
use super::zoom::{self, Zoom};

/// What the tile says when its window did not open.
pub fn failed_text() -> &'static str {
    gelabber_i18n::voice::window_failed()
}

#[derive(Clone, Default)]
struct Windows {
    /// Open windows by video, with their title.
    open: HashMap<VideoKey, String>,
    /// The video whose window did not open, for its tile's message.
    failed: Option<VideoKey>,
    /// The picture each window drew last (`Frame::serial`).
    drawn: HashMap<VideoKey, u64>,
    /// How far a Live is zoomed in its window (GEL-218).
    zoom: HashMap<VideoKey, Zoom>,
    /// The call the open windows show, for [`wake`]; only while one is open,
    /// as the windows' own draw callbacks hold it too.
    call: Option<Call>,
}

fn id() -> Id {
    Id::unique("gelabber-voice-windows")
}

fn with<R>(ctx: &egui::Context, f: impl FnOnce(&mut Windows) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Windows>(id())))
}

/// The window's viewport.
pub fn viewport_id(key: VideoKey) -> ViewportId {
    ViewportId::from_hash_of(("gelabber-video-window", key.0))
}

/// `${label} – Gelabber`.
pub fn title(label: &str) -> String {
    format!("{label} – Gelabber")
}

pub fn is_open(ctx: &egui::Context, key: VideoKey) -> bool {
    with(ctx, |w| w.open.contains_key(&key))
}

pub fn failed(ctx: &egui::Context, key: VideoKey) -> bool {
    with(ctx, |w| w.failed == Some(key))
}

/// "Eigenes Fenster" / "Fenster schließen".
pub fn toggle(ctx: &egui::Context, key: VideoKey, label: &str) {
    with(ctx, |w| {
        w.failed = None;
        if w.open.remove(&key).is_none() {
            w.open.insert(key, title(label));
        }
    });
}

/// Keeps an open window's title in the interface's language: its tile
/// passes its label each time it draws.
pub fn retitle(ctx: &egui::Context, key: VideoKey, label: &str) {
    with(ctx, |w| {
        if let Some(open) = w.open.get_mut(&key) {
            let now = title(label);
            if *open != now {
                *open = now;
            }
        }
    });
}

pub fn close(ctx: &egui::Context, key: VideoKey) {
    with(ctx, |w| {
        w.open.remove(&key);
    });
}

/// The open windows whose video has a picture they did not draw yet.
fn due(w: &Windows, serial: impl Fn(VideoKey) -> Option<u64>) -> Vec<VideoKey> {
    w.open
        .keys()
        .copied()
        .filter(|k| serial(*k).is_some_and(|s| w.drawn.get(k) != Some(&s)))
        .collect()
}

/// A new app on this context ("Instanz wechseln"): the old call's windows
/// close, and the old call (with its client) is not kept alive for them.
pub fn forget(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Windows>(id()));
}

/// Repaints the windows with a new picture; they do not poll. Called from
/// the client's repaint hook on any thread, as each picture arrives: the
/// main window's own passes slow down or stop while it is minimised,
/// hidden or (Wayland) on another workspace, the video's window does not.
pub fn wake(ctx: &egui::Context) {
    let Some(w) = ctx.data(|d| d.get_temp::<Windows>(id()).filter(|w| !w.open.is_empty())) else {
        return;
    };
    let Some(call) = &w.call else { return };
    for key in due(&w, |k| call.frame(k).map(|f| f.serial)) {
        ctx.request_repaint_of(viewport_id(key));
    }
}

/// Shows every open window, once per frame of the main window. Without
/// separate windows (a backend that embeds viewports) the window counts as
/// not opened, as the web's `openNativeViewer` rejecting.
pub fn show(ctx: &egui::Context, call: &Call) {
    // A video that ended (the call, the camera, the Live) takes its window
    // along, as a camera hidden here does; a reconnect keeps it.
    let shown: Option<HashSet<VideoKey>> = call.with_state(|s| match s.status {
        CallStatus::Connecting | CallStatus::Reconnecting => None,
        CallStatus::Connected => Some(
            s.participants
                .iter()
                .flat_map(|p| [p.camera.filter(|_| !p.camera_hidden), p.live])
                .flatten()
                .collect(),
        ),
        CallStatus::Idle | CallStatus::Failed(_) => Some(HashSet::new()),
    });
    // The own camera and Live: previews, which keep no screen on.
    let own: HashSet<VideoKey> = call.with_state(|s| {
        s.participants
            .iter()
            .filter(|p| p.me)
            .flat_map(|p| [p.camera, p.live])
            .flatten()
            .collect()
    });
    // Someone else's Live can be zoomed, a camera cannot.
    let lives: HashSet<VideoKey> = call.with_state(|s| {
        s.participants
            .iter()
            .filter(|p| !p.me)
            .filter_map(|p| p.live)
            .collect()
    });
    let open: Vec<(VideoKey, String)> = with(ctx, |w| {
        if let Some(shown) = &shown {
            w.open.retain(|k, _| shown.contains(k));
        }
        w.drawn.retain(|k, _| w.open.contains_key(k));
        w.zoom.retain(|k, _| w.open.contains_key(k));
        w.call = (!w.open.is_empty()).then(|| call.clone());
        w.open.clone().into_iter().collect()
    });
    if open.is_empty() {
        return;
    }
    if ctx.embed_viewports() {
        with(ctx, |w| {
            w.failed = open.first().map(|(k, _)| *k);
            w.open.clear();
        });
        return;
    }
    wake(ctx);
    for (key, title) in open {
        let call = call.clone();
        let received = !own.contains(&key);
        let live = lives.contains(&key).then(|| title.clone());
        ctx.show_viewport_deferred(
            viewport_id(key),
            ViewportBuilder::default()
                .with_title(title)
                .with_inner_size([960.0, 540.0])
                .with_min_inner_size([320.0, 180.0]),
            move |ctx, class| {
                if class == ViewportClass::EmbeddedWindow {
                    return;
                }
                if ctx.input(|i| i.viewport().close_requested()) {
                    close(ctx, key);
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(Color32::BLACK))
                    .show(ctx, |ui| picture(ui, &call, key, received, live.as_deref()));
            },
        );
    }
}

/// A window's content: the newest picture of `key`, contained. `received`:
/// someone else's, which keeps the screen on while the window draws it.
/// `live`: the title over someone else's Live, which can be zoomed.
fn picture(ui: &mut egui::Ui, call: &Call, key: VideoKey, received: bool, live: Option<&str>) {
    let rect = ui.max_rect();
    let mut zoomed = with(ui.ctx(), |w| w.zoom.get(&key).copied()).unwrap_or_default();
    let body_id = Id::unique(("video-window-picture", key.0));
    let takes_keyboard = zoom::takes_keyboard(ui.ctx(), body_id);
    ui.allocate_rect(rect, Sense::hover());
    let sense = live.map_or(Sense::hover(), |_| zoom::sense(zoomed));
    let body = ui.interact(rect, body_id, sense);
    let Some(frame) = call.frame(key) else { return };
    with(ui.ctx(), |w| w.drawn.insert(key, frame.serial));
    if let Some(title) = live {
        if takes_keyboard {
            body.request_focus();
        }
        let whole = video::drawn_rect(rect, &frame, Fit::Contain);
        zoomed = zoom::interact(ui, &body, whole, zoomed, title);
    }
    let fit = Fit::Zoomed(zoomed);
    // The core scales to the size asked for: the window's, not the tile's.
    video::request_fit(ui, call, key, rect, Some(&frame), fit, 30);
    if received {
        video::received(ui, rect);
    }
    video::paint(
        ui,
        Id::unique(("video-window", key.0)),
        rect,
        frame,
        fit,
        false,
        0.0,
    );
    let mut at = rect.min + Vec2::splat(16.0);
    if live.is_some() {
        zoom::focus_ring(ui, &body, 0.0);
        zoom::cursor(ui, &body, zoomed);
        zoom::label(ui, &body, at, &mut zoomed);
        if zoomed.zoomed() {
            at.y += zoom::LABEL_HEIGHT + 6.0;
        }
        with(ui.ctx(), |w| w.zoom.insert(key, zoomed));
    }
    if rect.width() >= picture_stats::LARGE
        && let Some(line) = picture_stats::Line::of(ui, call, key)
    {
        line.paint(ui, key, at, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use gelabber_call::{CallState, Participant};
    use gelabber_client::Client;

    /// A call in which Jonas sends `key` as his camera.
    fn sending(call: &Call, key: Option<VideoKey>) {
        call.set_state(CallState {
            status: CallStatus::Connected,
            participants: vec![Participant {
                user: uuid::Uuid::from_u128(0x12),
                camera: key,
                ..Participant::default()
            }],
            ..CallState::default()
        });
    }

    #[test]
    fn the_menu_entry_opens_a_titled_viewport() {
        let call = Call::new(Client::new("http://127.0.0.1:9").expect("client"));
        let key = VideoKey(42);
        sending(&call, Some(key));
        let mut harness = Harness::new_ui(move |ui| {
            let ctx = ui.ctx();
            ctx.set_embed_viewports(false);
            show(ctx, &call);
        });
        toggle(&harness.ctx, key, "Jonas — Live");
        harness.step();
        let viewports = &harness.output().viewport_output;
        let output = viewports
            .get(&viewport_id(key))
            .expect("a viewport for the window");
        assert_eq!(
            output.builder.title.as_deref(),
            Some("Jonas — Live – Gelabber")
        );
        assert!(is_open(&harness.ctx, key));
        // The tile's label in another language retitles the open window.
        retitle(&harness.ctx, key, "Jonas — Live (English)");
        harness.step();
        let title_now = harness
            .output()
            .viewport_output
            .get(&viewport_id(key))
            .and_then(|o| o.builder.title.clone());
        assert_eq!(
            title_now.as_deref(),
            Some("Jonas — Live (English) – Gelabber")
        );
        // "Fenster schließen" takes it away again.
        toggle(&harness.ctx, key, "Jonas — Live");
        harness.step();
        assert!(
            !harness
                .output()
                .viewport_output
                .contains_key(&viewport_id(key))
        );
    }

    /// GEL-152: someone else's picture in a window of its own keeps the
    /// screen on while the window draws it. The own camera there is a
    /// preview, and a window still waiting for its picture shows none.
    #[test]
    fn a_window_drawing_a_received_picture_keeps_the_screen_on() {
        use crate::platform::inhibit;
        for (me, picture, kept) in [
            (false, true, true),
            (true, true, false),
            (false, false, false),
        ] {
            let call = Call::new(Client::new("http://127.0.0.1:9").expect("client"));
            let key = VideoKey(42);
            call.set_state(CallState {
                status: CallStatus::Connected,
                participants: vec![Participant {
                    user: uuid::Uuid::from_u128(0x12),
                    me,
                    camera: Some(key),
                    ..Participant::default()
                }],
                ..CallState::default()
            });
            if picture {
                call.show_frame(key, video::tests::solid(64, 36, 128, 128, 128, 1));
            }
            let mut harness = Harness::new_ui(move |ui| {
                let ctx = ui.ctx();
                ctx.set_embed_viewports(false);
                show(ctx, &call);
            });
            toggle(&harness.ctx, key, "Jonas");
            harness.step();
            let watching = inhibit::watching(&harness.ctx);
            assert_eq!(watching.last(), None, "the main window drew no picture");
            // The window's own pass, as eframe runs it.
            let draw = harness
                .output()
                .viewport_output
                .get(&viewport_id(key))
                .and_then(|o| o.viewport_ui_cb.clone())
                .expect("the window's content");
            let input = egui::RawInput {
                viewport_id: viewport_id(key),
                viewports: [(viewport_id(key), egui::ViewportInfo::default())]
                    .into_iter()
                    .collect(),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960.0, 540.0),
                )),
                ..Default::default()
            };
            let mut out = harness.ctx.run_ui(input, |ui| draw(ui));
            out.textures_delta.clear();
            assert_eq!(
                watching.last().is_some(),
                kept,
                "own: {me}, picture: {picture}"
            );
        }
    }

    /// GEL-218: someone else's Live can be zoomed in its window, which has
    /// the keyboard for it; a camera there cannot.
    #[test]
    fn a_live_can_be_zoomed_in_its_window() {
        for (live, camera, zoomable) in [
            (Some(VideoKey(42)), None, true),
            (None, Some(VideoKey(42)), false),
        ] {
            let call = Call::new(Client::new("http://127.0.0.1:9").expect("client"));
            let key = VideoKey(42);
            call.set_state(CallState {
                status: CallStatus::Connected,
                participants: vec![Participant {
                    user: uuid::Uuid::from_u128(0x12),
                    live,
                    camera,
                    watching: true,
                    ..Participant::default()
                }],
                ..CallState::default()
            });
            call.show_frame(key, video::tests::solid(64, 36, 128, 128, 128, 1));
            let shown = call.clone();
            let mut harness = Harness::new_ui(move |ui| {
                ui.ctx().set_embed_viewports(false);
                show(ui.ctx(), &shown);
            });
            crate::fonts::install(&harness.ctx);
            toggle(&harness.ctx, key, "Jonas");
            harness.step();
            let draw = harness
                .output()
                .viewport_output
                .get(&viewport_id(key))
                .and_then(|o| o.viewport_ui_cb.clone())
                .expect("the window's content");
            let press = egui::Event::Key {
                key: egui::Key::Plus,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            // The first pass gives the picture the keyboard.
            for events in [vec![], vec![press]] {
                let input = egui::RawInput {
                    viewport_id: viewport_id(key),
                    viewports: [(viewport_id(key), egui::ViewportInfo::default())]
                        .into_iter()
                        .collect(),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960.0, 540.0),
                    )),
                    focused: true,
                    events,
                    ..Default::default()
                };
                let mut out = harness.ctx.run_ui(input, |ui| draw(ui));
                out.textures_delta.clear();
            }
            let zoom = with(&harness.ctx, |w| w.zoom.get(&key).copied()).unwrap_or_default();
            assert_eq!(zoom.percent(), if zoomable { 125 } else { 100 });
        }
    }

    #[test]
    fn without_windows_the_tile_says_so() {
        let call = Call::new(Client::new("http://127.0.0.1:9").expect("client"));
        let key = VideoKey(7);
        sending(&call, Some(key));
        let mut harness = Harness::new_ui(move |ui| {
            let ctx = ui.ctx();
            ctx.set_embed_viewports(true);
            show(ctx, &call);
        });
        toggle(&harness.ctx, key, "Jonas");
        harness.step();
        assert!(failed(&harness.ctx, key));
        assert!(!is_open(&harness.ctx, key));
        assert_eq!(
            failed_text(),
            "Das Videofenster konnte nicht geöffnet werden."
        );
    }

    /// The camera going off, then the call ending, close the window: it
    /// does not stay black, nor come back with the next call.
    #[test]
    fn a_window_goes_with_its_video() {
        let call = Call::new(Client::new("http://127.0.0.1:9").expect("client"));
        let key = VideoKey(42);
        sending(&call, Some(key));
        let shown = call.clone();
        let mut harness = Harness::new_ui(move |ui| {
            ui.ctx().set_embed_viewports(false);
            show(ui.ctx(), &shown);
        });
        toggle(&harness.ctx, key, "Jonas");
        harness.step();
        assert!(is_open(&harness.ctx, key));
        // A reconnect keeps it.
        call.set_state(CallState {
            status: CallStatus::Reconnecting,
            ..CallState::default()
        });
        harness.step();
        assert!(is_open(&harness.ctx, key));
        sending(&call, None);
        harness.step();
        assert!(!is_open(&harness.ctx, key), "the camera went off");
        sending(&call, Some(key));
        toggle(&harness.ctx, key, "Jonas");
        harness.step();
        assert!(is_open(&harness.ctx, key));
        call.set_state(CallState::default());
        harness.step();
        assert!(!is_open(&harness.ctx, key), "the call ended");
        assert!(
            !harness
                .output()
                .viewport_output
                .contains_key(&viewport_id(key))
        );
    }

    /// "Instanz wechseln" makes a new app on the same context: the windows
    /// let go of the old call, so it and its client can end.
    #[test]
    fn a_new_app_lets_the_old_call_go() {
        let call = Call::new(Client::new("http://127.0.0.1:9").expect("client"));
        let key = VideoKey(42);
        sending(&call, Some(key));
        let shown = call.clone();
        let mut harness = Harness::new_ui(move |ui| {
            ui.ctx().set_embed_viewports(false);
            show(ui.ctx(), &shown);
        });
        toggle(&harness.ctx, key, "Jonas");
        harness.step();
        assert!(with(&harness.ctx, |w| w.call.is_some()));
        let ctx = harness.ctx.clone();
        let _app = crate::app::GelabberApp::with_context(
            &ctx,
            Client::new("http://127.0.0.1:9").expect("client"),
            None,
        );
        assert!(with(&ctx, |w| w.call.is_none() && w.open.is_empty()));
    }

    /// The picture's arrival, not the main window's pass, wakes a window:
    /// [`wake`] runs from the client's repaint hook. Only a window whose
    /// video has a picture it did not draw yet is due.
    #[test]
    fn only_a_new_picture_wakes_a_window() {
        let (a, b, c) = (VideoKey(1), VideoKey(2), VideoKey(3));
        let mut w = Windows::default();
        for key in [a, b, c] {
            w.open.insert(key, String::new());
        }
        w.drawn.insert(a, 5);
        w.drawn.insert(b, 5);
        let serial = |k: VideoKey| match k.0 {
            1 => Some(5),
            2 => Some(6),
            _ => None,
        };
        assert_eq!(due(&w, serial), vec![b], "a drew it, c has none yet");
        // No window open: nothing to wake, and no call kept for it.
        let ctx = egui::Context::default();
        wake(&ctx);
    }
}
