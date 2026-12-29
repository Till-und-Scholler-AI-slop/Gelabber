//! Server settings "Statistik" (GEL-288, web pages/ServerStats.tsx): how
//! many joined, left, asked to join and took part per week, and the busiest
//! channels.

use egui::{Color32, CornerRadius, Id, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use gelabber_client::models::{BusyChannel, StatsWeek};
use gelabber_client::{ApiError, ServerDetail, ServerStats};
use gelabber_i18n::{intl, server_settings as texts};
use uuid::Uuid;

use super::Load;
use super::dates::medium_date;
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::controls;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Colors, Theme, control, mix, motion, space};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{announce, eased, focus_ring_inset, keyboard_focus};

/// Always twelve columns, however many weeks are counted yet.
const COLUMNS: f32 = 12.0;
/// The bars' room with the number over the tallest, and that bar.
const PLOT_H: f32 = 134.0;
const BAR_H: f32 = 112.0;

/// The section's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Stats {
    loaded: Option<Result<ServerStats, ApiError>>,
    load: Load<ServerStats>,
    /// The measure the chart shows.
    shown: usize,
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
            super::hint(ui, texts::stats_loading());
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
    summary(ui, stats);
    ui.add_space(space::S6);

    type Count = fn(&StatsWeek) -> Option<u64>;
    let mut charts: Vec<(&str, Count)> = vec![
        (texts::stats_active(), |w| w.active_members),
        (texts::stats_joins(), |w| w.joins),
        (texts::stats_leaves(), |w| w.leaves),
    ];
    if stats.takes_requests {
        charts.push((texts::stats_requests(), |w| w.requests));
    }
    let names: Vec<&str> = charts.iter().map(|(name, _)| *name).collect();
    let shown = s.shown.min(charts.len() - 1);
    let picked = controls::chips_wrapped(ui, "server-stats", &names, shown, control::SM);
    if let Some(i) = picked {
        s.shown = i;
        ui.ctx().request_repaint();
    }
    ui.add_space(space::S6);
    let (title, count) = charts[shown];
    let weeks: Vec<_> = stats.weeks.iter().map(|w| (w.week, count(w))).collect();
    chart(ui, title, &weeks);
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

/// Whether the server grows, in one sentence about the last whole week; how
/// it is counted is the tooltip of the icon after it.
fn summary(ui: &mut Ui, stats: &ServerStats) {
    let c = Theme::of(ui.ctx()).c;
    let active: Vec<_> = stats.weeks.iter().map(|w| w.active_members).collect();
    let said = match *active.as_slice() {
        [] => return,
        [now] => texts::stats_active_now(now),
        [.., before, last, _] => texts::stats_active_last(last, Some(before)),
        [last, _] => texts::stats_active_last(last, None),
    };
    let icon = control::XS;
    let room = ui.available_width() - icon - space::S2;
    let style = text::TITLE_SM;
    let block = Block::wrapped(ui, &said, style, c.text, room);
    let size = vec2(ui.available_width(), block.height().max(icon));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = pos2(rect.left(), rect.center().y - block.height() / 2.0);
    block.paint(ui.painter(), at);
    let place = Rect::from_min_size(at, block.size());
    let read = ui.interact(place, Id::unique("server-stats-summary"), Sense::hover());
    announce(&read, egui::Role::Label, &said);
    let place = Rect::from_min_size(
        pos2(place.right() + space::S2, rect.top()),
        egui::Vec2::splat(icon),
    );
    let about = ui.interact(
        place,
        Id::unique("server-stats-about"),
        Sense::focusable_noninteractive(),
    );
    let note = texts::stats_since(&medium_date(stats.since));
    announce(&about, egui::Role::Image, &note);
    let color = if about.hovered() { c.text } else { c.muted };
    icons::paint_centered(ui.painter(), Icon::Info, place, 16.0, color);
    if about.has_focus() && keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        focus_ring_inset(ui.painter(), place, theme.radius.sm, &theme);
    }
    Tooltip::new(&note).on_hover_or_focus(&about, Side::Below);
}

fn heading(ui: &mut Ui, title: &str) {
    let color = Theme::of(ui.ctx()).c.text;
    let shown = text::label(ui, title, text::UI.weight(600.0), color);
    announce(&shown, egui::Role::Heading, title);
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

/// Filled, or an outline for a count that is not told.
fn bar(ui: &Ui, rect: Rect, count: Option<u64>, corners: CornerRadius, fill: Color32) {
    if count.is_some() {
        ui.painter().rect_filled(rect, corners, fill);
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
    let stroke = Stroke::new(1.0, Theme::of(ui.ctx()).c.muted);
    ui.painter()
        .extend(Shape::dashed_line(&outline, stroke, 3.0, 3.0));
}

/// The bars' quiet colour; amber is for what the page asks to press.
fn quiet(c: &Colors) -> Color32 {
    mix(c.bg, c.text, 0.28)
}

/// A bar per week, its number above and the week's Monday below; the week
/// under the pointer stands out. Another measure's bars grow or shrink from
/// where they are.
fn chart(ui: &mut Ui, title: &str, weeks: &[(chrono::NaiveDate, Option<u64>)]) {
    let ctx = ui.ctx().clone();
    let c = Theme::of(&ctx).c;
    let label_h = text::META.line_px();
    let size = vec2(ui.available_width(), PLOT_H + space::S1 + label_h);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let top = most(weeks.iter().map(|(_, count)| *count));
    let column = Vec2::new(area.width() / COLUMNS, area.height());
    // Twelve dates do not fit next to each other in a narrow window.
    let every = if column.x < 40.0 { 2 } else { 1 };
    let base = area.top() + PLOT_H - 1.0;
    crate::widgets::rule_h(ui.painter(), c.border, area.x_range(), base);
    let time = motion::time(&ctx, motion::PANEL);
    for (i, (week, count)) in weeks.iter().enumerate() {
        let min = area.min + vec2(column.x * i as f32, 0.0);
        let cell = Rect::from_min_size(min, column);
        let x = cell.center().x;
        let id = Id::unique(("server-stats", i));
        let read = ui.interact(cell, id, Sense::hover());
        let over = read.hovered();
        let ink = if over { c.text } else { c.muted };
        let centered = |s: &str, y: f32| {
            let block = Block::single(ui, s, text::META, ink);
            block.paint(ui.painter(), pos2(x - block.width() / 2.0, y));
        };

        let bar_h = match count {
            Some(0) => 0.0,
            Some(_) => (BAR_H * drawn(*count) / top).max(2.0),
            None => (BAR_H * drawn(*count) / top).max(8.0),
        };
        let bar_h = ctx.animate_value_with_time(id.with("height"), bar_h, time);
        let bar_size = vec2((column.x * 0.7).min(28.0), bar_h);
        let bar_rect = Rect::from_min_size(pos2(x - bar_size.x / 2.0, base - bar_h), bar_size);
        if bar_h > 0.0 {
            let corners = CornerRadius {
                nw: 4,
                ne: 4,
                sw: 0,
                se: 0,
            };
            let fill = eased(&ctx, id.with("hover"), over, quiet(&c), c.text);
            bar(ui, bar_rect, *count, corners, fill);
        }
        let shown = count.map_or("<3".to_owned(), intl::count);
        centered(&shown, bar_rect.top() - space::S1 - label_h);
        let day = date(*week);
        if over || (weeks.len() - 1 - i).is_multiple_of(every) {
            let label = intl::format_date(&day, intl::DateStyle::DayMonth);
            centered(&label, area.top() + PLOT_H + space::S1);
        }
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

/// The busiest channels, each with its bar.
fn busy(
    ui: &mut Ui,
    detail: &ServerDetail,
    channels: &[BusyChannel],
    title: &str,
    empty: &str,
    amount: impl Fn(Option<u64>) -> String,
) {
    ui.add_space(space::S8);
    heading(ui, title);
    ui.add_space(space::S1);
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
    let line_h = text::UI.line_px();
    for (i, (name, count)) in rows.into_iter().enumerate() {
        let size = vec2(ui.available_width(), 8.0 + line_h + 4.0 + 8.0 + 8.0);
        let (row, response) = ui.allocate_exact_size(size, Sense::hover());
        let y = row.top() + 8.0;
        let said = amount(count);
        let count_text = Block::single(ui, &said, text::UI, c.muted);
        let count_x = row.right() - count_text.width();
        count_text.paint(ui.painter(), pos2(count_x, y));
        text::line(ui, name, text::UI, c.text, count_x - 12.0 - row.left())
            .paint(ui.painter(), pos2(row.left(), y));
        let width = (row.width() * drawn(count) / top).max(8.0);
        let track = Rect::from_min_size(pos2(row.left(), y + line_h + 4.0), vec2(width, 8.0));
        let corners = CornerRadius {
            nw: 0,
            ne: 4,
            sw: 0,
            se: 4,
        };
        bar(ui, track, count, corners, quiet(&c));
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

    use egui::accesskit::Role;

    use crate::app::testkit::{
        FakeApi, HOME, Reply, SPIELE, click_role, launcher, member_workspace, wait_for_label,
        wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const ALLGEMEIN: &str = "00000000-0000-4000-8000-0000000000c1";

    /// Wohnzimmer, counted since a Wednesday.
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
        workspace(method, path)
    }

    #[test]
    fn the_numbers_are_read_out_and_small_ones_are_not_told() {
        let _config = TempConfig::new("server-stats");
        let page = super::super::testing::at("statistik");
        for takes_requests in [true, false] {
            let api = FakeApi::start(true, move |method, path, _| {
                counted(method, path, takes_requests)
            });
            let mut h = launcher(&api, &page);
            for said in [
                "Aktive Mitglieder, Woche ab 14.12.2026: 1.200",
                "Aktive Mitglieder, Woche ab 21.12.2026: 3",
                "allgemein: 1.284 Nachrichten",
                "spiele: weniger als 3 Nachrichten",
                "Noch keine Gespräche.",
            ] {
                wait_for_label(&mut h, said);
            }
            // One chart at a time.
            for (chart, said) in [
                ("Neue Mitglieder", "Neue Mitglieder, Woche ab 21.12.2026: 0"),
                ("Austritte", "Austritte, Woche ab 14.12.2026: weniger als 3"),
            ] {
                assert!(h.query_by_label(said).is_none());
                click_role(&mut h, Role::RadioButton, chart);
                wait_for_label(&mut h, said);
            }
            let requests = h.query_by_role_and_label(Role::RadioButton, "Beitrittsanfragen");
            assert_eq!(requests.is_some(), takes_requests);
        }
    }

    #[test]
    fn a_member_has_no_section() {
        let _config = TempConfig::new("server-stats-hidden");
        let api = FakeApi::start(true, |method, path, _| member_workspace(method, path));
        let mut h = launcher(&api, &super::super::testing::at("statistik"));
        wait_for_label(&mut h, "Mitglieder");
        wait_until_idle(&mut h);
        assert!(h.query_by_label("Statistik").is_none());
        assert!(!api.saw(&format!("GET /servers/{HOME}/stats")));
    }

    /// The sentence on top compares the last whole week with the one
    /// before, and says nothing of a week too small to tell.
    #[test]
    fn the_last_week_is_said_in_a_sentence() {
        use gelabber_i18n::server_settings::{stats_active_last, stats_active_now};
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let said = stats_active_last(Some(43), Some(Some(41)));
        assert!(said.contains("43") && said.ends_with("2 mehr als in der Woche davor"));
        let said = stats_active_last(Some(41), Some(Some(43)));
        assert!(said.ends_with("2 weniger als in der Woche davor"), "{said}");
        for before in [None, Some(None)] {
            let said = stats_active_last(Some(43), before);
            assert!(said.ends_with("letzte Woche aktiv"), "{said}");
        }
        assert!(stats_active_now(None).ends_with("diese Woche aktiv"));
    }
}
