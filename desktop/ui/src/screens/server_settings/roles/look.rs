//! "Aussehen" of a role: its name, colour and icon, and whether it stands
//! apart in the member list, can be mentioned and picked.

use egui::{Color32, Id, Rect, Sense, Stroke, Ui, vec2};
use gelabber_client::{RoleColor, RolePatch, ServerDetail, ServerRole};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::super::hierarchy::role_lock;
use super::panel::group_label;
use super::rights::Row;
use super::writes::{write_look, write_toggle};
use super::{Look, Roles, Toggle, TypedField, Write, color_name};
use crate::app::AppCtx;
use crate::rules::{
    FormErrors, ROLE_DESCRIPTION_MAX, ROLE_NAME_MAX, field_message, validate_role_name,
};
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, ButtonVariant, TextField};

/// "Aussehen": the role's name, how its holders' names look, and how it
/// shows to the others.
pub(super) fn tab(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    role: &ServerRole,
) {
    let server = detail.server.id;
    let locked = role_lock(actor, role, detail).is_some();
    // The name: saved on Enter or when the field is left, if changed.
    if r.name.as_ref().is_none_or(|f| f.role != role.id) {
        r.name = Some(TypedField::new(role.id, &role.name));
        r.name_errors = FormErrors::default();
    }
    let refused = r.name_errors.field("name").is_some();
    let field = r.name.as_mut().expect("set above");
    field.sync(&role.name, refused);
    let mut text = field.text.clone();
    let focus = r.focus_name == Some(role.id);
    let id = ("role-name", role.id);
    let out = controls::column(ui, ui.available_width().min(320.0), |ui| {
        TextField::new(id, &mut text)
            .label(texts::roles_name_label())
            .char_limit(ROLE_NAME_MAX)
            .error(r.name_errors.field("name"))
            .autofocus(focus)
            .disabled(locked)
            .show(ui)
    });
    if out.response.changed() {
        r.name_errors.clear_field("name");
    }
    if let Some(f) = r.name.as_mut() {
        f.text = text.clone();
    }
    if focus && out.response.has_focus() {
        // The new role's name is selected, ready to be typed over.
        let fid = crate::widgets::field::field_id(id);
        if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), fid) {
            let end = egui::text::CCursor::new(text.chars().count());
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    end,
                )));
            state.store(ui.ctx(), fid);
        }
        r.focus_name = None;
    }
    if !locked && (out.submitted || out.response.lost_focus()) {
        let name = text.trim();
        if name != role.name {
            let others: Vec<&str> = detail
                .roles
                .iter()
                .filter(|x| x.id != role.id)
                .map(|x| x.name.as_str())
                .collect();
            match validate_role_name(name, &others) {
                Some(code) => r
                    .name_errors
                    .set_fields(vec![("name", field_message("name", code))]),
                None => {
                    r.reset_line();
                    let seq = r.next();
                    r.writes.push(Write::Rename(role.id, seq));
                    app.client.update_role(
                        server,
                        role.id,
                        RolePatch {
                            name: Some(name.to_owned()),
                            ..RolePatch::default()
                        },
                        seq,
                    );
                }
            }
        }
    }
    r.name_errors.focus = None;
    ui.add_space(space::S6);

    // "Farbe": the swatches as a radio group.
    group_label(ui, texts::roles_color_label());
    let look = r.look(role);
    let none = texts::roles_color_none();
    if let Some(color) = swatches(ui, role.id, &RoleColor::ALL, look.color, locked, none)
        && color != look.color
    {
        let before = look.clone();
        write_look(
            app,
            r,
            server,
            role.id,
            look.with_color(color),
            Some(before),
        );
    }
    gradient_and_icon(ui, app, r, (actor, server), role, locked);
    ui.add_space(space::S6);

    for (toggle, id, label) in [
        (Toggle::Hoist, "hoist", texts::roles_hoist_label()),
        (
            Toggle::Mentionable,
            "mentionable",
            texts::roles_mentionable_label(),
        ),
    ] {
        let on = r.toggle(role, toggle);
        let row = Row {
            label,
            disabled: locked,
            ..Row::default()
        };
        if row.show(ui, (role.id, id), on) {
            write_toggle(app, r, server, (role.id, toggle), !on, Some(on));
        }
    }
    picked_by_members(ui, app, r, server, role, locked);
}

/// GEL-163: "Mitglieder können diese Rolle selbst wählen", open to a role
/// without permissions, and the description shown where they pick it.
fn picked_by_members(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    server: Uuid,
    role: &ServerRole,
    locked: bool,
) {
    // `role` shows its permissions and the option ahead of the server.
    let on = role.self_assignable;
    let powerful = !on && !role.permissions.is_empty();
    let row = Row {
        label: texts::roles_self_assignable_label(),
        hint: texts::roles_self_assignable_hint(),
        note: powerful.then(texts::roles_self_assignable_note),
        disabled: locked || powerful,
        ..Row::default()
    };
    if row.show(ui, (role.id, "self-assignable"), on) {
        let toggle = (role.id, Toggle::SelfAssignable);
        write_toggle(app, r, server, toggle, !on, Some(on));
    }
    // Only who picks it reads it.
    if !on {
        return;
    }
    ui.add_space(space::S3);

    // Saved like the name: on Enter or when the field is left, if changed.
    let saved = role.description.as_deref().unwrap_or_default();
    if r.description.as_ref().is_none_or(|f| f.role != role.id) {
        r.description = Some(TypedField::new(role.id, saved));
        r.description_errors = FormErrors::default();
    }
    let refused = r.description_errors.field("description").is_some();
    let field = r.description.as_mut().expect("set above");
    field.sync(saved, refused);
    let out = controls::column(ui, ui.available_width(), |ui| {
        TextField::new(("role-description", role.id), &mut field.text)
            .label(texts::roles_description_label())
            .char_limit(ROLE_DESCRIPTION_MAX)
            .error(r.description_errors.field("description"))
            .disabled(locked)
            .show(ui)
    });
    let typed = field.text.trim().to_owned();
    if out.response.changed() {
        r.description_errors.clear_field("description");
    }
    if !locked && (out.submitted || out.response.lost_focus()) && typed != saved {
        r.reset_line();
        let seq = r.next();
        r.writes.push(Write::Describe(role.id, seq));
        let patch = RolePatch {
            description: Some(typed),
            ..RolePatch::default()
        };
        app.client.update_role(server, role.id, patch, seq);
    }
}

/// GEL-82: "Einfarbig" or "Farbverlauf" and the gradient's second colour,
/// for a role with a colour; then "Rollensymbol", one standard emoji.
fn gradient_and_icon(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, server): (Uuid, Uuid),
    role: &ServerRole,
    locked: bool,
) {
    let look = r.look(role);
    let mut changed = None;
    if look.color != RoleColor::NoColor {
        ui.add_space(12.0);
        let kinds = [texts::roles_color_single(), texts::roles_color_gradient()];
        let gradient = usize::from(look.color2.is_some());
        if let Some(kind) = controls::chips(ui, ("role-gradient", role.id), &kinds, gradient, 32.0)
            && kind != gradient
            && !locked
        {
            // The palette's next colour starts a gradient.
            let next = RoleColor::PALETTE
                .iter()
                .cycle()
                .skip_while(|c| **c != look.color)
                .nth(1)
                .copied();
            changed = Some(Look {
                color2: next.filter(|_| kind == 1),
                ..look.clone()
            });
        }
        if let Some(second) = look.color2 {
            ui.add_space(12.0);
            group_label(ui, texts::roles_color2_label());
            let others: Vec<RoleColor> = RoleColor::PALETTE
                .into_iter()
                .filter(|c| *c != look.color)
                .collect();
            let none = texts::roles_color_none();
            if let Some(color2) = swatches(ui, (role.id, "color2"), &others, second, locked, none)
                && color2 != second
            {
                changed = Some(Look {
                    color2: Some(color2),
                    ..look.clone()
                });
            }
        }
    }
    ui.add_space(space::S6);
    group_label(ui, texts::roles_icon_label());
    let theme = Theme::of(ui.ctx());
    let mut pick = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if let Some(icon) = &look.icon {
            let block = Block::single(ui, icon, text::PAGE, theme.c.text);
            let (rect, response) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
            block.paint(ui.painter(), rect.center() - block.size() / 2.0);
            crate::widgets::announce(&response, egui::Role::Image, icon);
        }
        let choose = Button::new(texts::roles_icon_pick())
            .small()
            .variant(ButtonVariant::Outline)
            .disabled(locked);
        pick = ui.add(choose).clicked() && !locked;
        if look.icon.is_some() {
            let remove = Button::new(texts::roles_icon_remove())
                .small()
                .ghost()
                .disabled(locked);
            if ui.add(remove).clicked() && !locked {
                changed = Some(Look {
                    icon: None,
                    ..look.clone()
                });
            }
        }
    });
    if pick {
        r.icon_picker = Some((role.id, Default::default()));
    }
    if let Some((_, picker)) = r.icon_picker.as_mut().filter(|(id, _)| *id == role.id) {
        // Standard emoji only: no server emoji, no upload.
        let own = crate::screens::chat::own_emoji::OwnEmoji {
            list: &[],
            images: app.images,
        };
        let marked: Vec<String> = look.icon.iter().cloned().collect();
        let label = texts::roles_icon_pick();
        let ctx = ui.ctx().clone();
        match crate::screens::chat::emoji::show(
            &ctx,
            "role-icon",
            label,
            actor,
            own,
            &marked,
            picker,
        ) {
            Some(crate::screens::chat::emoji::PickerEvent::Picked { emoji, .. }) => {
                r.icon_picker = None;
                changed = Some(Look {
                    icon: Some(emoji),
                    ..look.clone()
                });
            }
            Some(crate::screens::chat::emoji::PickerEvent::Closed) => r.icon_picker = None,
            None => {}
        }
    }
    if let Some(next) = changed.filter(|next| *next != look) {
        write_look(app, r, server, role.id, next, Some(look));
    }
}

fn per_row(width: f32) -> usize {
    (((width + 10.0) / 36.0).floor() as usize).max(1)
}

/// Where the swatch `index` of a palette at `area` stands, and whether it is
/// the first of its row.
pub(crate) fn swatch_place(area: Rect, index: usize) -> (Rect, bool) {
    let per_row = per_row(area.width());
    let at = vec2((index % per_row) as f32, (index / per_row) as f32) * 36.0;
    let rect = Rect::from_min_size(area.min + at, vec2(26.0, 26.0));
    (rect, index.is_multiple_of(per_row))
}

/// The swatches of `colors` (`.role-swatch`): 26px, 10 apart both ways,
/// in as many rows as the width needs; the chosen one gets a ring,
/// `disabled` ones are faded. "Keine Farbe" is an empty circle with a
/// stroke across, named `none`. Returns the one clicked.
pub(crate) fn swatches(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    colors: &[RoleColor],
    current: impl Into<Option<RoleColor>>,
    disabled: bool,
    none: &str,
) -> Option<RoleColor> {
    let current = current.into();
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let rows = colors.len().div_ceil(per_row(width));
    let height = rows as f32 * 36.0 - 10.0;
    let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut picked = None;
    for (i, &color) in colors.iter().enumerate() {
        let (rect, _) = swatch_place(area, i);
        let name = match color {
            RoleColor::NoColor => none,
            color => color_name(color),
        };
        let checked = Some(color) == current;
        let response = ui
            .interact(
                rect,
                Id::unique(("gelabber-role-swatch", id, i)),
                if disabled {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            )
            .on_hover_text(name);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, !disabled, checked, name)
        });
        let painter = ui.painter();
        let center = rect.center();
        let fade = |color: Color32| {
            if disabled {
                color.gamma_multiply(0.5)
            } else {
                color
            }
        };
        match theme.role_color(color) {
            Some(fill) => {
                painter.circle_filled(center, 13.0, fade(fill));
            }
            None => {
                let d = 12.5 * std::f32::consts::FRAC_1_SQRT_2;
                painter.line_segment(
                    [center + vec2(-d, d), center + vec2(d, -d)],
                    Stroke::new(1.5, fade(c.muted)),
                );
            }
        }
        painter.circle_stroke(center, 12.5, Stroke::new(1.0, c.border));
        if checked {
            // `0 0 0 2px bg, 0 0 0 4px text`.
            painter.circle_stroke(center, 14.0, Stroke::new(2.0, c.bg));
            painter.circle_stroke(center, 16.0, Stroke::new(2.0, c.text));
        }
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            painter.circle_stroke(center, 19.0, Stroke::new(2.0, c.focus));
        }
        if response.hovered() && !disabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() && !disabled {
            picked = Some(color);
        }
    }
    picked
}
