//! The order an account gave its servers (GEL-189): the rail shows them in
//! it on every device. The server list and the data export read it.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::put;
use serde::Deserialize;
use tracing::warn;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::UserFrame;
use crate::json::Body;
use crate::state::AppState;

use super::account_alive;

/// SQL: the account's own order, over its `server_members m`. A server
/// without a place comes last, by when the account joined.
macro_rules! rail_order {
    () => {
        "m.rail_position NULLS LAST, m.joined_at, m.server_id"
    };
}
pub(crate) use rail_order;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/users/me/server-order", put(set_order))
}

#[derive(Deserialize)]
struct OrderBody {
    server_ids: Option<serde_json::Value>,
}

/// Puts the account's servers in the order of `server_ids`. One the list
/// leaves out, such as a server just joined on another device, keeps its
/// place among the others left out, after the listed ones.
async fn set_order(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<OrderBody>,
) -> Result<StatusCode, ApiError> {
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
    let current: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT m.server_id FROM server_members m WHERE m.user_id = $1 ORDER BY ",
        rail_order!()
    ))
    .bind(user.id)
    .fetch_all(&mut *tx)
    .await?;
    let order = body
        .server_ids
        .as_ref()
        .and_then(|raw| whole_order(raw, &current))
        .ok_or_else(|| ApiError::Validation(FieldErrors::from([("server_ids", "invalid")])))?;
    if order == current {
        return Ok(StatusCode::NO_CONTENT);
    }
    sqlx::query(
        "UPDATE server_members m SET rail_position = o.position - 1 \
         FROM unnest($2::uuid[]) WITH ORDINALITY AS o(id, position) \
         WHERE m.user_id = $1 AND m.server_id = o.id",
    )
    .bind(user.id)
    .bind(&order)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if let Err(error) = state
        .gateway
        .publish_user(user.id, &UserFrame::ServerOrder)
        .await
    {
        warn!(error = error.code(), "server order not announced");
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The ids in `raw`, then those of `current` it leaves out. `None` unless
/// `raw` lists ids of `current`, each once.
fn whole_order(raw: &serde_json::Value, current: &[Uuid]) -> Option<Vec<Uuid>> {
    let mut order: Vec<Uuid> = Vec::with_capacity(current.len());
    for value in raw.as_array()? {
        let id = value.as_str()?.trim().parse().ok()?;
        if order.contains(&id) || !current.contains(&id) {
            return None;
        }
        order.push(id);
    }
    let left_out: Vec<Uuid> = current
        .iter()
        .filter(|id| !order.contains(id))
        .copied()
        .collect();
    order.extend(left_out);
    Some(order)
}
