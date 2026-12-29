//! "Deine Anfragen" (pages/OwnRequestsPage.tsx, GEL-150): the requests to
//! join a server that wait, and those declined until a new one is possible.
//! A place of its own: a request outlives the server's listing and the
//! directory.

use egui::{Id, Rect, Sense, Ui, pos2, vec2};
use gelabber_client::{OwnJoinRequest, RequestState};
use gelabber_i18n::discovery as texts;
use uuid::Uuid;

use super::{Answer, State};
use crate::app::AppCtx;
use crate::route::Route;
use crate::rules::format_day;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{Button, empty};

#[derive(Default)]
pub(super) struct Own {
    rows: Option<Vec<OwnJoinRequest>>,
    request: Option<Answer<Vec<OwnJoinRequest>>>,
    failed: bool,
    /// Read again on the next frame.
    pub(super) stale: bool,
    /// The pass they were last shown in: a new visit reads again.
    drawn: Option<u64>,
}

impl Own {
    pub(super) fn withdrawn(&mut self, server: Uuid) {
        if let Some(rows) = &mut self.rows {
            rows.retain(|request| request.server_id != server);
        }
    }

    fn follow(&mut self, ctx: &egui::Context, app: &AppCtx) {
        let frame = ctx.cumulative_frame_nr();
        self.stale |= self.drawn.is_none_or(|drawn| drawn + 1 < frame);
        self.drawn = Some(frame);
        if let Some(result) = poll(&mut self.request) {
            self.failed = result.is_err();
            match result {
                Ok(rows) => self.rows = Some(rows),
                Err(error) => tracing::warn!("own requests to join: {error}"),
            }
        }
        if self.stale && self.request.is_none() {
            self.stale = false;
            let http = app.client.http().clone();
            self.request = Some(Pending::spawn(app.client, async move {
                http.own_join_requests().await
            }));
        }
    }
}

/// Whether the account has any, for "Server hinzufügen"; read on every
/// visit.
pub fn any(ctx: &egui::Context, app: &AppCtx) -> bool {
    super::with(ctx, |s| {
        super::follow_account(s, super::account(app));
        s.own.follow(ctx, app);
        s.own.rows.as_ref().is_some_and(|rows| !rows.is_empty())
    })
}

pub fn page(ui: &mut Ui, app: &mut AppCtx) {
    let state = super::shared(ui.ctx());
    let mut guard = state.lock();
    let s = &mut *guard;
    super::follow_account(s, super::account(app));
    super::take_answers(app, s);
    s.own.follow(ui.ctx(), app);
    let page = ui.max_rect();
    super::column(ui, "own-requests", texts::own_title(), |ui| {
        content(ui, app, s, page);
    });
}

fn content(ui: &mut Ui, app: &mut AppCtx, s: &mut State, page: Rect) {
    let Some(rows) = s.own.rows.clone() else {
        if s.own.failed {
            let loading = s.own.request.is_some();
            s.own.stale |= crate::widgets::load_error(ui, texts::own_load_failed(), loading);
        } else {
            crate::widgets::skeleton::rows(ui, 2);
        }
        return;
    };
    if rows.is_empty() {
        let listed = super::shown(&s.status) == Some(true);
        let way = if listed {
            texts::own_empty_discover()
        } else {
            gelabber_i18n::servers::join_title()
        };
        let rest = super::rest(ui, page);
        if empty(ui, rest, texts::own_empty(), vec![Button::new(way)]).is_some() {
            if listed {
                app.nav
                    .navigate(&Route::Discover(Default::default()).path());
            } else {
                crate::screens::shell::join::open(ui.ctx());
            }
        }
        return;
    }
    let top = ui.cursor().min;
    let width = ui.available_width();
    let border = Theme::of(ui.ctx()).c.border;
    crate::widgets::rule_h(ui.painter(), border, top.x..=top.x + width, top.y);
    ui.add_space(1.0);
    for request in &rows {
        let withdrawing = s
            .withdrawing
            .as_ref()
            .is_some_and(|(server, _)| *server == request.server_id);
        if row(ui, app, request, width, withdrawing) {
            super::start_withdrawal(app, s, request.server_id);
        }
    }
    // Hover-only, so its rows keep their clicks.
    let list = Rect::from_min_max(top, pos2(top.x + width, ui.cursor().min.y));
    let list = ui.interact(list, Id::unique("gelabber-own-requests"), Sense::hover());
    crate::widgets::announce(&list, egui::Role::List, texts::own_list_label());
}

/// `OwnRequestRow`: the server, when it was asked and what came of it.
/// Whether "Zurückziehen" was pressed.
fn row(ui: &mut Ui, app: &AppCtx, request: &OwnJoinRequest, width: f32, withdrawing: bool) -> bool {
    let c = &Theme::of(ui.ctx()).c;
    let top = ui.cursor().min;
    let label = texts::own_withdraw();
    let button = Button::new(label).pending(withdrawing.then_some(label));
    let pending = request.state == RequestState::Pending;
    let button_w = if pending {
        button.natural_width(ui)
    } else {
        0.0
    };
    let gap = if pending { 16.0 } else { 0.0 };
    let text_w = (width - 56.0 - 16.0 - gap - button_w).max(40.0);
    let mut lines = vec![(
        egui::Role::Heading,
        request.name.clone(),
        Block::wrapped(ui, &request.name, text::TITLE_SM, c.text, text_w),
    )];
    let mut line = |text: String, style, color| {
        let block = Block::wrapped(ui, &text, style, color, text_w);
        lines.push((egui::Role::Label, text, block));
    };
    if !pending {
        let mut text = texts::actions_declined().to_owned();
        if let Some(at) = request.retry_at {
            text = format!("{text}. {}", texts::actions_declined_until(&format_day(at)));
        }
        line(text, text::BODY, c.text);
    }
    let asked = texts::own_requested_on(&format_day(request.created_at));
    line(asked, text::META, c.muted);

    // Rows as in the directory: 14 + 13 around the text or the tile, 1
    // between the lines and for the rule.
    let text_h = lines
        .iter()
        .map(|(_, _, block)| block.height() + 1.0)
        .sum::<f32>()
        - 1.0;
    let inner_h = text_h.max(56.0);
    let rect = Rect::from_min_size(top, vec2(width, 14.0 + inner_h + 13.0 + 1.0));
    let mid = top.y + 14.0 + inner_h / 2.0;
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), rect.bottom() - 1.0);
    let icon = request.icon_url.as_deref();
    super::tile(
        ui,
        app,
        Rect::from_center_size(pos2(top.x + 28.0, mid), egui::Vec2::splat(56.0)),
        request.server_id,
        &request.name,
        icon,
    );
    let mut at = pos2(top.x + 56.0 + 16.0, mid - text_h / 2.0);
    for (i, (role, text, block)) in lines.iter().enumerate() {
        let shown = ui.interact(
            Rect::from_min_size(at, block.size()),
            Id::unique(("gelabber-own-request", request.server_id, i)),
            Sense::hover(),
        );
        crate::widgets::announce(&shown, *role, text);
        block.paint(ui.painter(), at);
        at.y += block.height() + 1.0;
    }
    let mut clicked = false;
    if pending {
        let place = Rect::from_min_size(
            pos2(rect.right() - button_w, mid - 18.0),
            vec2(button_w, 36.0),
        );
        let response = ui.put(place, button);
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_description(request.name.clone());
        });
        clicked = response.clicked();
    }
    ui.allocate_rect(rect, Sense::hover());
    clicked
}
