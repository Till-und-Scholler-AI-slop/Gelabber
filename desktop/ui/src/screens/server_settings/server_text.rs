//! A text the server itself says (web pages/ServerTextForm.tsx): its welcome
//! text (GEL-156) and its rules (GEL-160), written like a message with the
//! same suggestions, but it mentions nobody.

use std::collections::HashSet;

use egui::{Id, Sense, Stroke, StrokeKind, Ui, vec2};
use gelabber_client::{Client, OpState, ServerDetail};
use gelabber_i18n::{Text, common, server_settings as texts, servers};
use uuid::Uuid;

use super::form_actions;
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors};
use crate::screens::auth::form_error;
use crate::screens::chat::composer::CONTENT_MAX;
use crate::screens::chat::mentions::{self, Member};
use crate::screens::chat::message_text::{Look, MessageText};
use crate::screens::settings::controls::{self, Status};
use crate::screens::shell::welcome;
use crate::text;
use crate::theme::{Theme, corner, space};
use crate::widgets::field::layout_unit;

/// Four lines.
const MIN_HEIGHT: f32 = 102.0;

/// One of the server's texts.
pub(super) struct ServerText {
    /// The API's field, and the key of the op that saves it.
    field: &'static str,
    label: Text,
    hint: Text,
    max: i64,
    save: fn(&Client, Uuid, String),
}

pub(super) const WELCOME: ServerText = ServerText {
    field: "welcome_text",
    label: texts::welcome_text_label,
    hint: texts::welcome_text_hint,
    max: CONTENT_MAX,
    save: Client::set_welcome_text,
};

pub(super) const RULES: ServerText = ServerText {
    field: "rules_text",
    label: servers::rules_label,
    hint: texts::rules_text_hint,
    max: 4000,
    save: Client::set_rules_text,
};

#[derive(Default)]
pub(super) struct Form {
    text: MessageText,
    errors: FormErrors,
    status: Status,
    /// The draft on its way to the server.
    sent: Option<String>,
    revealed: HashSet<usize>,
}

impl Form {
    pub(super) fn unsaved(&self) -> bool {
        self.text.dirty()
    }

    /// The field, its preview and "Speichern"; `saved` is "" without a text.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut AppCtx,
        detail: &ServerDetail,
        of: &ServerText,
        saved: &str,
    ) {
        let id = detail.server.id;
        let me = app.client.with_state(|s| s.me().map(|m| m.id));
        self.answered(ui, app, of, id);

        let mut members = mentions::server_channels(detail);
        members.extend(detail.emoji.iter().map(Member::emoji));
        let look = Look {
            id: Id::unique(("server-settings", of.field)),
            field: of.field,
            label: (of.label)(),
            hint: (of.hint)(),
            max: of.max,
            gap: space::S1_5,
            min_height: MIN_HEIGHT,
            list_below: false,
        };
        let refused = self.errors.field(of.field);
        let me = me.unwrap_or_default();
        let field = self
            .text
            .show(ui, app.images, &look, me, &members, saved, refused);
        if field.edited {
            self.errors.clear_field(of.field);
        }
        if !field.wire.is_empty() {
            self.preview(ui, app, of, detail, &field.wire);
        }

        ui.add_space(space::S5);
        form_error(ui, &self.errors);
        let unsaved = self.unsaved();
        let saving = self.sent.is_some();
        let pressed = form_actions::show(ui, unsaved, saving, &mut self.status);
        if pressed.reset {
            self.text.reset();
            self.errors = FormErrors::default();
        }
        if pressed.save && unsaved && !saving {
            if field.code.is_some() {
                ui.memory_mut(|m| m.request_focus(field.id));
            } else {
                self.status.clear();
                self.sent = self.text.typed().map(str::to_owned);
                (of.save)(app.client, id, field.wire);
            }
        }
    }

    /// Takes the answer of a save.
    fn answered(&mut self, ui: &Ui, app: &AppCtx, of: &ServerText, id: Uuid) {
        let op = format!("{}:{id}", of.field);
        match app.client.with_state(|s| s.op(&op).cloned()) {
            Some(OpState::Done) => {
                app.client.clear_op(op);
                if let Some(sent) = self.sent.take() {
                    // What was typed since stays, unsaved.
                    if self.text.typed() == Some(sent.as_str()) {
                        self.text.reset();
                    }
                    self.errors = FormErrors::default();
                    self.status.success(ui, common::saved());
                }
            }
            Some(OpState::Failed(error)) => {
                app.client.clear_op(op);
                if self.sent.take().is_some() {
                    self.errors
                        .from_failure(&Failure::from_api(&error), &[of.field]);
                    self.errors.focus = None;
                }
            }
            _ => {}
        }
    }

    fn preview(
        &mut self,
        ui: &mut Ui,
        app: &mut AppCtx,
        of: &ServerText,
        detail: &ServerDetail,
        wire: &str,
    ) {
        let theme = Theme::of(ui.ctx());
        ui.add_space(space::S5);
        controls::paint(
            ui,
            ui.cursor().min,
            texts::server_text_preview(),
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
            Id::unique(("server-text-preview", of.field)),
            true,
            None,
        );
        if let Some(action) = painted.action {
            welcome::act(ui, app, action, &mut self.revealed);
        }
    }
}
