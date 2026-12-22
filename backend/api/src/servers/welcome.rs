//! The welcome text of a server (GEL-156): what the overview shows at its
//! top, to members only. It is written with `PATCH /api/servers/{id}` and
//! read with the server's detail. The text is a message's, by the same
//! rules, but it mentions nobody and gets no link previews.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgConnection, PgExecutor};
use uuid::Uuid;

use crate::error::ApiError;

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Welcome {
    pub text: String,
    /// When the text last changed: a client that collapsed it shows it
    /// again from then on.
    pub updated_at: DateTime<Utc>,
}

pub async fn load(db: impl PgExecutor<'_>, server_id: Uuid) -> Result<Option<Welcome>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT welcome_text AS text, welcome_updated_at AS updated_at FROM servers \
         WHERE id = $1 AND welcome_text IS NOT NULL",
    )
    .bind(server_id)
    .fetch_optional(db)
    .await?)
}

/// Stores `text`, empty for none, and says whether that changed anything.
pub async fn store(db: &mut PgConnection, server_id: Uuid, text: &str) -> Result<bool, ApiError> {
    let changed = sqlx::query(
        "UPDATE servers \
         SET welcome_text = NULLIF($2, ''), \
             welcome_updated_at = CASE WHEN $2 <> '' THEN now() END \
         WHERE id = $1 AND welcome_text IS DISTINCT FROM NULLIF($2, '')",
    )
    .bind(server_id)
    .bind(text)
    .execute(db)
    .await?;
    Ok(changed.rows_affected() > 0)
}
