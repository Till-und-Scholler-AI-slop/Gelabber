use egui::{Color32, Id, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{Member, RoleColor, ServerDetail};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::super::hierarchy::{PickerRow, picker_rows};
use super::{Ahead, Roles, Write, dot, toggle_role};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::controls;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{Checkbox, Popover, TextField};

// --------------------------------------------------------- member rows

/// Where a `.role-chip`'s name starts: after 8, the dot and 6; after 10
/// for a role without a colour, which has no dot.
fn chip_inset(color: RoleColor) -> f32 {
    if color.hex().is_some() { 24.0 } else { 10.0 }
}

/// `.role-chip`'s width: the inset, the name, 10.
pub(crate) fn chip_width(ui: &Ui, name: &str, color: RoleColor) -> f32 {
    chip_inset(color) + Block::single(ui, name, text::META, Color32::WHITE).width() + 10.0
}

/// `.role-chip`: 24 high, round, the surface fill; dot and name.
pub(crate) fn chip(ui: &Ui, rect: Rect, name: &str, color: RoleColor) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    painter.rect_filled(rect, corner(rect.height() / 2.0), theme.c.surface);
    dot(
        painter,
        pos2(rect.left() + 13.0, rect.center().y),
        theme.role_color(color),
        &theme,
    );
    let b = Block::single(ui, name, text::META, theme.c.text);
    b.paint(
        painter,
        pos2(
            rect.left() + chip_inset(color),
            rect.center().y - b.height() / 2.0,
        ),
    );
}

/// A chip's role and its width in a line.
type LineChip<'a> = (&'a (String, RoleColor), f32);

/// `.role-chips`: lines of chips filled from the left, 8 apart, none wider
/// than `room`.
pub(crate) fn chip_lines<'a>(
    ui: &Ui,
    chips: &'a [(String, RoleColor)],
    room: f32,
) -> Vec<Vec<LineChip<'a>>> {
    let mut lines: Vec<Vec<LineChip<'a>>> = Vec::new();
    let mut used = 0.0;
    for chip in chips {
        let w = chip_width(ui, &chip.0, chip.1).min(room);
        match lines.last_mut() {
            Some(line) if used + 8.0 + w <= room => {
                line.push((chip, w));
                used += 8.0 + w;
            }
            _ => {
                lines.push(vec![(chip, w)]);
                used = w;
            }
        }
    }
    lines
}

/// The height of `lines` of [`chip_lines`], 8 apart.
pub(crate) fn chip_lines_height(lines: usize) -> f32 {
    (lines as f32 * 32.0 - 8.0).max(0.0)
}

/// Draws one of [`chip_lines`] from `min` on; each chip reads out its
/// role's name.
pub(crate) fn chip_line(ui: &Ui, id: Id, min: Pos2, line: &[LineChip<'_>]) {
    let mut x = min.x;
    for ((name, color), w) in line {
        let at = Rect::from_min_size(pos2(x, min.y), vec2(*w, 24.0));
        chip(ui, at, name, *color);
        ui.interact(at, id.with(("role-chip", name)), Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name));
        x += w + 8.0;
    }
}

/// A role in a checklist: box, dot and name, 36 high; the whole row is the
/// control.
pub(crate) struct RoleRow<'a> {
    pub(crate) name: &'a str,
    pub(crate) color: RoleColor,
    pub(crate) on: bool,
    pub(crate) locked: bool,
    /// Before the box.
    pub(crate) inset: f32,
    /// The box's side.
    pub(crate) check: f32,
    pub(crate) style: TextStyle,
}

impl RoleRow<'_> {
    pub(crate) fn show(self, ui: &mut Ui, id: Id, width: f32) -> egui::Response {
        let theme = Theme::of(ui.ctx());
        let (row, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let sense = if self.locked {
            Sense::hover()
        } else {
            Sense::click()
        };
        let response = ui.interact(row, id, sense);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, !self.locked, self.on, self.name)
        });
        let mid = row.center().y;
        let check = Rect::from_min_size(
            pos2(row.left() + self.inset, mid - self.check / 2.0),
            vec2(self.check, self.check),
        );
        let mut on = self.on;
        controls::place(ui, UiBuilder::new().max_rect(check), |ui| {
            ui.add(
                Checkbox::new(&mut on)
                    .size(self.check)
                    .decorative()
                    .disabled(self.locked),
            )
        });
        let painter = ui.painter();
        dot(
            painter,
            pos2(check.right() + 12.0 + 5.0, mid),
            theme.role_color(self.color),
            &theme,
        );
        let nb = Block::single(ui, self.name, self.style, theme.c.text);
        let x = check.right() + 12.0 + 10.0 + 10.0;
        let clip = Rect::from_min_max(
            pos2(x, row.top()),
            pos2(row.right() - self.inset, row.bottom()),
        );
        nb.paint(
            &painter.with_clip_rect(clip.intersect(painter.clip_rect())),
            pos2(x, mid - nb.height() / 2.0),
        );
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(painter, row, theme.radius.sm, &theme);
        }
        if response.hovered() && !self.locked {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response
    }
}

/// What the picker asks the page to do.
pub(crate) enum Picked {
    Nothing,
    /// "Rollen verwalten": jump to the Rollen section.
    Manage,
}

/// Where a picker opens. A page can list a member twice, a bot under Bots
/// and Mitglieder: only the one that was clicked opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PickerAt {
    Members,
    Bots,
    Profile,
}

/// The dashed "+" of a member row at `rect` (24px) and, while open, its
/// checklist of the custom roles. A checkbox saves at once and the list
/// stays open.
pub(crate) fn picker(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    detail: &ServerDetail,
    (at, member): (PickerAt, &Member),
    rect: Rect,
) -> Picked {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let label = texts::members_roles_for(&member.name);
    let open = r.picker == Some((at, member.user_id));
    let response = ui
        .interact(
            rect,
            Id::unique(("gelabber-role-picker", at, member.user_id)),
            Sense::click(),
        )
        .on_hover_text(&label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let hovered = response.hovered();
    let painter = ui.painter();
    let center = rect.center();
    if hovered {
        painter.circle_filled(center, 12.0, c.hover);
    }
    if open {
        painter.circle_stroke(center, 11.5, Stroke::new(1.0, c.text));
    } else {
        // `1px dashed var(--lr-border-strong)`.
        let points: Vec<Pos2> = (0..=48)
            .map(|i| {
                let a = i as f32 / 48.0 * std::f32::consts::TAU;
                center + vec2(a.cos(), a.sin()) * 11.5
            })
            .collect();
        painter.extend(egui::Shape::dashed_line(
            &points,
            Stroke::new(1.0, c.border_strong),
            3.0,
            3.0,
        ));
    }
    icons::paint(
        painter,
        Icon::Plus,
        center - vec2(7.0, 7.0),
        14.0,
        if open || hovered { c.text } else { c.muted },
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(painter, rect, 12.0, &theme);
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        r.toggle_picker(at, member.user_id);
    }
    picker_popover(ui, app, r, detail, (at, member), rect)
}

/// The checklist of `member`'s roles while their picker is open, anchored
/// at `anchor`: under the member row's "+", or under the profile's "Rollen
/// bearbeiten" (GEL-88).
pub(crate) fn picker_popover(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    detail: &ServerDetail,
    (at, member): (PickerAt, &Member),
    anchor: Rect,
) -> Picked {
    if r.picker != Some((at, member.user_id)) {
        return Picked::Nothing;
    }
    let label = texts::members_roles_for(&member.name);
    let actor = crate::screens::settings::me(app).map_or(Uuid::nil(), |u| u.id);
    let rows = picker_rows(actor, member.user_id, &r.shown(detail));
    let held = r.member_ids(member);
    let colors: Vec<RoleColor> = rows.iter().map(|x| r.color(&x.role)).collect();
    let mut query = std::mem::take(&mut r.picker_query);
    let shown = Popover::new(("role-picker", at, member.user_id), anchor)
        .align_end()
        .min_width(232.0)
        .padding(12.0)
        .show(ui.ctx(), |ui| {
            picker_list(ui, &label, &rows, &colors, &mut query)
        });
    r.picker_query = query;
    let server = detail.server.id;
    match shown {
        None => {
            r.toggle_picker(at, member.user_id);
            Picked::Nothing
        }
        Some(Choose::Role(id)) => {
            let next = toggle_role(&held, id);
            r.members.insert(member.user_id, Ahead::new(next.clone()));
            let seq = r.next();
            r.writes.push(Write::Member(member.user_id, seq));
            app.client
                .set_member_roles(server, member.user_id, next, seq);
            Picked::Nothing
        }
        Some(Choose::Manage) => {
            r.toggle_picker(at, member.user_id);
            Picked::Manage
        }
        Some(Choose::Nothing) => Picked::Nothing,
    }
}

enum Choose {
    Nothing,
    Role(Uuid),
    Manage,
}

/// From how many roles on the picker has a search (GEL-88).
const SEARCH_FROM: usize = 8;

/// Whether `name` holds the search `query`, ignoring case and accents
/// ("gaste" finds "Stammgäste"); an empty one holds everything.
pub(crate) fn matches(name: &str, query: &str) -> bool {
    fold(name).contains(&fold(query.trim()))
}

/// `text` in lower case without its accents: decomposed, without the
/// combining diacritical marks.
fn fold(text: &str) -> String {
    icu_normalizer::DecomposingNormalizerBorrowed::new_nfd()
        .normalize(text)
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect::<String>()
        .to_lowercase()
}

/// `.role-picker`: the title, from [`SEARCH_FROM`] roles on a search, a
/// checkbox row per role the actor may give or the member holds (or "Noch
/// keine Rollen.", or "Keine Rolle gefunden." for a search), a divider and
/// "Rollen verwalten". A held role the actor may not take away stays
/// checked and off.
fn picker_list(
    ui: &mut Ui,
    title: &str,
    rows: &[PickerRow],
    colors: &[RoleColor],
    query: &mut String,
) -> Choose {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let width = ui.available_width();
    let mut chosen = Choose::Nothing;
    // `.role-picker__title`: padding 4 4 6, meta 600.
    let tb = Block::single(ui, title, text::META.weight(600.0), c.text);
    let (tr, _) = ui.allocate_exact_size(vec2(width, 4.0 + tb.height() + 6.0), Sense::hover());
    tb.paint(ui.painter(), pos2(tr.left() + 4.0, tr.top() + 4.0));
    if rows.len() >= SEARCH_FROM {
        let name = texts::members_search_roles();
        let out = TextField::new("role-picker-search", query)
            .name(name)
            .placeholder(name)
            .show(ui);
        crate::widgets::popover::autofocus(&out.response);
        ui.add_space(6.0);
    } else {
        query.clear();
    }
    let listed: Vec<(&PickerRow, &RoleColor)> = rows
        .iter()
        .zip(colors)
        .filter(|(row, _)| matches(&row.role.name, query))
        .collect();
    if listed.is_empty() {
        let empty = if rows.is_empty() {
            texts::members_no_roles()
        } else {
            texts::members_no_role_found()
        };
        let b = Block::wrapped(ui, empty, text::META, c.muted, width - 8.0);
        let (er, _) = ui.allocate_exact_size(vec2(width, b.height() + 8.0), Sense::hover());
        b.paint(ui.painter(), pos2(er.left() + 4.0, er.top() + 4.0));
        // Read out, as the web's `<p>`.
        ui.interact(er, Id::unique("gelabber-role-picker-empty"), Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, empty));
    }
    for (entry, color) in listed {
        let PickerRow { role, held, locked } = entry;
        let row = RoleRow {
            name: &role.name,
            color: *color,
            on: *held,
            locked: *locked,
            inset: 4.0,
            check: 16.0,
            style: text::BODY,
        };
        let response = row.show(ui, Id::unique(("gelabber-role-picker-row", role.id)), width);
        if response.clicked() && !locked {
            chosen = Choose::Role(role.id);
        }
    }
    // `.role-picker__divider`: margin 8 0 4.
    ui.add_space(8.0);
    let y = ui.cursor().min.y;
    crate::widgets::rule_h(ui.painter(), c.border, row_x(ui, width), y);
    ui.add_space(1.0 + 4.0);
    let (mr, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let manage = ui.interact(
        mr,
        Id::unique("gelabber-role-picker-manage"),
        Sense::click(),
    );
    let label = texts::members_manage_roles();
    manage.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let mb = Block::single(
        ui,
        label,
        text::META,
        if manage.hovered() { c.text } else { c.muted },
    );
    mb.paint(
        ui.painter(),
        pos2(mr.left() + 4.0, mr.center().y - mb.height() / 2.0),
    );
    if manage.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), mr, theme.radius.sm, &theme);
    }
    if manage.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if manage.clicked() {
        chosen = Choose::Manage;
    }
    chosen
}

pub(super) fn row_x(ui: &Ui, width: f32) -> std::ops::RangeInclusive<f32> {
    let x = ui.cursor().min.x;
    x..=x + width
}
