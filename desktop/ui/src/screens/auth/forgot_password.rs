//! `/forgot-password` (pages/ForgotPasswordPage.tsx).

use egui::Ui;
use gelabber_client::LegalPageKind;
use gelabber_i18n::auth;
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    RESEND_COOLDOWN_S, Request, fail, focus_invalid, form_error, layout, result_lines,
    seconds_left, submit_after, wide_button,
};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, failure_message, field_message, validate_email};
use crate::task::{Pending, poll};
use crate::theme::space;
use crate::widgets::field::field_id;
use crate::widgets::{Button, InlineStatus, StatusTone, TextField};

pub struct State {
    pub email: String,
    pub errors: FormErrors,
    request: Request,
    /// The request answered 404: the server has no mailer (GEL-219).
    refused_for_no_mail: bool,
    sent_to: Option<String>,
    resend: Request,
    resend_until: Option<f64>,
    status: Option<(String, StatusTone)>,
}

impl State {
    /// `?email=` from the sign-in page prefills the field.
    pub fn new(email: &str) -> Self {
        Self {
            email: email.to_owned(),
            errors: FormErrors::default(),
            request: None,
            refused_for_no_mail: false,
            sent_to: None,
            resend: None,
            resend_until: None,
            status: None,
        }
    }
}

fn request_reset(app: &AppCtx, email: &str) -> Request {
    let http = app.client.http().clone();
    let body = json!({ "email": email });
    Some(Pending::spawn(app.client, async move {
        http.send::<Value, Value>(Method::POST, "/auth/password-reset", &body)
            .await
    }))
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    if let Some(result) = poll(&mut s.request) {
        match result {
            Ok(_) => {
                s.sent_to = Some(s.email.trim().to_owned());
                s.resend_until = Some(ui.input(|i| i.time) + RESEND_COOLDOWN_S);
            }
            Err(error) if error.code() == "not_found" => s.refused_for_no_mail = true,
            Err(error) => fail(&mut s.errors, &error, &["email"]),
        }
    }
    // No mailer: the server says so, or answers the request 404.
    if app.account_mail == Some(false) || s.refused_for_no_mail {
        needs_operator(ui, app);
        return;
    }
    if s.sent_to.is_some() {
        sent(ui, app, s);
        return;
    }
    let pending = s.request.is_some();
    layout::frame(ui, app, "forgot-password", |ui, app| {
        layout::heading(ui, auth::forgot_title());
        ui.add_space(space::S6);
        let email = TextField::new("email", &mut s.email)
            .label(auth::field_label_email())
            .autofocus(true)
            .error(s.errors.field("email"))
            .show(ui);
        if email.response.changed() {
            s.errors.clear_field("email");
        }
        ui.add_space(space::S5);
        form_error(ui, &s.errors);
        let cooldown = s.errors.cooldown();
        if (submit_after(
            ui,
            auth::forgot_submit(),
            auth::page_sending(),
            pending,
            cooldown,
        ) || email.submitted)
            && !pending
            && cooldown == 0
        {
            match validate_email(&s.email) {
                Some(code) => s
                    .errors
                    .set_fields(vec![("email", field_message("email", code))]),
                None => {
                    s.errors = FormErrors::default();
                    s.request = request_reset(app, &s.email);
                }
            }
        }
        focus_invalid(ui, &mut s.errors);
        ui.add_space(space::S6);
        if layout::link_line(ui, auth::page_back_to_sign_in()) {
            app.nav.navigate("/login");
        }
    });
}

/// Without mail there is no link to send: the operator resets the
/// password, and the imprint, where there is one, says how to reach them.
fn needs_operator(ui: &mut Ui, app: &mut AppCtx) {
    layout::frame(ui, app, "forgot-password-no-mail", |ui, app| {
        layout::heading(ui, auth::forgot_title());
        layout::message_lead(ui, auth::forgot_no_mail());
        ui.add_space(space::S6);
        let contact = Button::new(auth::forgot_contact())
            .large()
            .fill()
            .external();
        if let Some(imprint) = layout::legal_page(app, LegalPageKind::Imprint)
            && ui.add(contact).clicked()
        {
            crate::platform::open_link(ui.ctx(), &imprint);
        }
        ui.add_space(space::S2);
        if layout::link_line(ui, auth::page_back_to_sign_in()) {
            app.nav.navigate("/login");
        }
    });
}

/// `ResetMailSent`.
fn sent(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    if let Some(result) = poll(&mut s.resend) {
        match result {
            Ok(_) => {
                s.resend_until = Some(ui.input(|i| i.time) + RESEND_COOLDOWN_S);
                s.status = Some((auth::page_new_link_sent().into(), StatusTone::Success));
            }
            Err(error) => {
                let failure = Failure::from_api(&error);
                s.status = Some((
                    failure_message(&failure, chrono::Utc::now()),
                    StatusTone::Error,
                ));
            }
        }
    }
    let email = s.sent_to.clone().unwrap_or_default();
    let seconds = seconds_left(ui, s.resend_until);
    let pending = s.resend.is_some();
    layout::frame(ui, app, "forgot-password-sent", |ui, app| {
        layout::focused_heading(ui, auth::page_check_inbox());
        result_lines(
            ui,
            &[
                (auth::forgot_mail_sent(), false),
                (auth::page_no_mail(), true),
            ],
        );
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
                .pending(pending.then_some(auth::page_sending())),
        );
        if resend.clicked() {
            s.resend = request_reset(app, &email);
        }
        ui.add_space(space::S2);
        let status = s.status.as_ref();
        ui.add(InlineStatus::new(
            status.map(|(m, _)| m.as_str()),
            status.map_or(StatusTone::Neutral, |(_, t)| *t),
        ));
        ui.add_space(space::S2);
        if wide_button(ui, auth::page_other_address(), true) {
            s.sent_to = None;
            s.status = None;
            ui.memory_mut(|m| m.request_focus(field_id("email")));
        }
        ui.add_space(space::S6);
        if layout::link_line(ui, auth::page_back_to_sign_in()) {
            app.nav.navigate("/login");
        }
    });
}
