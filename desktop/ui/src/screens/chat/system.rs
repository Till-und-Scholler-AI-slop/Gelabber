//! The lines the server writes (GEL-90; components/SystemLine.tsx).

use egui::{Pos2, Sense, Ui};
use gelabber_client::Message;
use gelabber_i18n::polls as texts;

use super::time;
use crate::text::{self, Block, Rich, TextStyle};
use crate::theme::Theme;
use crate::widgets::tooltip::{Side, Tooltip};

const LINE: TextStyle = TextStyle::new(13.5, 400.0, 1.5);
const TIME: TextStyle = TextStyle::new(11.0, 400.0, 1.5);
/// The runs of the line that are more than text.
const LINK: usize = 1;
const WHEN: usize = 3;

/// `systemText`: the line in the reader's language. A kind this app does not
/// know says its `content`.
pub fn text(message: &Message) -> String {
    match message.system.as_ref().and_then(|s| s.poll_ended()) {
        Some((question, winners)) => texts::ended_line(question, &winners),
        None => message.content.clone(),
    }
}

/// The laid-out line: the text, the way to the poll, the time.
pub struct Line {
    block: Block,
    link: String,
}

impl Line {
    pub fn layout(ui: &Ui, message: &Message, when: &str, width: f32) -> Self {
        let c = Theme::of(ui.ctx()).c;
        let poll = message.reply.as_ref().filter(|r| !r.deleted);
        // It stays in one piece at the end of a line.
        let link = poll.map_or(String::new(), |_| texts::show_poll().replace(' ', "\u{a0}"));
        let when = when.replace(' ', "\u{a0}");
        let block = Rich::new(LINE)
            .push(&format!("{} ", text(message)), LINE, c.muted)
            .push(&link, LINE, c.accent_text)
            .push(if link.is_empty() { " " } else { "  " }, LINE, c.muted)
            .push(&when, TIME, c.muted)
            .wrap(width)
            .layout(ui);
        Self { block, link }
    }

    pub fn height(&self) -> f32 {
        self.block.height()
    }

    /// What a screen reader says for the message: the line and its time.
    pub fn spoken(&self, message: &Message, when: &str) -> String {
        format!("{}, {when}", text(message))
    }

    /// The first line's, for the mark in the avatar's place.
    pub fn line_height(&self) -> f32 {
        LINE.line_px()
    }

    /// Paints the line at `at`; whether the link was clicked.
    pub fn paint(
        &self,
        ui: &mut Ui,
        message: &Message,
        at: Pos2,
        id: egui::Id,
        selected: &mut Option<egui::Response>,
    ) -> bool {
        let line = self.block.select(ui, id.with("line"), at);
        self.block.paint_selectable(ui, &line, at);
        text::join(selected, line);
        if let Some(rect) = self.block.section_rect(at, WHEN) {
            let when = ui.interact(rect, id.with("time"), Sense::hover());
            Tooltip::new(&time::format_full(message.created_at)).on_hover(&when, Side::Above);
        }
        if self.link.is_empty() {
            return false;
        }
        let Some(rect) = self.block.section_rect(at, LINK) else {
            return false;
        };
        crate::widgets::Link::interact(ui, rect, id.with("show-poll"), texts::show_poll()).clicked()
    }
}
