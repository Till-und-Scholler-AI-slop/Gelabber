//! `/verify-email#token=…` (pages/VerifyEmailPage.tsx): confirming takes
//! the account's password.

use egui::Ui;
use gelabber_client::Restore;
use gelabber_i18n::auth;

use super::{
    SignInRequest, fail, focus_invalid, layout, restore, result_lines, sign_in_code::after_sign_in,
    sign_in_error, submit_after,
};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message, link_token};
use crate::task::{Pending, poll};
use crate::theme::space;
use crate::widgets::TextField;

pub struct State {
    token: Option<String>,
    pub password: String,
    pub errors: FormErrors,
    dead_link: bool,
    /// The password a deactivated account's refusal holds back while the
    /// page asks whether to restore it (GEL-287); the link is still unused.
    restore: Option<(String, restore::Refused)>,
    request: SignInRequest,
}

impl State {
    pub fn new(fragment: &str) -> Self {
        let token = link_token(fragment);
        Self {
            dead_link: token.is_none(),
            restore: None,
            token,
            password: String::new(),
            errors: FormErrors::default(),
            request: None,
        }
    }
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    if let Some(result) = poll(&mut s.request) {
        match result {
            Ok(sign_in) => {
                app.toasts.notify(auth::verify_done());
                after_sign_in(app, sign_in, None);
                return;
            }
            Err(error) if Failure::from_api(&error).code == "token_invalid" => s.dead_link = true,
            // The form stays as it was; the page asks first.
            Err(error) if let Some(refused) = restore::refused(&error) => {
                s.restore = Some((s.password.clone(), refused));
            }
            Err(error) => fail(&mut s.errors, &error, &["password"]),
        }
    }
    if s.dead_link {
        layout::frame(ui, app, "verify-dead", |ui, app| {
            layout::focused_heading(ui, auth::page_link_expired());
            result_lines(
                ui,
                &[
                    (auth::page_link_used(), false),
                    (auth::verify_sign_in_for_new(), true),
                ],
            );
            ui.add_space(space::S6);
            if layout::action_link(ui, auth::page_to_sign_in()) {
                app.nav.navigate("/login");
            }
        });
        return;
    }
    if let Some((_, refused)) = &s.restore {
        match restore::dialog(ui.ctx(), *refused) {
            Some(restore::Answer::Restore) => {
                if let Some((password, _)) = s.restore.take() {
                    send(app, s, password, Restore::Yes);
                }
            }
            Some(restore::Answer::Cancel) => s.restore = None,
            None => {}
        }
    }
    let pending = s.request.is_some();
    layout::frame(ui, app, "verify-email", |ui, app| {
        layout::heading(ui, auth::verify_title());
        layout::lead(ui, auth::verify_lead());
        ui.add_space(space::S6);
        let password = TextField::new("password", &mut s.password)
            .label(auth::field_label_password())
            .password()
            .autofocus(true)
            .error(s.errors.field("password"))
            .show(ui);
        if password.response.changed() {
            s.errors.clear_field("password");
        }
        ui.add_space(space::S5);
        sign_in_error(ui, app, &s.errors);
        let cooldown = s.errors.cooldown();
        if (submit_after(
            ui,
            auth::verify_submit(),
            auth::verify_submitting(),
            pending,
            cooldown,
        ) || password.submitted)
            && !pending
            && cooldown == 0
        {
            if s.password.is_empty() {
                s.errors
                    .set_fields(vec![("password", field_message("password", "required"))]);
            } else {
                s.errors = FormErrors::default();
                let password = s.password.clone();
                send(app, s, password, Restore::No);
            }
        }
        focus_invalid(ui, &mut s.errors);
        ui.add_space(space::S5);
        if layout::recovery_link(ui, auth::page_forgot_password()) {
            app.nav.navigate("/forgot-password");
        }
    });
}

/// Sends the link's token with `password`.
fn send(app: &AppCtx, s: &mut State, password: String, restore: Restore) {
    let http = app.client.http().clone();
    let token = s.token.clone().unwrap_or_default();
    s.request = Some(Pending::spawn(app.client, async move {
        http.verify_email(&token, &password, restore).await
    }));
}
