//! A theme file in a message (GEL-224, components/AttachmentTheme.tsx): the
//! theme as it looks in the gallery, to try on or keep. Until the file has
//! arrived, and for one that is no theme, it is an ordinary text file.

use egui::{Pos2, Rect, StrokeKind, Ui, Vec2, vec2};
use gelabber_client::{Attachment, Theme as Stored};
use gelabber_i18n::themes as texts;

use super::attachments::{MediaAction, attachment_url, status};
use super::text_file::{self, WORDS_H, Word, download_button, word_button};
use crate::images::{Images, TextState};
use crate::screens::settings::themes::{self, FACE_TEXT_H};
use crate::theme::{Definition, Theme, corner};

const WIDTH: f32 = 320.0;
/// The room on both sides of the words, as in the face, with the border.
const PAD: f32 = 13.0;
/// Under the words.
const FOOT: f32 = 8.0;

#[derive(Clone, Copy)]
enum Act {
    TryOn,
    Keep,
    Download,
}

pub(super) struct ThemeCard {
    att: Attachment,
    theme: Stored,
    look: Definition,
    picture: f32,
    words: Vec<Word<Act>>,
    card: Vec2,
}

impl ThemeCard {
    /// `None` unless the file is known to be a theme. The text card fetches
    /// it once it is in view.
    pub(super) fn layout(ui: &Ui, images: &Images, att: &Attachment, width: f32) -> Option<Self> {
        if !text_file::previews(att) || !themes::named_like_theme(&att.filename, att.size) {
            return None;
        }
        let Some(TextState::Ready(text)) = images.peek_text(&attachment_url(att.id)) else {
            return None;
        };
        let (theme, look) = themes::theme_in(&text)?;
        let width = width.min(WIDTH);
        let labels = [
            (texts::action_try_on(), Act::TryOn),
            (texts::action_keep(), Act::Keep),
            (text_file::download_word(ui, att.id), Act::Download),
        ]
        .map(|(label, act)| (label.to_owned(), Some(act)));
        let (words, words_h) = text_file::words(ui, labels.into(), width - 2.0 * PAD);
        // As high as the card was while the file loaded: nothing moves.
        let picture = text_file::loading_height(ui) - 2.0 - FACE_TEXT_H - WORDS_H - FOOT;
        Some(Self {
            att: att.clone(),
            theme,
            look,
            picture,
            words,
            card: vec2(width, 2.0 + picture + FACE_TEXT_H + words_h + FOOT),
        })
    }

    pub(super) fn size(&self) -> Vec2 {
        self.card
    }

    pub(super) fn att(&self) -> &Attachment {
        &self.att
    }

    pub(super) fn paint(&self, ui: &Ui, at: Pos2, id: egui::Id) -> Option<MediaAction> {
        let c = Theme::of(ui.ctx()).c;
        let rect = Rect::from_min_size(at, self.card);
        ui.painter().rect(
            rect,
            corner(Theme::of(ui.ctx()).radius.sm),
            c.panel,
            crate::widgets::line(ui.ctx(), c.border),
            StrokeKind::Inside,
        );
        let face = Rect::from_min_size(
            at + vec2(1.0, 1.0),
            vec2(self.card.x - 2.0, self.picture + FACE_TEXT_H),
        );
        themes::paint_face(ui, face, &self.look, self.picture);
        let name = &self.look.name;
        status(ui, face, &texts::card_label(name));
        let mut action = None;
        for Word { at, block, act } in &self.words {
            let p = face.left_bottom() + vec2(PAD - 1.0, 0.0) + *at;
            let said = format!("{}: {name}", block.galley.text());
            let theme = || Box::new(self.theme.clone());
            let asked = match act {
                Some(Act::TryOn) => word_button(ui, p, block, id.with("try"), &said)
                    .then(|| MediaAction::TryTheme(theme())),
                Some(Act::Keep) => word_button(ui, p, block, id.with("keep"), &said)
                    .then(|| MediaAction::KeepTheme(theme())),
                Some(Act::Download) => {
                    download_button(ui, p, block, id.with("download"), &self.att)
                }
                None => None,
            };
            action = action.or(asked);
        }
        action
    }
}
