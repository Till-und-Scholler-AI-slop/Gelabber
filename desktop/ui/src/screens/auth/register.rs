//! `/register` (pages/RegisterPage.tsx) and its "Postfach prüfen" step.

use egui::Ui;
use gelabber_client::{ApiError, OidcPurpose, OidcStart, RegisterBody, Restore, SignIn};
use gelabber_i18n::{auth, common};
use serde_json::{Value, json};

use super::consent::Consent;
use super::registration::{
    InvitationState, invitation_param, invite_code_of, is_admission_error, shows_invitation_field,
    shows_invitation_only, validate_invitation,
};
use super::username::Username;
use super::{
    RESEND_COOLDOWN_S, Request, banner, focus_invalid, form_error, invite_banner, layout, oidc,
    oidc_error_line, restore, result_lines, result_with_strong, seconds_left,
    sign_in_code::after_sign_in, submit_after, wide_button,
};
use crate::app::{AppCtx, is_invite_redirect, with_query};
use crate::rules::{
    Failure, FormErrors, PASSWORD_MIN, failure_message, field_message, validate_email,
    validate_name, validate_password,
};
use crate::task::{Pending, poll};
use crate::theme::space;
use crate::widgets::field::field_id;
use crate::widgets::{Button, InlineStatus, StatusTone, TextField, motion};

/// What the form asks for, a small window's worth at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    /// How to sign in: the address, the password and, where one is
    /// needed, the invitation code.
    #[default]
    Account,
    /// What others see, and what an account agrees to.
    Name,
}

#[derive(Default)]
pub struct State {
    step: Step,
    pub name: String,
    pub username: Username,
    pub email: String,
    pub password: String,
    pub errors: FormErrors,
    request: Request,
    /// Set once the server mailed a confirmation link.
    mailed_to: Option<String>,
    /// The "Postfach prüfen" card's sign-in in flight, and what asked for it.
    inbox: Option<(Ask, Pending<Result<SignIn, ApiError>>)>,
    resend_until: Option<f64>,
    /// When the card last asked whether the address is confirmed.
    checked_at: Option<f64>,
    /// Whether the window had the focus in the last frame.
    focused: Option<bool>,
    status: Option<(String, StatusTone)>,
    /// "Über Google registrieren" and its flow through the system browser.
    pub provider: oidc::ProviderSignIn,
    /// The "Einladungscode" field (#517), pre-filled from `?invitation=`.
    pub invitation: String,
    /// The registration mode, the minimum age and the accepted pages
    /// (GEL-251), asked once per page.
    consent: Consent,
    /// The page was set up from its address (the code, a sign-in refusal).
    started: bool,
    /// The API (or a refused sign-in) asked for a code.
    asked: bool,
    /// A provider sign-in that found a deactivated account, held back
    /// while the page asks whether to restore it (GEL-287).
    restore: Option<(oidc::Restart, restore::Refused)>,
}

/// The fields of the first step, then those of the second.
const ACCOUNT_FIELDS: [&str; 3] = ["email", "password", "invitation"];
const ORDER: [&str; 6] = [
    "email",
    "password",
    "invitation",
    "name",
    "username",
    "age_confirmed",
];

/// The window coming back to the front asks at most this often.
pub const CHECK_EVERY_S: f64 = 10.0;

/// Why the "Postfach prüfen" card signs in: each signs in once the address
/// is confirmed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// "Link erneut senden": an unconfirmed account gets a new link.
    Resend,
    /// "Ich habe bestätigt".
    Confirmed,
    /// The window came back to the front; quiet unless it signs in.
    Focus,
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let redirect = app.nav.location().redirect();
    let param = invitation_param(app.nav.location().query("invitation")).map(str::to_owned);
    let oidc_refusal = crate::rules::oidc_error(app.nav.location().query("oidc_error"));
    if !s.started {
        s.started = true;
        s.invitation = param.clone().unwrap_or_default();
        // A refusal for want of a code brings the field up even before
        // (or without) the mode check.
        s.asked = oidc_refusal.is_some_and(is_admission_error);
        s.consent.ask(app);
    }
    s.consent.poll();
    let mode = s.consent.mode();
    let code_state = |asked| InvitationState {
        mode,
        invitation: param.as_deref(),
        redirect: redirect.as_deref(),
        asked,
    };
    if let Some(result) = poll(&mut s.request) {
        match result {
            // 202 with `user: null`: account mail is on, nobody is signed in.
            Ok(response) if response.get("user").is_none_or(Value::is_null) => {
                s.mailed_to = Some(s.email.trim().to_owned());
                s.resend_until = Some(ui.input(|i| i.time) + RESEND_COOLDOWN_S);
            }
            Ok(response) => {
                app.session.adopt(&response);
                app.nav.replace(redirect.as_deref().unwrap_or("/"));
                return;
            }
            Err(error) => {
                let mut failure = Failure::from_api(&error);
                s.consent.refused(app, &failure);
                if is_admission_error(&failure.code) {
                    if shows_invitation_field(code_state(true)) {
                        s.asked = true;
                    } else {
                        // A server invite was followed: no field to point at,
                        // so the code becomes the form's line.
                        failure.fields.remove("invitation");
                    }
                }
                s.errors.from_failure(&failure, &ORDER);
                // Back to the step whose field was refused.
                if ACCOUNT_FIELDS.iter().any(|f| s.errors.field(f).is_some()) {
                    s.step = Step::Account;
                }
            }
        }
    }
    let ask_code = shows_invitation_field(code_state(s.asked));
    let invitation_only = oidc_refusal.is_none() && shows_invitation_only(code_state(s.asked));
    if s.provider.poll(ui, app, &mut s.errors, &ORDER) {
        return;
    }
    if let Some(deactivated) = s.provider.take_deactivated() {
        s.restore = Some(deactivated);
    }
    if let Some((_, refused)) = &s.restore {
        match restore::dialog(ui.ctx(), *refused) {
            Some(restore::Answer::Restore) => {
                if let Some((restart, _)) = s.restore.take() {
                    s.provider.restart(ui.ctx(), app.client, restart);
                }
            }
            Some(restore::Answer::Cancel) => s.restore = None,
            None => {}
        }
    }
    if s.mailed_to.is_some() {
        mail_sent(ui, app, s, redirect.as_deref());
        return;
    }
    let invited = is_invite_redirect(redirect.as_deref());
    if s.step == Step::Name {
        name_step(ui, app, s, ask_code, redirect.as_deref());
        return;
    }
    frame(ui, app, Step::Account, |ui, app| {
        if invited {
            invite_banner(ui);
        }
        // A refused provider sign-in says why at the form, as on /login.
        if invitation_only {
            banner(ui, auth::register_invitation_only());
        }
        layout::heading(ui, auth::register_title());
        if layout::lead_with_link(ui, auth::register_have_account(), auth::register_sign_in()) {
            app.nav.navigate(&with_query(
                "/login",
                &[("redirect", redirect.as_deref().unwrap_or(""))],
            ));
        }
        // A new account on an invitation-only instance needs the code too.
        let typed = Some(s.invitation.trim().to_owned()).filter(|c| ask_code && !c.is_empty());
        let start = || OidcStart {
            redirect: redirect.clone(),
            invitation: typed,
            ..OidcStart::new(OidcPurpose::SignIn)
        };
        if !s.provider.show(
            ui,
            app,
            &mut s.errors,
            layout::ProviderAction::SignUp,
            start,
        ) {
            ui.add_space(space::S6);
        }
        let email = TextField::new("email", &mut s.email)
            .label(auth::field_label_email())
            .autofocus(true)
            .error(s.errors.field("email"))
            .show(ui);
        if email.response.changed() {
            s.errors.clear_field("email");
        }
        ui.add_space(space::S5);
        let hint = auth::field_error_password_too_short(PASSWORD_MIN);
        let password = TextField::new("password", &mut s.password)
            .label(auth::field_label_password())
            .password()
            .error(s.errors.field("password"))
            .hint(Some(&hint))
            .show(ui);
        if password.response.changed() {
            s.errors.clear_field("password");
        }
        ui.add_space(space::S5);
        let mut submitted = email.submitted || password.submitted;
        if ask_code {
            let invitation = TextField::new("invitation", &mut s.invitation)
                .label(auth::field_label_invitation())
                .char_limit(64)
                .error(s.errors.field("invitation"))
                .show(ui);
            if invitation.response.changed() {
                s.errors.clear_field("invitation");
            }
            submitted |= invitation.submitted;
            ui.add_space(space::S5);
        }
        if !oidc_error_line(ui, app, &s.errors) {
            form_error(ui, &s.errors);
        }
        let cooldown = s.errors.cooldown();
        submitted |= submit_after(ui, common::next(), common::next(), false, cooldown);
        if submitted && cooldown == 0 {
            let invitation = ask_code
                .then(|| validate_invitation(&s.invitation, mode, redirect.as_deref()))
                .flatten();
            let fields = invalid(&[
                ("email", validate_email(&s.email)),
                ("password", validate_password(&s.password)),
                ("invitation", invitation),
            ]);
            if fields.is_empty() {
                s.errors = FormErrors::default();
                s.provider.cancel();
                s.step = Step::Name;
                ui.ctx().request_repaint();
            } else {
                s.errors.set_fields(fields);
            }
        }
        focus_invalid(ui, &mut s.errors);
    });
}

/// The page of a step; from one to the other the contents cross over.
fn frame(ui: &mut Ui, app: &mut AppCtx, step: Step, content: impl FnOnce(&mut Ui, &mut AppCtx)) {
    let (id, at) = match step {
        Step::Account => ("register", 0),
        Step::Name => ("register-name", 1),
    };
    layout::frame(ui, app, id, |ui, app| {
        motion::steps(ui, "register", Some(at), |ui| content(ui, app));
    });
}

/// The fields that fail their check, with what each says.
fn invalid(checks: &[(&'static str, Option<&'static str>)]) -> Vec<(&'static str, String)> {
    checks
        .iter()
        .filter_map(|(field, code)| code.map(|code| (*field, account_message(field, code))))
        .collect()
}

/// [`field_message`] of an account's form, where "name" is the person's.
pub(super) fn account_message(field: &str, code: &str) -> String {
    match (field, code) {
        ("name", "required") => auth::field_error_name_required().to_owned(),
        _ => field_message(field, code),
    }
}

/// The second step: the name with a username suggested from it, and what
/// an account agrees to. It creates the account.
fn name_step(ui: &mut Ui, app: &mut AppCtx, s: &mut State, ask_code: bool, redirect: Option<&str>) {
    let pending = s.request.is_some();
    frame(ui, app, Step::Name, |ui, app| {
        layout::heading(ui, auth::register_name_title());
        ui.add_space(space::S6);
        let name = TextField::new("name", &mut s.name)
            .label(auth::field_label_name())
            .autofocus(true)
            .char_limit(64)
            .error(s.errors.field("name"))
            .show(ui);
        if name.response.changed() {
            s.errors.clear_field("name");
            s.username.follow(&s.name, &mut s.errors);
        }
        ui.add_space(space::S5);
        let username = s.username.show(ui, &mut s.errors);
        ui.add_space(space::S5);
        s.consent.show(ui, app, &mut s.errors);
        form_error(ui, &s.errors);
        let cooldown = s.errors.cooldown();
        let clicked = submit_after(
            ui,
            auth::register_submit(),
            auth::register_submitting(),
            pending,
            cooldown,
        );
        if (clicked || name.submitted || username.submitted) && !pending && cooldown == 0 {
            let fields = invalid(&[
                ("name", validate_name(&s.name)),
                ("username", crate::username::validate(&s.username.text)),
                ("age_confirmed", s.consent.check()),
            ]);
            if fields.is_empty() {
                s.errors = FormErrors::default();
                create(app, s, ask_code, redirect);
            } else {
                s.errors.set_fields(fields);
            }
        }
        focus_invalid(ui, &mut s.errors);
        ui.add_space(space::S2);
        if ui
            .add(Button::new(common::back()).ghost().fill().disabled(pending))
            .clicked()
        {
            s.errors = FormErrors::default();
            s.step = Step::Account;
            ui.ctx().request_repaint();
        }
    });
}

/// Sends the registration.
fn create(app: &AppCtx, s: &mut State, ask_code: bool, redirect: Option<&str>) {
    let http = app.client.http().clone();
    // `admissionCodes`: the typed invitation (when its field shows) and the
    // server invite of an `/invite/{code}` target.
    let body = RegisterBody {
        invitation: Some(s.invitation.trim().to_owned()).filter(|c| ask_code && !c.is_empty()),
        server_invite: invite_code_of(redirect).map(str::to_owned),
        consent: s.consent.body(app),
        ..RegisterBody::new(
            &s.email,
            &s.password,
            &s.name,
            &crate::username::normalise(&s.username.text),
        )
    };
    s.request = Some(Pending::spawn(app.client, async move {
        let response = http.register_with(&body).await?;
        if response.user.is_some() {
            // Signed in: the new session has a new CSRF token.
            return http.session().await;
        }
        Ok(json!({ "user": null }))
    }));
}

/// `MailSent`: what happens next, a resend, the check whether the address
/// is confirmed by now (the window back in front, "Ich habe bestätigt"),
/// and a way back to fix the address.
fn mail_sent(ui: &mut Ui, app: &mut AppCtx, s: &mut State, redirect: Option<&str>) {
    let now = ui.input(|i| i.time);
    let answer = s
        .inbox
        .as_ref()
        .and_then(|(ask, pending)| Some((*ask, pending.take()?)));
    if let Some((ask, result)) = answer {
        s.inbox = None;
        match result {
            Ok(sign_in) => {
                // Confirmed meanwhile, here or on another device.
                after_sign_in(app, sign_in, redirect);
                return;
            }
            Err(error) => {
                let failure = Failure::from_api(&error);
                let unconfirmed = failure.code == "email_unverified";
                match ask {
                    Ask::Resend if unconfirmed => {
                        s.resend_until = Some(now + RESEND_COOLDOWN_S);
                        s.status = Some((auth::page_new_link_sent().into(), StatusTone::Success));
                    }
                    Ask::Confirmed if unconfirmed => {
                        s.status =
                            Some((auth::register_not_confirmed().into(), StatusTone::Neutral));
                    }
                    Ask::Resend | Ask::Confirmed => {
                        s.status = Some((
                            failure_message(&failure, chrono::Utc::now()),
                            StatusTone::Error,
                        ));
                    }
                    Ask::Focus => {}
                }
            }
        }
    }
    let email = s.mailed_to.clone().unwrap_or_default();
    let focused = ui.input(|i| i.viewport().focused.unwrap_or(true));
    let refocused = s.focused == Some(false) && focused;
    s.focused = Some(focused);
    if refocused && s.inbox.is_none() && s.checked_at.is_none_or(|at| now - at >= CHECK_EVERY_S) {
        s.checked_at = Some(now);
        s.inbox = Some((Ask::Focus, sign_in(app, Ask::Focus, &email, &s.password)));
    }
    let seconds = seconds_left(ui, s.resend_until);
    let asked = s.inbox.as_ref().map(|(ask, _)| *ask);
    layout::frame(ui, app, "register-mail", |ui, app| {
        layout::focused_heading(ui, auth::page_check_inbox());
        result_with_strong(ui, auth::register_mail_sent(), &email);
        result_lines(ui, &[(auth::page_no_mail(), true)]);
        ui.add_space(space::S6);
        let label = if seconds > 0 {
            auth::page_resend_in(seconds)
        } else {
            auth::page_resend_link().to_owned()
        };
        let resend = ui.add(
            Button::new(&label)
                .large()
                .fill()
                .disabled(seconds > 0)
                .pending((asked == Some(Ask::Resend)).then_some(auth::page_sending())),
        );
        ui.add_space(space::S2);
        let confirmed = ui.add(
            Button::new(auth::register_confirmed())
                .large()
                .fill()
                .pending((asked == Some(Ask::Confirmed)).then_some(auth::login_submitting())),
        );
        let ask = if resend.clicked() {
            Some(Ask::Resend)
        } else if confirmed.clicked() {
            Some(Ask::Confirmed)
        } else {
            None
        };
        match (ask, s.inbox.as_mut()) {
            (Some(ask), None) => {
                if ask == Ask::Confirmed {
                    s.checked_at = Some(now);
                }
                s.status = None;
                s.inbox = Some((ask, sign_in(app, ask, &email, &s.password)));
            }
            // The window's own check is on its way: its answer is the button's.
            (Some(Ask::Confirmed), Some((running, _))) if *running == Ask::Focus => {
                *running = Ask::Confirmed;
            }
            // A check mails nothing; the resend signs in just as well.
            (Some(Ask::Resend), Some((running, _))) if *running != Ask::Resend => {
                s.status = None;
                s.inbox = Some((Ask::Resend, sign_in(app, Ask::Resend, &email, &s.password)));
            }
            _ => {}
        }
        ui.add_space(space::S2);
        let status = s.status.as_ref();
        ui.add(InlineStatus::new(
            status.map(|(m, _)| m.as_str()),
            status.map_or(StatusTone::Neutral, |(_, t)| *t),
        ));
        // The status line is always mounted: both gaps of the column stay.
        ui.add_space(space::S2);
        if wide_button(ui, auth::page_other_address(), true) {
            s.mailed_to = None;
            s.step = Step::Account;
            s.inbox = None;
            s.checked_at = None;
            s.status = None;
            ui.memory_mut(|m| m.request_focus(field_id("email")));
        }
        ui.add_space(space::S6);
        if layout::link_line(ui, auth::page_to_sign_in()) {
            app.nav.navigate(&with_query(
                "/login",
                &[("redirect", redirect.unwrap_or(""))],
            ));
        }
    });
}

/// The card's sign-in with the registration's password. Only a resend
/// mails a new link to an account still unconfirmed.
fn sign_in(
    app: &AppCtx,
    ask: Ask,
    email: &str,
    password: &str,
) -> Pending<Result<SignIn, ApiError>> {
    let http = app.client.http().clone();
    let (email, password) = (email.to_owned(), password.to_owned());
    Pending::spawn(app.client, async move {
        if ask == Ask::Resend {
            http.login(&email, &password, Restore::No).await
        } else {
            http.login_if_confirmed(&email, &password).await
        }
    })
}
