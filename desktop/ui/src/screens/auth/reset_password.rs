//! `/reset-password#token=…` (pages/ResetPasswordPage.tsx).

use egui::Ui;
use gelabber_client::{ApiError, Restore, SignIn};
use gelabber_i18n::auth;

use super::{
    fail, focus_invalid, layout, restore, result_lines, sign_in_code::after_sign_in, sign_in_error,
    submit_after,
};
use crate::app::AppCtx;
use crate::rules::{
    Failure, FormErrors, PASSWORD_MIN, field_message, link_token, validate_password,
};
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
    /// The sign-in and how many provider sign-ins the reset removed.
    request: Option<Pending<Result<(SignIn, u64), ApiError>>>,
}

impl State {
    /// `fragment` is the location's `#…` part, read once.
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
            Ok((sign_in, providers_removed)) => {
                let signed_in = after_sign_in(app, sign_in, None);
                if providers_removed == 0 {
                    app.toasts.notify(auth::reset_done());
                } else {
                    let done =
                        format!("{} {}", auth::reset_done(), auth::reset_providers_removed());
                    if signed_in {
                        app.toasts.notify_action(
                            done,
                            gelabber_i18n::settings::area_security_label(),
                            "/settings/security",
                        );
                    } else {
                        app.toasts.notify(&done);
                    }
                }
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
        layout::frame(ui, app, "reset-dead", |ui, app| {
            layout::focused_heading(ui, auth::page_link_expired());
            result_lines(ui, &[(auth::page_link_used(), false)]);
            ui.add_space(space::S6);
            if layout::action_link(ui, auth::reset_request_new()) {
                app.nav.navigate("/forgot-password");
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
    layout::frame(ui, app, "reset-password", |ui, app| {
        layout::heading(ui, auth::reset_title());
        layout::lead(ui, auth::reset_lead());
        ui.add_space(space::S6);
        let hint = auth::field_error_password_too_short(PASSWORD_MIN);
        let password = TextField::new("password", &mut s.password)
            .label(auth::reset_password_label())
            .password()
            .autofocus(true)
            .error(s.errors.field("password"))
            .hint(Some(&hint))
            .show(ui);
        if password.response.changed() {
            s.errors.clear_field("password");
        }
        ui.add_space(space::S5);
        sign_in_error(ui, app, &s.errors);
        let cooldown = s.errors.cooldown();
        if (submit_after(
            ui,
            auth::reset_submit(),
            auth::reset_submitting(),
            pending,
            cooldown,
        ) || password.submitted)
            && !pending
            && cooldown == 0
        {
            match validate_password(&s.password) {
                Some(code) => s
                    .errors
                    .set_fields(vec![("password", field_message("password", code))]),
                None => {
                    s.errors = FormErrors::default();
                    let password = s.password.clone();
                    send(app, s, password, Restore::No);
                }
            }
        }
        focus_invalid(ui, &mut s.errors);
    });
}

/// Sends the link's token with `password`.
fn send(app: &AppCtx, s: &mut State, password: String, restore: Restore) {
    let http = app.client.http().clone();
    let token = s.token.clone().unwrap_or_default();
    s.request = Some(Pending::spawn(app.client, async move {
        http.confirm_password_reset(&token, &password, restore)
            .await
    }));
}
