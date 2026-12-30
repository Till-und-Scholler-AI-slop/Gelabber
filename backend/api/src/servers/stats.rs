//! A server's statistics for its owner and `manage_server` (GEL-288): joins,
//! leaves, join requests and active members per week, and the busiest
//! channels. Counted where it happens, as weekly sums; a number from 1 to 2
//! is only ever told as "fewer than 3", so that none stands for a person.
//!
//! Voice time comes from Redis when someone's last seat in a channel goes
//! ([`crate::gateway::leases`]). It waits in this process until the worker's
//! next pass, or the shutdown, writes it.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;
use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use serde::{Serialize, Serializer};
use sqlx::{FromRow, PgConnection, PgPool};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::directory::{self, validate::JoinMode};
use crate::error::ApiError;
use crate::path::Id;
use crate::servers::channel::{self, Channel, ChannelKind};
use crate::servers::membership;
use crate::servers::permissions::Permission;
use crate::state::{AppState, Worker};

/// The weeks shown, the running one included.
const WEEKS: i32 = 12;
/// The weeks the busiest channels are counted over, likewise.
const CHANNEL_WEEKS: i32 = 4;
/// How many of the busiest channels of a kind are shown.
const TOP: usize = 5;
/// The smallest number told exactly, apart from zero.
const EXACT_FROM: i64 = 3;
/// How long who was active in a week is kept, the running week included.
pub const ACTIVITY_WEEKS: i32 = 13;
/// How long the weekly sums are kept, likewise.
pub const KEPT_WEEKS: i32 = 53;

/// How often voice time is written and old weeks are deleted.
pub const SWEEP_EVERY: Duration = Duration::from_secs(60);

const MINUTE_MS: i64 = 60_000;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/servers/{id}/stats", get(stats))
}

/// SQL: the running week, by its Monday in UTC.
macro_rules! this_week {
    () => {
        "date_trunc('week', now() AT TIME ZONE 'UTC')::date"
    };
}

/// The week of `at`, as [`this_week!`].
pub(crate) fn week_of(at: DateTime<Utc>) -> NaiveDate {
    let day = at.date_naive();
    day - Days::new(day.weekday().num_days_from_monday().into())
}

/// Something counted per server and week.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tally {
    Join,
    /// Left, was removed or banned, or deleted the account.
    Leave,
    /// A request to join was filed.
    Request,
}

/// Counts `n` of `tally` in the running week. The caller holds the server's
/// row, which the new week's row refers to.
pub async fn count(
    conn: &mut PgConnection,
    server_id: Uuid,
    tally: Tally,
    n: usize,
) -> Result<(), ApiError> {
    if n == 0 {
        return Ok(());
    }
    macro_rules! upsert {
        ($column:literal) => {
            concat!(
                "INSERT INTO server_stats_weekly AS w (server_id, week, ",
                $column,
                ") VALUES ($1, ",
                this_week!(),
                ", $2) ON CONFLICT (server_id, week) DO UPDATE SET ",
                $column,
                " = w.",
                $column,
                " + $2"
            )
        };
    }
    sqlx::query(match tally {
        Tally::Join => upsert!("joins"),
        Tally::Leave => upsert!("leaves"),
        Tally::Request => upsert!("requests"),
    })
    .bind(server_id)
    .bind(i32::try_from(n).unwrap_or(i32::MAX))
    .execute(conn)
    .await?;
    Ok(())
}

/// The member wrote or joined voice: they count as active once a week. The
/// sum never goes down, so a week's number stays when its rows are deleted.
/// The caller holds the server's row. Run it before writing the member's
/// row: it waits for a deletion of the account, which then takes that row.
pub async fn active(
    conn: &mut PgConnection,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    sqlx::query(concat!(
        "WITH first AS (INSERT INTO server_member_activity (server_id, user_id, week) \
             VALUES ($1, $2, ",
        this_week!(),
        ") ON CONFLICT DO NOTHING RETURNING server_id, week) \
         INSERT INTO server_stats_weekly AS w (server_id, week, active_members) \
         SELECT server_id, week, 1 FROM first \
         ON CONFLICT (server_id, week) DO UPDATE SET active_members = w.active_members + 1"
    ))
    .bind(server_id)
    .bind(user_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Which of a member's rare writes are due in this transaction.
#[derive(Debug, Clone, Copy, Default, FromRow)]
pub(crate) struct Due {
    /// [`membership::touch`], once an hour.
    pub(crate) touch: bool,
    /// [`active`], once a week.
    pub(crate) active: bool,
}

/// Takes no lock. Within the transaction that writes, `now()` and with it
/// the hour and the week are the same; if someone else wrote them meanwhile,
/// the writes change nothing.
pub(crate) async fn due(
    conn: &mut PgConnection,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<Due, ApiError> {
    Ok(sqlx::query_as(concat!(
        "SELECT m.last_active_at < now() - interval '1 hour' AS touch, \
                NOT EXISTS (SELECT 1 FROM server_member_activity a \
                             WHERE a.server_id = $1 AND a.user_id = $2 AND a.week = ",
        this_week!(),
        ") AS active \
         FROM server_members m WHERE m.server_id = $1 AND m.user_id = $2"
    ))
    .bind(server_id)
    .bind(user_id)
    .fetch_optional(conn)
    .await?
    .unwrap_or(Due {
        touch: true,
        active: true,
    }))
}

/// A member's message was written in `channel_id`: for one in a post its
/// forum, so that it still counts once the post is deleted.
pub async fn message(conn: &mut PgConnection, channel_id: Uuid) -> Result<(), ApiError> {
    sqlx::query(concat!(
        "INSERT INTO channel_stats_weekly AS w (channel_id, week, messages) VALUES ($1, ",
        this_week!(),
        ", 1) ON CONFLICT (channel_id, week) DO UPDATE SET messages = w.messages + 1"
    ))
    .bind(channel_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// A number as the clients get it: `null` from 1 to 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, sqlx::Type)]
#[sqlx(transparent)]
struct Count(i64);

impl Count {
    fn told(self) -> Option<i64> {
        (self.0 <= 0 || self.0 >= EXACT_FROM).then_some(self.0)
    }
}

impl Serialize for Count {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.told().serialize(serializer)
    }
}

#[derive(Debug, Serialize, FromRow)]
struct Week {
    /// Its Monday.
    week: NaiveDate,
    joins: Count,
    leaves: Count,
    requests: Count,
    active_members: Count,
}

/// One of the busiest channels; the clients know its name.
#[derive(Debug, Serialize)]
struct Busy {
    channel_id: Uuid,
    /// Messages of a text channel or of a forum's posts, minutes of a voice
    /// channel.
    count: Count,
}

#[derive(Debug, Serialize)]
struct Stats {
    /// When counting began.
    since: DateTime<Utc>,
    /// Oldest first, from the week counting began; the last one still runs.
    weeks: Vec<Week>,
    /// The server takes requests to join, or got some in these weeks.
    takes_requests: bool,
    /// Forums (GEL-272) among them.
    text_channels: Vec<Busy>,
    voice_channels: Vec<Busy>,
}

#[derive(FromRow)]
struct ChannelSums {
    channel_id: Uuid,
    messages: i64,
    voice_ms: i64,
}

async fn stats(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Stats>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ManageServer)?;
    let since = member.server.stats_since;
    let weeks: Vec<Week> = sqlx::query_as(concat!(
        "SELECT d.week::date AS week, COALESCE(w.joins, 0)::bigint AS joins, \
                COALESCE(w.leaves, 0)::bigint AS leaves, \
                COALESCE(w.requests, 0)::bigint AS requests, \
                COALESCE(w.active_members, 0)::bigint AS active_members \
         FROM generate_series(GREATEST($2::date, ",
        this_week!(),
        " - 7 * ($3 - 1))::timestamp, ",
        this_week!(),
        "::timestamp, interval '7 days') AS d (week) \
         LEFT JOIN server_stats_weekly w ON w.server_id = $1 AND w.week = d.week::date \
         ORDER BY d.week"
    ))
    .bind(server_id)
    .bind(week_of(since))
    .bind(WEEKS)
    .fetch_all(&state.db)
    .await?;
    let sums: HashMap<Uuid, ChannelSums> = sqlx::query_as::<_, ChannelSums>(concat!(
        "SELECT c.id AS channel_id, \
                SUM(w.messages)::bigint AS messages, \
                SUM(w.voice_ms)::bigint AS voice_ms \
         FROM channels c JOIN channel_stats_weekly w ON w.channel_id = c.id \
         WHERE c.server_id = $1 AND w.week > ",
        this_week!(),
        " - 7 * $2 GROUP BY c.id"
    ))
    .bind(server_id)
    .bind(CHANNEL_WEEKS)
    .fetch_all(&state.db)
    .await?
    .into_iter()
    .map(|sums| (sums.channel_id, sums))
    .collect();
    let mut channels = channel::list_channels(&state.db, server_id).await?;
    // Idle members are moved to the AFK channel: time there is no activity.
    channels.retain(|channel| member.sees(channel) && !member.is_afk_channel(channel.id));
    let takes_requests = member.server.join_approval
        || weeks.iter().any(|week| week.requests > Count(0))
        || directory::shown_join_mode(&state, server_id).await? == Some(JoinMode::Request);
    Ok(Json(Stats {
        since,
        weeks,
        takes_requests,
        text_channels: busiest(
            &channels,
            |kind| kind != ChannelKind::Voice,
            |id| sums.get(&id).map_or(0, |sums| sums.messages),
        ),
        // A started minute counts, as a short call would else be none.
        voice_channels: busiest(
            &channels,
            |kind| kind == ChannelKind::Voice,
            |id| {
                sums.get(&id)
                    .map_or(0, |sums| (sums.voice_ms + MINUTE_MS - 1) / MINUTE_MS)
            },
        ),
    }))
}

/// The [`TOP`] channels of the kinds `of` by `count`, without unused ones. Those
/// with a number that is not told keep the channel list's order, which
/// tells nothing about them.
fn busiest(
    channels: &[Channel],
    of: fn(ChannelKind) -> bool,
    count: impl Fn(Uuid) -> i64,
) -> Vec<Busy> {
    let mut busy: Vec<Busy> = channels
        .iter()
        .filter(|channel| of(channel.kind))
        .map(|channel| Busy {
            channel_id: channel.id,
            count: Count(count(channel.id)),
        })
        .filter(|busy| busy.count > Count(0))
        .collect();
    busy.sort_by_key(|busy| Reverse(busy.count.told()));
    busy.truncate(TOP);
    busy
}

/// Starts the worker once per process: every [`SWEEP_EVERY`] a [`sweep`].
pub fn start(state: AppState) {
    let Some(every) = state.workers.server_stats else {
        return;
    };
    if state.stats_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            match sweep(&state).await {
                Ok(()) => state.worker_passes.finished(Worker::ServerStats),
                Err(error) => warn!(error = error.code(), "server statistics sweep failed"),
            }
        }
    });
}

/// Writes the voice time this process waits with and deletes old weeks.
pub async fn sweep(state: &AppState) -> Result<(), ApiError> {
    write_voice_time(state).await?;
    delete_old(&state.db).await
}

/// Writes the voice time of everyone who left voice on this process since
/// the last time. What fails waits for the next one.
pub async fn write_voice_time(state: &AppState) -> Result<(), ApiError> {
    let mut failed = None;
    for ((channel_id, week), ms) in state.gateway.take_voice_time() {
        // A channel deleted meanwhile has no row to count in.
        let written = sqlx::query(
            "INSERT INTO channel_stats_weekly AS w (channel_id, week, voice_ms) \
             SELECT id, $2, $3 FROM channels WHERE id = $1 FOR KEY SHARE \
             ON CONFLICT (channel_id, week) DO UPDATE SET voice_ms = w.voice_ms + $3",
        )
        .bind(channel_id)
        .bind(week)
        .bind(i64::try_from(ms).unwrap_or(i64::MAX))
        .execute(&state.db)
        .await;
        if let Err(error) = written {
            state.gateway.add_voice_time(channel_id, week, ms);
            failed = Some(error);
        }
    }
    failed.map_or(Ok(()), |error| Err(error.into()))
}

async fn delete_old(db: &PgPool) -> Result<(), ApiError> {
    let mut deleted = 0;
    for (sql, weeks) in [
        (
            concat!(
                "DELETE FROM server_member_activity WHERE week <= ",
                this_week!(),
                " - 7 * $1"
            ),
            ACTIVITY_WEEKS,
        ),
        (
            concat!(
                "DELETE FROM server_stats_weekly WHERE week <= ",
                this_week!(),
                " - 7 * $1"
            ),
            KEPT_WEEKS,
        ),
        (
            concat!(
                "DELETE FROM channel_stats_weekly WHERE week <= ",
                this_week!(),
                " - 7 * $1"
            ),
            KEPT_WEEKS,
        ),
    ] {
        deleted += sqlx::query(sql)
            .bind(weeks)
            .execute(db)
            .await?
            .rows_affected();
    }
    if deleted > 0 {
        info!(deleted, "server statistics sweep");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_week_runs_from_monday_to_sunday_in_utc() {
        let week = |at: &str| week_of(at.parse().unwrap()).to_string();
        assert_eq!(week("2026-12-21T00:00:00Z"), "2026-12-21");
        assert_eq!(week("2026-12-27T23:59:59Z"), "2026-12-21");
        assert_eq!(week("2026-12-28T00:30:00+01:00"), "2026-12-21");
        assert_eq!(week("2027-01-01T12:00:00Z"), "2026-12-28");
    }
}
