//! "Bot" after the name of a bot (GEL-292), "Webhook" after a webhook's
//! (GEL-337; web components/BotLabel.tsx).

use std::borrow::Cow;

use egui::{Color32, Painter, Pos2, Rect, Ui, pos2, vec2};
use gelabber_client::AuthorKind;
use gelabber_i18n::members;

use crate::server_tag::LINE;
use crate::text::{Block, Rich, TextStyle};
use crate::theme::{Theme, corner};

const PAD: f32 = 5.0;
/// Between the name and the label.
const GAP: f32 = 6.0;

fn text_of(kind: AuthorKind) -> Option<&'static str> {
    match kind {
        AuthorKind::Person => None,
        AuthorKind::Bot => Some(members::bot()),
        AuthorKind::Webhook => Some(members::webhook()),
    }
}

/// The label laid out.
pub struct BotLabel(Block);

impl BotLabel {
    /// `None` after a person's name.
    pub fn of(ui: &Ui, kind: impl Into<AuthorKind>) -> Option<Self> {
        let color = Theme::of(ui.ctx()).c.accent_text;
        text_of(kind.into()).map(|label| Self(Block::single(ui, label, LINE, color)))
    }

    /// With the gap before it.
    pub fn width(&self) -> f32 {
        GAP + 2.0 * PAD + self.0.width()
    }

    /// Paints it behind a name that ends at `at.x`, its middle at `at.y`.
    pub fn paint(&self, ui: &Ui, at: Pos2) {
        self.paint_on(ui.painter(), at);
    }

    pub fn paint_on(&self, painter: &Painter, at: Pos2) {
        let ctx = painter.ctx();
        let theme = Theme::of(ctx);
        let rect = Rect::from_min_size(
            pos2(at.x + GAP, at.y - self.0.height() / 2.0),
            vec2(self.width() - GAP, self.0.height()),
        );
        painter.rect_filled(
            crate::widgets::snap(ctx, rect),
            corner(theme.radius.sm),
            fill(&theme),
        );
        self.0.paint(painter, pos2(rect.left() + PAD, rect.top()));
    }
}

/// The room [`BotLabel::of`] takes: none after a person's name.
pub fn width(label: Option<&BotLabel>) -> f32 {
    label.map_or(0.0, BotLabel::width)
}

fn fill(theme: &Theme) -> Color32 {
    theme.c.accent.gamma_multiply(0.16)
}

/// The label behind a name that is part of a paragraph.
pub fn push(ui: &Ui, line: Rich, kind: AuthorKind) -> Rich {
    let Some(label) = text_of(kind) else {
        return line;
    };
    let theme = Theme::of(ui.ctx());
    let label = format!("\u{a0}{label}\u{a0}");
    let style = TextStyle::new(11.0, 600.0, 1.5);
    line.push(" ", style, theme.c.text).push_filled(
        &label,
        style,
        theme.c.accent_text,
        fill(&theme),
    )
}

/// `name` as a screen reader says it.
pub fn spoken(name: &str, kind: impl Into<AuthorKind>) -> Cow<'_, str> {
    match text_of(kind.into()) {
        Some(label) => Cow::Owned(format!("{name}, {label}")),
        None => Cow::Borrowed(name),
    }
}
