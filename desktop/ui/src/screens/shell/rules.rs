//! The rules of a server (GEL-160, web servers/Rules.tsx): the dialog that
//! shows them and takes "Akzeptieren", and the notice over the server while
//! the user has not accepted them. The dialog opens by itself once per
//! membership and version while the app runs ([`super::join_steps`]); the
//! notice, the overview and the server menu open it at any time.

use std::collections::HashSet;

use egui::{Context, Id, Rangef, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{Hold, OpState, ServerDetail};
use gelabber_i18n::{common, servers as texts};
use uuid::Uuid;

use super::state::{self, Dialog};
use super::welcome;
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::platform::update::{self, NoticeButton};
use crate::route::Route;
use crate::timeout;
use crate::widgets::modal::ModalWidth;
use crate::widgets::{Button, Modal};

/// Its place among the top notices.
const KEY: &str = "gelabber-rules";
/// Below the shell's 52px header, as the other top notices.
const TOP: f32 = 52.0 + 8.0;
/// Between it and a notice above it.
const GAP: f32 = 8.0;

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

/// "Regeln" on the overview, `gap` under `y`, on a server that has some.
/// Returns the bottom.
pub fn link(ui: &mut Ui, detail: &ServerDetail, (left, y): (f32, f32), gap: f32) -> f32 {
    if !matches!(detail.rules, Some(Some(_))) {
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

/// "Akzeptiere die Regeln, um mitzumachen." with the way to them, until the
/// user accepted; a preview of the server as a role (GEL-110) shows none.
pub fn banner(ctx: &Context, app: &AppCtx, route: &Route) {
    let (Route::Server(server) | Route::Channel(server, _) | Route::ServerSettings(server)) =
        *route
    else {
        return;
    };
    let asked = app.client.with_state(|s| {
        !s.previewing(server) && s.raw_server(server).is_some_and(|v| v.needs_rules)
    });
    if !asked {
        return;
    }
    // Under the notices above it, as the pause of the joins stacks.
    let middle = ctx.content_rect().center().x;
    let top = super::top_notices::bottom_over_others(ctx, Rangef::new(middle, middle), KEY)
        .map_or(TOP, |bottom| (bottom + GAP).max(TOP));
    let text = timeout::sentence(Hold::Rules, app.client.http().server_now());
    let show = [NoticeButton {
        label: texts::rules_show(),
        primary: true,
        external: false,
    }];
    if update::paint_notice(ctx, KEY, top, &text, None, &show, true).is_some() {
        open(ctx, server);
    }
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
    let Some(Some(rules)) = &detail.rules else {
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
