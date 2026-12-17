//! `/sign-in/code#ticket=…` (pages/SignInCodePage.tsx): the second step of
//! signing in to an account with two-factor sign-in, after a password, a
//! mailed link or a provider. The first step's ticket comes in the
//! fragment; only with a code is there a session.

use egui::Ui;
use gelabber_client::{ApiError, SignIn};
use gelabber_i18n::auth;
use serde_json::Value;

use super::{fail, focus_invalid, form_error, layout, result_lines, submit_after};
use crate::app::{AppCtx, with_query};
use crate::rules::{Failure, FormErrors, field_message, fragment_token};
use crate::task::{Pending, poll};
use crate::theme::space;
use crate::widgets::TextField;

/// Ends a sign-in (`afterSignIn`): signed in, on to `redirect`, or through
/// the code step first. True when signed in.
pub fn after_sign_in(app: &mut AppCtx, sign_in: SignIn, redirect: Option<&str>) -> bool {
    match sign_in {
        SignIn::Session(session) => {
            app.session.adopt(&session);
            app.nav.replace(redirect.unwrap_or("/"));
            true
        }
        SignIn::CodeRequired(ticket) => {
            let page = with_query("/sign-in/code", &[("redirect", redirect.unwrap_or(""))]);
            app.nav.replace(&format!("{page}#ticket={ticket}"));
            false
        }
    }
}

pub struct State {
    /// `None`: used, expired or never there.
    ticket: Option<String>,
    code: String,
    errors: FormErrors,
    request: Option<Pending<Result<Value, ApiError>>>,
}

impl State {
    pub fn new(fragment: &str) -> Self {
        Self {
            ticket: fragment_token(fragment, "ticket"),
            code: String::new(),
            errors: FormErrors::default(),
            request: None,
        }
    }
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let redirect = app.nav.location().redirect();
    if let Some(result) = poll(&mut s.request) {
        match result {
            Ok(session) => {
                after_sign_in(app, SignIn::Session(session), redirect.as_deref());
                return;
            }
            Err(error) if Failure::from_api(&error).code == "token_invalid" => s.ticket = None,
            Err(error) => fail(&mut s.errors, &error, &["code"]),
        }
    }
    let login = with_query("/login", &[("redirect", redirect.as_deref().unwrap_or(""))]);
    let Some(ticket) = s.ticket.clone() else {
        layout::frame(ui, app, "sign-in-code-expired", |ui, app| {
            layout::focused_heading(ui, auth::sign_in_name_expired_title());
            result_lines(ui, &[(auth::sign_in_code_expired(), false)]);
            ui.add_space(space::S6);
            if layout::action_link(ui, auth::page_to_sign_in()) {
                app.nav.navigate(&login);
            }
        });
        return;
    };
    let pending = s.request.is_some();
    layout::frame(ui, app, "sign-in-code", |ui, app| {
        layout::heading(ui, auth::sign_in_code_title());
        layout::lead(ui, auth::sign_in_code_lead());
        ui.add_space(space::S6);
        let code = TextField::new("code", &mut s.code)
            .label(auth::field_label_code())
            .autofocus(true)
            .error(s.errors.field("code"))
            .hint(Some(auth::sign_in_code_hint()))
            .show(ui);
        if code.response.changed() {
            s.errors.clear_field("code");
        }
        ui.add_space(space::S5);
        form_error(ui, &s.errors);
        let cooldown = s.errors.cooldown();
        let clicked = submit_after(
            ui,
            auth::login_submit(),
            auth::login_submitting(),
            pending,
            cooldown,
        );
        if (clicked || code.submitted) && !pending && cooldown == 0 {
            let code = s.code.trim().to_owned();
            if code.is_empty() {
                s.errors
                    .set_fields(vec![("code", field_message("code", "required"))]);
            } else {
                s.errors = FormErrors::default();
                let http = app.client.http().clone();
                s.request = Some(Pending::spawn(app.client, async move {
                    http.sign_in_code(&ticket, &code).await
                }));
            }
        }
        focus_invalid(ui, &mut s.errors);
        ui.add_space(space::S5);
        if layout::recovery_link(ui, auth::page_back_to_sign_in()) {
            app.nav.navigate(&login);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, Reply, click, click_role, launcher, lena, wait_for_label, wait_for_path, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::screens::auth::tests::{type_into, wait_for_painted};

    const TICKET: &str = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

    fn refused(code: &str) -> Reply {
        Reply::status(
            422,
            json!({"error": "validation_failed", "message": "x", "fields": {"code": code}}),
        )
    }

    /// Lena has two-factor sign-in: `first`, a sign-in without the code,
    /// answers a ticket, and only `123456` with that ticket signs in. The
    /// codes the app sent are in the returned list.
    fn two_factor(first: &'static str) -> (FakeApi, Arc<Mutex<Vec<Value>>>) {
        let codes: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sent = codes.clone();
        let signed_in = Arc::new(Mutex::new(false));
        let api = FakeApi::start(false, move |method, at, body| {
            let body: Value = serde_json::from_str(body).unwrap_or_default();
            match (method, at) {
                ("POST", at) if at == first => {
                    assert_eq!(body["mfa"], true, "a v0.22 server refuses it without");
                    Some(Reply::json(json!({
                        "mfa_required": true, "ticket": TICKET, "providers_removed": 1
                    })))
                }
                ("POST", "/auth/login/mfa") => {
                    assert_eq!(body["ticket"], TICKET);
                    sent.lock().push(body["code"].clone());
                    Some(match body["code"].as_str() {
                        Some("123456") => {
                            *signed_in.lock() = true;
                            Reply::json(
                                json!({"user": lena(), "csrf_token": "c", "operator": false}),
                            )
                        }
                        Some("gone") => Reply::error(410, "token_invalid"),
                        _ => refused("wrong"),
                    })
                }
                ("GET", "/auth/session") if *signed_in.lock() => Some(Reply::json(
                    json!({"user": lena(), "csrf_token": "c", "operator": false}),
                )),
                _ if *signed_in.lock() => workspace(method, at),
                _ => None,
            }
        });
        (api, codes)
    }

    /// The right password alone opens nothing: the code comes next, and
    /// only with the right one the app goes where the sign-in was headed.
    #[test]
    fn a_password_sign_in_goes_on_with_the_code() {
        let _config = TempConfig::new("sign-in-code");
        let (api, codes) = two_factor("/auth/login");
        let mut h = launcher(&api, "/login?redirect=%2Fsettings%2Fprofile");
        wait_for_label(&mut h, "E-Mail-Adresse");
        type_into(&mut h, "E-Mail-Adresse", "lena@example.test");
        type_into(&mut h, "Passwort", "parity-pass-123");
        click_role(&mut h, Role::Button, "Anmelden");
        wait_for_painted(&mut h, "Code eingeben");
        assert!(!api.saw("GET /servers"), "not signed in yet");

        click_role(&mut h, Role::Button, "Anmelden");
        wait_for_painted(&mut h, "Code: Angabe fehlt.");
        type_into(&mut h, "Code", "000000");
        click_role(&mut h, Role::Button, "Anmelden");
        wait_for_painted(&mut h, "Der Code stimmt nicht.");

        let mut h = launcher(
            &api,
            &format!("/sign-in/code?redirect=%2Fsettings%2Fprofile#ticket={TICKET}"),
        );
        wait_for_painted(&mut h, "Code eingeben");
        type_into(&mut h, "Code", " 123456 ");
        click_role(&mut h, Role::Button, "Anmelden");
        wait_for_path(&mut h, "/settings/profile");
        assert_eq!(*codes.lock(), vec![json!("000000"), json!("123456")]);
    }

    /// The mailed links sign in too, and ask for the code as well.
    #[test]
    fn the_mailed_links_go_on_with_the_code() {
        let _config = TempConfig::new("sign-in-code-links");
        for (page, route, label, submit) in [
            (
                "/verify-email",
                "/auth/verify-email",
                "Passwort",
                gelabber_i18n::auth::verify_submit(),
            ),
            (
                "/reset-password",
                "/auth/password-reset/confirm",
                gelabber_i18n::auth::reset_password_label(),
                gelabber_i18n::auth::reset_submit(),
            ),
        ] {
            let (api, _) = two_factor(route);
            let mut h = launcher(&api, &format!("{page}#token={TICKET}"));
            wait_for_label(&mut h, label);
            type_into(&mut h, label, "parity-pass-123");
            click_role(&mut h, Role::Button, submit);
            wait_for_painted(&mut h, "Code eingeben");
            // Security settings need a session: nothing to open yet.
            assert!(h.query_by_label("Sicherheit").is_none(), "{page}");
        }
    }

    /// The ticket is used up or too old, or never was there: the page says
    /// so and leads back, keeping where the sign-in was headed.
    #[test]
    fn an_expired_ticket_leads_back_to_the_sign_in() {
        let _config = TempConfig::new("sign-in-code-expired");
        let (api, _) = two_factor("/auth/login");
        let mut h = launcher(
            &api,
            &format!("/sign-in/code?redirect=%2Finvite%2Fx#ticket={TICKET}"),
        );
        wait_for_painted(&mut h, "Code eingeben");
        type_into(&mut h, "Code", "gone");
        click_role(&mut h, Role::Button, "Anmelden");
        wait_for_painted(&mut h, "Anmeldung abgelaufen");
        click(&mut h, "Zur Anmeldung");
        wait_for_path(&mut h, "/login");
        let location = h.state_mut().app().expect("app").nav().location().href();
        assert_eq!(location, "/login?redirect=/invite/x");

        let mut h = launcher(&api, "/sign-in/code");
        wait_for_painted(&mut h, "Anmeldung abgelaufen");
    }
}
