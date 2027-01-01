//! The board itself: what is drawn on it, and the hands on it, pointer,
//! wheel and keys (web/src/whiteboard/Surface.tsx, ui-whiteboard §3).

use std::sync::Arc;

use egui::{
    CursorIcon, Event, Id, Key, Modifiers, PointerButton, Pos2, Rect, Response, Role, Sense,
    Stroke, Ui, UiBuilder, Vec2, pos2, vec2,
};
use gelabber_client::{BOARD_POINTS_MAX, BoardElement, BoardShape, Client};
use gelabber_i18n::whiteboard as texts;

use super::scene::Drawn;
use super::shapes::{self, NOTE_FONT, NOTE_TEXT, NOTE_WIDTH};
use super::view::View;
use super::{Focus, Page, Rights, Shift, Tool, bars, cursors, moved, notes, on_board};
use crate::app::AppCtx;
use crate::screens::chat::row::paint_spinner;
use crate::screens::shell::overlays;
use crate::screens::voice::page::dialog_over;
use crate::theme::Theme;

/// Screen px: between two points of a stroke, around the eraser, and from
/// where a press is a drag.
const POINT_GAP: f32 = 2.0;
const ERASER_REACH: f32 = 8.0;
const DRAG_START: f32 = 4.0;
const DOUBLE_TAP: f64 = 0.5;
/// Seconds until a board that is still coming says so.
const MORE_AFTER: f64 = 0.4;

/// What the pressed pointer does.
pub struct Gesture {
    button: PointerButton,
    does: Does,
}

/// Places are the board's, but `at` of `Pan`, which is the window's.
enum Does {
    Pan {
        at: Pos2,
    },
    Pen {
        points: Vec<[i32; 2]>,
    },
    /// A rectangle or an arrow.
    Shape {
        arrow: bool,
        from: [i32; 2],
        to: [i32; 2],
    },
    Erase {
        at: Pos2,
        gone: Vec<Arc<BoardElement>>,
    },
    MoveNote {
        note: Arc<BoardElement>,
        from: Pos2,
    },
    PlaceNote {
        at: [i32; 2],
    },
}

pub fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    area: Rect,
    rights: &Rights,
    page: &mut Page,
) {
    let client = app.client;
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(area));
    ui.set_clip_rect(area.intersect(ui.clip_rect()));
    page.follow(ui, client);
    let pressed = ui.input(|i| i.pointer.any_pressed()) && ui.rect_contains_pointer(area);
    if pressed || page.fitted.is_none() || page.writing.is_some() || page.at_note.is_some() {
        page.follows = None;
    }
    if page.follows.is_some() && page.follows != page.scene.version() {
        page.show_all(area);
    }
    if page.view.is_some()
        && page
            .fitted
            .is_some_and(|size| size != page.free(area).size())
    {
        page.show_all(area);
    }
    let id = Id::unique("gelabber-whiteboard");
    let board = ui.interact(area, id, Sense::CLICK | Sense::DRAG);
    let label = texts::elements(page.scene.elements.len());
    crate::widgets::announce(&board, Role::Image, &label);

    let tool = page.tool_now(rights.held);
    let space = keys(ui, client, area, rights, page);
    wheel(ui, &board, area, page);
    pointer(
        ui,
        client,
        &board,
        area,
        rights,
        if space { Tool::Move } else { tool },
        space,
        page,
    );
    if board.hovered() {
        ui.ctx().set_cursor_icon(match (&page.gesture, tool) {
            (
                Some(Gesture {
                    does: Does::Pan { .. },
                    ..
                }),
                _,
            ) => CursorIcon::Grabbing,
            (_, Tool::Move) => CursorIcon::Grab,
            _ if space => CursorIcon::Grab,
            (_, Tool::Note) => CursorIcon::Copy,
            _ => CursorIcon::Crosshair,
        });
    }
    // What was done just now shows in this frame.
    page.follow(ui, client);
    draw(ui, theme, area, page);
    if let Some(view) = page.view {
        cursors::show(ui, client, theme, page.server, view, area);
    }
    notes::stops(ui, client, theme, area, rights, page);
    notes::field(ui, client, theme, area, page);
    still_coming(ui, theme, area, page);
    bars::show(ui, client, theme, area, rights, page);
    if page.view.is_none() {
        page.show_all(area);
        ui.ctx().request_repaint();
    }
}

/// A small turning ring while more of the board is on its way. A fast one is
/// whole before it shows.
fn still_coming(ui: &Ui, theme: &Theme, area: Rect, page: &mut Page) {
    if !page.scene.partial {
        page.partial_since = None;
        return;
    }
    let now = ui.input(|i| i.time);
    let wait = *page.partial_since.get_or_insert(now) + MORE_AFTER - now;
    if wait > 0.0 {
        let wait = std::time::Duration::from_secs_f64(wait);
        return ui.ctx().request_repaint_after(wait);
    }
    let rect = Rect::from_min_size(area.min + Vec2::splat(12.0), Vec2::splat(28.0));
    let border = Stroke::new(1.0, theme.c.border);
    let painter = ui.painter();
    painter.circle(rect.center(), 14.0, theme.c.elevated, border);
    paint_spinner(ui, rect.center() - Vec2::splat(5.0), theme.c.muted);
    let id = Id::unique("gelabber-whiteboard-more");
    let ring = ui.interact(rect, id, Sense::hover());
    crate::widgets::announce(&ring, Role::Status, texts::rest());
}

/// All of the board in `area`, without anything to press.
pub fn picture(ui: &Ui, client: &Client, theme: &Theme, area: Rect, page: &mut Page) {
    page.follow(ui, client);
    let view = View::all(page.scene.everything(), area.size());
    let painter = &ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
    for drawn in &page.scene.elements {
        if let Some(shape) = drawn.shape() {
            shapes::paint(painter, theme, view, area, shape, drawn.text.as_ref());
        }
    }
}

impl Page {
    /// The tool in the hand: none that draws on a full board or without the
    /// right to.
    pub(super) fn tool_now(&self, held: bool) -> Tool {
        if held || self.scene.full && self.tool.draws() {
            Tool::Move
        } else {
            self.tool
        }
    }

    /// The board over the bars.
    pub(super) fn free(&self, area: Rect) -> Rect {
        area.with_max_y(area.bottom() - self.covered)
    }

    pub(super) fn show_all(&mut self, area: Rect) {
        let everything = self.scene.everything();
        let room = everything.map_or(area, |_| self.free(area));
        self.view = Some(View::all(everything, room.size()));
        self.fitted = Some(self.free(area).size());
        self.follows = self.scene.version().filter(|_| self.scene.partial);
    }

    pub(super) fn zoom_around(&mut self, scale: f32, area: Rect) {
        if let Some(view) = &mut self.view {
            view.zoom(scale, area, area.center());
            self.fitted = None;
        }
    }

    pub(super) fn new_note_in_middle(&mut self, area: Rect) {
        let Some(view) = self.view else { return };
        let half = vec2(NOTE_WIDTH / 2.0, NOTE_TEXT.y + NOTE_FONT.line_px() / 2.0);
        self.new_note(on_board(view.to_board(area, area.center()) - half));
    }

    /// The topmost own note at `at` of the board.
    fn note_at(&self, rights: &Rights, at: Pos2) -> Option<Arc<BoardElement>> {
        let mut notes = self.scene.elements.iter().rev().filter(|d| d.is_note());
        let note = notes.find(|d| d.bounds.contains(at) && rights.may_change(&d.element))?;
        Some(note.element.clone())
    }

    /// Two presses on a note write in it, one gives it the keyboard.
    fn tap_note(&mut self, note: &BoardElement, now: f64) {
        match self.tapped.take() {
            Some((id, at)) if id == note.id && now - at < DOUBLE_TAP => self.write_note(note),
            _ => {
                self.tapped = Some((note.id, now));
                self.focus = Some(Focus::Note(note.id));
            }
        }
    }

    fn erase_to(&self, client: &Client, rights: &Rights, way: [Pos2; 2]) -> Vec<Arc<BoardElement>> {
        let radius = ERASER_REACH / self.view.map_or(1.0, |view| view.scale);
        let touched = |drawn: &&Drawn| {
            (rights.manages || drawn.element.author_id == rights.me)
                && drawn
                    .shape()
                    .is_some_and(|shape| shapes::touches(shape, drawn.bounds, way, radius))
        };
        let touched = self.scene.elements.iter().filter(touched);
        touched
            .filter_map(|drawn| self.erase(client, drawn.element.id))
            .collect()
    }
}

/// The page's keys. Whether Space is held: the pointer then moves the view.
fn keys(ui: &Ui, client: &Client, area: Rect, rights: &Rights, page: &mut Page) -> bool {
    let ctx = ui.ctx();
    if page.writing.is_some()
        || ctx.text_edit_focused()
        || dialog_over(ctx)
        || overlays::is_open(ctx)
        || crate::widgets::popover::any_open(ctx)
    {
        return false;
    }
    let writes = !rights.held;
    // Redo first: its keys hold those of undo.
    let redo = |i: &mut egui::InputState| {
        i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            || i.consume_key(Modifiers::COMMAND, Key::Y)
    };
    if writes && ui.input_mut(redo) {
        page.redo(client);
    } else if writes && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
        page.undo(client);
    }
    let pressed: Vec<Key> = ui.input(|i| {
        let keys = i.events.iter().filter_map(|event| match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !(modifiers.ctrl || modifiers.command || modifiers.alt) => Some(*key),
            _ => None,
        });
        keys.collect()
    });
    for key in pressed {
        let scale = page.view.map(|view| (view.step(true), view.step(false)));
        match (key, scale) {
            (Key::Plus, Some((up, _))) => page.zoom_around(up, area),
            (Key::Minus, Some((_, down))) => page.zoom_around(down, area),
            _ => {
                if let Some(tool) = bars::tool_for(key).filter(|_| writes) {
                    page.tool = tool;
                }
            }
        }
    }
    // A focused button takes it as its click.
    ui.input(|i| i.key_down(Key::Space))
        && ctx.memory(|m| m.focused()).is_none_or(|focused| {
            let mut notes = page.scene.elements.iter().filter(|d| d.is_note());
            notes.any(|d| notes::stop_id(d.element.id) == focused)
        })
}

fn wheel(ui: &Ui, board: &Response, area: Rect, page: &mut Page) {
    let Some(view) = &mut page.view else { return };
    let Some(at) = ui
        .input(|i| i.pointer.hover_pos())
        .filter(|_| board.contains_pointer())
    else {
        return;
    };
    let (zoom, scroll, fingers) =
        ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta(), i.multi_touch()));
    let at = fingers.as_ref().map_or(at, |fingers| fingers.center_pos);
    if zoom != 1.0 {
        view.zoom(view.scale * zoom, area, at);
        page.fitted = None;
    }
    let by = scroll + fingers.map_or(Vec2::ZERO, |fingers| fingers.translation_delta);
    if by != Vec2::ZERO {
        view.pan(by);
        page.fitted = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn pointer(
    ui: &Ui,
    client: &Client,
    board: &Response,
    area: Rect,
    rights: &Rights,
    tool: Tool,
    space: bool,
    page: &mut Page,
) {
    if ui.input(|i| i.multi_touch().is_some()) {
        return drop_gesture(rights, page);
    }
    let (events, now) = ui.input(|i| (i.events.clone(), i.time));
    for event in events {
        let Some(view) = page.view else { return };
        match event {
            Event::PointerMoved(at) => {
                let to = view.to_board(area, at);
                if board.hovered() || page.gesture.is_some() {
                    page.pointer.move_to(on_board(to));
                }
                follow_pointer(client, rights, view, page, at, to);
            }
            Event::PointerButton {
                pos,
                button: button @ (PointerButton::Primary | PointerButton::Middle),
                pressed: true,
                ..
                // The press beside a note that is being written ends it, no
                // more.
            } if board.hovered() && page.gesture.is_none() && page.writing.is_none() => {
                let pans = space || button == PointerButton::Middle;
                let at = view.to_board(area, pos);
                let does = if pans {
                    Does::Pan { at: pos }
                } else {
                    start(client, rights, tool, page, pos, at)
                };
                page.gesture = Some(Gesture { button, does });
            }
            Event::PointerButton {
                button,
                pressed: false,
                ..
            } => {
                if let Some(gesture) = page.gesture.take_if(|gesture| gesture.button == button) {
                    finish(client, rights, view, page, gesture.does, now);
                }
            }
            _ => {}
        }
    }
    // Let go where this window did not see it.
    if page.gesture.is_some() && !ui.input(|i| i.pointer.any_down()) {
        drop_gesture(rights, page);
    }
    page.pointer.send(ui, client, page.server);
}

fn start(client: &Client, rights: &Rights, tool: Tool, page: &Page, pos: Pos2, at: Pos2) -> Does {
    let place = on_board(at);
    match tool {
        Tool::Move => match page.note_at(rights, at) {
            Some(note) => Does::MoveNote { note, from: at },
            None => Does::Pan { at: pos },
        },
        Tool::Note => Does::PlaceNote { at: place },
        Tool::Pen => Does::Pen {
            points: vec![place],
        },
        Tool::Rect | Tool::Arrow => Does::Shape {
            arrow: tool == Tool::Arrow,
            from: place,
            to: place,
        },
        Tool::Eraser => Does::Erase {
            at,
            gone: page.erase_to(client, rights, [at, at]),
        },
    }
}

fn follow_pointer(
    client: &Client,
    rights: &Rights,
    view: View,
    page: &mut Page,
    pos: Pos2,
    to: Pos2,
) {
    let Some(mut gesture) = page.gesture.take() else {
        return;
    };
    match &mut gesture.does {
        Does::Pan { at } => {
            if let Some(view) = &mut page.view {
                view.pan(pos - *at);
                page.fitted = None;
            }
            *at = pos;
        }
        Does::Pen { points } => {
            let next = on_board(to);
            if points
                .last()
                .is_none_or(|last| apart(*last, next) * view.scale >= POINT_GAP)
            {
                points.push(next);
            }
        }
        Does::Shape { to: end, .. } => *end = on_board(to),
        Does::Erase { at, gone } => {
            gone.extend(page.erase_to(client, rights, [*at, to]));
            *at = to;
        }
        Does::MoveNote { note, from } => {
            let by = to - *from;
            if page.shift.is_some() || by.length() * view.scale >= DRAG_START {
                page.shift = Some(Shift {
                    id: note.id,
                    by,
                    keys: false,
                });
            }
        }
        Does::PlaceNote { .. } => {}
    }
    page.gesture = Some(gesture);
}

fn finish(client: &Client, rights: &Rights, view: View, page: &mut Page, does: Does, now: f64) {
    match does {
        Does::Pan { .. } => {}
        Does::Pen { points } => {
            let (color, size) = (page.color, page.size);
            let parts = split(&points).map(|points| BoardShape::Pen {
                color,
                size,
                points: points.to_vec(),
            });
            page.add(client, parts.collect());
        }
        Does::Shape { arrow, from, to } => {
            if apart(from, to) * view.scale >= DRAG_START {
                page.add(client, vec![page.shape(arrow, from, to)]);
            }
        }
        Does::Erase { gone, .. } => page.erased(rights.me, gone),
        Does::MoveNote { note, .. } => {
            if page.shift.is_some() {
                page.end_shift(client);
            } else {
                page.tap_note(&note, now);
            }
        }
        Does::PlaceNote { at } => match page.note_at(rights, pos2(at[0] as f32, at[1] as f32)) {
            Some(note) => page.tap_note(&note, now),
            None => page.new_note(at),
        },
    }
}

/// Ends what the pointer did without a new element of it.
fn drop_gesture(rights: &Rights, page: &mut Page) {
    match page.gesture.take().map(|gesture| gesture.does) {
        Some(Does::Erase { gone, .. }) => page.erased(rights.me, gone),
        Some(Does::MoveNote { .. }) => page.shift = None,
        _ => {}
    }
}

fn apart(a: [i32; 2], b: [i32; 2]) -> f32 {
    ((a[0] - b[0]) as f32).hypot((a[1] - b[1]) as f32)
}

/// A stroke as the elements it is kept in: each goes on from the last point
/// of the one before.
fn split(points: &[[i32; 2]]) -> impl Iterator<Item = &[[i32; 2]]> {
    let step = BOARD_POINTS_MAX - 1;
    let starts = (0..points.len().max(2) - 1).step_by(step);
    starts.map(move |from| &points[from..points.len().min(from + step + 1)])
}

impl Page {
    fn shape(&self, arrow: bool, from: [i32; 2], to: [i32; 2]) -> BoardShape {
        let (color, size) = (self.color, self.size);
        let ([x, y], [x2, y2]) = (from, to);
        if arrow {
            return BoardShape::Arrow {
                color,
                size,
                x,
                y,
                x2,
                y2,
            };
        }
        BoardShape::Rect {
            color,
            size,
            x: x.min(x2),
            y: y.min(y2),
            w: (x2 - x).abs().max(1),
            h: (y2 - y).abs().max(1),
        }
    }
}

fn draw(ui: &Ui, theme: &Theme, area: Rect, page: &Page) {
    let Some(view) = page.view else { return };
    let painter = ui.painter();
    let paint = |shape: &BoardShape, text| shapes::paint(painter, theme, view, area, shape, text);
    let seen = view.seen(area);
    let written = page.writing.as_ref().and_then(|writing| writing.id);
    for drawn in &page.scene.elements {
        let id = Some(drawn.element.id);
        let elsewhere = id == written || id == page.shift.map(|shift| shift.id);
        if let Some(shape) = drawn.shape().filter(|_| !elsewhere)
            && drawn.bounds.intersects(seen)
        {
            paint(shape, drawn.text.as_ref());
        }
    }
    if let Some(shift) = page.shift
        && let Some(drawn) = page.scene.find(shift.id)
        && let Some(note) = drawn.shape()
    {
        paint(&moved(note, shift.by), drawn.text.as_ref());
    }
    match page.gesture.as_ref().map(|gesture| &gesture.does) {
        Some(Does::Pen { points }) => {
            let stroke = BoardShape::Pen {
                color: page.color,
                size: page.size,
                points: points.clone(),
            };
            paint(&stroke, None);
        }
        Some(Does::Shape { arrow, from, to }) if from != to => {
            paint(&page.shape(*arrow, *from, *to), None);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_stroke_goes_on_from_its_last_point() {
        let points = |n| (0..n).map(|x| [x, 0]).collect::<Vec<_>>();
        let lengths = |n| {
            let points = points(n);
            let parts: Vec<_> = split(&points).collect();
            for pair in parts.array_windows::<2>() {
                assert_eq!(pair[0].last(), pair[1].first());
            }
            parts.iter().map(|p| p.len()).collect::<Vec<_>>()
        };
        assert_eq!(lengths(1), [1]);
        assert_eq!(lengths(1000), [1000]);
        assert_eq!(lengths(1001), [1000, 2]);
        assert_eq!(lengths(2500), [1000, 1000, 502]);
    }
}
