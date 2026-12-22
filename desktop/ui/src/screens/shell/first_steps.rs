//! "Erste Schritte" on the overview of a new server (GEL-115): what its
//! owner may do next, each step with the way to where it is done. The
//! server's own data ticks them; that the settings were opened and that the
//! list was hidden is kept on this device, per account.

use chrono::{DateTime, TimeDelta, Utc};
use egui::{Id, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_client::{Role, ServerDetail};
use gelabber_i18n::servers;
use serde::{Deserialize, Serialize};

use super::state;
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::Button;

const SHOWN_DAYS: i64 = 30;
/// The API makes a server's first channels within a moment of the server;
/// nobody creates one of their own that fast.
const FIRST_CHANNELS: TimeDelta = TimeDelta::seconds(1);
/// `.overview-step`.
const ROW_H: f32 = 44.0;

/// What this device keeps of one server's list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub opened_settings: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Invite,
    Picture,
    Welcome,
    Channel,
    Settings,
}

impl Step {
    fn label(self) -> &'static str {
        match self {
            Self::Invite => servers::first_steps_invite(),
            Self::Picture => servers::first_steps_picture(),
            Self::Welcome => servers::welcome_text_add(),
            Self::Channel => servers::first_steps_channel(),
            Self::Settings => servers::first_steps_settings(),
        }
    }

    fn open(self, ui: &Ui, app: &mut AppCtx, detail: &ServerDetail) {
        let server = detail.server.id;
        match self {
            Self::Invite => {
                super::dialogs::open_invite(ui.ctx(), server, &detail.server.name);
            }
            Self::Picture => app
                .nav
                .navigate(&format!("/s/{server}/settings#server-settings-allgemein")),
            Self::Welcome => super::welcome::open_settings(app, detail),
            Self::Channel => super::dialogs::open_channel(ui.ctx(), server, None, None),
            Self::Settings => app.nav.navigate(&format!("/s/{server}/settings")),
        }
    }
}

/// Whether the reader owns the server and it is new.
fn offered(detail: &ServerDetail, now: DateTime<Utc>) -> bool {
    let server = &detail.server;
    server.role == Role::Owner && now - server.created_at < TimeDelta::days(SHOWN_DAYS)
}

/// The steps and whether each is done; `None` for anyone but the owner,
/// once the server is 30 days old, and when the owner hid the list or has
/// done everything on it.
fn steps(detail: &ServerDetail, kept: Kept, now: DateTime<Utc>) -> Option<Vec<(Step, bool)>> {
    if kept.hidden || !offered(detail, now) {
        return None;
    }
    let server = &detail.server;
    let created = detail
        .channels
        .iter()
        .any(|c| c.created_at - server.created_at > FIRST_CHANNELS);
    let mut steps = vec![
        (Step::Invite, detail.members.len() > 1),
        (Step::Picture, server.icon_url.is_some()),
        (Step::Channel, created),
        (Step::Settings, kept.opened_settings),
    ];
    // A v0.29 server has no such text (remove in v0.31).
    if let Some(welcome) = &detail.welcome {
        steps.insert(2, (Step::Welcome, welcome.is_some()));
    }
    steps.iter().any(|(_, done)| !done).then_some(steps)
}

/// The list for whoever reads the overview.
pub struct FirstSteps {
    steps: Option<Vec<(Step, bool)>>,
    hidden: bool,
}

impl FirstSteps {
    pub fn of(ui: &Ui, app: &AppCtx, detail: &ServerDetail) -> Self {
        let me = app.client.with_state(|s| s.me().map(|m| m.id));
        let kept = state::memory(ui.ctx(), me)
            .first_steps
            .get(&detail.server.id)
            .copied()
            .unwrap_or_default();
        Self {
            steps: steps(detail, kept, Utc::now()),
            hidden: kept.hidden,
        }
    }

    /// Whether the list shows.
    pub fn shown(&self) -> bool {
        self.steps.is_some()
    }

    /// Whether the overview still says "Noch keine weiteren Mitglieder.".
    pub fn leave_the_hint(&self) -> bool {
        self.steps.is_none() && !self.hidden
    }

    /// Draws the list `gap` under `y`, when there is one; returns the
    /// bottom.
    pub fn show(
        &self,
        ui: &mut Ui,
        app: &mut AppCtx,
        detail: &ServerDetail,
        (left, y, width): (f32, f32, f32),
        gap: f32,
    ) -> f32 {
        let Some(steps) = &self.steps else {
            return y;
        };
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let top = y + gap;
        let title = servers::first_steps_title();
        let heading = Block::single(ui, title, TextStyle::new(14.0, 600.0, 1.3), c.text);
        let head = Rect::from_min_size(pos2(left, top), vec2(width, 32.0));
        let at = pos2(left, head.center().y - heading.height() / 2.0);
        heading.paint(ui.painter(), at);
        let label = ui.interact(
            Rect::from_min_size(at, heading.size()),
            Id::unique("overview-steps"),
            egui::Sense::hover(),
        );
        crate::widgets::announce(&label, egui::Role::Heading, title);
        let hide = servers::first_steps_hide();
        let hide_w = Button::new(hide).small().ghost().natural_width(ui);
        let hide_at = Rect::from_min_max(pos2(head.right() - hide_w, head.top()), head.max);
        if ui.put(hide_at, Button::new(hide).small().ghost()).clicked() {
            keep(ui.ctx(), app, detail, |kept| kept.hidden = true);
        }

        let card = Rect::from_min_size(
            pos2(left, head.bottom() + 6.0),
            vec2(width, ROW_H * steps.len() as f32),
        );
        ui.painter()
            .rect_filled(card, corner(theme.radius.lg), c.surface);
        for (i, (step, done)) in steps.iter().enumerate() {
            let row = Rect::from_min_size(
                pos2(left, card.top() + ROW_H * i as f32),
                vec2(width, ROW_H),
            );
            if row_button(ui, &theme, row, *step, *done, i, steps.len()) {
                step.open(ui, app, detail);
            }
        }
        ui.painter().rect_stroke(
            card,
            corner(theme.radius.lg),
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
        card.bottom()
    }
}

/// One step: its tick and its name; true when clicked.
fn row_button(
    ui: &Ui,
    theme: &Theme,
    row: Rect,
    step: Step,
    done: bool,
    index: usize,
    count: usize,
) -> bool {
    let c = theme.c;
    let response = ui.interact(
        row,
        Id::unique(("overview-step", index)),
        egui::Sense::click(),
    );
    let label = step.label();
    let spoken = if done {
        format!("{label} {}", servers::first_steps_done())
    } else {
        label.to_owned()
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &spoken));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        let mut round = corner(theme.radius.lg);
        if index > 0 {
            (round.nw, round.ne) = (0, 0);
        }
        if index + 1 < count {
            (round.sw, round.se) = (0, 0);
        }
        ui.painter().rect_filled(row, round, c.hover);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), row.shrink(2.0), theme.radius.sm, theme);
    }
    if index > 0 {
        ui.painter()
            .hline(row.x_range(), row.top(), Stroke::new(1.0, c.border));
    }
    let tick = pos2(row.left() + 16.0 + 9.0, row.center().y);
    if done {
        ui.painter()
            .circle_filled(tick, 9.0, mix(c.surface, c.online, 0.16));
        let at = tick - vec2(6.0, 6.0);
        icons::paint(ui.painter(), Icon::Check, at, 12.0, c.online_text);
    } else {
        ui.painter()
            .circle_stroke(tick, 8.25, Stroke::new(1.5, c.border_strong));
    }
    let color = if done { c.muted } else { c.text };
    let name = Block::single(ui, label, TextStyle::new(14.0, 400.0, 1.3), color);
    let at = pos2(
        row.left() + 16.0 + 18.0 + 12.0,
        row.center().y - name.height() / 2.0,
    );
    name.paint(ui.painter(), at);
    response.clicked()
}

/// Changes what this device keeps of the server's list.
fn keep(ctx: &egui::Context, app: &AppCtx, detail: &ServerDetail, set: impl FnOnce(&mut Kept)) {
    let me = app.client.with_state(|s| s.me().map(|m| m.id));
    state::remember(ctx, me, |m| {
        set(m.first_steps.entry(detail.server.id).or_default());
    });
}

/// The server's settings are open: one step done.
pub fn settings_opened(ctx: &egui::Context, app: &AppCtx, detail: &ServerDetail) {
    if offered(detail, Utc::now()) {
        keep(ctx, app, detail, |kept| kept.opened_settings = true);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::app::testkit::{HOME, workspace};

    fn detail() -> ServerDetail {
        let body = workspace("GET", &format!("/servers/{HOME}")).unwrap().body;
        let mut detail: ServerDetail = serde_json::from_value(body).unwrap();
        // The API makes the first channels a moment after their server.
        for channel in &mut detail.channels {
            channel.created_at = detail.server.created_at + TimeDelta::milliseconds(3);
        }
        detail
    }

    fn done(detail: &ServerDetail, kept: Kept, now: DateTime<Utc>) -> Option<Vec<Step>> {
        let steps = steps(detail, kept, now)?;
        Some(
            steps
                .iter()
                .filter(|(_, done)| *done)
                .map(|(step, _)| *step)
                .collect(),
        )
    }

    #[test]
    fn a_step_is_done_by_what_the_server_shows() {
        let mut d = detail();
        let now = d.server.created_at + TimeDelta::days(1);
        let kept = Kept::default();
        assert_eq!(done(&d, kept, now), Some(Vec::new()));
        d.channels[0].created_at = d.server.created_at + TimeDelta::seconds(5);
        assert_eq!(done(&d, kept, now), Some(vec![Step::Channel]));
        d.server.icon_url = Some("/api/server-icons/1".into());
        d.members.push(d.members[0].clone());
        // A v0.29 server has no welcome text (remove in v0.31).
        assert_eq!(steps(&d, kept, now).unwrap().len(), 4);
        d.welcome = Some(None);
        let without_text = vec![Step::Invite, Step::Picture, Step::Channel];
        assert_eq!(done(&d, kept, now), Some(without_text));
        d.welcome = Some(Some(gelabber_client::Welcome {
            text: "Hallo".into(),
            updated_at: now,
        }));
        let all_but_settings = vec![Step::Invite, Step::Picture, Step::Welcome, Step::Channel];
        assert_eq!(done(&d, kept, now), Some(all_but_settings));
        let opened = Kept {
            opened_settings: true,
            ..kept
        };
        assert_eq!(done(&d, opened, now), None);
    }

    #[test]
    fn the_list_is_for_the_owner_of_a_server_younger_than_30_days() {
        let mut d = detail();
        let created = d.server.created_at;
        let kept = Kept::default();
        let last = created + TimeDelta::days(30) - TimeDelta::seconds(1);
        assert!(steps(&d, kept, last).is_some());
        assert!(steps(&d, kept, created + TimeDelta::days(30)).is_none());
        let hidden = Kept {
            hidden: true,
            ..kept
        };
        assert!(steps(&d, hidden, created).is_none());
        d.server.role = serde_json::from_value(json!("member")).unwrap();
        assert!(steps(&d, kept, created).is_none());
    }
}
