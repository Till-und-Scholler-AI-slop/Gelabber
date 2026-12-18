//! Deletion of unused accounts (GEL-183), on while
//! `API_ACCOUNT_RETENTION_DAYS` is set (`AppState::account_retention_days`).
//!
//! Every sign-in and every session renewal ([`seen`]) sets
//! `users.last_seen_on` to the day and cancels a scheduled deletion; nothing
//! else is needed to keep an account. The worker passes once an hour:
//!
//! 1. An account unused for the period minus 30 days gets a deletion date
//!    (`retention_delete_on`): the end of the period, but at least 30 days
//!    away. With account mail on it gets [`Mail::RetentionWarning`] then and
//!    again 7 days before the date (`retention_mails` counts them); a
//!    reminder sent late moves the date, so it still comes 7 days ahead.
//!    Without mail, Betrieb › Konten lists the account as due for deletion.
//! 2. On the date the account is deleted as an operator deletes one: each
//!    server it owns goes to the member with the highest role, then to the
//!    longest member, and is deleted when nobody else can take it
//!    ([`Handoff`]); then [`deletion::mark_deleted`] and the purge.
//!
//! Skipped, and their date cleared: operators, disabled accounts (disabling
//! is an operator's ban, and a deletion would free the address to register
//! again) and accounts with a data export queued, being built or ready.
//!
//! Every date comes from the database's clock, read once per pass. A date is
//! never set less than 30 days ahead, and with mail on an account is deleted
//! only after both mails went out. Each step is a compare-and-set on the row
//! as it was read, so several API processes, or a sign-in at the same moment,
//! never send a mail twice nor delete an account that came back; the
//! deletion checks everything again under the row lock. Every date set and
//! every deletion is logged with the user id. One pass writes at most
//! [`STEPS`] dates and deletes at most [`DELETIONS`] accounts, so the first
//! pass on a large instance does not flood the mail relay.

use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{Days, NaiveDate};
use sqlx::{PgConnection, PgPool};
use tracing::{info, warn};
use uuid::Uuid;

use super::deletion::{self, Handoff};
use crate::error::ApiError;
use crate::i18n::Locale;
use crate::mail::Mail;
use crate::operator::access;
use crate::state::{AppState, Worker};

/// How often the worker passes.
pub const TICK: Duration = Duration::from_secs(3600);
/// Warnings start this many days before the deletion, and a date is never
/// set closer than this.
const NOTICE_DAYS: u64 = 30;
/// The reminder comes this many days before the deletion.
const REMINDER_DAYS: u64 = 7;
/// Dates set or cleared per pass, each with at most one mail.
const STEPS: usize = 200;
/// Accounts deleted per pass.
const DELETIONS: i64 = 50;
/// Accounts read per query of the scan.
const PAGE: i64 = 500;

/// Records a use of the account today: the sign-in or a session renewal. At
/// most one write a day, and a scheduled deletion is cancelled. A clock that
/// went back never moves the day back.
///
/// Its own statement after the session's: disabling and deleting lock the
/// account row and then its sessions, so both in one transaction could
/// deadlock with them.
pub async fn seen(db: &PgPool, user_id: Uuid) -> Result<(), ApiError> {
    let cancelled: Option<Option<NaiveDate>> = sqlx::query_scalar(
        "WITH was AS ( \
             SELECT id, retention_delete_on FROM users \
             WHERE id = $1 AND (last_seen_on < current_date OR retention_delete_on IS NOT NULL) \
             FOR NO KEY UPDATE) \
         UPDATE users u SET last_seen_on = GREATEST(u.last_seen_on, current_date), \
             retention_delete_on = NULL, retention_mails = 0 \
         FROM was WHERE u.id = was.id RETURNING was.retention_delete_on",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    if let Some(Some(delete_on)) = cancelled {
        info!(%user_id, %delete_on, "account used again, deletion cancelled");
    }
    Ok(())
}

/// The rule as this process runs it.
#[derive(Debug, Clone, Copy)]
struct Rule {
    days: u32,
    /// Account mail is on: the account is warned instead of listed.
    mail: bool,
}

/// An account's place in the rule, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Schedule {
    delete_on: Option<NaiveDate>,
    mails: i16,
}

impl Schedule {
    const NONE: Self = Self {
        delete_on: None,
        mails: 0,
    };
}

/// The schedule an account should have today, `None` when it has it.
/// `held`: the rule skips the account.
fn next(
    rule: Rule,
    today: NaiveDate,
    last_seen: NaiveDate,
    held: bool,
    now: Schedule,
) -> Option<Schedule> {
    let end = last_seen + Days::new(rule.days.into());
    let due = end - Days::new(NOTICE_DAYS) <= today;
    let target = if held || !due {
        Schedule::NONE
    } else {
        // A longer period set since moves the date with it, never closer.
        let mut delete_on = now
            .delete_on
            .map_or_else(|| end.max(today + Days::new(NOTICE_DAYS)), |on| on.max(end));
        let mut mails = now.mails;
        if rule.mail && mails == 0 {
            delete_on = delete_on.max(today + Days::new(NOTICE_DAYS));
            mails = 1;
        } else if rule.mail && mails == 1 && today >= delete_on - Days::new(REMINDER_DAYS) {
            delete_on = delete_on.max(today + Days::new(REMINDER_DAYS));
            mails = 2;
        }
        Schedule {
            delete_on: Some(delete_on),
            mails,
        }
    };
    (target != now).then_some(target)
}

/// Whether the account may be deleted today.
fn deletable(
    rule: Rule,
    today: NaiveDate,
    last_seen: NaiveDate,
    held: bool,
    now: Schedule,
) -> bool {
    !held
        && now.delete_on.is_some_and(|delete_on| delete_on <= today)
        && last_seen + Days::new(rule.days.into()) <= today
        && (!rule.mail || now.mails == 2)
}

/// An account as the rule reads it; `held` before the operator check.
#[derive(Debug, sqlx::FromRow)]
struct Account {
    id: Uuid,
    email: String,
    verified: bool,
    locale: Locale,
    last_seen_on: NaiveDate,
    retention_delete_on: Option<NaiveDate>,
    retention_mails: i16,
    held: bool,
}

impl Account {
    fn schedule(&self) -> Schedule {
        Schedule {
            delete_on: self.retention_delete_on,
            mails: self.retention_mails,
        }
    }

    fn held(&self, state: &AppState) -> bool {
        self.held || access::is_operator_address(state, &self.email, self.verified)
    }
}

/// [`Account`]'s columns over `users u`; a macro so the queries stay
/// `&'static str` (`concat!`).
macro_rules! account_select {
    () => {
        "SELECT u.id, u.email, u.email_verified_at IS NOT NULL AS verified, u.locale, \
             u.last_seen_on, u.retention_delete_on, u.retention_mails, \
             (u.disabled_at IS NOT NULL OR EXISTS ( \
                 SELECT 1 FROM account_exports e WHERE e.user_id = u.id \
                   AND (e.state IN ('pending', 'running') \
                        OR (e.state = 'ready' AND e.expires_at > now())))) AS held \
         FROM users u "
    };
}

/// Starts the worker once per process, while the rule is on.
pub fn start(state: AppState) {
    let Some(every) = state.workers.account_retention else {
        return;
    };
    if state.account_retention_days.is_none()
        || state.retention_worker_started.swap(true, Ordering::AcqRel)
    {
        return;
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if state.db.is_closed() {
                break;
            }
            match pass(&state).await {
                Ok(()) => state.worker_passes.finished(Worker::AccountRetention),
                Err(err) => warn!(error = ?err, "account retention pass failed"),
            }
        }
    });
}

/// One pass of the worker (see the module comment); nothing while the rule
/// is off. An account that fails is logged and tried on the next pass.
pub async fn pass(state: &AppState) -> Result<(), ApiError> {
    let Some(days) = state.account_retention_days else {
        return Ok(());
    };
    let rule = Rule {
        days,
        mail: state.mail.is_some(),
    };
    let today: NaiveDate = sqlx::query_scalar("SELECT current_date")
        .fetch_one(&state.db)
        .await?;
    schedule(state, rule, today).await?;
    delete_due(state, rule, today).await
}

/// Step 1: dates, mails, and dates cleared for skipped accounts.
async fn schedule(state: &AppState, rule: Rule, today: NaiveDate) -> Result<(), ApiError> {
    let unused_since = today - Days::new(u64::from(rule.days) - NOTICE_DAYS);
    let mut after = Uuid::nil();
    let mut steps = 0;
    loop {
        let page: Vec<Account> = sqlx::query_as(concat!(
            account_select!(),
            "WHERE u.deleted_at IS NULL AND u.id > $1 \
               AND (u.retention_delete_on IS NOT NULL OR u.last_seen_on <= $2) \
             ORDER BY u.id LIMIT $3"
        ))
        .bind(after)
        .bind(unused_since)
        .bind(PAGE)
        .fetch_all(&state.db)
        .await?;
        for account in &page {
            let now = account.schedule();
            let held = account.held(state);
            let Some(target) = next(rule, today, account.last_seen_on, held, now) else {
                continue;
            };
            if steps == STEPS {
                return Ok(());
            }
            steps += 1;
            if let Err(err) = step(state, rule, account, now, target).await {
                warn!(error = ?err, user_id = %account.id, "account retention step failed, will retry");
            }
        }
        match page.last() {
            Some(last) if page.len() as i64 == PAGE => after = last.id,
            _ => return Ok(()),
        }
    }
}

/// Moves one account from `now` to `target`, if nobody changed it since it
/// was read, and sends the mail that step owes. A mail that fails is taken
/// back, so the next pass sends it again.
async fn step(
    state: &AppState,
    rule: Rule,
    account: &Account,
    now: Schedule,
    target: Schedule,
) -> Result<(), ApiError> {
    let user_id = account.id;
    let claimed = sqlx::query(
        "UPDATE users SET retention_delete_on = $5, retention_mails = $6 \
         WHERE id = $1 AND deleted_at IS NULL AND last_seen_on = $2 \
           AND retention_delete_on IS NOT DISTINCT FROM $3 AND retention_mails = $4",
    )
    .bind(user_id)
    .bind(account.last_seen_on)
    .bind(now.delete_on)
    .bind(now.mails)
    .bind(target.delete_on)
    .bind(target.mails)
    .execute(&state.db)
    .await?
    .rows_affected()
        == 1;
    if !claimed {
        return Ok(());
    }
    let Some(delete_on) = target.delete_on else {
        info!(%user_id, "account skipped by the retention rule, deletion cleared");
        return Ok(());
    };
    if now.delete_on != Some(delete_on) {
        info!(%user_id, %delete_on, last_seen_on = %account.last_seen_on, "unused account scheduled for deletion");
    }
    let Some(mailer) = state
        .mail
        .as_ref()
        .filter(|_| rule.mail && target.mails > now.mails)
    else {
        return Ok(());
    };
    let mail = Mail::RetentionWarning { delete_on };
    match mailer.send(&account.email, &mail, account.locale).await {
        Ok(()) => info!(%user_id, kind = mail.kind(), "account mail sent"),
        Err(err) => {
            warn!(%user_id, kind = mail.kind(), error = %err, "account mail failed");
            sqlx::query(
                "UPDATE users SET retention_mails = $3 - 1 \
                 WHERE id = $1 AND retention_delete_on = $2 AND retention_mails = $3",
            )
            .bind(user_id)
            .bind(delete_on)
            .bind(target.mails)
            .execute(&state.db)
            .await?;
        }
    }
    Ok(())
}

/// Step 2: deletes the accounts whose date has come.
async fn delete_due(state: &AppState, rule: Rule, today: NaiveDate) -> Result<(), ApiError> {
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users \
         WHERE deleted_at IS NULL AND retention_delete_on <= $1 AND ($2 OR retention_mails = 2) \
           AND last_seen_on <= $4 \
         ORDER BY retention_delete_on, id LIMIT $3",
    )
    .bind(today)
    .bind(!rule.mail)
    .bind(DELETIONS)
    .bind(today - Days::new(rule.days.into()))
    .fetch_all(&state.db)
    .await?;
    for user_id in due {
        if let Err(err) = delete(state, rule, today, user_id).await {
            warn!(error = ?err, %user_id, "deletion of an unused account failed, will retry");
        }
    }
    Ok(())
}

/// Deletes one account whose date has come, unless it no longer qualifies.
/// Its servers are locked first, in id order, as an operator's deletion
/// locks them, and the account row last, where everything is checked again.
async fn delete(
    state: &AppState,
    rule: Rule,
    today: NaiveDate,
    user_id: Uuid,
) -> Result<(), ApiError> {
    let mut tx = state.db.begin().await?;
    let mut owned: Vec<Uuid> = deletion::owned_servers(&mut tx, user_id)
        .await?
        .into_iter()
        .map(|server| server.id)
        .collect();
    owned.sort_unstable();
    let mut handoff = Handoff::default();
    let mut servers = Vec::new();
    for server_id in owned {
        let Some(server) = deletion::lock_owned(&mut tx, server_id, user_id).await? else {
            continue;
        };
        let mut heir = None;
        for member in heirs(&mut tx, server_id, user_id).await? {
            if handoff.hand_over(&mut tx, &server, member).await? {
                heir = Some(member);
                break;
            }
        }
        if heir.is_none() {
            handoff.remove(&mut tx, &server).await?;
        }
        servers.push((server_id, heir));
    }
    let account: Option<Account> = sqlx::query_as(concat!(
        account_select!(),
        "WHERE u.id = $1 AND u.deleted_at IS NULL FOR UPDATE OF u"
    ))
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(account) = account.filter(|account| {
        deletable(
            rule,
            today,
            account.last_seen_on,
            account.held(state),
            account.schedule(),
        )
    }) else {
        // Rolled back; the next pass clears or moves its date.
        return Ok(());
    };
    let removed = deletion::mark_deleted(&mut tx, user_id, false).await?;
    tx.commit().await?;
    for (server_id, heir) in servers {
        match heir {
            Some(to) => info!(%user_id, %server_id, %to, "server of an unused account handed over"),
            None => {
                info!(%user_id, %server_id, "server of an unused account deleted, no member left")
            }
        }
    }
    handoff.finish(state, user_id).await;
    deletion::finish(state, user_id, &removed).await;
    info!(
        %user_id,
        last_seen_on = %account.last_seen_on,
        delete_on = ?account.retention_delete_on,
        "unused account deleted"
    );
    Ok(())
}

/// Who takes over `server_id` from `owner_id`: members who can sign in and
/// did not deactivate their account (`servers::hand_over` refuses them), by
/// their highest role (the lowest `position`; members without a role last),
/// then the longest member first.
async fn heirs(
    tx: &mut PgConnection,
    server_id: Uuid,
    owner_id: Uuid,
) -> Result<Vec<Uuid>, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT m.user_id FROM server_members m \
         JOIN users u ON u.id = m.user_id AND u.deleted_at IS NULL AND u.disabled_at IS NULL \
             AND u.deactivated_at IS NULL \
         LEFT JOIN server_member_roles mr ON mr.server_id = m.server_id AND mr.user_id = m.user_id \
         LEFT JOIN server_roles r ON r.id = mr.role_id \
         WHERE m.server_id = $1 AND m.user_id <> $2 \
         GROUP BY m.user_id, m.joined_at \
         ORDER BY min(r.position) NULLS LAST, m.joined_at, m.user_id",
    )
    .bind(server_id)
    .bind(owner_id)
    .fetch_all(&mut *tx)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: Rule = Rule {
        days: 365,
        mail: true,
    };

    fn day(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn at(delete_on: &str, mails: i16) -> Schedule {
        Schedule {
            delete_on: Some(day(delete_on)),
            mails,
        }
    }

    #[test]
    fn the_first_warning_comes_30_days_before_the_end() {
        let seen = day("2026-01-01");
        // The end is 2027-01-01, so the warning starts 2026-12-02.
        assert_eq!(
            next(RULE, day("2026-12-01"), seen, false, Schedule::NONE),
            None
        );
        assert_eq!(
            next(RULE, day("2026-12-02"), seen, false, Schedule::NONE),
            Some(at("2027-01-01", 1))
        );
        // A pass that comes late still gives the full 30 days.
        assert_eq!(
            next(RULE, day("2027-03-01"), seen, false, Schedule::NONE),
            Some(at("2027-03-31", 1))
        );
    }

    #[test]
    fn the_reminder_comes_7_days_before_and_once() {
        let seen = day("2026-01-01");
        let warned = at("2027-01-01", 1);
        assert_eq!(next(RULE, day("2026-12-24"), seen, false, warned), None);
        assert_eq!(
            next(RULE, day("2026-12-25"), seen, false, warned),
            Some(at("2027-01-01", 2))
        );
        assert_eq!(
            next(RULE, day("2026-12-26"), seen, false, at("2027-01-01", 2)),
            None
        );
        // Sent late, it moves the date so it still comes a week ahead.
        assert_eq!(
            next(RULE, day("2027-01-03"), seen, false, warned),
            Some(at("2027-01-10", 2))
        );
    }

    #[test]
    fn without_mail_the_date_is_set_once_and_nothing_is_sent() {
        let rule = Rule {
            mail: false,
            ..RULE
        };
        let seen = day("2026-01-01");
        let listed = at("2027-01-01", 0);
        assert_eq!(
            next(rule, day("2026-12-02"), seen, false, Schedule::NONE),
            Some(listed)
        );
        assert_eq!(next(rule, day("2026-12-30"), seen, false, listed), None);
        assert!(deletable(rule, day("2027-01-01"), seen, false, listed));
        assert!(!deletable(rule, day("2026-12-31"), seen, false, listed));
    }

    #[test]
    fn mail_turned_on_late_still_warns_30_days_ahead() {
        let seen = day("2026-01-01");
        assert_eq!(
            next(RULE, day("2026-12-30"), seen, false, at("2027-01-01", 0)),
            Some(at("2027-01-29", 1))
        );
    }

    #[test]
    fn skipped_or_used_accounts_lose_their_date() {
        let seen = day("2026-01-01");
        let warned = at("2027-01-01", 1);
        assert_eq!(
            next(RULE, day("2026-12-10"), seen, true, warned),
            Some(Schedule::NONE)
        );
        assert_eq!(
            next(RULE, day("2026-12-10"), seen, true, Schedule::NONE),
            None
        );
        // A longer period set since: not due any more.
        let longer = Rule { days: 730, ..RULE };
        assert_eq!(
            next(longer, day("2026-12-10"), seen, false, warned),
            Some(Schedule::NONE)
        );
    }

    #[test]
    fn a_longer_period_moves_a_date_set_before_never_closer() {
        let seen = day("2026-01-01");
        let longer = Rule { days: 380, ..RULE };
        // The end moved from 2027-01-01 to 2027-01-16.
        assert_eq!(
            next(longer, day("2026-12-20"), seen, false, at("2027-01-01", 1)),
            Some(at("2027-01-16", 1))
        );
        assert!(!deletable(
            longer,
            day("2027-01-01"),
            seen,
            false,
            at("2027-01-01", 2)
        ));
        let shorter = Rule { days: 365, ..RULE };
        assert_eq!(
            next(shorter, day("2026-12-20"), seen, false, at("2027-01-16", 1)),
            None
        );
    }

    #[test]
    fn with_mail_an_account_goes_only_after_both_warnings() {
        let seen = day("2026-01-01");
        let today = day("2027-01-01");
        assert!(deletable(RULE, today, seen, false, at("2027-01-01", 2)));
        assert!(!deletable(RULE, today, seen, false, at("2027-01-01", 1)));
        assert!(!deletable(RULE, today, seen, false, at("2027-01-01", 0)));
        assert!(!deletable(RULE, today, seen, true, at("2027-01-01", 2)));
        assert!(!deletable(RULE, today, seen, false, at("2027-01-02", 2)));
        assert!(!deletable(
            RULE,
            today,
            day("2026-01-02"),
            false,
            at("2027-01-01", 2)
        ));
        assert!(!deletable(RULE, today, seen, false, Schedule::NONE));
    }
}
