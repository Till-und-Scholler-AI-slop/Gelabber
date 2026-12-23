//! One typed function per REST route the web client calls (web/src/*/api.ts,
//! backend/api/src). Paths are relative to `/api`; query values and path
//! segments are encoded like the browser does.

use reqwest::Method;
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::forums::{
    CreatedPost, ForumTag, ForumTagPatch, PostBody, PostCard, PostPage, PostPatch, PostQuery,
};
use crate::http::{ApiError, Download, Http, encode_component, query};
use crate::models::*;

/// The positions one `PUT /messages/read-restore` takes.
pub const READ_RESTORE_MAX: usize = 500;

/// The mentions one `GET /me/mentions` page holds (the route's default).
pub const MENTIONS_PAGE: u32 = 30;

/// How many requests to join one call declines at most.
const JOIN_REQUESTS_AT_ONCE: usize = 100;

type Result<T> = std::result::Result<T, ApiError>;

/// The body of a kick or a ban.
#[derive(Serialize)]
struct Moderation<'a> {
    user_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'a str>,
    /// A ban's only (GEL-118).
    #[serde(skip_serializing_if = "Option::is_none")]
    delete_messages_seconds: Option<DeleteMessages>,
}

impl<'a> Moderation<'a> {
    fn new(user_id: Uuid, reason: Option<&'a str>) -> Self {
        Self {
            user_id,
            reason: given(reason),
            delete_messages_seconds: None,
        }
    }
}

/// The body of a bulk ban or kick (GEL-121): [`Moderation`] for several.
#[derive(Serialize)]
struct BulkModeration<'a> {
    user_ids: &'a [Uuid],
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delete_messages_seconds: Option<DeleteMessages>,
}

/// A moderation reason trimmed; a blank one is none and is left out.
fn given(reason: Option<&str>) -> Option<&str> {
    reason.map(str::trim).filter(|r| !r.is_empty())
}

/// Whom a friend request goes to (#563): someone the user can see, or the
/// owner of a friend code or a username (GEL-269).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FriendTarget {
    User(Uuid),
    Code(String),
    Username(String),
}

/// Where [`Http::search_messages`] looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchScope {
    Channel(Uuid),
    /// Every channel of the server whose chat this account reads.
    Server(Uuid),
    /// Every DM of the list.
    Dms,
}

/// What [`Http::search_messages`] looks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub q: String,
    pub author: Option<Uuid>,
    pub mentions: Option<Uuid>,
    /// `file`, `image`, `video`, `link`: all of them.
    pub has: Vec<&'static str>,
    /// Sent at or after this.
    pub since: Option<Timestamp>,
    /// Sent before this.
    pub until: Option<Timestamp>,
    pub oldest_first: bool,
}

/// Paging of `GET /api/channels/{id}/messages`; `before` and `after` take
/// `ts|uuid` cursors ([`Message::cursor`]), a message id or a time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryQuery {
    pub before: Option<String>,
    pub after: Option<String>,
    /// 1..=100; the server defaults to 50.
    pub limit: Option<u32>,
}

impl HistoryQuery {
    pub fn latest(limit: u32) -> Self {
        Self {
            limit: Some(limit),
            ..Self::default()
        }
    }

    pub fn before(cursor: String, limit: u32) -> Self {
        Self {
            before: Some(cursor),
            limit: Some(limit),
            ..Self::default()
        }
    }

    pub fn after(cursor: String, limit: u32) -> Self {
        Self {
            after: Some(cursor),
            limit: Some(limit),
            ..Self::default()
        }
    }
}

/// `body` with the two-factor `code` of a change that asks for one.
fn with_code(mut body: serde_json::Value, code: Option<&str>) -> serde_json::Value {
    if let Some(code) = code {
        body["code"] = code.into();
    }
    body
}

/// Version 1 of the theme document, for a server without version 2 (remove
/// in v0.33).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ThemeDocumentV1 {
    version: u8,
    revision: i64,
    active: String,
    custom_themes: Vec<Theme>,
}

impl ThemeDocumentV1 {
    fn of(doc: &ThemeDocument) -> Self {
        let active = match doc.active.as_str() {
            "light-dark-sidebars" | "high-contrast-light" => "light",
            "high-contrast-dark" => "dark",
            id => id,
        };
        Self {
            version: 1,
            revision: doc.revision,
            active: active.into(),
            custom_themes: doc
                .custom_themes
                .iter()
                .map(|theme| Theme {
                    version: 1,
                    colors: ThemeColors {
                        sidebar_text: None,
                        sidebar_muted: None,
                        ..theme.colors.clone()
                    },
                    gradients: None,
                    ..theme.clone()
                })
                .collect(),
        }
    }
}

/// A version 1 answer as the document the app works with.
fn themes_v1(answer: Result<ThemeDocument>) -> Result<ThemeDocument> {
    answer.map(|doc| ThemeDocument { version: 2, ..doc })
}

fn webhook_path(channel: Uuid, webhook: Uuid) -> String {
    format!("/channels/{channel}/webhooks/{webhook}")
}

impl Http {
    // ------------------------------------------------------------- auth

    /// `GET /api/auth/session`, typed. Never 401; `user: None` = signed out.
    pub async fn auth_session(&self) -> Result<SessionResponse> {
        let value = self.session().await?;
        serde_json::from_value(value).map_err(|e| ApiError::Decode(format!("/auth/session: {e}")))
    }

    /// `POST /api/auth/login`, typed; adopts the rotated CSRF token. For
    /// accounts without two-factor sign-in: with it, [`Http::login`].
    pub async fn sign_in(&self, email: &str, password: &str) -> Result<SessionResponse> {
        if self.csrf_token().is_none() {
            self.session().await?;
        }
        self.send(
            Method::POST,
            "/auth/login",
            &json!({"email": email, "password": password}),
        )
        .await
    }

    /// `POST /api/auth/register`: `user` set = signed in; otherwise
    /// `verification_sent` says a mail went out.
    pub async fn register(
        &self,
        email: &str,
        password: &str,
        name: &str,
        username: &str,
    ) -> Result<RegisterResponse> {
        self.register_with(&RegisterBody::new(email, password, name, username))
            .await
    }

    pub async fn logout(&self) -> Result<CsrfResponse> {
        self.send_empty(Method::POST, "/auth/logout").await
    }

    /// Changes the password; this client gets a fresh session, all others
    /// are revoked. `code`: with two-factor sign-in.
    pub async fn change_password(
        &self,
        current_password: &str,
        password: &str,
        code: Option<&str>,
    ) -> Result<SessionResponse> {
        self.send(
            Method::POST,
            "/auth/password",
            &with_code(
                json!({"current_password": current_password, "password": password}),
                code,
            ),
        )
        .await
    }

    /// `POST /api/auth/email` (GEL-273): a new address for the account.
    /// `current_password` is empty for an account without one, which may
    /// get `403 reauth_required` instead. `code`: with two-factor sign-in.
    pub async fn change_email(
        &self,
        email: &str,
        current_password: &str,
        code: Option<&str>,
    ) -> Result<EmailChange> {
        /// `202 {"confirmation_sent": true}` or `200 {"user": …}`.
        #[derive(serde::Deserialize)]
        struct Answer {
            #[serde(default)]
            user: Option<User>,
        }
        let answer: Answer = self
            .send(
                Method::POST,
                "/auth/email",
                &with_code(
                    json!({"email": email, "current_password": current_password}),
                    code,
                ),
            )
            .await?;
        Ok(match answer.user {
            Some(user) => EmailChange::Changed(Box::new(user)),
            None => EmailChange::ConfirmationSent,
        })
    }

    /// `GET /api/auth/mail`: whether the instance sends account mail.
    pub async fn mail_status(&self) -> Result<MailStatus> {
        self.get("/auth/mail").await
    }

    /// `restore`: as [`Http::login`]; `account_deactivated` leaves the
    /// link unused.
    pub async fn verify_email(
        &self,
        token: &str,
        password: &str,
        restore: Restore,
    ) -> Result<SignIn> {
        self.post_sign_in(
            "/auth/verify-email",
            json!({"token": token, "password": password}),
            restore,
        )
        .await
        .map(|(signed_in, _)| signed_in)
    }

    /// Always `202 {}` (also for unknown addresses); 404 without mail.
    pub async fn request_password_reset(&self, email: &str) -> Result<()> {
        let _: serde_json::Value = self
            .send(
                Method::POST,
                "/auth/password-reset",
                &json!({"email": email}),
            )
            .await?;
        Ok(())
    }

    /// Sets the new password and signs in; with how many provider sign-ins
    /// that removed. `restore`: as [`Http::login`]; `account_deactivated`
    /// leaves the link unused and the password as it was.
    pub async fn confirm_password_reset(
        &self,
        token: &str,
        password: &str,
        restore: Restore,
    ) -> Result<(SignIn, u64)> {
        let (signed_in, answer) = self
            .post_sign_in(
                "/auth/password-reset/confirm",
                json!({"token": token, "password": password}),
                restore,
            )
            .await?;
        Ok((signed_in, answer["providers_removed"].as_u64().unwrap_or(0)))
    }

    /// `POST /api/auth/login/mfa`: ends a sign-in that came back with
    /// [`SignIn::CodeRequired`], by a code of the authenticator app or a
    /// recovery code. The session as `GET /api/auth/session` answers it.
    /// `410 token_invalid` once the ticket is used or too old.
    pub async fn sign_in_code(&self, ticket: &str, code: &str) -> Result<serde_json::Value> {
        let _: serde_json::Value = self
            .send(
                Method::POST,
                "/auth/login/mfa",
                &json!({"ticket": ticket, "code": code}),
            )
            .await?;
        // A new session has a new CSRF token.
        self.session().await
    }

    /// `POST /api/auth/totp/setup`: a new secret, which counts only once
    /// [`Self::totp_confirm`] proved it. `403 reauth_required` for an
    /// account without a password that signed in too long ago.
    pub async fn totp_setup(&self, current_password: Option<&str>) -> Result<TotpSetup> {
        let body = match current_password {
            Some(password) => json!({"current_password": password}),
            None => json!({}),
        };
        self.send(Method::POST, "/auth/totp/setup", &body).await
    }

    /// `POST /api/auth/totp/confirm`: turns two-factor sign-in on.
    pub async fn totp_confirm(&self, code: &str) -> Result<RecoveryCodes> {
        self.send(Method::POST, "/auth/totp/confirm", &json!({"code": code}))
            .await
    }

    /// `DELETE /api/auth/totp`: turns two-factor sign-in off.
    pub async fn totp_disable(&self, code: &str) -> Result<SignInMethods> {
        self.send(Method::DELETE, "/auth/totp", &json!({"code": code}))
            .await
    }

    /// `POST /api/auth/recovery-codes`: ten new ones; the old stop working.
    pub async fn new_recovery_codes(&self, code: &str) -> Result<RecoveryCodes> {
        self.send(Method::POST, "/auth/recovery-codes", &json!({"code": code}))
            .await
    }

    /// `GET /api/auth/providers`: the sign-in providers the instance
    /// offers, and whether it takes passkeys.
    pub async fn auth_providers(&self) -> Result<AuthProviders> {
        self.get("/auth/providers").await
    }

    /// `POST /api/auth/passkey/desktop/exchange`: trades the code the
    /// loopback receiver got after a passkey sign-in in the browser,
    /// proven by the flow's PKCE verifier. Signs in like the OIDC
    /// exchange's `signed_in`; `410 token_invalid` for a used or foreign
    /// code.
    pub async fn passkey_exchange(&self, code: &str, verifier: &str) -> Result<SessionResponse> {
        self.send(
            Method::POST,
            "/auth/passkey/desktop/exchange",
            &json!({"code": code, "verifier": verifier}),
        )
        .await
    }

    /// `DELETE /api/auth/passkeys/{id}`, confirmed by the password, or by
    /// `code` while two-factor sign-in is on. `409 last_sign_in_method`
    /// when the account could not sign in any more.
    pub async fn remove_passkey(
        &self,
        id: &str,
        current_password: Option<&str>,
        code: Option<&str>,
    ) -> Result<SignInMethods> {
        let mut body = json!({});
        if let Some(password) = current_password {
            body["current_password"] = password.into();
        }
        self.send(
            Method::DELETE,
            &format!("/auth/passkeys/{}", encode_component(id)),
            &with_code(body, code),
        )
        .await
    }

    /// `POST /api/auth/oidc/{provider}/start`, desktop variant: the URL of
    /// the provider's sign-in page for the system browser. The flow in
    /// `oidc.rs` makes `desktop` and runs the rest.
    pub async fn oidc_start(
        &self,
        provider: &str,
        start: &OidcStart,
        desktop: &OidcDesktop,
    ) -> Result<String> {
        #[derive(Serialize)]
        struct Body<'a> {
            #[serde(flatten)]
            start: &'a OidcStart,
            desktop: &'a OidcDesktop,
        }
        let answer: OidcStartResponse = self
            .send(
                Method::POST,
                &format!("/auth/oidc/{}/start", encode_component(provider)),
                &Body { start, desktop },
            )
            .await?;
        Ok(answer.url)
    }

    /// `POST /api/auth/oidc/desktop/exchange`: trades the code the loopback
    /// receiver got, proven by the flow's PKCE verifier. `signed_in` puts
    /// the session cookie into the jar and rotates CSRF, as [`Self::sign_in`].
    /// A refusal keeps its body: `oidc_account_unverified` names the
    /// provider's address in `email`.
    pub async fn oidc_exchange(
        &self,
        code: &str,
        verifier: &str,
    ) -> std::result::Result<OidcExchange, Box<(ApiError, serde_json::Value)>> {
        self.send_keeping_refusal(
            Method::POST,
            "/auth/oidc/desktop/exchange",
            &json!({"code": code, "verifier": verifier}),
        )
        .await
    }

    /// `POST /api/auth/oidc/pending`: the first sign-in a name-step token
    /// stands for; does not use it up.
    pub async fn oidc_pending(&self, token: &str) -> Result<OidcPending> {
        self.send(Method::POST, "/auth/oidc/pending", &json!({"token": token}))
            .await
    }

    /// `POST /api/auth/oidc/complete` with the desktop flow's verifier:
    /// creates the account with its chosen names and signs it in. With
    /// where the sign-in was headed, e.g. an invite.
    pub async fn oidc_complete(
        &self,
        token: &str,
        name: &str,
        username: &str,
        verifier: &str,
        consent: Consent,
    ) -> Result<(SignIn, Option<String>)> {
        let (signed_in, answer) = self
            .post_sign_in(
                "/auth/oidc/complete",
                // The language the app shows becomes the account's.
                json!({
                    "token": token,
                    "name": name,
                    "username": username,
                    "verifier": verifier,
                    "locale": gelabber_i18n::get().as_str(),
                    "accept_terms": consent.accept_terms,
                    "age_confirmed": consent.age_confirmed,
                }),
                Restore::No,
            )
            .await?;
        Ok((signed_in, answer["redirect"].as_str().map(str::to_owned)))
    }

    /// `GET /api/auth/methods`: password and providers of the account.
    pub async fn sign_in_methods(&self) -> Result<SignInMethods> {
        self.get("/auth/methods").await
    }

    /// Detaches a provider; `409 password_required` when the account would
    /// keep no password, no other provider and no passkey.
    pub async fn disconnect_provider(&self, provider: &str) -> Result<SignInMethods> {
        self.send_empty(
            Method::DELETE,
            &format!("/auth/oidc/{}", encode_component(provider)),
        )
        .await
    }

    /// The first password of an account that signs in only through a
    /// provider (no `current_password`). Needs a recent sign-in
    /// (`403 reauth_required`); like [`Self::change_password`], this client
    /// gets a fresh session and all others are revoked. `code`: with
    /// two-factor sign-in.
    pub async fn set_password(
        &self,
        password: &str,
        code: Option<&str>,
    ) -> Result<SessionResponse> {
        self.send(
            Method::POST,
            "/auth/password",
            &with_code(json!({"password": password}), code),
        )
        .await
    }

    /// `GET /api/auth/registration`: whether registering needs a code, and
    /// the minimum age a new account confirms.
    pub async fn registration_status(&self) -> Result<RegistrationStatus> {
        self.get("/auth/registration").await
    }

    /// [`Self::register`] with the whole body, e.g. with the codes that
    /// admit a new account on an invitation-only instance.
    pub async fn register_with(&self, body: &RegisterBody) -> Result<RegisterResponse> {
        if self.csrf_token().is_none() {
            self.session().await?;
        }
        self.send(Method::POST, "/auth/register", body).await
    }

    /// `GET /api/auth/sessions`: the account's live sessions, this one
    /// first, then by last use.
    pub async fn sessions(&self) -> Result<Vec<DeviceSession>> {
        self.get::<DeviceSessions>("/auth/sessions")
            .await
            .map(|answer| answer.sessions.0)
    }

    /// Signs another session of the account out (`204`, its sockets
    /// close), with the current password; an account without one sends ""
    /// and needs a recent sign-in (`403 reauth_required`). `422` with
    /// `current_password` `required` or `wrong`; `404` for one that is gone
    /// already. This app's own session signs out through [`Self::logout`].
    pub async fn revoke_session(&self, id: Uuid, current_password: &str) -> Result<()> {
        let _: serde_json::Value = self
            .send(
                Method::DELETE,
                &format!("/auth/sessions/{id}"),
                &json!({ "current_password": current_password }),
            )
            .await?;
        Ok(())
    }

    /// `POST /api/auth/sessions/revoke-others` (GEL-139): every session of
    /// the account but this one, with the same check as
    /// [`Self::revoke_session`]. `204`; this app stays signed in.
    pub async fn revoke_other_sessions(&self, current_password: &str) -> Result<()> {
        let _: serde_json::Value = self
            .send(
                Method::POST,
                "/auth/sessions/revoke-others",
                &json!({ "current_password": current_password }),
            )
            .await?;
        Ok(())
    }

    // --------------------------------------------------------------- me

    pub async fn me(&self) -> Result<User> {
        self.get("/me").await
    }

    pub async fn update_me(&self, patch: &ProfilePatch) -> Result<User> {
        self.send(Method::PATCH, "/me", patch).await
    }

    /// Saves the account's language or time format, whichever `change` has.
    pub async fn set_locale(&self, change: &LocaleBody) -> Result<LocaleBody> {
        self.send(Method::PUT, "/me/locale", change).await
    }

    /// Raw PNG/JPEG/WebP, at most 256×256 and 512 KiB.
    pub async fn upload_avatar(&self, content_type: &str, data: Vec<u8>) -> Result<User> {
        self.send_bytes(Method::PUT, "/me/avatar", content_type, data)
            .await
    }

    /// `GET /api/me/avatars` (GEL-332).
    pub async fn recent_avatars(&self) -> Result<Vec<RecentAvatar>> {
        self.get("/me/avatars").await
    }

    /// `PUT /api/me/avatar/{file}`: a recent upload becomes the picture
    /// again, and the one it replaces joins the recent ones.
    pub async fn use_recent_avatar(&self, file: Uuid) -> Result<User> {
        self.send_empty(Method::PUT, &format!("/me/avatar/{file}"))
            .await
    }

    /// `DELETE /api/me/avatars/{file}` (`204`): the recent upload is
    /// deleted for good.
    pub async fn remove_recent_avatar(&self, file: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/me/avatars/{file}"))
            .await
    }

    /// Raw PNG/JPEG/WebP, at most 960×320 and 1 MiB.
    pub async fn upload_banner(&self, content_type: &str, data: Vec<u8>) -> Result<User> {
        self.send_bytes(Method::PUT, "/me/banner", content_type, data)
            .await
    }

    /// `server`: with what `user` shows there (GEL-94).
    pub async fn user_profile(&self, user: Uuid, server: Option<Uuid>) -> Result<PublicProfile> {
        let query = server.map_or_else(String::new, |server| format!("?server={server}"));
        self.get(&format!("/users/{user}{query}")).await
    }

    /// The account's themes; from a server without version 2 of the
    /// document what version 1 holds (remove in v0.33).
    pub async fn themes(&self) -> Result<ThemeDocument> {
        match self.get("/me/themes/v2").await {
            Err(e) if e.status() == Some(404) => themes_v1(self.get("/me/themes").await),
            answer => answer,
        }
    }

    /// Send the document with the revision last read; `409 theme_conflict`
    /// when another device saved meanwhile. A server without version 2
    /// stores it without what version 1 has no place for: the System pair,
    /// sidebar colours and the presets since then, which become the
    /// Gelabber theme of their mode (remove in v0.33).
    pub async fn put_themes(&self, doc: &ThemeDocument) -> Result<ThemeDocument> {
        match self.send(Method::PUT, "/me/themes/v2", doc).await {
            Err(e) if e.status() == Some(404) => {
                let old = ThemeDocumentV1::of(doc);
                themes_v1(self.send(Method::PUT, "/me/themes", &old).await)
            }
            answer => answer,
        }
    }

    /// `GET /api/me/upload-quota` (GEL-227).
    pub async fn upload_quota(&self) -> Result<UploadQuota> {
        self.get("/me/upload-quota").await
    }

    /// `GET /api/me/export`.
    pub async fn export_status(&self) -> Result<ExportStatus> {
        self.get("/me/export").await
    }

    /// `POST /api/me/export` (202): a new archive of the chosen parts,
    /// replacing a failed or day-old one. `409 export_pending` while one is
    /// being built, `429 rate_limited` (with `retry_after`) within a day of
    /// the last.
    pub async fn request_export(&self, options: &ExportOptions) -> Result<ExportStatus> {
        self.send(Method::POST, "/me/export", options).await
    }

    /// `GET /api/me/deletion` (GEL-291): the grace period a deletion
    /// confirmed now gets, and its end.
    pub async fn deletion_terms(&self) -> Result<DeletionTerms> {
        self.get("/me/deletion").await
    }

    /// `DELETE /api/me`. `202` ends this session (the server clears the
    /// cookie) and the account, at once or after its grace period
    /// ([`Self::deletion_terms`]); `409 owns_servers` names the servers in
    /// the way. Field codes as `password`/`email`: `required`, `wrong`.
    /// `code`: with two-factor sign-in. `keep_messages`: the messages stay
    /// for others without the name; always sent, as a server reads a
    /// missing one as `false`.
    pub async fn delete_account(
        &self,
        confirmation: &DeleteConfirmation,
        code: Option<&str>,
        keep_messages: bool,
    ) -> Result<AccountClosing> {
        self.close_account(
            Method::DELETE,
            "/me",
            confirmation,
            code,
            Some(keep_messages),
        )
        .await
    }

    /// `POST /api/me/deactivate` (GEL-287): as [`Self::delete_account`],
    /// with the same body and answers, but the account stays and signing
    /// in with `restore` brings it back. Every session of it ends.
    pub async fn deactivate_account(
        &self,
        confirmation: &DeleteConfirmation,
        code: Option<&str>,
    ) -> Result<AccountClosing> {
        self.close_account(Method::POST, "/me/deactivate", confirmation, code, None)
            .await
    }

    async fn close_account(
        &self,
        method: Method,
        path: &str,
        confirmation: &DeleteConfirmation,
        code: Option<&str>,
        keep_messages: Option<bool>,
    ) -> Result<AccountClosing> {
        #[derive(Serialize)]
        struct Body<'a> {
            #[serde(flatten)]
            confirmation: &'a DeleteConfirmation,
            #[serde(skip_serializing_if = "Option::is_none")]
            code: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            keep_messages: Option<bool>,
        }
        let body = Body {
            confirmation,
            code,
            keep_messages,
        };
        let refusal = match self
            .send_keeping_refusal::<_, serde_json::Value>(method, path, &body)
            .await
        {
            Ok(_) => return Ok(AccountClosing::Done),
            Err(refusal) => refusal,
        };
        let (error, body) = *refusal;
        if error.code() != "owns_servers" {
            return Err(error);
        }
        let servers = body
            .get("servers")
            .cloned()
            .and_then(|list| serde_json::from_value::<Lenient<OwnedServer>>(list).ok())
            .map(|Lenient(list)| list)
            .unwrap_or_default();
        Ok(AccountClosing::OwnsServers(servers))
    }

    // ---------------------------------------------------------- servers

    pub async fn servers(&self) -> Result<Vec<Server>> {
        self.get("/servers").await.map(|Lenient(v)| v)
    }

    pub async fn server(&self, id: Uuid) -> Result<ServerDetail> {
        self.get(&format!("/servers/{id}")).await
    }

    /// `template` is a [`StarterLayout`]'s id or a template link's code
    /// (GEL-142); without one the server starts with the usual channels.
    pub async fn create_server(&self, name: &str, template: Option<&str>) -> Result<ServerDetail> {
        let mut body = json!({"name": name});
        if let Some(template) = template {
            body["template"] = json!(template);
        }
        self.send(Method::POST, "/servers", &body).await
    }

    /// The layouts "Server erstellen" offers (GEL-142).
    pub async fn starter_layouts(&self) -> Result<Vec<StarterLayout>> {
        self.get("/templates").await.map(|Lenient(v)| v)
    }

    /// What a template link holds. `410 template_invalid` for every code
    /// without a usable template.
    pub async fn template_preview(&self, code: &str) -> Result<TemplatePreview> {
        self.get(&format!("/templates/{}", encode_component(code)))
            .await
    }

    /// The server's numbers per week, for `manage_server` (GEL-288).
    pub async fn server_stats(&self, server: Uuid) -> Result<ServerStats> {
        self.get(&format!("/servers/{server}/stats")).await
    }

    /// The server's template link and its structure now, for the owner.
    pub async fn own_template(&self, server: Uuid) -> Result<OwnTemplate> {
        self.get(&format!("/servers/{server}/template")).await
    }

    /// Saves the server's structure as a link; the link it already has
    /// stays as it is.
    pub async fn create_template(&self, server: Uuid) -> Result<ServerTemplate> {
        self.send_empty(Method::POST, &format!("/servers/{server}/template"))
            .await
    }

    /// Saves the structure of now under the link the server has.
    pub async fn sync_template(&self, server: Uuid) -> Result<ServerTemplate> {
        self.send_empty(Method::PUT, &format!("/servers/{server}/template"))
            .await
    }

    pub async fn delete_template(&self, server: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/servers/{server}/template"))
            .await
    }

    /// `<origin>/template/<code>`, as the web shares it.
    pub fn template_link(&self, code: &str) -> String {
        self.url(&format!("/template/{code}"))
    }

    pub async fn update_server(&self, id: Uuid, patch: &ServerPatch) -> Result<UpdatedServer> {
        self.send(Method::PATCH, &format!("/servers/{id}"), patch)
            .await
    }

    /// Owner only.
    pub async fn delete_server(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/servers/{id}"))
            .await
    }

    pub async fn leave_server(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::POST, &format!("/servers/{id}/leave"))
            .await
    }

    pub async fn upload_server_icon(
        &self,
        id: Uuid,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<Server> {
        self.send_bytes(
            Method::PUT,
            &format!("/servers/{id}/icon"),
            content_type,
            data,
        )
        .await
    }

    pub async fn remove_server_icon(&self, id: Uuid) -> Result<Server> {
        self.send_empty(Method::DELETE, &format!("/servers/{id}/icon"))
            .await
    }

    /// The server's banner (GEL-130), a still of at most 960×320.
    pub async fn upload_server_banner(
        &self,
        id: Uuid,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<Server> {
        self.send_bytes(
            Method::PUT,
            &format!("/servers/{id}/banner"),
            content_type,
            data,
        )
        .await
    }

    pub async fn remove_server_banner(&self, id: Uuid) -> Result<Server> {
        self.send_empty(Method::DELETE, &format!("/servers/{id}/banner"))
            .await
    }

    /// Adds one of the server's own emoji (`manage_server`, GEL-349).
    pub async fn add_server_emoji(
        &self,
        server: Uuid,
        name: &str,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<ServerEmoji> {
        let query = query(&[("name", Some(name.to_owned()))]);
        self.send_bytes(
            Method::POST,
            &format!("/servers/{server}/emoji{query}"),
            content_type,
            data,
        )
        .await
    }

    pub async fn rename_server_emoji(
        &self,
        server: Uuid,
        emoji: Uuid,
        name: &str,
    ) -> Result<ServerEmoji> {
        self.send(
            Method::PATCH,
            &format!("/servers/{server}/emoji/{emoji}"),
            &json!({"name": name}),
        )
        .await
    }

    pub async fn delete_server_emoji(&self, server: Uuid, emoji: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/servers/{server}/emoji/{emoji}"))
            .await
    }

    /// The server's bots (GEL-292); this and the next calls need
    /// `manage_server`.
    pub async fn bots(&self, server: Uuid) -> Result<Vec<Bot>> {
        self.get(&format!("/servers/{server}/bots")).await
    }

    pub async fn create_bot(&self, server: Uuid, name: &str) -> Result<BotToken> {
        self.send(
            Method::POST,
            &format!("/servers/{server}/bots"),
            &json!({"name": name}),
        )
        .await
    }

    pub async fn rename_bot(&self, server: Uuid, bot: Uuid, name: &str) -> Result<Bot> {
        self.send(
            Method::PATCH,
            &format!("/servers/{server}/bots/{bot}"),
            &json!({"name": name}),
        )
        .await
    }

    /// Ends the bot's token and answers its new one.
    pub async fn new_bot_token(&self, server: Uuid, bot: Uuid) -> Result<BotToken> {
        self.send_empty(Method::POST, &format!("/servers/{server}/bots/{bot}/token"))
            .await
    }

    pub async fn upload_bot_picture(
        &self,
        server: Uuid,
        bot: Uuid,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<Bot> {
        self.send_bytes(
            Method::PUT,
            &format!("/servers/{server}/bots/{bot}/avatar"),
            content_type,
            data,
        )
        .await
    }

    pub async fn remove_bot_picture(&self, server: Uuid, bot: Uuid) -> Result<Bot> {
        self.send_empty(
            Method::DELETE,
            &format!("/servers/{server}/bots/{bot}/avatar"),
        )
        .await
    }

    pub async fn delete_bot(&self, server: Uuid, bot: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/servers/{server}/bots/{bot}"))
            .await
    }

    /// The webhooks of the server's text channels the caller sees (GEL-337);
    /// this and the next calls need `manage_server`.
    pub async fn webhooks(&self, server: Uuid) -> Result<Vec<Webhook>> {
        self.get(&format!("/servers/{server}/webhooks")).await
    }

    pub async fn create_webhook(&self, channel: Uuid, name: &str) -> Result<NewWebhook> {
        self.send(
            Method::POST,
            &format!("/channels/{channel}/webhooks"),
            &json!({"name": name}),
        )
        .await
    }

    pub async fn update_webhook(
        &self,
        channel: Uuid,
        webhook: Uuid,
        patch: &WebhookPatch,
    ) -> Result<Webhook> {
        self.send(Method::PATCH, &webhook_path(channel, webhook), patch)
            .await
    }

    /// Ends the webhook's address and answers its new one.
    pub async fn new_webhook_token(&self, channel: Uuid, webhook: Uuid) -> Result<NewWebhook> {
        let path = format!("{}/token", webhook_path(channel, webhook));
        self.send_empty(Method::POST, &path).await
    }

    pub async fn upload_webhook_picture(
        &self,
        channel: Uuid,
        webhook: Uuid,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<Webhook> {
        let path = format!("{}/avatar", webhook_path(channel, webhook));
        self.send_bytes(Method::PUT, &path, content_type, data)
            .await
    }

    pub async fn remove_webhook_picture(&self, channel: Uuid, webhook: Uuid) -> Result<Webhook> {
        let path = format!("{}/avatar", webhook_path(channel, webhook));
        self.send_empty(Method::DELETE, &path).await
    }

    pub async fn delete_webhook(&self, channel: Uuid, webhook: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &webhook_path(channel, webhook))
            .await
    }

    /// `reason` goes to the audit log (GEL-140); blank is none and is
    /// left out.
    pub async fn kick(&self, server: Uuid, user: Uuid, reason: Option<&str>) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/servers/{server}/kick"),
            &Moderation::new(user, reason),
        )
        .await
    }

    /// As [`Http::kick`]; `delete` also deletes the member's recent
    /// messages in the server (GEL-118).
    pub async fn ban(
        &self,
        server: Uuid,
        user: Uuid,
        reason: Option<&str>,
        delete: DeleteMessages,
    ) -> Result<()> {
        let body = Moderation {
            delete_messages_seconds: Some(delete),
            ..Moderation::new(user, reason)
        };
        self.send(Method::POST, &format!("/servers/{server}/ban"), &body)
            .await
    }

    /// A timeout for `user` (GEL-113), or a new end for the running one;
    /// `reason` as in [`Http::kick`]. Answers the end.
    pub async fn timeout(
        &self,
        server: Uuid,
        user: Uuid,
        seconds: u32,
        reason: Option<&str>,
    ) -> Result<TimeoutSet> {
        let reason = reason.map(str::trim).filter(|r| !r.is_empty());
        self.send(
            Method::PUT,
            &format!("/servers/{server}/members/{user}/timeout"),
            &Timeout {
                seconds,
                reason: reason.map(str::to_owned),
            },
        )
        .await
    }

    /// Lifts `user`'s timeout; also answers when none runs.
    pub async fn lift_timeout(&self, server: Uuid, user: Uuid) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/servers/{server}/members/{user}/timeout"),
        )
        .await
    }

    /// The caller's own texts in `server`: the nickname (GEL-91), "Über
    /// mich" and the pronouns (GEL-94). Answers all the server keeps.
    pub async fn set_server_texts(
        &self,
        server: Uuid,
        texts: &ServerProfilePatch,
    ) -> Result<ServerProfile> {
        self.send(
            Method::PATCH,
            &format!("/servers/{server}/members/me"),
            texts,
        )
        .await
    }

    /// The caller's own picture or banner in `server` (GEL-94), under the
    /// rules of [`Self::upload_avatar`] and [`Self::upload_banner`]; a
    /// still.
    pub async fn upload_server_picture(
        &self,
        server: Uuid,
        picture: ServerPicture,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<ServerProfile> {
        let path = format!("/servers/{server}/members/me/{}", picture.name());
        self.send_bytes(Method::PUT, &path, content_type, data)
            .await
    }

    /// The account's picture or banner shows in `server` again; also
    /// answers when none was set there.
    pub async fn remove_server_picture(
        &self,
        server: Uuid,
        picture: ServerPicture,
    ) -> Result<ServerProfile> {
        let path = format!("/servers/{server}/members/me/{}", picture.name());
        self.send_empty(Method::DELETE, &path).await
    }

    /// A moderator takes `user`'s nickname in `server` away (GEL-91); also
    /// answers when none was set.
    pub async fn reset_server_nickname(&self, server: Uuid, user: Uuid) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/servers/{server}/members/{user}/nickname"),
        )
        .await
    }

    /// Bans `users` at once (GEL-121; at most [`BULK_MAX`]): members ranked
    /// below the caller and accounts that are no member. A refused one does
    /// not fail the call; `reason` and `delete` as in [`Http::ban`].
    pub async fn ban_many(
        &self,
        server: Uuid,
        users: &[Uuid],
        reason: Option<&str>,
        delete: DeleteMessages,
    ) -> Result<BulkBan> {
        let body = BulkModeration {
            user_ids: users,
            reason: given(reason),
            delete_messages_seconds: Some(delete),
        };
        self.send(Method::POST, &format!("/servers/{server}/bans"), &body)
            .await
    }

    /// Removes `users` at once, as [`Http::ban_many`]; one who is no
    /// member is refused.
    pub async fn kick_many(
        &self,
        server: Uuid,
        users: &[Uuid],
        reason: Option<&str>,
    ) -> Result<BulkKick> {
        let body = BulkModeration {
            user_ids: users,
            reason: given(reason),
            delete_messages_seconds: None,
        };
        self.send(Method::POST, &format!("/servers/{server}/kicks"), &body)
            .await
    }

    /// Ends `user`'s seat in `server`'s voice (GEL-145, moderators).
    pub async fn voice_disconnect(&self, server: Uuid, user: Uuid) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/servers/{server}/voice/disconnect"),
            &json!({"user_id": user}),
        )
        .await
    }

    /// Moves `user`'s seat to `channel` (GEL-145, moderators).
    pub async fn voice_move(&self, server: Uuid, user: Uuid, channel: Uuid) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/servers/{server}/voice/move"),
            &json!({"user_id": user, "channel_id": channel}),
        )
        .await
    }

    /// Mutes or deafens `user` for everyone in `server`, or lifts it
    /// (GEL-145, moderators); a flag left out stays.
    pub async fn voice_mute(
        &self,
        server: Uuid,
        user: Uuid,
        muted: Option<bool>,
        deafened: Option<bool>,
    ) -> Result<VoiceMute> {
        let mut body = json!({"user_id": user});
        if let Some(muted) = muted {
            body["muted"] = muted.into();
        }
        if let Some(deafened) = deafened {
            body["deafened"] = deafened.into();
        }
        self.send(
            Method::POST,
            &format!("/servers/{server}/voice/mute"),
            &body,
        )
        .await
    }

    /// The voice channels a moderator may move `user` to (GEL-145), the
    /// one they sit in included.
    pub async fn voice_destinations(&self, server: Uuid, user: Uuid) -> Result<Vec<Uuid>> {
        #[derive(serde::Deserialize)]
        struct Destinations {
            #[serde(default)]
            channel_ids: Vec<Uuid>,
        }
        let answer: Destinations = self
            .get(&format!(
                "/servers/{server}/voice/destinations?user_id={user}"
            ))
            .await?;
        Ok(answer.channel_ids)
    }

    /// The members the account can ring into `channel` (GEL-202), where it
    /// sits: those who can join it and are not in it.
    pub async fn ring_candidates(&self, channel: Uuid) -> Result<Vec<RingCandidate>> {
        #[derive(serde::Deserialize)]
        struct Candidates {
            members: Vec<RingCandidate>,
        }
        let answer: Candidates = self.get(&format!("/channels/{channel}/ring")).await?;
        Ok(answer.members)
    }

    /// Rings `user` into `channel`.
    pub async fn ring_member(&self, channel: Uuid, user: Uuid) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/channels/{channel}/ring"),
            &json!({"user_id": user}),
        )
        .await
    }

    /// Ends the notices of a ring into `channel` on every device of the
    /// account.
    pub async fn answer_ring(&self, channel: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/channels/{channel}/ring"))
            .await
    }

    /// "Annehmen" or "Ablehnen" on the call that rings in `conversation`
    /// (GEL-322); `404` once it rings no longer.
    pub async fn answer_call(&self, conversation: Uuid, accept: bool) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/dms/{conversation}/call/answer"),
            &json!({"accept": accept}),
        )
        .await
    }

    /// The picture of the account's own running Live in `channel` (GEL-222):
    /// a JPEG of at most 640x640 pixels and 100 KiB.
    pub async fn put_live_preview(&self, channel: Uuid, jpeg: Vec<u8>) -> Result<()> {
        let path = format!("/channels/{channel}/live-preview");
        self.send_bytes(Method::PUT, &path, "image/jpeg", jpeg)
            .await
    }

    pub async fn delete_live_preview(&self, channel: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/channels/{channel}/live-preview"))
            .await
    }

    /// The picture of `user`'s Live in `channel`; `404` without one.
    pub async fn live_preview(&self, channel: Uuid, user: Uuid) -> Result<Vec<u8>> {
        let path = format!("/api/channels/{channel}/live-preview/{user}");
        self.bytes(&path, Download::Image).await
    }

    /// Pauses every way into `server` (GEL-157), replacing a running
    /// pause; `manage_server` or `moderate_members`. Answers the pause.
    pub async fn pause_joins(&self, server: Uuid, pause: PauseJoins) -> Result<JoinsPause> {
        self.send(
            Method::PUT,
            &format!("/servers/{server}/joins-pause"),
            &pause,
        )
        .await
    }

    /// Ends the pause; also answers when none runs.
    pub async fn resume_joins(&self, server: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/servers/{server}/joins-pause"))
            .await
    }

    /// How many members [`Self::prune`] would remove now.
    pub async fn prunable(&self, server: Uuid, prune: Prune) -> Result<PruneCount> {
        self.get(&format!(
            "/servers/{server}/prune?days={}&roles={}",
            prune.days, prune.roles
        ))
        .await
    }

    /// Removes the inactive members; a prune is a kick, not a ban.
    pub async fn prune(&self, server: Uuid, prune: Prune) -> Result<PruneCount> {
        self.send(Method::POST, &format!("/servers/{server}/prune"), &prune)
            .await
    }

    /// One page of the server's audit log, newest first (GEL-140; owner,
    /// `manage_server` or `moderate_members`).
    pub async fn audit(&self, server: Uuid, q: &AuditQuery) -> Result<AuditPage> {
        let qs = query(&[
            ("actor", q.actor.map(|a| a.to_string())),
            ("kind", q.kind.map(|k| k.as_str().to_owned())),
            ("before", q.before.map(|b| b.to_string())),
        ]);
        self.get(&format!("/servers/{server}/audit{qs}")).await
    }

    pub async fn bans(&self, server: Uuid) -> Result<Vec<Ban>> {
        self.get(&format!("/servers/{server}/bans"))
            .await
            .map(|Lenient(v)| v)
    }

    /// How each current member joined (GEL-166, `moderate_members`).
    pub async fn member_joins(&self, server: Uuid) -> Result<Vec<MemberJoin>> {
        self.get(&format!("/servers/{server}/members/joins"))
            .await
            .map(|Lenient(v)| v)
    }

    pub async fn unban(&self, server: Uuid, user: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/servers/{server}/bans/{user}"))
            .await
    }

    /// The spam limits and who they flag (GEL-154); `manage_server` or
    /// `moderate_members`.
    pub async fn server_safety(&self, server: Uuid) -> Result<ServerSafety> {
        self.get(&format!("/servers/{server}/safety")).await
    }

    /// Sets the spam limits (`manage_server`); the answer is what
    /// [`Self::server_safety`] reads afterwards.
    pub async fn put_server_safety(
        &self,
        server: Uuid,
        body: &ServerSafetyBody,
    ) -> Result<ServerSafety> {
        self.send(Method::PUT, &format!("/servers/{server}/safety"), body)
            .await
    }

    /// `POST /api/servers/{id}/transfer` (owner only): `user` becomes the
    /// owner; the answer is the list row as the caller now sees it
    /// (`role: member`).
    pub async fn transfer_server(&self, server: Uuid, user: Uuid) -> Result<Server> {
        self.send(
            Method::POST,
            &format!("/servers/{server}/transfer"),
            &json!({"user_id": user}),
        )
        .await
    }

    // ---------------------------------------------- categories, channels

    /// `category.name` is required here; an absent role list is open.
    pub async fn create_category(
        &self,
        server: Uuid,
        category: &CategoryPatch,
    ) -> Result<Category> {
        self.send(
            Method::POST,
            &format!("/servers/{server}/categories"),
            category,
        )
        .await
    }

    pub async fn update_category(&self, id: Uuid, patch: &CategoryPatch) -> Result<Category> {
        self.send(Method::PATCH, &format!("/categories/{id}"), patch)
            .await
    }

    /// Sets both role lists of the `channels` to the category's current
    /// ones (GEL-95, `204`). Each must be a channel in it the caller sees,
    /// else `422` with `channel_ids` `invalid` and nothing changes.
    pub async fn apply_category_access(&self, id: Uuid, channels: &[Uuid]) -> Result<()> {
        let _: serde_json::Value = self
            .send(
                Method::POST,
                &format!("/categories/{id}/apply-access"),
                &json!({ "channel_ids": channels }),
            )
            .await?;
        Ok(())
    }

    /// Its channels stay, uncategorised.
    pub async fn delete_category(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/categories/{id}"))
            .await
    }

    /// `kind` is text, voice or forum; text names are normalised by the server.
    /// `lists` limits who sees it and who writes or speaks in it; a list
    /// left out is open. `topic` and `content_warning` are left out for
    /// none.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_channel(
        &self,
        server: Uuid,
        name: &str,
        kind: ChannelKind,
        category: Option<Uuid>,
        lists: &ChannelLists,
        topic: Option<&str>,
        content_warning: Option<ContentWarning>,
    ) -> Result<Channel> {
        let kind = match kind {
            ChannelKind::Voice => "voice",
            ChannelKind::Forum => "forum",
            ChannelKind::Media => "media",
            _ => "text",
        };
        // The web always sends `category_id`, "" for none.
        let category = category.map(|c| c.to_string()).unwrap_or_default();
        let mut body = json!({"name": name, "kind": kind, "category_id": category});
        if let (Some(body), serde_json::Value::Object(lists)) = (body.as_object_mut(), json!(lists))
        {
            body.extend(lists);
            body.extend(topic.map(|topic| ("topic".to_owned(), json!(topic))));
            body.extend(content_warning.map(|w| ("content_warning".to_owned(), json!(w))));
        }
        self.send(Method::POST, &format!("/servers/{server}/channels"), &body)
            .await
    }

    pub async fn update_channel(&self, id: Uuid, patch: &ChannelPatch) -> Result<Channel> {
        self.send(Method::PATCH, &format!("/channels/{id}"), patch)
            .await
    }

    pub async fn delete_channel(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/channels/{id}"))
            .await
    }

    // ------------------------------------------------------------ forums

    /// A page of up to `limit` of `forum`'s posts (GEL-272), after the cursor
    /// `before`.
    pub async fn posts(
        &self,
        forum: Uuid,
        of: &PostQuery,
        limit: u32,
        before: Option<String>,
    ) -> Result<PostPage> {
        let tags: Vec<String> = of.tags.iter().map(Uuid::to_string).collect();
        let qs = query(&[
            ("sort", Some(of.sort.as_str().to_owned())),
            ("tags", (!tags.is_empty()).then(|| tags.join(","))),
            ("limit", Some(limit.to_string())),
            ("before", before),
        ]);
        self.get(&format!("/channels/{forum}/posts{qs}")).await
    }

    pub async fn post(&self, id: Uuid) -> Result<PostCard> {
        self.get(&format!("/posts/{id}")).await
    }

    pub async fn create_post(&self, forum: Uuid, body: &PostBody) -> Result<CreatedPost> {
        self.send(Method::POST, &format!("/channels/{forum}/posts"), body)
            .await
    }

    pub async fn update_post(&self, id: Uuid, patch: &PostPatch) -> Result<PostCard> {
        self.send(Method::PATCH, &format!("/posts/{id}"), patch)
            .await
    }

    /// The post with every reply.
    pub async fn delete_post(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/posts/{id}"))
            .await
    }

    pub async fn follow_post(&self, id: Uuid, on: bool) -> Result<()> {
        let method = if on { Method::PUT } else { Method::DELETE };
        self.send_empty(method, &format!("/posts/{id}/follow"))
            .await
    }

    pub async fn create_forum_tag(
        &self,
        forum: Uuid,
        name: &str,
        emoji: Option<&str>,
    ) -> Result<ForumTag> {
        let body = json!({"name": name, "emoji": emoji});
        self.send(Method::POST, &format!("/channels/{forum}/tags"), &body)
            .await
    }

    pub async fn update_forum_tag(&self, id: Uuid, patch: &ForumTagPatch) -> Result<ForumTag> {
        self.send(Method::PATCH, &format!("/forum-tags/{id}"), patch)
            .await
    }

    pub async fn delete_forum_tag(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/forum-tags/{id}"))
            .await
    }

    // ----------------------------------------------------------- invites

    pub async fn invites(&self, server: Uuid) -> Result<Vec<Invite>> {
        self.get(&format!("/servers/{server}/invites"))
            .await
            .map(|Lenient(v)| v)
    }

    /// The caller's own links that still work, newest first, those that
    /// give roles included (`GET /servers/{id}/invites/mine`): a v0.30
    /// server leaves those out without the parameter (remove in v0.32).
    pub async fn own_invites(&self, server: Uuid) -> Result<Vec<Invite>> {
        self.get(&format!("/servers/{server}/invites/mine?roles=true"))
            .await
            .map(|Lenient(v)| v)
    }

    /// The newest files of the server's text channels and voice channel
    /// chats the user may read, newest message first (the overview's
    /// "Geteilt"); `limit` 1..=50.
    pub async fn shared_files(&self, server: Uuid, limit: u32) -> Result<Vec<SharedFile>> {
        self.get(&format!("/servers/{server}/attachments?limit={limit}"))
            .await
            .map(|Lenient(v)| v)
    }

    /// `max_uses` 1..=10000, `expires_in_hours` 1..=8760; `None` = unlimited.
    /// `role_ids`: whoever joins through the link gets them (GEL-127).
    pub async fn create_invite(
        &self,
        server: Uuid,
        max_uses: Option<u32>,
        expires_in_hours: Option<u32>,
        role_ids: &[Uuid],
    ) -> Result<Invite> {
        #[derive(Serialize)]
        struct Body<'a> {
            #[serde(skip_serializing_if = "Option::is_none")]
            max_uses: Option<u32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            expires_in_hours: Option<u32>,
            #[serde(skip_serializing_if = "<[Uuid]>::is_empty")]
            role_ids: &'a [Uuid],
        }
        self.send(
            Method::POST,
            &format!("/servers/{server}/invites"),
            &Body {
                max_uses,
                expires_in_hours,
                role_ids,
            },
        )
        .await
    }

    pub async fn invite_preview(&self, code: &str) -> Result<InvitePreview> {
        self.get(&format!("/invites/{}", encode_component(code.trim())))
            .await
    }

    pub async fn revoke_invite(&self, code: &str) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/invites/{}", encode_component(code.trim())),
        )
        .await
    }

    /// Revokes every link of the server that still works (GEL-121,
    /// `manage_server`): after a ban, so that a second account of the
    /// banned person finds no way in. How many it revoked; one revoked
    /// meanwhile by someone else is not counted.
    pub async fn revoke_all_invites(&self, server: Uuid) -> Result<usize> {
        let mut revoked = 0;
        for invite in self.invites(server).await? {
            match self.revoke_invite(&invite.code).await {
                Ok(()) => revoked += 1,
                Err(e) if e.code() == "not_found" => {}
                Err(e) => return Err(e),
            }
        }
        Ok(revoked)
    }

    /// Also `200` when already a member.
    pub async fn join_invite(&self, code: &str) -> Result<Server> {
        self.send_empty(
            Method::POST,
            &format!("/invites/{}/join", encode_component(code.trim())),
        )
        .await
    }

    /// Asks to join through a link that leads to a request (GEL-153).
    pub async fn request_invite(&self, code: &str, message: &str) -> Result<RequestAnswer> {
        self.send(
            Method::POST,
            &format!("/invites/{}/request", encode_component(code.trim())),
            &json!({"message": message}),
        )
        .await
    }

    /// The link the web shares: `<origin>/invite/<code>`.
    pub fn invite_link(&self, code: &str) -> String {
        self.url(&format!("/invite/{code}"))
    }

    /// The link to a friend code (GEL-285): `<origin>/friend/<code>`, as
    /// the web writes it; opening it fills the code in under "Hinzufügen".
    pub fn friend_link(&self, code: &str) -> String {
        self.url(&format!("/friend/{code}"))
    }

    // --------------------------------------------------------------- DMs

    /// DMs and groups (GEL-311); an entry of a kind this app does not
    /// know is left out.
    pub async fn dms(&self) -> Result<Vec<Conversation>> {
        self.get("/dms").await.map(|Lenient(v)| v)
    }

    pub async fn dm(&self, id: Uuid) -> Result<Conversation> {
        self.get(&format!("/dms/{id}")).await
    }

    /// A group with `users`, 2 to 9 friends (GEL-311); `name` empty is
    /// none. `403 group_member_refused` names the first person refused.
    pub async fn create_group(&self, users: &[Uuid], name: Option<&str>) -> Result<Group> {
        self.send(
            Method::POST,
            "/dms/groups",
            &json!({"user_ids": users, "name": name}),
        )
        .await
    }

    /// Any member names the group, or with `None` removes its name.
    pub async fn rename_group(&self, id: Uuid, name: Option<&str>) -> Result<Group> {
        self.send(Method::PATCH, &format!("/dms/{id}"), &json!({"name": name}))
            .await
    }

    /// Any member adds friends who are not members yet; `409 group_full`
    /// past ten members.
    pub async fn add_group_members(&self, id: Uuid, users: &[Uuid]) -> Result<Group> {
        self.send(
            Method::POST,
            &format!("/dms/{id}/members"),
            &json!({"user_ids": users}),
        )
        .await
    }

    /// The user leaves the group; the last one to leave ends it.
    pub async fn leave_group(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/dms/{id}/members/me"))
            .await
    }

    /// Idempotent per pair.
    pub async fn open_dm(&self, user: Uuid) -> Result<DirectMessage> {
        self.send(Method::POST, "/dms", &json!({"user_id": user}))
            .await
    }

    /// Message requests to the user (#563).
    pub async fn dm_requests(&self) -> Result<Vec<DirectMessage>> {
        self.get("/dms/requests").await.map(|Lenient(v)| v)
    }

    pub async fn accept_dm_request(&self, id: Uuid) -> Result<DirectMessage> {
        self.send_empty(Method::POST, &format!("/dms/{id}/accept"))
            .await
    }

    pub async fn decline_dm_request(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::POST, &format!("/dms/{id}/decline"))
            .await
    }

    /// Pins the DM to the top of the user's list, or unpins it (GEL-282).
    pub async fn pin_dm(&self, id: Uuid, pinned: bool) -> Result<Conversation> {
        let method = if pinned { Method::PUT } else { Method::DELETE };
        self.send_empty(method, &format!("/dms/{id}/pin")).await
    }

    /// Takes the DM off the user's list (GEL-282); [`Self::open_dm`] with
    /// the peer brings it back. `409 message_request_open` for a request.
    pub async fn close_dm(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::POST, &format!("/dms/{id}/close"))
            .await
    }

    // ------------------------------------------------------------ blocks

    /// Whom the user blocks, newest first (#565).
    pub async fn blocks(&self) -> Result<Vec<BlockedUser>> {
        self.get("/users/me/blocks").await.map(|Lenient(v)| v)
    }

    /// Idempotent.
    pub async fn block_user(&self, user: Uuid) -> Result<()> {
        self.send_empty(Method::PUT, &format!("/users/me/blocks/{user}"))
            .await
    }

    /// Idempotent.
    pub async fn unblock_user(&self, user: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/users/me/blocks/{user}"))
            .await
    }

    // ----------------------------------------------------------- friends

    pub async fn friends(&self) -> Result<FriendList> {
        self.get("/friends").await
    }

    /// By user id (someone the user can see), friend code or username.
    pub async fn send_friend_request(&self, target: FriendTarget) -> Result<FriendAnswer> {
        let body = match target {
            FriendTarget::User(id) => json!({ "user_id": id }),
            FriendTarget::Code(code) => json!({ "code": code }),
            FriendTarget::Username(username) => json!({ "username": username }),
        };
        self.send(Method::POST, "/friends/requests", &body).await
    }

    pub async fn accept_friend(&self, user: Uuid) -> Result<()> {
        self.send_empty(Method::POST, &format!("/friends/requests/{user}/accept"))
            .await
    }

    pub async fn decline_friend(&self, user: Uuid) -> Result<()> {
        self.send_empty(Method::POST, &format!("/friends/requests/{user}/decline"))
            .await
    }

    pub async fn withdraw_friend(&self, user: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/friends/requests/{user}"))
            .await
    }

    pub async fn remove_friend(&self, user: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/friends/{user}"))
            .await
    }

    pub async fn friend_code(&self) -> Result<FriendCode> {
        self.get("/me/friend-code").await
    }

    pub async fn regenerate_friend_code(&self) -> Result<FriendCode> {
        self.send_empty(Method::POST, "/me/friend-code").await
    }

    // ---------------------------------------------------------- messages

    pub async fn messages(&self, channel: Uuid, q: &HistoryQuery) -> Result<MessagePage> {
        let qs = query(&[
            ("before", q.before.clone()),
            ("after", q.after.clone()),
            ("limit", q.limit.map(|l| l.to_string())),
        ]);
        self.get(&format!("/channels/{channel}/messages{qs}")).await
    }

    /// Up to 30 messages either side of `message` (jump to a reply/search hit).
    pub async fn message_context(&self, channel: Uuid, message: Uuid) -> Result<MessageContext> {
        self.get(&format!("/channels/{channel}/messages/{message}/context"))
            .await
    }

    /// Full-text search; the next page goes on from `cursor`, the last hit
    /// of the one before.
    pub async fn search_messages(
        &self,
        scope: SearchScope,
        search: &SearchQuery,
        cursor: Option<String>,
        limit: Option<u32>,
    ) -> Result<SearchPage> {
        let (sort, page_on) = if search.oldest_first {
            ("oldest", "after")
        } else {
            ("newest", "before")
        };
        let time = |at: Option<Timestamp>| {
            at.map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        };
        let qs = query(&[
            ("q", Some(search.q.clone()).filter(|q| !q.is_empty())),
            ("author", search.author.map(|id| id.to_string())),
            ("mentions", search.mentions.map(|id| id.to_string())),
            (
                "has",
                (!search.has.is_empty()).then(|| search.has.join(",")),
            ),
            ("since", time(search.since)),
            ("until", time(search.until)),
            ("sort", Some(sort.to_owned())),
            ("limit", limit.map(|l| l.to_string())),
            (page_on, cursor),
        ]);
        let place = match scope {
            SearchScope::Channel(id) => format!("/channels/{id}"),
            SearchScope::Server(id) => format!("/servers/{id}"),
            SearchScope::Dms => "/dms".to_owned(),
        };
        self.get(&format!("{place}/messages/search{qs}")).await
    }

    pub async fn create_message(&self, channel: Uuid, body: &NewMessage) -> Result<Sent> {
        self.send(Method::POST, &format!("/channels/{channel}/messages"), body)
            .await
    }

    /// Posts a copy of the message `of` in `channel` (GEL-151). The same
    /// `nonce` posts it once, however often it is sent.
    pub async fn forward_message(&self, channel: Uuid, of: Uuid, nonce: Uuid) -> Result<Sent> {
        let body = json!({"forward_of": of, "nonce": nonce});
        self.send(
            Method::POST,
            &format!("/channels/{channel}/messages"),
            &body,
        )
        .await
    }

    pub async fn edit_message(&self, id: Uuid, content: &str, files: &FileEdit) -> Result<Sent> {
        let mut body = json!({"content": content});
        if !files.removed.is_empty() {
            body["remove_attachment_ids"] = json!(files.removed);
        }
        if !files.spoilers.is_empty() {
            body["attachment_spoilers"] = json!(files.spoilers);
        }
        self.send(Method::PATCH, &format!("/messages/{id}"), &body)
            .await
    }

    /// `PATCH` with only `attachment_descriptions`, which leaves the text
    /// as it is: an empty alt text clears it.
    pub async fn edit_alt_text(&self, id: Uuid, attachment: Uuid, text: &str) -> Result<Message> {
        let text = (!text.is_empty()).then_some(text);
        self.send(
            Method::PATCH,
            &format!("/messages/{id}"),
            &json!({"attachment_descriptions": {attachment.to_string(): text}}),
        )
        .await
    }

    /// The scheduled messages (GEL-96).
    pub async fn scheduled(&self) -> Result<ScheduledList> {
        self.get("/me/scheduled").await
    }

    pub async fn schedule_message(&self, body: &NewScheduled) -> Result<Scheduled> {
        self.send(Method::POST, "/me/scheduled", body).await
    }

    /// Changes what is given.
    pub async fn edit_scheduled(
        &self,
        id: Uuid,
        content: Option<&str>,
        send_at: Option<Timestamp>,
    ) -> Result<Scheduled> {
        let mut body = serde_json::Map::new();
        if let Some(content) = content {
            body.insert("content".into(), json!(content));
        }
        if let Some(at) = send_at {
            body.insert("send_at".into(), json!(at));
        }
        self.send(Method::PATCH, &format!("/me/scheduled/{id}"), &body)
            .await
    }

    pub async fn delete_scheduled(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/me/scheduled/{id}"))
            .await
    }

    pub async fn send_scheduled(&self, id: Uuid) -> Result<Sent> {
        self.send_empty(Method::POST, &format!("/me/scheduled/{id}/send"))
            .await
    }

    pub async fn delete_message(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/messages/{id}"))
            .await
    }

    /// Removes the link previews for good.
    pub async fn suppress_previews(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/messages/{id}/previews"))
            .await
    }

    /// The pinned messages of a conversation (GEL-116).
    pub async fn pins(&self, channel: Uuid) -> Result<Pins> {
        self.get(&format!("/channels/{channel}/pins")).await
    }

    /// A page of what a conversation shares (GEL-148), from the cursor
    /// `before` on.
    pub async fn shared(
        &self,
        channel: Uuid,
        kind: SharedKind,
        before: Option<String>,
    ) -> Result<SharedPage> {
        let (list, kind) = match kind {
            SharedKind::Media => ("attachments", Some("media".to_owned())),
            SharedKind::Files => ("attachments", Some("files".to_owned())),
            SharedKind::Links => ("links", None),
        };
        let query = query(&[("kind", kind), ("before", before)]);
        self.get(&format!("/channels/{channel}/{list}{query}"))
            .await
    }

    /// Pins the message (`on`) or takes its pin away.
    pub async fn set_pin(&self, channel: Uuid, message: Uuid, on: bool) -> Result<()> {
        let method = if on { Method::PUT } else { Method::DELETE };
        self.send_empty(method, &format!("/channels/{channel}/pins/{message}"))
            .await
    }

    /// The pin list was opened: its dot goes on every device.
    pub async fn mark_pins_seen(&self, channel: Uuid) -> Result<()> {
        self.send_empty(Method::PUT, &format!("/channels/{channel}/pins/seen"))
            .await
    }

    /// What the server plans, by start (GEL-280); `None` from a v0.31
    /// server, which knows no events (remove in v0.33).
    pub async fn server_events(&self, server: Uuid) -> Result<Option<Vec<ServerEvent>>> {
        match self
            .get::<ServerEvents>(&format!("/servers/{server}/events"))
            .await
        {
            Ok(answer) => Ok(Some(answer.events)),
            Err(error) if error.status() == Some(404) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn create_event(&self, server: Uuid, plan: &EventPlan) -> Result<ServerEvent> {
        self.send(Method::POST, &format!("/servers/{server}/events"), plan)
            .await
    }

    pub async fn update_event(&self, event: Uuid, plan: &EventPlan) -> Result<ServerEvent> {
        self.send(Method::PUT, &format!("/events/{event}"), plan)
            .await
    }

    /// Cancels it: it is gone, and those going hear of it.
    pub async fn cancel_event(&self, event: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/events/{event}"))
            .await
    }

    pub async fn set_going(&self, event: Uuid, going: bool) -> Result<ServerEvent> {
        let method = if going { Method::PUT } else { Method::DELETE };
        self.send_empty(method, &format!("/events/{event}/going"))
            .await
    }

    /// Which messages the account saved for later (GEL-120).
    pub async fn bookmarks(&self) -> Result<Bookmarks> {
        self.get("/me/bookmarks/marks").await
    }

    /// The saved messages themselves, as the account reads them now.
    pub async fn saved_messages(&self) -> Result<SavedMessages> {
        self.get("/me/bookmarks").await
    }

    /// Saves the message. One saved already keeps its place in the list,
    /// and without `remind_at` its reminder.
    pub async fn save_bookmark(
        &self,
        message: Uuid,
        remind_at: Option<Timestamp>,
    ) -> Result<Bookmark> {
        let body = match remind_at {
            Some(at) => json!({ "remind_at": at }),
            None => json!({}),
        };
        self.send(Method::PUT, &format!("/me/bookmarks/{message}"), &body)
            .await
    }

    /// Another time for the reminder, or `None`: done, the bookmark stays.
    pub async fn set_reminder(
        &self,
        message: Uuid,
        remind_at: Option<Timestamp>,
    ) -> Result<Bookmark> {
        let body = json!({ "remind_at": remind_at });
        self.send(Method::PATCH, &format!("/me/bookmarks/{message}"), &body)
            .await
    }

    pub async fn remove_bookmark(&self, message: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/me/bookmarks/{message}"))
            .await
    }

    pub async fn add_reaction(&self, id: Uuid, emoji: &str) -> Result<Message> {
        self.send_empty(
            Method::PUT,
            &format!("/messages/{id}/reactions/{}", encode_component(emoji)),
        )
        .await
    }

    pub async fn remove_reaction(&self, id: Uuid, emoji: &str) -> Result<Message> {
        self.send_empty(
            Method::DELETE,
            &format!("/messages/{id}/reactions/{}", encode_component(emoji)),
        )
        .await
    }

    pub async fn add_poll_vote(&self, id: Uuid, answer: usize) -> Result<Message> {
        self.send_empty(Method::PUT, &format!("/messages/{id}/poll/votes/{answer}"))
            .await
    }

    pub async fn remove_poll_vote(&self, id: Uuid, answer: usize) -> Result<Message> {
        self.send_empty(
            Method::DELETE,
            &format!("/messages/{id}/poll/votes/{answer}"),
        )
        .await
    }

    pub async fn poll_voters(&self, id: Uuid, answer: usize) -> Result<PollVoters> {
        self.get(&format!("/messages/{id}/poll/votes/{answer}"))
            .await
    }

    /// The author or a moderator ends a poll before its time.
    pub async fn end_poll(&self, id: Uuid) -> Result<Message> {
        self.send_empty(Method::POST, &format!("/messages/{id}/poll/end"))
            .await
    }

    /// Takes `user`'s reaction off a server message (`manage_messages`,
    /// GEL-149).
    pub async fn remove_user_reaction(&self, id: Uuid, emoji: &str, user: Uuid) -> Result<Message> {
        self.send_empty(
            Method::DELETE,
            &format!(
                "/messages/{id}/reactions/{}/users/{user}",
                encode_component(emoji)
            ),
        )
        .await
    }

    /// Takes every reaction of `emoji` off a server message
    /// (`manage_messages`, GEL-149).
    pub async fn clear_reaction(&self, id: Uuid, emoji: &str) -> Result<Message> {
        self.send_empty(
            Method::DELETE,
            &format!("/messages/{id}/reactions/{}/all", encode_component(emoji)),
        )
        .await
    }

    // -------------------------------------------------------- read state

    /// Every text channel, voice channel chat (GEL-211) and DM.
    pub async fn unread(&self) -> Result<Vec<ReadState>> {
        self.get("/messages/unread").await.map(|Lenient(v)| v)
    }

    /// Up to the newest message (`None`) or to `message`; forward only.
    pub async fn mark_read(&self, channel: Uuid, message: Option<Uuid>) -> Result<ReadState> {
        let body = match message {
            Some(id) => json!({"message_id": id}),
            None => json!({}),
        };
        self.send(Method::PUT, &format!("/channels/{channel}/read"), &body)
            .await
    }

    /// Only the rows that moved.
    pub async fn mark_server_read(&self, server: Uuid) -> Result<Vec<ReadState>> {
        self.send_empty(Method::PUT, &format!("/servers/{server}/read"))
            .await
            .map(|Lenient(v)| v)
    }

    /// The channels of `category` the user sees (GEL-171), likewise.
    pub async fn mark_category_read(&self, category: Uuid) -> Result<Vec<ReadState>> {
        self.send_empty(Method::PUT, &format!("/categories/{category}/read"))
            .await
            .map(|Lenient(v)| v)
    }

    /// The posts of `forum` the user follows (GEL-272), likewise.
    pub async fn mark_forum_read(&self, forum: Uuid) -> Result<Vec<ReadState>> {
        self.send_empty(Method::PUT, &format!("/forums/{forum}/read"))
            .await
            .map(|Lenient(v)| v)
    }

    pub async fn mark_all_read(&self, scope: ReadScope) -> Result<Vec<ReadState>> {
        self.send(Method::PUT, "/messages/read-all", &json!({"scope": scope}))
            .await
            .map(|Lenient(v)| v)
    }

    /// Sets the read position to just before `message` (GEL-225).
    pub async fn mark_unread(&self, channel: Uuid, message: Uuid) -> Result<ReadState> {
        self.send(
            Method::PUT,
            &format!("/channels/{channel}/unread"),
            &json!({"message_id": message}),
        )
        .await
    }

    /// Puts read positions back, at most [`READ_RESTORE_MAX`]: the rows
    /// that changed (GEL-225).
    pub async fn restore_read(&self, positions: &[ReadPosition]) -> Result<Vec<ReadState>> {
        self.send(
            Method::PUT,
            "/messages/read-restore",
            &json!({"positions": positions}),
        )
        .await
        .map(|Lenient(v)| v)
    }

    // --------------------------------------------- notification settings

    /// Those of servers and channels.
    pub async fn notification_settings(&self) -> Result<Vec<NotificationSetting>> {
        self.get("/notification-settings").await.map(|Lenient(v)| v)
    }

    /// Those of categories (GEL-171), apart because a v0.30 app reads no
    /// other scope; `None` from a v0.30 server, which has none (remove in
    /// v0.32).
    pub async fn category_notification_settings(&self) -> Result<Option<Vec<NotificationSetting>>> {
        match self.get("/category-notification-settings").await {
            Ok(Lenient(v)) => Ok(Some(v)),
            Err(e) if e.status() == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn set_server_notifications(
        &self,
        server: Uuid,
        body: &NotificationSettingBody,
    ) -> Result<NotificationSetting> {
        self.send(
            Method::PUT,
            &format!("/servers/{server}/notification-settings"),
            body,
        )
        .await
    }

    pub async fn set_category_notifications(
        &self,
        category: Uuid,
        body: &NotificationSettingBody,
    ) -> Result<NotificationSetting> {
        self.send(
            Method::PUT,
            &format!("/categories/{category}/notification-settings"),
            body,
        )
        .await
    }

    /// For a text channel or a DM.
    pub async fn set_channel_notifications(
        &self,
        channel: Uuid,
        body: &NotificationSettingBody,
    ) -> Result<NotificationSetting> {
        self.send(
            Method::PUT,
            &format!("/channels/{channel}/notification-settings"),
            body,
        )
        .await
    }

    /// The account's manual presence (#590).
    pub async fn presence_mode(&self) -> Result<ModeState> {
        self.get("/me/presence").await
    }

    pub async fn set_presence_mode(
        &self,
        mode: PresenceMode,
        duration: ModeDuration,
    ) -> Result<ModeState> {
        #[derive(Serialize)]
        struct Body {
            mode: PresenceMode,
            #[serde(skip_serializing_if = "Option::is_none")]
            duration: Option<ModeDuration>,
        }
        let duration = (mode != PresenceMode::Auto).then_some(duration);
        self.send(Method::PUT, "/me/presence", &Body { mode, duration })
            .await
    }

    pub async fn notification_privacy(&self) -> Result<NotificationPrivacy> {
        self.get("/notification-privacy").await
    }

    pub async fn set_notification_privacy(
        &self,
        privacy: NotificationPrivacy,
    ) -> Result<NotificationPrivacy> {
        self.send(Method::PUT, "/notification-privacy", &privacy)
            .await
    }

    /// How the account wants messages shown (GEL-244); `None` from a v0.31
    /// server, which has no switches (remove in v0.33).
    pub async fn display_settings(&self) -> Result<Option<DisplaySettings>> {
        match self.get("/me/display-settings").await {
            Ok(settings) => Ok(Some(settings)),
            Err(e) if e.status() == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn set_display_settings(&self, change: DisplayChange) -> Result<DisplaySettings> {
        self.send(Method::PUT, "/me/display-settings", &change)
            .await
    }

    pub async fn typing_style(&self) -> Result<TypingStyleBody> {
        self.get("/me/typing-style").await
    }

    pub async fn set_typing_style(&self, style: TypingStyle) -> Result<TypingStyleBody> {
        self.send(Method::PUT, "/me/typing-style", &TypingStyleBody { style })
            .await
    }

    // ------------------------------------------------------- attachments

    pub async fn presign_attachment(
        &self,
        channel: Uuid,
        req: &PresignRequest,
    ) -> Result<Presigned> {
        self.send(
            Method::POST,
            &format!("/channels/{channel}/attachments"),
            req,
        )
        .await
    }

    /// Presign, then PUT the bytes; the returned id goes into the message's
    /// `attachment_ids`, which binds it.
    pub async fn upload_attachment(
        &self,
        channel: Uuid,
        filename: &str,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<Attachment> {
        let presigned = self
            .presign_attachment(
                channel,
                &PresignRequest {
                    filename: filename.to_owned(),
                    content_type: content_type.to_owned(),
                    size: data.len() as i64,
                    voice: None,
                },
            )
            .await?;
        self.put_upload(
            &presigned.upload_url,
            &presigned.headers,
            data.into(),
            |_| {},
        )
        .await?;
        Ok(presigned.attachment)
    }

    /// The inline URL of an attachment (`?download=1` forces a download).
    pub fn attachment_url(&self, id: Uuid, download: bool) -> String {
        if download {
            self.url(&format!("/api/attachments/{id}?download=1"))
        } else {
            self.url(&format!("/api/attachments/{id}"))
        }
    }

    // -------------------------------------------------------------- GIFs

    pub async fn gif_status(&self) -> Result<GifStatus> {
        self.get("/gifs").await
    }

    /// Page 1 omits `page`, like the web.
    pub async fn gifs_trending(&self, page: Option<u32>) -> Result<GifPage> {
        let qs = query(&[("page", page.filter(|p| *p > 1).map(|p| p.to_string()))]);
        self.get(&format!("/gifs/trending{qs}")).await
    }

    pub async fn gifs_search(&self, q: &str, page: Option<u32>) -> Result<GifPage> {
        let qs = query(&[
            ("q", Some(q.trim().to_owned())),
            ("page", page.filter(|p| *p > 1).map(|p| p.to_string())),
        ]);
        self.get(&format!("/gifs/search{qs}")).await
    }

    pub async fn gif_favourites(&self) -> Result<GifFavourites> {
        self.get("/gifs/favourites").await
    }

    /// Keeps the GIF; one kept already stays as it is.
    pub async fn keep_gif(&self, slug: &str) -> Result<Gif> {
        self.send_empty(Method::PUT, &format!("/gifs/favourites/{slug}"))
            .await
    }

    pub async fn drop_gif(&self, slug: &str) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/gifs/favourites/{slug}"))
            .await
    }

    /// Klipy media go through the server's proxy.
    pub fn gif_media_url(&self, url: &str) -> String {
        self.url(&format!(
            "/api/gifs/media{}",
            query(&[("url", Some(url.to_owned()))])
        ))
    }

    // ------------------------------------------------------------- media

    /// Single-use ticket for `/media/ws` of a voice channel.
    pub async fn media_ticket(&self, channel: Uuid) -> Result<MediaTicket> {
        self.send_empty(Method::POST, &format!("/channels/{channel}/media-ticket"))
            .await
    }

    // ------------------------------------------------------------- roles

    /// Needs `manage_server`; the role lands after the others.
    pub async fn create_role(&self, server: Uuid, role: &NewRole) -> Result<ServerRole> {
        self.send(Method::POST, &format!("/servers/{server}/roles"), role)
            .await
    }

    /// `POST /api/roles/{id}/duplicate` (v0.19, GEL-323): a copy named
    /// `name` with the role's colour, flags, listing apart and channels,
    /// ranked right below it, without its members.
    pub async fn duplicate_role(&self, id: Uuid, name: &str) -> Result<ServerRole> {
        self.send(
            Method::POST,
            &format!("/roles/{id}/duplicate"),
            &json!({"name": name}),
        )
        .await
    }

    pub async fn update_role(&self, id: Uuid, patch: &RolePatch) -> Result<ServerRole> {
        self.send(Method::PATCH, &format!("/roles/{id}"), patch)
            .await
    }

    /// Its assignments go too; channels limited to it stay limited.
    pub async fn delete_role(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/roles/{id}"))
            .await
    }

    /// `PUT /api/servers/{id}/roles/order`: every custom role, highest
    /// first. The answer is the roles in their new order.
    pub async fn reorder_roles(&self, server: Uuid, role_ids: &[Uuid]) -> Result<Vec<ServerRole>> {
        self.send(
            Method::PUT,
            &format!("/servers/{server}/roles/order"),
            &json!({"role_ids": role_ids}),
        )
        .await
    }

    /// Full replacement of a member's custom roles.
    pub async fn set_member_roles(
        &self,
        server: Uuid,
        user: Uuid,
        role_ids: &[Uuid],
    ) -> Result<MemberRoles> {
        self.send(
            Method::PUT,
            &format!("/servers/{server}/members/{user}/roles"),
            &json!({"role_ids": role_ids}),
        )
        .await
    }

    /// Gives the signed-in member a role members pick for themselves, or
    /// takes it back (GEL-163). The answer is every role they hold now.
    pub async fn choose_role(&self, server: Uuid, role: Uuid, chosen: bool) -> Result<MemberRoles> {
        let method = if chosen { Method::PUT } else { Method::DELETE };
        self.send(
            method,
            &format!("/servers/{server}/members/me/roles/{role}"),
            &json!({}),
        )
        .await
    }

    /// Closes the "Choose roles" step of the join for good (GEL-163).
    pub async fn close_role_choice(&self, server: Uuid) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/servers/{server}/members/me/role-choice"),
        )
        .await
    }

    /// Accepts the rules of the `version` the caller read (GEL-160); a 422
    /// with `version: outdated` once the owner asked everyone again since.
    pub async fn accept_rules(&self, server: Uuid, version: i32) -> Result<()> {
        let _: serde_json::Value = self
            .send(
                Method::POST,
                &format!("/servers/{server}/rules/accept"),
                &json!({"version": version}),
            )
            .await?;
        Ok(())
    }

    /// Confirms the notice before the server or one of its channels
    /// (GEL-264); a 422 with `content_warning: outdated` when the channel
    /// warns of something else by now.
    pub async fn acknowledge_content(&self, server: Uuid, notice: ContentNotice) -> Result<()> {
        let (path, body) = match notice {
            ContentNotice::Server => (format!("/servers/{server}/acknowledge"), json!({})),
            ContentNotice::Channel(channel, warning) => (
                format!("/channels/{channel}/acknowledge"),
                json!({"content_warning": warning}),
            ),
        };
        let _: serde_json::Value = self.send(Method::POST, &path, &body).await?;
        Ok(())
    }

    /// Every member but the owner has to accept the rules again (GEL-160).
    pub async fn ask_rules_again(&self, server: Uuid) -> Result<Rules> {
        self.send(
            Method::POST,
            &format!("/servers/{server}/rules/ask-again"),
            &json!({}),
        )
        .await
    }

    /// `POST /api/roles/{id}/members`: gives the role to `add` and takes it
    /// from `remove` (at most 50 together), in one write. The answer is
    /// every holder after it.
    pub async fn set_role_members(
        &self,
        role: Uuid,
        add: &[Uuid],
        remove: &[Uuid],
    ) -> Result<RoleMembers> {
        self.send(
            Method::POST,
            &format!("/roles/{role}/members"),
            &json!({"add": add, "remove": remove}),
        )
        .await
    }

    // --------------------------------------------------------- directory

    /// Whether the directory is on, with each language's and topic's
    /// listing count.
    pub async fn directory_status(&self) -> Result<DirectoryStatus> {
        self.get("/directory").await
    }

    /// One page of the search, as the web's `listingsPath`: an empty `q`,
    /// `language` or `topic` and offset 0 are left out.
    pub async fn listings(
        &self,
        q: Option<&str>,
        language: Option<&str>,
        topic: Option<&str>,
        offset: u32,
    ) -> Result<ListingPage> {
        let set = |value: Option<&str>| value.filter(|v| !v.is_empty()).map(str::to_owned);
        let qs = query(&[
            ("q", set(q)),
            ("language", set(language)),
            ("topic", set(topic)),
            ("offset", (offset > 0).then(|| offset.to_string())),
        ]);
        self.get(&format!("/directory/listings{qs}")).await
    }

    /// One listing, as the search shows it: what a server tag opens
    /// (GEL-98). 404 when the caller may not see it.
    pub async fn listing(&self, server: Uuid) -> Result<Listing> {
        self.get(&format!("/directory/listings/{server}")).await
    }

    /// An open server: the caller becomes a member; the answer is the list
    /// row. Also `200` when already a member.
    pub async fn join_listing(&self, server: Uuid) -> Result<Server> {
        self.send_empty(Method::POST, &format!("/directory/listings/{server}/join"))
            .await
    }

    /// "Beitritt anfragen" with an optional message (≤ 300 characters).
    pub async fn request_join(&self, server: Uuid, message: &str) -> Result<RequestAnswer> {
        self.send(
            Method::POST,
            &format!("/directory/listings/{server}/request"),
            &json!({"message": message}),
        )
        .await
    }

    // ------------------------------------------------------ public pages

    /// `GET /public-pages.json`: not under `/api` (the web container serves
    /// it next to the pages) and a read, so no CSRF header. A 404, an
    /// unreachable server, invalid JSON or another version all mean that
    /// nothing is published (web `fetchPublicPages`); this never fails.
    pub async fn public_pages(&self) -> Result<PublicPages> {
        let Ok(res) = self
            .reqwest()
            .get(self.url("/public-pages.json"))
            .send()
            .await
        else {
            return Ok(PublicPages::default());
        };
        if !res.status().is_success() {
            return Ok(PublicPages::default());
        }
        let Ok(bytes) = res.bytes().await else {
            return Ok(PublicPages::default());
        };
        Ok(serde_json::from_slice::<serde_json::Value>(&bytes)
            .map(|json| PublicPages::parse(&json))
            .unwrap_or_default())
    }

    // --------------------------------------------------------------- notice

    /// `GET /api/notice` (GEL-308): the operator's notice for everyone,
    /// if one is up.
    pub async fn notice(&self) -> Result<Option<OperatorNotice>> {
        Ok(self.get::<NoticeAnswer>("/notice").await?.notice)
    }

    // ---------------------------------------------------- operator messages

    /// `GET /api/me/operator-messages` (GEL-191): the account's official
    /// messages from the operators.
    pub async fn operator_messages(&self) -> Result<OperatorMessages> {
        self.get("/me/operator-messages").await
    }

    /// `GET /api/me/mentions` (GEL-221): the messages that mention the
    /// account, newest first, across servers and DMs; the next page
    /// `before` the last entry's `created_order`.
    pub async fn mentions(&self, before: Option<i64>) -> Result<MentionPage> {
        let qs = query(&[
            ("before", before.map(|b| b.to_string())),
            ("limit", Some(MENTIONS_PAGE.to_string())),
        ]);
        self.get(&format!("/me/mentions{qs}")).await
    }

    /// `PUT /api/me/operator-messages/read` (GEL-191): all of them read.
    pub async fn read_operator_messages(&self) -> Result<()> {
        self.send_empty(Method::PUT, "/me/operator-messages/read")
            .await
    }

    /// The account's requests to join that wait, and those declined until
    /// it may ask again, newest first (GEL-150).
    pub async fn own_join_requests(&self) -> Result<Vec<OwnJoinRequest>> {
        self.get("/users/me/join-requests")
            .await
            .map(|Lenient(v)| v)
    }

    /// Withdraws the account's request to join `server`.
    pub async fn withdraw_request(&self, server: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/users/me/join-requests/{server}"))
            .await
    }

    /// Operator's report route, open to members and to whoever sees the
    /// listing.
    pub async fn report_listing(&self, server: Uuid, body: &ReportBody) -> Result<ReportFiled> {
        self.send(Method::POST, &format!("/servers/{server}/reports"), body)
            .await
    }

    /// `POST /api/messages/{id}/reports` (GEL-131): a message the caller
    /// can read, not their own.
    pub async fn report_message(&self, message: Uuid, body: &ReportBody) -> Result<ReportFiled> {
        self.send(Method::POST, &format!("/messages/{message}/reports"), body)
            .await
    }

    /// `POST /api/users/{id}/reports` (GEL-131): a person whose profile
    /// the caller can see, not themselves.
    pub async fn report_user(&self, user: Uuid, body: &ReportBody) -> Result<ReportFiled> {
        self.send(Method::POST, &format!("/users/{user}/reports"), body)
            .await
    }

    /// `POST /api/messages/{id}/flags` (GEL-136): a message of someone
    /// else in a server channel, to that server's moderators.
    pub async fn flag_message(&self, message: Uuid, body: &ReportBody) -> Result<ReportFiled> {
        self.send(Method::POST, &format!("/messages/{message}/flags"), body)
            .await
    }

    /// The open flags of a server, oldest first (flag moderators only).
    pub async fn flags(&self, server: Uuid) -> Result<FlagList> {
        self.get(&format!("/servers/{server}/flags")).await
    }

    /// Marks a flag done; again is no error.
    pub async fn flag_done(&self, flag: Uuid) -> Result<()> {
        self.send_empty(Method::POST, &format!("/flags/{flag}/done"))
            .await
    }

    /// The account's notices of handled reports, newest first (GEL-136).
    pub async fn report_notices(&self) -> Result<Vec<ReportNotice>> {
        self.get("/report-notices").await
    }

    pub async fn dismiss_report_notice(&self, id: Uuid) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/report-notices/{id}"))
            .await
    }

    pub async fn listing_settings(&self, server: Uuid) -> Result<ListingSettings> {
        self.get(&format!("/servers/{server}/listing")).await
    }

    /// Only the owner may save.
    pub async fn put_listing_settings(
        &self,
        server: Uuid,
        body: &ListingSettingsBody,
    ) -> Result<ListingSettings> {
        self.send(Method::PUT, &format!("/servers/{server}/listing"), body)
            .await
    }

    /// The pending requests, oldest first (owner or `moderate_members`).
    pub async fn join_requests(&self, server: Uuid) -> Result<Vec<JoinRequest>> {
        self.get(&format!("/servers/{server}/join-requests"))
            .await
            .map(|Lenient(v)| v)
    }

    pub async fn accept_join_request(&self, server: Uuid, user: Uuid) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/servers/{server}/join-requests/{user}/accept"),
        )
        .await
    }

    pub async fn decline_join_request(&self, server: Uuid, user: Uuid) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/servers/{server}/join-requests/{user}/decline"),
        )
        .await
    }

    /// Declines the requests of `users`; one that is no longer open is left
    /// as it is (GEL-146).
    pub async fn decline_join_requests(&self, server: Uuid, users: &[Uuid]) -> Result<()> {
        for chunk in users.chunks(JOIN_REQUESTS_AT_ONCE) {
            let _: serde_json::Value = self
                .send(
                    Method::POST,
                    &format!("/servers/{server}/join-requests/decline-all"),
                    &json!({ "user_ids": chunk }),
                )
                .await?;
        }
        Ok(())
    }

    /// The requests answered in the last 30 days, newest first, from
    /// `before` (the last page's `next`) on (GEL-146).
    pub async fn join_history(&self, server: Uuid, before: Option<i64>) -> Result<JoinHistoryPage> {
        let mut path = format!("/servers/{server}/join-requests/history");
        if let Some(before) = before {
            path.push_str(&format!("?before={before}"));
        }
        self.get(&path).await
    }

    // ---------------------------------------------------------- operator

    /// The operator overview's counts of what waits (operators only).
    pub async fn operator_counts(&self) -> Result<OperatorCounts> {
        self.get("/operator").await
    }

    // ---------------------------------------------------------- feedback

    /// Whether the instance takes feedback, and the unread count of the
    /// dot.
    pub async fn feedback_status(&self) -> Result<FeedbackStatus> {
        self.get("/feedback/status").await
    }

    /// One page of the caller's entries with their threads; offset 0 is
    /// left out, as the web's `listFeedback`.
    pub async fn feedback_list(&self, offset: u32) -> Result<FeedbackPage> {
        if offset > 0 {
            self.get(&format!("/feedback?offset={offset}")).await
        } else {
            self.get("/feedback").await
        }
    }

    /// Stages one image for the entry about to be created: only on
    /// "Senden", since an unclaimed upload expires after ten minutes. The
    /// bytes go as they are, with [`UPLOAD_TIMEOUT`] for a slow line.
    ///
    /// [`UPLOAD_TIMEOUT`]: crate::http::UPLOAD_TIMEOUT
    pub async fn upload_feedback_image(
        &self,
        content_type: &str,
        data: Vec<u8>,
    ) -> Result<ImageStaged> {
        self.send_bytes_within(
            Method::POST,
            "/feedback/images",
            content_type,
            data,
            crate::http::UPLOAD_TIMEOUT,
        )
        .await
    }

    pub async fn create_feedback(&self, body: &NewFeedback) -> Result<FeedbackEntry> {
        self.send(Method::POST, "/feedback", body).await
    }

    pub async fn reply_feedback(&self, id: Uuid, text: &str) -> Result<FeedbackMessage> {
        self.send(
            Method::POST,
            &format!("/feedback/{id}/messages"),
            &json!({ "text": text }),
        )
        .await
    }

    /// The entry's operator replies up to message `through`, the newest
    /// one on screen, are seen (`readFeedback`): a reply that came after it
    /// keeps the entry unread. `422 through: invalid` when `through` is no
    /// message of the entry.
    pub async fn read_feedback(&self, id: Uuid, through: Uuid) -> Result<()> {
        self.send(
            Method::POST,
            &format!("/feedback/{id}/read"),
            &json!({ "through": through }),
        )
        .await
    }

    /// The URL of an entry's image, for [`Http::bytes`].
    pub fn feedback_image_url(&self, id: Uuid) -> String {
        self.url(&format!("/api/feedback/{id}/image"))
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::sync::Arc;

    use parking_lot::Mutex;

    use super::*;

    /// Answers every connection with `reply` and keeps the request heads.
    fn serve(reply: &'static str) -> (String, std::sync::Arc<parking_lot::Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                log.lock()
                    .push(String::from_utf8_lossy(&buf[..n]).into_owned());
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (format!("http://{addr}"), seen)
    }

    fn fetch(base: &str) -> PublicPages {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let http = Http::new(base).unwrap();
        runtime.block_on(http.public_pages()).unwrap()
    }

    #[test]
    fn public_pages_come_from_the_instance_root() {
        let body = r#"{"version":1,"landing":true,"legal":{"privacy":{"de":"/de/datenschutz","en":"/en/privacy"}}}"#;
        let reply: &'static str = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_boxed_str(),
        );
        let (base, seen) = serve(reply);
        let pages = fetch(&base);
        assert!(pages.landing);
        assert_eq!(pages.legal.len(), 1);
        assert_eq!(pages.legal[0].0, LegalPageKind::Privacy);
        let head = seen.lock()[0].clone();
        assert!(head.starts_with("GET /public-pages.json "), "{head}");
        assert!(
            !head.to_ascii_lowercase().contains("x-csrf-token"),
            "{head}"
        );
    }

    #[test]
    fn public_pages_fall_back_to_nothing() {
        let (missing, _) =
            serve("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        assert_eq!(fetch(&missing), PublicPages::default());
        let (broken, _) = serve(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 9\r\nConnection: close\r\n\r\n<!doctype",
        );
        assert_eq!(fetch(&broken), PublicPages::default());
        // Nobody listens there.
        let closed = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        assert_eq!(fetch(&closed), PublicPages::default());
    }

    /// `GET /api/notice` (GEL-308): the notice up, or none. A failure
    /// stays one.
    #[test]
    fn the_notice_is_read_and_a_failure_stays_one() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let notice = |reply: &'static str| {
            let (base, seen) = serve(reply);
            let answer = runtime.block_on(Http::new(&base).unwrap().notice());
            let head = seen.lock()[0].clone();
            assert!(head.starts_with("GET /api/notice "), "{head}");
            answer
        };
        let ok = |body: &str| -> &'static str {
            Box::leak(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .into_boxed_str(),
            )
        };
        let up = notice(ok(
            r#"{"notice":{"id":"00000000-0000-0000-0000-000000000007","kind":"outage","text_de":"Störung","text_en":"Outage","starts_at":null,"ends_at":null,"published_at":"2026-12-12T10:00:00Z"}}"#,
        ))
        .unwrap()
        .unwrap();
        assert_eq!(up.id, Uuid::from_u128(7));
        assert_eq!(up.kind, NoticeKind::Outage);
        assert_eq!(notice(ok(r#"{"notice":null}"#)).unwrap(), None);
        let failed = notice(
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(failed.unwrap_err().status(), Some(500));
    }

    /// `GET /api/me/operator-messages` (GEL-191): the conversation; a
    /// failure stays one.
    #[test]
    fn the_official_messages_are_read() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let read = |reply: &'static str| {
            let (base, seen) = serve(reply);
            let answer = runtime.block_on(Http::new(&base).unwrap().operator_messages());
            let head = seen.lock()[0].clone();
            assert!(head.starts_with("GET /api/me/operator-messages "), "{head}");
            answer
        };
        let body = r#"{"instance":"gelabber.example.org","contact":null,"unread":1,"messages":[{"id":"00000000-0000-0000-0000-000000000007","content":"Hallo","created_at":"2026-12-16T10:00:00Z","read":false}]}"#;
        let ok: &'static str = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_boxed_str(),
        );
        let messages = read(ok).unwrap();
        assert_eq!(messages.unread, 1);
        assert_eq!(messages.messages[0].id, Uuid::from_u128(7));
        let failed = read(
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        assert_eq!(failed.unwrap_err().status(), Some(500));
    }

    /// One request as the fake API saw it: request line and body.
    type Seen = Arc<Mutex<Vec<(String, String)>>>;

    /// A fake API: the session route hands out a CSRF token, `answer`
    /// gives status and body for the rest by request line.
    fn fake_api(answer: fn(&str) -> (&'static str, String)) -> (String, Seen) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen: Seen = Arc::default();
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let log = log.clone();
                std::thread::spawn(move || {
                    let mut data = Vec::new();
                    let mut buf = [0u8; 4096];
                    // The head, then as much body as it announces.
                    let (head, body) = loop {
                        let n = stream.read(&mut buf).unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        data.extend_from_slice(&buf[..n]);
                        let text = String::from_utf8_lossy(&data).into_owned();
                        let Some((head, body)) = text.split_once("\r\n\r\n") else {
                            continue;
                        };
                        let length = head
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break (head.to_owned(), body.to_owned());
                        }
                    };
                    let line = head.lines().next().unwrap_or("").to_owned();
                    let (status, reply) = if line.starts_with("GET /api/auth/session ") {
                        (
                            "200 OK",
                            r#"{"user":null,"csrf_token":"t","operator":false}"#.to_owned(),
                        )
                    } else {
                        log.lock().push((line.clone(), body));
                        answer(&line)
                    };
                    let _ = stream.write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                            reply.len()
                        )
                        .as_bytes(),
                    );
                });
            }
        });
        (format!("http://{addr}"), seen)
    }

    fn server_row(id: Uuid) -> String {
        serde_json::json!({
            "id": id, "name": "Filmclub", "owner_id": Uuid::from_u128(9), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "permissions": [], "member_permissions": [], "blocked": false,
        })
        .to_string()
    }

    /// An older server has no `/me/themes/v2`: its version 1 document reads
    /// with the default pair, and gets nothing it would refuse.
    #[test]
    fn an_older_server_reads_and_stores_version_1_themes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            if line.contains("/me/themes/v2") {
                let missing = r#"{"error":{"code":"not_found","message":"Not found."}}"#;
                return ("404 Not Found", missing.to_owned());
            }
            let doc = r#"{"version":1,"revision":4,"active":"system","customThemes":[]}"#;
            ("200 OK", doc.to_owned())
        });
        let http = Http::new(&base).unwrap();
        let color = || "#101418".to_owned();
        let (read, doc) = runtime.block_on(async {
            let read = http.themes().await.unwrap();
            let mut doc = read.clone();
            doc.active = "light-dark-sidebars".into();
            doc.system.dark = "nord".into();
            doc.use_server_accents = Some(false);
            doc.custom_themes.push(Theme {
                version: 2,
                id: "custom-1".into(),
                name: "Abend".into(),
                mode: "dark".into(),
                style: "soft".into(),
                colors: ThemeColors {
                    background: color(),
                    panel: color(),
                    surface: color(),
                    rail: color(),
                    text: color(),
                    muted: color(),
                    accent: color(),
                    border: color(),
                    sidebar_text: Some(color()),
                    sidebar_muted: Some(color()),
                },
                gradients: Some(ThemeGradients {
                    accent: Some(ThemeGradient {
                        to: color(),
                        angle: 90,
                    }),
                    ..ThemeGradients::default()
                }),
            });
            http.put_themes(&doc).await.unwrap();
            (read, doc)
        });
        assert_eq!(read.version, 2);
        assert_eq!(read.system, SystemPair::default());
        assert_eq!(read.use_server_accents, None);
        let (line, body) = seen.lock().last().cloned().unwrap();
        assert_eq!(line, "PUT /api/me/themes HTTP/1.1");
        let sent: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(sent["version"], 1);
        assert_eq!(sent["active"], "light");
        assert_eq!(sent.get("system"), None);
        assert_eq!(sent.get("useServerAccents"), None);
        assert_eq!(sent["customThemes"][0]["version"], 1);
        assert_eq!(
            sent["customThemes"][0]["colors"].as_object().unwrap().len(),
            8
        );

        // It knows no high-contrast preset either, and refuses unknown ids.
        for (active, stored) in [
            ("high-contrast-light", "light"),
            ("high-contrast-dark", "dark"),
            ("nord", "nord"),
        ] {
            let doc = ThemeDocument {
                active: active.into(),
                ..doc.clone()
            };
            runtime.block_on(http.put_themes(&doc)).unwrap();
            let (_, body) = seen.lock().last().cloned().unwrap();
            let sent: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(sent["active"], stored, "{active}");
        }
    }

    /// The server tag's own routes (GEL-98); 404 is a server without them.
    #[test]
    fn a_server_tag_is_read_chosen_and_opened() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            let choices = r#"{"server_id":"00000000-0000-0000-0000-000000000001","tags":[{"server_id":"00000000-0000-0000-0000-000000000001","name":"Filmclub","icon_url":null,"text":"FILM","emoji":null}]}"#;
            let listing = r#"{"server_id":"00000000-0000-0000-0000-000000000001","name":"Filmclub","icon_url":null,"description":"Filme.","language":"de","topic":"art","member_count":3,"join_mode":"open","message_required":false,"member":false,"request":null}"#;
            match line {
                l if l.starts_with("PUT /api/me/server-tag") => ("200 OK", choices.to_owned()),
                l if l.starts_with("GET /api/directory/listings/") => {
                    ("200 OK", listing.to_owned())
                }
                _ => (
                    "404 Not Found",
                    r#"{"error":{"code":"not_found","message":"Not found."}}"#.to_owned(),
                ),
            }
        });
        let http = Http::new(&base).unwrap();
        let film = Uuid::from_u128(1);
        runtime.block_on(async {
            assert_eq!(http.server_tags().await.unwrap(), None);
            let chosen = http.set_server_tag(Some(film)).await.unwrap();
            assert_eq!(chosen.worn().unwrap().text, "FILM");
            http.set_server_tag(None).await.unwrap();
            assert_eq!(http.listing(film).await.unwrap().name, "Filmclub");
        });
        assert_eq!(
            *seen.lock(),
            [
                ("GET /api/me/server-tag HTTP/1.1".to_owned(), String::new()),
                (
                    "PUT /api/me/server-tag HTTP/1.1".to_owned(),
                    format!(r#"{{"server_id":"{film}"}}"#)
                ),
                (
                    "PUT /api/me/server-tag HTTP/1.1".to_owned(),
                    r#"{"server_id":null}"#.to_owned()
                ),
                (
                    format!("GET /api/directory/listings/{film} HTTP/1.1"),
                    String::new()
                ),
            ]
        );
    }

    /// The search's query, as the web's `listingsPath` writes it.
    #[test]
    fn the_search_leaves_out_what_is_not_set() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            let body = if line.starts_with("GET /api/directory ") {
                r#"{"enabled":true,"languages":[{"code":"de","name":"Deutsch","listings":3}],"topics":[]}"#
            } else {
                r#"{"listings":[],"next_offset":null}"#
            };
            ("200 OK", body.to_owned())
        });
        let http = Http::new(&base).unwrap();
        let status = runtime.block_on(http.directory_status()).unwrap();
        assert_eq!(status.languages[0].listings, 3);
        for (q, language, topic, offset) in [
            (None, None, None, 0),
            (Some(""), Some(""), Some(""), 0),
            (Some("rust & co"), None, None, 0),
            (None, Some("en"), None, 30),
            (Some("50%_"), Some("de"), Some("music"), 60),
        ] {
            let page = runtime
                .block_on(http.listings(q, language, topic, offset))
                .unwrap();
            assert!(page.listings.is_empty() && page.next_offset.is_none());
        }
        let lines: Vec<String> = seen.lock().iter().map(|(l, _)| l.clone()).collect();
        assert_eq!(
            lines,
            [
                "GET /api/directory HTTP/1.1",
                "GET /api/directory/listings HTTP/1.1",
                "GET /api/directory/listings HTTP/1.1",
                "GET /api/directory/listings?q=rust+%26+co HTTP/1.1",
                "GET /api/directory/listings?language=en&offset=30 HTTP/1.1",
                "GET /api/directory/listings?q=50%25_&language=de&topic=music&offset=60 HTTP/1.1",
            ]
        );
    }

    /// The overview's shared files: the attachment's fields flattened in,
    /// with the message, channel, sender and time.
    #[test]
    fn shared_files_read_the_flattened_attachment() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|_| {
            (
                "200 OK",
                serde_json::json!([
                    {
                        "id": Uuid::from_u128(1), "filename": "Blatt_4.pdf",
                        "content_type": "application/pdf", "size": 655360,
                        "message_id": Uuid::from_u128(2), "channel_id": Uuid::from_u128(3),
                        "author": {"id": Uuid::from_u128(4), "name": "Silas", "avatar_url": null},
                        "created_at": "2026-11-23T22:40:00Z"
                    },
                    {
                        "id": Uuid::from_u128(5), "filename": "a.png", "content_type": "image/png",
                        "size": 10, "width": 1600, "height": 900, "thumbnail": true,
                        "message_id": Uuid::from_u128(6), "channel_id": Uuid::from_u128(3),
                        "author": {"id": Uuid::from_u128(4), "name": "Silas", "avatar_url": "/api/avatars/x"},
                        "created_at": "2026-11-23T22:30:00Z"
                    },
                    {"broken": true}
                ])
                .to_string(),
            )
        });
        let http = Http::new(&base).unwrap();
        let server = Uuid::from_u128(9);
        let files = runtime.block_on(http.shared_files(server, 12)).unwrap();
        assert_eq!(files.len(), 2, "the broken row is left out");
        assert_eq!(files[0].attachment.filename, "Blatt_4.pdf");
        assert_eq!(files[0].attachment.size, 655360);
        assert_eq!(files[0].message_id, Uuid::from_u128(2));
        assert_eq!(files[0].channel_id, Uuid::from_u128(3));
        assert_eq!(files[0].author.name, "Silas");
        assert_eq!(files[1].attachment.width, Some(1600));
        assert!(files[1].attachment.thumbnail);
        assert_eq!(
            seen.lock()[0].0,
            format!("GET /api/servers/{server}/attachments?limit=12 HTTP/1.1")
        );
    }

    /// Every write goes to its route with the web's body.
    #[test]
    fn the_writes_go_to_their_routes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            let server = Uuid::from_u128(1);
            match line.split(' ').take(2).collect::<Vec<_>>().as_slice() {
                [_, path] if path.ends_with("/join") => ("200 OK", server_row(server)),
                ["POST", path] if path.ends_with("/request") => {
                    ("201 Created", r#"{"request":"pending"}"#.to_owned())
                }
                ["POST", path] if path.ends_with("/reports") || path.ends_with("/flags") => (
                    "201 Created",
                    r#"{"id":"00000000-0000-0000-0000-000000000004","created_at":"2026-11-10T10:00:00Z"}"#
                        .to_owned(),
                ),
                [_, path] if path.ends_with("/listing") => (
                    "200 OK",
                    r#"{"listed":true,"description":"Filme.","language":"de","topic":"art","join_mode":"open","delisted":false,"listed_at":"2026-11-10T10:00:00Z","message_required":false}"#
                        .to_owned(),
                ),
                ["GET", path] if path.ends_with("/flags") => (
                    "200 OK",
                    r#"{"total":1,"flags":[{"id":"00000000-0000-0000-0000-000000000008","message_id":"00000000-0000-0000-0000-000000000006","channel_id":"00000000-0000-0000-0000-000000000002","reporter":{"id":"00000000-0000-0000-0000-000000000003","name":"Kai"},"reason":"spam","details":"","created_at":"2026-11-10T10:00:00Z","message_exists":false,"snapshot":{"message_id":"00000000-0000-0000-0000-000000000006","author":{"id":"00000000-0000-0000-0000-000000000007","name":"Jonas","avatar_url":null},"content":"Kauft Uhren!","attachments":["uhr.png"],"created_at":"2026-11-10T09:00:00Z","edited_at":null,"server":{"id":"00000000-0000-0000-0000-000000000001","name":"Wohnzimmer"},"channel":{"id":"00000000-0000-0000-0000-000000000002","name":"allgemein"}}}]}"#
                        .to_owned(),
                ),
                ["GET", "/api/report-notices"] => (
                    "200 OK",
                    r#"[{"id":"00000000-0000-0000-0000-000000000009","target_kind":"server","target_name":"Filmclub","created_at":"2026-11-10T10:00:00Z"}]"#
                        .to_owned(),
                ),
                ["GET", path] if path.contains("/join-requests/history") => (
                    "200 OK",
                    r#"{"entries":[{"id":7,"user":{"id":"00000000-0000-0000-0000-000000000003","name":"Kai","avatar_url":null},"decision":"declined","by":null,"decided_at":"2026-12-20T10:00:00Z"},{"id":6,"decision":"withdrawn"}],"next":6}"#.to_owned(),
                ),
                ["POST", path] if path.ends_with("/decline-all") => {
                    ("200 OK", r#"{"declined":1}"#.to_owned())
                }
                ["GET", "/api/users/me/join-requests"] => (
                    "200 OK",
                    r#"[{"server_id":"00000000-0000-0000-0000-000000000001","name":"Keller","icon_url":null,"state":"declined","created_at":"2026-12-20T10:00:00Z","retry_at":"2026-12-28T10:00:00Z"},{"server_id":"00000000-0000-0000-0000-000000000002","state":"paused"}]"#
                        .to_owned(),
                ),
                ["GET", path] if path.ends_with("/join-requests") => (
                    "200 OK",
                    r#"[{"user_id":"00000000-0000-0000-0000-000000000003","name":"Kai","avatar_url":null,"message":"","created_at":"2026-11-10T10:00:00Z"}]"#
                        .to_owned(),
                ),
                ["PATCH", path] if path.starts_with("/api/messages/") => (
                    "200 OK",
                    include_str!("../tests/fixtures/edit.json").to_owned(),
                ),
                _ => ("204 No Content", String::new()),
            }
        });
        let http = Http::new(&base).unwrap();
        let (server, kai) = (Uuid::from_u128(1), Uuid::from_u128(3));
        let (message, picture) = (Uuid::from_u128(6), Uuid::from_u128(5));
        runtime.block_on(async {
            assert_eq!(http.join_listing(server).await.unwrap().id, server);
            let answer = http.request_join(server, "Hallo!").await.unwrap();
            assert_eq!(answer.request, RequestState::Pending);
            http.withdraw_request(server).await.unwrap();
            // One this client cannot read is left out.
            let own = http.own_join_requests().await.unwrap();
            assert_eq!(own.len(), 1);
            assert_eq!(own[0].state, RequestState::Declined);
            let report = ReportBody {
                reason: ReportReason::Other,
                details: Some("Werbung".into()),
                server_id: None,
            };
            assert_eq!(
                http.report_listing(server, &report).await.unwrap().id,
                Uuid::from_u128(4)
            );
            assert_eq!(
                http.report_message(message, &report).await.unwrap().id,
                Uuid::from_u128(4)
            );
            assert_eq!(
                http.report_user(kai, &report).await.unwrap().id,
                Uuid::from_u128(4)
            );
            assert_eq!(
                http.flag_message(message, &report).await.unwrap().id,
                Uuid::from_u128(4)
            );
            let flags = http.flags(server).await.unwrap();
            assert_eq!(flags.total, 1);
            assert_eq!(flags.flags[0].reporter.as_ref().unwrap().name, "Kai");
            assert!(!flags.flags[0].message_exists);
            assert_eq!(flags.flags[0].snapshot.author.name, "Jonas");
            assert_eq!(
                flags.flags[0].snapshot.channel.name.as_deref(),
                Some("allgemein")
            );
            http.flag_done(Uuid::from_u128(8)).await.unwrap();
            let notices = http.report_notices().await.unwrap();
            assert_eq!(notices[0].target_kind, ReportTargetKind::Server);
            http.dismiss_report_notice(notices[0].id).await.unwrap();
            assert!(http.listing_settings(server).await.unwrap().listed);
            let form = ListingSettingsBody {
                listed: true,
                description: "Filme.".into(),
                language: "de".into(),
                topic: "art".into(),
                join_mode: JoinMode::Open,
                tag: Some("FILM".into()),
                tag_emoji: Some(String::new()),
                request_prompt: Some("Was baust du?".into()),
                message_required: Some(true),
            };
            let saved = http.put_listing_settings(server, &form).await.unwrap();
            assert_eq!(saved.join_mode, JoinMode::Open);
            assert_eq!(http.join_requests(server).await.unwrap()[0].user_id, kai);
            http.accept_join_request(server, kai).await.unwrap();
            http.decline_join_request(server, kai).await.unwrap();
            // More than one call takes go in two.
            let many: Vec<Uuid> = (0..=JOIN_REQUESTS_AT_ONCE).map(|_| kai).collect();
            http.decline_join_requests(server, &many).await.unwrap();
            // An entry this client cannot read is left out.
            let history = http.join_history(server, None).await.unwrap();
            assert_eq!((history.entries.len(), history.next), (1, Some(6)));
            assert_eq!(history.entries[0].decision, JoinDecision::Declined);
            assert_eq!(history.entries[0].user.name, "Kai");
            assert!(history.entries[0].by.is_none());
            http.join_history(server, history.next).await.unwrap();
            // An alt text alone: the message's text is not sent and stays.
            http.edit_alt_text(message, picture, "Ein Hund.")
                .await
                .unwrap();
            http.edit_alt_text(message, picture, "").await.unwrap();
        });
        let s = "00000000-0000-0000-0000-000000000001";
        let u = "00000000-0000-0000-0000-000000000003";
        let m = "00000000-0000-0000-0000-000000000006";
        let users = |n: usize| {
            format!(
                r#"{{"user_ids":[{}]}}"#,
                vec![format!("\"{u}\""); n].join(",")
            )
        };
        let (hundred, one) = (users(100), users(1));
        let expected = [
            (format!("POST /api/directory/listings/{s}/join"), ""),
            (
                format!("POST /api/directory/listings/{s}/request"),
                r#"{"message":"Hallo!"}"#,
            ),
            (format!("DELETE /api/users/me/join-requests/{s}"), ""),
            ("GET /api/users/me/join-requests".to_owned(), ""),
            (
                format!("POST /api/servers/{s}/reports"),
                r#"{"reason":"other","details":"Werbung"}"#,
            ),
            (
                format!("POST /api/messages/{m}/reports"),
                r#"{"reason":"other","details":"Werbung"}"#,
            ),
            (
                format!("POST /api/users/{u}/reports"),
                r#"{"reason":"other","details":"Werbung"}"#,
            ),
            (
                format!("POST /api/messages/{m}/flags"),
                r#"{"reason":"other","details":"Werbung"}"#,
            ),
            (format!("GET /api/servers/{s}/flags"), ""),
            (
                "POST /api/flags/00000000-0000-0000-0000-000000000008/done".to_owned(),
                "",
            ),
            ("GET /api/report-notices".to_owned(), ""),
            (
                "DELETE /api/report-notices/00000000-0000-0000-0000-000000000009".to_owned(),
                "",
            ),
            (format!("GET /api/servers/{s}/listing"), ""),
            (
                format!("PUT /api/servers/{s}/listing"),
                r#"{"listed":true,"description":"Filme.","language":"de","topic":"art","join_mode":"open","tag":"FILM","tag_emoji":"","request_prompt":"Was baust du?","message_required":true}"#,
            ),
            (format!("GET /api/servers/{s}/join-requests"), ""),
            (
                format!("POST /api/servers/{s}/join-requests/{u}/accept"),
                "",
            ),
            (
                format!("POST /api/servers/{s}/join-requests/{u}/decline"),
                "",
            ),
            (
                format!("POST /api/servers/{s}/join-requests/decline-all"),
                hundred.as_str(),
            ),
            (
                format!("POST /api/servers/{s}/join-requests/decline-all"),
                one.as_str(),
            ),
            (format!("GET /api/servers/{s}/join-requests/history"), ""),
            (
                format!("GET /api/servers/{s}/join-requests/history?before=6"),
                "",
            ),
            (
                format!("PATCH /api/messages/{m}"),
                r#"{"attachment_descriptions":{"00000000-0000-0000-0000-000000000005":"Ein Hund."}}"#,
            ),
            (
                format!("PATCH /api/messages/{m}"),
                r#"{"attachment_descriptions":{"00000000-0000-0000-0000-000000000005":null}}"#,
            ),
        ];
        let seen = seen.lock();
        assert_eq!(seen.len(), expected.len(), "{seen:?}");
        for ((line, body), (want_line, want_body)) in seen.iter().zip(expected) {
            assert_eq!(line, &format!("{want_line} HTTP/1.1"));
            assert_eq!(body, want_body, "{line}");
        }
    }

    /// The audit log (GEL-140): the filters set go in the query, the next
    /// page asks with `before` = the last `next`; an entry this client
    /// cannot read is left out. A kick or ban sends its reason trimmed, a
    /// blank one not at all; a ban also how far back the member's messages
    /// go (GEL-118).
    #[test]
    fn the_audit_log_pages_and_moderation_sends_its_reason() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            if !line.starts_with("GET ") {
                return ("204 No Content", String::new());
            }
            let next = if line.contains("before=") {
                serde_json::Value::Null
            } else {
                serde_json::json!(73)
            };
            let body = serde_json::json!({
                "entries": [
                    {
                        "id": 123, "action": "channel.update",
                        "actor": {"id": Uuid::from_u128(4), "name": "Ada", "avatar_url": null},
                        "user": null,
                        "target": {"id": null, "name": "chat"},
                        "changes": {
                            "name": {"old": "allgemein", "new": "chat"},
                            "roles": {"old": [], "new": ["Mods"]},
                            "limited": {"old": false, "new": true}
                        },
                        "reason": null, "created_at": "2026-12-16T10:00:00Z"
                    },
                    {"id": "broken"}
                ],
                "next": next,
            });
            ("200 OK", body.to_string())
        });
        let http = Http::new(&base).unwrap();
        let (server, ada) = (Uuid::from_u128(1), Uuid::from_u128(4));
        runtime.block_on(async {
            let first = http.audit(server, &AuditQuery::default()).await.unwrap();
            assert_eq!(first.next, Some(73));
            assert_eq!(first.entries.len(), 1, "the broken entry is left out");
            let e = &first.entries[0];
            assert_eq!(e.action, "channel.update");
            assert_eq!(e.actor.as_ref().map(|a| a.name.as_str()), Some("Ada"));
            let changes = e.changes.as_ref().unwrap();
            assert_eq!(changes["name"].new, Some(AuditValue::Text("chat".into())));
            assert_eq!(changes["roles"].old, Some(AuditValue::List(vec![])));
            assert_eq!(changes["limited"].new, Some(AuditValue::Bool(true)));
            let q = AuditQuery {
                actor: Some(ada),
                kind: Some(AuditKind::Channel),
                before: first.next,
            };
            assert_eq!(http.audit(server, &q).await.unwrap().next, None);
            http.kick(server, ada, Some("  Spam  ")).await.unwrap();
            http.ban(server, ada, Some(" "), DeleteMessages::None)
                .await
                .unwrap();
            http.ban(server, ada, Some(" Spam "), DeleteMessages::LastDay)
                .await
                .unwrap();
            http.ban(server, ada, None, DeleteMessages::LastWeek)
                .await
                .unwrap();
        });
        let s = "00000000-0000-0000-0000-000000000001";
        let u = "00000000-0000-0000-0000-000000000004";
        let expected = [
            (format!("GET /api/servers/{s}/audit"), String::new()),
            (
                format!("GET /api/servers/{s}/audit?actor={u}&kind=channel&before=73"),
                String::new(),
            ),
            (
                format!("POST /api/servers/{s}/kick"),
                format!(r#"{{"user_id":"{u}","reason":"Spam"}}"#),
            ),
            (
                format!("POST /api/servers/{s}/ban"),
                format!(r#"{{"user_id":"{u}","delete_messages_seconds":0}}"#),
            ),
            (
                format!("POST /api/servers/{s}/ban"),
                format!(r#"{{"user_id":"{u}","reason":"Spam","delete_messages_seconds":86400}}"#),
            ),
            (
                format!("POST /api/servers/{s}/ban"),
                format!(r#"{{"user_id":"{u}","delete_messages_seconds":604800}}"#),
            ),
        ];
        let seen = seen.lock();
        assert_eq!(seen.len(), expected.len(), "{seen:?}");
        for ((line, body), (want_line, want_body)) in seen.iter().zip(expected) {
            assert_eq!(line, &format!("{want_line} HTTP/1.1"));
            assert_eq!(body, &want_body, "{line}");
        }
    }

    /// GEL-113: a timeout is a PUT of its length and the trimmed reason (a
    /// blank one is left out) that answers the end; lifting is a DELETE.
    #[test]
    fn a_timeout_is_put_and_lifted() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            if line.starts_with("PUT ") {
                (
                    "200 OK",
                    r#"{"timeout_until":"2026-12-16T15:00:00Z"}"#.to_owned(),
                )
            } else {
                ("204 No Content", String::new())
            }
        });
        let http = Http::new(&base).unwrap();
        let (server, ada) = (Uuid::from_u128(1), Uuid::from_u128(4));
        runtime.block_on(async {
            let set = http
                .timeout(server, ada, 600, Some("  Spam  "))
                .await
                .unwrap();
            assert_eq!(
                set.timeout_until,
                "2026-12-16T15:00:00Z".parse::<Timestamp>().unwrap()
            );
            http.timeout(server, ada, 60, Some(" ")).await.unwrap();
            http.lift_timeout(server, ada).await.unwrap();
        });
        let path = "/api/servers/00000000-0000-0000-0000-000000000001/members/\
                    00000000-0000-0000-0000-000000000004/timeout";
        let expected = [
            (
                format!("PUT {path}"),
                r#"{"seconds":600,"reason":"Spam"}"#.to_owned(),
            ),
            (format!("PUT {path}"), r#"{"seconds":60}"#.to_owned()),
            (format!("DELETE {path}"), String::new()),
        ];
        let seen = seen.lock();
        assert_eq!(seen.len(), expected.len(), "{seen:?}");
        for ((line, body), (want_line, want_body)) in seen.iter().zip(expected) {
            assert_eq!(line, &format!("{want_line} HTTP/1.1"));
            assert_eq!(body, &want_body, "{line}");
        }
    }

    /// One's own texts in a server are a PATCH of those that changed
    /// (GEL-91, GEL-94), one's pictures there a PUT of the bytes and a
    /// DELETE, each answering all that is kept; a moderator's reset of a
    /// nickname is a DELETE of someone's.
    #[test]
    fn a_server_profile_is_written_in_parts() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            if line.contains("/members/me") {
                let kept = r#"{"nickname":"Lenchen","avatar_url":"/a","banner_url":null,
                               "bio":null,"pronouns":"sie/ihr"}"#;
                ("200 OK", kept.to_owned())
            } else {
                ("204 No Content", String::new())
            }
        });
        let http = Http::new(&base).unwrap();
        let (server, ada) = (Uuid::from_u128(1), Uuid::from_u128(4));
        runtime.block_on(async {
            let texts = ServerProfilePatch {
                nickname: Some("Lenchen".into()),
                bio: Some(String::new()),
                pronouns: None,
            };
            let kept = http.set_server_texts(server, &texts).await.unwrap();
            assert_eq!(kept.nickname.as_deref(), Some("Lenchen"));
            assert_eq!(kept.pronouns.as_deref(), Some("sie/ihr"));
            let picture = http
                .upload_server_picture(server, ServerPicture::Avatar, "image/png", b"png".into())
                .await;
            assert_eq!(picture.unwrap().avatar_url.as_deref(), Some("/a"));
            http.remove_server_picture(server, ServerPicture::Banner)
                .await
                .unwrap();
            http.reset_server_nickname(server, ada).await.unwrap();
        });
        let me = "/api/servers/00000000-0000-0000-0000-000000000001/members/me";
        let expected = [
            (format!("PATCH {me}"), r#"{"nickname":"Lenchen","bio":""}"#),
            (format!("PUT {me}/avatar"), "png"),
            (format!("DELETE {me}/banner"), ""),
            (
                "DELETE /api/servers/00000000-0000-0000-0000-000000000001/members/\
                 00000000-0000-0000-0000-000000000004/nickname"
                    .to_owned(),
                "",
            ),
        ];
        let seen = seen.lock();
        assert_eq!(seen.len(), expected.len(), "{seen:?}");
        for ((line, body), (want_line, want_body)) in seen.iter().zip(expected) {
            assert_eq!(line, &format!("{want_line} HTTP/1.1"));
            assert_eq!(body, want_body, "{line}");
        }
    }

    /// GEL-91: a nickname the server turns down names its field.
    #[test]
    fn a_refused_server_nickname_names_the_field() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, _) = fake_api(|_| {
            (
                "422 Unprocessable Entity",
                r#"{"error":"validation_failed","fields":{"nickname":"reserved"}}"#.to_owned(),
            )
        });
        let http = Http::new(&base).unwrap();
        let texts = ServerProfilePatch {
            nickname: Some("Lena (Operator)".into()),
            ..ServerProfilePatch::default()
        };
        let refused = runtime
            .block_on(http.set_server_texts(Uuid::from_u128(1), &texts))
            .unwrap_err();
        assert_eq!(refused.code(), "validation_failed");
        assert_eq!(refused.field("nickname"), Some("reserved"));
    }

    /// A bulk ban or kick (GEL-121) sends every id, the trimmed reason and,
    /// for a ban, how far back messages go, and reads who was refused.
    #[test]
    fn bulk_moderation_sends_the_ids_and_reads_the_refused() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            let (done, refused) = (
                "00000000-0000-0000-0000-000000000004",
                "00000000-0000-0000-0000-000000000005",
            );
            let body = if line.contains("/bans ") {
                format!(r#"{{"banned":["{done}"],"refused":["{refused}"]}}"#)
            } else {
                format!(r#"{{"kicked":["{done}"],"refused":[]}}"#)
            };
            ("200 OK", body)
        });
        let http = Http::new(&base).unwrap();
        let server = Uuid::from_u128(1);
        let users = [Uuid::from_u128(4), Uuid::from_u128(5)];
        runtime.block_on(async {
            let banned = http
                .ban_many(server, &users, Some(" Spam "), DeleteMessages::LastHour)
                .await
                .unwrap();
            assert_eq!(banned.banned, [users[0]]);
            assert_eq!(banned.refused, [users[1]]);
            let kicked = http.kick_many(server, &users, Some(" ")).await.unwrap();
            assert_eq!(kicked.kicked, [users[0]]);
            assert!(kicked.refused.is_empty());
        });
        let (s, a, b) = (
            "00000000-0000-0000-0000-000000000001",
            "00000000-0000-0000-0000-000000000004",
            "00000000-0000-0000-0000-000000000005",
        );
        let expected = [
            (
                format!("POST /api/servers/{s}/bans HTTP/1.1"),
                format!(
                    r#"{{"user_ids":["{a}","{b}"],"reason":"Spam","delete_messages_seconds":3600}}"#
                ),
            ),
            (
                format!("POST /api/servers/{s}/kicks HTTP/1.1"),
                format!(r#"{{"user_ids":["{a}","{b}"]}}"#),
            ),
        ];
        assert_eq!(*seen.lock(), expected);
    }

    /// "Alle aktiven Einladungslinks widerrufen" (GEL-121) lists the links,
    /// revokes each and counts them; one gone meanwhile is no failure.
    #[test]
    fn revoking_all_links_revokes_each_listed_one() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            if line.starts_with("GET ") {
                let invite = |code: &str| {
                    serde_json::json!({
                        "code": code, "server_id": Uuid::from_u128(1),
                        "created_by": Uuid::from_u128(4), "creator_name": "Ada",
                        "creator_avatar_url": null, "role_ids": [], "admits_directly": false, "uses": 0, "max_uses": null,
                        "expires_at": null, "created_at": "2026-12-01T10:00:00Z"
                    })
                };
                let list = serde_json::json!([invite("abc123"), invite("gone99")]);
                return ("200 OK", list.to_string());
            }
            if line.contains("gone99") {
                return (
                    "404 Not Found",
                    r#"{"error":"not_found","message":"x"}"#.to_owned(),
                );
            }
            ("204 No Content", String::new())
        });
        let http = Http::new(&base).unwrap();
        let revoked = runtime
            .block_on(http.revoke_all_invites(Uuid::from_u128(1)))
            .unwrap();
        assert_eq!(revoked, 1);
        let lines: Vec<String> = seen.lock().iter().map(|(l, _)| l.clone()).collect();
        assert_eq!(
            lines,
            [
                "GET /api/servers/00000000-0000-0000-0000-000000000001/invites HTTP/1.1",
                "DELETE /api/invites/abc123 HTTP/1.1",
                "DELETE /api/invites/gone99 HTTP/1.1",
            ]
        );
    }

    /// Rings (GEL-202): who can be rung, the ring and its answer; and the
    /// answer to a conversation's call (GEL-322).
    #[test]
    fn rings_go_to_their_routes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            if line.starts_with("GET ") {
                let body = serde_json::json!({"members": [
                    {"user_id": Uuid::from_u128(4)},
                    {"user_id": Uuid::from_u128(5), "retry_after": 87},
                ]});
                ("200 OK", body.to_string())
            } else {
                ("204 No Content", String::new())
            }
        });
        let http = Http::new(&base).unwrap();
        let (channel, ada, ben) = (Uuid::from_u128(3), Uuid::from_u128(4), Uuid::from_u128(5));
        runtime.block_on(async {
            let members = http.ring_candidates(channel).await.unwrap();
            let shown: Vec<_> = members.iter().map(|m| (m.user_id, m.retry_after)).collect();
            assert_eq!(shown, [(ada, None), (ben, Some(87))]);
            http.ring_member(channel, ada).await.unwrap();
            http.answer_ring(channel).await.unwrap();
            http.answer_call(channel, true).await.unwrap();
            http.answer_call(channel, false).await.unwrap();
        });
        let answer = format!("POST /api/dms/{channel}/call/answer");
        let route = format!("/api/channels/{channel}/ring");
        let seen: Vec<(String, String)> = seen
            .lock()
            .iter()
            .map(|r| (r.0.replace(" HTTP/1.1", ""), r.1.clone()))
            .collect();
        assert_eq!(
            seen,
            [
                (format!("GET {route}"), String::new()),
                (format!("POST {route}"), format!(r#"{{"user_id":"{ada}"}}"#)),
                (format!("DELETE {route}"), String::new()),
                (answer.clone(), r#"{"accept":true}"#.into()),
                (answer, r#"{"accept":false}"#.into()),
            ]
        );
    }

    /// GEL-282: pinning, unpinning and closing a DM.
    #[test]
    fn dm_pins_and_closes_go_to_their_routes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            if line.starts_with("POST ") {
                return ("204 No Content", String::new());
            }
            let pinned = line.starts_with("PUT ").then_some("2026-12-21T08:00:00Z");
            let dm = serde_json::json!({
                "id": Uuid::from_u128(3), "kind": "dm", "created_at": "2026-10-01T00:00:00Z",
                "peer": {"id": Uuid::from_u128(4), "name": "Jonas", "avatar_url": null},
                "pinned_at": pinned,
            });
            ("200 OK", dm.to_string())
        });
        let http = Http::new(&base).unwrap();
        let dm = Uuid::from_u128(3);
        runtime.block_on(async {
            let pinned = http.pin_dm(dm, true).await.unwrap();
            assert_eq!(
                pinned.pinned_at().unwrap().to_rfc3339(),
                "2026-12-21T08:00:00+00:00"
            );
            assert_eq!(http.pin_dm(dm, false).await.unwrap().pinned_at(), None);
            http.close_dm(dm).await.unwrap();
        });
        let seen: Vec<String> = seen
            .lock()
            .iter()
            .map(|r| r.0.replace(" HTTP/1.1", ""))
            .collect();
        assert_eq!(
            seen,
            [
                format!("PUT /api/dms/{dm}/pin"),
                format!("DELETE /api/dms/{dm}/pin"),
                format!("POST /api/dms/{dm}/close"),
            ]
        );
    }

    /// Voice moderation (GEL-145): each action's route and body, a mute
    /// with only the flag it changes, and the destinations read.
    #[test]
    fn voice_moderation_goes_to_its_routes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            if line.starts_with("GET ") {
                let body = serde_json::json!({"channel_ids": [Uuid::from_u128(3)]});
                ("200 OK", body.to_string())
            } else if line.contains("/voice/mute") {
                ("200 OK", r#"{"muted":true,"deafened":false}"#.into())
            } else {
                ("204 No Content", String::new())
            }
        });
        let http = Http::new(&base).unwrap();
        let (server, ada, kino) = (Uuid::from_u128(1), Uuid::from_u128(4), Uuid::from_u128(3));
        runtime.block_on(async {
            http.voice_disconnect(server, ada).await.unwrap();
            http.voice_move(server, ada, kino).await.unwrap();
            let state = http
                .voice_mute(server, ada, Some(true), None)
                .await
                .unwrap();
            assert_eq!(
                state,
                VoiceMute {
                    muted: true,
                    deafened: false
                }
            );
            http.voice_mute(server, ada, None, Some(false))
                .await
                .unwrap();
            assert_eq!(http.voice_destinations(server, ada).await.unwrap(), [kino]);
        });
        let s = "00000000-0000-0000-0000-000000000001";
        let u = "00000000-0000-0000-0000-000000000004";
        let c = "00000000-0000-0000-0000-000000000003";
        let expected = [
            (
                format!("POST /api/servers/{s}/voice/disconnect"),
                format!(r#"{{"user_id":"{u}"}}"#),
            ),
            (
                format!("POST /api/servers/{s}/voice/move"),
                format!(r#"{{"channel_id":"{c}","user_id":"{u}"}}"#),
            ),
            (
                format!("POST /api/servers/{s}/voice/mute"),
                format!(r#"{{"muted":true,"user_id":"{u}"}}"#),
            ),
            (
                format!("POST /api/servers/{s}/voice/mute"),
                format!(r#"{{"deafened":false,"user_id":"{u}"}}"#),
            ),
            (
                format!("GET /api/servers/{s}/voice/destinations?user_id={u}"),
                String::new(),
            ),
        ];
        let seen = seen.lock();
        assert_eq!(seen.len(), expected.len(), "{seen:?}");
        for ((line, body), (want_line, want_body)) in seen.iter().zip(expected) {
            assert_eq!(line, &format!("{want_line} HTTP/1.1"));
            assert_eq!(body, &want_body, "{line}");
        }
    }

    /// GEL-157: a pause of every way in is a PUT of its hours (`null`: no
    /// end) and whether direct messages pause too, answering the pause;
    /// resuming is a DELETE.
    #[test]
    fn a_pause_of_joins_is_put_and_resumed() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            if line.starts_with("PUT ") {
                (
                    "200 OK",
                    r#"{"until":"2026-12-16T15:00:00Z","dms":true}"#.to_owned(),
                )
            } else {
                ("204 No Content", String::new())
            }
        });
        let http = Http::new(&base).unwrap();
        let server = Uuid::from_u128(1);
        runtime.block_on(async {
            let pause = http
                .pause_joins(
                    server,
                    PauseJoins {
                        hours: Some(6),
                        dms: true,
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                pause,
                JoinsPause {
                    until: Some("2026-12-16T15:00:00Z".parse::<Timestamp>().unwrap()),
                    dms: true
                }
            );
            http.pause_joins(
                server,
                PauseJoins {
                    hours: None,
                    dms: false,
                },
            )
            .await
            .unwrap();
            http.resume_joins(server).await.unwrap();
        });
        let path = "/api/servers/00000000-0000-0000-0000-000000000001/joins-pause";
        let expected = [
            (format!("PUT {path}"), r#"{"hours":6,"dms":true}"#),
            (format!("PUT {path}"), r#"{"hours":null,"dms":false}"#),
            (format!("DELETE {path}"), ""),
        ];
        let seen = seen.lock();
        assert_eq!(seen.len(), expected.len(), "{seen:?}");
        for ((line, body), (want_line, want_body)) in seen.iter().zip(expected) {
            assert_eq!(line, &format!("{want_line} HTTP/1.1"));
            assert_eq!(body, want_body, "{line}");
        }
    }

    /// The role order goes whole to its route, highest first, and the
    /// answer's roles come back in their new order (GEL-317).
    #[test]
    fn the_role_order_goes_to_its_route() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|_| {
            let role = |n: u128, position: i32| {
                serde_json::json!({
                    "id": Uuid::from_u128(n), "server_id": Uuid::from_u128(1),
                    "name": format!("r{n}"), "color": "blue", "permissions": [],
                    "position": position, "created_at": "2026-10-01T00:00:00Z",
                })
            };
            (
                "200 OK",
                serde_json::json!([role(3, 0), role(2, 1)]).to_string(),
            )
        });
        let http = Http::new(&base).unwrap();
        let (a, b) = (Uuid::from_u128(2), Uuid::from_u128(3));
        let roles = runtime
            .block_on(http.reorder_roles(Uuid::from_u128(1), &[b, a]))
            .unwrap();
        assert_eq!(
            roles.iter().map(|r| (r.id, r.position)).collect::<Vec<_>>(),
            [(b, 0), (a, 1)]
        );
        let seen = seen.lock();
        assert_eq!(
            seen.as_slice(),
            [(
                "PUT /api/servers/00000000-0000-0000-0000-000000000001/roles/order HTTP/1.1"
                    .to_owned(),
                format!(r#"{{"role_ids":["{b}","{a}"]}}"#),
            )]
        );
    }

    /// "Rolle duplizieren" sends the copy's name to the source's route and
    /// reads the copy from the answer (GEL-323).
    #[test]
    fn a_duplicate_goes_to_its_route() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|_| {
            (
                "201 Created",
                serde_json::json!({
                    "id": Uuid::from_u128(4), "server_id": Uuid::from_u128(1),
                    "name": "Moderation (Kopie)", "color": "none", "permissions": [],
                    "position": 1, "hoist": true, "created_at": "2026-10-01T00:00:00Z",
                })
                .to_string(),
            )
        });
        let http = Http::new(&base).unwrap();
        let copy = runtime
            .block_on(http.duplicate_role(Uuid::from_u128(2), "Moderation (Kopie)"))
            .unwrap();
        assert_eq!(
            (copy.id, copy.color, copy.position),
            (Uuid::from_u128(4), RoleColor::NoColor, 1)
        );
        let seen = seen.lock();
        assert_eq!(
            seen.as_slice(),
            [(
                "POST /api/roles/00000000-0000-0000-0000-000000000002/duplicate HTTP/1.1"
                    .to_owned(),
                r#"{"name":"Moderation (Kopie)"}"#.to_owned(),
            )]
        );
    }

    /// The directory's refusals keep their codes and copy.
    #[test]
    fn the_directory_codes_are_known() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, _) = fake_api(|_| {
            (
                "409 Conflict",
                r#"{"error":"join_request_declined","message":"declined","retry_after":3600}"#
                    .to_owned(),
            )
        });
        let http = Http::new(&base).unwrap();
        let error = runtime
            .block_on(http.request_join(Uuid::from_u128(1), ""))
            .unwrap_err();
        assert_eq!(error.code(), "join_request_declined");
        assert_eq!(error.retry_after(), Some(3600.0));
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        for (code, text) in [
            (
                "join_request_required",
                "Diesem Server trittst du nur auf Anfrage bei.",
            ),
            (
                "join_request_declined",
                "Deine Anfrage wurde nicht angenommen. Du kannst in ein paar Tagen wieder anfragen.",
            ),
            (
                "join_requests_full",
                "Gerade sind zu viele Anfragen offen. Bitte später noch einmal versuchen.",
            ),
            ("already_member", "Du bist schon Mitglied dieses Servers."),
        ] {
            assert_eq!(crate::http::error_message(code), text);
        }
        drop(_german);
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            crate::http::error_message("already_member"),
            "You are already a member of this server."
        );
    }

    /// Devices, export, deletion and transfer go to their routes with the
    /// web's bodies (#519); a deletion always says whether the messages
    /// stay (GEL-291), a deactivation never.
    #[test]
    fn the_account_calls_go_to_their_routes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            let export = r#"{"export":{"state":"pending","requested_at":"2026-11-11T10:00:00Z","finished_at":null,"expires_at":null,"size_bytes":null,"options":{"account":true,"messages":true,"files":true,"servers":true},"failure":null,"can_request_at":null},"mail":true,"max_bytes":1}"#;
            match line.split(' ').take(2).collect::<Vec<_>>().as_slice() {
                ["GET", "/api/auth/sessions"] => (
                    "200 OK",
                    r#"{"sessions":[{"id":"00000000-0000-0000-0000-000000000001","client":"desktop","os":"windows","created_at":"2026-11-01T18:00:00Z","last_used_at":"2026-11-10T19:02:00Z","current":true,"new":false},{"id":"x"}]}"#
                        .to_owned(),
                ),
                ["DELETE", path] if path.starts_with("/api/auth/sessions/") => {
                    ("204 No Content", String::new())
                }
                ["POST", "/api/auth/sessions/revoke-others"] => {
                    ("204 No Content", String::new())
                }
                ["GET", "/api/me/export"] => ("200 OK", r#"{"export":null,"mail":false,"max_bytes":1}"#.to_owned()),
                ["POST", "/api/me/export"] => ("202 Accepted", export.to_owned()),
                ["GET", "/api/me/deletion"] => (
                    "200 OK",
                    r#"{"grace_days":14,"due_at":"2026-12-01T10:00:00Z"}"#.to_owned(),
                ),
                ["DELETE", "/api/me"] => ("202 Accepted", r#"{"csrf_token":"n"}"#.to_owned()),
                ["POST", "/api/me/deactivate"] => ("200 OK", r#"{"csrf_token":"d"}"#.to_owned()),
                ["POST", path] if path.ends_with("/transfer") => {
                    ("200 OK", server_row(Uuid::from_u128(1)))
                }
                _ => ("500 Internal Server Error", String::new()),
            }
        });
        let http = Http::new(&base).unwrap();
        let (server, kai) = (Uuid::from_u128(1), Uuid::from_u128(3));
        runtime.block_on(async {
            let sessions = http.sessions().await.unwrap();
            assert_eq!(sessions.len(), 1, "the unreadable row is left out");
            assert_eq!(sessions[0].os, DeviceOs::Windows);
            http.revoke_session(Uuid::from_u128(2), "pw").await.unwrap();
            http.revoke_other_sessions("pw").await.unwrap();
            assert!(http.export_status().await.unwrap().export.is_none());
            assert!(
                http.request_export(&ExportOptions {
                    files: false,
                    ..Default::default()
                })
                .await
                .unwrap()
                .building()
            );
            let terms = http.deletion_terms().await.unwrap();
            assert_eq!(terms.grace_days, 14);
            assert_eq!(
                terms.due_at.map(|at| at.to_rfc3339()).as_deref(),
                Some("2026-12-01T10:00:00+00:00")
            );
            for keep in [true, false] {
                let deleted = http
                    .delete_account(&DeleteConfirmation::Password("pw".into()), None, keep)
                    .await
                    .unwrap();
                assert_eq!(deleted, AccountClosing::Done);
            }
            assert_eq!(http.csrf_token().as_deref(), Some("n"));
            let deactivated = http
                .deactivate_account(
                    &DeleteConfirmation::Email("lena@example.test".into()),
                    Some("123456"),
                )
                .await
                .unwrap();
            assert_eq!(deactivated, AccountClosing::Done);
            assert_eq!(http.csrf_token().as_deref(), Some("d"));
            let row = http.transfer_server(server, kai).await.unwrap();
            assert_eq!(row.id, server);
        });
        let s = "00000000-0000-0000-0000-000000000001";
        let expected = [
            ("GET /api/auth/sessions".to_owned(), String::new()),
            (
                "DELETE /api/auth/sessions/00000000-0000-0000-0000-000000000002".to_owned(),
                r#"{"current_password":"pw"}"#.to_owned(),
            ),
            (
                "POST /api/auth/sessions/revoke-others".to_owned(),
                r#"{"current_password":"pw"}"#.to_owned(),
            ),
            ("GET /api/me/export".to_owned(), String::new()),
            (
                "POST /api/me/export".to_owned(),
                r#"{"account":true,"messages":true,"files":false,"servers":true}"#.to_owned(),
            ),
            ("GET /api/me/deletion".to_owned(), String::new()),
            (
                "DELETE /api/me".to_owned(),
                r#"{"password":"pw","keep_messages":true}"#.to_owned(),
            ),
            (
                "DELETE /api/me".to_owned(),
                r#"{"password":"pw","keep_messages":false}"#.to_owned(),
            ),
            (
                "POST /api/me/deactivate".to_owned(),
                r#"{"email":"lena@example.test","code":"123456"}"#.to_owned(),
            ),
            (
                format!("POST /api/servers/{s}/transfer"),
                r#"{"user_id":"00000000-0000-0000-0000-000000000003"}"#.to_owned(),
            ),
        ];
        let seen = seen.lock();
        assert_eq!(seen.len(), expected.len(), "{seen:?}");
        for ((line, body), (want_line, want_body)) in seen.iter().zip(expected) {
            assert_eq!(line, &format!("{want_line} HTTP/1.1"));
            assert_eq!(body, &want_body, "{line}");
        }
    }

    /// GEL-287: a sign-in that restores a deactivated account says so in
    /// its body, on every route that signs in with a first factor; the
    /// others leave the field out.
    #[test]
    fn a_restoring_sign_in_says_so() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|_| ("200 OK", r#"{"csrf_token":"n"}"#.to_owned()));
        let http = Http::new(&base).unwrap();
        runtime.block_on(async {
            for restore in [Restore::No, Restore::Yes] {
                http.login("lena@example.test", "pw", restore)
                    .await
                    .unwrap();
                http.verify_email("tok", "pw", restore).await.unwrap();
                http.confirm_password_reset("tok", "pw", restore)
                    .await
                    .unwrap();
            }
        });
        let seen = seen.lock();
        let bodies: Vec<serde_json::Value> = seen
            .iter()
            .filter(|(line, _)| line.starts_with("POST"))
            .map(|(_, body)| serde_json::from_str(body).unwrap())
            .collect();
        assert_eq!(bodies.len(), 6, "{seen:?}");
        for (i, body) in bodies.iter().enumerate() {
            let restoring = i >= 3;
            assert_eq!(body.get("restore").is_some(), restoring, "{body}");
            if restoring {
                assert_eq!(body["restore"], true, "{body}");
            }
            assert_eq!(body["password"], "pw", "{body}");
        }
        let start = |restore| {
            serde_json::to_value(OidcStart {
                restore,
                ..OidcStart::new(OidcPurpose::SignIn)
            })
            .unwrap()
        };
        assert_eq!(start(Restore::No), json!({"purpose": "sign_in"}));
        assert_eq!(
            start(Restore::Yes),
            json!({"purpose": "sign_in", "restore": true})
        );
    }

    /// `409 owns_servers` is an answer, not a failure: it names the servers
    /// in the way. Other refusals stay errors with their field codes.
    #[test]
    fn a_deletion_names_the_servers_in_the_way() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, _) = fake_api(|_| {
            (
                "409 Conflict",
                r#"{"error":"owns_servers","message":"Transfer or delete your servers first.","servers":[{"id":"00000000-0000-0000-0000-000000000007","name":"Wohnzimmer","member_count":5}]}"#
                    .to_owned(),
            )
        });
        let http = Http::new(&base).unwrap();
        let answer = runtime
            .block_on(http.delete_account(
                &DeleteConfirmation::Email("lena@example.test".into()),
                None,
                true,
            ))
            .unwrap();
        assert_eq!(
            answer,
            AccountClosing::OwnsServers(vec![OwnedServer {
                id: Uuid::from_u128(7),
                name: "Wohnzimmer".into(),
                member_count: Some(5),
            }])
        );
        let (base, _) = fake_api(|_| {
            (
                "422 Unprocessable Entity",
                r#"{"error":"validation_failed","message":"x","fields":{"password":"wrong"}}"#
                    .to_owned(),
            )
        });
        let http = Http::new(&base).unwrap();
        let error = runtime
            .block_on(http.delete_account(&DeleteConfirmation::Password("nope".into()), None, true))
            .unwrap_err();
        assert_eq!(error.field("password"), Some("wrong"));
        let (base, _) = fake_api(|_| {
            (
                "409 Conflict",
                r#"{"error":"export_pending","message":"x"}"#.to_owned(),
            )
        });
        let http = Http::new(&base).unwrap();
        let error = runtime
            .block_on(http.request_export(&ExportOptions::default()))
            .unwrap_err();
        assert_eq!(error.code(), "export_pending");
    }

    /// Feedback (#542): every call goes to its route with the web's body,
    /// the image as raw bytes.
    #[test]
    fn the_feedback_calls_go_to_their_routes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (base, seen) = fake_api(|line| {
            let entry = r#"{"id":"00000000-0000-0000-0000-000000000001","kind":"idea","status":"open","text":"Mehr Themes","created_at":"2026-11-12T09:00:00Z","last_activity_at":"2026-11-12T09:00:00Z","image":null,"context":{"client":"desktop","os":"linux","app_version":"0.10.0","locale":"de","page":"/settings"},"unread":false,"messages":[]}"#;
            match line.split(' ').take(2).collect::<Vec<_>>().as_slice() {
                ["GET", "/api/feedback/status"] => {
                    ("200 OK", r#"{"enabled":true,"unread":2}"#.to_owned())
                }
                ["GET", path] if path.starts_with("/api/feedback") => {
                    ("200 OK", format!(r#"{{"entries":[{entry}],"total":21}}"#))
                }
                ["POST", "/api/feedback/images"] => (
                    "201 Created",
                    r#"{"image":"00000000-0000-0000-0000-000000000005"}"#.to_owned(),
                ),
                ["POST", "/api/feedback"] => ("201 Created", entry.to_owned()),
                ["POST", path] if path.ends_with("/messages") => (
                    "201 Created",
                    r#"{"id":"00000000-0000-0000-0000-000000000006","from":"you","text":"Firefox.","created_at":"2026-11-12T10:00:00Z","new":false}"#
                        .to_owned(),
                ),
                _ => ("204 No Content", String::new()),
            }
        });
        let http = Http::new(&base).unwrap();
        let id = Uuid::from_u128(1);
        runtime.block_on(async {
            assert_eq!(
                http.feedback_status().await.unwrap(),
                FeedbackStatus {
                    enabled: true,
                    unread: 2
                }
            );
            assert_eq!(http.feedback_list(0).await.unwrap().total, 21);
            assert_eq!(http.feedback_list(20).await.unwrap().entries[0].id, id);
            let staged = http
                .upload_feedback_image("image/png", b"PNGBYTES".to_vec())
                .await
                .unwrap();
            assert_eq!(staged.image, Uuid::from_u128(5));
            let body = NewFeedback {
                kind: FeedbackKind::Idea,
                text: "Mehr Themes".into(),
                image: Some(staged.image),
                context: FeedbackContext {
                    client: FeedbackClient::Desktop,
                    os: DeviceOs::Linux,
                    app_version: "0.10.0".into(),
                    locale: "de".into(),
                    page: "/settings".into(),
                },
                diagnostics: None,
            };
            assert_eq!(http.create_feedback(&body).await.unwrap().id, id);
            let reply = http.reply_feedback(id, "Firefox.").await.unwrap();
            assert_eq!(reply.from, FeedbackAuthor::You);
            http.read_feedback(id, Uuid::from_u128(6)).await.unwrap();
        });
        assert_eq!(
            http.feedback_image_url(id),
            format!("{base}/api/feedback/{id}/image")
        );
        let i = "00000000-0000-0000-0000-000000000001";
        let expected = [
            ("GET /api/feedback/status".to_owned(), String::new()),
            ("GET /api/feedback".to_owned(), String::new()),
            ("GET /api/feedback?offset=20".to_owned(), String::new()),
            ("POST /api/feedback/images".to_owned(), "PNGBYTES".to_owned()),
            (
                "POST /api/feedback".to_owned(),
                r#"{"kind":"idea","text":"Mehr Themes","image":"00000000-0000-0000-0000-000000000005","context":{"client":"desktop","os":"linux","app_version":"0.10.0","locale":"de","page":"/settings"}}"#
                    .to_owned(),
            ),
            (
                format!("POST /api/feedback/{i}/messages"),
                r#"{"text":"Firefox."}"#.to_owned(),
            ),
            (
                format!("POST /api/feedback/{i}/read"),
                r#"{"through":"00000000-0000-0000-0000-000000000006"}"#.to_owned(),
            ),
        ];
        let seen = seen.lock();
        assert_eq!(seen.len(), expected.len(), "{seen:?}");
        for ((line, body), (want_line, want_body)) in seen.iter().zip(expected) {
            assert_eq!(line, &format!("{want_line} HTTP/1.1"));
            assert_eq!(body, &want_body, "{line}");
        }
    }
}
