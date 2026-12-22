//! `/api/servers/{id}/safety`: a server's spam limits (GEL-154).
//!
//! A server may cap the distinct users and roles one message names
//! (`mention_limit`); members holding `manage_server` or `moderate_members`
//! are exempt, and DMs have no limit. It may also block words in member
//! names: someone whose name contains one cannot join, by invite, by the
//! directory or by a request to join. A name is global, so a rename is not
//! refused; moderators see who matches in `flagged_members` instead.
//!
//! Raid protection (GEL-157): a new member may wait before writing,
//! reacting and voice (`wait_minutes` after joining, and with
//! `min_account_age_days` until their account is that old); the owner and
//! holders of a custom role that members cannot pick do not wait. The SQL function
//! `server_member_waiting_until` decides who waits; `Membership` carries
//! its answer. Moderators may also pause joins ([`JoinsPause`],
//! `/api/servers/{id}/joins-pause`): invites, the directory and requests to
//! join refuse with `joins_paused` until it ends or is resumed, and with
//! `dms` people who share only paused servers start no new DM.
//!
//! Reading needs `manage_server` or `moderate_members`, writing
//! `manage_server`; pausing and resuming need either. A change writes a
//! server audit entry (GEL-140).

use std::collections::HashSet;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, put};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use tracing::info;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::path::Id;
use crate::servers::access;
use crate::servers::audit::{self, Action, Changes, Entry};
use crate::servers::membership::{self, Membership};
use crate::servers::permissions::Permission;
use crate::servers::validate::finish;
use crate::state::AppState;

/// The lowest and highest `mention_limit` a server may set.
pub const MENTION_LIMIT_MIN: u8 = 5;
pub const MENTION_LIMIT_MAX: u8 = 100;
/// Blocked words per server, and characters per word.
pub const WORDS_MAX: usize = 100;
pub const WORD_MAX: usize = 32;
/// The waiting periods a server may set, in minutes.
pub const WAIT_MINUTES: [i64; 4] = [5, 10, 60, 1440];
/// The account ages a server may ask for, in days.
pub const ACCOUNT_AGE_DAYS: [i64; 2] = [1, 7];
/// How long a pause of joins may last, in hours; `null` lasts until resumed.
pub const PAUSE_HOURS: [i64; 3] = [1, 6, 24];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/safety", get(get_safety).put(put_safety))
        .route(
            "/api/servers/{id}/joins-pause",
            put(pause_joins).delete(resume_joins),
        )
}

/// A server's limits as stored; without a row, none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Safety {
    pub mention_limit: Option<u8>,
    /// Trimmed, lowercased, unique, in the order they were set.
    pub blocked_name_words: Vec<String>,
    /// One of [`WAIT_MINUTES`]; `None` is off.
    pub wait_minutes: Option<i32>,
    /// One of [`ACCOUNT_AGE_DAYS`]; `None` is off.
    pub min_account_age_days: Option<i32>,
    /// The pause of joins while it is active. Read here, written only by
    /// `/api/servers/{id}/joins-pause`.
    pub joins_pause: Option<JoinsPause>,
}

/// A pause of joins while it is active (GEL-157). The view
/// `server_joins_pauses` decides that, against the database clock; every
/// reader goes through it, so a pause that has run out counts nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, FromRow)]
pub struct JoinsPause {
    /// When it ends; `None` lasts until a moderator resumes.
    pub until: Option<DateTime<Utc>>,
    /// It also keeps people who share only paused servers from starting a
    /// DM.
    pub dms: bool,
}

impl Safety {
    pub async fn load<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
        db: E,
        server_id: Uuid,
    ) -> Result<Self, ApiError> {
        type Row = (
            Option<i16>,
            Vec<String>,
            Option<i32>,
            Option<i32>,
            Option<DateTime<Utc>>,
            Option<bool>,
        );
        let row: Option<Row> = sqlx::query_as(
            "SELECT sf.mention_limit, sf.blocked_name_words, sf.wait_minutes, \
                    sf.min_account_age_days, p.until, p.dms \
             FROM server_safety sf \
             LEFT JOIN server_joins_pauses p ON p.server_id = sf.server_id \
             WHERE sf.server_id = $1",
        )
        .bind(server_id)
        .fetch_optional(db)
        .await?;
        let Some((limit, words, wait_minutes, min_account_age_days, until, dms)) = row else {
            return Ok(Self::default());
        };
        Ok(Self {
            // The column's check keeps it within 5..=100.
            mention_limit: limit.and_then(|limit| u8::try_from(limit).ok()),
            blocked_name_words: words,
            wait_minutes,
            min_account_age_days,
            joins_pause: dms.map(|dms| JoinsPause { until, dms }),
        })
    }

    /// `403 joins_paused` while a pause of joins is active.
    pub fn allow_join(&self) -> Result<(), ApiError> {
        match self.joins_pause {
            Some(_) => Err(ApiError::JoinsPaused),
            None => Ok(()),
        }
    }

    /// `422 too_many_mentions` for a message naming `count` distinct users
    /// and roles above the limit, unless the author is `exempt`.
    pub fn allow_mentions(&self, count: usize, exempt: bool) -> Result<(), ApiError> {
        match self.mention_limit {
            Some(limit) if !exempt && count > usize::from(limit) => {
                Err(ApiError::TooManyMentions { limit })
            }
            _ => Ok(()),
        }
    }

    /// `403 name_blocked` for a name containing a blocked word.
    pub fn allow_name(&self, name: &str) -> Result<(), ApiError> {
        if name_blocked(&self.blocked_name_words, name) {
            Err(ApiError::NameBlocked)
        } else {
            Ok(())
        }
    }
}

/// Whether `name` contains one of `words` (already lowercase), ignoring
/// case: as a whole word or as part of one.
pub fn name_blocked(words: &[String], name: &str) -> bool {
    let name = name.to_lowercase();
    words.iter().any(|word| name.contains(word.as_str()))
}

/// Whether a member may name more users and roles than the limit allows,
/// read the safety settings and pause or resume joins.
pub fn exempt(member: &Membership) -> bool {
    member.can(Permission::ManageServer) || member.can(Permission::ModerateMembers)
}

/// `mention_limit`: `null` or 5–100.
pub fn mention_limit(raw: Option<i64>, errors: &mut FieldErrors) -> Option<Option<u8>> {
    match raw {
        None => Some(None),
        Some(value) => match u8::try_from(value) {
            Ok(limit) if (MENTION_LIMIT_MIN..=MENTION_LIMIT_MAX).contains(&limit) => {
                Some(Some(limit))
            }
            _ => {
                errors.insert("mention_limit", "invalid");
                None
            }
        },
    }
}

/// A setting that is off (`null` or absent) or one of `allowed`; anything
/// else is `field: invalid`.
pub fn one_of(
    raw: &serde_json::Value,
    allowed: &[i64],
    field: &'static str,
    errors: &mut FieldErrors,
) -> Option<Option<i32>> {
    if raw.is_null() {
        return Some(None);
    }
    match raw.as_i64().filter(|value| allowed.contains(value)) {
        Some(value) => Some(i32::try_from(value).ok()),
        None => {
            errors.insert(field, "invalid");
            None
        }
    }
}

/// `blocked_name_words`: trimmed and lowercased, empty ones and repeats
/// dropped, order kept; at most 100 of at most 32 characters, no control
/// characters.
pub fn blocked_name_words(raw: &[String], errors: &mut FieldErrors) -> Option<Vec<String>> {
    let mut seen = HashSet::new();
    let words: Vec<String> = raw
        .iter()
        .map(|word| word.trim().to_lowercase())
        .filter(|word| !word.is_empty() && seen.insert(word.clone()))
        .collect();
    let code = if words.len() > WORDS_MAX {
        Some("too_many")
    } else if words.iter().any(|word| word.chars().any(char::is_control)) {
        Some("invalid")
    } else if words.iter().any(|word| word.chars().count() > WORD_MAX) {
        Some("too_long")
    } else {
        None
    };
    match code {
        Some(code) => {
            errors.insert("blocked_name_words", code);
            None
        }
        None => Some(words),
    }
}

#[derive(Debug, Deserialize)]
pub struct SafetyBody {
    #[serde(default)]
    pub mention_limit: Option<i64>,
    #[serde(default)]
    pub blocked_name_words: Vec<String>,
    /// One of [`WAIT_MINUTES`]; `null` or absent is off.
    #[serde(default)]
    pub wait_minutes: serde_json::Value,
    /// One of [`ACCOUNT_AGE_DAYS`]; `null` or absent is off.
    #[serde(default)]
    pub min_account_age_days: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct SafetyView {
    pub mention_limit: Option<u8>,
    pub blocked_name_words: Vec<String>,
    /// Members whose name contains a blocked word, the owner included.
    pub flagged_members: Vec<Uuid>,
    pub wait_minutes: Option<i32>,
    pub min_account_age_days: Option<i32>,
    pub joins_pause: Option<JoinsPause>,
}

#[derive(Debug, Deserialize)]
pub struct PauseBody {
    /// One of [`PAUSE_HOURS`]; `null` or absent lasts until resumed.
    #[serde(default)]
    pub hours: serde_json::Value,
    #[serde(default)]
    pub dms: bool,
}

async fn get_safety(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<SafetyView>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    require_moderator(&member)?;
    let safety = Safety::load(&state.db, server_id).await?;
    view(&state, server_id, safety).await.map(Json)
}

fn require_moderator(member: &Membership) -> Result<(), ApiError> {
    if exempt(member) {
        Ok(())
    } else {
        Err(ApiError::Forbidden(
            "You need the manage_server or moderate_members permission.",
        ))
    }
}

async fn put_safety(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<SafetyBody>,
) -> Result<Json<SafetyView>, ApiError> {
    let mut errors = FieldErrors::new();
    let limit = mention_limit(body.mention_limit, &mut errors);
    let words = blocked_name_words(&body.blocked_name_words, &mut errors);
    let wait = one_of(
        &body.wait_minutes,
        &WAIT_MINUTES,
        "wait_minutes",
        &mut errors,
    );
    let age = one_of(
        &body.min_account_age_days,
        &ACCOUNT_AGE_DAYS,
        "min_account_age_days",
        &mut errors,
    );
    // A waiting setting changes who acts with the timeout flags, so the
    // write runs under the exclusive server lock like every access change.
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::ManageServer)?;
    finish(errors)?;
    let old = Safety::load(&mut *tx, server_id).await?;
    let safety = Safety {
        mention_limit: limit.expect("validated"),
        blocked_name_words: words.expect("validated"),
        wait_minutes: wait.expect("validated"),
        min_account_age_days: age.expect("validated"),
        joins_pause: old.joins_pause,
    };
    let waits_changed = (old.wait_minutes, old.min_account_age_days)
        != (safety.wait_minutes, safety.min_account_age_days);
    let before = if waits_changed {
        Some(access::snapshot(&mut tx, server_id).await?)
    } else {
        None
    };
    sqlx::query(
        "INSERT INTO server_safety \
             (server_id, mention_limit, blocked_name_words, wait_minutes, min_account_age_days) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (server_id) DO UPDATE \
         SET mention_limit = EXCLUDED.mention_limit, \
             blocked_name_words = EXCLUDED.blocked_name_words, \
             wait_minutes = EXCLUDED.wait_minutes, \
             min_account_age_days = EXCLUDED.min_account_age_days, updated_at = now()",
    )
    .bind(server_id)
    .bind(safety.mention_limit.map(i16::from))
    .bind(&safety.blocked_name_words)
    .bind(safety.wait_minutes)
    .bind(safety.min_account_age_days)
    .execute(&mut *tx)
    .await?;
    if let Some(before) = &before {
        let after = access::snapshot(&mut tx, server_id).await?;
        access::after_change(&state, server_id, before, &after).await?;
    }
    let changes = Changes::default()
        .field("mention_limit", old.mention_limit, safety.mention_limit)
        .field(
            "blocked_name_words",
            &old.blocked_name_words,
            &safety.blocked_name_words,
        )
        .field("wait_minutes", old.wait_minutes, safety.wait_minutes)
        .field(
            "min_account_age_days",
            old.min_account_age_days,
            safety.min_account_age_days,
        );
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerSafety).changes(changes),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, "server safety changed");
    if waits_changed {
        access::announce(&state, server_id).await;
    }
    view(&state, server_id, safety).await.map(Json)
}

/// `PUT /api/servers/{id}/joins-pause`: pauses joins for `hours`, or until
/// resumed, replacing a running pause. Under the exclusive server lock, so
/// no join that started before it commits after it.
async fn pause_joins(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<PauseBody>,
) -> Result<Json<JoinsPause>, ApiError> {
    let mut errors = FieldErrors::new();
    let hours = one_of(&body.hours, &PAUSE_HOURS, "hours", &mut errors);
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    require_moderator(&member)?;
    finish(errors)?;
    let old = Safety::load(&mut *tx, server_id).await?.joins_pause;
    let pause: JoinsPause = sqlx::query_as(
        "INSERT INTO server_safety (server_id, joins_paused_at, joins_paused_until, dms_paused) \
         VALUES ($1, now(), now() + make_interval(hours => $2), $3) \
         ON CONFLICT (server_id) DO UPDATE \
         SET joins_paused_at = EXCLUDED.joins_paused_at, \
             joins_paused_until = EXCLUDED.joins_paused_until, \
             dms_paused = EXCLUDED.dms_paused, updated_at = now() \
         RETURNING joins_paused_until AS until, dms_paused AS dms",
    )
    .bind(server_id)
    .bind(hours.expect("validated"))
    .bind(body.dms)
    .fetch_one(&mut *tx)
    .await?;
    // `None` before is no pause, apart from `Some(None)`, a pause until
    // resumed: a new pause names both fields.
    let changes = Changes::default()
        .field(
            "joins_paused_until",
            old.map(|old| old.until),
            Some(pause.until),
        )
        .field("dms_paused", old.map(|old| old.dms), Some(pause.dms));
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerJoinsPause).changes(changes),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, until = ?pause.until, dms = pause.dms, "joins paused");
    access::publish_changed(&state, server_id).await;
    Ok(Json(pause))
}

/// `DELETE /api/servers/{id}/joins-pause`: resumes joins; `204` also when
/// none was paused. Only an active pause is logged and announced.
async fn resume_joins(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<StatusCode, ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    require_moderator(&member)?;
    let active = Safety::load(&mut *tx, server_id)
        .await?
        .joins_pause
        .is_some();
    sqlx::query(
        "UPDATE server_safety \
         SET joins_paused_at = NULL, joins_paused_until = NULL, dms_paused = false, \
             updated_at = now() \
         WHERE server_id = $1 AND joins_paused_at IS NOT NULL",
    )
    .bind(server_id)
    .execute(&mut *tx)
    .await?;
    if active {
        audit::record(
            &mut tx,
            server_id,
            user.id,
            Entry::new(Action::ServerJoinsResume),
        )
        .await?;
    }
    tx.commit().await?;
    if active {
        info!(server_id = %server_id, "joins resumed");
        access::publish_changed(&state, server_id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn view(state: &AppState, server_id: Uuid, safety: Safety) -> Result<SafetyView, ApiError> {
    let flagged_members = if safety.blocked_name_words.is_empty() {
        Vec::new()
    } else {
        // The account name and the nickname in the server (GEL-91): either
        // can show a blocked word.
        let members: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
            "SELECT m.user_id, u.name, m.nickname FROM server_members m \
             JOIN users u ON u.id = m.user_id \
             WHERE m.server_id = $1 ORDER BY m.joined_at, m.user_id",
        )
        .bind(server_id)
        .fetch_all(&state.db)
        .await?;
        let blocked = |name: &str| name_blocked(&safety.blocked_name_words, name);
        members
            .into_iter()
            .filter(|(_, name, nickname)| blocked(name) || nickname.as_deref().is_some_and(blocked))
            .map(|(id, _, _)| id)
            .collect()
    };
    Ok(SafetyView {
        mention_limit: safety.mention_limit,
        blocked_name_words: safety.blocked_name_words,
        flagged_members,
        wait_minutes: safety.wait_minutes,
        min_account_age_days: safety.min_account_age_days,
        joins_pause: safety.joins_pause,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn a_blocked_word_matches_whole_or_part_of_a_word_in_any_case() {
        let blocked = words(&["spam", "ärger"]);
        assert!(name_blocked(&blocked, "Spam"));
        assert!(name_blocked(&blocked, "SPAMBOT 3000"));
        assert!(name_blocked(&blocked, "the spammer"));
        assert!(name_blocked(&blocked, "ÄRGERLICH"));
        assert!(!name_blocked(&blocked, "Sp am"));
        assert!(!name_blocked(&blocked, "Arger"));
        assert!(!name_blocked(&[], "spam"));
    }

    #[test]
    fn the_limit_refuses_only_above_it_and_spares_the_exempt() {
        let limited = Safety {
            mention_limit: Some(5),
            ..Safety::default()
        };
        assert!(limited.allow_mentions(5, false).is_ok());
        assert!(matches!(
            limited.allow_mentions(6, false),
            Err(ApiError::TooManyMentions { limit: 5 })
        ));
        assert!(limited.allow_mentions(6, true).is_ok());
        assert!(Safety::default().allow_mentions(1000, false).is_ok());
    }

    #[test]
    fn words_are_cleaned_up_in_order() {
        let mut errors = FieldErrors::new();
        let cleaned = blocked_name_words(
            &words(&["  Spam ", "", "bot", "SPAM", "   ", "Bot", "Ärger"]),
            &mut errors,
        );
        assert!(errors.is_empty());
        assert_eq!(cleaned, Some(words(&["spam", "bot", "ärger"])));
    }

    #[test]
    fn words_are_validated() {
        let check = |raw: Vec<String>| {
            let mut errors = FieldErrors::new();
            blocked_name_words(&raw, &mut errors);
            errors.get("blocked_name_words").copied()
        };
        let many: Vec<String> = (0..=WORDS_MAX).map(|n| format!("w{n}")).collect();
        assert_eq!(check(many), Some("too_many"));
        // Repeats count once.
        let repeated: Vec<String> = (0..=WORDS_MAX).map(|_| "w".to_owned()).collect();
        assert_eq!(check(repeated), None);
        assert_eq!(check(vec!["ä".repeat(WORD_MAX)]), None);
        assert_eq!(check(vec!["ä".repeat(WORD_MAX + 1)]), Some("too_long"));
        assert_eq!(check(words(&["a\u{7}b"])), Some("invalid"));
    }

    #[test]
    fn a_setting_is_off_or_one_of_its_values() {
        let check = |raw: serde_json::Value| {
            let mut errors = FieldErrors::new();
            let parsed = one_of(&raw, &WAIT_MINUTES, "wait_minutes", &mut errors);
            (parsed, errors.get("wait_minutes").copied())
        };
        assert_eq!(check(serde_json::Value::Null), (Some(None), None));
        assert_eq!(check(serde_json::json!(5)), (Some(Some(5)), None));
        assert_eq!(check(serde_json::json!(1440)), (Some(Some(1440)), None));
        for bad in [
            serde_json::json!(0),
            serde_json::json!(6),
            serde_json::json!(-5),
            serde_json::json!(5.5),
            serde_json::json!("5"),
            serde_json::json!(true),
        ] {
            assert_eq!(check(bad.clone()), (None, Some("invalid")), "{bad}");
        }
    }

    #[test]
    fn only_an_active_pause_refuses_a_join() {
        assert!(Safety::default().allow_join().is_ok());
        let paused = Safety {
            joins_pause: Some(JoinsPause {
                until: None,
                dms: false,
            }),
            ..Safety::default()
        };
        assert!(matches!(paused.allow_join(), Err(ApiError::JoinsPaused)));
    }

    #[test]
    fn the_limit_is_off_or_from_5_to_100() {
        let check = |raw: Option<i64>| {
            let mut errors = FieldErrors::new();
            (mention_limit(raw, &mut errors), errors.is_empty())
        };
        assert_eq!(check(None), (Some(None), true));
        assert_eq!(check(Some(5)), (Some(Some(5)), true));
        assert_eq!(check(Some(100)), (Some(Some(100)), true));
        for bad in [4, 101, 0, -5, 300] {
            assert_eq!(check(Some(bad)), (None, false), "{bad}");
        }
    }
}
