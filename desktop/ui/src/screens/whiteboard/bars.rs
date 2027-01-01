//! The floating bars at the bottom of the whiteboard: the tools, over the
//! one in the hand the colours and strokes it draws with, and the zoom.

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
/// Lower than this the board has no room for the zoom's bar: the wheel, the
/// trackpad, + and - zoom there.
const ZOOM_MIN: f32 = 240.0;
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
    let (tools, in_hand) = tools(ui, client, theme, area, rights, page);
    let mut top = tools.top();
    // The zoom stands beside the tools where both fit, else over them.
    let width = zoom_width();
    let beside = area.right() - EDGE - width - GAP >= tools.right();
    let zoom = (area.height() >= ZOOM_MIN).then(|| {
        let bottom = if beside {
            area.bottom() - EDGE
        } else {
            top - GAP
        };
        zoom(ui, theme, area, bottom, page)
    });
    if let Some(zoom) = zoom.filter(|_| !beside) {
        top = zoom.top();
    }
    page.covered = area.bottom() - top;
    if page.scene.full && !page.scene.partial && !rights.held {
        top = notice(ui, theme, area, top - GAP).top();
    }
    if let Some(tool) = in_hand {
        top = top.min(drawn_with(ui, theme, area, tool, top - GAP, page).top());
    }
    // Toasts and the floating Live stay over the bars.
    let bars = Rect::from_min_max(
        pos2(area.left() + EDGE, top),
        pos2(area.right() - EDGE, tools.bottom()),
    );
    crate::toasts::set_anchor(ui.ctx(), bars);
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
) -> (Rect, Option<Rect>) {
    let max = (area.width() - 2.0 * (EDGE + PAD)).max(BUTTON);
    let now = page.tool_now(rights.held);
    let mut in_hand = None;
    let tools = if rights.held { &TOOLS[..1] } else { &TOOLS };
    let reason = rights.reason.as_deref().map(|reason| {
        let room = (max - BUTTON - GROUP_GAP - 8.0).max(80.0);
        Block::wrapped(ui, reason, text::UI, theme.c.muted, room)
    });
    let (places, mut size) = match rights.held {
        true => flow(&[1], max),
        false => flow(&[TOOLS.len(), 2], max),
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
        if now == *tool && now.draws() {
            in_hand = Some(button.rect);
        }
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
        return (rect, None);
    }
    let steps = [
        (texts::undo(), undo_keys(ui), page.history.can_undo()),
        (texts::redo(), redo_keys(ui), page.history.can_redo()),
    ];
    for (i, (name, keys, there)) in steps.into_iter().enumerate() {
        let title = format!("{name} ({keys})");
        let button = IconButton::new(Icon::Undo, name)
            .title(&title)
            .icon_size(18.0)
            .disabled(!there)
            .at(next());
        let button = if i == 1 { button.mirrored() } else { button };
        if ui.add(button).clicked() {
            if i == 1 {
                page.redo(client);
            } else {
                page.undo(client);
            }
        }
    }
    (rect, in_hand)
}

/// What the `tool` in the hand draws with, over its button: the colours, and
/// the strokes of what has one.
fn drawn_with(
    ui: &mut Ui,
    theme: &Theme,
    area: Rect,
    tool: Rect,
    bottom: f32,
    page: &mut Page,
) -> Rect {
    let max = (area.width() - 2.0 * (EDGE + PAD)).max(BUTTON);
    let sizes = if page.tool.strokes() {
        &BoardSize::ALL[..]
    } else {
        &[]
    };
    let (places, size) = flow(&[BoardColor::ALL.len(), sizes.len()], max);
    let size = size + Vec2::splat(2.0 * PAD);
    let left = (tool.center().x - size.x / 2.0)
        .min(area.right() - EDGE - size.x)
        .max(area.left() + EDGE);
    let min = pos2(left.round(), bottom - size.y);
    let rect = Rect::from_min_size(min, size);
    frame(ui, theme, rect, texts::colors());
    let origin = min.to_vec2() + Vec2::splat(PAD);
    let mut places = places.into_iter().map(|place| place.translate(origin));
    let mut next = || places.next().unwrap_or(Rect::NOTHING);
    for color in BoardColor::ALL {
        let ink = shapes::color(theme, color);
        let on = page.color == color;
        let name = (texts::colors(), color_name(color));
        let swatch = choice(ui, theme, next(), name, on, |ui, at| {
            ui.painter().circle(at, 9.0, ink, Stroke::NONE);
            let ring = Stroke::new(1.0, theme.c.border);
            ui.painter().circle_stroke(at, 8.5, ring);
        });
        if swatch.clicked() {
            page.color = color;
        }
    }
    for &size in sizes {
        let on = page.size == size;
        let ink = if on { theme.c.text } else { theme.c.muted };
        let name = (texts::sizes(), size_name(size));
        let stroke = choice(ui, theme, next(), name, on, |ui, at| {
            let line = Rect::from_center_size(at, vec2(18.0, size.stroke()));
            ui.painter()
                .rect_filled(line, corner(theme.radius.full), ink);
        });
        if stroke.clicked() {
            page.size = size;
        }
    }
    rect
}

fn undo_keys(ui: &Ui) -> String {
    let keys = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::Z);
    ui.ctx().format_shortcut(&keys)
}

fn redo_keys(ui: &Ui) -> String {
    let keys = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    ui.ctx()
        .format_shortcut(&egui::KeyboardShortcut::new(keys, Key::Z))
}

/// A colour or a stroke to choose (`.whiteboard-swatch`,
/// `.whiteboard-stroke`), with what it is one of: the chosen one has a frame.
fn choice(
    ui: &mut Ui,
    theme: &Theme,
    rect: Rect,
    (group, name): (&str, &str),
    on: bool,
    paint: impl FnOnce(&Ui, Pos2),
) -> Response {
    let label = format!("{group}: {name}");
    let id = Id::unique(("gelabber-whiteboard-choice", &label));
    let response = ui.interact(rect, id, Sense::click()).on_hover_text(name);
    response.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, on, &label));
    let fill = if on || response.hovered() {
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
    if response.hovered() {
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

fn zoom_width() -> f32 {
    3.0 * (BUTTON + BUTTON_GAP) + PERCENT + 2.0 * PAD
}

fn zoom(ui: &mut Ui, theme: &Theme, area: Rect, bottom: f32, page: &mut Page) -> Rect {
    let size = vec2(zoom_width(), BUTTON + 2.0 * PAD);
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
        let groups = [7, 3, 6, 1];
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
