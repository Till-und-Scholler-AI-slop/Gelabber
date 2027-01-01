//! `/api/auth/*`: register, login, logout, session bootstrap, password
//! change and signing out every session of the account; with account mail
//! (#195) also address confirmation and password reset by mailed link.
//!
//! Every successful register/login answers with two `Set-Cookie` headers
//! (`gelabber_session`, `gelabber_csrf`; both `HttpOnly; SameSite=Lax`) and a
//! JSON body `{ "user": …, "csrf_token": … }`. The web client keeps the CSRF
//! token in memory and sends it as `X-CSRF-Token` on every mutation.
//!
//! Without `API_COOKIE_SECURE` those cookies would cross the network in clear
//! text, so routes that issue a session then answer only loopback hosts
//! (`http://localhost`), unless `API_ALLOW_PLAIN_HTTP` says the network is
//! trusted ([`transport_allowed`]).
//!
//! With account mail on (`SMTP_HOST`, [`crate::mail`]) registration answers
//! `202` with `verification_sent` and no session, the same whether or not
//! the address already has an account; the mail tells the two apart. An
//! unconfirmed account cannot sign in (`403 email_unverified`); anyone may
//! ask for a new link for it, with the same `202` for every address
//! (`verify-email/resend`, GEL-40). Without it,
//! registration signs in at once and `409 email_taken` names a known
//! address, as before.
//!
//! An account with two-factor on ([`two_factor`], GEL-258) gets no session
//! from its password, its provider or a mailed link: [`after_first_factor`]
//! answers `{ "mfa_required": true, "ticket": … }` instead, and `POST
//! /api/auth/login/mfa` trades the ticket and a code for the session, or
//! `POST /api/auth/passkey/login/finish` a passkey ([`passkeys`], GEL-262).
//!
//! [`email`] moves an account to another address (GEL-273).
//! [`device_sign_in`] signs in a new device once a signed-in one approves
//! it (GEL-266).

pub mod accounts;
pub mod device;
pub mod device_sign_in;
pub mod devices;
pub mod email;
pub mod oidc;
pub mod passkeys;
pub mod seen_devices;
pub mod session;
pub mod tokens;
pub mod two_factor;
pub mod user;
pub mod username;
pub mod validate;

use axum::Router;
use axum::extract::State;
use axum::http::header::{ACCEPT_LANGUAGE, HOST};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Json, Response};
use axum::routing::{delete, get, post};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::auth::oidc::routes::Peer;
use crate::config::RegistrationMode;
use crate::cookies::{self, CSRF_COOKIE, SESSION_COOKIE, SetCookie};
use crate::error::{ApiError, FieldErrors};
use crate::i18n::{self, Locale};
use crate::json::Body;
use crate::limits::{self, Guesser, MailBudget};
use crate::mail::{Mail, Mailer};
use crate::operator;
use crate::password;
use crate::state::AppState;
use crate::token;

use self::session::{CurrentSession, EndReason, MaybeUser};
use self::tokens::Purpose;
use self::user::User;

/// CSRF cookies outlive sessions on purpose: an anonymous visitor needs one
/// to be allowed to log in at all.
const CSRF_COOKIE_MAX_AGE_SECS: u64 = 365 * 24 * 3600;

/// How recent a sign-in must be for a step that cannot ask for a password
/// because the account has none, such as setting the first one
/// (`403 reauth_required` otherwise).
pub const REAUTH_WINDOW: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Refuses with `403 reauth_required` unless `current` was signed in less
/// than [`REAUTH_WINDOW`] ago.
pub fn recently_signed_in(current: &CurrentSession) -> Result<(), ApiError> {
    let age = chrono::Utc::now() - current.created_at;
    match chrono::Duration::from_std(REAUTH_WINDOW) {
        Ok(window) if age < window => Ok(()),
        _ => Err(ApiError::ReauthRequired),
    }
}

/// Checks that `current` is the account's owner before a step a stolen
/// session must not take: the current password, counted like a password
/// change (`422` with `current_password` `required` or `wrong`), or for an
/// account without one a sign-in less than [`REAUTH_WINDOW`] ago
/// (`403 reauth_required`).
pub(crate) async fn confirm_owner(
    state: &AppState,
    current: &CurrentSession,
    current_password: String,
) -> Result<(), ApiError> {
    let Some(stored) = user::password_hash_by_id(&state.db, current.user.id).await? else {
        return recently_signed_in(current);
    };
    check_password(state, current, stored, current_password, "current_password").await
}

/// Checks `typed` against the account's password `stored`. Wrong guesses
/// from all of the account's sessions share one count, apart from sign-in
/// ([`Guesser::Session`]). Answers `422` with `field` `required` or `wrong`.
pub(crate) async fn check_password(
    state: &AppState,
    current: &CurrentSession,
    stored: String,
    typed: String,
    field: &'static str,
) -> Result<(), ApiError> {
    let refused = |code| ApiError::Validation(FieldErrors::from([(field, code)]));
    if typed.is_empty() {
        return Err(refused("required"));
    }
    let key = validate::canonical(&current.user.email);
    let guess = limits::login_attempt(state, &key, Guesser::Session)?;
    let ok = typed.chars().count() <= validate::PASSWORD_MAX
        && password::verify(typed, Some(stored)).await?;
    if !ok {
        return Err(refused("wrong"));
    }
    limits::login_succeeded(state, guess);
    Ok(())
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/register", post(register))
        .route("/api/auth/login", post(login))
        .route("/api/auth/login/mfa", post(login_code))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/password", post(change_password))
        .route("/api/auth/session", get(current_session))
        .route("/api/auth/mail", get(mail_status))
        .route("/api/auth/verify-email", post(verify_email))
        .route("/api/auth/verify-email/resend", post(resend_confirmation))
        .route("/api/auth/password-reset", post(request_password_reset))
        .route(
            "/api/auth/password-reset/confirm",
            post(confirm_password_reset),
        )
        .route("/api/auth/registration", get(registration_status))
        .merge(oidc::routes::router())
        .merge(two_factor::router())
        .merge(email::router())
        .merge(accounts::router())
        .merge(passkeys::router())
        .merge(device_sign_in::router())
        .route("/api/auth/sessions", get(devices::list))
        .route(
            "/api/auth/sessions/revoke-others",
            post(devices::revoke_others),
        )
        .route("/api/auth/sessions/{id}", delete(devices::revoke))
}

/// Request bodies with a password print it as `<redacted>`.
pub(crate) struct Redacted;

impl std::fmt::Debug for Redacted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Deserialize)]
pub struct RegisterBody {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub username: String,
    /// `de` or `en`; without it the `Accept-Language` header decides, and
    /// without that German: the API's default, as for the OIDC sign-up. The
    /// web client and the app always send it; scripts and the tests' own
    /// client leave it out.
    #[serde(default)]
    pub locale: Option<String>,
    /// A beta invitation's code (`operator::admission`); only an
    /// invitation-only instance needs one.
    #[serde(default)]
    pub invitation: Option<String>,
    /// The code of the server invite that led here, which admits a new
    /// account on an invitation-only instance as well.
    #[serde(default)]
    pub server_invite: Option<String>,
    /// `true` when the form said that creating the account accepts the
    /// published terms and privacy policy (`validate::consent`).
    #[serde(default)]
    pub accept_terms: bool,
    /// The checkbox "I am at least {age} years old" (`API_MIN_AGE`).
    #[serde(default)]
    pub age_confirmed: bool,
}

impl std::fmt::Debug for RegisterBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegisterBody")
            .field("email", &self.email)
            .field("password", &Redacted)
            .field("name", &self.name)
            .field("username", &self.username)
            .field("locale", &self.locale)
            .field("invitation", &Redacted)
            .field("server_invite", &Redacted)
            .field("accept_terms", &self.accept_terms)
            .field("age_confirmed", &self.age_confirmed)
            .finish()
    }
}

#[derive(Deserialize)]
pub struct LoginBody {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub password: String,
    /// `false` when a client only checks whether the address is confirmed
    /// by now: an unconfirmed account then gets no new link.
    #[serde(default = "resend_by_default")]
    pub resend_confirmation: bool,
    /// Restores the account if its owner deactivated it (GEL-287); without
    /// it such an account answers `403 account_deactivated`.
    #[serde(default)]
    pub restore: bool,
}

fn resend_by_default() -> bool {
    true
}

impl std::fmt::Debug for LoginBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginBody")
            .field("email", &self.email)
            .field("password", &Redacted)
            .field("resend_confirmation", &self.resend_confirmation)
            .field("restore", &self.restore)
            .finish()
    }
}

/// The second step of a two-factor sign-in: the ticket of the first one,
/// and a code of the app or a recovery code.
#[derive(Deserialize)]
pub struct LoginCodeBody {
    #[serde(default)]
    pub ticket: String,
    #[serde(default)]
    pub code: String,
}

impl std::fmt::Debug for LoginCodeBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginCodeBody")
            .field("ticket", &Redacted)
            .field("code", &Redacted)
            .finish()
    }
}

/// `password` is the new one, so it shares the register rules and their
/// field code. `code` is a two-factor code, asked for while that is on.
#[derive(Deserialize)]
pub struct PasswordBody {
    #[serde(default)]
    pub current_password: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub code: String,
}

impl std::fmt::Debug for PasswordBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordBody")
            .field("current_password", &Redacted)
            .field("password", &Redacted)
            .field("code", &Redacted)
            .finish()
    }
}

/// A confirmation link's token (secret like a password) and the account's
/// password, which proves the person confirming is the one who registered.
#[derive(Deserialize)]
pub struct VerifyBody {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub password: String,
    /// Restores the account if its owner deactivated it (GEL-287); without
    /// it such an account answers `403 account_deactivated`.
    #[serde(default)]
    pub restore: bool,
}

impl std::fmt::Debug for VerifyBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifyBody")
            .field("token", &Redacted)
            .field("password", &Redacted)
            .field("restore", &self.restore)
            .finish()
    }
}

/// An address that should get a reset or a new confirmation link.
#[derive(Debug, Deserialize)]
pub struct ResetRequestBody {
    #[serde(default)]
    pub email: String,
}

/// `password` is the new one, with the register rules.
#[derive(Deserialize)]
pub struct ResetConfirmBody {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub password: String,
    /// Restores the account if its owner deactivated it (GEL-287); without
    /// it such an account answers `403 account_deactivated`.
    #[serde(default)]
    pub restore: bool,
}

impl std::fmt::Debug for ResetConfirmBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResetConfirmBody")
            .field("token", &Redacted)
            .field("password", &Redacted)
            .field("restore", &self.restore)
            .finish()
    }
}

#[derive(Debug, Serialize)]
pub struct SessionResponse {
    pub user: Option<User>,
    pub csrf_token: String,
    /// Whether `user` is an instance operator (`operator::access`); the
    /// clients offer the area "Betrieb" only then.
    pub operator: bool,
    /// [`crate::SERVER_VERSION`]: each client compares it with its own.
    pub server_version: &'static str,
}

/// The answer to a right password or provider while the account has
/// two-factor on: no session yet, and no cookie.
#[derive(Serialize)]
pub struct CodeRequired {
    /// Always `true`; a [`SessionResponse`] does not have it.
    pub mfa_required: bool,
    /// For `POST /api/auth/login/mfa` within [`tokens::SIGN_IN_TTL`], once.
    pub ticket: String,
    /// The account has a passkey, which can take the code's place
    /// (`POST /api/auth/passkey/login/start` with the ticket).
    pub passkey: bool,
}

/// Where a first factor leads ([`after_first_factor`]).
#[derive(Serialize)]
#[serde(untagged)]
pub(crate) enum FirstFactor {
    SignedIn(Box<SessionResponse>),
    CodeRequired(CodeRequired),
}

#[derive(Debug, Serialize)]
pub struct LogoutResponse {
    pub csrf_token: String,
}

/// Registration with account mail on: nobody is signed in (`user` is
/// always `null`) until the address is confirmed.
#[derive(Debug, Serialize)]
pub struct VerificationSentResponse {
    pub user: Option<User>,
    pub csrf_token: String,
    pub verification_sent: bool,
}

#[derive(Debug, Serialize)]
pub struct MailStatus {
    pub enabled: bool,
}

/// `GET /api/auth/registration`: whether registering needs an invitation,
/// and the age it asks to confirm (`null`: none).
#[derive(Debug, Serialize)]
pub struct RegistrationStatus {
    pub mode: RegistrationMode,
    pub min_age: Option<u8>,
}

async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Body(body): Body<RegisterBody>,
) -> Result<Response, ApiError> {
    transport_allowed(&state, &headers)?;
    let mut errors = FieldErrors::new();
    let email = validate::new_email(&body.email, &mut errors);
    let name = validate::display_name(&body.name, None, &mut errors);
    let username = validate::username(&body.username, &mut errors);
    let pw = validate::password(&body.password, &mut errors);
    let consent = validate::consent(
        body.accept_terms,
        body.age_confirmed,
        state.min_age,
        &mut errors,
    );
    let locale = match body.locale.as_deref() {
        Some(raw) => Locale::parse(raw).or_else(|| {
            errors.insert("locale", "invalid");
            None
        }),
        None => Some(
            headers
                .get(ACCEPT_LANGUAGE)
                .and_then(Locale::from_accept_language)
                .unwrap_or(Locale::De),
        ),
    };
    validate::finish(errors)?;
    let (email, name, username, pw, locale) = (
        email.expect("validated"),
        name.expect("validated"),
        username.expect("validated"),
        pw.expect("validated"),
        locale.expect("validated"),
    );
    // Before any account lookup, so a refusal tells nothing about one.
    let admitted = {
        let mut conn = state.db.acquire().await?;
        let admitted = operator::admission::admit(
            &state,
            &mut conn,
            &email,
            body.invitation.as_deref(),
            body.server_invite.as_deref(),
        )
        .await?;
        if !username::available(&mut conn, &username, None).await? {
            return Err(username::taken());
        }
        admitted
    };

    let hash = password::hash(pw).await?;
    let Some(mailer) = state.mail.as_ref() else {
        let mut tx = state.db.begin().await?;
        let user = user::insert_in(&mut tx, &email, &name, &username, &hash, locale).await?;
        user::record_consent(&mut tx, user.id, consent).await?;
        operator::admission::redeem(&mut tx, &admitted, user.id).await?;
        tx.commit().await?;
        info!(user_id = %user.id, "user registered");
        return signed_in(&state, &headers, user, StatusCode::CREATED).await;
    };

    // Every branch answers alike; only the mail differs. A confirmed
    // address keeps its account untouched, whoever typed it; a pending one
    // now carries this registrant's credentials. Once the address had its
    // hourly mails nothing is written either: a takeover without a new
    // link would leave the owner without a working one. Only a new or
    // taken-over pending row uses up an invitation.
    if limits::mail_allowed(&state, MailBudget::Registration, &email) {
        let outgoing = match register_unverified(
            &state, &email, &name, &username, &hash, locale, consent, &admitted,
        )
        .await
        {
            Ok(Some(user_id)) => {
                info!(%user_id, "user registered, awaiting confirmation");
                Ok(Some((user_id, Outgoing::Confirm)))
            }
            Ok(None) => user::verified_by_email(&state.db, &email)
                .await
                .map(|found| match found {
                    Some((user_id, true)) => Some((user_id, Outgoing::AlreadyRegistered)),
                    Some((user_id, false)) => Some((user_id, Outgoing::Confirm)),
                    None => None,
                }),
            Err(err) => Err(err),
        };
        match outgoing {
            Ok(Some((user_id, outgoing))) => {
                send_mail(
                    &state,
                    mailer,
                    MailBudget::Registration,
                    user_id,
                    &email,
                    outgoing,
                );
            }
            Ok(None) => limits::mail_unsent(&state, MailBudget::Registration, &email),
            Err(err) => {
                limits::mail_unsent(&state, MailBudget::Registration, &email);
                return Err(err);
            }
        }
    }

    // The browser is left signed out, as for a fresh visitor.
    let previous = cookies::get(&headers, SESSION_COOKIE);
    session::revoke_current(&state, previous.as_deref()).await?;
    let (cookies, csrf_token) = signed_out_cookies(&state);
    let body = VerificationSentResponse {
        user: None,
        csrf_token,
        verification_sent: true,
    };
    Ok((StatusCode::ACCEPTED, cookies, Json(body)).into_response())
}

/// [`user::insert_unverified_in`] and, for a new or taken-over pending row,
/// [`user::record_consent`] and [`operator::admission::redeem`] in one
/// transaction.
#[allow(clippy::too_many_arguments)]
async fn register_unverified(
    state: &AppState,
    email: &str,
    name: &str,
    username: &str,
    hash: &str,
    locale: Locale,
    consent: validate::Consent,
    admitted: &operator::admission::Admitted,
) -> Result<Option<uuid::Uuid>, ApiError> {
    let mut tx = state.db.begin().await?;
    let id = user::insert_unverified_in(&mut tx, email, name, username, hash, locale).await?;
    if let Some(id) = id {
        user::record_consent(&mut tx, id, consent).await?;
        operator::admission::redeem(&mut tx, admitted, id).await?;
        tx.commit().await?;
    }
    Ok(id)
}

/// An account mail before its link's token exists.
#[derive(Debug, Clone, Copy)]
enum Outgoing {
    Confirm,
    Reset,
    AlreadyRegistered,
    /// A provider (its display name) was connected to the account (#518).
    ProviderConnected(&'static str),
    /// A device the account did not use before signed in (GEL-254).
    NewSignIn {
        client: device::DeviceClient,
        os: device::DeviceOs,
        at: chrono::DateTime<chrono::Utc>,
    },
    /// The account asked to move to the address this goes to (GEL-273);
    /// [`email::to_new_address`] decides what it gets.
    ChangeEmail,
    /// A passkey was added to the account (GEL-262).
    PasskeyAdded,
}

/// Sends a mail the caller reserved from `budget` ([`limits::mail_allowed`])
/// after the response. The link's token is issued there as well: written
/// before answering, it would make a known address answer slower than an
/// unknown one. A mail that cannot be sent gives its reservation back.
fn send_mail(
    state: &AppState,
    mailer: &Mailer,
    budget: MailBudget,
    user_id: uuid::Uuid,
    email: &str,
    outgoing: Outgoing,
) {
    let (state, mailer, email) = (state.clone(), mailer.clone(), email.to_owned());
    mailer.clone().spawn(async move {
        let own = |mail| (mail, user_id);
        let mail = match outgoing {
            Outgoing::Confirm => tokens::issue(&state.db, user_id, Purpose::VerifyEmail)
                .await
                .map(|token| own(Mail::ConfirmEmail { token })),
            Outgoing::Reset => tokens::issue(&state.db, user_id, Purpose::ResetPassword)
                .await
                .map(|token| own(Mail::ResetPassword { token })),
            Outgoing::AlreadyRegistered => Ok(own(Mail::AlreadyRegistered)),
            Outgoing::ProviderConnected(name) => Ok(own(Mail::ProviderConnected {
                provider_name: name.to_owned(),
            })),
            Outgoing::NewSignIn { client, os, at } => Ok(own(Mail::NewSignIn { client, os, at })),
            Outgoing::ChangeEmail => self::email::to_new_address(&state.db, user_id, &email).await,
            Outgoing::PasskeyAdded => Ok(own(Mail::PasskeyAdded)),
        }
        .map_err(|err| ("token", format!("{err:?}")));
        // The language of the account that reads it, read here too so the
        // answer's timing stays the same for every address.
        let mail = match mail {
            Ok((mail, reader)) => i18n::of_recipient(&state.db, reader)
                .await
                .map(|locale| (mail, locale))
                .map_err(|err| ("locale", format!("{err:?}"))),
            Err(err) => Err(err),
        };
        let sent = match mail {
            Ok((mail, locale)) => {
                let sent = mailer.send(&email, &mail, locale).await;
                if let Mail::ConfirmEmail { token } | Mail::ResetPassword { token } = &mail {
                    let settled = match sent {
                        Ok(()) => tokens::handed_over(&state.db, token).await,
                        Err(_) => tokens::discard(&state.db, token).await,
                    };
                    if let Err(err) = settled {
                        warn!(%user_id, error = ?err, "account mail token not settled");
                    }
                }
                sent.map(|()| mail.kind()).map_err(|err| (mail.kind(), err))
            }
            Err(err) => Err(err),
        };
        match sent {
            Ok(kind) => info!(%user_id, kind, "account mail sent"),
            Err((kind, err)) => {
                limits::mail_unsent(&state, budget, &email);
                warn!(%user_id, kind, error = %err, "account mail failed");
            }
        }
    });
}

/// Tells the account's owner about a new way in, when account mail is on
/// and the address has mail left this hour.
fn notify_owner(state: &AppState, account: &User, news: Outgoing) {
    let Some(mailer) = state.mail.as_ref() else {
        return;
    };
    let email = validate::canonical(&account.email);
    let budget = MailBudget::Registration;
    if limits::mail_allowed(state, budget, &email) {
        send_mail(state, mailer, budget, account.id, &email, news);
    }
}

/// Mails a notice to the account from its `Notice` budget, if it has a
/// confirmed address and is neither disabled, deactivated nor deleted.
/// Returns whether one goes out.
pub(crate) async fn send_notice(
    state: &AppState,
    user_id: uuid::Uuid,
    mail: Mail,
) -> Result<bool, ApiError> {
    let account: Option<(String, Locale)> = sqlx::query_as(
        "SELECT email, locale FROM users \
         WHERE id = $1 AND email_verified_at IS NOT NULL \
           AND disabled_at IS NULL AND deactivated_at IS NULL AND deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    let Some((email, locale)) = account else {
        return Ok(false);
    };
    let allowed = limits::mail_allowed(state, MailBudget::Notice, &email);
    if allowed {
        send_mail_to(state, &email, locale, mail, MailBudget::Notice);
    }
    Ok(allowed)
}

/// Sends `mail` to an address without an account (a beta invitation, the
/// address an account left) in `locale`, after the response. The caller
/// reserved it from `budget` ([`limits::mail_allowed`]); a mail that cannot
/// be sent gives the reservation back. Does nothing without account mail.
pub fn send_mail_to(
    state: &AppState,
    address: &str,
    locale: Locale,
    mail: Mail,
    budget: MailBudget,
) {
    let Some(mailer) = state.mail.clone() else {
        limits::mail_unsent(state, budget, address);
        return;
    };
    let (state, address) = (state.clone(), address.to_owned());
    mailer.clone().spawn(async move {
        let kind = mail.kind();
        match mailer.send(&address, &mail, locale).await {
            Ok(()) => info!(kind, "mail sent"),
            Err(err) => {
                limits::mail_unsent(&state, budget, &address);
                warn!(kind, error = %err, "mail failed");
            }
        }
    });
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Peer(peer): Peer,
    Body(body): Body<LoginBody>,
) -> Result<Response, ApiError> {
    transport_allowed(&state, &headers)?;
    let mut errors = FieldErrors::new();
    let email = validate::email(&body.email, &mut errors);
    if body.password.is_empty() {
        errors.insert("password", "required");
    }
    validate::finish(errors)?;
    let typed = email.expect("validated");
    // Registration stores the ASCII form of the domain; an older account
    // may still carry the spelling that was typed.
    let ascii = validate::ascii_domain(&typed);
    let email = ascii.clone().unwrap_or_else(|| typed.clone());
    let ip = limits::client_ip(&headers, peer);
    let guess = limits::login_attempt(&state, &email, Guesser::Address(&ip))?;

    // Register never stores anything longer, so this cannot match; fail
    // before the lookup and the hash, with the same answer as a wrong
    // password.
    if body.password.chars().count() > validate::PASSWORD_MAX {
        return Err(ApiError::InvalidCredentials);
    }

    // Unknown address: `verify` runs Argon2 against a dummy hash anyway so
    // the response time does not reveal whether the account exists.
    let mut found = user::credentials_by_email(&state.db, &typed).await?;
    if found.is_none()
        && let Some(ascii) = &ascii
    {
        found = user::credentials_by_email(&state.db, ascii).await?;
    }
    // An account without a password (migration 0033) runs against the
    // dummy hash too and answers like a wrong password.
    let stored = found.as_ref().and_then(|c| c.password_hash.clone());
    let ok = password::verify(body.password, stored).await?;

    let Some(credentials) = found.filter(|_| ok) else {
        return Err(ApiError::InvalidCredentials);
    };
    limits::login_succeeded(&state, guess);
    // Only after the password matched, so the answer tells nothing to
    // someone who does not know it. A disabled account gets no new
    // confirmation link either.
    if credentials.disabled
        && let Some(refusal) = user::refusal(
            &state.db,
            credentials.id,
            state.operator_contact.as_ref(),
            body.restore,
        )
        .await?
    {
        return Err(refusal);
    }
    if !credentials.email_verified
        && let Some(mailer) = state.mail.as_ref()
    {
        if body.resend_confirmation
            && limits::mail_allowed(&state, MailBudget::Registration, &email)
        {
            send_mail(
                &state,
                mailer,
                MailBudget::Registration,
                credentials.id,
                &email,
                Outgoing::Confirm,
            );
        }
        return Err(ApiError::EmailUnverified);
    }
    let user = session::reload(&state.db, credentials.id).await?;
    let (cookies, body) = after_first_factor(&state, &headers, user, body.restore).await?;
    Ok((AppendHeaders(cookies), Json(body)).into_response())
}

/// The second step of a two-factor sign-in. A wrong code leaves the ticket
/// usable; an unknown, used or expired one answers `410 token_invalid` and
/// the person starts over. The ticket opens nothing else.
async fn login_code(
    State(state): State<AppState>,
    headers: HeaderMap,
    Body(body): Body<LoginCodeBody>,
) -> Result<Response, ApiError> {
    transport_allowed(&state, &headers)?;
    let mut tx = state.db.begin().await?;
    let user_id = tokens::take_sign_in(&mut tx, &body.ticket)
        .await?
        .ok_or(ApiError::TokenInvalid)?;
    two_factor::confirm_code(&state, &mut tx, user_id, &body.code).await?;
    tx.commit().await?;
    let user = session::reload(&state.db, user_id).await?;
    signed_in(&state, &headers, user, StatusCode::OK).await
}

/// Every sign-in that proved one factor (a password, a provider, a mailed
/// link) ends here: with a session, or while the account has two-factor on
/// with a ticket for [`login_code`] and no cookie. Only a registration, a
/// password change (it asked for a code itself), [`login_code`], a passkey
/// (both factors at once, [`passkeys`]) and an approval on a signed-in device
/// ([`device_sign_in`]) issue a session without it.
///
/// A disabled account, and a deactivated one without `restore`, is refused
/// first ([`user::refusal`]); with `restore` the session restores it, now
/// or once [`login_code`] issues it.
pub(crate) async fn after_first_factor(
    state: &AppState,
    headers: &HeaderMap,
    user: User,
    restore: bool,
) -> Result<(Vec<(HeaderName, HeaderValue)>, FirstFactor), ApiError> {
    if let Some(refusal) =
        user::refusal(&state.db, user.id, state.operator_contact.as_ref(), restore).await?
    {
        return Err(refusal);
    }
    let on = two_factor::is_on(&mut *state.db.acquire().await?, user.id).await?;
    if !on {
        let (cookies, session) = signed_in_parts(state, headers, user).await?;
        return Ok((cookies.into(), FirstFactor::SignedIn(Box::new(session))));
    }
    let ticket = tokens::issue(&state.db, user.id, Purpose::SignIn).await?;
    info!(user_id = %user.id, "two-factor code asked");
    let code = CodeRequired {
        mfa_required: true,
        ticket,
        passkey: passkeys::can_stand_in(state, user.id).await?,
    };
    Ok((Vec::new(), FirstFactor::CodeRequired(code)))
}

/// Issues a session + fresh CSRF token for `user` and builds the response.
/// A session the browser already carries is revoked first: the cookie is
/// about to be overwritten, so its row would otherwise linger until TTL.
/// A disabled account is refused here (`403 account_disabled`), whichever
/// path signed it in; a deactivated one is restored ([`signed_in_parts`]).
async fn signed_in(
    state: &AppState,
    headers: &HeaderMap,
    user: User,
    status: StatusCode,
) -> Result<Response, ApiError> {
    let (cookies, body) = signed_in_parts(state, headers, user).await?;
    Ok((status, AppendHeaders(cookies), Json(body)).into_response())
}

/// The `Set-Cookie` headers (session, CSRF) and body of a sign-in.
type SessionCookies = [(HeaderName, HeaderValue); 2];

/// [`signed_in`] for a caller that answers in its own shape
/// ([`after_first_factor`]). A deactivated account that gets here asked to
/// be restored ([`after_first_factor`] refused it otherwise, and no ticket
/// for [`login_code`] outlives a deactivation): its session restores it.
async fn signed_in_parts(
    state: &AppState,
    headers: &HeaderMap,
    user: User,
) -> Result<(SessionCookies, SessionResponse), ApiError> {
    // One read for both: a disabled account gets no session (#517), and
    // the operator flag needs the confirmation while mail is on.
    let (disabled, reason, until, verified): (bool, _, _, bool) = sqlx::query_as(
        "SELECT disabled_at IS NOT NULL, disabled_reason, disabled_until, \
             email_verified_at IS NOT NULL FROM users WHERE id = $1",
    )
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| ApiError::Internal(format!("user {} vanished mid-request", user.id)))?;
    if disabled {
        info!(user_id = %user.id, "sign-in refused, account disabled");
        return Err(user::disabled_error(
            reason,
            until,
            state.operator_contact.as_ref(),
        ));
    }
    let id = user.id;
    if user::restore(&state.db, id).await? {
        info!(user_id = %id, "account restored");
    }
    let operator = operator::access::is_operator(state, &user, verified);
    let previous = cookies::get(headers, SESSION_COOKIE);
    session::revoke_current(state, previous.as_deref()).await?;
    // Expired-row housekeeping is separate from the targeted logout.
    session::sweep_expired(&state.db).await?;
    // The row starts with the idle window and slides from there
    // (`session::touch`); the cookie outlives it (`session::COOKIE_MAX_AGE`).
    // The device is the client this answer reaches: the browser of a
    // provider's callback, the app of a desktop exchange.
    let device = device::Device::from_headers(headers);
    let (client, os) = (device.client, device.os);
    let session_token = session::create(&state.db, user.id, state.session_idle, device).await?;
    note_device(state, &user, client, os).await;
    let csrf_token = token::generate();

    let cookies = [
        session::cookie(state, session_token).header(),
        csrf_cookie(state, &csrf_token).header(),
    ];
    let body = SessionResponse {
        user: Some(user),
        csrf_token,
        operator,
        server_version: crate::SERVER_VERSION,
    };
    info!(user_id = %id, "user signed in");
    Ok((cookies, body))
}

/// Records the device of a sign-in and, when the account did not use it
/// before, mails its owner after the response (GEL-254): at most one such
/// mail an hour. A failure here never fails the sign-in.
async fn note_device(
    state: &AppState,
    user: &User,
    client: device::DeviceClient,
    os: device::DeviceOs,
) {
    match seen_devices::signed_in(&state.db, user.id, client, os).await {
        Ok(true) => {}
        Ok(false) => return,
        Err(err) => {
            warn!(error = err.code(), user_id = %user.id, "device of a sign-in not recorded");
            return;
        }
    }
    info!(user_id = %user.id, "sign-in from a new device");
    if let Some(mailer) = state.mail.as_ref()
        && limits::mail_allowed(state, MailBudget::NewSignIn, &user.email)
    {
        let at = chrono::Utc::now();
        send_mail(
            state,
            mailer,
            MailBudget::NewSignIn,
            user.id,
            &user.email,
            Outgoing::NewSignIn { client, os, at },
        );
    }
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let previous = cookies::get(&headers, SESSION_COOKIE);
    session::revoke_current(&state, previous.as_deref()).await?;
    Ok(signed_out(&state))
}

/// Clears the session cookie and rotates the CSRF token.
fn signed_out(state: &AppState) -> Response {
    let (cookies, csrf_token) = signed_out_cookies(state);
    (StatusCode::OK, cookies, Json(LogoutResponse { csrf_token })).into_response()
}

pub(crate) fn signed_out_cookies(
    state: &AppState,
) -> (AppendHeaders<[(HeaderName, HeaderValue); 2]>, String) {
    let csrf_token = token::generate();
    let cookies = AppendHeaders([
        SetCookie::clear(SESSION_COOKIE)
            .secure(state.cookie_secure)
            .header(),
        csrf_cookie(state, &csrf_token).header(),
    ]);
    (cookies, csrf_token)
}

/// Sets a new password after checking the current one. Every session of the
/// account ends, this one included, and the caller gets a fresh one: a
/// stolen cookie dies with the old password. Wrong guesses from all of the
/// account's sessions share one count, apart from sign-in, so a hijacked
/// session can neither brute-force it nor lock the owner out of signing in.
///
/// An account without a password (it signs in through a provider) sets its
/// first one without `current_password`, but only from a session signed in
/// less than [`REAUTH_WINDOW`] ago (`403 reauth_required` otherwise).
///
/// While two-factor is on it takes a code too, asked for once the password
/// was right.
async fn change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    current: CurrentSession,
    Body(body): Body<PasswordBody>,
) -> Result<Response, ApiError> {
    transport_allowed(&state, &headers)?;
    let stored = user::password_hash_by_id(&state.db, current.user.id).await?;
    let mut errors = FieldErrors::new();
    if stored.is_some() && body.current_password.is_empty() {
        errors.insert("current_password", "required");
    }
    let new_password = validate::password(&body.password, &mut errors);
    validate::finish(errors)?;
    let new_password = new_password.expect("validated");

    if let Some(stored) = stored {
        check_password(
            &state,
            &current,
            stored,
            body.current_password,
            "current_password",
        )
        .await?;
    } else {
        recently_signed_in(&current)?;
    }
    let user = current.user;

    let hash = password::hash(new_password).await?;
    let mut tx = state.db.begin().await?;
    two_factor::confirm_code(&state, &mut tx, user.id, &body.code).await?;
    let revoked = user::set_password_hash(&mut tx, user.id, &hash).await?;
    session::end(&state, tx, &revoked, EndReason::PasswordChanged).await?;
    info!(user_id = %user.id, sessions = revoked.len(), "password changed");

    let user = session::reload(&state.db, user.id).await?;
    signed_in(&state, &headers, user, StatusCode::OK).await
}

/// Whether registering needs an invitation (`API_REGISTRATION`); the
/// clients show the invitation field then.
async fn registration_status(State(state): State<AppState>) -> Json<RegistrationStatus> {
    Json(RegistrationStatus {
        mode: state.registration,
        min_age: state.min_age,
    })
}

/// Whether this instance sends account mail; the web client offers "forgot
/// password" only then.
async fn mail_status(State(state): State<AppState>) -> Json<MailStatus> {
    Json(MailStatus {
        enabled: state.mail.is_some(),
    })
}

/// Opens a confirmation link: with the account's password the address
/// counts as confirmed and this browser is signed in, whichever device
/// registered. The link alone is not enough: whoever registered someone
/// else's address would otherwise share the account its owner confirms by
/// clicking. A wrong password counts like a failed login and leaves the
/// link usable.
async fn verify_email(
    State(state): State<AppState>,
    headers: HeaderMap,
    Peer(peer): Peer,
    Body(body): Body<VerifyBody>,
) -> Result<Response, ApiError> {
    transport_allowed(&state, &headers)?;
    let user_id = tokens::peek(&state.db, &body.token, Purpose::VerifyEmail)
        .await?
        .ok_or(ApiError::TokenInvalid)?;
    if body.password.is_empty() {
        return Err(ApiError::Validation(FieldErrors::from([(
            "password", "required",
        )])));
    }
    let user = session::reload(&state.db, user_id).await?;
    let key = validate::canonical(&user.email);
    let ip = limits::client_ip(&headers, peer);
    let guess = limits::login_attempt(&state, &key, Guesser::Address(&ip))?;
    // An account without a password has no pending registration to confirm
    // (a provider's takeover clears it); `verify` then answers `wrong`.
    let stored = user::password_hash_by_id(&state.db, user_id).await?;
    let ok = body.password.chars().count() <= validate::PASSWORD_MAX
        && password::verify(body.password, stored).await?;
    if !ok {
        return Err(ApiError::Validation(FieldErrors::from([(
            "password", "wrong",
        )])));
    }
    limits::login_succeeded(&state, guess);
    // A disabled account stays unconfirmed and keeps its link (#517), and
    // so does a deactivated one until it asks to be restored.
    if let Some(refusal) = user::refusal(
        &state.db,
        user_id,
        state.operator_contact.as_ref(),
        body.restore,
    )
    .await?
    {
        return Err(refusal);
    }

    // Re-registering a pending address in the meantime replaced the token,
    // so this one may be gone already.
    let user_id = tokens::verify_email(&state.db, &body.token)
        .await?
        .ok_or(ApiError::TokenInvalid)?;
    info!(%user_id, "e-mail address confirmed");
    let user = session::reload(&state.db, user_id).await?;
    let (cookies, body) = after_first_factor(&state, &headers, user, body.restore).await?;
    Ok((AppendHeaders(cookies), Json(body)).into_response())
}

/// Mails a new confirmation link (GEL-40) if the address has an account
/// that is not confirmed and not disabled. Anyone may ask, without a
/// password: the answer is `202` either way, the link goes only to the
/// inbox and still asks for the account's password. It comes out of the
/// address's registration mails, like the link a password sign-in sends.
async fn resend_confirmation(
    State(state): State<AppState>,
    Body(body): Body<ResetRequestBody>,
) -> Result<Response, ApiError> {
    let mailer = state.mail.as_ref().ok_or(ApiError::NotFound)?;
    let mut errors = FieldErrors::new();
    let email = validate::email(&body.email, &mut errors);
    validate::finish(errors)?;
    let typed = email.expect("validated");
    // Either spelling of the domain, as at sign-in.
    let ascii = validate::ascii_domain(&typed);
    let mut found = user::credentials_by_email(&state.db, &typed).await?;
    if found.is_none()
        && let Some(ascii) = &ascii
    {
        found = user::credentials_by_email(&state.db, ascii).await?;
    }
    let email = ascii.unwrap_or(typed);

    if let Some(credentials) = found
        && !credentials.email_verified
        && !credentials.disabled
        && limits::mail_allowed(&state, MailBudget::Registration, &email)
    {
        send_confirmation(&state, mailer, credentials.id, &email);
        info!(user_id = %credentials.id, "confirmation link requested");
    }
    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({}))).into_response())
}

/// Mails `email` a new confirmation link for `user_id` after the response.
/// The caller reserved it from [`MailBudget::Registration`]; the operator
/// console sends one too (`operator::accounts`).
pub fn send_confirmation(state: &AppState, mailer: &Mailer, user_id: uuid::Uuid, email: &str) {
    send_mail(
        state,
        mailer,
        MailBudget::Registration,
        user_id,
        email,
        Outgoing::Confirm,
    );
}

/// Mails a reset link to the address if it has an account. The answer is
/// `202` either way; the link then works for an hour, once.
async fn request_password_reset(
    State(state): State<AppState>,
    Body(body): Body<ResetRequestBody>,
) -> Result<Response, ApiError> {
    let mailer = state.mail.as_ref().ok_or(ApiError::NotFound)?;
    let mut errors = FieldErrors::new();
    let email = validate::email(&body.email, &mut errors);
    validate::finish(errors)?;
    let typed = email.expect("validated");
    // Either spelling of the domain, as at sign-in.
    let ascii = validate::ascii_domain(&typed);
    let mut found = user::verified_by_email(&state.db, &typed).await?;
    if found.is_none()
        && let Some(ascii) = &ascii
    {
        found = user::verified_by_email(&state.db, ascii).await?;
    }
    let email = ascii.unwrap_or(typed);

    if let Some((user_id, _)) = found
        && limits::mail_allowed(&state, MailBudget::Reset, &email)
    {
        send_mail(
            &state,
            mailer,
            MailBudget::Reset,
            user_id,
            &email,
            Outgoing::Reset,
        );
        info!(%user_id, "password reset requested");
    }
    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({}))).into_response())
}

/// Sets a new password through a reset link. Like a password change every
/// session ends, and this browser gets a fresh one. The address counts as
/// confirmed: the link reached its inbox. The link is one factor, so an
/// account with two-factor on gets the new password but no session yet.
async fn confirm_password_reset(
    State(state): State<AppState>,
    headers: HeaderMap,
    Body(body): Body<ResetConfirmBody>,
) -> Result<Response, ApiError> {
    transport_allowed(&state, &headers)?;
    let mut errors = FieldErrors::new();
    if body.token.is_empty() {
        errors.insert("token", "required");
    }
    let new_password = validate::password(&body.password, &mut errors);
    validate::finish(errors)?;
    let new_password = new_password.expect("validated");

    // A dead link costs no Argon2 run.
    let user_id = tokens::peek(&state.db, &body.token, Purpose::ResetPassword)
        .await?
        .ok_or(ApiError::TokenInvalid)?;
    // A disabled account keeps its password (#517), and so does a
    // deactivated one until it asks to be restored.
    if let Some(refusal) = user::refusal(
        &state.db,
        user_id,
        state.operator_contact.as_ref(),
        body.restore,
    )
    .await?
    {
        return Err(refusal);
    }
    let hash = password::hash(new_password).await?;
    let mut tx = state.db.begin().await?;
    let reset = tokens::reset_password(&mut tx, &body.token, &hash)
        .await?
        .ok_or(ApiError::TokenInvalid)?;
    session::end(&state, tx, &reset.revoked, EndReason::PasswordChanged).await?;
    info!(
        user_id = %reset.user_id,
        sessions = reset.revoked.len(),
        providers_removed = reset.providers_removed,
        "password reset"
    );

    let user = session::reload(&state.db, reset.user_id).await?;
    let (cookies, next) = after_first_factor(&state, &headers, user, body.restore).await?;
    let body = ResetResponse {
        next,
        providers_removed: reset.providers_removed,
    };
    Ok((AppendHeaders(cookies), Json(body)).into_response())
}

/// Where a reset leads, and how many provider sign-ins it removed, so the
/// client can say so.
#[derive(Serialize)]
struct ResetResponse {
    #[serde(flatten)]
    next: FirstFactor,
    providers_removed: u64,
}

/// Without `Secure` cookies a session may only be issued to a loopback host,
/// where nothing crosses a network. A request without `Host` is no browser
/// and has no cookie jar to protect.
fn transport_allowed(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    if state.cookie_secure || state.allow_plain_http {
        return Ok(());
    }
    match headers.get(HOST).and_then(|value| value.to_str().ok()) {
        Some(host) if !cookies::is_loopback_host(host) => Err(ApiError::InsecureTransport),
        _ => Ok(()),
    }
}

/// Bootstrap for the web client: who am I (if anyone) and which CSRF token
/// do I send. Issues the CSRF cookie when the browser has none yet.
async fn current_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    MaybeUser(user): MaybeUser,
) -> Result<Response, ApiError> {
    let existing = cookies::get(&headers, CSRF_COOKIE).filter(|value| token::is_valid(value));
    let (csrf_token, set_cookie) = match existing {
        Some(value) => (value, None),
        None => {
            let fresh = token::generate();
            let cookie = csrf_cookie(&state, &fresh);
            (fresh, Some(cookie))
        }
    };

    let operator = match &user {
        Some(user) => operator::access::is_signed_in_operator(&state, user).await?,
        None => false,
    };
    let body = Json(SessionResponse {
        user,
        csrf_token,
        operator,
        server_version: crate::SERVER_VERSION,
    });
    Ok(match set_cookie {
        Some(cookie) => (AppendHeaders([cookie.header()]), body).into_response(),
        None => body.into_response(),
    })
}

pub(crate) fn csrf_cookie(state: &AppState, value: &str) -> SetCookie {
    SetCookie::new(CSRF_COOKIE, value, CSRF_COOKIE_MAX_AGE_SECS).secure(state.cookie_secure)
}
