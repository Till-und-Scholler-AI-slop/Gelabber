use std::collections::HashMap;

use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::rank::{self, Direction};
use gelabber_client::{NewRole, ServerDetail, ServerRole};
use gelabber_i18n::{roles as role_texts, server_settings as texts};
use uuid::Uuid;

use super::super::hierarchy::role_lock;
use super::picker::matches;
use super::{
    Ahead, Choice, FILTER_FROM, Roles, Write, counts, dot, list_filter, may_create, next_color,
    next_name,
};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, motion as times, space};
use crate::widgets::motion::moved_rect;
use crate::widgets::{Button, IconButton, TextField, eased};

const MOVE: f32 = 24.0;
/// The two move buttons of a role row.
const MOVES_W: f32 = 2.0 * MOVE;

const ROW: f32 = 40.0;

/// A role on its way to another place.
pub(super) struct Drag {
    role: Uuid,
    /// How far under the row's top the pointer took it.
    grab: f32,
}

/// The order with `role` at place `to`, or as near to it as `actor` may
/// bring it.
fn placed(actor: Uuid, role: Uuid, to: usize, detail: &ServerDetail) -> Vec<Uuid> {
    let mut detail = detail.clone();
    let mut order = rank::role_order(&detail);
    loop {
        let at = order.iter().position(|id| *id == role).unwrap_or(to);
        let direction = match at.cmp(&to) {
            std::cmp::Ordering::Equal => return order,
            std::cmp::Ordering::Greater => Direction::Up,
            std::cmp::Ordering::Less => Direction::Down,
        };
        let Some(next) = rank::moved(actor, role, direction, &detail) else {
            return order;
        };
        order = next;
        for role in &mut detail.roles {
            if let Some(at) = order.iter().position(|id| *id == role.id) {
                role.position = at as i32;
            }
        }
    }
}

/// The list in `rect`: the owner, the custom roles from the highest down,
/// every member, "Neue Rolle". A role is dragged to its place, or moved
/// with the arrows its row shows.
pub(super) fn side_list(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    roles: &[ServerRole],
    chosen: Option<Choice>,
    rect: Rect,
) {
    let mut top = rect.top() + space::S2;
    if roles.len() >= FILTER_FROM {
        let name = texts::roles_filter();
        let at = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), f32::INFINITY));
        let used = controls::place(ui, UiBuilder::new().max_rect(at), |ui| {
            TextField::new("role-list-filter", &mut r.filter)
                .name(name)
                .placeholder(name)
                .show(ui)
                .rect
        });
        top = used.bottom() + space::S2;
    } else {
        r.filter.clear();
    }
    let list = Rect::from_min_max(pos2(rect.left(), top), rect.max);
    controls::scroll(ui, list, ("roles-list", detail.server.id), None, |ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        rows(ui, app, r, (actor, detail), roles, chosen);
        ui.add_space(space::S6);
    });
}

fn rows(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    roles: &[ServerRole],
    chosen: Option<Choice>,
) {
    let theme = Theme::of(ui.ctx());
    let counts = counts(detail);
    let filter = list_filter(roles.len(), &r.filter).map(str::to_owned);
    let mut pick = None;
    let next_row = |ui: &mut Ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        rect
    };
    let owner = Row {
        id: "owner".into(),
        color: Some(theme.c.text),
        name: role_texts::owner(),
        count: 1,
        locked: true,
        selected: chosen == Some(Choice::Owner),
        actions: 0.0,
        lifted: false,
    };
    let at = next_row(ui);
    if owner.show(ui, at).response.clicked() {
        pick = Some(Choice::Owner);
    }

    let listed: Vec<&ServerRole> = roles
        .iter()
        .filter(|role| filter.as_ref().is_none_or(|q| matches(&role.name, q)))
        .collect();
    if let Some(query) = filter.as_deref()
        && listed.is_empty()
    {
        let none = texts::roles_filter_none(query);
        let width = ui.available_width();
        let (id, role) = ("role-filter-none", egui::Role::Label);
        controls::read_paragraph(ui, id, role, &none, text::META, theme.c.muted, width);
        ui.add_space(space::S2);
    }
    let order = places(ui, r, (actor, detail), &listed, &counts, chosen, &mut pick);

    let base = Row {
        id: "base".into(),
        color: Some(theme.c.muted),
        name: role_texts::base(),
        count: detail.members.len(),
        locked: false,
        selected: chosen == Some(Choice::Base),
        actions: 0.0,
        lifted: false,
    };
    let at = next_row(ui);
    if base.show(ui, at).response.clicked() {
        pick = Some(Choice::Base);
    }
    let server = detail.server.id;
    if let Some(next) = order {
        r.order = Some(Ahead::new(next.clone()));
        let seq = r.next();
        r.writes.push(Write::Order(seq));
        app.client.reorder_roles(server, next, seq);
    }
    if let Some(choice) = pick {
        r.reset_line();
        r.chosen = Some(choice);
        r.adding = None;
        r.opened = true;
    }
    ui.add_space(space::S2);
    let blocked = !may_create(r, detail);
    let button = Button::new(texts::roles_new())
        .small()
        .ghost()
        .icon(Icon::Plus)
        .disabled(blocked);
    let button = ui.add(button);
    if button.clicked() && !blocked {
        r.reset_line();
        let name = next_name(&detail.roles, texts::roles_new());
        let color = next_color(&detail.roles);
        r.writes.push(Write::Create(name.clone()));
        app.client.create_role(
            server,
            NewRole {
                name,
                color,
                color2: None,
                icon: None,
                permissions: Some(Vec::new()),
            },
        );
    }
}

/// The custom roles' rows, each gliding to its place; the order a drag or a
/// button asks for.
fn places(
    ui: &mut Ui,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    listed: &[&ServerRole],
    counts: &HashMap<Uuid, usize>,
    chosen: Option<Choice>,
    pick: &mut Option<Choice>,
) -> Option<Vec<Uuid>> {
    let theme = Theme::of(ui.ctx());
    // A filtered list has gaps: no moves while it filters.
    let whole = listed.len() == detail.roles.len();
    let size = vec2(ui.available_width(), listed.len() as f32 * ROW);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let mut order = None;
    let mut standing: Vec<Uuid> = listed.iter().map(|role| role.id).collect();
    if let (Some(drag), Some(pointer)) = (&r.drag, pointer) {
        let y = pointer.y - drag.grab - area.top();
        let wanted = (y / ROW).round().max(0.0) as usize;
        let to = wanted.min(listed.len().saturating_sub(1));
        standing = placed(actor, drag.role, to, detail);
    }
    if r.drag.is_some() && !ui.input(|i| i.pointer.primary_down()) {
        r.drag = None;
        let before: Vec<Uuid> = listed.iter().map(|role| role.id).collect();
        order = (standing != before).then(|| standing.clone());
    }
    let dragged = r.drag.as_ref().map(|drag| (drag.role, drag.grab));
    // The dragged row is drawn over the others.
    let mut drawn: Vec<&&ServerRole> = listed.iter().collect();
    drawn.sort_by_key(|role| dragged.is_some_and(|(id, _)| id == role.id));
    for role in drawn {
        let id = Id::unique(("gelabber-role-place", role.id));
        let lifted = dragged.filter(|(id, _)| *id == role.id);
        let place = standing.iter().position(|id| *id == role.id).unwrap_or(0) as f32 * ROW;
        // Under the hand it follows at once; the others glide to their place.
        let (y, time) = match (lifted, pointer) {
            (Some((_, grab)), Some(pointer)) => {
                let limit = (size.y - ROW).max(0.0);
                ((pointer.y - grab - area.top()).clamp(0.0, limit), 0.0)
            }
            _ => (place, times::SMALL),
        };
        let at = Rect::from_min_size(pos2(0.0, y), vec2(size.x, ROW));
        let rect = moved_rect(ui.ctx(), id, at, time).translate(area.min.to_vec2());
        let moves = [Direction::Up, Direction::Down].map(|direction| {
            whole
                .then(|| rank::moved(actor, role.id, direction, detail))
                .flatten()
        });
        let movable = moves.iter().any(Option::is_some);
        let row = Row {
            id: role.id.to_string(),
            color: theme.role_color(r.color(role)),
            name: &role.name,
            count: counts.get(&role.id).copied().unwrap_or(0),
            locked: role_lock(actor, role, detail).is_some(),
            selected: chosen == Some(Choice::Role(role.id)),
            actions: if movable { MOVES_W } else { 0.0 },
            lifted: lifted.is_some(),
        };
        let drawn = row.show(ui, rect);
        if drawn.response.clicked() {
            *pick = Some(Choice::Role(role.id));
        }
        if !movable {
            continue;
        }
        if drawn.response.drag_started()
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            r.drag = Some(Drag {
                role: role.id,
                grab: from.y - rect.top(),
            });
        }
        let labels = [
            texts::roles_move_up(&role.name),
            texts::roles_move_down(&role.name),
        ];
        let next = move_buttons(ui, role.id, &drawn, moves, &labels, lifted.is_some());
        order = order.or(next);
    }
    order
}

/// "Nach oben" and "Nach unten" of a row, which show while the pointer or
/// the keyboard is on it.
fn move_buttons(
    ui: &mut Ui,
    role: Uuid,
    row: &Drawn,
    moves: [Option<Vec<Uuid>>; 2],
    labels: &[String; 2],
    lifted: bool,
) -> Option<Vec<Uuid>> {
    let id = Id::unique(("gelabber-role-moves", role));
    let over = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| row.response.rect.contains(p) && ui.clip_rect().contains(p));
    let within = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let keyboard = crate::widgets::keyboard_focus(ui.ctx());
    let shown = !lifted && (over || (keyboard && (row.response.has_focus() || within)));
    let mut order = None;
    let mut focused = false;
    let mut child = ui.new_child(UiBuilder::new().max_rect(row.actions).id_salt(id));
    child.set_opacity(if shown { 1.0 } else { 0.0 });
    for (i, (next, label)) in moves.into_iter().zip(labels).enumerate() {
        let at = Rect::from_min_size(
            pos2(
                row.actions.left() + i as f32 * MOVE,
                row.actions.center().y - MOVE / 2.0,
            ),
            egui::Vec2::splat(MOVE),
        );
        // The chevron points down; turned twice it points up.
        let button = IconButton::new(Icon::Chevron, label)
            .size(MOVE)
            .icon_size(14.0)
            .turned(if i == 0 { 2 } else { 0 })
            .disabled(next.is_none())
            .at(at);
        let response = child.add(button);
        focused |= response.has_focus();
        if response.clicked() {
            order = next;
        }
    }
    ui.data_mut(|d| d.insert_temp(id, focused));
    order
}

/// A row of the roles list.
struct Row<'a> {
    id: String,
    color: Option<Color32>,
    name: &'a str,
    count: usize,
    /// The lock: the owner, a role the actor does not outrank.
    locked: bool,
    selected: bool,
    /// The width of the buttons left of the count.
    actions: f32,
    /// It follows the pointer.
    lifted: bool,
}

struct Drawn {
    response: egui::Response,
    /// Where the buttons go.
    actions: Rect,
}

impl Row<'_> {
    /// The dot, the name, the lock and how many hold the role.
    fn show(self, ui: &mut Ui, rect: Rect) -> Drawn {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let sense = if self.actions > 0.0 {
            Sense::click_and_drag()
        } else {
            Sense::click()
        };
        let id = Id::unique(("gelabber-role-row", self.id));
        let response = ui.interact(rect, id, sense);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, self.selected, self.name)
        });
        let hover = eased(
            ui.ctx(),
            response.id,
            response.hovered(),
            Color32::TRANSPARENT,
            c.hover,
        );
        let painter = ui.painter();
        let round = corner(theme.radius.sm);
        if self.lifted {
            painter.add(theme.shadow_1.as_shape(rect, round));
            painter.rect_filled(rect, round, c.elevated);
        }
        painter.rect_filled(rect, round, if self.selected { c.selected } else { hover });
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_inset(painter, rect, theme.radius.sm, &theme);
        }
        let mid = rect.center().y;
        dot(painter, pos2(rect.left() + 17.0, mid), self.color, &theme);
        // `min-width: 1.5em` of the 12px count, right-aligned.
        let count = gelabber_i18n::intl::count(self.count as u64);
        let count = Block::single(ui, &count, text::META, c.muted);
        let right = rect.right() - space::S3;
        count.paint(
            painter,
            pos2(right - count.width(), mid - count.height() / 2.0),
        );
        let mut end = right - count.width().max(18.0) - space::S2;
        let actions = Rect::from_min_max(
            pos2(end - self.actions, rect.top()),
            pos2(end, rect.bottom()),
        );
        if self.actions > 0.0 {
            end -= self.actions + space::S1;
        }
        if self.locked {
            let at = pos2(end - 14.0, mid - 7.0);
            icons::paint(painter, Icon::Lock, at, 14.0, c.muted);
            end -= 14.0 + space::S2;
        }
        let weight = if self.selected { 600.0 } else { 400.0 };
        let left = rect.left() + 34.0;
        let name = crate::screens::shell::common::line(
            ui,
            self.name,
            text::UI.weight(weight),
            c.text,
            (end - left).max(0.0),
        );
        name.paint(painter, pos2(left, mid - name.height() / 2.0));
        if self.lifted {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        Drawn { response, actions }
    }
}
