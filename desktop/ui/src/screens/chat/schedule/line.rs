//! The line over the composer (GEL-96): how many messages of the
//! conversation are scheduled, how many of them could not be sent, and
//! the files of one on their way up.

use egui::{Rect, Ui, pos2, vec2};
use gelabber_client::store::SendStage;
use gelabber_client::{Client, SendStatus};
use gelabber_i18n::{chat as texts, common};
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::screens::shell::common::line;
use crate::text::{Block, TextStyle};
use crate::theme::Theme;
use crate::widgets::{Link, link};

const ROW: f32 = 20.0;
const GAP: f32 = 8.0;
const STYLE: TextStyle = TextStyle::new(13.0, 500.0, 1.35);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Line {
    waiting: usize,
    failed: usize,
    /// How much of the files to schedule has arrived, in percent.
    uploading: Option<u8>,
}

pub enum Pressed {
    ShowList,
    StopUpload,
}

impl Line {
    pub fn of(client: &Client, channel: Uuid) -> Self {
        client.with_state(|s| {
            let Some(list) = &s.scheduled else {
                return Self::default();
            };
            let (waiting, failed) = list.counts(channel);
            let going = s.scheduling.get(&channel).filter(|p| {
                p.status == SendStatus::Sending && p.stage != SendStage::Bind && !p.files.is_empty()
            });
            let uploading = going.map(|p| {
                let done = p.uploaded.len() * 100 + usize::from(p.percent);
                (done / p.files.len()).min(100) as u8
            });
            Self {
                waiting,
                failed,
                uploading,
            }
        })
    }

    pub fn height(&self) -> f32 {
        let rows =
            usize::from(self.waiting + self.failed > 0) + usize::from(self.uploading.is_some());
        rows as f32 * (ROW + GAP)
    }

    /// Draws it at the top of `rect`, [`Self::height`] tall.
    pub fn show(&self, ui: &mut Ui, rect: Rect, channel: Uuid) -> Option<Pressed> {
        let c = Theme::of(ui.ctx()).c;
        ui.painter().rect_filled(rect, 0.0, c.bg);
        let mut row =
            Rect::from_min_size(rect.min + vec2(16.0, 0.0), vec2(rect.width() - 32.0, ROW));
        let id = egui::Id::unique(("gelabber-scheduled-line", channel));
        let mut pressed = None;
        if let Some(percent) = self.uploading {
            let text = texts::attachment_uploading(percent);
            let look = (Icon::Clock, false);
            if part(ui, row, id.with("upload"), look, &text, common::cancel()) {
                pressed = Some(Pressed::StopUpload);
            }
            row = row.translate(vec2(0.0, ROW + GAP));
        }
        if self.waiting + self.failed > 0 {
            let failed = self.failed > 0;
            let mut words = Vec::new();
            if failed {
                words.push(texts::schedule_failed_count(self.failed as u64));
            }
            if self.waiting > 0 {
                words.push(texts::schedule_waiting(self.waiting as u64));
            }
            let icon = if failed { Icon::Warning } else { Icon::Clock };
            let show = texts::composer_show_unsent();
            let text = words.join(" · ");
            if part(ui, row, id.with("list"), (icon, failed), &text, show) {
                pressed = Some(Pressed::ShowList);
            }
        }
        pressed
    }
}

/// One row: icon and text, and `action` as a link after them. Returns
/// whether that was pressed.
fn part(
    ui: &mut Ui,
    row: Rect,
    id: egui::Id,
    (icon, failed): (Icon, bool),
    text: &str,
    action: &str,
) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let color = if failed { c.danger } else { c.muted };
    icons::paint(
        ui.painter(),
        icon,
        pos2(row.left() + 10.0, row.center().y - 7.0),
        14.0,
        color,
    );
    let style = STYLE.weight(600.0);
    let go = Block::single(ui, action, style, c.text);
    let at = pos2(row.left() + 32.0, row.top() + 1.0);
    let room = row.right() - 10.0 - go.width() - GAP - at.x;
    let words = line(ui, text, STYLE, color, room);
    words.paint(ui.painter(), at);
    let link_rect = Rect::from_min_size(pos2(at.x + words.width() + GAP, at.y), go.size());
    let read = ui.interact(
        Rect::from_min_size(at, words.size()),
        id,
        egui::Sense::hover(),
    );
    crate::widgets::announce(&read, egui::Role::Status, text);
    go.paint(ui.painter(), link_rect.min);
    link::underline(
        ui.painter(),
        style,
        link_rect.top(),
        link_rect.left(),
        link_rect.right(),
        c.text,
    );
    Link::interact(ui, link_rect, id.with("link"), action).clicked()
}
