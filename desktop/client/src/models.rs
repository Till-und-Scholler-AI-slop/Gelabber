//! The JSON shapes of the REST API and the `/ws` gateway, field for field as
//! the backend serialises them (backend/api/src). Keys the server omits when
//! empty are `Option` or `#[serde(default)]` here, so both directions match.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use gelabber_i18n::servers::starter_name;

use crate::Voice;
use crate::forums::{ForumTag, ForumTagChanges, HitPlace, PostCard};
use crate::whiteboard::BoardElement;

pub type Timestamp = DateTime<Utc>;

/// The elements of a list that decode; the others are logged and left
/// out, so one shape a newer server added costs that element only.
fn lenient_items<T: DeserializeOwned>(items: Vec<serde_json::Value>) -> Vec<T> {
    items
        .into_iter()
        .filter_map(|item| match serde_json::from_value(item) {
            Ok(value) => Some(value),
            Err(error) => {
                tracing::warn!(%error, "left out a list element this client cannot read");
                None
            }
        })
        .collect()
}

/// Live events pass through Redis cjson, which turns `[]` into `{}`
/// (web/src/messages/types.ts): accept an object or null as an empty list.
fn lenient_vec<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Ok(match Option::<serde_json::Value>::deserialize(de)? {
        Some(serde_json::Value::Array(items)) => lenient_items(items),
        _ => Vec::new(),
    })
}

/// A list the server always sends, read element by element.
pub(crate) fn lenient_list<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Vec::<serde_json::Value>::deserialize(de).map(lenient_items)
}

fn lenient_opt_list<'de, D, T>(de: D) -> Result<Option<Vec<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Option::<Vec<serde_json::Value>>::deserialize(de).map(|v| v.map(lenient_items))
}

/// [`lenient_list`] of what has a [`ChannelKind`], without those of a kind
/// this client does not know.
fn known_kinds<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + HasKind,
{
    let mut items: Vec<T> = lenient_list(de)?;
    items.retain(|item| item.channel_kind() != ChannelKind::Unknown);
    Ok(items)
}

trait HasKind {
    fn channel_kind(&self) -> ChannelKind;
}

/// A value this client does not know reads as absent.
fn lenient_opt<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    Ok(Option::<serde_json::Value>::deserialize(de)?.and_then(|v| serde_json::from_value(v).ok()))
}

/// A key that is there: `Some`, its value read leniently (a value this
/// client does not know reads as `null`). A missing key stays `None`
/// through `#[serde(default)]`.
fn present<'de, D, T>(de: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    lenient_opt(de).map(Some)
}

/// A value this client cannot read is the type's default.
fn lenient_default<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    Ok(serde_json::from_value(serde_json::Value::deserialize(de)?).unwrap_or_default())
}

/// A palette colour (GEL-82); `none`, null and a colour this client does
/// not know read as absent.
fn palette_opt<'de, D: Deserializer<'de>>(de: D) -> Result<Option<RoleColor>, D::Error> {
    let name = Option::<serde_json::Value>::deserialize(de)?;
    Ok(name
        .as_ref()
        .and_then(serde_json::Value::as_str)
        .and_then(|name| RoleColor::PALETTE.into_iter().find(|c| c.name() == name)))
}

/// A list that may be absent and, when empty in a live event, is `{}` (see
/// [`lenient_vec`]).
fn lenient_indexes<'de, D: Deserializer<'de>>(de: D) -> Result<Option<Vec<usize>>, D::Error> {
    Ok(match Option::<serde_json::Value>::deserialize(de)? {
        Some(serde_json::Value::Array(items)) => Some(lenient_items(items)),
        Some(serde_json::Value::Object(_)) => Some(Vec::new()),
        _ => None,
    })
}

/// A whole answer that is a list (`GET /api/servers`, `/dms`, …), read
/// element by element.
#[derive(Clone, Debug, PartialEq)]
pub struct Lenient<T>(pub Vec<T>);

impl<'de, T: DeserializeOwned> Deserialize<'de> for Lenient<T> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        lenient_list(de).map(Lenient)
    }
}

// ---------------------------------------------------------------- auth / me

/// The signed-in account (`auth/user.rs`), profile card flattened in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    /// Unique on the instance, shown as `@lena` (GEL-269).
    pub username: String,
    /// The person picked their username; `false`: the server made it up, see
    /// [`User::username_to_pick`].
    pub username_chosen: bool,
    pub avatar_url: Option<String>,
    pub created_at: Timestamp,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub status_text: Option<String>,
    /// The emoji in front of the status text (GEL-111).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_emoji: Option<String>,
    /// When the status ends (GEL-111); `None` never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_until: Option<Timestamp>,
    pub accent_color: Option<String>,
    pub banner_color: Option<String>,
    pub banner_url: Option<String>,
    pub avatar_decoration: Option<String>,
    #[serde(flatten)]
    pub style: PersonStyle,
    #[serde(flatten)]
    pub card: CardStyle,
    /// The account's language, `de` or `en`.
    pub locale: String,
    /// The clock it reads times on, `auto`, `h12` or `h23` (GEL-260). A
    /// v0.31 server has none (remove in v0.33).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_format: Option<String>,
}

impl User {
    /// The status line as others see it at `now` ([`status_line`]): none
    /// once its end passed, before the server's sweep says so.
    pub fn status_at(&self, now: Timestamp) -> Option<String> {
        if self.status_until.is_some_and(|end| end <= now) {
            return None;
        }
        status_line(self.status_emoji.as_deref(), self.status_text.as_deref())
    }

    /// The generated username of an account whose owner has not picked one
    /// yet (GEL-269).
    pub fn username_to_pick(&self) -> Option<&str> {
        (!self.username_chosen).then_some(self.username.as_str())
    }
}

/// An address as Sicherheit shows it until "Anzeigen" (GEL-273):
/// `lena@example.test` becomes `l•••@example.test`. The same rule as the
/// backend and the web: the first character of the local part, three
/// bullets, and the domain from the last `@` on. Without a local part only
/// the bullets.
pub fn mask_email(address: &str) -> String {
    const HIDDEN: &str = "\u{2022}\u{2022}\u{2022}";
    match address.rfind('@') {
        Some(at) if at > 0 => {
            let first = address.chars().next().unwrap_or_default();
            format!("{first}{HIDDEN}{}", &address[at..])
        }
        _ => HIDDEN.to_owned(),
    }
}

/// `POST /api/auth/email` (GEL-273): what changing the address came to.
#[derive(Clone, Debug, PartialEq)]
pub enum EmailChange {
    /// `202`: the instance sends account mail; a link went to the new
    /// address, and the address changes once it is opened.
    ConfirmationSent,
    /// `200`: without account mail the address changed at once.
    Changed(Box<User>),
}

/// `GET /api/users/{id}`: a user card without the e-mail address.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublicProfile {
    pub id: Uuid,
    pub name: String,
    /// As [`User::username`].
    pub username: String,
    pub avatar_url: Option<String>,
    pub created_at: Timestamp,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub status_text: Option<String>,
    /// As [`User::status_emoji`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_emoji: Option<String>,
    pub accent_color: Option<String>,
    pub banner_color: Option<String>,
    pub banner_url: Option<String>,
    pub avatar_decoration: Option<String>,
    #[serde(flatten)]
    pub style: PersonStyle,
    #[serde(flatten)]
    pub card: CardStyle,
    /// The account is deactivated (GEL-287).
    pub deactivated: bool,
    /// A bot of a server the viewer is in (GEL-292).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bot: bool,
    /// An instance operator who shows it (GEL-106).
    pub operator: bool,
    /// The viewer may start a direct message with them (GEL-320).
    pub can_message: bool,
    /// The viewer may send them a friend request from the profile
    /// (GEL-320).
    pub can_friend: bool,
    /// Since when the viewer and they are friends (GEL-102).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friends_since: Option<Timestamp>,
    /// The servers and friends both have (GEL-102).
    pub mutual_servers: SharedList<MutualServer>,
    pub mutual_friends: SharedList<FriendPerson>,
    /// What they show in the server the profile was asked for (GEL-94):
    /// only there, and only while both are members.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_profile: Option<ServerProfile>,
}

/// A member's own values in one server (GEL-94); a field that is `None`
/// shows the account's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerProfile {
    pub nickname: Option<String>,
    /// `/api/server-avatars/{server}/{user}/{file}`.
    pub avatar_url: Option<String>,
    /// `/api/server-banners/{server}/{user}/{file}`.
    pub banner_url: Option<String>,
    pub bio: Option<String>,
    pub pronouns: Option<String>,
}

/// `PATCH /api/servers/{id}/members/me` (GEL-94): absent = unchanged,
/// `""` = the account's value again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerProfilePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pronouns: Option<String>,
}

/// The two pictures of a server profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ServerPicture {
    Avatar,
    Banner,
}

impl ServerPicture {
    /// The API's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Avatar => "avatar",
            Self::Banner => "banner",
        }
    }
}

/// The first entries by name, and how many come after them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedList<T> {
    pub items: Vec<T>,
    pub more: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MutualServer {
    pub id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionResponse {
    pub user: Option<User>,
    pub csrf_token: String,
    /// The account is an instance operator, who may open "Betrieb".
    pub operator: bool,
}

/// `POST /api/auth/register`: `201` signs in, `202` with
/// `verification_sent` means a confirmation mail went out instead.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegisterResponse {
    pub user: Option<User>,
    pub csrf_token: String,
    #[serde(default)]
    pub verification_sent: bool,
    /// As [`SessionResponse::operator`]; a signed-in answer only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub operator: bool,
}

/// Logout answers only the rotated token.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CsrfResponse {
    pub csrf_token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailStatus {
    pub enabled: bool,
}

/// `PUT /api/me/locale`: the one that changes, `{"locale":"en"}` or
/// `{"time_format":"h12"}`. The answer has both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocaleBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// Not in a v0.31 server's answer (remove in v0.33).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_format: Option<String>,
}

/// `PATCH /api/me`: absent = unchanged, `""` = clear (not for `name`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfilePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username_chosen: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pronouns: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    /// With `status_text` and `status_until`: the server replaces all
    /// three when the body has one of them (GEL-111), so they go together.
    /// `""` clears it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_emoji: Option<String>,
    /// `Some(None)`: the status does not end.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub status_until: Option<Option<Timestamp>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub banner_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub banner_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_decoration: Option<String>,
    /// As [`CardStyle`] names them (GEL-335).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_effect: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_frame: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card_tinted: Option<bool>,
    /// [`NameFont::name`] (GEL-82).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_font: Option<String>,
    /// [`RoleColor::name`] of a palette colour (GEL-82).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name_color: Option<String>,
}

/// A sign-in provider the instance offers (`GET /api/auth/providers`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthProvider {
    /// Its route segment, e.g. `google`.
    pub id: String,
    /// Shown on buttons and in Sicherheit, e.g. `Google`.
    pub name: String,
}

/// `GET /api/auth/providers`: empty while the operator has it off.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthProviders {
    #[serde(deserialize_with = "lenient_list")]
    pub providers: Vec<AuthProvider>,
    /// Whether the instance takes passkeys ("Mit Passkey anmelden").
    pub passkeys: bool,
}

/// `GET /api/auth/methods`: how the signed-in account can sign in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignInMethods {
    /// Whether the account has a password.
    pub password: bool,
    #[serde(deserialize_with = "lenient_list")]
    pub providers: Vec<SignInProvider>,
    pub two_factor: TwoFactor,
    pub passkeys: Passkeys,
}

impl SignInMethods {
    /// Whether the account's changes ask for a code too.
    pub fn two_factor_on(&self) -> bool {
        self.two_factor.since.is_some()
    }
}

/// The account's authenticator app ([`SignInMethods::two_factor`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TwoFactor {
    /// Whether this server can set one up (the operator gave it a key).
    pub available: bool,
    /// Since when it is on; `None` while it is off.
    pub since: Option<Timestamp>,
    pub recovery_codes_left: u32,
}

/// The account's passkeys ([`SignInMethods::passkeys`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Passkeys {
    /// Whether this server takes passkeys (it has a public address).
    pub available: bool,
    /// Oldest first.
    #[serde(deserialize_with = "lenient_list")]
    pub registered: Vec<Passkey>,
}

/// One passkey or security key of the account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Passkey {
    pub id: String,
    pub name: String,
    pub created_at: Timestamp,
    pub last_used_at: Option<Timestamp>,
}

/// `POST /api/auth/totp/setup`: the secret for the authenticator app, once
/// as text and once as the `otpauth://` address its QR code holds.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct TotpSetup {
    pub secret: String,
    pub uri: String,
}

impl std::fmt::Debug for TotpSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TotpSetup(<redacted>)")
    }
}

/// New recovery codes; the server shows them this once.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct RecoveryCodes {
    pub recovery_codes: Vec<String>,
}

impl std::fmt::Debug for RecoveryCodes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryCodes(<redacted>)")
    }
}

/// One provider row of [`SignInMethods`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SignInProvider {
    pub id: String,
    pub name: String,
    /// `false`: the operator turned it off; it can still be disconnected.
    pub configured: bool,
    pub connected: Option<ProviderConnection>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderConnection {
    /// The provider's address at the last sign-in.
    pub email: String,
    pub since: Timestamp,
}

/// What a provider flow is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OidcPurpose {
    SignIn,
    /// Connect the provider to the signed-in account.
    Link,
}

/// Whether a sign-in restores a deactivated account (GEL-287): without it
/// such an account answers `account_deactivated` and stays as it is. Sent
/// as `"restore": true`, left out otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Restore {
    #[default]
    No,
    Yes,
}

impl Restore {
    fn is_no(&self) -> bool {
        *self == Self::No
    }
}

impl Serialize for Restore {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(*self == Self::Yes)
    }
}

/// `POST /api/auth/oidc/{provider}/start`, apart from the app's loopback
/// fields ([`OidcDesktop`]), which the flow adds itself.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct OidcStart {
    pub purpose: OidcPurpose,
    /// Where to continue after signing in; the API drops unsafe targets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redirect: Option<String>,
    /// `link` only, required when the account has a password.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_password: Option<String>,
    /// A beta invitation's code, which admits a new account.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invitation: Option<String>,
    /// A sign-in that restores the deactivated account it finds.
    #[serde(skip_serializing_if = "Restore::is_no")]
    pub restore: Restore,
}

impl OidcStart {
    pub fn new(purpose: OidcPurpose) -> Self {
        Self {
            purpose,
            redirect: None,
            current_password: None,
            invitation: None,
            restore: Restore::No,
        }
    }
}

impl std::fmt::Debug for OidcStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OidcStart")
            .field("purpose", &self.purpose)
            .field("redirect", &self.redirect)
            .field(
                "current_password",
                &self.current_password.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "invitation",
                &self.invitation.as_ref().map(|_| "<redacted>"),
            )
            .field("restore", &self.restore)
            .finish()
    }
}

/// The start body's `desktop`: where the system browser hands the result
/// back (`http://127.0.0.1:{port}/callback`), the app's own `state` and
/// the PKCE challenge that binds the result to this app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcDesktop {
    pub port: u16,
    pub state: String,
    pub challenge: String,
}

/// `POST /api/auth/oidc/{provider}/start`: the provider's sign-in page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcStartResponse {
    pub url: String,
}

/// `POST /api/auth/oidc/pending`, and the exchange's `needs_name`: a first
/// sign-in waiting for its display name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OidcPending {
    pub provider: AuthProvider,
    pub email: String,
    /// The provider's name for the person, a suggestion.
    pub name: Option<String>,
}

/// How far a sign-in got.
#[derive(Clone, PartialEq)]
pub enum SignIn {
    /// Signed in: the session as `GET /api/auth/session` answers it.
    Session(serde_json::Value),
    /// The account has two-factor sign-in: [`crate::Http::sign_in_code`]
    /// takes this ticket with a code, and only then is there a session.
    CodeRequired(String),
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Session(_) => "Session(<redacted>)",
            Self::CodeRequired(_) => "CodeRequired(<redacted>)",
        })
    }
}

/// `POST /api/auth/oidc/desktop/exchange`, by its `result`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum OidcExchange {
    /// Signed in; the session cookie is in the jar.
    SignedIn(Box<SessionResponse>),
    /// As [`SignIn::CodeRequired`].
    MfaRequired { ticket: String },
    /// A new account: `complete` with the same code and verifier.
    NeedsName(OidcPending),
    /// The provider is now connected to the signed-in account.
    Linked(SignInMethods),
}

/// Who may create an account (`GET /api/auth/registration`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistrationMode {
    /// Anyone; invitation codes are ignored.
    Open,
    /// Only with a beta invitation or the invite of a server that is not
    /// blocked.
    Invitation,
}

/// `GET /api/auth/registration`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrationStatus {
    pub mode: RegistrationMode,
    /// `API_MIN_AGE` (GEL-251): a new account confirms it is at least this
    /// old; `None` asks nobody.
    pub min_age: Option<u8>,
}

/// What a new account agrees to besides its fields (GEL-251), in
/// `POST /api/auth/register` and `/api/auth/oidc/complete`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Consent {
    /// The form showed the published terms or privacy policy.
    pub accept_terms: bool,
    /// The box "Ich bin mindestens {age} Jahre alt" was ticked.
    pub age_confirmed: bool,
}

/// `POST /api/auth/register`. The codes admit a new account on an
/// invitation-only instance (`AdmissionCodes` in web/src/auth/session.ts).
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct RegisterBody {
    pub email: String,
    pub password: String,
    pub name: String,
    pub username: String,
    /// `de` or `en`: the language the app shows becomes the account's.
    pub locale: String,
    /// A beta invitation's code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invitation: Option<String>,
    /// The code of the server invite being followed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_invite: Option<String>,
    #[serde(flatten)]
    pub consent: Consent,
}

impl RegisterBody {
    /// Without codes, in the language the app shows.
    pub fn new(email: &str, password: &str, name: &str, username: &str) -> Self {
        Self {
            email: email.to_owned(),
            password: password.to_owned(),
            name: name.to_owned(),
            username: username.to_owned(),
            locale: gelabber_i18n::get().as_str().to_owned(),
            invitation: None,
            server_invite: None,
            consent: Consent::default(),
        }
    }
}

impl std::fmt::Debug for RegisterBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegisterBody")
            .field("email", &self.email)
            .field("password", &"<redacted>")
            .field("name", &self.name)
            .field("username", &self.username)
            .field("locale", &self.locale)
            .field(
                "invitation",
                &self.invitation.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "server_invite",
                &self.server_invite.as_ref().map(|_| "<redacted>"),
            )
            .field("consent", &self.consent)
            .finish()
    }
}

// ------------------------------------------------------------------- themes

/// `GET/PUT /api/me/themes/v2`, the only camelCase shape of the API. The
/// server refuses unknown keys, so nothing may be added here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeDocument {
    pub version: u8,
    pub revision: i64,
    pub active: String,
    /// Absent in version 1, which [`Http::themes`](crate::Http::themes)
    /// reads from an older server.
    #[serde(default)]
    pub system: SystemPair,
    /// Whether a server's accent colour replaces the theme's while the
    /// account is in it (GEL-232). `None` from version 1, which has no place
    /// for it (remove in v0.33); read it through
    /// [`ThemeDocument::server_accents`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub use_server_accents: Option<bool>,
    pub custom_themes: Vec<Theme>,
}

/// The theme "System" shows while the device is light and while it is dark.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SystemPair {
    pub light: String,
    pub dark: String,
}

impl Default for SystemPair {
    fn default() -> Self {
        Self {
            light: "light".into(),
            dark: "dark".into(),
        }
    }
}

impl Default for ThemeDocument {
    fn default() -> Self {
        Self {
            version: 2,
            revision: 0,
            active: "dark".into(),
            system: SystemPair::default(),
            use_server_accents: Some(true),
            custom_themes: Vec::new(),
        }
    }
}

impl ThemeDocument {
    /// Whether servers' accent colours are drawn: until switched off.
    pub fn server_accents(&self) -> bool {
        self.use_server_accents.unwrap_or(true)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    /// 2 with sidebar colours, which version 1 does not know.
    pub version: u8,
    /// `custom-<uuid>`.
    pub id: String,
    pub name: String,
    /// `light` or `dark`.
    pub mode: String,
    /// `clear`, `soft` or `terminal`.
    pub style: String,
    pub colors: ThemeColors,
    /// With `version: 2` only, and then at least one (GEL-229).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradients: Option<ThemeGradients>,
}

/// The second colours of the areas that run from theirs into another.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ThemeGradients {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<ThemeGradient>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<ThemeGradient>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<ThemeGradient>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeGradient {
    pub to: String,
    /// 0, 45, 90, 135 or 180 degrees, as CSS counts them.
    pub angle: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeColors {
    pub background: String,
    pub panel: String,
    pub surface: String,
    pub rail: String,
    pub text: String,
    pub muted: String,
    pub accent: String,
    pub border: String,
    /// Text on the sidebars in place of `text` and `muted`: both or neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_muted: Option<String>,
}

// ------------------------------------------------------------------ servers

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Every other flag and every channel, limited ones included
    /// (GEL-319). Only the owner switches it, on custom roles only.
    Administrator,
    /// See channels at all; without it a member sees none, single-member
    /// access included (GEL-103).
    ViewChannels,
    ManageServer,
    ManageChannels,
    /// Delete others' messages, remove their previews and pin.
    ManageMessages,
    /// Pin and unpin messages, without `manage_messages` too (GEL-116).
    PinMessages,
    MentionEveryone,
    SendMessages,
    SendFiles,
    JoinVoice,
    GoLive,
    /// Kick and ban.
    ModerateMembers,
    /// Create invite links (GEL-327).
    CreateInvites,
    /// React to messages, without `send_messages` too (GEL-329).
    AddReactions,
    /// Link previews for the member's own messages (GEL-329).
    EmbedLinks,
    /// Read the messages from before one joined (GEL-329).
    ReadHistory,
    /// Send the microphone in a voice channel; without it one listens
    /// (GEL-84).
    Speak,
    /// Send the camera in a voice channel (GEL-84).
    Camera,
    /// The microphone opens by voice activity; without it push-to-talk
    /// only (GEL-84).
    VoiceActivity,
    /// A permission this client does not know yet.
    #[serde(other)]
    Unknown,
}

impl Permission {
    /// The canonical order the server serialises (`servers/permissions.rs`).
    pub const ALL: [Permission; 19] = [
        Self::Administrator,
        Self::ViewChannels,
        Self::ManageServer,
        Self::ModerateMembers,
        Self::CreateInvites,
        Self::ManageChannels,
        Self::ManageMessages,
        Self::PinMessages,
        Self::MentionEveryone,
        Self::SendMessages,
        Self::SendFiles,
        Self::AddReactions,
        Self::EmbedLinks,
        Self::ReadHistory,
        Self::JoinVoice,
        Self::Speak,
        Self::Camera,
        Self::VoiceActivity,
        Self::GoLive,
    ];
}

/// What a server lets the signed-in user do in its voice channels
/// (GEL-84, web `voicePolicy`). The call holds to it, the controls show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceRights {
    /// The microphone may be captured and sent: `speak`, and the call's
    /// channel lets this account talk ([`ServerDetail::talks_in`], GEL-92).
    pub speak: bool,
    /// `speak` is held, but not in the call's channel: it lets only some
    /// roles speak and this account holds none of them (GEL-92), or is the
    /// AFK channel (GEL-198). The microphone's hint says so instead of
    /// naming the server's flag.
    pub speak_limited: bool,
    /// The camera may be sent (`camera`).
    pub camera: bool,
    /// The microphone may open by voice activity (`voice_activity`).
    pub voice_activity: bool,
}

impl VoiceRights {
    /// Nothing held back: outside a call, and for a server not loaded yet,
    /// whose media server refuses what it does not allow.
    pub const ALL: Self = Self {
        speak: true,
        speak_limited: false,
        camera: true,
        voice_activity: true,
    };

    /// Whether push-to-talk holds for someone who chose it or not: the
    /// choice, or push-to-talk where voice activity is not allowed. The
    /// choice itself stays for the servers that allow it.
    pub fn push_to_talk(self, chosen: bool) -> bool {
        chosen || !self.voice_activity
    }
}

impl Default for VoiceRights {
    fn default() -> Self {
        Self::ALL
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    /// Also a role this client does not know: no owner rights.
    #[serde(other)]
    Member,
}

/// `ServerView`: one entry of `GET /api/servers`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Server {
    pub id: Uuid,
    pub name: String,
    pub owner_id: Uuid,
    pub icon_url: Option<String>,
    /// The banner behind the name above the channels, 3:1 (GEL-130).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner_url: Option<String>,
    /// One line about the server, which the directory shows too, empty for
    /// none.
    pub description: String,
    pub created_at: Timestamp,
    pub role: Role,
    /// The caller's effective permissions.
    pub permissions: Vec<Permission>,
    /// What every non-owner holds.
    pub member_permissions: Vec<Permission>,
    /// The level for members without their own setting for this server
    /// (GEL-203).
    pub default_notify_level: NotificationLevel,
    /// The voice channel idle members are moved to, where nobody speaks
    /// (GEL-198), also for who cannot see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub afk_channel_id: Option<Uuid>,
    /// After how many seconds without input or speech ([`AFK_TIMES`]).
    pub afk_timeout_s: u32,
    /// The text channel where a line says who joined (GEL-138), also for
    /// who cannot see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_channel_id: Option<Uuid>,
    /// An operator blocked the server: it stays in the list, everything
    /// else answers `403 server_blocked`.
    pub blocked: bool,
    /// The end of the caller's own timeout here (GEL-113), sent while it
    /// lasts; read it through [`timeout_end`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_until: Option<Timestamp>,
    /// The block's reason, end and contact while `blocked` (GEL-176).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<Measure>,
    /// The end of the caller's waiting period as a new member here
    /// (GEL-157); read it through [`Server::hold`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting_until: Option<Timestamp>,
    /// The pause of every way in (GEL-157), sent only to those who hold
    /// `manage_server` or `moderate_members` while it runs; read it
    /// through [`JoinsPause::running`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joins_pause: Option<JoinsPause>,
    /// The caller has the "Choose roles" step of their join still open
    /// (GEL-163).
    pub role_choice: bool,
    /// New members need approval (GEL-153): most invite links lead to a
    /// request.
    pub join_approval: bool,
    /// The question and the required message of a request to join, also
    /// from the directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join_request_prompt: Option<String>,
    pub join_message_required: bool,
    /// The caller has to accept [`ServerDetail::rules`] before they write,
    /// react or join voice (GEL-160); read it through [`Server::hold`].
    pub needs_rules: bool,
    /// The folder the account keeps the server in on its rail (GEL-192),
    /// `None` in none; the list comes in the rail's order.
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub rail_folder: Option<RailFolder>,
    /// Since when the statistics count (GEL-288). `None` from a v0.31
    /// server, which has none (remove in v0.33).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats_since: Option<Timestamp>,
    /// An 18+ server (GEL-264). `None` from a v0.31 server, which keeps no
    /// content warnings (remove in v0.33).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adult: Option<bool>,
    /// The caller still has to confirm the server's notice; read it through
    /// [`crate::State::content_notice`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adult_notice: bool,
    /// The accent colour the server suggests (GEL-232), `#rrggbb`,
    /// `Some(None)` for none. `None` from a v0.31 server, which takes none
    /// (remove in v0.33).
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub accent: Option<Option<String>>,
    /// The server has a whiteboard (GEL-284). Never from a v0.31 server
    /// (remove in v0.33).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whiteboard: bool,
}

/// A folder of servers on the account's rail (GEL-192).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RailFolder {
    pub id: Uuid,
    /// `None`: called after its servers.
    pub name: Option<String>,
    /// A [`RoleColor`]'s name, or one a newer server knows, which goes back
    /// to it as it came.
    pub color: Option<String>,
}

impl RailFolder {
    /// The colour it is drawn in; none for one this client does not know.
    pub fn role_color(&self) -> Option<RoleColor> {
        let name = self.color.as_deref()?;
        RoleColor::PALETTE.into_iter().find(|c| c.name() == name)
    }
}

/// The times after which a server may move idle members, in seconds
/// (GEL-198).
pub const AFK_TIMES: [u32; 4] = [300, 900, 1800, 3600];

/// The end of a timeout (GEL-113) while it lasts at `now`: until then the
/// member does not write, react or join voice in that server. `None`
/// without one and from its end on; the server compares with its own
/// clock, so clients rerender at that moment without asking.
pub fn timeout_end(until: Option<Timestamp>, now: Timestamp) -> Option<Timestamp> {
    until.filter(|end| *end > now)
}

/// An operator's measure against a server or an account (GEL-176): why,
/// until when, and whom to contact to object. Each part may be missing:
/// measures from before v0.20 have no reason, `until: None` never ends,
/// and an instance without `API_OPERATOR_CONTACT` names no contact.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Measure {
    pub reason: Option<String>,
    pub until: Option<Timestamp>,
    /// `mailto:<address>` or an `https://` URL, as the operator set it.
    pub contact: Option<String>,
}

/// Why the caller may not write, react or join voice in a server for now:
/// until the end of a timeout (GEL-113), until they accept the rules
/// (GEL-160), or until the end of their waiting period as a new member
/// (GEL-157).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Timeout(Timestamp),
    Rules,
    Waiting(Timestamp),
}

/// A pause of every way into a server (GEL-157): invites, the directory
/// and join requests, and with `dms` new direct messages between members
/// who are not friends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinsPause {
    /// `None`: until a moderator resumes them.
    pub until: Option<Timestamp>,
    #[serde(default)]
    pub dms: bool,
}

impl JoinsPause {
    /// `pause` while it runs at `now`: a timed one ends at `until` by the
    /// clock, without a word from the server.
    pub fn running(pause: Option<Self>, now: Timestamp) -> Option<Self> {
        pause.filter(|p| p.until.is_none_or(|end| end > now))
    }
}

/// The body of `PUT /api/servers/{id}/joins-pause` (GEL-157).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PauseJoins {
    /// One of [`PauseJoins::HOURS`]; `None` until resumed.
    pub hours: Option<u8>,
    pub dms: bool,
}

impl PauseJoins {
    /// The lengths the server takes, in the order the dialog offers them;
    /// `None`: until resumed.
    pub const HOURS: [Option<u8>; 4] = [Some(1), Some(6), Some(24), None];
}

impl Server {
    /// What holds the caller back here at `now`; a timeout wins over the
    /// rules, and they over the waiting period.
    pub fn hold(&self, now: Timestamp) -> Option<Hold> {
        timeout_end(self.timeout_until, now)
            .map(Hold::Timeout)
            .or_else(|| self.needs_rules.then_some(Hold::Rules))
            .or_else(|| timeout_end(self.waiting_until, now).map(Hold::Waiting))
    }

    pub fn can(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }

    /// Whether the caller answers the requests to join: the owner and
    /// `moderate_members`.
    pub fn answers_join_requests(&self) -> bool {
        self.role == Role::Owner || self.can(Permission::ModerateMembers)
    }

    /// Whether the caller sees and answers the flags of messages here
    /// (GEL-136): the owner, `moderate_members` or `manage_messages`.
    pub fn moderates_flags(&self) -> bool {
        self.role == Role::Owner
            || [
                Permission::Administrator,
                Permission::ModerateMembers,
                Permission::ManageMessages,
            ]
            .iter()
            .any(|p| self.can(*p))
    }

    /// Whether the caller may create invite links here (GEL-327).
    pub fn may_invite(&self) -> bool {
        self.can(Permission::CreateInvites)
    }

    /// Whether the caller may add a reaction here (GEL-329); taking one's
    /// own away needs no flag.
    pub fn may_react(&self) -> bool {
        self.can(Permission::AddReactions)
    }

    /// Who pins and unpins messages (GEL-116); deleting them includes it.
    pub fn may_pin(&self) -> bool {
        self.can(Permission::PinMessages) || self.can(Permission::ManageMessages)
    }

    /// Whether the caller sees channels at all (GEL-103): the owner and
    /// administrators always, everyone else through `view_channels`.
    pub fn views_channels(&self) -> bool {
        self.role == Role::Owner
            || self.can(Permission::Administrator)
            || self.can(Permission::ViewChannels)
    }

    /// Whether the server moves its idle members there (GEL-198).
    pub fn is_afk_channel(&self, channel: Uuid) -> bool {
        self.afk_channel_id == Some(channel)
    }

    /// What the caller may do in the call's voice channel (GEL-84), where
    /// `channel` says whether they talk there ([`ServerDetail::talks_in`],
    /// GEL-92).
    pub fn voice_rights(&self, channel: &Talk) -> VoiceRights {
        let speak = self.can(Permission::Speak);
        VoiceRights {
            speak: speak && channel.talks(),
            speak_limited: speak && !channel.talks(),
            camera: self.can(Permission::Camera),
            voice_activity: self.can(Permission::VoiceActivity),
        }
    }
}

/// Whether the signed-in user talks in a server channel (GEL-92): writes
/// in a text channel, speaks in a voice channel. The server's flags
/// (`send_messages`, `speak`) apply on top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Talk {
    /// They talk there.
    Yes,
    /// Only holders of these roles talk there, by name in the server's role
    /// order (`ServerDetail::roles`); none left: only the owner and
    /// administrators.
    Only(Vec<String>),
    /// Nobody does, the owner included: the server's AFK channel
    /// (GEL-198).
    Nobody,
}

impl Talk {
    pub fn talks(&self) -> bool {
        *self == Self::Yes
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerDetail {
    #[serde(flatten)]
    pub server: Server,
    #[serde(deserialize_with = "lenient_list")]
    pub categories: Vec<Category>,
    /// A channel of a kind this client does not know is left out.
    #[serde(deserialize_with = "known_kinds")]
    pub channels: Vec<Channel>,
    #[serde(deserialize_with = "lenient_list")]
    pub members: Vec<Member>,
    /// Custom roles, by position.
    /// "Alle Mitglieder" is `member_permissions`, the owner is fixed.
    #[serde(deserialize_with = "lenient_list")]
    pub roles: Vec<ServerRole>,
    /// The server's own emoji (GEL-349), by name.
    #[serde(deserialize_with = "lenient_list")]
    pub emoji: Vec<ServerEmoji>,
    /// The text on top of the overview (GEL-156).
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub welcome: Option<Welcome>,
    /// How strangers join while they find the server in the directory
    /// (GEL-168), `None` while they do not.
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub directory_join_mode: Option<JoinMode>,
    /// The rules (GEL-160).
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub rules: Option<Rules>,
    /// The marked channels whose warning the caller still has to confirm
    /// (GEL-264).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channel_notices: Vec<Uuid>,
    /// Whether the server has forums (GEL-272); a v0.31 one creates none
    /// (remove in v0.33).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub forums: bool,
    /// Whether the server has webhooks (GEL-337); a v0.31 one has none
    /// (remove in v0.33).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub webhooks: bool,
}

/// The rules of a server (GEL-160), in the formatting of messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    pub text: String,
    /// New members accept them before they take part.
    pub required: bool,
    /// What a member accepts; asking everyone again raises it.
    pub version: i32,
}

/// The answer to a [`ServerPatch`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct UpdatedServer {
    #[serde(flatten)]
    pub server: Server,
    /// As [`ServerDetail::welcome`].
    #[serde(default, deserialize_with = "lenient_opt")]
    pub welcome: Option<Welcome>,
    /// As [`ServerDetail::rules`].
    #[serde(default, deserialize_with = "lenient_opt")]
    pub rules: Option<Rules>,
}

/// What a server's owner wrote for its overview (GEL-156), in the
/// formatting of messages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    pub text: String,
    /// When the text last changed: who collapsed it sees the new one.
    pub updated_at: Timestamp,
}

/// A bot as the server settings list it (GEL-292); its roles are its member
/// row's.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Bot {
    pub user_id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// `None` once the account of whoever created it is deleted.
    pub created_by: Option<BotCreator>,
    pub created_at: Timestamp,
    /// To a few minutes; `None` before its token's first use.
    pub last_used_at: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BotCreator {
    pub id: Uuid,
    pub name: String,
}

/// A bot's token, which only the answer that makes it carries.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct BotToken {
    pub token: String,
}

impl std::fmt::Debug for BotToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BotToken(…)") // i18n-ok
    }
}

/// A webhook as the settings list it (GEL-337).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Webhook {
    /// Also the author id of its messages.
    pub id: Uuid,
    pub channel_id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// Its `@everyone`, `@here` and roles mention people.
    pub allow_mentions: bool,
    /// The last characters of its address.
    pub token_end: String,
    /// `None` once the account of whoever created it is deleted.
    pub created_by: Option<BotCreator>,
    pub created_at: Timestamp,
}

/// A webhook just made, or given a new address: the one answer with it.
#[derive(Clone, PartialEq, Deserialize)]
pub struct NewWebhook {
    #[serde(flatten)]
    pub webhook: Webhook,
    token: String,
}

impl NewWebhook {
    /// Where another service posts to, on the server at `base`.
    pub fn address(&self, base: &url::Url) -> String {
        let base = base.as_str().trim_end_matches('/');
        format!("{base}/api/webhooks/{}/{}", self.webhook.id, self.token)
    }
}

impl std::fmt::Debug for NewWebhook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NewWebhook({}, …)", self.webhook.id) // i18n-ok
    }
}

/// What a webhook's settings change; `None` stays.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WebhookPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_mentions: Option<bool>,
}

/// A server's own emoji (GEL-349).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerEmoji {
    pub id: Uuid,
    pub name: String,
    /// Where its picture is, as a server icon's: loaded with the session.
    pub url: String,
    /// Absent once the uploader left the server.
    pub uploader_id: Option<Uuid>,
    pub created_at: Timestamp,
}

impl ServerEmoji {
    /// What stands for it in a message's text and as a reaction. The id
    /// says which; the name is the one it had then, for readers who do not
    /// have it.
    pub fn token(&self) -> String {
        format!("<:{}:{}>", self.name, self.id)
    }

    /// `:name:`, what it is called wherever text names it.
    pub fn code(&self) -> String {
        format!(":{}:", self.name)
    }
}

/// The id and the name in the token of a server's emoji ([`ServerEmoji::token`]);
/// `None` for any other emoji.
pub fn parse_emoji_token(emoji: &str) -> Option<(Uuid, &str)> {
    let (name, id) = emoji
        .strip_prefix("<:")?
        .strip_suffix('>')?
        .split_once(':')?;
    let named = (2..=32).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    // `parse_str` takes other spellings of an id too.
    let id = Uuid::parse_str(id).ok().filter(|_| id.len() == 36)?;
    named.then_some((id, name))
}

/// Whether two reactions are one: the same emoji, or the same one of a
/// server under two names.
pub fn same_reaction(a: &str, b: &str) -> bool {
    a == b
        || matches!(
            (parse_emoji_token(a), parse_emoji_token(b)),
            (Some((a, _)), Some((b, _))) if a == b
        )
}

impl ServerDetail {
    /// Whether the server keeps content warnings (GEL-264); a v0.31 one
    /// would drop what the dialogs send (remove in v0.33).
    pub fn knows_warnings(&self) -> bool {
        self.server.adult.is_some()
    }

    pub fn role(&self, id: Uuid) -> Option<&ServerRole> {
        self.roles.iter().find(|r| r.id == id)
    }

    /// How many people the server has: its members without its bots.
    pub fn people(&self) -> usize {
        self.members.iter().filter(|m| !m.is_bot()).count()
    }

    /// Whether `me`, the signed-in user, talks in `channel` (GEL-92, the
    /// server's rule): the owner and holders of `administrator` always,
    /// everyone in a channel not `send_limited`, else holders of one of
    /// its `send_role_ids`; nobody in the AFK channel (GEL-198). A channel
    /// this detail does not list holds nobody back; a post has its forum's
    /// setting, so ask for that ([`crate::State::listed_channel`]).
    pub fn talks_in(&self, channel: Uuid, me: Uuid) -> Talk {
        if self.server.is_afk_channel(channel) {
            return Talk::Nobody;
        }
        let Some(channel) = self
            .channels
            .iter()
            .find(|c| c.id == channel && c.send_limited)
        else {
            return Talk::Yes;
        };
        let held = self
            .members
            .iter()
            .find(|m| m.user_id == me)
            .map_or(&[][..], |m| &m.role_ids[..]);
        if self.server.role == Role::Owner
            || self.server.can(Permission::Administrator)
            || channel.send_role_ids.iter().any(|id| held.contains(id))
        {
            return Talk::Yes;
        }
        let mut roles: Vec<&ServerRole> = self
            .roles
            .iter()
            .filter(|r| channel.send_role_ids.contains(&r.id))
            .collect();
        roles.sort_by(|a, b| a.position.cmp(&b.position).then(a.id.cmp(&b.id)));
        Talk::Only(roles.into_iter().map(|r| r.name.clone()).collect())
    }
}

/// A role's colour, as the API stores it: one of the twelve palette
/// colours, or none (GEL-323). A colour this client does not know reads as
/// amber.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", from = "String")]
pub enum RoleColor {
    #[default]
    Amber,
    Blue,
    Green,
    Pink,
    Violet,
    Coral,
    Red,
    Yellow,
    Lime,
    Teal,
    Indigo,
    Fuchsia,
    /// "Keine Farbe": no dot, and the name keeps its own colour.
    #[serde(rename = "none")]
    NoColor,
}

impl From<String> for RoleColor {
    fn from(name: String) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.name() == name)
            .unwrap_or_default()
    }
}

impl RoleColor {
    /// The API's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Amber => "amber",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Pink => "pink",
            Self::Violet => "violet",
            Self::Coral => "coral",
            Self::Red => "red",
            Self::Yellow => "yellow",
            Self::Lime => "lime",
            Self::Teal => "teal",
            Self::Indigo => "indigo",
            Self::Fuchsia => "fuchsia",
            Self::NoColor => "none",
        }
    }

    /// The colour as `0xRRGGBB`, the same in every theme; `None` for
    /// [`RoleColor::NoColor`].
    pub const fn hex(self) -> Option<u32> {
        Some(match self {
            Self::Amber => 0xe0a04a,
            Self::Blue => 0x6fb3d9,
            Self::Green => 0x85d69b,
            Self::Pink => 0xd98fb8,
            Self::Violet => 0xb29ae6,
            Self::Coral => 0xe08f6f,
            Self::Red => 0xef8a8a,
            Self::Yellow => 0xd9c95a,
            Self::Lime => 0xa8d65e,
            Self::Teal => 0x5ccdb8,
            Self::Indigo => 0x8f9cf2,
            Self::Fuchsia => 0xd77fe0,
            Self::NoColor => return None,
        })
    }

    /// The twelve colours, in the order "Neue Rolle" hands them out.
    pub const PALETTE: [RoleColor; 12] = [
        Self::Amber,
        Self::Blue,
        Self::Green,
        Self::Pink,
        Self::Violet,
        Self::Coral,
        Self::Red,
        Self::Yellow,
        Self::Lime,
        Self::Teal,
        Self::Indigo,
        Self::Fuchsia,
    ];

    /// The swatches in order: the palette, then "Keine Farbe".
    pub const ALL: [RoleColor; 13] = [
        Self::Amber,
        Self::Blue,
        Self::Green,
        Self::Pink,
        Self::Violet,
        Self::Coral,
        Self::Red,
        Self::Yellow,
        Self::Lime,
        Self::Teal,
        Self::Indigo,
        Self::Fuchsia,
        Self::NoColor,
    ];
}

/// How a person's name is set (GEL-82), from the Inter files the app
/// carries: Inter Italic at the place's own weight, weight 800, or weight
/// 300. Without one the place's own face and weight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NameFont {
    Italic,
    Bold,
    Light,
}

impl NameFont {
    pub const ALL: [NameFont; 3] = [Self::Italic, Self::Bold, Self::Light];

    /// The API's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Italic => "italic",
            Self::Bold => "bold",
            Self::Light => "light",
        }
    }
}

/// The tag of a listed server that a member chose to wear after their name
/// (GEL-98). The server sends it only while the tag may show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerTag {
    pub server_id: Uuid,
    /// 2 to 4 letters or digits.
    pub text: String,
    /// One standard emoji before the text.
    #[serde(default)]
    pub emoji: Option<String>,
}

/// What a person chose to show with their name: font and colour (GEL-82)
/// and a server's tag (GEL-98), on every payload that carries their name
/// where it is drawn styled. A value this client does not know reads as
/// none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonStyle {
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub name_font: Option<NameFont>,
    /// Outside servers, and on a server where no role colours the name.
    #[serde(
        default,
        deserialize_with = "palette_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub name_color: Option<RoleColor>,
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub tag: Option<ServerTag>,
}

/// What someone's avatar frame is drawn from (GEL-335).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_decoration: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,
}

impl FrameStyle {
    /// Takes over what `profile` says now.
    pub fn follow(&mut self, profile: &ProfileUpdate) {
        self.avatar_decoration
            .clone_from(&profile.avatar_decoration);
        self.accent_color.clone_from(&profile.accent_color);
    }
}

/// How someone's profile card is drawn (GEL-335). The names are kept as the
/// server sent them: one this client does not know shows as none, and stays
/// when the rest of the profile is saved.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardStyle {
    /// `shimmer`, `stars` or `confetti`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_effect: Option<String>,
    /// `line`, `double` or `gradient`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_frame: Option<String>,
    /// The accent colour is mixed into the card's colours.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub card_tinted: bool,
}

/// A custom role (`servers/roles.rs`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerRole {
    pub id: Uuid,
    pub server_id: Uuid,
    pub name: String,
    pub color: RoleColor,
    /// The second colour of a gradient from [`Self::color`] (GEL-82);
    /// never `color` itself, and none while `color` is none.
    #[serde(
        default,
        deserialize_with = "palette_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub color2: Option<RoleColor>,
    /// One standard emoji after its holders' names (GEL-82).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub permissions: Vec<Permission>,
    pub position: i32,
    /// "In der Mitgliederliste getrennt anzeigen" (GEL-321): online holders
    /// are listed under the role.
    #[serde(default)]
    pub hoist: bool,
    /// "Jeder darf diese Rolle erwähnen" (GEL-107): `<@&id>` reaches its
    /// holders whoever writes it, not only who holds `mention_everyone`.
    #[serde(default)]
    pub mentionable: bool,
    /// Every member may give it to themselves and hand it back (GEL-163);
    /// such a role has no permissions.
    #[serde(default)]
    pub self_assignable: bool,
    /// One line about the role, shown where members pick it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: Uuid,
    pub server_id: Uuid,
    /// As stored; [`Category::name`] is what a reader sees.
    #[serde(rename = "name")]
    pub stored_name: String,
    /// Which category of a new server this is, until it is renamed (GEL-115).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_key: Option<String>,
    pub created_at: Timestamp,
    /// Who sees it, as a channel's `limited` and `role_ids` (GEL-95). New
    /// channels in it start with its lists; channels already in it keep
    /// theirs.
    #[serde(default)]
    pub limited: bool,
    #[serde(default)]
    pub role_ids: Vec<Uuid>,
    /// Who writes in its text channels and speaks in its voice channels,
    /// as a channel's `send_limited` and `send_role_ids`.
    #[serde(default)]
    pub send_limited: bool,
    #[serde(default)]
    pub send_role_ids: Vec<Uuid>,
}

impl Category {
    /// Its name in the interface's language while it is one a new server
    /// starts with, else the stored one.
    pub fn name(&self) -> &str {
        starter_name(&self.stored_name, self.starter_key.as_deref())
    }
}

/// A server's structure on its own (GEL-142, backend servers/layout.rs):
/// what a starter layout or a template link gives a new server.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Layout {
    #[serde(default, deserialize_with = "lenient_list")]
    pub roles: Vec<LayoutRole>,
    pub categories: Vec<LayoutCategory>,
    #[serde(deserialize_with = "known_kinds")]
    pub channels: Vec<LayoutChannel>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LayoutRole {
    pub name: String,
    pub color: RoleColor,
    #[serde(default)]
    pub icon: Option<String>,
    /// Without the ones this client does not know.
    #[serde(default, deserialize_with = "lenient_list")]
    pub permissions: Vec<Permission>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LayoutCategory {
    /// As stored; [`LayoutCategory::name`] is what a reader sees.
    #[serde(rename = "name")]
    pub stored_name: String,
    #[serde(default)]
    pub starter_key: Option<String>,
    /// The places of the roles that see it; `None`: every member does.
    #[serde(default)]
    pub seen_by: Option<Vec<usize>>,
}

impl LayoutCategory {
    pub fn name(&self) -> &str {
        starter_name(&self.stored_name, self.starter_key.as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LayoutChannel {
    /// As stored; [`LayoutChannel::name`] is what a reader sees.
    #[serde(rename = "name")]
    pub stored_name: String,
    #[serde(default)]
    pub starter_key: Option<String>,
    pub kind: ChannelKind,
    /// Its category's place in [`Layout::categories`].
    #[serde(default)]
    pub category: Option<usize>,
    /// As a category's.
    #[serde(default)]
    pub seen_by: Option<Vec<usize>>,
}

impl LayoutChannel {
    pub fn name(&self) -> &str {
        starter_name(&self.stored_name, self.starter_key.as_deref())
    }
}

impl Layout {
    /// The channels under their categories, in the order of the sidebar:
    /// those without a category come first.
    pub fn groups(&self) -> Vec<(Option<&LayoutCategory>, Vec<&LayoutChannel>)> {
        let inside = |place: Option<usize>| -> Vec<&LayoutChannel> {
            self.channels
                .iter()
                .filter(|c| c.category == place)
                .collect()
        };
        let loose = inside(None);
        let mut groups = Vec::new();
        if !loose.is_empty() {
            groups.push((None, loose));
        }
        for (place, category) in self.categories.iter().enumerate() {
            groups.push((Some(category), inside(Some(place))));
        }
        groups
    }

    /// The names of what not every member sees, in the order of the
    /// sidebar: a template link shows them to whoever has it.
    pub fn limited_names(&self) -> Vec<&str> {
        let mut names = Vec::new();
        for (category, channels) in self.groups() {
            names.extend(
                category
                    .filter(|c| c.seen_by.is_some())
                    .map(LayoutCategory::name),
            );
            names.extend(
                channels
                    .into_iter()
                    .filter(|c| c.seen_by.is_some())
                    .map(LayoutChannel::name),
            );
        }
        names
    }
}

/// A layout "Server erstellen" offers, named in the account's language.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StarterLayout {
    /// What a new server's `template` says to use it.
    pub id: String,
    pub name: String,
    pub layout: Layout,
}

/// What a template link shows.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TemplatePreview {
    pub updated_at: Timestamp,
    pub layout: Layout,
}

/// A server's template link.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ServerTemplate {
    pub code: String,
    pub updated_at: Timestamp,
}

/// `GET /api/servers/{id}/stats`, for `manage_server` (GEL-288). A count of
/// `None` stands for 1 or 2, which the server does not tell apart.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ServerStats {
    pub since: Timestamp,
    /// Up to twelve, oldest first; the last one still runs.
    pub weeks: Vec<StatsWeek>,
    /// Whether the join requests say anything about this server.
    pub takes_requests: bool,
    /// Of the last four weeks, busiest first.
    pub text_channels: Vec<BusyChannel>,
    pub voice_channels: Vec<BusyChannel>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StatsWeek {
    /// Its Monday in UTC.
    pub week: chrono::NaiveDate,
    pub joins: Option<u64>,
    pub leaves: Option<u64>,
    pub requests: Option<u64>,
    pub active_members: Option<u64>,
}

/// One of the busiest channels, with its messages or voice minutes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BusyChannel {
    pub channel_id: Uuid,
    pub count: Option<u64>,
}

/// `GET /api/servers/{id}/template`, for the owner.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct OwnTemplate {
    pub template: Option<ServerTemplate>,
    /// The server as it is now, which creating or syncing the link saves.
    pub layout: Layout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Text,
    Voice,
    Dm,
    /// A conversation of up to ten friends without a server (GEL-311).
    Group,
    /// A channel that holds posts instead of messages (GEL-272).
    Forum,
    /// A forum that shows its posts as a gallery of their files (GEL-276).
    Media,
    /// A post of a forum: a conversation that no channel list has.
    Post,
    /// One a newer server names; whatever is of it is left out.
    #[serde(other)]
    Unknown,
}

impl ChannelKind {
    /// Whether such a channel holds posts instead of messages.
    pub fn holds_posts(self) -> bool {
        matches!(self, Self::Forum | Self::Media)
    }
}

/// Why a `forbidden` keeps someone out of a voice channel (GEL-158): `reason`
/// in an API error, `r` in the gateway's `err` frame.
pub const CHANNEL_FULL: &str = "channel_full";
/// Likewise, when the rules are not accepted yet (GEL-160); an API error's
/// code outside voice.
pub const RULES_NOT_ACCEPTED: &str = "rules_not_accepted";

/// The microphone bitrate people in a voice channel send with (GEL-158).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioQuality {
    High,
    Music,
    /// Also a quality this client does not know.
    #[default]
    #[serde(other)]
    Standard,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub id: Uuid,
    /// `None` only for DM channels.
    pub server_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    /// As stored; [`Channel::name`] is what a reader sees.
    #[serde(rename = "name")]
    pub stored_name: String,
    /// Which channel of a new server this is, until it is renamed (GEL-115).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter_key: Option<String>,
    pub kind: ChannelKind,
    pub created_at: Timestamp,
    /// Seen only by the owner, administrators, holders of one of
    /// `role_ids` and the members of `member_ids`. A limited channel with
    /// neither is the owner's and the administrators' alone ("Nur
    /// Inhaber").
    pub limited: bool,
    /// The roles a limited channel is for; empty when it is not limited.
    pub role_ids: Vec<Uuid>,
    /// The single members a limited channel is opened to besides its roles
    /// (GEL-99), by user id; empty when it is not limited.
    #[serde(default)]
    pub member_ids: Vec<Uuid>,
    /// Only the owner, administrators and holders of one of
    /// `send_role_ids` write in it (a text channel) or speak in it (a voice
    /// channel; GEL-92), whoever else sees it. It stays limited when its
    /// last role is deleted.
    #[serde(default)]
    pub send_limited: bool,
    /// The roles of a `send_limited` channel; empty when it is not.
    #[serde(default)]
    pub send_role_ids: Vec<Uuid>,
    /// How many people may be in a voice channel at once (GEL-158); `None`
    /// for no limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_limit: Option<u8>,
    /// Standard in a text channel.
    #[serde(default)]
    pub audio_quality: AudioQuality,
    /// What it is for, written like a message (GEL-186).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// What a notice warns of before the channel (GEL-264); none also for a
    /// warning this client does not know.
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub content_warning: Option<ContentWarning>,
    /// A forum's tags (GEL-272), the oldest first.
    #[serde(
        default,
        deserialize_with = "lenient_vec",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub tags: Vec<ForumTag>,
    /// A new post of this forum needs a tag.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_tag: bool,
}

impl HasKind for Channel {
    fn channel_kind(&self) -> ChannelKind {
        self.kind
    }
}

impl HasKind for LayoutChannel {
    fn channel_kind(&self) -> ChannelKind {
        self.kind
    }
}

impl HasKind for InboxMention {
    fn channel_kind(&self) -> ChannelKind {
        self.channel_kind
    }
}

/// What a channel warns of (GEL-264).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContentWarning {
    Spoiler,
    /// 18+.
    Adult,
}

impl ContentWarning {
    /// Its name on the wire.
    pub fn code(self) -> &'static str {
        match self {
            Self::Spoiler => "spoiler",
            Self::Adult => "adult",
        }
    }
}

/// A notice the user still has to confirm before what stands behind it
/// (GEL-264).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentNotice {
    /// An 18+ server's.
    Server,
    Channel(Uuid, ContentWarning),
}

impl ContentNotice {
    pub fn warning(self) -> ContentWarning {
        match self {
            Self::Server => ContentWarning::Adult,
            Self::Channel(_, warning) => warning,
        }
    }
}

impl Channel {
    /// Its name in the interface's language while it is one a new server
    /// starts with, else the stored one.
    pub fn name(&self) -> &str {
        starter_name(&self.stored_name, self.starter_key.as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Member {
    pub user_id: Uuid,
    pub name: String,
    /// As [`User::username`].
    pub username: String,
    pub avatar_url: Option<String>,
    pub joined_at: Timestamp,
    pub status_text: Option<String>,
    /// As [`User::status_emoji`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_emoji: Option<String>,
    pub accent_color: Option<String>,
    pub avatar_decoration: Option<String>,
    #[serde(flatten)]
    pub style: PersonStyle,
    pub role: Role,
    /// The member's custom roles, by position.
    pub role_ids: Vec<Uuid>,
    /// The end of the member's timeout (GEL-113, [`timeout_end`]): sent for
    /// every member to those who hold `moderate_members`, else only on
    /// one's own row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_until: Option<Timestamp>,
    /// The account is deactivated (GEL-287).
    pub deactivated: bool,
    /// The member's nickname in this server (GEL-91), which everyone there
    /// sees in place of [`Self::name`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    /// The member's picture in this server (GEL-94), shown there in place
    /// of [`Self::avatar_url`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_avatar_url: Option<String>,
    /// A bot of this server (GEL-292). `None` from a v0.31 server, which
    /// has none (remove in v0.33).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<bool>,
}

impl Member {
    pub fn is_bot(&self) -> bool {
        self.bot == Some(true)
    }

    /// The name everyone in the server sees: the nickname there, else the
    /// account's. The viewer's own nickname for them comes on top
    /// ([`crate::State::shown_member`]).
    pub fn server_name(&self) -> &str {
        self.nickname.as_deref().unwrap_or(&self.name)
    }

    /// The picture everyone in the server sees: the one there, else the
    /// account's.
    pub fn server_avatar(&self) -> Option<&str> {
        self.server_avatar_url
            .as_deref()
            .or(self.avatar_url.as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ban {
    pub user_id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// `None` once the account that issued the ban was deleted; the ban
    /// stays (v0.10).
    pub banned_by: Option<Uuid>,
    pub banned_at: Timestamp,
    /// The name of whoever banned; `None` once that account was deleted
    /// (GEL-118).
    #[serde(default)]
    pub banned_by_name: Option<String>,
    /// Why, as given with the ban (GEL-118).
    #[serde(default)]
    pub reason: Option<String>,
}

/// How far back a ban deletes the member's messages in the server
/// (`delete_messages_seconds`, GEL-118); direct messages are never
/// touched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DeleteMessages {
    #[default]
    None,
    LastHour,
    LastDay,
    LastWeek,
}

impl DeleteMessages {
    /// The choices in the order the ban question offers them.
    pub const ALL: [Self; 4] = [Self::None, Self::LastHour, Self::LastDay, Self::LastWeek];

    pub fn seconds(self) -> u32 {
        match self {
            Self::None => 0,
            Self::LastHour => 3_600,
            Self::LastDay => 86_400,
            Self::LastWeek => 604_800,
        }
    }
}

impl Serialize for DeleteMessages {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u32(self.seconds())
    }
}

/// The most accounts one bulk ban or kick takes (GEL-121), as the role
/// assignment of several members (GEL-88).
pub const BULK_MAX: usize = 50;

/// What a bulk ban did (`POST /servers/{id}/bans`, GEL-121): each id
/// either banned or refused (the caller, the owner, a member not ranked
/// below the caller, an id with no account), each list sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct BulkBan {
    #[serde(default)]
    pub banned: Vec<Uuid>,
    #[serde(default)]
    pub refused: Vec<Uuid>,
}

/// What a bulk kick did (`POST /servers/{id}/kicks`, GEL-121); a target
/// who is no member is refused too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct BulkKick {
    #[serde(default)]
    pub kicked: Vec<Uuid>,
    #[serde(default)]
    pub refused: Vec<Uuid>,
}

/// How a current member joined (GEL-166), from
/// `GET /api/servers/{id}/members/joins`, for moderators. A member the
/// list leaves out joined before v0.20, or by a way this client does not
/// know: "Unbekannt".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemberJoin {
    pub user_id: Uuid,
    #[serde(flatten)]
    pub via: JoinedVia,
}

/// `via`, with the invite's fields only where they mean something.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "via", rename_all = "snake_case")]
pub enum JoinedVia {
    Invite {
        invite_code: String,
        /// `None` once the inviter's account was deleted.
        invited_by: Option<Inviter>,
    },
    Directory,
    /// An accepted join request.
    Request,
    /// Created the server.
    Created,
}

/// Who "Inaktive Mitglieder entfernen" removes (GEL-126): members inactive for
/// `days`, and holders of a custom role only with `roles`. The server spares
/// the owner, the caller and whoever ranks at or above them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Prune {
    pub days: u32,
    pub roles: bool,
}

impl Prune {
    /// The choices the dialog offers, as on the web.
    pub const DAYS: [u32; 3] = [7, 30, 90];
}

/// The body of `PUT /api/servers/{id}/members/{user_id}/timeout`
/// (GEL-113): how long, and the optional reason for the audit log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Timeout {
    pub seconds: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Timeout {
    /// The lengths the server takes, in the order the dialog offers them:
    /// 60 seconds, 5 and 10 minutes, an hour, a day, a week.
    pub const SECONDS: [u32; 6] = [60, 300, 600, 3600, 86_400, 604_800];
}

/// The answer to a timeout: its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct TimeoutSet {
    pub timeout_until: Timestamp,
}

/// `GET` and `POST /api/servers/{id}/prune`: how many it would remove, or did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct PruneCount {
    pub count: u64,
}

/// `POST /api/servers/{id}/voice/mute` (GEL-145): a member's mute and
/// deafen by a moderator, as the server keeps them after the change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct VoiceMute {
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub deafened: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inviter {
    pub id: Uuid,
    pub name: String,
}

/// A server's spam limits (`GET`/`PUT /servers/{id}/safety`, GEL-154):
/// `manage_server` changes them, `moderate_members` reads them for
/// `flagged_members`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ServerSafety {
    /// Distinct mentions a message may have, 5 to 100; `None`: no limit.
    pub mention_limit: Option<u16>,
    /// Trimmed and lowercased by the server, in the order given.
    #[serde(default, deserialize_with = "lenient_vec")]
    pub blocked_name_words: Vec<String>,
    /// The members whose name contains a blocked word.
    #[serde(default, deserialize_with = "lenient_vec")]
    pub flagged_members: Vec<Uuid>,
    /// How long a new member waits before writing, reacting or joining
    /// voice (GEL-157), one of [`ServerSafety::WAIT_MINUTES`]; `None`: no
    /// wait.
    #[serde(default)]
    pub wait_minutes: Option<u16>,
    /// How old an account must be before it writes, reacts or joins voice
    /// here, one of [`ServerSafety::ACCOUNT_AGE_DAYS`]; `None`: any age.
    #[serde(default)]
    pub min_account_age_days: Option<u16>,
    /// The running pause of every way in, as [`Server::joins_pause`].
    #[serde(default)]
    pub joins_pause: Option<JoinsPause>,
}

impl ServerSafety {
    /// The waits the server takes, in the order the form offers them.
    pub const WAIT_MINUTES: [u16; 4] = [5, 10, 60, 1440];
    /// The account ages the server takes.
    pub const ACCOUNT_AGE_DAYS: [u16; 2] = [1, 7];
}

/// The body of `PUT /servers/{id}/safety`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ServerSafetyBody {
    /// `null` switches the limit off.
    pub mention_limit: Option<u16>,
    pub blocked_name_words: Vec<String>,
    /// `null` switches each off (GEL-157).
    pub wait_minutes: Option<u16>,
    pub min_account_age_days: Option<u16>,
}

/// An instance cap the server applied to a sent or edited message
/// (`dropped_mentions`, GEL-154); one this app does not know is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DroppedMention {
    /// More than 100 distinct users or roles: only the first 100 count.
    Named,
    /// `@everyone`/`@here` beyond 3 in 10 minutes went out as plain text.
    Everyone,
}

/// The answer to a send or an edit: the message, and the instance caps it
/// met (absent when none).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Sent {
    #[serde(flatten)]
    pub message: Message,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub dropped_mentions: Vec<DroppedMention>,
}

// ---------------------------------------------------------- audit log

/// The kind of a management action: the part of its `action` before the
/// dot, and the audit log's `kind` filter (GEL-140).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditKind {
    Member,
    Role,
    Category,
    Channel,
    Invite,
    Server,
    /// Reactions a moderator took off (GEL-149).
    Message,
}

impl AuditKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Role => "role",
            Self::Category => "category",
            Self::Channel => "channel",
            Self::Invite => "invite",
            Self::Server => "server",
            Self::Message => "message",
        }
    }
}

/// `GET /api/servers/{id}/audit`'s filters; `before` is the `next` of the
/// page before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditQuery {
    pub actor: Option<Uuid>,
    pub kind: Option<AuditKind>,
    pub before: Option<i64>,
}

/// One page of a server's audit log, newest first; `next` is `None` on
/// the last page.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AuditPage {
    #[serde(deserialize_with = "lenient_list")]
    pub entries: Vec<AuditEntry>,
    pub next: Option<i64>,
}

/// An account an entry names; `None` in its place once it was deleted.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AuditPerson {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
}

/// The channel, category, role or invite acted on, named as it was then;
/// an invite has no `id`, its `name` is the code.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AuditTarget {
    pub id: Option<Uuid>,
    pub name: String,
}

/// A value before or after an edit. A kind this client does not know
/// reads as [`AuditValue::Other`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum AuditValue {
    Bool(bool),
    Text(String),
    List(Vec<String>),
    Other(serde_json::Value),
}

/// One changed field: `None` stands for `null`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AuditChange {
    #[serde(default)]
    pub old: Option<AuditValue>,
    #[serde(default)]
    pub new: Option<AuditValue>,
}

/// One management action. `action` stays a string (`channel.update`), so
/// an action of a newer server still reads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AuditEntry {
    pub id: i64,
    pub action: String,
    pub actor: Option<AuditPerson>,
    /// The account acted on (kicked, given a role, …); `None` when the
    /// action names none or it was deleted.
    pub user: Option<AuditPerson>,
    pub target: Option<AuditTarget>,
    /// The changed fields of an edit, by field name.
    #[serde(default)]
    pub changes: Option<std::collections::BTreeMap<String, AuditChange>>,
    pub reason: Option<String>,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Invite {
    pub code: String,
    pub server_id: Uuid,
    pub created_by: Uuid,
    pub created_at: Timestamp,
    pub expires_at: Option<Timestamp>,
    pub max_uses: Option<i32>,
    pub uses: i32,
    /// Who made the link.
    pub creator_name: String,
    pub creator_avatar_url: Option<String>,
    /// The roles on the link, for whoever joins through it (GEL-127).
    pub role_ids: Vec<Uuid>,
    /// Lets people join straight away where new members need approval
    /// (GEL-153).
    pub admits_directly: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InvitePreview {
    pub code: String,
    pub server: InviteServer,
    pub expires_at: Option<Timestamp>,
    pub member: bool,
    /// The link leads to a request (GEL-153); `None` when it lets the
    /// account join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<InviteApproval>,
}

/// What a request through an invite link asks, and the account's own
/// request to that server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteApproval {
    pub request_prompt: Option<String>,
    pub message_required: bool,
    pub request: Option<RequestState>,
    /// While `request` is `declined`: when the account may ask again.
    pub retry_at: Option<Timestamp>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InviteServer {
    pub id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    pub member_count: i64,
}

/// `PATCH /api/servers/{id}`: absent = unchanged, `[]` = no permissions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ServerPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `Some("")` for none, which a listed server cannot have (GEL-130).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member_permissions: Option<Vec<Permission>>,
    /// Needs `manage_server` (GEL-203).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_notify_level: Option<NotificationLevel>,
    /// `Some("")` for none (GEL-198).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub afk_channel_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub afk_timeout_s: Option<u32>,
    /// `Some("")` for none (GEL-138).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system_channel_id: Option<String>,
    /// `Some("")` for none (GEL-156).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub welcome_text: Option<String>,
    /// These three are the owner's (GEL-153).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join_approval: Option<bool>,
    /// `Some("")` for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join_request_prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join_message_required: Option<bool>,
    /// `Some("")` for none (GEL-160).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules_required: Option<bool>,
    /// Needs `manage_server` (GEL-264); takes a listed server out of the
    /// directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adult: Option<bool>,
    /// `#rrggbb`, `Some("")` for none; needs `manage_server` (GEL-232).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
}

/// `PATCH /api/channels/{id}`: `category_id: Some("")` detaches.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `""` with a new name for what a new server started with: it is none
    /// of those any more, also when the new name is the stored one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starter_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
    #[serde(flatten)]
    pub lists: ChannelLists,
    /// Voice channels only (GEL-158); 0 lifts the limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_limit: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_quality: Option<AudioQuality>,
    /// `Some("")` for none (GEL-186).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// A [`ContentWarning`]'s code, `Some("")` for none (GEL-264).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_warning: Option<String>,
    /// Forums only (GEL-272).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_tag: Option<bool>,
}

/// A channel to create: what `POST /api/servers/{id}/channels` takes, and a
/// voice channel's settings (GEL-158), which are saved right after it.
#[derive(Clone, Debug, PartialEq)]
pub struct NewChannel {
    pub name: String,
    pub kind: ChannelKind,
    pub category: Option<Uuid>,
    /// Who sees it and who talks in it; a list left out is open.
    pub lists: ChannelLists,
    pub topic: Option<String>,
    pub content_warning: Option<ContentWarning>,
    pub user_limit: Option<u8>,
    pub audio_quality: AudioQuality,
    /// A forum's (GEL-272).
    pub require_tag: bool,
    pub tags: ForumTagChanges,
}

/// A channel's two lists as create and update take them: who sees it
/// (`limited`, `role_ids`, `member_ids`) and who writes or speaks in it
/// (`send_limited`, `send_role_ids`, GEL-92). A list is touched when any
/// of its fields is given; an absent field keeps what the channel has
/// (create: nothing). A flag left out follows the ids: none open the list.
/// A client sends every field of a list that changed, so `limited: true`
/// with no ids is "Nur Inhaber" (GEL-99).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChannelLists {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limited: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_ids: Option<Vec<Uuid>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member_ids: Option<Vec<Uuid>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub send_limited: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub send_role_ids: Option<Vec<Uuid>>,
}

/// `POST /api/servers/{id}/categories` and `PATCH /api/categories/{id}`
/// (GEL-95): the two lists as [`ChannelLists`] without single members. A
/// list with no field given is unchanged (on create: open). From v0.19 a
/// client sends flag and roles of a list that changed, so `limited: true`
/// with no roles is "Nur Inhaber" (GEL-99).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CategoryPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `""` with a new name for what a new server started with: it is none
    /// of those any more, also when the new name is the stored one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starter_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limited: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_ids: Option<Vec<Uuid>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub send_limited: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub send_role_ids: Option<Vec<Uuid>>,
}

/// `POST /api/servers/{id}/roles`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewRole {
    pub name: String,
    pub color: RoleColor,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color2: Option<RoleColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<Permission>>,
}

/// `PATCH /api/roles/{id}`: absent = unchanged; `permissions` replaces the
/// whole set; `""` clears `color2`, `icon` and `description`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RolePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<RoleColor>,
    /// [`RoleColor::name`] of the gradient's second colour (GEL-82).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color2: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<Permission>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hoist: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mentionable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub self_assignable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// `PUT /api/servers/{id}/members/{user}/roles`, both ways.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MemberRoles {
    pub user_id: Uuid,
    pub role_ids: Vec<Uuid>,
}

/// The answer of `POST /api/roles/{id}/members`: every holder of the role
/// after the change, by user id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoleMembers {
    pub role_id: Uuid,
    pub user_ids: Vec<Uuid>,
}

// ---------------------------------------------------------------------- DMs

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DirectMessage {
    /// The DM channel id.
    pub id: Uuid,
    pub kind: ChannelKind,
    pub created_at: Timestamp,
    pub peer: Peer,
    /// Set while the DM is a message request (#563); absent once accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<DmRequest>,
    /// The user blocks the peer (#565): the composer says so. A peer who
    /// blocks the user is not told (#619): nothing marks it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
    /// The newest message the user can read here (GEL-279), as they read
    /// it; the server lists the DMs newest first by it. Absent before the
    /// first message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message: Option<LastMessage>,
    /// While the user has it pinned to the top of their list (GEL-282);
    /// [`crate::store::dm_list_order`] puts the newest pin first. Absent
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<Timestamp>,
    /// While the user has it closed (GEL-282): only a DM read by id says
    /// so, the list leaves closed ones out. `POST /api/dms` with the peer
    /// brings it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<Timestamp>,
    /// Only in the list of requests to the user (GEL-318): the first
    /// message of the request that is still there. Absent once every one
    /// was deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_message: Option<LastMessage>,
    /// Only in the list of requests to the user (GEL-318): at most two of
    /// the servers both are members of, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared_servers: Vec<SharedServer>,
    /// How many servers both are members of, those named included.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_server_count: Option<usize>,
    /// "Anrufen" is offered (GEL-322). A v0.31 server never says so
    /// (the default: remove in v0.33).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub callable: bool,
}

/// The most members a group has (GEL-311), its creator included.
pub const GROUP_MAX_MEMBERS: usize = 10;

/// The longest group name, in characters (GEL-311).
pub const GROUP_NAME_MAX: usize = 50;

/// A conversation of friends without a server (GEL-311): `GET /api/dms`
/// lists it with `"kind": "group"` among the DMs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    /// The channel id, as for a DM.
    pub id: Uuid,
    pub created_at: Timestamp,
    /// Absent while unset: [`Group::label`] names the members then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The current members, the user included, by when they joined.
    pub members: Vec<GroupMember>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message: Option<LastMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<Timestamp>,
    /// As [`DirectMessage::callable`] (its default: remove in v0.33).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub callable: bool,
}

/// One of a [`Group`]'s members.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupMember {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    #[serde(flatten)]
    pub style: PersonStyle,
    #[serde(flatten)]
    pub frame: FrameStyle,
    pub joined_at: Timestamp,
    /// A deleted account (GEL-291): see [`deleted_name`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

impl GroupMember {
    /// As the peer of a DM, without a status.
    pub fn to_peer(&self) -> Peer {
        Peer {
            id: self.id,
            name: self.name.clone(),
            avatar_url: self.avatar_url.clone(),
            style: self.style.clone(),
            frame: self.frame.clone(),
            deleted: self.deleted,
            status_text: None,
            status_emoji: None,
        }
    }

    pub fn shown_name(&self) -> &str {
        deleted_name(&self.name, self.deleted)
    }
}

impl Group {
    /// The members other than `me`.
    pub fn others(&self, me: Uuid) -> impl Iterator<Item = &GroupMember> {
        self.members.iter().filter(move |m| m.id != me)
    }

    /// What the group is called: its name, else up to three other
    /// members' names (by `name`, which may put a nickname first) and
    /// "+n" for the rest ("Anna, Ben, Cem +2"); "Nur du" once the others
    /// have left.
    pub fn label<'a>(&'a self, me: Uuid, name: impl Fn(&'a GroupMember) -> &'a str) -> String {
        if let Some(own) = self.name.as_deref().filter(|n| !n.is_empty()) {
            return own.to_owned();
        }
        let others: Vec<&GroupMember> = self.others(me).collect();
        if others.is_empty() {
            return gelabber_i18n::dms::group_alone().to_owned();
        }
        let mut label = others
            .iter()
            .take(3)
            .map(|m| name(m))
            .collect::<Vec<_>>()
            .join(", ");
        if others.len() > 3 {
            label.push_str(&format!(" +{}", others.len() - 3));
        }
        label
    }
}

/// An entry of the DM list (GEL-311): a DM with one person or a group.
#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "a list of conversations, moved around whole; a box per DM buys nothing"
)]
pub enum Conversation {
    Dm(DirectMessage),
    Group(Group),
}

impl Conversation {
    pub fn id(&self) -> Uuid {
        match self {
            Self::Dm(dm) => dm.id,
            Self::Group(group) => group.id,
        }
    }

    pub fn created_at(&self) -> Timestamp {
        match self {
            Self::Dm(dm) => dm.created_at,
            Self::Group(group) => group.created_at,
        }
    }

    pub fn last_message(&self) -> Option<&LastMessage> {
        match self {
            Self::Dm(dm) => dm.last_message.as_ref(),
            Self::Group(group) => group.last_message.as_ref(),
        }
    }

    pub fn last_message_mut(&mut self) -> &mut Option<LastMessage> {
        match self {
            Self::Dm(dm) => &mut dm.last_message,
            Self::Group(group) => &mut group.last_message,
        }
    }

    pub fn pinned_at(&self) -> Option<Timestamp> {
        match self {
            Self::Dm(dm) => dm.pinned_at,
            Self::Group(group) => group.pinned_at,
        }
    }

    pub fn as_dm(&self) -> Option<&DirectMessage> {
        match self {
            Self::Dm(dm) => Some(dm),
            Self::Group(_) => None,
        }
    }

    pub fn as_group(&self) -> Option<&Group> {
        match self {
            Self::Dm(_) => None,
            Self::Group(group) => Some(group),
        }
    }

    /// The DM's peer is `user`.
    pub fn is_dm_with(&self, user: Uuid) -> bool {
        self.as_dm().is_some_and(|dm| dm.peer.id == user)
    }
}

impl From<DirectMessage> for Conversation {
    fn from(dm: DirectMessage) -> Self {
        Self::Dm(dm)
    }
}

impl From<Group> for Conversation {
    fn from(group: Group) -> Self {
        Self::Group(group)
    }
}

/// By `kind`; a kind this app does not know fails, which [`Lenient`] skips
/// in a list.
impl<'de> Deserialize<'de> for Conversation {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let value = serde_json::Value::deserialize(de)?;
        match value.get("kind").and_then(|k| k.as_str()) {
            Some("dm") => DirectMessage::deserialize(value).map(Self::Dm),
            Some("group") => Group::deserialize(value).map(Self::Group),
            kind => Err(Error::custom(format!("kind {kind:?}"))),
        }
        .map_err(Error::custom)
    }
}

impl Serialize for Conversation {
    fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Dm(dm) => dm.serialize(ser),
            Self::Group(group) => {
                let mut value = serde_json::to_value(group).map_err(serde::ser::Error::custom)?;
                value["kind"] = serde_json::Value::from("group");
                value.serialize(ser)
            }
        }
    }
}

/// A server both people of a message request are on (GEL-318).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedServer {
    pub id: Uuid,
    pub name: String,
}

/// A DM's newest message in the list (GEL-279).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LastMessage {
    pub id: Uuid,
    pub author_id: Uuid,
    /// One line cut like a reply's excerpt ([`crate::store::excerpt`]),
    /// tokens and inline marks kept; plain text for a poll (its question)
    /// and a line of the server's. Empty for a message without text.
    pub excerpt: String,
    pub kind: LastMessageKind,
    pub created_at: Timestamp,
}

/// What a message is besides its text, most specific first: the list
/// names it where the excerpt is empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LastMessageKind {
    Text,
    Image,
    File,
    Gif,
    Voice,
    Poll,
    Forward,
    System,
}

impl LastMessage {
    /// The entry for `message` as this reader received it, with the kind
    /// and excerpt the server would give it.
    pub fn of(message: &Message) -> Self {
        let files = &message.attachments;
        let kind = if message.system.is_some() {
            LastMessageKind::System
        } else if message.poll.is_some() {
            LastMessageKind::Poll
        } else if files.iter().any(|a| a.voice.is_some()) {
            LastMessageKind::Voice
        } else if message.gif.is_some() {
            LastMessageKind::Gif
        } else if files.iter().any(|a| a.content_type.starts_with("image/")) {
            LastMessageKind::Image
        } else if !files.is_empty() {
            LastMessageKind::File
        } else if message.forward.is_some() {
            LastMessageKind::Forward
        } else {
            LastMessageKind::Text
        };
        let excerpt = if message.is_plain() {
            crate::store::plain_excerpt(&message.content)
        } else {
            crate::store::excerpt(&message.content)
        };
        Self {
            id: message.id,
            author_id: message.author.id,
            excerpt,
            kind,
            created_at: message.created_at,
        }
    }
}

/// How many messages a request may carry until it is accepted: the API's
/// `MAX_MESSAGES` (backend/api/src/dms/request.rs).
pub const REQUEST_MESSAGE_LIMIT: i64 = 3;

/// A pending message request. `incoming`: the peer started it and waits
/// for an answer. Otherwise the user sent it and may write `remaining`
/// more text-only messages until it is accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DmRequest {
    pub incoming: bool,
    #[serde(default)]
    pub remaining: i64,
}

// ------------------------------------------------------------------- blocks

/// Someone the user blocks (`GET /api/users/me/blocks`, #565).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlockedUser {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    pub created_at: Timestamp,
}

// ------------------------------------------------------------------ friends

/// Someone on the friend list or in a friend request (`/api/friends`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FriendPerson {
    pub id: Uuid,
    pub name: String,
    /// As [`User::username`].
    pub username: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(flatten)]
    pub style: PersonStyle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Friend {
    pub user: FriendPerson,
    pub since: Timestamp,
    /// Online, idle or do not disturb; absent when offline or not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<PresenceStatus>,
    /// The line the friend set under their name, whatever their presence;
    /// absent when they set none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    /// As [`User::status_emoji`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_emoji: Option<String>,
    /// The friend deactivated their account (GEL-123); absent otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deactivated: bool,
    #[serde(flatten)]
    pub frame: FrameStyle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FriendRequest {
    pub user: FriendPerson,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FriendList {
    #[serde(default, deserialize_with = "lenient_list")]
    pub friends: Vec<Friend>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub incoming: Vec<FriendRequest>,
    #[serde(default, deserialize_with = "lenient_list")]
    pub outgoing: Vec<FriendRequest>,
}

/// How the user stands to someone, for a profile card's button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Friend,
    Outgoing,
    Incoming,
    None,
}

impl FriendList {
    pub fn relation(&self, user: Uuid) -> Relation {
        if self.friends.iter().any(|f| f.user.id == user) {
            Relation::Friend
        } else if self.outgoing.iter().any(|r| r.user.id == user) {
            Relation::Outgoing
        } else if self.incoming.iter().any(|r| r.user.id == user) {
            Relation::Incoming
        } else {
            Relation::None
        }
    }
}

/// `POST /api/friends/requests`: `pending`, or `friends` when they had
/// asked already.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FriendAnswer {
    pub status: String,
    pub peer: FriendPerson,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FriendCode {
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Peer {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    #[serde(flatten)]
    pub style: PersonStyle,
    #[serde(flatten)]
    pub frame: FrameStyle,
    /// The account was deleted (GEL-291): `name` is empty; see
    /// [`deleted_name`]. Writing into the DM answers `peer_deleted`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// The peer's status text (GEL-279). Absent when none is set, when the
    /// user blocks the peer, and for a deleted account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_text: Option<String>,
    /// As [`User::status_emoji`], absent when the status text is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_emoji: Option<String>,
}

impl Peer {
    /// The name to show: "Gelöschtes Konto" for a deleted account.
    pub fn shown_name(&self) -> &str {
        deleted_name(&self.name, self.deleted)
    }
}

/// The name of a person as the interface shows it: a deleted account's
/// (GEL-291) has none left, so it reads "Gelöschtes Konto".
pub fn deleted_name(name: &str, deleted: bool) -> &str {
    if deleted {
        gelabber_i18n::chat::deleted_user()
    } else {
        name
    }
}

/// Someone's profile as it is now, as the gateway announces a change
/// (GEL-278): `d.profile` of a member event `k: "m"` and `p` of `pf`.
/// Bio, banner and pronouns are not in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileUpdate {
    pub user_id: Uuid,
    pub name: String,
    /// As [`User::username`].
    pub username: String,
    pub avatar_url: Option<String>,
    pub status_text: Option<String>,
    /// As [`User::status_emoji`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_emoji: Option<String>,
    pub accent_color: Option<String>,
    pub avatar_decoration: Option<String>,
    #[serde(flatten)]
    pub style: PersonStyle,
}

/// What a status shows (GEL-111): the emoji in front of the text, either
/// alone; none when both are empty.
pub fn status_line(emoji: Option<&str>, text: Option<&str>) -> Option<String> {
    fn part(s: Option<&str>) -> Option<&str> {
        s.map(str::trim).filter(|s| !s.is_empty())
    }
    match (part(emoji), part(text)) {
        (Some(emoji), Some(text)) => Some(format!("{emoji} {text}")),
        (Some(one), None) | (None, Some(one)) => Some(one.to_owned()),
        (None, None) => None,
    }
}

// ----------------------------------------------------------------- messages

/// Who writes: a person's name stands alone, the others' say what they are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuthorKind {
    #[default]
    Person,
    /// GEL-292.
    Bot,
    /// GEL-337.
    Webhook,
}

impl AuthorKind {
    fn of(bot: bool, webhook: bool) -> Self {
        match (bot, webhook) {
            (_, true) => Self::Webhook,
            (true, false) => Self::Bot,
            (false, false) => Self::Person,
        }
    }
}

/// A member's row says only whether it is a bot: a webhook is no member.
impl From<bool> for AuthorKind {
    fn from(bot: bool) -> Self {
        Self::of(bot, false)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Author {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// As [`Peer::deleted`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// As [`PublicProfile::bot`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bot: bool,
    /// Another service posted it through a webhook (GEL-337), whose account
    /// is also `bot`; `name` is what the message goes by.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub webhook: bool,
}

impl Author {
    /// As [`Peer::shown_name`].
    pub fn shown_name(&self) -> &str {
        deleted_name(&self.name, self.deleted)
    }

    pub fn kind(&self) -> AuthorKind {
        AuthorKind::of(self.bot, self.webhook)
    }

    /// `shown`, what the author is called there, in a notification or popup,
    /// which has no room for the label. In front, as in the server's pushes,
    /// so that cutting a long name keeps it.
    pub fn notified_name(&self, shown: &str) -> String {
        let label = match self.kind() {
            AuthorKind::Person => return shown.to_owned(),
            AuthorKind::Bot => gelabber_i18n::members::bot(),
            AuthorKind::Webhook => gelabber_i18n::members::webhook(),
        };
        format!("{label} {shown}")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub author: Author,
    pub content: String,
    pub created_at: Timestamp,
    pub edited_at: Option<Timestamp>,
    pub revision: i64,
    pub created_order: i64,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub attachments: Vec<Attachment>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub reactions: Vec<Reaction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gif: Option<Gif>,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub mentions: Vec<Uuid>,
    #[serde(default)]
    pub mention_everyone: bool,
    /// The roles the message mentioned with effect (GEL-107), in text
    /// order.
    #[serde(default, deserialize_with = "lenient_vec")]
    pub mention_roles: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<Reply>,
    #[serde(
        default,
        deserialize_with = "lenient_vec",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub previews: Vec<LinkPreview>,
    /// Echo of the sender's attempt, on the create response and its event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<Uuid>,
    /// The message is a poll (GEL-90); its `content` is the question.
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub poll: Option<Poll>,
    /// The server wrote the message (GEL-90), not its author.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<SystemMessage>,
    /// The message is a forwarded copy of another (GEL-151).
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub forward: Option<Forward>,
}

impl Message {
    /// Whether it counts as new for `me` once it arrives: not what they
    /// wrote, and a call's line (GEL-322) only when they missed the call.
    pub fn new_to(&self, me: Uuid) -> bool {
        let call = self.system.as_ref().and_then(SystemMessage::call_line);
        self.author.id != me && call.is_none_or(|call| call.missed.contains(&me))
    }
}

/// What a forwarded message was copied from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Forward {
    /// When the original was written.
    pub created_at: Timestamp,
    /// Absent for a reader without access to the original's conversation.
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub origin: Option<ForwardOrigin>,
}

/// Where the original of a forwarded message is; a direct message has
/// neither server nor channel name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ForwardOrigin {
    #[serde(default)]
    pub server_id: Option<Uuid>,
    pub channel_id: Uuid,
    #[serde(default)]
    #[serde(rename = "channel_name")]
    pub stored_channel_name: Option<String>,
    /// As [`Channel::starter_key`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_starter_key: Option<String>,
    /// The forum of a post (GEL-272), whose title is the channel's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forum_name: Option<String>,
    /// That forum, whose content notice stands before the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forum_id: Option<Uuid>,
    pub message_id: Uuid,
}

impl ForwardOrigin {
    /// The channel's name as [`Channel::name`]; empty without one.
    pub fn channel_name(&self) -> &str {
        starter_name(
            self.stored_channel_name.as_deref().unwrap_or_default(),
            self.channel_starter_key.as_deref(),
        )
    }
}

impl Message {
    /// There is text to edit: a GIF alone has none, a voice message takes
    /// none, and nobody edits a poll, a line of the server's or a forwarded
    /// message.
    pub fn text_editable(&self) -> bool {
        self.voice().is_none()
            && self.forward.is_none()
            && (self.gif.is_none() || !self.content.is_empty())
            && !self.is_plain()
    }

    /// The voice message this is.
    pub fn voice(&self) -> Option<&Voice> {
        self.attachments.first()?.voice.as_ref()
    }

    /// `content` is plain text: no formatting, mentions or links in it.
    pub fn is_plain(&self) -> bool {
        self.poll.is_some() || self.system.is_some()
    }

    /// Takes a copy of this message from an answer or an event unless it is
    /// older. An event for everyone leaves out which answers of a poll the
    /// reader voted for: the known ones stay.
    pub(crate) fn update(&mut self, mut incoming: Message) {
        if incoming.is_newer_than(self) {
            if let (Some(held), Some(poll)) = (&self.poll, &mut incoming.poll)
                && poll.mine.is_none()
            {
                poll.mine = held.mine.clone();
            }
            *self = incoming;
            return;
        }
        let same = incoming.revision == self.revision;
        if let (Some(held), Some(poll)) = (&mut self.poll, incoming.poll)
            && poll.mine.is_some()
        {
            // A vote hidden from everyone else (the peer blocked the voter)
            // raises no revision.
            if same {
                *held = poll;
            } else if held.mine.is_none() {
                held.mine = poll.mine;
            }
        }
    }

    /// The web's `newerMessage`: higher revision, else the later edit/create.
    pub fn is_newer_than(&self, other: &Message) -> bool {
        if self.revision != other.revision {
            return self.revision > other.revision;
        }
        self.edited_at.unwrap_or(self.created_at) > other.edited_at.unwrap_or(other.created_at)
    }

    /// History order: `created_at`, then id, as the server pages.
    pub fn order_key(&self) -> (Timestamp, Uuid) {
        (self.created_at, self.id)
    }

    /// The `before` cursor of a page starting at this message.
    pub fn cursor(&self) -> String {
        format!(
            "{}|{}",
            self.created_at
                .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
            self.id
        )
    }

    pub fn reacted(&self, emoji: &str, user: Uuid) -> bool {
        self.reactions
            .iter()
            .any(|r| same_reaction(&r.emoji, emoji) && r.user_ids.contains(&user))
    }
}

/// A message's poll (GEL-90). The question is the message's `content`.
#[derive(Clone, Debug, PartialEq, Hash, Serialize, Deserialize)]
pub struct Poll {
    pub answers: Vec<PollAnswer>,
    pub multiple: bool,
    /// How many people voted: what an answer's share is taken of.
    pub voters: i64,
    pub ends_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    /// The answers the reader voted for, by index; absent on what goes to
    /// everyone, see [`Message::update`].
    #[serde(
        default,
        deserialize_with = "lenient_indexes",
        skip_serializing_if = "Option::is_none"
    )]
    pub mine: Option<Vec<usize>>,
}

#[derive(Clone, Debug, PartialEq, Hash, Serialize, Deserialize)]
pub struct PollAnswer {
    pub text: String,
    pub votes: i64,
}

impl Poll {
    pub fn voted(&self, answer: usize) -> bool {
        self.mine.as_ref().is_some_and(|m| m.contains(&answer))
    }

    /// Ended by someone, or its time is over.
    pub fn ended(&self, now: Timestamp) -> bool {
        self.ended_at.is_some() || self.ends_at <= now
    }

    /// `answer` has the most votes: several on a tie, none without votes.
    pub fn leads(&self, answer: usize) -> bool {
        let votes = self.answers.get(answer).map_or(0, |a| a.votes);
        votes > 0 && self.answers.iter().all(|a| a.votes <= votes)
    }

    /// The share of the voters who chose `answer`, in whole percent.
    pub fn percent(&self, answer: usize) -> u32 {
        let votes = self.answers.get(answer).map_or(0, |a| a.votes);
        if self.voters <= 0 {
            return 0;
        }
        (100.0 * votes as f64 / self.voters as f64)
            .round()
            .clamp(0.0, 100.0) as u32
    }

    /// The reader's answers after a click on `answer`: it goes when they
    /// have it, and takes the place of the other in a single choice.
    pub fn toggled(&self, answer: usize) -> Vec<usize> {
        let mut mine = self.mine.clone().unwrap_or_default();
        if self.voted(answer) {
            mine.retain(|&a| a != answer);
        } else {
            if !self.multiple {
                mine.clear();
            }
            mine.push(answer);
            mine.sort_unstable();
        }
        mine
    }

    /// The poll as it reads once the reader's answers are `wanted`.
    pub fn with_mine(&self, wanted: &[usize]) -> Poll {
        let mut poll = self.clone();
        for (index, answer) in poll.answers.iter_mut().enumerate() {
            answer.votes += i64::from(wanted.contains(&index)) - i64::from(self.voted(index));
        }
        let voted = self.mine.as_ref().is_some_and(|m| !m.is_empty());
        poll.voters += i64::from(!wanted.is_empty()) - i64::from(voted);
        poll.mine = Some(wanted.to_vec());
        poll
    }
}

/// The poll of a new message, as its author sends it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewPoll {
    pub question: String,
    pub answers: Vec<String>,
    pub multiple: bool,
    pub duration_hours: u32,
}

/// `GET /api/messages/{id}/poll/votes/{answer}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PollVoters {
    #[serde(deserialize_with = "lenient_list")]
    pub voters: Vec<Author>,
}

/// What a message of the server's tells. A kind this client does not know
/// shows the message's `content`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SystemMessage {
    pub kind: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

impl SystemMessage {
    /// `poll_ended`: the question and the answers that won, several on a
    /// tie and none without votes.
    pub fn poll_ended(&self) -> Option<(&str, Vec<&str>)> {
        if self.kind != "poll_ended" {
            return None;
        }
        let question = self.params.get("question")?.as_str()?;
        // Not a list when empty in a live event, see `lenient_vec`.
        let winners = self.params.get("winners").and_then(|w| w.as_array());
        let winners = winners.into_iter().flatten().filter_map(|w| w.as_str());
        Some((question, winners.collect()))
    }

    /// The message's author joined the server (GEL-138).
    pub fn member_joined(&self) -> bool {
        self.kind == "member_joined"
    }

    /// The line of a call in a conversation (GEL-322). `None` for another
    /// kind, or one whose `params` do not read.
    pub fn call_line(&self) -> Option<CallLine> {
        (self.kind == "call")
            .then(|| serde_json::from_value(self.params.clone()).ok())
            .flatten()
    }

    /// The lines of a group (GEL-311): renamed, people added, someone
    /// left. `None` for another kind, or one whose `params` do not read.
    pub fn group_line(&self) -> Option<GroupLine> {
        #[derive(Deserialize)]
        struct Renamed {
            by: Named,
            name: Option<String>,
        }
        #[derive(Deserialize)]
        struct Added {
            by: Named,
            users: Vec<Named>,
        }
        #[derive(Deserialize)]
        struct Left {
            user: Named,
        }
        let params = self.params.clone();
        match self.kind.as_str() {
            "group_renamed" => {
                serde_json::from_value(params)
                    .ok()
                    .map(|r: Renamed| GroupLine::Renamed {
                        by: r.by,
                        name: r.name.filter(|n| !n.is_empty()),
                    })
            }
            "group_added" => serde_json::from_value(params)
                .ok()
                .map(|a: Added| GroupLine::Added {
                    by: a.by,
                    users: a.users,
                }),
            "group_left" => serde_json::from_value(params)
                .ok()
                .map(|l: Left| GroupLine::Left { user: l.user }),
            _ => None,
        }
    }
}

/// What the line of a call in a conversation tells (GEL-322).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CallLine {
    /// Who called.
    pub by: Named,
    /// How long the call lasted; `None` when nobody took it.
    #[serde(default)]
    pub seconds: Option<u64>,
    /// Whom it rang who did not answer.
    #[serde(default)]
    pub missed: Vec<Uuid>,
}

/// What a group's line of the server's tells (GEL-311).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupLine {
    /// `name` `None`: the name was removed.
    Renamed {
        by: Named,
        name: Option<String>,
    },
    Added {
        by: Named,
        users: Vec<Named>,
    },
    Left {
        user: Named,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: Uuid,
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    /// A picture's size as shown (after its orientation), from the server
    /// (#574); absent for other files and pictures not yet looked at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// The colour drawn before the picture arrives ("#rrggbb").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder_version: Option<u16>,
    /// A GIF, APNG or WebP with more than one frame.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub animated: bool,
    /// The server has `?size=400` and `?size=800` of it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub thumbnail: bool,
    /// The uploader's alt text (#575).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// A voice message (v0.23, GEL-309); absent on every other file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<Voice>,
    /// Covered until the reader reveals it (GEL-112).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spoiler: bool,
}

/// One file of `GET /api/servers/{id}/attachments` (the overview's
/// "Geteilt") or of a conversation's [`SharedPage`]: the attachment with its message, channel and sender, and
/// when the message was sent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SharedFile {
    #[serde(flatten)]
    pub attachment: Attachment,
    pub message_id: Uuid,
    pub channel_id: Uuid,
    pub author: Author,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub user_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gif {
    pub provider: String,
    pub slug: String,
    #[serde(default)]
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub url: String,
    #[serde(default)]
    pub still: Option<String>,
}

/// The quoted original of a reply; a deleted one is only `{id, deleted}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub id: Uuid,
    pub deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<ReplyAuthor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_attachment: bool,
    /// The original is a voice message of that length (v0.23).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_gif: bool,
    /// The original is a poll, its question the excerpt.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_poll: bool,
    /// The original is the line that its author joined the server
    /// (GEL-138).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joined: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyAuthor {
    pub id: Uuid,
    pub name: String,
    /// As [`Peer::deleted`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// As [`PublicProfile::bot`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bot: bool,
    /// Another service posted it through a webhook (GEL-337), whose account
    /// is also `bot`; `name` is what the message goes by.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub webhook: bool,
}

impl ReplyAuthor {
    /// As [`Peer::shown_name`].
    pub fn shown_name(&self) -> &str {
        deleted_name(&self.name, self.deleted)
    }

    pub fn kind(&self) -> AuthorKind {
        AuthorKind::of(self.bot, self.webhook)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkPreview {
    pub url: String,
    #[serde(default, skip_serializing_if = "PreviewKind::is_page")]
    pub kind: PreviewKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<PreviewImage>,
    /// The page's images after `image`, at most three (GEL-124).
    #[serde(
        default,
        deserialize_with = "lenient_vec",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub more_images: Vec<PreviewImage>,
    /// Who wrote the page, as one line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// The day the page gives, `YYYY-MM-DD`, without a time zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_on: Option<String>,
    /// The page's colour, `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub youtube_id: Option<String>,
    /// The link is in a spoiler (GEL-112).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spoiler: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreviewImage {
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// More than one frame (GIF, animated WebP); sent only when true.
    #[serde(default)]
    pub animated: bool,
}

/// What a link answered with (GEL-159): a page (a card with text), a
/// picture (shown alone) or a video or audio file (a card that opens it).
/// A server before v0.16 sends none, and a kind this app does not know
/// draws as a page: both are the protocol's default, not compatibility.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewKind {
    Image,
    Video,
    Audio,
    #[default]
    #[serde(other)]
    Page,
}

impl PreviewKind {
    pub fn is_page(&self) -> bool {
        *self == Self::Page
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessagePage {
    /// Oldest → newest.
    #[serde(deserialize_with = "lenient_list")]
    pub messages: Vec<Message>,
    pub has_more: bool,
}

/// A page of search hits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchPage {
    /// Oldest → newest, in either order.
    #[serde(deserialize_with = "lenient_list")]
    pub messages: Vec<Message>,
    pub has_more: bool,
    /// How many messages the search finds, on its first page; past 1000 it
    /// is not counted on.
    #[serde(default)]
    pub total: Option<u32>,
    /// The words of these messages that matched, lower-cased.
    pub matched: Vec<String>,
    /// The posts whose title matches (GEL-272), on the first page of a
    /// search over a server or a forum.
    #[serde(
        default,
        deserialize_with = "lenient_vec",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub posts: Vec<PostCard>,
    /// Where the hits are that were found in a post, by the post's id.
    #[serde(
        default,
        deserialize_with = "lenient_default",
        skip_serializing_if = "std::collections::BTreeMap::is_empty"
    )]
    pub places: std::collections::BTreeMap<Uuid, HitPlace>,
}

/// A pinned message (GEL-116).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Pin {
    pub message: Message,
    pub pinned_at: Timestamp,
}

/// `GET /api/channels/{id}/pins`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Pins {
    /// The newest pin first.
    #[serde(deserialize_with = "lenient_list")]
    pub pins: Vec<Pin>,
    /// Someone else pinned one since the account last opened the list.
    pub unseen: bool,
}

impl Pins {
    pub fn holds(&self, message: Uuid) -> bool {
        self.pins.iter().any(|pin| pin.message.id == message)
    }
}

/// A message the account saved for later (GEL-120), without its content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Bookmark {
    pub message_id: Uuid,
    pub remind_at: Option<Timestamp>,
    /// The reminder went out and is not done yet.
    pub due: bool,
}

/// `GET /api/me/bookmarks/marks`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Bookmarks {
    #[serde(deserialize_with = "lenient_list")]
    pub marks: Vec<Bookmark>,
}

/// `GET /api/me/bookmarks`: the newest bookmark first.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SavedMessages {
    #[serde(deserialize_with = "lenient_list")]
    pub bookmarks: Vec<SavedRow>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SavedRow {
    #[serde(flatten)]
    pub bookmark: Bookmark,
    /// None: deleted, or the account no longer sees it.
    pub saved: Option<SavedMessage>,
}

/// A saved message as the account reads it now, and where it is. A DM has
/// no server and names its other person.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SavedMessage {
    pub message: Message,
    pub server_id: Option<Uuid>,
    pub server_name: Option<String>,
    #[serde(rename = "channel_name")]
    pub stored_channel_name: Option<String>,
    /// As [`Channel::starter_key`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_starter_key: Option<String>,
    pub channel_kind: ChannelKind,
    /// As [`ForwardOrigin::forum_name`].
    #[serde(default)]
    pub forum_name: Option<String>,
    #[serde(default)]
    pub forum_id: Option<Uuid>,
    pub peer: Option<Author>,
}

impl SavedMessage {
    /// The channel's name as [`Channel::name`]; empty without one.
    pub fn channel_name(&self) -> &str {
        starter_name(
            self.stored_channel_name.as_deref().unwrap_or_default(),
            self.channel_starter_key.as_deref(),
        )
    }
}

/// The lists of what a conversation shares (GEL-148).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SharedKind {
    /// Pictures and videos.
    Media,
    /// Every other file, voice messages too.
    Files,
    Links,
}

/// An entry of such a list.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Shared {
    File(SharedFile),
    Link(SharedLink),
}

/// An address of a message.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SharedLink {
    pub url: String,
    /// The title of the message's preview of it.
    #[serde(default)]
    pub title: Option<String>,
    /// The message hides it in `||…||`.
    #[serde(default)]
    pub spoiler: bool,
    pub message_id: Uuid,
    pub author: Author,
    pub created_at: Timestamp,
}

impl Shared {
    pub fn message(&self) -> Uuid {
        match self {
            Self::File(file) => file.message_id,
            Self::Link(link) => link.message_id,
        }
    }

    pub fn author(&self) -> &Author {
        match self {
            Self::File(file) => &file.author,
            Self::Link(link) => &link.author,
        }
    }

    /// When the message was sent.
    pub fn sent_at(&self) -> Timestamp {
        match self {
            Self::File(file) => file.created_at,
            Self::Link(link) => link.created_at,
        }
    }
}

/// `GET /api/channels/{id}/attachments` and `/links`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SharedPage {
    #[serde(alias = "files", alias = "links", deserialize_with = "lenient_list")]
    pub entries: Vec<Shared>,
    /// Where the next page starts, while there is one.
    #[serde(default)]
    pub before: Option<String>,
}

/// `GET /api/channels/{id}/messages/{message_id}/context`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageContext {
    pub target_id: Uuid,
    #[serde(deserialize_with = "lenient_list")]
    pub messages: Vec<Message>,
    /// Cursors (`ts|uuid`, `+00:00` offset) for further history.
    pub before: String,
    pub after: String,
}

/// One entry of `GET /api/me/mentions` (GEL-221): a message that mentions
/// the account, with where it was written. A DM has no server and its
/// `channel_kind` is `dm`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InboxMention {
    pub message: Message,
    pub server_id: Option<Uuid>,
    pub server_name: Option<String>,
    #[serde(rename = "channel_name")]
    pub stored_channel_name: Option<String>,
    /// As [`Channel::starter_key`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_starter_key: Option<String>,
    pub channel_kind: ChannelKind,
    /// As [`ForwardOrigin::forum_name`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forum_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forum_id: Option<Uuid>,
}

impl InboxMention {
    /// The channel's name as [`Channel::name`]; empty without one.
    pub fn channel_name(&self) -> &str {
        starter_name(
            self.stored_channel_name.as_deref().unwrap_or_default(),
            self.channel_starter_key.as_deref(),
        )
    }
}

/// `GET /api/me/mentions`: newest first; the next page is asked for
/// `before` the last entry's `created_order`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MentionPage {
    #[serde(deserialize_with = "known_kinds")]
    pub mentions: Vec<InboxMention>,
    pub has_more: bool,
}

/// `POST /api/channels/{id}/messages`. A GIF takes text with it, but no
/// attachments.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NewMessage {
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_ids: Option<Vec<Uuid>>,
    /// Alt texts of pictures among `attachment_ids` (#575).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub attachment_descriptions: std::collections::BTreeMap<Uuid, String>,
    /// Which of `attachment_ids` are spoilers (GEL-112).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub attachment_spoilers: std::collections::BTreeMap<Uuid, bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gif: Option<GifPick>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<Uuid>,
    /// The reply mentions the original's author (GEL-228); left out, it
    /// does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_mention: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce: Option<Uuid>,
    /// A poll goes alone: no text, files or GIF with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll: Option<NewPoll>,
}

/// What an edit does to the message's files.
#[derive(Clone, Debug, Default, PartialEq, Hash)]
pub struct FileEdit {
    /// The attachments it takes off the message.
    pub removed: Vec<Uuid>,
    /// The attachments that become a spoiler or stop being one.
    pub spoilers: std::collections::BTreeMap<Uuid, bool>,
}

/// `POST /api/me/scheduled` (GEL-96): what a send would carry, without a
/// GIF and a nonce, and when it goes out.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewScheduled {
    pub channel_id: Uuid,
    pub send_at: Timestamp,
    #[serde(flatten)]
    pub message: NewMessage,
}

/// `GET /api/me/scheduled`: the account's messages that are still to go out
/// or could not, over all conversations.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ScheduledList {
    #[serde(deserialize_with = "lenient_list")]
    pub messages: Vec<Scheduled>,
    pub max: usize,
}

impl ScheduledList {
    pub fn get(&self, id: Uuid) -> Option<&Scheduled> {
        self.messages.iter().find(|m| m.id == id)
    }

    /// How many of `channel` wait, and how many could not be sent.
    pub fn counts(&self, channel: Uuid) -> (usize, usize) {
        let of = || {
            self.messages
                .iter()
                .filter(move |m| m.channel_id == Some(channel))
        };
        let failed = of().filter(|m| m.failure.is_some()).count();
        (of().count() - failed, failed)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Scheduled {
    pub id: Uuid,
    /// `None` once the conversation is deleted.
    pub channel_id: Option<Uuid>,
    #[serde(deserialize_with = "lenient_default")]
    pub target: ScheduledTarget,
    pub content: String,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub attachments: Vec<Attachment>,
    pub reply_to: Option<Uuid>,
    pub send_at: Timestamp,
    pub created_at: Timestamp,
    /// Why it could not be sent; it then stays in the list.
    #[serde(default, deserialize_with = "scheduled_failure")]
    pub failure: Option<ScheduledFailure>,
}

/// Where a scheduled message goes, as the server names it: the author may
/// not see the conversation any more.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduledTarget {
    Channel {
        /// `None` when the author no longer sees the channel.
        server_id: Option<Uuid>,
        server_name: String,
        channel_name: String,
        /// As [`Channel::starter_key`], beside the stored name.
        #[serde(default)]
        channel_starter_key: Option<String>,
        /// As [`ForwardOrigin::forum_name`].
        #[serde(default)]
        forum_name: Option<String>,
        /// As [`ForwardOrigin::forum_id`].
        #[serde(default)]
        forum_id: Option<Uuid>,
    },
    Dm {
        /// `None` once the DM is gone.
        peer: Option<Author>,
    },
    /// A group (GEL-311). `name` is absent while it has none and once the
    /// author is no longer a member; a group that is gone reads as a `Dm`
    /// without a peer.
    Group {
        #[serde(default)]
        name: Option<String>,
    },
    /// A kind this client does not know.
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduledFailure {
    NoAccess,
    NoPermission,
    Blocked,
    PeerDeleted,
    ServerBlocked,
    MessageRequest,
    AccountInactive,
    Files,
    TooLate,
    /// Also any reason this client does not know.
    Rejected,
}

fn scheduled_failure<'de, D>(de: D) -> Result<Option<ScheduledFailure>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<serde_json::Value>::deserialize(de)?
        .map(|v| serde_json::from_value(v).unwrap_or(ScheduledFailure::Rejected)))
}

/// The message a send answers, and whether the answer mentions its author
/// like an @mention (GEL-228).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyTo {
    pub id: Uuid,
    pub mention: bool,
    /// Not sent: the composer names it when an unsent reply comes back.
    pub author: ReplyAuthor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GifPick {
    pub slug: String,
    #[serde(default)]
    pub query: String,
}

/// A GIF picked to send: what the server needs, and what is shown until it
/// answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickedGif {
    #[serde(flatten)]
    pub pick: GifPick,
    pub gif: Gif,
}

// ------------------------------------------------------- unread / read state

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationLevel {
    #[default]
    All,
    Mentions,
    None,
    /// A level a newer server knows and this client does not: it notifies
    /// like `All`, and a save never writes it back (`Client::set_notifications`
    /// refuses), so the choice made elsewhere survives.
    #[serde(other)]
    Unknown,
}

/// One row of `GET /api/messages/unread`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadState {
    pub channel_id: Uuid,
    pub server_id: Option<Uuid>,
    pub read_message_id: Option<Uuid>,
    pub read_at: Option<Timestamp>,
    pub read_order: Option<i64>,
    pub membership_at: Timestamp,
    pub latest_order: Option<i64>,
    /// Capped at 100 by the server.
    pub unread_count: i64,
    pub mention_count: i64,
    #[serde(default)]
    pub level: NotificationLevel,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub muted_until: Option<Timestamp>,
    /// The flag of the channel's server setting (GEL-207): `@everyone` and
    /// `@here` alone are no mention.
    pub suppress_everyone: bool,
    /// The user has not confirmed the channel's or its server's content
    /// notice (GEL-264): its previews say nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub content_hidden: bool,
    /// The forum of a post (GEL-272), and its title. In one the account
    /// follows every unread reply counts as a mention.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forum_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub following: bool,
}

impl ReadState {
    /// A mute that holds at `now`; one whose end has passed is over.
    pub fn is_muted(&self, now: Timestamp) -> bool {
        self.muted && self.muted_until.is_none_or(|until| until > now)
    }

    /// The web's `badgeOf`: in a server channel unread is a dot and only
    /// mentions count; a DM counts every message. A mute takes the dot and
    /// a DM's plain count away, but mentions still count, in a DM too,
    /// unless the level is "nothing". The open conversation shows none.
    pub fn badge(&self, reading: Option<Uuid>, now: Timestamp) -> Badge {
        if reading == Some(self.channel_id) {
            return Badge::default();
        }
        let muted = self.is_muted(now);
        let none = self.level == NotificationLevel::None;
        let unread = self.unread_count.max(0);
        let mentions = if none { 0 } else { self.mention_count.max(0) };
        let dot = !muted && !none && unread > 0;
        if self.server_id.is_none() {
            return Badge {
                count: if none {
                    0
                } else if muted {
                    mentions
                } else {
                    unread
                },
                dot,
            };
        }
        Badge {
            count: mentions,
            dot,
        }
    }

    /// The web's `outsideBadgeOf`: what the conversation adds to the window
    /// title, the tray and the launcher's count. One on "Only @mentions"
    /// stays bold in its list, but adds no dot out there.
    pub fn outside_badge(&self, reading: Option<Uuid>, now: Timestamp) -> Badge {
        let badge = self.badge(reading, now);
        if self.level == NotificationLevel::Mentions {
            Badge {
                dot: false,
                ..badge
            }
        } else {
            badge
        }
    }

    /// Where this row stands: a row behind another describes an older state.
    pub fn position(&self) -> (Timestamp, Option<i64>, Option<i64>) {
        (self.membership_at, self.read_order, self.latest_order)
    }

    /// Takes a pushed read position unless it is behind ours (the web's
    /// `applyReadSync`); a `rewound` one is taken as it is (GEL-225).
    /// `Some(true)` = taken, but our row counted messages the push did not
    /// know yet, so the counts must be fetched again.
    pub fn apply_sync(&mut self, sync: &ReadSync) -> Option<bool> {
        let incoming = (sync.membership_at, sync.read_order, sync.latest_order);
        let current = (self.membership_at, self.read_order, self.latest_order);
        if incoming < current && !sync.rewound {
            return None;
        }
        let recount = self.latest_order > sync.latest_order;
        self.read_message_id = sync.read_message_id;
        self.read_at = sync.read_at;
        self.read_order = sync.read_order;
        self.membership_at = sync.membership_at;
        self.latest_order = sync.latest_order;
        self.unread_count = sync.unread_count;
        self.mention_count = sync.mention_count;
        Some(recount)
    }
}

/// What a sidebar entry shows: a number (mentions, DMs) or a plain dot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Badge {
    pub count: i64,
    pub dot: bool,
}

impl std::ops::Add for Badge {
    type Output = Badge;

    fn add(self, other: Badge) -> Badge {
        Badge {
            count: self.count + other.count,
            dot: self.dot || other.dot,
        }
    }
}

/// An element of the gateway's `rd` frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadSync {
    pub channel_id: Uuid,
    pub server_id: Option<Uuid>,
    pub read_message_id: Option<Uuid>,
    pub read_at: Option<Timestamp>,
    pub read_order: Option<i64>,
    pub membership_at: Timestamp,
    pub latest_order: Option<i64>,
    pub unread_count: i64,
    pub mention_count: i64,
    /// Set back on purpose ("Als ungelesen markieren", an undo; GEL-225):
    /// it may be behind the position held here. Absent means false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rewound: bool,
}

/// Who announces the account's messages, as the gateway's `nf` last said
/// (GEL-125, the web's `pwa/notifiers.ts`): the conversations some client of
/// the account shows in front, and whether a client that shows system
/// notifications itself is connected (this app counts too).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notifiers {
    pub front: Vec<Uuid>,
    pub native: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadScope {
    All,
    Dms,
}

/// A read position to put back (`PUT /messages/read-restore`, GEL-225):
/// the newest message up to `read_order`, `None` for no position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ReadPosition {
    pub channel_id: Uuid,
    pub read_order: Option<i64>,
}

/// What "Als gelesen markieren" marks: one conversation, a server's or a
/// category's (GEL-171) channels, or every conversation of a scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadTarget {
    Conversation(Uuid),
    Server(Uuid),
    Category(Uuid),
    /// The posts of a forum the user follows (GEL-272).
    Forum(Uuid),
    All(ReadScope),
}

// --------------------------------------------------- notification settings

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingScope {
    Server,
    Category,
    Channel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotificationSetting {
    pub scope: SettingScope,
    pub id: Uuid,
    /// `None` inherits.
    pub level: Option<NotificationLevel>,
    pub muted: bool,
    pub muted_until: Option<Timestamp>,
    /// A server's only (#616): push when someone starts a call there.
    pub voice: bool,
    /// A server's only (GEL-235): its Lives announced, or not, whatever
    /// the level. `None`: no choice of its own.
    pub live: Option<bool>,
    /// A server's only (GEL-207): `@everyone` and `@here` alone are no
    /// mention.
    pub suppress_everyone: bool,
}

/// `PUT …/notification-settings`; `level: None` + not muted = inherit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotificationSettingBody {
    pub level: Option<NotificationLevel>,
    pub muted: bool,
    /// 1..=527040, only with `muted`; absent mutes until turned back on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mute_minutes: Option<i64>,
    /// A server's only; absent leaves it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<bool>,
    /// A server's only (GEL-235); absent leaves it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    /// A server's only (GEL-207); absent leaves it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suppress_everyone: Option<bool>,
}

/// `GET /api/notification-privacy`: the account's choices for every
/// device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationPrivacy {
    pub hide_content: bool,
    /// Who hears about reactions to the account's messages (GEL-231).
    pub reactions: ReactionNotices,
    /// Lives are announced on servers without a choice of their own, at
    /// the level "all" (GEL-235).
    pub live_notices: bool,
}

impl Default for NotificationPrivacy {
    fn default() -> Self {
        Self {
            hide_content: false,
            reactions: ReactionNotices::default(),
            live_notices: true,
        }
    }
}

/// Where reactions to the account's own messages are announced (GEL-231).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReactionNotices {
    Off,
    /// In direct messages only.
    #[default]
    Dms,
    /// In direct messages and server channels.
    All,
}

/// How someone's typing looks to others (GEL-81): dots that bounce one
/// after the other, all three brightening together, or standing still.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TypingStyle {
    #[default]
    Dots,
    Pulse,
    Still,
}

impl TypingStyle {
    /// The style of a typing frame's `st`. Absent, or from a newer server
    /// and unknown here, it is the default.
    pub fn from_wire(st: Option<u8>) -> Self {
        match st {
            Some(1) => Self::Pulse,
            Some(2) => Self::Still,
            _ => Self::Dots,
        }
    }
}

/// `GET /api/me/display-settings`: how the account wants messages shown, on
/// every device (GEL-244).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DisplaySettings {
    /// GIFs and uploaded animated pictures play on their own.
    pub autoplay_gifs: bool,
    /// The cards under messages with links.
    pub link_previews: bool,
    /// The reactions under messages.
    pub reactions: bool,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            autoplay_gifs: true,
            link_previews: true,
            reactions: true,
        }
    }
}

/// `PUT /api/me/display-settings`: only what changes, so that a switch
/// another device just turned stays as it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoplay_gifs: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_previews: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reactions: Option<bool>,
}

impl DisplayChange {
    pub fn applied_to(self, before: DisplaySettings) -> DisplaySettings {
        DisplaySettings {
            autoplay_gifs: self.autoplay_gifs.unwrap_or(before.autoplay_gifs),
            link_previews: self.link_previews.unwrap_or(before.link_previews),
            reactions: self.reactions.unwrap_or(before.reactions),
        }
    }
}

/// `GET` and `PUT /api/me/typing-style`, both ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypingStyleBody {
    pub style: TypingStyle,
}

// ------------------------------------------------------ attachments, media

/// `POST /api/channels/{id}/attachments`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresignRequest {
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    /// Makes the file a voice message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<Voice>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Presigned {
    pub id: Uuid,
    /// Presigned MinIO URL, or `/api/attachments/{id}/upload` in proxy mode.
    pub upload_url: String,
    /// Send every one of these with the PUT.
    pub headers: BTreeMap<String, String>,
    pub expires_in: u64,
    pub attachment: Attachment,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaTicket {
    pub ticket: String,
    pub expires_in: u64,
    pub media_path: String,
    pub ice_servers: Vec<IceServer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IceServer {
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

// ---------------------------------------------------------------------- GIFs

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GifStatus {
    pub enabled: bool,
    pub provider: Option<String>,
}

/// The GIFs the account keeps, newest first, and how many it may keep.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GifFavourites {
    #[serde(deserialize_with = "lenient_list")]
    pub gifs: Vec<Gif>,
    pub max: usize,
}

impl GifFavourites {
    /// The favourite that is `gif`, from a search, a message or the list.
    pub fn kept(&self, gif: &Gif) -> Option<&Gif> {
        let find = |slug: &str| self.gifs.iter().find(|kept| kept.slug == slug);
        find(&gif.slug).or_else(|| find(base_slug(&gif.slug)))
    }

    pub fn full(&self) -> bool {
        self.gifs.len() >= self.max
    }
}

/// A GIF's lasting name, which messages and favourites have: Klipy's search
/// appends a token of its own (`hello-hi-662--kgmD1VZja`). As the server's
/// `klipy::base_slug`.
pub(crate) fn base_slug(slug: &str) -> &str {
    match slug.rsplit_once("--") {
        Some((base, token))
            if !base.is_empty()
                && !token.is_empty()
                && token.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            base
        }
        _ => slug,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GifPage {
    #[serde(deserialize_with = "lenient_list")]
    pub gifs: Vec<Gif>,
    pub next_page: Option<u32>,
}

// ----------------------------------------------------------------- directory

/// One of the backend's fixed languages (`directory/languages.rs`). The
/// name is its endonym, the same in every interface language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryLanguage {
    pub code: String,
    pub name: String,
    /// Listings the caller can see in this language.
    pub listings: i64,
}

/// One of the backend's fixed topics (GEL-168); its name is ours
/// (`gelabber_i18n::discovery::topic`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryTopic {
    pub key: String,
    /// Listings the caller can see on this topic.
    pub listings: i64,
}

/// `GET /api/directory`. Off, `languages` and `topics` are empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectoryStatus {
    pub enabled: bool,
    #[serde(deserialize_with = "lenient_list")]
    pub languages: Vec<DirectoryLanguage>,
    #[serde(deserialize_with = "lenient_list")]
    pub topics: Vec<DirectoryTopic>,
}

/// How a listed server is joined from the directory. Invites work either
/// way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JoinMode {
    Open,
    /// "Beitritt anfragen": the owner or a moderator answers.
    Request,
}

/// The caller's own request to join a listed server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RequestState {
    Pending,
    /// Only while the 7-day cooldown lasts.
    Declined,
}

/// A listed server as anyone signed in sees it: no owner, no channels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    pub server_id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    pub description: String,
    pub language: String,
    pub topic: String,
    pub member_count: i64,
    pub join_mode: JoinMode,
    /// The server's question to who asks to join, and whether it wants a
    /// message (GEL-150).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_prompt: Option<String>,
    pub message_required: bool,
    /// The caller is a member already.
    pub member: bool,
    pub request: Option<RequestState>,
    /// While `request` is `declined`: when the caller may ask again.
    #[serde(default)]
    pub retry_at: Option<Timestamp>,
}

/// `GET /api/directory/listings`: 30 at a time, `next_offset` `None` on
/// the last page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListingPage {
    #[serde(deserialize_with = "lenient_list")]
    pub listings: Vec<Listing>,
    pub next_offset: Option<u32>,
}

/// `GET`/`PUT /api/servers/{id}/listing`: the owner's form, as every
/// member may read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListingSettings {
    pub listed: bool,
    pub description: String,
    /// `None` until the owner first saved the form.
    pub language: Option<String>,
    /// `None` until a server that was never listed picks one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    pub join_mode: JoinMode,
    /// The operator took the server out of the directory.
    pub delisted: bool,
    /// The first time the owner listed it.
    pub listed_at: Option<Timestamp>,
    /// Why and until when, while `delisted`, for the owner and
    /// `manage_server` only (GEL-176).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delisting: Option<Measure>,
    /// The server tag (GEL-98).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_emoji: Option<String>,
    /// The question to who asks to join (GEL-150).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_prompt: Option<String>,
    /// Whether a request needs a message.
    pub message_required: bool,
    /// An 18+ server cannot be listed (GEL-264).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adult: bool,
}

/// `PUT /api/servers/{id}/listing`: `listed`, `description`, `language` and
/// `join_mode` are required, and `topic` while `listed`. What else is left out stays; an empty tag or question clears it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListingSettingsBody {
    pub listed: bool,
    pub description: String,
    pub language: String,
    /// Empty for none.
    pub topic: String,
    pub join_mode: JoinMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_emoji: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_required: Option<bool>,
}

/// `POST /api/directory/listings/{id}/request`: `201` new, `200` when it
/// was pending already.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestAnswer {
    pub request: RequestState,
}

/// One of the account's own requests to join
/// (`GET /api/users/me/join-requests`, GEL-150), also while the server is
/// not listed.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct OwnJoinRequest {
    pub server_id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    pub state: RequestState,
    pub created_at: Timestamp,
    /// While `state` is `declined`: when the account may ask again.
    pub retry_at: Option<Timestamp>,
}

/// The account's request to join a server was declined (`jd`, GEL-150).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinDecline {
    pub server: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    /// When the account may ask again.
    pub retry_at: Timestamp,
}

/// A pending request in a server's queue (`GET …/join-requests`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinRequest {
    pub user_id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    pub message: String,
    pub created_at: Timestamp,
    /// The invite link the request came through (GEL-153).
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub invite: Option<RequestInvite>,
}

/// The link of a request, and who made it: `None` once their account is
/// gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestInvite {
    pub code: String,
    pub by: Option<Inviter>,
}

/// New requests to join a server (`jq` with `w`, GEL-146), at most one
/// notice per server in a few minutes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JoinRequestNotice {
    /// How many are new.
    pub n: u32,
    /// Who asked, when it is one person.
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub u: Option<FriendPerson>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinDecision {
    Accepted,
    Declined,
}

/// A request to join that was answered in the last 30 days (GEL-146).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DecidedJoinRequest {
    pub id: i64,
    pub user: AuditPerson,
    pub decision: JoinDecision,
    /// Who answered; `None` once their account is gone.
    pub by: Option<AuditPerson>,
    pub decided_at: Timestamp,
}

/// `GET …/join-requests/history`: a page, newest first; `next` is the
/// `before` of the following one.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct JoinHistoryPage {
    #[serde(deserialize_with = "lenient_list")]
    pub entries: Vec<DecidedJoinRequest>,
    pub next: Option<i64>,
}

/// The reasons of a report: operator's `POST /api/servers/{id}/reports`,
/// `/api/messages/{id}/reports` and `/api/users/{id}/reports`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportReason {
    Spam,
    Harassment,
    Sexual,
    Illegal,
    /// Needs `details`.
    Other,
}

/// The body of every report route.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportBody {
    pub reason: ReportReason,
    /// Required for [`ReportReason::Other`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// For a person only: the server they are reported from, whose values
    /// the report keeps too (GEL-94).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<Uuid>,
}

/// The answer of a report: `201` new, `200` the reporter's open one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportFiled {
    pub id: Uuid,
    pub created_at: Timestamp,
}

/// An id and a name: a flag's reporter, a snapshot's server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub id: Uuid,
    pub name: String,
}

/// The channel of a message snapshot; a DM's has no name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotChannel {
    pub id: Uuid,
    #[serde(default)]
    pub name: Option<String>,
}

/// A reported or flagged message as the reporter read it (GEL-131): it
/// outlives edits and the message's deletion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageSnapshot {
    pub message_id: Uuid,
    pub author: Author,
    /// The text, mentions as names.
    pub content: String,
    /// The file names, in order.
    #[serde(default)]
    pub attachments: Vec<String>,
    pub created_at: Timestamp,
    #[serde(default)]
    pub edited_at: Option<Timestamp>,
    #[serde(default)]
    pub server: Option<Named>,
    pub channel: SnapshotChannel,
}

/// An open flag of a message to the server's moderators (GEL-136).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flag {
    pub id: Uuid,
    pub message_id: Uuid,
    pub channel_id: Uuid,
    /// `None` once the reporter's account is gone.
    #[serde(default)]
    pub reporter: Option<Named>,
    pub reason: ReportReason,
    #[serde(default)]
    pub details: String,
    pub created_at: Timestamp,
    /// The message is still there: "Zur Nachricht" leads to it.
    pub message_exists: bool,
    pub snapshot: MessageSnapshot,
}

/// `GET /api/servers/{id}/flags`: the open flags, oldest first, at most
/// 100; `total` counts all of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlagList {
    pub total: i64,
    pub flags: Vec<Flag>,
}

/// What a handled report was about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportTargetKind {
    Server,
    Message,
    Account,
    /// A kind a later server adds: named as a server is.
    #[serde(other)]
    Other,
}

/// The reporter's notice that a report was handled (GEL-136), from
/// `GET /api/report-notices` and the frame `rh`. It names no outcome.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReportNotice {
    pub id: Uuid,
    pub target_kind: ReportTargetKind,
    pub target_name: String,
    pub created_at: Timestamp,
}

impl ReportNotice {
    /// "Deine Meldung zu {name} wurde bearbeitet." in the current language.
    pub fn text(&self) -> String {
        use gelabber_i18n::discovery as texts;
        match self.target_kind {
            ReportTargetKind::Message => texts::notice_message(&self.target_name),
            _ => texts::notice_named(&self.target_name),
        }
    }
}

// ------------------------------------------------------------------- account

/// The app or browser of a session (`auth/device.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceClient {
    Desktop,
    Firefox,
    Chrome,
    Edge,
    Safari,
    Browser,
    #[serde(other)]
    Unknown,
}

/// The system of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceOs {
    Linux,
    Windows,
    Macos,
    Android,
    Ios,
    #[serde(other)]
    Other,
}

/// One live session of the account (`GET /api/auth/sessions`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceSession {
    pub id: Uuid,
    pub client: DeviceClient,
    pub os: DeviceOs,
    /// "133" of a browser, "0.22" of this app; `None` when the server does
    /// not know it.
    pub version: Option<String>,
    pub created_at: Timestamp,
    /// Moves with the session's renewal: right to the day, not the minute.
    pub last_used_at: Timestamp,
    /// The session of this app.
    pub current: bool,
    /// A device the account did not use before, for a day after its sign-in.
    pub new: bool,
}

#[derive(Deserialize)]
pub(crate) struct DeviceSessions {
    pub sessions: Lenient<DeviceSession>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportState {
    Pending,
    Running,
    Ready,
    Failed,
}

/// What an archive contains (GEL-331), the body of `POST /api/me/export`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportOptions {
    pub account: bool,
    pub messages: bool,
    pub files: bool,
    pub servers: bool,
}

/// Everything, as the dialog starts.
impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            account: true,
            messages: true,
            files: true,
            servers: true,
        }
    }
}

impl ExportOptions {
    pub fn is_empty(self) -> bool {
        !(self.account || self.messages || self.files || self.servers)
    }
}

/// Why an export is `failed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFailure {
    TooLarge,
    /// Anything else, a reason a later server adds included.
    #[serde(other)]
    Internal,
}

/// The account's one data export (`ExportView`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportView {
    pub state: ExportState,
    pub requested_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    pub expires_at: Option<Timestamp>,
    pub size_bytes: Option<u64>,
    pub options: ExportOptions,
    pub failure: Option<ExportFailure>,
    /// From when on a new one can be requested, while this one is ready.
    pub can_request_at: Option<Timestamp>,
}

impl ExportView {
    /// The name the server gives the archive (`Content-Disposition`), for
    /// the save dialog: the UTC day it was finished.
    pub fn file_name(&self) -> String {
        let day = self.finished_at.unwrap_or(self.requested_at);
        format!("gelabber-export-{}.zip", day.format("%Y-%m-%d"))
    }
}

/// `GET`/`POST /api/me/export`: the export, if any, whether a mail
/// announces it when ready, and the largest archive the server builds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportStatus {
    pub export: Option<ExportView>,
    pub mail: bool,
    pub max_bytes: u64,
}

impl ExportStatus {
    /// Pending or running: the page asks again every 10 s
    /// ([`EXPORT_POLL`]).
    pub fn building(&self) -> bool {
        matches!(
            self.export.as_ref().map(|e| e.state),
            Some(ExportState::Pending | ExportState::Running)
        )
    }
}

/// An upload the account's picture had before (GEL-332), from
/// `GET /api/me/avatars`: newest first, at most six. Only its owner can
/// load `url`; `file` names it for `PUT /api/me/avatar/{file}` and
/// `DELETE /api/me/avatars/{file}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecentAvatar {
    pub file: Uuid,
    pub url: String,
    pub replaced_at: Timestamp,
}

/// `GET /api/me/upload-quota` (GEL-227): the bytes uploaded on this UTC
/// day (reserved and stored, deleted files included), the daily limit
/// (`None`: no limit) and the next UTC midnight, when it starts again.
/// Also the largest file and message in bytes (GEL-614).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UploadQuota {
    pub used: u64,
    pub limit: Option<u64>,
    pub resets_at: Timestamp,
    pub file_max: u64,
    pub message_max: u64,
}

impl UploadQuota {
    pub fn attachment_limits(&self) -> AttachmentLimits {
        AttachmentLimits {
            file: self.file_max,
            message: self.message_max,
        }
    }
}

/// The largest file and the largest message, all its files together, in
/// bytes: the server's `API_ATTACHMENT_MAX_MB` (GEL-614), named in
/// [`UploadQuota`] (web messages/rules.ts `AttachmentLimits`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachmentLimits {
    pub file: u64,
    pub message: u64,
}

impl AttachmentLimits {
    /// The most a server lets an operator set (the API's
    /// `AttachmentLimits::FILE_MB_MAX`).
    pub const FILE_CEILING: u64 = 1024 * 1024 * 1024;
}

/// Without the setting, and until the server has named its own.
impl Default for AttachmentLimits {
    fn default() -> Self {
        Self {
            file: 25 * 1024 * 1024,
            message: 100 * 1024 * 1024,
        }
    }
}

/// How often the page reads a building export again (web `EXPORT_POLL_MS`).
pub const EXPORT_POLL: std::time::Duration = std::time::Duration::from_secs(10);

/// The download of the ready archive, under `/api`.
pub const EXPORT_DOWNLOAD_PATH: &str = "/api/me/export/download";

/// How the person confirms deleting the account: the password, or the
/// account's address when it has none (it signs in only through a
/// provider). Serialises as `{"password": …}` or `{"email": …}`.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeleteConfirmation {
    Password(String),
    Email(String),
}

impl std::fmt::Debug for DeleteConfirmation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Password(_) => f.write_str("Password(<redacted>)"),
            Self::Email(email) => f.debug_tuple("Email").field(email).finish(),
        }
    }
}

/// A server the account still owns, as `409 owns_servers` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedServer {
    pub id: Uuid,
    pub name: String,
    /// Absent in rows taken from the server list, which has no count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_count: Option<i64>,
}

/// `GET /api/me/deletion` (GEL-291): how long a deletion confirmed now
/// waits. Until `due_at` the account is only deactivated, and signing in
/// restores it; with `grace_days` 0 it goes at once and `due_at` is
/// `None`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletionTerms {
    pub grace_days: u32,
    #[serde(default)]
    pub due_at: Option<Timestamp>,
}

/// What a deletion of the account chose (GEL-291).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deletion {
    /// The messages stay for others, without the name (`keep_messages`).
    pub keep_messages: bool,
    /// When it is carried out, as [`DeletionTerms::due_at`] said; `None`
    /// at once. Not sent: the login page names it.
    pub due: Option<Timestamp>,
}

/// What `DELETE /api/me` or `POST /api/me/deactivate` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountClosing {
    /// The account is deleted or deactivated, and this session ended.
    Done,
    /// `409 owns_servers`: these servers have to be handed over or deleted
    /// first.
    OwnsServers(Vec<OwnedServer>),
}

// ------------------------------------------------------------------ feedback

/// `GET /api/feedback/status` (#542). Off, `unread` is 0; without an
/// answer the interface counts it as off ([`FeedbackStatus::OFF`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackStatus {
    pub enabled: bool,
    /// The caller's entries with an operator reply they have not seen.
    #[serde(default)]
    pub unread: u32,
}

impl FeedbackStatus {
    pub const OFF: Self = Self {
        enabled: false,
        unread: 0,
    };
}

// ------------------------------------------------------------------ operator

/// What waits for the operators in `GET /api/operator` (GEL-172). The
/// overview has more; only these two are read, which servers one minor
/// version older send too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct OperatorCounts {
    pub open_reports: i64,
    pub open_feedback: i64,
}

impl OperatorCounts {
    /// Open reports and open feedback entries together.
    pub fn open(self) -> i64 {
        self.open_reports + self.open_feedback
    }
}

/// Idee, Problem or Lob.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeedbackKind {
    Idea,
    Problem,
    Praise,
}

impl FeedbackKind {
    /// In the order of the dialog's chips (web `FEEDBACK_KINDS`).
    pub const ALL: [FeedbackKind; 3] = [Self::Idea, Self::Problem, Self::Praise];
}

/// Which client sent an entry; `form` is the public form's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeedbackClient {
    Web,
    Desktop,
    Form,
}

/// The longest `page` the API takes (web `PAGE_MAX`).
pub const FEEDBACK_PAGE_MAX: usize = 300;
/// The longest text of an entry or a reply, in characters.
pub const FEEDBACK_TEXT_MAX: usize = 4000;
/// The API's `IMAGE_MAX_BYTES`: 5 MiB.
pub const FEEDBACK_IMAGE_MAX_BYTES: usize = 5 * 1024 * 1024;

/// What a client sends along with an entry, and nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackContext {
    /// `desktop` from this app.
    pub client: FeedbackClient,
    pub os: DeviceOs,
    pub app_version: String,
    /// `de` or `en`.
    pub locale: String,
    /// The path, without query and fragment, at most
    /// [`FEEDBACK_PAGE_MAX`] characters.
    pub page: String,
}

impl FeedbackContext {
    /// What this app sends along from the route `path` it shows, in the
    /// interface's language right now.
    pub fn desktop(path: &str) -> Self {
        Self {
            client: FeedbackClient::Desktop,
            os: DeviceOs::THIS_BUILD,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            locale: gelabber_i18n::get().as_str().to_owned(),
            page: feedback_page(path),
        }
    }
}

/// A path without query and fragment, cut to what the API takes (web
/// `feedbackPage`); anything that is not a path is `/`.
pub fn feedback_page(path: &str) -> String {
    let bare = path.split(['?', '#']).next().unwrap_or_default();
    let page = if bare.starts_with('/') && !bare.starts_with("//") {
        bare
    } else {
        "/"
    };
    page.chars().take(FEEDBACK_PAGE_MAX).collect()
}

impl DeviceOs {
    /// The system this build is for, as `USER_AGENT` names it.
    pub const THIS_BUILD: Self = if cfg!(target_os = "windows") {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::Macos
    } else {
        Self::Linux
    };
}

/// The context as an entry carries it back: `os`, `app_version` and
/// `page` are `null` only for the public form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackEntryContext {
    pub client: FeedbackClient,
    #[serde(default)]
    pub os: Option<DeviceOs>,
    #[serde(default)]
    pub app_version: Option<String>,
    pub locale: String,
    #[serde(default)]
    pub page: Option<String>,
}

/// An entry's image, read through its own route ([`FeedbackImage::url`]
/// is under `/api`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackImage {
    pub url: String,
    pub content_type: String,
    pub size: u64,
}

/// Who wrote a message. Operators stay unnamed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeedbackAuthor {
    You,
    Operators,
}

/// One message of a thread.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackMessage {
    pub id: Uuid,
    pub from: FeedbackAuthor,
    pub text: String,
    pub created_at: Timestamp,
    /// An operator reply the person had not seen when the list was read.
    #[serde(default)]
    pub new: bool,
}

/// Whether the operators still work on an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeedbackState {
    Open,
    Done,
}

/// An entry as its sender sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackEntry {
    pub id: Uuid,
    pub kind: FeedbackKind,
    pub status: FeedbackState,
    pub text: String,
    pub created_at: Timestamp,
    pub last_activity_at: Timestamp,
    #[serde(default)]
    pub image: Option<FeedbackImage>,
    pub context: FeedbackEntryContext,
    #[serde(default)]
    pub unread: bool,
    #[serde(default, deserialize_with = "lenient_vec")]
    pub messages: Vec<FeedbackMessage>,
}

/// `GET /api/feedback?offset=`: [`FEEDBACK_PAGE_SIZE`] entries a page,
/// latest activity first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackPage {
    #[serde(deserialize_with = "lenient_list")]
    pub entries: Vec<FeedbackEntry>,
    pub total: u64,
}

/// Entries per page of `GET /api/feedback`.
pub const FEEDBACK_PAGE_SIZE: u32 = 20;

/// `POST /api/feedback`. `image` is the id of a staged upload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewFeedback {
    pub kind: FeedbackKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Uuid>,
    pub context: FeedbackContext,
    /// The last call's measurements, as the person saw them (GEL-190).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<serde_json::Value>,
}

/// `POST /api/feedback/images`: the staged upload's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageStaged {
    pub image: Uuid,
}

// ----------------------------------------------------------- operator notice

/// What an operator's notice announces (GEL-308).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    Maintenance,
    Outage,
}

/// The notice an operator published for everyone signed in (GEL-308).
/// Changing it publishes a new one with a new id, so a dismissal holds
/// for one version of the text. The texts are plain text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperatorNotice {
    pub id: Uuid,
    pub kind: NoticeKind,
    pub text_de: String,
    pub text_en: String,
    pub starts_at: Option<Timestamp>,
    pub ends_at: Option<Timestamp>,
    pub published_at: Timestamp,
}

impl OperatorNotice {
    /// The text in `locale`.
    pub fn text(&self, locale: gelabber_i18n::Locale) -> &str {
        match locale {
            gelabber_i18n::Locale::De => &self.text_de,
            gelabber_i18n::Locale::En => &self.text_en,
        }
    }

    /// Whether its end has come by `now`; the server stops sending it
    /// then, and a client that still holds it hides it.
    pub fn ended(&self, now: Timestamp) -> bool {
        self.ends_at.is_some_and(|end| end <= now)
    }
}

/// `GET /api/notice`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoticeAnswer {
    pub notice: Option<OperatorNotice>,
}

// --------------------------------------------------------- operator messages

/// One official message from the operators to this account (GEL-191). It
/// never says which operator sent it. The content is message Markdown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperatorMessage {
    pub id: Uuid,
    pub content: String,
    pub created_at: Timestamp,
    pub read: bool,
}

/// `GET /api/me/operator-messages` (GEL-191): the read-only conversation
/// "{instance} (Operator)", its latest 100 messages oldest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperatorMessages {
    /// The instance's host, which names the conversation.
    pub instance: String,
    /// `API_OPERATOR_CONTACT` as the server has it: `mailto:…` or
    /// `https://…`; see [`Self::contact`].
    #[serde(rename = "contact")]
    pub contact_raw: Option<String>,
    pub unread: i64,
    pub messages: Vec<OperatorMessage>,
}

/// How the conversation's reader reaches the operators.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OperatorContact {
    /// "Reply by email": a `mailto:` address.
    Mail(String),
    /// "Contact the operators": an `https` page.
    Page(String),
}

impl OperatorMessages {
    /// The way to the operators: a `mailto:` address or an `https` page;
    /// anything else offers none.
    pub fn contact(&self) -> Option<OperatorContact> {
        let raw = self.contact_raw.as_deref()?.trim();
        let parsed = url::Url::parse(raw).ok()?;
        match parsed.scheme() {
            "mailto" if parsed.path().contains('@') => Some(OperatorContact::Mail(raw.to_owned())),
            "https" if parsed.host_str().is_some() => Some(OperatorContact::Page(raw.to_owned())),
            _ => None,
        }
    }

    /// All of them read, as `PUT /api/me/operator-messages/read` leaves
    /// them.
    pub fn mark_read(&mut self) {
        self.unread = 0;
        for message in &mut self.messages {
            message.read = true;
        }
    }
}

/// Someone reacted to one of the account's messages (`rx`, GEL-231). The
/// server sends it once per message in ten minutes, after its own checks:
/// the account's choice, blocks, access and mutes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReactionNotice {
    pub message: Uuid,
    pub channel: Uuid,
    /// None in a direct message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<Uuid>,
    /// The emoji just added.
    pub emoji: String,
    /// Who added it.
    pub from: Author,
    /// Others besides `from` with a reaction on the message.
    pub others: u32,
    /// The message as a push previews it, in the account's language.
    pub excerpt: String,
    pub at: Timestamp,
}

/// A reminder of a saved message is due (`bm`, GEL-120). The server sends
/// it once, after checking that the account still reads the message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReminderNotice {
    /// This reminder's own; its push has the same tag.
    pub id: Uuid,
    pub message: Uuid,
    pub channel: Uuid,
    /// None in a direct message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<Uuid>,
    /// `channel` is a voice channel: its chat has the message.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub voice_chat: bool,
    /// Who wrote the message.
    pub from: Author,
    /// The message as a push previews it, in the account's language.
    pub excerpt: String,
    pub at: Timestamp,
}

/// Someone named on an event (GEL-280).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventPerson {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

/// What a server plans in one of its voice channels (GEL-280), as
/// `GET /api/servers/{id}/events` lists it. Whoever sees the channel sees
/// the event; one that is over is gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEvent {
    pub id: Uuid,
    pub server_id: Uuid,
    pub channel_id: Uuid,
    pub title: String,
    /// Empty without one.
    pub description: String,
    pub starts_at: Timestamp,
    pub ends_at: Option<Timestamp>,
    /// `None` once that account is deleted.
    pub creator: Option<EventPerson>,
    /// The account may change and cancel it.
    pub editable: bool,
    pub going: bool,
    pub going_count: u64,
    /// The first few people going.
    pub people: Vec<EventPerson>,
}

impl ServerEvent {
    /// When it is over: at its end, or two hours after the start without
    /// one (`OPEN_END` in backend/api/src/servers/events.rs).
    pub fn over_at(&self) -> Timestamp {
        self.ends_at
            .unwrap_or(self.starts_at + chrono::Duration::hours(2))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEvents {
    #[serde(deserialize_with = "lenient_list")]
    pub events: Vec<ServerEvent>,
}

/// An event as its dialog sends it: the whole of it, also for a change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EventPlan {
    pub title: String,
    pub description: String,
    pub channel_id: Uuid,
    pub starts_at: Timestamp,
    pub ends_at: Option<Timestamp>,
}

/// What happened to an event the account is going to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventNews {
    Started,
    /// Its start did; the title, text and place change without a notice.
    Moved,
    Cancelled,
}

/// News of an event the account is going to (`ev`, GEL-280).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventNotice {
    /// This notice's own; its push has the same tag.
    pub id: Uuid,
    pub k: EventNews,
    pub event: Uuid,
    pub server: Uuid,
    /// Its voice channel, and that one's name in `voice`.
    pub channel: Uuid,
    pub title: String,
    pub server_name: String,
    pub voice: String,
    pub starts_at: Timestamp,
    pub at: Timestamp,
    /// Only the popup: the account is on "Nicht stören" or muted the server.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub q: bool,
}

/// Someone in a voice channel rings the account (`rg`, GEL-202).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RingNotice {
    /// The ring's own; its push carries the same.
    pub id: Uuid,
    pub at: Timestamp,
    /// Who rings.
    pub u: Author,
    /// The notice comes alone, with no sound and no system notification:
    /// the account is on "Nicht stören" or muted the server.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub q: bool,
}

/// A member who can be rung into a voice channel, as
/// `GET /api/channels/{id}/ring` lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RingCandidate {
    pub user_id: Uuid,
    /// The account rang them less than two minutes ago: the seconds until
    /// it can again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
}

/// A new official message as the gateway frame `om` carries it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OperatorMessageArrived {
    pub id: Uuid,
    pub content: String,
    pub created_at: Timestamp,
}

/// What a friend or message request frame (`fr`, `mr`) says happened
/// (GEL-242). One this client cannot read, an unknown `k` among them,
/// reads as no notice: the frame still reloads its list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RequestNotice {
    pub k: RequestEvent,
    /// Who asked, or who accepted.
    pub u: FriendPerson,
    /// The message request's DM (`mr` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestEvent {
    /// `u` asked the account.
    Incoming,
    /// `u` accepted the account's request.
    Accepted,
}

// ------------------------------------------------------------------ gateway

/// Presence as the gateway spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PresenceStatus {
    #[serde(rename = "i")]
    Idle,
    /// Do not disturb, set by hand (#590).
    #[serde(rename = "d")]
    Dnd,
    #[serde(rename = "x")]
    Offline,
    /// Also a status this client does not know: connected all the same
    /// (`other` must come last).
    #[serde(rename = "o", other)]
    Online,
}

/// The presence an account sets by hand (#590), for all its devices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresenceMode {
    Idle,
    Dnd,
    Invisible,
    /// Online while used, away after a while without input. Also a mode
    /// this client does not know (`other` must come last).
    #[default]
    #[serde(other)]
    Auto,
}

impl PresenceMode {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Idle, Self::Dnd, Self::Invisible];
}

/// How long a manual mode lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModeDuration {
    #[serde(rename = "15m")]
    QuarterHour,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "3h")]
    ThreeHours,
    #[serde(rename = "8h")]
    EightHours,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "3d")]
    ThreeDays,
    #[serde(rename = "forever")]
    Forever,
}

impl ModeDuration {
    /// The lengths a mute offers (GEL-199), in its order.
    pub const ALL: [Self; 7] = [
        Self::QuarterHour,
        Self::Hour,
        Self::ThreeHours,
        Self::EightHours,
        Self::Day,
        Self::ThreeDays,
        Self::Forever,
    ];

    /// How many minutes it lasts; none until changed.
    pub const fn minutes(self) -> Option<i64> {
        Some(match self {
            Self::QuarterHour => 15,
            Self::Hour => 60,
            Self::ThreeHours => 3 * 60,
            Self::EightHours => 8 * 60,
            Self::Day => 24 * 60,
            Self::ThreeDays => 3 * 24 * 60,
            Self::Forever => return None,
        })
    }

    /// Its end from `now`; none until changed.
    pub fn until(self, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        Some(now + chrono::Duration::minutes(self.minutes()?))
    }
}

/// `GET`/`PUT /api/me/presence`: the mode and when it ends (none: until
/// changed, always none for automatic).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeState {
    #[serde(default)]
    pub mode: PresenceMode,
    #[serde(default)]
    pub until: Option<DateTime<Utc>>,
}

impl ModeState {
    /// The mode in effect at `now`: an end that passed is automatic.
    pub fn at(&self, now: DateTime<Utc>) -> PresenceMode {
        match self.until {
            Some(until) if until <= now => PresenceMode::Auto,
            _ => self.mode,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PresenceEntry {
    pub u: Uuid,
    pub st: PresenceStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    C,
    E,
    D,
    /// A kind this client does not know: sequenced, applied as nothing.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SigKind {
    /// Join.
    J,
    /// Leave.
    L,
    /// Publish a track.
    P,
    /// Unpublish a track.
    U,
    /// Mute flag.
    M,
    /// Deafen flag.
    D,
    /// Occupancy snapshot (server only).
    R,
    /// Watch a Live (`o` its owner); from the server, the full set of
    /// owners the user watches in that channel (`w`).
    W,
    /// Muted by a moderator (GEL-145, server only): `on` for `u` in `s`.
    Sm,
    /// Deafened by a moderator (GEL-145, server only): `on` for `u` in `s`.
    Sd,
    /// Take `seat` in the room view (GEL-205); from the server, where `u`
    /// sits now.
    Seat,
    /// What limits the own Live (GEL-226); from the server, what limits
    /// `u`'s in the own call. Without `r` nothing does.
    Q,
    /// A kind this client does not know.
    #[serde(other)]
    Unknown,
}

/// What limits the picture of a Live at its owner (GEL-226).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveLimit {
    /// The upload.
    Bw,
    /// The device.
    Cpu,
}

/// Microphone, camera, screen (a Live) and the screen's audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    A,
    V,
    S,
    Sa,
}

/// One occupant in a `sig` `r` snapshot; `s` = publishes a screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoiceEntry {
    pub u: Uuid,
    pub c: Uuid,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub m: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub d: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub s: bool,
    /// With `s`: when the Live began (ms since the epoch); Lives stand in
    /// this order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ls: Option<u64>,
    /// Muted by a moderator (GEL-145).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sm: bool,
    /// Deafened by a moderator (GEL-145).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sd: bool,
    /// The camera is on (GEL-165).
    #[serde(default)]
    pub v: bool,
    /// Their seat in the room view, from 0 (GEL-205). None when all are
    /// taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<u8>,
}

/// The call in an occupied voice channel (GEL-162), in a `sig` `r` snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CallEntry {
    pub c: Uuid,
    /// When it began, on the server's clock (ms since the epoch); none when
    /// the server lost it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// The status line the people there set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

/// The longest status of a voice channel (GEL-162), in characters.
pub const VOICE_STATUS_MAX: usize = 100;

/// The reason (`r`) of an `err` that refuses a [`ClientFrame::VoiceStatus`]:
/// the seat is not concerned.
pub const VOICE_STATUS: &str = "voice_status";

/// The reason (`r`) of an `err` that refuses a [`SigKind::Seat`]: being in
/// the call is not concerned.
pub const VOICE_SEAT: &str = "voice_seat";

/// The reason (`r`) of an `err` that refuses a [`ClientFrame::Whiteboard`]:
/// no subscription is concerned.
pub const WHITEBOARD: &str = "whiteboard";

/// Frames the client sends on `/ws` (`gateway/protocol.rs` `ClientFrame`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum ClientFrame {
    #[serde(rename = "h")]
    Heartbeat,
    #[serde(rename = "s")]
    Subscribe {
        s: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ep: Option<Uuid>,
    },
    #[serde(rename = "u")]
    Unsubscribe {
        s: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
    },
    #[serde(rename = "sig")]
    Sig {
        t: SigKind,
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        k: Option<TrackKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<bool>,
        /// The owner of the Live a `w` watches.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        o: Option<Uuid>,
        /// On a join: "Hierher holen" (GEL-304), the account's other devices
        /// lose their seats. Only the one join the person asked for says it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        x: bool,
        /// On a join into a conversation's call: "Anrufen" (GEL-322), the
        /// others are rung. Like `x` only on the join the person asked for.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        ring: bool,
        /// With [`SigKind::Seat`]: the seat to take in the room view.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seat: Option<u8>,
        /// With [`SigKind::Q`]: what limits the own Live, or nothing.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        r: Option<LiveLimit>,
    },
    /// In front or not; `c` the conversation shown there, `n` that this app
    /// shows system notifications itself (GEL-125).
    #[serde(rename = "f")]
    Focus {
        on: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        n: bool,
    },
    #[serde(rename = "p")]
    Presence {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        st: Option<PresenceStatus>,
        /// Input or speech on this device in the last seconds (GEL-198).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        a: Option<bool>,
    },
    #[serde(rename = "y")]
    Typing { s: Uuid, c: Uuid, on: bool },
    /// The status of a voice channel (GEL-162); without text it is cleared.
    #[serde(rename = "vst")]
    VoiceStatus {
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// Opens or closes the server's whiteboard (GEL-284).
    #[serde(rename = "wb")]
    Whiteboard { s: Uuid, on: bool },
    /// The own pointer on the open whiteboard, in board units.
    #[serde(rename = "wbc")]
    WhiteboardCursor { s: Uuid, x: i32, y: i32 },
}

/// Frames the server sends on `/ws`. Unknown ops decode as `Unknown`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum ServerFrame {
    #[serde(rename = "h")]
    Heartbeat,
    #[serde(rename = "ok")]
    Ok {
        s: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
        n: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ep: Option<Uuid>,
        /// The server's version, from v0.15 (GEL-283).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        v: Option<String>,
    },
    #[serde(rename = "e")]
    Event(EventFrame),
    #[serde(rename = "gap")]
    Gap {
        s: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ep: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
    },
    #[serde(rename = "resync")]
    Resync,
    #[serde(rename = "dm")]
    Dm { c: Uuid },
    /// The group `c` was created, renamed, joined or left (GEL-311): the
    /// user reads it again; gone, the user is no longer a member.
    #[serde(rename = "group")]
    Group { c: Uuid },
    #[serde(rename = "sig")]
    Sig(SigFrame),
    #[serde(rename = "err")]
    Err {
        e: String,
        /// Why, where `e` alone does not say: [`CHANNEL_FULL`],
        /// [`RULES_NOT_ACCEPTED`],
        /// [`VOICE_STATUS`], [`VOICE_SEAT`], [`WHITEBOARD`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        r: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        s: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
    },
    /// The status of voice channel `c` changed (GEL-162); none without text.
    #[serde(rename = "vst")]
    VoiceStatus {
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// The Live of `u` in voice channel `c` has the preview picture `n`
    /// (GEL-222), higher each time; without `n` none any more.
    #[serde(rename = "lp")]
    LivePreview {
        s: Uuid,
        c: Uuid,
        u: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<u64>,
    },
    /// The open whiteboard of `s` is at revision `n` (GEL-284): it opened
    /// (`on`), an element is new, back or changed (`set`), one is gone
    /// (`del`), or everything is (`reset`).
    #[serde(rename = "wb")]
    Whiteboard {
        s: Uuid,
        n: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        on: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        set: Option<BoardElement>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        del: Option<Uuid>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reset: bool,
    },
    /// Where the pointer of `u` is on the whiteboard; without a place it
    /// is gone.
    #[serde(rename = "wbc")]
    WhiteboardCursor {
        s: Uuid,
        u: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<i32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<i32>,
    },
    #[serde(rename = "p")]
    Presence {
        s: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        u: Option<Uuid>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        st: Option<PresenceStatus>,
        #[serde(
            default,
            deserialize_with = "lenient_opt_list",
            skip_serializing_if = "Option::is_none"
        )]
        snap: Option<Vec<PresenceEntry>>,
    },
    #[serde(rename = "y")]
    Typing {
        s: Uuid,
        c: Uuid,
        u: Uuid,
        on: bool,
        /// The typist's style ([`TypingStyle::from_wire`]), absent for the
        /// default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        st: Option<u8>,
    },
    /// The message `m` of `c` was pinned, or its pin taken away (GEL-116):
    /// fetch the channel's pins.
    #[serde(rename = "pin")]
    Pin { s: Uuid, c: Uuid, m: Uuid, on: bool },
    #[serde(rename = "ns")]
    NotificationSettings,
    /// Another device changed how messages are shown (GEL-244): fetch it.
    #[serde(rename = "ds")]
    DisplaySettings,
    #[serde(rename = "rd")]
    Read {
        #[serde(deserialize_with = "lenient_list")]
        d: Vec<ReadSync>,
    },
    /// The account's language changed (on another device, or here).
    #[serde(rename = "lc")]
    Locale { l: String },
    /// The account's time format changed (on another device, or here).
    #[serde(rename = "tf")]
    TimeFormat { f: String },
    /// The account's manual presence (#590) changed on some device or ran
    /// out: `m` until `u` (none: until changed).
    #[serde(rename = "pm")]
    PresenceMode {
        m: PresenceMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        u: Option<DateTime<Utc>>,
    },
    /// A request to join `s` was accepted: the account is a member now.
    #[serde(rename = "jn")]
    Joined { s: Uuid },
    /// The account accepted the rules of `s` on some device (GEL-160).
    #[serde(rename = "ra")]
    RulesAccepted { s: Uuid },
    /// The account confirmed the content notice of `c`, or without it of
    /// the server `s` itself, on some device (GEL-264).
    #[serde(rename = "ca")]
    ContentAcknowledged {
        s: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
    },
    /// The account's request to join `s`, named `n` with the picture `i`,
    /// was declined; it may ask again from `u` on (GEL-150).
    #[serde(rename = "jd")]
    JoinDeclined {
        s: Uuid,
        n: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        i: Option<String>,
        u: Timestamp,
    },
    /// The pending requests of `s` changed; `n` is their number now, and
    /// `w` announces new ones (GEL-146). Only the owner and holders of
    /// `moderate_members` get it, with each server's number once the socket
    /// opens.
    #[serde(rename = "jq")]
    JoinRequests {
        s: Uuid,
        n: i64,
        #[serde(
            default,
            deserialize_with = "lenient_opt",
            skip_serializing_if = "Option::is_none"
        )]
        w: Option<JoinRequestNotice>,
    },
    /// The open flags of `s` changed (GEL-136); `n` is their number now.
    /// Only the server's flag moderators get it.
    #[serde(rename = "fl")]
    Flags { s: Uuid, n: i64 },
    /// One of the account's reports was handled (GEL-136).
    #[serde(rename = "rh")]
    ReportHandled { n: ReportNotice },
    /// Friends or friend requests changed (#563): fetch `/friends` again.
    /// With `n` someone asked the account, or accepted its request
    /// (GEL-242).
    #[serde(rename = "fr")]
    Friends {
        #[serde(
            default,
            deserialize_with = "lenient_opt",
            skip_serializing_if = "Option::is_none"
        )]
        n: Option<RequestNotice>,
    },
    /// Incoming message requests changed (#563): fetch `/dms/requests`.
    /// With `n` someone's first message asks the account, or someone
    /// accepted the account's request; `c` is the DM (GEL-242).
    #[serde(rename = "mr")]
    MessageRequests {
        #[serde(
            default,
            deserialize_with = "lenient_opt",
            skip_serializing_if = "Option::is_none"
        )]
        n: Option<RequestNotice>,
    },
    /// The user blocked or unblocked someone (#565): fetch the blocks.
    #[serde(rename = "bl")]
    Blocks,
    /// The user gave someone a nickname or took it away (GEL-313): fetch
    /// the nicknames.
    #[serde(rename = "nn")]
    Nicknames,
    /// Who may send the account requests changed (GEL-320): fetch
    /// `/privacy`.
    #[serde(rename = "pv")]
    Privacy,
    /// The account's themes are at revision `n` now (GEL-220): fetch them
    /// unless they are already.
    #[serde(rename = "th")]
    Themes { n: i64 },
    /// The account arranged its servers anew on some device (GEL-189,
    /// GEL-192): fetch the list again.
    #[serde(rename = "so")]
    Rail,
    /// The account's scheduled messages changed (GEL-96): fetch them.
    #[serde(rename = "sc")]
    Scheduled,
    /// The account's bookmarks changed (GEL-120): fetch them. With `n` a
    /// reminder is due.
    #[serde(rename = "bm")]
    Bookmarks {
        #[serde(
            default,
            deserialize_with = "lenient_opt",
            skip_serializing_if = "Option::is_none"
        )]
        n: Option<ReminderNotice>,
    },
    /// What waits for the operators changed (GEL-172): fetch
    /// `/operator` again. Only operator accounts get it.
    #[serde(rename = "oc")]
    OperatorCounts,
    /// Who announces the account's messages (GEL-125).
    #[serde(rename = "nf")]
    Notifiers {
        #[serde(default)]
        front: Vec<Uuid>,
        #[serde(default)]
        native: bool,
    },
    /// Someone the account shares a DM with changed their profile
    /// (GEL-278); applied as the member event `k: "m"` is. When the
    /// account itself changed on some device, `u` says when its status ends
    /// (`Some(None)` never, GEL-111).
    #[serde(rename = "pf")]
    Profile {
        p: ProfileUpdate,
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        u: Option<Option<Timestamp>>,
    },
    /// An operator published or removed the notice for everyone
    /// (GEL-308): fetch `/notice` again.
    #[serde(rename = "nt")]
    OperatorNotice,
    /// The account's official messages changed (GEL-191): with `m` a new
    /// one arrived, without it their read state changed on some device.
    /// Either way `/me/operator-messages` is read again.
    #[serde(rename = "om")]
    OperatorMessages {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        m: Option<OperatorMessageArrived>,
    },
    /// Someone reacted to one of the account's messages (GEL-231).
    #[serde(rename = "rx")]
    Reaction(ReactionNotice),
    /// Someone rings the account into the voice channel `c` (GEL-202);
    /// without `n` the ring was answered, on this device or another.
    #[serde(rename = "rg")]
    Ring {
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RingNotice>,
    },
    /// Someone calls the account in the conversation `c` (GEL-322); without
    /// `n` that is over: answered on this device or another, or the call
    /// ended.
    #[serde(rename = "cr")]
    Call {
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RingNotice>,
    },
    /// How the others answer the account's own call in the conversation
    /// `c`, everyone each time.
    #[serde(rename = "cs")]
    CallAnswers {
        c: Uuid,
        /// How long it still rings, in milliseconds.
        left: u64,
        people: HashMap<Uuid, CallAnswer>,
    },
    /// News of an event the account is going to (GEL-280).
    #[serde(rename = "ev")]
    EventNews { n: EventNotice },
    /// The account took its call to another device (GEL-304): the gateway
    /// dropped this socket's seat. `s`/`c` name where the call went.
    #[serde(rename = "vm")]
    VoiceMoved { s: Uuid, c: Uuid },
    /// A moderator took this socket's seat in `c` (GEL-145): disconnected
    /// it, or with `to` moved it there. The gateway dropped the seat.
    #[serde(rename = "vr")]
    VoiceRemoved {
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<Uuid>,
        /// Why, when no moderator did it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        r: Option<RemovalReason>,
    },
    /// The post `p` of the forum `c` is new or changed (GEL-272): fetch it
    /// again. With `x` it was deleted.
    #[serde(rename = "po")]
    Post {
        s: Uuid,
        c: Uuid,
        p: Uuid,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        x: bool,
    },
    /// The posts the account follows changed: fetch the unread rows.
    #[serde(rename = "fp")]
    FollowedPosts,
    /// The message `d`, written or edited, names the account in a post
    /// titled `t` of the forum `c` that it does not follow, or is the first
    /// after a quiet time in one it follows.
    #[serde(rename = "mp")]
    PostMention {
        s: Uuid,
        c: Uuid,
        t: String,
        d: serde_json::Value,
        /// It names the account personally, not only through `@everyone` or
        /// `@here`. A v0.32 server does not say (remove in v0.34).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        p: Option<bool>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemovalReason {
    /// Idle for the server's time: moved to its AFK channel (GEL-198).
    Afk,
    /// A conversation's call the account may no longer be in (GEL-322): a
    /// block, or it left the group.
    #[serde(rename = "call_closed")]
    CallClosed,
    /// One a newer server names.
    #[serde(other)]
    Other,
}

/// How someone called in a conversation answers so far (`cs`, GEL-322).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallAnswer {
    Ringing,
    Declined,
    /// Rung by the same caller less than two minutes ago, so not again.
    Limited,
    /// One a newer server names.
    #[serde(other)]
    Other,
}

/// A sequenced chat event (`op: "e"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventFrame {
    pub t: EventKind,
    pub s: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c: Option<Uuid>,
    pub n: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ep: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub i: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<i64>,
    #[serde(skip)]
    pub personal: Personal,
}

/// Whether an event came as `mp` (GEL-272), meant for the account.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Personal {
    /// Its topic brought it.
    #[default]
    No,
    /// The first reply after a quiet time in a post the account follows. It
    /// may still mention it through `@everyone` or `@here`.
    Reply,
    /// It names the account itself, also where nothing in the message says
    /// so (a reply to it).
    Named,
}

impl EventFrame {
    pub fn topic(&self) -> Topic {
        Topic {
            s: self.s,
            c: self.c,
        }
    }

    /// The message of a create event, or of an edit that mentions `me` for
    /// the first time (`mentioned_now`, GEL-217): either is announced as a
    /// new message. Not one by `me`.
    pub fn announced(&self, me: Uuid) -> Option<Message> {
        self.c?;
        let message = match self.t {
            EventKind::C => self.message()?,
            EventKind::E if self.mentions_now(me) => self.message()?,
            _ => return None,
        };
        (message.author.id != me).then_some(message)
    }

    /// An edit event that mentions `me` for the first time (GEL-217).
    pub fn mentions_now(&self, me: Uuid) -> bool {
        self.t == EventKind::E && self.names_now(me)
    }

    /// Its message was edited and names `me` since then.
    pub(crate) fn names_now(&self, me: Uuid) -> bool {
        let me = me.to_string();
        self.d
            .as_ref()
            .and_then(|d| d.get("mentioned_now"))
            .and_then(serde_json::Value::as_array)
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(me.as_str())))
    }

    /// The message of a create/edit event; `r` overrides `d.revision`.
    pub fn message(&self) -> Option<Message> {
        let mut message: Message = match serde_json::from_value(self.d.clone()?) {
            Ok(message) => message,
            Err(error) => {
                tracing::warn!(%error, "an event's message this client cannot read");
                return None;
            }
        };
        if let Some(r) = self.r {
            message.revision = r;
        }
        Some(message)
    }

    /// The server-topic event "server detail changed" (`t: "e"`, no `c`,
    /// `d: {"k": "a"}`): roles, rights, a channel's access, the channels,
    /// the categories, the server's name or icon changed.
    pub fn is_access_change(&self) -> bool {
        self.t == EventKind::E
            && self.c.is_none()
            && self
                .d
                .as_ref()
                .and_then(|d| d.get("k"))
                .and_then(|k| k.as_str())
                == Some("a")
    }

    /// The channel a "server detail changed" event says was deleted
    /// (`d.channel_deleted`, GEL-278). A channel that leaves the detail
    /// without it was taken from the user (a role changed).
    pub fn deleted_channel(&self) -> Option<Uuid> {
        if !self.is_access_change() {
            return None;
        }
        self.d
            .as_ref()?
            .get("channel_deleted")?
            .as_str()?
            .parse()
            .ok()
    }

    /// The profile a member event (`t: "e"`, no `c`, `k: "m"`, GEL-278)
    /// carries, when it reads as one.
    pub fn profile(&self) -> Option<ProfileUpdate> {
        if self.t != EventKind::E || self.c.is_some() || self.kind() != Some("m") {
            return None;
        }
        serde_json::from_value(self.d.as_ref()?.get("profile")?.clone()).ok()
    }

    /// The nickname (GEL-91) and the picture (GEL-94) a member event says
    /// the member has in the event's server: every one says the current
    /// ones, `null` for none.
    pub fn member_look(&self) -> (Option<String>, Option<String>) {
        let text = |field| Some(self.d.as_ref()?.get(field)?.as_str()?.to_owned());
        (text("nickname"), text("server_avatar_url"))
    }

    /// `d.k` of a server-level event: why a member left (`k` kick, `b`
    /// ban, `x` account deleted) or what changed (`a` the server's
    /// detail, `o` owner, `m` a member's profile).
    pub fn kind(&self) -> Option<&str> {
        self.d.as_ref()?.get("k")?.as_str()
    }

    /// The member a join event (`t: "c"`, `k: "j"`, #621) carries, when it
    /// is the event's entity and reads as a member row.
    pub fn joined_member(&self) -> Option<Member> {
        if self.c.is_some() || self.kind() != Some("j") {
            return None;
        }
        let row = self.d.as_ref()?.get("member")?.clone();
        let member: Member = serde_json::from_value(row).ok()?;
        (Some(member.user_id) == self.i).then_some(member)
    }
}

/// Voice presence (`op: "sig"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SigFrame {
    pub t: SigKind,
    pub s: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u: Option<Uuid>,
    /// A track kind this client does not know reads as none.
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub k: Option<TrackKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub m: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d: Option<bool>,
    #[serde(
        default,
        deserialize_with = "lenient_opt_list",
        skip_serializing_if = "Option::is_none"
    )]
    pub snap: Option<Vec<VoiceEntry>>,
    /// With `snap`: the channels' calls (GEL-162).
    #[serde(
        default,
        deserialize_with = "lenient_opt_list",
        skip_serializing_if = "Option::is_none"
    )]
    pub calls: Option<Vec<CallEntry>>,
    /// Someone who is there already, replayed to a new occupant: no news.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replay: bool,
    /// On a join: muted by a moderator (GEL-145).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sm: bool,
    /// On a join: deafened by a moderator (GEL-145).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sd: bool,
    /// `w`: every owner whose Live the user watches in the channel.
    #[serde(
        default,
        deserialize_with = "lenient_opt_list",
        skip_serializing_if = "Option::is_none"
    )]
    pub w: Option<Vec<Uuid>>,
    /// On a join and with [`SigKind::Seat`]: where `u` sits in the room
    /// view (GEL-205).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<u8>,
    /// With [`SigKind::Q`]: what limits `u`'s Live. One this client does not
    /// know reads as none.
    #[serde(
        default,
        deserialize_with = "lenient_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub r: Option<LiveLimit>,
}

/// A gateway topic: a server (`c: None`), a channel, or a DM (`s == c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Topic {
    pub s: Uuid,
    pub c: Option<Uuid>,
}

impl Topic {
    pub fn server(s: Uuid) -> Self {
        Self { s, c: None }
    }

    pub fn channel(s: Uuid, c: Uuid) -> Self {
        Self { s, c: Some(c) }
    }

    pub fn dm(id: Uuid) -> Self {
        Self { s: id, c: Some(id) }
    }

    /// The web's map key: `c:<channel>` or `s:<server>`.
    pub fn key(&self) -> String {
        match self.c {
            Some(c) => format!("c:{c}"),
            None => format!("s:{}", self.s),
        }
    }
}

/// One of the legal pages an instance can publish, in the order the web
/// lists them (web/src/public/urls.ts `LEGAL_PAGES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LegalPageKind {
    Imprint,
    Privacy,
    Terms,
}

impl LegalPageKind {
    pub const ALL: [LegalPageKind; 3] = [Self::Imprint, Self::Privacy, Self::Terms];

    /// The key in `/public-pages.json`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Imprint => "imprint",
            Self::Privacy => "privacy",
            Self::Terms => "terms",
        }
    }
}

/// A published page's path per language (`/de/impressum`, `/en/imprint`);
/// at least one is set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LegalPage {
    pub de: Option<String>,
    pub en: Option<String>,
}

impl LegalPage {
    /// The page's path in `locale`, else in the other language
    /// (web `legalPageUrl`).
    pub fn path(&self, locale: gelabber_i18n::Locale) -> Option<&str> {
        let (first, other) = match locale {
            gelabber_i18n::Locale::De => (&self.de, &self.en),
            gelabber_i18n::Locale::En => (&self.en, &self.de),
        };
        first.as_deref().or(other.as_deref())
    }
}

/// `/public-pages.json` (issue #522): what the instance published. A
/// missing, broken or unknown file publishes nothing, the default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PublicPages {
    pub landing: bool,
    /// The published legal pages, in [`LegalPageKind::ALL`]'s order.
    pub legal: Vec<(LegalPageKind, LegalPage)>,
    /// The help pages (GEL-206).
    pub help: Option<LegalPage>,
    /// The instance's status page (`GELABBER_STATUS_URL`, GEL-308), which
    /// the "Server antwortet nicht" card links to: an http or https
    /// address only.
    pub status_url: Option<String>,
}

impl PublicPages {
    /// The file's contents read as version 1, as the web's
    /// `parsePublicPages`; anything else publishes nothing.
    pub fn parse(json: &serde_json::Value) -> Self {
        if json.get("version").and_then(serde_json::Value::as_f64) != Some(1.0) {
            return Self::default();
        }
        // Only a path on the instance's own origin.
        let local = |value: Option<&serde_json::Value>| -> Option<String> {
            let path = value?.as_str()?;
            (path.starts_with('/') && !path.starts_with("//") && !path.contains('\\'))
                .then(|| path.to_owned())
        };
        let page = |entry: &serde_json::Value| {
            entry.as_object()?;
            let page = LegalPage {
                de: local(entry.get("de")),
                en: local(entry.get("en")),
            };
            (page.de.is_some() || page.en.is_some()).then_some(page)
        };
        let legal = LegalPageKind::ALL
            .into_iter()
            .filter_map(|kind| {
                let entry = json.get("legal")?.as_object()?.get(kind.key())?;
                Some((kind, page(entry)?))
            })
            .collect();
        let status_url = json
            .get("status_url")
            .and_then(serde_json::Value::as_str)
            .and_then(|address| url::Url::parse(address).ok())
            .filter(|address| matches!(address.scheme(), "http" | "https"))
            .map(String::from);
        Self {
            landing: json.get("landing") == Some(&serde_json::Value::Bool(true)),
            legal,
            help: json.get("help").and_then(page),
            status_url,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GEL-285: a friend carries their status text, or none when they set
    /// none.
    #[test]
    fn a_friend_carries_their_status_text() {
        let person = serde_json::json!({
            "id": "00000000-0000-0000-0000-000000000007", "name": "Jonas",
            "username": "jonas", "avatar_url": null
        });
        let with: Friend = serde_json::from_value(serde_json::json!({
            "user": person, "since": "2026-01-01T00:00:00Z", "status": "d",
            "status_text": "Bin im Urlaub"
        }))
        .unwrap();
        assert_eq!(with.status, Some(PresenceStatus::Dnd));
        assert_eq!(with.status_text.as_deref(), Some("Bin im Urlaub"));
        let without: Friend = serde_json::from_value(serde_json::json!({
            "user": person, "since": "2026-01-01T00:00:00Z"
        }))
        .unwrap();
        assert_eq!((without.status, without.status_text), (None, None));
    }

    /// The rule the backend and the web follow too (GEL-273).
    #[test]
    fn an_address_keeps_its_first_character_and_its_domain() {
        assert_eq!(mask_email("lena@example.test"), "l•••@example.test");
        assert_eq!(mask_email("Ünal@example.test"), "Ü•••@example.test");
        assert_eq!(mask_email("x@example.test"), "x•••@example.test");
        // The domain is what follows the last `@`.
        assert_eq!(mask_email("\"a@b\"@example.test"), "\"•••@example.test");
        assert_eq!(mask_email("@example.test"), "•••");
        assert_eq!(mask_email("lena"), "•••");
        assert_eq!(mask_email(""), "•••");
    }

    /// GEL-291: an author, a reply's author and a DM's other person whose
    /// account was deleted carry `deleted` and read as "Gelöschtes Konto";
    /// without the field (every other person)
    /// they keep their name, and it is not written back.
    #[test]
    fn a_deleted_person_reads_as_a_deleted_account() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let gone = serde_json::json!({
            "id": "00000000-0000-0000-0000-000000000007", "name": "",
            "avatar_url": null, "deleted": true
        });
        let author: Author = serde_json::from_value(gone.clone()).unwrap();
        let peer: Peer = serde_json::from_value(gone.clone()).unwrap();
        let replied: ReplyAuthor = serde_json::from_value(gone).unwrap();
        assert!(author.deleted && peer.deleted && replied.deleted);
        for name in [author.shown_name(), peer.shown_name(), replied.shown_name()] {
            assert_eq!(name, "Gelöschtes Konto");
        }
        let kept = serde_json::json!({
            "id": "00000000-0000-0000-0000-000000000008", "name": "Jonas", "avatar_url": null
        });
        let author: Author = serde_json::from_value(kept.clone()).unwrap();
        assert!(!author.deleted);
        assert_eq!(author.shown_name(), "Jonas");
        assert_eq!(serde_json::to_value(&author).unwrap(), kept);
        drop(_german);
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(peer.shown_name(), "Deleted user");
    }

    /// GEL-151: a message that was not forwarded has no `forward`, and one who
    /// cannot see the original's conversation gets no `origin`; what this
    /// client cannot read hides no message.
    #[test]
    fn a_forwarded_message_says_what_it_was_copied_from() {
        let id = Uuid::from_u128(7);
        let read = |forward: serde_json::Value| -> Message {
            serde_json::from_value(serde_json::json!({
                "id": id, "channel_id": id, "author": {"id": id, "name": "Lena"},
                "content": "Hallo", "created_at": "2026-12-19T12:00:00Z",
                "revision": 0, "created_order": 1, "forward": forward,
            }))
            .unwrap()
        };
        assert!(read(serde_json::Value::Null).text_editable());
        assert_eq!(read("?".into()).forward, None);

        let at = "2026-12-01T09:00:00Z";
        for hidden in [
            serde_json::json!({"created_at": at}),
            serde_json::json!({"created_at": at, "origin": null}),
            serde_json::json!({"created_at": at, "origin": {"channel_id": 1}}),
        ] {
            let message = read(hidden);
            assert!(!message.text_editable());
            assert_eq!(message.forward.unwrap().origin, None);
        }

        let origin = |origin: serde_json::Value| {
            read(serde_json::json!({"created_at": at, "origin": origin}))
                .forward
                .and_then(|f| f.origin)
                .unwrap()
        };
        let channel = origin(serde_json::json!({
            "server_id": id, "channel_id": id, "channel_name": "allgemein", "message_id": id,
        }));
        assert_eq!(channel.server_id, Some(id));
        assert_eq!(channel.stored_channel_name.as_deref(), Some("allgemein"));
        let dm = origin(serde_json::json!({"channel_id": id, "message_id": id}));
        assert_eq!((dm.server_id, dm.stored_channel_name), (None, None));
    }

    /// GEL-111: the account's status shows with its emoji until its end,
    /// and always without one.
    #[test]
    fn my_status_shows_until_its_end() {
        let me = |extra: serde_json::Value| -> User {
            let mut user: serde_json::Value =
                serde_json::from_str(include_str!("../tests/fixtures/me.json")).unwrap();
            user.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::from_value(user).unwrap()
        };
        let endless = me(serde_json::json!({"status_text": "x", "status_emoji": "🌴",
                                            "status_until": null}));
        assert_eq!(endless.status_until, None);
        // Kept as it came, so a stored account reads the same again.
        let again: User = serde_json::from_value(serde_json::to_value(&endless).unwrap()).unwrap();
        assert_eq!(again, endless);

        let end: Timestamp = "2026-12-21T23:00:00Z".parse().unwrap();
        let ending = me(
            serde_json::json!({"status_text": "Bin im Urlaub", "status_emoji": "🌴",
                                           "status_until": "2026-12-21T23:00:00Z"}),
        );
        assert_eq!(ending.status_until, Some(end));
        let before = end - chrono::Duration::seconds(1);
        assert_eq!(
            ending.status_at(before).as_deref(),
            Some("🌴 Bin im Urlaub")
        );
        assert_eq!(ending.status_at(end), None, "ended");
    }

    /// GEL-111: the status goes as one unit with its emoji and end, `null`
    /// for no end; a patch without it leaves the status alone.
    #[test]
    fn a_profile_patch_sends_the_status_as_one_unit() {
        let end: Timestamp = "2026-12-21T23:00:00Z".parse().unwrap();
        let status = |until| ProfilePatch {
            status_text: Some("Bin im Urlaub".into()),
            status_emoji: Some("🌴".into()),
            status_until: Some(until),
            ..ProfilePatch::default()
        };
        assert_eq!(
            serde_json::to_value(status(Some(end))).unwrap(),
            serde_json::json!({"status_text": "Bin im Urlaub", "status_emoji": "🌴",
                               "status_until": "2026-12-21T23:00:00Z"})
        );
        assert_eq!(
            serde_json::to_value(status(None)).unwrap(),
            serde_json::json!({"status_text": "Bin im Urlaub", "status_emoji": "🌴",
                               "status_until": null})
        );
        let name = ProfilePatch {
            name: Some("Lena".into()),
            ..ProfilePatch::default()
        };
        assert_eq!(
            serde_json::to_value(name).unwrap(),
            serde_json::json!({"name": "Lena"})
        );
    }

    /// GEL-111: the emoji stands in front of the text, either may be
    /// alone, blanks count as nothing.
    #[test]
    fn a_status_line_puts_the_emoji_first() {
        assert_eq!(
            status_line(Some("🌴"), Some("Bin im Urlaub")).as_deref(),
            Some("🌴 Bin im Urlaub")
        );
        assert_eq!(status_line(Some("🌴"), None).as_deref(), Some("🌴"));
        assert_eq!(status_line(Some(" "), Some("da")).as_deref(), Some("da"));
        assert_eq!(status_line(None, Some("  ")), None);
    }

    /// GEL-111: a friend and a DM peer carry the emoji beside the text,
    /// or none.
    #[test]
    fn friends_and_peers_carry_the_status_emoji() {
        let friend: Friend = serde_json::from_value(serde_json::json!({
            "user": {"id": Uuid::nil(), "name": "Jonas", "username": "jonas"},
            "since": "2026-01-01T00:00:00Z", "status_text": "Urlaub", "status_emoji": "🌴"
        }))
        .unwrap();
        assert_eq!(friend.status_emoji.as_deref(), Some("🌴"));
        let peer: Peer = serde_json::from_value(serde_json::json!({
            "id": Uuid::nil(), "name": "Jonas", "avatar_url": null, "status_text": "Urlaub"
        }))
        .unwrap();
        assert_eq!(peer.status_emoji, None);
    }

    /// GEL-335: a friend and a DM peer carry what their avatar frame is
    /// drawn from beside their person, or neither.
    #[test]
    fn friends_and_peers_carry_their_avatar_frame() {
        let frame = FrameStyle {
            avatar_decoration: Some("ring".into()),
            accent_color: Some("#ff5500".into()),
        };
        let friend: Friend = serde_json::from_value(serde_json::json!({
            "user": {"id": Uuid::nil(), "name": "Jonas", "username": "jonas"},
            "since": "2026-01-01T00:00:00Z",
            "avatar_decoration": "ring", "accent_color": "#ff5500"
        }))
        .unwrap();
        assert_eq!(friend.frame, frame);
        let peer = |extra: serde_json::Value| -> Peer {
            let mut peer =
                serde_json::json!({"id": Uuid::nil(), "name": "Jonas", "avatar_url": null});
            let extra = extra.as_object().unwrap().clone();
            peer.as_object_mut().unwrap().extend(extra);
            serde_json::from_value(peer).unwrap()
        };
        let sent = serde_json::json!({"avatar_decoration": "ring", "accent_color": "#ff5500"});
        assert_eq!(peer(sent).frame, frame);
        assert_eq!(peer(serde_json::json!({})).frame, FrameStyle::default());
    }

    /// GEL-349: a server without emoji of its own, and one with.
    #[test]
    fn a_server_tells_of_its_emoji() {
        let mut detail = serde_json::json!({
            "id": Uuid::nil(), "name": "W", "owner_id": Uuid::nil(), "icon_url": null,
            "created_at": "2026-01-01T00:00:00Z", "role": "member", "permissions": [],
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "default_notify_level": "all", "afk_timeout_s": 900, "blocked": false, "member_permissions": [], "categories": [],
            "channels": [], "members": [], "roles": [], "emoji": []
        });
        let read = |detail: &serde_json::Value| -> ServerDetail {
            serde_json::from_value(detail.clone()).unwrap()
        };
        assert_eq!(read(&detail).emoji, []);
        let id = "00000000-0000-4000-8000-0000000000e1";
        detail["emoji"] = serde_json::json!([{
            "id": id, "name": "party", "url": "/api/server-emoji/s/e", "uploader_id": null,
            "created_at": "2026-01-01T00:00:00Z"
        }]);
        let detail = read(&detail);
        let token = format!("<:party:{id}>");
        assert_eq!(detail.emoji[0].token(), token);
        // What the client writes, it reads again.
        let written = serde_json::to_value(&detail).unwrap();
        assert_eq!(read(&written), detail);
    }

    #[test]
    fn an_emoji_token_is_read_by_its_id() {
        let id = "0a000000-0000-4000-8000-0000000000e1";
        let read = |token: String| {
            parse_emoji_token(&token).map(|(id, name)| (id.to_string(), name.to_owned()))
        };
        let party = Some((id.to_owned(), "party".to_owned()));
        assert_eq!(read(format!("<:party:{id}>")), party);
        assert_eq!(read(format!("<:party:{}>", id.to_uppercase())), party);
        for none in [
            "\u{1f389}".to_owned(),
            format!("<:p:{id}>"),
            format!("<:{}:{id}>", "p".repeat(33)),
            format!("<:par-ty:{id}>"),
            format!("<:party:{}>", id.replace('-', "")),
            format!("<:party:{id}> "),
        ] {
            assert_eq!(read(none.clone()), None, "{none}");
        }
        // A reaction is the same one under an older name.
        assert!(same_reaction(
            &format!("<:party:{id}>"),
            &format!("<:fest:{id}>")
        ));
        assert!(!same_reaction(&format!("<:party:{id}>"), "\u{1f389}"));
    }

    /// GEL-279: a DM names its last message and the peer's status, or
    /// neither before the first message and without a status.
    #[test]
    fn a_dm_names_its_last_message_and_the_peers_status() {
        let with = serde_json::json!({
            "id": "00000000-0000-4000-8000-0000000000d1", "kind": "dm",
            "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas",
                     "avatar_url": null, "status_text": "im Urlaub"},
            "last_message": {
                "id": "00000000-0000-4000-8000-0000000000e1",
                "author_id": "00000000-0000-4000-8000-00000000007c",
                "excerpt": "", "kind": "voice", "created_at": "2026-01-02T10:00:00Z"
            }
        });
        let dm: DirectMessage = serde_json::from_value(with.clone()).unwrap();
        assert_eq!(dm.peer.status_text.as_deref(), Some("im Urlaub"));
        let last = dm.last_message.as_ref().unwrap();
        assert_eq!(last.kind, LastMessageKind::Voice);
        assert_eq!(serde_json::to_value(&dm).unwrap(), with);
        let mut without = with;
        without.as_object_mut().unwrap().remove("last_message");
        without["peer"]
            .as_object_mut()
            .unwrap()
            .remove("status_text");
        let dm: DirectMessage = serde_json::from_value(without.clone()).unwrap();
        assert_eq!((dm.last_message, dm.peer.status_text), (None, None));
    }

    fn member(n: u128, name: &str) -> serde_json::Value {
        serde_json::json!({"id": Uuid::from_u128(n), "name": name, "avatar_url": null,
                           "joined_at": "2026-12-01T00:00:00Z"})
    }

    fn group(name: Option<&str>, members: Vec<serde_json::Value>) -> serde_json::Value {
        let mut group = serde_json::json!({
            "id": Uuid::from_u128(0x61), "kind": "group",
            "created_at": "2026-12-01T00:00:00Z", "members": members,
        });
        if let Some(name) = name {
            group["name"] = name.into();
        }
        group
    }

    /// GEL-311: the DM list holds DMs and groups; an entry of a kind this
    /// app does not know is left out, not the whole list.
    #[test]
    fn the_dm_list_reads_dms_and_groups_and_skips_unknown_kinds() {
        let dm = serde_json::json!({
            "id": Uuid::from_u128(0x60), "kind": "dm", "created_at": "2026-12-01T00:00:00Z",
            "peer": {"id": Uuid::from_u128(2), "name": "Anna", "avatar_url": null},
        });
        let wander = group(
            Some("Wanderfreunde"),
            vec![member(1, "Ich"), member(2, "Anna"), member(3, "Ben")],
        );
        let unknown = serde_json::json!({
            "id": Uuid::from_u128(0x62), "kind": "circle", "created_at": "2026-12-01T00:00:00Z",
            "members": [],
        });
        let list = serde_json::json!([dm, unknown, wander]);
        let Lenient(read): Lenient<Conversation> = serde_json::from_value(list).unwrap();
        assert_eq!(read.len(), 2);
        assert!(read[0].is_dm_with(Uuid::from_u128(2)));
        let group = read[1].as_group().unwrap();
        assert_eq!(group.name.as_deref(), Some("Wanderfreunde"));
        assert_eq!(group.members.len(), 3);
        // Written back as read.
        assert_eq!(serde_json::to_value(&read[0]).unwrap(), dm);
        assert_eq!(serde_json::to_value(&read[1]).unwrap(), wander);
    }

    /// GEL-311: a group without a name shows up to three other members
    /// and "+n" for the rest; its own name wins.
    #[test]
    fn a_group_without_a_name_shows_three_others_and_the_rest_as_a_count() {
        let me = Uuid::from_u128(1);
        let names = ["Ich", "Anna", "Ben", "Cem", "Dana", "Emil"];
        let members = |n: usize| {
            (0..n)
                .map(|i| member(i as u128 + 1, names[i]))
                .collect::<Vec<_>>()
        };
        let label = |value: serde_json::Value| {
            let group: Group = serde_json::from_value(value).unwrap();
            group.label(me, |m| m.name.as_str())
        };
        assert_eq!(label(group(None, members(1))), "Nur du");
        assert_eq!(label(group(None, members(3))), "Anna, Ben");
        assert_eq!(label(group(None, members(4))), "Anna, Ben, Cem");
        assert_eq!(label(group(None, members(6))), "Anna, Ben, Cem +2");
        assert_eq!(
            label(group(Some("Wanderfreunde"), members(6))),
            "Wanderfreunde"
        );
        // An empty name is none.
        assert_eq!(label(group(Some(""), members(3))), "Anna, Ben");
    }
}
