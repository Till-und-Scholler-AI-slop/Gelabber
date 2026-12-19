//! The files of a message as chips (components/FileSummary.tsx): in the pin
//! list (GEL-116), and under the field of a message being edited
//! (MessageRow.tsx `EditAttachments`, GEL-108). There one taken off stays,
//! struck through, until the edit is saved, and can be put back; the others
//! can become a spoiler or stop being one (GEL-112).

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use gelabber_client::{Attachment, FileEdit};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::attachments::{attachment_url, format_size, is_image};
use super::composer::chip_button;
use crate::icons::Icon;
use crate::images::{ImageState, Images, cover_uv};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{Checkbox, announce};

const HEIGHT: f32 = 56.0;
/// What the checkbox adds below.
const MARK: f32 = 2.0 + 18.0;
const CHECK: f32 = 16.0;
const GAP: f32 = 8.0;
const PAD: f32 = 8.0;
const WIDTH_MAX: f32 = 260.0;
/// The button and what is beside it.
const BUTTON: f32 = 4.0 + 26.0 + 12.0;
const PICTURE: f32 = HEIGHT - 2.0 * PAD;
const NAME: TextStyle = TextStyle::new(13.0, 600.0, 1.5);
/// Stands alone in a covered spoiler's chip.
const COVERED: TextStyle = TextStyle::new(11.0, 600.0, 1.5);
const NOTE: TextStyle = TextStyle::new(11.0, 400.0, 1.5);
const MARK_LABEL: TextStyle = TextStyle::new(12.0, 400.0, 1.5);
/// `.is-removed`'s opacity.
const REMOVED: f32 = 0.55;

struct Chip {
    id: Uuid,
    /// What it is called; "Spoiler" for a covered one.
    filename: String,
    /// What a picture's preview loads.
    picture: Option<String>,
    removed: bool,
    name: Block,
    /// Its size; `None` for a covered spoiler.
    note: Option<Block>,
    /// The checkbox's label and whether the file is a spoiler once saved.
    mark: Option<(Block, bool)>,
    /// Whether the sent file is one.
    was_spoiler: bool,
    /// Relative to the chips' top left corner.
    rect: Rect,
}

impl Chip {
    /// Where its text starts in `rect`, beside a picture's preview.
    fn text_left(&self, rect: Rect) -> f32 {
        rect.left() + PAD + self.picture.as_ref().map_or(0.0, |_| PICTURE + 10.0)
    }
}

pub struct FileChips {
    chips: Vec<Chip>,
    /// What each chip keeps free at its end.
    end: f32,
}

/// What the chips are for.
#[derive(Clone, Copy)]
pub enum Purpose<'a> {
    /// The editor: each has a button, and with `can_mark` the spoiler
    /// checkbox.
    Edit { edit: &'a FileEdit, can_mark: bool },
    /// Only shown; a spoiler says no more than that, unless `spoilers_shown`.
    Show { spoilers_shown: bool },
}

impl FileChips {
    /// The chips in rows that wrap at `width`.
    pub fn layout<'a>(
        ui: &Ui,
        files: impl IntoIterator<Item = &'a Attachment>,
        purpose: Purpose,
        width: f32,
    ) -> Self {
        let c = Theme::of(ui.ctx()).c;
        let (edit, can_mark, hides_spoilers) = match purpose {
            Purpose::Edit { edit, can_mark } => (Some(edit), can_mark, false),
            Purpose::Show { spoilers_shown } => (None, false, !spoilers_shown),
        };
        let height = HEIGHT + if can_mark { MARK } else { 0.0 };
        let mut at = pos2(0.0, 0.0);
        let end = edit.map_or(PAD, |_| BUTTON);
        let chips = files
            .into_iter()
            .map(|file| {
                let removed = edit.is_some_and(|edit| edit.removed.contains(&file.id));
                let covered = file.spoiler && hides_spoilers;
                let (filename, style, color) = if covered {
                    (texts::attachment_spoiler(), COVERED, c.muted)
                } else {
                    (file.filename.as_str(), NAME, c.text)
                };
                let mut name = style.format(color);
                if removed {
                    name.color = c.text.gamma_multiply(REMOVED);
                    name.strikethrough = Stroke::new(1.0, name.color);
                }
                let name = egui::text::LayoutJob::single_section(filename.to_owned(), name);
                let name = Block::new(ui, name, style);
                let size = format_size(file.size);
                let note = if removed {
                    texts::row_file_removed()
                } else {
                    &size
                };
                let note = (!covered).then(|| Block::single(ui, note, NOTE, c.muted));
                let note_w = note.as_ref().map_or(0.0, Block::width);
                let picture = (!covered && is_image(&file.content_type)).then(|| {
                    let url = attachment_url(file.id);
                    if file.thumbnail {
                        format!("{url}?size=400")
                    } else {
                        url
                    }
                });
                let mark = edit.filter(|_| can_mark && !removed).map(|edit| {
                    let label = texts::attachment_mark_spoiler();
                    let spoiler = edit.spoilers.get(&file.id).copied();
                    (
                        Block::single(ui, label, MARK_LABEL, c.text),
                        spoiler.unwrap_or(file.spoiler),
                    )
                });
                let mark_w = mark.as_ref().map_or(0.0, |(l, _)| CHECK + 6.0 + l.width());
                let text = name.width().max(note_w).max(mark_w) + 10.0;
                let before = PAD + picture.as_ref().map_or(0.0, |_| PICTURE + 10.0);
                let w = (before + text + end).min(WIDTH_MAX).min(width);
                if at.x > 0.0 && at.x + w > width {
                    at = pos2(0.0, at.y + height + GAP);
                }
                let rect = Rect::from_min_size(at, vec2(w, height));
                at.x += w + GAP;
                Chip {
                    id: file.id,
                    filename: filename.to_owned(),
                    picture,
                    removed,
                    name,
                    note,
                    mark,
                    was_spoiler: file.spoiler,
                    rect,
                }
            })
            .collect();
        Self { chips, end }
    }

    pub fn height(&self) -> f32 {
        self.chips.last().map_or(0.0, |chip| chip.rect.bottom())
    }

    /// Paints the chips at `origin`.
    pub fn paint(&self, ui: &Ui, images: &Images, origin: Pos2) {
        let theme = Theme::of(ui.ctx());
        for chip in &self.chips {
            let rect = chip.rect.translate(origin.to_vec2());
            ui.painter().rect_filled(rect, corner(7.0), theme.c.surface);
            if let Some(url) = &chip.picture {
                let top = rect.center().y - PICTURE / 2.0;
                let at = Rect::from_min_size(pos2(rect.left() + PAD, top), Vec2::splat(PICTURE));
                let alpha = if chip.removed { REMOVED } else { 1.0 };
                paint_picture(ui, images, url, at, Color32::WHITE.gamma_multiply(alpha));
            }
            let clip = ui.painter().with_clip_rect(
                rect.with_max_x(rect.right() - self.end)
                    .intersect(ui.clip_rect()),
            );
            let x = chip.text_left(rect);
            let top = match chip.note {
                Some(_) => rect.top() + PAD,
                None => rect.center().y - COVERED.line_px() / 2.0,
            };
            chip.name.paint(&clip, pos2(x, top));
            if let Some(note) = &chip.note {
                note.paint(&clip, pos2(x, top + NAME.line_px()));
            }
            let named = ui.interact(
                rect,
                ui.scope_id().with(("file", chip.id)),
                egui::Sense::hover(),
            );
            announce(&named, egui::Role::Label, &chip.filename);
        }
    }

    /// The chips' buttons and checkboxes at `origin`; `edit` takes what is
    /// clicked.
    pub fn controls(&self, ui: &mut Ui, origin: Pos2, id: egui::Id, edit: &mut FileEdit) {
        for chip in &self.chips {
            let rect = chip.rect.translate(origin.to_vec2());
            let button = Rect::from_min_size(
                pos2(rect.right() - 12.0 - 26.0, rect.center().y - 13.0),
                Vec2::splat(26.0),
            );
            let (icon, label, tooltip) = if chip.removed {
                let label = texts::row_keep_file_label(&chip.filename);
                (Icon::Plus, label, texts::row_keep_file())
            } else {
                let label = texts::composer_remove_file_label(&chip.filename);
                (Icon::Close, label, texts::composer_remove_file())
            };
            if chip_button(ui, button, icon, &label, tooltip, id.with(chip.id)) {
                if chip.removed {
                    edit.removed.retain(|id| *id != chip.id);
                } else {
                    edit.removed.push(chip.id);
                }
                ui.ctx().request_repaint();
            }
            if let Some((label, spoiler)) = &chip.mark {
                let top = rect.top() + HEIGHT - PAD + 2.0;
                let clip = rect.with_max_x(button.left() - 4.0);
                let marked = paint_mark(
                    ui,
                    pos2(chip.text_left(rect), top),
                    clip,
                    label,
                    *spoiler,
                    chip,
                    id,
                );
                if marked == chip.was_spoiler {
                    edit.spoilers.remove(&chip.id);
                } else {
                    edit.spoilers.insert(chip.id, marked);
                }
            }
        }
    }
}

/// The spoiler checkbox with its label at `at`; whether it is ticked now.
fn paint_mark(
    ui: &mut Ui,
    at: Pos2,
    clip: Rect,
    label: &Block,
    mut spoiler: bool,
    chip: &Chip,
    id: egui::Id,
) -> bool {
    let check = Rect::from_min_size(pos2(at.x, at.y + 1.0), Vec2::splat(CHECK));
    let name = format!("{}: {}", texts::attachment_mark_spoiler(), chip.filename);
    let ticked = ui.put(check, Checkbox::new(&mut spoiler).size(CHECK).label(&name));
    let clip = clip.intersect(ui.clip_rect());
    let text = pos2(check.right() + 6.0, at.y);
    label.paint(&ui.painter().with_clip_rect(clip), text);
    let hit = Rect::from_min_size(text, label.size()).intersect(clip);
    let hit = ui
        .interact(hit, id.with(("spoiler", chip.id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.clicked() {
        spoiler = !spoiler;
    }
    if hit.clicked() || ticked.changed() {
        ui.ctx().request_repaint();
    }
    spoiler
}

fn paint_picture(ui: &Ui, images: &Images, url: &str, rect: Rect, tint: Color32) {
    let ImageState::Ready(texture) = images.get(ui.ctx(), url) else {
        let c = Theme::of(ui.ctx()).c;
        ui.painter().rect_filled(rect, corner(5.0), c.hover);
        return;
    };
    let uv = cover_uv(texture.resolution_vec2(), rect.size());
    ui.painter().add(
        egui::epaint::RectShape::filled(rect, corner(5.0), tint).with_texture(texture.id(), uv),
    );
}
