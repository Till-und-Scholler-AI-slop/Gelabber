//! The connection views (voice/ConnectionStatus.tsx, connectionSummary.ts,
//! VoiceDiagnostics.tsx, connection.css): the status block of the call
//! bar's popover and of the "Diagnose" tab, and the tab itself with what
//! is sent and received, the microphone, the raw figures under "Für die
//! Fehlersuche" and the JSON export.

use egui::{Color32, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_call::diagnostics::{self as diag, Diagnostics, FlowGroup};
use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
use gelabber_call::{CallState, CallStatus, Connection, MicStatus, NoiseFilterLevels, logic};
use gelabber_i18n::{diagnostics as texts, settings};

use crate::app::AppCtx;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::Button;

/// `CALL_QUALITY_LIMITS`.
const RTT_LIMITS: [f64; 3] = [150.0, 300.0, 500.0];
const LOSS_LIMITS: [f64; 3] = [0.02, 0.05, 0.1];
/// The figures' numbers (`600 22px / 1.25`, 20px in the popover).
const FIGURE: TextStyle = TextStyle::new(22.0, 600.0, 1.25);
const FIGURE_COMPACT: TextStyle = TextStyle::new(20.0, 600.0, 1.25);

/// `QUALITY_LABEL`.
pub fn quality_label(level: u8) -> &'static str {
    match level {
        4 => texts::quality_good(),
        3 => texts::quality_fair(),
        2 => texts::quality_weak(),
        _ => texts::quality_poor(),
    }
}

/// `callQuality`'s level of a measurement; 0 before anything was measured.
pub fn level(connection: &Connection) -> u8 {
    logic::quality_level(connection.rtt_ms, connection.loss)
}

/// `callQualitySummary`: "Verbindung: gut · 38 ms · 0 % Verlust".
pub fn summary(connection: &Connection) -> Option<String> {
    let level = level(connection);
    if level == 0 {
        return None;
    }
    let mut parts = vec![texts::quality_summary(quality_label(level))];
    if let Some(rtt) = connection.rtt_ms {
        parts.push(format!("{} ms", rtt.round() as i64));
    }
    if let Some(loss) = connection.loss {
        parts.push(texts::quality_loss_summary(&percent(loss)));
    }
    Some(parts.join(" · "))
}

/// `callQualityDetail`: "Direkt verbunden, kaum Verlust."
pub fn detail(connection: &Connection) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    match connection.relay {
        Some(false) => parts.push(texts::quality_direct().into()),
        Some(true) => parts.push(texts::quality_relay().into()),
        None => {}
    }
    if let Some(loss) = connection.loss {
        let pct = percent(loss);
        parts.push(if loss < LOSS_LIMITS[0] {
            texts::quality_low_loss().into()
        } else if loss < LOSS_LIMITS[1] {
            texts::quality_some_loss(&pct)
        } else {
            texts::quality_high_loss(&pct)
        });
    }
    if let Some(rtt) = connection.rtt_ms
        && rtt >= RTT_LIMITS[1]
    {
        parts.push(texts::quality_high_delay(&(rtt.round() as i64).to_string()));
    }
    if parts.is_empty() {
        return None;
    }
    let mut out = parts.join(", ");
    if let Some(first) = out.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Some(out + ".")
}

/// A loss ratio as whole percent: "6 %" / "6%".
fn percent(ratio: f64) -> String {
    texts::percent(&diag::number((ratio * 100.0).round(), 0, false))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Good,
    Weak,
    Bad,
}

fn tone(value: f64, limits: [f64; 3]) -> Tone {
    if value >= limits[2] {
        Tone::Bad
    } else if value >= limits[1] {
        Tone::Weak
    } else {
        Tone::Good
    }
}

pub fn ping_tone(ms: f64) -> Tone {
    tone(ms, RTT_LIMITS)
}

pub fn loss_tone(ratio: f64) -> Tone {
    tone(ratio, LOSS_LIMITS)
}

/// The figure's colour for a tone (`--lr-warning` a step towards the text).
fn tone_color(theme: &Theme, tone: Option<Tone>) -> Color32 {
    match tone {
        Some(Tone::Weak) => mix(theme.c.warning, theme.c.text, 0.3),
        Some(Tone::Bad) => theme.c.danger,
        _ => theme.c.text,
    }
}

/// The microphone's processing in words (`useAudioProcessing().message`,
/// the desktop app's `nativeInfo`), or why there is none; `chosen` is the
/// microphone picked in the settings.
pub fn processing_message(state: &CallState, mode: &str, chosen: &str) -> String {
    if state.channel.is_none() {
        return texts::processing_inactive().into();
    }
    if state.mic != MicStatus::Live {
        return gelabber_i18n::call::mic_listen_only().into();
    }
    processing_text(mode, state.noise_filter, state.mic_input.as_deref(), chosen)
}

/// `nativeInfo`'s message for a capture on `captured`: the mode, and
/// "; Standardmikrofon" where the chosen microphone did not open. In
/// "strong", `filter` (the core's last block) tells DeepFilterNet3 from
/// RNNoise standing in for it; in Standard and Strong it tells a capture
/// that runs no filter at all (not at 48 kHz).
pub fn processing_text(
    mode: &str,
    filter: Option<NoiseFilterLevels>,
    captured: Option<&str>,
    chosen: &str,
) -> String {
    let words = match mode {
        "enhanced" | "strong" if unfiltered(filter) => texts::processing_desktop_no_filter(),
        "browser" => texts::processing_desktop_browser(),
        "original" => texts::processing_desktop_original(),
        "strong" => match filter {
            Some(f) if f.used == NoiseFilterUsed::Strong => texts::processing_desktop_strong(),
            Some(f) => match f.strong {
                StrongFilterState::Loading => texts::processing_desktop_strong_loading(),
                StrongFilterState::Failed | StrongFilterState::Unavailable => {
                    texts::processing_desktop_strong_failed()
                }
                StrongFilterState::Slow => texts::processing_desktop_strong_slow(),
                StrongFilterState::Active | StrongFilterState::Off => {
                    texts::processing_desktop_strong()
                }
            },
            None => texts::processing_desktop_strong(),
        },
        _ => texts::processing_desktop_enhanced(),
    };
    if captured.is_some_and(|c| c != chosen) {
        texts::processing_default_mic(words)
    } else {
        words.into()
    }
}

/// The core ran neither RNNoise nor DeepFilterNet3 on the last block:
/// they need 48 kHz, which a device may not deliver (a 44.1 kHz mix format).
fn unfiltered(filter: Option<NoiseFilterLevels>) -> bool {
    filter.is_some_and(|f| f.used == NoiseFilterUsed::Off)
}

/// The mode that runs: "strong" falls back to RNNoise ("enhanced") when
/// DeepFilterNet3 is not ready, failed or is too slow; "none" where
/// Standard or Strong runs no filter at all.
pub fn effective_mode(mode: &str, filter: Option<NoiseFilterLevels>) -> &str {
    match filter {
        _ if matches!(mode, "enhanced" | "strong") && unfiltered(filter) => "none",
        Some(f) if mode == "strong" && f.used != NoiseFilterUsed::Strong => "enhanced",
        _ => mode,
    }
}

/// Why Standard runs where Strong was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrongFallback {
    /// DeepFilterNet3 could not be built or failed on a block.
    Failed,
    /// Too slow for this machine.
    Slow,
    /// The core has no DeepFilterNet3.
    Unavailable,
}

/// What runs instead of the chosen noise filter (web `filterMismatch`),
/// said in plain words outside the diagnostics (GEL-233).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterMismatch {
    /// Strong chosen, Standard (RNNoise) runs.
    StandardForStrong(StrongFallback),
    /// Standard or Strong chosen, the capture runs no filter: not at 48 kHz.
    NoFilter,
}

impl FilterMismatch {
    /// Choosing the filter again may bring it back: after it failed or was
    /// too slow, not where the app lacks it or the device runs at another
    /// rate.
    pub fn retry(self) -> bool {
        matches!(
            self,
            Self::StandardForStrong(StrongFallback::Failed | StrongFallback::Slow)
        )
    }

    /// "<what runs> <why, and what to do>"; `chosen` the chosen mode.
    pub fn text(self, chosen: &str) -> String {
        use gelabber_i18n::voice_settings as words;
        let name = crate::screens::settings::media::PROCESSING_MODES
            .iter()
            .find(|(mode, _, _)| *mode == chosen)
            .map_or("", |(_, name, _)| name());
        let (effect, reason) = match self {
            Self::NoFilter => (
                words::filter_mismatch_none(name),
                words::filter_mismatch_rate(),
            ),
            Self::StandardForStrong(why) => (
                words::filter_mismatch_standard(name),
                match why {
                    StrongFallback::Failed => words::filter_mismatch_failed(),
                    StrongFallback::Slow => words::filter_mismatch_slow(),
                    StrongFallback::Unavailable => words::filter_mismatch_unavailable(),
                },
            ),
        };
        format!("{effect} {reason}")
    }
}

/// The mismatch of a running call's microphone: none without a live one,
/// while the chosen filter runs, and while Strong still loads.
pub fn filter_mismatch(chosen: &str, state: &CallState) -> Option<FilterMismatch> {
    if state.channel.is_none() || state.mic != MicStatus::Live {
        return None;
    }
    mismatch_of(chosen, state.noise_filter)
}

/// [`filter_mismatch`] of a capture whose last block the core reported as
/// `filter` (also the microphone test's).
pub fn mismatch_of(chosen: &str, filter: Option<NoiseFilterLevels>) -> Option<FilterMismatch> {
    match effective_mode(chosen, filter) {
        "none" => Some(FilterMismatch::NoFilter),
        "enhanced" if chosen == "strong" => match filter?.strong {
            StrongFilterState::Failed => Some(StrongFallback::Failed),
            StrongFilterState::Slow => Some(StrongFallback::Slow),
            StrongFilterState::Unavailable => Some(StrongFallback::Unavailable),
            // Loading, warming up or switching over: it is on its way.
            StrongFilterState::Loading | StrongFilterState::Active | StrongFilterState::Off => None,
        }
        .map(FilterMismatch::StandardForStrong),
        _ => None,
    }
}

/// The filter's buffer as the web counts it (`workletBufferMs` without
/// the gate): 10 ms for Gelabber's own filters. DeepFilterNet3's own 10 ms
/// over RNNoise are not a buffer; the mode's hint says so, as on the web.
pub fn filter_buffer_ms(mode: &str, filter: Option<NoiseFilterLevels>) -> u32 {
    match effective_mode(mode, filter) {
        "strong" | "enhanced" => 10,
        _ => 0,
    }
}

/// The "Starker Filter (DeepFilterNet3)" row (web `strongText`): its time
/// per block, or why Standard runs instead.
pub fn strong_text(filter: NoiseFilterLevels) -> String {
    let ms = |value: f64| gelabber_i18n::intl::format_number(value, 1, 1);
    if filter.used == NoiseFilterUsed::Off {
        return texts::mic_strong_off(texts::strong_reason_rate());
    }
    let reason = match filter.strong {
        StrongFilterState::Slow => texts::strong_reason_slow(),
        StrongFilterState::Failed => texts::strong_reason_error(),
        StrongFilterState::Unavailable => texts::strong_reason_load(),
        StrongFilterState::Loading => return texts::mic_strong_loading().into(),
        StrongFilterState::Active | StrongFilterState::Off => {
            return if filter.ms_per_block > 0.0 {
                texts::mic_strong_time(
                    &ms(filter.ms_per_block),
                    &ms(filter.max_ms.max(filter.ms_per_block)),
                )
            } else {
                texts::mic_strong_waiting().into()
            };
        }
    };
    if filter.ms_per_block > 0.0 {
        texts::mic_strong_off_time(reason, &ms(filter.ms_per_block))
    } else {
        texts::mic_strong_off(reason)
    }
}

/// A measurement runs (`polling.voice`): connected in a call.
pub fn measuring(state: &CallState) -> bool {
    state.channel.is_some() && state.status == CallStatus::Connected
}

/// A figure: its label, the value with its unit, the value's tone.
type Figure<'a> = (&'a str, Option<(String, &'a str)>, Option<Tone>);

/// `SignalBars` at `rect.min`: four bars of `width`, `gap` apart, the
/// heights from the bottom.
fn signal(ui: &Ui, origin: egui::Pos2, level: u8, heights: [f32; 4], width: f32, gap: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let color = match level {
        0 => c.muted,
        1 => c.danger,
        2 => c.warning,
        _ => c.online,
    };
    let bottom = origin.y + heights[3];
    for (i, h) in heights.iter().enumerate() {
        let x = origin.x + i as f32 * (width + gap);
        let lit = (i as u8) < level;
        ui.painter().rect_filled(
            Rect::from_min_max(pos2(x, bottom - h), pos2(x + width, bottom)),
            corner(1.0),
            if lit {
                color
            } else {
                color.gamma_multiply(0.28)
            },
        );
    }
}

/// `ConnectionStatus`: drawn from `ui.cursor()` over `width`; the full
/// block for the tab, `compact` for the popover. Allocates its height.
pub fn status(
    ui: &mut Ui,
    connection: Option<&Connection>,
    measuring: bool,
    pings: &[Option<f64>],
    compact: bool,
    width: f32,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let quality = connection
        .filter(|_| measuring)
        .filter(|conn| level(conn) > 0);
    let lvl = quality.map_or(0, level);
    let top = ui.cursor().min;
    let painter = ui.painter().clone();
    let (pad_t, pad_x, pad_b, gap) = if compact {
        (0.0, 0.0, 0.0, 12.0)
    } else {
        (18.0, 20.0, 16.0, 16.0)
    };
    let inner_left = top.x + 1.0 * f32::from(!compact) + pad_x;
    let inner_w = width - 2.0 * (pad_x + f32::from(!compact));
    let mut y = top.y + f32::from(!compact) + pad_t;

    // Head: bars, verdict, meta.
    let heading = match quality {
        Some(q) => texts::status_verdict(quality_label(level(q))),
        None if measuring => texts::status_measuring().into(),
        None => texts::status_not_measuring().into(),
    };
    let (bars_w, bars_h) = if compact {
        (4.0 * 4.0 + 3.0 * 2.0, 20.0)
    } else {
        (4.0 * 5.0 + 3.0 * 3.0, 28.0)
    };
    let title_style = if compact {
        text::UI.weight(600.0)
    } else {
        text::TITLE_SM
    };
    let meta = if compact {
        quality.and_then(|q| q.relay).map(|relay| {
            if relay {
                texts::status_relay()
            } else {
                texts::status_direct()
            }
            .to_owned()
        })
    } else {
        measuring.then(|| texts::status_interval(&(diag::INTERVAL_MS / 1000).to_string()))
    };
    let meta_block = meta.map(|m| Block::single(ui, &m, text::META, c.subtle));
    let meta_w = meta_block
        .as_ref()
        .map_or(0.0, |b| b.width() + if compact { 0.0 } else { 13.0 });
    let text_x = inner_left + bars_w + if compact { 12.0 } else { 14.0 };
    let text_w = (inner_left + inner_w - text_x - meta_w - 14.0).max(20.0);
    let title = Block::wrapped(ui, &heading, title_style, c.text, text_w);
    let verdict = (!compact)
        .then(|| quality.and_then(detail))
        .flatten()
        .map(|d| Block::wrapped(ui, &d, text::BODY, c.muted, text_w));
    let text_h = title.height() + verdict.as_ref().map_or(0.0, |v| 2.0 + v.height());
    let head_h = text_h.max(bars_h);
    if compact {
        let cy = y + head_h / 2.0;
        signal(
            ui,
            pos2(inner_left, cy - 10.0),
            lvl,
            [6.0, 10.0, 15.0, 20.0],
            4.0,
            2.0,
        );
        title.paint(&painter, pos2(text_x, cy - title.height() / 2.0));
        if let Some(m) = &meta_block {
            m.paint(
                &painter,
                pos2(inner_left + inner_w - m.width(), cy - m.height() / 2.0),
            );
        }
    } else {
        signal(
            ui,
            pos2(inner_left, y + 1.0),
            lvl,
            [8.0, 14.0, 20.0, 27.0],
            5.0,
            3.0,
        );
        title.paint(&painter, pos2(text_x, y));
        if let Some(v) = &verdict {
            v.paint(&painter, pos2(text_x, y + title.height() + 2.0));
        }
        if let Some(m) = &meta_block {
            let mx = inner_left + inner_w - m.width();
            m.paint(&painter, pos2(mx, y + 3.0));
            painter.circle_filled(
                pos2(mx - 7.0 - 3.0, y + 3.0 + m.height() / 2.0),
                3.0,
                c.online,
            );
        }
    }
    y += head_h + gap;

    // Figures.
    if !compact {
        crate::widgets::rule_h(&painter, c.border, inner_left..=inner_left + inner_w, y);
        y += 1.0 + 14.0;
    }
    let cols = if compact { 2 } else { 3 };
    let col_w = (inner_w - 12.0 * (cols as f32 - 1.0)) / cols as f32;
    let number = if compact { FIGURE_COMPACT } else { FIGURE };
    let rtt = quality.and_then(|q| q.rtt_ms);
    let loss = quality.and_then(|q| q.loss);
    let mut figures: Vec<Figure> = vec![
        (
            texts::status_ping(),
            rtt.map(|ms| (format!("{}", ms.round() as i64), " ms")),
            rtt.map(ping_tone),
        ),
        (
            texts::status_packet_loss(),
            loss.map(|l| {
                (
                    diag::number(l * 100.0, 1, true),
                    texts::status_percent_unit(),
                )
            }),
            loss.map(loss_tone),
        ),
    ];
    if !compact {
        let path = quality.and_then(|q| q.relay).map(|r| {
            let path = if r {
                texts::status_path_relay()
            } else {
                texts::status_path_direct()
            };
            (path.to_owned(), "")
        });
        figures.push((texts::status_connected(), path, None));
    }
    let mut fig_h: f32 = 0.0;
    for (i, (label, value, tone)) in figures.iter().enumerate() {
        let x = inner_left + i as f32 * (col_w + 12.0);
        let dt = Block::single(ui, label, text::META, c.subtle);
        dt.paint(&painter, pos2(x, y));
        let vy = y + dt.height() + 2.0;
        let color = tone_color(&theme, *tone);
        let dd = match value {
            Some((v, unit)) if !unit.is_empty() => text::Rich::new(number)
                .push(v, number, color)
                .push(unit, text::UI, c.subtle)
                .layout(ui),
            Some((v, _)) => Block::single(ui, v, number, color),
            None => Block::single(ui, "–", number, c.text),
        };
        dd.paint(&painter, pos2(x, vy));
        fig_h = fig_h.max(dt.height() + 2.0 + number.line_px());
    }
    y += fig_h + gap;

    // Ping trace.
    let seconds = pings.len() as u64 * diag::INTERVAL_MS / 1000;
    let known: Vec<f64> = pings.iter().flatten().copied().collect();
    let range_ms = (!known.is_empty()).then(|| {
        let low = known.iter().copied().fold(f64::INFINITY, f64::min).round() as i64;
        let high = known.iter().copied().fold(0.0, f64::max).round() as i64;
        (low, high)
    });
    if !compact {
        let caption = Block::single(
            ui,
            &texts::trace_caption(&seconds.to_string()),
            text::META,
            c.subtle,
        );
        caption.paint(&painter, pos2(inner_left, y));
        if let Some((low, high)) = range_ms {
            let range = if low == high {
                format!("{low} ms")
            } else {
                format!("{low}–{high} ms")
            };
            let r = Block::single(ui, &range, text::META, c.subtle);
            r.paint(&painter, pos2(inner_left + inner_w - r.width(), y));
        }
        y += caption.height() + 8.0;
    }
    // `height` holds the bottom border (border-box): the bars stand on it.
    let (bars_box, bar_gap) = if compact { (32.0, 2.0) } else { (46.0, 3.0) };
    let bars_area = bars_box - 1.0;
    let topmost = known.iter().copied().fold(100.0, f64::max);
    let n = pings.len().max(1) as f32;
    let bar_w = (inner_w - bar_gap * (n - 1.0)) / n;
    for (i, ms) in pings.iter().enumerate() {
        let Some(ms) = ms else { continue };
        let h = (bars_area * (ms / topmost).max(0.08) as f32).min(bars_area);
        let x = inner_left + i as f32 * (bar_w + bar_gap);
        let (color, alpha) = match ping_tone(*ms) {
            Tone::Good => (c.online, 0.7),
            Tone::Weak => (c.warning, 0.9),
            Tone::Bad => (c.danger, 1.0),
        };
        painter.rect_filled(
            Rect::from_min_max(pos2(x, y + bars_area - h), pos2(x + bar_w, y + bars_area)),
            egui::CornerRadius {
                nw: 1,
                ne: 1,
                sw: 0,
                se: 0,
            },
            color.gamma_multiply(alpha),
        );
    }
    // `role="img"` with the range in words: the bars alone say nothing to
    // a screen reader.
    let trace_label = match range_ms {
        Some((low, high)) => {
            texts::trace_label(&seconds.to_string(), &low.to_string(), &high.to_string())
        }
        None => texts::trace_label_empty(&seconds.to_string()),
    };
    let trace = ui.interact(
        Rect::from_min_size(pos2(inner_left, y), vec2(inner_w, bars_area)),
        ui.scope_id().with("ping-trace"),
        Sense::hover(),
    );
    crate::widgets::announce(&trace, egui::Role::Image, &trace_label);
    y += bars_area;
    crate::widgets::rule_h(&painter, c.border, inner_left..=inner_left + inner_w, y);
    y += 1.0 + 5.0;
    let from = Block::single(
        ui,
        &texts::trace_ago(&seconds.to_string()),
        text::META,
        c.subtle,
    );
    let now = Block::single(ui, texts::trace_now(), text::META, c.subtle);
    from.paint(&painter, pos2(inner_left, y));
    now.paint(&painter, pos2(inner_left + inner_w - now.width(), y));
    y += from.height();
    let bottom = y + pad_b + f32::from(!compact);
    if !compact {
        let rect = Rect::from_min_max(top, pos2(top.x + width, bottom));
        painter.rect(
            rect,
            corner(theme.radius.md),
            Color32::TRANSPARENT,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
    }
    ui.allocate_rect(
        Rect::from_min_max(top, pos2(top.x + width, bottom)),
        Sense::hover(),
    );
}

/// A section head (`.connection-block-head`): the title, an optional note.
fn block_head(ui: &mut Ui, title: &str, note: Option<&str>, width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let top = ui.cursor().min;
    let t = Block::single(ui, title, text::UI.weight(600.0), c.text);
    t.paint(ui.painter(), top);
    if let Some(n) = note {
        let b = Block::single(ui, n, text::META, c.subtle);
        b.paint(
            ui.painter(),
            pos2(top.x + width - b.width(), top.y + t.height() - b.height()),
        );
    }
    ui.allocate_rect(
        Rect::from_min_size(top, vec2(width, t.height() + 10.0)),
        Sense::hover(),
    );
}

/// `.connection-facts`: label left, value right, two to a row (`wide`
/// rows across), a hairline under each. `style` is the rows' font.
fn facts(ui: &mut Ui, rows: &[(&str, String, bool)], width: f32, style: TextStyle, pad: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let col_w = (width - 28.0) / 2.0;
    let mut y = ui.cursor().min.y;
    let left = ui.cursor().min.x;
    let mut col = 0;
    let mut row_h: f32 = 0.0;
    let mut cells: Vec<(f32, f32, &str, &str)> = Vec::new();
    let flush = |ui: &mut Ui, y: &mut f32, cells: &mut Vec<(f32, f32, &str, &str)>, row_h: f32| {
        for (x, w, dt, dd) in cells.drain(..) {
            let label = Block::single(ui, dt, style, c.subtle);
            let value = Block::wrapped(
                ui,
                dd,
                style.weight(500.0),
                c.text,
                value_width(w, label.width()),
            );
            label.paint(ui.painter(), pos2(x, *y + pad));
            value.paint(ui.painter(), pos2(x + w - value.width(), *y + pad));
            crate::widgets::rule_h(ui.painter(), c.border, x..=x + w, *y + row_h - 1.0);
        }
        *y += row_h;
    };
    for (dt, dd, wide) in rows {
        if *wide && col == 1 {
            flush(ui, &mut y, &mut cells, row_h);
            col = 0;
        }
        let w = if *wide { width } else { col_w };
        let x = left + if col == 1 { col_w + 28.0 } else { 0.0 };
        // Measured at the width it is painted with (beside its label), so
        // a value that wraps gets the row height it needs.
        let label = Block::single(ui, dt, style, c.subtle);
        let value = Block::wrapped(
            ui,
            dd,
            style.weight(500.0),
            c.text,
            value_width(w, label.width()),
        );
        row_h = row_h.max(2.0 * pad + value.height().max(style.line_px()) + 1.0);
        if col == 0 && cells.is_empty() {
            row_h = 2.0 * pad + value.height().max(style.line_px()) + 1.0;
        }
        cells.push((x, w, dt, dd.as_str()));
        if *wide || col == 1 {
            flush(ui, &mut y, &mut cells, row_h);
            col = 0;
        } else {
            col = 1;
        }
    }
    if !cells.is_empty() {
        flush(ui, &mut y, &mut cells, row_h);
    }
    let top = ui.cursor().min.y;
    ui.allocate_rect(
        Rect::from_min_max(pos2(left, top), pos2(left + width, y)),
        Sense::hover(),
    );
}

/// The core's word for the Strong filter's state, for the export.
fn strong_state_name(state: StrongFilterState) -> &'static str {
    match state {
        StrongFilterState::Off => "off",
        StrongFilterState::Unavailable => "unavailable",
        StrongFilterState::Loading => "loading",
        StrongFilterState::Active => "active",
        StrongFilterState::Failed => "failed",
        StrongFilterState::Slow => "slow",
    }
}

/// The width a value wraps at in a `facts` cell of width `w`, beside a
/// label `label_w` wide.
fn value_width(w: f32, label_w: f32) -> f32 {
    (w - label_w - 12.0).max(20.0)
}

fn on_off(value: Option<bool>) -> String {
    match value {
        Some(true) => texts::value_on().into(),
        Some(false) => texts::value_off().into(),
        None => "–".into(),
    }
}

fn yes_no(value: bool) -> String {
    if value {
        texts::value_yes()
    } else {
        texts::value_no()
    }
    .into()
}

/// A figure the core did not report reads as a dash.
fn known(text: String) -> String {
    if text == texts::value_unknown() {
        "–".into()
    } else {
        text
    }
}

/// A dashed rounded box (`.connection-empty`).
fn dashed_box(ui: &Ui, rect: Rect, color: Color32) {
    let pts = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    ui.painter()
        .extend(Shape::dashed_line(&pts, Stroke::new(1.0, color), 3.0, 3.0));
}

fn disclosure_id() -> egui::Id {
    egui::Id::unique("gelabber-voice-diagnostics-debug")
}

/// What "Diagnose herunterladen" saves, and what goes along with feedback.
pub fn export(
    app: &AppCtx,
    p: &crate::screens::settings::prefs::Prefs,
    at: &str,
) -> serde_json::Value {
    let state = app.call.state();
    let in_call = state.channel.is_some() && state.mic == MicStatus::Live;
    let mode = p.processing_mode.as_str();
    let processing = serde_json::json!({
        "requested": mode,
        "actual": effective_mode(mode, state.noise_filter),
        "message": processing_message(&state, mode, &p.audio_input_id),
        "sampleRate": in_call.then_some(48_000),
        "channels": in_call.then_some(if mode == "original" { 2 } else { 1 }),
        "inputGain": p.input_gain,
        // GEL-28, like the web's `effectiveProcessing.strong`.
        "strong": state.noise_filter.filter(|_| in_call && mode == "strong").map(|f| serde_json::json!({
            "state": strong_state_name(f.strong),
            "msPerBlock": f.ms_per_block,
            "maxMs": f.max_ms,
        })),
    });
    diag::export(
        &app.call.diagnostics(),
        &app.call.settings(),
        &processing,
        env!("CARGO_PKG_VERSION"),
        at,
    )
}

/// The "Diagnose" tab (`VoiceDiagnostics`) over `width`.
pub fn tab(ui: &mut Ui, app: &mut AppCtx, width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let state = app.call.state();
    let data = app.call.diagnostics();
    let measuring = measuring(&state);
    let p = crate::screens::settings::prefs::get(ui.ctx());
    ui.spacing_mut().item_spacing.y = 0.0;

    // The status block on its panel.
    let top = ui.cursor().min;
    let bg = ui.painter().add(Shape::Noop);
    status(
        ui,
        state.connection.as_ref(),
        measuring,
        &data.pings(45),
        false,
        width,
    );
    let block = Rect::from_min_max(top, pos2(top.x + width, ui.cursor().min.y));
    ui.painter().set(
        bg,
        Shape::rect_filled(block, corner(theme.radius.md), c.panel),
    );
    upload_tip(ui, &state, &data, width, p.economy_mode);
    ui.add_space(28.0);

    // Übertragung.
    let groups = data
        .latest()
        .map(|s| diag::flow_groups(&s.flows))
        .unwrap_or_default();
    block_head(
        ui,
        texts::flows_title(),
        (!groups.is_empty() && !measuring).then_some(texts::flows_last_measurement()),
        width,
    );
    if groups.is_empty() {
        let text_s = if measuring {
            texts::flows_waiting()
        } else {
            texts::flows_idle()
        };
        let b = Block::wrapped(ui, text_s, text::BODY, c.muted, width - 30.0);
        let top = ui.cursor().min;
        let rect = Rect::from_min_size(top, vec2(width, b.height() + 30.0));
        dashed_box(ui, rect.shrink(0.5), c.border);
        b.paint(ui.painter(), pos2(top.x + 15.0, top.y + 15.0));
        ui.allocate_rect(rect, Sense::hover());
    } else {
        flows_table(ui, &groups, width);
    }
    ui.add_space(10.0);
    let limits: Vec<String> = [
        p.economy_mode
            .then(|| texts::flows_limit_voice(&diag::format_bps(Some(64_000.0)))),
        (p.video_upload_limit > 0.0 || p.economy_mode).then(|| {
            let budget = if p.video_upload_limit > 0.0 {
                p.video_upload_limit
            } else {
                logic::VIDEO_SEND_BUDGET as f64
            };
            texts::flows_limit_video(&diag::format_bps(Some(budget)))
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    let note = if limits.is_empty() {
        texts::flows_no_limit().to_owned()
    } else {
        texts::flows_limits(limits.len() as u64, &limits.join(", "))
    };
    let note = format!(
        "{note} {}",
        texts::flows_max_fps(&logic::VIDEO_MAX_FPS.to_string())
    );
    let b = Block::wrapped(ui, &note, text::META, c.subtle, width);
    let (r, _) = ui.allocate_exact_size(vec2(width, b.height()), Sense::hover());
    b.paint(ui.painter(), r.min);
    ui.add_space(28.0);

    // Mikrofon.
    block_head(ui, texts::mic_title(), None, width);
    let in_call = state.channel.is_some() && state.mic == MicStatus::Live;
    let mode = p.processing_mode.as_str();
    let format = if in_call {
        format!(
            "{}, {}",
            texts::mic_kilo_hertz("48"),
            if mode == "original" {
                texts::mic_stereo()
            } else {
                texts::mic_mono()
            }
        )
    } else {
        "–".into()
    };
    let mut rows: Vec<(&str, String, bool)> = vec![
        (
            texts::mic_processing(),
            processing_message(&state, mode, &p.audio_input_id),
            true,
        ),
        (texts::mic_format(), format, false),
        (
            texts::mic_echo(),
            on_off(in_call.then_some(p.echo_cancellation)),
            false,
        ),
        (
            texts::mic_noise_webrtc(),
            on_off(in_call.then_some(mode == "browser" && p.noise_suppression)),
            false,
        ),
        (
            texts::mic_auto_gain_webrtc(),
            on_off(in_call.then_some(mode != "original" && p.auto_gain_control)),
            false,
        ),
        (
            texts::mic_gain(),
            texts::percent(&((p.input_gain * 100.0).round() as i64).to_string()),
            false,
        ),
        (
            texts::mic_buffer(),
            if in_call {
                format!("{} ms", filter_buffer_ms(mode, state.noise_filter))
            } else {
                "–".into()
            },
            false,
        ),
        (
            texts::mic_gate(),
            gate_text(
                in_call,
                &p,
                state.rights.push_to_talk(p.voice_input == "ptt"),
                state.input_gate,
            ),
            false,
        ),
    ];
    // DeepFilterNet3's time on this machine, or why it is off.
    if let Some(f) = state.noise_filter.filter(|_| in_call && mode == "strong") {
        // Across, like the web's `is-wide` row: its text is long.
        rows.push((texts::mic_strong(), strong_text(f), true));
    }
    facts(ui, &rows, width, text::BODY, 9.0);
    ui.add_space(28.0);

    debug(ui, &state, &data, width);
    ui.add_space(28.0);

    // The export, right.
    let label = texts::ui_download();
    let bw = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 26.0;
    let top = ui.cursor().min;
    let rect = Rect::from_min_size(pos2(top.x + width - bw, top.y), vec2(bw, 32.0));
    let response = ui
        .put(rect, Button::new(label).ghost().small())
        .on_hover_text(texts::ui_download_title());
    if response.clicked() {
        let at = diag::now_iso();
        let payload = export(app, &p, &at);
        let bytes = serde_json::to_vec_pretty(&payload).unwrap_or_default();
        crate::screens::settings::controls::save_file(
            ui.ctx(),
            texts::ui_save_title(),
            &diag::export_name(&at),
            bytes,
        );
    }
    ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
}

/// `UploadTip`: loss on the way out of a weak call points to the economy
/// mode on the video tab.
fn upload_tip(ui: &mut Ui, state: &CallState, data: &Diagnostics, width: f32, economy: bool) {
    let Some(connection) = state.connection.as_ref().filter(|_| measuring(state)) else {
        return;
    };
    let lvl = level(connection);
    let send_loss = data
        .latest()
        .map(|s| {
            s.flows
                .iter()
                .filter(|f| f.send)
                .filter_map(|f| f.loss)
                .fold(0.0, f64::max)
        })
        .unwrap_or(0.0);
    if economy || lvl == 0 || lvl > 2 || send_loss < LOSS_LIMITS[0] {
        return;
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    ui.add_space(16.0);
    let b = Block::wrapped(
        ui,
        texts::tip_text(),
        text::BODY,
        c.text,
        width - 26.0 - 140.0,
    );
    let top = ui.cursor().min;
    let rect = Rect::from_min_size(top, vec2(width, b.height().max(32.0) + 20.0));
    ui.painter().rect_filled(
        rect,
        corner(theme.radius.md),
        c.warning.gamma_multiply(0.12),
    );
    b.paint(
        ui.painter(),
        pos2(top.x + 14.0, rect.center().y - b.height() / 2.0),
    );
    let label = texts::tip_action();
    let bw = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 26.0;
    let br = Rect::from_min_size(
        pos2(rect.right() - 12.0 - bw, rect.center().y - 16.0),
        vec2(bw, 32.0),
    );
    if ui.put(br, Button::new(label).small()).clicked() {
        crate::screens::settings::open_media(
            ui.ctx(),
            crate::screens::settings::MediaTarget::Video,
        );
    }
    ui.allocate_rect(rect, Sense::hover());
}

/// The table of what is sent and received (`.connection-flows`).
fn flows_table(ui: &mut Ui, groups: &[FlowGroup], width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let top = ui.cursor().min;
    let painter = ui.painter().clone();
    let cols = [
        width * 0.40,
        width * 0.15,
        width * 0.17,
        width * 0.14,
        width * 0.14,
    ];
    let heads = [
        texts::flows_track(),
        texts::flows_codec(),
        texts::flows_bitrate(),
        texts::flows_loss(),
        texts::flows_jitter(),
    ];
    let head_h = 7.0 + 16.8 + 7.0;
    painter.rect_filled(
        Rect::from_min_size(top, vec2(width, head_h)),
        egui::CornerRadius {
            nw: theme.radius.md as u8,
            ne: theme.radius.md as u8,
            sw: 0,
            se: 0,
        },
        c.panel,
    );
    let mut x = top.x;
    for (i, h) in heads.iter().enumerate() {
        let b = Block::single(ui, h, text::META, c.subtle);
        let bx = if i >= 2 {
            x + cols[i] - 14.0 - b.width()
        } else {
            x + 14.0
        };
        b.paint(&painter, pos2(bx, top.y + 7.0));
        x += cols[i];
    }
    let mut y = top.y + head_h;
    for (row, g) in groups.iter().enumerate() {
        if row > 0 {
            crate::widgets::rule_h(&painter, c.border, top.x..=top.x + width, y);
            y += 1.0;
        }
        let count = if g.count < 2 {
            None
        } else if g.send && !g.audio {
            Some(texts::flows_layers(g.count as u64))
        } else {
            Some(format!("×{}", g.count))
        };
        let mut name = text::Rich::new(text::BODY)
            .push(if g.send { "↑ " } else { "↓ " }, text::BODY, c.accent_text)
            .push(g.name, text::BODY.weight(600.0), c.text);
        if let Some(cnt) = &count {
            name = name.push(&format!(" {cnt}"), text::META, c.subtle);
        }
        let name = name.layout(ui);
        let mut sub: Vec<String> = Vec::new();
        if !g.audio {
            if let (Some(w), Some(h)) = (g.width, g.height) {
                sub.push(format!("{w}×{h}"));
            }
            if let Some(fps) = g.fps {
                sub.push(format!("{} FPS", diag::number(fps, 1, false)));
            }
        }
        if let Some(l) = &g.limited_by {
            sub.push(texts::flows_limited_by(limit_label(l)));
        }
        let sub =
            (!sub.is_empty()).then(|| Block::single(ui, &sub.join(" · "), text::META, c.muted));
        let row_h = 10.0 + name.height() + sub.as_ref().map_or(0.0, |s| 3.0 + s.height()) + 10.0;
        name.paint(&painter, pos2(top.x + 14.0, y + 10.0));
        if let Some(s) = &sub {
            s.paint(
                &painter,
                pos2(top.x + 14.0 + 16.0, y + 10.0 + name.height() + 3.0),
            );
        }
        let cells = [
            g.codec.clone().unwrap_or_else(|| "–".into()),
            known(diag::format_bps(g.bitrate_bps)),
            known(diag::format_ratio(g.loss)),
            known(diag::format_ms(g.jitter_ms)),
        ];
        let mut x = top.x + cols[0];
        for (i, cell) in cells.iter().enumerate() {
            let color = if i == 2 {
                tone_color(&theme, g.loss.map(loss_tone))
            } else {
                c.text
            };
            let b = Block::single(ui, cell, text::BODY, color);
            let bx = if i >= 1 {
                x + cols[i + 1] - 14.0 - b.width()
            } else {
                x + 14.0
            };
            b.paint(&painter, pos2(bx, y + 10.0));
            x += cols[i + 1];
        }
        y += row_h;
    }
    let rect = Rect::from_min_max(top, pos2(top.x + width, y));
    painter.rect(
        rect,
        corner(theme.radius.md),
        Color32::TRANSPARENT,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    ui.allocate_rect(rect, Sense::hover());
}

/// `formatQualityLimit`.
fn limit_label(reason: &str) -> &'static str {
    match reason {
        "cpu" => texts::limit_cpu(),
        "bandwidth" => texts::limit_bandwidth(),
        "other" => texts::limit_other(),
        "none" => texts::limit_none(),
        _ => texts::value_unknown(),
    }
}

/// "Für die Fehlersuche" (`media-disclosure`): closed, a summary row; open,
/// the video facts, the connection, every flow, the history and events.
fn debug(ui: &mut Ui, state: &CallState, data: &Diagnostics, width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let ctx = ui.ctx().clone();
    let open: bool = ctx.data(|d| d.get_temp(disclosure_id())).unwrap_or(false);
    let top = ui.cursor().min;
    let summary_rect = Rect::from_min_size(top, vec2(width, 44.0));
    let response = ui.interact(
        summary_rect,
        disclosure_id().with("summary"),
        Sense::click(),
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, texts::debug_title()));
    if response.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        ctx.data_mut(|d| d.insert_temp(disclosure_id(), !open));
    }
    let painter = ui.painter().clone();
    let cy = summary_rect.center().y;
    // The chevron: two 2px strokes of a 6px box, turned.
    let cx = top.x + 1.0 + 14.0 + 4.0;
    let (a, b, d) = if open {
        (
            pos2(cx - 4.0, cy - 2.0),
            pos2(cx, cy + 2.0),
            pos2(cx + 4.0, cy - 2.0),
        )
    } else {
        (
            pos2(cx - 2.0, cy - 4.0),
            pos2(cx + 2.0, cy),
            pos2(cx - 2.0, cy + 4.0),
        )
    };
    painter.line(vec![a, b, d], Stroke::new(2.0, c.text));
    let title = Block::single(ui, texts::debug_title(), text::UI.weight(600.0), c.text);
    let tx = top.x + 1.0 + 14.0 + 8.0 + 12.0;
    common_paint_mid(&painter, &title, tx, cy);
    let small = Block::single(ui, texts::debug_subtitle(), text::META, c.muted);
    common_paint_mid(&painter, &small, tx + title.width() + 12.0, cy);
    ui.allocate_rect(summary_rect, Sense::hover());
    if open {
        ui.add_space(16.0);
        let inner_w = width - 28.0;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            ui.cursor().min + vec2(14.0, 0.0),
            vec2(inner_w, f32::INFINITY),
        )));
        child.spacing_mut().item_spacing.y = 0.0;
        debug_body(&mut child, state, data, inner_w);
        let h = child.min_rect().height();
        ui.allocate_exact_size(vec2(width, h + 6.0), Sense::hover());
    }
    let rect = Rect::from_min_max(top, pos2(top.x + width, ui.cursor().min.y));
    painter.rect(
        rect,
        corner(theme.radius.md),
        Color32::TRANSPARENT,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
}

fn common_paint_mid(painter: &egui::Painter, block: &Block, x: f32, cy: f32) {
    block.paint(painter, pos2(x, cy - block.height() / 2.0));
}

fn h4(ui: &mut Ui, s: &str, width: f32) {
    let theme = Theme::of(ui.ctx());
    let b = Block::single(ui, s, text::META.weight(600.0), theme.c.subtle);
    let (r, _) = ui.allocate_exact_size(vec2(width, b.height() + 6.0), Sense::hover());
    b.paint(ui.painter(), r.min);
}

fn lines(ui: &mut Ui, items: &[String], width: f32) {
    let theme = Theme::of(ui.ctx());
    for item in items {
        let b = Block::wrapped(ui, item, text::META, theme.c.text, width);
        let (r, _) = ui.allocate_exact_size(vec2(width, b.height() + 10.0), Sense::hover());
        b.paint(ui.painter(), r.min + vec2(0.0, 5.0));
        crate::widgets::rule_h(
            ui.painter(),
            theme.c.border,
            r.left()..=r.right(),
            r.bottom() - 1.0,
        );
    }
}

fn paragraph(ui: &mut Ui, s: &str, width: f32, color: Color32) {
    let b = Block::wrapped(ui, s, text::META, color, width);
    let (r, _) = ui.allocate_exact_size(vec2(width, b.height()), Sense::hover());
    b.paint(ui.painter(), r.min);
}

fn clock(iso: &str) -> String {
    // "2026-10-28T20:00:00.000Z" → "20:00:00" (UTC; the export keeps the date).
    iso.get(11..19).unwrap_or(iso).to_owned()
}

fn encoder_line(flow: &diag::Flow) -> Option<String> {
    let line = texts::line_encoder(flow.encoder.as_deref()?);
    Some(match flow.encoder_hardware {
        Some(true) => format!("{line} · {}", texts::line_hardware()),
        Some(false) => format!("{line} · {}", texts::line_software()),
        None => line,
    })
}

fn debug_body(ui: &mut Ui, state: &CallState, data: &Diagnostics, width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let choice = crate::screens::settings::prefs::get(ui.ctx()).video;
    if let Some(video) = &data.video {
        h4(ui, texts::debug_video(), width);
        let codecs = video.room_codecs.as_ref().map_or("–".to_owned(), |list| {
            list.iter()
                .map(|c| c.trim_start_matches("video/").to_owned())
                .collect::<Vec<_>>()
                .join(", ")
        });
        let rows: Vec<(&str, String, bool)> = vec![
            (texts::debug_room_codecs(), codecs, true),
            (
                texts::debug_av1_hardware(),
                yes_no(video.encoders.av1),
                false,
            ),
            (
                texts::debug_h264_hardware(),
                yes_no(video.encoders.h264),
                false,
            ),
            (
                texts::debug_vp9_layers(),
                yes_no(video.encoders.vp9_svc),
                false,
            ),
            (texts::debug_av1_receive(), yes_no(video.decodes_av1), false),
            (
                settings::media_trouble_software(),
                yes_no(choice.software),
                false,
            ),
            (
                settings::media_trouble_codec(),
                crate::screens::settings::media::codec_name(choice.preferred).into(),
                false,
            ),
            (
                texts::debug_desktop_app(),
                format!("v{}", env!("CARGO_PKG_VERSION")),
                false,
            ),
        ];
        facts(ui, &rows, width, text::META, 6.0);
        ui.add_space(20.0);
    }
    h4(ui, texts::debug_connections(), width);
    let mut rows: Vec<(&str, String, bool)> = Vec::new();
    if let Some(sample) = data.latest() {
        let t = &sample.transport;
        let path = match t.relay {
            Some(false) => texts::transport_direct(),
            Some(true) => "TURN",
            None => "–",
        };
        rows.push((
            texts::source_voice(),
            {
                let line = texts::transport_line(
                    path,
                    &known(diag::format_ms(t.rtt_ms)),
                    &known(diag::format_bps(t.available_out_bps)),
                    &known(diag::format_bps(t.available_in_bps)),
                );
                if measuring(state) {
                    line
                } else {
                    format!("{line} · {}", texts::flows_last_measurement())
                }
            },
            true,
        ));
    }
    rows.push((
        texts::debug_audio_graph(),
        texts::debug_no_graph().into(),
        true,
    ));
    facts(ui, &rows, width, text::META, 6.0);
    ui.add_space(20.0);

    h4(ui, texts::debug_tracks(), width);
    let flows = data.latest().map(|s| s.flows.clone()).unwrap_or_default();
    if flows.is_empty() {
        paragraph(ui, texts::debug_no_rtp(), width, c.text);
    } else {
        let items: Vec<String> = flows
            .iter()
            .map(|f| {
                let name = match f.source {
                    "voice" => texts::source_voice(),
                    "camera" => texts::source_camera(),
                    "screen" => texts::source_screen(),
                    "screen-audio" => texts::source_screen_audio(),
                    _ => texts::source_video(),
                };
                let name = if f.audio {
                    name.to_owned()
                } else {
                    texts::line_video(name)
                };
                let direction = if f.send {
                    texts::line_send()
                } else {
                    texts::line_receive()
                };
                let mut sent = vec![
                    texts::line_codec(f.codec.as_deref().unwrap_or(texts::value_unknown())),
                    texts::line_bitrate(&diag::format_bps(f.bitrate_bps)),
                ];
                if f.send {
                    sent.push(texts::line_no_cap().to_owned());
                }
                let loss = diag::format_ratio(f.loss);
                let loss = match f.packets_lost {
                    Some(n) => texts::line_loss_packets(&loss, &n.to_string()),
                    None => texts::line_loss(&loss),
                };
                let mut line = format!(
                    "{name} · {direction}\n{}\n{loss} · {} · {}",
                    sent.join(" · "),
                    texts::line_jitter(&diag::format_ms(f.jitter_ms)),
                    texts::line_rtt(&diag::format_ms(f.rtt_ms)),
                );
                if !f.audio {
                    line.push_str(&format!(
                        "\n{} · {} · {}",
                        match (f.width, f.height) {
                            (Some(w), Some(h)) => format!("{w}×{h}"),
                            _ => texts::line_resolution_unknown().into(),
                        },
                        f.fps.map_or(texts::line_fps_unknown().into(), |v| {
                            format!("{} FPS", diag::number(v, 1, false))
                        }),
                        texts::line_quality_limit(
                            f.limited_by
                                .as_deref()
                                .map_or(texts::limit_none(), limit_label)
                        ),
                    ));
                }
                if let Some(encoder) = encoder_line(f) {
                    line.push('\n');
                    line.push_str(&encoder);
                }
                line
            })
            .collect();
        lines(ui, &items, width);
    }
    ui.add_space(6.0);
    paragraph(ui, texts::debug_hint(), width, c.muted);
    ui.add_space(20.0);

    h4(ui, texts::debug_history(), width);
    if data.phases.is_empty() {
        paragraph(ui, texts::debug_no_history(), width, c.text);
    } else {
        let items: Vec<String> = data
            .phases
            .iter()
            .map(|(at, phase)| {
                let label = match *phase {
                    "voice-only" => texts::phase_voice_only(),
                    "stream-on" => texts::phase_stream_on(),
                    "stream-off" => texts::phase_stream_off(),
                    _ => texts::phase_watch(),
                };
                format!("{}   {label}", clock(at))
            })
            .collect();
        lines(ui, &items, width);
    }
    ui.add_space(20.0);
    h4(ui, texts::debug_events(), width);
    if data.events.is_empty() {
        paragraph(ui, texts::debug_no_events(), width, c.text);
    } else {
        let items: Vec<String> = data
            .events
            .iter()
            .rev()
            .take(8)
            .rev()
            .map(|e| {
                let kind = match e.kind {
                    "stream-start" => texts::event_stream_start(),
                    "stream-stop" => texts::event_stream_stop(),
                    "device-change" => texts::event_device_change(),
                    "recovery" => texts::event_recovery(),
                    other => other,
                };
                format!(
                    "{}   {kind} · {} · {}",
                    clock(&e.at),
                    texts::source_voice(),
                    e.detail
                )
            })
            .collect();
        lines(ui, &items, width);
    }
}

/// Input sensitivity as set, and whether it lets the microphone through
/// (web `gateText`).
fn gate_text(
    in_call: bool,
    p: &crate::screens::settings::prefs::Prefs,
    push_to_talk: bool,
    report: Option<gelabber_call::GateLevels>,
) -> String {
    use gelabber_call::logic::GateMode;
    if !in_call {
        return "–".into();
    }
    let mode = GateMode::for_settings(
        gelabber_call::ProcessingMode::parse(&p.processing_mode),
        push_to_talk,
        p.gate_auto,
    );
    let setting = match mode {
        GateMode::Off => return texts::mic_gate_off().into(),
        GateMode::Auto => texts::mic_gate_auto().to_owned(),
        GateMode::Manual => texts::mic_gate_manual(p.gate_threshold_db.round() as i64),
    };
    match report {
        Some(r) => format!(
            "{setting}, {}",
            if r.open {
                texts::mic_gate_open()
            } else {
                texts::mic_gate_closed()
            }
        ),
        None => setting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value that wraps beside a long label gets the height it is
    /// painted with, so the next block does not overlap it (GEL-28: the
    /// "Starker Filter (DeepFilterNet3)" row ran into "Für die Fehlersuche").
    #[test]
    fn a_wrapping_fact_gets_its_whole_height() {
        let label = "Starker Filter (DeepFilterNet3)";
        let value = "0,5 ms je 10-ms-Block (Mittel der letzten Sekunde)";
        let (pad, width) = (9.0, 575.0);
        let measured = std::cell::Cell::new((0.0_f32, 0.0_f32));
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 600.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                let c = Theme::of(ui.ctx()).c;
                let top = ui.cursor().min.y;
                let rows = [
                    (
                        "Eingabeempfindlichkeit",
                        "automatisch, zu".to_string(),
                        false,
                    ),
                    (label, value.to_string(), false),
                ];
                facts(ui, &rows, width, text::BODY, pad);
                let col_w = (width - 28.0) / 2.0;
                let label_w = Block::single(ui, label, text::BODY, c.subtle).width();
                let painted = Block::wrapped(
                    ui,
                    value,
                    text::BODY.weight(500.0),
                    c.text,
                    value_width(col_w, label_w),
                )
                .height();
                measured.set((ui.cursor().min.y - top, painted));
            });
        harness.run_steps(2);
        let (used, painted) = measured.get();
        assert!(
            painted > text::BODY.line_px() * 1.5,
            "the value wraps in this layout ({painted})"
        );
        assert!(
            used >= 2.0 * pad + painted,
            "row height {used} < painted value {painted} plus padding"
        );
    }

    /// The ping history is an image with its range in words, as the web
    /// client's `role="img"` (GEL-93), also before anything was measured.
    #[test]
    fn the_ping_history_has_a_label() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let draw = |pings: Vec<Option<f64>>, compact: bool| {
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(800.0, 400.0))
                .build_ui(move |ui| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                    status(ui, None, true, &pings, compact, 560.0);
                });
            harness.run_steps(2);
            harness
        };
        let mut pings = vec![None; 45];
        pings[40] = Some(38.2);
        pings[44] = Some(51.6);
        let h = draw(pings.clone(), false);
        let trace = h.get_by_label("Ping over the last 90 seconds: 38 to 52 milliseconds");
        assert_eq!(trace.accesskit_node().role(), egui::Role::Image);
        let h = draw(pings[15..].to_vec(), true);
        let trace = h.get_by_label("Ping over the last 60 seconds: 38 to 52 milliseconds");
        assert_eq!(trace.accesskit_node().role(), egui::Role::Image);
        let h = draw(vec![None; 45], false);
        let trace = h.get_by_label("Ping over the last 90 seconds: nothing measured yet");
        assert_eq!(trace.accesskit_node().role(), egui::Role::Image);
    }

    #[test]
    fn quality_words() {
        let good = Connection {
            rtt_ms: Some(38.0),
            loss: Some(0.0),
            relay: Some(false),
            ..Connection::default()
        };
        assert_eq!(level(&good), 4);
        assert_eq!(
            summary(&good).as_deref(),
            Some("Verbindung: gut · 38 ms · 0 % Verlust")
        );
        assert_eq!(
            detail(&good).as_deref(),
            Some("Direkt verbunden, kaum Verlust.")
        );
        let weak = Connection {
            rtt_ms: Some(14.0),
            loss: Some(0.06),
            relay: Some(false),
            ..Connection::default()
        };
        assert_eq!(quality_label(level(&weak)), "schwach");
        assert_eq!(
            detail(&weak).as_deref(),
            Some("Direkt verbunden, hoher Verlust (6 %).")
        );
        assert_eq!(summary(&Connection::default()), None);
        assert_eq!(ping_tone(320.0), Tone::Weak);
        assert_eq!(loss_tone(0.12), Tone::Bad);
    }

    #[test]
    fn a_sent_video_names_its_encoder() {
        let flow = |encoder: Option<&str>, encoder_hardware| diag::Flow {
            encoder: encoder.map(str::to_owned),
            encoder_hardware,
            ..Default::default()
        };
        assert_eq!(encoder_line(&flow(None, None)), None);
        for (hardware, line) in [
            (Some(false), "Encoder: x264enc · Software"),
            (Some(true), "Encoder: x264enc · Hardware"),
            (None, "Encoder: x264enc"),
        ] {
            let shown = encoder_line(&flow(Some("x264enc"), hardware));
            assert_eq!(shown.as_deref(), Some(line));
        }
    }

    #[test]
    fn processing_follows_the_call() {
        let mut state = CallState::default();
        assert_eq!(
            processing_message(&state, "enhanced", ""),
            "Mikrofon inaktiv"
        );
        state.channel = Some(uuid::Uuid::nil());
        state.mic_input = Some("usb".into());
        assert_eq!(
            processing_message(&state, "enhanced", "usb"),
            "Desktop-App: RNNoise im nativen Kern"
        );
        // The chosen microphone did not open: the call runs on the system's.
        state.mic_input = Some(String::new());
        assert_eq!(
            processing_message(&state, "browser", "usb"),
            "Desktop-App: WebRTC-Rauschfilter im nativen Kern; Standardmikrofon"
        );
        assert_eq!(
            processing_message(&state, "enhanced", ""),
            "Desktop-App: RNNoise im nativen Kern"
        );
        state.mic = MicStatus::Unavailable;
        assert_eq!(
            processing_message(&state, "enhanced", "usb"),
            "Mikrofon konnte nicht aktiviert werden; du hörst weiter zu"
        );
    }

    /// GEL-28: "strong" says whether DeepFilterNet3 runs or RNNoise stands
    /// in for it, and why.
    #[test]
    fn the_strong_filter_says_what_runs() {
        use gelabber_call::NoiseFilterLevels;
        use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
        let mut state = CallState {
            channel: Some(uuid::Uuid::nil()),
            mic_input: Some(String::new()),
            ..CallState::default()
        };
        let mut said = |used, strong| {
            state.noise_filter = Some(NoiseFilterLevels {
                used,
                strong,
                ms_per_block: 0.7,
                max_ms: 1.2,
            });
            processing_message(&state, "strong", "")
        };
        assert_eq!(
            said(NoiseFilterUsed::Strong, StrongFilterState::Active),
            "Desktop-App: DeepFilterNet3 im nativen Kern"
        );
        assert_eq!(
            said(NoiseFilterUsed::Standard, StrongFilterState::Loading),
            "Desktop-App: DeepFilterNet3 lädt, bis dahin RNNoise"
        );
        assert_eq!(
            said(NoiseFilterUsed::Standard, StrongFilterState::Failed),
            "Desktop-App: DeepFilterNet3 nicht verfügbar, RNNoise als Ersatz"
        );
        assert_eq!(
            said(NoiseFilterUsed::Standard, StrongFilterState::Unavailable),
            "Desktop-App: DeepFilterNet3 nicht verfügbar, RNNoise als Ersatz"
        );
        assert_eq!(
            said(NoiseFilterUsed::Standard, StrongFilterState::Slow),
            "Desktop-App: DeepFilterNet3 zu langsam für dieses Gerät, RNNoise als Ersatz"
        );
        // Not measured yet (muted): what was chosen.
        assert_eq!(
            processing_text("strong", None, Some(""), ""),
            "Desktop-App: DeepFilterNet3 im nativen Kern"
        );
        let standard = Some(NoiseFilterLevels {
            used: NoiseFilterUsed::Standard,
            strong: StrongFilterState::Slow,
            ms_per_block: 6.0,
            max_ms: 7.0,
        });
        assert_eq!(effective_mode("strong", standard), "enhanced");
        assert_eq!(effective_mode("strong", None), "strong");
        assert_eq!(effective_mode("browser", standard), "browser");
        // As on the web: the buffer is Standard's, DFN3's 10 ms are its own.
        assert_eq!(filter_buffer_ms("strong", None), 10);
        assert_eq!(filter_buffer_ms("enhanced", None), 10);
        assert_eq!(filter_buffer_ms("original", None), 0);
    }

    /// A microphone that does not run at 48 kHz (a 44.1 kHz Windows mix
    /// format) gets neither filter: Standard and Strong say so instead of
    /// naming a filter that does not run.
    #[test]
    fn without_48_khz_no_filter_runs_and_the_diagnostics_say_so() {
        use gelabber_call::NoiseFilterLevels;
        use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
        let none = |strong| {
            Some(NoiseFilterLevels {
                used: NoiseFilterUsed::Off,
                strong,
                ms_per_block: 0.0,
                max_ms: 0.0,
            })
        };
        let words = "Desktop-App: kein Rauschfilter, das Mikrofon läuft nicht mit 48 kHz";
        assert_eq!(
            processing_text("strong", none(StrongFilterState::Active), Some(""), ""),
            words
        );
        assert_eq!(
            processing_text("enhanced", none(StrongFilterState::Off), Some(""), ""),
            words
        );
        assert_eq!(
            effective_mode("strong", none(StrongFilterState::Active)),
            "none"
        );
        assert_eq!(
            effective_mode("enhanced", none(StrongFilterState::Off)),
            "none"
        );
        assert_eq!(
            filter_buffer_ms("strong", none(StrongFilterState::Active)),
            0
        );
        assert_eq!(
            filter_buffer_ms("enhanced", none(StrongFilterState::Off)),
            0
        );
        assert_eq!(
            strong_text(none(StrongFilterState::Active).unwrap()),
            "aus: Mikrofon nicht mit 48 kHz"
        );
        // The other modes report no filter of Gelabber's own anyway.
        assert_eq!(
            effective_mode("browser", none(StrongFilterState::Off)),
            "browser"
        );
        assert_eq!(
            processing_text("browser", none(StrongFilterState::Off), Some(""), ""),
            "Desktop-App: WebRTC-Rauschfilter im nativen Kern"
        );
    }

    /// GEL-233: outside the diagnostics a call says in plain words what
    /// runs instead of the chosen filter, why, and whether trying again can
    /// help; nothing while the chosen one runs or Strong still loads.
    #[test]
    fn a_filter_that_does_not_run_as_chosen_says_why_and_what_to_do() {
        use gelabber_call::NoiseFilterLevels;
        use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
        let mut state = CallState {
            channel: Some(uuid::Uuid::nil()),
            mic: MicStatus::Live,
            ..CallState::default()
        };
        let mut mismatch = |chosen: &str, used, strong| {
            state.noise_filter = Some(NoiseFilterLevels {
                used,
                strong,
                ms_per_block: 6.0,
                max_ms: 7.0,
            });
            filter_mismatch(chosen, &state)
        };
        let standard = |why| Some(FilterMismatch::StandardForStrong(why));
        let (rnnoise, dfn3) = (NoiseFilterUsed::Standard, NoiseFilterUsed::Strong);
        assert_eq!(
            mismatch("strong", rnnoise, StrongFilterState::Failed),
            standard(StrongFallback::Failed)
        );
        assert_eq!(
            mismatch("strong", rnnoise, StrongFilterState::Slow),
            standard(StrongFallback::Slow)
        );
        assert_eq!(
            mismatch("strong", rnnoise, StrongFilterState::Unavailable),
            standard(StrongFallback::Unavailable)
        );
        let off = NoiseFilterUsed::Off;
        assert_eq!(
            mismatch("strong", off, StrongFilterState::Active),
            Some(FilterMismatch::NoFilter)
        );
        assert_eq!(
            mismatch("enhanced", off, StrongFilterState::Off),
            Some(FilterMismatch::NoFilter)
        );
        // As chosen, on its way, or a mode without Gelabber's own filter.
        assert_eq!(mismatch("strong", dfn3, StrongFilterState::Active), None);
        assert_eq!(
            mismatch("strong", rnnoise, StrongFilterState::Loading),
            None
        );
        assert_eq!(mismatch("enhanced", rnnoise, StrongFilterState::Off), None);
        assert_eq!(mismatch("browser", off, StrongFilterState::Off), None);
        assert_eq!(mismatch("original", off, StrongFilterState::Off), None);
        // No live microphone, no capture to speak of.
        state.mic = MicStatus::Unavailable;
        state.noise_filter = Some(NoiseFilterLevels {
            used: off,
            strong: StrongFilterState::Off,
            ms_per_block: 0.0,
            max_ms: 0.0,
        });
        assert_eq!(filter_mismatch("enhanced", &state), None);

        // Trying again helps where it failed or was too slow.
        assert!(FilterMismatch::StandardForStrong(StrongFallback::Failed).retry());
        assert!(FilterMismatch::StandardForStrong(StrongFallback::Slow).retry());
        assert!(!FilterMismatch::StandardForStrong(StrongFallback::Unavailable).retry());
        assert!(!FilterMismatch::NoFilter.retry());

        // The words: what runs, then why and what to do.
        assert_eq!(
            FilterMismatch::StandardForStrong(StrongFallback::Slow).text("strong"),
            "Statt „Stark“ läuft „Standard“. Dieses Gerät ist dafür zu langsam. Schließe andere Programme und versuche es erneut."
        );
        assert_eq!(
            FilterMismatch::StandardForStrong(StrongFallback::Failed).text("strong"),
            "Statt „Stark“ läuft „Standard“. Der Filter ist ausgefallen. Versuche es erneut."
        );
        assert_eq!(
            FilterMismatch::StandardForStrong(StrongFallback::Unavailable).text("strong"),
            "Statt „Stark“ läuft „Standard“. Diese Version der App enthält ihn nicht. Installiere die aktuelle Version."
        );
        assert_eq!(
            FilterMismatch::NoFilter.text("enhanced"),
            "„Standard“ läuft nicht: Es ist gar kein Rauschfilter an. Das Mikrofon läuft nicht mit 48 kHz. Wähle ein anderes Mikrofon oder stelle es in den Toneinstellungen des Systems auf 48 kHz."
        );
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            FilterMismatch::StandardForStrong(StrongFallback::Failed).text("strong"),
            "“Standard” is running instead of “Strong”. The filter stopped working. Try again."
        );
        assert_eq!(
            FilterMismatch::NoFilter.text("strong"),
            "“Strong” isn’t running: no noise filter is on. The microphone doesn’t run at 48 kHz. Choose another microphone or set it to 48 kHz in your system’s sound settings."
        );
    }

    /// The web's "Starker Filter (DeepFilterNet3)" row: the time per block,
    /// or why Standard runs instead.
    #[test]
    fn the_strong_filter_row_shows_its_time_or_why_it_is_off() {
        use gelabber_call::NoiseFilterLevels;
        use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
        let row = |used, strong, ms_per_block| {
            strong_text(NoiseFilterLevels {
                used,
                strong,
                ms_per_block,
                max_ms: 1.86,
            })
        };
        assert_eq!(
            row(NoiseFilterUsed::Strong, StrongFilterState::Active, 0.734),
            "0,7 ms je 10-ms-Block, langsamster 1,9 ms (Mittel der letzten Sekunde)"
        );
        assert_eq!(
            row(NoiseFilterUsed::Strong, StrongFilterState::Active, 0.0),
            "läuft; erste Messung nach einer Sekunde"
        );
        assert_eq!(
            row(NoiseFilterUsed::Standard, StrongFilterState::Loading, 0.0),
            "lädt"
        );
        assert_eq!(
            row(NoiseFilterUsed::Standard, StrongFilterState::Slow, 6.04),
            "aus: Gerät zu langsam, zuletzt 6,0 ms je 10-ms-Block"
        );
        assert_eq!(
            row(NoiseFilterUsed::Standard, StrongFilterState::Failed, 0.0),
            "aus: Filter ausgefallen"
        );
        assert_eq!(
            row(
                NoiseFilterUsed::Standard,
                StrongFilterState::Unavailable,
                0.0
            ),
            "aus: nicht geladen"
        );
    }
}
