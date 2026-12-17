//! Usernames (GEL-269): unique per instance, shown as `@lena`, the name a
//! friend request can go by. The rules for their characters are in
//! [`super::validate::username`]; here is who holds one.
//!
//! - A username belongs to one account ([`claim`]). A registration whose
//!   address nobody confirmed yet does not hold its username: whoever
//!   claims it gets it, and the pending account a generated one. So a
//!   mistyped address blocks no name, and whether a name is free says
//!   nothing about which addresses have an account.
//! - A username given up stays reserved for its last owner for
//!   [`HOLD_DAYS`] ([`change`]).
//! - An account changes its username at most [`CHANGES`] times in
//!   [`CHANGE_DAYS`]. Picking one in place of a generated one is free.

use chrono::{DateTime, Duration, Utc};
use rand::RngExt;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::{ApiError, FieldErrors};

pub const HOLD_DAYS: i32 = 30;
pub const CHANGES: usize = 2;
pub const CHANGE_DAYS: i64 = 7;

/// The unique index of `users.username`, as a violation names it.
const UNIQUE: &str = "users_username_key";

/// `422` with `username: taken`: another account has it, or gave it up less
/// than [`HOLD_DAYS`] ago.
pub fn taken() -> ApiError {
    ApiError::Validation(FieldErrors::from([("username", "taken")]))
}

/// Whether `err` is a write that lost a username to another account.
pub fn lost(err: &sqlx::Error) -> bool {
    matches!(err, sqlx::Error::Database(err) if err.constraint() == Some(UNIQUE))
}

/// Whether `username` is free for `account` (`None`: a new one).
pub async fn available(
    conn: &mut PgConnection,
    username: &str,
    account: Option<Uuid>,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM users \
                            WHERE username = $1 AND id IS DISTINCT FROM $2 \
                                AND NOT (registration_pending AND email_verified_at IS NULL)) \
            AND NOT EXISTS (SELECT 1 FROM released_usernames \
                            WHERE username = $1 AND user_id IS DISTINCT FROM $2 \
                                AND released_at > now() - make_interval(days => $3))",
    )
    .bind(username)
    .bind(account)
    .bind(HOLD_DAYS)
    .fetch_one(conn)
    .await?)
}

/// Makes `username` free to write for `account` in the caller's
/// transaction, or refuses with [`taken`].
pub async fn claim(
    conn: &mut PgConnection,
    username: &str,
    account: Option<Uuid>,
) -> Result<(), ApiError> {
    if !available(conn, username, account).await? {
        return Err(taken());
    }
    let pending: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM users WHERE username = $1 AND id IS DISTINCT FROM $2 FOR UPDATE",
    )
    .bind(username)
    .bind(account)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some((id, name)) = pending {
        let other = generate(conn, &name).await?;
        sqlx::query(
            "UPDATE users SET username = $2, username_chosen = false \
             WHERE id = $1 AND registration_pending AND email_verified_at IS NULL",
        )
        .bind(id)
        .bind(other)
        .execute(&mut *conn)
        .await?;
    }
    sqlx::query(
        "DELETE FROM released_usernames \
         WHERE username = $1 OR released_at <= now() - make_interval(days => $2)",
    )
    .bind(username)
    .bind(HOLD_DAYS)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The username a new account is written with and whether its owner picked
/// it: the one they typed, [`claim`]ed, or a generated one.
pub async fn for_account(
    conn: &mut PgConnection,
    typed: Option<&str>,
    name: &str,
    account: Option<Uuid>,
) -> Result<(String, bool), ApiError> {
    match typed {
        Some(username) => {
            claim(conn, username, account).await?;
            Ok((username.to_owned(), true))
        }
        // remove in v0.23: only v0.21 clients register without a username.
        None => Ok((generate(conn, name).await?, false)),
    }
}

/// A username nobody has or had lately: `name` in its characters, as the
/// migration writes them (`username_base`), and some digits.
async fn generate(conn: &mut PgConnection, name: &str) -> Result<String, ApiError> {
    for digits in [4, 4, 4, 6, 6, 8, 8, 8] {
        let number = rand::rng().random_range(10_u32.pow(digits - 1)..10_u32.pow(digits));
        let free: Option<String> = sqlx::query_scalar(
            "SELECT username FROM (SELECT username_base($1) || $2 AS username) candidate \
             WHERE NOT EXISTS (SELECT 1 FROM users u WHERE u.username = candidate.username) \
               AND NOT EXISTS (SELECT 1 FROM released_usernames r \
                               WHERE r.username = candidate.username)",
        )
        .bind(name)
        .bind(number.to_string())
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(username) = free {
            return Ok(username);
        }
    }
    Err(ApiError::Internal("no free username".into()))
}

/// Gives `account` the username its owner picked, in the caller's
/// transaction. Past the limit: `409 username_change_limit`.
pub async fn change(
    conn: &mut PgConnection,
    account: Uuid,
    username: &str,
) -> Result<(), ApiError> {
    let current: Option<(String, bool, Vec<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT username, username_chosen, username_changed_at FROM users \
         WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(account)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((old, chosen, mut changes)) = current else {
        return Err(ApiError::Unauthenticated);
    };
    if old != username {
        if chosen {
            let now = Utc::now();
            count_change(&mut changes, now)
                .map_err(|retry_after| ApiError::UsernameChangeLimit { retry_after })?;
        }
        claim(conn, username, Some(account)).await?;
    }
    sqlx::query(
        "UPDATE users SET username = $2, username_chosen = true, username_changed_at = $3, \
             updated_at = now() WHERE id = $1",
    )
    .bind(account)
    .bind(username)
    .bind(&changes)
    .execute(&mut *conn)
    .await
    .map_err(|err| if lost(&err) { taken() } else { err.into() })?;
    if old != username {
        sqlx::query("INSERT INTO released_usernames (username, user_id) VALUES ($1, $2)")
            .bind(&old)
            .bind(account)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// The owner of `account` is content with the username they have. It names
/// none, so an answer from a stale dialog takes back no later choice.
pub async fn keep(conn: &mut PgConnection, account: Uuid) -> Result<(), ApiError> {
    sqlx::query("UPDATE users SET username_chosen = true WHERE id = $1")
        .bind(account)
        .execute(conn)
        .await?;
    Ok(())
}

/// Adds a change made `now` to the ones that still count, or says in how
/// many seconds the next one is allowed.
fn count_change(changes: &mut Vec<DateTime<Utc>>, now: DateTime<Utc>) -> Result<(), u64> {
    let window = Duration::days(CHANGE_DAYS);
    changes.retain(|at| *at + window > now);
    changes.sort_unstable();
    if changes.len() >= CHANGES {
        let free_at = changes[changes.len() - CHANGES] + window;
        return Err((free_at - now).num_seconds().max(1) as u64);
    }
    changes.push(now);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_changes_fit_into_seven_days() {
        let start: DateTime<Utc> = "2026-12-01T12:00:00Z".parse().unwrap();
        let day = |n| start + Duration::days(n);
        let mut changes = Vec::new();
        assert_eq!(count_change(&mut changes, day(0)), Ok(()));
        assert_eq!(count_change(&mut changes, day(2)), Ok(()));
        assert_eq!(count_change(&mut changes, day(3)), Err(4 * 24 * 3600));
        assert_eq!(count_change(&mut changes, day(7)), Ok(()));
        assert_eq!(changes, [day(2), day(7)], "only what still counts is kept");
        assert_eq!(count_change(&mut changes, day(8)), Err(24 * 3600));
    }
}
