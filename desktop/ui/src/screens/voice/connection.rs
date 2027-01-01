//! The call's connection, over its place in the call bar: how it is in one
//! sentence, the figures behind "Alle Details", and the way back to the
//! channel.

use egui::{Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_call::{CallState, CallStatus, Connection, diagnostics as figures};
use gelabber_i18n::{diagnostics as words, voice as texts};
use uuid::Uuid;

use super::{diagnostics, floating, menu};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::route::Route;
use crate::screens::settings;
use crate::screens::shell::common::paint_mid;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::float;

/// How the call hears and is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Measuring,
    Good,
    /// Sound goes missing.
    Loss,
    /// It comes late.
    Delay,
    Reconnecting,
}

impl Verdict {
    pub fn of(state: &CallState) -> Self {
        match (&state.status, &state.connection) {
            (CallStatus::Reconnecting, _) => Self::Reconnecting,
            (CallStatus::Connected, Some(connection)) => Self::measured(connection),
            _ => Self::Measuring,
        }
    }

    fn measured(connection: &Connection) -> Self {
        match diagnostics::level(connection) {
            0 => Self::Measuring,
            3.. => Self::Good,
            _ if connection
                .loss
                .is_some_and(|loss| diagnostics::loss_tone(loss) != diagnostics::Tone::Good) =>
            {
                Self::Loss
            }
            _ => Self::Delay,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Self::Measuring => words::flows_waiting(),
            Self::Good => words::verdict_good(),
            Self::Loss => words::verdict_loss(),
            Self::Delay => words::verdict_delay(),
            Self::Reconnecting => texts::call_reconnecting(),
        }
    }

    /// Something to tell without being asked.
    pub fn bad(self) -> bool {
        matches!(self, Self::Loss | Self::Delay | Self::Reconnecting)
    }
}

/// The bars of the connection in `rect`: grey while there is nothing to
/// say, amber or red where there is.
pub fn sign(ui: &Ui, rect: Rect, state: &CallState) {
    let c = Theme::of(ui.ctx()).c;
    let verdict = Verdict::of(state);
    let level = match verdict {
        Verdict::Measuring => 0,
        Verdict::Good => 4,
        Verdict::Reconnecting => 1,
        Verdict::Loss | Verdict::Delay => state.quality.clamp(1, 2),
    };
    let ink = if verdict.bad() { c.warning } else { c.muted };
    let mut x = rect.center().x - 9.0;
    let foot = rect.center().y + 7.0;
    for (n, height) in [4.0, 7.0, 10.0, 14.0].into_iter().enumerate() {
        let bar = Rect::from_min_max(pos2(x, foot - height), pos2(x + 3.0, foot));
        let lit = n < usize::from(level);
        let ink = if lit { ink } else { ink.gamma_multiply(0.3) };
        ui.painter().rect_filled(bar, corner(1.0), ink);
        x += 5.0;
    }
}

const MAIN: usize = 0;
const DETAILS: usize = 1;

/// The menu on `level`; `Some(None)` closes it, `Some(Some(_))` turns to
/// another level.
pub fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    state: &CallState,
    call: (Uuid, Uuid),
    level: usize,
) -> Option<Option<usize>> {
    if level == DETAILS {
        return details(ui, state);
    }
    let mut next = None;
    verdict(ui, state);
    if menu::onwards(ui, Icon::Info, texts::quality_all_details()) {
        next = Some(Some(DETAILS));
    }
    if !floating::on_call_page(app.nav.route(), call.1) {
        if menu::action(ui, Icon::Back, texts::float_back_call(), false) {
            app.nav.navigate_route(&Route::of_call(call.0, call.1));
            next = Some(None);
        }
        // The watched Live whose floating view was hidden (GEL-147).
        if floating::hidden(ui.ctx()).is_some()
            && menu::action(ui, Icon::Eye, texts::float_show(), false)
        {
            floating::show_again(ui.ctx());
            next = Some(None);
        }
    }
    next
}

/// The sentence, in the same place from the first moment on.
fn verdict(ui: &mut Ui, state: &CallState) {
    let c = Theme::of(ui.ctx()).c;
    let said = Verdict::of(state);
    let left = float::ROW_SIDE + 16.0 + 10.0;
    let room = ui.available_width() - left - float::ROW_SIDE;
    let ink = if said == Verdict::Measuring {
        c.muted
    } else {
        c.text
    };
    let block = Block::wrapped(ui, said.text(), text::UI.weight(600.0), ink, room);
    let height = (block.height() + 2.0 * space::S2).max(float::TALL);
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    crate::widgets::announce(&response, egui::Role::Status, said.text());
    let at = Rect::from_min_size(
        rect.min + vec2(float::ROW_SIDE - 1.0, 0.0),
        vec2(18.0, height),
    );
    sign(ui, at, state);
    paint_mid(ui.painter(), &block, rect.left() + left, rect.center().y);
}

/// The figures behind the sentence.
fn details(ui: &mut Ui, state: &CallState) -> Option<Option<usize>> {
    let mut next = menu::back(ui, texts::quality_all_details()).then_some(Some(MAIN));
    let measured = state
        .connection
        .clone()
        .filter(|_| diagnostics::measuring(state));
    let known = measured.is_some();
    let of = measured.unwrap_or_default();
    let rate = |bps: Option<f64>| bps.map(|b| figures::format_bps(Some(b)));
    let way = |relay| match relay {
        true => words::status_path_relay().to_owned(),
        false => words::status_path_direct().to_owned(),
    };
    for (label, value) in [
        (
            words::status_ping(),
            of.rtt_ms.map(|ms| format!("{ms:.0} ms")),
        ),
        (
            words::status_packet_loss(),
            of.loss.map(diagnostics::percent),
        ),
        (texts::quality_sending(), rate(of.sent_bps)),
        (texts::quality_receiving(), rate(of.received_bps)),
        (words::status_connected(), of.relay.map(way)),
    ] {
        figure(ui, label, value.as_deref(), known);
    }
    float::rule(ui);
    if menu::action(ui, Icon::Gear, texts::quality_settings(), false) {
        settings::open_media(ui.ctx(), settings::MediaTarget::Diagnostics);
        next = Some(None);
    }
    next
}

/// One figure; before the first measurement a quiet bar in its place.
fn figure(ui: &mut Ui, label: &str, value: Option<&str>, known: bool) {
    let c = Theme::of(ui.ctx()).c;
    let size = vec2(ui.available_width(), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let rect = rect.shrink2(Vec2::new(float::ROW_SIDE, 0.0));
    let mid = rect.center().y;
    let name = Block::single(ui, label, text::UI, c.muted);
    paint_mid(ui.painter(), &name, rect.left(), mid);
    let said = match value {
        Some(value) => {
            let block = Block::single(ui, value, text::UI, c.text);
            paint_mid(ui.painter(), &block, rect.right() - block.width(), mid);
            format!("{label}: {value}")
        }
        None if known => {
            let block = Block::single(ui, "–", text::UI, c.muted);
            paint_mid(ui.painter(), &block, rect.right() - block.width(), mid);
            label.to_owned()
        }
        None => {
            let at = pos2(rect.right() - 48.0, mid - 5.0);
            let bar = Rect::from_min_size(at, vec2(48.0, 10.0));
            ui.painter().rect_filled(bar, corner(2.0), c.hover);
            label.to_owned()
        }
    };
    crate::widgets::announce(&response, egui::Role::Label, &said);
}
