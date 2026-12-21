use egui::{Color32, Id, Rect, Sense, Ui, pos2, vec2};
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
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, role_color};
use crate::widgets::{Button, ButtonVariant, IconButton, TextField, eased};

/// The two move buttons of a role row, 24 square, 2 apart.
const MOVES_W: f32 = 24.0 + 2.0 + 24.0;

pub(super) fn side_list(
    ui: &mut Ui,
    app: &mut AppCtx,
    r: &mut Roles,
    (actor, detail): (Uuid, &ServerDetail),
    roles: &[ServerRole],
    chosen: Choice,
) {
    let theme = Theme::of(ui.ctx());
    let counts = counts(detail);
    let mut pick = None;
    let mut order = None;
    if roles.len() >= FILTER_FROM {
        let name = texts::roles_filter();
        TextField::new("role-list-filter", &mut r.filter)
            .name(name)
            .placeholder(name)
            .show(ui);
        ui.add_space(8.0);
    } else {
        r.filter.clear();
    }
    let filter = list_filter(roles.len(), &r.filter).map(str::to_owned);
    if list_row(
        ui,
        row(
            "owner".into(),
            Some(theme.c.accent),
            role_texts::owner(),
            1,
            true,
            chosen == Choice::Owner,
        ),
    )
    .0
    {
        pick = Some(Choice::Owner);
    }
    let listed: Vec<&ServerRole> = roles
        .iter()
        .filter(|role| filter.as_ref().is_none_or(|q| matches(&role.name, q)))
        .collect();
    if let Some(query) = filter.as_deref()
        && listed.is_empty()
    {
        ui.add_space(2.0);
        let w = ui.available_width();
        let none = texts::roles_filter_none(query);
        let at = controls::paragraph(ui, &none, text::META, theme.c.muted, w);
        ui.interact(at, Id::unique("gelabber-role-filter-none"), Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &none));
    }
    for role in listed {
        ui.add_space(2.0);
        let count = counts.get(&role.id).copied().unwrap_or(0);
        let locked = role_lock(actor, role, detail).is_some();
        // A filtered list has gaps: no moves while it filters.
        let moves = [Direction::Up, Direction::Down].map(|d| match filter {
            Some(_) => None,
            None => rank::moved(actor, role.id, d, detail),
        });
        let movable = moves.iter().any(Option::is_some);
        let (clicked, actions) = list_row(
            ui,
            Row {
                actions: if movable { MOVES_W } else { 0.0 },
                ..row(
                    role.id.to_string(),
                    role_color(r.color(role)),
                    &role.name,
                    count,
                    locked,
                    chosen == Choice::Role(role.id),
                )
            },
        );
        if clicked {
            pick = Some(Choice::Role(role.id));
        }
        if movable {
            let [up, down] = moves;
            let labels = [
                texts::roles_move_up(&role.name),
                texts::roles_move_down(&role.name),
            ];
            for (i, (next, label)) in [up, down].into_iter().zip(&labels).enumerate() {
                let at = Rect::from_min_size(
                    pos2(actions.left() + i as f32 * 26.0, actions.center().y - 12.0),
                    vec2(24.0, 24.0),
                );
                // The chevron points down; turned twice it points up.
                let button = IconButton::new(Icon::Chevron, label)
                    .size(24.0)
                    .icon_size(14.0)
                    .turned(if i == 0 { 2 } else { 0 })
                    .disabled(next.is_none())
                    .at(at);
                if ui.add(button).clicked() && next.is_some() {
                    order = next;
                }
            }
        }
    }
    ui.add_space(2.0);
    if list_row(
        ui,
        row(
            "base".into(),
            Some(theme.c.muted),
            role_texts::base(),
            detail.members.len(),
            false,
            chosen == Choice::Base,
        ),
    )
    .0
    {
        pick = Some(Choice::Base);
    }
    let server = detail.server.id;
    if let Some(next) = order {
        r.order = Some(Ahead::new(next.clone()));
        let seq = r.next();
        r.track(app, server, Write::Order(seq));
        app.client.reorder_roles(server, next, seq);
    }
    if let Some(choice) = pick {
        r.reset_line();
        r.chosen = Some(choice);
        r.adding = None;
    }
    ui.add_space(16.0);
    let blocked = !may_create(r, detail);
    if ui
        .add(
            Button::new(texts::roles_new())
                .variant(ButtonVariant::Outline)
                .icon(Icon::Plus)
                .fill()
                .disabled(blocked),
        )
        .clicked()
        && !blocked
    {
        r.reset_line();
        let name = next_name(&detail.roles, texts::roles_new());
        let color = next_color(&detail.roles);
        r.track(app, server, Write::Create(name.clone()));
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
    ui.add_space(12.0);
    let w = ui.available_width();
    controls::paragraph(ui, texts::roles_order_hint(), text::META, theme.c.muted, w);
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
    /// The width kept free left of the count for buttons.
    actions: f32,
}

fn row(
    id: String,
    color: Option<Color32>,
    name: &str,
    count: usize,
    locked: bool,
    selected: bool,
) -> Row<'_> {
    Row {
        id,
        color,
        name,
        count,
        locked,
        selected,
        actions: 0.0,
    }
}

/// `.roles-editor__row`: 40 high, dot, name (15px; 600 when chosen), the
/// lock or the move buttons, and the count, right-aligned. Returns whether
/// it was clicked and where the buttons go.
fn list_row(ui: &mut Ui, row: Row) -> (bool, Rect) {
    let Row {
        id,
        color,
        name,
        count,
        locked,
        selected,
        actions,
    } = row;
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
    let response = ui.interact(rect, Id::unique(("gelabber-role-row", id)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, name));
    let hover = eased(
        ui.ctx(),
        response.id,
        response.hovered(),
        Color32::TRANSPARENT,
        c.hover,
    );
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        corner(theme.radius.md),
        if selected { c.selected } else { hover },
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(painter, rect, theme.radius.md, &theme);
    }
    let mid = rect.center().y;
    dot(painter, pos2(rect.left() + 17.0, mid), color, &theme);
    // `min-width: 1.5em` of the 12px count, right-aligned.
    let count_text = gelabber_i18n::intl::count(count as u64);
    let cb = Block::single(ui, &count_text, text::META, c.muted);
    let count_w = cb.width().max(18.0);
    cb.paint(
        painter,
        pos2(rect.right() - 12.0 - cb.width(), mid - cb.height() / 2.0),
    );
    let mut end = rect.right() - 12.0 - count_w - 12.0;
    let buttons = Rect::from_min_max(pos2(end - actions, rect.top()), pos2(end, rect.bottom()));
    if actions > 0.0 {
        end -= actions + 8.0;
    }
    if locked {
        icons::paint(
            painter,
            Icon::Lock,
            pos2(end - 14.0, mid - 7.0),
            14.0,
            c.muted,
        );
        end -= 14.0 + 12.0;
    }
    let style = TextStyle::new(15.0, if selected { 600.0 } else { 400.0 }, 1.35);
    let nb = Block::single(ui, name, style, c.text);
    let left = rect.left() + 34.0;
    let clip = Rect::from_min_max(pos2(left, rect.top()), pos2(end.max(left), rect.bottom()));
    nb.paint(
        &painter.with_clip_rect(clip.intersect(painter.clip_rect())),
        pos2(left, mid - nb.height() / 2.0),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (response.clicked(), buttons)
}
