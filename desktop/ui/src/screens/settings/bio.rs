//! "Über mich" as a form edits it (web BioField.tsx): the text, how much of
//! it is used and the emoji button (GEL-87). The account's profile
//! (card.rs) and the profile in a server (shell/server_profile.rs) have it.

use egui::{Id, Rect, Ui, pos2, vec2};
use gelabber_i18n::settings as texts;
use uuid::Uuid;

use super::controls;
use crate::icons::Icon;
use crate::images::Images;
use crate::screens::chat::emoji::{self, PickerEvent};
use crate::screens::chat::emoji_usage;
use crate::screens::chat::own_emoji::OwnEmoji;
use crate::text;
use crate::theme::{Theme, control};
use crate::widgets::IconButton;
use crate::widgets::field::layout_unit;

/// What a frame of the field does not keep.
pub struct BioField<'a> {
    /// The field's key in the window.
    pub id: &'static str,
    /// Whose emoji the picker offers first.
    pub user: Uuid,
    pub placeholder: Option<&'a str>,
    /// How many characters the server takes.
    pub max: usize,
    pub error: Option<&'a str>,
}

/// What it keeps from frame to frame.
#[derive(Default)]
pub struct BioState {
    /// The emoji picker, while it is open.
    emoji: Option<emoji::PickerState>,
    /// The text takes the keyboard back when it is drawn next.
    focus: bool,
}

impl BioState {
    /// The emoji picker is open: Esc is its own.
    pub fn picking(&self) -> bool {
        self.emoji.is_some()
    }
}

impl BioField<'_> {
    /// The field over the whole width; true when `text` changed.
    pub fn show(
        self,
        ui: &mut Ui,
        images: &Images,
        state: &mut BioState,
        text: &mut String,
    ) -> bool {
        let c = Theme::of(ui.ctx()).c;
        let width = ui.available_width();
        controls::paint(ui, ui.cursor().min, texts::card_bio(), text::UI, c.text);
        ui.add_space(layout_unit(text::UI.line_px()) + 6.0);
        let len = text.replace("\r\n", "\n").trim().chars().count();
        let field = crate::widgets::field::field_id(self.id);
        let mut changed = controls::textarea_with(
            ui,
            self.id,
            texts::card_bio(),
            text,
            100.0,
            self.error.is_some() || len > self.max,
            controls::TextareaExtras {
                placeholder: self.placeholder,
                ..Default::default()
            },
        )
        .changed();
        // After the field: a click elsewhere just took its focus away.
        if std::mem::take(&mut state.focus) {
            ui.memory_mut(|m| m.request_focus(field));
        }
        if let Some(e) = self.error {
            ui.add_space(6.0);
            controls::paragraph(ui, e, text::META, c.danger, width);
        }
        ui.add_space(6.0);
        // The count, and at the row's end the emoji button (GEL-87).
        let row = Rect::from_min_size(ui.cursor().min, vec2(width, control::SM));
        controls::paint(
            ui,
            pos2(row.left(), row.center().y - text::META.line_px() / 2.0),
            &texts::card_bio_count(len, self.max),
            text::META,
            if len > self.max { c.danger } else { c.muted },
        );
        let label = gelabber_i18n::chat::composer_insert_emoji();
        let button = IconButton::new(Icon::Smile, label)
            .size(control::SM)
            .icon_size(18.0)
            .at(Rect::from_min_size(
                pos2(row.right() - control::SM, row.top()),
                vec2(control::SM, control::SM),
            ));
        if ui.add(button).clicked() {
            state.emoji = Some(Default::default());
        }
        ui.advance_cursor_after_rect(row);
        // Standard emoji only, in a server's profile too.
        if let Some(picker) = &mut state.emoji {
            let own = OwnEmoji { list: &[], images };
            let ctx = ui.ctx().clone();
            match emoji::show(&ctx, self.id, label, self.user, own, &[], picker) {
                Some(PickerEvent::Picked { emoji, keep_open }) => {
                    emoji_usage::record(&ctx, self.user, &emoji, emoji_usage::Use::Insert);
                    insert_at_caret(&ctx, field, text, &emoji);
                    changed = true;
                    // With Shift the picker stays for the next one.
                    if !keep_open {
                        state.emoji = None;
                        state.focus = true;
                    }
                }
                Some(PickerEvent::Closed) => {
                    state.emoji = None;
                    state.focus = true;
                }
                None => {}
            }
        }
        changed
    }
}

/// Puts `emoji` into `text`, the field `field`'s, in place of what the
/// field last had selected, or at its caret (its end if it had none); the
/// caret goes behind it.
fn insert_at_caret(ctx: &egui::Context, field: Id, text: &mut String, emoji: &str) {
    let mut state = egui::text_edit::TextEditState::load(ctx, field).unwrap_or_default();
    let end = text.chars().count();
    let (from, to) = state.cursor.char_range().map_or((end, end), |range| {
        let [a, b] = [range.primary.index, range.secondary.index].map(usize::from);
        (a.min(b).min(end), a.max(b).min(end))
    });
    let byte = |at: usize| text.char_indices().nth(at).map_or(text.len(), |(b, _)| b);
    let range = byte(from)..byte(to);
    text.replace_range(range, emoji);
    let after = egui::text::CCursor::new(from + emoji.chars().count());
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(after)));
    state.store(ctx, field);
}
