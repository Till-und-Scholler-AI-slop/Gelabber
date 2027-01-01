//! GEL-1103: the database restarts while people write. The API says 503, on
//! which the apps send a message again by themselves, and however the
//! connection ended, the message is there once.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::error::ApiError;
use serde_json::json;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

use crate::common::{self, Client, create_server, registered, text_channel_id};

const UP: u8 = 0;
/// Every connection breaks and no new one opens.
const AWAY: u8 = 1;
/// The next commit reaches the database, its answer reaches nobody, and the
/// database is [`AWAY`] from then on.
const AWAY_AFTER_COMMIT: u8 = 2;

/// Stands between the API and Postgres.
struct Line {
    addr: SocketAddr,
    state: Arc<AtomicU8>,
}

impl Line {
    async fn to(database: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(AtomicU8::new(UP));
        let of = state.clone();
        tokio::spawn(async move {
            while let Ok((client, _)) = listener.accept().await {
                if of.load(Ordering::SeqCst) != AWAY {
                    tokio::spawn(carry(client, database, of.clone()));
                }
            }
        });
        Self { addr, state }
    }

    fn set(&self, state: u8) {
        self.state.store(state, Ordering::SeqCst);
    }
}

async fn carry(mut client: TcpStream, database: SocketAddr, state: Arc<AtomicU8>) {
    let mut server = TcpStream::connect(database).await.unwrap();
    let (mut asked, mut said) = (vec![0; 65536], vec![0; 65536]);
    let mut committed = false;
    loop {
        tokio::select! {
            n = client.read(&mut asked) => {
                let Ok(n @ 1..) = n else { return };
                if state.load(Ordering::SeqCst) == AWAY {
                    return;
                }
                committed = state.load(Ordering::SeqCst) == AWAY_AFTER_COMMIT
                    && asked[..n].windows(6).any(|part| part == b"COMMIT");
                if server.write_all(&asked[..n]).await.is_err() {
                    return;
                }
            }
            n = server.read(&mut said) => {
                let Ok(n @ 1..) = n else { return };
                if committed {
                    state.store(AWAY, Ordering::SeqCst);
                    return;
                }
                if client.write_all(&said[..n]).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// An owner whose API reaches the database over a [`Line`], and a channel.
async fn writer(pool: &PgPool) -> (Client, String, Line) {
    let direct = pool.connect_options();
    let database = tokio::net::lookup_host((direct.get_host(), direct.get_port()))
        .await
        .unwrap()
        .next()
        .unwrap();
    let line = Line::to(database).await;
    let over = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_millis(500))
        .connect_lazy_with(
            direct
                .as_ref()
                .clone()
                .host("127.0.0.1")
                .port(line.addr.port()),
        );
    let mut state = common::state(over);
    state.workers = gelabber_api::Workers::none();
    let mut owner = registered(&state, "owner@example.com", "Ada").await;
    let server = create_server(&mut owner, "Team").await;
    let channel = text_channel_id(&server);
    (owner, channel, line)
}

async fn send(client: &mut Client, channel: &str, nonce: Uuid) -> common::Response {
    let path = format!("/api/channels/{channel}/messages");
    let body = json!({ "content": "hallo", "nonce": nonce });
    client.send(Method::POST, &path, Some(body)).await
}

/// Messages and the events that tell others about them.
async fn written(pool: &PgPool, nonce: Uuid) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM messages WHERE client_nonce = $1), \
         (SELECT count(*) FROM gateway_outbox o JOIN messages m ON m.id = o.entity_id \
          WHERE m.client_nonce = $1)",
    )
    .bind(nonce)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_sent_while_the_database_is_away_goes_once_it_is_back(pool: PgPool) {
    let (mut owner, channel, line) = writer(&pool).await;
    let nonce = Uuid::new_v4();
    line.set(AWAY);
    for _ in 0..2 {
        let refused = send(&mut owner, &channel, nonce).await;
        assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
        // The code older apps know; they go by the status.
        assert_eq!(refused.body["error"], "internal", "{}", refused.body);
    }
    line.set(UP);
    let sent = send(&mut owner, &channel, nonce).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert_eq!(written(&pool, nonce).await, (1, 1));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_whose_commit_was_not_confirmed_is_there_once(pool: PgPool) {
    let (mut owner, channel, line) = writer(&pool).await;
    let nonce = Uuid::new_v4();
    line.set(AWAY_AFTER_COMMIT);
    let unsure = send(&mut owner, &channel, nonce).await;
    assert_eq!(unsure.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(written(&pool, nonce).await, (1, 1), "it was committed");

    line.set(UP);
    for _ in 0..2 {
        let again = send(&mut owner, &channel, nonce).await;
        assert_eq!(again.status, StatusCode::OK, "{}", again.body);
        assert_eq!(again.body["nonce"], nonce.to_string());
    }
    assert_eq!(written(&pool, nonce).await, (1, 1));
}

/// What Postgres says while it stops, starts or is full passes; what it says
/// about a query does not, and is not worth asking again.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_an_absent_database_is_a_503(pool: PgPool) {
    for (code, away) in [
        ("08006", true),
        ("57P01", true),
        ("57P02", true),
        ("57P03", true),
        ("53300", true),
        // A lost unique race, a deadlock, a full disk, no memory, a cancelled
        // query, a read-only server, a missing table, a broken constraint.
        ("23505", false),
        ("40P01", false),
        ("53100", false),
        ("53200", false),
        ("57014", false),
        ("25006", false),
        ("42P01", false),
        ("23514", false),
    ] {
        let raise = format!("DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = '{code}'; END $$");
        let error = sqlx::raw_sql(sqlx::AssertSqlSafe(raise))
            .execute(&pool)
            .await
            .unwrap_err();
        let status = ApiError::from(error).status();
        let expected = if away { 503 } else { 500 };
        assert_eq!(status.as_u16(), expected, "{code}");
    }
    assert_eq!(ApiError::from(sqlx::Error::RowNotFound).status(), 500);
}
