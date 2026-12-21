use egui::{Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{Member, Role, ServerDetail, ServerRole};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::super::hierarchy::{Lock, add_lock, remove_lock};
use super::picker::{matches, row_x};
use super::{ADD_MAX, Adding, Roles};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{Avatar, Button, ButtonVariant, Checkbox, IconButton, Popover, TextField};

/// The members of `detail` who hold `role`, in the detail's order.
pub(super) fn shown_holders(detail: &ServerDetail, role: Uuid) -> Vec<&Member> {
    detail
        .members
        .iter()
        .filter(|m| m.role_ids.contains(&role))
        .collect()
}

/// Whom "Mitglieder hinzufügen" offers for `role`: members who do not
/// hold it, never the owner, whose name holds `query`.
fn candidates<'a>(detail: &'a ServerDetail, role: Uuid, query: &str) -> Vec<&'a Member> {
    detail
        .members
        .iter()
        .filter(|m| m.role != Role::Owner && !m.role_ids.contains(&role) && matches(&m.name, query))
        .collect()
}

/// One member chosen or let go in "Mitglieder hinzufügen": at most
/// [`ADD_MAX`] at once.
fn toggle_chosen(chosen: &[Uuid], id: Uuid) -> Vec<Uuid> {
    if chosen.contains(&id) {
        chosen.iter().copied().filter(|x| *x != id).collect()
    } else if chosen.len() < ADD_MAX {
        chosen.iter().copied().chain([id]).collect()
    } else {
        chosen.to_vec()
    }
}

/// A muted note, read out as well.
fn note(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, note: &str) {
    let theme = Theme::of(ui.ctx());
    let w = ui.available_width();
    let at = controls::paragraph(ui, note, text::META, theme.c.muted, w);
    ui.interact(at, Id::unique(("gelabber-role-note", id)), Sense::hover())
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, note));
}

/// The custom role's "Mitglieder" (GEL-88): who holds it, each with a
/// remove button, and "Mitglieder hinzufügen". A role ranked too high is
/// off whole (the panel's note above says why); one carrying a flag the
/// actor lacks cannot be given; a remove that would take the actor's own
/// `manage_server` is off.
pub(super) fn members_tab(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    role: &ServerRole,
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let server = detail.server.id;
    let add_locked = add_lock(actor, role, detail);
    let open = r.adding.as_ref().is_some_and(|a| a.role == role.id);
    let button = ui.add(
        Button::new(texts::roles_members_add())
            .small()
            .variant(ButtonVariant::Outline)
            .icon(Icon::Plus)
            .disabled(add_locked.is_some()),
    );
    if button.clicked() && add_locked.is_none() {
        r.adding = (!open).then(|| Adding {
            role: role.id,
            ..Adding::default()
        });
    }
    if add_locked == Some(Lock::NotHeld) {
        ui.add_space(8.0);
        note(ui, ("add", role.id), Lock::NotHeld.note());
    }
    ui.add_space(16.0);
    let holders = shown_holders(detail, role.id);
    if holders.is_empty() {
        note(ui, ("empty", role.id), texts::roles_members_empty());
    } else {
        let top = ui.cursor().min;
        let width = ui.available_width();
        crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
        ui.add_space(1.0);
        let mut removed = None;
        for m in holders {
            let lock = remove_lock(actor, role, m.user_id, detail);
            if removable_row(ui, app, m, lock.map(Lock::note)) {
                removed = Some(m.user_id);
            }
        }
        if let Some(user) = removed {
            r.change_holders(app, server, role.id, Vec::new(), vec![user]);
        }
    }
    if add_locked.is_some() || !r.adding.as_ref().is_some_and(|a| a.role == role.id) {
        return;
    }
    let mut adding = r.adding.take().expect("open");
    let shown = Popover::new(("role-add-members", role.id), button.rect)
        .min_width(280.0)
        .padding(12.0)
        .show(ui.ctx(), |ui| add_list(ui, app, detail, &mut adding));
    match shown {
        // Esc or a press outside.
        None => {}
        Some(true) => r.change_holders(app, server, role.id, adding.chosen, Vec::new()),
        Some(false) => r.adding = Some(adding),
    }
}

/// A holder in the role's Mitglieder, or a single member of a channel
/// (GEL-99): 48 high, avatar, name and the remove button, a hairline under
/// it; `off` says why the button is off. True when the button was clicked.
pub(crate) fn removable_row(ui: &mut Ui, app: &AppCtx, member: &Member, off: Option<&str>) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
    let mid = rect.center().y;
    let av = Rect::from_min_size(pos2(rect.left(), mid - 16.0), vec2(32.0, 32.0));
    Avatar::new(Some(member.user_id), &member.name)
        .image(member.avatar_url.as_deref(), app.images)
        .paint(ui, av);
    let label = texts::roles_members_remove(&member.name);
    let br = Rect::from_min_size(pos2(rect.right() - 32.0, mid - 16.0), vec2(32.0, 32.0));
    let mut button = IconButton::new(Icon::Close, &label)
        .size(32.0)
        .icon_size(16.0)
        .disabled(off.is_some())
        .at(br);
    if let Some(off) = off {
        button = button.title(off);
    }
    let clicked = ui.add(button).clicked() && off.is_none();
    let nb = Block::single(ui, &member.name, text::UI, c.text);
    let left = av.right() + 12.0;
    let clip = Rect::from_min_max(
        pos2(left, rect.top()),
        pos2((br.left() - 12.0).max(left), rect.bottom()),
    );
    nb.paint(
        &ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())),
        pos2(left, mid - nb.height() / 2.0),
    );
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), rect.bottom() - 1.0);
    clicked
}

/// "Mitglieder hinzufügen": the search, a checkbox row per member it
/// offers (at most [`ADD_MAX`] chosen), and "Hinzufügen" with the count.
/// True when that was pressed with someone chosen.
fn add_list(ui: &mut Ui, app: &AppCtx, detail: &ServerDetail, adding: &mut Adding) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let width = ui.available_width();
    let name = texts::roles_members_search();
    let out = TextField::new(("role-add-search", adding.role), &mut adding.query)
        .name(name)
        .placeholder(name)
        .show(ui);
    crate::widgets::popover::autofocus(&out.response);
    ui.add_space(6.0);
    let offered = candidates(detail, adding.role, &adding.query);
    if offered.is_empty() {
        let b = Block::wrapped(
            ui,
            texts::roles_members_none_found(),
            text::META,
            c.muted,
            width - 8.0,
        );
        let (er, _) = ui.allocate_exact_size(vec2(width, b.height() + 8.0), Sense::hover());
        b.paint(ui.painter(), pos2(er.left() + 4.0, er.top() + 4.0));
    }
    let full = adding.chosen.len() >= ADD_MAX;
    let mut toggled = None;
    egui::ScrollArea::vertical()
        .id_salt(("role-add-list", adding.role))
        .max_height(8.0 * 36.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            for m in offered {
                let mut on = adding.chosen.contains(&m.user_id);
                let off = full && !on;
                let (row, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
                let response = ui.interact(
                    row,
                    Id::unique(("gelabber-role-add-row", m.user_id)),
                    if off { Sense::hover() } else { Sense::click() },
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::CheckBox, !off, on, &m.name)
                });
                let mid = row.center().y;
                let check =
                    Rect::from_min_size(pos2(row.left() + 4.0, mid - 8.0), vec2(16.0, 16.0));
                controls::place(ui, UiBuilder::new().max_rect(check), |ui| {
                    ui.add(Checkbox::new(&mut on).size(16.0).decorative().disabled(off))
                });
                let av =
                    Rect::from_min_size(pos2(check.right() + 12.0, mid - 12.0), vec2(24.0, 24.0));
                Avatar::new(Some(m.user_id), &m.name)
                    .image(m.avatar_url.as_deref(), app.images)
                    .size(crate::widgets::AvatarSize::Px(24))
                    .paint(ui, av);
                let nb = Block::single(ui, &m.name, text::BODY, c.text);
                let x = av.right() + 10.0;
                let clip =
                    Rect::from_min_max(pos2(x, row.top()), pos2(row.right() - 4.0, row.bottom()));
                nb.paint(
                    &ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())),
                    pos2(x, mid - nb.height() / 2.0),
                );
                if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                    crate::widgets::focus_ring(ui.painter(), row, theme.radius.sm, &theme);
                }
                if response.hovered() && !off {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() && !off {
                    toggled = Some(m.user_id);
                }
            }
        });
    if let Some(id) = toggled {
        adding.chosen = toggle_chosen(&adding.chosen, id);
    }
    if full {
        ui.add_space(6.0);
        note(ui, ("limit", adding.role), texts::roles_members_limit());
    }
    // `.role-picker__divider`: margin 8 0 8.
    ui.add_space(8.0);
    let y = ui.cursor().min.y;
    crate::widgets::rule_h(ui.painter(), c.border, row_x(ui, width), y);
    ui.add_space(1.0 + 8.0);
    let count = adding.chosen.len();
    let label = if count == 0 {
        texts::roles_members_confirm().to_owned()
    } else {
        texts::roles_members_confirm_count(count)
    };
    ui.add(
        Button::new(&label)
            .small()
            .primary()
            .fill()
            .disabled(count == 0),
    )
    .clicked()
        && count > 0
}

#[cfg(test)]
mod tests {
    use super::super::writes::tests::Panel;
    use super::*;

    /// Whom "Mitglieder hinzufügen" offers, its search, its limit of 50,
    /// and the picker's search (GEL-88).
    #[test]
    fn adding_offers_members_without_the_role_and_never_the_owner() {
        let p = Panel::new();
        let role = p.role();
        let p = p.with_kai_and_mia(&[role]);
        let names = |query: &str| -> Vec<String> {
            candidates(&p.detail, role, query)
                .into_iter()
                .map(|m| m.name.clone())
                .collect()
        };
        // Lena owns the server; Mia holds the role.
        assert_eq!(names(""), ["Kai"]);
        assert_eq!(names(" KA "), ["Kai"]);
        assert!(names("x").is_empty());
        let other: Uuid = crate::app::testkit::STAMMGAESTE.parse().unwrap();
        assert_eq!(candidates(&p.detail, other, "").len(), 2, "Kai and Mia");

        let many: Vec<Uuid> = (0..ADD_MAX as u128).map(Uuid::from_u128).collect();
        let more = Uuid::from_u128(1000);
        assert_eq!(toggle_chosen(&many, more), many, "no 51st");
        assert_eq!(toggle_chosen(&many, many[0]).len(), ADD_MAX - 1);
        assert_eq!(toggle_chosen(&many[1..], more).len(), ADD_MAX);

        assert!(matches("Stammgäste", "STAMM"));
        assert!(matches("Stammgäste", "gäs"));
        assert!(matches("Stammgäste", ""));
        assert!(!matches("Stammgäste", "mod"));
    }
}
