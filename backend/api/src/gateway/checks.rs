//! One access check for all sockets that wait to write frames of the same
//! server.
//!
//! A message, a typing line, a presence change or someone joining a call
//! reaches everyone online on a server in the same moment, and each of them
//! asks the same about it. So they ask together: a socket takes its frames off
//! its queue, joins the check of their server that has not begun, and waits
//! for it. Nobody joins a check that is reading, and no answer is kept: for
//! everyone in it, the check began after their frames were queued.
//!
//! The answer is only "all of this is as the socket holds it". For anything
//! else, an error included, the socket runs the check of its own, which
//! knows what to do about it ([`super::conn`]).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sqlx::PgPool;
use tokio::sync::oneshot;
use tracing::warn;
use uuid::Uuid;

use crate::auth::session::{self, CurrentSession};
use crate::error::ApiError;
use crate::servers::membership::{self, Revision};

/// What one socket needs to hold true to write its frames of a server.
pub(super) struct Claim {
    session: Vec<u8>,
    user_id: Uuid,
    /// The membership as of the socket's last check.
    revision: Revision,
    /// The server's channels its frames are of.
    channels: Vec<Uuid>,
}

impl Claim {
    pub(super) fn new(session: &CurrentSession, revision: Revision, channels: Vec<Uuid>) -> Self {
        Self {
            session: session.hash.clone(),
            user_id: session.user.id,
            revision,
            channels,
        }
    }
}

type Waiting = Vec<(Claim, oneshot::Sender<bool>)>;

/// The claims that wait per server. A server has an entry while a task
/// checks for it.
#[derive(Clone, Default)]
pub(super) struct SharedChecks(Arc<Mutex<HashMap<Uuid, Waiting>>>);

impl SharedChecks {
    fn waiting(&self) -> MutexGuard<'_, HashMap<Uuid, Waiting>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `claim` holds on `server_id`, by a check that begins after
    /// this call. `false` also when it could not run.
    pub(super) async fn holds(&self, db: &PgPool, server_id: Uuid, claim: Claim) -> bool {
        let (answer, answered) = oneshot::channel();
        let idle = {
            let mut waiting = self.waiting();
            let idle = !waiting.contains_key(&server_id);
            waiting.entry(server_id).or_default().push((claim, answer));
            idle
        };
        if idle {
            let turn = Turn {
                checks: self.clone(),
                server_id,
                over: false,
            };
            tokio::spawn(turn.run(db.clone()));
        }
        answered.await.unwrap_or(false)
    }
}

/// The task that checks for one server, one check after the other, until
/// nobody waits. Ending early, it drops who waits, and they check alone.
struct Turn {
    checks: SharedChecks,
    server_id: Uuid,
    over: bool,
}

impl Turn {
    async fn run(mut self, db: PgPool) {
        while !self.over {
            if let Err(err) = self.check(&db).await {
                warn!(error = err.code(), server_id = %self.server_id, "shared check failed");
            }
            let mut waiting = self.checks.waiting();
            if waiting.get(&self.server_id).is_none_or(Vec::is_empty) {
                waiting.remove(&self.server_id);
                self.over = true;
            }
        }
    }

    fn take(&self) -> Waiting {
        let mut waiting = self.checks.waiting();
        waiting
            .get_mut(&self.server_id)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Everyone who joined while this waited for a connection and for the
    /// server's row takes part: the reads that answer them begin after that.
    /// The row lock keeps removals out until the last read, as in a check of
    /// a single socket, and ends before anyone writes to a client (GEL-42).
    async fn check(&self, db: &PgPool) -> Result<(), ApiError> {
        let opened = async {
            let mut tx = db.begin().await?;
            membership::lock_server_conn(&mut tx, self.server_id, false).await?;
            Ok::<_, ApiError>(tx)
        }
        .await;
        let claims = self.take();
        let mut tx = opened?;
        let users: Vec<Uuid> = claims
            .iter()
            .map(|(claim, _)| claim.user_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let sessions: Vec<&[u8]> = claims.iter().map(|(c, _)| c.session.as_slice()).collect();
        let live = session::live(&mut tx, &sessions).await?;
        let revisions = membership::members_revisions(&mut *tx, self.server_id, &users).await?;
        let asked: HashSet<(Uuid, Uuid)> = claims
            .iter()
            .flat_map(|(c, _)| c.channels.iter().map(|channel| (*channel, c.user_id)))
            .collect();
        let seen: HashSet<(Uuid, Uuid)> = if asked.is_empty() {
            HashSet::new()
        } else {
            let (channels, users): (Vec<Uuid>, Vec<Uuid>) = asked.into_iter().unzip();
            membership::channel_access_of_pairs(&mut *tx, &channels, &users)
                .await?
                .into_iter()
                .filter(|(_, channel)| channel.sees && channel.server_id == Some(self.server_id))
                .map(|(user_id, channel)| (channel.id, user_id))
                .collect()
        };
        tx.rollback().await?;
        for (claim, answer) in claims {
            let holds = live.contains(&(claim.session, claim.user_id))
                && revisions.get(&claim.user_id) == Some(&claim.revision)
                && (claim.channels.iter()).all(|channel| seen.contains(&(*channel, claim.user_id)));
            let _ = answer.send(holds);
        }
        Ok(())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if !self.over {
            self.checks.waiting().remove(&self.server_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::*;
    use crate::gateway::conn::scope_allowed;

    const TTL: std::time::Duration = std::time::Duration::from_secs(3600);

    /// Server A with an account of every kind and a channel of every kind,
    /// and server B with a channel. `name` is what a row is found by.
    const SERVERS: &str = r#"
INSERT INTO servers (name, owner_id, member_permissions)
    SELECT name, (SELECT id FROM users WHERE name = 'owner'), 131072 | 4 FROM unnest(ARRAY['A', 'B']) name;
INSERT INTO server_members (server_id, user_id)
    SELECT s.id, u.id FROM servers s CROSS JOIN users u
    WHERE u.name <> 'stranger' AND (s.name = 'A' OR u.name = 'owner');
INSERT INTO server_roles (server_id, name, color, position, permissions)
    SELECT s.id, r.name, 'red', r.at, r.bits FROM servers s,
           (VALUES ('crew', 1, 0), ('admins', 2, 512)) r (name, at, bits) WHERE s.name = 'A';
INSERT INTO server_member_roles (server_id, user_id, role_id)
    SELECT r.server_id, u.id, r.id FROM server_roles r JOIN users u
        ON (r.name, u.name) IN (('crew', 'crew'), ('admins', 'admin'), ('crew', 'late'));
INSERT INTO server_timeouts (server_id, user_id, until)
    SELECT s.id, u.id, now() + interval '1 day' FROM servers s, users u WHERE s.name = 'A' AND u.name = 'muted';
INSERT INTO channels (server_id, name, kind, limited)
    SELECT s.id, c.name, c.kind, c.limited FROM servers s JOIN (VALUES
        ('A', 'open', 'text', false), ('A', 'crew', 'text', true), ('A', 'nobody', 'text', true),
        ('A', 'guest', 'text', true), ('A', 'voice', 'voice', false), ('A', 'crew-voice', 'voice', true), ('A', 'forum', 'forum', false),
        ('A', 'crew-forum', 'forum', true), ('B', 'other', 'text', false)) c (server, name, kind, limited)
        ON c.server = s.name;
-- A post follows its forum, whatever its own row says.
INSERT INTO channels (server_id, parent_id, name, kind, limited)
    SELECT server_id, id, name || '-post', 'post', NOT limited FROM channels WHERE kind = 'forum';
INSERT INTO channel_roles (server_id, channel_id, role_id)
    SELECT c.server_id, c.id, r.id FROM channels c JOIN server_roles r USING (server_id)
    WHERE c.name IN ('crew', 'crew-voice', 'crew-forum') AND r.name = 'crew';
INSERT INTO channel_access_members (server_id, channel_id, user_id)
    SELECT c.server_id, c.id, u.id FROM channels c, users u WHERE c.name = 'guest' AND u.name = 'guest';
INSERT INTO channels (name, kind, pair_key) VALUES ('dm', 'dm', 'pair');
INSERT INTO channel_members (channel_id, user_id)
    SELECT c.id, u.id FROM channels c, users u WHERE c.name = 'dm' AND u.name IN ('owner', 'crew');
-- The last moment before the check.
UPDATE users SET disabled_at = now() WHERE name = 'disabled';
UPDATE users SET deactivated_at = now() WHERE name = 'deactivated';
UPDATE users SET deleted_at = now() WHERE name = 'deleted';
UPDATE sessions SET expires_at = now() WHERE user_id = (SELECT id FROM users WHERE name = 'expired');
DELETE FROM sessions WHERE user_id = (SELECT id FROM users WHERE name = 'signed-out');
"#;

    const ACCOUNTS: [&str; 12] = [
        "owner",
        "admin",
        "crew",
        "plain",
        "guest",
        "muted",
        "stranger",
        "disabled",
        "deactivated",
        "deleted",
        "expired",
        "signed-out",
    ];

    async fn people(db: &PgPool, names: &[&str]) -> Vec<CurrentSession> {
        let mut people = Vec::new();
        for name in names {
            people.push(session::signed_in(db, name, TTL).await);
        }
        sqlx::raw_sql(SERVERS).execute(db).await.unwrap();
        people
    }

    async fn id_of(db: &PgPool, table: &str, name: &str) -> Uuid {
        let query = format!("SELECT id FROM {table} WHERE name = $1");
        sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .bind(name)
            .fetch_one(db)
            .await
            .unwrap()
    }

    /// The claim of a socket that was let in a moment ago.
    async fn claim(
        db: &PgPool,
        who: &CurrentSession,
        server: Uuid,
        channels: Vec<Uuid>,
    ) -> Option<Claim> {
        let revision = membership::revision(db, server, who.user.id).await.unwrap();
        Some(Claim::new(who, revision?, channels))
    }

    /// Holds `server`'s row, as a change of its members does.
    async fn hold(db: &PgPool, server: Uuid) -> sqlx::Transaction<'static, sqlx::Postgres> {
        let mut tx = db.begin().await.unwrap();
        membership::lock_server_conn(&mut tx, server, true)
            .await
            .unwrap();
        tx
    }

    /// Until `count` statements of this test wait for a lock.
    async fn lock_waiters(db: &PgPool, count: i64) {
        let query = "SELECT count(*) FROM pg_stat_activity \
                     WHERE datname = current_database() AND wait_event_type = 'Lock'";
        while sqlx::query_scalar::<_, i64>(query)
            .fetch_one(db)
            .await
            .unwrap()
            < count
        {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    /// What the socket's own check answers.
    async fn alone(db: &PgPool, who: &CurrentSession, server: Uuid, channel: Option<Uuid>) -> bool {
        let Some(mut tx) = who.lock_live(db).await.unwrap() else {
            return false;
        };
        scope_allowed(&mut tx, who.user.id, (server, channel))
            .await
            .unwrap()
    }

    /// Everyone asks about everything in one check, and each gets the answer
    /// a check of their own gives.
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn together_each_gets_the_answer_they_get_alone(db: PgPool) {
        let people = people(&db, &ACCOUNTS).await;
        let server = id_of(&db, "servers", "A").await;
        let mut scopes = vec![None, Some(Uuid::new_v4())];
        for name in [
            "open",
            "crew",
            "nobody",
            "guest",
            "voice",
            "crew-voice",
            "forum",
            "forum-post",
            "crew-forum",
            "crew-forum-post",
            "other",
            "dm",
        ] {
            scopes.push(Some(id_of(&db, "channels", name).await));
        }
        // The DM is no channel of the server, so neither check lets it pass.
        let mut claims = Vec::new();
        let mut expected = Vec::new();
        for who in &people {
            // A stranger's socket remembers a membership it once had.
            let held = membership::revision(&db, server, who.user.id)
                .await
                .unwrap()
                .unwrap_or_default();
            for scope in &scopes {
                claims.push(Claim::new(who, held, scope.iter().copied().collect()));
                expected.push(alone(&db, who, server, *scope).await);
            }
        }
        let checks = SharedChecks::default();
        let held = hold(&db, server).await;
        let asked = claims.into_iter().map(|c| checks.holds(&db, server, c));
        let asked = futures_util::future::join_all(asked);
        let (answers, ()) = tokio::join!(asked, async {
            lock_waiters(&db, 1).await;
            held.rollback().await.unwrap();
        });
        for (n, (got, want)) in answers.iter().zip(&expected).enumerate() {
            let (who, scope) = (ACCOUNTS[n / scopes.len()], n % scopes.len());
            assert_eq!(got, want, "{who}, scope {scope}");
        }
        let passed = expected.iter().filter(|ok| **ok).count();
        // Owner and admin 11 each, crew 9, guest 6, plain and muted 5 each.
        assert_eq!(passed, 47, "the kinds do not differ as they should");
        assert!(checks.waiting().is_empty(), "nobody waits any more");
    }

    /// A check that reads already is not joined: who comes then waits for the
    /// next, which sees what was changed in between.
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn a_running_check_answers_nobody_who_comes_later(db: PgPool) {
        let people = people(&db, &["owner", "late"]).await;
        let server = id_of(&db, "servers", "A").await;
        let open = id_of(&db, "channels", "open").await;
        let checks = SharedChecks::default();
        // Neither takes the server's row, which the check holds.
        for change in [
            "UPDATE server_members SET joined_at = joined_at + interval '1 hour'",
            "DELETE FROM sessions",
        ] {
            let early = claim(&db, &people[1], server, vec![open]).await.unwrap();
            let late = claim(&db, &people[1], server, vec![open]).await.unwrap();
            // The last read of a check waits for this table.
            let mut read = db.begin().await.unwrap();
            sqlx::query("LOCK TABLE channel_send_roles IN ACCESS EXCLUSIVE MODE")
                .execute(&mut *read)
                .await
                .unwrap();
            let mut early = Box::pin(checks.holds(&db, server, early));
            assert!(early.as_mut().now_or_never().is_none());
            lock_waiters(&db, 1).await;
            sqlx::query(change).execute(&db).await.unwrap();
            let mut late = Box::pin(checks.holds(&db, server, late));
            assert!(late.as_mut().now_or_never().is_none());
            read.rollback().await.unwrap();
            assert_eq!(tokio::join!(early, late), (true, false), "{change}");
        }
    }

    /// A member is not removed while a check reads: the removal waits for its
    /// end, as it does for a check of one socket.
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn a_removal_waits_for_the_check_that_reads(db: PgPool) {
        let people = people(&db, &["owner", "crew"]).await;
        let server = id_of(&db, "servers", "A").await;
        let open = id_of(&db, "channels", "open").await;
        let asked = claim(&db, &people[1], server, vec![open]).await.unwrap();
        let mut read = db.begin().await.unwrap();
        sqlx::query("LOCK TABLE channel_send_roles IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *read)
            .await
            .unwrap();
        let checks = SharedChecks::default();
        let check = checks.holds(&db, server, asked);
        let removal = async {
            lock_waiters(&db, 1).await;
            let mut removal = Box::pin(hold(&db, server));
            tokio::select! {
                _ = &mut removal => panic!("the removal did not wait"),
                () = lock_waiters(&db, 2) => {}
            }
            read.rollback().await.unwrap();
            removal.await.rollback().await.unwrap();
        };
        let (holds, ()) = tokio::join!(check, removal);
        assert!(holds);
    }

    /// The check fails as a whole: everyone in it is told to check alone, and
    /// the next one works.
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn a_failed_check_lets_nobody_through_and_the_next_one_runs(db: PgPool) {
        let people = people(&db, &["owner", "crew"]).await;
        let server = id_of(&db, "servers", "A").await;
        let checks = SharedChecks::default();
        let held = hold(&db, server).await;
        let mut claims = Vec::new();
        for who in &people {
            claims.push(claim(&db, who, server, Vec::new()).await.unwrap());
        }
        let asked = claims.into_iter().map(|c| checks.holds(&db, server, c));
        let asked = futures_util::future::join_all(asked);
        let (answers, ()) = tokio::join!(asked, async {
            lock_waiters(&db, 1).await;
            sqlx::query(
                "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .execute(&db)
            .await
            .unwrap();
        });
        assert_eq!(answers, [false, false]);
        held.rollback().await.unwrap();
        let again = claim(&db, &people[1], server, Vec::new()).await.unwrap();
        assert!(checks.holds(&db, server, again).await);
    }

    /// A task that ends without an answer leaves nobody waiting, now or later.
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn a_check_that_dies_frees_who_waits(db: PgPool) {
        let people = people(&db, &["owner"]).await;
        let server = id_of(&db, "servers", "A").await;
        let checks = SharedChecks::default();
        let (answer, answered) = oneshot::channel();
        let asked = claim(&db, &people[0], server, Vec::new()).await.unwrap();
        checks.waiting().insert(server, vec![(asked, answer)]);
        drop(Turn {
            checks: checks.clone(),
            server_id: server,
            over: false,
        });
        assert!(answered.await.is_err());
        let again = claim(&db, &people[0], server, Vec::new()).await.unwrap();
        assert!(checks.holds(&db, server, again).await);
    }
}
