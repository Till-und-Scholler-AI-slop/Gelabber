//! The part "Tags" of a forum's dialog (GEL-272, web ForumTagsField.tsx).
//! The changes go with the dialog's others, so "Abbrechen" leaves the tags
//! as they are.

use egui::{Rect, Role, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{
    Channel, FORUM_TAG_NAME_MAX, FORUM_TAGS_MAX, ForumTag, ForumTagChanges, ForumTagPatch,
};
use gelabber_i18n::forums as texts;
use uuid::Uuid;

use super::status_editor::{self, EmojiButton};
use crate::icons::Icon;
use crate::images::Images;
use crate::screens::settings::controls;
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, IconButton, TextField, announce};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    /// Tells the rows apart, as new ones have no `id`.
    key: usize,
    id: Option<Uuid>,
    name: String,
    /// "" for none.
    emoji: String,
}

impl Row {
    /// A new row without a name or an emoji was never filled in.
    fn counts(&self) -> bool {
        self.id.is_some() || !self.name.trim().is_empty() || !self.emoji.is_empty()
    }
}

/// A forum's tags in its dialog, and whether a new post needs one.
#[derive(Default)]
pub struct TagsEdit {
    saved: Vec<ForumTag>,
    initial: Vec<Row>,
    rows: Vec<Row>,
    next_key: usize,
    pub require: bool,
    initial_require: bool,
    /// The dialog was submitted: the rows say what is wrong.
    checked: bool,
    /// The row just added takes the focus.
    added: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Issue {
    Required,
    Taken,
}

impl TagsEdit {
    /// The tags of `source`; those of a copy are all new.
    pub fn of(source: Option<&Channel>, copy: bool) -> Self {
        let tags = source.map(|c| c.tags.clone()).unwrap_or_default();
        let rows: Vec<Row> = tags
            .iter()
            .enumerate()
            .map(|(key, tag)| Row {
                key,
                id: (!copy).then_some(tag.id),
                name: tag.name.clone(),
                emoji: tag.emoji.clone().unwrap_or_default(),
            })
            .collect();
        let require = source.is_some_and(|c| c.require_tag);
        Self {
            next_key: rows.len(),
            initial: rows.clone(),
            rows,
            saved: if copy { Vec::new() } else { tags },
            require,
            initial_require: require,
            ..Self::default()
        }
    }

    pub fn dirty(&self) -> bool {
        self.rows != self.initial || self.require != self.initial_require
    }

    /// The switch, if it changed.
    pub fn require_patch(&self) -> Option<bool> {
        (self.require != self.initial_require).then_some(self.require)
    }

    /// Whether the rows can be saved; the ones that cannot say why from now
    /// on.
    pub fn check(&mut self) -> bool {
        self.checked = true;
        self.rows.iter().all(|row| self.issue(row).is_none())
    }

    fn issue(&self, row: &Row) -> Option<Issue> {
        if !row.counts() {
            return None;
        }
        let name = row.name.trim().to_lowercase();
        if name.is_empty() {
            return Some(Issue::Required);
        }
        let first = self
            .rows
            .iter()
            .find(|other| other.name.trim().to_lowercase() == name);
        first
            .is_some_and(|first| first.key != row.key)
            .then_some(Issue::Taken)
    }

    pub fn changes(&self) -> ForumTagChanges {
        let mut changes = ForumTagChanges::default();
        for tag in &self.saved {
            if !self.rows.iter().any(|row| row.id == Some(tag.id)) {
                changes.remove.push(tag.id);
            }
        }
        for row in self.rows.iter().filter(|row| row.counts()) {
            let name = row.name.trim();
            match self.saved.iter().find(|tag| Some(tag.id) == row.id) {
                Some(tag) => {
                    let emoji = tag.emoji.as_deref().unwrap_or_default();
                    let patch = ForumTagPatch {
                        name: (name != tag.name).then(|| name.to_owned()),
                        emoji: (row.emoji != emoji).then(|| row.emoji.clone()),
                    };
                    if patch != ForumTagPatch::default() {
                        changes.update.push((tag.id, patch));
                    }
                }
                None => {
                    let emoji = Some(row.emoji.clone()).filter(|e| !e.is_empty());
                    changes.create.push((name.to_owned(), emoji));
                }
            }
        }
        changes
    }

    fn field(row: &Row) -> String {
        format!("forum-tag-{}", row.key)
    }

    /// An emoji picker is open over the dialog.
    pub fn picking(&self, ctx: &egui::Context) -> bool {
        self.rows
            .iter()
            .any(|row| status_editor::busy(ctx, &Self::field(row)))
    }

    /// Esc closes the open picker, and only that.
    pub fn takes_escape(&self, ctx: &egui::Context) -> bool {
        self.rows
            .iter()
            .any(|row| status_editor::takes_escape(ctx, &Self::field(row)))
    }

    pub fn show(&mut self, ui: &mut Ui, me: Uuid, images: &Images) {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            text::label(ui, texts::tags_label(), text::UI, c.text);
            let hint = texts::tags_hint(FORUM_TAGS_MAX);
            text::label(ui, &hint, text::META, c.muted);
            ui.add_space(2.0);
            let issues: Vec<_> = self.rows.iter().map(|row| self.issue(row)).collect();
            let last = self.rows.len().saturating_sub(1);
            let added = std::mem::take(&mut self.added);
            let mut removed = None;
            for (i, (row, issue)) in self.rows.iter_mut().zip(issues).enumerate() {
                let issue = issue.filter(|_| self.checked);
                if tag_row(ui, me, images, row, issue, added && i == last) {
                    removed = Some(i);
                }
            }
            if let Some(i) = removed {
                self.rows.remove(i);
            }
            let full = self.rows.len() >= FORUM_TAGS_MAX;
            let add = Button::new(texts::tags_add())
                .icon(Icon::Plus)
                .small()
                .disabled(full);
            if ui.add(add).clicked() && !full {
                self.rows.push(Row {
                    key: self.next_key,
                    id: None,
                    name: String::new(),
                    emoji: String::new(),
                });
                self.next_key += 1;
                self.added = true;
            }
            controls::switch_row_open(
                ui,
                "forum-tags-require",
                texts::tags_require(),
                None,
                &mut self.require,
                false,
            );
        });
    }
}

/// The emoji, the name and "entfernen"; true when that was pressed.
fn tag_row(
    ui: &mut Ui,
    me: Uuid,
    images: &Images,
    row: &mut Row,
    issue: Option<Issue>,
    focus: bool,
) -> bool {
    const HEIGHT: f32 = 37.0;
    const GAP: f32 = 8.0;
    let c = Theme::of(ui.ctx()).c;
    let field = TagsEdit::field(row);
    let at = ui.cursor().min;
    let width = ui.available_width();
    let button = Rect::from_min_size(at, Vec2::splat(HEIGHT));
    let looks = EmojiButton {
        field: &field,
        title: texts::tags_emoji(),
        choose: texts::tags_emoji(),
        change: texts::tags_emoji(),
    };
    status_editor::emoji_field(ui, &looks, button, me, images, &mut row.emoji);
    let place = Rect::from_min_max(
        pos2(button.right() + GAP, at.y),
        pos2(at.x + width - GAP - 32.0, f32::INFINITY),
    );
    let error = issue.map(|issue| match issue {
        Issue::Required => texts::tags_name_required(),
        Issue::Taken => texts::tags_name_taken(),
    });
    let mut name_ui = ui.new_child(UiBuilder::new().max_rect(place));
    TextField::new(&field, &mut row.name)
        .name(texts::tags_name())
        .char_limit(FORUM_TAG_NAME_MAX)
        .autofocus(focus)
        .invalid(error.is_some())
        .show(&mut name_ui);
    let name = row.name.trim();
    let label = if name.is_empty() {
        texts::tags_remove_empty().to_owned()
    } else {
        texts::tags_remove(name)
    };
    let remove = Rect::from_min_size(
        pos2(at.x + width - 32.0, at.y + (HEIGHT - 32.0) / 2.0),
        Vec2::splat(32.0),
    );
    let remove = ui.add(
        IconButton::new(Icon::Trash, &label)
            .icon_size(16.0)
            .at(remove),
    );
    ui.advance_cursor_after_rect(Rect::from_min_size(at, vec2(width, HEIGHT)));
    if let Some(error) = error {
        let response = text::label(ui, error, text::META, c.danger);
        announce(&response, Role::Alert, error);
    }
    remove.clicked()
}
