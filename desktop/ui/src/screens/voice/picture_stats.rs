//! "Technische Angaben": resolution,
//! frame rate, codec and bitrate on every large picture, switched on in a
//! picture's menu for all of them on this device, and what the own Live
//! sends, in the Live menu. The figures are the call's
//! ([`Call::watch_pictures`]), read once a second while one of them shows.

use std::time::Duration;

use egui::{Color32, Id, Pos2, Rect, Sense, Ui, Vec2, vec2};
use gelabber_call::diagnostics::{self, Picture};
use gelabber_call::{Call, VideoKey};
use gelabber_i18n::voice as texts;

use super::look;
use crate::screens::settings::{controls, prefs};
use crate::text::{self, Block};
use crate::theme::{Theme, corner};

/// A picture from this width on is large; one in front always is.
pub const LARGE: f32 = 480.0;

const PAD: Vec2 = vec2(6.0, 2.0);

fn frame_parts(p: &Picture) -> Vec<String> {
    let size = p.width.zip(p.height).filter(|(w, h)| *w > 0 && *h > 0);
    [
        size.map(|(w, h)| format!("{w}×{h}")),
        p.fps.map(|fps| texts::stats_fps(fps.round() as u32)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn line_text(p: &Picture) -> String {
    let mut parts = frame_parts(p);
    parts.extend(p.codec.clone());
    parts.extend(p.bitrate_bps.map(|b| diagnostics::format_bps(Some(b))));
    parts.join(" · ")
}

fn watch_figures(ui: &Ui, call: &Call, key: VideoKey) -> Option<Picture> {
    call.watch_pictures();
    ui.ctx().request_repaint_after(Duration::from_secs(1));
    call.with_state(|s| s.pictures.get(&key).cloned())
}

pub struct Line {
    words: String,
    block: Block,
}

impl Line {
    /// `None` while "Technische Angaben" is off.
    pub fn of(ui: &Ui, call: &Call, key: VideoKey) -> Option<Self> {
        if !prefs::get(ui.ctx()).picture_stats {
            return None;
        }
        let words = watch_figures(ui, call, key)
            .map(|p| line_text(&p))
            .filter(|words| !words.is_empty())
            .unwrap_or_else(|| texts::stats_measuring().to_owned());
        let block = Block::single(ui, &words, text::META, Color32::WHITE);
        Some(Self { words, block })
    }

    pub fn size(&self) -> Vec2 {
        self.block.size() + 2.0 * PAD
    }

    pub fn paint(&self, ui: &Ui, key: VideoKey, at: Pos2, opacity: f32) {
        let rect = Rect::from_min_size(at, self.size());
        let radius = corner(Theme::of(ui.ctx()).radius.xs);
        let fill = look::pill(0.82).gamma_multiply(opacity);
        ui.painter().rect_filled(rect, radius, fill);
        let white = Color32::WHITE.gamma_multiply(opacity);
        self.block.paint_tinted(ui.painter(), at + PAD, Some(white));
        let id = Id::unique(("voice-picture-stats", key.0, ui.layer_id()));
        ui.interact(rect, id, Sense::hover()).widget_info(|| {
            let label = texts::stats_line(&self.words);
            egui::WidgetInfo::labeled(egui::Role::Label, true, label)
        });
    }
}

/// "Sendet 1280×720 · 30 fps": what the own Live really
/// sends, as measured, or why there is nothing to name.
pub fn sending(ui: &mut Ui, call: &Call, key: VideoKey, watchers: usize, width: f32) {
    let measured = watch_figures(ui, call, key);
    let rate = measured.as_ref().and_then(|p| p.bitrate_bps);
    let sent = measured
        .filter(|_| rate.is_some_and(|rate| rate > 0.0))
        .map(|p| frame_parts(&p).join(" · "))
        .filter(|sent| !sent.is_empty());
    let words = match (sent, watchers) {
        (Some(sent), 0) => texts::live_sending_to_nobody(&sent),
        (Some(sent), _) => texts::live_sending(&sent),
        (None, 0) => texts::live_nobody_receives().to_owned(),
        (None, _) if rate == Some(0.0) => texts::live_sending_nothing().to_owned(),
        (None, _) => texts::live_sending_measuring().to_owned(),
    };
    let muted = Theme::of(ui.ctx()).c.muted;
    let (id, role) = ("gelabber-live-sending", egui::Role::Label);
    controls::read_paragraph(ui, id, role, &words, controls::HINT, muted, width);
}

pub fn switch(ui: &mut Ui, width: f32, indent: f32) {
    let on = prefs::get(ui.ctx()).picture_stats;
    let (label, hint) = (texts::stats_label(), texts::stats_hint());
    if super::call_bar::switch_entry(ui, label, Some(hint), on, width, indent) {
        prefs::update(ui.ctx(), |p| p.picture_stats = !on);
    }
}
