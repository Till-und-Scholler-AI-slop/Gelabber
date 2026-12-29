//! What the API's start does with the index of a migration whose concurrent
//! build failed (GEL-670).

use std::time::Duration;

use sqlx::{Connection, PgConnection, PgPool};

use crate::common;
use crate::http::LogBuffer;
use crate::upgrade::up_to;

/// An index's identity, which a rebuild changes, and whether it is valid.
async fn index(pool: &PgPool, name: &str) -> Option<(i64, bool)> {
    sqlx::query_as(
        "SELECT indexrelid::bigint, indisvalid FROM pg_index
         WHERE indexrelid = to_regclass($1)",
    )
    .bind(name)
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = false)]
async fn a_restart_builds_the_index_again_whose_build_failed(pool: PgPool) {
    common::without_schema(&pool).await;
    up_to(51).run(&pool).await.unwrap();
    // Migration 0052 builds a unique index, which these two messages fail.
    sqlx::raw_sql(
        "INSERT INTO users (id, email, name, password_hash)
           VALUES ('00000000-0000-4000-8000-00000000000a', 'a@test.example', 'A', 'unused');
         INSERT INTO servers (id, name, owner_id)
           VALUES ('00000000-0000-4000-8000-000000000101', 'S',
                   '00000000-0000-4000-8000-00000000000a');
         INSERT INTO channels (id, server_id, name, kind)
           VALUES ('00000000-0000-4000-8000-000000000103',
                   '00000000-0000-4000-8000-000000000101', 'c', 'text');
         INSERT INTO messages (channel_id, author_id, content, client_nonce)
           SELECT '00000000-0000-4000-8000-000000000103',
                  '00000000-0000-4000-8000-00000000000a', 'twice',
                  '00000000-0000-4000-8000-000000000601'
           FROM generate_series(1, 2);",
    )
    .execute(&pool)
    .await
    .unwrap();
    let name = "messages_author_client_nonce_key";
    common::state(pool.clone())
        .migrate()
        .await
        .expect_err("the build meets a duplicate");
    let (broken, valid) = index(&pool, name).await.expect("left behind");
    assert!(!valid);

    sqlx::query("UPDATE messages SET client_nonce = gen_random_uuid()")
        .execute(&pool)
        .await
        .unwrap();
    common::state(pool.clone()).migrate().await.unwrap();

    let (rebuilt, valid) = index(&pool, name).await.expect("built");
    assert!(valid, "the restart kept the broken index");
    assert_ne!(rebuilt, broken);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_broken_index_that_no_pending_migration_builds_is_only_reported(pool: PgPool) {
    // The name is one of migration 0047, which is already applied.
    let name = "messages_sender_only_content_idx";
    sqlx::raw_sql(
        "DROP INDEX messages_sender_only_content_idx;
         CREATE TABLE twice AS SELECT 1 AS a FROM generate_series(1, 2);",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql("CREATE UNIQUE INDEX CONCURRENTLY messages_sender_only_content_idx ON twice (a)")
        .execute(&pool)
        .await
        .expect_err("the build meets a duplicate");
    let before = index(&pool, name).await.expect("left behind");
    assert!(!before.1);

    let log = LogBuffer::default();
    let capture = log.capture();
    common::state(pool.clone()).migrate().await.unwrap();
    drop(capture);

    assert_eq!(index(&pool, name).await, Some(before));
    let lines = log.lines_with(&format!("REINDEX INDEX CONCURRENTLY public.{name}"));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["level"], "WARN", "{lines:?}");
}

#[sqlx::test(migrations = false)]
async fn an_index_that_another_session_still_builds_is_left_to_it(pool: PgPool) {
    common::without_schema(&pool).await;
    up_to(105).run(&pool).await.unwrap();
    let name = "messages_words_idx";
    // The build waits for this transaction, which has written to the table.
    let mut writer = pool.begin().await.unwrap();
    sqlx::raw_sql("LOCK TABLE messages IN ROW EXCLUSIVE MODE")
        .execute(&mut *writer)
        .await
        .unwrap();
    let mut builder = PgConnection::connect_with(&pool.connect_options())
        .await
        .unwrap();
    let build = async {
        sqlx::raw_sql(
            "CREATE INDEX CONCURRENTLY messages_words_idx
                 ON messages USING GIN (message_words(content))",
        )
        .execute(&mut builder)
        .await
        .expect("the other session's build succeeds");
    };
    let log = LogBuffer::default();
    let _capture = log.capture();
    let start = async {
        let started = loop {
            if let Some(found) = index(&pool, name).await {
                break found;
            }
            tokio::task::yield_now().await;
        };
        assert!(!started.1, "still being built");
        let api = common::state(pool.clone());
        let release = async {
            tokio::time::timeout(Duration::from_secs(30), async {
                while log.lines_with(name).is_empty() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("the start logs that it waits for the build");
            writer.commit().await.unwrap();
        };
        let (migrated, ()) = tokio::join!(api.migrate(), release);
        migrated.unwrap();
        started.0
    };
    let ((), started) = tokio::join!(build, start);

    assert_eq!(index(&pool, name).await, Some((started, true)));
}
