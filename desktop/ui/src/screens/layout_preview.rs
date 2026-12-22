//! What a server made from a layout has (GEL-142, web LayoutPreview.tsx):
//! the short list on a starter layout's card, and the whole structure
//! behind a template link.

use egui::{Color32, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{ChannelKind, Layout, LayoutChannel, LayoutRole};
use gelabber_i18n::{roles as role_texts, servers as texts};

use super::server_settings::permission_labels;
use super::server_settings::roles::dot;
use crate::icons::{self, Icon};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, role_color, space};

/// A channel's name in a line of text, as mentions write it.
fn written(channel: &LayoutChannel) -> String {
    match channel.kind {
        ChannelKind::Voice => channel.name().to_owned(),
        _ => format!("#{}", channel.name()),
    }
}

/// "#allgemein, Wohnzimmer", and its roles in a line of their own.
pub fn summary(layout: &Layout) -> String {
    let mut out = layout
        .channels
        .iter()
        .map(written)
        .collect::<Vec<_>>()
        .join(", ");
    if !layout.roles.is_empty() {
        let names: Vec<&str> = layout.roles.iter().map(|role| role.name.as_str()).collect();
        out.push('\n');
        out.push_str(&texts::layout_role_names(&names.join(", ")));
    }
    out
}

/// The tallest the whole structure gets before it scrolls.
const BOX_MAX: f32 = 320.0;

/// [`show`] in a box. A long one scrolls, with the arrow keys too.
pub fn boxed(ui: &mut Ui, layout: &Layout) {
    let theme = Theme::of(ui.ctx());
    let border = egui::Stroke::new(1.0, theme.c.border);
    let id = ui.scope_id().with("layout-preview");
    let step = if ui.memory(|m| m.has_focus(id)) {
        ui.input(|i| {
            let pressed = |key| f32::from(u8::from(i.key_pressed(key)));
            (pressed(egui::Key::ArrowDown) - pressed(egui::Key::ArrowUp)) * 40.0
                + (pressed(egui::Key::PageDown) - pressed(egui::Key::PageUp)) * BOX_MAX * 0.9
        })
    } else {
        0.0
    };
    let frame = egui::Frame::NONE
        .stroke(border)
        .corner_radius(corner(theme.radius.md))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("layout-preview")
                .max_height(BOX_MAX)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if step != 0.0 {
                        ui.scroll_with_delta(vec2(0.0, -step));
                    }
                    egui::Frame::NONE
                        .inner_margin(vec2(space::S4, space::S3))
                        .show(ui, |ui| show(ui, layout));
                });
        });
    let rect = frame.response.rect;
    let response = ui.interact(rect, id, Sense::focusable_noninteractive());
    crate::widgets::announce(&response, egui::Role::Group, texts::template_title());
    if response.has_focus() {
        let arrows = egui::EventFilter {
            vertical_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
        if crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(ui.painter(), rect, theme.radius.md, &theme);
        }
    }
}

/// Every channel under its category, and every role with what it may do.
fn show(ui: &mut Ui, layout: &Layout) {
    let muted = Theme::of(ui.ctx()).c.muted;
    ui.spacing_mut().item_spacing.y = 0.0;
    heading(ui, texts::layout_channels());
    for (category, channels) in layout.groups() {
        if let Some(category) = category {
            ui.add_space(space::S2);
            let limited = category.seen_by.is_some();
            line(ui, None, category.name(), text::META, muted, limited);
        }
        for channel in channels {
            let icon = match channel.kind {
                ChannelKind::Voice => Icon::Speaker,
                _ => Icon::Hash,
            };
            let color = Theme::of(ui.ctx()).c.text;
            let limited = channel.seen_by.is_some();
            line(ui, Some(icon), channel.name(), text::UI, color, limited);
        }
    }
    if !layout.roles.is_empty() {
        ui.add_space(space::S4);
        heading(ui, texts::layout_roles());
        for role in &layout.roles {
            role_row(ui, role);
        }
    }
}

fn heading(ui: &mut Ui, label: &str) {
    let color = Theme::of(ui.ctx()).c.text;
    let block = Block::wrapped(
        ui,
        label,
        text::TITLE_SM.size(14.0),
        color,
        ui.available_width(),
    );
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), block.height()), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Heading, label);
    block.paint(ui.painter(), rect.min);
}

/// A category or a channel; `limited` marks what only some roles see.
fn line(
    ui: &mut Ui,
    icon: Option<Icon>,
    name: &str,
    style: TextStyle,
    color: Color32,
    limited: bool,
) {
    const LOCK: f32 = 12.0;
    let muted = Theme::of(ui.ctx()).c.muted;
    let width = ui.available_width();
    let indent = if icon.is_some() { 18.0 } else { 0.0 };
    let block = Block::wrapped(ui, name, style, color, width - indent - 4.0 - LOCK);
    let height = if icon.is_some() {
        block.height().max(26.0)
    } else {
        block.height()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let said = if limited {
        format!("{name}, {}", role_texts::limited_label())
    } else {
        name.to_owned()
    };
    crate::widgets::announce(&response, egui::Role::Label, &said);
    let painter = ui.painter();
    let middle = rect.center().y;
    if let Some(icon) = icon {
        icons::paint(painter, icon, pos2(rect.left(), middle - 7.0), 14.0, muted);
    }
    let left = rect.left() + indent;
    block.paint(painter, pos2(left, middle - block.height() / 2.0));
    if limited {
        let at = pos2(left + block.width() + 4.0, middle - LOCK / 2.0);
        icons::paint(painter, Icon::Lock, at, LOCK, muted);
    }
}

fn role_row(ui: &mut Ui, role: &LayoutRole) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let fill = role_color(role.color);
    let indent = if fill.is_some() { 18.0 } else { 0.0 };
    let label = match &role.icon {
        Some(icon) => format!("{icon} {}", role.name),
        None => role.name.clone(),
    };
    let may = permission_labels(&role.permissions).join(", ");
    let name = Block::wrapped(ui, &label, text::UI, c.text, width - indent);
    let permissions =
        (!may.is_empty()).then(|| Block::wrapped(ui, &may, text::META, c.muted, width - indent));
    let height = 6.0 + name.height() + permissions.as_ref().map_or(0.0, Block::height);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let said = if may.is_empty() {
        label
    } else {
        format!("{label}: {may}")
    };
    crate::widgets::announce(&response, egui::Role::Label, &said);
    let painter = ui.painter();
    let top = rect.top() + 3.0;
    let middle = pos2(rect.left() + 5.0, top + text::UI.line_px() / 2.0);
    dot(painter, middle, fill, &theme);
    let left = rect.left() + indent;
    name.paint(painter, pos2(left, top));
    if let Some(permissions) = permissions {
        permissions.paint(painter, pos2(left, top + name.height()));
    }
}

/// The names of limited places in a box of its own, under `message`: a
/// template link shows them to whoever has it.
pub fn limited(ui: &mut Ui, message: &str, names: &[&str]) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let inner = width - 2.0 * space::S4;
    let mut lines = vec![(
        message.to_owned(),
        Block::wrapped(ui, message, text::UI, c.text, inner),
    )];
    for name in names {
        let block = Block::wrapped(ui, &format!("• {name}"), text::UI, c.text, inner);
        lines.push(((*name).to_owned(), block));
    }
    let height: f32 = lines.iter().map(|(_, block)| block.height()).sum();
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(width, height + space::S2 + 2.0 * space::S3),
        Sense::hover(),
    );
    ui.painter().rect_stroke(
        rect,
        corner(theme.radius.md),
        egui::Stroke::new(1.0, c.warning),
        egui::StrokeKind::Inside,
    );
    let mut at = rect.min + vec2(space::S4, space::S3);
    for (i, (said, block)) in lines.iter().enumerate() {
        let row = Rect::from_min_size(at, vec2(inner, block.height()));
        let read = ui.interact(row, ui.scope_id().with(("limited-name", i)), Sense::hover());
        crate::widgets::announce(&read, egui::Role::Label, said);
        block.paint(ui.painter(), at);
        at.y += block.height() + if i == 0 { space::S2 } else { 0.0 };
    }
}
