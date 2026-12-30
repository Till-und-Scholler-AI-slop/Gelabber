//! The quick call settings. Before a call they open from the voice room's
//! gear: microphone, speaker and camera, the two volumes, voice activation
//! or push-to-talk, and the way to Settings → Audio. In a call the
//! microphone's angle opens [`input`].

use egui::{Id, Rect, Response, Sense, Ui, UiBuilder, vec2};
use gelabber_call::{CallStatus, Device, Devices, MicStatus, logic};
use gelabber_client::VoiceRights;
use gelabber_i18n::{common as shared, voice_settings as texts};

use super::menu;
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::settings::prefs::Prefs;
use crate::screens::settings::{controls, prefs};
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::Popover;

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

/// Opens and closes the popover from the gear `response` at `anchor`.
pub fn button(ui: &mut Ui, app: &mut AppCtx, response: Response, anchor: Rect) {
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
        .show(&ctx, |ui| content(ui, app));
    match shown {
        Some(false) => {}
        Some(true) | None => {
            ctx.data_mut(|d| d.insert_temp(open_id(), None::<Rect>));
        }
    }
}

/// Its fields; returns true once the way to the settings was pressed,
/// which closes the popover.
fn content(ui: &mut Ui, app: &mut AppCtx) -> bool {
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
    let mut settings = false;
    let used = controls::place(ui, UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        call_fields(ui, app, &mut p, &devices, width);
        ui.add_space(14.0);
        let top = ui.cursor().min;
        // Full width under one rule, square, the label at the start.
        crate::widgets::rule_h(ui.painter(), c.border, top.x..=top.x + width, top.y);
        let label = texts::quick_audio_settings();
        settings = super::chips::ghost_row(ui, label, top.x, width).clicked();
        ui.min_rect()
    });
    ui.allocate_exact_size(
        vec2(312.0 - 18.0, used.height() + 6.0 + 2.0),
        Sense::hover(),
    );
    if p != before {
        prefs::update(&ctx, |q| *q = p);
    }
    if settings {
        open_settings(&ctx);
    }
    settings
}

fn open_settings(ctx: &egui::Context) {
    use crate::screens::settings::{MediaTarget, open_media};
    open_media(ctx, MediaTarget::Audio);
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

/// The menu of the call bar's microphone: the device with its level, the
/// noise filter, the key that push-to-talk still needs, and the way to the
/// settings. True once it should close.
pub fn input(ui: &mut Ui, app: &mut AppCtx) -> bool {
    let ctx = ui.ctx().clone();
    if crate::widgets::popover::opening(&ctx) {
        app.call.refresh_devices();
    }
    let state = app.call.state();
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    if controls::select_named(
        ui,
        "quick-mic",
        Some(texts::input_microphone()),
        &device_options(&state.devices.inputs),
        &mut p.audio_input_id,
    ) {
        app.call
            .set_input(Some(p.audio_input_id.clone()).filter(|s| !s.is_empty()));
    }
    let width = ui.available_width();
    if state.mic_silent {
        ui.add_space(space::S2);
        warning(ui, texts::quick_no_signal(), width, egui::Role::Label);
    }
    if state.status == CallStatus::Connected && !state.muted && state.mic == MicStatus::Live {
        ui.add_space(space::S2);
        send_level(ui, app, width);
    }
    ui.add_space(space::S2);
    let filters = p.processing_mode != UNFILTERED;
    if menu::switch(ui, None, texts::quick_noise_filter(), filters) {
        let last = Id::unique("gelabber-last-noise-filter");
        if filters {
            ctx.data_mut(|d| d.insert_temp(last, p.processing_mode.clone()));
            p.processing_mode = UNFILTERED.into();
        } else {
            let mode = ctx.data(|d| d.get_temp::<String>(last));
            p.processing_mode = mode.unwrap_or_else(|| "enhanced".into());
        }
    }
    // Another filter runs than the chosen one: which, why and what to do
    // (GEL-233).
    if let Some(mismatch) = super::diagnostics::filter_mismatch(&p.processing_mode, &state) {
        let words = mismatch.text(&p.processing_mode);
        warning(ui, &words, width, egui::Role::Status);
        if mismatch.retry() && menu::action(ui, Icon::Mic, shared::try_again(), false) {
            app.call.retry_noise_filter();
        }
    }
    if p != before {
        prefs::update(&ctx, |q| *q = p.clone());
    }
    if state.rights.push_to_talk(p.voice_input == "ptt") {
        crate::screens::settings::shortcuts::push_to_talk_key(ui);
    }
    menu::rule(ui);
    let settings = menu::action(ui, Icon::Gear, texts::quick_audio_settings(), false);
    if settings {
        open_settings(&ctx);
    }
    settings
}

/// The processing mode without a noise filter.
const UNFILTERED: &str = "original";

/// What the call sends, while joined with the microphone live.
fn send_level(ui: &mut Ui, app: &AppCtx, width: f32) {
    let me = app.client.with_state(|s| s.me().map(|m| m.id));
    let level = me.and_then(|id| app.call.levels().get(&id).copied());
    let value = f64::from(super::mixer::metered(level) * 100.0).round();
    super::dialogs::meter(ui, value, width).widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Meter, true, texts::mic_test_input_level())
    });
    ui.ctx().request_repaint_after(logic::SPEAKING_POLL);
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
