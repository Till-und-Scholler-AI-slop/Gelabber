//! The operator's notice for everyone signed in (GEL-308): a card under
//! the top bar with a title, the operator's text in the interface's
//! language and a close button. Maintenance is calm, an outage a warning.
//! It stands in the column of the notices ([`crate::notices`]).
//!
//! Closing it keeps its id in this device's settings: the same notice
//! stays away, a changed one (a new id) shows again. One whose end has
//! passed is hidden too, before the server says so.

use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc};
use egui::{Context, Id, Rect, Sense, Ui, Vec2, pos2};
use gelabber_client::{NoticeKind, OperatorNotice};
use gelabber_i18n::{intl, shell};

use crate::icons::{self, Icon};
use crate::notices::{self as column, PAD, Rank};
use crate::screens::settings::prefs;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, control, space};
use crate::widgets::IconButton;

const KEY: &str = "gelabber-operator-notice";
/// The kind's mark and the gap after it.
const MARK: f32 = icons::MD + space::S2;
const TITLE: TextStyle = crate::text::BODY.weight(600.0);
const BODY: TextStyle = crate::text::BODY;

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
pub fn show(ui: &Ui, notice: Option<&OperatorNotice>) {
    let ctx = ui.ctx();
    let Some(notice) = notice else { return };
    let now = Utc::now();
    if !shown(ctx, notice, now) {
        return;
    }
    // Gone at its end without another frame to wake for.
    if let Some(left) = notice.ends_at.and_then(|end| (end - now).to_std().ok()) {
        ctx.request_repaint_after(left);
    }
    let c = Theme::of(ctx).c;
    let heading = title(notice, &chrono::Local);
    let text = notice.text(gelabber_i18n::get());
    let close = control::XS;
    let room = column::width(ctx) - 2.0 * PAD - MARK - close;
    let title = Block::wrapped(ui, &heading, TITLE, c.text, room);
    let body = Block::wrapped(ui, text, BODY, c.text, room);
    let height = 2.0 * PAD + title.height() + space::S1 + body.height();
    let dismissed = column::card(ctx, KEY, Rank::Stays, height, |ui, rect| {
        column::ground(ui, rect);
        let inner = rect.shrink(PAD);
        let line = TITLE.line_px();
        let mark = pos2(inner.left(), inner.top() + (line - icons::MD) / 2.0);
        let (icon, tint) = match notice.kind {
            NoticeKind::Maintenance => (Icon::Clock, c.muted),
            NoticeKind::Outage => (Icon::Warning, c.warning),
        };
        icons::paint(ui.painter(), icon, mark, icons::MD, tint);
        let at = pos2(inner.left() + MARK, inner.top());
        title.paint(ui.painter(), at);
        let body_at = pos2(at.x, at.y + title.height() + space::S1);
        body.paint(ui.painter(), body_at);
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
        let at = Rect::from_center_size(
            pos2(
                rect.right() - PAD - close / 2.0 + space::S1,
                inner.top() + line / 2.0,
            ),
            Vec2::splat(close),
        );
        let look = IconButton::new(Icon::Close, shell::operator_notice_close());
        ui.add(look.size(close).icon_size(icons::SM).at(at))
            .clicked()
    });
    if dismissed == Some(true) {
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
                .build_ui(move |ui| {
                    show(ui, current.borrow().as_ref());
                    column::finish(ui.ctx());
                })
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
