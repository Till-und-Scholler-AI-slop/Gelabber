//! Operator measures (GEL-176): blocking a server, delisting it and
//! disabling an account. Each takes a required reason and an optional end
//! date (`until`); the people it affects read both, with the instance's
//! contact (`API_OPERATOR_CONTACT`), in their client and in a mail.
//!
//! A measure with an end date ends on its own: every [`SWEEP_EVERY`] the
//! worker lifts those whose `until` passed, as unblock, relist and enable
//! would, and writes their audit rows as [`Actor::System`]. Any API process
//! may run it: each lift is one statement that only one of them wins.

use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tracing::{info, warn};
use uuid::Uuid;

use super::audit::{self, Action, Actor, Targets};
use crate::config::OperatorContact;
use crate::directory::requests;
use crate::error::{ApiError, FieldErrors};
use crate::i18n::Locale;
use crate::mail::{Mail, MeasureNotice};
use crate::servers::access;
use crate::state::{AppState, Worker};

/// How often the worker looks for measures whose end date passed.
pub(crate) const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// Longest reason or note (the columns' checks).
pub const REASON_MAX: usize = 500;

/// A block, delisting or disabling as the people it affects see it:
/// `GET /api/servers` (`block`), the listing form (`delisting`) and the
/// refused sign-in (`403 account_disabled`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Measure {
    /// `None` for a measure from before v0.20.
    pub reason: Option<String>,
    /// `None`: no end date.
    pub until: Option<DateTime<Utc>>,
    /// `API_OPERATOR_CONTACT` as configured; `None` while unset, and
    /// clients point to the imprint.
    pub contact: Option<String>,
}

impl Measure {
    pub fn new(
        reason: Option<String>,
        until: Option<DateTime<Utc>>,
        contact: Option<&OperatorContact>,
    ) -> Self {
        Self {
            reason,
            until,
            contact: contact.map(OperatorContact::uri),
        }
    }
}

/// The body of block, delist and disable. Values, so that a wrong type is a
/// field error rather than axum's plain `400`.
#[derive(Debug, Default, Deserialize)]
pub struct MeasureBody {
    #[serde(default)]
    reason: Option<serde_json::Value>,
    #[serde(default)]
    until: Option<serde_json::Value>,
    /// Also post the notice as an official message in the app (GEL-191).
    #[serde(default)]
    message: Option<serde_json::Value>,
}

/// A measure as an operator imposes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imposed {
    pub reason: String,
    pub until: Option<DateTime<Utc>>,
    /// Post the notice as an official message too
    /// (`operator::messages::after_measure`).
    pub message: bool,
}

impl MeasureBody {
    /// `reason` is required ([`text`]); `until` is RFC 3339 after `now`, or
    /// null or empty for none: `invalid` otherwise, `past` when it is not
    /// after `now`. `message` is a boolean, false when absent or null.
    pub fn parse(&self, now: DateTime<Utc>) -> Result<Imposed, ApiError> {
        let mut errors = FieldErrors::new();
        let reason = match &self.reason {
            None | Some(serde_json::Value::Null) => Err("required"),
            Some(serde_json::Value::String(raw)) => text(Some(raw), true),
            Some(_) => Err("invalid"),
        }
        .map_err(|code| errors.insert("reason", code))
        .ok()
        .flatten();
        let until = match &self.until {
            None | Some(serde_json::Value::Null) => Ok(None),
            Some(serde_json::Value::String(raw)) if raw.trim().is_empty() => Ok(None),
            Some(serde_json::Value::String(raw)) => DateTime::parse_from_rfc3339(raw.trim())
                .map_err(|_| "invalid")
                .map(|until| until.with_timezone(&Utc))
                .and_then(|until| {
                    if until > now {
                        Ok(Some(until))
                    } else {
                        Err("past")
                    }
                }),
            Some(_) => Err("invalid"),
        }
        .map_err(|code| errors.insert("until", code))
        .ok()
        .flatten();
        let message = match &self.message {
            None | Some(serde_json::Value::Null) => false,
            Some(serde_json::Value::Bool(message)) => *message,
            Some(_) => {
                errors.insert("message", "invalid");
                false
            }
        };
        crate::auth::validate::finish(errors)?;
        Ok(Imposed {
            reason: reason.expect("validated").to_owned(),
            until,
            message,
        })
    }
}

/// A reason or note: trimmed, at most [`REASON_MAX`] characters, no
/// control characters. Empty is `None`, which `required` refuses. `Err` is
/// the field's error code.
pub fn text(raw: Option<&str>, required: bool) -> Result<Option<&str>, &'static str> {
    let text = raw.map(str::trim).filter(|text| !text.is_empty());
    match text {
        None if required => Err("required"),
        Some(text) if text.chars().count() > REASON_MAX => Err("too_long"),
        Some(text) if text.chars().any(char::is_control) => Err("invalid"),
        _ => Ok(text),
    }
}

/// What the mail about `imposed` says besides what happened. Replies go to
/// the contact's address, or else to the first operator address.
pub fn notice(state: &AppState, imposed: &Imposed) -> MeasureNotice {
    let reply_to = match &state.operator_contact {
        Some(OperatorContact::Mail(address)) => Some(address.clone()),
        _ => state.operators.iter().min().cloned(),
    };
    MeasureNotice {
        reason: imposed.reason.clone(),
        until: imposed.until,
        contact: state.operator_contact.clone(),
        reply_to,
    }
}

/// Sends `mail` to `to` after the response, while account mail is on.
/// `target` is the server or account, for the log.
pub fn send(state: &AppState, (email, locale): (String, Locale), mail: Mail, target: Uuid) {
    let Some(mailer) = state.mail.clone() else {
        return;
    };
    mailer.clone().spawn(async move {
        match mailer.send(&email, &mail, locale).await {
            Ok(()) => info!(%target, kind = mail.kind(), "measure mail sent"),
            Err(err) => warn!(%target, kind = mail.kind(), error = %err, "measure mail failed"),
        }
    });
}

/// Starts the worker once per process: every [`SWEEP_EVERY`] it lifts the
/// measures whose end date passed.
pub fn start(state: AppState) {
    let Some(every) = state.workers.measure_expiry else {
        return;
    };
    if state.measure_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            match sweep(&state).await {
                Ok(()) => state.worker_passes.finished(Worker::MeasureExpiry),
                Err(err) => warn!(error = ?err, "measure expiry sweep failed"),
            }
        }
    });
}

/// Lifts every block, delisting and disabling whose `until` is not after
/// now, each with an audit row of the action that lifts it by hand and
/// `{"expired": true}`. Members of an unblocked server get it back with
/// their next fetch, as after an unblock.
pub async fn sweep(state: &AppState) -> Result<(), ApiError> {
    let mut tx = state.db.begin().await?;
    let unblocked: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE servers SET blocked_at = NULL, blocked_reason = NULL, blocked_until = NULL, \
             updated_at = now() \
         WHERE blocked_until <= now() RETURNING id",
    )
    .fetch_all(&mut *tx)
    .await?;
    let relisted: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE servers SET delisted_at = NULL, delisted_reason = NULL, delisted_until = NULL, \
             updated_at = now() \
         WHERE delisted_until <= now() RETURNING id",
    )
    .fetch_all(&mut *tx)
    .await?;
    let enabled: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE users SET disabled_at = NULL, disabled_reason = NULL, disabled_until = NULL, \
             updated_at = now() \
         WHERE disabled_until <= now() AND deleted_at IS NULL RETURNING id",
    )
    .fetch_all(&mut *tx)
    .await?;
    let server = |id| Targets {
        server: Some(id),
        ..Targets::default()
    };
    let user = |id| Targets {
        user: Some(id),
        ..Targets::default()
    };
    let lifted = (unblocked.iter()).map(|id| (Action::ServersUnblock, server(*id)));
    let lifted = lifted
        .chain(
            relisted
                .iter()
                .map(|id| (Action::ServersRelist, server(*id))),
        )
        .chain(
            enabled
                .into_iter()
                .map(|id| (Action::AccountsEnable, user(id))),
        );
    for (action, targets) in lifted {
        let detail = json!({ "expired": true });
        audit::record_by(&mut tx, Actor::System, action, targets, detail).await?;
    }
    tx.commit().await?;
    for id in unblocked {
        requests::publish_queue(state, id).await;
    }
    for id in relisted {
        access::publish_changed(state, id).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(value: serde_json::Value) -> MeasureBody {
        serde_json::from_value(value).unwrap()
    }

    fn fields(result: Result<Imposed, ApiError>) -> FieldErrors {
        match result {
            Err(ApiError::Validation(fields)) => fields,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_measure_needs_a_reason_and_may_end_later() {
        let now = DateTime::parse_from_rfc3339("2027-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let imposed = body(json!({ "reason": "  Spam  ", "until": "2027-01-31T23:00:00+01:00" }))
            .parse(now)
            .unwrap();
        assert_eq!(imposed.reason, "Spam");
        assert_eq!(
            imposed.until.unwrap().to_rfc3339(),
            "2027-01-31T22:00:00+00:00"
        );
        for until in [json!(null), json!(""), json!("  ")] {
            let imposed = body(json!({ "reason": "x", "until": until }))
                .parse(now)
                .unwrap();
            assert_eq!(imposed.until, None);
        }
        assert_eq!(
            body(json!({ "reason": "x" })).parse(now).unwrap().until,
            None
        );

        for (value, code) in [
            (json!({}), "required"),
            (json!({ "reason": null }), "required"),
            (json!({ "reason": "  " }), "required"),
            (json!({ "reason": 5 }), "invalid"),
            (json!({ "reason": "a\u{0}b" }), "invalid"),
            (json!({ "reason": "x".repeat(REASON_MAX + 1) }), "too_long"),
        ] {
            assert_eq!(
                fields(body(value.clone()).parse(now)).get("reason"),
                Some(&code),
                "{value}"
            );
        }
        assert!(
            body(json!({ "reason": "ä".repeat(REASON_MAX) }))
                .parse(now)
                .is_ok()
        );

        for (until, code) in [
            (json!("morgen"), "invalid"),
            (json!("2027-02-01"), "invalid"),
            (json!(1_800_000_000), "invalid"),
            (json!("2027-01-01T00:00:00Z"), "past"),
            (json!("2026-12-31T23:59:59Z"), "past"),
        ] {
            let errors = fields(body(json!({ "reason": "x", "until": until })).parse(now));
            assert_eq!(errors.get("until"), Some(&code), "{until}");
        }
        // Both at once.
        let errors = fields(body(json!({ "until": "x" })).parse(now));
        assert_eq!(errors.len(), 2, "{errors:?}");

        // The official message is asked for with a boolean.
        assert!(!body(json!({ "reason": "x" })).parse(now).unwrap().message);
        for (message, wanted) in [
            (json!(null), false),
            (json!(false), false),
            (json!(true), true),
        ] {
            let imposed = body(json!({ "reason": "x", "message": message }))
                .parse(now)
                .unwrap();
            assert_eq!(imposed.message, wanted, "{message}");
        }
        for message in [json!("true"), json!(1)] {
            let errors = fields(body(json!({ "reason": "x", "message": message })).parse(now));
            assert_eq!(errors.get("message"), Some(&"invalid"), "{message}");
        }
    }
}
