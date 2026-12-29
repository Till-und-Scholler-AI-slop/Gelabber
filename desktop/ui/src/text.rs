//! Text as Chromium sets it: the type scale of index.css, Inter with
//! `wght` and `opsz` (font-optical-sizing: auto) as variation coordinates,
//! CSS line boxes with half-leading and letter-spacing in em. A terminal
//! theme swaps Inter for the system monospace font (fonts.rs).
//!
//! Boxes are CSS boxes: [`Block::paint`] takes the top-left corner of the
//! first line box and puts the baseline where Blink does, so text lands on
//! the same pixel rows as in the browser.

use std::sync::Arc;

use egui::epaint::text::VariationCoords;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2,
};

use crate::fonts;

/// One CSS `font` shorthand plus letter-spacing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// `font-size` in px.
    pub size: f32,
    /// `font-weight`, 100–900.
    pub weight: f32,
    /// `line-height` as a multiple of the size.
    pub line_height: f32,
    /// `letter-spacing` in em.
    pub tracking: f32,
    pub italic: bool,
}

// The scale: 11, 12, 13, 14, 16 and 22 in the weights 400, 500 and 600.
// Nothing outside this file makes a size of its own (`the_scale_is_all`).

/// The word "LIVE". Nothing else is set in capitals.
pub const CAPS: TextStyle = TextStyle::new(11.0, 600.0, 1.3).tracking(0.06);
/// A time, a count, a mark.
pub const TIME: TextStyle = TextStyle::new(11.0, 400.0, 1.3);
/// What stands under or beside something: a hint, a file size.
pub const META: TextStyle = TextStyle::new(12.0, 400.0, 1.4);
/// The heading of a group in a list: "Textkanäle", "Online 3".
pub const GROUP: TextStyle = TextStyle::new(12.0, 500.0, 1.3);
/// Controls, rows and labels.
pub const UI: TextStyle = TextStyle::new(13.0, 500.0, 1.35);
/// What people write and read.
pub const BODY: TextStyle = TextStyle::new(14.0, 400.0, 1.5);
/// The title of a dialog, a card, a section.
pub const TITLE_SM: TextStyle = TextStyle::new(16.0, 600.0, 1.3);
/// The title of a page.
pub const PAGE: TextStyle = TextStyle::new(22.0, 600.0, 1.25).tracking(-0.01);

/// The initials or the emoji in a picture, as large as the picture asks for.
pub const fn glyph(size: f32) -> TextStyle {
    TextStyle::new(size, 600.0, 1.0)
}

impl TextStyle {
    pub const fn new(size: f32, weight: f32, line_height: f32) -> Self {
        Self {
            size,
            weight,
            line_height,
            tracking: 0.0,
            italic: false,
        }
    }

    pub const fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub const fn weight(mut self, weight: f32) -> Self {
        self.weight = weight;
        self
    }

    pub const fn line_height(mut self, line_height: f32) -> Self {
        self.line_height = line_height;
        self
    }

    /// `letter-spacing` in em.
    pub const fn tracking(mut self, em: f32) -> Self {
        self.tracking = em;
        self
    }

    pub const fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// The line box height in px.
    pub fn line_px(&self) -> f32 {
        self.size * self.line_height
    }

    /// Letter-spacing in px.
    pub fn tracking_px(&self) -> f32 {
        self.tracking * self.size
    }

    /// Bold from 600 on, the weights files without a weight axis have
    /// (CSS font matching picks 700 over 400 there).
    pub fn font_id(&self) -> FontId {
        let bold = self.weight >= 600.0;
        let family = if self.italic {
            fonts::italic_family()
        } else if bold {
            fonts::bold_family()
        } else {
            FontFamily::Proportional
        };
        FontId::new(self.size, family)
    }

    /// Variation coordinates as Chromium sets them: the weight, and the
    /// optical size following the font size within Inter's 14–32 range.
    pub fn coords(&self) -> VariationCoords {
        VariationCoords::new([
            (b"wght", self.weight),
            (b"opsz", self.size.clamp(14.0, 32.0)),
        ])
    }

    pub fn format(&self, color: Color32) -> TextFormat {
        TextFormat {
            font_id: self.font_id(),
            extra_letter_spacing: self.tracking_px(),
            line_height: Some(self.line_px()),
            color,
            coords: self.coords(),
            valign: Align::Center,
            ..Default::default()
        }
    }

    /// Distance from the top of a line box to the baseline, as Blink
    /// computes it: rounded ascent and descent, the half-leading floored.
    pub fn baseline(&self) -> f32 {
        let m = fonts::ui_metrics();
        let ascent = (m.ascent * self.size).round();
        let descent = (m.descent * self.size).round();
        let half_leading = ((self.line_px() - ascent - descent) / 2.0).floor();
        ascent + half_leading
    }
}

/// A one-style job; `wrap` is the available width, `None` for one line.
pub fn job(text: &str, style: TextStyle, color: Color32, wrap: Option<f32>) -> LayoutJob {
    let mut job = LayoutJob::single_section(text.to_owned(), style.format(color));
    job.wrap.max_width = wrap.unwrap_or(f32::INFINITY);
    job
}

/// Several runs in one paragraph (a sentence with a link, a bold name).
#[derive(Clone, Debug)]
pub struct Rich {
    job: LayoutJob,
    /// The paragraph's own style: it sets the line box.
    base: TextStyle,
}

impl Rich {
    pub fn new(base: TextStyle) -> Self {
        Self {
            job: LayoutJob::default(),
            base,
        }
    }

    /// A run in `style`; the line height stays the paragraph's.
    pub fn push(mut self, text: &str, style: TextStyle, color: Color32) -> Self {
        let mut format = style.format(color);
        format.line_height = Some(self.base.line_px());
        self.job.append(text, 0.0, format);
        self
    }

    /// A run on a background of its own.
    pub fn push_filled(
        mut self,
        text: &str,
        style: TextStyle,
        color: Color32,
        fill: Color32,
    ) -> Self {
        let mut format = style.format(color);
        format.line_height = Some(self.base.line_px());
        format.background = fill;
        self.job.append(text, 0.0, format);
        self
    }

    pub fn wrap(mut self, width: f32) -> Self {
        self.job.wrap.max_width = width;
        self
    }

    pub fn into_job(self) -> LayoutJob {
        self.job
    }

    pub fn layout(self, ui: &Ui) -> Block {
        let base = self.base;
        Block::new(ui, self.job, base)
    }
}

/// Laid-out text with its CSS line box style.
#[derive(Clone)]
pub struct Block {
    pub galley: Arc<Galley>,
    pub style: TextStyle,
    job: LayoutJob,
    /// Character ranges that are drawn covered (hidden spoilers): a
    /// selection neither copies nor announces them.
    hidden: Vec<(usize, usize)>,
    /// Characters that keep the room of a picture, and what each reads as.
    pictures: Vec<(usize, String)>,
    /// Drawn in a gradient from the first colour to the second
    /// ([`Self::gradient`]).
    gradient: Option<(Color32, Color32)>,
}

impl Block {
    pub fn new(ui: &Ui, job: LayoutJob, style: TextStyle) -> Self {
        let galley = ui.fonts_mut(|f| f.layout_job(job.clone()));
        Self {
            galley,
            style,
            job,
            hidden: Vec::new(),
            pictures: Vec::new(),
            gradient: None,
        }
    }

    /// Paints each glyph in a colour from `from` to `to` by its horizontal
    /// centre across the text, left edge to right edge (a role's gradient
    /// on a name, GEL-82). Emoji keep their own colours.
    pub fn gradient(mut self, from: Color32, to: Color32) -> Self {
        self.gradient = Some((from, to));
        self
    }

    /// The character at `index` keeps the room of a picture that reads as
    /// `text`: to screen readers and in what a selection copies.
    pub fn picture(&mut self, index: usize, text: String) {
        self.pictures.push((index, text));
    }

    /// The character at `index` as it reads; `c` in most places.
    fn read(&self, index: usize, c: char) -> std::borrow::Cow<'_, str> {
        if self.is_hidden(index) {
            return "".into();
        }
        match self.pictures.iter().find(|(at, _)| *at == index) {
            Some((_, text)) => text.into(),
            None => c.to_string().into(),
        }
    }

    /// Keeps the characters `chars` (start, end) out of what a selection
    /// copies and what screen readers read, like `aria-hidden` text.
    pub fn hide(&mut self, chars: (usize, usize)) {
        if chars.0 < chars.1 {
            self.hidden.push(chars);
        }
    }

    fn is_hidden(&self, index: usize) -> bool {
        self.hidden.iter().any(|(a, b)| (*a..*b).contains(&index))
    }

    /// The characters `from..to` of the text, without the hidden ones.
    pub fn visible_chars(&self, from: usize, to: usize) -> String {
        self.galley
            .text()
            .chars()
            .enumerate()
            .skip(from)
            .take(to.saturating_sub(from))
            .map(|(i, c)| self.read(i, c))
            .collect()
    }

    /// The text as it reads: without its hidden characters.
    pub fn visible_text(&self) -> std::borrow::Cow<'_, str> {
        let text = self.galley.text();
        if self.hidden.is_empty() && self.pictures.is_empty() {
            return text.into();
        }
        text.chars()
            .enumerate()
            .map(|(i, c)| self.read(i, c))
            .collect::<String>()
            .into()
    }

    pub fn single(ui: &Ui, text: &str, style: TextStyle, color: Color32) -> Self {
        Self::new(ui, job(text, style, color, None), style)
    }

    pub fn wrapped(ui: &Ui, text: &str, style: TextStyle, color: Color32, width: f32) -> Self {
        Self::new(ui, job(text, style, color, Some(width)), style)
    }

    pub fn rows(&self) -> usize {
        self.galley.rows.len().max(1)
    }

    /// The CSS content width: glyph advances plus letter-spacing after every
    /// character, as Blink counts it.
    pub fn width(&self) -> f32 {
        let width = self
            .galley
            .rows
            .iter()
            .map(|r| r.size.x)
            .fold(0.0, f32::max);
        if self.galley.is_empty() {
            0.0
        } else {
            width + self.style.tracking_px()
        }
    }

    /// The CSS height: one line box per row.
    pub fn height(&self) -> f32 {
        self.rows() as f32 * self.style.line_px()
    }

    pub fn size(&self) -> Vec2 {
        Vec2::new(self.width(), self.height())
    }

    /// Paints with the first line box's top-left corner at `top_left`.
    pub fn paint(&self, painter: &Painter, top_left: Pos2) {
        self.paint_tinted(painter, top_left, None);
    }

    /// Paints in one colour, ignoring the runs' own colours.
    pub fn paint_tinted(&self, painter: &Painter, top_left: Pos2, color: Option<Color32>) {
        let (pos, galley) = self.placed(painter.ctx(), top_left);
        match color {
            Some(color) => painter.galley_with_override_text_color(pos, galley, color),
            None => painter.galley(pos, galley, Color32::PLACEHOLDER),
        }
    }

    /// Senses the block's box at `top_left` for selecting its text, like
    /// selectable text in the browser: press, drag and click, never the
    /// keyboard focus. Sense it before the links and buttons over the
    /// text, so they stay on top; paint with [`Self::paint_selectable`].
    pub fn select(&self, ui: &Ui, id: egui::Id, top_left: Pos2) -> egui::Response {
        self.select_beside(ui, id, top_left, 0.0)
    }

    /// [`Self::select`] of text whose first line leaves `indent` free at its
    /// start, for controls that stand there.
    pub fn select_beside(
        &self,
        ui: &Ui,
        id: egui::Id,
        top_left: Pos2,
        indent: f32,
    ) -> egui::Response {
        let rect = Rect::from_min_size(top_left, self.size());
        let sense = Sense::click_and_drag() - Sense::FOCUSABLE;
        let response = if indent > 0.0 {
            let below = top_left.y + self.style.line_px();
            let (mut first, rest) = rect.split_top_bottom_at_y(below);
            first.min.x = (first.min.x + indent).min(first.max.x);
            let first = ui.interact(first, id, sense);
            if self.rows() > 1 {
                first | ui.interact(rest, id.with("rest"), sense)
            } else {
                first
            }
        } else {
            ui.interact(rect, id, sense)
        };
        let text = self.visible_text();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
        response
    }

    /// Paints like [`Self::paint`] with the selection from `response`
    /// ([`Self::select`]): a drag selects on into the next selectable
    /// block, a double click a word, Ctrl+C copies.
    pub fn paint_selectable(&self, ui: &Ui, response: &egui::Response, top_left: Pos2) {
        let (pos, galley) = self.placed(ui.ctx(), top_left);
        let galley = self.masked(ui.ctx(), galley);
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            response,
            pos,
            galley.clone(),
            Color32::PLACEHOLDER,
            Stroke::NONE,
        );
        crate::selection::note(ui, &galley);
    }

    /// `galley` as a selection sees it: each hidden character is
    /// [`crate::selection::HIDDEN`] in its text, each picture's one that is
    /// copied as what it reads as, and both a space to screen readers, one
    /// for one, so cursors and glyphs keep their places.
    fn masked(&self, ctx: &egui::Context, galley: Arc<Galley>) -> Arc<Galley> {
        if self.hidden.is_empty() && self.pictures.is_empty() {
            return galley;
        }
        let picture = |i: usize| self.pictures.iter().find(|(at, _)| *at == i);
        let blank = |i: usize| self.is_hidden(i) || picture(i).is_some();
        let mut masked = (*galley).clone();
        let mut job = (*masked.job).clone();
        job.text = job
            .text
            .chars()
            .enumerate()
            .map(|(i, c)| {
                if self.is_hidden(i) {
                    crate::selection::HIDDEN
                } else if let Some((_, text)) = picture(i) {
                    crate::selection::stand_in(ctx, text)
                } else {
                    c
                }
            })
            .collect();
        masked.job = Arc::new(job);
        // A row's glyphs are its characters; its newline follows them.
        let mut start = 0;
        for placed in &mut masked.rows {
            let count = placed.char_count_including_newline().0;
            if (start..start + placed.row.glyphs.len()).any(blank) {
                let row = Arc::make_mut(&mut placed.row);
                for (n, glyph) in row.glyphs.iter_mut().enumerate() {
                    if blank(start + n) {
                        glyph.chr = ' ';
                    }
                }
            }
            start += count;
        }
        Arc::new(masked)
    }

    /// The galley and where it goes for `top_left`: on Blink's pixel rows.
    fn placed(&self, ctx: &egui::Context, top_left: Pos2) -> (Pos2, Arc<Galley>) {
        let ppp = ctx.pixels_per_point();
        // A fractional x goes into the layout as leading space, so glyphs
        // keep their sub-pixel positions instead of being resampled.
        let x_px = top_left.x * ppp;
        let frac = (x_px - x_px.floor()) / ppp;
        let galley = if frac.abs() > 0.01 && !self.job.sections.is_empty() {
            let mut job = self.job.clone();
            job.sections[0].leading_space += frac;
            ctx.fonts_mut(|f| f.layout_job(job))
        } else {
            self.galley.clone()
        };
        // From the first row with a glyph: a text may start with empty lines,
        // and each row is one line box high.
        let top = galley.rows.first().map_or(0.0, |r| r.pos.y);
        let first_baseline = galley
            .rows
            .iter()
            .find_map(|r| r.glyphs.first())
            .map_or(0.0, |g| top + g.pos.y);
        let baseline = ((top_left.y + self.style.baseline()) * ppp).round() / ppp;
        let galley = match self.gradient {
            Some((from, to)) => in_gradient(&galley, from, to),
            None => galley,
        };
        (
            Pos2::new(x_px.floor() / ppp, baseline - first_baseline),
            galley,
        )
    }

    /// The rect of section `index` in the first row it appears in, relative
    /// to `top_left` as given to [`Self::paint`].
    pub fn section_rect(&self, top_left: Pos2, index: usize) -> Option<Rect> {
        self.section_rects(top_left, index).into_iter().next()
    }

    /// The rects of section `index`, one for each row it runs over, without
    /// the spaces a row breaks at (for links inside text).
    pub fn section_rects(&self, top_left: Pos2, index: usize) -> Vec<Rect> {
        let Some(section) = self.job.sections.get(index) else {
            return Vec::new();
        };
        let text = &self.job.text;
        let at = |byte: usize| text.get(..byte).map_or(0, |t| t.chars().count());
        let range = at(section.byte_range.start.0)..at(section.byte_range.end.0);
        let line = self.style.line_px();
        let mut rects = Vec::new();
        let mut first = 0;
        for (n, placed) in self.galley.rows.iter().enumerate() {
            let glyphs = &placed.row.glyphs;
            let inside = glyphs
                .iter()
                .enumerate()
                .filter(|(i, g)| range.contains(&(first + i)) && !g.chr.is_whitespace())
                .map(|(_, g)| g);
            let (left, right) = inside.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), g| {
                (l.min(g.pos.x), r.max(g.max_x()))
            });
            if left < right {
                let x = top_left.x + placed.pos.x;
                let top = top_left.y + n as f32 * line;
                rects.push(Rect::from_min_max(
                    Pos2::new(x + left, top),
                    Pos2::new(x + right, top + line),
                ));
            }
            first += glyphs.len() + usize::from(placed.ends_with_newline);
        }
        rects
    }
}

/// `galley` with each glyph coloured from `from` to `to` by where its
/// centre lies between the left edge of the first glyph and the right edge
/// of the last; shaping and positions stay as laid out.
fn in_gradient(galley: &Galley, from: Color32, to: Color32) -> Arc<Galley> {
    let spans = galley.rows.iter().flat_map(|placed| {
        let x = placed.pos.x;
        placed
            .row
            .glyphs
            .iter()
            .map(move |g| (x + g.pos.x, x + g.max_x()))
    });
    let (left, right) = spans.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, r), (a, b)| {
        (l.min(a), r.max(b))
    });
    let width = (right - left).max(1.0);
    let mut out = galley.clone();
    for placed in &mut out.rows {
        let x = placed.pos.x;
        let row = Arc::make_mut(&mut placed.row);
        for glyph in &row.glyphs {
            if glyph.uv_rect.is_nothing() || glyph.is_color {
                continue;
            }
            let centre = x + glyph.pos.x + glyph.advance_width / 2.0;
            let color = from.lerp_to_gamma(to, ((centre - left) / width).clamp(0.0, 1.0));
            let first = glyph.first_vertex as usize;
            for vertex in row.visuals.mesh.vertices.iter_mut().skip(first).take(4) {
                vertex.color = color;
            }
        }
    }
    Arc::new(out)
}

/// One line, cut with `…` at `max_width` (`text-overflow: ellipsis`).
pub fn line(ui: &Ui, text: &str, style: TextStyle, color: Color32, max_width: f32) -> Block {
    let mut job = job(text, style, color, None);
    job.wrap = TextWrapping {
        max_width: max_width.max(1.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    Block::new(ui, job, style)
}

/// Allocates a CSS text box in `ui` and paints `text` in it.
pub fn label(ui: &mut Ui, text: &str, style: TextStyle, color: Color32) -> egui::Response {
    let block = Block::wrapped(ui, text, style, color, ui.available_width());
    show(ui, &block)
}

/// Allocates `block` at the cursor (full available width) and paints it.
pub fn show(ui: &mut Ui, block: &Block) -> egui::Response {
    let size = Vec2::new(ui.available_width().max(block.width()), block.height());
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        block.paint(ui.painter(), rect.min);
    }
    response
}

/// A child of `ui` that paints and senses only inside `clip` (a code
/// block's box), for selectable text that overflows it: only what
/// shows can be pressed on.
pub fn clipped(ui: &mut Ui, clip: Rect) -> Ui {
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(clip));
    inner.set_clip_rect(clip.intersect(ui.clip_rect()));
    inner
}

/// Senses and paints `block` at `top_left` as selectable text, clipped to
/// `clip` (see [`clipped`]).
pub fn selectable_in(
    ui: &mut Ui,
    block: &Block,
    id: egui::Id,
    top_left: Pos2,
    clip: Rect,
) -> egui::Response {
    let inner = clipped(ui, clip);
    let response = block.select(&inner, id, top_left);
    block.paint_selectable(&inner, &response, top_left);
    response
}

/// Adds `one` to the union of selectable text responses in `all`.
pub fn join(all: &mut Option<egui::Response>, one: egui::Response) {
    *all = Some(match all.take() {
        Some(all) => all | one,
        None => one,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GEL-82: a gradient runs from the first glyph's left edge to the last
    /// one's right edge, each glyph in the colour at its centre.
    #[test]
    fn a_gradient_colours_each_glyph_by_its_centre() {
        let (from, to) = (Color32::from_rgb(0, 0, 255), Color32::from_rgb(255, 0, 0));
        egui::__run_test_ui(|ui| {
            let block = Block::single(ui, "Lena Weiß", UI, Color32::WHITE).gradient(from, to);
            let (_, galley) = block.placed(ui.ctx(), Pos2::ZERO);
            let row = &galley.rows[0].row;
            let reds: Vec<u8> = row
                .glyphs
                .iter()
                .filter(|g| !g.uv_rect.is_nothing())
                .map(|g| {
                    let corners = &row.visuals.mesh.vertices[g.first_vertex as usize..][..4];
                    assert!(corners.iter().all(|v| v.color == corners[0].color));
                    assert_eq!(corners[0].color.g(), 0);
                    corners[0].color.r()
                })
                .collect();
            assert!(reds.len() >= 8, "{reds:?}");
            assert!(reds.windows(2).all(|w| w[0] < w[1]), "{reds:?}");
            assert!(reds[0] < 32 && reds[reds.len() - 1] > 223, "{reds:?}");
            // Without one every glyph keeps the text's colour.
            let plain = Block::single(ui, "Lena", UI, Color32::WHITE);
            let (_, galley) = plain.placed(ui.ctx(), Pos2::ZERO);
            let mesh = &galley.rows[0].row.visuals.mesh;
            assert!(mesh.vertices.iter().all(|v| v.color == Color32::WHITE));
        });
    }

    #[test]
    fn baselines_match_blink() {
        // Measured in Chromium on the login page (text rect top + ascent).
        assert_eq!(BODY.baseline(), 16.0);
        assert_eq!(UI.baseline(), 13.0);
        assert_eq!(PAGE.baseline(), 21.0);
        assert_eq!(META.size(13.0).baseline(), 14.0);
    }

    /// Files that still set sizes, radii or capitals of their own. Whoever
    /// moves one of them to the scale takes it off; nothing is added.
    const NOT_YET: &[&str] = &[
        "platform/update.rs",
        "screens/chat/attachments.rs",
        "screens/chat/composer.rs",
        "screens/chat/content.rs",
        "screens/chat/context.rs",
        "screens/chat/delete_question.rs",
        "screens/chat/details.rs",
        "screens/chat/emoji.rs",
        "screens/chat/forum/card.rs",
        "screens/chat/forum/grid.rs",
        "screens/chat/forum/mod.rs",
        "screens/chat/header.rs",
        "screens/chat/mod.rs",
        "screens/chat/overlays.rs",
        "screens/chat/pane.rs",
        "screens/chat/pins.rs",
        "screens/chat/poll.rs",
        "screens/chat/reactions.rs",
        "screens/chat/row.rs",
        "screens/chat/search.rs",
        "screens/chat/suggest.rs",
        "screens/chat/text_file.rs",
        "screens/chat/topic.rs",
        "screens/settings/appearance.rs",
        "screens/settings/badges.rs",
        "screens/settings/card.rs",
        "screens/settings/card_style.rs",
        "screens/settings/controls.rs",
        "screens/settings/mod.rs",
        "screens/settings/themes.rs",
        "screens/shell/channel_sidebar.rs",
        "screens/shell/events.rs",
        "screens/shell/members.rs",
        "screens/shell/overlays/inbox.rs",
        "screens/shell/overlays/message_toasts.rs",
        "screens/shell/overlays/profile.rs",
        "screens/shell/overlays/shortcut_sheet.rs",
        "screens/shell/overview.rs",
        "screens/shell/rail.rs",
        "screens/shell/user_panel.rs",
        "screens/voice/call_bar.rs",
        "screens/voice/chat.rs",
        "screens/voice/chips.rs",
        "screens/voice/diagnostics.rs",
        "screens/voice/floating.rs",
        "screens/voice/hint.rs",
        "screens/voice/page.rs",
        "screens/voice/tile.rs",
        "screens/voice/volume.rs",
        "screens/voice/watchers.rs",
        "screens/whiteboard/mod.rs",
    ];

    /// Sizes and weights come from the scale above, radii from the theme,
    /// and only "LIVE" is set in capitals.
    #[test]
    fn the_scale_is_all() {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("a folder of the sources") {
                let path = entry.expect("an entry").path();
                if path.is_dir() {
                    files(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut all = Vec::new();
        files(&root, &mut all);
        assert!(all.len() > 100, "the sources");
        let mut wrong = Vec::new();
        for path in all {
            let name = path.strip_prefix(&root).expect("under it");
            let name = name.to_string_lossy().replace('\\', "/");
            if name == "text.rs" || name.contains("test") || NOT_YET.contains(&&*name) {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("a source file");
            // Up to the module of the tests at its end.
            let lines: Vec<&str> = source.lines().collect();
            let tests = lines
                .windows(2)
                .position(|two| two[0] == "#[cfg(test)]" && two[1].ends_with('{'));
            let code = &lines[..tests.unwrap_or(lines.len())];
            for (i, line) in code.iter().enumerate() {
                // A bar's round ends are half its height, not a radius.
                let fixed = line.split("corner(").nth(1).is_some_and(|rest| {
                    let number: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_digit() || *c == '.')
                        .collect();
                    number.parse::<f32>().is_ok_and(|radius| radius > 2.0)
                });
                let near = &code[i.saturating_sub(4)..code.len().min(i + 5)];
                let live = near.iter().any(|l| l.contains("\"LIVE\""));
                let capitals = line.contains("CAPS") && !live;
                if line.contains("TextStyle::new(") || fixed || capitals {
                    wrong.push(format!("{name}:{}: {}", i + 1, line.trim()));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "use text::BODY and its like, theme.radius and normal case:\n{}",
            wrong.join("\n")
        );
    }
}
