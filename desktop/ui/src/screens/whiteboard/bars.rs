//! The floating bars at the bottom of the whiteboard: the tools with colour
//! and stroke, and the zoom (web/src/whiteboard/Tools.tsx, ui-whiteboard
//! §2).

use egui::{
    Color32, Id, Key, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use gelabber_client::{BoardColor, BoardSize, Client};
use gelabber_i18n::whiteboard as texts;

use super::{Focus, Page, Rights, Tool, shapes};
use crate::icons::Icon;
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::{IconButton, announce, focus_ring, keyboard_focus};

const TOOLS: [(Tool, Key, Icon); 6] = [
    (Tool::Move, Key::V, Icon::Move),
    (Tool::Pen, Key::P, Icon::Pen),
    (Tool::Note, Key::N, Icon::Note),
    (Tool::Rect, Key::R, Icon::Rectangle),
    (Tool::Arrow, Key::A, Icon::ArrowTool),
    (Tool::Eraser, Key::E, Icon::Eraser),
];
/// `.whiteboard-bars`: 12 from the board's edges, 8 between two bars.
const EDGE: f32 = 12.0;
const GAP: f32 = 8.0;
/// Up to here the zoom goes over the tools, and those show only what the
/// tool in the hand has a use for.
const STACKED: f32 = 960.0;
/// `.whiteboard-bar`: a 1px border and 5 around buttons of 32.
const PAD: f32 = 6.0;
const BUTTON: f32 = 32.0;
const BUTTON_GAP: f32 = 2.0;
const GROUP_GAP: f32 = 12.0;
const ROW_GAP: f32 = 4.0;
const PERCENT: f32 = 52.0;

pub fn tool_for(key: Key) -> Option<Tool> {
    let tool = TOOLS.iter().find(|(_, own, _)| *own == key);
    tool.map(|(tool, ..)| *tool)
}

fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Move => texts::tool_move(),
        Tool::Pen => texts::tool_pen(),
        Tool::Note => texts::tool_note(),
        Tool::Rect => texts::tool_rect(),
        Tool::Arrow => texts::tool_arrow(),
        Tool::Eraser => texts::tool_eraser(),
    }
}

fn color_name(color: BoardColor) -> &'static str {
    match color {
        BoardColor::Text => texts::color_text(),
        BoardColor::Accent => texts::color_accent(),
        BoardColor::Red => texts::color_red(),
        BoardColor::Amber => texts::color_amber(),
        BoardColor::Green => texts::color_green(),
        BoardColor::Blue => texts::color_blue(),
        BoardColor::Violet => texts::color_violet(),
    }
}

fn size_name(size: BoardSize) -> &'static str {
    match size {
        BoardSize::S => texts::size_s(),
        BoardSize::M => texts::size_m(),
        BoardSize::L => texts::size_l(),
    }
}

pub fn show(
    ui: &mut Ui,
    client: &Client,
    theme: &Theme,
    area: Rect,
    rights: &Rights,
    page: &mut Page,
) {
    let tools = tools(ui, client, theme, area, rights, page);
    let mut top = tools.top();
    if page.scene.full && !rights.held {
        top = notice(ui, theme, area, top - GAP).top();
    }
    let bottom = if area.width() > STACKED {
        area.bottom() - EDGE
    } else {
        top - GAP
    };
    let zoom = zoom(ui, theme, area, bottom, page);
    // Toasts and the floating Live stay over the bars.
    let bars = Rect::from_min_max(
        pos2(area.left() + EDGE, top.min(zoom.top())),
        pos2(area.right() - EDGE, tools.bottom()),
    );
    crate::toasts::set_anchor(ui.ctx(), bars);
    page.covered = bars.height();
}

/// Where each button of `groups` goes in rows at most `max` wide, each row
/// in the middle, and how large it all is.
fn flow(groups: &[usize], max: f32) -> (Vec<Rect>, Vec2) {
    let width = |count: usize| count as f32 * (BUTTON + BUTTON_GAP) - BUTTON_GAP;
    let fit = (((max + BUTTON_GAP) / (BUTTON + BUTTON_GAP)) as usize).max(1);
    let mut rows: Vec<(f32, Vec<usize>)> = Vec::new();
    for &group in groups {
        let mut left = group;
        while left > 0 {
            let count = left.min(fit);
            left -= count;
            let more = GROUP_GAP + width(count);
            match rows.last_mut() {
                Some((row, counts)) if count == group && *row + more <= max => {
                    *row += more;
                    counts.push(count);
                }
                _ => rows.push((width(count), vec![count])),
            }
        }
    }
    let widest = rows.iter().map(|(width, _)| *width).fold(0.0, f32::max);
    let mut places = Vec::new();
    for (n, (row, counts)) in rows.iter().enumerate() {
        let mut at = pos2((widest - row) / 2.0, n as f32 * (BUTTON + ROW_GAP));
        for count in counts {
            for _ in 0..*count {
                places.push(Rect::from_min_size(at, Vec2::splat(BUTTON)));
                at.x += BUTTON + BUTTON_GAP;
            }
            at.x += GROUP_GAP - BUTTON_GAP;
        }
    }
    let height = rows.len() as f32 * (BUTTON + ROW_GAP) - ROW_GAP;
    (places, vec2(widest, height))
}

/// The bar's surface: a press on it is none on the board.
fn frame(ui: &Ui, theme: &Theme, rect: Rect, name: &str) {
    let id = Id::unique(("gelabber-whiteboard-bar", name));
    let response = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
    announce(&response, Role::Toolbar, name);
    let radius = corner(theme.radius.lg);
    ui.painter().add(theme.shadow_1.as_shape(rect, radius));
    ui.painter().rect(
        rect,
        radius,
        theme.c.elevated,
        Stroke::new(1.0, theme.c.border),
        StrokeKind::Inside,
    );
}

fn tools(
    ui: &mut Ui,
    client: &Client,
    theme: &Theme,
    area: Rect,
    rights: &Rights,
    page: &mut Page,
) -> Rect {
    let max = (area.width() - 2.0 * (EDGE + PAD)).max(BUTTON);
    let now = page.tool_now(rights.held);
    let all = area.width() > STACKED;
    let colors = if all || now.draws() {
        &BoardColor::ALL[..]
    } else {
        &[]
    };
    let sizes = if all || now.strokes() {
        &BoardSize::ALL[..]
    } else {
        &[]
    };
    let tools = if rights.held { &TOOLS[..1] } else { &TOOLS };
    let reason = rights.reason.as_deref().map(|reason| {
        let room = (max - BUTTON - GROUP_GAP - 8.0).max(80.0);
        Block::wrapped(ui, reason, text::UI, theme.c.muted, room)
    });
    let (places, mut size) = match rights.held {
        true => flow(&[1], max),
        false => flow(&[TOOLS.len(), colors.len(), sizes.len(), 1], max),
    };
    if let Some(reason) = &reason {
        size.x += GROUP_GAP + reason.width() + 8.0;
        size.y = size.y.max(reason.height());
    }
    let size = size + Vec2::splat(2.0 * PAD);
    let min = pos2(
        (area.center().x - size.x / 2.0).round(),
        area.bottom() - EDGE - size.y,
    );
    let rect = Rect::from_min_size(min, size);
    frame(ui, theme, rect, texts::tools());
    let origin = min.to_vec2() + Vec2::splat(PAD);
    let mut places = places.into_iter().map(|place| place.translate(origin));
    let mut next = || places.next().unwrap_or(Rect::NOTHING);

    for (tool, key, icon) in tools {
        let name = tool_name(*tool);
        let title = format!("{name} ({})", key.symbol_or_name());
        let off = page.scene.full && tool.draws();
        let button = IconButton::new(*icon, name)
            .title(&title)
            .icon_size(18.0)
            .pressed(now == *tool)
            .disabled(off)
            .at(next());
        let button = ui.add(button);
        button.widget_info(|| egui::WidgetInfo::selected(Role::Button, !off, now == *tool, name));
        if *tool == Tool::Note && page.focus == Some(Focus::NoteTool) {
            page.focus = None;
            button.request_focus();
        }
        if button.clicked() {
            page.tool = *tool;
            // With Enter, Space or a screen reader.
            if *tool == Tool::Note && !button.clicked_by(egui::PointerButton::Primary) {
                page.new_note_in_middle(area);
            }
        }
    }
    if let Some(reason) = reason {
        let at = pos2(
            rect.left() + PAD + BUTTON + GROUP_GAP,
            rect.center().y - reason.height() / 2.0,
        );
        reason.paint(ui.painter(), at);
        let id = Id::unique("gelabber-whiteboard-reason");
        let line = ui.interact(Rect::from_min_size(at, reason.size()), id, Sense::hover());
        announce(
            &line,
            Role::Label,
            rights.reason.as_deref().unwrap_or_default(),
        );
    }
    if rights.held {
        return rect;
    }
    for &color in colors {
        let ink = shapes::color(theme, color);
        let on = page.color == color;
        let name = (texts::colors(), color_name(color));
        let swatch = choice(ui, theme, next(), name, on, false, |ui, at| {
            ui.painter().circle(at, 9.0, ink, Stroke::NONE);
            let ring = Stroke::new(1.0, theme.c.border);
            ui.painter().circle_stroke(at, 8.5, ring);
        });
        if swatch.clicked() {
            page.color = color;
        }
    }
    for &size in sizes {
        let disabled = !now.strokes();
        let on = page.size == size;
        let ink = match (disabled, on) {
            (_, true) => theme.c.text,
            (true, false) => theme.c.subtle,
            (false, false) => theme.c.muted,
        };
        let name = (texts::sizes(), size_name(size));
        let stroke = choice(ui, theme, next(), name, on, disabled, |ui, at| {
            let line = Rect::from_center_size(at, vec2(18.0, size.stroke()));
            ui.painter()
                .rect_filled(line, corner(theme.radius.full), ink);
        });
        if stroke.clicked() {
            page.size = size;
        }
    }
    let undo = texts::undo();
    let title = format!("{undo} ({})", undo_keys(ui));
    let button = IconButton::new(Icon::Undo, undo)
        .title(&title)
        .icon_size(18.0)
        .disabled(page.history.is_empty())
        .at(next());
    if ui.add(button).clicked() {
        page.undo(client);
    }
    rect
}

fn undo_keys(ui: &Ui) -> String {
    let keys = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Z);
    ui.ctx().format_shortcut(&keys)
}

/// A colour or a stroke to choose (`.whiteboard-swatch`,
/// `.whiteboard-stroke`), with what it is one of: the chosen one has a frame.
fn choice(
    ui: &mut Ui,
    theme: &Theme,
    rect: Rect,
    (group, name): (&str, &str),
    on: bool,
    disabled: bool,
    paint: impl FnOnce(&Ui, Pos2),
) -> Response {
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click()
    };
    let label = format!("{group}: {name}");
    let id = Id::unique(("gelabber-whiteboard-choice", &label));
    let response = ui.interact(rect, id, sense).on_hover_text(name);
    response.widget_info(|| egui::WidgetInfo::selected(Role::Button, !disabled, on, &label));
    let fill = if on || !disabled && response.hovered() {
        theme.c.hover
    } else {
        Color32::TRANSPARENT
    };
    let border = if on {
        theme.c.text
    } else {
        Color32::TRANSPARENT
    };
    let radius = corner(theme.radius.sm);
    ui.painter().rect(
        rect,
        radius,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    paint(ui, rect.center());
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(ui.painter(), rect, theme.radius.sm, theme);
    }
    if !disabled && response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// "Das Whiteboard ist voll. …" over the tools.
fn notice(ui: &Ui, theme: &Theme, area: Rect, bottom: f32) -> Rect {
    let room = area.width() - 2.0 * EDGE - 26.0;
    let words = Block::wrapped(ui, texts::full(), text::UI, theme.c.text, room.max(80.0));
    let size = words.size() + vec2(26.0, 18.0);
    let min = pos2((area.center().x - size.x / 2.0).round(), bottom - size.y);
    let rect = Rect::from_min_size(min, size);
    let radius = corner(theme.radius.lg);
    ui.painter().add(theme.shadow_1.as_shape(rect, radius));
    let border = Stroke::new(1.0, theme.c.border);
    ui.painter()
        .rect(rect, radius, theme.c.elevated, border, StrokeKind::Inside);
    words.paint(ui.painter(), min + vec2(13.0, 9.0));
    let id = Id::unique("gelabber-whiteboard-full");
    let response = ui.interact(rect, id, Sense::CLICK | Sense::DRAG);
    announce(&response, Role::Status, texts::full());
    rect
}

fn zoom(ui: &mut Ui, theme: &Theme, area: Rect, bottom: f32, page: &mut Page) -> Rect {
    let inner = 3.0 * (BUTTON + BUTTON_GAP) + PERCENT;
    let size = vec2(inner + 2.0 * PAD, BUTTON + 2.0 * PAD);
    let min = pos2(area.right() - EDGE - size.x, bottom - size.y);
    let rect = Rect::from_min_size(min, size);
    let Some(view) = page.view else { return rect };
    frame(ui, theme, rect, texts::zoom());
    let mut x = min.x + PAD;
    let mut next = |width: f32| {
        let at = pos2(x, min.y + PAD);
        x += width + BUTTON_GAP;
        Rect::from_min_size(at, vec2(width, BUTTON))
    };
    if ui
        .add(IconButton::new(Icon::Minus, texts::zoom_out()).at(next(BUTTON)))
        .clicked()
    {
        page.zoom_around(view.step(false), area);
    }
    let percent = (view.scale * 100.0).round() as i32;
    let at = next(PERCENT);
    let id = Id::unique("gelabber-whiteboard-percent");
    let response = crate::screens::shell::common::click(ui, at, id);
    announce(&response, Role::Button, &texts::zoom_reset(percent));
    if response.hovered() {
        ui.painter()
            .rect_filled(at, corner(theme.radius.sm), theme.c.hover);
    }
    let value = Block::single(ui, &texts::percent(percent), text::UI, theme.c.text);
    value.paint(ui.painter(), at.center() - value.size() / 2.0);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(ui.painter(), at, theme.radius.sm, theme);
    }
    if response.clicked() {
        page.zoom_around(1.0, area);
    }
    if ui
        .add(IconButton::new(Icon::Plus, texts::zoom_in()).at(next(BUTTON)))
        .clicked()
    {
        page.zoom_around(view.step(true), area);
    }
    if ui
        .add(IconButton::new(Icon::Fit, texts::show_all()).at(next(BUTTON)))
        .clicked()
    {
        page.show_all(area);
    }
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_wrap_where_they_have_no_room() {
        let groups = [6, 7, 3, 1];
        let (wide, size) = flow(&groups, 800.0);
        assert_eq!((wide.len(), size.y), (17, 32.0));
        for max in [32.0, 150.0, 240.0, 460.0] {
            let (places, size) = flow(&groups, max);
            assert_eq!(places.len(), 17);
            assert!(size.x <= max && size.y > 32.0, "{max}: {size:?}");
            for (n, one) in places.iter().enumerate() {
                assert!(one.left() >= 0.0 && one.right() <= size.x + 0.01);
                assert!(
                    places[n + 1..]
                        .iter()
                        .all(|other| !one.shrink(1.0).intersects(*other))
                );
            }
        }
    }
}
