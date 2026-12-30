//! A settings page opened at one of its sections or settings by its
//! address, such as `/settings/media#output`: scrolled into view, with the
//! focus there, and lit for a moment. What an address names is in
//! `search::SETTINGS`; the pages hand every heading and row they draw to
//! [`heading`] or [`row`], which know it by its name.

use egui::{Align, Context, Event, Id, Rect, Response, Sense, Ui};

use super::controls;
use super::pages::Page;
use super::search::{self, Setting};
use crate::theme::{Theme, corner, motion, space};

/// What the address names, until the reader takes over.
#[derive(Clone, Copy)]
struct Arrival {
    to: &'static Setting,
    /// The frame the page was drawn in last: after a gap it is opened anew.
    seen: u64,
    /// The page's top, which scrolls with it.
    origin: f32,
    /// Once it was drawn: the first frame and its time, and how far down the
    /// page it stood last.
    drawn: Option<Drawn>,
    /// The reader scrolls or types: the page no longer moves by itself.
    done: bool,
}

#[derive(Clone, Copy)]
struct Drawn {
    first: u64,
    /// The last frame it was drawn in: a second thing of that name in the
    /// same frame is not it.
    last: u64,
    since: f64,
    down: f32,
}

fn arrival_id() -> Id {
    Id::unique("gelabber-settings-section")
}

/// The page lays itself out over a few frames.
const SETTLING: u64 = 4;

/// How long what was looked for stays lit, and how much of that it fades.
const LIT: f64 = 0.9;
const FADE: f64 = 0.4;

/// Reads the address before `page` draws into `ui`.
pub(super) fn follow(ui: &Ui, page: Page, part: &str) {
    let ctx = ui.ctx();
    let origin = ui.min_rect().top();
    let seen = ctx.cumulative_frame_nr();
    let acted = ctx.input(|i| i.events.iter().any(takes_over));
    let to = search::setting(page, part);
    let here =
        arrival(ctx).filter(|a| to.is_some_and(|to| std::ptr::eq(a.to, to)) && seen <= a.seen + 1);
    let next = to.map(|to| Arrival {
        to,
        seen,
        origin,
        drawn: here.and_then(|a| a.drawn),
        done: here.is_some_and(|a| a.done || acted),
    });
    keep(ctx, next);
}

fn arrival(ctx: &Context) -> Option<Arrival> {
    ctx.data(|d| d.get_temp::<Option<Arrival>>(arrival_id()))
        .flatten()
}

fn keep(ctx: &Context, arrival: Option<Arrival>) {
    ctx.data_mut(|d| d.insert_temp(arrival_id(), arrival));
}

fn takes_over(event: &Event) -> bool {
    matches!(
        event,
        Event::Key { pressed: true, .. }
            | Event::PointerButton { pressed: true, .. }
            | Event::MouseWheel { .. }
            | Event::Touch { .. }
    )
}

/// The same address was asked for again: it opens there again.
pub(super) fn again(ctx: &Context) {
    keep(ctx, None);
}

/// Whether the address leads to `key` or to a setting folded away in it, and
/// the reader has not gone on.
pub(super) fn wanted(ctx: &Context, key: &str) -> bool {
    arrival(ctx).is_some_and(|a| !a.done && (a.to.key == key || a.to.within == Some(key)))
}

/// Whether the address leads to what is called `title`, on the page drawn in
/// this frame.
fn leads_to(ctx: &Context, title: &str) -> Option<Arrival> {
    let now = ctx.cumulative_frame_nr();
    arrival(ctx).filter(|a| {
        a.seen == now && (a.to.name)() == title && a.drawn.is_none_or(|d| d.last != now)
    })
}

/// Brings `rect` to the top of the view while the address leads there, also
/// when what loads above it moves it, and lights it behind what is painted
/// next. Returns whether it takes the focus in this frame.
fn arrive(ui: &Ui, arrival: Arrival, rect: Rect) -> bool {
    let ctx = ui.ctx();
    let now = ctx.cumulative_frame_nr();
    let time = ctx.input(|i| i.time);
    let down = rect.top() - arrival.origin;
    let (first, since) = arrival.drawn.map_or((now, time), |d| (d.first, d.since));
    let settling = now <= first + SETTLING;
    let moved = arrival.drawn.is_some_and(|d| (d.down - down).abs() > 0.5);
    if !arrival.done && (settling || moved) {
        // Not under the page's upper edge.
        let mut view = rect;
        view.min.y -= space::S4;
        ui.scroll_to_rect(view, Some(Align::Min));
    }
    let drawn = Drawn {
        first,
        last: now,
        since,
        down,
    };
    keep(
        ctx,
        Some(Arrival {
            drawn: Some(drawn),
            ..arrival
        }),
    );
    light(ui, rect, time - since);
    let takes = !arrival.done && settling;
    if takes {
        ctx.request_repaint();
    }
    takes
}

/// The mark behind what the reader looked for; without motion it is there,
/// then gone.
fn light(ui: &Ui, rect: Rect, age: f64) {
    if age >= LIT {
        return;
    }
    let ctx = ui.ctx();
    let left = LIT - age;
    let shown = if motion::reduced(ctx) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        1.0
    } else {
        ctx.request_repaint();
        (left / FADE).min(1.0)
    };
    let theme = Theme::of(ctx);
    ui.painter().rect_filled(
        rect.expand2(egui::vec2(space::S3, 0.0)),
        corner(theme.radius.sm),
        theme.c.selected.gamma_multiply(shown as f32),
    );
}

/// The heading `title`, painted at `rect` after this call. Like a
/// `tabindex="-1"`, Tab does not stop at it.
pub(super) fn heading(ui: &Ui, rect: Rect, title: &str) {
    let ctx = ui.ctx();
    let id = heading_id(ctx, title);
    let takes = leads_to(ctx, title).is_some_and(|a| arrive(ui, a, rect));
    let focusable = takes || ctx.memory(|m| m.has_focus(id));
    let sense = if focusable {
        Sense::focusable_noninteractive()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, title));
    if takes {
        response.request_focus();
    }
    focused(ui, &response);
}

/// Where the heading `title` has the focus.
pub(super) fn heading_id(ctx: &Context, title: &str) -> Id {
    controls::scoped(ctx, Id::unique(("gelabber-settings-heading", title)))
}

/// The row of the setting `title` at `rect`, before it paints itself. While
/// the address leads there, the next Tab is the row's first control.
pub(super) fn row(ui: &Ui, rect: Rect, title: &str) {
    let ctx = ui.ctx();
    let id = ui.scope_id().with(("gelabber-settings-row", title));
    let takes = leads_to(ctx, title).is_some_and(|a| arrive(ui, a, rect));
    if !takes && !ctx.memory(|m| m.has_focus(id)) {
        return;
    }
    let response = ui.interact(rect, id, Sense::focusable_noninteractive());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, title));
    if takes {
        response.request_focus();
    }
    focused(ui, &response);
}

/// [`row`] where the whole row is the button: it takes the focus itself.
pub(super) fn button(ui: &Ui, response: &Response, title: &str) {
    if leads_to(ui.ctx(), title).is_some_and(|a| arrive(ui, a, response.rect)) {
        response.request_focus();
    }
}

fn focused(ui: &Ui, response: &Response) {
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        crate::widgets::focus_ring(ui.painter(), response.rect, theme.radius.sm, &theme);
    }
}

/// Whether what the address names was drawn.
#[cfg(test)]
pub(super) fn arrived(ctx: &Context) -> bool {
    shown(ctx).is_some()
}

/// The setting the address names, once it was drawn.
#[cfg(test)]
pub(super) fn shown(ctx: &Context) -> Option<&'static Setting> {
    arrival(ctx).filter(|a| a.drawn.is_some()).map(|a| a.to)
}
