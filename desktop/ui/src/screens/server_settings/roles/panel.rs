//! A role's panel: its name with what can be done to the whole role, and the
//! tabs with the rest of it. Head and tabs stay in view.

use std::collections::HashSet;

use egui::{Rect, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{ServerDetail, ServerRole};
use gelabber_i18n::{common, roles as role_texts, server_settings as texts};
use uuid::Uuid;

use super::super::hierarchy::{delete_lock, duplicate_lock, role_lock};
use super::super::rows::more_menu;
use super::members::{members_tab, shown_holders};
use super::{Choice, Roles, Tab, Write, dot, duplicate_name, look, may_create, reach, rights};
use crate::app::AppCtx;
use crate::screens::settings::controls::{self, Confirm};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::{Button, IconButton};

/// The head's height; the side list starts with it too.
const HEAD: f32 = 48.0;
/// The panel's forms and lists are no wider.
const MEASURE: f32 = 560.0;

pub(super) fn group_label(ui: &mut Ui, label: &str) {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let block = Block::wrapped(ui, label, text::UI.weight(600.0), theme.c.text, width);
    let size = vec2(width, block.height());
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    block.paint(ui.painter(), rect.min);
    crate::widgets::announce(&response, egui::Role::Heading, label);
    ui.add_space(space::S2);
}

/// What the head's "…" does.
#[derive(Clone, Copy)]
enum Act {
    Preview,
    Duplicate,
    Delete,
}

/// The panel of `chosen` in `rect`; true once "Zurück" to the list was
/// pressed, which only a narrow page has (`back`).
pub(super) fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    (chosen, back): (Choice, bool),
    rect: Rect,
) -> bool {
    let role = role_of(chosen, detail);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD));
    let left = head_row(ui, app, r, (actor, detail), (chosen, back), head);

    let mut top = head.bottom();
    let tabs = tabs_of(chosen);
    if !tabs.contains(&r.tab) {
        r.tab = tabs.first().copied().unwrap_or_default();
    }
    let mut next = None;
    if tabs.len() > 1 {
        let labels: Vec<String> = tabs.iter().map(|tab| tab.label(detail, role)).collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let current = tabs.iter().position(|tab| *tab == r.tab).unwrap_or(0);
        let row = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), 0.0));
        let picked = controls::place(ui, UiBuilder::new().max_rect(row), |ui| {
            crate::widgets::tabs::tabs(ui, "role-tabs", &labels, current)
        });
        // It changes after this frame's content, so a name left by the
        // click still saves.
        next = picked.map(|i| tabs[i]);
        top += control::MD + 1.0;
    }
    let foot = status_line(ui, app, r, (actor, detail), in_voice, rect);
    let body = Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), foot));
    let id = ("role-panel", detail.server.id, chosen, r.tab);
    controls::scroll(ui, body, id, None, |ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        ui.add_space(space::S6);
        // Room for the rows' hover on both sides.
        let width = (ui.available_width() - space::S3).clamp(0.0, MEASURE);
        controls::indented(ui, space::S2, |ui| {
            ui.set_max_width(width - space::S2);
            contents(ui, app, r, (actor, detail), in_voice, chosen, role);
        });
        ui.add_space(space::S10);
    });
    if let Some(tab) = next {
        r.tab = tab;
        r.adding = None;
    }
    left
}

fn role_of(chosen: Choice, detail: &ServerDetail) -> Option<&ServerRole> {
    match chosen {
        Choice::Role(id) => detail.roles.iter().find(|role| role.id == id),
        _ => None,
    }
}

fn tabs_of(chosen: Choice) -> &'static [Tab] {
    match chosen {
        Choice::Owner => &[],
        Choice::Role(_) => &[Tab::Rights, Tab::Look, Tab::Members, Tab::Channels],
        Choice::Base => &[Tab::Rights, Tab::Channels],
    }
}

impl Tab {
    fn label(self, detail: &ServerDetail, role: Option<&ServerRole>) -> String {
        match self {
            Self::Rights => texts::roles_permissions_label().into(),
            Self::Look => texts::roles_tab_look().into(),
            Self::Members => texts::roles_tab_members(
                role.map_or(0, |role| shown_holders(detail, role.id).len()),
            ),
            Self::Channels => texts::roles_tab_channels().into(),
        }
    }
}

fn contents(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    chosen: Choice,
    role: Option<&ServerRole>,
) {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    if chosen == Choice::Owner {
        let (id, said) = ("role-owner", texts::roles_owner_text());
        let label = egui::Role::Label;
        controls::read_paragraph(ui, id, label, said, text::BODY, theme.c.muted, width);
        return;
    }
    // Why the whole role is off: it is ranked too high.
    if let Some(lock) = role.and_then(|role| role_lock(actor, role, detail)) {
        let (id, label) = ("role-lock", egui::Role::Label);
        controls::read_paragraph(ui, id, label, lock.note(), text::META, theme.c.muted, width);
        ui.add_space(space::S6);
    }
    match (r.tab, role) {
        (Tab::Rights, _) => rights::tab(ui, app, r, (actor, detail), in_voice, role),
        (Tab::Look, Some(role)) => look::tab(ui, app, r, (actor, detail), role),
        (Tab::Members, Some(role)) => members_tab(ui, app, r, (actor, detail), role),
        (Tab::Channels, _) => reach::reach(ui, detail, role.map(|role| role.id)),
        _ => {}
    }
}

/// The name, "Als diese Rolle ansehen" and "…"; true once "Zurück" was
/// pressed.
fn head_row(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    (chosen, back): (Choice, bool),
    rect: Rect,
) -> bool {
    let role = role_of(chosen, detail);
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let middle = rect.center().y;
    let mut left = rect.left();
    let mut pressed = false;
    if back {
        let at = Rect::from_min_size(
            pos2(left, middle - control::SM / 2.0),
            egui::Vec2::splat(control::SM),
        );
        let button = IconButton::new(crate::icons::Icon::Chevron, texts::section_roles());
        pressed = ui.add(button.turned(1).at(at)).clicked();
        left = at.right() + space::S2;
    } else {
        left += space::S2;
    }
    let mut right = rect.right();
    let mut act = None;
    // The preview of the owner's rights is the page as it is.
    if chosen != Choice::Owner {
        let label = texts::roles_preview();
        let button = Button::new(label).small();
        let width = button.natural_width(ui);
        let wide = right - left - width > 220.0;
        let mut items = Vec::new();
        if !wide {
            items.push((label, Act::Preview));
        }
        if role.is_some() {
            items.push((texts::roles_duplicate(), Act::Duplicate));
            items.push((texts::roles_delete(), Act::Delete));
        }
        if !items.is_empty() {
            let at = Rect::from_min_size(
                pos2(right - control::SM, middle - control::SM / 2.0),
                egui::Vec2::splat(control::SM),
            );
            act = more_menu(ui, "role", at, texts::roles_more(), &items, |act| {
                matches!(act, Act::Delete)
            });
            right = at.left() - space::S2;
        }
        if wide {
            let at = Rect::from_min_size(
                pos2(right - width, middle - control::SM / 2.0),
                vec2(width, control::SM),
            );
            let clicked = controls::place(ui, UiBuilder::new().max_rect(at), |ui| {
                ui.add(button).clicked()
            });
            if clicked {
                act = Some(Act::Preview);
            }
            right = at.left() - space::S3;
        }
    }
    let (name, color) = match (chosen, role) {
        (Choice::Owner, _) => (role_texts::owner(), None),
        (_, Some(role)) => (role.name.as_str(), theme.role_color(r.color(role))),
        _ => (role_texts::base(), None),
    };
    if color.is_some() {
        dot(ui.painter(), pos2(left + 5.0, middle), color, &theme);
        left += 10.0 + space::S2;
    }
    let block = crate::screens::shell::common::line(
        ui,
        name,
        text::TITLE_SM,
        c.text,
        (right - left).max(0.0),
    );
    let at = pos2(left, middle - block.height() / 2.0);
    block.paint(ui.painter(), at);
    let title = ui.interact(
        Rect::from_min_size(at, block.size()),
        egui::Id::unique("gelabber-role-title"),
        egui::Sense::hover(),
    );
    crate::widgets::announce(&title, egui::Role::Heading, name);
    match (act, role) {
        (Some(Act::Preview), _) => {
            let (server, role) = (detail.server.id, role.map(|role| role.id));
            // Starting already shows a member's settings, without the forms.
            if !app.nav.holds_preview(server, role) {
                crate::screens::shell::preview::start(ui.ctx(), app, server, role);
            }
        }
        (Some(Act::Duplicate), Some(role)) => {
            r.reset_line();
            if let Some(lock) = duplicate_lock(actor, role, detail) {
                r.status.error(ui, lock.note());
            } else if may_create(r, detail) {
                let name = duplicate_name(&detail.roles, &role.name);
                r.writes.push(Write::Create(name.clone()));
                app.client.duplicate_role(detail.server.id, role.id, name);
            }
        }
        (Some(Act::Delete), Some(role)) => {
            r.reset_line();
            if let Some(lock) = delete_lock(actor, role, detail) {
                r.status.error(ui, lock.note());
            } else {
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
        }
        _ => {}
    }
    pressed
}

/// "Gespeichert." with "Rückgängig", or why not, at the panel's foot while
/// there is something to say; where the content above it ends.
fn status_line(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    in_voice: &HashSet<Uuid>,
    rect: Rect,
) -> f32 {
    if r.status.current(ui).is_none() {
        return rect.bottom();
    }
    let height = control::SM + 2.0 * space::S2;
    let row = Rect::from_min_max(pos2(rect.left(), rect.bottom() - height), rect.max);
    let line = Theme::of(ui.ctx()).c.border;
    crate::widgets::rule_h(ui.painter(), line, row.x_range(), row.top());
    let inner = row.shrink2(vec2(space::S2, space::S2));
    let undone = controls::place(ui, UiBuilder::new().max_rect(inner), |ui| {
        let width = ui.available_width();
        r.status.ui(ui, width)
    });
    if undone && let Some((_, back)) = r.undo.take() {
        super::writes::undo(ui, app, r, (actor, detail), in_voice, back);
    }
    row.top()
}
