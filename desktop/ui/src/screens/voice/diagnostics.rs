//! The "Diagnose" page: how microphone, connection and speaker do in the
//! running call, the figures behind it and their JSON export; and what the
//! call bar says about the connection and the noise filter.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_call::diagnostics::{self as diag, Diagnostics, FlowGroup};
use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
use gelabber_call::{CallState, CallStatus, Connection, MicStatus, NoiseFilterLevels, logic};
use gelabber_i18n::{diagnostics as texts, settings};

use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::prefs::Prefs;
use crate::screens::shell::common;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, corner, mix, space};
use crate::widgets::Button;

/// `CALL_QUALITY_LIMITS`.
const RTT_LIMITS: [f64; 3] = [150.0, 300.0, 500.0];
const LOSS_LIMITS: [f64; 3] = [0.02, 0.05, 0.1];
/// `callQuality`'s level of a measurement; 0 before anything was measured.
pub fn level(connection: &Connection) -> u8 {
    logic::quality_level(connection.rtt_ms, connection.loss)
}

/// A loss ratio as whole percent: "6 %" / "6%".
pub fn percent(ratio: f64) -> String {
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

/// From this width on the facts stand in two columns.
const TWO_COLUMNS: f32 = 480.0;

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
        let wide = &(*wide || width < TWO_COLUMNS);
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

fn disclosure_id() -> egui::Id {
    egui::Id::unique("gelabber-voice-diagnostics-debug")
}

/// What "Diagnose herunterladen" saves, and what goes along with feedback.
pub fn export(app: &AppCtx, p: &Prefs, at: &str) -> serde_json::Value {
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

/// The "Diagnose" page over `width`: how microphone, connection and speaker
/// do in this call, and the figures behind "Technische Angaben". Without a
/// call there is nothing to measure.
pub fn tab(ui: &mut Ui, app: &mut AppCtx, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    let state = app.call.state();
    ui.spacing_mut().item_spacing.y = 0.0;
    if state.channel.is_none() {
        read_line(ui, texts::flows_idle(), width, c.muted);
        ui.add_space(space::S3);
        save_button(ui, app);
        return;
    }
    let data = app.call.diagnostics();
    let p = crate::screens::settings::prefs::get(ui.ctx());
    for (i, (icon, label, said, good)) in results(&state, &p).into_iter().enumerate() {
        if i > 0 {
            let top = ui.cursor().min;
            crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
        }
        result_row(ui, icon, label, &said, good, width);
    }
    upload_tip(ui, &state, &data, width, p.economy_mode);
    ui.add_space(space::S3);
    technical(ui, app, &state, &data, &p, width);
}

type Outcome = (Icon, &'static str, String, bool);

/// Microphone, connection and speaker: what is wrong with each, or that
/// nothing is.
fn results(state: &CallState, p: &Prefs) -> [Outcome; 3] {
    use super::connection::Verdict;
    use gelabber_i18n::voice;
    let microphone = match state.mic {
        MicStatus::Denied => (voice::mic_blocked_system(), false),
        MicStatus::Unavailable => (voice::mic_not_found(), false),
        _ if state.muted || state.deafened => (voice::controls_muted(), true),
        _ if state.mic_silent => (voice::controls_mic_silent(), false),
        _ => (texts::result_works(), true),
    };
    let verdict = Verdict::of(state);
    let connection = match verdict {
        Verdict::Good => texts::result_good(),
        _ => verdict.text(),
    };
    let outputs = &state.devices.outputs;
    let speaker = super::quick::device_options(outputs)
        .into_iter()
        .find(|(id, _)| *id == p.audio_output_id);
    let speaker = if state.deafened {
        (voice::controls_deafened().to_owned(), true)
    } else if let Some((_, name)) = speaker.filter(|_| !outputs.is_empty()) {
        (name, true)
    } else {
        (texts::result_no_speaker().to_owned(), false)
    };
    [
        (
            Icon::Mic,
            texts::mic_title(),
            microphone.0.to_owned(),
            microphone.1,
        ),
        (
            Icon::Signal,
            texts::result_connection(),
            connection.to_owned(),
            !verdict.bad(),
        ),
        (
            Icon::Speaker,
            gelabber_i18n::voice_settings::output_speaker(),
            speaker.0,
            speaker.1,
        ),
    ]
}

/// What it is about, and how that does: amber with its mark where
/// something is wrong.
fn result_row(ui: &mut Ui, icon: Icon, label: &str, said: &str, good: bool, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    let name = Block::single(ui, label, text::UI.weight(600.0), c.text);
    let start = icons::MD + space::S3;
    let ink = if good { c.muted } else { c.text };
    let mark = if good { 0.0 } else { icons::SM + space::S2 };
    let beside = width - start - name.width() - space::S4 - mark;
    // Under the name where the words have no room beside it.
    let one = Block::single(ui, said, text::UI, ink);
    let stacked = one.width() > beside;
    let words = if stacked {
        Block::wrapped(ui, said, text::UI, ink, width - start - mark)
    } else {
        one
    };
    let under = if stacked {
        words.height() + space::S1
    } else {
        0.0
    };
    let height = (name.height() + under + 2.0 * space::S3).max(control::LG);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let said = format!("{label}: {said}");
    crate::widgets::announce(&response, egui::Role::Label, &said);
    let top = rect.center().y - (name.height() + under) / 2.0;
    let mid = top + name.height() / 2.0;
    let painter = ui.painter();
    let at = pos2(rect.left(), mid - icons::MD / 2.0);
    icons::paint(painter, icon, at, icons::MD, c.muted);
    name.paint(painter, pos2(rect.left() + start, top));
    let at = if stacked {
        let y = top + name.height() + space::S1;
        pos2(rect.left() + start + mark, y)
    } else {
        let x = rect.right() - words.width();
        pos2(x, mid - words.height() / 2.0)
    };
    if !good {
        let line = text::UI.line_px();
        let mark = pos2(at.x - mark, at.y + (line - icons::SM) / 2.0);
        icons::paint(painter, Icon::Warning, mark, icons::SM, c.warning);
    }
    words.paint(painter, at);
}

/// "Technische Angaben": closed one row; open what is sent and received,
/// the microphone and the raw figures, to copy or to save.
fn technical(
    ui: &mut Ui,
    app: &mut AppCtx,
    state: &CallState,
    data: &Diagnostics,
    p: &Prefs,
    width: f32,
) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let id = disclosure_id();
    let mut open: bool = ctx.data(|d| d.get_temp(id)).unwrap_or(false);
    let label = gelabber_i18n::voice::stats_label();
    let (row, _) = ui.allocate_exact_size(vec2(width, control::MD), Sense::hover());
    let response = common::click(ui, row, id.with("summary"));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    ctx.accesskit_node_builder(response.id, |node| node.set_expanded(open));
    if response.clicked() {
        open = !open;
        ctx.data_mut(|d| d.insert_temp(id, open));
    }
    let ink = if response.hovered() { c.text } else { c.muted };
    let at = pos2(row.left(), row.center().y - icons::MD / 2.0);
    let turns = if open { 0 } else { 3 };
    icons::paint_turned(ui.painter(), Icon::Chevron, at, icons::MD, ink, turns);
    let title = Block::single(ui, label, text::UI.weight(600.0), ink);
    common_paint_mid(
        ui.painter(),
        &title,
        row.left() + icons::MD + space::S3,
        row.center().y,
    );
    common::focus_visible(ui, &response, row, theme.radius.sm);
    if !open {
        return;
    }
    ui.add_space(space::S2);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S2;
        let copy = Button::new(gelabber_i18n::common::copy()).small();
        if ui.add(copy).clicked() {
            let figures = export(app, p, &diag::now_iso());
            let figures = serde_json::to_string_pretty(&figures).unwrap_or_default();
            ui.ctx().copy_text(figures);
            app.toasts.notify(gelabber_i18n::common::copied());
        }
        save_button(ui, app);
    });
    ui.add_space(space::S5);

    let measuring = measuring(state);
    let groups = data
        .latest()
        .map(|s| diag::flow_groups(&s.flows))
        .unwrap_or_default();
    let old = (!groups.is_empty() && !measuring).then_some(texts::flows_last_measurement());
    block_head(ui, texts::flows_title(), old, width);
    if groups.is_empty() {
        read_line(ui, texts::flows_waiting(), width, c.muted);
    } else {
        flows_table(ui, &groups, width);
    }
    ui.add_space(space::S2);
    read_line(ui, &limits(p), width, c.subtle);
    ui.add_space(space::S5);

    block_head(ui, texts::mic_title(), None, width);
    facts(ui, &microphone_facts(state, p), width, text::BODY, 9.0);
    ui.add_space(space::S5);
    debug_body(ui, state, data, width);
}

/// Words that a screen reader reads too.
fn read_line(ui: &mut Ui, words: &str, width: f32, ink: Color32) {
    let block = Block::wrapped(ui, words, text::UI, ink, width);
    let size = vec2(width, block.height());
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, words);
    block.paint(ui.painter(), rect.min);
}

/// "Diagnose herunterladen".
fn save_button(ui: &mut Ui, app: &AppCtx) {
    let button = Button::new(texts::ui_download()).ghost().small();
    if ui
        .add(button)
        .on_hover_text(texts::ui_download_title())
        .clicked()
    {
        let at = diag::now_iso();
        let p = crate::screens::settings::prefs::get(ui.ctx());
        let bytes = serde_json::to_vec_pretty(&export(app, &p, &at)).unwrap_or_default();
        let name = diag::export_name(&at);
        crate::platform::files::save(ui.ctx(), texts::ui_save_title(), &name, bytes);
    }
}

/// The limits this device sets to what it sends.
fn limits(p: &Prefs) -> String {
    let voice = p
        .economy_mode
        .then(|| texts::flows_limit_voice(&diag::format_bps(Some(64_000.0))));
    let video = (p.video_upload_limit > 0.0 || p.economy_mode).then(|| {
        let budget = if p.video_upload_limit > 0.0 {
            p.video_upload_limit
        } else {
            logic::VIDEO_SEND_BUDGET as f64
        };
        texts::flows_limit_video(&diag::format_bps(Some(budget)))
    });
    let limits: Vec<String> = [voice, video].into_iter().flatten().collect();
    let note = if limits.is_empty() {
        texts::flows_no_limit().to_owned()
    } else {
        texts::flows_limits(limits.len() as u64, &limits.join(", "))
    };
    let fps = texts::flows_max_fps(&logic::VIDEO_MAX_FPS.to_string());
    format!("{note} {fps}")
}

fn microphone_facts(state: &CallState, p: &Prefs) -> Vec<(&'static str, String, bool)> {
    let live = state.mic == MicStatus::Live;
    let mode = p.processing_mode.as_str();
    let format = if live {
        let channels = if mode == "original" {
            texts::mic_stereo()
        } else {
            texts::mic_mono()
        };
        format!("{}, {channels}", texts::mic_kilo_hertz("48"))
    } else {
        "–".into()
    };
    let buffer = if live {
        format!("{} ms", filter_buffer_ms(mode, state.noise_filter))
    } else {
        "–".into()
    };
    let ptt = state.rights.push_to_talk(p.voice_input == "ptt");
    let gain = (p.input_gain * 100.0).round() as i64;
    let filter = processing_message(state, mode, &p.audio_input_id);
    let set = |on: bool| on_off(live.then_some(on));
    let mut rows = vec![
        (texts::mic_processing(), filter, true),
        (texts::mic_format(), format, false),
        (texts::mic_echo(), set(p.echo_cancellation), false),
        (
            texts::mic_noise_webrtc(),
            set(mode == "browser" && p.noise_suppression),
            false,
        ),
        (
            texts::mic_auto_gain_webrtc(),
            set(mode != "original" && p.auto_gain_control),
            false,
        ),
        (texts::mic_gain(), texts::percent(&gain.to_string()), false),
        (texts::mic_buffer(), buffer, false),
        (
            texts::mic_gate(),
            gate_text(live, p, ptt, state.input_gate),
            false,
        ),
    ];
    // DeepFilterNet3's time on this machine, or why it is off.
    if let Some(f) = state.noise_filter.filter(|_| live && mode == "strong") {
        rows.push((texts::mic_strong(), strong_text(f), true));
    }
    rows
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
        corner(theme.radius.sm),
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

/// From this width the table has a column for each figure; under it the count,
/// the codec and the jitter stand in the line under the name.
const ALL_FLOW_COLUMNS: f32 = 480.0;

/// The table of what is sent and received (`.connection-flows`).
fn flows_table(ui: &mut Ui, groups: &[FlowGroup], width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let top = ui.cursor().min;
    let painter = ui.painter().clone();
    let all = width >= ALL_FLOW_COLUMNS;
    let shares = if all {
        [0.40, 0.15, 0.17, 0.14, 0.14]
    } else {
        [0.50, 0.0, 0.28, 0.22, 0.0]
    };
    let cols = shares.map(|share| width * share);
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
            nw: theme.radius.sm as u8,
            ne: theme.radius.sm as u8,
            sw: 0,
            se: 0,
        },
        c.panel,
    );
    let mut x = top.x;
    for (i, h) in heads.iter().enumerate() {
        if cols[i] == 0.0 {
            continue;
        }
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
        if all && let Some(cnt) = &count {
            name = name.push(&format!(" {cnt}"), text::META, c.subtle);
        }
        let name = name.layout(ui);
        let mut sub: Vec<String> = Vec::new();
        if !all {
            sub.extend(count);
            sub.extend(g.codec.clone());
        }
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
        if !all && let Some(jitter) = g.jitter_ms {
            sub.push(texts::line_jitter(&diag::format_ms(Some(jitter))));
        }
        let room = width - 14.0 - 16.0 - 14.0;
        let sub = (!sub.is_empty())
            .then(|| Block::wrapped(ui, &sub.join(", "), text::META, c.muted, room));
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
            if cols[i + 1] == 0.0 {
                continue;
            }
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
        corner(theme.radius.sm),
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
    p: &Prefs,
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

    #[test]
    fn a_connection_has_a_level() {
        let good = Connection {
            rtt_ms: Some(38.0),
            loss: Some(0.0),
            relay: Some(false),
            ..Connection::default()
        };
        assert_eq!(level(&good), 4);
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
        assert_eq!(processing_message(&state, "enhanced", "usb"), "Standard");
        // The chosen microphone did not open: the call runs on the system's.
        state.mic_input = Some(String::new());
        assert_eq!(
            processing_message(&state, "browser", "usb"),
            "WebRTC-Filter; Standardmikrofon"
        );
        assert_eq!(processing_message(&state, "enhanced", ""), "Standard");
        state.mic = MicStatus::Unavailable;
        assert_eq!(
            processing_message(&state, "enhanced", "usb"),
            "Mikrofon geht nicht, du hörst nur zu."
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
            "Stark"
        );
        assert_eq!(
            said(NoiseFilterUsed::Standard, StrongFilterState::Loading),
            "Stark lädt, bis dahin Standard"
        );
        assert_eq!(
            said(NoiseFilterUsed::Standard, StrongFilterState::Failed),
            "Stark nicht verfügbar, Standard läuft"
        );
        assert_eq!(
            said(NoiseFilterUsed::Standard, StrongFilterState::Unavailable),
            "Stark nicht verfügbar, Standard läuft"
        );
        assert_eq!(
            said(NoiseFilterUsed::Standard, StrongFilterState::Slow),
            "Stark zu langsam, Standard läuft"
        );
        // Not measured yet (muted): what was chosen.
        assert_eq!(processing_text("strong", None, Some(""), ""), "Stark");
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
        let words = "Aus, Mikrofon ohne 48 kHz";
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
            "WebRTC-Filter"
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
