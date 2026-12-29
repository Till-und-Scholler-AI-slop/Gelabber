//! Sign-in through a provider (components/ProviderButton.tsx,
//! auth/providers.ts): the instance's providers, one button each and the
//! "oder" divider above a page's form, and the flow through the system
//! browser (gelabber_client::oidc) while the card waits for it. The web
//! leaves the page for the provider; the app stays and shows "Weiter im
//! Browser …" with "Abbrechen", which drops the flow and its loopback port.
//! "Mit Passkey anmelden" (GEL-262) runs the same way: the app cannot ask
//! the authenticator itself, so the browser's `/passkey-sign-in` does.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use egui::Ui;
use gelabber_client::oidc::{LOOPBACK_TIMEOUT, OidcError};
use gelabber_client::{
    ApiError, AuthProvider, AuthProviders, Client, OidcExchange, OidcStart, Restore, SignIn,
    SignInMethods,
};
use gelabber_i18n::auth;
use parking_lot::Mutex;

use super::layout;
use crate::app::{retry_wait, unanswered};
use crate::rules::{Failure, FormErrors, oidc_error_message};
use crate::task::Pending;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::Button;

// ------------------------------------------------------------ providers

#[derive(Default)]
enum Known {
    #[default]
    Unknown,
    /// Asked, after so many failures.
    Loading(Pending<Result<AuthProviders, ApiError>>, usize),
    /// Not answered so many times; asked again at this time.
    Failed(usize, f64),
    Listed(AuthProviders),
}

#[derive(Clone, Default)]
struct Providers(Arc<Mutex<HashMap<String, Known>>>);

fn providers_cache(ctx: &egui::Context) -> Providers {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Providers>(egui::Id::unique("gelabber-auth-providers"))
            .clone()
    })
}

/// `useAuthProviders()`: the server's providers and whether it takes
/// passkeys, asked until the server answers once (`staleTime: Infinity`).
/// Where a reload of the web's page asks again after a failure, the app does
/// on the session's backoff. Nothing while the answer is out and while the
/// operator offers none, so the page looks as before.
pub fn providers(ctx: &egui::Context, client: &Client) -> AuthProviders {
    let cache = providers_cache(ctx);
    let mut map = cache.0.lock();
    let known = map.entry(client.http().base().to_string()).or_default();
    let now = ctx.input(|i| i.time);
    let ask = match known {
        Known::Unknown => Some(0),
        Known::Failed(failures, at) if now >= *at => Some(*failures),
        _ => None,
    };
    if let Some(failures) = ask {
        let http = client.http().clone();
        let asked = Pending::spawn(client, async move { http.auth_providers().await });
        *known = Known::Loading(asked, failures);
    }
    if let Known::Loading(pending, failures) = known
        && let Some(result) = pending.take()
    {
        *known = match result {
            Err(e) if unanswered(&e) => {
                let failures = *failures + 1;
                Known::Failed(failures, now + retry_wait(failures))
            }
            result => Known::Listed(result.unwrap_or_default()),
        };
    }
    if let Known::Failed(_, at) = known {
        ctx.request_repaint_after(Duration::from_secs_f64((*at - now).max(0.0)));
    }
    match known {
        Known::Listed(list) => list.clone(),
        _ => AuthProviders::default(),
    }
}

// --------------------------------------------------------------- opener

/// Hands the provider's page to the system browser.
pub type Opener = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

fn opener_id() -> egui::Id {
    egui::Id::unique("gelabber-oidc-opener")
}

/// The app's `open_url`, or what a test put in its place.
pub(crate) fn opener(ctx: &egui::Context) -> Opener {
    ctx.data(|d| d.get_temp::<Opener>(opener_id()))
        .unwrap_or_else(|| Arc::new(crate::platform::open_url))
}

/// For tests: a stand-in for the system browser.
#[cfg(test)]
pub fn set_opener(ctx: &egui::Context, open: Opener) {
    ctx.data_mut(|d| d.insert_temp(opener_id(), open));
}

// ------------------------------------------------------------- verifier

#[derive(Clone, Default)]
struct Verifiers(Arc<Mutex<HashMap<String, String>>>);

fn verifiers(ctx: &egui::Context) -> Verifiers {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Verifiers>(egui::Id::unique("gelabber-oidc-verifiers"))
            .clone()
    })
}

/// Keeps a `needs_name` flow's PKCE verifier for `/sign-in/name`, which
/// sends it with `complete`.
pub fn keep_verifier(ctx: &egui::Context, code: &str, verifier: &str) {
    verifiers(ctx)
        .0
        .lock()
        .insert(code.to_lowercase(), verifier.to_owned());
}

/// The verifier kept for the name step's `token`.
pub fn verifier_for(ctx: &egui::Context, token: &str) -> Option<String> {
    verifiers(ctx).0.lock().get(token).cloned()
}

/// Forgets it once the account exists.
pub fn forget_verifier(ctx: &egui::Context, token: &str) {
    verifiers(ctx).0.lock().remove(token);
}

// ----------------------------------------------------------------- flow

/// What a finished flow comes to.
pub enum Done {
    /// The provider knows the account.
    SignedIn(SignIn),
    /// A new account: `/sign-in/name#token={code}` with the kept verifier.
    NeedsName { code: String, verifier: String },
    /// Connected to the signed-in account.
    Linked(SignInMethods),
}

/// What a flow signs in with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Via {
    Provider(AuthProvider),
    Passkey,
}

/// One flow in progress. Dropping it ends the flow and closes the
/// loopback port (the card's "Abbrechen", or leaving the page).
pub struct Flow {
    pending: Pending<Result<Done, OidcError>>,
    opened: Arc<AtomicBool>,
    pub via: Via,
    /// What a provider's flow started with: a refusal for want of a code
    /// carries its `redirect` and `invitation` on to /register (the
    /// callback's `web_failure`), and a deactivated account's sign-in
    /// starts it again with `restore`. `None` for a passkey, whose browser
    /// page shows its own refusals.
    start: Option<OidcStart>,
}

impl Flow {
    /// Starts `start` through `provider` in the system browser.
    pub fn start(
        ctx: &egui::Context,
        client: &Client,
        provider: &AuthProvider,
        start: OidcStart,
    ) -> Self {
        let http = client.http().clone();
        let opened = Arc::new(AtomicBool::new(false));
        let open = watched_opener(ctx, &opened);
        let id = provider.id.clone();
        let sent = start.clone();
        let pending = Pending::spawn_abortable(client, async move {
            let outcome = http
                .oidc_desktop(&id, &sent, LOOPBACK_TIMEOUT, open)
                .await?;
            Ok(match outcome.exchange {
                // A new session has a new CSRF token, and the app wants
                // the session as the login gets it.
                OidcExchange::SignedIn(_) => Done::SignedIn(SignIn::Session(http.session().await?)),
                OidcExchange::MfaRequired { ticket } => {
                    Done::SignedIn(SignIn::CodeRequired(ticket))
                }
                OidcExchange::NeedsName(_) => Done::NeedsName {
                    code: outcome.code,
                    verifier: outcome.verifier,
                },
                OidcExchange::Linked(methods) => Done::Linked(methods),
            })
        });
        Self {
            pending,
            opened,
            via: Via::Provider(provider.clone()),
            start: Some(start),
        }
    }

    /// Signs in with a passkey in the system browser.
    pub fn passkey(ctx: &egui::Context, client: &Client) -> Self {
        let http = client.http().clone();
        let opened = Arc::new(AtomicBool::new(false));
        let open = watched_opener(ctx, &opened);
        let pending = Pending::spawn_abortable(client, async move {
            http.passkey_desktop(LOOPBACK_TIMEOUT, open).await?;
            // As a provider's `signed_in`: the session as the login gets it.
            Ok(Done::SignedIn(SignIn::Session(http.session().await?)))
        });
        Self {
            pending,
            opened,
            via: Via::Passkey,
            start: None,
        }
    }

    /// The system browser has the provider's page.
    pub fn in_browser(&self) -> bool {
        self.opened.load(Ordering::Acquire)
    }

    /// The pending label of the flow's button: "Weiter zu Google…" until
    /// the browser has the page, then "Weiter im Browser …"; a passkey's
    /// is that from the start.
    pub fn label(&self) -> String {
        match &self.via {
            Via::Provider(provider) if !self.in_browser() => auth::oidc_redirecting(&provider.name),
            _ => auth::oidc_waiting().to_owned(),
        }
    }
}

/// The app's opener that notes when the browser has the page and wakes
/// the window to show it.
fn watched_opener(
    ctx: &egui::Context,
    opened: &Arc<AtomicBool>,
) -> impl FnOnce(&str) -> Result<(), String> + Send + 'static {
    let open = opener(ctx);
    let seen = opened.clone();
    let repaint = ctx.clone();
    move |url| {
        let result = open(url);
        seen.store(result.is_ok(), Ordering::Release);
        repaint.request_repaint();
        result
    }
}

/// Polls `flow`: its result once, clearing the slot.
pub fn poll_flow(flow: &mut Option<Flow>) -> Option<Result<Done, OidcError>> {
    let result = flow.as_ref()?.pending.take()?;
    *flow = None;
    Some(result)
}

/// A failed flow on a form: an API refusal as `fromError` reads it, else
/// the `oidc_error` copy.
pub fn fail(errors: &mut FormErrors, error: &OidcError, order: &[&str]) {
    match error.api() {
        Some(refusal) => errors.from_failure(&Failure::from_api(refusal), order),
        None => {
            *errors = FormErrors {
                form: Some(oidc_error_message(error.code()).to_owned()),
                ..FormErrors::default()
            }
        }
    }
}

/// The copy of a failed flow, for a row's status line.
pub fn message(error: &OidcError) -> String {
    match error.api() {
        Some(refusal) => {
            crate::rules::failure_message(&Failure::from_api(refusal), chrono::Utc::now())
        }
        None => oidc_error_message(error.code()).to_owned(),
    }
}

// -------------------------------------------------------- sign-in block

/// A provider sign-in that found a deactivated account (GEL-287): the
/// same flow again, with `restore`, once the person asks for it.
#[derive(Clone, Debug)]
pub struct Restart {
    provider: AuthProvider,
    start: OidcStart,
}

/// `<ProviderSignIn>` on /login and /register: the flow it runs.
#[derive(Default)]
pub struct ProviderSignIn {
    flow: Option<Flow>,
    /// The flow the exchange refused with `account_deactivated`, with the
    /// refusal; see [`Self::take_deactivated`].
    deactivated: Option<(Restart, super::restore::Refused)>,
    /// The code of the last refusal shown on the form, for the help the
    /// page adds to some (GEL-40); see [`Self::take_refusal`].
    refusal: Option<String>,
    /// The provider's address of the last `oidc_account_unverified`; see
    /// [`Self::take_address`].
    address: Option<String>,
}

impl ProviderSignIn {
    /// Polls the flow and applies a finished one: signed in, on to the
    /// name step, or the form's error.
    pub fn poll(
        &mut self,
        ui: &Ui,
        app: &mut crate::app::AppCtx,
        errors: &mut FormErrors,
        order: &[&str],
    ) -> bool {
        let Some(result) = self.flow.as_ref().and_then(|flow| flow.pending.take()) else {
            return false;
        };
        let Some(Flow { via, start, .. }) = self.flow.take() else {
            return false;
        };
        let (redirect, invitation) = start.as_ref().map_or((None, None), |start| {
            (start.redirect.clone(), start.invitation.clone())
        });
        let restart = match (via, start) {
            (Via::Provider(provider), Some(start)) => Some(Restart { provider, start }),
            _ => None,
        };
        match result {
            Ok(Done::SignedIn(sign_in)) => {
                let redirect = app.nav.location().redirect();
                super::sign_in_code::after_sign_in(app, sign_in, redirect.as_deref());
                return true;
            }
            Ok(Done::NeedsName { code, verifier }) => {
                keep_verifier(ui.ctx(), &code, &verifier);
                app.nav.navigate(&format!("/sign-in/name#token={code}"));
                return true;
            }
            // Not asked for here; nothing to show.
            Ok(Done::Linked(_)) => {}
            // The page asks whether to restore it; the form stays as it was.
            Err(OidcError::Api(error))
                if let Some(refused) = super::restore::refused(&error)
                    && restart.is_some() =>
            {
                self.deactivated = restart.map(|restart| (restart, refused));
            }
            // A new account wants a code: on to /register, which says why
            // and asks for it, as the web's callback sends the browser.
            Err(OidcError::Api(error))
                if super::registration::is_admission_error(&Failure::from_api(&error).code) =>
            {
                let code = Failure::from_api(&error).code;
                app.nav.navigate(&crate::app::with_query(
                    "/register",
                    &[
                        ("oidc_error", code.as_str()),
                        ("invitation", invitation.as_deref().unwrap_or("")),
                        ("redirect", redirect.as_deref().unwrap_or("")),
                    ],
                ));
                return true;
            }
            // The address was never confirmed: on to /login, whose help
            // sends the link to the provider's address, already in the
            // field, as the web's callback sends the browser.
            Err(OidcError::AccountUnverified { email, .. }) => {
                app.nav.navigate(&crate::app::with_query(
                    "/login",
                    &[
                        ("oidc_error", "account_unverified"),
                        ("email", email.as_str()),
                        ("redirect", redirect.as_deref().unwrap_or("")),
                    ],
                ));
                self.address = Some(email);
                return true;
            }
            Err(error) => {
                self.refusal = Some(error.code().to_owned());
                fail(errors, &error, order);
            }
        }
        false
    }

    /// The code of a refusal the last [`Self::poll`] put on the form
    /// (`oidc_account_unverified`, or a flow's `account_unverified`), once.
    pub fn take_refusal(&mut self) -> Option<String> {
        self.refusal.take()
    }

    /// The provider's address after the last [`Self::poll`] went on to
    /// `/login` for an unconfirmed account, once. On `/login` with the same
    /// address the navigation changes nothing, so the page refills it.
    pub fn take_address(&mut self) -> Option<String> {
        self.address.take()
    }

    /// The flow a deactivated account's refusal ended after the last
    /// [`Self::poll`], once: the page asks, and [`Self::restart`] runs it
    /// again.
    pub fn take_deactivated(&mut self) -> Option<(Restart, super::restore::Refused)> {
        self.deactivated.take()
    }

    /// Starts `restart`'s flow again with `restore`: the sign-in restores
    /// the account it finds.
    pub fn restart(&mut self, ctx: &egui::Context, client: &Client, restart: Restart) {
        let start = OidcStart {
            restore: Restore::Yes,
            ..restart.start
        };
        self.flow = Some(Flow::start(ctx, client, &restart.provider, start));
    }

    /// Whether a flow is running.
    pub fn running(&self) -> bool {
        self.flow.is_some()
    }

    /// Ends the running flow (a sign-in by password went first).
    pub fn cancel(&mut self) {
        self.flow = None;
    }

    /// The buttons and the divider, 24px under the lead; true when drawn
    /// (the form then follows 16px under the divider instead of 24px under
    /// the lead). `start` makes the flow's start body when one is clicked.
    /// "Mit Passkey anmelden" comes after the providers when signing in.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut crate::app::AppCtx,
        errors: &mut FormErrors,
        action: layout::ProviderAction,
        start: impl FnOnce() -> OidcStart,
    ) -> bool {
        let AuthProviders {
            providers,
            passkeys,
        } = providers(ui.ctx(), app.client);
        let passkeys = passkeys && action == layout::ProviderAction::SignIn;
        if providers.is_empty() && !passkeys {
            return false;
        }
        ui.add_space(space::S6);
        let mut clicked = None;
        for (i, provider) in providers.iter().enumerate() {
            if i > 0 {
                ui.add_space(space::S2);
            }
            let label = self
                .flow
                .as_ref()
                .filter(|flow| matches!(&flow.via, Via::Provider(p) if p.id == provider.id))
                .map(Flow::label);
            let response = layout::provider_button(
                ui,
                provider,
                action,
                label.as_deref(),
                self.flow.is_some(),
            );
            if response.clicked() && self.flow.is_none() {
                clicked = Some(Via::Provider(provider.clone()));
            }
        }
        if passkeys {
            if !providers.is_empty() {
                ui.add_space(space::S2);
            }
            let label = self
                .flow
                .as_ref()
                .filter(|flow| flow.via == Via::Passkey)
                .map(Flow::label);
            let button = Button::new(auth::passkey_sign_in())
                .large()
                .fill()
                .pending(label.as_deref())
                .disabled(self.flow.is_some());
            if ui.add(button).clicked() && self.flow.is_none() {
                clicked = Some(Via::Passkey);
            }
        }
        if let Some(flow) = &self.flow {
            if flow.via == Via::Passkey {
                ui.add_space(space::S2);
                waiting_line(ui, auth::passkey_waiting());
            }
            ui.add_space(space::S2);
            if super::wide_button(ui, gelabber_i18n::common::cancel(), true) {
                self.flow = None;
            }
        }
        match clicked {
            Some(Via::Provider(provider)) => {
                *errors = FormErrors::default();
                self.flow = Some(Flow::start(ui.ctx(), app.client, &provider, start()));
            }
            Some(Via::Passkey) => {
                *errors = FormErrors::default();
                self.flow = Some(Flow::passkey(ui.ctx(), app.client));
            }
            None => {}
        }
        ui.add_space(space::S4);
        layout::divider(ui);
        ui.add_space(space::S4);
        true
    }
}

/// What the browser waits for, a muted line that screen readers announce.
fn waiting_line(ui: &mut Ui, line: &str) {
    let theme = Theme::of(ui.ctx());
    let block = Block::wrapped(ui, line, text::META, theme.c.muted, ui.available_width());
    let size = egui::Vec2::new(
        ui.available_width(),
        crate::widgets::field::layout_unit(block.height()),
    );
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    crate::widgets::announce(&response, egui::Role::Status, line);
    block.paint(ui.painter(), rect.min);
}
