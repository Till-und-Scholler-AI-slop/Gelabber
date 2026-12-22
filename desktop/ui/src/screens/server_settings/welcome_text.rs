//! "Willkommenstext" of Allgemein (GEL-156, web pages/WelcomeText.tsx):
//! written like a message, with the same suggestions and limit, but it
//! mentions nobody.

use std::collections::HashSet;

use egui::{Id, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{OpState, ServerDetail};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::form_actions;
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message};
use crate::screens::auth::form_error;
use crate::screens::chat::composer::{self, CONTENT_MAX};
use crate::screens::chat::emoji_codes::draft_to_wire;
use crate::screens::chat::mentions::{self, Member};
use crate::screens::chat::row::{self, EditUi, Editing, Enter};
use crate::screens::chat::time_dialog::{self, TimeOutcome};
use crate::screens::chat::{draft_look, suggest};
use crate::screens::settings::controls::{self, Status};
use crate::screens::shell::welcome;
use crate::text;
use crate::theme::{Theme, corner, space};
use crate::widgets::field::layout_unit;

/// Four lines.
const MIN_HEIGHT: f32 = 102.0;

#[derive(Default)]
pub(super) struct Form {
    /// What was typed; `None` follows the server's text.
    draft: Option<String>,
    ui: EditUi,
    /// The field takes the keyboard back, after the time dialog.
    focus: bool,
    errors: FormErrors,
    status: Status,
    /// The draft on its way to the server.
    sent: Option<String>,
    unsaved: bool,
    revealed: HashSet<usize>,
}

impl Form {
    pub(super) fn unsaved(&self) -> bool {
        self.unsaved
    }

    /// The field, its preview and "Speichern". A v0.29 server has no such
    /// text, so nothing shows (remove in v0.31).
    pub(super) fn show(&mut self, ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail) {
        let Some(saved) = &detail.welcome else {
            return;
        };
        let saved = saved.as_ref().map_or("", |w| w.text.as_str());
        let id = detail.server.id;
        let me = app.client.with_state(|s| s.me().map(|m| m.id));
        self.answered(ui, app, id);

        let mut members = mentions::server_channels(detail);
        members.extend(detail.emoji.iter().map(Member::emoji));
        let mut draft = self.draft.clone().unwrap_or_else(|| {
            self.ui.picked = mentions::names_in(saved, &members);
            mentions::from_wire(saved, &members)
        });
        let before = draft.clone();
        self.ask_time(ui.ctx(), &mut draft);

        ui.add_space(space::S5);
        let c = Theme::of(ui.ctx()).c;
        controls::paint(
            ui,
            ui.cursor().min,
            texts::welcome_text_label(),
            text::UI,
            c.text,
        );
        ui.add_space(layout_unit(text::UI.line_px()) + space::S1_5);
        let code = check(&wire(ui.ctx(), &draft, &members, &self.ui));
        let invalid = code.is_some() || self.errors.field("welcome_text").is_some();
        let field = self.field(
            ui,
            app,
            &members,
            me.unwrap_or_default(),
            invalid,
            &mut draft,
        );
        if draft != before {
            self.errors.clear_field("welcome_text");
            self.draft = Some(draft.clone());
        }

        // The text with what was typed in this frame.
        let wire = wire(ui.ctx(), &draft, &members, &self.ui);
        let code = check(&wire);
        let error = code
            .map(|code| field_message("welcome_text", code))
            .or_else(|| self.errors.field("welcome_text").map(str::to_owned));
        let count = texts::welcome_text_count(wire.chars().count(), CONTENT_MAX as usize);
        let note = error.as_deref().unwrap_or(texts::welcome_text_hint());
        ui.ctx().accesskit_node_builder(field, |node| {
            node.set_label(texts::welcome_text_label());
            node.set_description(format!("{note} {count}"));
        });
        let width = ui.available_width();
        for (line, bad) in [
            (count.as_str(), code == Some("too_long")),
            (note, error.is_some()),
        ] {
            ui.add_space(space::S1_5);
            let color = if bad { c.danger } else { c.muted };
            controls::paragraph(ui, line, text::META, color, width);
        }
        if !wire.is_empty() {
            self.preview(ui, app, detail, &wire);
        }

        ui.add_space(space::S5);
        form_error(ui, &self.errors);
        self.unsaved = self.draft.is_some() && wire != mentions::emoji_of_today(saved, &members);
        let saving = self.sent.is_some();
        let pressed = form_actions::show(ui, self.unsaved, saving, &mut self.status);
        if pressed.reset {
            self.draft = None;
            self.errors = FormErrors::default();
        }
        if pressed.save && self.unsaved && !saving {
            if code.is_some() {
                ui.memory_mut(|m| m.request_focus(field));
            } else {
                self.status.clear();
                self.sent = Some(draft);
                app.client.set_welcome_text(id, wire);
            }
        }
    }

    /// Takes the answer of a save.
    fn answered(&mut self, ui: &Ui, app: &AppCtx, id: Uuid) {
        let op = format!("welcome_text:{id}");
        match app.client.with_state(|s| s.op(&op).cloned()) {
            Some(OpState::Done) => {
                app.client.clear_op(op);
                if let Some(sent) = self.sent.take() {
                    // What was typed since stays, unsaved.
                    self.draft.take_if(|draft| *draft == sent);
                    self.errors = FormErrors::default();
                    self.status.success(ui, common::saved());
                }
            }
            Some(OpState::Failed(error)) => {
                app.client.clear_op(op);
                if self.sent.take().is_some() {
                    self.errors
                        .from_failure(&Failure::from_api(&error), &["welcome_text"]);
                    self.errors.focus = None;
                }
            }
            _ => {}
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

    /// The field with its suggestions over the page above it: in the page,
    /// the list would move "Speichern" away under the click that closes it.
    fn field(
        &mut self,
        ui: &mut Ui,
        app: &AppCtx,
        members: &[Member],
        me: Uuid,
        invalid: bool,
        draft: &mut String,
    ) -> Id {
        let theme = Theme::of(ui.ctx());
        let source = suggest::Source {
            mentionable: members,
            me,
            keywords: false,
            commands: None,
        };
        let list = self.ui.suggestions(ui.ctx(), draft, &source);
        let picked = self.ui.picked.clone();
        let names = draft_look::Names {
            members,
            picked: &picked,
            keywords: false,
        };
        let width = ui.available_width();
        let height = row::edit_field_height(ui, names.of(draft), width).max(MIN_HEIGHT);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        if !list.is_empty() {
            let over = Rect::from_min_size(
                pos2(rect.left(), rect.top() - row::list_space(list.len())),
                vec2(width, suggest::list_height(list.len())),
            );
            let round = corner(theme.radius.md);
            ui.painter().add(theme.shadow_1.as_shape(over, round));
            ui.painter().rect(
                over,
                round,
                theme.c.elevated,
                Stroke::new(1.0, theme.c.border),
                StrokeKind::Inside,
            );
        }
        let id = Id::unique(("server-settings", "welcome-text"));
        // Apart from the page, which it would widen by its padding.
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        row::edit_field(
            &mut child,
            app.images,
            id,
            rect,
            &list,
            invalid,
            me,
            Editing {
                draft,
                autofocus: std::mem::take(&mut self.focus),
                ui: &mut self.ui,
                enter: Enter::Breaks,
            },
            names,
        );
        id
    }

    fn preview(&mut self, ui: &mut Ui, app: &mut AppCtx, detail: &ServerDetail, wire: &str) {
        let theme = Theme::of(ui.ctx());
        ui.add_space(space::S5);
        controls::paint(
            ui,
            ui.cursor().min,
            texts::welcome_text_preview(),
            text::UI,
            theme.c.text,
        );
        ui.add_space(layout_unit(text::UI.line_px()) + space::S1_5);
        let pad = vec2(13.0, 11.0);
        let width = ui.available_width();
        let laid = welcome::lay_out(ui, app, detail, wire, width - 2.0 * pad.x, &self.revealed);
        let size = vec2(width, welcome::height(&laid) + 2.0 * pad.y);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().rect_stroke(
            rect,
            corner(theme.radius.md),
            Stroke::new(1.0, theme.c.border),
            StrokeKind::Inside,
        );
        let painted = laid.paint(
            ui,
            rect.min + pad + vec2(0.0, laid.margin_top),
            Id::unique("welcome-text-preview"),
            true,
            None,
        );
        if let Some(action) = painted.action {
            welcome::act(ui, app, action, &mut self.revealed);
        }
    }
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
fn check(wire: &str) -> Option<&'static str> {
    composer::validate_content(wire).filter(|_| !wire.is_empty())
}
