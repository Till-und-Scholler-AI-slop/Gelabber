use std::collections::HashSet;

use egui::{Color32, Id, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{Permission, RoleColor, RolePatch, ServerDetail, ServerRole};
use gelabber_i18n::{common, roles as role_texts, server_settings as texts};
use uuid::Uuid;

use super::super::hierarchy::{delete_lock, duplicate_lock, role_lock, switch_lock};
use super::members::{members_tab, shown_holders};
use super::switches::{permission_row, switches};
use super::writes::{request, write_color, write_toggle};
use super::{
    Choice, Flip, NameField, Offer, Roles, Tab, Toggle, Write, color_name, duplicate_name,
    may_create,
};
use crate::app::AppCtx;
use crate::rules::{FormErrors, ROLE_NAME_MAX, field_message, validate_role_name};
use crate::screens::settings::controls::{self, Confirm};
use crate::text::{self, Block};
use crate::theme::{Theme, role_color};
use crate::widgets::{Button, ButtonVariant, TextField};

/// `.roles-editor__header`: the title, and `actions` wide at the right
/// for its buttons.
fn panel_header(ui: &mut Ui, title: &str, actions: f32) -> Rect {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let room = width - (actions + 12.0).max(140.0);
    let b = Block::wrapped(ui, title, text::TITLE_SM, theme.c.text, room);
    b.paint(
        ui.painter(),
        pos2(rect.left(), rect.center().y - b.height() / 2.0),
    );
    rect
}

pub(super) fn group_label(ui: &mut Ui, label: &str) {
    let theme = Theme::of(ui.ctx());
    let w = ui.available_width();
    controls::paragraph(ui, label, text::UI.weight(600.0), theme.c.text, w);
    ui.add_space(8.0);
}

pub(super) fn owner_panel(ui: &mut Ui, offer: Offer) {
    let theme = Theme::of(ui.ctx());
    panel_header(ui, role_texts::owner(), 0.0);
    ui.add_space(16.0);
    let w = ui.available_width();
    controls::paragraph(ui, texts::roles_owner_text(), text::BODY, theme.c.muted, w);
    ui.add_space(16.0);
    let offered = |p| offer.shows(p);
    switches(ui, "owner", offered, |_| true, |_| None, |_| None, true);
}

pub(super) fn base_panel(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    offer: Offer,
) {
    panel_header(ui, role_texts::base(), 0.0);
    ui.add_space(16.0);
    // `detail` holds the value ahead of the server already.
    let current = detail.server.member_permissions.clone();
    if let Some(flag) = switches(
        ui,
        "base",
        |p| p != Permission::Administrator && offer.shows(p),
        |p| current.contains(&p),
        |_| None,
        |p| switch_lock(actor, Choice::Base, p, detail),
        false,
    ) {
        let flip = Flip {
            target: Choice::Base,
            flag,
            on: !current.contains(&flag),
        };
        request(ui.ctx(), app, r, (actor, detail), in_voice, flip, true);
    }
    ui.add_space(24.0);
    super::reach::reach(ui, app, detail, None);
}

pub(super) fn custom_panel(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    role: &ServerRole,
    offer: Offer,
) {
    let delete_locked = delete_lock(actor, role, detail);
    let duplicate_locked = duplicate_lock(actor, role, detail);
    let label = texts::roles_delete();
    let button_w = |label: &str| Block::single(ui, label, text::UI, Color32::WHITE).width() + 26.0;
    let bw = button_w(label);
    let dw = if offer.duplicate {
        button_w(texts::roles_duplicate()) + 8.0
    } else {
        0.0
    };
    let header = panel_header(ui, &role.name, bw + dw);
    let br = Rect::from_min_size(pos2(header.right() - bw, header.top()), vec2(bw, 32.0));
    let delete = controls::place(ui, UiBuilder::new().max_rect(br), |ui| {
        ui.add(
            Button::new(label)
                .small()
                .variant(ButtonVariant::DangerOutline)
                .disabled(delete_locked.is_some()),
        )
        .clicked()
    });
    if offer.duplicate {
        let dr = Rect::from_min_size(pos2(br.left() - dw, header.top()), vec2(dw - 8.0, 32.0));
        let blocked = duplicate_locked.is_some() || !may_create(r, detail);
        let clicked = controls::place(ui, UiBuilder::new().max_rect(dr), |ui| {
            let button = Button::new(texts::roles_duplicate())
                .small()
                .variant(ButtonVariant::Outline)
                .disabled(blocked);
            match duplicate_locked {
                Some(lock) => ui
                    .add(button.unavailable_focusable())
                    .on_hover_text(lock.note()),
                None => ui.add(button),
            }
            .clicked()
        });
        if clicked && !blocked {
            r.reset_line();
            let name = duplicate_name(&detail.roles, &role.name);
            r.track(app, detail.server.id, Write::Create(name.clone()));
            app.client.duplicate_role(detail.server.id, role.id, name);
        }
    }
    // Why the role or its deletion is off: a role ranked too high, or one
    // whose deletion would take the actor's own `manage_server`.
    if let Some(lock) = delete_locked {
        ui.add_space(16.0);
        let theme = Theme::of(ui.ctx());
        let w = ui.available_width();
        let at = controls::paragraph(ui, lock.note(), text::META, theme.c.muted, w);
        ui.interact(
            at,
            Id::unique(("gelabber-role-lock", role.id)),
            Sense::hover(),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, lock.note()));
    }
    if delete && delete_locked.is_none() {
        controls::ask(
            ui.ctx(),
            Confirm::danger(
                &format!("delete-role:{}", role.id),
                texts::roles_delete_title(&role.name),
                Some(texts::roles_delete_message()),
                common::delete(),
            ),
        );
    }
    ui.add_space(16.0);

    // "Einstellungen" and "Mitglieder (n)". The tab changes after the
    // frame's content, so a name field left by the click still saves.
    let count = shown_holders(detail, role.id).len();
    let members = texts::roles_tab_members(count);
    let tab = controls::chips(
        ui,
        "role-tabs",
        &[texts::roles_tab_settings(), members.as_str()],
        usize::from(r.tab == Tab::Members),
        32.0,
        None,
    );
    ui.add_space(16.0);
    match r.tab {
        Tab::Settings => {
            settings_tab(ui, app, r, (actor, detail), in_voice, role, offer);
            ui.add_space(24.0);
            super::reach::reach(ui, app, detail, Some(role.id));
        }
        Tab::Members => members_tab(ui, app, r, (actor, detail), role),
    }
    if let Some(i) = tab {
        r.tab = if i == 0 { Tab::Settings } else { Tab::Members };
        r.adding = None;
    }
}

/// The custom role's "Einstellungen": name, colour and switches.
fn settings_tab(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    role: &ServerRole,
    offer: Offer,
) {
    let server = detail.server.id;
    let locked = role_lock(actor, role, detail).is_some();
    // The name: saved on Enter or when the field is left, if changed.
    if r.name.as_ref().is_none_or(|f| f.role != role.id) {
        r.name = Some(NameField {
            role: role.id,
            text: role.name.clone(),
            synced: role.name.clone(),
        });
        r.name_errors = FormErrors::default();
    }
    let refused = r.name_errors.field("name").is_some();
    let field = r.name.as_mut().expect("set above");
    // A rename elsewhere (or our own coming back) reaches an untouched
    // field; a refused name stays for its error (`syncRoleName`).
    if field.synced != role.name && !refused {
        if field.text == field.synced || field.text.trim() == role.name {
            field.text = role.name.clone();
        }
        field.synced = role.name.clone();
    }
    let mut text = field.text.clone();
    let focus = r.focus_name == Some(role.id);
    let id = ("role-name", role.id);
    let out = controls::column(ui, ui.available_width().min(320.0), |ui| {
        TextField::new(id, &mut text)
            .label(texts::roles_name_label())
            .hint(Some(texts::roles_name_hint()))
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
                    r.track(app, server, Write::Rename(role.id, seq));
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
    ui.add_space(16.0);

    // "Farbe": the swatches as a radio group.
    group_label(ui, texts::roles_color_label());
    let current = r.color(role);
    if let Some(color) = swatches(ui, role.id, current, offer.colors, locked)
        && color != current
    {
        write_color(app, r, server, role.id, color, Some(current));
    }
    ui.add_space(16.0);

    // "In der Mitgliederliste getrennt anzeigen" (GEL-321): `.roles-hoist`,
    // one switch row between two hairlines.
    let top = ui.cursor().min;
    crate::widgets::rule_h(
        ui.painter(),
        Theme::of(ui.ctx()).c.border,
        top.x..=top.x + ui.available_width(),
        top.y,
    );
    ui.add_space(1.0);
    let hoist = r.toggle(role, Toggle::Hoist);
    if permission_row(
        ui,
        (role.id, "hoist"),
        texts::roles_hoist_label(),
        texts::roles_hoist_hint(),
        hoist,
        locked,
        None,
    ) {
        let toggle = (role.id, Toggle::Hoist);
        write_toggle(app, r, server, toggle, !hoist, Some(hoist));
    }
    // "Jeder darf diese Rolle erwähnen" (GEL-107), the same kind of row.
    let mentionable = r.toggle(role, Toggle::Mentionable);
    if permission_row(
        ui,
        (role.id, "mentionable"),
        texts::roles_mentionable_label(),
        &texts::roles_mentionable_hint(&role.name),
        mentionable,
        locked,
        None,
    ) {
        let toggle = (role.id, Toggle::Mentionable);
        write_toggle(app, r, server, toggle, !mentionable, Some(mentionable));
    }
    ui.add_space(16.0);

    // `role` holds the flags ahead of the server already.
    let flags = role.permissions.clone();
    let administrator = flags.contains(&Permission::Administrator);
    let base = &detail.server.member_permissions;
    let via_base = texts::roles_inherited(role_texts::base());
    // With `administrator` every other flag shows on and fixed; the role
    // keeps the ones it holds for when it is switched off (GEL-319).
    let fixed = |p| {
        if administrator && p != Permission::Administrator {
            Some(texts::roles_included_administrator().to_owned())
        } else {
            base.contains(&p).then(|| via_base.clone())
        }
    };
    // A locked role's panel says why once, above; its switches are off.
    let lock = |p| {
        if locked {
            None
        } else {
            switch_lock(actor, Choice::Role(role.id), p, detail)
        }
    };
    if let Some(flag) = switches(
        ui,
        role.id,
        |p| offer.shows(p),
        |p| flags.contains(&p),
        fixed,
        lock,
        locked,
    ) {
        let flip = Flip {
            target: Choice::Role(role.id),
            flag,
            on: !flags.contains(&flag),
        };
        request(ui.ctx(), app, r, (actor, detail), in_voice, flip, true);
    }
}

/// The swatches of `colors` (`.role-swatch`): 26px, 10 apart both ways,
/// in as many rows as the width needs; the chosen one gets a ring,
/// `disabled` ones are faded. "Keine Farbe" is an empty circle with a
/// stroke across. Returns the one clicked.
fn swatches(
    ui: &mut Ui,
    role: Uuid,
    current: RoleColor,
    colors: &[RoleColor],
    disabled: bool,
) -> Option<RoleColor> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let per_row = (((width + 10.0) / 36.0).floor() as usize).max(1);
    let rows = colors.len().div_ceil(per_row);
    let height = rows as f32 * 36.0 - 10.0;
    let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut picked = None;
    for (i, color) in colors.iter().copied().enumerate() {
        let rect = Rect::from_min_size(
            pos2(
                area.left() + (i % per_row) as f32 * 36.0,
                area.top() + (i / per_row) as f32 * 36.0,
            ),
            vec2(26.0, 26.0),
        );
        let name = color_name(color);
        let checked = color == current;
        let response = ui
            .interact(
                rect,
                Id::unique(("gelabber-role-swatch", role, i)),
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
        match role_color(color) {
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
