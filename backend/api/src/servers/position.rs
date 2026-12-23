//! The order of a server's channels and categories (GEL-174), which holders
//! of `manage_channels` set for every member, one move at a time: two
//! managers who move something at once then keep each other's moves.
//!
//! A channel stands among its siblings: those of its category or, without
//! one, those without one that the clients list with it: voice channels
//! apart, text channels and forums together.

use std::collections::HashSet;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::put;
use serde::Deserialize;
use sqlx::PgConnection;
use tracing::info;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::path::Id;
use crate::state::AppState;

use super::access;
use super::audit::{self, Action, Changes, Entry};
use super::channel::{self, Channel, ChannelKind};
use super::membership;
use super::permissions::Permission;
use super::{validate, visible_to};

/// SQL: the order of a server's `channels c`.
macro_rules! channel_order {
    () => {
        "c.position, c.created_at, c.id"
    };
}
pub(crate) use channel_order;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/channels/{id}/position", put(move_channel))
        .route("/api/categories/{id}/position", put(move_category))
}

#[derive(Debug, Deserialize)]
struct ChannelPlace {
    /// Absent, `null` or `""` for no category.
    category_id: Option<String>,
    /// The channel it goes after; absent, `null` or `""` to go first.
    after: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CategoryPlace {
    /// The category it goes after; absent, `null` or `""` to go first.
    after: Option<String>,
}

fn invalid(field: &'static str) -> ApiError {
    ApiError::Validation(FieldErrors::from([(field, "invalid")]))
}

/// `order` with `id` right after `after`, or before every one of `siblings`.
/// Without siblings it stays where it is.
fn placed(order: &[Uuid], id: Uuid, after: Option<Uuid>, siblings: &HashSet<Uuid>) -> Vec<Uuid> {
    let mut rest: Vec<Uuid> = order.iter().copied().filter(|other| *other != id).collect();
    let at = match after {
        Some(after) => rest
            .iter()
            .position(|other| *other == after)
            .map(|at| at + 1),
        None => rest.iter().position(|other| siblings.contains(other)),
    };
    match at {
        Some(at) => rest.insert(at, id),
        None => return order.to_vec(),
    }
    rest
}

/// Puts the channel into a category, or none, after another channel there.
/// Who sees it and who writes or speaks in it stays as it was, as when
/// `PATCH /api/channels/{id}` changes its category.
async fn move_channel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Body(body): Body<ChannelPlace>,
) -> Result<StatusCode, ApiError> {
    let (member, channel) = channel::channel_for(&state.db, channel_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    let mut errors = FieldErrors::new();
    let category_id = validate::category_id(body.category_id.as_deref(), &mut errors).flatten();
    let after = validate::optional_id(body.after.as_deref(), "after", &mut errors).flatten();
    validate::finish(errors)?;

    let server_id = channel.server_id.ok_or(ApiError::NotFound)?;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let (member, moved) = channel::channel_for_conn(&mut tx, channel_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    let categories = channel::list_categories(&mut *tx, server_id).await?;
    let channels = channel::list_channels(&mut *tx, server_id).await?;
    let order: Vec<Uuid> = channels.iter().map(|channel| channel.id).collect();
    let beside = |other: &Channel| {
        other.id != channel_id
            && other.category_id == category_id
            && (category_id.is_some()
                || (other.kind == ChannelKind::Voice) == (moved.kind == ChannelKind::Voice))
    };
    let siblings: HashSet<Uuid> = channels
        .iter()
        .filter(|other| beside(other))
        .map(|other| other.id)
        .collect();
    let (categories, channels) = visible_to(&member, categories, channels);
    let name_of = |id: Option<Uuid>| {
        categories
            .iter()
            .find(|category| Some(category.id) == id)
            .map(|category| category.name.clone())
    };
    if category_id.is_some() && name_of(category_id).is_none() {
        return Err(invalid("category_id"));
    }
    if let Some(after) = after
        && !channels
            .iter()
            .any(|other| other.id == after && beside(other))
    {
        return Err(invalid("after"));
    }

    let place = placed(&order, channel_id, after, &siblings);
    let among = |order: &[Uuid]| {
        order
            .iter()
            .copied()
            .filter(|id| *id == channel_id || siblings.contains(id))
            .collect::<Vec<_>>()
    };
    let stays = moved.category_id == category_id;
    if stays && among(&place) == among(&order) {
        return Ok(StatusCode::NO_CONTENT);
    }
    save(&mut tx, SAVE_CHANNELS, server_id, &place).await?;
    let mut entry = Entry::new(Action::ChannelMove).target(channel_id, &moved.name);
    if !stays {
        sqlx::query("UPDATE channels SET category_id = $2, updated_at = now() WHERE id = $1")
            .bind(channel_id)
            .bind(category_id)
            .execute(&mut *tx)
            .await?;
        entry = entry.changes(Changes::default().field(
            "category",
            name_of(moved.category_id),
            name_of(category_id),
        ));
    }
    audit::record(&mut tx, server_id, user.id, entry).await?;
    tx.commit().await?;
    info!(server_id = %server_id, channel_id = %channel_id, "channel moved");
    access::publish_changed(&state, server_id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Puts the category, with its channels, after another one.
async fn move_category(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(category_id): Id,
    Body(body): Body<CategoryPlace>,
) -> Result<StatusCode, ApiError> {
    let (member, _) = channel::visible_category(&state.db, category_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    let mut errors = FieldErrors::new();
    let after = validate::optional_id(body.after.as_deref(), "after", &mut errors).flatten();
    validate::finish(errors)?;

    let server_id = member.server.id;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    let categories = channel::list_categories(&mut *tx, server_id).await?;
    let channels = channel::list_channels(&mut *tx, server_id).await?;
    let order: Vec<Uuid> = categories.iter().map(|category| category.id).collect();
    let siblings = order.iter().copied().filter(|id| *id != category_id);
    let siblings: HashSet<Uuid> = siblings.collect();
    let (categories, _) = visible_to(&member, categories, channels);
    let moved = categories
        .iter()
        .find(|category| category.id == category_id)
        .ok_or(ApiError::NotFound)?;
    if let Some(after) = after
        && (after == category_id || !categories.iter().any(|other| other.id == after))
    {
        return Err(invalid("after"));
    }

    let place = placed(&order, category_id, after, &siblings);
    if place == order {
        return Ok(StatusCode::NO_CONTENT);
    }
    save(&mut tx, SAVE_CATEGORIES, server_id, &place).await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::CategoryMove).target(category_id, &moved.name),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, category_id = %category_id, "category moved");
    access::publish_changed(&state, server_id).await;
    Ok(StatusCode::NO_CONTENT)
}

const SAVE_CHANNELS: &str = "UPDATE channels t SET position = o.position - 1 \
     FROM unnest($2::uuid[]) WITH ORDINALITY AS o(id, position) \
     WHERE t.server_id = $1 AND t.id = o.id AND t.position <> o.position - 1";
const SAVE_CATEGORIES: &str = "UPDATE categories t SET position = o.position - 1 \
     FROM unnest($2::uuid[]) WITH ORDINALITY AS o(id, position) \
     WHERE t.server_id = $1 AND t.id = o.id AND t.position <> o.position - 1";

/// Numbers the server's channels or categories as `order` lists them. The
/// caller holds the server's lock.
async fn save(
    db: &mut PgConnection,
    statement: &'static str,
    server_id: Uuid,
    order: &[Uuid],
) -> Result<(), ApiError> {
    sqlx::query(statement)
        .bind(server_id)
        .bind(order)
        .execute(db)
        .await?;
    Ok(())
}
