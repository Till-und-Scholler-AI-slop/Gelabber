//! `GET` and `PUT /api/me/typing-style` (GEL-81): how the account's typing
//! looks to others, on every device. `users.typing_style` is the record; the
//! gateway reads it for each typing frame and adds it there, so a client
//! cannot send a style of its own.

use axum::{Router, extract::State, response::Json, routing::get};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::{session::CurrentUser, validate},
    error::{ApiError, FieldErrors},
    json::Body,
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new().route("/api/me/typing-style", get(read).put(write))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum TypingStyle {
    Dots,
    Pulse,
    Still,
}

impl TypingStyle {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "dots" => Some(Self::Dots),
            "pulse" => Some(Self::Pulse),
            "still" => Some(Self::Still),
            _ => None,
        }
    }

    /// `st` of a typing frame. The default is left out of it.
    pub fn wire(self) -> Option<u8> {
        match self {
            Self::Dots => None,
            Self::Pulse => Some(1),
            Self::Still => Some(2),
        }
    }
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct Saved {
    style: TypingStyle,
}

#[derive(Debug, Default, Deserialize)]
struct Change {
    #[serde(default)]
    style: Option<String>,
}

/// The account's style, `None` when the row is gone.
pub async fn load<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    user: Uuid,
) -> Result<Option<TypingStyle>, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT typing_style FROM users WHERE id = $1")
            .bind(user)
            .fetch_optional(db)
            .await?,
    )
}

async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Saved>, ApiError> {
    let style = load(&state.db, user.id)
        .await?
        .ok_or(ApiError::Unauthenticated)?;
    Ok(Json(Saved { style }))
}

async fn write(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<Change>,
) -> Result<Json<Saved>, ApiError> {
    let mut errors = FieldErrors::new();
    let style = match body.style.as_deref() {
        None => {
            errors.insert("style", "required");
            None
        }
        Some(raw) => TypingStyle::parse(raw).or_else(|| {
            errors.insert("style", "invalid");
            None
        }),
    };
    validate::finish(errors)?;
    sqlx::query_as(
        "UPDATE users SET typing_style = $2 WHERE id = $1 RETURNING typing_style AS style",
    )
    .bind(user.id)
    .bind(style.expect("validated"))
    .fetch_optional(&state.db)
    .await?
    .map(Json)
    // The account went between the extractor and the update.
    .ok_or(ApiError::Unauthenticated)
}
