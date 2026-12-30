//! "Rechte" of a role: in words what it adds to what every member may do,
//! then its switches in four groups. What every member has already is one
//! line per group.

use std::collections::HashSet;

use egui::{Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{Permission, ServerDetail, ServerRole};
use gelabber_i18n::{roles as role_texts, server_settings as texts};
use uuid::Uuid;

use super::super::hierarchy::{Lock, role_lock, switch_lock};
use super::permissions::{GROUPS, holds, named};
use super::writes::request;
use super::{Choice, Flip, Roles};
use crate::app::AppCtx;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Switch, eased, focus_ring_inset, keyboard_focus, motion};

/// The ids of the groups' lines about what every member has.
const INHERITED: [&str; 4] = [
    "role-inherited-text",
    "role-inherited-voice",
    "role-inherited-moderation",
    "role-inherited-server",
];

/// How a flag shows in its group.
enum Shown {
    Switch {
        on: bool,
        /// Why it cannot be flipped.
        fixed: Option<&'static str>,
    },
    /// Every member has it.
    Inherited,
}

/// The rights of `role`, or of "Alle Mitglieder" (`None`).
pub(super) fn tab(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    role: Option<&ServerRole>,
) {
    let base = &detail.server.member_permissions;
    let (target, flags) = match role {
        Some(role) => (Choice::Role(role.id), role.permissions.clone()),
        None => (Choice::Base, base.clone()),
    };
    let administrator = flags.contains(&Permission::Administrator);
    let locked = role.is_some_and(|role| role_lock(actor, role, detail).is_some());
    let chosen = role.is_some_and(|role| role.self_assignable);
    if let Some(role) = role {
        let base = base.clone();
        let adds = |flag| {
            if administrator {
                flag == Permission::Administrator
            } else {
                holds(&flags, flag) && !holds(&base, flag)
            }
        };
        if let Some(flag) = sentence(ui, role.id, adds) {
            r.reveal = Some(flag);
        }
        ui.add_space(space::S6);
    }
    if chosen && !locked {
        let c = Theme::of(ui.ctx()).c;
        let (id, note) = ("role-self-assignable", Lock::SelfAssignable.note());
        let width = ui.available_width();
        let label = egui::Role::Label;
        controls::read_paragraph(ui, id, label, note, text::META, c.muted, width);
        ui.add_space(space::S6);
    }
    let shown = |flag: Permission| {
        if role.is_some() && flag != Permission::Administrator && holds(base, flag) {
            return Shown::Inherited;
        }
        let included =
            flag == Permission::PinMessages && flags.contains(&Permission::ManageMessages);
        let on = included || flags.contains(&flag);
        let fixed = if included {
            Some(texts::roles_included_delete())
        } else if locked || chosen {
            // Said once, above.
            Some("")
        } else {
            switch_lock(actor, target, flag, detail).map(Lock::note)
        };
        Shown::Switch { on, fixed }
    };
    let mut flipped = None;
    for (i, (title, group)) in GROUPS.into_iter().enumerate() {
        // An administrator has every other right.
        if administrator && !group.contains(&Permission::Administrator) {
            continue;
        }
        let mut inherited = Vec::new();
        let mut switches = Vec::new();
        for flag in group {
            // Nobody makes everyone an administrator (GEL-319).
            if (role.is_none() && *flag == Permission::Administrator)
                || (administrator && *flag != Permission::Administrator)
            {
                continue;
            }
            match shown(*flag) {
                Shown::Inherited => inherited.push(named(*flag).0),
                Shown::Switch { on, fixed } => switches.push((*flag, on, fixed)),
            }
        }
        if i > 0 && !administrator {
            ui.add_space(space::S6);
        }
        super::panel::group_label(ui, title());
        for (flag, on, fixed) in switches {
            let reveal = r.reveal == Some(flag);
            if switch(ui, (target, flag), flag, on, fixed, reveal) {
                flipped = Some(flag);
            }
            if reveal {
                r.reveal = None;
            }
        }
        if !inherited.is_empty() {
            ui.add_space(space::S2);
            let line = texts::roles_inherited_list(role_texts::base(), &inherited.join(", "));
            let c = Theme::of(ui.ctx()).c;
            let width = ui.available_width();
            let id = INHERITED[i];
            let label = egui::Role::Label;
            controls::read_paragraph(ui, id, label, &line, text::META, c.muted, width);
        }
    }
    if let Some(flag) = flipped {
        let on = !flags.contains(&flag);
        let flip = Flip { target, flag, on };
        request(ui.ctx(), app, r, (actor, detail), in_voice, flip, true);
    }
}

/// "Kann zusätzlich: Mitglieder moderieren, Nachrichten löschen": each word
/// leads to its switch, and is returned when clicked. One comes and goes
/// with its switch.
fn sentence(ui: &mut Ui, role: Uuid, adds: impl Fn(Permission) -> bool) -> Option<Permission> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let words: Vec<(Permission, f32)> = GROUPS
        .iter()
        .flat_map(|(_, group)| group.iter().copied())
        .filter_map(|flag| {
            let id = Id::unique(("gelabber-role-word", role, flag));
            let t = motion::toggled(ui.ctx(), id, adds(flag));
            (t > 0.0).then_some((flag, t))
        })
        .collect();
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let plain = |ui: &mut Ui, said: &str, color| {
            let block = Block::single(ui, said, text::BODY, color);
            let (rect, response) = ui.allocate_exact_size(block.size(), Sense::hover());
            block.paint(ui.painter(), rect.min);
            crate::widgets::announce(&response, egui::Role::Label, said.trim());
        };
        if words.is_empty() {
            plain(ui, texts::roles_adds_nothing(), c.muted);
            return;
        }
        plain(ui, texts::roles_adds(), c.muted);
        ui.add_space(space::S1);
        let last = words.len() - 1;
        for (i, (flag, t)) in words.iter().enumerate() {
            let (label, _) = named(*flag);
            let comma = if i == last { "" } else { ", " };
            let color = c.text.gamma_multiply(*t);
            let block = Block::single(ui, &format!("{label}{comma}"), text::BODY, color);
            let word = Block::single(ui, label, text::BODY, color).width();
            let (rect, _) = ui.allocate_exact_size(block.size(), Sense::hover());
            block.paint(ui.painter(), rect.min);
            let at = rect.with_max_x(rect.left() + word);
            let id = Id::unique(("gelabber-role-word-link", role, *flag));
            let response = ui.interact(at, id, Sense::click());
            crate::widgets::announce(&response, egui::Role::Link, label);
            let line = eased(
                ui.ctx(),
                id.with("hover"),
                response.hovered(),
                c.border_strong,
                c.text,
            );
            crate::widgets::rule_h(ui.painter(), line, at.x_range(), at.bottom() - 2.0);
            if response.has_focus() && keyboard_focus(ui.ctx()) {
                crate::widgets::focus_ring(ui.painter(), at, 3.0, &theme);
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                clicked = Some(*flag);
            }
        }
    });
    clicked
}

/// A right's row: its name, why it is fixed, and the switch; the row flips
/// it. What the name does not say is its tooltip.
fn switch(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    flag: Permission,
    on: bool,
    fixed: Option<&str>,
    reveal: bool,
) -> bool {
    let (label, hint) = named(flag);
    let inset = if flag == Permission::PinMessages {
        space::S6
    } else {
        0.0
    };
    let row = Row {
        label,
        hint,
        note: fixed.filter(|note| !note.is_empty()),
        disabled: fixed.is_some(),
        inset,
        reveal,
    };
    row.show(ui, id, on)
}

/// A labelled switch of the editor.
#[derive(Clone, Copy, Default)]
pub(super) struct Row<'a> {
    pub label: &'a str,
    /// The tooltip, empty for none.
    pub hint: &'a str,
    /// Why it is off, under the label.
    pub note: Option<&'a str>,
    pub disabled: bool,
    pub inset: f32,
    /// Scrolls here and takes the focus.
    pub reveal: bool,
}

impl Row<'_> {
    /// True when it was flipped.
    pub fn show(self, ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, on: bool) -> bool {
        const SWITCH: egui::Vec2 = vec2(38.0, 22.0);
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let width = ui.available_width();
        let room = (width - self.inset - SWITCH.x - space::S4).max(40.0);
        let ink = if self.disabled { c.muted } else { c.text };
        let label = Block::wrapped(ui, self.label, text::UI, ink, room);
        let note = self
            .note
            .map(|note| Block::wrapped(ui, note, text::META, c.muted, room));
        let text_h = label.height() + note.as_ref().map_or(0.0, Block::height);
        let height = (text_h + 2.0 * space::S2).max(40.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let id = Id::unique(("gelabber-role-permission", id));
        let sense = if self.disabled {
            Sense::hover()
        } else {
            Sense::click()
        };
        let response = ui.interact(rect, id, sense);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Switch, !self.disabled, on, self.label)
        });
        let said = [self.note.unwrap_or_default(), self.hint];
        let said = said.into_iter().find(|said| !said.is_empty());
        if let Some(said) = said {
            ui.ctx()
                .accesskit_node_builder(id, |node| node.set_description(said));
        }
        if self.reveal {
            ui.scroll_to_rect(rect.expand(space::S6), Some(egui::Align::Center));
            crate::widgets::set_keyboard_focus(ui.ctx(), true);
            response.request_focus();
        }
        let shown = rect.expand2(vec2(space::S2, 0.0));
        let over = response.hovered() && !self.disabled;
        let none = egui::Color32::TRANSPARENT;
        let fill = eased(ui.ctx(), id.with("hover"), over, none, c.hover);
        ui.painter()
            .rect_filled(shown, crate::theme::corner(theme.radius.sm), fill);
        if response.has_focus() && keyboard_focus(ui.ctx()) {
            focus_ring_inset(ui.painter(), shown, theme.radius.sm, &theme);
        }
        let top = pos2(rect.left() + self.inset, rect.center().y - text_h / 2.0);
        label.paint(ui.painter(), top);
        if let Some(note) = &note {
            note.paint(ui.painter(), top + vec2(0.0, label.height()));
        }
        let at = Rect::from_min_size(
            pos2(rect.right() - SWITCH.x, rect.center().y - SWITCH.y / 2.0),
            SWITCH,
        );
        let mut value = on;
        // The row is the control; its switch only shows it.
        let switch = controls::place(ui, UiBuilder::new().max_rect(at).id_salt(id), |ui| {
            ui.add(Switch::new(&mut value).disabled(self.disabled))
        });
        switch.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Switch, !self.disabled, on, self.label)
        });
        if over {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if !self.hint.is_empty() {
            Tooltip::new(self.hint).on_hover_or_focus(&response, Side::Above);
        }
        !self.disabled && (response.clicked() || switch.changed())
    }
}
