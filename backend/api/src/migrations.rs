//! Applies `api/migrations` when the API starts, and repairs the indexes
//! that an interrupted start left broken (GEL-670).
//!
//! A migration that indexes a large table builds it `CONCURRENTLY`. When
//! that fails (disk full, container stopped), PostgreSQL keeps the index,
//! marked invalid: writes maintain it, no query reads it. `IF NOT EXISTS`
//! then takes it for the finished one, so it has to go before the migration
//! runs again.

use std::time::Duration;

use sqlx::migrate::{Migrate, MigrateError, Migrator};
use sqlx::{AssertSqlSafe, PgConnection, PgPool};

/// The migrations of the unit tests' databases, once for all of them
/// (`common::MIGRATOR` in `tests/` says why).
#[cfg(test)]
pub(crate) static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// Pause between two looks at an index that another session builds.
const BUILD_POLL: Duration = Duration::from_secs(1);

/// Applies the pending migrations. Another API that starts meanwhile waits
/// until this one is done.
pub(crate) async fn run(db: &PgPool) -> Result<(), MigrateError> {
    let mut migrator = sqlx::migrate!("./migrations");
    // Taken here instead, so that it covers the repair as well.
    migrator.set_locking(false);
    let mut conn = db.acquire().await?;
    conn.lock().await?;
    let migrated = repair_and_migrate(&migrator, &mut conn).await;
    let unlocked = conn.unlock().await;
    migrated.and(unlocked)
}

async fn repair_and_migrate(
    migrator: &Migrator,
    conn: &mut PgConnection,
) -> Result<(), MigrateError> {
    conn.ensure_migrations_table(&migrator.table_name).await?;
    let applied = conn.list_applied_migrations(&migrator.table_name).await?;
    let pending: Vec<&str> = migrator
        .iter()
        .filter(|migration| applied.iter().all(|done| done.version != migration.version))
        .flat_map(|migration| built_concurrently(migration.sql.as_str()))
        .collect();
    drop_broken(conn, &pending).await?;
    migrator.run(&mut *conn).await?;
    for index in broken_indexes(conn).await? {
        if !index.table_has_build {
            tracing::warn!(
                index = index.name,
                "invalid index, no query uses it; rebuild it with: REINDEX INDEX CONCURRENTLY {}",
                index.sql_name
            );
        }
    }
    Ok(())
}

/// Drops the broken ones of the indexes that `pending` migrations build.
///
/// An index is invalid while it is being built, too. No other API builds one
/// now: its session holds the migration lock until the build ends, even when
/// its process is gone. That leaves an operator's build by hand. The
/// migration must not start beside it: it would queue for the table with a
/// snapshot that the build waits for, and PostgreSQL would end that deadlock
/// by failing the build. So this waits, with no transaction open.
async fn drop_broken(conn: &mut PgConnection, pending: &[&str]) -> Result<(), sqlx::Error> {
    let mut waiting = false;
    loop {
        let mut broken = broken_indexes(conn).await?;
        broken.retain(|index| pending.contains(&index.name.as_str()));
        if let Some(index) = broken.iter().find(|index| index.table_has_build) {
            if !waiting {
                tracing::info!(
                    index = index.name,
                    "waiting for an index build of another session"
                );
                waiting = true;
            }
            tokio::time::sleep(BUILD_POLL).await;
            continue;
        }
        for index in broken {
            tracing::warn!(
                index = index.name,
                "dropping the invalid index of a failed migration, to build it again"
            );
            sqlx::raw_sql(AssertSqlSafe(format!(
                "DROP INDEX CONCURRENTLY IF EXISTS {}",
                index.sql_name
            )))
            .execute(&mut *conn)
            .await?;
        }
        return Ok(());
    }
}

#[derive(sqlx::FromRow)]
struct BrokenIndex {
    name: String,
    /// The name as SQL takes it: quoted and with its schema.
    sql_name: String,
    /// Some session builds an index on the same table, perhaps this one.
    table_has_build: bool,
}

/// The indexes of the API's schema that PostgreSQL marks as invalid.
async fn broken_indexes(conn: &mut PgConnection) -> Result<Vec<BrokenIndex>, sqlx::Error> {
    sqlx::query_as(
        "SELECT c.relname::text AS name,
                format('%I.%I', n.nspname, c.relname) AS sql_name,
                EXISTS (SELECT FROM pg_stat_progress_create_index p
                        WHERE p.datname = current_database() AND p.relid = i.indrelid)
                  AS table_has_build
         FROM pg_index i
         JOIN pg_class c ON c.oid = i.indexrelid
         JOIN pg_namespace n ON n.oid = c.relnamespace
         WHERE NOT i.indisvalid AND n.nspname = current_schema()
         ORDER BY name",
    )
    .fetch_all(conn)
    .await
}

/// The indexes that a migration builds `CONCURRENTLY`; no other build leaves
/// an invalid index behind.
fn built_concurrently(sql: &str) -> Vec<&str> {
    let words: Vec<&str> = sql
        .lines()
        .filter(|line| !line.trim_start().starts_with("--"))
        .flat_map(str::split_whitespace)
        .collect();
    words
        .windows(6)
        .filter_map(|words| match words {
            ["INDEX", "CONCURRENTLY", "IF", "NOT", "EXISTS", name] => Some(*name),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::built_concurrently;

    /// A migration whose index is not recognised here would keep a broken
    /// one after a failed build.
    #[test]
    fn every_concurrent_build_is_recognised() {
        let mut found = Vec::new();
        for migration in sqlx::migrate!("./migrations").iter() {
            let sql = migration.sql.as_str();
            let statements = sql
                .lines()
                .filter(|line| !line.trim_start().starts_with("--"))
                .collect::<Vec<_>>()
                .join(" ")
                .to_uppercase();
            let builds = statements
                .split(';')
                .filter(|one| one.contains("CREATE") && one.contains("CONCURRENTLY"))
                .count();
            let names = built_concurrently(sql);
            assert_eq!(
                names.len(),
                builds,
                "migration {}: write CREATE INDEX CONCURRENTLY IF NOT EXISTS <name>, in capitals",
                migration.version
            );
            found.extend(names.into_iter().map(str::to_owned));
        }
        assert!(
            found.contains(&"messages_words_idx".to_owned()),
            "{found:?}"
        );
    }
}
