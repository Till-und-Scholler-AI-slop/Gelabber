//! `/api/servers/{id}/listing`: the owner's listing form. Every member may
//! read it; only the owner saves it. A row exists once the owner saved the
//! form; until then the defaults come back with `language: null`. The
//! description is the server's own (GEL-130): saving the form changes it for
//! the server, and the server's settings change it here.
//!
//! While the operator has the server delisted, a save still goes through
//! and the listing stays hidden (`delisted: true`). The owner and members
//! with `manage_server` also read the operator's reason, end date and
//! contact (`delisting`, GEL-176).

use axum::extract::State;
use axum::response::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use tracing::info;

use super::validate::{self, JoinMode};
use super::{require_enabled, topics};
use crate::auth::session::CurrentUser;
use crate::auth::validate::finish;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::operator::measure::Measure;
use crate::path::Id;
use crate::servers::access;
use crate::servers::audit::{self, Action, Changes, Entry};
use crate::servers::membership::{self, Membership};
use crate::servers::permissions::Permission;
use crate::state::AppState;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new().route("/api/servers/{id}/listing", get(read).put(save))
}

/// The form as the server's members see it.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct ListingSettings {
    pub listed: bool,
    pub description: String,
    /// `null` until the owner first saved the form.
    pub language: Option<String>,
    /// One of [`topics::TOPICS`] (GEL-168), `null` until one was picked.
    pub topic: Option<String>,
    /// The listing's own choice, which counts only while the server asks for
    /// no approval (`servers.join_approval`, GEL-153).
    pub join_mode: String,
    /// The server's tag (GEL-98). It stays stored while the server is not
    /// listed or delisted; only the owner reads it then.
    pub tag: Option<String>,
    pub tag_emoji: Option<String>,
    /// The server's question to who wants to join (GEL-150), and whether they
    /// have to write something.
    pub request_prompt: Option<String>,
    pub message_required: bool,
    /// The operator took the server out of the directory.
    pub delisted: bool,
    /// The first time the owner listed it.
    pub listed_at: Option<DateTime<Utc>>,
    /// The operator's reason, end date and contact while `delisted`, for
    /// the owner and `manage_server`; `null` for everyone else.
    #[sqlx(skip)]
    pub delisting: Option<Measure>,
}

impl ListingSettings {
    /// How strangers get in through the directory, `None` while the listing
    /// does not show; [`super::shown_join_mode`] of a server that is not
    /// blocked and asks for no approval.
    fn shown_join_mode(&self) -> Option<&str> {
        (self.listed && !self.delisted).then_some(self.join_mode.as_str())
    }
}

#[derive(Debug, sqlx::FromRow)]
struct Row {
    #[sqlx(flatten)]
    settings: ListingSettings,
    delisted_reason: Option<String>,
    delisted_until: Option<DateTime<Utc>>,
}

/// The form of an existing server, with the defaults when it has no row,
/// as `member` sees it.
async fn load(
    state: &AppState,
    conn: &mut PgConnection,
    member: &Membership,
) -> Result<ListingSettings, ApiError> {
    let row: Row = sqlx::query_as(
        "SELECT COALESCE(l.listed, false) AS listed, \
                s.description, \
                l.language, l.topic, \
                COALESCE(l.join_mode, $2) AS join_mode, \
                l.tag, l.tag_emoji, \
                s.join_request_prompt AS request_prompt, \
                s.join_message_required AS message_required, \
                s.delisted_at IS NOT NULL AS delisted, \
                l.listed_at, s.delisted_reason, s.delisted_until \
         FROM servers s LEFT JOIN server_listings l ON l.server_id = s.id \
         WHERE s.id = $1",
    )
    .bind(member.server.id)
    .bind(JoinMode::Request.as_str())
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(ApiError::NotFound)?;
    let mut settings = row.settings;
    if settings.shown_join_mode().is_none() && member.require_owner().is_err() {
        settings.tag = None;
        settings.tag_emoji = None;
    }
    if settings.delisted && member.can(Permission::ManageServer) {
        settings.delisting = Some(Measure::new(
            row.delisted_reason,
            row.delisted_until,
            state.operator_contact.as_ref(),
        ));
    }
    Ok(settings)
}

/// `GET /api/servers/{id}/listing` for any member.
async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<ListingSettings>, ApiError> {
    require_enabled(&state)?;
    let member = membership::load(&state.db, server_id, user.id).await?;
    let mut conn = state.db.acquire().await?;
    Ok(Json(load(&state, &mut conn, &member).await?))
}

/// `listed`, `description`, `language` and `join_mode` are required, and
/// `topic` while `listed`. Options, so that a missing one is a
/// field error instead of a `400`. Without `tag` and `tag_emoji`, as from a
/// v0.28 client, the tag stays as it is; with either, both are replaced
/// ([`validate::tag`]). Without `request_prompt` or `message_required`, as
/// from a v0.29 client, that one stays, too; an empty `request_prompt` takes
/// the question away. A v0.29 client sends no `topic` either: the stored one
/// stays, and a server listed without one gets [`topics::OTHER`] (remove in
/// v0.31).
#[derive(Debug, Deserialize)]
pub struct SaveBody {
    #[serde(default)]
    listed: Option<bool>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    topic: Option<String>,
    #[serde(default)]
    join_mode: Option<String>,
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    tag_emoji: Option<String>,
    #[serde(default)]
    request_prompt: Option<String>,
    #[serde(default)]
    message_required: Option<bool>,
}

/// `PUT /api/servers/{id}/listing` for the owner: saves the form and answers
/// it as [`read`] does. Unlisting keeps the row and the pending requests,
/// and so does switching the join mode.
async fn save(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<SaveBody>,
) -> Result<Json<ListingSettings>, ApiError> {
    require_enabled(&state)?;
    // Under the server's lock, so its description cannot be emptied while
    // this lists it (`servers::update_server`).
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require_owner()?;

    let mut errors = FieldErrors::new();
    if body.listed.is_none() {
        errors.insert("listed", "required");
    }
    let listed = body.listed.unwrap_or(false);
    let description = validate::description(body.description.as_deref(), listed, &mut errors);
    let language = validate::language(body.language.as_deref(), &mut errors);
    let topic = body
        .topic
        .as_deref()
        .map(|raw| validate::topic(raw, listed, &mut errors));
    let join_mode = validate::join_mode(body.join_mode.as_deref(), &mut errors);
    let tag_sent = body.tag.is_some() || body.tag_emoji.is_some();
    let tag = validate::tag(
        body.tag.as_deref().unwrap_or_default(),
        body.tag_emoji.as_deref().unwrap_or_default(),
        listed,
        &mut errors,
    );
    let prompt = body
        .request_prompt
        .as_deref()
        .map(|raw| validate::request_prompt("request_prompt", raw, &mut errors));
    finish(errors)?;
    let (tag, tag_emoji) = tag.flatten().unzip();
    let (description, language, join_mode) = (
        description.expect("validated"),
        language.expect("validated"),
        join_mode.expect("validated"),
    );

    // The form as this save finds it, the defaults before the first save.
    let old = load(&state, &mut tx, &member).await?;
    let topic = match topic {
        Some(sent) => sent.flatten(),
        // A v0.29 client (remove in v0.31).
        None => old
            .topic
            .as_deref()
            .or_else(|| listed.then_some(topics::OTHER)),
    };
    if description != old.description {
        sqlx::query("UPDATE servers SET description = $2, updated_at = now() WHERE id = $1")
            .bind(server_id)
            .bind(&description)
            .execute(&mut *tx)
            .await?;
    }
    if prompt.is_some() || body.message_required.is_some() {
        sqlx::query(
            "UPDATE servers SET \
                 join_request_prompt = CASE WHEN $2 THEN $3 ELSE join_request_prompt END, \
                 join_message_required = COALESCE($4, join_message_required) \
             WHERE id = $1",
        )
        .bind(server_id)
        .bind(prompt.is_some())
        .bind(prompt.flatten().flatten())
        .bind(body.message_required)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO server_listings \
             (server_id, listed, language, join_mode, listed_at, tag, tag_emoji, topic) \
         VALUES ($1, $2, $3, $4, CASE WHEN $2 THEN now() END, $6, $7, $8) \
         ON CONFLICT (server_id) DO UPDATE SET \
             listed = EXCLUDED.listed, \
             language = EXCLUDED.language, \
             topic = EXCLUDED.topic, \
             join_mode = EXCLUDED.join_mode, \
             tag = CASE WHEN $5 THEN EXCLUDED.tag ELSE server_listings.tag END, \
             tag_emoji = CASE WHEN $5 THEN EXCLUDED.tag_emoji ELSE server_listings.tag_emoji END, \
             listed_at = COALESCE(server_listings.listed_at, EXCLUDED.listed_at), \
             updated_at = now()",
    )
    .bind(server_id)
    .bind(listed)
    .bind(language)
    .bind(join_mode.as_str())
    .bind(tag_sent)
    .bind(tag)
    .bind(tag_emoji.flatten())
    .bind(topic)
    .execute(&mut *tx)
    .await?;
    let settings = load(&state, &mut tx, &member).await?;
    let changes = Changes::default()
        .field("listed", old.listed, settings.listed)
        .field("description", &old.description, &settings.description)
        .field("language", &old.language, &settings.language)
        .field("topic", &old.topic, &settings.topic)
        .field("join_mode", &old.join_mode, &settings.join_mode)
        .field("tag", &old.tag, &settings.tag)
        .field("tag_emoji", &old.tag_emoji, &settings.tag_emoji)
        .field(
            "request_prompt",
            &old.request_prompt,
            &settings.request_prompt,
        )
        .field(
            "message_required",
            old.message_required,
            settings.message_required,
        );
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerListing).changes(changes),
    )
    .await?;
    tx.commit().await?;
    // The server's own fields and what of the listing the server detail
    // carries; the rest is the directory's.
    if settings.description != old.description
        || settings.request_prompt != old.request_prompt
        || settings.message_required != old.message_required
        || settings.shown_join_mode() != old.shown_join_mode()
    {
        access::publish_changed(&state, server_id).await;
    }
    info!(
        server_id = %server_id,
        listed,
        language,
        join_mode = join_mode.as_str(),
        "listing saved"
    );
    Ok(Json(settings))
}
