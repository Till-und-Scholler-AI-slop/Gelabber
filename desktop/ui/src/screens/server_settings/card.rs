//! The server as others see it, with every part of it the control that
//! changes it: the banner and the picture open the file chooser, name and
//! description are typed where they stand (GEL-130).

use egui::{
    Align2, Color32, Frame, Margin, Rect, Response, Sense, Stroke, StrokeKind, TextBuffer,
    TextEdit, Ui, UiBuilder, pos2, text::LayoutJob, vec2,
};
use gelabber_client::ServerDetail;
use gelabber_i18n::{discovery, server_settings as texts};

use super::description;
use super::pictures::{Part, Picture};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::images::ImageState;
use crate::initials::{tile_initials, tile_tone};
use crate::rules::FormErrors;
use crate::screens::settings::controls;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, mix, space};
use crate::widgets::{IconButton, eased, focus_ring_inset, keyboard_focus};

const TILE: f32 = 72.0;
/// How far the picture stands in the banner.
const OVERLAP: f32 = 32.0;
const NAME: TextStyle = text::PAGE;
/// Fields stand this far in, so that their text lines up with the card's.
const FIELD_INSET: f32 = 8.0;

/// What is typed in the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Typed {
    pub name: String,
    pub description: String,
}

/// The card, as wide as `ui`; true once Enter in the name asks to save.
pub(super) fn show(
    ui: &mut Ui,
    app: &AppCtx,
    detail: &ServerDetail,
    typed: &mut Typed,
    pictures: (&mut Picture, &mut Picture),
    errors: &mut FormErrors,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let (icon, banner) = pictures;
    let width = ui.available_width();
    let top = ui.cursor().min;
    let round = corner(theme.radius.lg);
    let background = ui.painter().add(egui::Shape::Noop);

    let at = Rect::from_min_size(top, vec2(width, (width / 3.0).round()));
    banner_button(ui, app, detail, banner, at);
    let left = top.x + space::S4;
    let tile = Rect::from_min_size(pos2(left, at.bottom() - OVERLAP), egui::Vec2::splat(TILE));
    icon_button(ui, app, detail, icon, tile);

    let inner = Rect::from_min_max(
        pos2(left, tile.bottom() + space::S2),
        pos2(top.x + width - space::S4, f32::INFINITY),
    );
    let mut col = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    col.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let name = InPlace {
        id: "server-name",
        label: texts::general_name_label(),
        placeholder: texts::general_name_label(),
        style: NAME,
        color: c.text,
        limit: Some(100),
        lines: false,
    };
    let error = errors.field("name").map(str::to_owned);
    let field = name.show(&mut col, &mut typed.name, error.as_deref());
    super::lead_to(errors, &["name"], &field);
    if field.changed() {
        errors.clear_field("name");
    }
    let submitted = field.lost_focus() && col.input(|i| i.key_pressed(egui::Key::Enter));
    let count = discovery::row_members(detail.people() as u64);
    let role = egui::Role::Label;
    let wide = col.available_width();
    controls::read_paragraph(
        &mut col,
        "server-members",
        role,
        &count,
        text::META,
        c.muted,
        wide,
    );
    col.add_space(space::S2);
    let length = typed.description.trim().chars().count();
    let over = (length > description::MAX)
        .then(|| texts::directory_description_count(length, description::MAX));
    let error = errors.field("description").map(str::to_owned).or(over);
    let field = InPlace {
        id: "server-description",
        label: texts::directory_description(),
        placeholder: texts::description_add(),
        style: text::BODY,
        color: c.text,
        limit: None,
        lines: true,
    }
    .show(&mut col, &mut typed.description, error.as_deref());
    super::lead_to(errors, &["description"], &field);
    if field.changed() {
        typed.description = description::one_line(&typed.description);
        errors.clear_field("description");
    }
    let bottom = col.min_rect().bottom() + space::S3;
    let card = Rect::from_min_max(top, pos2(top.x + width, bottom));
    ui.painter().set(
        background,
        egui::epaint::RectShape::new(
            crate::widgets::snap(ui.ctx(), card),
            round,
            c.panel,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        ),
    );
    ui.advance_cursor_after_rect(card);
    submitted
}

/// The banner at 3:1, which chooses another one; without one its place says
/// what a click adds.
fn banner_button(
    ui: &mut Ui,
    app: &AppCtx,
    detail: &ServerDetail,
    picture: &mut Picture,
    rect: Rect,
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let id = egui::Id::unique(("gelabber-server-card-banner", detail.server.id));
    let response = ui.interact(rect, id, Sense::click());
    let url = detail.server.banner_url.as_deref();
    let name = if url.is_some() {
        texts::banner_change()
    } else {
        texts::banner_add()
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let lg = theme.radius.lg.min(255.0) as u8;
    let round = egui::CornerRadius {
        nw: lg,
        ne: lg,
        sw: 0,
        se: 0,
    };
    let inside = rect.shrink2(vec2(1.0, 0.0)).with_min_y(rect.top() + 1.0);
    let shown = url.and_then(|url| match app.images.get(ui.ctx(), url) {
        ImageState::Ready(texture) => Some(texture),
        _ => None,
    });
    let active = response.hovered() || (response.has_focus() && keyboard_focus(ui.ctx()));
    match &shown {
        Some(texture) => crate::images::paint_cover(ui.painter(), inside, round, texture),
        None => {
            let from = mix(c.panel, c.accent, 0.14);
            let to = mix(c.panel, c.accent, 0.22);
            let fill = eased(ui.ctx(), id.with("hover"), active, from, to);
            ui.painter().rect_filled(inside, round, fill);
        }
    }
    let busy = picture.busy();
    let said = if busy { texts::icon_uploading() } else { name };
    if url.is_none() || busy {
        label_over(ui, rect, said, c.text);
    } else {
        cover(ui, inside, round, id, active, Icon::Image);
    }
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring_inset(ui.painter(), rect, theme.radius.lg, &theme);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        picture.pick(ui.ctx(), Part::Banner);
    }
    if url.is_some() && !busy {
        let at = pos2(rect.right() - space::S2, rect.top() + space::S2);
        if remove_button(ui, at, texts::banner_remove()) {
            picture.remove(app, detail.server.id, Part::Banner);
        }
    }
}

/// The server's picture over the banner's edge, which chooses another one.
fn icon_button(
    ui: &mut Ui,
    app: &AppCtx,
    detail: &ServerDetail,
    picture: &mut Picture,
    rect: Rect,
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let id = egui::Id::unique(("gelabber-server-card-icon", detail.server.id));
    let response = ui.interact(rect, id, Sense::click());
    let url = detail.server.icon_url.as_deref();
    let name = if url.is_some() {
        texts::icon_change()
    } else {
        texts::icon_add()
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let radius = 22.0;
    ui.painter()
        .rect_filled(rect.expand(3.0), corner(radius + 3.0), c.panel);
    let shown = url.and_then(|url| match app.images.get(ui.ctx(), url) {
        ImageState::Ready(texture) => Some(texture),
        _ => None,
    });
    match shown {
        Some(texture) => {
            crate::images::paint_cover(ui.painter(), rect, corner(radius), &texture);
        }
        None => {
            let tone = theme.tile(tile_tone(&detail.server.id.to_string()));
            ui.painter().rect_filled(rect, corner(radius), tone);
            let style = text::glyph(22.0);
            let initials = Block::single(ui, &tile_initials(&detail.server.name), style, c.text);
            initials.paint(ui.painter(), rect.center() - initials.size() / 2.0);
        }
    }
    let busy = picture.busy();
    let active = busy || response.hovered() || (response.has_focus() && keyboard_focus(ui.ctx()));
    cover(ui, rect, corner(radius), id, active, Icon::Camera);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, radius, &theme);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let response = response.on_hover_text(name);
    if response.clicked() {
        picture.pick(ui.ctx(), Part::Icon);
    }
    if url.is_some() && !busy {
        let at = pos2(rect.right() + space::S2 + 28.0, rect.bottom() - 28.0);
        let button = Rect::from_min_size(
            pos2(at.x - 28.0, at.y),
            egui::Vec2::splat(crate::theme::control::XS),
        );
        let remove = IconButton::new(Icon::Trash, texts::icon_remove())
            .icon_size(16.0)
            .at(button);
        if ui.add(remove).clicked() {
            picture.remove(app, detail.server.id, Part::Icon);
        }
    }
}

/// "Banner hinzufügen" in the empty place, where the picture leaves room.
fn label_over(ui: &Ui, rect: Rect, said: &str, color: Color32) {
    let block = Block::single(ui, said, text::UI.weight(600.0), color);
    let row = 16.0 + space::S2 + block.width();
    let min = pos2(rect.center().x - row / 2.0, rect.center().y);
    icons::paint(ui.painter(), Icon::Image, min - vec2(0.0, 8.0), 16.0, color);
    block.paint(
        ui.painter(),
        pos2(min.x + 16.0 + space::S2, min.y - block.height() / 2.0),
    );
}

/// The dark veil with `icon` over a picture that a click would change.
fn cover(ui: &Ui, rect: Rect, round: egui::CornerRadius, id: egui::Id, active: bool, icon: Icon) {
    let t = crate::widgets::motion::toggled(ui.ctx(), id.with("cover"), active);
    if t > 0.0 {
        let veil = Color32::from_black_alpha((110.0 * t) as u8);
        ui.painter().rect_filled(rect, round, veil);
        let color = Color32::from_white_alpha((255.0 * t) as u8);
        icons::paint_centered(ui.painter(), icon, rect, 22.0, color);
    }
}

/// The round button in the banner's corner, whose top right is `at`.
fn remove_button(ui: &mut Ui, at: egui::Pos2, label: &str) -> bool {
    let size = egui::Vec2::splat(crate::theme::control::XS);
    let rect = Align2::RIGHT_TOP.anchor_size(at, size);
    let response = ui.interact(
        rect,
        egui::Id::unique(("gelabber-server-card-remove", label)),
        Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let idle = Color32::from_black_alpha(140);
    let hover = Color32::from_black_alpha(200);
    let over = response.hovered();
    let fill = eased(ui.ctx(), response.id.with("hover"), over, idle, hover);
    let radius = size.x / 2.0;
    ui.painter().rect_filled(rect, corner(radius), fill);
    icons::paint_centered(ui.painter(), Icon::Trash, rect, 16.0, Color32::WHITE);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        crate::widgets::focus_ring(ui.painter(), rect, radius, &theme);
    }
    if over {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.on_hover_text(label).clicked()
}

/// A text of the card that turns into its field where it stands.
struct InPlace<'a> {
    id: &'a str,
    label: &'a str,
    placeholder: &'a str,
    style: TextStyle,
    color: Color32,
    limit: Option<usize>,
    /// Goes on in more lines, as tall as they are.
    lines: bool,
}

impl InPlace<'_> {
    fn show(self, ui: &mut Ui, value: &mut String, error: Option<&str>) -> Response {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let id = crate::widgets::field::field_id(("server-settings", self.id));
        let (style, color) = (self.style, self.color);
        let lines = self.lines;
        let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, wrap: f32| {
            let mut job = LayoutJob::single_section(buf.as_str().to_owned(), style.format(color));
            job.wrap.max_width = if lines { wrap } else { f32::INFINITY };
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let row = ui.cursor().min;
        let width = ui.available_width();
        let outer = Rect::from_min_size(
            pos2(row.x - FIELD_INSET, row.y),
            vec2(width + 2.0 * FIELD_INSET, f32::INFINITY),
        );
        let frame = ui.painter().add(egui::Shape::Noop);
        let edit = if lines {
            // One line of text, however it wraps: Enter leaves it.
            TextEdit::multiline(value).desired_rows(1).return_key(None)
        } else {
            TextEdit::singleline(value).clip_text(true)
        };
        let mut edit = edit
            .id(id)
            .frame(Frame::NONE.inner_margin(Margin::symmetric(FIELD_INSET as i8, 4)))
            .desired_width(outer.width())
            .hint_text(LayoutJob::single_section(
                self.placeholder.to_owned(),
                style.format(c.subtle),
            ))
            .layouter(&mut layouter);
        if let Some(limit) = self.limit {
            edit = edit.char_limit(limit);
        }
        // In place: it reaches over the column's edges, which stay.
        let response = controls::place(ui, UiBuilder::new().max_rect(outer), |ui| ui.add(edit))
            .accessible_name(self.label);
        let rect = Rect::from_min_max(outer.min, pos2(outer.right(), response.rect.bottom()));
        let focused = response.has_focus();
        let fill = eased(
            ui.ctx(),
            id.with("hover"),
            response.hovered() || focused,
            Color32::TRANSPARENT,
            c.hover,
        );
        let border = if error.is_some() {
            c.danger
        } else if focused {
            theme.field.border_focus
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().set(
            frame,
            egui::epaint::RectShape::new(
                crate::widgets::snap(ui.ctx(), rect),
                corner(theme.field.radius),
                fill,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            ),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        ui.advance_cursor_after_rect(Rect::from_min_max(row, pos2(row.x + width, rect.bottom())));
        if let Some(error) = error {
            ui.ctx()
                .accesskit_node_builder(id, |node| node.set_description(error));
            controls::paragraph(ui, error, text::META, c.danger, width);
        }
        response
    }
}
