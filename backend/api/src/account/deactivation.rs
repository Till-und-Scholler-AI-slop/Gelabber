//! Deactivating an account (GEL-287): its owner hides it until they sign in
//! again with `restore: true` (`auth::after_first_factor`), which clears
//! `users.deactivated_at`.
//!
//! The account keeps everything: memberships, roles, friends, requests,
//! blocks, messages, DMs, files and settings. It only has no sessions, and
//! nothing new reaches it: no DM is opened with it, no friend request sent
//! to it, no server handed to it (`user_deactivated`). An operator's block
//! wins over it (`auth::user::refusal`).

use sqlx::PgConnection;
use uuid::Uuid;

use super::deletion::owned_servers;
use crate::error::ApiError;

/// In the caller's transaction, which commits it: marks the account
/// deactivated and removes its sessions and the sign-in tickets that wait
/// for a two-factor code, returning the sessions' hashes for
/// `session::end`. Refuses with `409 owns_servers` while it owns a server,
/// and with `401` when it is under deletion.
///
/// The row lock (`FOR UPDATE`) orders this against a server being created
/// by or handed to the person (`servers::account_alive`), as deletion does.
pub async fn mark_deactivated(
    tx: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<Vec<u8>>, ApiError> {
    let found: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    if found.is_none() {
        return Err(ApiError::Unauthenticated);
    }
    let owned = owned_servers(tx, user_id).await?;
    if !owned.is_empty() {
        return Err(ApiError::OwnsServers(owned));
    }
    sqlx::query(
        "UPDATE users SET deactivated_at = COALESCE(deactivated_at, now()), updated_at = now() \
         WHERE id = $1",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM account_tokens WHERE user_id = $1 AND purpose = 'sign_in'")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    Ok(
        sqlx::query_scalar("DELETE FROM sessions WHERE user_id = $1 RETURNING token_hash")
            .bind(user_id)
            .fetch_all(&mut *tx)
            .await?,
    )
}
