//! `users` table access and the public `User` shape.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::config::OperatorContact;
use crate::directory::tags::ServerTag;
use crate::error::ApiError;
use crate::i18n::{Locale, TimeFormat};
use crate::operator::measure::Measure;
use crate::state::AppState;

use super::{username, validate};

/// SQL: the status of user `u` has not ended (GEL-111). An ended status
/// reads as unset everywhere at once; the presence worker's sweep
/// (`crate::profile::sweep_statuses`) clears it later and announces that.
#[macro_export]
macro_rules! status_live {
    () => {
        "(u.status_until IS NULL OR u.status_until > now())"
    };
}

/// SQL: `status_text` and `status_emoji` of user `u`, both NULL once the
/// status ended ([`status_live!`]). Every query that reads them selects
/// them through this, the columns named with `$prefix` if one is given.
#[macro_export]
macro_rules! status_columns {
    () => {
        $crate::status_columns!("")
    };
    ($prefix:literal) => {
        concat!(
            "CASE WHEN ",
            $crate::status_live!(),
            " THEN u.status_text END AS ",
            $prefix,
            "status_text, CASE WHEN ",
            $crate::status_live!(),
            " THEN u.status_emoji END AS ",
            $prefix,
            "status_emoji"
        )
    };
}

/// SQL: the viewer reads user `u`'s card whole, not
/// [`reduced`](crate::auth::user::ProfileCard::reduced): it is their own, or
/// `u` does not block them (GEL-316) and shows the card to everyone who may
/// see it or, with `card_friends_only` (GEL-102), is their friend. `$viewer`
/// is the SQL of the viewer's id. The one rule for every answer and frame
/// that carries card fields; who may see a card at all is
/// `card_visible_to_viewer`.
#[macro_export]
macro_rules! card_whole {
    ($viewer:literal) => {
        concat!(
            "(u.id = ",
            $viewer,
            " OR (NOT EXISTS (SELECT 1 FROM user_blocks b \
                              WHERE b.blocker_id = u.id AND b.blocked_id = ",
            $viewer,
            ") AND (NOT u.card_friends_only \
                    OR EXISTS (SELECT 1 FROM friendships f \
                               WHERE f.user_low = LEAST(",
            $viewer,
            ", u.id) AND f.user_high = GREATEST(",
            $viewer,
            ", u.id)))))"
        )
    };
}

/// SQL: the columns of [`User`] for user `u`.
#[macro_export]
macro_rules! user_columns {
    () => {
        concat!(
            "u.id, u.email, u.name, u.username, u.username_chosen, u.avatar_url, u.created_at, \
             u.bio, u.pronouns, ",
            $crate::status_columns!(),
            ", u.accent_color, u.banner_color, u.banner_url, u.avatar_decoration, \
             u.profile_effect, u.card_frame, u.card_tinted, u.name_font, u.name_color, u.locale, \
             u.time_format, \
             CASE WHEN u.status_until > now() THEN u.status_until END AS status_until, \
             u.kind = 'bot' AS bot"
        )
    };
}

/// What the API returns about an account. Never carries the password hash.
#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct User {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub username: String,
    /// `false`: the username was generated, and its owner has not picked or
    /// kept one yet. Private to the account, like `locale`.
    pub username_chosen: bool,
    pub avatar_url: Option<String>,
    pub created_at: DateTime<Utc>,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub card: ProfileCard,
    /// When the status ends (GEL-111); `None` when it never does or there
    /// is none. Private to the account: others only see the status while
    /// it lasts.
    pub status_until: Option<DateTime<Utc>>,
    /// The account's language (migration 0030). Private to the account:
    /// [`PublicProfile`] and member lists do not carry it.
    pub locale: Locale,
    /// The clock the account reads times on (GEL-260). Private like `locale`.
    pub time_format: TimeFormat,
    /// A bot (GEL-292), which no session belongs to.
    #[serde(skip)]
    pub bot: bool,
}

/// The optional profile card fields (migration 0013). `None` everywhere is
/// "not set"; clients render their defaults then.
#[derive(Debug, Clone, Default, Serialize, FromRow, PartialEq, Eq)]
pub struct ProfileCard {
    pub bio: Option<String>,
    pub pronouns: Option<String>,
    pub status_text: Option<String>,
    /// One standard Unicode emoji in front of the status text (GEL-111).
    pub status_emoji: Option<String>,
    /// `#rrggbb`, lower-case.
    pub accent_color: Option<String>,
    /// `#rrggbb`, lower-case; shown when there is no banner image.
    pub banner_color: Option<String>,
    /// An uploaded banner (`crate::avatars`), never a foreign link.
    pub banner_url: Option<String>,
    /// One of `validate::AVATAR_DECORATIONS`.
    pub avatar_decoration: Option<String>,
    /// One of `validate::PROFILE_EFFECTS` (GEL-335).
    pub profile_effect: Option<String>,
    /// One of `validate::CARD_FRAMES` (GEL-335).
    pub card_frame: Option<String>,
    /// The card's background and border mix in `accent_color` (GEL-335).
    pub card_tinted: bool,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub name_style: NameStyle,
}

impl ProfileCard {
    /// The card as someone reads it to whom it does not show whole
    /// ([`card_whole!`](crate::card_whole)): its owner blocks them (GEL-316)
    /// or shows it only to friends (GEL-102). It is without the about text,
    /// pronouns, status, banner, colours, effect and card frame. The avatar
    /// decoration and the name style stay, like the name and the picture. The fields kept are
    /// named here, so a new one is hidden until it is added.
    pub fn reduced(self) -> Self {
        Self {
            avatar_decoration: self.avatar_decoration,
            name_style: self.name_style,
            ..Self::default()
        }
    }
}

/// How a person's name is drawn wherever it is styled (GEL-82). A role's
/// colour on a server takes precedence over `name_color`; the font holds
/// everywhere.
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow, PartialEq, Eq)]
pub struct NameStyle {
    /// One of `validate::NAME_FONTS`.
    pub name_font: Option<String>,
    /// One of `servers::validate::PALETTE`.
    pub name_color: Option<String>,
}

/// The part of a profile that member lists, message authors and the DM
/// list show. Sent live when the profile changes: the server event
/// `{"k": "m", "profile": …}` and the user frame `pf`.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq, Eq)]
pub struct ProfileSummary {
    pub user_id: Uuid,
    pub name: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub status_text: Option<String>,
    pub status_emoji: Option<String>,
    pub accent_color: Option<String>,
    pub avatar_decoration: Option<String>,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub name_style: NameStyle,
    /// The server tag they wear (GEL-98, `worn_tag!`).
    #[serde(default)]
    #[sqlx(json(nullable))]
    pub tag: Option<ServerTag>,
}

impl ProfileSummary {
    /// The summary for the readers of [`ProfileCard::reduced`]: the fields
    /// it clears are empty.
    pub fn reduced(self) -> Self {
        Self {
            status_text: None,
            status_emoji: None,
            accent_color: None,
            tag: None,
            ..self
        }
    }

    /// Of `user`, who wears `tag` ([`tags::worn`](crate::directory::tags::worn)).
    pub fn new(user: &User, tag: Option<ServerTag>) -> Self {
        Self {
            user_id: user.id,
            name: user.name.clone(),
            username: user.username.clone(),
            avatar_url: user.avatar_url.clone(),
            status_text: user.card.status_text.clone(),
            status_emoji: user.card.status_emoji.clone(),
            accent_color: user.card.accent_color.clone(),
            avatar_decoration: user.card.avatar_decoration.clone(),
            name_style: user.card.name_style.clone(),
            tag,
        }
    }
}

/// What another member may see about an account: the profile card without
/// the e-mail address.
#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct PublicProfile {
    pub id: Uuid,
    pub name: String,
    pub username: String,
    pub avatar_url: Option<String>,
    pub created_at: DateTime<Utc>,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub card: ProfileCard,
    /// The server tag they wear (GEL-98, `worn_tag!`).
    #[sqlx(json(nullable))]
    pub tag: Option<ServerTag>,
    /// Its owner deactivated the account (GEL-287): the card labels it.
    pub deactivated: bool,
    /// A bot (GEL-292): the card labels it.
    pub bot: bool,
}

/// Who may see `u`'s profile card (bound as `$1` = viewer): themselves,
/// someone sharing a server, the peer of a DM or a member of a shared group
/// (GEL-311), a friend, or whoever answers `u`'s pending request to join a
/// server (GEL-146). A macro so the queries below stay `&'static str`
/// (`concat!`).
macro_rules! card_visible_to_viewer {
    () => {
        "( \
     u.id = $1 \
     OR EXISTS (SELECT 1 FROM server_members a \
                JOIN server_members b ON b.server_id = a.server_id \
                WHERE a.user_id = $1 AND b.user_id = u.id) \
     OR EXISTS (SELECT 1 FROM channel_members a \
                JOIN channel_members b ON b.channel_id = a.channel_id \
                JOIN channels c ON c.id = a.channel_id AND c.kind IN ('dm', 'group') \
                WHERE a.user_id = $1 AND b.user_id = u.id) \
     OR EXISTS (SELECT 1 FROM friendships f \
                WHERE f.user_low = LEAST($1, u.id) AND f.user_high = GREATEST($1, u.id)) \
     OR EXISTS (SELECT 1 FROM join_requests_answered_by(u.id, $1)))"
    };
}

/// Someone's profile as one viewer reads it.
#[derive(Debug, FromRow)]
pub struct SeenProfile {
    #[sqlx(flatten)]
    pub profile: PublicProfile,
    /// `false`: `profile.card` is reduced for this viewer.
    pub whole: bool,
}

/// `PublicProfile` of `target` if `viewer` may see it: themselves, someone
/// sharing a server, the peer of a DM, a friend (#563), or someone whose
/// request to join the viewer answers (GEL-146). Otherwise `None`, so a stranger's
/// id is indistinguishable from a missing one. Whoever [`card_whole!`]
/// leaves out reads the reduced card ([`ProfileCard::reduced`]).
pub async fn public_profile(
    state: &AppState,
    viewer: Uuid,
    target: Uuid,
) -> Result<Option<SeenProfile>, ApiError> {
    let seen = sqlx::query_as::<_, SeenProfile>(concat!(
        "SELECT u.id, u.name, u.username, u.avatar_url, u.created_at, u.bio, u.pronouns, ",
        crate::status_columns!(),
        ", u.accent_color, u.banner_color, u.banner_url, u.avatar_decoration, \
                u.profile_effect, u.card_frame, u.card_tinted, u.name_font, u.name_color, \
                u.deactivated_at IS NOT NULL AS deactivated, u.kind = 'bot' AS bot, ",
        crate::worn_tag!("$3"),
        " AS tag, ",
        crate::card_whole!("$1"),
        " AS whole \
         FROM users u WHERE u.id = $2 AND u.deleted_at IS NULL AND ",
        card_visible_to_viewer!()
    ))
    .bind(viewer)
    .bind(target)
    .bind(state.directory)
    .fetch_optional(&state.db)
    .await?;
    Ok(seen.map(|mut seen| {
        if !seen.whole {
            seen.profile.card = seen.profile.card.reduced();
            seen.profile.tag = None;
        }
        seen
    }))
}

/// Whether `viewer` may ask `target` to be friends from their profile: by
/// the rule of [`public_profile`], and `target` is no bot (GEL-292) and does
/// not block them. A card
/// for friends only (GEL-102) still takes requests.
pub async fn reachable(db: &PgPool, viewer: Uuid, target: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar::<_, bool>(concat!(
        "SELECT EXISTS (SELECT 1 FROM users u WHERE u.id = $2 AND u.deleted_at IS NULL \
             AND u.kind = 'person' \
             AND NOT EXISTS (SELECT 1 FROM user_blocks b \
                             WHERE b.blocker_id = u.id AND b.blocked_id = $1) AND ",
        card_visible_to_viewer!(),
        ")"
    ))
    .bind(viewer)
    .bind(target)
    .fetch_one(db)
    .await?)
}

/// Whether `viewer` reads `target`'s card whole. Gates banner downloads,
/// which only the whole card shows.
pub async fn whole_card_visible(db: &PgPool, viewer: Uuid, target: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar::<_, bool>(concat!(
        "SELECT EXISTS (SELECT 1 FROM users u WHERE u.id = $2 AND u.deleted_at IS NULL AND ",
        crate::card_whole!("$1"),
        " AND ",
        card_visible_to_viewer!(),
        ")"
    ))
    .bind(viewer)
    .bind(target)
    .fetch_one(db)
    .await?)
}

/// Those of `owners` whose card `viewer` reads whole. Everyone else's is to
/// be reduced, someone unknown included.
pub async fn whole_cards(
    db: &mut PgConnection,
    viewer: Uuid,
    owners: &[Uuid],
) -> Result<HashSet<Uuid>, ApiError> {
    if owners.is_empty() {
        return Ok(HashSet::new());
    }
    let whole: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT u.id FROM users u WHERE u.id = ANY($2) AND ",
        crate::card_whole!("$1")
    ))
    .bind(viewer)
    .bind(owners)
    .fetch_all(db)
    .await?;
    Ok(whole.into_iter().collect())
}

/// Internal row used only by login and resending a confirmation.
#[derive(Debug, FromRow)]
pub struct Credentials {
    pub id: Uuid,
    /// `None`: the account signs in only through a provider (migration
    /// 0033) until its owner sets a password.
    pub password_hash: Option<String>,
    /// The owner opened a confirmation or reset link (migration 0021).
    pub email_verified: bool,
    /// An operator disabled the account (migration 0032).
    pub disabled: bool,
}

/// The error of an insert into `users` that hit a unique index.
fn insert_error(err: sqlx::Error) -> ApiError {
    if username::lost(&err) {
        return username::taken();
    }
    match &err {
        sqlx::Error::Database(db_err) if db_err.is_unique_violation() => ApiError::EmailTaken,
        _ => err.into(),
    }
}

/// [`insert_in`] with a generated username.
#[cfg(test)]
pub async fn insert(
    db: &PgPool,
    email: &str,
    name: &str,
    password_hash: &str,
    locale: Locale,
) -> Result<User, ApiError> {
    let mut conn = db.acquire().await?;
    let username = username::generate(&mut conn, name).await?;
    insert_in(&mut conn, email, name, &username, password_hash, locale).await
}

/// Inserts a new account with the `username` its owner typed
/// ([`username::claim`]), on the caller's connection, so registration can
/// redeem its invitation in the same transaction
/// (`operator::admission::redeem`). `email` must already be normalised
/// (trimmed, lower-cased). A unique-index hit maps to `ApiError::EmailTaken`.
pub async fn insert_in(
    conn: &mut PgConnection,
    email: &str,
    name: &str,
    username: &str,
    password_hash: &str,
    locale: Locale,
) -> Result<User, ApiError> {
    username::claim(conn, username, None).await?;
    sqlx::query_as::<_, User>(concat!(
        "INSERT INTO users AS u (email, name, password_hash, locale, username, username_chosen) \
         VALUES ($1, $2, $3, $4, $5, true) \
         RETURNING ",
        crate::user_columns!()
    ))
    .bind(email)
    .bind(name)
    .bind(password_hash)
    .bind(locale)
    .bind(username)
    .fetch_one(&mut *conn)
    .await
    .map_err(insert_error)
}

/// Inserts an account created through a provider's first sign-in: no
/// password, the address confirmed (the provider reported it verified).
/// `email` must already be normalised. A unique-index hit maps to
/// `ApiError::EmailTaken`.
pub async fn insert_oidc(
    conn: &mut PgConnection,
    email: &str,
    name: &str,
    username: &str,
    locale: Locale,
) -> Result<User, ApiError> {
    username::claim(conn, username, None).await?;
    sqlx::query_as::<_, User>(concat!(
        "INSERT INTO users AS u (email, name, password_hash, email_verified_at, \
             registration_pending, locale, username, username_chosen) \
         VALUES ($1, $2, NULL, now(), false, $3, $4, true) \
         RETURNING ",
        crate::user_columns!()
    ))
    .bind(email)
    .bind(name)
    .bind(locale)
    .bind(username)
    .fetch_one(&mut *conn)
    .await
    .map_err(insert_error)
}

/// Registration while account mail is on: inserts an unconfirmed account,
/// or takes over a pending one (`registration_pending`, migration 0021)
/// with this registrant's names, password and language, dropping its earlier
/// confirmation links (a reset link the owner asked for stays).
/// Nobody has proven they own a pending address, so the person who finally
/// confirms it gets the credentials they typed, never a stranger's.
/// Returns `None` when the address has a confirmed account or one from a
/// time without mail; that row does not change, and the caller rolls back
/// what the `username` took from another pending one. The username is
/// refused before the address is looked at, so the answer says nothing about
/// the address.
pub async fn insert_unverified_in(
    conn: &mut PgConnection,
    email: &str,
    name: &str,
    username: &str,
    password_hash: &str,
    locale: Locale,
) -> Result<Option<Uuid>, ApiError> {
    username::claim(conn, username, None).await?;
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO users (email, name, password_hash, registration_pending, locale, \
             username, username_chosen) \
         VALUES ($1, $2, $3, true, $4, $5, true) \
         ON CONFLICT ((lower(email))) DO UPDATE \
         SET name = EXCLUDED.name, password_hash = EXCLUDED.password_hash, \
             username = EXCLUDED.username, username_chosen = EXCLUDED.username_chosen, \
             locale = EXCLUDED.locale, updated_at = now(), \
             last_seen_on = current_date, retention_delete_on = NULL, retention_mails = 0 \
         WHERE users.registration_pending AND users.email_verified_at IS NULL \
             AND users.disabled_at IS NULL AND users.deleted_at IS NULL \
         RETURNING id",
    )
    .bind(email)
    .bind(name)
    .bind(password_hash)
    .bind(locale)
    .bind(username)
    .fetch_optional(&mut *conn)
    .await
    .map_err(insert_error)?;
    if let Some(id) = id {
        sqlx::query("DELETE FROM account_tokens WHERE user_id = $1 AND purpose = 'verify_email'")
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(id)
}

/// Stores what the new account `id` agreed to as now, and clears what it
/// did not: a taken-over pending registration keeps nothing of the
/// previous registrant's.
pub async fn record_consent(
    conn: &mut PgConnection,
    id: Uuid,
    consent: validate::Consent,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE users SET terms_accepted_at = CASE WHEN $2 THEN now() END, \
             age_confirmed_at = CASE WHEN $3 THEN now() END \
         WHERE id = $1",
    )
    .bind(id)
    .bind(consent.terms)
    .bind(consent.age)
    .execute(conn)
    .await?;
    Ok(())
}

/// The account behind `email` and whether its address is confirmed. An
/// account under deletion (migration 0034) has none, and a bot (GEL-292)
/// gets no mail.
pub async fn verified_by_email(db: &PgPool, email: &str) -> Result<Option<(Uuid, bool)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT id, email_verified_at IS NOT NULL FROM users \
         WHERE lower(email) = $1 AND deleted_at IS NULL AND kind = 'person'",
    )
    .bind(email)
    .fetch_optional(db)
    .await?)
}

/// An account under deletion and a bot (GEL-292) have none, so they sign in
/// like an unknown address.
pub async fn credentials_by_email(
    db: &PgPool,
    email: &str,
) -> Result<Option<Credentials>, ApiError> {
    Ok(sqlx::query_as::<_, Credentials>(
        "SELECT id, password_hash, email_verified_at IS NOT NULL AS email_verified, \
             disabled_at IS NOT NULL AS disabled \
             FROM users WHERE lower(email) = $1 AND deleted_at IS NULL AND kind = 'person'",
    )
    .bind(email)
    .fetch_optional(db)
    .await?)
}

/// Why the account may not sign in, for a caller who proved a first factor;
/// `None` when it may. In this order:
///
/// - an unknown id or an account under deletion: `None`, the caller's own
///   lookup finds nothing;
/// - an operator disabled it: `403 account_disabled` with the reason, the
///   end date and `contact` (GEL-176), with `restore` or without;
/// - its owner deactivated it (GEL-287), or deleted it and it waits for
///   its purge (GEL-291, with the date in `until`): `403
///   account_deactivated` unless the sign-in asks to `restore` it, which
///   the session it ends with does (`auth::signed_in_parts`).
pub async fn refusal(
    db: impl sqlx::PgExecutor<'_>,
    id: Uuid,
    contact: Option<&OperatorContact>,
    restore: bool,
) -> Result<Option<ApiError>, ApiError> {
    type Standing = (
        bool,
        Option<String>,
        Option<DateTime<Utc>>,
        bool,
        Option<DateTime<Utc>>,
    );
    let standing: Option<Standing> = sqlx::query_as(
        "SELECT disabled_at IS NOT NULL, disabled_reason, disabled_until, \
             deactivated_at IS NOT NULL, deletion_due_at \
         FROM users WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(match standing {
        Some((true, reason, until, _, _)) => Some(disabled_error(reason, until, contact)),
        Some((false, _, _, true, deletion)) if !restore => {
            Some(ApiError::AccountDeactivated { deletion })
        }
        _ => None,
    })
}

/// `403 account_disabled` with the operator's reason, end date and contact.
pub fn disabled_error(
    reason: Option<String>,
    until: Option<DateTime<Utc>>,
    contact: Option<&OperatorContact>,
) -> ApiError {
    ApiError::AccountDisabled(Box::new(Measure::new(reason, until, contact)))
}

/// Restores a deactivated account (GEL-287) as a sign-in issues its
/// session, and cancels its deletion if one waits (GEL-291). `false` when
/// it was not deactivated, or its purge has begun.
pub async fn restore(db: &PgPool, id: Uuid) -> Result<bool, ApiError> {
    let restored = sqlx::query(
        "UPDATE users SET deactivated_at = NULL, deletion_due_at = NULL, \
             deletion_keep_messages = false, updated_at = now() \
         WHERE id = $1 AND deactivated_at IS NOT NULL AND deleted_at IS NULL",
    )
    .bind(id)
    .execute(db)
    .await?;
    Ok(restored.rows_affected() == 1)
}

/// The account's password hash; `None` for an unknown id and for an
/// account without a password (migration 0033).
pub async fn password_hash_by_id(db: &PgPool, id: Uuid) -> Result<Option<String>, ApiError> {
    Ok(
        sqlx::query_scalar::<_, Option<String>>("SELECT password_hash FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(db)
            .await?
            .flatten(),
    )
}

/// Replaces the hash and drops every session of the account in `tx`, so no
/// cookie issued under the old password outlives it, nor a mailed reset
/// link or a sign-in that still waits for its code. Returns the removed session hashes for `session::end`.
pub async fn set_password_hash(
    tx: &mut PgConnection,
    id: Uuid,
    password_hash: &str,
) -> Result<Vec<Vec<u8>>, ApiError> {
    sqlx::query("UPDATE users SET password_hash = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(password_hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM account_tokens \
         WHERE user_id = $1 AND purpose IN ('reset_password', 'sign_in')",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let revoked =
        sqlx::query_scalar("DELETE FROM sessions WHERE user_id = $1 RETURNING token_hash")
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
    Ok(revoked)
}

/// Moves the account to `email` (GEL-273), confirmed or not, and drops its
/// confirmation, reset and change links in `conn`: a reset link mailed to
/// the old address must not open the account any more. Sessions stay.
/// Returns the old address; `None` for an account under deletion.
/// `ApiError::EmailTaken` when another account has the address.
pub async fn set_email(
    conn: &mut PgConnection,
    id: Uuid,
    email: &str,
    confirmed: bool,
) -> Result<Option<String>, ApiError> {
    let old: Option<String> = sqlx::query_scalar(
        "UPDATE users u SET email = $2, \
             email_verified_at = CASE WHEN $3 THEN now() END, updated_at = now() \
         FROM users old \
         WHERE u.id = $1 AND old.id = u.id AND u.deleted_at IS NULL \
         RETURNING old.email",
    )
    .bind(id)
    .bind(email)
    .bind(confirmed)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db_err) if db_err.is_unique_violation() => ApiError::EmailTaken,
        _ => err.into(),
    })?;
    if old.is_some() {
        sqlx::query(
            "DELETE FROM account_tokens WHERE user_id = $1 \
             AND purpose IN ('verify_email', 'reset_password', 'change_email')",
        )
        .bind(id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(old)
}

/// `None` for an unknown id and for an account under deletion.
pub async fn by_id(db: &PgPool, id: Uuid) -> Result<Option<User>, ApiError> {
    Ok(sqlx::query_as::<_, User>(concat!(
        "SELECT ",
        crate::user_columns!(),
        " FROM users u WHERE u.id = $1 AND u.deleted_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(db)
    .await?)
}

/// Profile fields a user may change about themselves. `None` leaves the
/// column untouched; `Some(None)` clears an optional one.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ProfilePatch {
    pub name: Option<String>,
    /// Written by [`username::change`], not [`update_profile`].
    pub username: Option<String>,
    /// Written by [`username::keep`], not [`update_profile`].
    pub keep_username: bool,
    pub avatar_url: Option<Option<String>>,
    pub bio: Option<Option<String>>,
    pub pronouns: Option<Option<String>>,
    /// Replaces text, emoji and end together (GEL-111).
    pub status: Option<Status>,
    pub accent_color: Option<Option<String>>,
    pub banner_color: Option<Option<String>>,
    pub banner_url: Option<Option<String>>,
    pub avatar_decoration: Option<Option<String>>,
    pub profile_effect: Option<Option<String>>,
    pub card_frame: Option<Option<String>>,
    pub card_tinted: Option<bool>,
    pub name_font: Option<Option<String>>,
    pub name_color: Option<Option<String>>,
}

/// The status as one unit (GEL-111): its text, its emoji and when it ends.
/// [`validate::status`] makes one; without text and emoji it has no end.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Status {
    pub text: Option<String>,
    pub emoji: Option<String>,
    pub until: Option<DateTime<Utc>>,
}

/// The updated row and the uploads this update really replaced.
#[derive(Debug, FromRow)]
pub struct ProfileUpdate {
    #[sqlx(flatten)]
    pub user: User,
    pub previous_avatar_url: Option<String>,
    pub previous_banner_url: Option<String>,
}

/// Applies `patch` and returns the avatar and banner values this very
/// statement overwrote, read under the row lock, not one read earlier in the
/// request: two overlapping writes each see their own predecessor. `FOR NO
/// KEY UPDATE` is the lock the `UPDATE` takes anyway; it does not wait for
/// the key-share locks that foreign-key checks (e.g. message inserts) hold.
pub async fn update_profile(
    db: impl sqlx::PgExecutor<'_>,
    id: Uuid,
    patch: &ProfilePatch,
) -> Result<Option<ProfileUpdate>, ApiError> {
    let optional = [
        &patch.avatar_url,
        &patch.bio,
        &patch.pronouns,
        &patch.accent_color,
        &patch.banner_color,
        &patch.banner_url,
        &patch.avatar_decoration,
        &patch.name_font,
        &patch.name_color,
        &patch.profile_effect,
        &patch.card_frame,
    ];
    let mut query = sqlx::query_as::<_, ProfileUpdate>(concat!(
        "UPDATE users u \
         SET name = COALESCE($2, u.name), \
             avatar_url = CASE WHEN $3 THEN $4 ELSE u.avatar_url END, \
             bio = CASE WHEN $5 THEN $6 ELSE u.bio END, \
             pronouns = CASE WHEN $7 THEN $8 ELSE u.pronouns END, \
             accent_color = CASE WHEN $9 THEN $10 ELSE u.accent_color END, \
             banner_color = CASE WHEN $11 THEN $12 ELSE u.banner_color END, \
             banner_url = CASE WHEN $13 THEN $14 ELSE u.banner_url END, \
             avatar_decoration = CASE WHEN $15 THEN $16 ELSE u.avatar_decoration END, \
             name_font = CASE WHEN $17 THEN $18 ELSE u.name_font END, \
             name_color = CASE WHEN $19 THEN $20 ELSE u.name_color END, \
             profile_effect = CASE WHEN $21 THEN $22 ELSE u.profile_effect END, \
             card_frame = CASE WHEN $23 THEN $24 ELSE u.card_frame END, \
             status_text = CASE WHEN $25 THEN $26 ELSE u.status_text END, \
             status_emoji = CASE WHEN $25 THEN $27 ELSE u.status_emoji END, \
             status_until = CASE WHEN $25 THEN $28 ELSE u.status_until END, \
             card_tinted = COALESCE($29, u.card_tinted), \
             updated_at = now() \
         FROM (SELECT id, avatar_url, banner_url FROM users WHERE id = $1 FOR NO KEY UPDATE) prev \
         WHERE u.id = prev.id \
         RETURNING ",
        crate::user_columns!(),
        ", prev.avatar_url AS previous_avatar_url, prev.banner_url AS previous_banner_url"
    ))
    .bind(id)
    .bind(patch.name.as_deref());
    for field in optional {
        query = query.bind(field.is_some()).bind(field.clone().flatten());
    }
    let status = patch.status.clone().unwrap_or_default();
    query = query
        .bind(patch.status.is_some())
        .bind(status.text)
        .bind(status.emoji)
        .bind(status.until)
        .bind(patch.card_tinted);
    Ok(query.fetch_optional(db).await?)
}

/// The account's language and time format, as `PUT /api/me/locale` answers.
#[derive(Debug, Serialize, FromRow, PartialEq, Eq)]
pub struct Reading {
    pub locale: Locale,
    pub time_format: TimeFormat,
}

/// Sets the account's language, its time format or both; `None` leaves one
/// as it is. Answers `None` when the row is gone.
pub async fn set_reading(
    db: &PgPool,
    id: Uuid,
    locale: Option<Locale>,
    time_format: Option<TimeFormat>,
) -> Result<Option<Reading>, ApiError> {
    Ok(sqlx::query_as(
        "UPDATE users SET locale = COALESCE($2, locale), \
             time_format = COALESCE($3, time_format) \
         WHERE id = $1 RETURNING locale, time_format",
    )
    .bind(id)
    .bind(locale)
    .bind(time_format)
    .fetch_optional(db)
    .await?)
}
