//! The voice dialogs, drawn once per frame by the shell: "Mikrofon testen"
//! (voice/MicrophoneTest.tsx), opened from the room and the settings, the
//! own picture before the camera goes on (GEL-170, [`camera_preview`]),
//! "Leute holen" (GEL-202, [`super::ring`]), and the questions before a join
//! (voice/joinChannel.ts): a content notice not confirmed yet (GEL-264),
//! someone blocked in the channel (GEL-155), leaving a call for or from a
//! conversation's (GEL-322), and the account in a call on
//! another device (GEL-304). The call's settings are a page: Settings →
//! Audio and Video (#570, [`crate::screens::settings::open_media`]).

use egui::{Id, Rect, Sense, Ui, Vec2, vec2};
use gelabber_call::{Call, CallStatus, MicTest, MicTestPhase, MicTestUse};
use gelabber_client::store::conversation_call;
use gelabber_client::{ContentNotice, OpState};
use gelabber_i18n::{common, voice, voice_settings as texts};
use std::collections::HashSet;
use uuid::Uuid;

use super::camera_preview;
use super::session::{self, Join};
use crate::app::AppCtx;
use crate::platform::inhibit;
use crate::screens::chat::player;
use crate::screens::settings::{controls, media, prefs};
use crate::screens::shell::content_notice;
use crate::screens::shell::overlays::confirm::{self, Answer};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::{Button, Modal, modal};

/// What a join waits for an answer to.
#[derive(Clone)]
enum Question {
    /// Nothing yet: its server is being read, which says what to ask.
    Reading,
    /// The channel's or its server's content notice (GEL-264).
    Content(ContentNotice),
    /// That notice's confirmation is on its way.
    Confirming,
    /// Someone this account blocks is in the channel.
    Blocked(Uuid),
    /// The join leaves this device's call, in the channel or conversation
    /// of this name.
    Switch(String),
    /// The account's call runs on another device, in the sentence's channel.
    Elsewhere(String),
}

#[derive(Clone, Default)]
struct Open {
    mic_test: bool,
    /// The message of the microphone test once stopped by the person.
    stopped: bool,
    /// The frame Settings → Audio last drew a running level check in: the
    /// input sensitivity's meter uses the microphone test's capture.
    level_check: Option<u64>,
    /// A join waiting for its answer.
    join: Option<(Join, Question)>,
    /// The channels, each with its account, joined in spite of someone
    /// blocked: the app asks once for each until it closes.
    joined_anyway: HashSet<(Uuid, Uuid)>,
}

fn id() -> Id {
    Id::unique("gelabber-voice-dialogs")
}

fn with<R>(ctx: &egui::Context, f: impl FnOnce(&mut Open) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Open>(id())))
}

/// "Mikrofon testen", over whatever is open. A level check does not go on
/// as the test: it mutes nobody.
pub fn open_mic_test(ctx: &egui::Context, call: &Call) {
    if call.mic_test().phase != MicTestPhase::Idle {
        call.stop_mic_test();
    }
    with(ctx, |o| {
        o.mic_test = true;
        o.stopped = false;
    });
}

/// Asks before `join` whether to move the account's call from another
/// device here ([`session::ask`]); a new question replaces an open one.
pub(super) fn ask_move(ctx: &egui::Context, join: Join, question: String) {
    with(ctx, |o| {
        o.join = Some((join, Question::Elsewhere(question)))
    });
}

/// Asks before `join` whether to leave the running call, `name`'s
/// ([`session::ask`]).
pub(super) fn ask_switch(ctx: &egui::Context, join: Join, name: String) {
    with(ctx, |o| o.join = Some((join, Question::Switch(name))));
}

/// Reads the server of `join`, which this device does not know yet, before
/// the join goes on ([`session::offer`]).
pub(super) fn read_first(ctx: &egui::Context, app: &AppCtx, join: Join) {
    app.client.refresh_server(join.server);
    with(ctx, |o| o.join = Some((join, Question::Reading)));
}

/// Asks before `join` for what its channel or server warns of
/// ([`session::offer`]).
pub(super) fn ask_content(ctx: &egui::Context, join: Join, notice: ContentNotice) {
    with(ctx, |o| o.join = Some((join, Question::Content(notice))));
}

/// Asks before `join` whether to join a channel someone `account` blocks is
/// in ([`session::ask`]).
pub(super) fn ask_blocked(ctx: &egui::Context, account: Uuid, join: Join) {
    with(ctx, |o| o.join = Some((join, Question::Blocked(account))));
}

/// Whether `account` already answered "Trotzdem beitreten" for `channel`.
pub(super) fn joined_anyway(ctx: &egui::Context, account: Uuid, channel: Uuid) -> bool {
    with(ctx, |o| o.joined_anyway.contains(&(account, channel)))
}

/// Settings → Audio shows a level check this frame: the test keeps running
/// without its dialog.
pub fn keep_level_check(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    with(ctx, |o| o.level_check = Some(frame));
}

/// A level check drawn this frame or the one before.
fn level_check(ctx: &egui::Context) -> bool {
    let frame = ctx.cumulative_frame_nr();
    with(ctx, |o| {
        o.level_check
            .is_some_and(|at| frame.saturating_sub(at) <= 1)
    })
}

/// A voice dialog is open (the room's keys keep off then).
pub fn open(ctx: &egui::Context) -> bool {
    with(ctx, |o| o.mic_test || o.join.is_some())
        || camera_preview::asking(ctx)
        || super::ring::is_open(ctx)
}

/// The open dialog, and a way to the call's settings asked for this frame.
pub fn show(ui: &mut Ui, app: &mut AppCtx) {
    let ctx = ui.ctx().clone();
    super::window::show(&ctx, app.call);
    crate::screens::settings::follow_media_link(&ctx, app);
    super::ring::show(&ctx, app);
    join_question(&ctx, app);
    let in_tray = inhibit::is_in_tray(&ctx);
    camera_preview::show(&ctx, app, in_tray);
    if in_tray {
        // Nobody sees in the tray that the test mutes the call.
        with(&ctx, |o| (o.mic_test, o.stopped) = (false, false));
    }
    if with(&ctx, |o| o.mic_test) {
        mic_test_dialog(ui, app);
    } else if app.call.mic_test().phase != MicTestPhase::Idle && !level_check(&ctx) {
        // A test runs only while its dialog or the level check is open.
        app.call.stop_mic_test();
    }
}

/// The question a join waits for; "Abbrechen" joins nowhere.
fn join_question(ctx: &egui::Context, app: &mut AppCtx) {
    let Some((join, question)) = with(ctx, |o| o.join.clone()) else {
        return;
    };
    match question {
        Question::Reading => reading(ctx, app, join),
        Question::Content(notice) => content(ctx, app, join, notice),
        Question::Confirming => confirming(ctx, app, join),
        Question::Blocked(account) => blocked_inside(ctx, app, account, join),
        Question::Switch(name) => switch_call(ctx, app, join, &name),
        Question::Elsewhere(sentence) => move_call(ctx, app, join, &sentence),
    }
}

/// Once its server is read the join goes on; when that failed it ends.
fn reading(ctx: &egui::Context, app: &mut AppCtx, join: Join) {
    let op = format!("server:{}", join.server);
    let read = app.client.with_state(|s| s.op(&op).cloned());
    if read == Some(OpState::Pending) {
        return;
    }
    with(ctx, |o| o.join = None);
    match read {
        Some(OpState::Failed(_)) => app.toasts.error(gelabber_i18n::servers::load_server()),
        Some(_)
            if app
                .client
                .with_state(|s| s.raw_detail(join.server).is_some()) =>
        {
            session::offer(ctx, app, join);
        }
        // Signed out meanwhile.
        _ => {}
    }
}

/// A content notice as a question.
fn content(ctx: &egui::Context, app: &mut AppCtx, join: Join, notice: ContentNotice) {
    let warning = notice.warning();
    let answer = confirm::dialog(
        ctx,
        content_notice::title(warning),
        None,
        content_notice::confirm_label(warning),
        true,
        false,
    );
    let Some(confirmed) = answer else { return };
    if confirmed {
        app.client.acknowledge_content(join.server, notice);
    }
    with(ctx, |o| {
        o.join = confirmed.then_some((join, Question::Confirming))
    });
}

/// Once the notice is confirmed the join goes on, to its next question if
/// any; when that failed it ends.
fn confirming(ctx: &egui::Context, app: &mut AppCtx, join: Join) {
    let op = format!("acknowledge:{}", join.server);
    let confirmed = match app.client.with_state(|s| s.op(&op).cloned()) {
        Some(OpState::Pending) => return,
        Some(OpState::Done) => true,
        Some(OpState::Failed(_)) | None => false,
    };
    with(ctx, |o| o.join = None);
    if confirmed {
        session::offer(ctx, app, join);
    }
}

/// "Eine Person, die du blockiert hast, ist in diesem Kanal.": after
/// "Trotzdem beitreten" the join goes on, to its next question if any.
fn blocked_inside(ctx: &egui::Context, app: &mut AppCtx, account: Uuid, join: Join) {
    let answer = confirm::dialog(
        ctx,
        if conversation_call(join.server, join.channel) {
            voice::call_blocked_inside_call()
        } else {
            voice::call_blocked_inside()
        },
        Some(voice::call_blocked_inside_hint()),
        voice::call_join_anyway(),
        true,
        false,
    );
    let Some(confirmed) = answer else { return };
    with(ctx, |o| {
        o.join = None;
        if confirmed {
            o.joined_anyway.insert((account, join.channel));
        }
    });
    if confirmed {
        session::offer(ctx, app, join);
    }
}

/// "Anruf wechseln?" (GEL-322): after "Wechseln" the join goes on, to its
/// next question if any.
fn switch_call(ctx: &egui::Context, app: &mut AppCtx, join: Join, name: &str) {
    let answer = confirm::dialog(
        ctx,
        voice::call_switch(),
        Some(&voice::call_switch_hint(name)),
        voice::call_switch_confirm(),
        true,
        false,
    );
    let Some(confirmed) = answer else { return };
    with(ctx, |o| o.join = None);
    if confirmed {
        let switches = true;
        session::offer(ctx, app, Join { switches, ..join });
    }
}

/// "Du bist auf einem anderen Gerät im Sprachkanal …": "Hierher holen"
/// joins and the other devices leave, "Zusätzlich beitreten" joins beside
/// them.
fn move_call(ctx: &egui::Context, app: &mut AppCtx, join: Join, sentence: &str) {
    let answer = confirm::choose(
        ctx,
        sentence,
        voice::call_move_here(),
        voice::call_join_as_well(),
        false,
    );
    let Some(answer) = answer else { return };
    with(ctx, |o| o.join = None);
    match answer {
        Answer::Confirm => session::start(ctx, app, join, true),
        Answer::Alternate => session::start(ctx, app, join, false),
        Answer::Cancel => {}
    }
}

/// `.voice-microphone-test meter`, styled as `.voice-quick-level`: a 6px
/// round track in the border colour, the level in green over it.
pub(super) fn meter(ui: &mut Ui, value: f64, width: f32) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let round = corner(theme.radius.full);
    ui.painter().rect_filled(rect, round, theme.c.border);
    let filled = (value.clamp(0.0, 100.0) / 100.0) as f32 * width;
    if filled > 0.0 {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, vec2(filled, rect.height())),
            round,
            theme.c.online_text,
        );
    }
    response
}

fn mic_test_dialog(ui: &mut Ui, app: &mut AppCtx) {
    let ctx = ui.ctx().clone();
    let test: MicTest = app.call.mic_test();
    let stopped = with(&ctx, |o| o.stopped);
    let running = matches!(test.phase, MicTestPhase::Active | MicTestPhase::Pending);
    let mut p = prefs::get(&ctx);
    let before = p.clone();
    // The chosen filter does not run, and another try may bring it back
    // (GEL-233): the test starts again, as the web's does.
    let mismatch = |mode: &str| {
        matches!(test.phase, MicTestPhase::Active)
            .then(|| super::diagnostics::mismatch_of(mode, test.noise_filter))
            .flatten()
    };
    let in_call = app
        .call
        .with_state(|s| matches!(s.status, CallStatus::Connected | CallStatus::Reconnecting));
    let mut action: Option<bool> = None;
    let mut close = false;
    let output = Modal::new("mic-test", texts::mic_test_title()).show(
        &ctx,
        |ui| {
            let c = Theme::of(ui.ctx()).c;
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let width = ui.available_width();
            let line = |ui: &mut Ui, id, role, words: &str| {
                controls::read_paragraph(ui, id, role, words, text::BODY, c.muted, width);
                ui.add_space(space::S4);
            };
            let local = texts::mic_test_local();
            line(ui, "gelabber-mic-test-local", egui::Role::Label, local);
            if in_call {
                let muted = texts::mic_test_muted_in_call();
                line(ui, "gelabber-mic-test-muted", egui::Role::Label, muted);
            }
            // A microphone that delivers nothing says so under the level it
            // explains, as in a call (GEL-515).
            let silent = matches!(test.phase, MicTestPhase::Active) && test.silent;
            for (label, value, first) in [
                (texts::mic_test_input_level(), test.input, true),
                (texts::mic_test_processed(), test.processed, false),
            ] {
                // Each meter sits close under its label, apart from the next.
                controls::paragraph(ui, label, text::UI, c.text, width);
                ui.add_space(space::S1_5);
                meter(ui, value, width)
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Meter, true, label));
                if first && silent {
                    ui.add_space(space::S1_5);
                    super::quick::warning(ui, texts::mic_test_silent(), width, egui::Role::Status);
                }
                ui.add_space(space::S4);
            }
            let names = media::PROCESSING_MODES.map(|(_, name, _)| name());
            let at = media::PROCESSING_MODES
                .iter()
                .position(|(mode, _, _)| *mode == p.processing_mode);
            let size = vec2(controls::segments_width(ui, &names), controls::SEGMENTS);
            let chosen = controls::setting_row(ui, texts::mic_test_processing(), size, |ui| {
                controls::segments(
                    ui,
                    "mic-test-mode",
                    texts::mic_test_processing(),
                    &names,
                    at,
                    false,
                )
            });
            if let Some(i) = chosen.filter(|i| Some(*i) != at) {
                p.processing_mode = media::PROCESSING_MODES[i].0.into();
                // A running test compares with the new filter straight away.
                if running {
                    action = Some(true);
                }
            }
            ui.add_space(space::S2);
            // After a choice in this frame: the filter chosen now.
            let mismatch = mismatch(&p.processing_mode);
            let default = test
                .device
                .as_deref()
                .is_some_and(|d| d != p.audio_input_id);
            let message = match &test.phase {
                MicTestPhase::Idle if stopped => Some(texts::mic_test_stopped().to_owned()),
                MicTestPhase::Idle => None,
                MicTestPhase::Pending => Some(texts::mic_test_starting().into()),
                MicTestPhase::Active => mismatch
                    .map(|mismatch| mismatch.text(&p.processing_mode))
                    .or_else(|| default.then(|| texts::mic_test_default_device().into())),
                MicTestPhase::Error(text) => Some(text.clone()),
            };
            if let Some(message) = message {
                line(ui, "gelabber-mic-test-status", egui::Role::Status, &message);
            }
            if mismatch.is_some_and(|m| m.retry()) {
                if ui.add(Button::new(common::try_again())).clicked() {
                    action = Some(true);
                }
                ui.add_space(space::S4);
            }
            if test.clipping {
                let loud = texts::mic_test_clipping();
                line(ui, "gelabber-mic-test-loud", egui::Role::Status, loud);
            }
            recordings(ui, app.call, &test, width);
            let main = if running {
                Button::new(texts::mic_test_stop())
            } else {
                Button::new(texts::mic_test_start()).primary()
            };
            let record = (test.phase == MicTestPhase::Active).then(|| {
                Button::new(if test.recording {
                    texts::mic_test_stop_recording()
                } else {
                    texts::mic_test_start_recording()
                })
            });
            modal::footer(ui, |ui| {
                if ui.add(main).clicked() {
                    action = Some(!running);
                }
                close = ui.add(Button::new(common::close()).ghost()).clicked();
                if record.is_some_and(|record| modal::side(ui, record).clicked()) {
                    if test.recording {
                        app.call.finish_mic_recording();
                    } else {
                        app.call.record_mic_test();
                    }
                }
            });
        },
        None,
    );
    if p != before {
        prefs::update(&ctx, |q| *q = p.clone());
        // The call follows the saved settings this frame, the test with it.
        app.call
            .set_settings(super::sync::settings(&prefs::get(&ctx)));
    }
    match action {
        Some(true) => {
            app.call.start_mic_test(MicTestUse::Dialog);
            with(&ctx, |o| o.stopped = false);
        }
        Some(false) => {
            app.call.stop_mic_test();
            with(&ctx, |o| o.stopped = true);
        }
        None => {}
    }
    if close || output.close_requested {
        app.call.stop_mic_test();
        with(&ctx, |o| {
            o.mic_test = false;
            o.stopped = false;
        });
    }
}

/// That a recording runs, or the last one before and after the processing,
/// to play and to delete (`ComparisonClips`).
fn recordings(ui: &mut Ui, call: &Call, test: &MicTest, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    if test.recording {
        ui.add_space(14.0);
        controls::read_paragraph(
            ui,
            "gelabber-mic-test-recording",
            egui::Role::Status,
            texts::mic_test_recording(),
            text::BODY,
            c.text,
            width,
        );
    }
    let Some(clips) = test.clips else { return };
    for (name, id) in [
        (texts::mic_test_raw_clip(), clips.input),
        (texts::mic_test_processed(), clips.processed),
    ] {
        ui.add_space(14.0);
        controls::paragraph(ui, name, text::BODY, c.text, width);
        ui.add_space(4.0);
        let (row, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
        player::mic_clip(ui, call, row, id, name, clips.length);
    }
    ui.add_space(10.0);
    let label = texts::mic_test_delete_clips();
    let w = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 26.0;
    let delete = Rect::from_min_size(ui.cursor().min, vec2(w, 32.0));
    if ui.put(delete, Button::new(label).small().ghost()).clicked() {
        call.delete_mic_clips();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mic_test_opens_by_its_state() {
        let ctx = egui::Context::default();
        assert!(!open(&ctx));
        let call = Call::new(gelabber_client::Client::new("http://127.0.0.1:9").unwrap());
        open_mic_test(&ctx, &call);
        assert!(open(&ctx));
        assert!(with(&ctx, |o| o.mic_test));
    }
}
