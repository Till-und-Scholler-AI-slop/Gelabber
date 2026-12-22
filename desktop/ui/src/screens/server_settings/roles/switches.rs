use egui::{Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::Permission;
use gelabber_i18n::server_settings as texts;

use super::super::PERMISSIONS;
use super::super::hierarchy::Lock;
use super::panel::group_label;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::Switch;

/// "Rechte": the switches in canonical order, those `offered` says
/// ("Administrator" never on "Alle Mitglieder", GEL-319). A flag `fixed`
/// shows on and fixed with its note ("über „Alle Mitglieder“", "in
/// „Administrator“ enthalten"); a `lock`ed one is fixed with its reason.
/// Returns the flag flipped.
pub(super) fn switches(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    offered: impl Fn(Permission) -> bool,
    checked: impl Fn(Permission) -> bool,
    fixed: impl Fn(Permission) -> Option<String>,
    lock: impl Fn(Permission) -> Option<Lock>,
    disabled: bool,
) -> Option<Permission> {
    let theme = Theme::of(ui.ctx());
    group_label(ui, texts::roles_permissions_label());
    let top = ui.cursor().min;
    crate::widgets::rule_h(
        ui.painter(),
        theme.c.border,
        top.x..=top.x + ui.available_width(),
        top.y,
    );
    ui.add_space(1.0);
    let mut flipped = None;
    for (i, (flag, label, hint)) in PERMISSIONS.into_iter().enumerate() {
        if !offered(flag) {
            continue;
        }
        let fixed = fixed(flag);
        let on = fixed.is_some() || checked(flag);
        let lock = if fixed.is_some() { None } else { lock(flag) };
        // The panel says that one once, above the switches.
        let said = lock.filter(|lock| *lock != Lock::SelfAssignable);
        let note = fixed.as_deref().or(said.map(Lock::note));
        if permission_row(
            ui,
            (id, i),
            label(),
            hint(),
            on,
            disabled || fixed.is_some() || lock.is_some(),
            note,
        ) {
            flipped = Some(flag);
        }
    }
    flipped
}

/// `.roles-permission`: label and hint, the note, the switch; 42 high at
/// least, 4px above and below, a hairline under it. The row toggles.
pub(super) fn permission_row(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    hint: &str,
    on: bool,
    disabled: bool,
    note: Option<&str>,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let note_block = note.map(|n| Block::single(ui, n, text::META, c.muted));
    let note_w = note_block.as_ref().map_or(0.0, |b| b.width() + 12.0);
    let text_w = (width - 38.0 - 12.0 - note_w).max(40.0);
    let lb = Block::wrapped(ui, label, text::UI, c.text, text_w);
    let hb = Block::wrapped(ui, hint, text::META, c.muted, text_w);
    let content_h = lb.height() + 2.0 + hb.height();
    let height = (content_h + 8.0).max(42.0) + 1.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let row_id = Id::unique(("gelabber-role-permission", id));
    let response = ui.interact(
        rect,
        row_id,
        if disabled {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, !disabled, on, label));
    let painter = ui.painter();
    let inner_mid = rect.top() + (height - 1.0) / 2.0;
    let text_top = inner_mid - content_h / 2.0;
    lb.paint(painter, pos2(rect.left(), text_top));
    hb.paint(painter, pos2(rect.left(), text_top + lb.height() + 2.0));
    if let (Some(b), Some(note)) = (&note_block, note) {
        let at = pos2(
            rect.right() - 38.0 - 12.0 - b.width(),
            inner_mid - b.height() / 2.0,
        );
        b.paint(painter, at);
        // Read out as well: why the switch is fixed.
        ui.interact(
            Rect::from_min_size(at, vec2(b.width(), b.height())),
            row_id.with("note"),
            Sense::hover(),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, note));
    }
    crate::widgets::rule_h(painter, c.border, rect.x_range(), rect.bottom() - 1.0);
    let sw = Rect::from_min_size(
        pos2(rect.right() - 38.0, inner_mid - 11.0),
        vec2(38.0, 22.0),
    );
    let mut value = on;
    let switch = controls::place(ui, UiBuilder::new().max_rect(sw).id_salt(row_id), |ui| {
        ui.add(Switch::new(&mut value).disabled(disabled))
    });
    switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, !disabled, on, label));
    if response.hovered() && !disabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    !disabled && (response.clicked() || switch.changed())
}
