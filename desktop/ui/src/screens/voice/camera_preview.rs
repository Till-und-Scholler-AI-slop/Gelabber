//! The own camera before anyone else sees it (GEL-170;
//! web/src/voice/CameraPreview.tsx): the question the camera button asks,
//! and the picture both it and Settings → Video show. The capture is the
//! call's ([`gelabber_call::Call::preview_camera`]); it runs while one of
//! the two is drawn.

use egui::{Id, Rect, Sense, Ui, pos2, vec2};
use gelabber_call::{Call, CallState, CameraPreview, VideoKey};
use gelabber_i18n::{common, voice as texts};

use super::session;
use super::video::{self, Fit};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::{controls, prefs};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::{Button, Checkbox, Modal, modal};

#[derive(Clone, Copy, Default)]
struct Open {
    asking: bool,
    /// "Nicht mehr fragen", which counts once the camera is turned on.
    dont_ask: bool,
    /// The frame the settings last drew the picture in.
    in_settings: Option<u64>,
    /// Where the question's picture was when it turned the camera on, and
    /// when that was.
    left: Option<(Rect, f64)>,
}

/// How long the camera's own picture may take after the question's.
const HANDS_OVER: f64 = 2.0;

/// Where the question's picture was, for the camera that was just turned on
/// there: it glides from it to its place on the stage.
pub(super) fn left(ctx: &egui::Context) -> Option<Rect> {
    let now = ctx.input(|i| i.time);
    let (rect, at) = with(ctx, |o| o.left)?;
    (now - at < HANDS_OVER).then_some(rect)
}

fn with<R>(ctx: &egui::Context, f: impl FnOnce(&mut Open) -> R) -> R {
    let id = Id::unique("gelabber-camera-preview");
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Open>(id)))
}

/// The camera button: off at once, on after the question where the person
/// wants it (`pressCamera`).
pub fn press(ctx: &egui::Context, call: &Call) {
    if call.with_state(|s| s.camera) {
        call.set_camera(false);
    } else if prefs::get(ctx).camera_preview {
        with(ctx, |o| (o.asking, o.dont_ask) = (true, false));
    } else {
        call.set_camera(true);
    }
}

/// The question is open.
pub fn asking(ctx: &egui::Context) -> bool {
    with(ctx, |o| o.asking)
}

/// Once per frame, after the page: the question, and the capture on or off
/// as something shows it. A window in the tray shows nothing.
pub fn show(ctx: &egui::Context, app: &mut AppCtx, in_tray: bool) {
    let frame = ctx.cumulative_frame_nr();
    let state = app.call.state();
    let may_ask =
        session::joined(&state).is_some() && state.rights.camera && !state.camera && !in_tray;
    let (asking, in_settings) = with(ctx, |o| {
        o.asking &= may_ask;
        let drawn = |at: u64| frame.saturating_sub(at) <= 1;
        (o.asking, o.in_settings.is_some_and(drawn))
    });
    // On air, the settings show the call's own picture.
    let wanted = asking || (in_settings && !state.camera && !in_tray);
    app.call.preview_camera(wanted);
    if asking {
        question(ctx, app);
    }
}

/// The row in Settings → Video: the picture while a camera is there to
/// show. The caller asks [`available`] first.
pub fn in_settings(ui: &mut Ui, app: &AppCtx) {
    let frame = ui.ctx().cumulative_frame_nr();
    with(ui.ctx(), |o| o.in_settings = Some(frame));
    let (failed, _) = picture(ui, app, f32::INFINITY);
    ui.add_space(8.0);
    if failed {
        let retry = Button::new(common::try_again()).small();
        if ui.add(retry).clicked() {
            app.call.retry_camera_preview();
        }
    } else {
        let width = ui.available_width();
        let muted = Theme::of(ui.ctx()).c.muted;
        let only_me = gelabber_i18n::settings::media_camera_preview_hint();
        let id = "gelabber-camera-preview-note";
        controls::read_paragraph(
            ui,
            id,
            egui::Role::Label,
            only_me,
            controls::HINT,
            muted,
            width,
        );
    }
}

/// Whether Settings → Video has a camera to show.
pub fn available(state: &CallState) -> bool {
    state.camera || !state.devices.cameras.is_empty()
}

/// The picture as the own tile shows it, mirrored and whole, or why there
/// is none yet, at most `max_height` high; whether the camera did not open,
/// and where the picture is.
fn picture(ui: &mut Ui, app: &AppCtx, max_height: f32) -> (bool, Rect) {
    let theme = Theme::of(ui.ctx());
    let row = ui.available_width();
    let height = (row * 9.0 / 16.0).min(max_height).round();
    let width = (height * 16.0 / 9.0).round().min(row);
    let (whole, response) = ui.allocate_exact_size(vec2(row, height), Sense::hover());
    let rect = Rect::from_center_size(whole.center(), vec2(width, height));
    let radius = theme.radius.sm;
    ui.painter()
        .rect_filled(rect, corner(radius), theme.c.surface);
    let on_air = app
        .call
        .with_state(|s| s.camera)
        .then(|| app.client.with_state(|s| s.me().map(|me| me.id)))
        .flatten();
    let preview = app.call.camera_preview();
    let key = on_air.map_or(VideoKey::CAMERA_PREVIEW, VideoKey::camera);
    let frame = app
        .call
        .frame(key)
        .filter(|_| on_air.is_some() || preview == CameraPreview::Live);
    video::request_fit(ui, app.call, key, rect, frame.as_deref(), Fit::Contain, 30);
    if let Some(frame) = frame {
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Image, true, texts::camera_preview_picture())
        });
        let id = Id::unique("gelabber-camera-preview-picture");
        video::paint(ui, id, rect, frame, Fit::Contain, true, radius);
        return (false, rect);
    }
    let CameraPreview::Failed(words) = &preview else {
        let mark = Rect::from_center_size(rect.center(), egui::Vec2::splat(icons::LG));
        icons::paint(
            ui.painter(),
            Icon::Camera,
            mark.min,
            icons::LG,
            theme.c.subtle,
        );
        crate::widgets::announce(
            &response,
            egui::Role::Status,
            texts::camera_preview_starting(),
        );
        return (false, rect);
    };
    let block = Block::wrapped(ui, words, text::META, theme.c.muted, width - 32.0);
    let at = rect.center() - block.size() / 2.0;
    block.paint(ui.painter(), at);
    let line = ui.interact(
        Rect::from_min_size(at, block.size()),
        Id::unique("gelabber-camera-preview-status"),
        Sense::hover(),
    );
    crate::widgets::announce(&line, egui::Role::Alert, words);
    (true, rect)
}

/// The box and its words, which tick it too.
fn dont_ask_again(ui: &mut Ui, on: &mut bool) {
    let label = texts::camera_preview_dont_ask();
    let color = Theme::of(ui.ctx()).c.text;
    let words = Block::single(ui, label, text::UI, color);
    let (row, _) = ui.allocate_exact_size(vec2(28.0 + words.width(), 20.0), Sense::hover());
    let check = Rect::from_min_size(row.min, vec2(20.0, 20.0));
    ui.put(check, Checkbox::new(on).label(label));
    let at = pos2(row.left() + 28.0, row.center().y - words.height() / 2.0);
    words.paint(ui.painter(), at);
    let hit = ui.interact(
        row.with_min_x(check.right()),
        Id::unique("gelabber-camera-preview-dont-ask"),
        Sense::click(),
    );
    if hit
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *on = !*on;
    }
}

/// What stands around the question's picture in the lowest window: the
/// dialog's title, edges and buttons, the hint and "Nicht mehr fragen".
const AROUND: f32 = 236.0;
/// The picture is never lower than this; the question scrolls then.
const LEAST: f32 = 96.0;

/// "Kamera einschalten" / "Abbrechen", and after a failure another try.
fn question(ctx: &egui::Context, app: &mut AppCtx) {
    let mut dont_ask = with(ctx, |o| o.dont_ask);
    let preview = app.call.camera_preview();
    let failed = matches!(preview, CameraPreview::Failed(_));
    // The picture gets what the words and the buttons leave of the window.
    let room = ctx.content_rect().height() - AROUND;
    let output = Modal::new("camera-preview", texts::camera_preview_title()).show(
        ctx,
        |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let width = ui.available_width();
            let (_, at) = picture(ui, app, room.max(LEAST));
            if failed && app.call.background_problem().is_some() {
                ui.add_space(12.0);
                let off = Button::new(texts::camera_preview_no_background()).small();
                if ui.add(off).clicked() {
                    prefs::update(ctx, |p| p.camera_background = "off".into());
                }
            }
            ui.add_space(space::S3);
            let muted = Theme::of(ui.ctx()).c.muted;
            let hint = texts::camera_preview_hint();
            let id = "gelabber-camera-preview-hint";
            controls::read_paragraph(ui, id, egui::Role::Label, hint, text::BODY, muted, width);
            ui.add_space(space::S3);
            dont_ask_again(ui, &mut dont_ask);
            let label = if failed {
                common::try_again()
            } else {
                texts::controls_camera_on()
            };
            let main = Button::new(label)
                .primary()
                .disabled(!failed && preview != CameraPreview::Live);
            let pressed = modal::buttons(ui, main, None);
            (pressed.main.clicked(), pressed.cancel.clicked(), at)
        },
        None,
    );
    let (confirm, cancel, at) = output.inner;
    let mut asking = !(cancel || output.close_requested);
    if confirm && failed {
        app.call.retry_camera_preview();
    } else if confirm {
        asking = false;
        if dont_ask {
            prefs::update(ctx, |p| p.camera_preview = false);
        }
        let now = ctx.input(|i| i.time);
        with(ctx, |o| o.left = Some((at, now)));
        app.call.set_camera(true);
    }
    with(ctx, |o| (o.asking, o.dont_ask) = (asking, dont_ask));
}
