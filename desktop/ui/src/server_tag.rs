//! A server tag after a name (GEL-98; web components/ServerTagChip.tsx):
//! the tag of a listed server the person belongs to, in its own face and
//! colour beside a name with a font or a colour.

use egui::{Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use gelabber_client::ServerTag;
use uuid::Uuid;

use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};

/// In a line of a message or the member list: 600 11px / 16px.
pub const LINE: TextStyle = TextStyle::new(11.0, 600.0, 16.0 / 11.0);
/// Beside the profile card's name: 600 12px / 20px.
pub const CARD: TextStyle = TextStyle::new(12.0, 600.0, 20.0 / 12.0);

/// The padding and the border left and right.
const PAD: f32 = 5.0 + 1.0;
/// Between the emoji and the text.
const GAP: f32 = 3.0;

/// A tag laid out.
pub struct Chip {
    server: Uuid,
    title: String,
    emoji: Option<Block>,
    text: Block,
}

impl Chip {
    pub fn new(ui: &Ui, tag: &ServerTag, style: TextStyle) -> Self {
        let c = Theme::of(ui.ctx()).c;
        Self {
            server: tag.server_id,
            title: gelabber_i18n::members::tag_title(&tag.text),
            emoji: tag
                .emoji
                .as_ref()
                .map(|emoji| Block::single(ui, emoji, style, c.text)),
            text: Block::single(ui, &tag.text, style, c.muted),
        }
    }

    pub fn server(&self) -> Uuid {
        self.server
    }

    pub fn width(&self) -> f32 {
        let emoji = self.emoji.as_ref().map_or(0.0, |e| e.width() + GAP);
        2.0 * PAD + emoji + self.text.width()
    }

    /// Paints it with the middle of its left edge at `at` and says on hover
    /// what a click does. Sensing clicks it is a button of its own, else a
    /// part of the control it is on.
    pub fn show(&self, ui: &Ui, id: Id, at: Pos2, sense: Sense) -> Response {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let height = self.text.height() + 2.0;
        let rect = Rect::from_min_size(pos2(at.x, at.y - height / 2.0), vec2(self.width(), height));
        let response = ui.interact(rect, id, sense);
        let hovered = response.contains_pointer();
        let shown = crate::widgets::snap(ui.ctx(), rect);
        ui.painter().rect(
            shown,
            corner(theme.radius.sm),
            if hovered {
                c.hover
            } else {
                egui::Color32::TRANSPARENT
            },
            Stroke::new(1.0, c.border_strong),
            StrokeKind::Inside,
        );
        let mut x = rect.left() + PAD;
        if let Some(emoji) = &self.emoji {
            emoji.paint(ui.painter(), pos2(x, at.y - emoji.height() / 2.0));
            x += emoji.width() + GAP;
        }
        self.text.paint_tinted(
            ui.painter(),
            pos2(x, rect.top() + 1.0),
            hovered.then_some(c.text),
        );
        if sense.senses_click() {
            crate::widgets::announce(&response, egui::Role::Button, &self.title);
        }
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
        }
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response.on_hover_text(&self.title)
    }
}
