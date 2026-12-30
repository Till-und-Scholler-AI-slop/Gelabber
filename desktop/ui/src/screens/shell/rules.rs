//! The rules of a server (GEL-160, web servers/Rules.tsx): the dialog that
//! shows them and takes "Akzeptieren", and the row on the server's
//! pages while the user has not accepted them. The dialog opens by itself once per
//! membership and version while the app runs ([`super::join_steps`]); the
//! notice, the overview and the server menu open it at any time.

use std::collections::HashSet;

use egui::{Context, Id, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{Hold, OpState, ServerDetail};
use gelabber_i18n::{common, servers as texts};
use uuid::Uuid;

use super::state::{self, Dialog};
use super::welcome;
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::timeout;
use crate::widgets::modal::ModalWidth;
use crate::widgets::{Button, Modal};

/// The rules open in the dialog.
pub struct Reading {
    pub server: Uuid,
    /// The user had not accepted them when it was last drawn.
    asked: bool,
    revealed: HashSet<usize>,
}

impl Reading {
    pub fn new(server: Uuid) -> Self {
        Self {
            server,
            asked: false,
            revealed: HashSet::new(),
        }
    }
}

pub fn open(ctx: &Context, server: Uuid) {
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::Rules(Reading::new(server)));
    });
}

/// "Regeln" on the overview, `gap` under `y`, on a server that has some;
/// [`row`] leads to those still to accept. Returns the bottom.
pub fn link(ui: &mut Ui, detail: &ServerDetail, (left, y): (f32, f32), gap: f32) -> f32 {
    if detail.rules.is_none() || detail.server.needs_rules {
        return y;
    }
    let button = || {
        Button::new(texts::rules_label())
            .small()
            .ghost()
            .icon(Icon::File)
    };
    let size = vec2(button().natural_width(ui), 32.0);
    let rect = Rect::from_min_size(pos2(left, y + gap), size);
    if ui.put(rect, button()).clicked() {
        open(ui.ctx(), detail.server.id);
    }
    rect.bottom()
}

/// "Akzeptiere die Regeln, um mitzumachen." and the way to them in a row
/// at the top of `page`, until the user accepted; a preview of the server
/// as a role (GEL-110) shows none. Returns what is left of the page.
pub fn row(ui: &mut Ui, app: &AppCtx, server: Uuid, page: Rect) -> Rect {
    let asked = app.client.with_state(|s| {
        !s.previewing(server) && s.raw_server(server).is_some_and(|v| v.needs_rules)
    });
    if !asked {
        return page;
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let sentence = timeout::sentence(Hold::Rules, app.client.http().server_now());
    let button = || Button::new(texts::rules_label()).small().primary();
    let button_w = button().natural_width(ui);
    let room = page.width() - 2.0 * space::S4 - button_w - space::S3;
    let block = Block::wrapped(ui, &sentence, text::UI, c.text, room.max(80.0));
    let height = (block.height() + 2.0 * space::S2).max(control::SM + 2.0 * space::S2);
    let row = Rect::from_min_size(page.min, vec2(page.width(), height));
    ui.painter().rect_filled(row, 0.0, c.surface);
    let at = pos2(
        row.left() + space::S4,
        row.center().y - block.height() / 2.0,
    );
    block.paint(ui.painter(), at);
    let said = ui.interact(
        Rect::from_min_size(at, block.size()),
        Id::unique(("rules-row", server)),
        Sense::hover(),
    );
    crate::widgets::announce(&said, egui::Role::Label, &sentence);
    let place = Rect::from_center_size(
        pos2(row.right() - space::S4 - button_w / 2.0, row.center().y),
        vec2(button_w, control::SM),
    );
    if ui.put(place, button()).clicked() {
        open(ui.ctx(), server);
    }
    Rect::from_min_max(row.left_bottom(), page.max)
}

/// The dialog; false once it closes.
pub fn dialog(ui: &mut Ui, app: &mut AppCtx, reading: &mut Reading) -> bool {
    let server = reading.server;
    let ctx = ui.ctx().clone();
    let Some((detail, joined_at, accepting)) = app.client.with_state(|s| {
        let me = s.me()?.id;
        let detail = s.raw_detail(server)?.clone();
        let joined_at = detail
            .members
            .iter()
            .find(|m| m.user_id == me)
            .map(|m| m.joined_at);
        let op = s.op(&format!("accept_rules:{server}"));
        Some((detail, joined_at, matches!(op, Some(OpState::Pending))))
    }) else {
        return false;
    };
    let Some(rules) = &detail.rules else {
        return false;
    };
    let asked = detail.server.needs_rules;
    // Accepted, here or on another device.
    if std::mem::replace(&mut reading.asked, asked) && !asked {
        return false;
    }
    let (mut accept, mut close) = (false, false);
    let mut footer = |ui: &mut Ui| {
        if !asked {
            close = ui.add(Button::new(common::done()).primary()).clicked();
            return;
        }
        let label = texts::rules_accept();
        let button = Button::new(label)
            .primary()
            .pending(accepting.then_some(label));
        accept = ui.add(button).clicked() && !accepting;
        close = ui.add(Button::new(texts::rules_later()).ghost()).clicked();
    };
    let title = texts::rules_title(&detail.server.name);
    let output = Modal::new(("rules", server), &title)
        .width(ModalWidth::Wide)
        .show(
            &ctx,
            |ui| {
                let width = ui.available_width();
                let laid =
                    welcome::lay_out(ui, app, &detail, &rules.text, width, &reading.revealed);
                let size = vec2(width, welcome::height(&laid));
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                laid.paint(
                    ui,
                    rect.min + vec2(0.0, laid.margin_top),
                    Id::unique(("rules-text", server)),
                    true,
                    None,
                )
                .action
            },
            Some(&mut footer),
        );
    if let Some(action) = output.inner {
        welcome::act(ui, app, action, &mut reading.revealed);
    }
    if accept {
        app.client.accept_rules(server, rules.version);
    }
    if !close && !output.close_requested {
        return true;
    }
    if let Some(joined_at) = joined_at.filter(|_| asked) {
        state::with(&ctx, |s| {
            s.closed_rules.insert((server, joined_at, rules.version));
        });
    }
    false
}
