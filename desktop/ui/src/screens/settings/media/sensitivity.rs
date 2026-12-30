//! "Empfindlichkeit" (GEL-27): from how loud on the microphone sends, by
//! itself or from a level of one's own, which a meter helps to find. The
//! meter follows the call's microphone, or the microphone test's capture
//! while the level is checked.

use std::time::Duration;

use egui::{Id, Rect, Ui, UiBuilder, pos2, vec2};
use gelabber_call::logic::{GATE_THRESHOLD_MAX, GATE_THRESHOLD_MIN, GateMode};
use gelabber_call::{CallStatus, MicTestPhase, MicTestUse};
use gelabber_i18n::settings as texts;

use crate::app::AppCtx;
use crate::screens::settings::controls::{self, Named};
use crate::screens::settings::prefs::Prefs;
use crate::screens::voice::dialogs;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::{Button, unfold};

/// Where `db` sits on the meter and the slider, 0..1.
fn position(db: f64) -> f32 {
    let db = db.clamp(GATE_THRESHOLD_MIN, GATE_THRESHOLD_MAX);
    ((db - GATE_THRESHOLD_MIN) / (GATE_THRESHOLD_MAX - GATE_THRESHOLD_MIN)) as f32
}

pub(super) fn rows(ui: &mut Ui, app: &AppCtx, p: &mut Prefs) {
    let choices = [texts::media_gate_auto(), texts::media_gate_own()];
    let name = texts::media_gate_title();
    let at = usize::from(!p.gate_auto);
    if let Some(i) = controls::choice_row(ui, "gate-auto", name, &choices, at) {
        p.gate_auto = i == 0;
    }
    let id = Id::unique("gelabber-gate-threshold");
    unfold(ui, id, !p.gate_auto, |ui| threshold(ui, app, p));
}

/// The level from which on it sends, with the microphone's own under the
/// slider in the same scale.
fn threshold(ui: &mut Ui, app: &AppCtx, p: &mut Prefs) {
    let (joined, in_call) = app.call.with_state(|s| {
        let joined = matches!(s.status, CallStatus::Connected | CallStatus::Reconnecting);
        (joined, s.input_gate)
    });
    let test = app.call.mic_test();
    let checking = !joined && matches!(test.phase, MicTestPhase::Pending | MicTestPhase::Active);
    if checking {
        dialogs::keep_level_check(ui.ctx());
    }
    // The meter moves without input events.
    if checking || joined {
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }
    let live = if joined {
        in_call
    } else if test.phase == MicTestPhase::Active {
        test.input_gate
    } else {
        None
    }
    .filter(|gate| gate.mode != GateMode::Off);
    let hint = match live {
        Some(gate) if gate.open => texts::media_gate_open(),
        Some(_) => texts::media_gate_closed(),
        None if !joined && matches!(test.phase, MicTestPhase::Error(_)) => {
            texts::media_gate_check_failed()
        }
        None => texts::media_gate_threshold_hint(),
    };
    const SLIDER: f32 = 20.0;
    const METER: f32 = 6.0;
    let name = Named::new(texts::media_gate_threshold()).hint(hint);
    let size = vec2(controls::SELECT, SLIDER + space::S1 + METER);
    controls::setting_row(ui, name, size, |ui| {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let at = ui.max_rect();
        let shown = texts::media_gate_db(p.gate_threshold_db.round() as i64);
        let words = Block::single(ui, &shown, text::UI, c.muted);
        let beside = pos2(
            at.right() - words.width(),
            at.top() + (SLIDER - words.height()) / 2.0,
        );
        words.paint(ui.painter(), beside);
        let track = Rect::from_min_size(at.min, vec2(at.width() - controls::VALUE, SLIDER));
        controls::place(ui, UiBuilder::new().max_rect(track), |ui| {
            let range = (GATE_THRESHOLD_MIN, GATE_THRESHOLD_MAX, 1.0);
            let called = (name.label, shown.as_str());
            let value = &mut p.gate_threshold_db;
            controls::slider(ui, "gate-threshold", called, value, range, false)
        });
        // Half a thumb in, as the slider's own ends are.
        let meter = Rect::from_min_max(
            pos2(track.left() + 7.0, at.bottom() - METER),
            pos2(track.right() - 7.0, at.bottom()),
        );
        let round = corner(theme.radius.full);
        ui.painter().rect_filled(meter, round, c.border);
        let level = live.map_or(0.0, |gate| position(gate.level_db));
        if level > 0.0 {
            let filled = meter.with_max_x(meter.left() + level * meter.width());
            let open = live.is_some_and(|gate| gate.open);
            let color = if open { c.online_text } else { c.subtle };
            ui.painter().rect_filled(filled, round, color);
        }
        let x = meter.left() + position(p.gate_threshold_db) * meter.width();
        let line = Rect::from_center_size(pos2(x, meter.center().y), vec2(2.0, METER + 6.0));
        ui.painter().rect_filled(line, corner(1.0), c.text);
    });
    if joined {
        return;
    }
    let label = if checking {
        texts::media_gate_stop_check()
    } else {
        texts::media_gate_check()
    };
    if ui.add(Button::new(label)).clicked() {
        if checking {
            app.call.stop_mic_test();
        } else {
            app.call.start_mic_test(MicTestUse::LevelCheck);
            dialogs::keep_level_check(ui.ctx());
        }
    }
    ui.add_space(space::S2);
}
