//! Sicherheit → "Angemeldet als" (account/EmailRow.tsx, GEL-273): the
//! address masked until "Anzeigen", and "E-Mail ändern" with its dialog.
//! With account mail a link goes to the new address, which the web page
//! `/confirm-email` confirms; the app has no page for it. Without, the
//! dialog shows the new address in full once more before it sends, since
//! no mail would catch a typo, and the address changes at once.

use egui::{Sense, Ui, vec2};
use gelabber_client::{EmailChange, SignInMethods, User, mask_email};
use gelabber_i18n::{auth, common, settings as texts};

use super::controls;
use super::sign_in::{
    Request, confirm_flow, dialog_error, reauth_note, sign_in_provider, signed_in_afresh,
};
use super::two_factor::{StepUpCode, actions, lead};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message, validate_email};
use crate::screens::auth::oidc::{self, Flow, poll_flow};
use crate::task::{Pending, poll};
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, Modal, TextField};

/// The gap of the dialog's column.
const GAP: f32 = 20.0;

/// The line's state for one visit: the address is masked again on the next.
#[derive(Default)]
pub(super) struct EmailRow {
    shown: bool,
    dialog: Option<Dialog>,
}

#[derive(Default)]
struct Dialog {
    email: String,
    current: String,
    code: StepUpCode,
    errors: FormErrors,
    step: Step,
    /// The address the person already checked, so a code asked afterwards
    /// does not show it a second time.
    checked: Option<String>,
    request: Request<EmailChange>,
    /// The API wants a fresh sign-in first: "Mit … bestätigen".
    reauth: bool,
    confirm: Option<Flow>,
}

#[derive(Default)]
enum Step {
    #[default]
    Form,
    /// Without account mail: the new address in full, before it is sent.
    Check,
    /// With account mail: where the link went.
    Sent(String),
    /// Without: the account's address now.
    Changed(String),
}

const ORDER: [&str; 3] = ["email", "current_password", "code"];

/// `.settings-hint` with the `<b>` piece of `template` filled with
/// `email`, so the address cannot add tags; wrapped to `width` if given.
/// Screen readers read it out.
fn tagged(ui: &mut Ui, template: &str, email: &str, width: Option<f32>) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let mut rich = text::Rich::new(controls::HINT);
    let mut said = String::new();
    for piece in gelabber_i18n::pieces(template) {
        let shown = piece.text.replace("{email}", email);
        said.push_str(&shown);
        rich = match piece.tag {
            Some(_) => rich.push(&shown, controls::HINT.weight(600.0), theme.c.text),
            None => rich.push(&shown, controls::HINT, theme.c.muted),
        };
    }
    if let Some(width) = width {
        rich = rich.wrap(width);
    }
    let block = rich.layout(ui);
    // Beside the line's 32px buttons, centred on them.
    let height = if width.is_some() {
        block.height()
    } else {
        block.height().max(32.0)
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(width.unwrap_or(block.width()), height), Sense::hover());
    block.paint(
        ui.painter(),
        rect.left_top() + vec2(0.0, (height - block.height()) / 2.0),
    );
    crate::widgets::announce(&response, egui::Role::Label, &said);
    response
}

/// "Angemeldet als l•••@example.test", "Anzeigen" and "E-Mail ändern".
/// `methods`: the account's sign-in methods once known. True when they
/// have to be read again (a recovery code was used).
pub(super) fn line(
    ui: &mut Ui,
    app: &mut AppCtx,
    row: &mut EmailRow,
    user: &User,
    methods: Option<&SignInMethods>,
) -> bool {
    let address = if row.shown {
        user.email.clone()
    } else {
        mask_email(&user.email)
    };
    // A server before v0.22 has no address change (`404`) and leaves
    // `two_factor` out of `/auth/methods`: no button until the methods say
    // otherwise. Remove in v0.23.
    let offered = methods.is_some_and(|m| m.two_factor.is_some());
    let mut toggle = false;
    let mut change = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        tagged(ui, texts::security_signed_in_as(), &address, None);
        let label = if row.shown {
            texts::security_email_hide()
        } else {
            texts::security_email_show()
        };
        let shown = ui.add(Button::new(label).small().ghost());
        // `aria-pressed`, as the password field's eye.
        shown
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, row.shown, label));
        toggle = shown.clicked();
        if offered {
            // In line with the buttons of the rows below.
            let button = Button::new(texts::security_email_change()).small();
            let rest = ui.available_width() - button.natural_width(ui);
            ui.add_space(rest.max(0.0));
            change = ui.add(button).clicked();
        }
    });
    if toggle {
        row.shown = !row.shown;
    }
    if change && row.dialog.is_none() {
        row.dialog = Some(Dialog {
            code: StepUpCode::new(methods),
            ..Dialog::default()
        });
    }
    let mut stale = false;
    if let Some(dialog) = &mut row.dialog {
        let (open, used_code) = show_dialog(ui, app, dialog, methods);
        stale = used_code;
        if !open {
            row.dialog = None;
        }
    }
    stale
}

/// The dialog's frame: whether it is still open, and whether a code went
/// through with a change.
fn show_dialog(
    ui: &mut Ui,
    app: &mut AppCtx,
    d: &mut Dialog,
    methods: Option<&SignInMethods>,
) -> (bool, bool) {
    let mut used_code = false;
    if let Some(result) = poll(&mut d.request) {
        match result {
            Ok(change) => {
                // A recovery code may have been used up.
                used_code = d.code.sent().is_some();
                d.current.clear();
                d.code = StepUpCode::default();
                d.step = match change {
                    EmailChange::ConfirmationSent => Step::Sent(d.email.trim().to_owned()),
                    EmailChange::Changed(user) => {
                        super::adopt_user(app, &user);
                        let email = user.email.clone();
                        app.client.adopt_me(*user);
                        Step::Changed(email)
                    }
                };
            }
            Err(e) => {
                let failure = Failure::from_api(&e);
                d.step = Step::Form;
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
            Err(error) => oidc::fail(&mut d.errors, &error, &["email"]),
        }
    }
    // Until the methods are known, as most accounts are: with a password.
    let has_password = methods.is_none_or(|m| m.password);
    let provider = methods.and_then(sign_in_provider);
    let mail = app.account_mail == Some(true);
    let sending = d.request.is_some();
    let address = d.email.trim().to_owned();
    let confirm_label = d.confirm.as_ref().map(Flow::label);
    let ctx = ui.ctx().clone();
    let (mut reauth, mut back) = (false, false);
    let done = matches!(d.step, Step::Sent(_) | Step::Changed(_));
    let dirty = !done && (!d.email.is_empty() || !d.current.is_empty() || d.code.is_dirty());
    let pending = sending.then_some(if mail {
        auth::page_sending()
    } else {
        texts::security_changing()
    });
    let output = Modal::new("change-email", texts::security_email_title())
        .dirty(dirty)
        .show(
            &ctx,
            |ui| {
                let (template, email) = match &d.step {
                    Step::Sent(email) => (texts::security_email_sent(), email),
                    Step::Changed(email) => (texts::security_email_changed(), email),
                    Step::Check => {
                        lead(ui, texts::security_email_check_lead());
                        let theme = Theme::of(ui.ctx());
                        let style = controls::HINT.weight(600.0);
                        let width = ui.available_width();
                        let rect = controls::paragraph(ui, &address, style, theme.c.text, width);
                        let response =
                            ui.interact(rect, ui.scope_id().with("checked"), Sense::hover());
                        crate::widgets::announce(&response, egui::Role::Label, &address);
                        ui.add_space(GAP);
                        dialog_error(ui, &d.errors);
                        let mut sure = false;
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 36.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let submit = Button::new(texts::security_email_submit());
                                sure = ui.add(submit.primary().pending(pending)).clicked();
                                back = ui.add(Button::new(common::back()).ghost()).clicked();
                            },
                        );
                        return (false, sure);
                    }
                    Step::Form => {
                        if mail {
                            lead(ui, texts::security_email_lead_mail());
                        }
                        let field = TextField::new("new_email", &mut d.email)
                            .label(texts::security_email_new())
                            .autofocus(true)
                            .error(d.errors.field("email"))
                            .show(ui);
                        if field.response.changed() {
                            d.errors.clear_field("email");
                        }
                        ui.add_space(GAP);
                        let mut submitted = field.submitted;
                        if has_password {
                            let current = TextField::new("email_current_password", &mut d.current)
                                .label(texts::security_current_password())
                                .password()
                                .error(d.errors.field("current_password"))
                                .show(ui);
                            if current.response.changed() {
                                d.errors.clear_field("current_password");
                            }
                            submitted |= current.submitted;
                            ui.add_space(GAP);
                        }
                        submitted |= d.code.show(ui, &mut d.errors);
                        if d.reauth {
                            reauth = reauth_note(ui, provider.as_ref(), confirm_label.as_deref());
                            ui.add_space(GAP);
                        }
                        dialog_error(ui, &d.errors);
                        let label = if mail {
                            texts::security_email_send_link()
                        } else if d.checked.as_deref() == Some(address.as_str()) {
                            texts::security_email_submit()
                        } else {
                            common::next()
                        };
                        let (cancel, clicked) = actions(ui, label, pending, &d.errors);
                        return (cancel, clicked || submitted);
                    }
                };
                ui.add_space(4.0);
                let width = ui.available_width();
                tagged(ui, template, email, Some(width));
                ui.add_space(GAP);
                let mut close = false;
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 36.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| close = ui.add(Button::new(common::close()).primary()).clicked(),
                );
                (close, false)
            },
            None,
        );
    let (close, submit) = output.inner;
    if close || output.close_requested {
        return (false, used_code);
    }
    if back && !sending {
        d.step = Step::Form;
    }
    if reauth && d.confirm.is_none() && provider.is_some() {
        d.errors = FormErrors::default();
        d.confirm = confirm_flow(&ctx, app, provider.as_ref());
    }
    if submit && !sending && d.errors.cooldown() == 0 {
        submit_step(app, d, has_password, mail);
    }
    d.errors.focus = None;
    (true, used_code)
}

/// The submit of the form or of the check: the form checked, then without
/// account mail the address in full once, then the request.
fn submit_step(app: &AppCtx, d: &mut Dialog, has_password: bool, mail: bool) {
    let address = d.email.trim().to_owned();
    if matches!(d.step, Step::Check) {
        d.checked = Some(address.clone());
    } else {
        let mut fields = Vec::new();
        if let Some(code) = validate_email(&d.email) {
            fields.push(("email", field_message("email", code)));
        }
        if has_password && d.current.is_empty() {
            fields.push((
                "current_password",
                field_message("current_password", "required"),
            ));
        }
        fields.extend(d.code.missing());
        if !fields.is_empty() {
            d.errors.set_fields(fields);
            return;
        }
        if !mail && d.checked.as_deref() != Some(address.as_str()) {
            d.errors = FormErrors::default();
            d.step = Step::Check;
            return;
        }
    }
    d.errors = FormErrors::default();
    let http = app.client.http().clone();
    let current = if has_password {
        d.current.clone()
    } else {
        String::new()
    };
    let code = d.code.sent();
    d.request = Some(Pending::spawn(app.client, async move {
        http.change_email(&address, &current, code.as_deref()).await
    }));
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, Reply, click_last, click_role, launcher, launcher_with, lena, wait_for_label,
        wait_for_text, wait_until, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::{painted, type_into, wait_for_painted};

    type App = egui_kittest::Harness<'static, crate::Launcher>;
    /// The bodies of `POST /auth/email`, in order.
    type Sent = Arc<Mutex<Vec<Value>>>;

    const PASSWORD: &str = "parity-pass-123";
    const NEW: &str = "neu@example.test";

    /// What the stand-in's `POST /auth/email` answers.
    #[derive(Clone, Copy)]
    enum Instance {
        /// `202`: a link went out.
        Mail,
        /// `200` with the changed user.
        NoMail,
        /// A v0.21 server: `/auth/methods` without `two_factor`, and no
        /// `POST /auth/email` (`404`). Remove in v0.23.
        V021,
    }

    fn refused(status: u16, error: &str, fields: Value) -> Reply {
        Reply::status(
            status,
            json!({"error": error, "message": "x", "fields": fields}),
        )
    }

    /// The account has a password (`parity-pass-123`); with `two_factor`
    /// the server asks for a code (`123456`) the page did not know of.
    /// `lena@example.test` is her own address, `taken@example.test`
    /// another account's.
    fn server(instance: Instance, two_factor: bool) -> (FakeApi, Sent) {
        let sent: Sent = Arc::default();
        let seen = sent.clone();
        let api = FakeApi::start(true, move |method, at, body| {
            let body: Value = serde_json::from_str(body).unwrap_or_default();
            match (method, at) {
                ("GET", "/auth/mail") => {
                    return Some(Reply::json(
                        json!({"enabled": matches!(instance, Instance::Mail)}),
                    ));
                }
                ("GET", "/auth/methods") if matches!(instance, Instance::V021) => {
                    return Some(Reply::json(json!({"password": true, "providers": []})));
                }
                ("GET", "/auth/methods") => {
                    return Some(Reply::json(json!({
                        "password": true,
                        "providers": [],
                        "two_factor": {"available": false, "since": null, "recovery_codes_left": 0},
                    })));
                }
                ("POST", "/auth/email") if matches!(instance, Instance::V021) => {
                    return Some(refused(404, "not_found", json!({})));
                }
                ("POST", "/auth/email") => {}
                _ => return workspace(method, at),
            }
            seen.lock().push(body.clone());
            let email = body["email"].as_str().unwrap_or_default();
            Some(if body["current_password"] != PASSWORD {
                refused(
                    422,
                    "validation_failed",
                    json!({"current_password": "wrong"}),
                )
            } else if email == "lena@example.test" {
                refused(422, "validation_failed", json!({"email": "unchanged"}))
            } else if two_factor && body["code"] != "123456" {
                refused(422, "validation_failed", json!({"code": "required"}))
            } else {
                match instance {
                    Instance::Mail | Instance::V021 => {
                        Reply::status(202, json!({"confirmation_sent": true}))
                    }
                    Instance::NoMail if email == "taken@example.test" => {
                        refused(409, "email_taken", json!({"email": "taken"}))
                    }
                    Instance::NoMail => {
                        let mut user = lena();
                        user["email"] = email.into();
                        Reply::json(json!({"user": user}))
                    }
                }
            })
        });
        (api, sent)
    }

    fn security(api: &FakeApi) -> App {
        let mut h = launcher(api, super::super::sign_in::SECURITY_PATH);
        wait_for_label(&mut h, "Zum Anmelden mit deiner E-Mail-Adresse.");
        h
    }

    /// Opens the dialog and fills it in.
    fn change_to(h: &mut App, email: &str) {
        click_role(h, Role::Button, "E-Mail ändern");
        wait_for_label(h, "Neue E-Mail-Adresse");
        type_into(h, "Neue E-Mail-Adresse", email);
        type_into(h, "Aktuelles Passwort", PASSWORD);
    }

    fn toggled(h: &App, label: &str) -> Option<Toggled> {
        h.get_by_role_and_label(Role::Button, label)
            .accesskit_node()
            .toggled()
    }

    /// The address shows masked; "Anzeigen" shows it in full, announced as
    /// pressed, until "Verbergen".
    #[test]
    fn the_address_is_masked_until_shown() {
        let _config = TempConfig::new("email-masked");
        let (api, _) = server(Instance::Mail, false);
        let mut h = security(&api);
        h.get_by_label("Angemeldet als l•••@example.test");
        assert!(!painted(&h, "lena@example.test"));
        assert_eq!(toggled(&h, "Anzeigen"), Some(Toggled::False));

        click_role(&mut h, Role::Button, "Anzeigen");
        wait_for_label(&mut h, "Angemeldet als lena@example.test");
        assert!(painted(&h, "lena@example.test"));
        assert_eq!(toggled(&h, "Verbergen"), Some(Toggled::True));

        click_role(&mut h, Role::Button, "Verbergen");
        wait_for_label(&mut h, "Angemeldet als l•••@example.test");
        assert!(!painted(&h, "lena@example.test"));
    }

    /// A v0.21 server has no address change: the address still shows
    /// masked, but there is no "E-Mail ändern". Remove in v0.23.
    #[test]
    fn a_server_before_v0_22_offers_no_change() {
        let _config = TempConfig::new("email-v021");
        let (api, sent) = server(Instance::V021, false);
        let h = security(&api);
        h.get_by_label("Angemeldet als l•••@example.test");
        h.get_by_role_and_label(Role::Button, "Anzeigen");
        assert!(
            h.query_by_role_and_label(Role::Button, "E-Mail ändern")
                .is_none()
        );
        assert!(sent.lock().is_empty());
    }

    /// With account mail the dialog sends the address and the password and
    /// says where the link went; the address stays until it is opened.
    #[test]
    fn with_mail_a_link_goes_to_the_new_address() {
        let _config = TempConfig::new("email-mail");
        let (api, sent) = server(Instance::Mail, false);
        let mut h = security(&api);
        change_to(&mut h, NEW);
        click_role(&mut h, Role::Button, "Link senden");
        wait_for_text(
            &mut h,
            "Wir haben einen Link an neu@example.test geschickt. Er gilt 24 Stunden.",
        );
        assert_eq!(
            *sent.lock(),
            vec![json!({"email": NEW, "current_password": PASSWORD})]
        );
        // The dialog's button, not its corner's.
        click_last(&mut h, Role::Button, "Schließen");
        wait_for_label(&mut h, "Angemeldet als l•••@example.test");
        assert!(h.query_by_label("Neue E-Mail-Adresse").is_none());
    }

    /// Without account mail the new address shows in full once more and
    /// is sent only then; the account has it at once.
    #[test]
    fn without_mail_the_new_address_is_checked_first() {
        let _config = TempConfig::new("email-no-mail");
        let (api, sent) = server(Instance::NoMail, false);
        let client = gelabber_client::Client::new(&api.origin).expect("client");
        let mut h = launcher_with(&api, client.clone(), super::super::sign_in::SECURITY_PATH);
        wait_for_label(&mut h, "Zum Anmelden mit deiner E-Mail-Adresse.");
        change_to(&mut h, NEW);
        click_role(&mut h, Role::Button, "Weiter");
        wait_for_text(&mut h, "Dieser Server verschickt keine E-Mails");
        h.get_by_label(NEW);
        assert!(sent.lock().is_empty(), "nothing is sent before");
        // "Zurück" keeps what was typed.
        click_role(&mut h, Role::Button, "Zurück");
        wait_for_label(&mut h, "Neue E-Mail-Adresse");
        click_role(&mut h, Role::Button, "Weiter");
        click_role(&mut h, Role::Button, "Adresse ändern");
        wait_for_text(&mut h, "Deine E-Mail-Adresse ist jetzt neu@example.test.");
        assert_eq!(
            *sent.lock(),
            vec![json!({"email": NEW, "current_password": PASSWORD})]
        );
        // The dialog's button, not its corner's.
        click_last(&mut h, Role::Button, "Schließen");
        wait_for_label(&mut h, "Angemeldet als n•••@example.test");
        let me = client.with_state(|s| s.me().map(|m| m.email.clone()));
        assert_eq!(me.as_deref(), Some(NEW));
    }

    /// A server that asks for a code gets the field, and the code is sent.
    #[test]
    fn a_code_is_asked_for_when_the_server_wants_one() {
        let _config = TempConfig::new("email-code");
        let (api, sent) = server(Instance::Mail, true);
        let mut h = security(&api);
        change_to(&mut h, NEW);
        assert!(h.query_by_label("Code aus der Authenticator-App").is_none());
        click_role(&mut h, Role::Button, "Link senden");
        wait_for_label(&mut h, "Code aus der Authenticator-App");
        type_into(&mut h, "Code aus der Authenticator-App", "123456");
        click_role(&mut h, Role::Button, "Link senden");
        wait_for_text(
            &mut h,
            "Wir haben einen Link an neu@example.test geschickt.",
        );
        assert_eq!(
            sent.lock()[1],
            json!({"email": NEW, "current_password": PASSWORD, "code": "123456"})
        );
    }

    /// Her own address and another account's are said at the field; the
    /// address checked once is not shown again.
    #[test]
    fn an_unchanged_or_taken_address_is_said_at_the_field() {
        let _config = TempConfig::new("email-refused");
        let (api, sent) = server(Instance::NoMail, false);
        let mut h = security(&api);
        change_to(&mut h, "lena@example.test");
        click_role(&mut h, Role::Button, "Weiter");
        click_role(&mut h, Role::Button, "Adresse ändern");
        wait_for_painted(&mut h, "Das ist schon deine E-Mail-Adresse.");

        let (api, sent_taken) = server(Instance::NoMail, false);
        let mut h = security(&api);
        change_to(&mut h, "taken@example.test");
        click_role(&mut h, Role::Button, "Weiter");
        click_role(&mut h, Role::Button, "Adresse ändern");
        wait_for_painted(&mut h, "Diese E-Mail-Adresse ist schon registriert.");
        assert!(h.query_by_label("Weiter").is_none(), "checked already");
        click_last(&mut h, Role::Button, "Adresse ändern");
        wait_until(&mut h, "sent again", |_| sent_taken.lock().len() == 2);
        assert_eq!(sent.lock().len(), 1);
    }
}
