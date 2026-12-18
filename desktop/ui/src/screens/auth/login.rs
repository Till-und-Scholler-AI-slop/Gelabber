//! `/login` (pages/LoginPage.tsx).

use egui::{Sense, Ui, Vec2};
use gelabber_client::{ApiError, OidcPurpose, OidcStart, Restore};
use gelabber_i18n::auth;
use reqwest::Method;
use serde_json::{Value, json};

use super::{
    RESEND_COOLDOWN_S, Request, SignInRequest, banner, device_sign_in, fail, focus_invalid,
    invite_banner, layout, oidc, oidc_error_line, restore, seconds_left,
    sign_in_code::after_sign_in, sign_in_error, submit_after,
};
use crate::app::{AppCtx, is_invite_redirect, with_query};
use crate::rules::{Failure, FormErrors, failure_message, field_message, validate_email};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, FormError, InlineStatus, StatusTone, TextField};

#[derive(Default)]
pub struct State {
    pub email: String,
    pub password: String,
    pub errors: FormErrors,
    request: SignInRequest,
    /// "Über Google anmelden" and its flow through the system browser.
    pub provider: oidc::ProviderSignIn,
    /// Why the last sign-in on this page was refused, for the help.
    refusal: Option<String>,
    help: Help,
    /// The sign-in a deactivated account's refusal holds back while the
    /// page asks whether to restore it (GEL-287), with the refusal.
    restore: Option<(Resubmit, restore::Refused)>,
    /// The instance's accounts still signed in here (GEL-281), read once.
    accounts: Option<crate::platform::accounts::Accounts>,
    /// "Mit anderem Gerät anmelden" while its code shows (GEL-266).
    device: Option<device_sign_in::DeviceSignIn>,
}

/// What "Konto wiederherstellen" sends again, with `restore`.
enum Resubmit {
    /// The form's address and password.
    Password,
    Provider(oidc::Restart),
}

impl State {
    /// `email` is the location's `?email=`: the provider's address after
    /// its refusal, for the confirmation help.
    pub fn new(email: &str) -> Self {
        Self {
            email: email.to_owned(),
            ..Self::default()
        }
    }
}

/// `ConfirmationHelp` (GEL-40): the way to a new confirmation link for an
/// address that was never confirmed.
#[derive(Default)]
struct Help {
    request: Request,
    until: Option<f64>,
    status: Option<(String, StatusTone)>,
}

/// `confirmationHelpReason` (web/src/auth/confirmationHelp.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelpReason {
    /// A password sign-in was refused and sent a link.
    EmailUnverified,
    /// A provider sign-in found the unconfirmed account.
    Provider,
}

/// Which help the page shows: only with account mail; a refusal of the
/// page's own sign-in replaces the provider's `?oidc_error=`.
pub fn help_reason(
    refusal: Option<&str>,
    oidc_error: Option<&str>,
    account_mail: Option<bool>,
) -> Option<HelpReason> {
    if account_mail != Some(true) {
        return None;
    }
    match refusal {
        Some("email_unverified") => Some(HelpReason::EmailUnverified),
        // The exchange's refusal, or the code the flow itself ended with.
        Some("oidc_account_unverified" | "account_unverified") => Some(HelpReason::Provider),
        Some(_) => None,
        None => (oidc_error == Some("account_unverified")).then_some(HelpReason::Provider),
    }
}

const ORDER: [&str; 2] = ["email", "password"];

pub fn show(ui: &mut Ui, app: &mut AppCtx, s: &mut State) {
    let redirect = app.nav.location().redirect();
    if let Some(result) = poll(&mut s.request) {
        match result {
            Ok(sign_in) => {
                after_sign_in(app, sign_in, redirect.as_deref());
                return;
            }
            // The form stays as it was; the page asks first.
            Err(error) if let Some(refused) = restore::refused(&error) => {
                s.restore = Some((Resubmit::Password, refused));
            }
            Err(error) => {
                let code = Failure::from_api(&error).code;
                if code == "email_unverified" {
                    // The refusal sent a link just now.
                    s.help.until = Some(ui.input(|i| i.time) + RESEND_COOLDOWN_S);
                }
                s.refusal = Some(code);
                fail(&mut s.errors, &error, &ORDER);
            }
        }
    }
    if let Some(device) = &mut s.device {
        match device_sign_in::show(ui, app, device, redirect.as_deref()) {
            device_sign_in::Next::Stay | device_sign_in::Next::SignedIn => {}
            device_sign_in::Next::Close => s.device = None,
        }
        return;
    }
    if s.provider.poll(ui, app, &mut s.errors, &ORDER) {
        if let Some(email) = s.provider.take_address() {
            // Already at this refusal's address: the page shows it again.
            s.email = email;
            s.refusal = None;
        }
        return;
    }
    if let Some(code) = s.provider.take_refusal() {
        s.refusal = Some(code);
    }
    if let Some((restart, refused)) = s.provider.take_deactivated() {
        s.restore = Some((Resubmit::Provider(restart), refused));
    }
    if let Some((_, refused)) = s.restore {
        match restore::dialog(ui.ctx(), refused) {
            Some(restore::Answer::Restore) => match s.restore.take() {
                Some((Resubmit::Password, _)) => sign_in(app, s, Restore::Yes),
                Some((Resubmit::Provider(restart), _)) => {
                    s.provider.restart(ui.ctx(), app.client, restart);
                }
                None => {}
            },
            Some(restore::Answer::Cancel) => s.restore = None,
            None => {}
        }
    }
    let help = help_reason(
        s.refusal.as_deref(),
        app.nav.location().query("oidc_error"),
        app.account_mail,
    );
    let invited = is_invite_redirect(redirect.as_deref());
    let location = app.nav.location();
    let ended = location
        .query("reason")
        .and_then(|reason| session_end_notice(reason, location.query("until")));
    let pending = s.request.is_some();
    let accounts = s
        .accounts
        .get_or_insert_with(|| crate::platform::accounts::load(&crate::app::origin(app.client)))
        .clone();

    layout::frame(ui, app, "login", |ui, app| {
        if invited {
            invite_banner(ui);
        }
        if let Some(notice) = &ended {
            banner(ui, notice, false);
        }
        layout::heading(ui, auth::login_title());
        signed_in_accounts(ui, &accounts);
        let register = with_query(
            "/register",
            &[("redirect", redirect.as_deref().unwrap_or(""))],
        );
        if invited {
            layout::lead(ui, auth::login_new_here());
            ui.add_space(space::S3);
            if ui
                .add(Button::new(auth::login_create_account()).large().fill())
                .clicked()
            {
                app.nav.navigate(&register);
            }
        } else if layout::lead_with_link(ui, auth::login_no_account(), auth::login_register()) {
            app.nav.navigate(&register);
        }
        let start = || OidcStart {
            redirect: redirect.clone(),
            ..OidcStart::new(OidcPurpose::SignIn)
        };
        if !s.provider.show(
            ui,
            app,
            &mut s.errors,
            layout::ProviderAction::SignIn,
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
        let password = TextField::new("password", &mut s.password)
            .label(auth::field_label_password())
            .password()
            .error(s.errors.field("password"))
            .show(ui);
        if password.response.changed() {
            s.errors.clear_field("password");
        }
        ui.add_space(space::S5);
        if help == Some(HelpReason::Provider) && (s.refusal.is_some() || s.errors.form.is_none()) {
            // With mail on the refusal names the way out, below.
            let theme = Theme::of(ui.ctx());
            ui.add(FormError::new(auth::login_oidc_account_unverified()).on(theme.c.panel));
            ui.add_space(space::S5);
        } else if !oidc_error_line(ui, app, &s.errors) {
            sign_in_error(ui, app, &s.errors);
        }
        if let Some(reason) = help {
            confirmation_help(ui, app, s, reason);
            ui.add_space(space::S5);
        }
        let cooldown = s.errors.cooldown();
        let clicked = submit_after(
            ui,
            auth::login_submit(),
            auth::login_submitting(),
            pending,
            cooldown,
        );
        if (clicked || email.submitted || password.submitted) && !pending && cooldown == 0 {
            let mut fields = Vec::new();
            if let Some(code) = validate_email(&s.email) {
                fields.push(("email", field_message("email", code)));
            }
            if s.password.is_empty() {
                fields.push(("password", field_message("password", "required")));
            }
            s.refusal = None;
            if fields.is_empty() {
                sign_in(app, s, Restore::No);
            } else {
                s.errors.set_fields(fields);
            }
        }
        focus_invalid(ui, &mut s.errors);
        ui.add_space(space::S3);
        if super::wide_button(ui, auth::device_sign_in(), false) {
            // A sign-in in the browser gives way.
            s.provider.cancel();
            s.device = Some(device_sign_in::DeviceSignIn::open(app));
        }

        ui.add_space(space::S5);
        recovery(ui, app, &s.email);
    });
}

/// Signs in with the form's address and password.
fn sign_in(app: &AppCtx, s: &mut State, restore: Restore) {
    s.errors = FormErrors::default();
    // The password goes first; the browser's sign-in is dropped.
    s.provider.cancel();
    let http = app.client.http().clone();
    let (email, password) = (s.email.clone(), s.password.clone());
    s.request = Some(Pending::spawn(app.client, async move {
        http.login(&email, &password, restore).await
    }));
}

/// The accounts of this instance still signed in here (GEL-281), each a
/// click away, then "oder" before the sign-in of another.
fn signed_in_accounts(ui: &mut Ui, accounts: &crate::platform::accounts::Accounts) {
    use gelabber_i18n::shell;
    if accounts.is_empty() {
        return;
    }
    layout::message_lead(ui, shell::accounts_signed_in());
    for account in accounts.others(None) {
        ui.add_space(space::S3);
        let label = shell::accounts_continue_as(&account.name);
        if ui.add(Button::new(&label).large().fill()).clicked() {
            crate::app::change_account(ui.ctx(), crate::app::AccountChange::Switch(account.id));
        }
    }
    ui.add_space(space::S5);
    layout::divider(ui);
    ui.add_space(space::S3);
}

/// `.auth-confirm-help`: what to do, the button that mails a new link
/// (once a minute) and its status line, and after a provider's refusal the
/// way to a new password, which confirms the address too.
fn confirmation_help(ui: &mut Ui, app: &mut AppCtx, s: &mut State, reason: HelpReason) {
    if let Some(result) = poll(&mut s.help.request) {
        s.help.status = Some(match result {
            Ok(_) => {
                s.help.until = Some(ui.input(|i| i.time) + RESEND_COOLDOWN_S);
                (auth::confirm_help_sent().to_owned(), StatusTone::Success)
            }
            Err(error) => {
                let failure = Failure::from_api(&error);
                if let Some(wait) = failure.retry_after.filter(|w| *w > 0.0) {
                    s.help.until = Some(ui.input(|i| i.time) + wait.ceil());
                }
                (
                    failure_message(&failure, chrono::Utc::now()),
                    StatusTone::Error,
                )
            }
        });
    }
    let theme = Theme::of(ui.ctx());
    let lead = match reason {
        HelpReason::Provider => auth::confirm_help_provider_lead(),
        HelpReason::EmailUnverified => auth::page_no_mail(),
    };
    let block = Block::wrapped(ui, lead, text::META, theme.c.muted, ui.available_width());
    let size = Vec2::new(
        ui.available_width(),
        crate::widgets::field::layout_unit(block.height()),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, lead);
    block.paint(ui.painter(), rect.min);
    ui.add_space(space::S2);

    let seconds = seconds_left(ui, s.help.until);
    let label = if seconds > 0 {
        auth::page_resend_in(seconds)
    } else if reason == HelpReason::Provider {
        auth::confirm_help_send().to_owned()
    } else {
        auth::page_resend_link().to_owned()
    };
    let pending = s.help.request.is_some();
    let send = ui.add(
        Button::new(&label)
            .fill()
            .disabled(seconds > 0)
            .pending(pending.then_some(auth::page_sending())),
    );
    if send.clicked() && !pending && seconds == 0 {
        match validate_email(&s.email) {
            Some(code) => s
                .errors
                .set_fields(vec![("email", field_message("email", code))]),
            None => {
                s.help.status = None;
                let http = app.client.http().clone();
                let body = json!({ "email": s.email.trim() });
                s.help.request = Some(Pending::spawn(app.client, async move {
                    http.send::<Value, Value>(Method::POST, "/auth/verify-email/resend", &body)
                        .await
                }));
            }
        }
    }
    ui.add_space(space::S2);
    let status = s.help.status.as_ref();
    ui.add(InlineStatus::new(
        status.map(|(m, _)| m.as_str()),
        status.map_or(StatusTone::Neutral, |(_, t)| *t),
    ));
    if reason == HelpReason::Provider {
        ui.add_space(space::S2);
        if ui
            .add(Button::new(auth::page_forgot_password()).ghost().fill())
            .clicked()
        {
            let typed = s.email.trim().to_owned();
            app.nav
                .navigate(&with_query("/forgot-password", &[("email", &typed)]));
        }
    }
}

/// `.auth-recovery`: the "Passwort vergessen?" link when the server sends
/// mail, the hint when it does not, an empty 20px line while unknown.
fn recovery(ui: &mut Ui, app: &mut AppCtx, email: &str) {
    let theme = Theme::of(ui.ctx());
    let style = text::META.size(13.0);
    match app.account_mail {
        Some(true) => {
            if layout::recovery_link(ui, auth::page_forgot_password()) {
                let typed = email.trim();
                app.nav
                    .navigate(&with_query("/forgot-password", &[("email", typed)]));
            }
        }
        Some(false) => {
            let block = Block::wrapped(
                ui,
                auth::login_forgot_password_no_mail(),
                style,
                theme.c.muted,
                ui.available_width(),
            );
            layout::show_block(ui, &block);
        }
        None => {
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
        }
    }
}

/// For tests and tools: the error a failed login leaves on the form.
pub fn errors_after(error: &ApiError) -> FormErrors {
    let mut errors = FormErrors::default();
    fail(&mut errors, error, &ORDER);
    errors
}

/// The sign-in page's notice for `reason=`: why the session ended (GEL-83),
/// as on the web's login page.
/// `until`: the end of a deletion's grace period (GEL-291), as
/// `reason=deleted&until=<RFC 3339>` names it.
fn session_end_notice(reason: &str, until: Option<&str>) -> Option<String> {
    let due = until
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .map(|at| at.to_utc());
    if let ("deleted", Some(due)) = (reason, due) {
        return Some(auth::login_account_deletion_due(&crate::rules::format_day(
            due,
        )));
    }
    let notice = match reason {
        "expired" => auth::login_session_expired(),
        "signed_out" => auth::login_signed_out(),
        "password_changed" => auth::login_password_changed(),
        "disabled" => auth::login_account_disabled(),
        "deleted" => auth::login_account_deleted(),
        "deactivated" => auth::login_account_deactivated(),
        // The desktop app's own: a waiting account's session ended (GEL-281).
        "account_gone" => gelabber_i18n::shell::accounts_gone(),
        _ => return None,
    };
    Some(notice.to_owned())
}
