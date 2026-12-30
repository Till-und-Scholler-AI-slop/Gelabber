//! A field for a text that is written like a message, with the same
//! suggestions, and kept somewhere else (web components/MessageTextField.tsx):
//! a server's welcome text (GEL-156) and rules (GEL-160), and a channel's
//! topic (GEL-186). It mentions nobody.

use egui::{Id, Rect, Sense, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::composer;
use super::draft_look;
use super::emoji_codes::draft_to_wire;
use super::mentions::{self, Member};
use super::row::{self, EditUi, Editing, Enter};
use super::suggest::{self, Suggestions};
use super::time_dialog::{self, TimeOutcome};
use crate::images::Images;
use crate::rules::field_message;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::field::layout_unit;

#[derive(Default)]
pub struct MessageText {
    /// What was typed; `None` follows the saved text.
    draft: Option<String>,
    ui: EditUi,
    /// The field takes the keyboard back, after the time dialog.
    focus: bool,
    dirty: bool,
    suggesting: bool,
}

/// What a [`MessageText`] is for.
pub struct Look<'a> {
    pub id: Id,
    /// The API's field.
    pub field: &'static str,
    pub label: &'a str,
    pub hint: &'a str,
    /// Written where it will stand: no box, the label in it while it is
    /// empty, and the length is its caller's to show.
    pub bare: bool,
    pub max: i64,
    /// Between the label and the field.
    pub gap: f32,
    pub min_height: f32,
    /// The suggestions open under the field, where a dialog has the room;
    /// else over it.
    pub list_below: bool,
}

pub struct Shown {
    pub id: Id,
    /// What is sent, with what was typed in this frame; "" for no text.
    pub wire: String,
    /// Why `wire` cannot be sent.
    pub code: Option<&'static str>,
    pub edited: bool,
    /// How many characters `wire` has.
    pub length: usize,
}

impl MessageText {
    /// It holds something else than the saved text, as last shown.
    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// Its suggestions or its time dialog are open: Esc is theirs.
    pub fn takes_esc(&self) -> bool {
        self.suggesting || self.ui.time.is_some()
    }

    pub fn typed(&self) -> Option<&str> {
        self.draft.as_deref()
    }

    /// Puts `emoji` where the caret is.
    pub fn insert(&mut self, emoji: &str) {
        self.ui.insert(self.draft.get_or_insert_default(), emoji);
        self.focus = true;
    }

    /// Follows the saved text again.
    pub fn reset(&mut self) {
        self.draft = None;
    }

    /// The field with its label over it and its length and hint, or why it
    /// is refused, under it. `saved` is "" without a text; `members` are
    /// whom and what it can name, and `refused` the server's error.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        images: &Images,
        look: &Look,
        me: Uuid,
        members: &[Member],
        saved: &str,
        refused: Option<&str>,
    ) -> Shown {
        let mut draft = self.draft.clone().unwrap_or_else(|| {
            self.ui.picked = mentions::names_in(saved, members);
            mentions::from_wire(saved, members)
        });
        let before = draft.clone();
        self.ask_time(ui.ctx(), &mut draft);

        let c = Theme::of(ui.ctx()).c;
        let at = ui.cursor().min;
        if !look.bare {
            let (style, color) = crate::widgets::field::label_look(&Theme::of(ui.ctx()));
            controls::paint(ui, at, look.label, style, color);
            ui.add_space(layout_unit(style.line_px()) + look.gap);
        }
        let invalid = refused.is_some()
            || check(&wire(ui.ctx(), &draft, members, &self.ui), look.max).is_some();
        self.field(ui, images, look, me, members, invalid, &mut draft);
        let edited = draft != before;
        if edited {
            self.draft = Some(draft.clone());
        }

        let wire = wire(ui.ctx(), &draft, members, &self.ui);
        let code = check(&wire, look.max);
        let error = code
            .map(|code| field_message(look.field, code))
            .or_else(|| refused.filter(|_| !edited).map(str::to_owned));
        let length = wire.chars().count();
        let count = texts::directory_description_count(length, look.max as usize);
        let note = error.as_deref().unwrap_or(look.hint);
        ui.ctx().accesskit_node_builder(look.id, |node| {
            node.set_label(look.label);
            node.set_description(format!("{note} {count}"));
        });
        let width = ui.available_width();
        // The length stands at the label's end once it nears the limit.
        let long = code == Some("too_long");
        if !look.bare && length * 5 >= look.max as usize * 4 {
            let color = if long { c.danger } else { c.muted };
            let block = Block::single(ui, &count, text::META, color);
            let down = (text::UI.line_px() - block.height()) / 2.0;
            block.paint(ui.painter(), at + vec2(width - block.width(), down));
        }
        if !note.is_empty() {
            ui.add_space(space::S1_5);
            let color = if error.is_some() { c.danger } else { c.muted };
            controls::paragraph(ui, note, text::META, color, width);
        }
        self.dirty = self.draft.is_some() && wire != mentions::emoji_of_today(saved, members);
        Shown {
            id: look.id,
            wire,
            code,
            edited,
            length,
        }
    }

    /// The dialog for a time to insert (GEL-338).
    fn ask_time(&mut self, ctx: &egui::Context, draft: &mut String) {
        let Some(dialog) = &mut self.ui.time else {
            return;
        };
        match time_dialog::show(ctx, dialog) {
            TimeOutcome::Open => return,
            TimeOutcome::Close => self.ui.time = None,
            TimeOutcome::Insert(token) => self.ui.insert_time(draft, &token),
        }
        self.focus = true;
    }

    /// The field with its suggestions over what is around it: in the page,
    /// the list would move "Speichern" away under the click that closes it.
    #[allow(clippy::too_many_arguments)]
    fn field(
        &mut self,
        ui: &mut Ui,
        images: &Images,
        look: &Look,
        me: Uuid,
        members: &[Member],
        invalid: bool,
        draft: &mut String,
    ) {
        let source = suggest::Source {
            mentionable: members,
            me,
            keywords: false,
            commands: None,
        };
        let list = self.ui.suggestions(ui.ctx(), draft, &source);
        self.suggesting = !list.is_empty();
        let picked = self.ui.picked.clone();
        let names = draft_look::Names {
            members,
            picked: &picked,
            keywords: false,
        };
        let width = ui.available_width();
        let height = row::edit_field_height(ui, names.of(draft), width).max(look.min_height);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let mut above = Suggestions::default();
        if look.list_below {
            self.list_below(ui, images, look, me, rect, &list, draft);
        } else {
            let place = pos2(
                rect.left(),
                rect.top() - row::list_space(ui.ctx(), list.len()),
            );
            if self.suggesting {
                list_box(
                    ui,
                    Rect::from_min_size(place, list_size(ui.ctx(), width, &list)),
                );
            }
            above = list;
        }
        // Apart from the page, which it would widen by its padding.
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        row::edit_field(
            &mut child,
            images,
            look.id,
            rect,
            &above,
            invalid,
            me,
            Editing {
                draft,
                autofocus: std::mem::take(&mut self.focus),
                ui: &mut self.ui,
                enter: Enter::Breaks,
                bare: look.bare.then_some(look.label),
            },
            names,
        );
    }

    /// The suggestions under the field at `field`, over what follows it.
    #[allow(clippy::too_many_arguments)]
    fn list_below(
        &mut self,
        ui: &Ui,
        images: &Images,
        look: &Look,
        me: Uuid,
        field: Rect,
        list: &Suggestions,
        draft: &mut String,
    ) {
        if list.is_empty() {
            return;
        }
        let place = field.left_bottom() + vec2(0.0, 6.0);
        let rect = Rect::from_min_size(place, list_size(ui.ctx(), field.width(), list));
        egui::Area::new(look.id.with("suggestions"))
            .order(egui::Order::Foreground)
            .fixed_pos(place)
            .fade_in(false)
            .show(ui.ctx(), |ui| {
                ui.allocate_rect(rect, Sense::hover());
                crate::theme::on_page(&ui.ctx().clone(), || {
                    let theme = Theme::of(ui.ctx());
                    crate::widgets::float::frame(ui.painter(), &theme, rect, 1.0);
                    let ground = theme.c.elevated;
                    self.ui
                        .show_list(ui, images, look.id, rect, ground, list, draft, me);
                });
            });
    }
}

fn list_size(ctx: &egui::Context, width: f32, list: &Suggestions) -> Vec2 {
    vec2(width, row::list_height(ctx, list.len()))
}

fn list_box(ui: &Ui, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let round = corner(theme.radius.sm);
    ui.painter().add(theme.shadow_1.as_shape(rect, round));
    ui.painter().rect(
        rect,
        round,
        theme.c.elevated,
        crate::widgets::line(ui.ctx(), theme.c.border),
        StrokeKind::Inside,
    );
}

/// What `draft` is saved as.
fn wire(ctx: &egui::Context, draft: &str, members: &[Member], ui: &EditUi) -> String {
    draft_to_wire(ctx, draft, members, &ui.picked)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_owned()
}

/// Why `wire` cannot be saved; an empty one removes the text.
fn check(wire: &str, max: i64) -> Option<&'static str> {
    composer::validate_text(wire, max).filter(|_| !wire.is_empty())
}
