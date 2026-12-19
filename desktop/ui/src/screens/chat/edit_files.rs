//! The files of a message being edited, as chips under the editor's field
//! (MessageRow.tsx `EditAttachments`, GEL-108). One taken off stays, struck
//! through, until the edit is saved, and can be put back.

use egui::{Color32, Pos2, Rect, Stroke, Ui, Vec2, pos2, vec2};
use gelabber_client::Attachment;
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::attachments::{attachment_url, format_size, is_image};
use super::composer::chip_button;
use crate::icons::Icon;
use crate::images::{ImageState, Images, cover_uv};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};

const HEIGHT: f32 = 56.0;
const GAP: f32 = 8.0;
const PAD: f32 = 8.0;
const WIDTH_MAX: f32 = 260.0;
/// The button and what is beside it.
const BUTTON: f32 = 4.0 + 26.0 + 12.0;
const PICTURE: f32 = HEIGHT - 2.0 * PAD;
const NAME: TextStyle = TextStyle::new(13.0, 600.0, 1.5);
const NOTE: TextStyle = TextStyle::new(11.0, 400.0, 1.5);
/// `.is-removed`'s opacity.
const REMOVED: f32 = 0.55;

struct Chip {
    id: Uuid,
    filename: String,
    /// What a picture's preview loads.
    picture: Option<String>,
    removed: bool,
    name: Block,
    note: Block,
    /// Relative to the chips' top left corner.
    rect: Rect,
}

pub struct EditFiles(Vec<Chip>);

impl EditFiles {
    /// The chips in rows that wrap at `width`.
    pub fn layout(ui: &Ui, files: &[Attachment], removed: &[Uuid], width: f32) -> Self {
        let c = Theme::of(ui.ctx()).c;
        let mut at = pos2(0.0, 0.0);
        let chips = files
            .iter()
            .map(|file| {
                let removed = removed.contains(&file.id);
                let mut name = NAME.format(c.text);
                if removed {
                    name.color = c.text.gamma_multiply(REMOVED);
                    name.strikethrough = Stroke::new(1.0, name.color);
                }
                let name = egui::text::LayoutJob::single_section(file.filename.clone(), name);
                let name = Block::new(ui, name, NAME);
                let size = format_size(file.size);
                let note = if removed {
                    texts::row_file_removed()
                } else {
                    &size
                };
                let note = Block::single(ui, note, NOTE, c.muted);
                let picture = is_image(&file.content_type).then(|| {
                    let url = attachment_url(file.id);
                    if file.thumbnail {
                        format!("{url}?size=400")
                    } else {
                        url
                    }
                });
                let text = name.width().max(note.width()) + 10.0;
                let before = PAD + picture.as_ref().map_or(0.0, |_| PICTURE + 10.0);
                let w = (before + text + BUTTON).min(WIDTH_MAX).min(width);
                if at.x > 0.0 && at.x + w > width {
                    at = pos2(0.0, at.y + HEIGHT + GAP);
                }
                let rect = Rect::from_min_size(at, vec2(w, HEIGHT));
                at.x += w + GAP;
                Chip {
                    id: file.id,
                    filename: file.filename.clone(),
                    picture,
                    removed,
                    name,
                    note,
                    rect,
                }
            })
            .collect();
        Self(chips)
    }

    pub fn height(&self) -> f32 {
        self.0.last().map_or(0.0, |chip| chip.rect.bottom())
    }

    /// Paints the chips at `origin`; a click on one's button takes it off or
    /// puts it back in `removed`.
    pub fn paint(
        &self,
        ui: &Ui,
        images: &Images,
        origin: Pos2,
        id: egui::Id,
        removed: &mut Vec<Uuid>,
    ) {
        let theme = Theme::of(ui.ctx());
        for chip in &self.0 {
            let rect = chip.rect.translate(origin.to_vec2());
            ui.painter().rect_filled(rect, corner(7.0), theme.c.surface);
            let mut x = rect.left() + PAD;
            if let Some(url) = &chip.picture {
                let at = Rect::from_min_size(pos2(x, rect.top() + PAD), Vec2::splat(PICTURE));
                let alpha = if chip.removed { REMOVED } else { 1.0 };
                paint_picture(ui, images, url, at, Color32::WHITE.gamma_multiply(alpha));
                x += PICTURE + 10.0;
            }
            let button = Rect::from_min_size(
                pos2(rect.right() - 12.0 - 26.0, rect.center().y - 13.0),
                Vec2::splat(26.0),
            );
            let clip = ui.painter().with_clip_rect(
                rect.with_max_x(button.left() - 4.0)
                    .intersect(ui.clip_rect()),
            );
            chip.name.paint(&clip, pos2(x, rect.top() + PAD));
            chip.note
                .paint(&clip, pos2(x, rect.top() + PAD + NAME.line_px()));
            let (icon, label, tooltip) = if chip.removed {
                let label = texts::row_keep_file_label(&chip.filename);
                (Icon::Plus, label, texts::row_keep_file())
            } else {
                let label = texts::composer_remove_file_label(&chip.filename);
                (Icon::Close, label, texts::composer_remove_file())
            };
            if chip_button(ui, button, icon, &label, tooltip, id.with(chip.id)) {
                if chip.removed {
                    removed.retain(|id| *id != chip.id);
                } else {
                    removed.push(chip.id);
                }
                ui.ctx().request_repaint();
            }
        }
    }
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
