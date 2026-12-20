//! "Audio" and "Video" (voice/VoiceSettings.tsx `MediaSettingsForm`,
//! PushToTalkSettings.tsx, settingsLayout.tsx, quality.css and the
//! settings.css overrides). Every value is a device setting in
//! [`super::prefs`]; the device lists show the system default until the
//! native media core reports devices.

use egui::{Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Widget, pos2, vec2};
use gelabber_call::logic::{DuckingStrength, PreferredCodec, VideoChoice};
use gelabber_call::{CameraPreview, MicTestUse, Sound, SoundGroup, SoundGroups};
use gelabber_i18n::{Locale, Text, settings as texts, voice_settings as voice_texts};

use super::controls;
use super::prefs::{self, Prefs};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::voice::{camera_preview, sound_app};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{Button, Switch, eased};

#[derive(Clone, Default)]
pub struct State {
    recording: bool,
    advanced_open: bool,
    trouble_audio_open: bool,
    trouble_video_open: bool,
    /// The custom limit as typed.
    limit_text: Option<String>,
    /// The custom limit's field was left (or Enter pressed) since it was
    /// shown or last typed in: a value it does not accept now says so
    /// (GEL-109).
    limit_checked: bool,
}

/// The custom upload limit's range in Mbit/s (`VIDEO_UPLOAD_LIMIT_MBIT`):
/// below 0.5 Mbit/s no usable picture arrives, and 100 Mbit/s covers a 4K60
/// Live in H.264 with its simulcast layers. Limits stored before this range
/// keep applying.
pub const VIDEO_UPLOAD_LIMIT_MBIT: (f64, f64) = (0.5, 100.0);

/// The custom limit field's text in Mbit/s as bit/s (`uploadLimitFromField`),
/// `None` while it holds no accepted limit: empty, "0" on the way to "0.5",
/// or outside [`VIDEO_UPLOAD_LIMIT_MBIT`].
pub fn upload_limit_from_field(text: &str) -> Option<f64> {
    let mbit = text.trim().replace(',', ".").parse::<f64>().ok()?;
    let (min, max) = VIDEO_UPLOAD_LIMIT_MBIT;
    (mbit.is_finite() && (min..=max).contains(&mbit)).then(|| (mbit * 1_000_000.0).round())
}

/// The stored limit in bit/s as the field shows it, in Mbit/s.
fn stored_limit_text(stored: f64) -> String {
    format!("{}", stored / 1_000_000.0)
}

/// The field's text is no limit the field takes. The stored limit is no
/// error, also one stored before [`VIDEO_UPLOAD_LIMIT_MBIT`]: it keeps
/// applying.
fn limit_rejected(text: &str, stored: f64) -> bool {
    text != stored_limit_text(stored) && upload_limit_from_field(text).is_none()
}

const LABEL_W: f32 = 136.0;
const COL_GAP: f32 = 16.0;
/// `.media-hint`.
const HINT: TextStyle = text::META;

/// `AUDIO_PROCESSING_DESKTOP`: mode, label and hint as the desktop app
/// words them, since its native core filters, not a browser.
pub const PROCESSING_MODES: [(&str, Text, Text); 4] = [
    (
        "enhanced",
        texts::media_mode_enhanced,
        texts::media_mode_enhanced_hint,
    ),
    (
        "strong",
        texts::media_mode_strong,
        texts::media_mode_strong_hint,
    ),
    (
        "browser",
        texts::media_mode_browser,
        texts::media_mode_browser_hint,
    ),
    (
        "original",
        texts::media_mode_original,
        texts::media_mode_original_hint,
    ),
];

fn dialog_id() -> Id {
    Id::unique("gelabber-media-form-in-dialog")
}

/// The forms inside the Audio & Video dialog: fields on the page colour,
/// buttons and chips without the settings page's accent text.
/// The dialog draws over the page's own form: its controls get ids of
/// their own.
pub fn set_in_dialog(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(dialog_id(), on));
    controls::set_id_scope(ctx, on.then_some("media-dialog"));
}

fn recording_id() -> Id {
    Id::unique("gelabber-ptt-recording")
}

/// A push-to-talk key is being recorded (the recorder drew last frame): the
/// mouse's side buttons are its to take, not the window's back and forward.
pub fn recording_key(ctx: &egui::Context) -> bool {
    let drawn: Option<u64> = ctx.data(|d| d.get_temp(recording_id()));
    drawn.is_some_and(|f| f + 1 >= ctx.cumulative_frame_nr())
}

fn in_dialog(ui: &Ui) -> bool {
    ui.ctx().data(|d| d.get_temp(dialog_id())).unwrap_or(false)
}

/// Device choices: the system default, then what the call lists.
fn devices(list: &[gelabber_call::Device]) -> Vec<(String, String)> {
    crate::screens::voice::quick::device_options(list)
}

/// `SourceAudioApp` lists on mount and on focus, and the device lists
/// follow the system: the call lists both again when `form` opens and when
/// the window comes back to the front.
fn refresh_lists(ui: &Ui, app: &AppCtx, form: &str) {
    let ctx = ui.ctx();
    let id = Id::unique(("gelabber-media-lists", form));
    let frame = ctx.cumulative_frame_nr();
    let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
    let last: Option<(u64, bool)> = ctx.data(|d| d.get_temp(id));
    let opened = last.is_none_or(|(f, _)| f + 1 < frame);
    let refocused = last.is_some_and(|(_, was)| !was) && focused;
    ctx.data_mut(|d| d.insert_temp(id, (frame, focused)));
    if opened || refocused {
        app.call.refresh_devices();
    }
}

/// A chosen device for the call: `None` is the system default.
fn chosen(id: &str) -> Option<String> {
    (!id.is_empty()).then(|| id.to_owned())
}

/// `.media-group-head`: the small subtle heading and an optional pill.
fn group_head(ui: &mut Ui, title: &str, badge: Option<&str>) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let top = ui.cursor().min;
    let width = ui.available_width();
    let head_h = if badge.is_some() { 26.8 } else { 22.8 };
    let text_top = top.y + if badge.is_some() { 8.0 } else { 6.0 };
    controls::paint(
        ui,
        pos2(top.x, text_top),
        title,
        HINT.weight(600.0),
        c.subtle,
    );
    if let Some(b) = badge {
        // A quiet chip: the accent is for actions.
        let block = Block::single(ui, b, HINT, c.muted);
        let rect = Rect::from_min_size(
            pos2(top.x + width - block.width() - 16.0, top.y + 6.0),
            vec2(block.width() + 16.0, 20.8),
        );
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), c.surface);
        block.paint(ui.painter(), pos2(rect.left() + 8.0, rect.top() + 2.0));
    }
    ui.allocate_exact_size(vec2(width, head_h), Sense::hover());
}

/// The diagnostics section's fragment (voice/mediaSettingsLink.ts
/// `DIAGNOSTICS_SECTION`).
pub const DIAGNOSTICS_SECTION: &str = "diagnostics";

/// The diagnostics section's heading, which the call bar's links focus.
pub fn diagnostics_heading_id() -> Id {
    Id::unique("gelabber-settings-diagnostics")
}

/// The diagnostics at the end of Settings → Audio (#570,
/// voice/DiagnosticsSection.tsx): 28px under the form, the group's small
/// heading, then the voice diagnostics 12px below it. `wanted`: the call
/// bar's links asked for them, so they scroll to the top with the focus on
/// their heading.
pub fn diagnostics(ui: &mut Ui, app: &mut AppCtx, wanted: bool) {
    ui.add_space(28.0);
    let top = ui.cursor().min;
    let width = ui.available_width();
    let title = gelabber_i18n::voice_settings::diagnostics_title();
    group_head(ui, title, None);
    let head = Rect::from_min_max(top, pos2(top.x + width, ui.cursor().min.y));
    // The heading takes the focus when asked for (`tabIndex={-1}`).
    let heading = ui.interact(
        head,
        diagnostics_heading_id(),
        Sense::focusable_noninteractive(),
    );
    heading.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, title));
    if wanted {
        heading.request_focus();
        // `scrollIntoView` brings the h3 to the top, under the group
        // head's 6px padding.
        let h3 = Rect::from_min_max(head.min + vec2(0.0, 6.0), head.max);
        ui.scroll_to_rect(h3, Some(egui::Align::Min));
    }
    ui.add_space(12.0);
    crate::screens::voice::diagnostics::tab(ui, app, width);
}

/// `SettingRow`: the name left (136px), the controls right, a hairline
/// under it unless it is the group's last row.
fn setting_row(ui: &mut Ui, label: &str, last: bool, content: impl FnOnce(&mut Ui)) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let top = ui.cursor().min;
    let width = ui.available_width();
    let name = Block::wrapped(ui, label, text::UI, c.text, LABEL_W);
    name.paint(ui.painter(), pos2(top.x, top.y + 12.0 + 8.0));
    let control = Rect::from_min_size(
        pos2(top.x + LABEL_W + COL_GAP, top.y + 12.0),
        vec2(width - LABEL_W - COL_GAP, f32::INFINITY),
    );
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(control)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.spacing_mut().item_spacing = egui::Vec2::ZERO;
    content(&mut child);
    let h = child.min_rect().height().max(8.0 + name.height());
    let bottom = top.y + 12.0 + h + 12.0;
    if !last {
        crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, bottom);
    }
    ui.advance_cursor_after_rect(Rect::from_min_max(
        top,
        pos2(top.x + width, bottom + if last { 0.0 } else { 1.0 }),
    ));
}

/// A gap of 8 between the controls of a row (`.media-row-control`).
fn gap(ui: &mut Ui) {
    ui.add_space(8.0);
}

fn hint(ui: &mut Ui, s: &str) {
    let theme = Theme::of(ui.ctx());
    let w = ui.available_width();
    controls::paragraph(ui, s, HINT, theme.c.muted, w);
}

/// `Slider`: range + value, optional scale and hint.
#[allow(clippy::too_many_arguments)]
fn slider(
    ui: &mut Ui,
    id: &str,
    value: &mut f64,
    min: f64,
    max: f64,
    step: f64,
    suffix: &str,
    scale: Option<[&str; 3]>,
    hint_text: Option<&str>,
    disabled: bool,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let top = ui.cursor().min;
    let out = Block::single(ui, suffix, text::UI, c.muted);
    let out_w = out.width().max(42.0);
    let range_w = width - 12.0 - out_w;
    let range = Rect::from_min_size(top, vec2(range_w, 20.0));
    let mut changed = false;
    controls::place(ui, UiBuilder::new().max_rect(range), |ui| {
        changed = controls::slider(ui, id, value, min, max, step, disabled);
    });
    out.paint(
        ui.painter(),
        pos2(
            top.x + width - out.width(),
            top.y + 10.0 - text::UI.line_px() / 2.0,
        ),
    );
    let mut h = 20.0;
    if let Some(marks) = scale {
        let y = top.y + 24.0;
        let blocks: Vec<Block> = marks
            .iter()
            .map(|m| Block::single(ui, m, HINT, c.subtle))
            .collect();
        blocks[0].paint(ui.painter(), pos2(top.x, y));
        blocks[1].paint(
            ui.painter(),
            pos2(top.x + (range_w - blocks[1].width()) / 2.0 + 0.4, y),
        );
        blocks[2].paint(ui.painter(), pos2(top.x + range_w - blocks[2].width(), y));
        h += 4.0 + 16.8;
    }
    ui.allocate_exact_size(vec2(width, h), Sense::hover());
    if let Some(t) = hint_text {
        ui.add_space(4.0);
        hint(ui, t);
    }
    // `.media-slider` keeps at least a control's height.
    let used = ui.cursor().min.y - top.y;
    if used < 36.0 {
        ui.add_space(36.0 - used);
    }
    changed
}

/// `SwitchLine`: the explanation left, the switch right.
fn switch_line(
    ui: &mut Ui,
    id: &str,
    text_s: &str,
    on: &mut bool,
    disabled: bool,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let block = Block::wrapped(ui, text_s, HINT, c.muted, width - 38.0 - 16.0);
    let h = block.height().max(36.0);
    let top = ui.cursor().min;
    block.paint(
        ui.painter(),
        pos2(top.x, top.y + (h - block.height()) / 2.0),
    );
    let rect = Rect::from_min_size(
        pos2(top.x + width - 38.0, top.y + (h - 22.0) / 2.0),
        vec2(38.0, 22.0),
    );
    let mut value = *on;
    let response = controls::place(ui, UiBuilder::new().max_rect(rect).id_salt(id), |ui| {
        ui.add(Switch::new(&mut value).disabled(disabled))
    });
    if response.changed() {
        *on = value;
    }
    ui.allocate_exact_size(vec2(width, h), Sense::hover());
    response
}

/// `Switch` with its label (`.ui-choice-row--between`, 44px in settings).
fn toggle(ui: &mut Ui, id: &str, label: &str, on: &mut bool, disabled: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, 44.0),
        if disabled {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    let color = if disabled {
        c.text.gamma_multiply(0.6)
    } else {
        c.text
    };
    let b = Block::single(ui, label, text::UI, color);
    b.paint(
        ui.painter(),
        pos2(rect.left(), rect.center().y - b.height() / 2.0),
    );
    let sw = Rect::from_min_size(
        pos2(rect.right() - 38.0, rect.center().y - 11.0),
        vec2(38.0, 22.0),
    );
    let mut value = *on;
    let mut changed = controls::place(ui, UiBuilder::new().max_rect(sw).id_salt(id), |ui| {
        let switch = ui.add(Switch::new(&mut value).disabled(disabled));
        switch.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Switch, !disabled, value, label)
        });
        switch.changed()
    });
    if response.clicked() && !disabled && !changed {
        value = !value;
        changed = true;
    }
    if changed {
        *on = value;
    }
    changed
}

/// A settings-area button: 36px, accent text (settings.css override).
pub(super) fn button(ui: &mut Ui, label: &str, ghost: bool, disabled: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    // `size="sm"` padding (12px) at the form's 36px min-height.
    let b = Button::new(label)
        .width(button_width(ui, label))
        .disabled(disabled);
    // Outside the settings page a `size="sm"` button keeps its 32px.
    let b = if in_dialog(ui) {
        b.height(32.0)
    } else {
        b.text_color(theme.c.accent_text)
    };
    let b = if ghost { b.ghost() } else { b };
    ui.add(b).clicked()
}

fn button_width(ui: &Ui, label: &str) -> f32 {
    Block::single(ui, label, text::UI, Color32::WHITE).width() + 2.0 * 12.0 + 2.0
}

/// Where `db` sits on the input sensitivity's meter and slider, 0..1.
fn gate_position(db: f64) -> f32 {
    use gelabber_call::logic::{GATE_THRESHOLD_MAX, GATE_THRESHOLD_MIN};
    ((db.clamp(GATE_THRESHOLD_MIN, GATE_THRESHOLD_MAX) - GATE_THRESHOLD_MIN)
        / (GATE_THRESHOLD_MAX - GATE_THRESHOLD_MIN)) as f32
}

fn gate_db(db: f64) -> String {
    texts::media_gate_db(db.round() as i64)
}

/// Input sensitivity (InputSensitivity.tsx, GEL-27): automatic or a
/// threshold, and a meter with the level and where the threshold sits. The
/// meter follows the call's microphone, or the microphone test's capture
/// while "Pegel prüfen" runs.
fn input_sensitivity(ui: &mut Ui, app: &mut AppCtx, p: &mut Prefs) {
    use gelabber_call::{CallStatus, MicTestPhase};
    let ptt = app
        .call
        .with_state(|s| s.rights)
        .push_to_talk(p.voice_input == "ptt");
    if ptt || p.processing_mode == "original" {
        setting_row(ui, texts::media_gate_title(), false, |ui| {
            ui.add_space(9.0);
            hint(
                ui,
                if ptt {
                    texts::media_gate_ptt_off()
                } else {
                    texts::media_gate_original_off()
                },
            );
        });
        return;
    }
    let (joined, in_call) = app.call.with_state(|s| {
        (
            matches!(s.status, CallStatus::Connected | CallStatus::Reconnecting),
            s.input_gate,
        )
    });
    let test = app.call.mic_test();
    let checking = !joined && matches!(test.phase, MicTestPhase::Pending | MicTestPhase::Active);
    if checking {
        crate::screens::voice::dialogs::keep_level_check(ui.ctx());
        // The meter moves without input events.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(80));
    }
    let failed = !joined && matches!(test.phase, MicTestPhase::Error(_));
    let live = if joined {
        in_call
    } else if test.phase == MicTestPhase::Active {
        test.input_gate
    } else {
        None
    }
    .filter(|g| g.mode != gelabber_call::logic::GateMode::Off);
    if joined {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(120));
    }
    setting_row(ui, texts::media_gate_title(), false, |ui| {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        switch_line(
            ui,
            "gate-auto",
            texts::media_gate_auto_hint(),
            &mut p.gate_auto,
            false,
        );
        gap(ui);
        // `.media-gate`: the meter in the slider's columns, half a thumb in.
        let width = ui.available_width();
        let top = ui.cursor().min;
        let value = Block::single(
            ui,
            &live.map(|g| gate_db(g.level_db)).unwrap_or_default(),
            text::UI,
            c.muted,
        );
        let value_w = value.width().max(42.0);
        let track = Rect::from_min_size(
            pos2(top.x + 7.0, top.y),
            vec2(width - 12.0 - value_w - 14.0, 8.0),
        );
        let round = corner(theme.radius.full);
        ui.painter().rect_filled(track, round, c.border);
        if let Some(g) = live {
            let filled = gate_position(g.level_db) * track.width();
            if filled > 0.0 {
                ui.painter().rect_filled(
                    Rect::from_min_size(track.min, vec2(filled, track.height())),
                    round,
                    if g.open { c.online_text } else { c.subtle },
                );
            }
        }
        let threshold = if p.gate_auto {
            live.map(|g| g.threshold_db)
        } else {
            Some(p.gate_threshold_db)
        };
        if let Some(db) = threshold {
            let x = track.left() + gate_position(db) * track.width();
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(x - 1.0, track.top() - 4.0),
                    pos2(x + 1.0, track.bottom() + 4.0),
                ),
                corner(1.0),
                c.text,
            );
        }
        value.paint(
            ui.painter(),
            pos2(
                top.x + width - value.width(),
                top.y + 4.0 - text::UI.line_px() / 2.0,
            ),
        );
        ui.allocate_exact_size(vec2(width, 12.0), Sense::hover());
        let state = match live {
            Some(g) => format!(
                "{} · {}",
                if g.open {
                    texts::media_gate_open()
                } else {
                    texts::media_gate_closed()
                },
                if p.gate_auto {
                    texts::media_gate_auto_at(g.threshold_db.round() as i64)
                } else {
                    gate_db(p.gate_threshold_db)
                }
            ),
            None if failed => texts::media_gate_check_failed().to_owned(),
            None => texts::media_gate_idle().to_owned(),
        };
        hint(ui, &state);
        if !p.gate_auto {
            gap(ui);
            hint(ui, texts::media_gate_threshold());
            gap(ui);
            let suffix = gate_db(p.gate_threshold_db);
            slider(
                ui,
                "gate-threshold",
                &mut p.gate_threshold_db,
                gelabber_call::logic::GATE_THRESHOLD_MIN,
                gelabber_call::logic::GATE_THRESHOLD_MAX,
                1.0,
                &suffix,
                None,
                Some(texts::media_gate_threshold_hint()),
                false,
            );
        }
        if !joined {
            gap(ui);
            let label = if checking {
                texts::media_gate_stop_check()
            } else {
                texts::media_gate_check()
            };
            if button(ui, label, false, false) {
                if checking {
                    app.call.stop_mic_test();
                } else {
                    app.call.start_mic_test(MicTestUse::LevelCheck);
                    crate::screens::voice::dialogs::keep_level_check(ui.ctx());
                }
            }
        }
    });
}

fn pct(v: f64) -> String {
    texts::percent((v * 100.0).round() as i64)
}

const MAX_PLAYBACK: f64 = 4.0;

/// `playbackSliderPosition`: 100 % sits in the middle.
fn playback_position(volume: f64) -> f64 {
    let v = volume.clamp(0.0, MAX_PLAYBACK);
    if v <= 1.0 {
        (v * 100.0).round()
    } else {
        (100.0 + (v - 1.0) / (MAX_PLAYBACK - 1.0) * 100.0).round()
    }
}

/// `playbackSliderVolume`.
fn playback_volume(position: f64) -> f64 {
    let p = position.clamp(0.0, 200.0);
    let v = if p <= 100.0 {
        p / 100.0
    } else {
        1.0 + (p - 100.0) / 100.0 * (MAX_PLAYBACK - 1.0)
    };
    (v * 100.0).round() / 100.0
}

pub fn audio(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    reset_answered(&ctx, app, &mut p);
    refresh_lists(ui, app, "audio");
    let listed = app.call.with_state(|s| s.devices.clone());
    controls::column(ui, ui.available_width().min(720.0), |ui| {
        group_head(ui, texts::media_input_title(), None);
        setting_row(ui, texts::media_input_microphone(), false, |ui| {
            if controls::select(
                ui,
                "audio-input",
                &devices(&listed.inputs),
                &mut p.audio_input_id,
            ) {
                app.call.set_input(chosen(&p.audio_input_id));
            }
            // Next to the microphone, in view when the dialog opens.
            gap(ui);
            if button(ui, texts::media_input_test_microphone(), false, false) {
                crate::screens::voice::dialogs::open_mic_test(ui.ctx(), app.call);
            }
        });
        let gain_scale = [pct(0.0), pct(1.0), pct(2.0)];
        setting_row(ui, texts::media_input_gain(), false, |ui| {
            let mut v = (p.input_gain * 100.0).round();
            if slider(
                ui,
                "input-gain",
                &mut v,
                0.0,
                200.0,
                1.0,
                &pct(p.input_gain),
                Some(gain_scale.each_ref().map(String::as_str)),
                Some(texts::media_input_gain_hint()),
                false,
            ) {
                p.input_gain = v / 100.0;
            }
        });
        let modes = [texts::media_ptt_activity(), texts::media_ptt_ptt()];
        let ptt = p.voice_input == "ptt";
        // A call's server without voice activity allows push-to-talk only
        // (GEL-84): the choice is not offered there, and stays for the
        // other servers.
        let rights = app.call.with_state(|s| s.rights);
        setting_row(ui, texts::media_ptt_send(), false, |ui| {
            if !rights.voice_activity {
                hint(ui, texts::media_ptt_only());
                return;
            }
            if let Some(i) = controls::chips(
                ui,
                "voice-input",
                &modes,
                usize::from(ptt),
                // The settings page makes its chips 36px; elsewhere they stay 32.
                if in_dialog(ui) { 32.0 } else { 36.0 },
                (!in_dialog(ui)).then_some(c.accent_text),
            ) {
                p.voice_input = if i == 1 { "ptt" } else { "activity" }.into();
            }
            gap(ui);
            hint(
                ui,
                if p.voice_input == "ptt" {
                    texts::media_ptt_ptt_hint()
                } else {
                    texts::media_ptt_activity_hint()
                },
            );
        });
        if rights.push_to_talk(p.voice_input == "ptt") {
            setting_row(ui, texts::media_ptt_key(), false, |ui| {
                let label = if s.recording {
                    texts::media_ptt_recording().to_owned()
                } else if p.ptt_key.is_empty() {
                    texts::media_ptt_set_key().to_owned()
                } else {
                    shown_key_label(&p.ptt_key, &p.ptt_key_label)
                };
                if button(ui, &label, false, false) {
                    s.recording = !s.recording;
                }
                if s.recording {
                    let frame = ui.ctx().cumulative_frame_nr();
                    ui.ctx().data_mut(|d| d.insert_temp(recording_id(), frame));
                }
                if s.recording
                    && let Some((code, label)) = record_key(ui.ctx(), s)
                {
                    p.ptt_key = code;
                    p.ptt_key_label = label;
                }
                gap(ui);
                let note = if p.ptt_key.is_empty() {
                    texts::media_ptt_no_key_hint().to_owned()
                } else {
                    let in_call = app.call.with_state(|s| {
                        matches!(
                            s.status,
                            gelabber_call::CallStatus::Connecting
                                | gelabber_call::CallStatus::Connected
                                | gelabber_call::CallStatus::Reconnecting
                        )
                    });
                    global_key_note(
                        crate::platform::ptt_status(ui.ctx()).as_ref(),
                        in_call,
                        cfg!(windows),
                    )
                };
                hint(ui, &note);
            });
            setting_row(ui, texts::media_ptt_release_delay(), false, |ui| {
                let suffix = format!("{} ms", p.ptt_release_delay.round() as i64);
                slider(
                    ui,
                    "ptt-release-delay",
                    &mut p.ptt_release_delay,
                    0.0,
                    1000.0,
                    50.0,
                    &suffix,
                    None,
                    Some(texts::media_ptt_release_delay_hint()),
                    false,
                );
            });
        }
        input_sensitivity(ui, app, &mut p);
        setting_row(ui, texts::media_input_filter(), true, |ui| {
            for (mode, label, desc) in PROCESSING_MODES {
                if controls::radio_card(
                    ui,
                    ("processing", mode),
                    label(),
                    desc(),
                    p.processing_mode == mode,
                ) {
                    p.processing_mode = mode.into();
                }
                ui.add_space(6.0);
            }
            ui.add_space(2.0);
            use crate::screens::voice::diagnostics;
            let state = app.call.state();
            // Where another filter runs: which, why and what to do (GEL-233).
            if let Some(mismatch) = diagnostics::filter_mismatch(&p.processing_mode, &state) {
                let words = mismatch.text(&p.processing_mode);
                let w = ui.available_width();
                let said = controls::paragraph(ui, &words, HINT, c.muted, w);
                let status = ui.interact(
                    said,
                    Id::unique("gelabber-processing-mismatch"),
                    Sense::hover(),
                );
                crate::widgets::announce(&status, egui::Role::Status, &words);
                if mismatch.retry() {
                    gap(ui);
                    if button(ui, gelabber_i18n::common::try_again(), false, false) {
                        app.call.retry_noise_filter();
                    }
                }
            } else {
                let processing =
                    diagnostics::processing_message(&state, &p.processing_mode, &p.audio_input_id);
                hint(ui, &processing);
            }
        });
        ui.add_space(20.0);

        group_head(ui, texts::media_output_title(), None);
        setting_row(ui, texts::media_output_speaker(), false, |ui| {
            if controls::select(
                ui,
                "audio-output",
                &devices(&listed.outputs),
                &mut p.audio_output_id,
            ) {
                app.call.set_output(chosen(&p.audio_output_id));
            }
        });
        let scale_texts = [pct(0.0), pct(1.0), pct(MAX_PLAYBACK)];
        let scale = scale_texts.each_ref().map(String::as_str);
        setting_row(ui, texts::media_output_calls(), false, |ui| {
            let mut pos = playback_position(p.output_volume);
            if slider(
                ui,
                "output-volume",
                &mut pos,
                0.0,
                200.0,
                1.0,
                &pct(p.output_volume),
                Some(scale),
                Some(texts::media_output_calls_hint()),
                false,
            ) {
                p.output_volume = playback_volume(pos);
            }
        });
        setting_row(ui, texts::media_output_live_sound(), false, |ui| {
            let mut pos = playback_position(p.source_audio_volume);
            if slider(
                ui,
                "source-audio-volume",
                &mut pos,
                0.0,
                200.0,
                1.0,
                &pct(p.source_audio_volume),
                Some(scale),
                Some(texts::media_output_live_sound_hint()),
                p.source_audio_muted,
            ) {
                p.source_audio_volume = playback_volume(pos);
            }
            gap(ui);
            toggle(
                ui,
                "source-audio-muted",
                texts::media_output_mute_live_sound(),
                &mut p.source_audio_muted,
                false,
            );
        });
        setting_row(ui, texts::media_output_ducking(), false, |ui| {
            let on = &mut p.live_ducking;
            let name = texts::media_output_ducking();
            let hint = texts::media_output_ducking_hint();
            let switch = switch_line(ui, "live-ducking", hint, on, false);
            switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, name));
            gap(ui);
            let off = !p.live_ducking;
            let strengths = [
                texts::media_output_ducking_light(),
                texts::media_output_ducking_medium(),
                texts::media_output_ducking_strong(),
            ];
            let chosen = DuckingStrength::ALL
                .iter()
                .position(|strength| *strength == p.live_ducking_strength);
            let picked = ui
                .add_enabled_ui(!off, |ui| {
                    controls::chips(
                        ui,
                        "live-ducking-strength",
                        &strengths,
                        chosen.unwrap_or_default(),
                        36.0,
                        None,
                    )
                })
                .inner;
            if let Some(i) = picked {
                p.live_ducking_strength = DuckingStrength::ALL[i];
            }
            gap(ui);
            toggle(
                ui,
                "live-ducking-own",
                texts::media_output_ducking_own(),
                &mut p.live_ducking_own,
                off,
            );
        });
        setting_row(ui, texts::media_output_spatial(), false, |ui| {
            let hint = texts::media_output_spatial_hint();
            let on = &mut p.spatial_audio;
            let name = texts::media_output_spatial();
            let switch = switch_line(ui, "spatial-audio", hint, on, false);
            switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, name));
        });
        setting_row(ui, texts::media_output_live_float(), false, |ui| {
            switch_line(
                ui,
                "live-float",
                texts::media_output_live_float_hint(),
                &mut p.live_float,
                false,
            );
        });
        setting_row(ui, texts::media_output_call_sounds(), true, |ui| {
            switch_line(
                ui,
                "call-sounds",
                texts::media_output_call_sounds_hint(),
                &mut p.call_sounds,
                false,
            );
            gap(ui);
            let off = !p.call_sounds;
            controls::paint(
                ui,
                ui.cursor().min,
                texts::media_output_call_sound_volume(),
                HINT,
                c.subtle,
            );
            ui.add_space(16.8 + 4.0);
            let suffix = pct(p.call_sound_volume);
            slider(
                ui,
                "call-sound-volume",
                &mut p.call_sound_volume,
                0.0,
                1.0,
                0.05,
                &suffix,
                None,
                Some(texts::media_output_call_sound_volume_hint()),
                off,
            );
            gap(ui);
            let silent = p.call_sound_volume == 0.0 || p.output_volume == 0.0;
            for group in SoundGroup::ALL {
                call_sound_group(ui, app, &mut p.call_sound_groups, group, off, silent);
                gap(ui);
            }
            // The message cue is chosen with the notifications (GEL-247).
            if controls::link_line(
                ui,
                "message-sound",
                texts::media_output_message_sound_link(),
            ) {
                app.nav.navigate("/settings/notifications");
            }
        });
        ui.add_space(20.0);
        disclosure(
            ui,
            "filters",
            texts::media_advanced_title(),
            Some(texts::media_advanced_subtitle()),
            &mut s.advanced_open,
            |ui| filters(ui, &mut p),
        );
        ui.add_space(12.0);
        disclosure(
            ui,
            "trouble-audio",
            texts::media_trouble_title(),
            None,
            &mut s.trouble_audio_open,
            |ui| troubleshooting(ui, app.call, None),
        );
    });
    if p != before {
        prefs::update(&ctx, |x| *x = p);
    }
}

/// A group of call sounds: its switch, and a button for each sound that
/// plays it whatever the switches say (voice/CallSoundSettings.tsx).
fn call_sound_group(
    ui: &mut Ui,
    app: &AppCtx,
    groups: &mut SoundGroups,
    group: SoundGroup,
    off: bool,
    silent: bool,
) {
    let mut on = groups.hears(group);
    let id = format!("call-sounds-{}", group.key());
    if toggle(ui, &id, sound_group_label(group), &mut on, off) {
        groups.set(group, on);
    }
    let accent = Theme::of(ui.ctx()).c.accent_text;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for sound in group.sounds() {
            let label = sound_label(sound);
            let play = Button::new(label)
                .name(&voice_texts::call_sounds_play(label))
                .icon(Icon::Play)
                .small()
                .height(36.0)
                .text_color(accent)
                .disabled(silent)
                .ui(ui);
            if play.clicked() {
                app.call.preview_sound(sound);
            }
        }
    });
}

fn sound_group_label(group: SoundGroup) -> &'static str {
    match group {
        SoundGroup::Presence => voice_texts::call_sounds_presence(),
        SoundGroup::Controls => voice_texts::call_sounds_controls(),
        SoundGroup::OtherMute => voice_texts::call_sounds_other_mute(),
        SoundGroup::Live => voice_texts::call_sounds_live(),
        SoundGroup::Viewers => voice_texts::call_sounds_viewers(),
        SoundGroup::Ptt => voice_texts::call_sounds_ptt(),
    }
}

fn sound_label(sound: Sound) -> &'static str {
    match sound {
        Sound::JoinSelf => voice_texts::call_sounds_join_self(),
        Sound::JoinOther => voice_texts::call_sounds_join_other(),
        Sound::LeaveSelf => voice_texts::call_sounds_leave_self(),
        Sound::LeaveOther => voice_texts::call_sounds_leave_other(),
        Sound::Mute => voice_texts::call_sounds_mute_self(),
        Sound::Unmute => voice_texts::call_sounds_unmute_self(),
        Sound::Deafen => voice_texts::call_sounds_deafen(),
        Sound::Undeafen => voice_texts::call_sounds_undeafen(),
        Sound::CameraOn => voice_texts::call_sounds_camera_on(),
        Sound::CameraOff => voice_texts::call_sounds_camera_off(),
        Sound::OtherMute => voice_texts::call_sounds_mute_other(),
        Sound::OtherUnmute => voice_texts::call_sounds_unmute_other(),
        Sound::LiveStart => voice_texts::call_sounds_live_start(),
        Sound::LiveEnd => voice_texts::call_sounds_live_end(),
        Sound::ViewerJoin => voice_texts::call_sounds_viewer_join(),
        Sound::ViewerLeave => voice_texts::call_sounds_viewer_leave(),
        Sound::PttOn => voice_texts::call_sounds_ptt_on(),
        Sound::PttOff => voice_texts::call_sounds_ptt_off(),
        // In no group: the notifications' settings have it.
        Sound::Message => texts::media_output_message_sound_link(),
    }
}

/// `media-disclosure`: a group that is closed in settings, with an optional
/// subtitle at its right.
fn disclosure(
    ui: &mut Ui,
    name: &str,
    title: &str,
    subtitle: Option<&str>,
    open: &mut bool,
    content: impl FnOnce(&mut Ui),
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let top = ui.cursor().min;
    let summary = Rect::from_min_size(top + vec2(1.0, 1.0), vec2(width - 2.0, 44.0));
    let id = controls::scoped(ui.ctx(), Id::unique(("gelabber-media-disclosure", name)));
    let response = ui.interact(summary, id, Sense::click());
    if response.clicked() {
        *open = !*open;
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_expanded(*open));
    let hover = eased(
        ui.ctx(),
        id,
        response.hovered(),
        Color32::TRANSPARENT,
        c.hover,
    );
    let body_top = summary.bottom();
    let painter = ui.painter().clone();
    let frame_idx = painter.add(egui::Shape::Noop);
    painter.rect_filled(summary, corner(theme.radius.md), hover);
    // The chevron: a 6px box with two borders, rotated.
    let t = ui
        .ctx()
        .animate_bool_with_time(id.with("open"), *open, crate::theme::motion::STANDARD);
    let center = pos2(summary.left() + 14.0 + 4.0, summary.center().y);
    let ang = (-45.0_f32 + 90.0 * t).to_radians();
    let rot = |x: f32, y: f32| {
        center + vec2(x * ang.cos() - y * ang.sin(), x * ang.sin() + y * ang.cos())
    };
    let stroke = Stroke::new(2.0, c.text);
    painter.line_segment([rot(3.0, -3.0), rot(3.0, 3.0)], stroke);
    painter.line_segment([rot(-3.0, 3.0), rot(3.0, 3.0)], stroke);
    controls::paint(
        ui,
        pos2(
            summary.left() + 14.0 + 6.0 + 12.0,
            summary.center().y - text::UI.line_px() / 2.0,
        ),
        title,
        text::UI.weight(600.0),
        c.text,
    );
    if let Some(subtitle) = subtitle {
        let small = Block::single(ui, subtitle, HINT, c.subtle);
        small.paint(
            &painter,
            pos2(
                summary.right() - 14.0 - small.width(),
                summary.center().y - small.height() / 2.0,
            ),
        );
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
    if *open {
        let body = Rect::from_min_size(
            pos2(top.x + 15.0, body_top),
            vec2(width - 30.0, f32::INFINITY),
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(body)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        content(&mut child);
        let h = child.min_rect().height();
        ui.allocate_exact_size(vec2(width, h), Sense::hover());
    }
    let frame = Rect::from_min_max(top, pos2(top.x + width, ui.cursor().min.y));
    painter.set(
        frame_idx,
        egui::epaint::RectShape::new(
            frame,
            corner(theme.radius.md),
            Color32::TRANSPARENT,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        ),
    );
}

fn filters(ui: &mut Ui, p: &mut Prefs) {
    let browser = p.processing_mode == "browser";
    let original = p.processing_mode == "original";
    setting_row(
        ui,
        texts::media_advanced_echo(),
        !browser && original,
        |ui| {
            switch_line(
                ui,
                "aec",
                texts::media_advanced_echo_hint(),
                &mut p.echo_cancellation,
                false,
            );
        },
    );
    if browser {
        setting_row(ui, texts::media_advanced_noise(), false, |ui| {
            switch_line(
                ui,
                "ns",
                texts::media_advanced_noise_hint(),
                &mut p.noise_suppression,
                false,
            );
        });
    }
    if !original {
        setting_row(ui, texts::media_advanced_auto_gain(), true, |ui| {
            switch_line(
                ui,
                "agc",
                texts::media_advanced_auto_gain_hint(),
                &mut p.auto_gain_control,
                false,
            );
        });
    }
}

fn troubleshooting(ui: &mut Ui, call: &gelabber_call::Call, video: Option<&mut VideoChoice>) {
    if let Some(choice) = video {
        video_encoding(ui, call, choice);
    }
    setting_row(ui, texts::media_trouble_settings(), true, |ui| {
        if button(ui, texts::media_trouble_reset(), false, false) {
            let question = controls::Confirm::danger(
                RESET,
                texts::media_trouble_reset_title(),
                Some(texts::media_trouble_reset_hint()),
                texts::media_trouble_reset_confirm(),
            );
            controls::ask(ui.ctx(), question);
        }
        gap(ui);
        hint(ui, texts::media_trouble_reset_hint());
    });
}

const RESET: &str = "media-reset";

fn reset_answered(ctx: &egui::Context, app: &mut AppCtx, p: &mut Prefs) {
    if controls::answer(ctx, RESET) == Some(true) {
        p.reset_audio_video();
        app.toasts.notify(texts::media_trouble_reset_done());
    }
}

fn video_encoding(ui: &mut Ui, call: &gelabber_call::Call, choice: &mut VideoChoice) {
    let software = texts::media_trouble_software();
    setting_row(ui, software, false, |ui| {
        let hint = texts::media_trouble_software_hint();
        let on = &mut choice.software;
        let switch = switch_line(ui, "video-software", hint, on, false);
        switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, software));
    });
    setting_row(ui, texts::media_trouble_codec(), false, |ui| {
        // VP8 and AV1 are the core's own; H.264 shows once the encoders are
        // looked up.
        let encoders = call
            .with_state(|s| s.devices.encoders)
            .unwrap_or_default()
            .for_choice(*choice);
        let options: Vec<(String, String)> = PreferredCodec::ALL
            .into_iter()
            .filter(|codec| encoders.sends(*codec))
            .map(|codec| (codec.as_str().to_owned(), codec_name(codec).to_owned()))
            .collect();
        let mut chosen = choice.preferred.as_str().to_owned();
        if controls::select(ui, "video-codec", &options, &mut chosen) {
            choice.preferred = PreferredCodec::parse(&chosen);
        }
        gap(ui);
        hint(ui, texts::media_trouble_codec_hint());
        let in_call = call.with_state(|s| s.channel.is_some());
        let room = call
            .diagnostics()
            .video
            .filter(|_| in_call && encoders.sends(choice.preferred))
            .and_then(|video| video.room_codecs);
        if let (Some(mime), Some(room)) = (choice.preferred.mime(), room)
            && !room.iter().any(|codec| codec == mime)
        {
            gap(ui);
            hint(
                ui,
                &texts::media_trouble_codec_not_possible(codec_name(choice.preferred)),
            );
        }
    });
}

/// A codec as the list of "Bevorzugter Codec" names it.
pub fn codec_name(codec: PreferredCodec) -> &'static str {
    match codec {
        PreferredCodec::Auto => texts::media_trouble_codec_auto(),
        PreferredCodec::Vp8 => "VP8",
        PreferredCodec::H264 => "H.264",
        PreferredCodec::Av1 => "AV1",
    }
}

/// `HYPRLAND_BIND`, with the app id the portal registers (the Tauri app's
/// was `gelabber-desktop`, which the web client still names).
fn hyprland_bind() -> String {
    format!(
        "bind = , <{}>, global, {}:push-to-talk", // i18n-ok
        texts::media_ptt_hyprland_key(),
        crate::platform::app_id()
    )
}

/// `globalKeyNote`: what the global key does, from the platform binding
/// (`None` while it is not wanted or has not answered yet).
pub fn global_key_note(
    status: Option<&crate::platform::PttStatus>,
    wanted: bool,
    windows: bool,
) -> String {
    use crate::platform::PttStatus;
    let linux = texts::media_ptt_global_linux(&hyprland_bind());
    match (wanted, status) {
        (false, _) if windows => texts::media_ptt_global_in_call().into(),
        (false, _) => format!("{} {linux}", texts::media_ptt_global_in_call()),
        (true, None) => texts::media_ptt_global_setting_up().into(),
        (true, Some(PttStatus::Bound { trigger: Some(t) })) => {
            texts::media_ptt_global_active_trigger(t)
        }
        (true, Some(PttStatus::Bound { trigger: None })) if windows => {
            texts::media_ptt_global_active_windows().into()
        }
        (true, Some(PttStatus::Bound { trigger: None })) => texts::media_ptt_global_active(&linux),
        (true, Some(PttStatus::Failed { reason })) => texts::media_ptt_global_failed(reason),
    }
}

/// `usePushToTalkKeyName`: the key push-to-talk holds, as the settings
/// name it; `None` while push-to-talk is off or has no key.
pub fn push_to_talk_key_name(ctx: &egui::Context) -> Option<String> {
    let p = super::prefs::get(ctx);
    (p.voice_input == "ptt" && !p.ptt_key.is_empty())
        .then(|| shown_key_label(&p.ptt_key, &p.ptt_key_label))
}

/// The stored key's name: a label the recorder named the key with in
/// either language follows the interface's, a typed character stays.
fn shown_key_label(code: &str, label: &str) -> String {
    if label.is_empty() || named_key(code, label) {
        key_label(code)
    } else {
        label.to_owned()
    }
}

/// Whether `label` is the key's own name, in some language.
fn named_key(code: &str, label: &str) -> bool {
    Locale::ALL.iter().any(|l| label == key_label_in(*l, code))
}

/// `pushToTalkKeyLabel`.
fn key_label(code: &str) -> String {
    key_label_in(gelabber_i18n::get(), code)
}

/// [`key_label`] in `locale`.
fn key_label_in(locale: Locale, code: &str) -> String {
    if let Some(name) = texts::media_key_named(locale, code) {
        return name.into();
    }
    let c = code
        .strip_prefix("Key")
        .filter(|r| r.len() == 1)
        .or_else(|| code.strip_prefix("Digit").filter(|r| r.len() == 1))
        .unwrap_or(code);
    let c = c.replacen("Numpad", "Num ", 1);
    if let Some(side) = c.strip_suffix("Left") {
        texts::media_key_left(locale, side)
    } else if let Some(side) = c.strip_suffix("Right") {
        texts::media_key_right(locale, side)
    } else {
        c
    }
}

/// How the window tells the push-to-talk key (Maustaste 4/5 aside).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKey {
    /// The key that types the stored label, as egui's `key` names it.
    Logical(egui::Key),
    /// The key at the stored place, as egui's `physical_key` names it.
    Place(egui::Key),
}

/// The window's push-to-talk key, from what the settings store: the place
/// code and the label the user saw. The key that typed a one-character
/// label is the one that was pressed, whatever the layout (QWERTZ "Z" is
/// stored at the place `KeyY`). An older name (`Backtick`, `Up`) or a
/// label that is only the code's name matches as before, by egui's key.
/// Anything else (Ü, ß, a dead key) matches by place.
pub fn window_key(code: &str, label: &str) -> Option<WindowKey> {
    let typed = {
        let mut chars = label.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_whitespace() => egui::Key::from_name(&c.to_string()),
            _ => None,
        }
    };
    if !crate::platform::ptt::known(code) || label.is_empty() || named_key(code, label) {
        return egui::Key::from_name(code).map(WindowKey::Logical);
    }
    if let Some(key) = typed {
        return Some(WindowKey::Logical(key));
    }
    egui::Key::from_name(code).map(WindowKey::Place)
}

/// The name of a key that typed nothing as it was pressed. The dead keys
/// of a German keyboard show their mark, as the keycap does.
fn silent_key_label(code: &str) -> String {
    match code {
        "Backquote" => "^".into(),
        "Equal" => "´".into(),
        _ => key_label(code),
    }
}

/// What the recorder makes of a frame's events.
#[derive(Debug, PartialEq)]
enum Recorded {
    Nothing,
    Cancel,
    Key(String, String),
}

/// The next key or side mouse button: the key's place as the global
/// binding knows it (`KeyboardEvent.code`), named by the character it
/// types, as `PushToTalkSettings` does. Esc cancels.
fn recorded(events: &[egui::Event]) -> Recorded {
    for (at, e) in events.iter().enumerate() {
        match e {
            egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                ..
            } => {
                if *key == egui::Key::Escape || *physical_key == Some(egui::Key::Escape) {
                    return Recorded::Cancel;
                }
                let Some(code) = physical_key.and_then(crate::platform::ptt::code_of) else {
                    continue;
                };
                if code == "Enter" || code == "NumpadEnter" || code == "Backspace" {
                    continue;
                }
                // The text the press typed, if it is one visible character.
                let typed = events[at + 1..].iter().find_map(|e| match e {
                    egui::Event::Text(t) => Some(t.as_str()),
                    _ => None,
                });
                let label = match typed {
                    Some(t) if t.chars().count() == 1 && t != " " => t.to_uppercase(),
                    _ => silent_key_label(code),
                };
                return Recorded::Key(code.to_owned(), label);
            }
            egui::Event::PointerButton {
                button,
                pressed: true,
                ..
            } => {
                let code = match button {
                    egui::PointerButton::Extra1 => "Mouse4",
                    egui::PointerButton::Extra2 => "Mouse5",
                    _ => continue,
                };
                return Recorded::Key(code.to_owned(), key_label(code));
            }
            _ => {}
        }
    }
    Recorded::Nothing
}

/// [`recorded`] for this frame; recording ends with a key or Esc.
fn record_key(ctx: &egui::Context, s: &mut State) -> Option<(String, String)> {
    match ctx.input(|i| recorded(&i.events)) {
        Recorded::Nothing => None,
        Recorded::Cancel => {
            s.recording = false;
            None
        }
        Recorded::Key(code, label) => {
            s.recording = false;
            Some((code, label))
        }
    }
}

// ----------------------------------------------------------------- video

const RESOLUTIONS: [u32; 5] = [480, 720, 1080, 1440, 2160];
const FRAME_RATES: [u32; 5] = [15, 24, 30, 45, 60];

/// The height and frame rate of a profile id (`balanced` = 720p30).
fn profile(id: &str) -> (bool, u32, u32) {
    if let Some((h, f)) = id.split_once('p')
        && let (Ok(h), Ok(f)) = (h.parse(), f.parse())
    {
        return (false, h, f);
    }
    match id {
        "detail" => (false, 1080, 30),
        "smooth" => (false, 720, 60),
        _ => (true, 720, 30),
    }
}

/// `profileSummary`.
fn summary(id: &str) -> String {
    let (auto, h, f) = profile(id);
    if auto {
        return texts::media_quality_auto().into();
    }
    let res = if h == 2160 {
        "4K".to_owned()
    } else {
        format!("{h}p")
    };
    format!("{res} · {f} FPS")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fields {
    Columns,
    Rows,
}

/// "Qualität" in the Live menu: the fields of
/// Settings → Video → Live, and under them when a running Live takes the
/// choice later.
pub(crate) fn live_quality(ui: &mut Ui, call: &gelabber_call::Call, p: &mut Prefs) {
    profile_fields(
        ui,
        "live-menu-profile",
        &mut p.screen_profile,
        true,
        Fields::Rows,
    );
    live_quality_waits(ui, call, "gelabber-live-menu-waits");
}

fn live_quality_waits(ui: &mut Ui, call: &gelabber_call::Call, id: &'static str) {
    if call.with_state(|s| s.live && s.live_quality_waits) {
        let words = texts::media_live_quality_waits();
        let muted = Theme::of(ui.ctx()).c.muted;
        let width = ui.available_width();
        gap(ui);
        controls::read_paragraph(ui, id, egui::Role::Status, words, HINT, muted, width);
    }
}

fn profile_fields(
    ui: &mut Ui,
    name: &str,
    value: &mut String,
    screen: bool,
    fields: Fields,
) -> bool {
    let (auto, h, f) = profile(value);
    let height = if auto && screen { 1080 } else { h };
    let width = ui.available_width();
    const SELECT_HEIGHT: f32 = 37.0;
    const LABELLED_HEIGHT: f32 = SELECT_HEIGHT + 16.8 + 4.0;
    const ROW_FIELD: f32 = 172.0;
    let half = (width - 12.0) / 2.0;
    let top = ui.cursor().min;
    let mut res = if auto {
        "auto".to_owned()
    } else {
        height.to_string()
    };
    let mut fps = if auto {
        "auto".to_owned()
    } else {
        f.to_string()
    };
    let res_opts: Vec<(String, String)> = std::iter::once((
        "auto".to_owned(),
        texts::media_quality_resolution_auto().to_owned(),
    ))
    .chain(RESOLUTIONS.iter().map(|r| {
        (
            r.to_string(),
            if *r == 2160 {
                "4K · 2160p".to_owned()
            } else {
                format!("{r}p")
            },
        )
    }))
    .collect();
    let fps_opts: Vec<(String, String)> = auto
        .then(|| {
            (
                "auto".to_owned(),
                texts::media_quality_frame_rate_auto().to_owned(),
            )
        })
        .into_iter()
        .chain(
            FRAME_RATES
                .iter()
                .map(|r| (r.to_string(), format!("{r} FPS"))),
        )
        .collect();
    let mut changed = false;
    for (i, (label, opts)) in [
        (texts::media_quality_resolution(), &res_opts),
        (texts::media_quality_frame_rate(), &fps_opts),
    ]
    .into_iter()
    .enumerate()
    {
        let nth = i as f32;
        let rect = match fields {
            Fields::Columns => Rect::from_min_size(
                pos2(top.x + nth * (half + 12.0), top.y),
                vec2(half, LABELLED_HEIGHT),
            ),
            Fields::Rows => Rect::from_min_size(
                pos2(
                    top.x + width - ROW_FIELD,
                    top.y + nth * (SELECT_HEIGHT + 6.0),
                ),
                vec2(ROW_FIELD, SELECT_HEIGHT),
            ),
        };
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        child.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let slot = if i == 0 { &mut res } else { &mut fps };
        match fields {
            Fields::Columns => {
                let subtle = Theme::of(ui.ctx()).c.subtle;
                controls::paint(&child, child.cursor().min, label, HINT, subtle);
                child.add_space(LABELLED_HEIGHT - SELECT_HEIGHT);
            }
            Fields::Rows => {
                let muted = Theme::of(ui.ctx()).c.muted;
                let block = Block::single(ui, label, HINT, muted);
                let at = pos2(top.x, rect.center().y - block.height() / 2.0);
                block.paint(ui.painter(), at);
            }
        }
        let id = format!("{name}-{i}");
        changed |= controls::select_named(&mut child, id, Some(label), opts, slot);
    }
    let used = match fields {
        Fields::Columns => LABELLED_HEIGHT,
        Fields::Rows => 2.0 * SELECT_HEIGHT + 6.0,
    };
    ui.allocate_exact_size(vec2(width, used), Sense::hover());
    if changed {
        let next = if res == "auto" {
            "balanced".to_owned()
        } else {
            let h: u32 = res.parse().unwrap_or(height);
            let f: u32 = if fps == "auto" {
                f
            } else {
                fps.parse().unwrap_or(f)
            };
            format!("{h}p{f}")
        };
        let next = if fps != "auto" && res == "auto" && auto {
            // A frame rate chosen on automatic keeps the 720p default.
            format!("{height}p{fps}")
        } else {
            next
        };
        if *value != next {
            *value = next;
            return true;
        }
    }
    false
}

fn mbit(bits: f64) -> String {
    texts::mbit(bits / 1_000_000.0)
}

fn background_name(id: &str) -> &'static str {
    match id {
        "blur" => texts::media_camera_background_blur(),
        "dusk" => texts::media_camera_background_dusk(),
        "sea" => texts::media_camera_background_sea(),
        "forest" => texts::media_camera_background_forest(),
        "sand" => texts::media_camera_background_sand(),
        _ => texts::media_camera_background_off(),
    }
}

pub fn video(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = &theme.c;
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    reset_answered(&ctx, app, &mut p);
    refresh_lists(ui, app, "video");
    let listed = app.call.with_state(|s| s.devices.clone());
    controls::column(ui, ui.available_width().min(720.0), |ui| {
        group_head(
            ui,
            texts::media_camera_title(),
            Some(&summary(&p.camera_profile)),
        );
        setting_row(ui, texts::media_camera_device(), false, |ui| {
            if controls::select(
                ui,
                "video-input",
                &devices(&listed.cameras),
                &mut p.video_input_id,
            ) {
                app.call.set_camera_device(chosen(&p.video_input_id));
            }
        });
        setting_row(ui, texts::media_camera_background(), false, |ui| {
            let options =
                prefs::CAMERA_BACKGROUNDS.map(|id| (id.to_owned(), background_name(id).to_owned()));
            controls::select(ui, "camera-background", &options, &mut p.camera_background);
            if p.camera_background != "off" {
                gap(ui);
                // A preview that failed says it already.
                let previewed = !matches!(app.call.camera_preview(), CameraPreview::Failed(_));
                let problem = app.call.background_problem().filter(|_| previewed);
                let (role, words) = match problem {
                    Some(problem) => (egui::Role::Status, problem.text()),
                    None => (egui::Role::Label, texts::media_camera_background_hint()),
                };
                let id = "gelabber-camera-background-note";
                let width = ui.available_width();
                controls::read_paragraph(ui, id, role, words, HINT, c.muted, width);
            }
        });
        if app.call.with_state(camera_preview::available) {
            setting_row(ui, texts::media_camera_preview(), false, |ui| {
                camera_preview::in_settings(ui, app);
            });
        }
        setting_row(ui, texts::media_camera_ask_first(), false, |ui| {
            let why = texts::media_camera_ask_first_hint();
            switch_line(ui, "camera-preview", why, &mut p.camera_preview, false);
        });
        setting_row(ui, texts::media_quality_label(), true, |ui| {
            let value = &mut p.camera_profile;
            profile_fields(ui, "camera-stream-profile", value, false, Fields::Columns);
        });
        ui.add_space(20.0);

        group_head(
            ui,
            texts::media_live_title(),
            Some(&summary(&p.screen_profile)),
        );
        setting_row(ui, texts::media_quality_label(), false, |ui| {
            let value = &mut p.screen_profile;
            profile_fields(ui, "screen-stream-profile", value, true, Fields::Columns);
            gap(ui);
            hint(ui, texts::media_live_quality_hint());
            live_quality_waits(ui, app.call, "gelabber-live-quality-waits");
        });
        // "Text scharf halten" (GEL-26); the same switch sits in the Live menu.
        setting_row(ui, texts::media_live_keep_sharp(), false, |ui| {
            let mut sharp = p.screen_mode == "sharp";
            let hint = if sharp {
                texts::media_live_keep_sharp_on()
            } else {
                texts::media_live_keep_sharp_off()
            };
            if switch_line(ui, "screen-keep-sharp", hint, &mut sharp, false).changed() {
                p.screen_mode = if sharp { "sharp" } else { "smooth" }.into();
            }
        });
        setting_row(ui, texts::media_live_auto_watch(), false, |ui| {
            let name = texts::media_live_auto_watch();
            let on = &mut p.auto_watch_lives;
            let hint = texts::media_live_auto_watch_hint();
            let switch = switch_line(ui, "auto-watch-lives", hint, on, false);
            switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, name));
        });
        setting_row(ui, texts::media_live_share_sound(), false, |ui| {
            // `sharesSourceAudio` where "every application" leaves Gelabber
            // out: unchosen means on, so off is a choice to keep.
            let mut on = p.source_audio_share != "off";
            if switch_line(
                ui,
                "share-source-audio",
                texts::media_live_share_sound_hint(),
                &mut on,
                false,
            )
            .changed()
            {
                p.source_audio_share = if on { "on" } else { "off" }.into();
            }
        });
        // `SourceAudioApp`: whose sound a Live carries; a saved application
        // that is quiet now stays selectable.
        setting_row(ui, texts::media_live_sound_from(), true, |ui| {
            let saved = &p.source_audio_app;
            let (options, mut chosen) = sound_app::options(&listed.apps, saved, saved);
            let was_open = controls::select_open(ui.ctx(), "source-audio-app");
            if controls::select(ui, "source-audio-app", &options, &mut chosen) {
                p.source_audio_app = chosen;
            }
            // The list asks again as it opens (`onFocus={load}`).
            if !was_open && controls::select_open(ui.ctx(), "source-audio-app") {
                app.call.refresh_devices();
            }
        });
        ui.add_space(20.0);

        let limit = if p.video_upload_limit > 0.0 {
            Some(p.video_upload_limit)
        } else if p.economy_mode {
            Some(2_500_000.0)
        } else {
            None
        };
        let badge = limit
            .map(mbit)
            .unwrap_or_else(|| texts::media_upload_no_limit_badge().into());
        group_head(ui, texts::media_upload_title(), Some(&badge));
        setting_row(ui, texts::media_upload_economy(), false, |ui| {
            let text_s = if p.economy_mode {
                texts::media_upload_economy_on(&mbit(limit.unwrap_or(2_500_000.0)))
            } else {
                texts::media_upload_economy_off(&mbit(2_500_000.0))
            };
            switch_line(ui, "economy-mode", &text_s, &mut p.economy_mode, false);
        });
        setting_row(ui, texts::media_upload_video_limit(), true, |ui| {
            let first = if p.economy_mode {
                texts::media_upload_economy_limit(&mbit(2_500_000.0))
            } else {
                texts::media_upload_no_limit().to_owned()
            };
            let top = ui.cursor().min;
            let mut x = top.x;
            for (i, label) in [first.as_str(), texts::media_upload_custom_limit()]
                .iter()
                .enumerate()
            {
                let checked = if i == 0 {
                    p.video_upload_limit == 0.0
                } else {
                    p.video_upload_limit > 0.0
                };
                let b = Block::single(ui, label, text::UI, c.text);
                let w = 1.0 + 12.0 + 20.0 + 8.0 + b.width() + 12.0 + 1.0;
                let rect = Rect::from_min_size(pos2(x, top.y), vec2(w, 36.0));
                let id = controls::scoped(ui.ctx(), Id::unique(("gelabber-upload-mode", i)));
                let response = ui.interact(rect, id, Sense::click());
                let painter = ui.painter();
                painter.rect(
                    rect,
                    corner(theme.radius.md),
                    if checked {
                        c.selected
                    } else {
                        Color32::TRANSPARENT
                    },
                    Stroke::new(1.0, if checked { c.accent } else { c.border }),
                    StrokeKind::Inside,
                );
                controls::radio_mark(ui, pos2(rect.left() + 13.0, rect.top() + 8.0), checked);
                b.paint(
                    ui.painter(),
                    pos2(
                        rect.left() + 13.0 + 20.0 + 8.0,
                        rect.center().y - b.height() / 2.0,
                    ),
                );
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() && !checked {
                    p.video_upload_limit = if i == 0 { 0.0 } else { 10_000_000.0 };
                    s.limit_text = None;
                    s.limit_checked = false;
                }
                x += w + 10.0;
            }
            ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
            if p.video_upload_limit > 0.0 {
                gap(ui);
                let typed = s
                    .limit_text
                    .clone()
                    .unwrap_or_else(|| stored_limit_text(p.video_upload_limit));
                // A value the field does not accept keeps the stored limit;
                // once the field is left, it says so with the range.
                let error =
                    (s.limit_checked && limit_rejected(&typed, p.video_upload_limit)).then(|| {
                        let (min, max) = VIDEO_UPLOAD_LIMIT_MBIT;
                        texts::media_upload_custom_limit_error(
                            min,
                            max,
                            &mbit(p.video_upload_limit),
                        )
                    });
                let mut field_id = None;
                controls::row(ui, 8.0, 37.0, |ui| {
                    let mut t = typed.clone();
                    let rect = Rect::from_min_size(ui.cursor().min, vec2(128.0, 37.0));
                    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                    let field = ("video-upload-limit", controls::id_scope(ui.ctx()));
                    let out = crate::widgets::TextField::new(field, &mut t)
                        .name(texts::media_upload_custom_limit_label())
                        .invalid(error.is_some())
                        .show(&mut child);
                    ui.advance_cursor_after_rect(rect);
                    field_id = Some(out.response.id);
                    if out.response.changed() {
                        if let Some(v) = upload_limit_from_field(&t) {
                            p.video_upload_limit = v;
                        }
                        s.limit_text = Some(t);
                        // Typing again: no error until the field is left
                        // again.
                        s.limit_checked = false;
                    }
                    // Leaving the field, also by Enter.
                    if out.response.lost_focus() {
                        s.limit_checked = true;
                    }
                    ui.add_space(8.0);
                    controls::paint(
                        ui,
                        pos2(ui.cursor().min.x, rect.center().y - 8.4),
                        texts::media_upload_custom_limit_unit(),
                        HINT,
                        c.muted,
                    );
                });
                // This frame's typing or leaving may change what the
                // field says: draw that at once.
                let now = s.limit_checked
                    && s.limit_text
                        .as_deref()
                        .is_some_and(|t| limit_rejected(t, p.video_upload_limit));
                if now != error.is_some() {
                    ui.ctx().request_repaint();
                }
                if let Some(error) = &error {
                    gap(ui);
                    let w = ui.available_width();
                    let rect = controls::paragraph(ui, error, HINT, c.danger, w);
                    // The field's description and an alert, as the web's
                    // `aria-describedby` and `role="alert"`.
                    if let Some(id) = field_id {
                        ui.ctx().accesskit_node_builder(id, |node| {
                            node.set_description(error.as_str())
                        });
                    }
                    let id = controls::scoped(ui.ctx(), Id::unique("gelabber-upload-limit-error"));
                    let alert = ui.interact(rect, id, Sense::hover());
                    crate::widgets::announce(&alert, egui::Role::Alert, error);
                }
            }
            gap(ui);
            hint(ui, texts::media_upload_limit_hint());
        });
        ui.add_space(20.0);
        let w = ui.available_width();
        controls::paragraph(ui, texts::media_apply_note(), HINT, c.subtle, w);
        ui.add_space(20.0);
        disclosure(
            ui,
            "trouble-video",
            texts::media_trouble_title(),
            None,
            &mut s.trouble_video_open,
            |ui| troubleshooting(ui, app.call, Some(&mut p.video)),
        );
    });
    if p != before {
        prefs::update(&ctx, |x| *x = p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_global_key_note_follows_the_binding() {
        use crate::platform::PttStatus;
        assert_eq!(
            global_key_note(None, true, false),
            "Die globale Taste wird eingerichtet …"
        );
        let bound = PttStatus::Bound {
            trigger: Some("F13".into()),
        };
        assert_eq!(
            global_key_note(Some(&bound), true, false),
            "Global aktiv: F13."
        );
        let desktop = PttStatus::Bound { trigger: None };
        let note = global_key_note(Some(&desktop), true, false);
        assert!(note.starts_with("Global aktiv. Unter Linux bestimmt der Desktop die Taste:"));
        assert!(note.ends_with("in die hyprland.conf."));
        assert!(note.contains("„bind = , <Taste>, global, gelabber:push-to-talk“"));
        assert_eq!(
            global_key_note(Some(&desktop), true, true),
            "Global aktiv, auch wenn ein anderes Fenster vorne ist."
        );
        let failed = PttStatus::Failed {
            reason: "Kein GlobalShortcuts-Portal".into(),
        };
        assert_eq!(
            global_key_note(Some(&failed), true, false),
            "Die Taste wirkt nur, solange Gelabber im Vordergrund ist: Kein GlobalShortcuts-Portal"
        );
        // Outside a call nothing is bound yet: what the key will do.
        assert!(
            global_key_note(None, false, false)
                .starts_with("Während eines Anrufs hört die App die Taste auch")
        );
    }

    #[test]
    fn playback_scale_keeps_100_in_the_middle() {
        assert_eq!(playback_position(1.0), 100.0);
        assert_eq!(playback_volume(100.0), 1.0);
        assert_eq!(playback_volume(200.0), 4.0);
        assert_eq!(playback_position(0.5), 50.0);
    }

    #[test]
    fn profiles_and_labels() {
        assert_eq!(summary("balanced"), "Automatisch");
        assert_eq!(summary("2160p60"), "4K · 60 FPS");
        assert_eq!(mbit(2_500_000.0), "2,5 Mbit/s");
        assert_eq!(mbit(10_000_000.0), "10 Mbit/s");
        assert_eq!(key_label("KeyV"), "V");
        assert_eq!(key_label("ControlLeft"), "Control links");
        assert_eq!(key_label("Numpad0"), "Num 0");
        // A name stored in either language is the key's own, whatever the
        // interface shows now; a typed character is not.
        assert!(named_key("Mouse4", "Maustaste 4"));
        assert!(named_key("Mouse4", "Mouse button 4"));
        assert!(named_key("ShiftLeft", "Left Shift"));
        assert!(!named_key("KeyZ", "Y"));
    }

    #[test]
    fn the_window_matches_what_was_pressed_and_old_keys_as_before() {
        use egui::Key;
        // QWERTZ: Z recorded at the place KeyY is the key that types Z.
        assert_eq!(window_key("KeyY", "Z"), Some(WindowKey::Logical(Key::Z)));
        // Recorded before places: the stored names match as they did.
        assert_eq!(window_key("KeyZ", "Z"), Some(WindowKey::Logical(Key::Z)));
        assert_eq!(window_key("KeyA", ""), Some(WindowKey::Logical(Key::A)));
        assert_eq!(
            window_key("Backtick", "Backtick"),
            Some(WindowKey::Logical(Key::Backtick))
        );
        assert_eq!(
            window_key("Up", "Up"),
            Some(WindowKey::Logical(Key::ArrowUp))
        );
        assert_eq!(
            window_key("Minus", "Minus"),
            Some(WindowKey::Logical(Key::Minus))
        );
        assert_eq!(
            window_key("Space", "Leertaste"),
            Some(WindowKey::Logical(Key::Space))
        );
        // Keys without a character of their own in egui go by place.
        assert_eq!(
            window_key("BracketLeft", "Ü"),
            Some(WindowKey::Place(Key::OpenBracket))
        );
        assert_eq!(
            window_key("Backquote", "^"),
            Some(WindowKey::Place(Key::Backtick))
        );
        assert_eq!(
            window_key("Minus", "SS"),
            Some(WindowKey::Place(Key::Minus))
        );
        assert_eq!(window_key("", ""), None);
    }

    fn press(logical: egui::Key, physical: Option<egui::Key>) -> egui::Event {
        egui::Event::Key {
            key: logical,
            physical_key: physical,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// The key's place is recorded, as the global binding listens by place.
    #[test]
    fn the_recorder_keeps_the_place_and_names_the_character() {
        use egui::Key;
        let key = |code: &str, label: &str| Recorded::Key(code.into(), label.into());
        // QWERTZ: the key labelled Z sits where US keyboards have Y.
        assert_eq!(
            recorded(&[press(Key::Z, Some(Key::Y)), egui::Event::Text("z".into())]),
            key("KeyY", "Z")
        );
        assert_eq!(
            recorded(&[press(Key::ArrowUp, Some(Key::ArrowUp))]),
            key("ArrowUp", "ArrowUp")
        );
        assert_eq!(
            recorded(&[press(Key::Backtick, Some(Key::Backtick))]),
            key("Backquote", "^")
        );
        // On a US keyboard the same place types a character, which names it.
        assert_eq!(
            recorded(&[
                press(Key::Backtick, Some(Key::Backtick)),
                egui::Event::Text("`".into())
            ]),
            key("Backquote", "`")
        );
        assert_eq!(
            recorded(&[press(Key::ShiftLeft, Some(Key::ShiftLeft))]),
            key("ShiftLeft", "Shift links")
        );
        assert_eq!(
            recorded(&[
                press(Key::Space, Some(Key::Space)),
                egui::Event::Text(" ".into())
            ]),
            key("Space", "Leertaste")
        );
        assert_eq!(
            recorded(&[press(Key::Escape, Some(Key::Escape))]),
            Recorded::Cancel
        );
        assert_eq!(
            recorded(&[press(Key::Enter, Some(Key::Enter))]),
            Recorded::Nothing
        );
    }
}
