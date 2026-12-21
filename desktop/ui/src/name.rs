//! A person's name as GEL-82 draws it wherever it is styled: in their
//! font, in their highest role's colour or gradient or in their own colour
//! as the theme reads it ([`Theme::name_ink`]), then the role's dot and the
//! role's icon. Every such place lays the name out through [`Name`].

use egui::{Color32, Id, Rect, Sense, Ui, pos2};
use gelabber_client::{NameFont, NameStyle, RoleColor};

use crate::text::{self, Block, TextStyle};
use crate::theme::{NameFill, Theme};

/// `.role-name__dot`: 6px after the name, 8px wide.
const DOT_GAP: f32 = 6.0;
const DOT: f32 = 8.0;
/// The role icon: 4px after the name, or after the dot.
const ICON_GAP: f32 = 4.0;

/// `base` in the person's font: Inter Italic at the place's own weight,
/// or weight 800 or 300 through Inter's weight axis.
pub fn with_font(base: TextStyle, font: Option<NameFont>) -> TextStyle {
    match font {
        None => base,
        Some(NameFont::Italic) => base.italic(),
        Some(NameFont::Bold) => base.weight(800.0),
        Some(NameFont::Light) => base.weight(300.0),
    }
}

/// A styled name in a place whose text style is `base`.
pub struct Name {
    style: TextStyle,
    fill: Option<NameFill>,
    dot: Option<RoleColor>,
    /// The role's name and its icon, laid out.
    icon: Option<(String, Block)>,
}

impl Name {
    pub fn new(ui: &Ui, style: &NameStyle, base: TextStyle) -> Self {
        let theme = Theme::of(ui.ctx());
        let ink = theme.name_ink(style.paint);
        let icon = style.icon.as_ref().map(|icon| {
            let face = TextStyle::new(base.size, 400.0, base.line_height);
            let block = Block::single(ui, &icon.emoji, face, theme.c.text);
            (icon.role.clone(), block)
        });
        Self {
            style: with_font(base, style.font),
            fill: ink.fill,
            dot: ink.dot,
            icon,
        }
    }

    /// The place's style in the person's font.
    pub fn text_style(&self) -> TextStyle {
        self.style
    }

    /// One line; `plain` where the style gives the name no colour.
    pub fn single(&self, ui: &Ui, text: &str, plain: Color32) -> Block {
        self.inked(Block::single(ui, text, self.style, self.color(plain)))
    }

    /// One line cut with "…" at `max_width`.
    pub fn line(&self, ui: &Ui, text: &str, plain: Color32, max_width: f32) -> Block {
        self.inked(text::line(
            ui,
            text,
            self.style,
            self.color(plain),
            max_width,
        ))
    }

    /// Wrapped at `width`.
    pub fn wrapped(&self, ui: &Ui, text: &str, plain: Color32, width: f32) -> Block {
        self.inked(Block::wrapped(
            ui,
            text,
            self.style,
            self.color(plain),
            width,
        ))
    }

    fn color(&self, plain: Color32) -> Color32 {
        match self.fill {
            Some(NameFill::Solid(color)) => color,
            _ => plain,
        }
    }

    fn inked(&self, block: Block) -> Block {
        match self.fill {
            Some(NameFill::Gradient(from, to)) => block.gradient(from, to),
            _ => block,
        }
    }

    /// How wide the dot and the icon after the name are.
    pub fn marks_width(&self) -> f32 {
        let dot = self.dot.map_or(0.0, |_| DOT_GAP + DOT);
        dot + self
            .icon
            .as_ref()
            .map_or(0.0, |(_, icon)| ICON_GAP + icon.width())
    }

    /// Paints the dot and the icon after a name whose right edge is `x`,
    /// centred on `mid`; the icon reads as its role's name and says it on
    /// hover. Returns their width.
    pub fn paint_marks(&self, ui: &Ui, id: Id, x: f32, mid: f32) -> f32 {
        let theme = Theme::of(ui.ctx());
        let mut at = x;
        if let Some(color) = self.dot {
            let center = pos2(at + DOT_GAP + DOT / 2.0, mid);
            crate::screens::shell::common::role_name_dot(ui.painter(), &theme, center, color);
            at += DOT_GAP + DOT;
        }
        if let Some((role, icon)) = &self.icon {
            let top_left = pos2(at + ICON_GAP, mid - icon.height() / 2.0);
            icon.paint(ui.painter(), top_left);
            let rect = Rect::from_min_size(top_left, icon.size());
            let hover = ui
                .interact(rect, id.with("role-icon"), Sense::hover())
                .on_hover_text(role);
            crate::widgets::announce(&hover, egui::Role::Image, role);
            at += ICON_GAP + icon.width();
        }
        at - x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts;

    /// GEL-82: italic keeps the place's weight; bold and light set 800 and
    /// 300 on Inter's weight axis; none is the place's own face.
    #[test]
    fn a_font_sets_the_face_or_the_weight() {
        let base = text::BODY.weight(600.0);
        assert_eq!(with_font(base, None), base);
        let italic = with_font(base, Some(NameFont::Italic));
        assert_eq!(italic.font_id().family, fonts::italic_family());
        assert_eq!(italic.weight, 600.0);
        let bold = with_font(base, Some(NameFont::Bold));
        assert_eq!((bold.weight, bold.italic), (800.0, false));
        assert_eq!(bold.font_id().family, fonts::bold_family());
        let light = with_font(text::UI, Some(NameFont::Light));
        assert_eq!(light.weight, 300.0);
        assert_eq!(light.font_id().family, egui::FontFamily::Proportional);
        assert_eq!(light.coords(), text::UI.weight(300.0).coords());
    }
}
