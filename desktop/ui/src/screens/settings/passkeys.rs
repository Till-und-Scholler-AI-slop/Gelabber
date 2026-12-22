//! Sicherheit → Anmeldung → "Passkeys" (GEL-262): the account's passkeys
//! and security keys, each with "Entfernen". The app cannot ask an
//! authenticator for a new one, so "Im Browser hinzufügen" opens the web's
//! Sicherheit with its "Passkey hinzufügen", and the list is read again
//! when the window comes back to the front.

use egui::{Sense, Ui};
use gelabber_client::{AuthProvider, Passkey, SignInMethods};
use gelabber_i18n::settings as texts;

use super::controls::{self, RowButton, Status, action_row, section_row};
use super::section::Section;
use super::sign_in::{
    Request, SECURITY_PATH, confirm_flow, dialog_actions, dialog_error, reauth_note,
    signed_in_afresh,
};
use super::two_factor::{Change, StepUpCode};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, error_message, field_message, format_day};
use crate::screens::auth::oidc::{self, Flow, poll_flow};
use crate::task::{Pending, poll};
use crate::theme::Theme;
use crate::widgets::{Button, Modal, TextField};

/// Whether the account's only way to sign in is its one passkey: no
/// password and no connected provider (the server's `409
/// last_sign_in_method`).
pub fn last_sign_in_method(methods: &SignInMethods) -> bool {
    !methods.password
        && !methods.providers.iter().any(|p| p.connected.is_some())
        && methods.passkeys.registered.len() <= 1
}

/// The page in the browser that adds a passkey.
fn add_page(app: &AppCtx) -> String {
    app.client
        .http()
        .url(&format!("{SECURITY_PATH}?add_passkey=1"))
}

#[derive(Default)]
pub(super) struct PasskeysRow {
    status: Status,
    /// "Im Browser hinzufügen" was clicked: coming back to the window
    /// reads the list again.
    in_browser: bool,
    /// Whether the window had the focus in the last frame.
    focused: bool,
    remove: Option<RemoveDialog>,
}

/// The section's rows: the title row with "Im Browser hinzufügen", then
/// one row per passkey. Nothing while the server takes no passkeys.
pub(super) fn rows(
    ui: &mut Ui,
    app: &mut AppCtx,
    row: &mut PasskeysRow,
    methods: &SignInMethods,
    provider: Option<&AuthProvider>,
) -> Option<Change> {
    let mut change = None;
    let focused = ui.input(|i| i.focused);
    if row.in_browser && focused && !row.focused {
        change = Some(Change::Stale);
    }
    row.focused = focused;
    if !methods.passkeys.available {
        return change;
    }
    let status = row.status.current(ui);
    let clicked = section_row(
        ui,
        Section::Passkeys,
        texts::security_passkeys(),
        texts::security_passkeys_lead(),
        status.as_ref().map(|(m, t)| (m.as_str(), *t)),
        &[RowButton::new(texts::security_passkeys_add_in_browser())],
    );
    if clicked.is_some() {
        row.status.clear();
        match oidc::opener(ui.ctx())(&add_page(app)) {
            Ok(()) => row.in_browser = true,
            Err(error) => {
                tracing::warn!(%error, "passkeys: the browser did not open");
                row.status
                    .error(ui, gelabber_i18n::app::open_browser_failed());
            }
        }
    }
    let last = last_sign_in_method(methods);
    for passkey in &methods.passkeys.registered {
        let removing = row
            .remove
            .as_ref()
            .is_some_and(|d| d.passkey.id == passkey.id && d.request.is_some());
        let button = RowButton::new(texts::security_passkey_remove())
            .pending(removing.then_some(texts::security_passkey_removing()))
            .disabled_because(last.then(|| error_message("last_sign_in_method")));
        let hint = texts::security_passkey_hint(
            &format_day(passkey.created_at),
            passkey.last_used_at.map(format_day).as_deref(),
        );
        if action_row(ui, &passkey.name, &hint, None, Some(button)) && row.remove.is_none() {
            row.status.clear();
            row.remove = Some(RemoveDialog::new(passkey.clone(), methods));
        }
    }
    if let Some(dialog) = &mut row.remove {
        match remove_dialog(ui, app, dialog, methods.password, provider) {
            Next::Stay => {}
            Next::Close => row.remove = None,
            Next::Removed(methods) => {
                row.remove = None;
                row.status.success(ui, texts::security_passkey_removed());
                change = Some(Change::Methods(methods));
            }
        }
    }
    change
}

// ---------------------------------------------------------------- remove

/// "Entfernen": the question, confirmed by the password, or by the code
/// while two-factor sign-in is on. An account without either signs in
/// afresh when the server asks for it.
struct RemoveDialog {
    passkey: Passkey,
    current: String,
    code: StepUpCode,
    errors: FormErrors,
    request: Request<SignInMethods>,
    /// The API wants a fresh sign-in first: "Mit … bestätigen".
    reauth: bool,
    confirm: Option<Flow>,
}

impl RemoveDialog {
    fn new(passkey: Passkey, methods: &SignInMethods) -> Self {
        Self {
            passkey,
            current: String::new(),
            code: StepUpCode::new(Some(methods)),
            errors: FormErrors::default(),
            request: None,
            reauth: false,
            confirm: None,
        }
    }
}

enum Next {
    Stay,
    Close,
    Removed(SignInMethods),
}

const ORDER: [&str; 2] = ["current_password", "code"];

fn remove_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    d: &mut RemoveDialog,
    has_password: bool,
    provider: Option<&AuthProvider>,
) -> Next {
    if let Some(result) = poll(&mut d.request) {
        match result {
            Ok(methods) => return Next::Removed(methods),
            Err(e) => {
                let failure = Failure::from_api(&e);
                d.errors = FormErrors::default();
                if failure.code == "reauth_required" {
                    d.reauth = true;
                } else {
                    d.code.note(&failure);
                    d.errors.from_failure(&failure, &ORDER);
                }
            }
        }
    }
    if let Some(result) = poll_flow(&mut d.confirm) {
        match result {
            Ok(done) => {
                if signed_in_afresh(app, done) {
                    d.reauth = false;
                    d.errors = FormErrors::default();
                }
            }
            Err(error) => oidc::fail(&mut d.errors, &error, &ORDER),
        }
    }
    // The code stands for the owner while two-factor sign-in is on.
    let password = has_password && !d.code.is_asked();
    let ctx = ui.ctx().clone();
    let pending = d.request.is_some();
    let confirm_label = d.confirm.as_ref().map(Flow::label);
    let title = texts::security_passkey_remove_title(&d.passkey.name);
    let mut confirm = false;
    let output = Modal::new(("remove-passkey", &d.passkey.id), &title)
        .dirty(!d.current.is_empty() || d.code.is_dirty())
        .show(
            &ctx,
            |ui| {
                let theme = Theme::of(ui.ctx());
                let lead = texts::security_passkey_remove_lead();
                let rect = controls::paragraph(
                    ui,
                    lead,
                    controls::HINT,
                    theme.c.muted,
                    ui.available_width(),
                );
                let response = ui.interact(rect, ui.scope_id().with("lead"), Sense::hover());
                crate::widgets::announce(&response, egui::Role::Label, lead);
                ui.add_space(20.0);
                let mut submitted = false;
                if password {
                    let current = TextField::new("passkey_current_password", &mut d.current)
                        .label(texts::security_current_password())
                        .password()
                        .autofocus(true)
                        .error(d.errors.field("current_password"))
                        .show(ui);
                    if current.response.changed() {
                        d.errors.clear_field("current_password");
                    }
                    submitted = current.submitted;
                    ui.add_space(20.0);
                }
                submitted |= d.code.show(ui, &mut d.errors);
                if d.reauth {
                    confirm = reauth_note(ui, provider, confirm_label.as_deref());
                    ui.add_space(20.0);
                }
                dialog_error(ui, &d.errors);
                let (cancel, clicked) = dialog_actions(
                    ui,
                    Button::new(texts::security_passkey_remove())
                        .danger()
                        .pending(pending.then_some(texts::security_passkey_removing())),
                );
                (cancel, clicked || submitted)
            },
            None,
        );
    let (cancel, submit) = output.inner;
    if cancel || output.close_requested {
        return Next::Close;
    }
    if confirm && d.confirm.is_none() && provider.is_some() {
        d.errors = FormErrors::default();
        d.confirm = confirm_flow(&ctx, app, provider);
    }
    if submit && !pending {
        let mut fields = Vec::new();
        if password && d.current.is_empty() {
            fields.push((
                "current_password",
                field_message("current_password", "required"),
            ));
        }
        fields.extend(d.code.missing());
        if fields.is_empty() {
            d.errors = FormErrors::default();
            let http = app.client.http().clone();
            let id = d.passkey.id.clone();
            let current = password.then(|| d.current.clone());
            let code = d.code.sent();
            d.request = Some(Pending::spawn(app.client, async move {
                http.remove_passkey(&id, current.as_deref(), code.as_deref())
                    .await
            }));
        } else {
            d.errors.set_fields(fields);
        }
    }
    d.errors.focus = None;
    Next::Stay
}
