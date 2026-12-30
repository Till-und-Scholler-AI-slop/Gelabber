//! "Ton & Video": the devices with a test first, then speaking, what is
//! heard, the camera and Lives, and folded away what few people set; and,
//! under it, "Diagnose". Every value is a device setting in
//! [`super::prefs`]; the device lists show the system default until the
//! native media core reports devices.

mod quality;
mod sensitivity;

use egui::{Id, Role, Ui, vec2};
use gelabber_call::logic::{DuckingStrength, PreferredCodec};
use gelabber_call::{Call, CameraPreview};
use gelabber_i18n::{Text, settings as texts, voice};

use super::controls::{self, Named, Slide};
use super::prefs::{self, Prefs};
use super::{Page, shortcuts};
use crate::app::AppCtx;
use crate::screens::voice::{camera_preview, diagnostics, dialogs, quick, sound_app};
use crate::shortcuts::CallAction;
use crate::theme::{Theme, space};
use crate::widgets::{Button, unfold};

pub(crate) use quality::live_quality;
pub use quality::{VIDEO_UPLOAD_LIMIT_MBIT, upload_limit_from_field};

#[derive(Clone, Default)]
pub struct State {
    /// The key of push-to-talk, as Tastenkürzel records it.
    keys: shortcuts::State,
    /// "Kamera testen" shows the picture.
    camera_test: bool,
    limit: quality::LimitField,
}

/// The three steps of the noise filter: the mode, what it is called, and
/// what tells it from the others.
pub const PROCESSING_MODES: [(&str, Text, Option<Text>); 3] = [
    (
        "original",
        texts::media_mode_original,
        Some(texts::media_mode_original_hint),
    ),
    ("enhanced", texts::media_mode_enhanced, None),
    (
        "strong",
        texts::media_mode_strong,
        Some(texts::media_mode_strong_hint),
    ),
];

/// The filter of WebRTC, which "Fehlerbehebung" switches on in place of the
/// three.
pub const WEBRTC_FILTER: &str = "browser";

/// `SourceAudioApp` lists on mount and on focus, and the device lists
/// follow the system: the call lists both again when the page opens and when
/// the window comes back to the front.
fn refresh_lists(ui: &Ui, app: &AppCtx) {
    let ctx = ui.ctx();
    let id = Id::unique("gelabber-media-lists");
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

/// The page. The address of the page under it that was asked for.
pub(crate) fn area(ui: &mut Ui, app: &mut AppCtx, s: &mut State) -> Option<String> {
    let ctx = ui.ctx().clone();
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    reset_answered(&ctx, app, &mut p);
    s.keys.follow(&ctx, &mut p);
    refresh_lists(ui, app);
    devices(ui, app, s, &mut p);
    controls::group_gap(ui);
    controls::group_legend(ui, texts::media_speaking_title());
    speaking(ui, app, s, &mut p);
    controls::group_gap(ui);
    controls::group_legend(ui, texts::media_volume_title());
    hearing(ui, app, &mut p);
    controls::group_gap(ui);
    controls::group_legend(ui, texts::media_video_title());
    camera(ui, app, &mut p);
    controls::group_gap(ui);
    controls::group_legend(ui, texts::media_live_title());
    lives(ui, app, &mut p);
    controls::group_gap(ui);
    let quality = Named::new(texts::media_quality_title()).hint(quality::told(&p));
    controls::fold(ui, "video-quality", quality, |ui| {
        quality::rows(ui, app.call, &mut p, &mut s.limit);
    });
    controls::fold(
        ui,
        "voice-processing",
        texts::media_advanced_title(),
        |ui| {
            filters(ui, app.call, &mut p);
        },
    );
    controls::fold(ui, "troubleshooting", texts::media_trouble_title(), |ui| {
        troubleshooting(ui, app.call, &mut p);
    });
    if p != before {
        prefs::update(&ctx, |x| *x = p);
    }
    controls::page_row(ui, Page::Diagnostics.label(), None).then(|| Page::Diagnostics.href())
}

/// "Diagnose" (#570): what the call is at, right now.
pub(super) fn diagnostics(ui: &mut Ui, app: &mut AppCtx) {
    let width = ui.available_width();
    diagnostics::tab(ui, app, width);
}

/// A line on what a setting does not do right now, for screen readers too.
fn status(ui: &mut Ui, id: &'static str, words: &str) {
    let color = Theme::of(ui.ctx()).c.muted;
    let width = ui.available_width();
    controls::read_paragraph(ui, id, Role::Status, words, controls::HINT, color, width);
    ui.add_space(space::S2);
}

fn pct(v: f64) -> String {
    texts::percent((v * 100.0).round() as i64)
}

// --------------------------------------------------------------- devices

/// The microphone, the speaker and the camera, and a try of what others
/// hear and see.
fn devices(ui: &mut Ui, app: &mut AppCtx, s: &mut State, p: &mut Prefs) {
    let listed = app.call.with_state(|s| s.devices.clone());
    let row = |ui: &mut Ui, id, name, list: &[gelabber_call::Device], value: &mut String| {
        controls::select_row(ui, id, name, &quick::device_options(list), value)
    };
    let name = texts::media_input_microphone();
    if row(
        ui,
        "audio-input",
        name,
        &listed.inputs,
        &mut p.audio_input_id,
    ) {
        app.call.set_input(chosen(&p.audio_input_id));
    }
    let name = texts::media_output_speaker();
    let value = &mut p.audio_output_id;
    if row(ui, "audio-output", name, &listed.outputs, value) {
        app.call.set_output(chosen(&p.audio_output_id));
    }
    let name = texts::media_camera_title();
    let value = &mut p.video_input_id;
    if row(ui, "video-input", name, &listed.cameras, value) {
        app.call.set_camera_device(chosen(&p.video_input_id));
    }
    ui.add_space(space::S2);
    let camera = app.call.with_state(camera_preview::available);
    s.camera_test &= camera;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S2, space::S2);
        let microphone = Button::new(texts::media_input_test_microphone());
        if ui.add(microphone).clicked() {
            dialogs::open_mic_test(ui.ctx(), app.call);
        }
        let label = if s.camera_test {
            texts::media_camera_test_stop()
        } else {
            texts::media_camera_test()
        };
        if camera && ui.add(Button::new(label)).clicked() {
            s.camera_test = !s.camera_test;
        }
    });
    let id = Id::unique("gelabber-camera-test");
    unfold(ui, id, s.camera_test, |ui| {
        ui.add_space(space::S3);
        camera_preview::in_settings(ui, app);
    });
}

// -------------------------------------------------------------- speaking

/// How the microphone opens and what is done to its sound.
fn speaking(ui: &mut Ui, app: &mut AppCtx, s: &mut State, p: &mut Prefs) {
    let rights = app.call.with_state(|s| s.rights);
    // A call's server without voice activity allows push-to-talk only
    // (GEL-84): the choice is not offered there, and stays for the other
    // servers.
    if rights.voice_activity {
        let modes = [texts::media_ptt_activity(), texts::media_ptt_ptt()];
        let ptt = usize::from(p.voice_input == "ptt");
        let name = texts::media_ptt_send();
        if let Some(i) = controls::choice_row(ui, "voice-input", name, &modes, ptt) {
            p.voice_input = if i == 1 { "ptt" } else { "activity" }.into();
        }
    } else {
        let name = Named::new(texts::media_ptt_send()).hint(texts::media_ptt_only());
        controls::setting_row(ui, name, egui::Vec2::ZERO, |_| {});
    }
    let ptt = rights.push_to_talk(p.voice_input == "ptt");
    unfold(ui, Id::unique("gelabber-ptt-rows"), ptt, |ui| {
        let action = CallAction::PushToTalk;
        shortcuts::row(ui, &mut s.keys, p, action, texts::media_ptt_key());
        let shown = format!("{} ms", p.ptt_release_delay.round() as i64);
        let name = Named::new(texts::media_ptt_release_delay())
            .hint(texts::media_ptt_release_delay_hint());
        let slide = Slide {
            shown: &shown,
            range: (0.0, 1000.0, 50.0),
            mark: None,
            disabled: false,
        };
        let delay = &mut p.ptt_release_delay;
        controls::slider_row(ui, "ptt-release-delay", name, delay, &slide);
    });
    // Push-to-talk and a microphone without a filter have no threshold.
    let gated = !ptt && p.processing_mode != "original";
    unfold(ui, Id::unique("gelabber-gate-rows"), gated, |ui| {
        sensitivity::rows(ui, app, p);
    });
    noise_filter(ui, app, p);
    let mut gain = (p.input_gain * 100.0).round();
    let slide = Slide {
        shown: &pct(p.input_gain),
        range: (0.0, 200.0, 1.0),
        mark: Some(100.0),
        disabled: false,
    };
    let name = texts::media_input_gain();
    if controls::slider_row(ui, "input-gain", name, &mut gain, &slide) {
        p.input_gain = gain / 100.0;
    }
}

/// Off, Standard or Strong; and where another filter runs than the chosen
/// one: which, why and what to do (GEL-233).
fn noise_filter(ui: &mut Ui, app: &AppCtx, p: &mut Prefs) {
    let names = PROCESSING_MODES.map(|(_, name, _)| name());
    let at = PROCESSING_MODES
        .iter()
        .position(|(mode, _, _)| *mode == p.processing_mode);
    let hint = match at {
        Some(at) => PROCESSING_MODES[at].2.map(|words| words()),
        None => Some(texts::media_mode_browser_on()),
    };
    let label = texts::media_input_filter();
    let name = Named::new(label).hint(hint);
    let size = vec2(controls::segments_width(ui, &names), controls::SEGMENTS);
    let chosen = controls::setting_row(ui, name, size, |ui| {
        controls::segments(ui, "processing", label, &names, at, false)
    });
    if let Some(i) = chosen {
        p.processing_mode = PROCESSING_MODES[i].0.into();
    }
    let state = app.call.state();
    let Some(mismatch) = diagnostics::filter_mismatch(&p.processing_mode, &state) else {
        return;
    };
    let words = mismatch.text(&p.processing_mode);
    status(ui, "gelabber-processing-mismatch", &words);
    if mismatch.retry() {
        if ui
            .add(Button::new(gelabber_i18n::common::try_again()))
            .clicked()
        {
            app.call.retry_noise_filter();
        }
        ui.add_space(space::S2);
    }
}

// --------------------------------------------------------------- hearing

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

/// How loud calls, Lives and other programs are.
fn hearing(ui: &mut Ui, app: &AppCtx, p: &mut Prefs) {
    let volume = |ui: &mut Ui, id, name, value: f64| {
        let mut at = playback_position(value);
        let slide = Slide {
            shown: &pct(value),
            range: (0.0, 200.0, 1.0),
            mark: Some(100.0),
            disabled: false,
        };
        controls::slider_row(ui, id, name, &mut at, &slide).then(|| playback_volume(at))
    };
    let name = texts::media_output_calls();
    if let Some(v) = volume(ui, "output-volume", name, p.output_volume) {
        p.output_volume = v;
    }
    // Muted from the call it reads 0 %; moved, it is heard again.
    let heard = if p.source_audio_muted {
        0.0
    } else {
        p.source_audio_volume
    };
    let name = texts::media_output_live_sound();
    if let Some(v) = volume(ui, "source-audio-volume", name, heard) {
        p.source_audio_volume = v;
        p.source_audio_muted = false;
    }
    let name = texts::media_output_ducking();
    let ducking = (&mut p.live_ducking, &mut p.live_ducking_strength);
    lowered(ui, "live-ducking", name.into(), ducking, true);
    let id = Id::unique("gelabber-ducking-own");
    unfold(ui, id, p.live_ducking, |ui| {
        let name = texts::media_output_ducking_own();
        controls::switch_row(ui, "live-ducking-own", name, &mut p.live_ducking_own, false);
    });
    if let Some(works) = app.call.with_state(|s| s.devices.program_volumes) {
        let missing = (!works).then(texts::media_output_programs_missing);
        let name = Named::new(texts::media_output_programs()).hint(missing);
        let ducking = (&mut p.program_ducking, &mut p.program_ducking_strength);
        lowered(ui, "program-ducking", name, ducking, works);
    }
    let name = Named::new(texts::media_output_spatial()).hint(texts::media_output_spatial_hint());
    controls::switch_row(ui, "spatial-audio", name, &mut p.spatial_audio, false);
}

/// How far something goes down while someone speaks: not at all, or by one
/// of three steps.
fn lowered(
    ui: &mut Ui,
    id: &str,
    name: Named<'_>,
    (on, strength): (&mut bool, &mut DuckingStrength),
    works: bool,
) {
    let names = [
        texts::media_output_ducking_off(),
        texts::media_output_ducking_light(),
        texts::media_output_ducking_medium(),
        texts::media_output_ducking_strong(),
    ];
    let step = DuckingStrength::ALL.iter().position(|s| s == strength);
    let at = if *on && works {
        1 + step.unwrap_or_default()
    } else {
        0
    };
    let row = |ui: &mut Ui| controls::choice_row(ui, id, name, &names, at);
    if let Some(i) = ui.add_enabled_ui(works, row).inner {
        *on = i > 0;
        if let Some(step) = i.checked_sub(1) {
            *strength = DuckingStrength::ALL[step];
        }
    }
}

// --------------------------------------------------------------- picture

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

/// What is behind one in the camera's picture, and whether it is asked for
/// before it goes on air.
fn camera(ui: &mut Ui, app: &AppCtx, p: &mut Prefs) {
    let options =
        prefs::CAMERA_BACKGROUNDS.map(|id| (id.to_owned(), background_name(id).to_owned()));
    let name = texts::media_camera_background();
    let value = &mut p.camera_background;
    controls::select_row(ui, "camera-background", name, &options, value);
    // A preview that failed says it already.
    let previewed = !matches!(app.call.camera_preview(), CameraPreview::Failed(_));
    if p.camera_background != "off"
        && previewed
        && let Some(problem) = app.call.background_problem()
    {
        status(ui, "gelabber-camera-background-note", problem.text());
    }
    let name = texts::media_camera_ask_first();
    controls::switch_row(ui, "camera-preview", name, &mut p.camera_preview, false);
}

/// Watching Lives, and what the own one gives up and carries.
fn lives(ui: &mut Ui, app: &AppCtx, p: &mut Prefs) {
    let name = Named::new(texts::media_live_auto_watch()).hint(texts::media_live_auto_watch_hint());
    controls::switch_row(ui, "auto-watch-lives", name, &mut p.auto_watch_lives, false);
    let name =
        Named::new(texts::media_output_live_float()).hint(texts::media_output_live_float_hint());
    controls::switch_row(ui, "live-float", name, &mut p.live_float, false);
    // What a Live keeps when the connection cannot carry both (GEL-26); the
    // same choice sits in the Live menu.
    let kept = [
        texts::media_live_keep_sharp(),
        texts::media_live_keep_smooth(),
    ];
    let at = usize::from(p.screen_mode != "sharp");
    let name = texts::media_live_weak();
    if let Some(i) = controls::choice_row(ui, "screen-keep", name, &kept, at) {
        p.screen_mode = if i == 0 { "sharp" } else { "smooth" }.into();
    }
    // Whether others see what it shows before they watch (GEL-222).
    let name = Named::new(voice::live_preview()).hint(voice::live_preview_hint());
    controls::switch_row(ui, "live-preview", name, &mut p.live_preview, false);
    // `sharesSourceAudio` where "every application" leaves Gelabber out:
    // unchosen means on, so off is a choice to keep.
    let mut on = p.source_audio_share != "off";
    let name =
        Named::new(texts::media_live_share_sound()).hint(texts::media_live_share_sound_hint());
    if controls::switch_row(ui, "share-source-audio", name, &mut on, false) {
        p.source_audio_share = if on { "on" } else { "off" }.into();
    }
    unfold(ui, Id::unique("gelabber-live-sound"), on, |ui| {
        // Whose sound a Live carries; a saved application that is quiet now
        // stays selectable.
        let apps = app.call.with_state(|s| s.devices.apps.clone());
        let saved = &p.source_audio_app;
        let (options, mut chosen) = sound_app::options(&apps, saved, saved);
        let was_open = controls::select_open(ui.ctx(), "source-audio-app");
        let name = texts::media_live_sound_from();
        if controls::select_row(ui, "source-audio-app", name, &options, &mut chosen) {
            p.source_audio_app = chosen;
        }
        // The list asks again as it opens.
        if !was_open && controls::select_open(ui.ctx(), "source-audio-app") {
            app.call.refresh_devices();
        }
    });
}

// ----------------------------------------------------------- folded away

/// "Weitere Filter": what else is done to the microphone.
fn filters(ui: &mut Ui, call: &Call, p: &mut Prefs) {
    let (raw_inputs, echo_failed, raw_failed) = call.with_state(|s| {
        let raw_inputs = s.devices.raw_inputs.clone();
        (raw_inputs, s.system_echo_failed, s.raw_microphone_failed)
    });
    let name = Named::new(texts::media_advanced_echo()).hint(texts::media_advanced_echo_hint());
    controls::switch_row(ui, "aec", name, &mut p.echo_cancellation, false);
    if let Some(raw_inputs) = raw_inputs {
        let off = !p.echo_cancellation;
        let failed = echo_failed && p.system_echo && !off;
        let name = texts::media_advanced_system_echo();
        controls::switch_row(ui, "system-echo", name, &mut p.system_echo, off);
        if failed {
            let words = texts::media_advanced_system_echo_failed();
            status(ui, "gelabber-system-echo-failed", words);
        }
        let supported = raw_inputs.contains(&p.audio_input_id);
        let on = &mut p.raw_microphone;
        // One switched on for another microphone can still go off.
        let off = !supported && !*on;
        let name = Named::new(texts::media_advanced_raw()).hint(texts::media_advanced_raw_hint());
        controls::switch_row(ui, "raw-microphone", name, on, off);
        if !supported || (raw_failed && *on) {
            status(
                ui,
                "gelabber-raw-missing",
                texts::media_advanced_raw_missing(),
            );
        }
    }
    let off = p.processing_mode == "original";
    let name =
        Named::new(texts::media_advanced_auto_gain()).hint(texts::media_advanced_auto_gain_hint());
    let mut on = p.auto_gain_control && !off;
    if controls::switch_row(ui, "agc", name, &mut on, off) {
        p.auto_gain_control = on;
    }
}

/// "Fehlerbehebung": other ways to do the same, for a device on which the
/// usual one does not work, and everything back to how it was.
fn troubleshooting(ui: &mut Ui, call: &Call, p: &mut Prefs) {
    let name = voice::stats_label();
    controls::switch_row(ui, "picture-stats", name, &mut p.picture_stats, false);
    video_encoding(ui, call, p);
    let mut on = p.processing_mode == WEBRTC_FILTER;
    if controls::switch_row(
        ui,
        "webrtc-filter",
        texts::media_mode_browser(),
        &mut on,
        false,
    ) {
        p.processing_mode = if on { WEBRTC_FILTER } else { "enhanced" }.into();
    }
    unfold(ui, Id::unique("gelabber-webrtc-noise"), on, |ui| {
        let name = texts::media_advanced_noise();
        controls::switch_row(ui, "ns", name, &mut p.noise_suppression, false);
    });
    let reset = controls::RowButton::new(texts::media_trouble_reset_confirm());
    let (name, hint) = (
        texts::media_trouble_reset(),
        texts::media_trouble_reset_hint(),
    );
    if controls::action_row(ui, name, hint, None, Some(reset)) {
        let question = controls::Confirm::danger(
            RESET,
            texts::media_trouble_reset_title(),
            Some(hint),
            texts::media_trouble_reset_confirm(),
        );
        controls::ask(ui.ctx(), question);
    }
}

const RESET: &str = "media-reset";

fn reset_answered(ctx: &egui::Context, app: &mut AppCtx, p: &mut Prefs) {
    if controls::answer(ctx, RESET) == Some(true) {
        p.reset_audio_video();
        app.toasts.notify(texts::media_trouble_reset_done());
    }
}

fn video_encoding(ui: &mut Ui, call: &Call, p: &mut Prefs) {
    let choice = &mut p.video;
    let name =
        Named::new(texts::media_trouble_software()).hint(texts::media_trouble_software_hint());
    controls::switch_row(ui, "video-software", name, &mut choice.software, false);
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
    let name = Named::new(texts::media_trouble_codec()).hint(texts::media_trouble_codec_hint());
    if controls::select_row(ui, "video-codec", name, &options, &mut chosen) {
        choice.preferred = PreferredCodec::parse(&chosen);
    }
    let in_call = call.with_state(|s| s.channel.is_some());
    let room = call
        .diagnostics()
        .video
        .filter(|_| in_call && encoders.sends(choice.preferred))
        .and_then(|video| video.room_codecs);
    if let (Some(mime), Some(room)) = (choice.preferred.mime(), room)
        && !room.iter().any(|codec| codec == mime)
    {
        let words = texts::media_trouble_codec_not_possible(codec_name(choice.preferred));
        status(ui, "gelabber-codec-not-possible", &words);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_scale_keeps_100_in_the_middle() {
        assert_eq!(playback_position(1.0), 100.0);
        assert_eq!(playback_volume(100.0), 1.0);
        assert_eq!(playback_volume(200.0), 4.0);
        assert_eq!(playback_position(0.5), 50.0);
    }
}
