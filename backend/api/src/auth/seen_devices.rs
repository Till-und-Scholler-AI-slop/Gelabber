//! The kinds of device an account signed in from (GEL-254): client and
//! system, as `auth::device` reads them. A sign-in from a kind the account
//! did not use in the last 90 days is a new device: its owner gets a mail
//! (`auth::signed_in_parts`) and "Angemeldete Geräte" marks it for a day
//! (`auth::devices`). Two browsers of one kind are the same device here; the
//! notice is a hint, not a security boundary.

use sqlx::PgPool;
use uuid::Uuid;

use super::device::{DeviceClient, DeviceOs};
use crate::error::ApiError;

/// Records a sign-in and answers whether it came from a new device. The
/// account's first sign-in ever is none: there is nothing to compare it to.
pub async fn signed_in(
    db: &PgPool,
    user_id: Uuid,
    client: DeviceClient,
    os: DeviceOs,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "INSERT INTO account_devices_seen AS seen (user_id, client, os, new_at) \
         VALUES ($1, $2, $3, CASE WHEN EXISTS \
             (SELECT 1 FROM account_devices_seen WHERE user_id = $1) THEN now() END) \
         ON CONFLICT (user_id, client, os) DO UPDATE SET last_seen_at = now(), \
             new_at = CASE WHEN seen.last_seen_at < now() - interval '90 days' \
                 THEN now() ELSE seen.new_at END \
         RETURNING COALESCE(new_at = now(), false)",
    )
    .bind(user_id)
    .bind(client)
    .bind(os)
    .fetch_one(db)
    .await?)
}

/// Records that a session on this kind of device was used, so a device that
/// stays signed in for months is still known once it signs in again.
pub async fn used(
    db: &PgPool,
    user_id: Uuid,
    client: DeviceClient,
    os: DeviceOs,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO account_devices_seen (user_id, client, os) VALUES ($1, $2, $3) \
         ON CONFLICT (user_id, client, os) DO UPDATE SET last_seen_at = now()",
    )
    .bind(user_id)
    .bind(client)
    .bind(os)
    .execute(db)
    .await?;
    Ok(())
}
