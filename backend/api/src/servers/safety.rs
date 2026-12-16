//! `/api/servers/{id}/safety`: a server's spam limits (GEL-154).
//!
//! A server may cap the distinct users and roles one message names
//! (`mention_limit`); members holding `manage_server` or `moderate_members`
//! are exempt, and DMs have no limit. It may also block words in member
//! names: someone whose name contains one cannot join, by invite, by the
//! directory or by a request to join. A name is global, so a rename is not
//! refused; moderators see who matches in `flagged_members` instead.
//!
//! Reading needs `manage_server` or `moderate_members`, writing
//! `manage_server`; a change writes a server audit entry (GEL-140).

use std::collections::HashSet;

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;
use serde::{Deserialize, Serialize};
use tracing::info;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::path::Id;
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

pub fn router() -> Router<AppState> {
    Router::new().route("/api/servers/{id}/safety", get(get_safety).put(put_safety))
}

/// A server's limits as stored; without a row, none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Safety {
    pub mention_limit: Option<u8>,
    /// Trimmed, lowercased, unique, in the order they were set.
    pub blocked_name_words: Vec<String>,
}

impl Safety {
    pub async fn load<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
        db: E,
        server_id: Uuid,
    ) -> Result<Self, ApiError> {
        let row: Option<(Option<i16>, Vec<String>)> = sqlx::query_as(
            "SELECT mention_limit, blocked_name_words FROM server_safety WHERE server_id = $1",
        )
        .bind(server_id)
        .fetch_optional(db)
        .await?;
        let Some((limit, words)) = row else {
            return Ok(Self::default());
        };
        Ok(Self {
            // The column's check keeps it within 5..=100.
            mention_limit: limit.and_then(|limit| u8::try_from(limit).ok()),
            blocked_name_words: words,
        })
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

/// Whether a member may name more users and roles than the limit allows.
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
}

#[derive(Debug, Serialize)]
pub struct SafetyView {
    pub mention_limit: Option<u8>,
    pub blocked_name_words: Vec<String>,
    /// Members whose name contains a blocked word, the owner included.
    pub flagged_members: Vec<Uuid>,
}

async fn get_safety(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<SafetyView>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    if !exempt(&member) {
        return Err(ApiError::Forbidden(
            "You need the manage_server or moderate_members permission.",
        ));
    }
    let safety = Safety::load(&state.db, server_id).await?;
    view(&state, server_id, safety).await.map(Json)
}

async fn put_safety(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<SafetyBody>,
) -> Result<Json<SafetyView>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ManageServer)?;
    let mut errors = FieldErrors::new();
    let limit = mention_limit(body.mention_limit, &mut errors);
    let words = blocked_name_words(&body.blocked_name_words, &mut errors);
    finish(errors)?;
    let safety = Safety {
        mention_limit: limit.expect("validated"),
        blocked_name_words: words.expect("validated"),
    };
    let mut tx = state.db.begin().await?;
    let old = Safety::load(&mut *tx, server_id).await?;
    sqlx::query(
        "INSERT INTO server_safety (server_id, mention_limit, blocked_name_words) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (server_id) DO UPDATE \
         SET mention_limit = EXCLUDED.mention_limit, \
             blocked_name_words = EXCLUDED.blocked_name_words, updated_at = now()",
    )
    .bind(server_id)
    .bind(safety.mention_limit.map(i16::from))
    .bind(&safety.blocked_name_words)
    .execute(&mut *tx)
    .await?;
    let changes = Changes::default()
        .field("mention_limit", old.mention_limit, safety.mention_limit)
        .field(
            "blocked_name_words",
            &old.blocked_name_words,
            &safety.blocked_name_words,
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
    view(&state, server_id, safety).await.map(Json)
}

async fn view(state: &AppState, server_id: Uuid, safety: Safety) -> Result<SafetyView, ApiError> {
    let flagged_members = if safety.blocked_name_words.is_empty() {
        Vec::new()
    } else {
        let members: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT m.user_id, u.name FROM server_members m JOIN users u ON u.id = m.user_id \
             WHERE m.server_id = $1 ORDER BY m.joined_at, m.user_id",
        )
        .bind(server_id)
        .fetch_all(&state.db)
        .await?;
        members
            .into_iter()
            .filter(|(_, name)| name_blocked(&safety.blocked_name_words, name))
            .map(|(id, _)| id)
            .collect()
    };
    Ok(SafetyView {
        mention_limit: safety.mention_limit,
        blocked_name_words: safety.blocked_name_words,
        flagged_members,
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
            blocked_name_words: Vec::new(),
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
