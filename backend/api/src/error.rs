//! JSON error envelope shared by every `/api` route.
//!
//! ```json
//! {"error":"validation_failed","message":"…","fields":{"email":"invalid"}}
//! ```
//!
//! `error` is a stable machine code the web client switches on, `fields`
//! carries per-field codes (`required`, `invalid`, `too_short`, `too_long`,
//! `taken`) so the UI can render them inline in its own language. `message`
//! is a short English fallback, except for `update_required` (for apps that
//! predate the code) and `group_member_refused`, which are in the request's
//! language. Internal failures never leak their cause into the body; the
//! detail goes to the `error!` log line.
//!
//! A 5xx body also carries `request_id`, the id of the request that failed
//! (`request_id.rs`, also in every response's `x-request-id` header and in
//! the request's log lines), so a person can name the fault to whoever
//! reads the log. Nothing else about the failure is in the body; a 4xx has
//! no `request_id`.
//!
//! The `Forbidden` message and `NotFound` are the only per-resource signals:
//! a server the caller is not a member of answers `404`, never `403`, so the
//! API does not confirm that a foreign server id exists.

use std::borrow::Cow;
use std::collections::BTreeMap;

use axum::http::header::RETRY_AFTER;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use chrono::{DateTime, Utc};
use serde::Serialize;
use tracing::error;

use crate::i18n::Locale;

pub type FieldErrors = BTreeMap<&'static str, &'static str>;

#[derive(Debug)]
pub enum ApiError {
    /// 422 with per-field codes.
    Validation(FieldErrors),
    /// 400: body is not the JSON shape the route expects.
    BadRequest(String),
    /// 401: no or expired session cookie.
    Unauthenticated,
    /// 401: e-mail/password pair does not match.
    InvalidCredentials,
    /// 403: mutation without a matching `X-CSRF-Token`.
    Csrf,
    /// 403: sign-in over plain HTTP from another machine; the session cookie
    /// would cross the network unencrypted.
    InsecureTransport,
    /// 403: signed in, but the membership/permission does not allow it. The
    /// string is the public message (static copy, no user data).
    Forbidden(&'static str),
    /// 404: the resource does not exist — or exists but the caller is not a
    /// member, which is deliberately indistinguishable.
    NotFound,
    /// 409: e-mail already registered.
    EmailTaken,
    /// 403: right password, but the address is not confirmed yet while
    /// account mail is on. A new confirmation link is on its way.
    EmailUnverified,
    /// 410: a mailed confirmation or reset link is unknown, expired or used.
    TokenInvalid,
    /// 409: another device saved a newer theme revision.
    ThemeConflict,
    /// 410: the invite link exists but is expired or used up.
    InviteInvalid,
    /// 410: no template link works under this code, whatever the reason
    /// (GEL-142).
    TemplateInvalid,
    /// 403: the caller is banned from this server (invite rejoin included).
    /// `reason` is the ban's, for the banned account alone (GEL-118).
    Banned { reason: Option<String> },
    /// 429: a request window (auth / API / messages / uploads) is exhausted.
    RateLimited { retry_after: u64 },
    /// 429 `rate_limited` with `scope: "uploads"`: the hourly upload window
    /// is exhausted. The scope lets clients name the upload limit instead
    /// of a generic "too many requests" (GEL-227).
    UploadRateLimited { retry_after: u64 },
    /// 429: the caller's daily upload byte quota is full.
    QuotaExceeded,
    /// 502: an outside service the API relays (the GIF provider) failed.
    /// The string is logged, not returned.
    Upstream(String),
    /// 503: the GIF provider refused the instance's API key for now (its
    /// quota is shared by every user). Not the caller's own limit.
    UpstreamQuota { retry_after: u64 },
    /// 500: anything unexpected. The string is logged, not returned.
    Internal(String),
    /// 503: the database cannot be reached now (GEL-1103), so the same
    /// request may work in a moment; the apps send a message again by
    /// themselves, with its nonce. The string is logged, not returned.
    DatabaseAway(String),
    /// 403: an operator disabled the account (`users.disabled_at`). Only
    /// answered to someone who proved the password or held a mailed link,
    /// with the operator's reason, end date and contact (GEL-176). Boxed:
    /// the measure would make every `Result<_, ApiError>` larger.
    AccountDisabled(Box<crate::operator::measure::Measure>),
    /// 403: its owner deactivated the account (`users.deactivated_at`,
    /// GEL-287). Only answered to someone who proved the first factor; the
    /// same sign-in with `restore: true` restores it. `deletion`: its owner
    /// deleted it and it goes then (GEL-291), unless restored; the body's
    /// `until`.
    AccountDeactivated { deletion: Option<DateTime<Utc>> },
    /// 409: the person to reach deactivated their account: no new DM,
    /// friend request or server is handed to it.
    UserDeactivated,
    /// 409: the other person of this DM deleted their account (GEL-291):
    /// the conversation stays readable and takes nothing new.
    PeerDeleted,
    /// 409: the server's whiteboard holds as many elements as it can
    /// (GEL-284).
    WhiteboardFull,
    /// 403: registration on an invitation-only instance without a beta
    /// invitation or a server invite (`operator::admission`).
    InvitationRequired,
    /// 410: the registration's invitation code is unknown, used, revoked,
    /// expired, for another address, or a blocked server's invite.
    InvitationInvalid,
    /// 403: an operator blocked the server (`servers.blocked_at`). Members
    /// still see it in their list; only leaving and deleting it work.
    ServerBlocked,
    /// 502: a sign-in provider (discovery, keys or token endpoint) failed or
    /// answered something unusable. The string is logged, not returned.
    OidcUnavailable(String),
    /// 403: the provider did not report the address as verified, so the
    /// sign-in neither joins nor creates an account.
    OidcEmailUnverified,
    /// 409: an account with the provider's address exists but was never
    /// confirmed; its owner signs in with the password and connects there.
    /// `email` is the provider's address, for the client's confirmation form.
    OidcAccountUnverified { email: String },
    /// 409: the provider account is already connected to another account,
    /// or this account already has one from that provider.
    IdentityTaken,
    /// 409: disconnecting the last way to sign in; set a password first.
    PasswordRequired,
    /// 403: the step needs a sign-in less than `auth::REAUTH_WINDOW` old.
    ReauthRequired,
    /// 409: a web sign-in started at a host other than `APP_PUBLIC_URL`.
    OidcWrongOrigin,
    /// 409: the signed-in account changed while connecting a provider.
    SessionChanged,
    /// 409: the listed server takes requests to join, not direct joins.
    JoinRequestRequired,
    /// 409: the server declined the caller's last request to join, and the
    /// cooldown has `retry_after` seconds left.
    JoinRequestDeclined { retry_after: u64 },
    /// 409: the caller or the server has as many pending requests to join as
    /// the directory allows.
    JoinRequestsFull,
    /// 409: a request to join a server the caller is a member of.
    AlreadyMember,
    /// 409: deleting an account that still owns servers; the body lists
    /// them (`servers`) so the client can point at each one.
    OwnsServers(Vec<OwnedServer>),
    /// 409: a data export is already queued or being built.
    ExportPending,
    /// 403: a DM with someone who is neither a friend nor on a shared
    /// server (#563). They can only get a friend request by code.
    DmNotAllowed,
    /// 403: the recipient of a message request writing before accepting it.
    MessageRequestPending,
    /// 409: the sender of a message request has sent as many messages as a
    /// request allows before it is accepted.
    MessageRequestLimit,
    /// 409: closing a DM that is still a message request (GEL-282): the
    /// recipient declines it instead.
    MessageRequestOpen,
    /// 403: someone who cannot join the group (GEL-311): not a friend of
    /// the one who adds them, or a block between them and a member. The
    /// message names the first such person, in the caller's language, and
    /// never says why.
    GroupMemberRefused { name: String, locale: Locale },
    /// 409: the group would have more members than allowed
    /// (`dms::group::MAX_MEMBERS`).
    GroupFull,
    /// 409: closing a group, which can only be left.
    GroupNotClosable,
    /// 409: a friend request to someone who is a friend already.
    AlreadyFriends,
    /// 409: the person declined the caller's last friend request, and the
    /// cooldown has `retry_after` seconds left.
    FriendRequestDeclined { retry_after: u64 },
    /// 409: the caller has as many outgoing friend requests as allowed.
    FriendRequestsFull,
    /// 409: the caller changed their username as often as allowed
    /// (`auth::username`); the next change works in `retry_after` seconds.
    UsernameChangeLimit { retry_after: u64 },
    /// 403: the caller blocks the person they try to reach (#565).
    Blocked,
    /// 409: the caller blocks as many people as allowed.
    BlocksFull,
    /// 409: the account keeps as many GIFs as allowed
    /// (`gifs::favourites::MAX`).
    GifFavouritesFull,
    /// 409: the account has as many scheduled messages as allowed
    /// (`messages::scheduled::MAX`).
    ScheduledFull,
    /// 409: the account saved as many messages as allowed
    /// (`messages::bookmarks::MAX`).
    BookmarksFull,
    /// 409: the server plans as many events as allowed
    /// (`servers::events::MAX`).
    EventsFull,
    /// 409: the channel pins as many messages as allowed
    /// (`messages::pins::MAX`).
    PinsFull,
    /// 409: a moderator closed the post (GEL-272), it takes no replies.
    PostClosed,
    /// 409: the forum has as many tags as allowed (`forums::tags::MAX`).
    ForumTagsFull,
    /// 409: the server has as many bots as allowed (`servers::bots::MAX`).
    BotsFull,
    /// 409: the channel or its server has as many webhooks as allowed
    /// (`servers::webhooks`).
    WebhooksFull,
    /// 400 `bad_request` for what a service posts to a webhook
    /// (`webhooks`): the message tells its author what is wrong.
    InvalidPost(Cow<'static, str>),
    /// 413, likewise.
    TooLarge(Cow<'static, str>),
    /// 409: this browser has as many accounts signed in as allowed
    /// (`auth::accounts::MAX_ACCOUNTS`, GEL-281).
    AccountsFull,
    /// 409: setting up two-factor while it is on already (another tab or
    /// device was faster).
    TwoFactorOn,
    /// 401: a passkey this instance does not know (removed here, still on
    /// the authenticator), or an assertion that did not verify (GEL-262).
    PasskeyRejected,
    /// 409: removing the account's last way to sign in: no password, no
    /// connected provider and no other passkey would be left.
    LastSignInMethod,
    /// 409: the account has as many passkeys as allowed
    /// (`auth::passkeys::MAX_PASSKEYS`).
    PasskeyLimit,
    /// 426: a desktop app older than this server supports
    /// (`client_version`). The message is in the request's language, since
    /// apps from before the code show it as it is.
    UpdateRequired(Locale),
    /// 403: the role or member is ranked at or above the caller's highest
    /// role (GEL-317, `servers::membership::Rank`).
    RoleHierarchy,
    /// 403: the write would grant a flag the caller does not hold.
    PermissionNotHeld,
    /// 403: the write would take `manage_server` from the caller.
    OwnManageServer,
    /// 403: only the owner switches `administrator` on or off (GEL-319).
    AdministratorOwnerOnly,
    /// 422: a message names more users and roles than the server's
    /// `mention_limit` (GEL-154); the body carries `limit`.
    TooManyMentions { limit: u8 },
    /// 403: the caller's name contains a word the server blocks (GEL-154).
    NameBlocked,
    /// 403: a moderator gave the caller a timeout in this server (GEL-113)
    /// that suspends the flag; the body carries `until`.
    TimedOut { until: DateTime<Utc> },
    /// 403: the caller is a new member who waits before writing, reacting
    /// and voice (GEL-157); the body carries `until`.
    WaitingPeriod { until: DateTime<Utc> },
    /// 403: the caller has to accept the server's rules before they write,
    /// react or join voice (GEL-160).
    RulesNotAccepted,
    /// 403 `forbidden` with `reason: "channel_full"`: as many people are in
    /// the voice channel as its user limit allows (GEL-158). Clients
    /// know it by the reason and retry on a code they do not know.
    ChannelFull,
    /// 403: a moderator paused joins to the server (GEL-157).
    JoinsPaused,
    /// 403: a pause of a server the two share keeps a new DM or a message
    /// request from starting (GEL-157).
    DmsPaused,
    /// 403: a call in a DM whose other side cannot be called now
    /// (GEL-322), be it a block or a disabled account: it never says why.
    CallUnavailable,
    /// 409: the call to join in a conversation is over (GEL-322).
    CallOver,
}

/// Why a `forbidden` keeps someone out of a voice channel (GEL-158), in the
/// body of an answer (`reason`) and the gateway's `err` frame (`r`).
pub const CHANNEL_FULL: &str = "channel_full";

/// [`ApiError::RulesNotAccepted`] as an answer names it (`error`), and the
/// gateway's `err` frame beside `forbidden` (`r`).
pub const RULES_NOT_ACCEPTED: &str = "rules_not_accepted";

/// [`ApiError::CallUnavailable`] and [`ApiError::CallOver`], likewise.
pub const CALL_UNAVAILABLE: &str = "call_unavailable";
pub const CALL_OVER: &str = "call_over";

/// A server that keeps an account from being deleted (`owns_servers`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct OwnedServer {
    pub id: uuid::Uuid,
    pub name: String,
    pub member_count: i64,
}

#[derive(Debug, Serialize)]
pub struct ErrorBody {
    pub error: &'static str,
    pub message: Cow<'static, str>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: FieldErrors,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
    /// Which limit a `rate_limited` is about, where clients name it:
    /// `uploads` for the hourly upload window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub servers: Option<Vec<OwnedServer>>,
    /// The provider's address on `oidc_account_unverified`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// The server's mention limit on `too_many_mentions`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u8>,
    /// The ban's reason on `banned`, the operator's on `account_disabled`,
    /// when it has one; [`CHANNEL_FULL`] on a `forbidden` for that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// When the caller's timeout ends, on `timed_out`, or their waiting
    /// period, on `waiting_period`; when the disabling ends on
    /// `account_disabled`, when it does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<DateTime<Utc>>,
    /// `API_OPERATOR_CONTACT` on `account_disabled`, when it is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact: Option<String>,
    /// The failed request's id, on a 5xx only (set by `into_response`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

impl ApiError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Validation(_) => "validation_failed",
            Self::BadRequest(_) | Self::InvalidPost(_) => "bad_request",
            Self::Unauthenticated => "unauthenticated",
            Self::InvalidCredentials => "invalid_credentials",
            Self::Csrf => "csrf_invalid",
            Self::InsecureTransport => "insecure_transport",
            Self::Forbidden(_) | Self::ChannelFull => "forbidden",
            Self::NotFound => "not_found",
            Self::EmailTaken => "email_taken",
            Self::EmailUnverified => "email_unverified",
            Self::TokenInvalid => "token_invalid",
            Self::ThemeConflict => "theme_conflict",
            Self::InviteInvalid => "invite_invalid",
            Self::TemplateInvalid => "template_invalid",
            Self::Banned { .. } => "banned",
            Self::RateLimited { .. } | Self::UploadRateLimited { .. } => "rate_limited",
            Self::QuotaExceeded => "quota_exceeded",
            Self::Upstream(_) => "upstream_unavailable",
            Self::UpstreamQuota { .. } => "upstream_quota",
            Self::Internal(_) | Self::DatabaseAway(_) => "internal",
            Self::AccountDisabled(_) => "account_disabled",
            Self::AccountDeactivated { .. } => "account_deactivated",
            Self::UserDeactivated => "user_deactivated",
            Self::PeerDeleted => "peer_deleted",
            Self::WhiteboardFull => "whiteboard_full",
            Self::InvitationRequired => "invitation_required",
            Self::InvitationInvalid => "invitation_invalid",
            Self::ServerBlocked => "server_blocked",
            Self::OidcUnavailable(_) => "oidc_unavailable",
            Self::OidcEmailUnverified => "oidc_email_unverified",
            Self::OidcAccountUnverified { .. } => "oidc_account_unverified",
            Self::IdentityTaken => "identity_taken",
            Self::PasswordRequired => "password_required",
            Self::ReauthRequired => "reauth_required",
            Self::OidcWrongOrigin => "oidc_wrong_origin",
            Self::SessionChanged => "session_changed",
            Self::JoinRequestRequired => "join_request_required",
            Self::JoinRequestDeclined { .. } => "join_request_declined",
            Self::JoinRequestsFull => "join_requests_full",
            Self::AlreadyMember => "already_member",
            Self::OwnsServers(_) => "owns_servers",
            Self::ExportPending => "export_pending",
            Self::DmNotAllowed => "dm_not_allowed",
            Self::MessageRequestPending => "message_request_pending",
            Self::MessageRequestLimit => "message_request_limit",
            Self::MessageRequestOpen => "message_request_open",
            Self::GroupMemberRefused { .. } => "group_member_refused",
            Self::GroupFull => "group_full",
            Self::GroupNotClosable => "group_not_closable",
            Self::AlreadyFriends => "already_friends",
            Self::FriendRequestDeclined { .. } => "friend_request_declined",
            Self::FriendRequestsFull => "friend_requests_full",
            Self::UsernameChangeLimit { .. } => "username_change_limit",
            Self::Blocked => "blocked",
            Self::BlocksFull => "blocks_full",
            Self::GifFavouritesFull => "gif_favourites_full",
            Self::ScheduledFull => "scheduled_full",
            Self::PinsFull => "pins_full",
            Self::PostClosed => "post_closed",
            Self::ForumTagsFull => "forum_tags_full",
            Self::BotsFull => "bots_full",
            Self::WebhooksFull => "webhooks_full",
            Self::TooLarge(_) => "too_large",
            Self::BookmarksFull => "bookmarks_full",
            Self::EventsFull => "events_full",
            Self::AccountsFull => "accounts_full",
            Self::TwoFactorOn => "two_factor_on",
            Self::PasskeyRejected => "passkey_rejected",
            Self::LastSignInMethod => "last_sign_in_method",
            Self::PasskeyLimit => "passkey_limit",
            Self::UpdateRequired(_) => "update_required",
            Self::RoleHierarchy => "role_hierarchy",
            Self::PermissionNotHeld => "permission_not_held",
            Self::OwnManageServer => "own_manage_server",
            Self::AdministratorOwnerOnly => "administrator_owner_only",
            Self::TooManyMentions { .. } => "too_many_mentions",
            Self::NameBlocked => "name_blocked",
            Self::TimedOut { .. } => "timed_out",
            Self::WaitingPeriod { .. } => "waiting_period",
            Self::RulesNotAccepted => RULES_NOT_ACCEPTED,
            Self::CallUnavailable => CALL_UNAVAILABLE,
            Self::CallOver => CALL_OVER,
            Self::JoinsPaused => "joins_paused",
            Self::DmsPaused => "dms_paused",
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::Validation(_) => StatusCode::UNPROCESSABLE_ENTITY,
            Self::BadRequest(_) | Self::InvalidPost(_) => StatusCode::BAD_REQUEST,
            Self::Unauthenticated | Self::InvalidCredentials => StatusCode::UNAUTHORIZED,
            Self::Csrf
            | Self::InsecureTransport
            | Self::Forbidden(_)
            | Self::Banned { .. }
            | Self::EmailUnverified => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::EmailTaken | Self::ThemeConflict => StatusCode::CONFLICT,
            Self::InviteInvalid | Self::TemplateInvalid | Self::TokenInvalid => StatusCode::GONE,
            Self::RateLimited { .. } | Self::UploadRateLimited { .. } | Self::QuotaExceeded => {
                StatusCode::TOO_MANY_REQUESTS
            }
            Self::Upstream(_) => StatusCode::BAD_GATEWAY,
            Self::UpstreamQuota { .. } | Self::DatabaseAway(_) => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
            Self::AccountDisabled(_) | Self::AccountDeactivated { .. } => StatusCode::FORBIDDEN,
            Self::UserDeactivated | Self::PeerDeleted | Self::CallOver | Self::WhiteboardFull => {
                StatusCode::CONFLICT
            }
            Self::InvitationRequired => StatusCode::FORBIDDEN,
            Self::InvitationInvalid => StatusCode::GONE,
            Self::ServerBlocked => StatusCode::FORBIDDEN,
            Self::OidcUnavailable(_) => StatusCode::BAD_GATEWAY,
            Self::OidcEmailUnverified => StatusCode::FORBIDDEN,
            Self::OidcAccountUnverified { .. } => StatusCode::CONFLICT,
            Self::IdentityTaken => StatusCode::CONFLICT,
            Self::PasswordRequired => StatusCode::CONFLICT,
            Self::ReauthRequired => StatusCode::FORBIDDEN,
            Self::OidcWrongOrigin => StatusCode::CONFLICT,
            Self::SessionChanged => StatusCode::CONFLICT,
            Self::JoinRequestRequired
            | Self::JoinRequestDeclined { .. }
            | Self::JoinRequestsFull
            | Self::AlreadyMember => StatusCode::CONFLICT,
            Self::OwnsServers(_) => StatusCode::CONFLICT,
            Self::ExportPending => StatusCode::CONFLICT,
            Self::DmNotAllowed | Self::MessageRequestPending => StatusCode::FORBIDDEN,
            Self::GroupMemberRefused { .. } => StatusCode::FORBIDDEN,
            Self::MessageRequestLimit
            | Self::MessageRequestOpen
            | Self::GroupFull
            | Self::GroupNotClosable
            | Self::AlreadyFriends
            | Self::FriendRequestDeclined { .. }
            | Self::FriendRequestsFull
            | Self::UsernameChangeLimit { .. } => StatusCode::CONFLICT,
            Self::Blocked => StatusCode::FORBIDDEN,
            Self::BlocksFull
            | Self::GifFavouritesFull
            | Self::ScheduledFull
            | Self::PinsFull
            | Self::PostClosed
            | Self::ForumTagsFull
            | Self::BotsFull
            | Self::WebhooksFull
            | Self::BookmarksFull
            | Self::EventsFull => StatusCode::CONFLICT,
            Self::AccountsFull => StatusCode::CONFLICT,
            Self::TooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
            Self::TwoFactorOn => StatusCode::CONFLICT,
            Self::PasskeyRejected => StatusCode::UNAUTHORIZED,
            Self::LastSignInMethod | Self::PasskeyLimit => StatusCode::CONFLICT,
            Self::UpdateRequired(_) => StatusCode::UPGRADE_REQUIRED,
            Self::RoleHierarchy
            | Self::PermissionNotHeld
            | Self::OwnManageServer
            | Self::AdministratorOwnerOnly => StatusCode::FORBIDDEN,
            Self::TooManyMentions { .. } => StatusCode::UNPROCESSABLE_ENTITY,
            Self::NameBlocked
            | Self::TimedOut { .. }
            | Self::WaitingPeriod { .. }
            | Self::RulesNotAccepted
            | Self::CallUnavailable
            | Self::ChannelFull
            | Self::JoinsPaused
            | Self::DmsPaused => StatusCode::FORBIDDEN,
        }
    }

    pub(crate) fn message(&self) -> Cow<'static, str> {
        let text = match self {
            Self::Validation(_) => "Some fields are invalid.",
            Self::BadRequest(_) => "Request body could not be read.",
            Self::Unauthenticated => "Sign in required.",
            Self::InvalidCredentials => "E-mail or password is wrong.",
            Self::Csrf => "Missing or invalid CSRF token.",
            Self::InsecureTransport => {
                "Sign-in needs HTTPS. Open the app over https:// (or http://localhost on this machine)."
            }
            Self::Forbidden(message) => message,
            Self::NotFound => "Not found.",
            Self::EmailTaken => "This e-mail address is already registered.",
            Self::EmailUnverified => "Confirm your e-mail address first. We sent you a new link.",
            Self::TokenInvalid => "This link has expired or has already been used.",
            Self::ThemeConflict => "Themes changed on another device. Reload and try again.",
            Self::InviteInvalid => "This invite link has expired or been used up.",
            Self::TemplateInvalid => "This template link does not work.",
            Self::Banned { .. } => "You are banned from this server.",
            Self::RateLimited { .. } => "Too many requests. Try again in a moment.",
            Self::UploadRateLimited { .. } => "Upload limit reached. Try again later.",
            Self::QuotaExceeded => "Daily upload quota reached.",
            Self::Upstream(_) => "The GIF service did not answer. Try again in a moment.",
            Self::UpstreamQuota { .. } => {
                "This server has used up its GIF requests for now. Try again later."
            }
            Self::Internal(_) | Self::DatabaseAway(_) => "Something went wrong on our side.",
            Self::AccountDisabled(_) => "This account has been disabled.",
            Self::AccountDeactivated { deletion: Some(_) } => {
                "This account is scheduled for deletion."
            }
            Self::AccountDeactivated { deletion: None } | Self::UserDeactivated => {
                "This account is deactivated."
            }
            Self::PeerDeleted => "This account was deleted.",
            Self::WhiteboardFull => "This whiteboard is full.",
            Self::InvitationRequired => "Registration needs an invitation.",
            Self::InvitationInvalid => "This invitation is unknown, expired or already used.",
            Self::ServerBlocked => "This server has been blocked by the operator.",
            Self::OidcUnavailable(_) => {
                "The sign-in provider did not answer. Try again in a moment."
            }
            Self::OidcEmailUnverified => "The provider has not verified this e-mail address.",
            Self::OidcAccountUnverified { .. } => {
                "An account with this address exists but was never confirmed. Sign in with its password and connect the provider there."
            }
            Self::IdentityTaken => "This provider account is already connected to an account.",
            Self::PasswordRequired => {
                "Set a password before disconnecting the last sign-in method."
            }
            Self::ReauthRequired => "Sign in again to confirm it is you.",
            Self::OidcWrongOrigin => "Open this instance at its public address to sign in.",
            Self::SessionChanged => "You signed in to another account meanwhile. Try again.",
            Self::JoinRequestRequired => "This server takes requests to join.",
            Self::JoinRequestDeclined { .. } => {
                "Your request to join was not accepted. You can ask again later."
            }
            Self::JoinRequestsFull => "Too many open requests to join. Try again later.",
            Self::AlreadyMember => "You are already a member of this server.",
            Self::OwnsServers(_) => "Transfer or delete your servers first.",
            Self::ExportPending => "Your data export is still being built.",
            Self::DmNotAllowed => {
                "You can message friends and people you share a server with. Send a friend request instead."
            }
            Self::MessageRequestPending => "Accept the message request to reply.",
            Self::MessageRequestLimit => {
                "Wait until your message request is accepted to send more."
            }
            Self::MessageRequestOpen => "A message request cannot be closed.",
            Self::GroupMemberRefused {
                name,
                locale: Locale::De,
            } => return Cow::Owned(format!("{name} kann nicht hinzugefügt werden.")),
            Self::GroupMemberRefused {
                name,
                locale: Locale::En,
            } => return Cow::Owned(format!("{name} can't be added.")),
            Self::GroupFull => "A group has at most 10 members.",
            Self::GroupNotClosable => "A group cannot be closed, only left.",
            Self::AlreadyFriends => "You are already friends.",
            Self::FriendRequestDeclined { .. } => "You can send a new friend request later.",
            Self::FriendRequestsFull => {
                "Too many open friend requests. Wait for some answers first."
            }
            Self::UsernameChangeLimit { .. } => "You can change your username again later.",
            Self::Blocked => "You blocked this person. Unblock them to write.",
            Self::BlocksFull => "You block as many people as allowed.",
            Self::GifFavouritesFull => "You already have 100 favourite GIFs. Remove one first.",
            Self::ScheduledFull => {
                "You already have 25 scheduled messages. Send or delete one first."
            }
            Self::PinsFull => "This channel already has 50 pinned messages. Unpin one first.",
            Self::PostClosed => "This post is closed and takes no replies.",
            Self::ForumTagsFull => "This forum already has 20 tags. Delete one first.",
            Self::BotsFull => "This server already has 10 bots. Delete one first.",
            Self::WebhooksFull => {
                "A channel can have 10 webhooks and a server 50. Delete one first."
            }
            Self::InvalidPost(message) | Self::TooLarge(message) => return message.clone(),
            Self::BookmarksFull => "You can save up to 500 messages. Remove some first.",
            Self::EventsFull => "This server already plans 100 events. Cancel one first.",
            Self::AccountsFull => "As many accounts as allowed are signed in here.",
            Self::TwoFactorOn => "Two-factor sign-in is already on.",
            Self::PasskeyRejected => "This passkey belongs to no account here or was removed.",
            Self::LastSignInMethod => {
                "This is your last way to sign in. Set a password or add another passkey first."
            }
            Self::PasskeyLimit => "You already have 20 passkeys. Remove one first.",
            Self::UpdateRequired(Locale::De) => {
                "Diese Version der Gelabber-App ist zu alt für diesen Server. Bitte lade die neue Version herunter."
            }
            Self::UpdateRequired(Locale::En) => {
                "This version of the Gelabber app is too old for this server. Please download the new version."
            }
            Self::RoleHierarchy => "This role or member is ranked at or above your highest role.",
            Self::PermissionNotHeld => "You can only grant permissions you hold.",
            Self::OwnManageServer => "You cannot take manage_server away from yourself.",
            Self::AdministratorOwnerOnly => {
                "Only the server owner can switch the administrator permission."
            }
            Self::TooManyMentions { limit } => {
                return Cow::Owned(format!(
                    "This server allows at most {limit} mentions per message."
                ));
            }
            Self::NameBlocked => "Your name is not allowed on this server.",
            Self::TimedOut { .. } => "You have a timeout in this server.",
            Self::WaitingPeriod { .. } => "You can write in this server soon.",
            Self::RulesNotAccepted => "Accept the rules of this server to take part.",
            Self::CallUnavailable => "The call is not possible right now.",
            Self::CallOver => "The call is over.",
            Self::ChannelFull => "This channel is full.",
            Self::JoinsPaused => "This server is not accepting new members right now.",
            Self::DmsPaused => "New direct messages are paused right now.",
        };
        Cow::Borrowed(text)
    }

    pub fn body(&self) -> ErrorBody {
        let fields = match self {
            Self::Validation(fields) => fields.clone(),
            Self::EmailTaken => BTreeMap::from([("email", "taken")]),
            Self::InvitationRequired => BTreeMap::from([("invitation", "required")]),
            Self::InvitationInvalid => BTreeMap::from([("invitation", "invalid")]),
            _ => BTreeMap::new(),
        };
        let retry_after = match self {
            Self::RateLimited { retry_after }
            | Self::UploadRateLimited { retry_after }
            | Self::UpstreamQuota { retry_after }
            | Self::JoinRequestDeclined { retry_after }
            | Self::FriendRequestDeclined { retry_after }
            | Self::UsernameChangeLimit { retry_after } => Some(*retry_after),
            _ => None,
        };
        let scope = match self {
            Self::UploadRateLimited { .. } => Some("uploads"),
            _ => None,
        };
        let servers = match self {
            Self::OwnsServers(servers) => Some(servers.clone()),
            _ => None,
        };
        let email = match self {
            Self::OidcAccountUnverified { email } => Some(email.clone()),
            _ => None,
        };
        let limit = match self {
            Self::TooManyMentions { limit } => Some(*limit),
            _ => None,
        };
        let (reason, until, contact) = match self {
            Self::Banned { reason } => (reason.clone(), None, None),
            Self::AccountDisabled(measure) => (
                measure.reason.clone(),
                measure.until,
                measure.contact.clone(),
            ),
            Self::TimedOut { until } | Self::WaitingPeriod { until } => (None, Some(*until), None),
            Self::AccountDeactivated { deletion } => (None, *deletion, None),
            Self::ChannelFull => (Some(CHANNEL_FULL.to_owned()), None, None),
            _ => (None, None, None),
        };
        ErrorBody {
            error: self.code(),
            message: self.message(),
            fields,
            retry_after,
            scope,
            servers,
            email,
            limit,
            reason,
            until,
            contact,
            request_id: None,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        // The id is named on the line itself: a line from inside a nested
        // span does not show the `http_request` span's fields.
        let request_id = crate::request_id::current();
        let id = request_id.as_deref();
        match &self {
            Self::Internal(detail) | Self::DatabaseAway(detail) => {
                error!(error = %detail, request_id = id, "request failed")
            }
            Self::Upstream(detail) => {
                tracing::warn!(error = %detail, request_id = id, "upstream failed")
            }
            Self::BadRequest(detail) => {
                tracing::debug!(error = %detail, request_id = id, "bad request")
            }
            Self::OidcUnavailable(detail) => {
                tracing::warn!(error = %detail, request_id = id, "oidc provider failed")
            }
            _ => {}
        }
        let retry_after = match &self {
            Self::RateLimited { retry_after }
            | Self::UploadRateLimited { retry_after }
            | Self::UpstreamQuota { retry_after } => Some(*retry_after),
            _ => None,
        };
        let status = self.status();
        let mut body = self.body();
        if status.is_server_error() {
            body.request_id = request_id;
        }
        let mut response = (status, Json(body)).into_response();
        if let Some(seconds) = retry_after
            && let Ok(value) = HeaderValue::from_str(&seconds.to_string())
        {
            response.headers_mut().insert(RETRY_AFTER, value);
        }
        response
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        let detail = format!("database error: {err}");
        if database_away(&err) {
            Self::DatabaseAway(detail)
        } else {
            Self::Internal(detail)
        }
    }
}

/// Whether `err` says that the database cannot be reached: no connection in
/// time, a broken one, or a server that is stopping, starting or full.
/// Anything the database says about the query itself is a fault of ours,
/// which asking again does not mend.
fn database_away(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) => true,
        sqlx::Error::Database(db) => db.code().is_some_and(|code| {
            // connection_exception; admin_shutdown, crash_shutdown,
            // cannot_connect_now; too_many_connections.
            code.starts_with("08") || matches!(code.as_ref(), "57P01" | "57P02" | "57P03" | "53300")
        }),
        _ => false,
    }
}

impl From<tokio::task::JoinError> for ApiError {
    fn from(err: tokio::task::JoinError) -> Self {
        Self::Internal(format!("blocking task failed: {err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_body_carries_field_codes() {
        let err = ApiError::Validation(BTreeMap::from([("email", "invalid")]));
        let json = serde_json::to_value(err.body()).unwrap();
        assert_eq!(json["error"], "validation_failed");
        assert_eq!(json["fields"]["email"], "invalid");
        assert_eq!(err.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn internal_body_hides_detail() {
        let err = ApiError::Internal("connection reset by peer".into());
        let json = serde_json::to_value(err.body()).unwrap();
        assert_eq!(json["error"], "internal");
        assert!(json.get("fields").is_none());
        assert!(!json.to_string().contains("connection reset"));
    }

    #[test]
    fn too_many_mentions_names_the_limit() {
        let err = ApiError::TooManyMentions { limit: 20 };
        let json = serde_json::to_value(err.body()).unwrap();
        assert_eq!(json["error"], "too_many_mentions");
        assert_eq!(json["limit"], 20);
        assert_eq!(
            json["message"],
            "This server allows at most 20 mentions per message."
        );
        assert_eq!(err.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(ApiError::NotFound.body().limit.is_none());
    }

    #[test]
    fn timed_out_names_the_end() {
        let until = "2026-12-16T18:30:00Z".parse::<DateTime<Utc>>().unwrap();
        let err = ApiError::TimedOut { until };
        let json = serde_json::to_value(err.body()).unwrap();
        assert_eq!(json["error"], "timed_out");
        assert_eq!(json["message"], "You have a timeout in this server.");
        assert_eq!(json["until"], "2026-12-16T18:30:00Z");
        assert_eq!(err.status(), StatusCode::FORBIDDEN);
        assert!(ApiError::NotFound.body().until.is_none());
    }

    #[test]
    fn waiting_period_names_the_end() {
        let until = "2026-12-16T18:30:00Z".parse::<DateTime<Utc>>().unwrap();
        let err = ApiError::WaitingPeriod { until };
        let json = serde_json::to_value(err.body()).unwrap();
        assert_eq!(json["error"], "waiting_period");
        assert_eq!(json["message"], "You can write in this server soon.");
        assert_eq!(json["until"], "2026-12-16T18:30:00Z");
        assert_eq!(err.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn rate_limited_body_carries_retry_after() {
        let err = ApiError::RateLimited { retry_after: 12 };
        let json = serde_json::to_value(err.body()).unwrap();
        assert_eq!(json["error"], "rate_limited");
        assert_eq!(json["retry_after"], 12);
        assert_eq!(err.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(json.get("scope").is_none());
    }

    #[test]
    fn upload_rate_limited_is_rate_limited_for_uploads() {
        let err = ApiError::UploadRateLimited { retry_after: 1800 };
        let json = serde_json::to_value(err.body()).unwrap();
        assert_eq!(json["error"], "rate_limited");
        assert_eq!(json["scope"], "uploads");
        assert_eq!(json["retry_after"], 1800);
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[RETRY_AFTER], "1800");
    }

    #[test]
    fn oidc_unavailable_is_502() {
        // The other sign-in errors' statuses are checked over HTTP
        // (tests/oidc.rs); no flow test makes the provider unreachable.
        let err = ApiError::OidcUnavailable("discovery: timeout".into());
        let json = serde_json::to_value(err.body()).unwrap();
        assert_eq!(json["error"], "oidc_unavailable");
        assert_eq!(err.status(), StatusCode::BAD_GATEWAY);
    }

    #[test]
    fn a_disabled_account_hears_the_reason_end_and_contact() {
        use crate::config::OperatorContact;
        use crate::operator::measure::Measure;

        let until = chrono::DateTime::parse_from_rfc3339("2027-01-31T23:00:00Z")
            .unwrap()
            .into();
        let contact = OperatorContact::Mail("abuse@example.org".into());
        let err = ApiError::AccountDisabled(Box::new(Measure::new(
            Some("Spam".into()),
            Some(until),
            Some(&contact),
        )));
        assert_eq!(err.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            serde_json::to_value(err.body()).unwrap(),
            serde_json::json!({
                "error": "account_disabled",
                "message": "This account has been disabled.",
                "reason": "Spam",
                "until": "2027-01-31T23:00:00Z",
                "contact": "mailto:abuse@example.org",
            })
        );
        // A disabling from before v0.20, on an instance without a contact.
        let err = ApiError::AccountDisabled(Box::new(Measure::new(None, None, None)));
        assert_eq!(
            serde_json::to_value(err.body()).unwrap(),
            serde_json::json!({
                "error": "account_disabled",
                "message": "This account has been disabled.",
            })
        );
    }

    /// Errors that are about no field of the form: a client would mark the
    /// field a `fields` entry named.
    #[test]
    fn errors_about_no_field_carry_no_fields() {
        for err in [
            ApiError::AccountDisabled(Box::new(crate::operator::measure::Measure::new(
                Some("Spam".into()),
                None,
                None,
            ))),
            ApiError::ExportPending,
            ApiError::ServerBlocked,
            ApiError::OidcUnavailable("discovery: timeout".into()),
            ApiError::OidcEmailUnverified,
            ApiError::OidcAccountUnverified {
                email: "ada@example.com".into(),
            },
            ApiError::IdentityTaken,
            ApiError::PasswordRequired,
            ApiError::ReauthRequired,
            ApiError::OidcWrongOrigin,
            ApiError::SessionChanged,
            ApiError::PasskeyRejected,
            ApiError::LastSignInMethod,
            ApiError::PasskeyLimit,
            ApiError::GifFavouritesFull,
            ApiError::ScheduledFull,
            ApiError::PinsFull,
            ApiError::PostClosed,
            ApiError::ForumTagsFull,
            ApiError::BotsFull,
            ApiError::WebhooksFull,
            ApiError::BookmarksFull,
            ApiError::EventsFull,
        ] {
            let json = serde_json::to_value(err.body()).unwrap();
            assert!(json.get("fields").is_none(), "{json}");
        }
    }

    #[test]
    fn oidc_unavailable_body_hides_detail() {
        let err = ApiError::OidcUnavailable("token endpoint said invalid_grant".into());
        let json = serde_json::to_value(err.body()).unwrap();
        assert!(!json.to_string().contains("invalid_grant"));
    }

    #[test]
    fn owns_servers_body_carries_the_servers() {
        let id = uuid::Uuid::new_v4();
        let err = ApiError::OwnsServers(vec![OwnedServer {
            id,
            name: "Wohnzimmer".into(),
            member_count: 5,
        }]);
        let json = serde_json::to_value(err.body()).unwrap();
        assert_eq!(json["error"], "owns_servers");
        assert_eq!(json["message"], "Transfer or delete your servers first.");
        assert_eq!(
            json["servers"],
            serde_json::json!([{ "id": id, "name": "Wohnzimmer", "member_count": 5 }])
        );
        assert!(json.get("fields").is_none());
        assert_eq!(err.status(), StatusCode::CONFLICT);
        let other = serde_json::to_value(ApiError::NotFound.body()).unwrap();
        assert!(other.get("servers").is_none());
    }

    #[test]
    fn join_errors_are_409_and_the_decline_carries_retry_after() {
        for (err, code) in [
            (ApiError::JoinRequestRequired, "join_request_required"),
            (
                ApiError::JoinRequestDeclined { retry_after: 3600 },
                "join_request_declined",
            ),
            (ApiError::JoinRequestsFull, "join_requests_full"),
            (ApiError::AlreadyMember, "already_member"),
        ] {
            let json = serde_json::to_value(err.body()).unwrap();
            assert_eq!(json["error"], code);
            assert!(json.get("fields").is_none());
            assert_eq!(err.status(), StatusCode::CONFLICT, "{code}");
        }
        let json = serde_json::to_value(ApiError::JoinRequestDeclined { retry_after: 3600 }.body())
            .unwrap();
        assert_eq!(json["retry_after"], 3600);
        let json = serde_json::to_value(ApiError::AlreadyMember.body()).unwrap();
        assert!(json.get("retry_after").is_none());
        // Not a rate limit: no Retry-After header.
        let response = ApiError::JoinRequestDeclined { retry_after: 60 }.into_response();
        assert!(response.headers().get(RETRY_AFTER).is_none());
    }

    /// A 5xx names its request, so the person who reads it can report it
    /// (GEL-216); nothing else about the fault reaches the body.
    #[tokio::test]
    async fn a_server_fault_names_its_request_and_nothing_else() {
        let id = "0123456789abcdef".to_owned();
        let (internal, not_found, invalid) = crate::request_id::CURRENT
            .scope(id, async {
                let body = |err: ApiError| async move {
                    let bytes = axum::body::to_bytes(err.into_response().into_body(), 1 << 16)
                        .await
                        .unwrap();
                    serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()
                };
                (
                    body(ApiError::Internal("connection reset by peer".into())).await,
                    body(ApiError::NotFound).await,
                    body(ApiError::Validation(BTreeMap::from([("email", "invalid")]))).await,
                )
            })
            .await;
        assert_eq!(internal["request_id"], "0123456789abcdef");
        assert!(
            !internal.to_string().contains("connection reset"),
            "{internal}"
        );
        assert!(not_found.get("request_id").is_none(), "{not_found}");
        assert!(invalid.get("request_id").is_none(), "{invalid}");
        // Outside a request (a worker) a fault answers without an id.
        let response = ApiError::Internal("boom".into()).into_response();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 16)
            .await
            .unwrap();
        let outside: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(outside["error"], "internal");
        assert!(outside.get("request_id").is_none(), "{outside}");
    }
}
