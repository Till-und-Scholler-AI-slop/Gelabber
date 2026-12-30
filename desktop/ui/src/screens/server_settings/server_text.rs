//! A text the server itself says (web pages/ServerTextForm.tsx): its welcome
//! text (GEL-156) and its rules (GEL-160), written like a message with the
//! same suggestions, but it mentions nobody.

use std::collections::HashSet;

use egui::{Id, Sense, Stroke, StrokeKind, Ui, vec2};
use gelabber_client::{Client, OpState, ServerDetail};
use gelabber_i18n::{Text, server_settings as texts, servers};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors};
use crate::screens::chat::composer::CONTENT_MAX;
use crate::screens::chat::mentions::{self, Member};
use crate::screens::chat::message_text::{Look, MessageText};
use crate::screens::settings::controls;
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
    max: i64,
    save: fn(&Client, Uuid, String),
}

pub(super) const WELCOME: ServerText = ServerText {
    field: "welcome_text",
    label: texts::welcome_text_label,
    max: CONTENT_MAX,
    save: Client::set_welcome_text,
};

pub(super) const RULES: ServerText = ServerText {
    field: "rules_text",
    label: servers::rules_label,
    max: 4000,
    save: Client::set_rules_text,
};

#[derive(Default)]
pub(super) struct Form {
    text: MessageText,
    /// The text as it is sent, and whether something in it is wrong; from
    /// when it was last drawn.
    wire: String,
    wrong: bool,
    /// A save was refused: the field takes the focus and comes into view.
    lead: bool,
    errors: FormErrors,
    /// The draft on its way to the server.
    sent: Option<String>,
    revealed: HashSet<usize>,
}

impl Form {
    pub(super) fn unsaved(&self) -> bool {
        self.text.dirty()
    }

    pub(super) fn saving(&self) -> bool {
        self.sent.is_some()
    }

    pub(super) fn refusal(&self) -> Option<&str> {
        self.errors.form.as_deref()
    }

    pub(super) fn discard(&mut self) {
        self.text.reset();
        self.errors = FormErrors::default();
    }

    pub(super) fn save(&mut self, app: &AppCtx, server: Uuid, of: &ServerText) {
        if !self.unsaved() || self.saving() {
            return;
        }
        if self.wrong {
            self.lead = true;
            return;
        }
        self.errors = FormErrors::default();
        self.sent = self.text.typed().map(str::to_owned);
        (of.save)(app.client, server, self.wire.clone());
    }

    /// The field and its preview; `saved` is "" without a text.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut AppCtx,
        detail: &ServerDetail,
        of: &ServerText,
        saved: &str,
    ) {
        let me = app.client.with_state(|s| s.me().map(|m| m.id));
        let mut members = mentions::server_channels(detail);
        members.extend(detail.emoji.iter().map(Member::emoji));
        let look = Look {
            id: Id::unique(("server-settings", of.field)),
            field: of.field,
            label: (of.label)(),
            hint: "",
            bare: false,
            max: of.max,
            gap: space::S2,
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
        self.wrong = field.code.is_some();
        if std::mem::take(&mut self.lead)
            && let Some(response) = ui.ctx().read_response(field.id)
        {
            response.request_focus();
            ui.scroll_to_rect(response.rect, None);
        }
        // What is saved is on the page as it stands; the preview is for
        // what is being written.
        if self.unsaved() && !field.wire.is_empty() {
            self.preview(ui, app, of, detail, &field.wire);
        }
        self.wire = field.wire;
    }

    /// Takes the answer of a save.
    pub(super) fn poll(&mut self, app: &AppCtx, of: &ServerText, server: Uuid) {
        let op = format!("{}:{server}", of.field);
        match app.client.with_state(|s| s.op(&op).cloned()) {
            Some(OpState::Done) => {
                app.client.clear_op(op);
                if let Some(sent) = self.sent.take() {
                    // What was typed since stays, unsaved.
                    if self.text.typed() == Some(sent.as_str()) {
                        self.text.reset();
                    }
                    self.errors = FormErrors::default();
                }
            }
            Some(OpState::Failed(error)) => {
                app.client.clear_op(op);
                if self.sent.take().is_some() {
                    self.errors
                        .from_failure(&Failure::from_api(&error), &[of.field]);
                    self.lead = self.errors.focus.take().is_some();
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
        ui.add_space(space::S6);
        controls::paint(
            ui,
            ui.cursor().min,
            texts::server_text_preview(),
            text::UI,
            theme.c.text,
        );
        ui.add_space(layout_unit(text::UI.line_px()) + space::S2);
        let pad = vec2(13.0, 11.0);
        let width = ui.available_width();
        let laid = welcome::lay_out(ui, app, detail, wire, width - 2.0 * pad.x, &self.revealed);
        let size = vec2(width, welcome::height(&laid) + 2.0 * pad.y);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter().rect_stroke(
            rect,
            corner(theme.radius.sm),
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
