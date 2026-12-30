//! The pieces the settings pages are made of (settings.css, ui.css,
//! voice/quality.css): the page frame, groups with their scope tag, switch
//! rows, chips, radio cards, selects, sliders, text areas, the confirm
//! dialog and the image picker. Server settings use them too.

use std::sync::Arc;
use std::time::Duration;

use egui::text::LayoutJob;
use egui::{
    Color32, Frame, Id, Margin, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextBuffer,
    TextEdit, Ui, UiBuilder, Vec2, pos2, vec2,
};
use parking_lot::Mutex;

use super::animated_avatar::{Animated, AnimatedDialog, Answer};
use super::section;
use crate::icons::{self, Icon};
use crate::screens::shell::overlays::confirm::Moderation;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, mix, space};
use crate::widgets::crop::{CropDialog, CropRect, CropTarget, Outcome, PREVIEW_SIDE, Picture};
use crate::widgets::{
    Badge, Checkbox, InlineStatus, Popover, StatusTone, Switch, eased, focus_ring, keyboard_focus,
    snap,
};

/// The width of a settings area's rows and forms (`--settings-measure`).
pub const MEASURE: f32 = 720.0;

// ------------------------------------------------------------------ text

/// Paints one line of text with its line box's top-left at `pos`.
pub fn paint(ui: &Ui, pos: Pos2, s: &str, style: TextStyle, color: Color32) -> Block {
    let block = Block::single(ui, s, style, color);
    block.paint(ui.painter(), pos);
    block
}

/// Allocates a wrapped paragraph at the cursor, `width` wide.
pub fn paragraph(ui: &mut Ui, s: &str, style: TextStyle, color: Color32, width: f32) -> Rect {
    let block = Block::wrapped(ui, s, style, color, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, block.height()), Sense::hover());
    block.paint(ui.painter(), rect.min);
    rect
}

/// [`paragraph`] that screen readers read out, as `role` says.
pub fn read_paragraph(
    ui: &mut Ui,
    id: &'static str,
    role: egui::Role,
    s: &str,
    style: TextStyle,
    color: Color32,
    width: f32,
) {
    let rect = paragraph(ui, s, style, color, width);
    let line = ui.interact(rect, Id::unique(id), Sense::hover());
    crate::widgets::announce(&line, role, s);
}

/// `.settings-hint`: 12px/1.5 muted.
pub const HINT: TextStyle = text::META.line_height(1.5);

/// `.settings-link` on a line of its own, in the hint's size: a way to
/// another place in the settings. True when it was clicked.
pub fn link_line(ui: &mut Ui, id: &str, label: &str) -> bool {
    let accent = Theme::of(ui.ctx()).c.text;
    let rich = text::Rich::new(HINT).push(label, HINT, accent).layout(ui);
    let top = ui.cursor().min;
    text::show(ui, &rich);
    let Some(r) = rich.section_rect(top, 0) else {
        return false;
    };
    // Underlined 2px under the baseline, not at the line box.
    crate::widgets::link::underline(ui.painter(), HINT, r.top(), r.left(), r.right(), accent);
    crate::widgets::Link::interact(ui, r, Id::unique(("gelabber-settings-link", id)), label)
        .clicked()
}

/// The page's name in its header.
pub const HEADER: TextStyle = text::TITLE_SM;

// ----------------------------------------------------------------- frame

/// `.lr-channel-header`: 52px incl. its bottom border, h1 at x+52 (after
/// the channel list's button, `HEADER_LEAD`), and an
/// optional muted context after it (" · Wohnzimmer").
pub fn header(ui: &Ui, page: Rect, title: &str, context: Option<&str>) {
    let lead = crate::screens::layout::HEADER_LEAD + 20.0;
    header_from(ui, page, title, context, lead);
}

/// [`header`] with the title `lead` from the page's edge, after what else
/// stands before it.
pub fn header_from(ui: &Ui, page: Rect, title: &str, context: Option<&str>, lead: f32) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let painter = ui.painter();
    let bar = Rect::from_min_size(page.min, vec2(page.width(), 52.0));
    crate::gradient::paint_page(painter, bar);
    crate::widgets::rule_h(painter, c.border, page.x_range(), page.top() + 51.0);
    let top = page.top() + (51.0 - HEADER.line_px()) / 2.0;
    let left = page.left() + lead;
    // Both end before the close button, cut short with "…" (a narrow
    // window at a large text size, GEL-259).
    let room = page.right() - 12.0 - 36.0 - 8.0 - left;
    let line = |text: &str, style: TextStyle, color: Color32, room: f32| {
        let mut job = text::job(text, style, color, Some(room));
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        Block::new(ui, job, style)
    };
    if room <= 0.0 {
        return;
    }
    let block = line(title, HEADER, c.text, room);
    block.paint(painter, pos2(left, top));
    let room = room - block.width();
    if let Some(context) = context.filter(|_| room > 0.0) {
        let style = HEADER.weight(500.0).tracking(0.0);
        line(&format!(" · {context}"), style, c.muted, room)
            .paint(painter, pos2(left + block.width(), top));
    }
}

/// [`header`] with a title that screen readers hear as the page's heading.
pub fn titled(ui: &Ui, page: Rect, title: &str) {
    header(ui, page, title, None);
    let width = Block::single(ui, title, HEADER, Color32::PLACEHOLDER).width();
    let left = page.left() + crate::screens::layout::HEADER_LEAD + 20.0;
    let at = Rect::from_min_size(pos2(left, page.top() + 14.0), vec2(width, 24.0));
    let read = ui.interact(at, Id::unique("gelabber-page-title"), Sense::hover());
    crate::widgets::announce(&read, egui::Role::Heading, title);
}

/// The scrolling body under the header. The app's scrollbar (style.rs),
/// floating over the content without a gutter of its own.
pub fn scroll<R>(
    ui: &mut Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    offset: Option<f32>,
    content: impl FnOnce(&mut Ui) -> R,
) -> (R, f32) {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.spacing_mut().scroll.floating_allocated_width = 0.0;
    let mut area = egui::ScrollArea::vertical()
        .id_salt(Id::unique(("gelabber-settings-scroll", id)))
        .auto_shrink([false, false]);
    if let Some(offset) = offset {
        area = area.vertical_scroll_offset(offset.max(0.0));
    }
    let out = area.show(&mut child, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        content(ui)
    });
    (out.inner, out.state.clamped_offset().y)
}

/// A child Ui at `builder`'s rect that leaves the parent's cursor alone
/// (absolutely placed controls).
pub fn place<R>(ui: &mut Ui, builder: UiBuilder, content: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(builder);
    child.spacing_mut().item_spacing = Vec2::ZERO;
    content(&mut child)
}

/// `widget` over the whole of `rect`, leaving the parent's cursor alone:
/// what `Ui::put` does, which takes the cursor there.
pub fn put(ui: &mut Ui, rect: Rect, widget: impl egui::Widget) -> Response {
    let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
    let builder = UiBuilder::new().max_rect(rect).layout(layout);
    place(ui, builder, |ui| ui.add(widget))
}

/// A child column `width` wide at the cursor, at most as wide as what is
/// left (a narrow window, a large text size); the cursor moves past it.
pub fn column<R>(ui: &mut Ui, width: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    let width = width.min(ui.available_width());
    let rect = Rect::from_min_size(ui.cursor().min, vec2(width, f32::INFINITY));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.spacing_mut().item_spacing = Vec2::ZERO;
    let out = content(&mut child);
    let used = child.min_rect();
    ui.advance_cursor_after_rect(Rect::from_min_size(
        rect.min,
        vec2(width, used.height().max(0.0)),
    ));
    out
}

// -------------------------------------------------------------- id scope

fn id_scope_id() -> Id {
    Id::unique("gelabber-controls-id-scope")
}

/// Salts the ids of the controls drawn until it is set back to `None`: a
/// form drawn twice in one frame (a dialog over its own page) keeps its
/// controls apart.
pub fn set_id_scope(ctx: &egui::Context, scope: Option<&'static str>) {
    ctx.data_mut(|d| d.insert_temp(id_scope_id(), scope));
}

/// The scope [`set_id_scope`] set, if any.
pub fn id_scope(ctx: &egui::Context) -> Option<&'static str> {
    ctx.data(|d| d.get_temp::<Option<&'static str>>(id_scope_id()))
        .flatten()
}

/// `id` in the current [`id_scope`].
pub fn scoped(ctx: &egui::Context, id: Id) -> Id {
    match id_scope(ctx) {
        Some(scope) => id.with(scope),
        None => id,
    }
}

/// A row of items `gap` apart, vertically centred, `height` tall.
pub fn row<R>(ui: &mut Ui, gap: f32, height: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    let rect = Rect::from_min_size(ui.cursor().min, vec2(width, height));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.spacing_mut().item_spacing = vec2(gap, 0.0);
    let out = content(&mut child);
    ui.advance_cursor_after_rect(rect);
    out
}

// -------------------------------------------------------------- headings

/// The heading over settings that belong together, which an address can
/// name.
pub fn group_legend(ui: &mut Ui, title: &str) {
    let theme = Theme::of(ui.ctx());
    let block = Block::single(ui, title, text::TITLE_SM, theme.c.text);
    let top = ui.cursor().min;
    section::heading(ui, Rect::from_min_size(top, block.size()), title);
    block.paint(ui.painter(), top);
    let height = block.height() + space::S1;
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
}

/// What a list says while nothing is in it.
pub fn empty(ui: &mut Ui, words: &str) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    ui.add_space(space::S1);
    let rect = paragraph(ui, words, text::UI, c.muted, width);
    let said = ui.interact(rect, ui.scope_id().with(("empty", words)), Sense::hover());
    crate::widgets::announce(&said, egui::Role::Label, words);
}

/// Under the row whose change was not saved.
pub fn failed(ui: &mut Ui, id: &'static str, words: &str) {
    let danger = Theme::of(ui.ctx()).c.danger;
    let width = ui.available_width();
    let role = egui::Role::Alert;
    read_paragraph(ui, id, role, words, text::META, danger, width);
    ui.add_space(space::S1_5);
}

/// In a row's place while it loads: skeleton rows, or that it failed. True
/// when it should be tried again.
pub fn loading(ui: &mut Ui, message: &str, failed: bool, pending: bool, rows: usize) -> bool {
    ui.add_space(ROW_PAD);
    let retry = if failed {
        crate::widgets::load_error(ui, message, pending) && !pending
    } else {
        crate::widgets::skeleton::rows(ui, rows);
        false
    };
    ui.add_space(ROW_PAD);
    retry
}

/// A line under a row on what it does right now, or on why it does not.
pub fn note(ui: &mut Ui, line: &str, tone: StatusTone) {
    ui.add(InlineStatus::new(Some(line), tone));
    ui.add_space(space::S1_5);
}

/// The part of a page only few people need, folded away behind its name.
/// It opens by itself for an address that leads to `key` or into it.
pub fn fold<'a>(
    ui: &mut Ui,
    key: &'static str,
    title: impl Into<Named<'a>>,
    content: impl FnOnce(&mut Ui),
) {
    let id = Id::unique(("gelabber-settings-folded", key));
    let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    fold_open(ui, key, title, &mut open, content);
    ui.data_mut(|d| d.insert_temp(id, open));
}

/// [`fold`] whose page keeps whether it is open.
pub fn fold_open<'a>(
    ui: &mut Ui,
    key: &'static str,
    title: impl Into<Named<'a>>,
    open: &mut bool,
    content: impl FnOnce(&mut Ui),
) {
    let named = title.into();
    let id = scoped(ui.ctx(), Id::unique(("gelabber-settings-fold", key)));
    let c = Theme::of(ui.ctx()).c;
    let size = Vec2::splat(16.0);
    let RowPlace {
        rect,
        control,
        response,
    } = row_place(ui, named, size, Press::Whole(id));
    *open |= section::wanted(ui.ctx(), key);
    let reveal = id.with("reveal");
    if response.clicked() {
        *open = !*open;
        ui.data_mut(|d| d.insert_temp(reveal, *open));
    }
    let open = *open;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, named.label));
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_expanded(open));
    describe(ui, id, named.note());
    if keyboard_focus(ui.ctx()) && response.has_focus() {
        let theme = Theme::of(ui.ctx());
        focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let turned = crate::widgets::motion::toggled(ui.ctx(), response.id.with("turned"), open);
    // The chevron turns over from pointing down to pointing up.
    let (at, tip) = (control.center(), 2.25 - 4.5 * turned);
    let line = Stroke::new(1.5, c.muted);
    let end = |x: f32| at + vec2(x, -tip);
    ui.painter()
        .line(vec![end(-4.5), at + vec2(0.0, tip), end(4.5)], line);
    crate::widgets::unfold(ui, id.with("content"), open, content);
    // Opened at the foot of the view, what it holds comes into it.
    if ui.data(|d| d.get_temp(reveal)).unwrap_or(false) {
        let room = (ui.clip_rect().height() - rect.height()).max(0.0);
        let shown = (ui.cursor().top() - rect.top()).min(REVEAL.min(room));
        ui.scroll_to_rect(rect.with_max_y(rect.top() + shown), None);
        if crate::widgets::unfold::openness(ui.ctx(), id.with("content"), open) >= 1.0 {
            ui.data_mut(|d| d.insert_temp(reveal, false));
        }
    }
}

/// How much of a fold just opened is brought into view.
const REVEAL: f32 = 280.0;

/// Between two groups.
pub fn group_gap(ui: &mut Ui) {
    ui.add_space(space::S8);
}

/// `.settings-hint` at the cursor, which screen readers read out.
pub fn hint(ui: &mut Ui, s: &str) {
    let theme = Theme::of(ui.ctx());
    let w = ui.available_width();
    let rect = paragraph(ui, s, HINT, theme.c.muted, w);
    let read = ui.interact(rect, ui.scope_id().with(("hint", s)), Sense::hover());
    crate::widgets::announce(&read, egui::Role::Label, s);
}

// ---------------------------------------------------------------- rows

/// The least height of a setting's row.
const ROW: f32 = 44.0;
/// Less room than this for the name, and the control goes under it.
const NAME_ROOM: f32 = 200.0;
/// Over and under what a row holds.
const ROW_PAD: f32 = space::S2;

/// What a setting is called, and what is worth knowing about it.
#[derive(Clone, Copy)]
pub struct Named<'a> {
    pub label: &'a str,
    /// Under the name.
    pub hint: Option<&'a str>,
    /// On the name, for whoever wonders.
    pub tip: Option<&'a str>,
}

impl<'a> Named<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            hint: None,
            tip: None,
        }
    }

    pub fn hint(mut self, hint: impl Into<Option<&'a str>>) -> Self {
        self.hint = hint.into();
        self
    }

    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }

    /// What a screen reader says after the name.
    fn note(&self) -> Option<&'a str> {
        self.hint.or(self.tip)
    }
}

impl<'a> From<&'a str> for Named<'a> {
    fn from(label: &'a str) -> Self {
        Self::new(label)
    }
}

/// The name of a setting laid out in a row, with the place for its control:
/// right of the name, or under it where the row is too narrow for both.
struct RowPlace {
    rect: Rect,
    control: Rect,
    response: Response,
}

/// What a click on a row presses.
#[derive(Clone, Copy, PartialEq)]
enum Press {
    /// Only the control in it.
    Control,
    /// The row turns the control in it, which the keyboard reaches.
    Row,
    /// The row itself is the control, with this id.
    Whole(Id),
}

/// Lays out, lights and names a row for a control of `size`.
fn row_place(ui: &mut Ui, named: Named<'_>, size: Vec2, press: Press) -> RowPlace {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let beside = size.x <= 0.0 || width - size.x - space::S4 >= NAME_ROOM.min(width / 2.0);
    let name_w = if beside {
        width - size.x - space::S4
    } else {
        width
    };
    let label = Block::wrapped(ui, named.label, text::UI, c.text, name_w);
    let hint = named
        .hint
        .filter(|hint| !hint.is_empty())
        .map(|hint| Block::wrapped(ui, hint, HINT, c.muted, name_w));
    let words = label.height() + hint.as_ref().map_or(0.0, Block::height);
    let content = if beside {
        words.max(size.y)
    } else {
        words + space::S1_5 + size.y
    };
    let height = (content + 2.0 * ROW_PAD).max(ROW).ceil();
    let clicks = press != Press::Control;
    let sense = if press == Press::Row {
        Sense::CLICK
    } else {
        Sense::hover()
    };
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), sense);
    if let Press::Whole(id) = press {
        response = ui.interact(rect, id, Sense::click());
    }
    let over = ui.rect_contains_pointer(rect);
    row_light(ui, rect, response.id, over);
    if let Press::Whole(_) = press {
        section::button(ui, &response, named.label);
    } else {
        section::row(ui, rect, named.label);
    }
    let top = if beside {
        rect.center().y - words / 2.0
    } else {
        rect.top() + (height - content) / 2.0
    };
    let painter = ui.painter();
    label.paint(painter, pos2(rect.left(), top));
    if size == Vec2::ZERO {
        // Nothing in the row says its name.
        let at = Rect::from_min_size(pos2(rect.left(), top), label.size());
        let name = ui.interact(at, response.id.with("name"), Sense::hover());
        crate::widgets::announce(&name, egui::Role::Label, named.label);
    }
    if let Some(hint) = &hint {
        let at = pos2(rect.left(), top + label.height());
        hint.paint(painter, at);
        // A row that is the control itself has it as its description.
        if !clicks && let Some(words) = named.hint {
            let id = response.id.with("hint");
            let line = ui.interact(Rect::from_min_size(at, hint.size()), id, Sense::hover());
            crate::widgets::announce(&line, egui::Role::Label, words);
        }
    }
    if let Some(tip) = named.tip {
        let at = Rect::from_min_size(pos2(rect.left(), top), label.size());
        let name = ui.interact(at, response.id.with("tip"), Sense::hover());
        crate::widgets::Tooltip::new(tip).on_hover(&name, crate::widgets::tooltip::Side::Above);
    }
    let control = if beside {
        Rect::from_min_size(
            pos2(rect.right() - size.x, rect.center().y - size.y / 2.0),
            size,
        )
    } else {
        Rect::from_min_size(
            pos2(rect.left(), top + words + space::S1_5),
            vec2(size.x.min(width), size.y),
        )
    };
    RowPlace {
        rect,
        control,
        response,
    }
}

/// The row under the pointer is lit a little, past its text on both sides.
fn row_light(ui: &Ui, rect: Rect, id: Id, over: bool) {
    let theme = Theme::of(ui.ctx());
    let fill = eased(
        ui.ctx(),
        id.with("row-hover"),
        over,
        Color32::TRANSPARENT,
        theme.c.hover,
    );
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(
            rect.expand2(vec2(space::S3, 0.0)),
            corner(theme.radius.sm),
            fill,
        );
    }
}

/// A setting with its control at the right end, `size` large; under the
/// name in a narrow page.
pub fn setting_row<'a, R>(
    ui: &mut Ui,
    named: impl Into<Named<'a>>,
    size: Vec2,
    control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let place_at = row_place(ui, named.into(), size, Press::Control);
    place(ui, UiBuilder::new().max_rect(place_at.control), control)
}

/// How wide the selects of the settings are.
pub const SELECT: f32 = 220.0;

/// A setting chosen from a list.
pub fn select_row<'a>(
    ui: &mut Ui,
    id: &str,
    named: impl Into<Named<'a>>,
    options: &[(String, String)],
    value: &mut String,
) -> bool {
    let named = named.into();
    setting_row(ui, named, vec2(SELECT, 37.0), |ui| {
        select_named(ui, id, Some(named.label), options, value)
    })
}

/// How many values a [`choice_row`] shows side by side; more are a list.
const SIDE_BY_SIDE: usize = 3;

/// A setting that is one of a few values: up to three stand side by side in
/// a [`segments`] switch where they fit, more are a list. Returns the newly
/// chosen one.
pub fn choice_row<'a>(
    ui: &mut Ui,
    id: &str,
    named: impl Into<Named<'a>>,
    options: &[&str],
    selected: usize,
) -> Option<usize> {
    let named = named.into();
    let width = segments_width(ui, options);
    if options.len() <= SIDE_BY_SIDE && width <= ui.available_width() {
        return setting_row(ui, named, vec2(width, SEGMENTS), |ui| {
            segments(ui, id, named.label, options, Some(selected), false).filter(|i| *i != selected)
        });
    }
    let options: Vec<(String, String)> = options
        .iter()
        .enumerate()
        .map(|(i, label)| (i.to_string(), (*label).to_owned()))
        .collect();
    let mut key = selected.to_string();
    select_row(ui, id, named, &options, &mut key)
        .then(|| key.parse().ok())
        .flatten()
}

/// How a [`slider_row`] goes: its value as written beside it, from where to
/// where in which steps, and the value most people want.
pub struct Slide<'a> {
    pub shown: &'a str,
    pub range: (f64, f64, f64),
    pub mark: Option<f64>,
    pub disabled: bool,
}

/// Between the track of a [`slider_row`] and its value.
pub const VALUE: f32 = 56.0;

/// A setting on a slider, with its value at the right end.
pub fn slider_row<'a>(
    ui: &mut Ui,
    id: &str,
    named: impl Into<Named<'a>>,
    value: &mut f64,
    slide: &Slide<'_>,
) -> bool {
    let named = named.into();
    setting_row(ui, named, vec2(SELECT, 20.0), |ui| {
        let at = ui.max_rect();
        let color = Theme::of(ui.ctx()).c.muted;
        let color = color.gamma_multiply(if slide.disabled { 0.45 } else { 1.0 });
        let words = Block::single(ui, slide.shown, text::UI, color);
        let beside = pos2(
            at.right() - words.width(),
            at.center().y - words.height() / 2.0,
        );
        words.paint(ui.painter(), beside);
        let track = at.with_max_x(at.right() - VALUE);
        let called = (named.label, slide.shown);
        place(ui, UiBuilder::new().max_rect(track), |ui| {
            match slide.mark {
                Some(mark) => {
                    slider_marked(ui, id, called, value, slide.range, mark, slide.disabled)
                }
                None => slider(ui, id, called, value, slide.range, slide.disabled),
            }
        })
    })
}

/// The way to a page under this one: the whole row opens it. `dot` says
/// that something waits there.
pub fn page_row<'a>(ui: &mut Ui, named: impl Into<Named<'a>>, dot: Option<&str>) -> bool {
    let named = named.into();
    let c = Theme::of(ui.ctx()).c;
    let size = Vec2::splat(16.0);
    let RowPlace { rect, control, .. } = row_place(ui, named, size, Press::Control);
    let id = scoped(ui.ctx(), Id::unique(("gelabber-page-row", named.label)));
    let response = crate::widgets::Link::interact(ui, rect, id, named.label);
    describe(ui, id, dot.or(named.note()));
    if dot.is_some() {
        let at = control.center() - vec2(space::S4, 0.0);
        ui.painter().circle_filled(at, 3.0, c.text);
    }
    icons::paint_turned(ui.painter(), Icon::Chevron, control.min, size.x, c.muted, 3);
    response.clicked()
}

/// A setting that is on or off: the whole row turns its switch.
pub fn switch_row<'a>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    named: impl Into<Named<'a>>,
    on: &mut bool,
    disabled: bool,
) -> bool {
    let named = named.into();
    let label = named.label;
    let press = if disabled { Press::Control } else { Press::Row };
    let RowPlace {
        control, response, ..
    } = row_place(ui, named, vec2(38.0, 22.0), press);
    let id = scoped(ui.ctx(), Id::unique(("gelabber-switch-row", id)));
    let mut changed = false;
    if response.clicked() && !disabled {
        *on = !*on;
        changed = true;
    }
    let mut value = *on;
    let sw = place(ui, UiBuilder::new().max_rect(control).id_salt(id), |ui| {
        ui.add(Switch::new(&mut value).disabled(disabled))
    });
    sw.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, !disabled, *on, label));
    describe(ui, sw.id, named.note());
    if sw.changed() && !changed {
        *on = value;
        changed = true;
    }
    if response.hovered() && !disabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    changed
}

/// The accessible description of the widget `id`, if there is one.
fn describe(ui: &Ui, id: Id, note: Option<&str>) {
    if let Some(note) = note {
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_description(note));
    }
}

/// Content set in from the left, e.g. a switch that only counts while the
/// one above it is on (GEL-514).
pub fn indented<R>(ui: &mut Ui, indent: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    let space = ui.available_rect_before_wrap();
    let inner = space.with_min_x(space.left() + indent);
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    let out = content(&mut child);
    let bottom = child.min_rect().bottom();
    ui.advance_cursor_after_rect(Rect::from_min_max(space.min, pos2(space.right(), bottom)));
    out
}

// -------------------------------------------------------------- segments

/// How tall [`segments`] are.
pub const SEGMENTS: f32 = crate::theme::control::SM;
/// Between a segment's words and its edge, and between the thumb and the
/// edge of the whole.
const SEGMENT_PAD: f32 = 14.0;
const THUMB_GAP: f32 = 2.0;

/// How wide [`segments`] of these words are: each as wide as the widest.
pub fn segments_width(ui: &Ui, options: &[&str]) -> f32 {
    let words = |label: &&str| {
        let style = text::UI.weight(600.0);
        Block::single(ui, label, style, Color32::PLACEHOLDER).width()
    };
    let widest = options.iter().map(words).fold(0.0, f32::max);
    ((widest + 2.0 * SEGMENT_PAD) * options.len() as f32 + 2.0 * THUMB_GAP).ceil()
}

/// Two or three values side by side with one of them chosen, `ui` wide: the
/// chosen one lies on a thumb that glides to the next. One Tab stop, the
/// arrows choose. Returns the newly chosen one.
pub fn segments(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    name: &str,
    options: &[&str],
    selected: Option<usize>,
    disabled: bool,
) -> Option<usize> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let id = scoped(ui.ctx(), Id::unique(("gelabber-segments", id)));
    let width = segments_width(ui, options).min(ui.available_width());
    let (track, group) = ui.allocate_exact_size(vec2(width, SEGMENTS), Sense::hover());
    // "An" and "Aus" are read out with what they switch.
    crate::widgets::announce(&group, egui::Role::RadioGroup, name);
    let inside = UiBuilder::new().max_rect(track);
    let ui = &mut ui.new_child(inside.accessibility_parent(group.id));
    let track = snap(ui.ctx(), track);
    let painter = ui.painter().clone();
    let alpha = if disabled { 0.45 } else { 1.0 };
    let edge = if theme.definition.is_high_contrast() {
        c.border_strong
    } else {
        Color32::TRANSPARENT
    };
    painter.rect(
        track,
        corner(theme.radius.sm),
        c.surface.gamma_multiply(alpha),
        crate::widgets::line(ui.ctx(), edge),
        StrokeKind::Inside,
    );
    let inner = track.shrink(THUMB_GAP);
    let each = inner.width() / options.len() as f32;
    let place = |i: usize| {
        let left = inner.left() + i as f32 * each;
        Rect::from_min_size(pos2(left, inner.top()), vec2(each, inner.height()))
    };
    if let Some(at) = selected {
        // Kept without the page's scrolling, which it must not glide after.
        let still = place(at).translate(-track.min.to_vec2());
        let thumb =
            crate::widgets::motion::moved_rect(ui.ctx(), id, still, crate::theme::motion::SMALL);
        painter.rect_filled(
            thumb.translate(track.min.to_vec2()),
            corner((theme.radius.sm - THUMB_GAP).max(0.0)),
            raised(&theme).1.gamma_multiply(alpha),
        );
    }
    let mut chosen = None;
    let mut focused = None;
    for (i, label) in options.iter().enumerate() {
        let on = selected == Some(i);
        let rect = place(i);
        let wid = id.with(i);
        let stop = on || selected.is_none() || ui.memory(|m| m.has_focus(wid));
        let sense = match (disabled, stop) {
            (true, _) => Sense::hover(),
            (false, true) => Sense::click(),
            (false, false) => Sense::CLICK,
        };
        let response = ui.interact(rect, wid, sense);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, !disabled, on, *label)
        });
        if response.clicked() {
            chosen = Some(i);
        }
        if response.has_focus() {
            focused = Some(i);
            if keyboard_focus(ui.ctx()) {
                let radius = (theme.radius.sm - THUMB_GAP).max(0.0);
                focus_ring(&painter, snap(ui.ctx(), rect), radius, &theme);
            }
        }
        let hovered = response.hovered() && !disabled;
        let color = eased(ui.ctx(), wid.with("ink"), on || hovered, c.muted, c.text);
        let style = if on { text::UI.weight(600.0) } else { text::UI };
        let room = each - 2.0 * space::S1;
        let words = text::line(ui, label, style, color, room);
        let at = rect.center() - words.size() / 2.0;
        words.paint_tinted(&painter, at, Some(color.gamma_multiply(alpha)));
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if disabled && ui.rect_contains_pointer(rect) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
        }
    }
    if let Some(next) = focused.and_then(|at| arrowed(ui, id.with(at), at, options.len())) {
        ui.memory_mut(|m| m.request_focus(id.with(next)));
        chosen = Some(next);
    }
    chosen
}

/// The one of `count` choices the arrow keys move to from `at`, which has
/// the focus as `id`. The arrows are the group's then, not egui's spatial
/// moves of the focus.
pub fn arrowed(ui: &Ui, id: Id, at: usize, count: usize) -> Option<usize> {
    let arrows = egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
    let (back, on) = ui.input(|i| {
        let pressed = |a, b| i.key_pressed(a) || i.key_pressed(b);
        (
            pressed(egui::Key::ArrowLeft, egui::Key::ArrowUp),
            pressed(egui::Key::ArrowRight, egui::Key::ArrowDown),
        )
    });
    match (back, on) {
        (true, _) => Some((at + count - 1) % count),
        (_, true) => Some((at + 1) % count),
        _ => None,
    }
}

/// The fill of what can be pressed on the page, at rest and under the
/// pointer: a button, the thumb of [`segments`], a key.
pub fn raised(theme: &Theme) -> (Color32, Color32) {
    crate::widgets::button::raised(&theme.c)
}

// ----------------------------------------------------------------- chips

fn chip_block(ui: &Ui, label: &str, on: bool) -> Block {
    let style = if on { text::UI.weight(600.0) } else { text::UI };
    Block::single(ui, label, style, Theme::of(ui.ctx()).c.text)
}

/// How wide [`chips`] are.
pub fn chips_width(ui: &Ui, options: &[&str], selected: usize) -> f32 {
    let chip = |(i, label): (usize, &&str)| chip_block(ui, label, i == selected).width() + 26.0;
    let gaps = 8.0 * options.len().saturating_sub(1) as f32;
    options.iter().enumerate().map(chip).sum::<f32>() + gaps
}

/// `ChipGroup`: pills `gap 8` that go on in a new line where the width ends;
/// returns the newly chosen index. Arrow keys move the choice while one has
/// focus.
pub fn chips(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    options: &[&str],
    selected: usize,
    height: f32,
) -> Option<usize> {
    let right = ui.cursor().left() + ui.available_width() + 0.5;
    const GAP: f32 = 8.0;
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let id = scoped(ui.ctx(), Id::unique(("gelabber-chips", id)));
    let mut chosen = None;
    let start = ui.cursor().min;
    let mut at = start;
    let mut focused_any = None;
    for (i, label) in options.iter().enumerate() {
        let on = i == selected;
        let block = chip_block(ui, label, on);
        let w = block.width() + 24.0 + 2.0;
        if at.x > start.x && at.x + w > right {
            at = pos2(start.x, at.y + height + GAP);
        }
        let rect = Rect::from_min_size(at, vec2(w, height));
        // One Tab stop for the group, the chosen chip (`role=radiogroup`
        // with a roving tabIndex); the arrows move between them.
        let stop = on || ui.memory(|m| m.has_focus(id.with(i)));
        let sense = if stop { Sense::click() } else { Sense::CLICK };
        let response = ui.interact(rect, id.with(i), sense);
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *label));
        if response.clicked() {
            chosen = Some(i);
        }
        if response.has_focus() {
            focused_any = Some(i);
        }
        let fill = eased(
            ui.ctx(),
            id.with(("hover", i)),
            response.hovered() && !on,
            Color32::TRANSPARENT,
            c.hover,
        );
        let (fill, border) = if on {
            (c.selected, c.text)
        } else {
            (fill, c.border_strong)
        };
        let painter = ui.painter();
        let shown = snap(ui.ctx(), rect);
        if response.has_focus() && keyboard_focus(ui.ctx()) {
            focus_ring(painter, shown, height / 2.0, &theme);
        }
        painter.rect(
            shown,
            corner(height / 2.0),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        block.paint_tinted(
            painter,
            pos2(at.x + 13.0, rect.center().y - block.height() / 2.0),
            Some(c.text),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        at.x += w + GAP;
    }
    if let Some(n) = focused_any.and_then(|i| arrowed(ui, id.with(i), i, options.len())) {
        ui.memory_mut(|m| m.request_focus(id.with(n)));
        chosen = Some(n);
    }
    let size = vec2(ui.available_width(), at.y + height - start.y);
    ui.allocate_exact_size(size, Sense::hover());
    chosen.filter(|i| *i != selected)
}

// ------------------------------------------------------------ radio card

/// `RadioCard`: border-strong card, radio + label/description; checked
/// border accent on the selected fill.
pub fn radio_card(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    desc: &str,
    checked: bool,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let text_w = width - 2.0 - 24.0 - 20.0 - 12.0;
    let l = Block::wrapped(ui, label, text::UI, c.text, text_w);
    let d = Block::wrapped(ui, desc, text::META, c.muted, text_w);
    let described = if desc.is_empty() {
        0.0
    } else {
        2.0 + d.height()
    };
    let h = 1.0 + 12.0 + l.height() + described + 12.0 + 1.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, h.max(44.0)), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, checked, label));
    describe(ui, response.id, Some(desc).filter(|desc| !desc.is_empty()));
    let id = scoped(ui.ctx(), Id::unique(("gelabber-radio-card", id)));
    let hover = eased(ui.ctx(), id, response.hovered(), c.panel, c.hover);
    let (fill, border) = if checked {
        (c.selected, c.text)
    } else {
        (hover, c.border_strong)
    };
    let painter = ui.painter().clone();
    let shown = snap(ui.ctx(), rect);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(&painter, shown, theme.radius.sm, &theme);
    }
    painter.rect(
        shown,
        corner(theme.radius.sm),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    radio_mark(ui, pos2(rect.left() + 13.0, rect.top() + 14.0), checked);
    l.paint(&painter, pos2(rect.left() + 45.0, rect.top() + 13.0));
    d.paint(
        &painter,
        pos2(rect.left() + 45.0, rect.top() + 13.0 + l.height() + 2.0),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked() && !checked
}

/// A 20px `.ui-check` radio painted at `min` (no interaction of its own).
pub fn radio_mark(ui: &mut Ui, min: Pos2, checked: bool) {
    radio_mark_of(ui, min, checked, false);
}

/// [`radio_mark`] of a card that cannot be chosen yet: dimmed.
pub fn radio_mark_of(ui: &mut Ui, min: Pos2, checked: bool, disabled: bool) {
    let rect = Rect::from_min_size(min, Vec2::splat(20.0));
    let mut value = checked;
    place(ui, UiBuilder::new().max_rect(rect), |ui| {
        ui.add(
            Checkbox::new(&mut value)
                .radio()
                .decorative()
                .disabled(disabled),
        );
    });
}

// ---------------------------------------------------------------- select

/// Whether the [`select`] named `id` has its list open.
pub fn select_open(ctx: &egui::Context, id: &str) -> bool {
    let open_id = scoped(ctx, Id::unique(("gelabber-select-open", id)));
    ctx.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false)
}

/// An open [`select`] list takes Esc before the dialog around it, like the
/// web's native select: true when it took it and closed.
pub fn select_takes_escape(ctx: &egui::Context, id: &str) -> bool {
    if !select_open(ctx, id)
        || !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        return false;
    }
    close_select(ctx, id);
    true
}

/// Closes the list of the [`select`] named `id`.
pub fn close_select(ctx: &egui::Context, id: &str) {
    let open_id = scoped(ctx, Id::unique(("gelabber-select-open", id)));
    ctx.data_mut(|d| d.insert_temp(open_id, false));
}

/// `ui/Select.tsx`: a 37px field with the value and a chevron; a click
/// opens the options under it.
pub fn select(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Clone,
    options: &[(String, String)],
    value: &mut String,
) -> bool {
    select_named(ui, id, None, options, value)
}

/// [`select`] that tells screen readers its `name` and what is chosen.
pub fn select_named(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Clone,
    name: Option<&str>,
    options: &[(String, String)],
    value: &mut String,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 37.0), Sense::click());
    crate::widgets::popover::focus_first(&response);
    let open_id = scoped(ui.ctx(), Id::unique(("gelabber-select-open", id)));
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    if response.clicked() {
        open = !open;
    }
    let painter = ui.painter();
    let shown = snap(ui.ctx(), rect);
    let focused = response.has_focus() && keyboard_focus(ui.ctx());
    // `.ui-field` (#561); open, its border shows the focus colour too.
    crate::widgets::field_box(painter, shown, &theme, focused, false);
    if open && !focused {
        painter.rect_stroke(
            shown,
            corner(theme.field.radius),
            Stroke::new(1.0, theme.field.border_focus),
            StrokeKind::Inside,
        );
    }
    let label = options
        .iter()
        .find(|(k, _)| k == value)
        .or(options.first())
        .map(|(_, l)| l.as_str())
        .unwrap_or("");
    if let Some(name) = name {
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name);
            info.current_text_value = Some(label.to_owned());
            info
        });
    }
    let block = Block::single(ui, label, text::BODY, c.text);
    let clip = Rect::from_min_max(rect.min, pos2(rect.right() - 34.0, rect.bottom()));
    block.paint(
        &painter.with_clip_rect(clip),
        pos2(rect.left() + 12.0, rect.top() + 8.0),
    );
    icons::paint(
        painter,
        Icon::Chevron,
        pos2(rect.right() - 11.0 - 14.0, rect.center().y - 7.0),
        14.0,
        c.muted,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mut changed = false;
    if open {
        match select_list(ui.ctx(), open_id, rect, options, value) {
            Some(Some(k)) => {
                if *value != k {
                    *value = k;
                    changed = true;
                }
                open = false;
            }
            Some(None) => {}
            None => open = false,
        }
    }
    ui.data_mut(|d| d.insert_temp(open_id, open));
    changed
}

/// The open list of a [`select`] at `field`: `None` once it should close,
/// `Some(Some(_))` with the option pressed.
pub fn select_list(
    ctx: &egui::Context,
    id: Id,
    field: Rect,
    options: &[(String, String)],
    value: &str,
) -> Option<Option<String>> {
    Popover::new(("select", id), field)
        .min_width(field.width())
        .select_list()
        .show(ctx, |ui| {
            let mut pick = None;
            for (k, l) in options {
                if option_row(ui, l, k == value).clicked() {
                    pick = Some(k.clone());
                }
            }
            pick
        })
}

fn option_row(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, selected, label)
    });
    let fill = if response.hovered() {
        c.hover
    } else if selected {
        c.selected
    } else {
        Color32::TRANSPARENT
    };
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), fill);
    let style = if selected {
        text::UI.weight(600.0)
    } else {
        text::UI
    };
    let block = Block::single(ui, label, style, c.text);
    block.paint(
        ui.painter(),
        pos2(rect.left() + 10.0, rect.center().y - block.height() / 2.0),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

// ---------------------------------------------------------------- slider

/// `.lr-range`: a 4px track filled with accent up to the value and a
/// 14px thumb with its halo; 20px tall. Arrow keys step it.
///
/// Screen readers get `label` as its name and `shown`, the value as it is
/// written beside it (`aria-valuetext`).
pub fn slider(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    (label, shown): (&str, &str),
    value: &mut f64,
    (min, max, step): (f64, f64, f64),
    disabled: bool,
) -> bool {
    range(
        ui,
        id,
        (label, Some(shown)),
        value,
        (min, max, step),
        disabled,
        None,
    )
}

/// [`slider`] with a small mark at `mark`, the value most people want: the
/// pointer catches on it.
pub fn slider_marked(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    (label, shown): (&str, &str),
    value: &mut f64,
    (min, max, step): (f64, f64, f64),
    mark: f64,
    disabled: bool,
) -> bool {
    let track = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 20.0));
    let share = ((mark - min) / (max - min)) as f32;
    let at = track.left() + 7.0 + (track.width() - 14.0) * share;
    let c = Theme::of(ui.ctx()).c;
    let tick = Rect::from_center_size(pos2(at, track.center().y), vec2(2.0, 12.0));
    let alpha = if disabled { 0.45 } else { 1.0 };
    ui.painter()
        .rect_filled(tick, corner(1.0), c.muted.gamma_multiply(alpha));
    let changed = slider(ui, id, (label, shown), value, (min, max, step), disabled);
    let drawn = ui.input(|i| i.pointer.primary_down() || i.pointer.any_released());
    let near = f64::from(CATCH / (track.width() - 14.0).max(1.0)) * (max - min);
    if changed && drawn && (*value - mark).abs() <= near {
        *value = mark;
    }
    changed
}

/// How near the pointer has to come to a slider's mark.
const CATCH: f32 = 6.0;

/// [`slider`] whose value is read as its number.
pub fn slider_named(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    value: &mut f64,
    (min, max, step): (f64, f64, f64),
    disabled: bool,
) -> bool {
    range(
        ui,
        id,
        (label, None),
        value,
        (min, max, step),
        disabled,
        None,
    )
}

fn slider_id(ctx: &egui::Context, id: impl std::hash::Hash + std::fmt::Debug) -> Id {
    scoped(ctx, Id::unique(("gelabber-slider", id)))
}

/// Whether the slider `id` has the focus.
pub fn slider_focused(ctx: &egui::Context, id: impl std::hash::Hash + std::fmt::Debug) -> bool {
    let id = slider_id(ctx, id);
    ctx.memory(|m| m.has_focus(id))
}

/// What a volume's slider has beyond [`slider`].
#[derive(Clone, Copy, Debug)]
pub struct Fader {
    /// How loud it is there now, 0 to 1: drawn inside the filled part.
    pub level: f32,
    /// Where a double click puts it back to.
    pub rest: f64,
}

/// [`slider`] for a volume.
pub fn fader(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    (label, shown): (&str, &str),
    value: &mut f64,
    (min, max, step): (f64, f64, f64),
    disabled: bool,
    fader: Fader,
) -> bool {
    range(
        ui,
        id,
        (label, Some(shown)),
        value,
        (min, max, step),
        disabled,
        Some(fader),
    )
}

fn range(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    (label, shown): (&str, Option<&str>),
    value: &mut f64,
    (min, max, step): (f64, f64, f64),
    disabled: bool,
    fader: Option<Fader>,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let rect = Rect::from_min_size(ui.cursor().min, vec2(width, 20.0));
    let id = slider_id(ui.ctx(), id);
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click_and_drag()
    };
    let response = ui.interact(rect, id, sense);
    crate::widgets::popover::focus_first(&response);
    ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    let before = *value;
    // The thumb's centre runs from 7px to width-7px, as in Chromium.
    let span = (width - 14.0).max(1.0);
    if let Some(p) = response.interact_pointer_pos()
        && (response.dragged() || response.clicked() || response.drag_started())
    {
        let t = ((p.x - rect.left() - 7.0) / span).clamp(0.0, 1.0) as f64;
        let raw = min + t * (max - min);
        *value = ((raw - min) / step).round() * step + min;
    }
    if let Some(fader) = fader.filter(|_| response.double_clicked()) {
        *value = fader.rest;
    }
    if response.has_focus() {
        // The arrows are the slider's, not egui's spatial focus moves: the
        // focus stays on it, as on a range input (GEL-481).
        let arrows = egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
        if response.gained_focus() {
            // egui reads the filter from the next frame on: one before the
            // first arrow, also for focus that came without input.
            ui.ctx().request_repaint();
        }
        // Each press a step, also several in one slow frame (key repeat).
        let steps = ui.input(|i| {
            let presses = |a, b| (i.num_presses(a) + i.num_presses(b)) as f64;
            presses(egui::Key::ArrowRight, egui::Key::ArrowUp)
                - presses(egui::Key::ArrowLeft, egui::Key::ArrowDown)
        });
        *value += steps * step;
    }
    *value = value.clamp(min, max);
    let number = *value;
    response.widget_info(|| {
        let mut info = egui::WidgetInfo::slider(!disabled, number, label);
        info.current_text_value = shown.map(str::to_owned);
        info
    });
    let t = ((*value - min) / (max - min)).clamp(0.0, 1.0) as f32;
    let alpha = if disabled { 0.45 } else { 1.0 };
    let painter = ui.painter();
    let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 2.0), vec2(width, 4.0));
    let rest = mix(ui_bg(ui), c.text, 0.18);
    painter.rect_filled(track, corner(2.0), rest.gamma_multiply(alpha));
    // The fill follows `--lr-range-value` of the whole input width.
    let fill = Rect::from_min_max(track.min, pos2(track.left() + width * t, track.bottom()));
    // The level is the bright part: the rest of the fill steps back.
    let filled = if fader.is_some() {
        mix(ui_bg(ui), c.text, 0.5)
    } else {
        c.text
    };
    painter.rect_filled(fill, corner(2.0), filled.gamma_multiply(alpha));
    if let Some(fader) = fader.filter(|f| f.level > 0.0) {
        let loud = fill.with_max_x(fill.left() + fill.width() * fader.level.min(1.0));
        painter.rect_filled(loud, corner(2.0), c.speaking.gamma_multiply(alpha));
    }
    let cx = rect.left() + 7.0 + span * t;
    let center = pos2(cx, rect.center().y);
    painter.circle_filled(
        center,
        10.0,
        mix(ui_bg(ui), c.text, 0.22).gamma_multiply(alpha),
    );
    painter.circle_filled(center, 7.0, c.text.gamma_multiply(alpha));
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(
            painter,
            Rect::from_center_size(center, Vec2::splat(14.0)),
            7.0,
            &theme,
        );
    }
    if response.hovered() && !disabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (*value - before).abs() > f64::EPSILON
}

/// The surface a control sits on, for the translucent mixes.
fn ui_bg(ui: &Ui) -> Color32 {
    let id = Id::unique("gelabber-settings-surface");
    ui.data(|d| d.get_temp::<Color32>(id))
        .unwrap_or_else(|| Theme::of(ui.ctx()).c.bg)
}

// -------------------------------------------------------------- textarea

/// `Textarea` (`.ui-field`, rows=4 → 100px): a multi-line field.
pub fn textarea(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    value: &mut String,
    height: f32,
    invalid: bool,
) -> Response {
    textarea_with(
        ui,
        id,
        label,
        value,
        height,
        invalid,
        TextareaExtras::default(),
    )
}

/// What a [`textarea_with`] adds to the plain one.
#[derive(Clone, Copy, Default)]
pub struct TextareaExtras<'a> {
    /// `placeholder`, in `--lr-subtle`.
    pub placeholder: Option<&'a str>,
    /// `maxLength`, in characters.
    pub char_limit: Option<usize>,
    /// `readOnly`: the text stays as it is.
    pub read_only: bool,
}

/// [`textarea`] with a placeholder, a length limit or read-only.
pub fn textarea_with(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    value: &mut String,
    height: f32,
    invalid: bool,
    extras: TextareaExtras<'_>,
) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let rect = Rect::from_min_size(ui.cursor().min, vec2(width, height));
    let field = crate::widgets::field::field_id(id);
    let focused = ui.memory(|m| m.has_focus(field));
    let painter = ui.painter().clone();
    let shown = snap(ui.ctx(), rect);
    crate::widgets::field_box(&painter, shown, &theme, focused, invalid);
    let color = c.text;
    let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, wrap: f32| {
        let mut job = LayoutJob::single_section(buf.as_str().to_owned(), text::BODY.format(color));
        job.wrap.max_width = wrap;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let inner = rect.shrink(1.0);
    let mut edit = TextEdit::multiline(value)
        .id(field)
        .frame(Frame::NONE.inner_margin(Margin {
            left: 11,
            right: 11,
            top: 7,
            bottom: 7,
        }))
        .desired_width(inner.width())
        // The box's height, not egui's four rows: a low box with little
        // text has nothing to scroll.
        .desired_rows(1)
        .min_size(inner.size())
        .layouter(&mut layouter);
    if let Some(placeholder) = extras.placeholder {
        edit = edit.hint_text(LayoutJob::single_section(
            placeholder.to_owned(),
            text::BODY.format(c.subtle),
        ));
    }
    if let Some(limit) = extras.char_limit {
        edit = edit.char_limit(limit);
    }
    if extras.read_only {
        edit = edit.interactive(false);
    }
    let response = ui
        .scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            crate::widgets::scroll::on_surface(ui, theme.field.bg, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(field.with("scroll"))
                    .max_height(inner.height())
                    .show(ui, |ui| ui.add(edit))
                    .inner
            })
        })
        .inner
        .accessible_name(label);
    ui.advance_cursor_after_rect(rect);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    response
}

// --------------------------------------------------------------- status

/// `useInlineStatus`: success and neutral lines clear after 4 s, or after
/// the time their line asks for.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub line: Option<Line>,
}

/// What a [`Status`] shows.
#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    pub tone: StatusTone,
    /// When it was shown.
    at: f64,
    /// How long a success or neutral line stays.
    secs: f64,
    /// The label of a button after the text ("Rückgängig").
    pub action: Option<String>,
}

/// How long a success or neutral line stays without a time of its own.
const STATUS_SECS: f64 = 4.0;

impl Status {
    pub fn show(&mut self, ui: &Ui, message: impl Into<String>, tone: StatusTone) {
        let now = ui.input(|i| i.time);
        self.line = Some(Line {
            text: message.into(),
            tone,
            at: now,
            secs: STATUS_SECS,
            action: None,
        });
    }

    pub fn success(&mut self, ui: &Ui, message: impl Into<String>) {
        self.show(ui, message, StatusTone::Success);
    }

    /// A success line with a button labelled `action` after it, for `secs`.
    pub fn success_with_action(
        &mut self,
        ui: &Ui,
        message: impl Into<String>,
        action: impl Into<String>,
        secs: f64,
    ) {
        self.success(ui, message);
        if let Some(line) = &mut self.line {
            line.secs = secs;
            line.action = Some(action.into());
        }
    }

    pub fn error(&mut self, ui: &Ui, message: impl Into<String>) {
        self.show(ui, message, StatusTone::Error);
    }

    pub fn clear(&mut self) {
        self.line = None;
    }

    /// The current line, dropping an expired one.
    pub fn current(&mut self, ui: &Ui) -> Option<(String, StatusTone)> {
        let now = ui.input(|i| i.time);
        if let Some(line) = &self.line
            && line.tone != StatusTone::Error
        {
            let left = line.at + line.secs - now;
            if left <= 0.0 {
                self.line = None;
            } else {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(left));
            }
        }
        self.line.as_ref().map(|l| (l.text.clone(), l.tone))
    }

    /// Paints the line at the cursor, `width` wide (nothing when empty),
    /// with its action as a small ghost button after the text. True when
    /// the action was pressed.
    pub fn ui(&mut self, ui: &mut Ui, width: f32) -> bool {
        let Some((m, t)) = self.current(ui) else {
            return false;
        };
        let action = self.line.as_ref().and_then(|l| l.action.clone());
        column(ui, width, |ui| {
            let Some(action) = action else {
                ui.add(InlineStatus::new(Some(&m), t));
                return false;
            };
            let button = crate::widgets::Button::new(&action).ghost().small();
            let button_w = button.natural_width(ui);
            // The text's own width, its icon and gap included.
            let text_w = Block::single(ui, &m, text::META, Color32::WHITE).width() + 20.0;
            let text_w = text_w.min(width - button_w - 8.0).max(0.0);
            let h = crate::theme::control::SM;
            let (row, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
            ui.put(
                Rect::from_min_size(row.min, vec2(text_w, h)),
                InlineStatus::new(Some(&m), t),
            );
            let at = pos2(row.left() + text_w + 8.0, row.top());
            ui.put(Rect::from_min_size(at, vec2(button_w, h)), button)
                .clicked()
        })
    }
}

// --------------------------------------------------------------- confirm

/// `confirmAction`: one question at a time; the answer is read back by
/// its `key` on a later frame.
#[derive(Clone, Debug)]
pub struct Confirm {
    pub key: String,
    pub title: String,
    pub message: Option<String>,
    pub label: String,
    /// `tone: "neutral"`: a primary confirm button instead of danger.
    pub neutral: bool,
    /// A kick or ban: what was filled in so far; `None` asks for nothing.
    pub moderation: Option<Moderation>,
}

impl Confirm {
    pub fn danger(key: &str, title: impl Into<String>, message: Option<&str>, label: &str) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            message: message.map(str::to_owned),
            label: label.into(),
            neutral: false,
            moderation: None,
        }
    }

    /// A kick or ban: [`Confirm::danger`] with the fields of `moderation`;
    /// [`answer_moderation`] reads them back.
    pub fn moderation(
        key: &str,
        title: impl Into<String>,
        message: Option<&str>,
        label: &str,
        moderation: Moderation,
    ) -> Self {
        Self {
            moderation: Some(moderation),
            ..Self::danger(key, title, message, label)
        }
    }
}

/// An answered question: its key, yes or no, and what was filled in.
#[derive(Clone)]
struct Answered {
    key: String,
    yes: bool,
    moderation: Option<Moderation>,
}

#[derive(Clone, Default)]
struct ConfirmSlot {
    open: Option<Confirm>,
    answered: Option<Answered>,
}

fn confirm_slot(ctx: &egui::Context) -> Arc<Mutex<ConfirmSlot>> {
    let id = Id::unique("gelabber-settings-confirm");
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(id, || Arc::new(Mutex::new(ConfirmSlot::default())))
            .clone()
    })
}

/// Asks; a new question replaces an open one (its answer is "no").
pub fn ask(ctx: &egui::Context, confirm: Confirm) {
    let slot = confirm_slot(ctx);
    let mut s = slot.lock();
    s.open = Some(confirm);
    s.answered = None;
}

/// Takes back the question asked with `key`, open or answered.
pub fn withdraw(ctx: &egui::Context, key: &str) {
    let slot = confirm_slot(ctx);
    let mut s = slot.lock();
    s.open.take_if(|open| open.key == key);
    s.answered.take_if(|answered| answered.key == key);
}

/// The answer to the question asked with `key`, once, when there is one.
pub fn answer(ctx: &egui::Context, key: &str) -> Option<bool> {
    answer_moderation(ctx, key).map(|(yes, _)| yes)
}

/// [`answer`] with what was filled into a [`Confirm::moderation`].
pub fn answer_moderation(ctx: &egui::Context, key: &str) -> Option<(bool, Moderation)> {
    let slot = confirm_slot(ctx);
    let mut s = slot.lock();
    if s.answered.as_ref().is_some_and(|a| a.key == key) {
        return s
            .answered
            .take()
            .map(|a| (a.yes, a.moderation.unwrap_or_default()));
    }
    None
}

/// Answers the question `key` as its dialog would.
#[cfg(test)]
pub fn answer_for_test(ctx: &egui::Context, key: &str, yes: bool) {
    let slot = confirm_slot(ctx);
    let mut s = slot.lock();
    s.open = None;
    s.answered = Some(Answered {
        key: key.to_owned(),
        yes,
        moderation: None,
    });
}

/// The question open now, as its dialog shows it.
#[cfg(test)]
pub fn question_for_test(ctx: &egui::Context) -> Option<Confirm> {
    confirm_slot(ctx).lock().open.clone()
}

/// Whether a question is open (pages pause their shortcuts meanwhile).
pub fn asking(ctx: &egui::Context) -> bool {
    confirm_slot(ctx).lock().open.is_some()
}

/// Draws the open question (ConfirmHost). Call once per frame.
pub fn show_confirm(ctx: &egui::Context) {
    use crate::screens::shell::overlays::confirm;
    let slot = confirm_slot(ctx);
    let Some(mut q) = slot.lock().open.clone() else {
        return;
    };
    // The workspace's ConfirmDialog: starts on "Abbrechen" unless neutral,
    // so Enter answers with the focused button.
    let result = match &mut q.moderation {
        Some(moderation) => confirm::moderation_dialog(
            ctx,
            &q.title,
            q.message.as_deref(),
            &q.label,
            moderation,
            false,
        ),
        None => confirm::dialog(
            ctx,
            &q.title,
            q.message.as_deref(),
            &q.label,
            q.neutral,
            false,
        ),
    };
    let mut s = slot.lock();
    match result {
        Some(yes) => {
            s.open = None;
            s.answered = Some(Answered {
                key: q.key,
                yes,
                moderation: q.moderation,
            });
        }
        // What was filled in this frame stays with the open question.
        None => {
            if let Some(open) = &mut s.open
                && open.key == q.key
            {
                open.moderation = q.moderation;
            }
        }
    }
}

// ----------------------------------------------------------- image pick

/// A file chosen in the system dialog, read off the UI thread.
pub use crate::platform::files::Picked;

/// Opens the desktop's file chooser (platform/files.rs: the portal, zenity,
/// kdialog or the Windows dialog, else a path field in the window); the slot fills with the
/// bytes and the file name, or `None` when nothing was chosen.
pub fn pick_file(ctx: &egui::Context, title: &str, filter: &[&str]) -> Picked {
    let slot: Picked = Arc::new(Mutex::new(None));
    crate::platform::files::pick(ctx, title, filter, slot.clone());
    slot
}

/// A picked or dropped image on its way to the crop dialog.
pub enum ImageFile {
    /// Read already (the file chooser's slot).
    Bytes(Vec<u8>),
    /// Dropped on the window: read on the worker, its size checked first.
    Path(std::path::PathBuf),
}

/// The upload's body and type, or the message for the form.
pub type Prepared = crate::task::Pending<Result<(Vec<u8>, &'static str), String>>;

/// A picked image, read: its first frame upright for the crop dialog, and
/// what it can become as an animated avatar (GEL-330).
pub struct Loaded {
    picture: Picture,
    animated: Option<Animated>,
}

/// The picture for the crop dialog, or the message for the form.
pub type Loading = crate::task::Pending<Result<Loaded, String>>;

/// Off the UI thread: read (the size first), check an animation's headers,
/// decode, turn upright by its EXIF orientation and make the dialog's
/// preview. A file too large or unreadable ends in the web's two messages
/// and never reaches the dialog.
pub fn load(ctx: &egui::Context, file: ImageFile) -> Loading {
    let textures = ctx.clone();
    crate::task::Pending::thread(
        ctx,
        move || {
            let bytes = match file {
                ImageFile::Bytes(bytes) => bytes,
                ImageFile::Path(path) => read_image(&path)?,
            };
            if bytes.len() as u64 > MAX_IMAGE_BYTES {
                return Err(too_large());
            }
            let animated = Animated::of(&bytes);
            let full = decode(&bytes)?;
            let small = if full.width().max(full.height()) > PREVIEW_SIDE {
                full.resize(
                    PREVIEW_SIDE,
                    PREVIEW_SIDE,
                    image::imageops::FilterType::Triangle,
                )
            } else {
                full.clone()
            };
            let small = small.to_rgba8();
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [small.width() as usize, small.height() as usize],
                small.as_raw(),
            );
            let preview = textures.load_texture(
                "gelabber-crop-preview",
                pixels,
                egui::TextureOptions::LINEAR,
            );
            Ok(Loaded {
                picture: Picture {
                    full: Arc::new(full),
                    preview,
                },
                animated,
            })
        },
        || Err(unreadable()),
    )
}

/// `rect` of `picture` at the target's size, encoded as it is uploaded,
/// off the UI thread (`prepareAvatar` / `prepareBanner`).
pub fn render(
    ctx: &egui::Context,
    picture: Arc<image::DynamicImage>,
    rect: CropRect,
    target: CropTarget,
) -> Prepared {
    crate::task::Pending::thread(
        ctx,
        move || encode_image(render_rect(&picture, rect, target.w, target.h)),
        || Err(unreadable()),
    )
}

const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

fn too_large() -> String {
    gelabber_i18n::settings::image_too_large().into()
}

pub fn unreadable() -> String {
    gelabber_i18n::settings::image_unreadable().into()
}

/// Reads a dropped file, unless its size already rules it out.
fn read_image(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let len = std::fs::metadata(path).map_err(|_| unreadable())?.len();
    if len > MAX_IMAGE_BYTES {
        return Err(too_large());
    }
    std::fs::read(path).map_err(|_| unreadable())
}

/// The picture upright: a photo's EXIF orientation applied (a GIF's first
/// frame).
fn decode(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| unreadable())?
        .into_decoder()
        .map_err(|_| unreadable())?;
    let orientation = image::ImageDecoder::orientation(&mut decoder)
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(|_| unreadable())?;
    img.apply_orientation(orientation);
    Ok(img)
}

/// `rect` of `img` scaled to `w`×`h` (a small picture grows).
fn render_rect(img: &image::DynamicImage, rect: CropRect, w: u32, h: u32) -> image::RgbaImage {
    let x = (rect.x.round() as u32).min(img.width().saturating_sub(1));
    let y = (rect.y.round() as u32).min(img.height().saturating_sub(1));
    let cw = (rect.width.round() as u32).clamp(1, img.width() - x);
    let ch = (rect.height.round() as u32).clamp(1, img.height() - y);
    img.crop_imm(x, y, cw, ch)
        .resize_exact(w, h, image::imageops::FilterType::Lanczos3)
        .to_rgba8()
}

/// The file dropped on the window this frame, if any (not read yet).
pub fn dropped_image(ctx: &egui::Context) -> Option<ImageFile> {
    let file = ctx.input(|i| i.raw.dropped_files.first().cloned())?;
    Some(ImageFile::Path(file.path().to_path_buf()))
}

/// [`dropped_image`] for a settings page: none while a dialog covers it,
/// whose drop it is ("Feedback geben" takes an image too).
pub fn dropped_image_on_page(ctx: &egui::Context) -> Option<ImageFile> {
    if crate::widgets::modal::any_open(ctx) {
        return None;
    }
    dropped_image(ctx)
}

/// A picture's way from the file chooser or a drop to its upload: picked,
/// loaded, cropped in the dialog, rendered. An animated avatar skips the
/// crop when it fits (GEL-330). Nothing is written before "Anwenden" or
/// "Hochladen".
pub struct ImageFlow {
    target: CropTarget,
    /// An animated picture uploads as it is.
    animated: bool,
    step: Step,
}

enum Step {
    Picking(Picked),
    Loading(Loading),
    Cropping(CropDialog),
    Animated(AnimatedDialog),
    Preparing(Prepared),
}

/// What a frame of an [`ImageFlow`] asks of its page.
pub enum ImageEvent {
    /// "Anwenden": the upload starts now; its body follows.
    Applied,
    /// The body to upload.
    Ready(Vec<u8>, &'static str),
    /// The message for the form: unreadable, too large, or not rendered.
    Failed(String),
}

impl ImageFlow {
    /// Opens the file chooser.
    pub fn pick(ctx: &egui::Context, title: &str, target: CropTarget) -> Self {
        Self {
            target,
            animated: false,
            step: Step::Picking(pick_file(ctx, title, &IMAGE_FILTER)),
        }
    }

    /// Starts with a dropped file.
    pub fn open(ctx: &egui::Context, file: ImageFile, target: CropTarget) -> Self {
        Self {
            target,
            animated: false,
            step: Step::Loading(load(ctx, file)),
        }
    }

    /// An animated GIF or WebP uploads as it is when it fits, else its
    /// first frame is offered to the crop (the avatar, GEL-330).
    pub fn animated(mut self, animated: bool) -> Self {
        self.animated = animated;
        self
    }

    /// Its dialog is open: the crop, or the question about an animation.
    pub fn shows_dialog(&self) -> bool {
        matches!(self.step, Step::Animated(_) | Step::Cropping(_))
    }

    /// Applied, and the body is being rendered.
    pub fn preparing(&self) -> bool {
        matches!(self.step, Step::Preparing(_))
    }

    /// This frame's part: takes what a worker finished and shows the
    /// dialog. The flow is `None` once it ended (cancelled, failed, ready).
    pub fn step(self, ctx: &egui::Context) -> (Option<Self>, Option<ImageEvent>) {
        let (target, animated) = (self.target, self.animated);
        let next = |step| {
            Some(Self {
                target,
                animated,
                step,
            })
        };
        match self.step {
            Step::Picking(slot) => {
                let picked = slot.lock().take();
                match picked {
                    None => (next(Step::Picking(slot)), None),
                    Some(None) => (None, None),
                    Some(Some((bytes, _))) => (
                        next(Step::Loading(load(ctx, ImageFile::Bytes(bytes)))),
                        None,
                    ),
                }
            }
            Step::Loading(loading) => match loading.take() {
                None => (next(Step::Loading(loading)), None),
                Some(Ok(Loaded {
                    picture,
                    animated: Some(kind),
                })) if animated => (
                    next(Step::Animated(AnimatedDialog {
                        picture,
                        animated: kind,
                    })),
                    None,
                ),
                Some(Ok(Loaded { picture, .. })) => {
                    (next(Step::Cropping(CropDialog::new(target, picture))), None)
                }
                Some(Err(message)) => (None, Some(ImageEvent::Failed(message))),
            },
            Step::Animated(dialog) => match dialog.show(ctx) {
                None => (next(Step::Animated(dialog)), None),
                Some(Answer::Cancel) => (None, None),
                Some(Answer::Go) => match dialog.animated {
                    Animated::Fits(data, kind) => (
                        next(Step::Preparing(crate::task::Pending::thread(
                            ctx,
                            move || Ok((data, kind)),
                            || Err(unreadable()),
                        ))),
                        Some(ImageEvent::Applied),
                    ),
                    Animated::Outside => (
                        next(Step::Cropping(CropDialog::new(target, dialog.picture))),
                        None,
                    ),
                },
            },
            Step::Cropping(mut dialog) => match dialog.show(ctx) {
                None => (next(Step::Cropping(dialog)), None),
                Some(Outcome::Cancel) => (None, None),
                Some(Outcome::Apply(rect)) => (
                    next(Step::Preparing(render(ctx, dialog.picture(), rect, target))),
                    Some(ImageEvent::Applied),
                ),
            },
            Step::Preparing(prepared) => match prepared.take() {
                None => (next(Step::Preparing(prepared)), None),
                Some(Ok((data, kind))) => (None, Some(ImageEvent::Ready(data, kind))),
                Some(Err(message)) => (None, Some(ImageEvent::Failed(message))),
            },
        }
    }
}

/// The picture as it is uploaded: JPEG when opaque, else PNG.
pub fn encode_image(picture: image::RgbaImage) -> Result<(Vec<u8>, &'static str), String> {
    let opaque = picture.pixels().all(|p| p[3] == 255);
    let mut out = std::io::Cursor::new(Vec::new());
    if opaque {
        let rgb = image::DynamicImage::ImageRgba8(picture).to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
            .encode_image(&rgb)
            .map_err(|_| unreadable())?;
        Ok((out.into_inner(), "image/jpeg"))
    } else {
        image::DynamicImage::ImageRgba8(picture)
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|_| unreadable())?;
        Ok((out.into_inner(), "image/png"))
    }
}

/// The image filters of the pickers (`accept=image/png,…`).
pub const IMAGE_FILTER: [&str; 5] = ["*.png", "*.jpg", "*.jpeg", "*.webp", "*.gif"];

// ------------------------------------------------------------ action row

/// The button on the right of an [`action_row`]: small, secondary unless
/// it says otherwise.
pub struct RowButton<'a> {
    pub label: &'a str,
    pub pending: Option<&'a str>,
    pub disabled: bool,
    pub variant: crate::widgets::ButtonVariant,
    /// Why the button is off, shown over it on hover (GEL-80).
    pub disabled_reason: Option<&'a str>,
    /// Opens the browser ([`crate::widgets::Button::external`]).
    pub external: bool,
}

impl<'a> RowButton<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            pending: None,
            disabled: false,
            variant: crate::widgets::ButtonVariant::Secondary,
            disabled_reason: None,
            external: false,
        }
    }

    /// A click that opens the browser.
    pub fn external(mut self) -> Self {
        self.external = true;
        self
    }

    /// The small button it is drawn as.
    fn widget(&self) -> crate::widgets::Button<'a> {
        let button = crate::widgets::Button::new(self.label)
            .small()
            .variant(self.variant)
            .pending(self.pending);
        if self.external {
            button.external()
        } else {
            button
        }
    }

    /// Off, with a tooltip that says why.
    pub fn disabled_because(mut self, reason: Option<&'a str>) -> Self {
        self.disabled = reason.is_some();
        self.disabled_reason = reason;
        self
    }

    pub fn variant(mut self, variant: crate::widgets::ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn pending(mut self, label: Option<&'a str>) -> Self {
        self.pending = label;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Something with a button that does it: what it is on the left with a hint
/// and the status line under it, the button on the right, under the text in
/// a narrow page. True when the button was clicked.
pub fn action_row(
    ui: &mut Ui,
    title: &str,
    hint: &str,
    status: Option<(&str, StatusTone)>,
    button: Option<RowButton<'_>>,
) -> bool {
    action_row_badged(ui, title, &[], hint, status, button)
}

/// [`action_row`] with tags after the title ("Neu"), no taller than the
/// title's line.
pub fn action_row_badged(
    ui: &mut Ui,
    title: &str,
    badges: &[&str],
    hint: &str,
    status: Option<(&str, StatusTone)>,
    button: Option<RowButton<'_>>,
) -> bool {
    action_row_buttons(ui, title, badges, hint, status, button.as_slice()).is_some()
}

/// Where the buttons of a row stand under its text, from its lower left
/// corner, in a new line where the width ends; and how tall they are.
fn buttons_under(widths: &[f32], room: f32, height: f32) -> (Vec<Vec2>, f32) {
    let mut at = Vec2::ZERO;
    let mut places = Vec::new();
    for w in widths {
        if at.x > 0.0 && at.x + w > room {
            at = vec2(0.0, at.y + height + space::S2);
        }
        places.push(at);
        at.x += w + space::S2;
    }
    (places, at.y + height)
}

/// [`action_row_badged`] with any number of buttons; the index of the one
/// clicked.
pub fn action_row_buttons(
    ui: &mut Ui,
    title: &str,
    badges: &[&str],
    hint: &str,
    status: Option<(&str, StatusTone)>,
    buttons: &[RowButton<'_>],
) -> Option<usize> {
    const BUTTON: f32 = crate::theme::control::SM;
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    // A primary or danger label is set at 600, so its button is wider.
    let widths: Vec<f32> = buttons
        .iter()
        .map(|b| b.widget().natural_width(ui))
        .collect();
    let gaps = space::S2 * buttons.len().saturating_sub(1) as f32;
    let buttons_w = widths.iter().sum::<f32>() + gaps;
    let alone = buttons.is_empty();
    let beside = alone || width - buttons_w - space::S4 >= NAME_ROOM;
    let text_w = if alone || !beside {
        width
    } else {
        width - buttons_w - space::S4
    };
    let title_block = Block::wrapped(ui, title, text::UI, c.text, text_w);
    let hint_block = Block::wrapped(ui, hint, HINT, c.muted, text_w);
    let hint_h = if hint.is_empty() {
        0.0
    } else {
        hint_block.height()
    };
    let status_h = status.map_or(0.0, |(message, _)| {
        let block = Block::wrapped(ui, message, text::META, c.muted, text_w - 20.0);
        space::S1 + block.height().max(20.0)
    });
    let words = title_block.height() + hint_h + status_h;
    let (places, under) = if beside {
        (Vec::new(), 0.0)
    } else {
        let (places, height) = buttons_under(&widths, width, BUTTON);
        (places, height + space::S1_5)
    };
    let least = if alone || !beside { 0.0 } else { BUTTON };
    let content = (words + under).max(least);
    let height = (content + 2.0 * ROW_PAD).max(ROW).ceil();
    let (rect, row) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let over = ui.rect_contains_pointer(rect);
    row_light(ui, rect, row.id, over);
    section::row(ui, rect, title);

    let mut y = rect.center().y - (words + under) / 2.0;
    title_block.paint(ui.painter(), pos2(rect.left(), y));
    let title_rect = Rect::from_min_size(pos2(rect.left(), y), title_block.size());
    let id = ui.scope_id().with(("action-row-title", title));
    let label = ui.interact(title_rect, id, Sense::hover());
    crate::widgets::announce(&label, egui::Role::Label, title);
    let mut x = rect.left() + title_block.width() + space::S2;
    for badge in badges {
        let at = Rect::from_min_size(
            pos2(x, y + text::UI.line_px() / 2.0 - 10.0),
            vec2(200.0, 20.0),
        );
        let tag = place(ui, UiBuilder::new().max_rect(at), |ui| {
            ui.add(Badge::new(badge))
        });
        x = tag.rect.right() + space::S2;
        crate::widgets::announce(&tag, egui::Role::Label, badge);
    }
    y += title_block.height();
    if !hint.is_empty() {
        let at = Rect::from_min_size(pos2(rect.left(), y), hint_block.size());
        hint_block.paint(ui.painter(), at.min);
        let id = ui.scope_id().with(("action-row-hint", title));
        let label = ui.interact(at, id, Sense::hover());
        crate::widgets::announce(&label, egui::Role::Label, hint);
    }
    y += hint_h;
    if let Some((message, tone)) = status {
        let at = Rect::from_min_size(
            pos2(rect.left(), y + space::S1),
            vec2(text_w, status_h - space::S1),
        );
        put(ui, at, InlineStatus::new(Some(message), tone));
    }
    y += status_h + space::S1_5;
    let mut clicked = None;
    let mut x = rect.right() - buttons_w;
    for (index, (button, width)) in buttons.iter().zip(&widths).enumerate() {
        let min = match places.get(index) {
            Some(place) => pos2(rect.left(), y) + *place,
            None => pos2(x, rect.center().y - BUTTON / 2.0),
        };
        x += width + space::S2;
        let at = Rect::from_min_size(min, vec2(*width, BUTTON));
        let widget = button.widget().width(*width).disabled(button.disabled);
        let response = put(ui, at, widget);
        // "Ändern" alone does not say what; an external one says that.
        if !button.external {
            describe(ui, response.id, Some(title));
        }
        if let Some(reason) = button.disabled_reason.filter(|_| button.disabled) {
            crate::widgets::Tooltip::new(reason)
                .on_hover_or_focus(&response, crate::widgets::tooltip::Side::Above);
        }
        if response.clicked() {
            clicked = Some(index);
        }
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A form's column (Servereinstellungen' 560) stays inside a page that
    /// a large text size made narrower, so its fields wrap and fit.
    #[test]
    fn a_column_is_no_wider_than_its_page() {
        let ctx = egui::Context::default();
        let mut width = 0.0;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let page = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 400.0));
            let mut page = ui.new_child(UiBuilder::new().max_rect(page));
            width = column(&mut page, 560.0, |ui| ui.available_width());
        })
        .textures_delta
        .clear();
        assert_eq!(width, 300.0);
    }

    /// A plain success line goes after 4 s; one with an action keeps it
    /// for the time it asked for, then goes too. An error stays.
    #[test]
    fn a_line_with_an_action_stays_for_its_own_time() {
        let ctx = egui::Context::default();
        let at = |time: f64, status: &mut Status| {
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut seen = None;
            ctx.run_ui(input, |ui| {
                seen = status.current(ui).map(|(m, _)| m);
            })
            .textures_delta
            .clear();
            seen
        };
        let (mut plain, mut undo, mut error) =
            (Status::default(), Status::default(), Status::default());
        let start = egui::RawInput {
            time: Some(0.0),
            ..Default::default()
        };
        ctx.run_ui(start, |ui| {
            plain.success(ui, "saved");
            undo.success_with_action(ui, "saved", "undo", 10.0);
            error.error(ui, "failed");
        })
        .textures_delta
        .clear();
        assert_eq!(
            undo.line.as_ref().and_then(|l| l.action.as_deref()),
            Some("undo")
        );
        assert_eq!(at(5.0, &mut plain), None);
        assert_eq!(at(5.0, &mut undo).as_deref(), Some("saved"));
        assert_eq!(at(9.9, &mut undo).as_deref(), Some("saved"));
        assert_eq!(at(10.1, &mut undo), None);
        assert_eq!(at(60.0, &mut error).as_deref(), Some("failed"));
    }

    /// Every arrow key moves a focused slider one step, and the focus
    /// stays on it (GEL-481); a second slider below does not take it.
    #[test]
    fn a_slider_keeps_the_focus_for_every_arrow_key() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let mut harness = egui_kittest::Harness::new_ui_state(
            |ui, value: &mut f64| {
                crate::fonts::install(ui.ctx());
                slider_named(ui, "first", "Erster", value, (0.0, 200.0, 1.0), false);
                let mut other = 0.0;
                slider_named(
                    ui,
                    "second",
                    "Zweiter",
                    &mut other,
                    (0.0, 200.0, 1.0),
                    false,
                );
            },
            100.0,
        );
        harness.run();
        harness.key_press(egui::Key::Tab);
        harness.run();
        let focused = |h: &egui_kittest::Harness<'_, f64>| {
            h.get_by_label("Erster").accesskit_node().is_focused()
        };
        assert!(focused(&harness), "Tab reaches the first slider");
        for (key, want) in [
            (egui::Key::ArrowLeft, 99.0),
            (egui::Key::ArrowLeft, 98.0),
            (egui::Key::ArrowDown, 97.0),
            (egui::Key::ArrowRight, 98.0),
            (egui::Key::ArrowUp, 99.0),
        ] {
            harness.key_press(key);
            harness.run();
            assert_eq!(*harness.state(), want, "after {key:?}");
            assert!(focused(&harness), "the focus left after {key:?}");
        }
        // Tab still leaves it.
        harness.key_press(egui::Key::Tab);
        harness.run();
        assert!(
            harness
                .get_by_label("Zweiter")
                .accesskit_node()
                .is_focused()
        );
    }

    /// The note under a switch describes it, as `aria-describedby` does on
    /// the web; a plain switch row has no description.
    #[test]
    fn a_noted_switch_is_described_by_its_note() {
        use egui_kittest::kittest::{By, NodeT, Queryable};
        let mut harness = egui_kittest::Harness::new_ui(|ui| {
            crate::fonts::install(ui.ctx());
            let (mut a, mut b) = (false, false);
            let noted = Named::new("Mit Hinweis").hint("Blockiert.");
            switch_row(ui, "noted", noted, &mut a, false);
            switch_row(ui, "plain", "Ohne Hinweis", &mut b, false);
        });
        harness.run();
        let switches = |label: &'static str| {
            harness
                .query_all(By::new().role(egui::accesskit::Role::Switch).label(label))
                .map(|n| n.accesskit_node().description())
                .collect::<Vec<_>>()
        };
        let noted = switches("Mit Hinweis");
        assert!(!noted.is_empty());
        assert!(noted.iter().all(|d| d.as_deref() == Some("Blockiert.")));
        let plain = switches("Ohne Hinweis");
        assert!(!plain.is_empty());
        assert!(plain.iter().all(Option::is_none));
    }

    /// What a worker answers.
    fn answer<T: Send + 'static>(pending: crate::task::Pending<T>) -> T {
        let mut pending = Some(pending);
        let mut value = None;
        crate::app::testkit::eventually("the worker", || {
            value = crate::task::poll(&mut pending);
            value.is_some()
        });
        value.expect("answered")
    }

    fn png(img: image::RgbaImage) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    const RED: image::Rgba<u8> = image::Rgba([220, 20, 20, 255]);
    const BLUE: image::Rgba<u8> = image::Rgba([20, 20, 220, 255]);

    fn reddish(p: image::Rgb<u8>) -> bool {
        p[0] > 150 && p[2] < 100
    }

    /// The rectangle the dialog chose is what uploads, at the target's
    /// size: opaque as JPEG, with transparency as PNG, a small one grown.
    #[test]
    fn the_chosen_rectangle_uploads_at_the_target_size() {
        let ctx = egui::Context::default();
        // Red on the left third, blue on the rest.
        let img = image::RgbaImage::from_fn(300, 100, |x, _| if x < 100 { RED } else { BLUE });
        let picture = answer(load(&ctx, ImageFile::Bytes(png(img))))
            .expect("loaded")
            .picture;
        let left = CropRect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        };
        let (out, kind) = answer(render(&ctx, picture.full, left, CropTarget::AVATAR)).unwrap();
        assert_eq!(kind, "image/jpeg");
        let back = image::load_from_memory(&out).unwrap().to_rgb8();
        assert_eq!(back.dimensions(), (256, 256));
        assert!(
            reddish(*back.get_pixel(250, 128)),
            "{:?}",
            back.get_pixel(250, 128)
        );

        let clear = image::RgbaImage::from_pixel(30, 10, image::Rgba([1, 2, 3, 128]));
        let picture = answer(load(&ctx, ImageFile::Bytes(png(clear))))
            .expect("loaded")
            .picture;
        let all = crate::widgets::crop::crop_rect(
            (30.0, 10.0),
            CropTarget::BANNER,
            crate::widgets::crop::CropView::centred((30.0, 10.0)),
        );
        let (out, kind) = answer(render(&ctx, picture.full, all, CropTarget::BANNER)).unwrap();
        assert_eq!(kind, "image/png");
        let back = image::load_from_memory(&out).unwrap();
        assert_eq!((back.width(), back.height()), (960, 320));
    }

    /// A dropped file is loaded on a worker; one over 20 MB is refused by
    /// its size, before it is read, and one that is no picture by name.
    #[test]
    fn dropped_images_are_sized_before_they_are_read() {
        let dir = std::env::temp_dir().join(format!("gelabber-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Sparse: 3 GB on paper, nothing on disk; reading it would take that.
        let huge = dir.join("huge.png");
        std::fs::File::create(&huge)
            .unwrap()
            .set_len(3 << 30)
            .unwrap();
        assert_eq!(read_image(&huge), Err(too_large()));
        let small = dir.join("small.png");
        image::RgbaImage::from_pixel(30, 10, image::Rgba([1, 2, 3, 128]))
            .save(&small)
            .unwrap();
        let ctx = egui::Context::default();
        let picture = answer(load(&ctx, ImageFile::Path(small)))
            .expect("loaded")
            .picture;
        assert_eq!((picture.full.width(), picture.full.height()), (30, 10));
        assert_eq!(picture.preview.resolution(), [30, 10]);
        assert_eq!(
            answer(load(&ctx, ImageFile::Path(huge))).err(),
            Some(too_large())
        );
        assert_eq!(
            answer(load(&ctx, ImageFile::Bytes(b"nope".to_vec()))).err(),
            Some(unreadable())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A large photo is previewed at most 1024 px on its longer side; the
    /// upload is rendered from the whole of it.
    #[test]
    fn the_preview_is_small_and_the_source_whole() {
        let ctx = egui::Context::default();
        let img = image::RgbaImage::from_pixel(3000, 1500, RED);
        let picture = answer(load(&ctx, ImageFile::Bytes(png(img))))
            .expect("loaded")
            .picture;
        assert_eq!(picture.preview.resolution(), [1024, 512]);
        assert_eq!((picture.full.width(), picture.full.height()), (3000, 1500));
    }

    /// A phone photo stored on its side (EXIF orientation 6, "turn 90°
    /// clockwise") reaches the dialog upright.
    #[test]
    fn a_photo_is_turned_upright_by_its_exif_orientation() {
        // Red on the left half: turned clockwise, the red is on top.
        let img = image::RgbImage::from_fn(32, 16, |x, _| {
            if x < 16 {
                image::Rgb([220, 20, 20])
            } else {
                image::Rgb([20, 20, 220])
            }
        });
        // A big-endian TIFF block with one entry: 0x0112 Orientation = 6.
        let exif = [
            b'M', b'M', 0, 42, 0, 0, 0, 8, // header, first directory at 8
            0, 1, // one entry
            0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, // SHORT 6
            0, 0, 0, 0, // no next directory
        ];
        let mut jpeg = std::io::Cursor::new(Vec::new());
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95);
        image::ImageEncoder::set_exif_metadata(&mut encoder, exif.to_vec()).unwrap();
        encoder.encode_image(&img).unwrap();
        let ctx = egui::Context::default();
        let picture = answer(load(&ctx, ImageFile::Bytes(jpeg.into_inner())))
            .expect("loaded")
            .picture;
        assert_eq!((picture.full.width(), picture.full.height()), (16, 32));
        let upright = picture.full.to_rgb8();
        assert!(
            reddish(*upright.get_pixel(8, 4)),
            "{:?}",
            upright.get_pixel(8, 4)
        );
        assert!(
            !reddish(*upright.get_pixel(8, 28)),
            "{:?}",
            upright.get_pixel(8, 28)
        );
    }

    /// GEL-911: the thumb of a choice moves to the one just taken, and is
    /// there at once under reduced motion.
    #[test]
    fn the_thumb_moves_to_the_choice_just_taken() {
        use crate::screens::settings::prefs::{self, Motion};
        use egui_kittest::kittest::Queryable;
        for (motion, moves) in [(Motion::Full, true), (Motion::Reduce, false)] {
            let _config = crate::platform::paths::testing::TempConfig::new("segments-thumb");
            let frame = egui_kittest::Harness::builder().with_step_dt(1.0 / 60.0);
            let mut h = frame.build_ui_state(
                |ui, at: &mut usize| {
                    crate::fonts::install(ui.ctx());
                    if let Some(i) = choice_row(ui, "thumb", "Reihe", &["Eins", "Zwei"], *at) {
                        *at = i;
                    }
                },
                0,
            );
            prefs::update(&h.ctx, |p| p.motion = motion);
            h.run_steps(20);
            let thumb = |h: &egui_kittest::Harness<'_, usize>| {
                let fill = raised(&Theme::of(&h.ctx)).1;
                let shapes = &h.output().shapes;
                let mut lefts = shapes.iter().filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(r) if r.fill == fill => Some(r.rect.left()),
                    _ => None,
                });
                lefts.next_back().expect("the thumb")
            };
            let start = thumb(&h);
            let to = h.get_by_label("Zwei").rect().left();
            h.get_by_label("Zwei").click();
            let mut seen = Vec::new();
            for _ in 0..20 {
                h.step();
                seen.push(thumb(&h));
            }
            assert_eq!(*h.state(), 1);
            assert!((seen[19] - to).abs() < 1.0, "{seen:?} to {to}");
            let between = seen.iter().any(|x| *x > start + 1.0 && *x < to - 1.0);
            assert_eq!(between, moves, "{seen:?}");
        }
    }

    /// GEL-911: the pointer catches on a slider's mark, the arrow keys do
    /// not.
    #[test]
    fn the_pointer_catches_on_a_sliders_mark() {
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::new_ui_state(
            |ui, value: &mut f64| {
                crate::fonts::install(ui.ctx());
                let range = (0.0, 200.0, 1.0);
                slider_marked(
                    ui,
                    "marked",
                    ("Regler", "100 %"),
                    value,
                    range,
                    100.0,
                    false,
                );
            },
            40.0,
        );
        h.run();
        let rect = h.get_by_label("Regler").rect();
        let press = |h: &mut egui_kittest::Harness<'_, f64>, pos: Pos2| {
            h.hover_at(pos);
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                h.run_steps(2);
            }
        };
        press(&mut h, rect.center() + vec2(5.0, 0.0));
        assert_eq!(*h.state(), 100.0);
        press(&mut h, rect.center() + vec2(12.0, 0.0));
        assert!(*h.state() > 100.0, "past the mark");
        press(&mut h, rect.center());
        h.get_by_label("Regler").focus();
        h.run_steps(2);
        h.key_press(egui::Key::ArrowRight);
        h.run_steps(2);
        assert_eq!(*h.state(), 101.0);
    }

    /// GEL-911: what a fold at the foot of a page holds comes into view when
    /// it opens.
    #[test]
    fn a_fold_opened_at_the_foot_shows_what_it_holds() {
        use egui_kittest::kittest::Queryable;
        let size = vec2(480.0, 300.0);
        let mut h = egui_kittest::Harness::builder()
            .with_size(size)
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(240.0);
                    fold(ui, "foot", "Mehr", |ui| {
                        let mut on = false;
                        switch_row(ui, "inside", "Schalter", &mut on, false);
                    });
                    ui.add_space(20.0);
                });
            });
        h.run_steps(4);
        h.get_by_label("Mehr").click();
        h.run_steps(40);
        let inside = h
            .get_by_role_and_label(egui::accesskit::Role::Switch, "Schalter")
            .rect();
        assert!(
            Rect::from_min_size(Pos2::ZERO, size).contains_rect(inside),
            "{inside:?}"
        );
    }
}
