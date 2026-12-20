//! Zoom and pan inside a watched Live (GEL-218; voice/zoom.ts and
//! voice/useLiveZoom.ts): how far the picture in front is zoomed, which
//! part of it shows, and the wheel, drag and keys that change it. All in
//! fractions, of the tile or of the picture, so a zoom stays right when the
//! tile, the window or the Live's size changes.

use std::collections::HashMap;

use egui::{Color32, Context, Event, Id, Key, Pos2, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use gelabber_i18n::voice as texts;

use super::stage::PicId;
use crate::text::{self, Block};
use crate::theme::{Theme, corner};

const MAX: f32 = 4.0;
/// One wheel step or key press: 25 %.
const STEP: f32 = 0.25;
/// An arrow key moves the visible part by this much of the tile.
const PAN_STEP: f32 = 0.1;
/// On a tile narrower than this the label goes under the buttons.
const NARROW: f32 = 480.0;
pub const LABEL_HEIGHT: f32 = 32.0;

const MIDDLE: Vec2 = Vec2::splat(0.5);

/// `center`: the point of the picture in the middle of the tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    scale: f32,
    center: Vec2,
}

impl Default for Zoom {
    fn default() -> Self {
        Self::WHOLE
    }
}

impl Zoom {
    /// The whole picture.
    pub const WHOLE: Self = Self {
        scale: 1.0,
        center: MIDDLE,
    };

    /// In whole percent, as the label shows it.
    pub fn percent(self) -> i32 {
        (self.scale * 100.0).round() as i32
    }

    /// A pinch can end a hair above 100 %: that is the whole picture.
    pub fn zoomed(self) -> bool {
        self.percent() > 100
    }

    /// Pulled back inside the limits and the picture's edges.
    fn within(self, cover: Vec2) -> Self {
        let scale = self.scale.clamp(1.0, MAX);
        let half = visible(scale, cover) / 2.0;
        Self {
            scale,
            center: self.center.clamp(half, Vec2::splat(1.0) - half),
        }
    }

    /// Zooms to `scale` and brings the point of the picture at `from` to
    /// `to`, both places in the tile from 0 to 1.
    fn to(self, scale: f32, from: Vec2, to: Vec2, cover: Vec2) -> Self {
        let was = self.within(cover);
        let scale = scale.clamp(1.0, MAX);
        let center =
            was.center + (from - MIDDLE) / (was.scale * cover) - (to - MIDDLE) / (scale * cover);
        Self { scale, center }.within(cover)
    }

    /// Moves the visible part by a share of the tile.
    fn pan(self, by: Vec2, cover: Vec2) -> Self {
        self.to(self.scale, MIDDLE + by, MIDDLE, cover)
    }

    /// Where the picture goes in `tile` and which part of it shows there,
    /// as [`super::video::placement`] says it. `contained`: the rect of the
    /// whole picture.
    pub fn placement(self, tile: Rect, contained: Rect) -> (Rect, [f32; 4]) {
        if !self.zoomed() {
            return (contained, [0.0, 0.0, 1.0, 1.0]);
        }
        let cover = contained.size() / tile.size();
        let zoom = self.within(cover);
        let part = visible(zoom.scale, cover);
        let min = zoom.center - part / 2.0;
        let drawn = (contained.size() * zoom.scale).min(tile.size());
        (
            Rect::from_center_size(tile.center(), drawn),
            [min.x, min.y, part.x, part.y],
        )
    }

    /// How many times the tile's size the picture is asked for: the core
    /// shrinks it to the tile before it comes here, and a shrunk picture
    /// has nothing to zoom into. In whole steps, so a pinch does not reset
    /// the core's limits every frame.
    pub fn detail(self) -> u32 {
        if self.zoomed() {
            self.scale.ceil() as u32
        } else {
            1
        }
    }
}

/// How much of the picture shows on each axis.
fn visible(scale: f32, cover: Vec2) -> Vec2 {
    (Vec2::splat(1.0) / (scale * cover)).min(Vec2::splat(1.0))
}

/// The scale after the wheel events of a pass with Strg or ⌘, and after a
/// trackpad's pinch.
fn wheel_scale(scale: f32, event: &Event) -> Option<f32> {
    use egui::{MouseWheelSource, MouseWheelUnit};
    match event {
        Event::Zoom(factor) => Some(scale * factor),
        Event::MouseWheel {
            unit,
            delta,
            source,
            modifiers,
            ..
        } if (modifiers.ctrl || modifiers.command || modifiers.mac_cmd) && delta.y != 0.0 => {
            Some(match (unit, source) {
                // A trackpad: as far as the fingers go.
                (MouseWheelUnit::Point, _) => scale * (delta.y / 100.0).exp(),
                // macOS counts a wheel's slow steps as a part of a line.
                (MouseWheelUnit::Line, MouseWheelSource::Wheel) | (MouseWheelUnit::Page, _) => {
                    scale + delta.y.signum() * STEP
                }
                // A fine wheel sends its step in parts.
                (MouseWheelUnit::Line, _) => scale + delta.y.clamp(-1.0, 1.0) * STEP,
            })
        }
        _ => None,
    }
}

/// The zoom after a key on the focused picture; `None` for a key that is
/// not the zoom's, as the arrows while the whole picture shows.
fn key_zoom(zoom: Zoom, key: Key, cover: Vec2) -> Option<Zoom> {
    let scaled = |by| Some(zoom.to(zoom.scale + by, MIDDLE, MIDDLE, cover));
    let moved = |x, y| zoom.zoomed().then(|| zoom.pan(vec2(x, y), cover));
    match key {
        Key::Plus => scaled(STEP),
        Key::Minus => scaled(-STEP),
        Key::Num0 => Some(Zoom::WHOLE),
        Key::ArrowLeft => moved(-PAN_STEP, 0.0),
        Key::ArrowRight => moved(PAN_STEP, 0.0),
        Key::ArrowUp => moved(0.0, -PAN_STEP),
        Key::ArrowDown => moved(0.0, PAN_STEP),
        _ => None,
    }
}

/// The zooms of the stage's pictures in front, with the main window's pass
/// that last showed each.
#[derive(Clone, Default)]
struct Held(HashMap<PicId, (Zoom, u64)>);

fn held_id() -> Id {
    Id::unique("gelabber-live-zoom")
}

/// The zoom of `pic`, in front now (on the stage, in the large view, or
/// both). A picture that was not in front in the last pass starts whole:
/// its Live ended, or another one was there.
pub fn held(ctx: &Context, pic: PicId) -> Zoom {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Held>(held_id()))
        .and_then(|held| held.0.get(&pic).copied())
        .filter(|(_, at)| at + 1 >= pass)
        .map_or(Zoom::WHOLE, |(zoom, _)| zoom)
}

/// `pic` is in front in this pass, at `zoom`.
pub fn hold(ctx: &Context, pic: PicId, zoom: Zoom) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let held = &mut d.get_temp_mut_or_default::<Held>(held_id()).0;
        held.retain(|_, (_, at)| *at + 1 >= pass);
        held.insert(pic, (zoom, pass));
    });
}

/// Per window: each has a focus of its own.
fn picture_id(ctx: &Context) -> Id {
    Id::unique(("gelabber-live-zoom-picture", ctx.viewport_id()))
}

/// Nothing has the keyboard, or a Live that was pressed or reached with
/// Tab, which takes its zoom's keys itself ([`interact`]): push-to-talk,
/// K, C, M, Leertaste and typing a message stay as they are without it.
pub fn keyboard_free(ctx: &Context) -> bool {
    // Asked before `data`: the context's lock is not reentrant.
    let id = picture_id(ctx);
    let picture = ctx.data(|d| d.get_temp::<Id>(id));
    ctx.memory(|m| m.focused())
        .is_none_or(|focused| Some(focused) == picture)
}

/// Whether the picture `id`, which fills its window, takes the keyboard:
/// nothing has it, or the same Live's tile under it. Asked before the
/// picture is laid out, as Tab lets go of the focus there.
pub fn takes_keyboard(ctx: &Context, id: Id) -> bool {
    keyboard_free(ctx) && ctx.memory(|m| m.focused()) != Some(id)
}

/// What a picture that can be zoomed reacts to: drags once there is
/// something to move.
pub fn sense(zoom: Zoom) -> Sense {
    if zoom.zoomed() {
        Sense::click_and_drag()
    } else {
        Sense::click()
    }
}

/// The zoom after this pass's wheel, drag and keys on the picture of
/// `response`, whose whole is drawn in `contained`, inside the response's
/// rect. Also names the picture.
pub fn interact(ui: &Ui, response: &Response, contained: Rect, zoom: Zoom, label: &str) -> Zoom {
    let tile = response.rect;
    let cover = contained.size() / tile.size();
    if !(cover.x > 0.0 && cover.y > 0.0) || !cover.is_finite() {
        return zoom;
    }
    let mut zoom = zoom.within(cover);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, label));
    let id = picture_id(ui.ctx());
    ui.ctx().data_mut(|d| d.insert_temp(id, response.id));

    // Not over a button or one of Kino's small pictures on top of it.
    if response.hovered()
        && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
    {
        let at = (pointer - tile.min) / tile.size();
        zoom = ui.input(|i| {
            i.events.iter().fold(zoom, |zoom, event| {
                wheel_scale(zoom.scale, event).map_or(zoom, |scale| zoom.to(scale, at, at, cover))
            })
        });
    }
    if response.dragged_by(egui::PointerButton::Primary) {
        zoom = zoom.pan(-response.drag_delta() / tile.size(), cover);
    }
    if response.clicked() || response.drag_started() {
        response.request_focus();
    }
    if response.has_focus() {
        // The arrows move the picture, not egui's focus.
        let arrows = egui::EventFilter {
            horizontal_arrows: zoom.zoomed(),
            vertical_arrows: zoom.zoomed(),
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
        // Taken, so that a "+" does not open the chat's message field.
        ui.input_mut(|i| {
            i.events.retain(|event| {
                let Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    ..
                } = event
                else {
                    return true;
                };
                if m.ctrl || m.command || m.mac_cmd || m.alt {
                    return true;
                }
                match key_zoom(zoom, *key, cover) {
                    Some(next) => {
                        zoom = next;
                        false
                    }
                    None => true,
                }
            });
        });
    }
    zoom
}

/// The ring of a picture reached with Tab, drawn over it and inside, as
/// the picture can reach the window's edges.
pub fn focus_ring(ui: &Ui, response: &Response, radius: f32) {
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        crate::widgets::focus_ring_edge(ui.painter(), response.rect, radius, &theme);
    }
}

/// Over the hovered picture, a hand that takes hold of it.
pub fn cursor(ui: &Ui, response: &Response, zoom: Zoom) {
    if response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if zoom.zoomed() && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }
}

/// Where the label goes on a stage tile with its buttons at the top right.
pub fn label_place(tile: Rect) -> Pos2 {
    let top = if tile.width() < NARROW { 50.0 } else { 10.0 };
    tile.min + vec2(10.0, top)
}

/// "200 %" and "Ganze Ansicht" at `at`, while the picture of `response` is
/// zoomed; a press there shows the whole picture.
pub fn label(ui: &Ui, response: &Response, at: Pos2, zoom: &mut Zoom) {
    if !zoom.zoomed() {
        return;
    }
    let theme = Theme::of(ui.ctx());
    let white = Color32::WHITE;
    let percent = texts::percent(&zoom.percent().to_string());
    let percent_s = Block::single(ui, &percent, text::UI, white);
    let reset_s = Block::single(ui, texts::tile_zoom_reset(), text::UI.weight(600.0), white);
    let (w, reset_w) = (percent_s.width(), reset_s.width() + 16.0);
    let chip = Rect::from_min_size(at, vec2(10.0 + w + 2.0 + reset_w + 2.0, LABEL_HEIGHT));
    let reset = Rect::from_min_max(pos2(chip.right() - 2.0 - reset_w, chip.top()), chip.max)
        .shrink2(vec2(0.0, 2.0))
        .with_max_x(chip.right() - 2.0);
    let painter = ui.painter();
    // Not the picture's: no drag starts here.
    ui.interact(chip, response.id.with("zoom-label"), Sense::CLICK)
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &percent));
    let button = ui.interact(reset, response.id.with("zoom-reset"), Sense::click());
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, texts::tile_zoom_reset())
    });
    painter.rect_filled(chip, corner(theme.radius.sm), super::look::pill(0.82));
    if button.hovered() {
        painter.rect_filled(
            reset,
            corner(theme.radius.xs),
            Color32::from_white_alpha(46),
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mid = chip.center().y;
    crate::screens::shell::common::paint_mid(painter, &percent_s, chip.left() + 10.0, mid);
    crate::screens::shell::common::paint_mid(painter, &reset_s, reset.left() + 8.0, mid);
    crate::screens::shell::common::focus_visible(ui, &button, reset, theme.radius.xs);
    if button.clicked() {
        *zoom = Zoom::WHOLE;
        // The button goes with the zoom; the picture keeps the keys.
        response.request_focus();
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Vec2 = Vec2::splat(1.0);

    fn tile() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), vec2(400.0, 400.0))
    }

    /// A 2:1 picture in the square tile: bars above and below.
    fn letterboxed() -> Rect {
        Rect::from_center_size(tile().center(), vec2(400.0, 200.0))
    }

    fn zoomed(scale: f32, x: f32, y: f32) -> Zoom {
        Zoom {
            scale,
            center: vec2(x, y),
        }
    }

    #[test]
    fn the_whole_picture_is_drawn_as_without_a_zoom() {
        for zoom in [Zoom::WHOLE, zoomed(1.004, 0.5, 0.5)] {
            assert_eq!(
                zoom.placement(tile(), letterboxed()),
                (letterboxed(), [0.0, 0.0, 1.0, 1.0])
            );
            assert_eq!(zoom.detail(), 1);
        }
    }

    #[test]
    fn a_zoom_draws_a_part_of_the_picture() {
        // The picture fills the tile: a quarter of it, top right.
        let (rect, part) = zoomed(2.0, 0.75, 0.25).placement(tile(), tile());
        assert_eq!((rect, part), (tile(), [0.5, 0.0, 0.5, 0.5]));
        // Letterboxed, the drawn part grows over the bars first.
        let (rect, part) = zoomed(1.5, 0.5, 0.5).placement(tile(), letterboxed());
        assert_eq!(
            rect,
            Rect::from_center_size(tile().center(), vec2(400.0, 300.0))
        );
        assert!((part[0] - 1.0 / 6.0).abs() < 1e-5 && (part[2] - 2.0 / 3.0).abs() < 1e-5);
        assert_eq!((part[1], part[3]), (0.0, 1.0));
        // ... then is cut there too.
        let (rect, part) = zoomed(4.0, 0.5, 0.5).placement(tile(), letterboxed());
        assert_eq!((rect, part), (tile(), [0.375, 0.25, 0.25, 0.5]));
    }

    #[test]
    fn the_point_under_the_pointer_stays() {
        let at = vec2(0.7, 0.4);
        let zoom = Zoom::WHOLE.to(2.0, at, at, FULL);
        let there = zoom.center + (at - MIDDLE) / zoom.scale;
        assert!((there - at).length() < 1e-5, "{there:?}");
        assert_eq!(Zoom::WHOLE.to(9.0, at, at, FULL).scale, 4.0);
        assert_eq!(zoom.to(0.3, at, at, FULL), Zoom::WHOLE);
    }

    #[test]
    fn the_visible_part_stops_at_the_edges() {
        let far = zoomed(2.0, 0.5, 0.5).pan(vec2(9.0, -9.0), FULL);
        assert_eq!(far.center, vec2(0.75, 0.25));
        // A side that is letterboxed still has nothing to move.
        let cover = vec2(1.0, 0.5);
        let down = zoomed(1.5, 0.5, 0.5).pan(vec2(0.0, 1.0), cover);
        assert_eq!(down.center, MIDDLE);
    }

    #[test]
    fn a_wheel_step_is_25_percent_and_a_pinch_as_far_as_it_goes() {
        use egui::{Modifiers, MouseWheelSource, MouseWheelUnit};
        let wheel = |unit, y, source, modifiers| Event::MouseWheel {
            unit,
            delta: vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source,
            modifiers,
        };
        let line = |y| {
            wheel(
                MouseWheelUnit::Line,
                y,
                MouseWheelSource::Unknown,
                Modifiers::CTRL,
            )
        };
        assert_eq!(wheel_scale(1.0, &line(1.0)), Some(1.25));
        assert_eq!(wheel_scale(2.0, &line(-1.0)), Some(1.75));
        assert_eq!(wheel_scale(1.0, &line(0.5)), Some(1.125));
        let mac = wheel(
            MouseWheelUnit::Line,
            0.1,
            MouseWheelSource::Wheel,
            Modifiers::MAC_CMD,
        );
        assert_eq!(wheel_scale(1.0, &mac), Some(1.25));
        assert_eq!(wheel_scale(1.5, &Event::Zoom(1.2)), Some(1.5 * 1.2));
        let plain = wheel(
            MouseWheelUnit::Line,
            1.0,
            MouseWheelSource::Unknown,
            Modifiers::NONE,
        );
        assert_eq!(wheel_scale(1.0, &plain), None);
    }
}
