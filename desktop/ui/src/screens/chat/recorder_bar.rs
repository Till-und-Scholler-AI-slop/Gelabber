//! The composer's microphone button and the bar in the place of its row
//! while a voice message is recorded (GEL-309; web
//! components/VoiceRecorder.tsx): "Verwerfen", the time, what the microphone
//! hears and "Senden". The recording is the call's
//! ([`gelabber_call::Call::recorder`]).

use std::time::Duration;

use egui::{Align2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use gelabber_call::{RecorderState, RecordingEnd};
use gelabber_i18n::{chat as texts, voice as voice_texts};

use super::player;
use crate::icons::{self, Icon};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, brightness, corner};
use crate::widgets::tooltip::{Side, Tooltip};

/// One level of the picture.
const LEVEL: u32 = 100;
const LEVELS: usize = 50;
const WAVE_WIDTH: f32 = 320.0;
const GAP: f32 = 10.0;
const TIME: TextStyle = crate::text::UI;
const NOTE: TextStyle = crate::text::META;

pub enum BarAction {
    Discard,
    Send,
}

/// What the bar remembers while it is shown.
#[derive(Default)]
pub struct RecorderBar {
    shown: bool,
    /// The last levels, the newest at the end, and how many there were.
    levels: Vec<f32>,
    heard: u32,
    /// The keyboard was elsewhere at the end of the last frame.
    elsewhere: bool,
}

fn discard_id(edit: egui::Id) -> egui::Id {
    edit.with("recording-discard")
}

fn send_id(edit: egui::Id) -> egui::Id {
    edit.with("recording-send")
}

/// The microphone button; off during a call, and says why. Whether it was
/// pressed.
pub fn record_button(ui: &Ui, rect: Rect, edit: egui::Id, in_call: bool) -> bool {
    let label = texts::voice_message_record();
    let id = edit.with("record");
    if !in_call {
        return super::composer::composer_icon(ui, rect, Icon::Mic, label, id);
    }
    let theme = Theme::of(ui.ctx());
    let reason = texts::voice_message_in_call();
    // Still in the focus order, so the reason can be read.
    let response = ui.interact(rect, id, Sense::focusable_noninteractive());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, false, label));
    response
        .ctx
        .accesskit_node_builder(id, |node| node.set_description(reason));
    let color = theme.c.muted.gamma_multiply(0.55);
    icons::paint_centered(ui.painter(), Icon::Mic, rect, 18.0, color);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_edge(ui.painter(), rect, 7.0, &theme);
    }
    Tooltip::new(reason).on_hover_or_focus(&response, Side::Above);
    false
}

impl RecorderBar {
    /// The recording is over. Whether the composer's field gets the
    /// keyboard: not away from where the user has gone meanwhile.
    pub fn close(&mut self, ctx: &egui::Context, edit: egui::Id) -> bool {
        let shown = std::mem::take(self).shown;
        shown
            && ctx.memory(|m| {
                m.focused()
                    .is_none_or(|f| f == discard_id(edit) || f == send_id(edit))
            })
    }

    pub fn show(
        &mut self,
        ui: &Ui,
        row: Rect,
        edit: egui::Id,
        recorder: RecorderState,
    ) -> Option<BarAction> {
        let ctx = ui.ctx();
        let theme = Theme::of(ctx);
        let c = theme.c;
        let mut action = None;
        if !self.shown {
            *self = Self {
                shown: true,
                levels: vec![0.0; LEVELS],
                ..Self::default()
            };
            ctx.memory_mut(|m| m.request_focus(send_id(edit)));
        }
        if ctx.memory(|m| m.has_focus(send_id(edit))) {
            // Enter still down from the microphone button is no "Senden".
            ui.input_mut(|i| {
                i.events.retain(|event| {
                    !matches!(
                        event,
                        egui::Event::Key {
                            key: egui::Key::Enter | egui::Key::Space,
                            repeat: true,
                            ..
                        }
                    )
                })
            });
        }
        // egui drops the focus on Esc before the pass: the last one counts.
        if !self.elsewhere
            && !super::composer::covered(ctx)
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            action = Some(BarAction::Discard);
        }

        let mid = row.center().y;
        let button = |x| Rect::from_min_size(pos2(x, mid - 17.0), Vec2::splat(34.0));
        let discard = button(row.left());
        if super::composer::composer_icon(
            ui,
            discard,
            Icon::Trash,
            texts::row_discard(),
            discard_id(edit),
        ) {
            action = Some(BarAction::Discard);
        }
        let send = button(row.right() - 34.0);
        // Nothing to send yet, but it has the keyboard.
        let ready = recorder != RecorderState::Opening;
        if send_button(ui, send, send_id(edit), ready).clicked() {
            action = Some(BarAction::Send);
        }

        let recording = matches!(recorder, RecorderState::Recording { .. });
        let (millis, note) = match recorder {
            RecorderState::Idle | RecorderState::Opening => (0, None),
            RecorderState::Recording { millis, level } => {
                self.hear(millis, level);
                ctx.request_repaint_after(Duration::from_millis(LEVEL.into()));
                (millis, None)
            }
            RecorderState::Stopped { millis, why } => (
                millis,
                Some(match why {
                    RecordingEnd::Limit => texts::voice_message_limit(),
                    RecordingEnd::Call => texts::voice_message_in_call(),
                    RecordingEnd::Lost => voice_texts::mic_not_found(),
                }),
            ),
        };
        let dot = pos2(discard.right() + GAP + 5.0, mid);
        let dot_color = if recording { c.danger } else { c.muted };
        ui.painter().circle_filled(dot, 5.0, dot_color);
        let clock = texts::audio_clock(u64::from(millis) / 1000);
        let time = Block::single(ui, &clock, TIME, c.text);
        let time_rect = Rect::from_min_size(
            pos2(dot.x + 5.0 + GAP, mid - time.height() / 2.0),
            vec2(time.width().max(34.0), time.height()),
        );
        time.paint(ui.painter(), time_rect.min);
        let timer = ui.interact(time_rect, edit.with("recording-time"), Sense::hover());
        crate::widgets::announce(&timer, egui::Role::Timer, &clock);

        let rest = Rect::from_min_max(
            pos2(time_rect.right() + GAP, row.top()),
            pos2(send.left() - GAP, row.bottom()),
        );
        if rest.is_positive() {
            match note {
                Some(note) => {
                    let mut job = crate::text::job(note, NOTE, c.muted, Some(rest.width()));
                    job.wrap.max_rows = 2;
                    let block = Block::new(ui, job, NOTE);
                    block.paint(ui.painter(), pos2(rest.left(), mid - block.height() / 2.0));
                }
                // The newest levels, as many as there is room for.
                None => {
                    let shown = vec2(rest.width().min(WAVE_WIDTH), player::WAVE_HEIGHT);
                    let shown = Align2::LEFT_CENTER.align_size_within_rect(shown, rest);
                    let wave = vec2(WAVE_WIDTH, player::WAVE_HEIGHT);
                    let wave = Align2::RIGHT_CENTER.align_size_within_rect(wave, shown);
                    let painter = ui.painter().with_clip_rect(shown);
                    player::waveform(&painter, &theme, wave, &self.levels, 1.0);
                }
            }
            let status = ui.interact(rest, edit.with("recording-status"), Sense::hover());
            let said = note.unwrap_or(if recording {
                texts::voice_message_recording()
            } else {
                ""
            });
            if !said.is_empty() {
                crate::widgets::announce(&status, egui::Role::Status, said);
            }
            if let Some(note) = note {
                // A narrow pane cuts it.
                Tooltip::new(note).on_hover(&status, Side::Above);
            }
        }
        self.elsewhere = ctx.memory(|m| {
            m.focused()
                .is_some_and(|f| f != discard_id(edit) && f != send_id(edit))
        });
        action
    }

    fn hear(&mut self, millis: u32, level: f32) {
        let heard = millis / LEVEL;
        let new = (heard.saturating_sub(self.heard) as usize).min(LEVELS);
        self.heard = heard;
        self.levels.drain(..new);
        self.levels.resize(LEVELS, level);
    }
}

fn send_button(ui: &Ui, rect: Rect, id: egui::Id, ready: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let sense = if ready {
        Sense::click()
    } else {
        Sense::focusable_noninteractive()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ready, texts::composer_send())
    });
    let fade = if ready { 1.0 } else { 0.55 };
    let lit = ready && response.hovered();
    let fill = if lit {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        theme.accent_fill().map(|c| brightness(c, 1.08))
    } else {
        theme.accent_fill()
    };
    fill.map(|c| c.gamma_multiply(fade)).paint(
        ui.painter(),
        rect,
        corner(theme.radius.sm),
        Stroke::NONE,
    );
    let ink = c.accent_ink.gamma_multiply(fade);
    icons::paint_centered(ui.painter(), Icon::Send, rect, 17.0, ink);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_edge(ui.painter(), rect, 7.0, &theme);
    }
    Tooltip::new(texts::composer_send()).on_hover(&response, Side::Above);
    response
}
