//! What the dialogs of a bot (GEL-292) and of a webhook (GEL-337) share: the
//! name (web components/NameForm.tsx), the picture, and the one time a
//! secret shows (web components/SecretDialog.tsx).

use egui::{Id, Sense, Ui, Vec2};
use gelabber_client::ApiError;
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message, validate_name};
use crate::screens::settings::controls::{self, ImageEvent, ImageFlow};
use crate::text;
use crate::theme::{Theme, space};
use crate::widgets::crop::CropTarget;
use crate::widgets::{
    Avatar, AvatarSize, Button, ButtonVariant, FormError, Modal, TextField, copy_button, filled,
    modal,
};

/// A new picture for the server, or none.
pub(super) enum PictureChange {
    Upload(Vec<u8>, &'static str),
    Remove,
}

/// Whose picture the row shows.
pub(super) struct Pictured<'a> {
    pub id: Uuid,
    pub name: &'a str,
    pub url: Option<&'a str>,
    /// The title of the file chooser.
    pub pick: &'a str,
}

/// The name as typed, a picture on its way through the crop dialog, and what
/// is wrong.
#[derive(Default)]
pub(super) struct Form {
    name: String,
    errors: FormErrors,
    image: Option<ImageFlow>,
}

impl Form {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Self::default()
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The crop dialog is open over the form's.
    pub fn covered(&self) -> bool {
        self.image.is_some()
    }

    pub fn failed(&mut self, error: &ApiError) {
        self.errors
            .from_failure(&Failure::from_api(error), &["name"]);
    }

    pub fn refuse(&mut self, message: &str) {
        self.errors = FormErrors {
            form: Some(message.to_owned()),
            ..FormErrors::default()
        };
    }

    /// The name to send, or `None` with the reason at its field.
    pub fn checked_name(&mut self) -> Option<String> {
        if let Some(code) = validate_name(&self.name) {
            self.errors
                .set_fields(vec![("name", field_message("name", code))]);
            return None;
        }
        self.name = self.name.trim().to_owned();
        Some(self.name.clone())
    }

    /// The picked file through the crop dialog, once it can be sent.
    pub fn picked(&mut self, ctx: &egui::Context) -> Option<PictureChange> {
        let (next, event) = self.image.take()?.step(ctx);
        self.image = next;
        match event? {
            ImageEvent::Ready(data, kind) => Some(PictureChange::Upload(data, kind)),
            ImageEvent::Failed(message) => {
                self.refuse(&message);
                None
            }
            ImageEvent::Applied => None,
        }
    }

    pub fn picture_row(
        &mut self,
        ui: &mut Ui,
        app: &AppCtx,
        of: &Pictured,
        saving: bool,
    ) -> Option<PictureChange> {
        controls::row(ui, 16.0, 64.0, |ui| {
            let (place, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
            Avatar::new(Some(of.id), of.name)
                .image(of.url, app.images)
                .size(AvatarSize::Lg)
                .paint(ui, place);
            let busy = saving || self.image.is_some();
            let upload = Button::new(texts::bots_picture_upload())
                .small()
                .pending(busy.then_some(texts::icon_uploading()));
            if ui.add(upload).clicked() && !busy {
                self.errors = FormErrors::default();
                self.image = Some(ImageFlow::pick(ui.ctx(), of.pick, CropTarget::AVATAR));
            }
            of.url?;
            let remove = Button::new(common::remove()).small().ghost().disabled(busy);
            ui.add(remove).clicked().then(|| {
                self.errors = FormErrors::default();
                PictureChange::Remove
            })
        })
    }

    /// True on Enter.
    pub fn name_field(&mut self, ui: &mut Ui, id: &str) -> bool {
        let field = TextField::new(id, &mut self.name)
            .label(texts::bots_name_label())
            .autofocus(true)
            .error(self.errors.field("name"))
            .show(ui);
        if field.response.changed() {
            self.errors.clear_field("name");
        }
        if self.errors.focus.take().is_some() {
            field.response.request_focus();
        }
        field.submitted
    }

    /// Whether `submit` and whether "Abbrechen" was clicked. `waiting`
    /// stands in `submit` while the name is saved.
    pub fn actions(&self, ui: &mut Ui, submit: &str, waiting: Option<&str>) -> (bool, bool) {
        if let Some(message) = &self.errors.form {
            ui.add(
                FormError::new(message)
                    .on(Theme::of(ui.ctx()).c.elevated)
                    .reference(self.errors.reference.as_deref()),
            );
        }
        let submit = Button::new(submit)
            .primary()
            .needs(filled(&[&self.name]))
            .pending(waiting);
        let pressed = modal::buttons(ui, submit, None);
        (
            pressed.main.clicked(),
            pressed.cancel.clicked() && waiting.is_none(),
        )
    }
}

/// The one time a secret shows. Closing it uncopied asks first.
pub(super) struct Secret {
    pub title: String,
    pub lead: &'static str,
    pub field: &'static str,
    pub copy: &'static str,
    pub value: String,
    pub copied: bool,
}

impl Secret {
    /// Draws the dialog; false once it closes.
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        let output = Modal::new("server-secret", &self.title)
            .dirty(!self.copied)
            .show(
                ctx,
                |ui| {
                    let c = Theme::of(ui.ctx()).c;
                    let width = ui.available_width();
                    let rect = controls::paragraph(ui, self.lead, text::BODY, c.text, width);
                    let read = ui.interact(rect, Id::unique("server-secret-lead"), Sense::hover());
                    crate::widgets::announce(&read, egui::Role::Label, self.lead);
                    ui.add_space(space::S4);
                    // A copy, so typing cannot change the secret.
                    let mut shown = self.value.clone();
                    TextField::new("server-secret", &mut shown)
                        .label(self.field)
                        .show(ui);
                    // Copying is what there is to do; then it is done.
                    let (copy, done) = if self.copied {
                        (ButtonVariant::Ghost, ButtonVariant::Primary)
                    } else {
                        (ButtonVariant::Primary, ButtonVariant::Ghost)
                    };
                    modal::footer(ui, |ui| {
                        let done = Button::new(texts::secret_done()).variant(done);
                        let done = ui.add(done).clicked();
                        self.copied |= copy_button(ui, self.copy, &self.value, copy);
                        done
                    })
                },
                None,
            );
        !(output.inner || output.close_requested)
    }
}
