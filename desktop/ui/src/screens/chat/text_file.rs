//! A text file in a message (GEL-128, components/Attachments.tsx): a card
//! with its first lines, coloured by its extension, and the whole file in a
//! large dialog, a Markdown file there also as it reads. Where the lines
//! are cut is held to web/src/messages/textPreview.cases.json.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::{Galley, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_client::Attachment;
use gelabber_i18n::chat as texts;
use parking_lot::Mutex;
use uuid::Uuid;

use super::attachments::{
    FILE_H, FILE_STYLE, MediaAction, SIZE_STYLE, STATE_STYLE, attachment_url, download,
    download_started, download_url, format_size, paint_file_line, start_download, status,
};
use super::code_tokens::code_tokens;
use super::content::{self, ContentAction, Laid, Mentions};
use super::files::extension;
use super::{actions, clipboard, pane};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::images::{Images, TextState};
use crate::screens::settings::controls::chips;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, corner};
use crate::widgets::{Button, Modal, ModalWidth, Switch, focus_ring, keyboard_focus};

/// `TEXT_PREVIEW_MAX`: larger text files are plain downloads.
const TEXT_PREVIEW_MAX: i64 = 100 * 1024;
/// The lines a card shows, and those it shows expanded.
const LINES: usize = 8;
const LINES_EXPANDED: usize = 100;
/// The characters a card shows of one line: a minified file is a single one.
const LINE_CHARS: usize = 500;
const PRE_STYLE: TextStyle = TextStyle::new(12.5, 400.0, 18.0 / 12.5);
/// The card's text: padding 10 12.
const PAD: Vec2 = vec2(12.0, 10.0);
/// A row of words under it and the gap between two.
pub(super) const WORDS_H: f32 = 18.0;
const WORDS_GAP: f32 = 14.0;

/// Whether `att` gets a card, not the plain row of a file.
pub(super) fn previews(att: &Attachment) -> bool {
    let is_text = att.content_type.starts_with("text/") || att.content_type == "application/json";
    is_text && att.size <= TEXT_PREVIEW_MAX && !att.id.is_nil()
}

/// `text` with every line break as "\n", without the one at its end.
fn plain_breaks(text: &str) -> Cow<'_, str> {
    let mut text: Cow<'_, str> = if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        text.into()
    };
    if text.ends_with('\n') {
        match &mut text {
            Cow::Borrowed(text) => *text = &text[..text.len() - 1],
            Cow::Owned(text) => {
                text.pop();
            }
        }
    }
    text
}

/// The first `lines` lines of `text`, long ones cut, and how many follow.
fn preview_text(text: &str, lines: usize) -> (String, usize) {
    let text = plain_breaks(text);
    let mut all = text.split('\n');
    let shown: Vec<Cow<'_, str>> = all
        .by_ref()
        .take(lines)
        .map(|line| match line.char_indices().nth(LINE_CHARS) {
            Some((end, _)) => format!("{}…", &line[..end]).into(), // i18n-ok
            None => line.into(),
        })
        .collect();
    (shown.join("\n"), all.count())
}

/// The language a file of this name is coloured in; one the colours do not
/// know stays plain.
fn language(filename: &str) -> String {
    extension(filename)
        .trim_start_matches('.')
        .to_ascii_lowercase()
}

/// What the cards remember between frames.
#[derive(Default)]
struct Cards {
    expanded: HashSet<Uuid>,
    /// How far each card's lines are scrolled to the side.
    scroll: HashMap<Uuid, f32>,
}

fn cards(ctx: &egui::Context) -> Arc<Mutex<Cards>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Arc<Mutex<Cards>>>(egui::Id::unique("gelabber-text-cards"))
            .clone()
    })
}

/// Shows up to [`LINES_EXPANDED`] lines of the file `id`, or its first ones.
pub fn expand(ctx: &egui::Context, id: Uuid, on: bool) {
    let cards = cards(ctx);
    let mut cards = cards.lock();
    if on {
        cards.expanded.insert(id);
    } else {
        cards.expanded.remove(&id);
    }
}

/// What the height of `att`'s card depends on besides its message.
pub(super) fn look(ctx: &egui::Context, images: &Images, att: &Attachment) -> (u8, bool) {
    if !previews(att) {
        return (0, false);
    }
    let state = match images.peek_text(&attachment_url(att.id)) {
        None | Some(TextState::Loading) => 1,
        Some(TextState::Ready(_)) => 2,
        Some(TextState::Failed) => 3,
    };
    (state, cards(ctx).lock().expanded.contains(&att.id))
}

/// `text` in the file's font.
fn mono(ui: &Ui, text: &str, color: egui::Color32) -> Block {
    let job = egui::text::LayoutJob::single_section(text.to_owned(), format(color));
    Block::new(ui, job, PRE_STYLE)
}

fn format(color: egui::Color32) -> egui::TextFormat {
    let mut format = PRE_STYLE.format(color);
    format.font_id = egui::FontId::new(PRE_STYLE.size, crate::fonts::mono_family());
    format
}

/// How far apart the lines are: egui sets them on whole pixels.
fn line_height(ui: &Ui) -> f32 {
    let ppp = ui.ctx().pixels_per_point();
    (PRE_STYLE.line_px() * ppp).round() / ppp
}

/// How high a card is while its file loads.
pub(super) fn loading_height(ui: &Ui) -> f32 {
    FILE_H + 1.0 + 2.0 * PAD.y + LINES as f32 * line_height(ui) + WORDS_H + 8.0
}

#[derive(Clone, Copy)]
enum Act {
    Expand(bool),
    Open,
    Download,
}

/// A word under the lines, from the first one's top left corner on.
pub(super) struct Word<A> {
    pub(super) at: Vec2,
    pub(super) block: Block,
    /// `None` for "12 weitere Zeilen".
    pub(super) act: Option<A>,
}

enum Body {
    Failed(Block),
    /// The first lines or, while they load, the words that say so; then the
    /// size of their place and what stands under it.
    Lines {
        lines: Option<Block>,
        size: Vec2,
        words: Vec<Word<Act>>,
    },
}

/// A laid-out card.
pub(super) struct TextCard {
    att: Attachment,
    name: Block,
    size: Block,
    body: Body,
    card: Vec2,
}

impl TextCard {
    /// Lays out the card with what is known of the file: the list lays out
    /// every row for its height, so the text is only fetched by
    /// [`Self::paint`], for a card in view.
    pub(super) fn layout(ui: &Ui, images: &Images, att: &Attachment, width: f32) -> Self {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let width = width.min(560.0);
        let inner = width - 2.0 - 2.0 * PAD.x;
        let size = Block::single(ui, &format_size(att.size), SIZE_STYLE, c.muted);
        let around = 11.0 + 15.0 + 8.0 + 8.0 + size.width() + 12.0;
        let mut name = text::job(&att.filename, FILE_STYLE, c.text, Some(width - around));
        name.wrap.max_rows = 1;
        name.wrap.break_anywhere = true;
        let name = Block::new(ui, name, FILE_STYLE);
        let download = (download_word(ui, att.id).to_owned(), Some(Act::Download));
        let (lines, size_of_lines, labels) = match images.peek_text(&attachment_url(att.id)) {
            Some(TextState::Failed) => {
                let failed = texts::attachment_preview_failed();
                let block = Block::wrapped(ui, failed, STATE_STYLE, c.muted, inner);
                let height = FILE_H + 6.0 + block.height() + 8.0;
                return Self {
                    att: att.clone(),
                    name,
                    size,
                    body: Body::Failed(block),
                    card: vec2(width, height),
                };
            }
            // The room of the first lines, so that most files move nothing
            // when they arrive.
            None | Some(TextState::Loading) => {
                let room = vec2(inner, LINES as f32 * line_height(ui));
                (None, room, vec![download])
            }
            Some(TextState::Ready(text)) => {
                let expanded = cards(ui.ctx()).lock().expanded.contains(&att.id);
                let count = if expanded { LINES_EXPANDED } else { LINES };
                let (shown, more) = preview_text(&text, count);
                let tokens = content::highlighted(ui, Some(&language(&att.filename)), &shown);
                let job = content::code_job(&theme, &tokens, &format(c.text));
                let lines = Block::new(ui, job, PRE_STYLE);
                let size = vec2(lines.width(), lines.rows() as f32 * line_height(ui));
                let mut labels = Vec::new();
                if expanded {
                    let label = texts::attachment_collapse().to_owned();
                    labels.push((label, Some(Act::Expand(false))));
                } else if more > 0 {
                    let label = texts::attachment_expand().to_owned();
                    labels.push((label, Some(Act::Expand(true))));
                }
                labels.push((texts::attachment_open().to_owned(), Some(Act::Open)));
                labels.push(download);
                if more > 0 {
                    labels.push((texts::attachment_more_lines(more as u64), None));
                }
                (Some(lines), size, labels)
            }
        };
        let (words, words_h) = words(ui, labels, inner);
        let height = FILE_H + 1.0 + 2.0 * PAD.y + size_of_lines.y + words_h + 8.0;
        Self {
            att: att.clone(),
            name,
            size,
            body: Body::Lines {
                lines,
                size: size_of_lines,
                words,
            },
            card: vec2(width, height),
        }
    }

    pub(super) fn size(&self) -> Vec2 {
        self.card
    }

    pub(super) fn att(&self) -> &Attachment {
        &self.att
    }

    /// Paints the card; its lines are selectable, added to `text`.
    pub(super) fn paint(
        &self,
        ui: &mut Ui,
        images: &Images,
        at: Pos2,
        id: egui::Id,
        text: &mut Option<egui::Response>,
    ) -> Option<MediaAction> {
        let c = Theme::of(ui.ctx()).c;
        let rect = Rect::from_min_size(at, self.card);
        if ui.is_rect_visible(rect) {
            images.text(ui.ctx(), &attachment_url(self.att.id));
        }
        ui.painter().rect(
            rect,
            corner(7.0),
            c.panel,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
        let head = Rect::from_min_size(at, vec2(self.card.x, FILE_H));
        paint_file_line(ui, head, Icon::Paperclip, &self.name, &self.size, None);
        let said = format!("{} {}", self.att.filename, format_size(self.att.size));
        status(ui, head, &said);
        let left = at.x + 1.0 + PAD.x;
        let (lines, size, words) = match &self.body {
            Body::Failed(block) => {
                let p = pos2(left, head.bottom() + 6.0);
                block.paint(ui.painter(), p);
                let place = Rect::from_min_size(p, block.size());
                status(ui, place, texts::attachment_preview_failed());
                // "Vorschau nicht verfügbar. " and the link on its line.
                let space = Block::single(ui, " ", STATE_STYLE, c.muted).width();
                let link = download_word(ui, self.att.id);
                let link = Block::single(ui, link, STATE_STYLE, c.muted);
                let p = pos2(place.right() + space, p.y);
                return self.control(ui, p, &link, Act::Download, id);
            }
            Body::Lines { lines, size, words } => (lines, size, words),
        };
        let pre = Rect::from_min_size(
            pos2(at.x + 1.0, head.bottom() + 1.0),
            vec2(self.card.x - 2.0, 2.0 * PAD.y + size.y),
        );
        let rule = Rect::from_min_max(pos2(pre.left(), head.bottom()), pre.right_top());
        ui.painter().rect_filled(rule, 0.0, c.border);
        let p = pos2(left, pre.top() + PAD.y);
        if let Some(lines) = lines {
            let p = p - vec2(self.scroll(ui, pre, size.x), 0.0);
            let response = text::selectable_in(ui, lines, id.with("preview"), p, pre);
            text::join(text, response);
        } else {
            let loading = texts::attachment_preview_loading();
            let block = Block::single(ui, loading, STATE_STYLE, c.muted);
            block.paint(ui.painter(), p);
            status(ui, Rect::from_min_size(p, block.size()), loading);
        }
        let mut action = None;
        for Word { at, block, act } in words {
            let p = pos2(left, pre.bottom()) + *at;
            if let Some(act) = act {
                action = action.or(self.control(ui, p, block, *act, id));
            } else {
                block.paint(ui.painter(), p);
                status(
                    ui,
                    Rect::from_min_size(p, block.size()),
                    block.galley.text(),
                );
            }
        }
        action
    }

    /// Long lines scroll to the side in `pre`; the wheel stays the list's.
    fn scroll(&self, ui: &Ui, pre: Rect, width: f32) -> f32 {
        let max = (width - (pre.width() - 2.0 * PAD.x)).max(0.0);
        let cards = cards(ui.ctx());
        let mut cards = cards.lock();
        let offset = cards.scroll.entry(self.att.id).or_default();
        if ui.rect_contains_pointer(pre) {
            let delta = ui.input(|i| i.smooth_scroll_delta.x);
            let next = (*offset - delta).clamp(0.0, max);
            if next != *offset {
                *offset = next;
                ui.input_mut(|i| i.smooth_scroll_delta.x = 0.0);
            }
        }
        offset.min(max)
    }

    fn control(
        &self,
        ui: &Ui,
        at: Pos2,
        block: &Block,
        act: Act,
        id: egui::Id,
    ) -> Option<MediaAction> {
        let said = format!("{}: {}", block.galley.text(), self.att.filename);
        match act {
            // One control, whichever of its two names it has.
            Act::Expand(on) => word_button(ui, at, block, id.with("expand"), &said)
                .then_some(MediaAction::ExpandText(self.att.id, on)),
            Act::Open => word_button(ui, at, block, id.with("open"), &said)
                .then(|| MediaAction::OpenText(Box::new(self.att.clone()))),
            Act::Download => download_button(ui, at, block, id.with("download"), &self.att),
        }
    }
}

/// A word under a card that can be pressed, told as `said`; true on a click.
pub(super) fn word_button(ui: &Ui, at: Pos2, block: &Block, id: egui::Id, said: &str) -> bool {
    let response = pressable(ui, at, block, id, egui::Role::Button, said);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// The word that downloads `att`.
pub(super) fn download_button(
    ui: &Ui,
    at: Pos2,
    block: &Block,
    id: egui::Id,
    att: &Attachment,
) -> Option<MediaAction> {
    let response = pressable(ui, at, block, id, egui::Role::Link, block.galley.text());
    if response.hovered() && !download_started(ui.ctx(), att.id) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (response.clicked() && start_download(ui.ctx(), att.id)).then(|| MediaAction::download(att))
}

fn pressable(
    ui: &Ui,
    at: Pos2,
    block: &Block,
    id: egui::Id,
    role: egui::Role,
    said: &str,
) -> egui::Response {
    let rect = Rect::from_min_size(at, block.size());
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, said));
    block.paint(ui.painter(), rect.min);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(ui.painter(), rect, 2.0, &Theme::of(ui.ctx()));
    }
    response
}

pub(super) fn download_word(ui: &Ui, id: Uuid) -> &'static str {
    if download_started(ui.ctx(), id) {
        texts::attachment_download_started()
    } else {
        texts::attachment_download()
    }
}

/// Places `labels` on as many rows as `width` needs, what is no control at
/// the right end, and tells how high that is.
pub(super) fn words<A>(
    ui: &Ui,
    labels: Vec<(String, Option<A>)>,
    width: f32,
) -> (Vec<Word<A>>, f32) {
    let muted = Theme::of(ui.ctx()).c.muted;
    let mut at = Vec2::ZERO;
    let mut words = Vec::new();
    for (label, act) in labels {
        let block = Block::single(ui, &label, STATE_STYLE, muted);
        if at.x > 0.0 && at.x + block.width() > width {
            at = vec2(0.0, at.y + WORDS_H);
        }
        if act.is_none() {
            at.x = width - block.width();
        }
        let next = vec2(at.x + block.width() + WORDS_GAP, at.y);
        words.push(Word { at, block, act });
        at = next;
    }
    (words, at.y + WORDS_H)
}

/// A text file opened large, until it closes.
pub struct TextView {
    att: Attachment,
    wrap: bool,
    /// A Markdown file as it reads, not its source.
    rendered: bool,
    revealed: HashSet<usize>,
    /// The code block copied last, whether that worked, and when.
    copied: Option<(usize, bool, f64)>,
    /// Where a key (PageUp, End …) scrolls to in the next frame.
    jump: Option<f32>,
    kept: Option<Kept>,
}

/// The whole text as laid out. Egui lays out again what did not change in
/// every frame; a long file is too much for that, so this is kept for as
/// long as it stays right.
struct Kept {
    /// Egui's own copy of a digit: another one once the fonts or the pixels
    /// per point changed, which makes every kept galley wrong.
    digit: Arc<Galley>,
    theme: Arc<Theme>,
    width: f32,
    text: Whole,
}

enum Whole {
    /// The text and the row each line starts in.
    Source(Block, Vec<usize>),
    Rendered(Laid),
}

impl TextView {
    pub fn new(att: Attachment) -> Self {
        Self {
            att,
            wrap: true,
            rendered: false,
            revealed: HashSet::new(),
            copied: None,
            jump: None,
            kept: None,
        }
    }

    /// `text` laid out for `width`.
    fn whole(&mut self, ui: &Ui, text: &str, digit: &Block, width: f32) -> &Whole {
        let theme = Theme::of(ui.ctx());
        let right = |kept: &Kept| {
            Arc::ptr_eq(&kept.digit, &digit.galley) && kept.theme == theme && kept.width == width
        };
        let text = match self.kept.take().filter(right) {
            Some(kept) => kept.text,
            None if self.rendered => Whole::Rendered(rendered(ui, text, width, &self.revealed)),
            None => {
                let tokens = code_tokens(Some(&language(&self.att.filename)), &plain_breaks(text));
                let mut job = content::code_job(&theme, &tokens, &format(theme.c.text));
                if self.wrap {
                    job.wrap.max_width = width;
                }
                let block = Block::new(ui, job, PRE_STYLE);
                let after = |(row, placed): (usize, &egui::epaint::text::PlacedRow)| {
                    placed.ends_with_newline.then_some(row + 1)
                };
                let rows = block.galley.rows.iter().enumerate().filter_map(after);
                let starts = std::iter::once(0).chain(rows).collect();
                Whole::Source(block, starts)
            }
        };
        let kept = Kept {
            digit: digit.galley.clone(),
            theme,
            width,
            text,
        };
        &self.kept.insert(kept).text
    }
}

/// `text` as a message's Markdown reads, where nobody can be mentioned.
fn rendered(ui: &Ui, text: &str, width: f32, revealed: &HashSet<usize>) -> Laid {
    let mentions = Mentions {
        names: &HashMap::new(),
        roles: &HashMap::new(),
        channels: &HashMap::new(),
        me: None,
        everyone: false,
        mentions: &[],
        mention_roles: &[],
        replied: None,
        own: None,
        spoilers_shown: false,
    };
    content::layout(ui, &plain_breaks(text), width, &mentions, revealed, None)
}

/// What the open file asks of the page.
enum Asked {
    Close,
    Link(String),
}

/// Draws the text file opened large, if one is.
pub fn show(ctx: &egui::Context, app: &mut AppCtx, open: &mut Option<TextView>) {
    let Some(view) = open else { return };
    match dialog(ctx, app.images, view) {
        None => {}
        Some(Asked::Close) => *open = None,
        Some(Asked::Link(href)) => {
            // A link into the app leaves the page this file was opened on.
            if crate::links::in_app(app.client.http().base(), &href).is_some() {
                *open = None;
            }
            actions::open_message_link(ctx, app, &href);
        }
    }
}

fn dialog(ctx: &egui::Context, images: &Images, view: &mut TextView) -> Option<Asked> {
    let att = view.att.clone();
    let mut pressed = false;
    let output = Modal::new(("text-file", att.id), &att.filename)
        .width(ModalWidth::Page)
        .show(
            ctx,
            |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                tools(ui, view);
                whole(ui, images, view)
            },
            Some(&mut |ui: &mut Ui| {
                pressed |= ui.add(Button::new(download_word(ui, att.id))).clicked();
            }),
        );
    if pressed && start_download(ctx, att.id) {
        let url = download_url(att.id);
        download(ctx, images.client(), &url, &att.filename);
    }
    if output.close_requested {
        return Some(Asked::Close);
    }
    output.inner.map(Asked::Link)
}

/// "Quelltext | Formatiert" for a Markdown file, and "Zeilenumbruch".
fn tools(ui: &mut Ui, view: &mut TextView) {
    let c = Theme::of(ui.ctx()).c;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), control::MD), Sense::hover());
    let markdown = view.att.content_type == "text/markdown";
    if markdown {
        let labels = [texts::attachment_source(), texts::attachment_rendered()];
        let chosen = usize::from(view.rendered);
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(row));
        if let Some(i) = chips(&mut left, "text-file", &labels, chosen, row.height(), None) {
            view.rendered = i == 1;
            view.kept = None;
        }
    }
    if view.rendered {
        return;
    }
    let label = texts::attachment_wrap_lines();
    let block = Block::single(ui, label, text::UI, c.text);
    let size = vec2(38.0 + 8.0 + block.width(), 22.0);
    // At the other end from the chips, where those are.
    let left = if markdown {
        row.right() - size.x
    } else {
        row.left()
    };
    let hit = Rect::from_min_size(pos2(left, row.center().y - size.y / 2.0), size);
    let words = pos2(hit.left() + 46.0, hit.center().y - block.height() / 2.0);
    block.paint(ui.painter(), words);
    // The words press the switch, which is drawn over them.
    let id = egui::Id::unique(("text-file-wrap", view.att.id));
    let pressed = ui.interact(hit, id, Sense::CLICK);
    if pressed.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let on = Rect::from_min_size(hit.min, vec2(38.0, 22.0));
    let switch = ui.put(on, Switch::new(&mut view.wrap));
    if pressed.clicked() {
        view.wrap = !view.wrap;
    }
    if pressed.clicked() || switch.changed() {
        view.kept = None;
    }
    let wrap = view.wrap;
    switch.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, wrap, label));
}

/// The whole file in the height left, scrolling; the link clicked in it.
fn whole(ui: &mut Ui, images: &Images, view: &mut TextView) -> Option<String> {
    let c = Theme::of(ui.ctx()).c;
    let room = ui.available_rect_before_wrap();
    let file = match images.text(ui.ctx(), &attachment_url(view.att.id)) {
        TextState::Ready(file) => file,
        state => {
            let said = if state == TextState::Failed {
                texts::attachment_preview_failed()
            } else {
                texts::attachment_preview_loading()
            };
            text::label(ui, said, STATE_STYLE, c.muted)
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, said));
            return None;
        }
    };
    ui.painter().rect(
        room,
        corner(7.0),
        c.panel,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    let inside = room.shrink(1.0);
    let mut child = text::clipped(ui, inside);
    let mut area = egui::ScrollArea::new([!view.rendered && !view.wrap, true])
        .id_salt(("text-file", view.att.id, view.rendered))
        .auto_shrink(false);
    if let Some(y) = view.jump.take() {
        area = area.vertical_scroll_offset(y);
    }
    let output = area.show(&mut child, |ui| {
        if view.rendered {
            paint_rendered(ui, &file, view)
        } else {
            paint_source(ui, &file, view);
            None
        }
    });
    let viewport = output.inner_rect.height();
    let max = (output.content_size.y - viewport).max(0.0);
    let offset = output.state.clamped_offset().y;
    view.jump = ui.input(|i| pane::key_scroll(i, offset, max, viewport));
    if view.jump.is_some() {
        ui.ctx().request_repaint();
    }
    output.inner
}

/// The source with the number of each line before its first row. The
/// numbers stay at the left and are no part of the text.
fn paint_source(ui: &mut Ui, file: &str, view: &mut TextView) {
    let muted = Theme::of(ui.ctx()).c.muted;
    let digit = mono(ui, "0", muted);
    let count = plain_breaks(file).split('\n').count();
    let numbers = count.to_string().len() as f32 * digit.width();
    let gutter = PAD.x + numbers + PAD.x;
    let width = ui.available_width() - gutter - PAD.x;
    let wrap = view.wrap;
    let id = egui::Id::unique(("text-file-source", view.att.id));
    let Whole::Source(block, starts) = view.whole(ui, file, &digit, width) else {
        return;
    };
    let line = line_height(ui);
    let text_w = if wrap { width } else { block.width() };
    let size = vec2(
        gutter + text_w + PAD.x,
        2.0 * PAD.y + block.rows() as f32 * line,
    );
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let top = rect.top() + PAD.y;
    let clip = ui.clip_rect();
    let mut lines = clip;
    lines.min.x += gutter;
    // On a whole pixel: between two, the text would be laid out again.
    let ppp = ui.ctx().pixels_per_point();
    let left = ((rect.left() + gutter) * ppp).round() / ppp;
    text::selectable_in(ui, block, id, pos2(left, top), lines);
    let first = ((clip.top() - top) / line).floor().max(0.0) as usize;
    let last = ((clip.bottom() - top) / line).max(0.0) as usize;
    let from = starts.partition_point(|row| *row < first);
    for (n, row) in starts.iter().enumerate().skip(from) {
        if *row > last {
            break;
        }
        let number = mono(ui, &(n + 1).to_string(), muted);
        let right = clip.left() + PAD.x + numbers;
        let at = pos2(right - number.width(), top + *row as f32 * line);
        number.paint(ui.painter(), at);
    }
}

/// The file as its Markdown reads; the link clicked in it.
fn paint_rendered(ui: &mut Ui, file: &str, view: &mut TextView) -> Option<String> {
    let digit = mono(ui, "0", Theme::of(ui.ctx()).c.muted);
    let width = ui.available_width() - 2.0 * 16.0;
    let now = ui.input(|i| i.time);
    let copied = view
        .copied
        .filter(|(.., at)| now - at < 1.5)
        .map(|(index, ok, _)| (index, ok));
    let id = egui::Id::unique(("text-file-rendered", view.att.id));
    let Whole::Rendered(laid) = view.whole(ui, file, &digit, width) else {
        return None;
    };
    let height = laid.margin_top + laid.height + laid.margin_bottom;
    let size = vec2(width + 2.0 * 16.0, height + 2.0 * 12.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let origin = rect.min + vec2(16.0, 12.0 + laid.margin_top);
    match laid.paint(ui, origin, id, true, copied).action? {
        ContentAction::OpenLink(href) => return Some(href),
        ContentAction::RevealSpoiler(index) => {
            view.revealed.insert(index);
            view.kept = None;
        }
        ContentAction::CopyCode(index, text) => {
            view.copied = Some((index, clipboard::copy(ui.ctx(), &text), now));
        }
        // Without names there are no such chips.
        ContentAction::RoleCard(..)
        | ContentAction::OpenChannel(..)
        | ContentAction::Person { .. } => {}
    }
    None
}

#[cfg(test)]
mod tests {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    use super::*;
    use crate::app::testkit::eventually;

    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        text: String,
        lines: usize,
        shown: String,
        more: usize,
    }

    #[test]
    fn cuts_a_text_as_the_web_client_does() {
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../web/src/messages/textPreview.cases.json"
        ))
        .expect("the shared cases");
        for case in cases {
            let got = preview_text(&case.text, case.lines);
            assert_eq!(got, (case.shown, case.more), "{}", case.name);
        }
    }

    /// What a page with one text file does with it.
    struct Page {
        images: Images,
        file: Attachment,
        /// Where the card is drawn.
        at: Pos2,
        view: Option<TextView>,
        /// Links clicked in the open file.
        links: Vec<String>,
    }

    /// The card of a file called `name` that holds `text`, or of one the
    /// server does not have.
    fn page(name: &str, text: Option<&str>) -> Harness<'static, Page> {
        page_at(name, text, pos2(10.0, 10.0))
    }

    fn page_at(name: &str, text: Option<&str>, at: Pos2) -> Harness<'static, Page> {
        let id = Uuid::from_u128(7);
        let path: &'static str = Box::leak(attachment_url(id).into_boxed_str());
        let files = text.map(|text| (path, text.as_bytes().to_vec()));
        let origin = crate::images::tests::serve(files.into_iter().collect());
        let client = gelabber_client::Client::new(&origin).expect("client");
        let markdown = name.ends_with(".md");
        let page = Page {
            images: Images::new(client),
            file: Attachment {
                id,
                filename: name.into(),
                content_type: if markdown {
                    "text/markdown"
                } else {
                    "text/plain"
                }
                .into(),
                size: 2048,
                ..Default::default()
            },
            at,
            view: None,
            links: Vec::new(),
        };
        Harness::builder()
            .with_size(vec2(700.0, 600.0))
            .renderer(crate::app::testkit::gpu_renderer())
            .build_ui_state(draw, page)
    }

    fn draw(ui: &mut Ui, page: &mut Page) {
        crate::fonts::install(ui.ctx());
        crate::theme::set(ui.ctx(), Theme::dark());
        let card = TextCard::layout(ui, &page.images, &page.file, 600.0);
        match card.paint(ui, &page.images, page.at, egui::Id::unique("t"), &mut None) {
            Some(MediaAction::ExpandText(id, on)) => expand(ui.ctx(), id, on),
            Some(MediaAction::OpenText(att)) => page.view = Some(TextView::new(*att)),
            _ => {}
        }
        if let Some(view) = &mut page.view {
            match dialog(ui.ctx(), &page.images, view) {
                Some(Asked::Close) => page.view = None,
                Some(Asked::Link(href)) => page.links.push(href),
                None => {}
            }
        }
    }

    fn settle(harness: &mut Harness<'_, Page>) {
        eventually("the file", || {
            harness.step();
            !harness.state().images.busy()
        });
        harness.run_steps(3);
    }

    fn click(harness: &mut Harness<'_, Page>, role: Role, label: &str) {
        harness.get_by_role_and_label(role, label).click();
        harness.run_steps(4);
    }

    /// Every text painted in the last frame.
    fn painted(harness: &Harness<'_, Page>) -> Vec<Arc<Galley>> {
        fn walk(shape: &egui::Shape, out: &mut Vec<Arc<Galley>>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.clone()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        let shapes = &harness.output().shapes;
        shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    /// The painted text that starts like this.
    fn text_of(harness: &Harness<'_, Page>, start: &str) -> Arc<Galley> {
        painted(harness)
            .into_iter()
            .filter(|galley| galley.text().starts_with(start))
            .max_by_key(|galley| galley.text().len())
            .unwrap_or_else(|| panic!("no text starts with {start:?}"))
    }

    fn lines(from: usize, to: usize) -> String {
        let lines: Vec<String> = (from..=to).map(|n| format!("Zeile {n}")).collect();
        lines.join("\n")
    }

    #[test]
    fn a_file_shows_its_first_lines_unasked_and_more_in_place() {
        let mut harness = page("log.txt", Some(&lines(1, 120)));
        // All of it in view, also expanded.
        harness.set_size(vec2(700.0, 2000.0));
        settle(&mut harness);
        harness.get_by_label(&lines(1, 8));
        harness.get_by_label("112 weitere Zeilen");
        harness.get_by_role_and_label(Role::Link, "Herunterladen");
        click(&mut harness, Role::Button, "Ausklappen: log.txt");
        harness.get_by_label(&lines(1, 100));
        harness.get_by_label("20 weitere Zeilen");
        assert!(harness.query_by_label("Ausklappen: log.txt").is_none());
        click(&mut harness, Role::Button, "Einklappen: log.txt");
        harness.get_by_label(&lines(1, 8));
    }

    #[test]
    fn a_file_of_eight_lines_has_nothing_to_expand() {
        let mut harness = page("log.txt", Some(&lines(1, 8)));
        settle(&mut harness);
        harness.get_by_label(&lines(1, 8));
        harness.get_by_role_and_label(Role::Button, "Öffnen: log.txt");
        assert!(harness.query_by_label("Ausklappen: log.txt").is_none());
        assert!(harness.query_by_label_contains("weitere Zeile").is_none());
    }

    /// The row keeps its height when the file arrives.
    #[test]
    fn a_file_on_its_way_holds_the_place_of_its_lines() {
        // Out of view, so that it stays on its way.
        let mut harness = page_at("log.txt", Some(&lines(1, 120)), pos2(10.0, 700.0));
        harness.get_by_label("Vorschau wird geladen…");
        let link = |h: &Harness<'_, Page>| {
            let link = h.get_by_role_and_label(Role::Link, "Herunterladen");
            link.rect().top() - h.state().at.y
        };
        let before = link(&harness);
        harness.state_mut().at.y = 10.0;
        settle(&mut harness);
        harness.get_by_label(&lines(1, 8));
        assert_eq!(link(&harness), before);
    }

    #[test]
    fn a_file_out_of_view_is_not_fetched() {
        let mut harness = page_at("log.txt", Some("Hallo"), pos2(10.0, 700.0));
        harness.run_steps(5);
        let url = attachment_url(harness.state().file.id);
        assert_eq!(harness.state().images.peek_text(&url), None);
        harness.state_mut().at.y = 500.0;
        settle(&mut harness);
        let text = harness.state().images.peek_text(&url);
        assert_eq!(text, Some(TextState::Ready("Hallo".into())));
    }

    #[test]
    fn a_file_that_does_not_load_can_still_be_downloaded() {
        let mut harness = page("log.txt", None);
        settle(&mut harness);
        harness.get_by_label("Vorschau nicht verfügbar.");
        harness.get_by_role_and_label(Role::Link, "Herunterladen");
        assert!(harness.query_by_label("Öffnen: log.txt").is_none());
    }

    #[test]
    fn the_extension_colours_the_lines() {
        let colors = |name: &str| {
            let mut harness = page(name, Some("let a = 1;"));
            settle(&mut harness);
            let galley = text_of(&harness, "let a");
            let mut colors: Vec<_> = galley.job.sections.iter().map(|s| s.format.color).collect();
            colors.dedup();
            colors
        };
        let c = Theme::dark().c;
        assert_eq!(colors("main.RS").first(), Some(&c.code.keyword));
        assert_eq!(colors("main.txt"), [c.text]);
    }

    #[test]
    fn long_lines_scroll_to_the_side_and_leave_the_list_its_wheel() {
        let mut harness = page("log.txt", Some(&"x".repeat(400)));
        settle(&mut harness);
        let left = |h: &Harness<'_, Page>| h.get_by_label(&"x".repeat(400)).rect().left();
        let before = left(&harness);
        harness.event(egui::Event::PointerMoved(pos2(100.0, 65.0)));
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(-40.0, -60.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        let mut down = 0.0;
        for _ in 0..30 {
            harness.step();
            down += harness.ctx.input(|i| i.smooth_scroll_delta.y);
        }
        assert!(left(&harness) < before - 30.0);
        assert!(down < -50.0, "{down}");
    }

    /// The line numbers that show in the open file, and where they stand.
    fn numbers(harness: &Harness<'_, Page>) -> Vec<(String, Pos2)> {
        let shapes = &harness.output().shapes;
        let mut out = Vec::new();
        for clipped in shapes {
            if let egui::Shape::Text(t) = &clipped.shape
                && t.galley.text().parse::<usize>().is_ok()
                && clipped.clip_rect.intersects(t.visual_bounding_rect())
            {
                out.push((t.galley.text().to_owned(), t.pos));
            }
        }
        out
    }

    #[test]
    fn open_shows_the_whole_file_with_line_numbers() {
        let mut harness = page("log.txt", Some(&lines(1, 300)));
        settle(&mut harness);
        click(&mut harness, Role::Button, "Öffnen: log.txt");
        harness.get_by_role_and_label(Role::Heading, "log.txt");
        // The numbers are no part of the text.
        harness.get_by_label(&lines(1, 300));
        let first = numbers(&harness);
        assert_eq!(first[0].0, "1");
        assert!(first.len() > 10 && first.len() < 60, "{first:?}");
        harness.key_press(egui::Key::End);
        harness.run_steps(5);
        assert_eq!(numbers(&harness).last().expect("numbers").0, "300");
        harness.key_press(egui::Key::Escape);
        harness.run_steps(3);
        assert!(harness.state().view.is_none());
    }

    #[test]
    fn each_number_stands_left_of_its_line() {
        let mut harness = page("log.txt", Some("\nzwei\ndrei"));
        settle(&mut harness);
        click(&mut harness, Role::Button, "Öffnen: log.txt");
        let title = harness.get_by_role_and_label(Role::Heading, "log.txt");
        let edge = title.rect().left();
        let words = harness
            .output()
            .shapes
            .iter()
            .rev()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(t) if t.galley.text() == "\nzwei\ndrei" => Some(t.clone()),
                _ => None,
            })
            .expect("the text");
        let baseline = |t: &egui::epaint::TextShape, row: usize| {
            let row = &t.galley.rows[row];
            t.pos.y + row.pos.y + row.glyphs[0].pos.y
        };
        let shapes = &harness.output().shapes;
        for (number, row) in [("2", 1), ("3", 2)] {
            let found = shapes.iter().find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(t) if t.galley.text() == number => Some(t),
                _ => None,
            });
            let found = found.expect("the number");
            assert_eq!(baseline(found, 0), baseline(&words, row), "{number}");
            let bounds = found.visual_bounding_rect();
            assert!(edge < bounds.left(), "{bounds:?} at {edge}");
            assert!(bounds.right() < words.pos.x, "{bounds:?}");
        }
    }

    #[test]
    fn lines_wrap_until_the_switch_is_turned_off() {
        let text = format!("{}\nzwei", "wort ".repeat(100));
        let mut harness = page("log.txt", Some(&text));
        settle(&mut harness);
        click(&mut harness, Role::Button, "Öffnen: log.txt");
        let rows = |h: &Harness<'_, Page>| text_of(h, "wort").rows.len();
        // The second number stands beside the second line's first row.
        let apart = |h: &Harness<'_, Page>| {
            let numbers = numbers(h);
            ((numbers[1].1.y - numbers[0].1.y) / 18.0).round() as usize
        };
        let wrap = |h: &Harness<'_, Page>| {
            let node = h.get_by_role_and_label(Role::Switch, "Zeilenumbruch");
            node.accesskit_node().toggled()
        };
        assert_eq!(wrap(&harness), Some(Toggled::True));
        assert!(rows(&harness) > 2);
        assert_eq!(apart(&harness), rows(&harness) - 1);
        click(&mut harness, Role::Switch, "Zeilenumbruch");
        assert_eq!(wrap(&harness), Some(Toggled::False));
        assert_eq!(rows(&harness), 2);
        assert_eq!(apart(&harness), 1);
    }

    #[test]
    fn a_markdown_file_opens_as_source_and_shows_as_it_reads() {
        let text = "# Titel\n\n[Hilfe](https://example.org/hilfe) und ||geheim||\n";
        let mut harness = page("lies.md", Some(text));
        settle(&mut harness);
        click(&mut harness, Role::Button, "Öffnen: lies.md");
        text_of(&harness, "# Titel");
        click(&mut harness, Role::RadioButton, "Formatiert");
        harness.get_by_label("Titel");
        assert!(harness.query_by_label("Zeilenumbruch").is_none());
        click(&mut harness, Role::Link, "Hilfe");
        assert_eq!(harness.state().links, ["https://example.org/hilfe"]);
        click(&mut harness, Role::Button, "Spoiler anzeigen");
        assert!(harness.query_by_label("Spoiler anzeigen").is_none());
        click(&mut harness, Role::RadioButton, "Quelltext");
        harness.get_by_label("Zeilenumbruch");
    }

    /// A change of the window, the theme or the scale lays the kept text out
    /// again.
    #[test]
    fn the_open_file_follows_the_window() {
        let mut harness = page("log.txt", Some(&"wort ".repeat(300)));
        settle(&mut harness);
        click(&mut harness, Role::Button, "Öffnen: log.txt");
        let rows = |h: &Harness<'_, Page>| text_of(h, "wort").rows.len();
        let before = rows(&harness);
        harness.set_size(vec2(400.0, 600.0));
        harness.run_steps(4);
        assert!(rows(&harness) > before);
        harness.set_pixels_per_point(2.0);
        harness.run_steps(4);
        assert_eq!(text_of(&harness, "wort").pixels_per_point, 2.0);
    }
}
