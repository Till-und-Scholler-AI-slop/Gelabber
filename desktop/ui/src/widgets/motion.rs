//! Everything that moves, with its reversal, its repaints and "Bewegung
//! reduzieren" inside: under reduced motion the first frame is the end.
//!
//! - [`moved_rect`]: something that takes another place glides there.
//! - [`presence`]: something that comes and goes, as a value from 0 to 1.
//! - [`toggled`]: something that is one thing or the other.
//! - [`list_shift`]: the height of something in a list, so that what lies
//!   under it glides along.
//! - [`steps`]: contents that take each other's place.
//! - [`pictured`], [`left_over`]: something that leaves after what it was
//!   drawn from is gone.
//! - [`held`]: a state that flickers (speaking) without the flicker.
//! - [`keep_moving`]: an endless movement, at 30 pictures a second.
//! - [`shown`]: an egui layer of its own (menu, dialog, tooltip) that fades
//!   out after the frame it was drawn in for the last time.
//!
//! Durations are those of [`crate::theme::motion`], never numbers.

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::{ClippedShape, Shape, shape_transform};
use egui::layers::ShapeIdx;
use egui::{
    Color32, Context, Id, LayerId, Plugin, Pos2, Rect, Ui, Vec2, ViewportIdMap, emath::TSTransform,
};

use crate::theme::{Theme, motion};

/// `1 - (1 - t)³`: what comes in or moves starts fast.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// `t²`: what leaves.
pub fn ease_in(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t
}

/// The moment a frame is shown: half a frame on, so the first one of a
/// movement has already left its start.
pub fn now(ctx: &Context) -> f64 {
    ctx.input(|i| i.time + f64::from(i.predicted_dt) * 0.5)
}

/// A value on its way. Turned round, it goes on from where it is.
#[derive(Clone, Copy, Debug)]
struct Way {
    from: f32,
    to: f32,
    since: f64,
    seconds: f32,
}

impl Way {
    fn resting(at: f32) -> Self {
        Self {
            from: at,
            to: at,
            since: 0.0,
            seconds: 0.0,
        }
    }

    fn progress(&self, now: f64) -> f32 {
        if self.seconds <= 0.0 {
            return 1.0;
        }
        (((now - self.since) as f32) / self.seconds).clamp(0.0, 1.0)
    }

    fn at(&self, now: f64) -> f32 {
        let t = self.progress(now);
        if t >= 1.0 {
            return self.to;
        }
        let t = if self.to < self.from {
            ease_in(t)
        } else {
            ease_out(t)
        };
        self.from + (self.to - self.from) * t
    }

    fn done(&self, now: f64) -> bool {
        self.progress(now) >= 1.0
    }

    /// Heads for `to`, which takes `seconds` for the whole way of `span`
    /// and less for a part of it; a span of 0 takes them for any way.
    fn turn(&mut self, ctx: &Context, to: f32, seconds: f32, span: f32) {
        if self.to == to {
            return;
        }
        let from = self.at(now(ctx));
        let share = if span > 0.0 {
            ((to - from).abs() / span).min(1.0)
        } else {
            1.0
        };
        *self = Self {
            from,
            to,
            since: ctx.input(|i| i.time),
            seconds: motion::time(ctx, seconds) * share,
        };
    }
}

/// A [`Way`] kept for an id, with the frame it was last asked for in.
#[derive(Clone, Copy)]
struct Kept {
    way: Way,
    /// The frame it was first asked for in: until its end every change is
    /// still the layout finding its place, not a movement.
    born: u64,
    frame: u64,
}

/// The way of `id`, unless the last frame did not ask for it.
fn kept(ctx: &Context, id: Id) -> Option<Kept> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<Kept>(id))
        .filter(|k| k.frame + 1 >= frame)
}

/// Keeps `way` for the next frame; returns where it is in this one.
fn keep(ctx: &Context, id: Id, way: Way, born: u64) -> f32 {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(id, Kept { way, born, frame }));
    let now = now(ctx);
    if !way.done(now) {
        ctx.request_repaint();
    }
    way.at(now)
}

/// 0 or 1 and what lies between, from 0 for something new.
fn share(ctx: &Context, id: Id, on: bool, seconds_in: f32, seconds_out: f32) -> f32 {
    let (mut way, born) = kept(ctx, id)
        .map_or((Way::resting(0.0), ctx.cumulative_frame_nr()), |k| {
            (k.way, k.born)
        });
    if on {
        way.turn(ctx, 1.0, seconds_in, 1.0);
    } else {
        way.turn(ctx, 0.0, seconds_out, 1.0);
    }
    keep(ctx, id, way, born)
}

/// How much of something is there, 0 to 1: it comes in
/// [`motion::SMALL`] and goes in [`motion::SMALL_EXIT`]. Ask every frame,
/// also while closed, and draw it while the value is over 0 — taking clicks
/// only while `open`. A turn half-way goes on from there.
pub fn presence(ctx: &Context, id: impl std::hash::Hash + std::fmt::Debug, open: bool) -> f32 {
    presence_in(ctx, id, open, motion::SMALL, motion::SMALL_EXIT)
}

/// [`presence`] in times of its own: a panel, the stage.
pub fn presence_in(
    ctx: &Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    open: bool,
    seconds_in: f32,
    seconds_out: f32,
) -> f32 {
    let id = Id::unique(("gelabber-presence", id));
    share(ctx, id, open, seconds_in, seconds_out)
}

/// The height to give something in a list whose own height is `height`: a
/// change glides, and with it what lies underneath. Clip the content to it.
/// 0 for a row that is not there yet or no longer. The first height it is
/// asked for stands at once: a page that opens does not unfold.
pub fn list_shift(ctx: &Context, id: impl std::hash::Hash + std::fmt::Debug, height: f32) -> f32 {
    list_shift_in(ctx, id, height, motion::SMALL)
}

/// [`list_shift`] in a time of its own: a strip at the window's edge.
pub fn list_shift_in(
    ctx: &Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    height: f32,
    seconds: f32,
) -> f32 {
    let id = Id::unique(("gelabber-list-shift", id));
    settle(ctx, id, height, seconds)
}

/// 0 or 1 for something that is one thing or the other (a microphone, open
/// or closed), gliding between them. What it is at first stands at once.
pub fn toggled(ctx: &Context, id: impl std::hash::Hash + std::fmt::Debug, on: bool) -> f32 {
    toggled_in(ctx, id, on, motion::FEEDBACK)
}

/// [`toggled`] in a time of its own.
pub fn toggled_in(
    ctx: &Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    on: bool,
    seconds: f32,
) -> f32 {
    let id = Id::unique(("gelabber-toggled", id));
    settle(ctx, id, if on { 1.0 } else { 0.0 }, seconds)
}

/// `value`, gliding there from the last one.
pub(super) fn settle(ctx: &Context, id: Id, value: f32, seconds: f32) -> f32 {
    let frame = ctx.cumulative_frame_nr();
    let (way, born) = match kept(ctx, id) {
        Some(k) if k.born != frame => {
            let mut way = k.way;
            way.turn(ctx, value, seconds, 0.0);
            (way, k.born)
        }
        _ => (Way::resting(value), frame),
    };
    keep(ctx, id, way, born)
}

#[derive(Clone, Copy)]
struct Moved {
    from: Rect,
    to: Rect,
    since: f64,
    seconds: f32,
    window: Vec2,
    born: u64,
    frame: u64,
}

impl Moved {
    fn at(&self, now: f64) -> (Rect, bool) {
        let t = if self.seconds <= 0.0 {
            1.0
        } else {
            (((now - self.since) as f32) / self.seconds).clamp(0.0, 1.0)
        };
        if t >= 1.0 {
            return (self.to, true);
        }
        let t = ease_out(t);
        let between = |a: Pos2, b: Pos2| a + (b - a) * t;
        (
            Rect::from_min_max(
                between(self.from.min, self.to.min),
                between(self.from.max, self.to.max),
            ),
            false,
        )
    }
}

/// Where to draw something whose place is `target`: it glides there from
/// where it was drawn last, in `seconds`, and turns round from any point on
/// the way. New to the page, or the window took another size: at its place
/// at once. With 0 seconds it follows `target` (a drag), and the next call
/// with a duration glides from there. In a list that scrolls, hand in the
/// place without the scrolling and add it afterwards.
pub fn moved_rect(
    ctx: &Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    target: Rect,
    seconds: f32,
) -> Rect {
    let id = Id::unique(("gelabber-moved-rect", id));
    let frame = ctx.cumulative_frame_nr();
    let window = ctx.content_rect().size();
    let at = now(ctx);
    let before = ctx
        .data(|d| d.get_temp::<Moved>(id))
        .filter(|m| m.frame + 1 >= frame);
    let seconds = motion::time(ctx, seconds);
    let mut moved = match before {
        Some(m) if m.born != frame && m.window == window && seconds > 0.0 => {
            if m.to == target {
                m
            } else {
                Moved {
                    from: m.at(at).0,
                    to: target,
                    since: ctx.input(|i| i.time),
                    seconds,
                    ..m
                }
            }
        }
        _ => Moved {
            from: target,
            to: target,
            since: 0.0,
            seconds: 0.0,
            window,
            born: before.map_or(frame, |m| m.born),
            frame,
        },
    };
    moved.frame = frame;
    ctx.data_mut(|d| d.insert_temp(id, moved));
    let (rect, done) = moved.at(at);
    if !done {
        ctx.request_repaint();
    }
    rect
}

/// A content that is leaving: its picture, and since when and which way.
#[derive(Clone)]
struct Steps {
    step: usize,
    back: bool,
    way: Way,
    /// What the shown step drew last.
    picture: Arc<Vec<ClippedShape>>,
    /// The step before it, while it leaves.
    ghost: Arc<Vec<ClippedShape>>,
    frame: u64,
}

/// Draws `content`, one of several steps in the same place. When `step`
/// changes, the one before fades out as the new one fades in, 8 points
/// apart: onwards from the right, back from the left. With `None` it only
/// draws.
pub fn steps<R>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    step: Option<usize>,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let Some(step) = step else {
        return content(ui);
    };
    let ctx = ui.ctx().clone();
    let id = Id::unique(("gelabber-steps", id));
    let (frame, at, layer) = (ctx.cumulative_frame_nr(), now(&ctx), ui.layer_id());
    let mut state = ctx
        .data(|d| d.get_temp::<Steps>(id))
        .filter(|s| s.frame + 1 >= frame)
        .unwrap_or_else(|| Steps {
            step,
            back: false,
            way: Way::resting(1.0),
            picture: Arc::default(),
            ghost: Arc::default(),
            frame,
        });
    if state.step != step {
        state.back = step < state.step;
        state.step = step;
        state.ghost = std::mem::take(&mut state.picture);
        state.way = Way::resting(0.0);
        state.way.turn(&ctx, 1.0, motion::FEEDBACK, 1.0);
    }
    let share = state.way.at(at);
    let moving = share < 1.0;
    let side = if state.back { -8.0 } else { 8.0 };
    let shift = |x: f32| TSTransform::from_translation(Vec2::new(x, 0.0));
    if moving {
        ctx.graphics_mut(|g| {
            let list = g.entry(layer);
            let start = list.next_idx();
            for shape in state.ghost.iter() {
                let clip = shape.clip_rect.intersect(ui.clip_rect());
                list.add(clip, faded(shape.shape.clone(), 1.0 - share));
            }
            let end = list.next_idx();
            list.transform_after_rounding_range(start, end, shift(-side * share));
        });
        ctx.request_repaint();
    } else {
        state.ghost = Arc::default();
    }
    ctx.data_mut(|d| d.remove::<Range<ShapeIdx>>(stands_id()));
    let start = ctx.graphics_mut(|g| g.entry(layer).next_idx());
    let out = ui
        .scope(|ui| {
            if moving {
                ui.multiply_opacity(share);
            }
            content(ui)
        })
        .inner;
    let still = ctx.data(|d| d.get_temp::<Range<ShapeIdx>>(stands_id()));
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let end = list.next_idx();
        let still = still.unwrap_or(end..end);
        // At full strength, for when it leaves.
        if !moving {
            let drawn = list.all_entries().enumerate().skip(start.0);
            let leaves = drawn.filter(|(i, _)| !(still.start.0..still.end.0).contains(i));
            state.picture = Arc::new(leaves.map(|(_, shape)| shape.clone()).collect());
        } else {
            let transform = shift(side * (1.0 - share));
            list.transform_after_rounding_range(start, still.start, transform);
            list.transform_after_rounding_range(still.end, end, transform);
        }
    });
    state.frame = frame;
    ctx.data_mut(|d| d.insert_temp(id, state));
    out
}

/// What was drawn last for an id, and the place it was drawn at.
#[derive(Clone)]
struct Picture {
    at: Pos2,
    shapes: Arc<Vec<ClippedShape>>,
}

fn picture_id(id: impl std::hash::Hash + std::fmt::Debug) -> Id {
    Id::unique(("gelabber-picture", id))
}

/// Draws `content` and keeps its picture, for [`left_over`] to show once
/// there is nothing left to draw it from: a call that ended, a notice that
/// was closed. `at` is where it is drawn now.
pub fn pictured<R>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    at: Pos2,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let start = ctx.graphics_mut(|g| g.entry(layer).next_idx());
    let out = content(ui);
    let shapes = ctx.graphics_mut(|g| {
        let drawn = g.entry(layer).all_entries().skip(start.0);
        Arc::new(drawn.cloned().collect())
    });
    ctx.data_mut(|d| d.insert_temp(picture_id(id), Picture { at, shapes }));
    out
}

/// The last picture of `id`, moved to `at` and at `share` of its strength;
/// it takes no clicks. With a share of 0 it is forgotten.
pub fn left_over(ui: &Ui, id: impl std::hash::Hash + std::fmt::Debug, at: Pos2, share: f32) {
    let id = picture_id(id);
    let Some(picture) = ui.data(|d| d.get_temp::<Picture>(id)) else {
        return;
    };
    if share <= 0.0 {
        ui.data_mut(|d| d.remove::<Picture>(id));
        return;
    }
    let move_by = TSTransform::from_translation(at - picture.at);
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(ui.layer_id());
        let start = list.next_idx();
        for shape in picture.shapes.iter() {
            list.add(shape.clip_rect, faded(shape.shape.clone(), share));
        }
        let end = list.next_idx();
        list.transform_after_rounding_range(start, end, move_by);
    });
}

fn stands_id() -> Id {
    Id::unique("gelabber-steps-stands")
}

/// The shapes of a step that stay where they are: a dialog's footer.
pub(super) fn stands(ctx: &Context, shapes: Range<ShapeIdx>) {
    ctx.data_mut(|d| d.insert_temp(stands_id(), shapes));
}

/// How much of a state that comes and goes many times a second shows, 0 to
/// 1: on in 80 ms, off in 250 ms once it was gone for 200 ms (the speaking
/// ring between two words).
pub fn held(ctx: &Context, id: impl std::hash::Hash + std::fmt::Debug, on: bool) -> f32 {
    let id = Id::unique(("gelabber-held", id));
    let time = ctx.input(|i| i.time);
    let last: Option<f64> = ctx.data(|d| d.get_temp(id.with("last")));
    let holds = !motion::reduced(ctx)
        && last.is_some_and(|last| time >= last && time - last < f64::from(motion::HOLD));
    if on {
        ctx.data_mut(|d| d.insert_temp(id.with("last"), time));
    } else if holds {
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(motion::HOLD));
    }
    share(ctx, id, on || holds, motion::VOICE, motion::VOICE_EXIT)
}

/// The next picture of a movement without an end (a pulse, the typing
/// dots): 30 a second, however fast the screen is. A covered or minimised
/// window draws none at all; egui sees to that.
pub fn keep_moving(ctx: &Context) {
    ctx.request_repaint_after(std::time::Duration::from_millis(33));
}

/// How a layer comes in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entrance {
    /// It grows out of a corner: a menu at the control that opened it.
    From(Pos2),
    /// It is there and gone at once: a menu the keyboard opened.
    Still,
    /// It rises 8 points, over a backdrop of its own: a dialog. `quick` for
    /// one opened by a shortcut to type into.
    Rise { quick: bool },
    /// It only fades: a tooltip.
    Fade,
}

impl Entrance {
    fn seconds(self) -> (f32, f32) {
        match self {
            Self::From(_) => (motion::SMALL, motion::SMALL_EXIT),
            Self::Still => (0.0, 0.0),
            Self::Rise { quick: false } => (motion::PANEL, motion::PANEL_EXIT),
            Self::Rise { quick: true } => (motion::KEYBOARD, motion::KEYBOARD),
            Self::Fade => (motion::FEEDBACK, motion::KEYBOARD),
        }
    }

    /// How many of the layer's first shapes are its surface: the shadow and
    /// the panel, after the place a dialog keeps for its backdrop.
    fn surface(self) -> usize {
        match self {
            Self::From(_) | Self::Still => 2,
            Self::Rise { .. } => 3,
            Self::Fade => 0,
        }
    }

    /// Where the layer is drawn while `share` of it is there.
    fn transform(self, share: f32) -> TSTransform {
        if share >= 1.0 {
            return TSTransform::IDENTITY;
        }
        match self {
            Self::From(corner) => {
                let scale = 0.97 + 0.03 * share;
                TSTransform::new(corner.to_vec2() * (1.0 - scale), scale)
            }
            Self::Rise { .. } => TSTransform::from_translation(Vec2::new(0.0, 8.0 * (1.0 - share))),
            Self::Fade | Self::Still => TSTransform::IDENTITY,
        }
    }
}

/// How opaque a layer that comes in is: its surface first, then what is on
/// it, so that two texts never lie readable over one another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub surface: f32,
    pub content: f32,
}

impl Shown {
    fn at(share: f32) -> Self {
        Self {
            surface: (share * 2.0).min(1.0),
            content: share,
        }
    }
}

/// Called by whoever draws `layer`, each frame, before the first shape:
/// returns how opaque to draw it now. From the first frame it is no longer
/// called for, the layer's last picture fades out; it takes no clicks and
/// is gone for screen readers.
pub fn shown(ctx: &Context, layer: LayerId, entrance: Entrance) -> Shown {
    ctx.with_plugin(|layers: &mut Layers| {
        let window = layers.0.entry(ctx.viewport_id()).or_default();
        window.shown(ctx, layer, entrance)
    })
    .unwrap_or(Shown::at(1.0))
}

/// Registers the closing pictures once per context.
pub(crate) fn install(ctx: &Context) {
    ctx.add_plugin(Layers::default());
}

struct Layer {
    id: LayerId,
    entrance: Entrance,
    way: Way,
    /// The last pass it was drawn in.
    pass: u64,
    /// Its picture then, and how much of it was there.
    picture: Vec<ClippedShape>,
    share: f32,
}

/// The layers of each window: the app has more than one while a Live is
/// popped out.
#[derive(Default)]
struct Layers(ViewportIdMap<Window>);

#[derive(Default)]
struct Window {
    /// In the order they were first drawn.
    layers: Vec<Layer>,
    /// How dark the backdrop of the first, second, … open dialog is. They
    /// belong to the number of dialogs, not to a dialog: one that takes
    /// another's place finds the page dark already.
    backdrops: Vec<Way>,
}

impl Window {
    fn shown(&mut self, ctx: &Context, id: LayerId, entrance: Entrance) -> Shown {
        let pass = ctx.cumulative_pass_nr();
        let known = self.layers.iter().position(|l| l.id == id);
        let index = known.unwrap_or_else(|| {
            self.layers.push(Layer {
                id,
                entrance,
                way: Way::resting(0.0),
                pass,
                picture: Vec::new(),
                share: 0.0,
            });
            self.layers.len() - 1
        });
        let layer = &mut self.layers[index];
        layer.pass = pass;
        // The corner is known once the menu has been measured.
        layer.entrance = entrance;
        layer.way.turn(ctx, 1.0, entrance.seconds().0, 1.0);
        layer.share = layer.way.at(now(ctx));
        Shown::at(layer.share)
    }

    fn darken(&mut self, ctx: &Context, dialogs: usize) {
        while self.backdrops.len() < dialogs {
            self.backdrops.push(Way::resting(0.0));
        }
        for (i, way) in self.backdrops.iter_mut().enumerate() {
            if i < dialogs {
                way.turn(ctx, 1.0, motion::PANEL, 1.0);
            } else {
                way.turn(ctx, 0.0, motion::PANEL_EXIT, 1.0);
            }
        }
    }
}

/// `shape` at a share of its opacity.
pub(super) fn faded(mut shape: Shape, share: f32) -> Shape {
    shape_transform::adjust_colors(&mut shape, move |color| {
        if *color != Color32::PLACEHOLDER {
            *color = color.gamma_multiply(share);
        }
    });
    shape
}

impl Window {
    /// Keeps the pictures of the layers drawn in this pass, moves them on
    /// their way in, and draws those that are leaving.
    fn end_pass(&mut self, ctx: &Context) {
        let (pass, at) = (ctx.cumulative_pass_nr(), now(ctx));
        let dialog = |l: &Layer| matches!(l.entrance, Entrance::Rise { .. });
        let open = |l: &Layer| l.pass == pass;
        self.darken(
            ctx,
            self.layers.iter().filter(|l| open(l) && dialog(l)).count(),
        );
        let backdrop = Theme::of(ctx).c.backdrop;
        let screen = ctx.content_rect();
        let dark = |way: &Way| Shape::rect_filled(screen, 0.0, backdrop.gamma_multiply(way.at(at)));
        let mut backdrops = self.backdrops.iter();
        for layer in self.layers.iter_mut().filter(|l| l.pass == pass) {
            ctx.graphics_mut(|g| {
                let list = g.entry(layer.id);
                layer.picture = list.all_entries().cloned().collect();
                let end = list.next_idx();
                list.transform_after_rounding_range(
                    ShapeIdx(0),
                    end,
                    layer.entrance.transform(layer.share),
                );
                if dialog(layer)
                    && let Some(way) = backdrops.next()
                {
                    // `Modal` keeps the first shape free for it.
                    list.set(ShapeIdx(0), screen, dark(way));
                }
            });
        }
        for layer in self.layers.iter_mut().filter(|l| l.pass != pass) {
            layer.way.turn(ctx, 0.0, layer.entrance.seconds().1, 1.0);
            let share = layer.way.at(at);
            if share <= 0.0 {
                layer.picture.clear();
            }
            let transform = layer.entrance.transform(layer.share);
            let share = share / layer.share.max(f32::EPSILON);
            ctx.graphics_mut(|g| {
                let list = g.entry(layer.id);
                if dialog(layer)
                    && let Some(way) = backdrops.next()
                {
                    list.add(screen, dark(way));
                }
                let start = list.next_idx();
                let shown = Shown::at(share);
                for (i, shape) in layer.picture.iter().enumerate() {
                    let share = if i < layer.entrance.surface() {
                        shown.surface
                    } else {
                        shown.content
                    };
                    list.add(shape.clip_rect, faded(shape.shape.clone(), share));
                }
                let end = list.next_idx();
                list.transform_after_rounding_range(start, end, transform);
            });
        }
        self.layers.retain(|l| l.pass == pass || !l.way.done(at));
        while self
            .backdrops
            .last()
            .is_some_and(|w| w.to == 0.0 && w.done(at))
        {
            self.backdrops.pop();
        }
        let moving = |way: &Way| !way.done(at);
        if self.layers.iter().any(|l| moving(&l.way)) || self.backdrops.iter().any(moving) {
            ctx.request_repaint();
        }
    }
}

impl Plugin for Layers {
    fn debug_name(&self) -> &'static str {
        "gelabber-layers"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx();
        if let Some(window) = self.0.get_mut(&ctx.viewport_id()) {
            window.end_pass(ctx);
            if window.layers.is_empty() && window.backdrops.is_empty() {
                self.0.remove(&ctx.viewport_id());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::{RawInput, pos2, vec2};

    use super::*;
    use crate::screens::settings::prefs::{self, Motion};

    /// A window with a clock of its own: a picture every 10 ms.
    struct Film {
        ctx: Context,
        time: f64,
    }

    impl Film {
        fn new(motion: Motion) -> Self {
            let ctx = Context::default();
            install(&ctx);
            prefs::update(&ctx, |p| p.motion = motion);
            Self { ctx, time: 1.0 }
        }

        /// What `draw` returns in the next picture, and what is painted.
        fn next<R>(&mut self, mut draw: impl FnMut(&mut Ui) -> R) -> (R, Vec<ClippedShape>) {
            self.time += 0.01;
            let input = RawInput {
                time: Some(self.time),
                predicted_dt: 0.01,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                ..Default::default()
            };
            let mut out = None;
            let mut output = self.ctx.run_ui(input, |ui| out = Some(draw(ui)));
            // No renderer here takes the font atlas upload.
            output.textures_delta.clear();
            (out.expect("drawn"), output.shapes)
        }

        /// The value of `draw` after each of `pictures` pictures.
        fn play<R>(&mut self, pictures: usize, mut draw: impl FnMut(&mut Ui) -> R) -> Vec<R> {
            (0..pictures).map(|_| self.next(&mut draw).0).collect()
        }
    }

    fn between(value: f32, a: f32, b: f32) -> bool {
        value > a.min(b) && value < a.max(b)
    }

    #[test]
    fn what_moves_glides_and_turns_round_where_it_is() {
        let at = |x: f32| Rect::from_min_size(pos2(x, 0.0), vec2(10.0, 10.0));
        let place = |x: f32| move |ui: &mut Ui| moved_rect(ui.ctx(), "it", at(x), 0.15).left();
        let mut film = Film::new(Motion::Full);
        assert_eq!(film.play(3, place(0.0)), [0.0; 3], "it stands at once");
        let way = film.play(6, place(100.0));
        assert!(way.iter().all(|x| between(*x, 0.0, 100.0)), "{way:?}");
        assert!(way.is_sorted(), "{way:?}");
        let back = film.play(3, place(0.0));
        assert!(back[0] < way[5] && back[0] > way[5] / 2.0, "no jump");
        assert_eq!(film.play(20, place(0.0))[19], 0.0);
        // Taken in hand it is where the hand is, and glides from there.
        let held = |ui: &mut Ui| moved_rect(ui.ctx(), "it", at(300.0), 0.0).left();
        assert_eq!(film.play(1, held), [300.0]);
        assert!(between(film.play(1, place(0.0))[0], 0.0, 300.0));

        let mut film = Film::new(Motion::Reduce);
        film.play(3, place(0.0));
        assert_eq!(film.play(1, place(100.0)), [100.0]);
    }

    #[test]
    fn what_comes_and_goes_turns_round_half_way() {
        let there = |open: bool| move |ui: &mut Ui| presence(ui.ctx(), "it", open);
        let mut film = Film::new(Motion::Full);
        assert_eq!(film.play(2, there(false)), [0.0; 2]);
        let coming = film.play(4, there(true));
        assert!(coming.is_sorted() && between(coming[3], 0.0, 1.0));
        let going = film.play(2, there(false));
        assert!((going[0] - coming[3]).abs() < 0.15, "no jump: {going:?}");
        assert!(going[1] < going[0], "{going:?}");
        assert_eq!(film.play(12, there(false))[11], 0.0);
        assert_eq!(film.play(17, there(true))[16], 1.0);

        let mut film = Film::new(Motion::Reduce);
        film.play(2, there(false));
        assert_eq!(film.play(1, there(true)), [1.0]);
        assert_eq!(film.play(1, there(false)), [0.0]);
    }

    #[test]
    fn a_row_that_opens_takes_the_rows_below_along() {
        let height = |of: f32| move |ui: &mut Ui| list_shift(ui.ctx(), "row", of);
        let mut film = Film::new(Motion::Full);
        assert_eq!(film.play(2, height(40.0)), [40.0; 2], "a page stands");
        assert!(between(film.play(5, height(0.0))[4], 0.0, 40.0));
        assert_eq!(film.play(15, height(0.0))[14], 0.0);
        let mut film = Film::new(Motion::Reduce);
        film.play(2, height(40.0));
        assert_eq!(film.play(1, height(0.0)), [0.0]);
    }

    #[test]
    fn a_pause_between_two_words_keeps_the_ring() {
        let ring = |on: bool| move |ui: &mut Ui| held(ui.ctx(), "ring", on);
        let mut film = Film::new(Motion::Full);
        film.play(2, ring(false));
        assert_eq!(film.play(10, ring(true))[9], 1.0);
        assert_eq!(film.play(15, ring(false)), [1.0; 15]);
        assert_eq!(film.play(2, ring(true)), [1.0; 2]);
        assert_eq!(film.play(50, ring(false))[49], 0.0);
    }

    /// The strongest red on the screen: how much of the red thing shows.
    fn red(shapes: &[ClippedShape]) -> u8 {
        let reds = shapes.iter().filter_map(|shape| match &shape.shape {
            Shape::Rect(rect) if rect.fill.g() == 0 => Some(rect.fill.r()),
            _ => None,
        });
        reds.max().unwrap_or(0)
    }

    fn layer(ui: &mut Ui, open: bool) {
        if !open {
            return;
        }
        let area = egui::Area::new(Id::unique("menu")).fade_in(false);
        area.fixed_pos(pos2(100.0, 100.0)).show(ui.ctx(), |ui| {
            // As a menu does that has just been measured.
            if ui.is_sizing_pass() {
                ui.ctx().request_discard("size"); // i18n-ok
            }
            let corner = pos2(100.0, 100.0);
            let shown = shown(ui.ctx(), ui.layer_id(), Entrance::From(corner));
            let rect = Rect::from_min_size(corner, vec2(50.0, 50.0));
            let fill = Color32::from_rgb(255, 0, 0).gamma_multiply(shown.surface);
            ui.painter().rect_filled(rect, 0.0, fill);
            ui.allocate_rect(rect, egui::Sense::click());
        });
    }

    #[test]
    fn a_closed_layer_fades_where_it_stood() {
        let mut film = Film::new(Motion::Full);
        let first = red(&film.next(|ui| layer(ui, true)).1);
        assert!(
            first > 0 && first < 255,
            "it comes in from its first picture: {first}"
        );
        for _ in 0..20 {
            film.next(|ui| layer(ui, true));
        }
        assert_eq!(red(&film.next(|ui| layer(ui, true)).1), 255);
        let leaving: Vec<u8> = (0..9)
            .map(|_| red(&film.next(|ui| layer(ui, false)).1))
            .collect();
        assert!(leaving[0] > leaving[8] && leaving[8] > 0, "{leaving:?}");
        // Opened again half-way it goes on from there.
        let again = red(&film.next(|ui| layer(ui, true)).1);
        assert!(again > first && again < 255, "{again} after {leaving:?}");
        for _ in 0..12 {
            film.next(|ui| layer(ui, false));
        }
        assert_eq!(red(&film.next(|ui| layer(ui, false)).1), 0);

        let mut film = Film::new(Motion::Reduce);
        assert_eq!(red(&film.next(|ui| layer(ui, true)).1), 255);
        assert_eq!(red(&film.next(|ui| layer(ui, false)).1), 0);
    }

    #[test]
    fn one_step_crosses_over_into_the_next() {
        let step = |step: usize| {
            move |ui: &mut Ui| {
                steps(ui, "dialog", Some(step), |ui| {
                    let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(20.0, 20.0));
                    let fill = [Color32::from_rgb(255, 0, 0), Color32::from_rgb(0, 255, 0)][step];
                    ui.painter().rect_filled(rect, 0.0, fill);
                });
            }
        };
        let rects = |shapes: &[ClippedShape]| {
            let rects = shapes.iter().filter_map(|shape| match &shape.shape {
                Shape::Rect(rect) => {
                    let at = shape.transform_after_tessellation * rect.rect.min;
                    Some((rect.fill, at.x))
                }
                _ => None,
            });
            rects.collect::<Vec<_>>()
        };
        let mut film = Film::new(Motion::Full);
        film.play(3, step(0));
        film.play(3, step(1));
        let between = rects(&film.next(step(1)).1);
        let [(old, left), (new, right)] = between[..] else {
            panic!("both steps: {between:?}");
        };
        assert!(old.r() < 255 && new.g() < 255, "{between:?}");
        assert!(
            left < 10.0 && right > 10.0,
            "on from the right: {between:?}"
        );
        film.play(12, step(1));
        assert_eq!(
            rects(&film.next(step(1)).1),
            [(Color32::from_rgb(0, 255, 0), 10.0)]
        );
        let mut film = Film::new(Motion::Reduce);
        film.play(3, step(0));
        assert_eq!(rects(&film.next(step(1)).1).len(), 1);
    }

    /// A pulse draws 30 pictures a second, not one per screen refresh.
    #[test]
    fn an_endless_movement_waits_between_its_pictures() {
        let ctx = Context::default();
        let mut delay = std::time::Duration::ZERO;
        for _ in 0..4 {
            let mut output = ctx.run_ui(RawInput::default(), |ui| keep_moving(ui.ctx()));
            output.textures_delta.clear();
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        assert!(delay.as_millis() >= 30, "{delay:?}");
    }
}
