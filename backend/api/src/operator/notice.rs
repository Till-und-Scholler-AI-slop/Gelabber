//! The operators' notice (GEL-308): a short "Wartung" or "Störung" in both
//! languages that every signed-in client shows as a banner. Operators
//! publish it with `PUT /api/operator/notice` and take it down with
//! `DELETE`; everyone signed in reads it with `GET /api/notice`.
//!
//! A notice is never edited. Publishing inserts a new row, with a new id,
//! and removes the previous one, so a client that dismissed one id shows
//! the next. After every change each socket gets `nt` and fetches again.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, put};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::access::Operator;
use super::audit::{self, Action, Targets};
use crate::auth::session::CurrentUser;
use crate::auth::validate;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::BroadcastFrame;
use crate::json::Body;
use crate::state::AppState;

/// Longest text in each language, in characters (the columns' check).
pub const TEXT_MAX: usize = 500;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/notice", get(current))
        .route("/api/operator/notice", put(publish).delete(remove))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Kind {
    Maintenance,
    Outage,
}

impl Kind {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "maintenance" => Some(Self::Maintenance),
            "outage" => Some(Self::Outage),
            _ => None,
        }
    }
}

/// A notice as both clients read it.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Notice {
    pub id: Uuid,
    pub kind: Kind,
    pub text_de: String,
    pub text_en: String,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub published_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct Current {
    pub notice: Option<Notice>,
}

/// `GET /api/notice`: the active notice, `null` without one. One that has
/// ended is not active, even before anyone removed it.
async fn current(
    State(state): State<AppState>,
    _user: CurrentUser,
) -> Result<Json<Current>, ApiError> {
    let notice = sqlx::query_as(
        "SELECT id, kind, text_de, text_en, starts_at, ends_at, created_at AS published_at \
         FROM operator_notices \
         WHERE removed_at IS NULL AND (ends_at IS NULL OR ends_at > now())",
    )
    .fetch_optional(&state.db)
    .await?;
    Ok(Json(Current { notice }))
}

#[derive(Debug, Deserialize)]
pub struct PublishBody {
    // Strings, so that a bad value is a field error, not a plain 400.
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    text_de: Option<String>,
    #[serde(default)]
    text_en: Option<String>,
    /// RFC 3339; absent, `null` or empty: none.
    #[serde(default)]
    starts_at: Option<String>,
    #[serde(default)]
    ends_at: Option<String>,
}

/// A notice to publish, checked.
#[derive(Debug, PartialEq)]
struct Draft {
    kind: Kind,
    text_de: String,
    text_en: String,
    starts_at: Option<DateTime<Utc>>,
    ends_at: Option<DateTime<Utc>>,
}

impl Draft {
    /// Both texts are required and trimmed, at most [`TEXT_MAX`] characters,
    /// with line breaks but no other control characters. A given end lies
    /// after `now` and after a given start.
    fn parse(body: PublishBody, now: DateTime<Utc>) -> Result<Self, ApiError> {
        let mut errors = FieldErrors::new();
        let kind = match body.kind.as_deref() {
            None => {
                errors.insert("kind", "required");
                None
            }
            Some(raw) => Kind::parse(raw).or_else(|| {
                errors.insert("kind", "invalid");
                None
            }),
        };
        let mut text = |field, raw: Option<String>| {
            validate::required_text(
                field,
                raw.as_deref().unwrap_or(""),
                TEXT_MAX,
                true,
                &mut errors,
            )
        };
        let text_de = text("text_de", body.text_de);
        let text_en = text("text_en", body.text_en);
        let starts_at = instant("starts_at", body.starts_at.as_deref(), &mut errors);
        let ends_at = instant("ends_at", body.ends_at.as_deref(), &mut errors);
        if let Some(Some(end)) = ends_at {
            let after_start = starts_at.flatten().is_none_or(|start| start < end);
            if end <= now || !after_start {
                errors.insert("ends_at", "invalid");
            }
        }
        validate::finish(errors)?;
        Ok(Self {
            kind: kind.expect("validated"),
            text_de: text_de.expect("validated"),
            text_en: text_en.expect("validated"),
            starts_at: starts_at.expect("validated"),
            ends_at: ends_at.expect("validated"),
        })
    }
}

/// An optional RFC 3339 instant: `Some(None)` when absent or empty, `None`
/// after recording an error.
fn instant(
    field: &'static str,
    raw: Option<&str>,
    errors: &mut FieldErrors,
) -> Option<Option<DateTime<Utc>>> {
    match raw.map(str::trim) {
        None | Some("") => Some(None),
        Some(raw) => match DateTime::parse_from_rfc3339(raw) {
            Ok(at) => Some(Some(at.with_timezone(&Utc))),
            Err(_) => {
                errors.insert(field, "invalid");
                None
            }
        },
    }
}

/// `PUT /api/operator/notice`: publishes a notice in place of the active
/// one.
async fn publish(
    State(state): State<AppState>,
    op: Operator,
    Body(body): Body<PublishBody>,
) -> Result<Json<Notice>, ApiError> {
    let draft = Draft::parse(body, Utc::now())?;
    let mut tx = state.db.begin().await?;
    remove_active(&mut tx).await?;
    let notice: Notice = sqlx::query_as(
        "INSERT INTO operator_notices (kind, text_de, text_en, starts_at, ends_at, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6) \
         RETURNING id, kind, text_de, text_en, starts_at, ends_at, created_at AS published_at",
    )
    .bind(draft.kind)
    .bind(&draft.text_de)
    .bind(&draft.text_en)
    .bind(draft.starts_at)
    .bind(draft.ends_at)
    .bind(op.user.id)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &op,
        Action::NoticePublish,
        Targets::default(),
        json!({ "notice": notice.id, "kind": notice.kind }),
    )
    .await?;
    tx.commit().await?;
    state.gateway.broadcast(BroadcastFrame::Notice).await;
    Ok(Json(notice))
}

/// `DELETE /api/operator/notice`: takes the active notice down. Without
/// one it changes nothing and still writes its audit row.
async fn remove(State(state): State<AppState>, op: Operator) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.begin().await?;
    let removed = remove_active(&mut tx).await?;
    audit::record(
        &mut tx,
        &op,
        Action::NoticeRemove,
        Targets::default(),
        json!({ "notice": removed }),
    )
    .await?;
    tx.commit().await?;
    if removed.is_some() {
        state.gateway.broadcast(BroadcastFrame::Notice).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Marks the active row removed and returns its id. Locks out other
/// writers until the transaction ends: two publishes at once would each
/// remove the row they saw and then both insert, against the one-active
/// index.
async fn remove_active(conn: &mut PgConnection) -> Result<Option<Uuid>, ApiError> {
    sqlx::query("LOCK TABLE operator_notices IN EXCLUSIVE MODE")
        .execute(&mut *conn)
        .await?;
    Ok(sqlx::query_scalar(
        "UPDATE operator_notices SET removed_at = now() WHERE removed_at IS NULL RETURNING id",
    )
    .fetch_optional(&mut *conn)
    .await?)
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    fn body(value: serde_json::Value) -> PublishBody {
        serde_json::from_value(value).unwrap()
    }

    fn fields(result: Result<Draft, ApiError>) -> FieldErrors {
        match result {
            Err(ApiError::Validation(fields)) => fields,
            other => panic!("expected a validation error, got {other:?}"),
        }
    }

    #[test]
    fn a_draft_is_trimmed_and_keeps_line_breaks() {
        let now = Utc::now();
        let end = now + Duration::hours(2);
        let draft = Draft::parse(
            body(json!({
                "kind": "maintenance",
                "text_de": "  Wartung\r\nab 22 Uhr ",
                "text_en": "Maintenance",
                "starts_at": "",
                "ends_at": end.to_rfc3339(),
            })),
            now,
        )
        .unwrap();
        assert_eq!(
            draft,
            Draft {
                kind: Kind::Maintenance,
                text_de: "Wartung\nab 22 Uhr".into(),
                text_en: "Maintenance".into(),
                starts_at: None,
                ends_at: Some(end),
            }
        );
    }

    #[test]
    fn each_field_names_its_error() {
        let now = Utc::now();
        assert_eq!(
            fields(Draft::parse(body(json!({})), now)),
            FieldErrors::from([
                ("kind", "required"),
                ("text_de", "required"),
                ("text_en", "required"),
            ])
        );
        let long = "x".repeat(TEXT_MAX + 1);
        assert_eq!(
            fields(Draft::parse(
                body(json!({
                    "kind": "party",
                    "text_de": "   ",
                    "text_en": long,
                    "starts_at": "morgen",
                    "ends_at": (now - Duration::minutes(1)).to_rfc3339(),
                })),
                now,
            )),
            FieldErrors::from([
                ("kind", "invalid"),
                ("text_de", "required"),
                ("text_en", "too_long"),
                ("starts_at", "invalid"),
                ("ends_at", "invalid"),
            ])
        );
        // Characters count, not bytes.
        let umlauts = "ä".repeat(TEXT_MAX);
        assert!(
            Draft::parse(
                body(json!({ "kind": "outage", "text_de": umlauts, "text_en": "Outage" })),
                now,
            )
            .is_ok()
        );
    }

    #[test]
    fn the_end_follows_the_start() {
        let now = Utc::now();
        let start = now + Duration::hours(1);
        for end in [start, start - Duration::minutes(1)] {
            assert_eq!(
                fields(Draft::parse(
                    body(json!({
                        "kind": "maintenance",
                        "text_de": "Wartung",
                        "text_en": "Maintenance",
                        "starts_at": start.to_rfc3339(),
                        "ends_at": end.to_rfc3339(),
                    })),
                    now,
                )),
                FieldErrors::from([("ends_at", "invalid")])
            );
        }
    }
}
