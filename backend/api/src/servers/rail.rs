//! How an account arranged its servers on its rail: their order (GEL-189)
//! and the folders it groups them into (GEL-192), the same on every device.
//! The server list and the data export read it.
//!
//! A folder holds two servers or more: a layout with a smaller one is saved
//! without it, and a membership that ends dissolves the folder it leaves with
//! one server (the trigger of migration 0145).

use std::collections::HashSet;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::put;
use serde::{Deserialize, Serialize};
use sqlx::types::Json;
use tracing::warn;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::UserFrame;
use crate::json::Body;
use crate::state::AppState;

use super::{account_alive, validate};

/// The longest name of a folder, in characters.
const FOLDER_NAME_MAX: usize = 32;

/// SQL: the account's own order, over its `server_members m`. A server
/// without a place comes last, by when the account joined. The servers of a
/// folder follow one another.
macro_rules! rail_order {
    () => {
        "m.rail_position NULLS LAST, m.joined_at, m.server_id"
    };
}
pub(crate) use rail_order;

/// SQL: the folder of `server_members m` as a [`RailFolder`], or NULL.
macro_rules! rail_folder {
    () => {
        "(SELECT jsonb_build_object('id', f.id, 'name', f.name, 'color', f.color) \
            FROM rail_folders f WHERE f.user_id = m.user_id AND f.id = m.rail_folder_id) \
             AS rail_folder"
    };
}
pub(crate) use rail_folder;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/users/me/rail", put(set_rail))
}

/// A folder as each of its servers names it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RailFolder {
    pub id: Uuid,
    /// `None`: the clients list its servers' names instead.
    pub name: Option<String>,
    /// One of [`validate::PALETTE`].
    pub color: Option<String>,
}

#[derive(Deserialize)]
struct RailBody {
    items: Option<serde_json::Value>,
}

/// `{"server": id}` or `{"folder": {…}}`, top to bottom.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Item {
    Server(Uuid),
    Folder(FolderItem),
}

#[derive(Deserialize)]
struct FolderItem {
    #[serde(flatten)]
    folder: RailFolder,
    servers: Vec<Uuid>,
}

/// The account's servers, top to bottom, each with its folder.
type Layout = Vec<(Uuid, Option<RailFolder>)>;

/// Arranges the account's servers as `items` lists them. One the list leaves
/// out, such as a server just joined on another device, keeps its place among
/// the others left out, after the listed ones and in no folder.
async fn set_rail(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<RailBody>,
) -> Result<StatusCode, ApiError> {
    let listed = parse(body.items)?;
    let mut tx = state.db.begin().await?;
    if !account_alive(&mut tx, user.id).await? {
        return Err(ApiError::Unauthenticated);
    }
    // In one order, so that two devices saving at once wait for each other.
    sqlx::query(
        "SELECT 1 FROM server_members WHERE user_id = $1 ORDER BY server_id FOR NO KEY UPDATE",
    )
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    let current: Vec<(Uuid, Option<Json<RailFolder>>)> = sqlx::query_as(concat!(
        "SELECT m.server_id, ",
        rail_folder!(),
        " FROM server_members m WHERE m.user_id = $1 ORDER BY ",
        rail_order!()
    ))
    .bind(user.id)
    .fetch_all(&mut *tx)
    .await?;
    let current: Layout = current
        .into_iter()
        .map(|(server, folder)| (server, folder.map(|Json(folder)| folder)))
        .collect();
    let layout = whole_layout(listed, &current)
        .ok_or_else(|| ApiError::Validation(FieldErrors::from([("items", "invalid")])))?;
    if layout == current {
        return Ok(StatusCode::NO_CONTENT);
    }
    save(&mut tx, user.id, layout).await?;
    tx.commit().await?;
    if let Err(error) = state.gateway.publish_user(user.id, &UserFrame::Rail).await {
        warn!(error = error.code(), "rail layout not announced");
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Replaces the account's folders and every server's place. The caller holds
/// the account's memberships locked.
async fn save(tx: &mut sqlx::PgConnection, user_id: Uuid, layout: Layout) -> Result<(), ApiError> {
    let (servers, folders): (Vec<Uuid>, Vec<Option<RailFolder>>) = layout.into_iter().unzip();
    let folder_ids: Vec<Option<Uuid>> = folders
        .iter()
        .map(|folder| folder.as_ref().map(|folder| folder.id))
        .collect();
    let mut folders: Vec<RailFolder> = folders.into_iter().flatten().collect();
    folders.dedup_by_key(|folder| folder.id);
    sqlx::query("DELETE FROM rail_folders WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    for folder in folders {
        sqlx::query("INSERT INTO rail_folders (user_id, id, name, color) VALUES ($1, $2, $3, $4)")
            .bind(user_id)
            .bind(folder.id)
            .bind(folder.name)
            .bind(folder.color)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "UPDATE server_members m SET rail_position = o.position - 1, rail_folder_id = o.folder \
         FROM unnest($2::uuid[], $3::uuid[]) WITH ORDINALITY AS o(id, folder, position) \
         WHERE m.user_id = $1 AND m.server_id = o.id",
    )
    .bind(user_id)
    .bind(servers)
    .bind(folder_ids)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// The servers `raw` lists, each once, with their folders: a name is trimmed
/// and a blank one is none, and a folder of fewer than two servers is gone.
fn parse(raw: Option<serde_json::Value>) -> Result<Layout, ApiError> {
    let invalid = || ApiError::Validation(FieldErrors::from([("items", "invalid")]));
    let items: Vec<Item> = raw
        .and_then(|raw| serde_json::from_value(raw).ok())
        .ok_or_else(invalid)?;
    let mut errors = FieldErrors::new();
    let mut folders = HashSet::new();
    let mut layout = Layout::new();
    for item in items {
        match item {
            Item::Server(server) => layout.push((server, None)),
            Item::Folder(FolderItem { folder, servers }) => {
                if !folders.insert(folder.id) {
                    return Err(invalid());
                }
                let name = folder
                    .name
                    .and_then(|raw| validate::line("name", &raw, FOLDER_NAME_MAX, &mut errors))
                    .filter(|name| !name.is_empty());
                if let Some(color) = &folder.color
                    && !validate::PALETTE.contains(&color.as_str())
                {
                    errors.insert("color", "invalid");
                }
                let folder = (servers.len() >= 2).then_some(RailFolder { name, ..folder });
                layout.extend(servers.into_iter().map(|server| (server, folder.clone())));
            }
        }
    }
    let distinct: HashSet<Uuid> = layout.iter().map(|(server, _)| *server).collect();
    if distinct.len() != layout.len() {
        return Err(invalid());
    }
    validate::finish(errors)?;
    Ok(layout)
}

/// `listed`, then the servers of `current` it leaves out. `None` if it names
/// a server that is not in `current`.
fn whole_layout(mut listed: Layout, current: &Layout) -> Option<Layout> {
    let known: HashSet<Uuid> = current.iter().map(|(server, _)| *server).collect();
    let named: HashSet<Uuid> = listed.iter().map(|(server, _)| *server).collect();
    if !named.is_subset(&known) {
        return None;
    }
    let left_out = current.iter().filter(|(server, _)| !named.contains(server));
    listed.extend(left_out.map(|(server, _)| (*server, None)));
    Some(listed)
}
