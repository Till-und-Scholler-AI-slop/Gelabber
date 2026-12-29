//! The quick call settings (voice/QuickCallSettings.tsx, room.css
//! `.voice-quick`), width 312. Before a call they open from the voice
//! room's gear: microphone, speaker and camera, the two volumes, voice
//! activation or push-to-talk, and the way to Settings → Audio. In a call
//! each arrow of the call bar opens its own ([`Panel`]).

use egui::{Id, Rect, Response, Sense, Ui, UiBuilder, vec2};
use gelabber_call::{CallStatus, Device, Devices, MicStatus, logic};
use gelabber_client::VoiceRights;
use gelabber_i18n::voice_settings as texts;

use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::prefs::Prefs;
use crate::screens::settings::{controls, prefs};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::Popover;

/// What a popover of the quick settings holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    /// The voice room's gear before a call (`QuickCallSettings`).
    Call,
    /// The call bar microphone's arrow (`MicrophoneSettings`): device,
    /// level, gain, how it opens, noise filter and its test.
    Input,
    /// The call bar headset's arrow (`OutputSettings`): speaker and the
    /// call's volumes.
    Output,
}

/// The device choices: the system default, then what the call lists. The
/// desktop app names the default "Systemstandard" (`deviceChoices`), with
/// its device where the listing names it (PulseAudio lists it first, with
/// the id "" and the name "default: <its device>").
pub fn device_options(list: &[Device]) -> Vec<(String, String)> {
    let named = list
        .iter()
        .find(|d| d.id.is_empty())
        .and_then(|d| d.label.strip_prefix("default: "))
        .filter(|name| !name.is_empty());
    let standard = named.map_or_else(
        || texts::devices_system_default().to_owned(),
        texts::devices_system_default_named,
    );
    std::iter::once((String::new(), standard))
        .chain(
            list.iter()
                .filter(|d| !d.id.is_empty())
                .map(|d| (d.id.clone(), d.label.clone())),
        )
        .collect()
}

fn open_id() -> Id {
    Id::unique("gelabber-voice-quick-open")
}

/// Opens the popover at `anchor`, the rect of a control that calls
/// [`button`] (the call bar's "Mikrofon wählen" at the microphone's arrow).
pub fn open_at(ctx: &egui::Context, anchor: Rect) {
    ctx.data_mut(|d| d.insert_temp(open_id(), Some(anchor)));
}

/// Opens and closes the popover with `panel` from the gear or arrow
/// `response` at `anchor`.
pub fn button(ui: &mut Ui, app: &mut AppCtx, response: Response, anchor: Rect, panel: Panel) {
    let ctx = ui.ctx().clone();
    let open: Option<Rect> = ctx.data(|d| d.get_temp(open_id())).flatten();
    let same = open.is_some_and(|r| (r.center() - anchor.center()).length() < 1.0);
    if response.clicked() {
        let next = if same { None } else { Some(anchor) };
        ctx.data_mut(|d| d.insert_temp(open_id(), next));
        return;
    }
    if !same {
        return;
    }
    let shown = Popover::new("voice-quick", anchor)
        .min_width(312.0)
        .align_end()
        .show(&ctx, |ui| content(ui, app, panel));
    match shown {
        Some(false) => {}
        Some(true) | None => {
            ctx.data_mut(|d| d.insert_temp(open_id(), None::<Rect>));
        }
    }
}

/// The stream sound button's popover (`CallSoundButton`, width 264): the
/// Live sound's mute and, while the viewer hid a watched Live's floating
/// view, the way back. The volumes are the headset arrow's
/// ([`Panel::Output`]; GEL-515, F20).
pub fn sound_button(ui: &mut Ui, response: Response, anchor: Rect) {
    let ctx = ui.ctx().clone();
    let id = Id::unique("gelabber-voice-sound-open");
    let mut open: bool = ctx.data(|d| d.get_temp(id)).unwrap_or(false);
    if response.clicked() {
        open = !open;
        ctx.data_mut(|d| d.insert_temp(id, open));
        return;
    }
    if !open {
        return;
    }
    let shown = Popover::new("voice-sound", anchor)
        .align_end()
        .min_width(264.0)
        .show(&ctx, |ui| {
            ui.set_width(264.0 - 18.0);
            let width = 264.0 - 18.0 - 12.0;
            let left = ui.cursor().min.x + 6.0;
            ui.add_space(6.0);
            let muted = prefs::get(ui.ctx()).source_audio_muted;
            let mut mute = muted;
            let label = texts::output_mute_live_sound();
            switch_row(ui, "all-lives-mute", label, &mut mute, left, width);
            if mute != muted {
                prefs::update(ui.ctx(), |p| p.source_audio_muted = mute);
            }
            ui.add_space(8.0);
            // While the viewer hid a watched Live's floating view: the way
            // back, next to that Live's sound (GEL-147).
            if super::floating::hidden(ui.ctx()).is_some() {
                let theme = Theme::of(ui.ctx());
                let top = ui.cursor().min;
                let width = 264.0 - 18.0;
                crate::widgets::rule_h(ui.painter(), theme.c.border, top.x..=top.x + width, top.y);
                let label = gelabber_i18n::voice::float_show();
                if super::chips::ghost_row(ui, label, top.x, width).clicked() {
                    super::floating::show_again(ui.ctx());
                    return false;
                }
            }
            true
        });
    if shown != Some(true) {
        ctx.data_mut(|d| d.insert_temp(id, false));
    }
}

/// A `Switch` as a `.ui-choice-row--between`: the label left, the switch
/// right, 36 high; the whole row toggles it.
pub(super) fn switch_row(ui: &mut Ui, id: &str, label: &str, on: &mut bool, left: f32, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    let top = ui.cursor().min.y;
    ui.allocate_exact_size(vec2(ui.available_width().max(1.0), 36.0), Sense::hover());
    let rect = Rect::from_min_size(egui::pos2(left, top), vec2(width, 36.0));
    let response = ui.interact(rect, Id::unique(("voice-switch-row", id)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, label));
    crate::widgets::popover::focus_first(&response);
    let block = Block::single(ui, label, text::UI, c.text);
    block.paint(
        ui.painter(),
        egui::pos2(rect.left(), rect.center().y - block.height() / 2.0),
    );
    let at = Rect::from_min_size(
        egui::pos2(rect.right() - 38.0, rect.center().y - 11.0),
        vec2(38.0, 22.0),
    );
    let changed = controls::place(ui, UiBuilder::new().max_rect(at).id_salt(id), |ui| {
        ui.add(crate::widgets::Switch::new(on)).changed()
    });
    if response.clicked() && !changed {
        *on = !*on;
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// `CallSound`: the call's volume and the stream's, with the stream's mute
/// after its percentage, and why both are off while deafened; drawn into
/// `rect` (its width is the rows'). Returns the rect it used.
pub fn call_sound(ui: &mut Ui, rect: Rect, deafened: bool) -> Rect {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = rect.width();
    let mut p = prefs::get(ui.ctx());
    let before = p.clone();
    let used = controls::place(ui, UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let voices = &mut p.output_volume;
        volume(
            ui,
            "sound-voices",
            texts::output_calls(),
            voices,
            deafened,
            width,
            0.0,
        );
        ui.add_space(14.0);
        let stream_muted = p.source_audio_muted;
        let row_top = ui.cursor().min.y;
        let off = deafened || stream_muted;
        let stream = &mut p.source_audio_volume;
        volume(
            ui,
            "sound-stream",
            texts::output_live_sound(),
            stream,
            off,
            width,
            38.0,
        );
        // The 30px mute after the percentage, reaching into the gaps.
        let toggle = Rect::from_min_size(
            egui::pos2(rect.right() - 30.0, row_top + 16.8 / 2.0 - 15.0),
            vec2(30.0, 30.0),
        );
        let label = if stream_muted {
            texts::quick_unmute_live_sound()
        } else {
            texts::output_mute_live_sound()
        };
        let hit = ui.interact(toggle, Id::unique("sound-stream-mute"), Sense::click());
        hit.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, texts::output_mute_live_sound())
        });
        let hit = hit.on_hover_text(label);
        // A `.voice-control-compact` outside the dock: the surface in a
        // border, the danger colour while muted.
        let fill = if hit.hovered() { c.hover } else { c.surface };
        let fg = if stream_muted { c.danger } else { c.text };
        ui.painter().rect(
            toggle,
            crate::theme::corner(theme.radius.md),
            fill,
            egui::Stroke::new(1.0, c.border),
            egui::StrokeKind::Inside,
        );
        crate::icons::paint_centered(
            ui.painter(),
            if stream_muted {
                crate::icons::Icon::SpeakerOff
            } else {
                crate::icons::Icon::Speaker
            },
            toggle,
            16.0,
            fg,
        );
        if hit.clicked() {
            p.source_audio_muted = !stream_muted;
        }
        if deafened {
            ui.add_space(14.0 - 6.0);
            let b = Block::single(ui, texts::quick_deafened(), text::META, c.muted);
            let (r, response) = ui.allocate_exact_size(vec2(width, b.height()), Sense::hover());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, true, texts::quick_deafened())
            });
            b.paint(ui.painter(), r.min);
        }
        ui.min_rect()
    });
    if p != before {
        prefs::update(ui.ctx(), |q| *q = p);
    }
    used
}

/// A way out of the popover at its end.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    /// "Mikrofon testen": its dialog.
    Test,
    /// "Alle Audioeinstellungen →": Settings → Audio.
    All,
}

/// The fields of `panel`; returns true once one of its links was pressed,
/// which closes the popover.
fn content(ui: &mut Ui, app: &mut AppCtx, panel: Panel) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let ctx = ui.ctx().clone();
    let width = 312.0 - 18.0 - 12.0;
    ui.set_width(312.0 - 18.0);
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    // The device lists as the system has them now.
    if crate::widgets::popover::opening(&ctx) {
        app.call.refresh_devices();
    }
    let devices = app.call.with_state(|s| s.devices.clone());
    let rect = Rect::from_min_size(ui.cursor().min + vec2(6.0, 6.0), vec2(width, 800.0));
    let mut link = None;
    let used = controls::place(ui, UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let links: &[(&str, Link)] = match panel {
            Panel::Call => {
                call_fields(ui, app, &mut p, &devices, width);
                &[(texts::quick_all_settings(), Link::All)]
            }
            Panel::Input => {
                input_fields(ui, app, &mut p, &devices, width);
                &[
                    (texts::input_test_microphone(), Link::Test),
                    (texts::quick_all_settings(), Link::All),
                ]
            }
            Panel::Output => {
                output_fields(ui, app, &mut p, &devices, width);
                &[(texts::quick_all_settings(), Link::All)]
            }
        };
        ui.add_space(14.0);
        let top = ui.cursor().min;
        // Full width under one rule, square, the label at the start.
        crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
        for (label, which) in links {
            if super::chips::ghost_row(ui, label, top.x, width).clicked() {
                link = Some(*which);
            }
        }
        ui.min_rect()
    });
    ui.allocate_exact_size(
        vec2(312.0 - 18.0, used.height() + 6.0 + 2.0),
        Sense::hover(),
    );
    if p != before {
        prefs::update(&ctx, |q| *q = p);
    }
    match link {
        Some(Link::All) => {
            crate::screens::settings::open_media(&ctx, crate::screens::settings::MediaTarget::Audio)
        }
        Some(Link::Test) => super::dialogs::open_mic_test(&ctx, app.call),
        None => {}
    }
    link.is_some()
}

/// A field's caption (`.voice-quick-field > label`, `.voice-quick-caption`)
/// 6px over what it names.
fn caption(ui: &mut Ui, s: &str, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    let b = Block::single(ui, s, text::META.weight(600.0), c.muted);
    let (r, response) = ui.allocate_exact_size(vec2(width, b.height()), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, s));
    b.paint(ui.painter(), r.min);
    ui.add_space(6.0);
}

/// A warning under a field (`.voice-quick-warning`): the icon, 6px, then
/// the words in the text colour.
/// A warning under a field (`.voice-quick-warning`): the mark, then the
/// words; `role` a label, or a status where it comes while one looks.
pub(super) fn warning(ui: &mut Ui, words: &str, width: f32, role: egui::Role) {
    let c = Theme::of(ui.ctx()).c;
    let b = Block::wrapped(ui, words, text::META, c.text, width - 14.0 - 6.0);
    let (r, response) = ui.allocate_exact_size(vec2(width, b.height()), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, words));
    icons::paint(
        ui.painter(),
        Icon::Warning,
        egui::pos2(r.left(), r.center().y - 7.0),
        14.0,
        c.warning,
    );
    b.paint(ui.painter(), egui::pos2(r.left() + 14.0 + 6.0, r.top()));
}

/// A muted line under a field (`.voice-quick-note`).
fn note(ui: &mut Ui, s: &str, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    let b = Block::wrapped(ui, s, text::META, c.muted, width);
    let (r, response) = ui.allocate_exact_size(vec2(width, b.height()), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, s));
    b.paint(ui.painter(), r.min);
}

/// The microphone's select; another one goes to the call at once.
fn microphone(ui: &mut Ui, app: &mut AppCtx, p: &mut Prefs, devices: &Devices, width: f32) {
    caption(ui, texts::input_microphone(), width);
    if controls::select(
        ui,
        "quick-mic",
        &device_options(&devices.inputs),
        &mut p.audio_input_id,
    ) {
        app.call
            .set_input(Some(p.audio_input_id.clone()).filter(|s| !s.is_empty()));
    }
}

/// Under the microphone's select when the system lists one microphone and
/// no other (`NoOtherMicrophone`, GEL-515): the select alone would not say
/// that nothing else was found. Nothing listed yet (or no engine to list
/// them) says nothing, as the web waits for its list.
fn no_other_microphone(ui: &mut Ui, devices: &Devices, width: f32) {
    if devices.inputs.iter().filter(|d| !d.id.is_empty()).count() == 1 {
        ui.add_space(6.0);
        note(ui, texts::quick_no_other_mic(), width);
    }
}

/// `SendLevel`: what the call sends, while joined with the mic live.
fn send_level(ui: &mut Ui, app: &mut AppCtx, width: f32) {
    let me = app.client.with_state(|s| s.me().map(|m| m.id));
    let level = me
        .and_then(|id| app.call.levels().get(&id).copied())
        .unwrap_or(0.0);
    let value = (f64::from(level) * logic::NATIVE_METER_SCALE)
        .round()
        .min(100.0);
    super::dialogs::meter(ui, value, width).widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Meter, true, texts::quick_send_level())
    });
    ui.ctx().request_repaint_after(logic::SPEAKING_POLL);
}

/// The noise filter and what runs (`NoiseFilterField`).
fn noise_filter(ui: &mut Ui, app: &mut AppCtx, p: &mut Prefs, width: f32) {
    caption(ui, texts::quick_noise_filter(), width);
    let filters: Vec<(String, String)> = crate::screens::settings::media::PROCESSING_MODES
        .iter()
        .map(|(mode, name, _)| ((*mode).to_owned(), name().to_owned()))
        .collect();
    controls::select(ui, "quick-filter", &filters, &mut p.processing_mode);
    // What runs (`noiseFilterStatus`): where it is not the chosen one, what
    // runs instead, why and what to do (GEL-233); else the chosen filter's
    // short hint, or that Strong loads.
    let state = app.call.state();
    if let Some(mismatch) = super::diagnostics::filter_mismatch(&p.processing_mode, &state) {
        ui.add_space(6.0);
        let words = mismatch.text(&p.processing_mode);
        warning(ui, &words, width, egui::Role::Status);
        if mismatch.retry() {
            ui.add_space(8.0);
            let label = gelabber_i18n::common::try_again();
            let c = Theme::of(ui.ctx()).c;
            let w = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 26.0;
            let r = Rect::from_min_size(ui.cursor().min, vec2(w, 32.0));
            if ui
                .put(r, crate::widgets::Button::new(label).small())
                .clicked()
            {
                app.call.retry_noise_filter();
            }
        }
    } else if let Some(s) = filter_status(&state, &p.processing_mode, &p.audio_input_id) {
        ui.add_space(6.0);
        note(ui, &s, width);
    }
}

/// Voice activation or push-to-talk, and the word when no key is set. A
/// call's server without voice activity allows push-to-talk only (GEL-84):
/// the choice is not offered there, and stays for the other servers.
fn voice_input(ui: &mut Ui, p: &mut Prefs, rights: VoiceRights, width: f32) {
    if rights.voice_activity {
        let selected = usize::from(p.voice_input == "ptt");
        if let Some(i) = controls::chips(
            ui,
            "quick-mode",
            &[texts::ptt_activity(), texts::ptt_ptt()],
            selected,
            32.0,
            None,
        ) {
            p.voice_input = if i == 1 { "ptt" } else { "activity" }.into();
        }
    } else {
        note(ui, texts::quick_ptt_only(), width);
    }
    if rights.push_to_talk(p.voice_input == "ptt")
        && p.shortcuts
            .effective(crate::shortcuts::CallAction::PushToTalk)
            .is_none()
    {
        ui.add_space(14.0 - 6.0);
        note(ui, texts::quick_no_key(), width);
    }
}

/// Before a call: what fits under the room's gear in a small window.
fn call_fields(ui: &mut Ui, app: &mut AppCtx, p: &mut Prefs, devices: &Devices, width: f32) {
    microphone(ui, app, p, devices, width);
    no_other_microphone(ui, devices, width);
    ui.add_space(14.0);
    caption(ui, texts::output_speaker(), width);
    if controls::select(
        ui,
        "quick-speaker",
        &device_options(&devices.outputs),
        &mut p.audio_output_id,
    ) {
        app.call
            .set_output(Some(p.audio_output_id.clone()).filter(|s| !s.is_empty()));
    }
    ui.add_space(14.0);
    caption(ui, texts::camera_title(), width);
    if controls::select(
        ui,
        "quick-camera",
        &device_options(&devices.cameras),
        &mut p.video_input_id,
    ) {
        app.call
            .set_camera_device(Some(p.video_input_id.clone()).filter(|s| !s.is_empty()));
    }
    ui.add_space(14.0);
    volume(
        ui,
        "quick-voices",
        texts::output_calls(),
        &mut p.output_volume,
        false,
        width,
        0.0,
    );
    ui.add_space(14.0);
    let muted = p.source_audio_muted;
    volume(
        ui,
        "quick-stream",
        texts::output_live_sound(),
        &mut p.source_audio_volume,
        muted,
        width,
        0.0,
    );
    ui.add_space(14.0);
    let rights = app.call.with_state(|s| s.rights);
    voice_input(ui, p, rights, width);
}

/// The microphone's arrow: the device (and whether it sends nothing),
/// the level the others hear, the gain, how it opens and the noise filter.
fn input_fields(ui: &mut Ui, app: &mut AppCtx, p: &mut Prefs, devices: &Devices, width: f32) {
    microphone(ui, app, p, devices, width);
    // Opened from the notice: the device that sends nothing.
    if app.call.with_state(|s| s.mic_silent) {
        ui.add_space(6.0);
        warning(ui, texts::quick_no_signal(), width, egui::Role::Label);
    }
    no_other_microphone(ui, devices, width);
    let (joined, live) = app.call.with_state(|s| {
        (
            s.status == CallStatus::Connected,
            !s.muted && s.mic == MicStatus::Live,
        )
    });
    if joined && live {
        ui.add_space(14.0);
        caption(ui, texts::quick_send_level(), width);
        send_level(ui, app, width);
    }
    ui.add_space(14.0);
    let mut gain = (p.input_gain * 100.0).round();
    let shown = texts::percent(&gain.to_string());
    if slider_row(
        ui,
        "quick-gain",
        texts::input_gain(),
        &mut gain,
        &shown,
        false,
        width,
    ) {
        p.input_gain = gain / 100.0;
    }
    ui.add_space(14.0);
    caption(ui, texts::ptt_mode_label(), width);
    let rights = app.call.with_state(|s| s.rights);
    voice_input(ui, p, rights, width);
    ui.add_space(14.0);
    noise_filter(ui, app, p, width);
}

/// The headset's arrow: the speaker and the call's volumes as the bar's
/// other popovers show them (`CallSound`: off while deafened, with the
/// Live sound's mute).
fn output_fields(ui: &mut Ui, app: &mut AppCtx, p: &mut Prefs, devices: &Devices, width: f32) {
    caption(ui, texts::output_speaker(), width);
    if controls::select(
        ui,
        "quick-speaker",
        &device_options(&devices.outputs),
        &mut p.audio_output_id,
    ) {
        app.call
            .set_output(Some(p.audio_output_id.clone()).filter(|s| !s.is_empty()));
    }
    ui.add_space(14.0);
    // `call_sound` reads and writes the preferences itself.
    if *p != prefs::get(ui.ctx()) {
        let changed = p.clone();
        prefs::update(ui.ctx(), |q| *q = changed);
    }
    let deafened = app.call.with_state(|s| s.deafened);
    let area = Rect::from_min_size(ui.cursor().min, vec2(width, 400.0));
    let used = call_sound(ui, area, deafened);
    ui.allocate_exact_size(vec2(width, used.height()), Sense::hover());
    *p = prefs::get(ui.ctx());
}

/// The line under the noise filter (web `noiseFilterStatus`): the chosen
/// filter's short hint while it runs, else what Settings → Audio says about
/// the one that runs. Nothing without a live microphone.
pub fn filter_status(
    state: &gelabber_call::CallState,
    chosen: &str,
    input: &str,
) -> Option<String> {
    if state.mic != MicStatus::Live {
        return None;
    }
    if super::diagnostics::effective_mode(chosen, state.noise_filter) != chosen {
        return Some(super::diagnostics::processing_message(state, chosen, input));
    }
    let hint = match chosen {
        "strong" => texts::quick_filter_hint_strong(),
        "browser" => texts::quick_filter_hint_browser(),
        "original" => texts::quick_filter_hint_original(),
        _ => texts::quick_filter_hint_enhanced(),
    };
    Some(hint.to_owned())
}

/// A volume row: label and `{pct} %` (`end` px from the right), the
/// playback slider under them.
fn volume(
    ui: &mut Ui,
    id: &str,
    label: &str,
    value: &mut f64,
    disabled: bool,
    width: f32,
    end: f32,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    // The slider carries the name.
    let (row, _) = ui.allocate_exact_size(vec2(width, 16.8), Sense::hover());
    Block::single(ui, label, text::META.weight(600.0), c.muted).paint(ui.painter(), row.min);
    let shown = texts::percent(&((*value * 100.0).round() as i64).to_string());
    let pct = Block::single(ui, &shown, text::META, c.text);
    pct.paint(
        ui.painter(),
        egui::pos2(row.right() - end - pct.width(), row.top()),
    );
    ui.add_space(6.0);
    let mut pos = super::volume::position(*value);
    let r = Rect::from_min_size(ui.cursor().min, vec2(width, 20.0));
    let changed = controls::place(ui, UiBuilder::new().max_rect(r), |ui| {
        controls::slider(
            ui,
            id.to_owned(),
            (label, &shown),
            &mut pos,
            (0.0, 200.0, 1.0),
            disabled,
        )
    });
    ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    if changed {
        *value = super::volume::volume(pos);
    }
}

/// A row as [`volume`]'s with a plain 0–200 slider (`.voice-quick-volume`
/// for the gain); true when it moved.
fn slider_row(
    ui: &mut Ui,
    id: &str,
    label: &str,
    value: &mut f64,
    shown: &str,
    disabled: bool,
    width: f32,
) -> bool {
    let c = Theme::of(ui.ctx()).c;
    // The slider carries the name.
    let (row, _) = ui.allocate_exact_size(vec2(width, 16.8), Sense::hover());
    Block::single(ui, label, text::META.weight(600.0), c.muted).paint(ui.painter(), row.min);
    let pct = Block::single(ui, shown, text::META, c.text);
    pct.paint(
        ui.painter(),
        egui::pos2(row.right() - pct.width(), row.top()),
    );
    ui.add_space(6.0);
    let r = Rect::from_min_size(ui.cursor().min, vec2(width, 20.0));
    let changed = controls::place(ui, UiBuilder::new().max_rect(r), |ui| {
        controls::slider(
            ui,
            id.to_owned(),
            (label, shown),
            value,
            (0.0, 200.0, 1.0),
            disabled,
        )
    });
    ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    changed
}
