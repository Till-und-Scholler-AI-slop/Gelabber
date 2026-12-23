//! Server settings "Statistik" (GEL-288, web pages/ServerStats.tsx): how
//! many joined, left, asked to join and took part per week, and the busiest
//! channels.

use egui::{Color32, CornerRadius, Id, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use gelabber_client::models::{BusyChannel, StatsWeek};
use gelabber_client::{ApiError, ServerDetail, ServerStats};
use gelabber_i18n::{intl, server_settings as texts};
use uuid::Uuid;

use super::{Load, medium_date};
use crate::app::AppCtx;
use crate::screens::settings::controls;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Colors, Theme};
use crate::widgets::announce;

/// `.server-stats`: the gap between its charts and lists.
const GAP: f32 = 28.0;
/// `.server-stats-weeks`: always twelve columns.
const COLUMNS: f32 = 12.0;
/// `.server-stats-week__plot`, and the tallest bar in it.
const PLOT_H: f32 = 94.0;
const BAR_H: f32 = 72.0;

/// The section's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Stats {
    loaded: Option<Result<ServerStats, ApiError>>,
    load: Load<ServerStats>,
}

fn reload(app: &AppCtx, s: &mut Stats, server: Uuid) {
    let http = app.client.http().clone();
    s.load = Some(Pending::spawn(app.client, async move {
        http.server_stats(server).await
    }));
}

/// Reads the numbers once the page opens, for whom it `shows`.
pub(super) fn poll_loads(app: &AppCtx, s: &mut Stats, server: Uuid, shows: bool) {
    if shows && s.loaded.is_none() && s.load.is_none() {
        reload(app, s, server);
    }
    if let Some(result) = poll(&mut s.load) {
        s.loaded = Some(result);
    }
}

/// The section's body under its heading.
pub(super) fn section(ui: &mut Ui, app: &AppCtx, s: &mut Stats, detail: &ServerDetail) {
    let stats = match &s.loaded {
        None => {
            controls::hint(ui, texts::stats_loading());
            return;
        }
        Some(Err(_)) => {
            let pending = s.load.is_some();
            if crate::widgets::load_error(ui, texts::stats_load_failed(), pending) && !pending {
                reload(app, s, detail.server.id);
            }
            return;
        }
        Some(Ok(stats)) => stats,
    };
    read_hint(ui, "since", &texts::stats_since(&medium_date(stats.since)));

    type Count = fn(&StatsWeek) -> Option<u64>;
    let mut charts: Vec<(&str, Option<&str>, Count)> = vec![
        (
            texts::stats_active(),
            Some(texts::stats_active_hint()),
            |w| w.active_members,
        ),
        (texts::stats_joins(), None, |w| w.joins),
        (
            texts::stats_leaves(),
            Some(texts::stats_leaves_hint()),
            |w| w.leaves,
        ),
    ];
    if stats.takes_requests {
        charts.push((texts::stats_requests(), None, |w| w.requests));
    }
    for (title, hint, count) in charts {
        ui.add_space(GAP);
        heading(ui, title);
        if let Some(hint) = hint {
            read_hint(ui, title, hint);
        }
        ui.add_space(12.0);
        let weeks: Vec<_> = stats.weeks.iter().map(|w| (w.week, count(w))).collect();
        chart(ui, title, &weeks);
    }
    busy(
        ui,
        detail,
        &stats.text_channels,
        texts::stats_text_channels(),
        texts::stats_no_messages(),
        |count| count.map_or(texts::stats_few_messages().into(), texts::stats_messages),
    );
    busy(
        ui,
        detail,
        &stats.voice_channels,
        texts::stats_voice_channels(),
        texts::stats_no_voice(),
        |count| count.map_or(texts::stats_few_minutes().into(), texts::stats_minutes),
    );
}

fn heading(ui: &mut Ui, title: &str) {
    let color = Theme::of(ui.ctx()).c.text;
    let shown = text::label(ui, title, text::TITLE_SM, color);
    announce(&shown, egui::Role::Label, title);
}

fn read_hint(ui: &mut Ui, id: &str, hint: &str) {
    let rect = controls::hint(ui, hint);
    let read = ui.interact(rect, Id::unique(("server-stats-hint", id)), Sense::hover());
    announce(&read, egui::Role::Label, hint);
}

/// Where a count that is not told stands among the others: 1 or 2.
fn drawn(count: Option<u64>) -> f32 {
    count.map_or(1.5, |n| n as f32)
}

fn most(counts: impl Iterator<Item = Option<u64>>) -> f32 {
    counts.map(drawn).fold(1.0, f32::max)
}

/// `.server-stats-bar`: filled, or an outline for a count that is not told.
fn bar(ui: &Ui, rect: Rect, count: Option<u64>, corners: CornerRadius, c: &Colors) {
    if count.is_some() {
        ui.painter().rect_filled(rect, corners, c.accent);
        return;
    }
    let r = rect.shrink(0.5);
    let outline = [
        r.left_bottom(),
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    let stroke = Stroke::new(1.0, c.muted);
    ui.painter()
        .extend(Shape::dashed_line(&outline, stroke, 3.0, 3.0));
}

/// `.server-stats-chart`: a bar per week, its number above and the week's
/// Monday below.
fn chart(ui: &mut Ui, title: &str, weeks: &[(chrono::NaiveDate, Option<u64>)]) {
    let c = Theme::of(ui.ctx()).c;
    let label_h = text::META.line_px();
    let size = vec2(ui.available_width(), PLOT_H + 4.0 + label_h);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let top = most(weeks.iter().map(|(_, count)| *count));
    let column = Vec2::new(area.width() / COLUMNS, area.height());
    // Twelve dates do not fit next to each other in a narrow window.
    let every = if column.x < 40.0 { 2 } else { 1 };
    let centered = |s: &str, x: f32, y: f32, color: Color32| {
        let block = Block::single(ui, s, text::META, color);
        block.paint(ui.painter(), pos2(x - block.width() / 2.0, y));
    };
    for (i, (week, count)) in weeks.iter().enumerate() {
        let min = area.min + vec2(column.x * i as f32, 0.0);
        let cell = Rect::from_min_size(min, column);
        let x = cell.center().x;
        let base = cell.top() + PLOT_H - 1.0;
        crate::widgets::rule_h(ui.painter(), c.border_strong, cell.x_range(), base);

        let bar_h = match count {
            Some(0) => 0.0,
            Some(_) => (BAR_H * drawn(*count) / top).max(2.0),
            None => (BAR_H * drawn(*count) / top).max(8.0),
        };
        let bar_size = vec2((column.x * 0.7).min(28.0), bar_h);
        let bar_rect = Rect::from_min_size(pos2(x - bar_size.x / 2.0, base - bar_h), bar_size);
        if bar_h > 0.0 {
            let corners = CornerRadius {
                nw: 4,
                ne: 4,
                sw: 0,
                se: 0,
            };
            bar(ui, bar_rect, *count, corners, &c);
        }
        let gap = if bar_h > 0.0 { 4.0 } else { 0.0 };
        let shown = count.map_or("<3".to_owned(), intl::count);
        centered(&shown, x, bar_rect.top() - gap - label_h, c.text);
        let day = date(*week);
        if (weeks.len() - 1 - i).is_multiple_of(every) {
            let label = intl::format_date(&day, intl::DateStyle::DayMonth);
            centered(&label, x, cell.top() + PLOT_H + 4.0, c.muted);
        }
        let read = ui.interact(cell, Id::unique(("server-stats", title, i)), Sense::hover());
        let said = texts::stats_week(
            title,
            &intl::format_date(&day, intl::DateStyle::Medium),
            &count.map_or(texts::stats_fewer().to_owned(), intl::count),
        );
        announce(&read, egui::Role::Label, &said);
    }
}

fn date(day: chrono::NaiveDate) -> intl::DateTime {
    use chrono::Datelike;
    intl::DateTime {
        year: day.year(),
        month: day.month(),
        day: day.day(),
        ..Default::default()
    }
}

/// `.server-stats-busy`: the busiest channels, each with its bar.
fn busy(
    ui: &mut Ui,
    detail: &ServerDetail,
    channels: &[BusyChannel],
    title: &str,
    empty: &str,
    amount: impl Fn(Option<u64>) -> String,
) {
    ui.add_space(GAP);
    heading(ui, title);
    // A channel this page does not know was made or opened just now.
    let rows: Vec<(&str, Option<u64>)> = channels
        .iter()
        .filter_map(|busy| {
            let channel = detail.channels.iter().find(|c| c.id == busy.channel_id)?;
            Some((channel.name(), busy.count))
        })
        .collect();
    if rows.is_empty() {
        read_hint(ui, title, empty);
        return;
    }
    let c = Theme::of(ui.ctx()).c;
    let top = most(rows.iter().map(|(_, count)| *count));
    let line_h = text::BODY.line_px();
    for (i, (name, count)) in rows.into_iter().enumerate() {
        let size = vec2(ui.available_width(), 8.0 + line_h + 4.0 + 8.0 + 8.0);
        let (row, response) = ui.allocate_exact_size(size, Sense::hover());
        let y = row.top() + 8.0;
        let said = amount(count);
        let count_text = Block::single(ui, &said, text::BODY, c.muted);
        let count_x = row.right() - count_text.width();
        count_text.paint(ui.painter(), pos2(count_x, y));
        text::line(ui, name, text::BODY, c.text, count_x - 12.0 - row.left())
            .paint(ui.painter(), pos2(row.left(), y));
        let width = (row.width() * drawn(count) / top).max(8.0);
        let track = Rect::from_min_size(pos2(row.left(), y + line_h + 4.0), vec2(width, 8.0));
        let corners = CornerRadius {
            nw: 0,
            ne: 4,
            sw: 0,
            se: 4,
        };
        bar(ui, track, count, corners, &c);
        let read = ui.interact(
            response.rect,
            Id::unique(("server-stats-busy", title, i)),
            Sense::hover(),
        );
        announce(&read, egui::Role::Label, &format!("{name}: {said}"));
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    use crate::app::testkit::{
        FakeApi, HOME, Reply, SPIELE, launcher, member_workspace, wait_for_label, wait_until_idle,
        workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const ALLGEMEIN: &str = "00000000-0000-4000-8000-0000000000c1";

    /// Wohnzimmer on a v0.32 server, counted since a Wednesday.
    fn counted(method: &str, path: &str, takes_requests: bool) -> Option<Reply> {
        let since = "2026-12-16T12:00:00Z";
        if (method, path) == ("GET", &format!("/servers/{HOME}/stats")) {
            return Some(Reply::json(json!({
                "since": since,
                "weeks": [
                    {"week": "2026-12-14", "joins": 4, "leaves": null, "requests": 7,
                     "active_members": 1200},
                    {"week": "2026-12-21", "joins": 0, "leaves": 0, "requests": 0,
                     "active_members": 3},
                ],
                "takes_requests": takes_requests,
                "text_channels": [
                    {"channel_id": ALLGEMEIN, "count": 1284},
                    {"channel_id": SPIELE, "count": null},
                    {"channel_id": "00000000-0000-4000-8000-0000000000cf", "count": 9},
                ],
                "voice_channels": [],
            })));
        }
        let mut reply = workspace(method, path)?;
        if path == format!("/servers/{HOME}") {
            reply.body["stats_since"] = since.into();
        }
        Some(reply)
    }

    #[test]
    fn the_numbers_are_read_out_and_small_ones_are_not_told() {
        let _config = TempConfig::new("server-stats");
        let page = format!("/s/{HOME}/settings#server-settings-statistik");
        for takes_requests in [true, false] {
            let api = FakeApi::start(true, move |method, path, _| {
                counted(method, path, takes_requests)
            });
            let mut h = launcher(&api, &page);
            for said in [
                "Aktive Mitglieder, Woche ab 14.12.2026: 1.200",
                "Aktive Mitglieder, Woche ab 21.12.2026: 3",
                "Neue Mitglieder, Woche ab 21.12.2026: 0",
                "Austritte, Woche ab 14.12.2026: weniger als 3",
                "allgemein: 1.284 Nachrichten",
                "spiele: weniger als 3 Nachrichten",
                "Noch keine Gespräche.",
            ] {
                wait_for_label(&mut h, said);
            }
            let requests = h.query_by_label("Beitrittsanfragen, Woche ab 14.12.2026: 7");
            assert_eq!(requests.is_some(), takes_requests);
        }
    }

    /// A v0.31 server counts nothing (remove in v0.33).
    #[test]
    fn a_member_and_a_v031_server_have_no_section() {
        let _config = TempConfig::new("server-stats-hidden");
        let member = FakeApi::start(true, |method, path, _| member_workspace(method, path));
        let old = FakeApi::start(true, |method, path, _| workspace(method, path));
        for api in [member, old] {
            let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
            wait_for_label(&mut h, "Gefahrenzone");
            wait_until_idle(&mut h);
            assert!(h.query_by_label("Statistik").is_none());
            assert!(!api.saw(&format!("GET /servers/{HOME}/stats")));
        }
    }
}
