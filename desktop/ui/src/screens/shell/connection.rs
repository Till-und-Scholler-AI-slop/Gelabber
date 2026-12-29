//! `ConnectionNotice` (components/ConnectionNotice.tsx, connection.css,
//! ws/connectionNotice.ts): on top of the notices while the gateway is
//! gone, and a moment after it is back. A quick reconnect stays invisible.

use egui::{Id, Rect, Sense, Ui, pos2};
use gelabber_client::GatewayStatus;
use gelabber_client::gateway::Refusal;
use gelabber_i18n::shell;

use crate::icons::{self, Icon};
use crate::notices::{self as column, Rank};
use crate::text::{self, Block};
use crate::theme::{Theme, space};

/// `NOTICE_DELAY_MS`: a dropped socket is usually back well within this.
pub const NOTICE_DELAY: f64 = 3.0;
/// `RESTORED_MS`: how long "Verbindung wiederhergestellt" stays.
pub const RESTORED: f64 = 3.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Reconnecting,
    /// The server or TLS turned the upgrade down, or the server closed the
    /// socket for the account's socket limit (`State::gateway_refused`):
    /// retrying is slow, so it shows at once with why.
    Refused(Refusal),
    Restored,
}

impl Notice {
    pub fn text(&self) -> String {
        match self {
            Self::Reconnecting => shell::connection_reconnecting().into(),
            Self::Refused(Refusal::Tls) => shell::connection_certificate().into(),
            Self::Refused(Refusal::Http(status)) => shell::connection_refused_with(*status),
            Self::Refused(Refusal::TooManyConnections) => shell::connection_too_many().into(),
            Self::Refused(Refusal::Other) => shell::connection_refused().into(),
            Self::Restored => shell::connection_restored().into(),
        }
    }
}

/// `connectionNotices`, on the frame clock instead of timers.
#[derive(Clone, Debug, Default)]
pub struct Notices {
    notice: Option<Notice>,
    delay_until: Option<f64>,
    restored_until: Option<f64>,
}

impl Notices {
    fn troubled(&self) -> bool {
        matches!(self.notice, Some(Notice::Reconnecting | Notice::Refused(_)))
    }

    /// `update({status, online})` plus the timers that ran out by `now`;
    /// `refused` is why the gateway turns the upgrade down, if it does.
    pub fn update(
        &mut self,
        status: GatewayStatus,
        refused: Option<Refusal>,
        now: f64,
    ) -> Option<Notice> {
        if self.delay_until.is_some_and(|at| now >= at) {
            self.delay_until = None;
            self.notice = Some(Notice::Reconnecting);
        }
        if self.restored_until.is_some_and(|at| now >= at) {
            self.restored_until = None;
            self.notice = None;
        }
        match status {
            // Signed out: there is no connection to speak of.
            GatewayStatus::Idle => {
                self.delay_until = None;
                self.restored_until = None;
                self.notice = None;
            }
            GatewayStatus::Connecting | GatewayStatus::Reconnecting
                if let Some(refusal) = refused =>
            {
                self.delay_until = None;
                self.restored_until = None;
                self.notice = Some(Notice::Refused(refusal));
            }
            GatewayStatus::Open => {
                self.delay_until = None;
                if self.troubled() {
                    self.notice = Some(Notice::Restored);
                    self.restored_until = Some(now + RESTORED);
                }
            }
            GatewayStatus::Connecting | GatewayStatus::Reconnecting => {
                if self.troubled() {
                    self.notice = Some(Notice::Reconnecting);
                } else if status == GatewayStatus::Reconnecting && self.delay_until.is_none() {
                    self.restored_until = None;
                    self.notice = None;
                    self.delay_until = Some(now + NOTICE_DELAY);
                }
            }
        }
        self.notice.clone()
    }

    /// When the next timer runs out, to wake the frame loop for it.
    fn next_timer(&self) -> Option<f64> {
        match (self.delay_until, self.restored_until) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

fn state_id() -> Id {
    Id::unique("gelabber-connection-notice")
}

/// The notice's state in `ctx` (tests read it).
pub fn notices(ctx: &egui::Context) -> Notices {
    ctx.data(|d| d.get_temp::<Notices>(state_id()))
        .unwrap_or_default()
}

/// Updates the notice from the gateway and paints the pill over the page.
pub fn show(ui: &mut Ui, status: GatewayStatus, refused: Option<Refusal>) {
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let mut notices = notices(&ctx);
    // The desktop has no navigator.onLine; a lost network shows as a
    // socket that does not come back.
    let notice = notices.update(status, refused, now);
    if let Some(at) = notices.next_timer() {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((at - now).max(0.0)));
    }
    ctx.data_mut(|d| d.insert_temp(state_id(), notices));
    if let Some(notice) = notice {
        paint(ui, &notice);
    }
}

fn paint(ui: &Ui, notice: &Notice) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let restored = *notice == Notice::Restored;
    let text = notice.text();
    let color = if restored { c.online_text } else { c.text };
    let pad = space::S3;
    let mark = icons::SM + space::S2;
    // A long one (the socket limit's sentence) wraps.
    let room = column::width(ui.ctx()) - 2.0 * pad - mark;
    let block = Block::wrapped(ui, &text, text::UI, color, room);
    let height = block.height() + 2.0 * space::S2;
    column::card(ui.ctx(), "connection", Rank::Status, height, |ui, place| {
        let width = 2.0 * pad + mark + block.width();
        let rect = Rect::from_min_max(pos2(place.right() - width, place.top()), place.max);
        column::ground(ui, rect);
        let x = rect.left() + pad;
        let mid = rect.center().y;
        let painter = ui.painter();
        if restored {
            let at = pos2(x, mid - icons::SM / 2.0);
            icons::paint(painter, Icon::Check, at, icons::SM, color);
        } else {
            painter.circle_filled(pos2(x + icons::SM / 2.0, mid), 4.0, c.warning);
        }
        block.paint(painter, pos2(x + mark, rect.top() + space::S2));
        // role="status": the change is read out.
        let status = ui.interact(rect, Id::unique("gelabber-connection-text"), Sense::hover());
        crate::widgets::announce(&status, egui::Role::Status, &text);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn the_notice_follows_the_gateway() {
        let status = Rc::new(Cell::new(GatewayStatus::Open));
        let shared = status.clone();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 800.0))
            .with_step_dt(0.05)
            .with_context_setup(crate::fonts::install)
            .build_ui(move |ui| show(ui, shared.get(), None));
        let lost = "Keine Verbindung – wird wiederhergestellt…";
        let back = "Verbindung wiederhergestellt";
        harness.run_steps(2);
        assert!(harness.query_by_label(lost).is_none());
        // A drop shows only after NOTICE_DELAY.
        status.set(GatewayStatus::Reconnecting);
        harness.run_steps(40);
        assert!(harness.query_by_label(lost).is_none());
        harness.run_steps(22);
        assert!(harness.query_by_label(lost).is_some());
        // Back: the restored pill, then nothing after RESTORED.
        status.set(GatewayStatus::Open);
        harness.run_steps(2);
        assert!(harness.query_by_label(back).is_some());
        assert!(harness.query_by_label(lost).is_none());
        harness.run_steps(70);
        assert!(harness.query_by_label(back).is_none());
        // A quick reconnect stays invisible.
        status.set(GatewayStatus::Reconnecting);
        harness.run_steps(20);
        status.set(GatewayStatus::Open);
        harness.run_steps(60);
        assert!(harness.query_by_label(lost).is_none());
        assert!(harness.query_by_label(back).is_none());
        // Signed out: nothing.
        status.set(GatewayStatus::Reconnecting);
        harness.run_steps(70);
        assert!(harness.query_by_label(lost).is_some());
        status.set(GatewayStatus::Idle);
        harness.run_steps(2);
        assert!(harness.query_by_label(lost).is_none());
    }

    #[test]
    fn a_refused_upgrade_shows_at_once_with_why() {
        let mut n = Notices::default();
        let refused = n.update(GatewayStatus::Reconnecting, Some(Refusal::Http(403)), 0.0);
        assert_eq!(refused, Some(Notice::Refused(Refusal::Http(403))));
        assert_eq!(
            refused.unwrap().text(),
            "Keine Verbindung – vom Server abgelehnt (HTTP 403)"
        );
        // It stays past the reconnect delay while the slow retry runs.
        assert!(matches!(
            n.update(GatewayStatus::Connecting, Some(Refusal::Http(403)), 10.0),
            Some(Notice::Refused(_))
        ));
        let tls = n.update(GatewayStatus::Reconnecting, Some(Refusal::Tls), 11.0);
        assert_eq!(
            tls.unwrap().text(),
            "Keine Verbindung – das Zertifikat des Servers wird nicht akzeptiert"
        );
        // Over the account's socket limit (GEL-541): what to do about it.
        let limited = n.update(
            GatewayStatus::Reconnecting,
            Some(Refusal::TooManyConnections),
            11.5,
        );
        assert_eq!(
            limited.unwrap().text(),
            "In diesem Konto sind zu viele Gelabber-Fenster offen. Schließ eines, um dich zu verbinden."
        );
        // Accepted again: restored, like any other comeback.
        assert_eq!(
            n.update(GatewayStatus::Open, None, 12.0),
            Some(Notice::Restored)
        );
    }
}
