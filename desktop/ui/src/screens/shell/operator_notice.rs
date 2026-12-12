//! The operator's notice for everyone signed in (GEL-308): a card under
//! the top bar with a title, the operator's text in the interface's
//! language and a close button. Maintenance is calm, an outage a warning.
//! It stacks under the other top notices ([`super::top_notices`]), so the
//! connection pill of an outage does not cover it.
//!
//! Closing it keeps its id in this device's settings: the same notice
//! stays away, a changed one (a new id) shows again. One whose end has
//! passed is hidden too, before the server says so.

use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc};
use egui::{Context, Id, Rangef, Rect, Sense, Stroke, StrokeKind, Vec2, pos2};
use gelabber_client::{NoticeKind, OperatorNotice};
use gelabber_i18n::{intl, shell};

use crate::icons::{self, Icon};
use crate::screens::settings::prefs;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::IconButton;

/// Its place in [`super::top_notices`] and its area.
const KEY: &str = "gelabber-operator-notice";
/// Below the shell's 52px header, as the other top notices.
const TOP: f32 = 52.0 + 8.0;
/// Under another top notice.
const GAP: f32 = 8.0;
const MAX_WIDTH: f32 = 640.0;
const PAD_X: f32 = 14.0;
const PAD_Y: f32 = 12.0;
/// The kind's mark and the gap after it.
const MARK: f32 = 16.0 + 10.0;
const CLOSE: f32 = 28.0;
const TITLE: TextStyle = TextStyle::new(14.0, 600.0, 1.4);
const BODY: TextStyle = TextStyle::new(14.0, 400.0, 1.45);

/// The notice's first line: a scheduled maintenance says when, in the
/// time of `zone`; otherwise its kind.
pub fn title<Tz: TimeZone>(notice: &OperatorNotice, zone: &Tz) -> String {
    let start = match (notice.kind, notice.starts_at) {
        (NoticeKind::Maintenance, Some(start)) => local(start, zone),
        (NoticeKind::Maintenance, None) => return shell::operator_notice_maintenance().into(),
        (NoticeKind::Outage, _) => return shell::operator_notice_outage().into(),
    };
    let date = |at: &intl::DateTime| intl::format_date(at, intl::DateStyle::Long);
    let time = intl::format_time;
    match notice.ends_at.map(|end| local(end, zone)) {
        None => shell::operator_notice_scheduled_open(&date(&start), &time(&start)),
        Some(end) if (end.year, end.month, end.day) == (start.year, start.month, start.day) => {
            shell::operator_notice_scheduled(&date(&start), &time(&start), &time(&end))
        }
        Some(end) => {
            // `dateStyle: "medium", timeStyle: "short"`, as the web.
            let moment = |at: &intl::DateTime| {
                let day = intl::format_date(at, intl::DateStyle::Medium);
                format!("{day}, {}", time(at))
            };
            shell::operator_notice_scheduled_span(&moment(&start), &moment(&end))
        }
    }
}

fn local<Tz: TimeZone>(at: DateTime<Utc>, zone: &Tz) -> intl::DateTime {
    let at = at.with_timezone(zone);
    intl::DateTime {
        year: at.year(),
        month: at.month(),
        day: at.day(),
        weekday: at.weekday().num_days_from_monday(),
        hour: at.hour(),
        minute: at.minute(),
    }
}

/// Whether `notice` shows on this device at `now`: not closed here, and
/// not past its end.
fn shown(ctx: &Context, notice: &OperatorNotice, now: DateTime<Utc>) -> bool {
    !notice.ended(now) && prefs::get(ctx).notice_dismissed != Some(notice.id)
}

/// Paints `notice`, the one the server has up, if it shows here.
pub fn show(ctx: &Context, notice: Option<&OperatorNotice>) {
    let Some(notice) = notice else { return };
    let now = Utc::now();
    if !shown(ctx, notice, now) {
        return;
    }
    // Gone at its end without another frame to wake for.
    if let Some(left) = notice.ends_at.and_then(|end| (end - now).to_std().ok()) {
        ctx.request_repaint_after(left);
    }
    let theme = Theme::of(ctx);
    let c = theme.c;
    let screen = ctx.content_rect();
    let width = MAX_WIDTH.min(screen.width() - 32.0);
    let left = screen.center().x - width / 2.0;
    let x = Rangef::new(left, left + width);
    let top = super::top_notices::bottom_over_others(ctx, x, KEY)
        .map_or(TOP, |bottom| (bottom + GAP).max(TOP));
    let (accent, border) = match notice.kind {
        NoticeKind::Maintenance => (c.accent, c.border),
        NoticeKind::Outage => (c.warning, c.warning),
    };
    let heading = title(notice, &chrono::Local);
    let text = notice.text(gelabber_i18n::get());
    let mut dismissed = false;
    egui::Area::new(Id::unique(KEY))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(left, top))
        .constrain(false)
        .show(ctx, |ui| {
            let room = width - 2.0 - 2.0 * PAD_X - MARK - CLOSE - 8.0;
            let title = Block::wrapped(ui, &heading, TITLE, c.text, room);
            // Plain text: line breaks stay, nothing in it is markup.
            let body = Block::wrapped(ui, text, BODY, c.text, room);
            let height = 2.0 + 2.0 * PAD_Y + title.height() + 4.0 + body.height();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
            super::top_notices::report(ctx, KEY, rect);
            let painter = ui.painter();
            painter.add(theme.shadow_1.as_shape(rect, corner(theme.radius.lg)));
            painter.rect(
                rect,
                corner(theme.radius.lg),
                c.elevated,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
            let inner = rect.shrink2(Vec2::new(1.0 + PAD_X, 1.0 + PAD_Y));
            let line = TITLE.line_px();
            let mark = pos2(inner.left(), inner.top() + (line - 16.0) / 2.0);
            match notice.kind {
                NoticeKind::Maintenance => {
                    painter.circle_filled(mark + Vec2::splat(8.0), 4.0, accent);
                }
                NoticeKind::Outage => icons::paint(painter, Icon::Warning, mark, 16.0, accent),
            }
            let at = pos2(inner.left() + MARK, inner.top());
            title.paint(painter, at);
            let body_at = pos2(at.x, at.y + title.height() + 4.0);
            body.paint(painter, body_at);
            // Read out as it comes; an outage as an alert.
            let role = match notice.kind {
                NoticeKind::Maintenance => egui::Role::Status,
                NoticeKind::Outage => egui::Role::Alert,
            };
            let heading_rect = Rect::from_min_size(at, title.size());
            let said = ui.interact(heading_rect, Id::unique((KEY, "title")), Sense::hover());
            crate::widgets::announce(&said, role, &heading);
            let body_rect = Rect::from_min_size(body_at, body.size());
            let said = ui.interact(body_rect, Id::unique((KEY, "text")), Sense::hover());
            crate::widgets::announce(&said, egui::Role::Label, text);
            let close = Rect::from_min_size(
                pos2(inner.right() - CLOSE, inner.top() + (line - CLOSE) / 2.0),
                Vec2::splat(CLOSE),
            );
            dismissed = ui
                .add(
                    IconButton::new(Icon::Close, shell::operator_notice_close())
                        .size(CLOSE)
                        .icon_size(14.0)
                        .at(close),
                )
                .clicked();
        });
    if dismissed {
        let id = notice.id;
        prefs::update(ctx, |p| p.notice_dismissed = Some(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;
    use egui_kittest::kittest::Queryable;
    use gelabber_i18n::{Locale, on_this_thread};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn notice(n: u128, kind: &str, starts: Option<&str>, ends: Option<&str>) -> OperatorNotice {
        serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(n), "kind": kind,
            "text_de": "Die Sprachkanäle sind gestört.\nWir sind dran.",
            "text_en": "Voice channels are down.\nWe are on it.",
            "starts_at": starts, "ends_at": ends,
            "published_at": "2026-12-12T10:00:00Z",
        }))
        .unwrap()
    }

    /// The title says when a scheduled maintenance is, in the viewer's
    /// time zone: one day, no end, or over midnight there; without a start
    /// it is the kind, as an outage always is.
    #[test]
    fn the_title_names_the_time_in_the_viewers_zone() {
        let berlin = FixedOffset::east_opt(3600).unwrap();
        let tonight = notice(
            1,
            "maintenance",
            Some("2026-12-12T20:00:00Z"),
            Some("2026-12-12T22:00:00Z"),
        );
        let open = notice(2, "maintenance", Some("2026-12-12T20:00:00Z"), None);
        let midnight = notice(
            3,
            "maintenance",
            Some("2026-12-12T21:30:00Z"),
            Some("2026-12-12T23:15:00Z"),
        );
        let unscheduled = notice(4, "maintenance", None, Some("2026-12-12T23:15:00Z"));
        let outage = notice(5, "outage", Some("2026-12-12T20:00:00Z"), None);
        {
            let _de = on_this_thread(Locale::De);
            assert_eq!(
                title(&tonight, &berlin),
                "Geplante Wartung am 12. Dezember 2026 von 21:00 bis 23:00"
            );
            assert_eq!(
                title(&open, &berlin),
                "Geplante Wartung am 12. Dezember 2026 ab 21:00"
            );
            assert_eq!(
                title(&midnight, &berlin),
                "Geplante Wartung vom 12.12.2026, 22:30 bis 13.12.2026, 00:15"
            );
            // The same window is one day in UTC.
            assert_eq!(
                title(&midnight, &Utc),
                "Geplante Wartung am 12. Dezember 2026 von 21:30 bis 23:15"
            );
            assert_eq!(title(&unscheduled, &berlin), "Wartung");
            assert_eq!(title(&outage, &berlin), "Störung");
        }
        let _en = on_this_thread(Locale::En);
        assert_eq!(
            title(&tonight, &berlin),
            "Scheduled maintenance on 12 December 2026 from 21:00 to 23:00"
        );
        assert_eq!(
            title(&open, &berlin),
            "Scheduled maintenance on 12 December 2026 from 21:00"
        );
        assert_eq!(
            title(&midnight, &berlin),
            "Scheduled maintenance from 12 Dec 2026, 22:30 to 13 Dec 2026, 00:15"
        );
        assert_eq!(title(&unscheduled, &berlin), "Maintenance");
        assert_eq!(title(&outage, &berlin), "Outage");
    }

    /// The banner in the viewer's language; closed, the same notice stays
    /// away, also on the next start, and a changed one (a new id) shows.
    /// One whose end has passed shows nowhere.
    #[test]
    fn the_banner_speaks_the_viewers_language_and_stays_closed() {
        let _config = crate::platform::paths::testing::TempConfig::new("operator-notice");
        let locale = on_this_thread(Locale::De);
        let shown: Rc<RefCell<Option<OperatorNotice>>> =
            Rc::new(RefCell::new(Some(notice(1, "outage", None, None))));
        let app = |shown: &Rc<RefCell<Option<OperatorNotice>>>| {
            let current = shown.clone();
            egui_kittest::Harness::builder()
                .with_size(egui::vec2(1280.0, 800.0))
                .with_context_setup(crate::fonts::install)
                .build_ui(move |ui| show(ui.ctx(), current.borrow().as_ref()))
        };
        let mut harness = app(&shown);
        harness.run_steps(2);
        assert!(harness.query_by_label("Störung").is_some());
        assert!(
            harness
                .query_by_label("Die Sprachkanäle sind gestört.\nWir sind dran.")
                .is_some()
        );
        assert!(harness.query_by_label_contains("Voice channels").is_none());

        drop(locale);
        let locale = on_this_thread(Locale::En);
        harness.run_steps(2);
        assert!(harness.query_by_label("Outage").is_some());
        assert!(
            harness
                .query_by_label("Voice channels are down.\nWe are on it.")
                .is_some()
        );
        drop(locale);

        let _locale = on_this_thread(Locale::De);
        harness.run_steps(1);
        harness.get_by_label("Hinweis schließen").click();
        harness.run_steps(2);
        assert!(harness.query_by_label("Störung").is_none());
        // The next start reads what this one kept.
        assert!(crate::platform::paths::flush(
            std::time::Duration::from_secs(5)
        ));
        let mut restarted = app(&shown);
        restarted.run_steps(2);
        assert!(restarted.query_by_label("Störung").is_none());

        // The operator changed it: a new notice, shown again.
        *shown.borrow_mut() = Some(notice(2, "maintenance", None, None));
        harness.run_steps(2);
        assert!(harness.query_by_label("Wartung").is_some());

        // Its end has passed: hidden, closed or not.
        *shown.borrow_mut() = Some(notice(3, "maintenance", None, Some("2026-01-01T00:00:00Z")));
        harness.run_steps(2);
        assert!(harness.query_by_label("Wartung").is_none());
        assert!(harness.query_by_label("Hinweis schließen").is_none());
    }
}
