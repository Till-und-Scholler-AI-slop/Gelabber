//! Formatting of the text selected in the composer and the edit field
//! (web components/useFormatting.tsx, GEL-333): Strg/⌘+B, +I and +U, and
//! the bar with all formats above the selection.

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::{TextEditOutput, TextEditState};
use egui::{Context, Id, Key, Modifiers, Rect, Sense, StrokeKind, Ui, pos2, vec2};
use gelabber_i18n::chat as texts;

use super::formatting::{Draft, Format};
use crate::icons::{self, Icon};
use crate::shortcuts::System;
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};

/// `.lr-format-buttons button`, with 1px between two.
const BUTTON: f32 = 28.0;
/// `.lr-format-float`: 1px border, 3px padding.
const EDGE: f32 = 4.0;
/// The room between the bar and the line it stands above.
const GAP: f32 = 6.0;

const KEYS: [(Key, Format); 3] = [
    (Key::B, Format::Bold),
    (Key::I, Format::Italic),
    (Key::U, Format::Underline),
];

fn look(format: Format) -> (Icon, &'static str) {
    match format {
        Format::Bold => (Icon::Bold, texts::format_bold()),
        Format::Italic => (Icon::Italic, texts::format_italic()),
        Format::Underline => (Icon::Underline, texts::format_underline()),
        Format::Strike => (Icon::Strike, texts::format_strike()),
        Format::Spoiler => (Icon::Spoiler, texts::format_spoiler()),
        Format::Code => (Icon::Code, texts::format_code()),
        Format::Quote => (Icon::Quote, texts::format_quote()),
    }
}

/// The draft with what the field `id` last had selected.
fn selection(ctx: &Context, id: Id, text: &str) -> Option<Draft> {
    let range = TextEditState::load(ctx, id)?.cursor.char_range()?;
    let [start, end] = range.sorted_cursors().map(|cursor| cursor.index.0);
    (start < end).then(|| Draft::new(text, start, end))
}

fn apply(ctx: &Context, id: Id, text: &mut String, draft: &Draft, format: Format) {
    let next = draft.toggled(format);
    *text = next.text();
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(next.start),
        CCursor::new(next.end),
    )));
    state.store(ctx, id);
}

fn message_field() -> Id {
    Id::unique("gelabber-message-field")
}

/// Whether text is selected in the message field that has the keyboard:
/// Strg/⌘+I then formats it instead of opening the inbox.
pub fn takes_italic(ctx: &Context) -> bool {
    let focused = ctx.memory(|m| m.focused());
    let field = ctx.data(|d| d.get_temp::<Id>(message_field()));
    focused.filter(|id| field == Some(*id)).is_some_and(|id| {
        TextEditState::load(ctx, id)
            .and_then(|state| state.cursor.char_range())
            .is_some_and(|range| !range.is_empty())
    })
}

/// The format of a key press.
pub fn format_key(key: Key, held: Modifiers) -> Option<Format> {
    let (_, format) = KEYS.iter().find(|(k, _)| *k == key)?;
    (held.command && !held.alt && !held.shift).then_some(*format)
}

/// The shortcuts of the focused field `id`, before it sees its keys: egui's
/// own Strg+U deletes the line.
pub fn keys(ctx: &Context, id: Id, text: &mut String) {
    ctx.data_mut(|d| d.insert_temp(message_field(), id));
    let mut pressed = Vec::new();
    ctx.input_mut(|i| {
        i.events.retain(|event| {
            let egui::Event::Key {
                key,
                modifiers: m,
                pressed: true,
                ..
            } = event
            else {
                return true;
            };
            let format = format_key(*key, *m);
            pressed.extend(format);
            format.is_none()
        });
    });
    for format in pressed {
        if let Some(draft) = selection(ctx, id, text) {
            apply(ctx, id, text, &draft, format);
        }
    }
}

/// The bar as it was last drawn, and the selection it stands for: egui
/// drops a field's selection with its focus.
#[derive(Clone, Copy)]
struct Open {
    rect: Rect,
    start: usize,
    end: usize,
}

/// The bar above the text selected in the field `id`, which was just drawn
/// in `field`. It stays while it is used itself.
pub fn show(ui: &Ui, id: Id, field: Rect, output: &TextEditOutput, text: &mut String) {
    let ctx = ui.ctx();
    let bar = id.with("format");
    let used = ctx.data(|d| d.get_temp::<Open>(bar)).filter(|open| {
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        let focused = ctx.memory(|m| m.focused());
        pointer.is_some_and(|pos| open.rect.contains(pos))
            || Format::ALL.iter().any(|f| focused == Some(bar.with(f)))
    });
    let draft = if output.response.has_focus() {
        selection(ctx, id, text)
    } else {
        used.map(|open| Draft::new(text, open.start, open.end))
    };
    let Some(draft) = draft.filter(Draft::selects_text) else {
        ctx.data_mut(|d| d.remove::<Open>(bar));
        return;
    };
    // A press on the bar leaves the keyboard in the field.
    if used.is_some() && ctx.input(|i| i.pointer.any_pressed()) {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    let count = Format::ALL.len() as f32;
    let size = vec2(
        count * BUTTON + (count - 1.0) + 2.0 * EDGE,
        BUTTON + 2.0 * EDGE,
    );
    let caret = output.galley.pos_from_cursor(CCursor::new(draft.start));
    let line = caret.translate(output.galley_pos.to_vec2());
    let top = line.top().clamp(field.top(), field.bottom());
    if !ui.clip_rect().y_range().contains(top) {
        return;
    }
    let rect = Rect::from_min_size(
        pos2(
            line.left().min(field.right() - size.x).max(field.left()),
            top - GAP - size.y,
        ),
        size,
    );
    let (start, end) = (draft.start, draft.end);
    ctx.data_mut(|d| d.insert_temp(bar, Open { rect, start, end }));
    let picked = egui::Area::new(bar.with("area"))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, |ui| buttons(ui, bar, &draft))
        .inner;
    if let Some(format) = picked {
        apply(ctx, id, text, &draft, format);
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

fn buttons(ui: &mut Ui, bar: Id, draft: &Draft) -> Option<Format> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let count = Format::ALL.len() as f32;
    let (rect, _) = ui.allocate_exact_size(
        vec2(
            count * BUTTON + (count - 1.0) + 2.0 * EDGE,
            BUTTON + 2.0 * EDGE,
        ),
        Sense::hover(),
    );
    ui.painter()
        .add(theme.shadow_1.as_shape(rect, corner(theme.radius.sm)));
    ui.painter().rect(
        rect,
        corner(theme.radius.sm),
        c.elevated,
        crate::widgets::line(ui.ctx(), c.border),
        StrokeKind::Inside,
    );
    let mut picked = None;
    for (n, format) in Format::ALL.into_iter().enumerate() {
        let at = pos2(
            rect.left() + EDGE + n as f32 * (BUTTON + 1.0),
            rect.top() + EDGE,
        );
        let r = Rect::from_min_size(at, vec2(BUTTON, BUTTON));
        let (icon, name) = look(format);
        let on = draft.has(format);
        let response = ui.interact(r, bar.with(format), Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
        let color = if on {
            let fill = c.selected;
            ui.painter().rect_filled(r, corner(theme.radius.sm), fill);
            c.text
        } else if response.hovered() {
            ui.painter()
                .rect_filled(r, corner(theme.radius.sm), c.hover);
            c.text
        } else {
            c.muted
        };
        icons::paint_centered(ui.painter(), icon, r, 16.0, color);
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), r, theme.radius.sm, &theme);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let key = KEYS.iter().find(|(_, f)| *f == format);
        let tip = match key {
            Some((key, _)) => {
                let system = System::current();
                let held = system.mods(egui::Modifiers::COMMAND);
                format!("{name} ({})", system.written(held, system.printed(*key)))
            }
            None => name.to_owned(),
        };
        Tooltip::new(&tip).on_hover(&response, Side::Above);
        if response.clicked() {
            picked = Some(format);
        }
    }
    picked
}
