//! The voice dialogs, drawn once per frame by the shell: "Mikrofon testen"
//! (voice/MicrophoneTest.tsx), opened from the room and the settings, the
//! own picture before the camera goes on (GEL-170, [`camera_preview`]),
//! "Leute holen" (GEL-202, [`super::ring`]), and the questions before a join
//! (voice/joinChannel.ts): a content notice not confirmed yet (GEL-264),
//! someone blocked in the channel (GEL-155), leaving a call for or from a
//! conversation's (GEL-322), and the account in a call on
//! another device (GEL-304). The call's settings are a page: Settings →
//! Audio and Video (#570, [`crate::screens::settings::open_media`]).

use egui::{Color32, Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_call::{Call, CallStatus, MicTest, MicTestPhase, MicTestUse};
use gelabber_client::store::conversation_call;
use gelabber_client::{ContentNotice, OpState};
use gelabber_i18n::{common, voice, voice_settings as texts};
use std::collections::HashSet;
use uuid::Uuid;

use super::camera_preview;
use super::session::{self, Join};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::platform::inhibit;
use crate::screens::chat::player;
use crate::screens::settings::{controls, media, prefs};
use crate::screens::shell::content_notice;
use crate::screens::shell::overlays::confirm::{self, Answer};
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::{Button, Modal};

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
    let retry = mismatch(&p.processing_mode).is_some_and(|m| m.retry());
    let in_call = app
        .call
        .with_state(|s| matches!(s.status, CallStatus::Connected | CallStatus::Reconnecting));
    let mut action: Option<bool> = None;
    let mut close = false;
    // Opened from the settings, the settings page's form look reaches it.
    let framed = matches!(app.nav.route(), crate::route::Route::Settings(_));
    let output = Modal::new("mic-test", texts::mic_test_title()).show(
        &ctx,
        |ui| {
            let theme = Theme::of(ui.ctx());
            let c = theme.c;
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let width = ui.available_width();
            let (r, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
            icons::paint(ui.painter(), Icon::Mic, r.min, 36.0, c.accent_text);
            ui.add_space(14.0);
            controls::paragraph(ui, texts::mic_test_local(), text::BODY, c.muted, width);
            ui.add_space(14.0);
            if in_call {
                controls::read_paragraph(
                    ui,
                    "gelabber-mic-test-muted",
                    egui::Role::Label,
                    texts::mic_test_muted_in_call(),
                    text::BODY,
                    c.muted,
                    width,
                );
                ui.add_space(14.0);
            }
            // A microphone that delivers nothing says so under the level it
            // explains, as in a call; the line under the filters keeps
            // saying which one runs (GEL-515).
            let silent = matches!(test.phase, MicTestPhase::Active) && test.silent;
            for (label, value, first) in [
                (texts::mic_test_input_level(), test.input, true),
                (texts::mic_test_processed(), test.processed, false),
            ] {
                // Each meter sits close under its label (6px), apart from the next.
                controls::paragraph(ui, label, text::BODY, c.text, width);
                ui.add_space(6.0);
                // Named by its label, as the web's `<label for>` names it.
                meter(ui, value, width)
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Meter, true, label));
                if first && silent {
                    ui.add_space(6.0);
                    // Said as it comes, as the web's `role="status"`.
                    super::quick::warning(ui, texts::mic_test_silent(), width, egui::Role::Status);
                }
                ui.add_space(14.0);
            }
            // The fieldset: its legend, then the modes in a wrapping row. In
            // the settings their fieldset look applies: a framed box with
            // the legend on its edge and 36px rows.
            let legend = Block::single(
                ui,
                texts::mic_test_processing(),
                text::UI.weight(600.0),
                c.text,
            );
            let frame_top = ui.cursor().min;
            let (pad, row_h, legend_h) = if framed {
                // The frame's top edge runs through the legend's middle.
                (18.0, 36.0, legend.height() / 2.0 + 33.0)
            } else {
                (0.0, 32.0, legend.height() + 6.0)
            };
            let (r, _) = ui.allocate_exact_size(vec2(width, legend_h), Sense::hover());
            if !framed {
                legend.paint(ui.painter(), r.min);
            }
            let top = ui.cursor().min + vec2(pad, 0.0);
            let inner = width - 2.0 * pad;
            let (mut x, mut y) = (top.x, top.y);
            for (mode, label, _) in media::PROCESSING_MODES {
                let label = label();
                let block = Block::single(ui, label, text::UI.weight(400.0), c.text);
                let w = 20.0 + 8.0 + block.width();
                if x > top.x && x + w > top.x + inner {
                    x = top.x;
                    y += row_h + 8.0;
                }
                let rect = Rect::from_min_size(pos2(x, y), vec2(w, row_h));
                let response = ui.interact(
                    rect,
                    Id::unique(("gelabber-mic-test-mode", mode)),
                    Sense::click(),
                );
                let checked = p.processing_mode == mode;
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::RadioButton, true, checked, label)
                });
                controls::radio_mark(ui, pos2(x, rect.center().y - 10.0), checked);
                block.paint(
                    ui.painter(),
                    pos2(x + 28.0, rect.center().y - block.height() / 2.0),
                );
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() && !checked {
                    p.processing_mode = mode.into();
                    // A running test compares with the new mode straight away.
                    if running {
                        action = Some(true);
                    }
                } else if response.clicked() && retry {
                    // The chosen filter clicked again after it fell back.
                    action = Some(true);
                }
                x += w + 16.0;
            }
            ui.allocate_rect(
                Rect::from_min_max(top, pos2(top.x + inner, y + row_h)),
                Sense::hover(),
            );
            if framed {
                ui.add_space(19.0);
                let frame = Rect::from_min_max(
                    frame_top + vec2(0.0, legend.height() / 2.0),
                    pos2(frame_top.x + width, ui.cursor().min.y),
                );
                let painter = ui.painter();
                painter.rect(
                    frame,
                    corner(theme.radius.sm),
                    Color32::TRANSPARENT,
                    crate::widgets::line(ui.ctx(), c.border),
                    egui::StrokeKind::Inside,
                );
                // The legend interrupts the frame's top edge.
                let lx = frame.left() + 25.0;
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(lx - 4.0, frame.top() - 1.0),
                        vec2(legend.width() + 8.0, 3.0),
                    ),
                    0.0,
                    c.elevated,
                );
                legend.paint(painter, pos2(lx, frame.top() - legend.height() / 2.0));
            }
            ui.add_space(14.0);
            // After a choice in this frame: the filter chosen now.
            let mismatch = mismatch(&p.processing_mode);
            let message = match &test.phase {
                MicTestPhase::Idle if stopped => texts::mic_test_stopped().to_owned(),
                MicTestPhase::Idle => texts::mic_test_intro().into(),
                MicTestPhase::Pending => texts::mic_test_starting().into(),
                MicTestPhase::Active => mismatch.map_or_else(
                    || {
                        super::diagnostics::processing_text(
                            &p.processing_mode,
                            test.noise_filter,
                            test.device.as_deref(),
                            &p.audio_input_id,
                        )
                    },
                    |mismatch| mismatch.text(&p.processing_mode),
                ),
                MicTestPhase::Error(text) => text.clone(),
            };
            // A status, as the web's `<p role="status">`: it says which
            // filter runs and how the test goes.
            controls::read_paragraph(
                ui,
                "gelabber-mic-test-status",
                egui::Role::Status,
                &message,
                text::BODY,
                c.text,
                width,
            );
            if mismatch.is_some_and(|m| m.retry()) {
                ui.add_space(8.0);
                let label = common::try_again();
                let w = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 26.0;
                let r = Rect::from_min_size(ui.cursor().min, vec2(w, 32.0));
                if ui.put(r, Button::new(label).small()).clicked() {
                    action = Some(true);
                }
            }
            if test.clipping {
                ui.add_space(14.0);
                controls::paragraph(ui, texts::mic_test_clipping(), text::BODY, c.text, width);
            }
            ui.add_space(14.0);
            // The buttons go on in a second row where they do not fit.
            let left = ui.cursor().min.x;
            let mut at = ui.cursor().min;
            let mut place = |ui: &Ui, label: &str| {
                let w = Block::single(ui, label, text::UI.weight(600.0), c.text).width() + 34.0;
                if at.x > left && at.x + w > left + width {
                    at = pos2(left, at.y + 36.0 + 8.0);
                }
                let rect = Rect::from_min_size(at, vec2(w, 36.0));
                at.x += w + 8.0;
                rect
            };
            let primary = if running {
                texts::mic_test_stop()
            } else {
                texts::mic_test_start()
            };
            let button = if running {
                Button::new(primary)
            } else {
                Button::new(primary).primary()
            };
            let start = place(ui, primary);
            if ui.put(start, button).clicked() {
                action = Some(!running);
            }
            if test.phase == MicTestPhase::Active {
                let label = if test.recording {
                    texts::mic_test_stop_recording()
                } else {
                    texts::mic_test_start_recording()
                };
                let record = place(ui, label);
                if ui.put(record, Button::new(label)).clicked() {
                    if test.recording {
                        app.call.finish_mic_recording();
                    } else {
                        app.call.record_mic_test();
                    }
                }
            }
            let ghost = Button::new(common::close()).ghost();
            let ghost = if framed {
                ghost.text_color(c.accent_text)
            } else {
                ghost
            };
            let close_rect = place(ui, common::close());
            if ui.put(close_rect, ghost).clicked() {
                close = true;
            }
            recordings(ui, app.call, &test, width);
            ui.add_space(14.0);
            let note = texts::mic_test_switch_note();
            controls::paragraph(ui, note, text::BODY, c.muted, width);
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
